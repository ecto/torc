# What a drive reports, so that a person can act on it

**A proposal. None of it is built.** The two frames below come after the final A27
netlist. Needed before any session with torc drives.

A drive that needs attention must reach a person as a sentence with the joint's
name in it, never as a code. The drive says what is wrong and which motor it is.
The robot knows where that motor sits and says it in words.

| Who | Does what |
|---|---|
| Drive (this firmware) | sends its condition, the reason, and the motor's serial number |
| Robot | keeps the list of joints, turns node and serial number into a name, notices a silent drive |
| Head | shows or says the sentence, for as long as the condition lasts |

## What the drive sends

Both frames go out once a second, also when all is well. The first also goes out at
every change. The ids are free next to those in [PROTOCOL.md](../../PROTOCOL.md).

**0x480 + node: condition**

| Byte | Content |
|---|---|
| 0 | conditions, one bit each: 1 start test due, 2 trips unproven, 4 position unknown, 8 motor temperature unknown, 16 a trip from before the restart is waiting for a clear |
| 1 | why the position is unknown, see below. 0 if it is known |
| 2 | the start test step that failed. 0 if none did |
| 3 | hours since the start test passed, 254 for longer, 255 if it has not passed since the restart |
| 4-6 | reserved: sent as 0, ignored by the host |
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

**0x700 + node: which motor this is.** The serial number from the record, 16
bytes of text. Byte 0 is the part, 0 to 2, then up to 7 bytes of text, the rest 0.
All three parts go out together. Without a valid record the text is empty.

Faults stay in 0x200 and 0x300. They need names in words too.

## What the robot must do with it

- **The name comes from a list on the robot:** bus, node number and motor serial
  number for each joint, with its name, such as "left knee". The drive does not
  know its joint, so a spare never carries a wrong name.
- **All three must match.** If the serial number is another one, a motor or board
  was swapped. The robot says so and does not move that joint until a person has
  put the new motor in the list. Otherwise it would name the wrong joint.
- **A silent drive is named too.** It cannot report itself. Nothing for 3 s from a
  joint in the list counts as unknown, never as fine.
- **Two drives with one node number** show up as two serial numbers on one node.
  Then neither moves.
- **The sentence stays until the drive takes the condition back.** Nobody can click
  it away. A log entry alone does not count.
- The check before a session shows the same sentences.
- An unknown bit or reason is shown as "[joint] reports a problem this robot does
  not know. Do not use it", never dropped.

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
| other serial number | "Left knee: this is not the motor that was fitted here. It will not move until it is entered." |

"Switch off" means whatever the robot's own label says it means. Cutting the power
lets a standing robot fall.

## Open

- **Every drive is node 1 today:** the number is fixed in `settings.rs`. Each needs
  its own before two share a bus. Proposal: it goes into the record, next to the
  motor's serial number, so that it cannot get lost in an update.
- The step numbers of the start test follow once the test is final.
