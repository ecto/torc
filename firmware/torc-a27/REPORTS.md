# What a drive reports, so that a person can act on it

**A proposal. None of it is built.** The two frames below come after the final A27
netlist. Needed before any session with torc drives.

A drive that needs attention must reach a person as a sentence with the joint's
name in it, never as a code. The drive says what is wrong and which motor it is.
The robot knows where that motor sits and says it in words.

| Who | Does what |
|---|---|
| Drive (this firmware) | sends its condition, the reason, and the motor's serial number |
| Robot, nerv | keeps the list of joints, turns node and serial number into a name, notices a silent drive |
| Robot, nogn | brings the sentence to a person, for as long as the condition lasts |

## What the drive sends

Both frames go out once a second, also when all is well. The first also goes out at
every change. The ids are free next to those in [PROTOCOL.md](../../PROTOCOL.md).

**0x480 + node: condition**

| Byte | Content |
|---|---|
| 0 | conditions, one bit each: 1 start test due, 2 trips unproven, 4 position unknown, 8 motor temperature unknown, 16 a trip from before the restart is waiting for a clear, 32 number used twice. The top two bits are the input switch: 0 not known, 64 open, 128 closed, both together count as not known |
| 1 | why the position is unknown, see below. 0 if it is known |
| 2 | the start test step that failed. 0 if none did |
| 3 | hours since the start test passed, 254 for longer, 255 if it has not passed since the restart |
| 4 | why the processor restarted, the raw flags, see below. 0 if unknown |
| 5 | restarts since the last power-up, 255 for more. Also counts one that came before CAN was up |
| 6 | reserved: sent as 0, ignored by the host |
| 7 | counter, +1 per frame, wraps. Standing still counts as silent |

| Byte 1 | The position is unknown because |
|---|---|
| 1 | the joint sensor has not been read yet |
| 2 | the joint sensor does not answer, or its checksum is wrong |
| 3 | its readings disagree, or the motor moved in between |
| 4 | its magnet is too weak, too strong or lost |
| 5 | it does not fit the motor's angle |
| 6 | it fitted, and no longer agrees with the turns counted since |
| 7 | it was never calibrated |

**Why it restarted (byte 4).** The top byte of the chip's RCC_CSR, read before the
flags are cleared, and collected over all restarts until one report has gone out:

| Bit | Restart by |
|---|---|
| 128 | wrong low-power mode |
| 64 | window watchdog, not used |
| 32 | **watchdog** |
| 16 | software: the restart the robot ordered |
| 8 | **power-up or brown-out.** The chip has one flag for both |
| 4 | reset pin, **or any other cause** |
| 2 | option bytes loaded |
| 1 | reserved, sent as 0 |

- **Watchdog only is 32 or 36.** In its normal setting the chip passes its own resets on
  to the reset pin (RM0440, 7.1.2), so 4 must not count as a second cause. The manual does not say
  that the flag is then set; reports from other users do. To be checked on the board.
- **0 is "unknown", never "watchdog only".** Every restart should set at least one flag. No 0x480 at
  all, as from today's firmware, is unknown too.
- An ordered restart uses the software reset, so it never looks like a watchdog.
- **The brown-out level must be raised,** in the option bytes, from the lowest to about 2.8 V, and
  checked at the start, in bench builds too. As delivered, a dip to 2 V would leave no flag.
  If the level read back is not the highest, byte 4 is 0, "unknown", whatever the flags say.
- **The rule for the bus clamps relies on two things here:** the flags are collected until
  the first report has gone out, and that report waits for the listening time of over 1 s. A
  drive that is losing its supply then shows 8 in its first report. Tell hardware before
  changing either. A bench build does not listen first, so there the rule does not apply.
- A restart the firmware causes itself through the watchdog, after an internal error or a
  lost clock, counts like any other watchdog restart. Its reason is reported as well, format open.
- **USB is not reported:** no pin of the board sees its 5 V. A person has to check.

**The input switch (byte 0, top two bits).** With only that switch open, a resistor can
keep the electronics alive, so no reset flag tells. The drive compares the supply with VM:

| Answer | When |
|---|---|
| open | VM is more than 2 V below the supply |
| closed | the two are within 2 V |
| not known | everything else: motor turning, VM more than 2 V above the supply, a reading that cannot be true, or no answer yet |

- **Every restart begins at "not known",** also a watchdog restart, where the memory keeps
  its contents. Only the reset flags and the restart counter carry over, never this answer.
- After a restart it needs the motor standing still and readings that agree for at least 0.2 s,
  at the end of the listening time. Before that it is "not known".
- **"Closed" is always said outright.** A missing report or 0 never means closed.
- It is updated for as long as the drive runs. While the motor turns, the last answer stays, unless the
  fault "input open" (0x200, 2 V for 10 ms) comes: then it is "open".
- **For the bus clamps the first report after a restart decides:** open or not known is an
  event, also if a later report says closed. Any later "open" is an event too.
- The comparison pauses while the start test drives the VM pin, until that pin has settled.
- Open keeps the bridge off. The firmware has that today, but without a report after a restart.

**Order after every restart.** nerv keeps the first 0x480 and never overwrites it, so that
one must carry the finished answers. Until step 6 the drive sends nothing at all:

1. Read all reset flags and the brown-out level, then clear the flags.
2. Start listening for its own number.
3. Start test. It drives the VM pin for a moment.
4. The VM pin is analog again and has settled, also if the start test failed.
5. Compare supply and VM for at least 0.2 s, at the end of the listening time. If the start test
   takes longer than the listening, the comparison still follows it.
6. Send the first 0x480, then everything else.

**It never waits for a good answer.** If the motor turns or the readings do not agree in
step 5, the first 0x480 goes out on time with "not known". A bench build does not listen
first, so this order does not hold there.

**0x700 + node: which motor this is.** The serial number from the record, 16
bytes of text. Byte 0 is the part, 0 to 2, then up to 7 bytes of text, the rest 0.
All three parts go out together. After a start or restart they go as soon as the drive
joins the bus, not at the next full second.

Faults stay in 0x200 and 0x300. They need names in words too.

## The node number

Every drive is node 1 today, fixed in `settings.rs`. Two of them on one bus cannot
be told apart, and both follow the same commands. So the number, 1 to 126, moves
into the record, next to the motor's serial number. An update cannot change it there.

**There is no default. A drive that is not sure of its number does not join the
bus:** it sends nothing, follows no command and never turns its bridge on. The
robot then names that joint as silent.

| Case | What the drive does |
|---|---|
| Record blank, void, damaged or made for another chip; number missing, 0 or 127 | stays off the bus until it has a valid record and restarts |
| Number already in use | after every restart it first only listens, for longer than the slowest report takes. If it hears its own number from another drive, it stays off the bus until the next restart |
| Two with one number start together | each listens for a different time, taken from its chip's serial number. The first one takes the number, the other stays off |
| It hears its own number later, bridge off | leaves the bus as above |
| It hears its own number later, bridge on | keeps running, because letting go could drop the robot. It reports condition 32, "number used twice", and does not arm again, see below |

- If the wrong one of two takes the number, its serial number does not match the
  list, and the robot does not move that joint.
- The LED must show "not on the bus", because CAN cannot.

**Number used twice, found while running**

- **Reported at once,** then ten times a second for as long as the drive has power,
  not only at the next check. The robot must tell a person immediately, finish
  safely and start nothing new.
- **Switching off and on does not clear it.** The drive writes a mark into flash,
  next to its record. With the mark it still reports, but never arms.
- **It clears only when a person writes the record again,** after checking the
  number. That goes for both drives, because both saw the clash.
- **A gap:** writing flash stops the processor for longer than one control period,
  so the mark is written right after the bridge turns off, not before. If the power
  goes first, the mark is missing. So the robot has to remember the clash as well,
  and the drive listens for its number at every start anyway.

## A bench build on a robot

A bench build needs CAN before there is a record, so it cannot follow the rules
above. A person could still flash one onto a robot's drive. Then it must do nothing
there, and be recognised:

1. **It does not understand the robot.** It ignores the normal command, 0x100. The
   bench tool uses an id of its own for current commands, in the bench range
   0x500 to 0x6FF. Without a command the bridge stays off.
2. **It always has number 127,** which no robot drive may have and the list refuses.
3. **It says what it is:** the top bit of byte 7 in 0x300, which exists today, and
   "BENCH ONLY" instead of a motor serial number in 0x700.
4. **The robot refuses it:** if it sees the bit, that text, number 127 or anything
   from 0x500 to 0x6FF, it enables no motor on the robot and says why. The joint
   with the wrong build is the one that is silent.

1 and 2 work even if the robot's check is missing, 4 even if the drive's are. Today
only the bit in 3 exists, and the bench build still accepts 0x100.

## What the robot must do with it

- **The name comes from a list on the robot:** bus, node number and motor serial
  number for each joint, with its name, such as "left knee". The drive does not
  know its joint, so a spare never carries a wrong name.
- **All three must match.** If the serial number is another one, a motor or board
  was swapped. The robot says so and does not move that joint until a person has
  put the new motor in the list. Otherwise it would name the wrong joint.
- **A silent drive is named too.** It cannot report itself. Nothing for 3 s from a
  joint in the list counts as unknown, never as fine. The 3 s are for naming a joint
  and for the check at the start. Losing contact while running is handled at once, by
  the robot's own rules for a lost motor.
- **Two serial numbers on one node** mean two drives with one number. While the
  motors are off, neither is enabled. If it shows up while the robot stands, it sits
  down slowly and starts nothing new, because letting go could drop it.
- **The sentence stays until the drive takes the condition back.** Nobody can click
  it away. A log entry alone does not count.
- The check before a session shows the same sentences.
- An unknown bit or reason is shown as "[joint] reports a problem this robot does
  not know. Do not use it", never dropped.

## Swapping a motor or a board

The list is part of the swap. If it is forgotten, the serial number check fails for
the wrong reason, and people learn to ignore it.

1. Power off, swap the part.
2. A new motor or board needs its own record, with the node number of that joint.
3. **Enter the new serial number in the robot's list, for this joint only.** A person
   does this. The robot never takes over an unknown number by itself.
4. Power on. The robot reads the number back and names the joint. The person checks
   that it is the joint they worked on.
5. The swap is done only when the check before a session shows no message for it.

Two motors that changed places are two swaps: both entries change.

## The sentences

A suggestion. The wording and how it reaches a person belong to the robot's side.

| Condition | What the person reads |
|---|---|
| start test due | "Left knee: safety check due today. The robot will sit down and ask before it starts the check." |
| trips unproven | "Left knee: its safety cut-offs have not been checked for more than two days. Start nothing new. Let the robot sit down, then run the check." |
| start test failed | "Left knee: safety check failed. The motor stays off. Do not use the robot until someone has looked at it." and the step, for service |
| position unknown, reasons 1 to 3 | "Left knee: it does not know its position. It will not move. Switch the robot off and on once. If this comes back, it needs service." |
| position unknown, reasons 4 to 7 | "Left knee: its position sensor needs service. It will not move. Do not use the robot." |
| motor temperature unknown | "Left knee: it may still be hot, so it is limited to holding for now." |
| trip waiting for a clear | "Left knee: it switched itself off before the restart. Look for damage or something stuck before you clear it." |
| silent | "Left knee: no contact with its motor. Do not use the robot." |
| number used twice | "Left knee: two motors have the same number. Stop using the robot now. Switching it off and on does not fix this, it needs service." |
| bench build found | "Left knee: this motor has test software. The robot will not start until it is replaced." |
| other serial number | "Left knee: this is not the motor that was fitted here. It will not move until it is entered." |

"Switch off" means whatever the robot's own label says it means. Cutting the power
lets a standing robot fall.

## Open

- How long a drive listens before it joins, and the LED's sign for "not on the bus".
- Two drives sending the same id at once disturb each other on the bus. That a later
  duplicate is still heard has to be shown on the bench.
- The step numbers of the start test follow once the test is final.
