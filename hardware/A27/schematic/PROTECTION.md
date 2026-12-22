# What each protection does when it trips (2026-12-22)

Gone through part by part from the drawn circuit and the data sheets. **Nothing is measured or simulated here** unless marked S. Marks as in `../DESIGN-BASIS.md`. "Latch" is ULAT.

| # | Protection | Sees | When it trips | How it gets released |
|---|---|---|---|---|
| 1 | Phase trip: RPA-C, UPA-C, UC1, UC2 | more than 34.5-36.6 A in a motor wire, both directions | TRIPn low, latch sets, UG1/UG2 pull all six gate inputs low, U2 turns all FETs off, QNF pulls nFAULT low, U1's timer stops too. Motor current runs back into the bus through the body diodes | latch reset, see below |
| 2 | Sum trip: RS2-4, UC2 | the three phases do not add up to zero, about 8 A | as 1 | as 1 |
| 3 | Freeze detector: RTx, CTx, UC3 | a high-side input that stays high for 45-71 us | as 1. Stays tripped while U1 still holds the input high | as 1, once the input is low |
| 4 | Low-side trip: R20-22, U2's amplifiers, UC4 | 45-55 A from the bridge to ground: short through a half bridge, or phase to bus | as 1. Also trips if U2 sleeps, loses its supply, or an amplifier wire is open. **So a U2 that drops out while running should set the latch by itself** (to be shown on the bench). Only a U2 reset with its amplifiers still on goes unnoticed | as 1, once U2 is awake |
| 5 | U2's FET and shunt monitors | FET drop above 0.3 V for 2 us; the shunt monitor only from about 250 A | U2 turns all FETs off by itself and pulls nFAULT low, U1's timer stops. **The latch does not set** | firmware over SPI, or an ENABLE pulse. **Without firmware's settings (after a U2 reset) it retries by itself** |
| 6 | U7 short-circuit: RS1, RISCP | 35-45 A from the supply | PD pulls the gates of Q7 and Q8 to their source: input open, both directions. The bridge is not told | see the finding below |
| 7 | U7 overcurrent: RIWRN, CTMR, RTMR | about 22 A for about 5 ms | as 6 | see the finding below |
| 8 | U7 temperature: QT | 150 C at QT | as 6 | EN low or supply off. INP does not release it |
| 9 | Overvoltage: UOV, REN1-3, DZE | VBUS48 above 60.1-63.3 V | EN/UVLO drops to about 0.63 V, input opens. RBY still charges VM slowly, DVM, DVM2 and the follower hold | **by itself, at once, because it has no hysteresis (open).** It may also release number 8: 0.63 V lies inside the 0.3-0.9 V band where U7 shuts down. **The bridge has its own trip, number 15** |
| 10 | Plug-in: RBY, DZI, RI1, RI2, DCI | VM below 17-23 V | Q7 and Q8 stay off, or go off. RBY alone feeds VM, at most 1.7 W into a short. U6 stays off, so no logic runs: it can start only once INP is above 2.04 V, and Q7 is on from 2.0 V at the latest (`start.ts`) | by itself when VM passes 18-24 V |
| 11 | Bus clamps DVM, DVM2, DBUS | above about 60 V | conduct. Nothing is switched | by itself. A clamp that fails shorted or open: see below |
| 12 | Follower QF, DZF, DZFG | VM above about 60 V | VF stays below 60 V, the rest drops across QF | by itself |
| 13 | 3.3 V missing | U5, U6 or VF gone | U1 stops, ENABLE falls through R3, U2 sleeps, FETs off through U2's internal resistors | back into the tripped state, see below |
| 14 | Motor sensor wires: RW1-5, DW1, DW2 | winding touches a sensor wire | current limited to about 5 mA on the signal wire (10k) and 30 mA on the ground wire (2.0k) | by itself; the bridge does not trip |
| 15 | Bridge overvoltage: R6-R8, ROV1, ROV2, UC4 | VM above 60.5-62.6 V, seen after about 20 us | as 1. The bridge stops feeding braking energy into VM. **No firmware needed** | as 1, once VM is below the level |

## A bus clamp fails (DVM, DVM2, and DVM3 once it is drawn)

**Shorted.** That is a short on VM.

- **The supply side switches off:** U7 opens Q7 and Q8 at 35-45 A (6), or after about 5 ms above 22 A (7). VM falls to zero, INP goes low, and Q7 stays off as long as the fault is below about 1.15k (10). Only RBY still feeds it, at most 1.7 W.
- **It cannot be armed again while the short is there:** U6 needs VM, so U1, U2 and the latch have no supply. With USB plugged in U1 runs, but U2 has no supply and firmware does not arm below 36 V.
- **Not covered, a part that is only half shorted:** below 22 A neither 6 nor 7 acts. That is the known order blocker (number 8, QT, up to about 1 kW). **So QT's place must also cover all three clamps;** to be settled in the layout.
- **Not switched off by anything on the board: a motor that is still turning.** It drives its short-circuit current through the FETs' body diodes into the short until it stops. The joint brakes hard meanwhile. The capacitors also empty into the short first. Accepted as something the board cannot prevent (audit), so the burn test has to cover it: bench test 21.
- **If the short burns itself open,** VM comes back and U7 releases (see the finding below). The board then starts tripped and can be armed with one clamp missing. After U7's latch is drawn it stays off until 48 V is taken away.

**Open.** Nothing on the board shows it, and with a third clamp nothing has to: one missing then leaves two. Decided by audit, 2026-12-22:

- **A third clamp, DVM3, in parallel. Not drawn yet,** it waits for the bridge run. Limits for three, two and one working clamp: `../PHASE-SENSING.md`, last section.
- **No measuring circuit.** It would add about 1 V to every peak, needs three pins where one is free, and brings its own faults.
- **No mark in firmware and no lock.** It would have locked every drive after each emergency stop. The 48 V cut stays immediate and waits for nothing.
- **A record instead, kept outside the drive:** one drive goes silent while others on the same supply keep running. In an emergency stop all go silent together, so nothing is recorded. It locks nothing. nerv keeps it (agreed 2026-12-22, not programmed): one drive misses its messages for 100 ms while another on the same port still answers. The drive sends its status every 10 ms. It means "check this drive", because a broken CAN wire looks the same.
- **What the record cannot show:** a drive alone on its port, and a short that trips the whole port, because then all its drives go silent together. nerv stores the port's trip instead, without knowing the drive. What happens then: "A port has cut off" below.
- **Two missing** is accepted as two faults, as long as nothing burns.

**A clamp can open without shorting first.** [Vishay's note on failed clamps](https://www.vishay.com/docs/88440/failurem.pdf) says most short first, but a large, short pulse can blow the chip apart and open it at once. A shorted one can also burn open afterwards. The drive may keep running after either. The three clamps cover that, so the record above is only a hint, **and the service test is what counts** (audit).

**At assembly the clamps are fitted by hand, not by the board maker.** On the board they sit in parallel, and a meter only ever sees the lowest one.

1. Take the clamps of one board from at least two production lots (audit). Write the lots down.
2. Each part loose: 1 mA in the blocking direction, 60.0 to 66.3 V at 25 C. Write the values down.
3. Solder them. Then measure from each part's own metal leads, not from the pads, to VM and to GND: below 10 mOhm, four-wire. This finds a cracked joint, not a chip that is open inside.
4. Test each clamp on the board, see below. Write the values down.

**Service: every 100 operating hours or 6 months,** whichever comes first (audit's judgement, to be changed once there are measurements). Steps 3 and 4 again.

**After an event all three are replaced, not measured:** U7 cut off for overcurrent, or a drive went silent on its own.

**A port has cut off** (audit, 2026-12-22). nerv keeps it off, also after a restart, until a person confirms:

1. Unpowered, measure every torc drive on that port from VM to GND. This finds only a full short. A half-shorted clamp stays the open order blocker.
2. A shorted drive gets three new clamps. If it is still shorted with them removed, a transistor is broken and the drive is replaced.
3. **Then test each clamp (steps 3 and 4 above, or the fallback) on every torc drive on that port, also when a shorted one was found.** The surge that broke one clamp went through the others too.

**Silent only because of a watchdog restart: the clamps stay, if all of this holds** (audit). Otherwise it is an event:

- The watchdog is the only reset cause. A power-up or brown-out flag next to it makes it an event (U1 has one flag for both). The reset pin's flag does not count, because U1 passes its own resets on to that pin. No report, or 0, means unknown, and that is an event.
- **U1's brown-out level is set to the highest (BOR level 4), and firmware reads it back at every start.** If it is not set, the drive reports the cause as "not known". As delivered it only reacts below about 1.7 V, so a dip of V3 to 2 V would look like a clean watchdog restart.
  - It resets at 2.76 to 2.86 V falling and lets go at 2.85 to 2.95 V rising ([ST's sheet](https://www.st.com/resource/en/datasheet/stm32g431cb.pdf), table 19).
  - V3 in normal use is at least about 3.2 V (C): U5 gives 3.25 V at the bottom of its range ([TI's sheet](https://www.ti.com/lit/gpn/tlv757p)), less about 10 mV at 150 mA and 50 mV allowed for ripple and load steps (E). That leaves about 0.3 V.
  - Not measured. Fast dips while the bridge switches show only on the bench: the long run in `../PHASE-SENSING.md` allows no dip below 3.0 V and no reset, **and has to run with this level set.**
- **The port did not trip, and nerv saw no more than 20 A on it.** nerv must have sampled without a break from the drive's last normal message to its first one after the restart, and it keeps the highest current of that time. If it was not sampling, that is "not known" and an event. Voltage is not needed (audit).
- **U7 stays off after it has tripped.** That needs its latch, which is drawn after the bridge run. Not true today.
- **The drive does not report "input switch open", and could really tell** (audit, 2026-12-22). U1 compares the supply (PA2) with VM (PA4), no new part. "Input switch open" is always an event, whatever the reset cause says, and the drive does not switch its bridge on.
  - **Why it is needed:** with U7 off, RBY still gives up to 0.29 W at 48 V and 0.43 W at 58.8 V. The electronics need very roughly 0.3 W with U1 in reset and 0.5 W while it listens (E). So at a full battery VM may settle, at about 45 V for example, and never reach the brown-out.
  - **Limit 2 V,** the one firmware already uses. Calculated at 58.8 V: the two readings can differ by about 1.0 V with U7 on (dividers 0.65 V at 0.1 %, 25 ppm and 75 K; converter 0.3 V; pin leakage 0.07 V; the reference is shared and cancels). With U7 off the smallest real difference after 1 s is 3.4 V, at only 0.1 W, so at least about 2.4 V as read.
  - **Only valid with the motor standing still, over at least 0.2 s of readings that agree,** at the end of the listening time. A motor turned from outside can lift VM through the bridge. Motor turning, VM clearly above the supply, or an impossible reading: "not known", and that is an event.
  - **The first report after a restart decides, and nerv stores it.** "Not known" there stays an event, even if a later report says "closed". Every restart begins at "not known". While the motor turns in normal use the last answer stays, so a later "closed" proves nothing about that moment. Format: firmware's `REPORTS.md` (draft PR #24).
  - The comparison pauses while the start test drives PA4, and until PA4 has settled.
  - **Bench test:** electronics at their lowest consumption, U7 tripped at the lowest and at the highest supply voltage: each run ends in "input switch open" or a power-up flag. U7 off and the motor turned by hand during a restart: the first report says "not known" or "open", never "closed". U7 on, highest supply voltage, normal load: never "open".
- No USB plugged in. It keeps U1 supplied when VM is gone. The board cannot tell, so a person has to check.
- **Not a bench build of the firmware.** Those do not listen before their first report, so it can go out before a failing supply shows. On the bench every restart nobody ordered is an event.
- It is the first one on this drive since its last service. **After a second one the drive is out until the cause is found.** That is about the firmware, not the clamps.

**Not usable yet:** the present firmware reports "watchdog" whenever that flag is set, even with a brown-out flag next to it. The format for all causes is planned (draft PR #24), not built. Until that, nerv's sampling, the comparison in the report, U7's latch and its bench test exist, every such restart is an event. Firmware also stops itself through the watchdog on purpose, after an internal error or when its clock fails; that looks the same and counts the same. This decides only about the clamps, not what the robot does while a drive is silent.

**Two gaps nobody sees, accepted by audit:** a clamp that shorts for less than about 0.15 ms without tripping anything, and one that shorts only partly, below 20 A, and then burns open. Two clamps are left, and the next service test finds it. A clamp that **stays** half-shorted is still the order blocker.

### Testing each clamp on the board (accepted by audit with its fallback, not tried)

A good clamp conducts a little when VM is slightly below GND, and much more when it is warm. A clamp that is open inside does neither. No extra part is needed.

1. Supply and all cables off, VM discharged to 0 V.
2. Bench supply between GND (plus) and VM (minus), **at most 0.25 V, limited in the supply by voltage and by current,** and measured at U2's pins. Its VDRAIN pin allows no more than 0.3 V below GND, so there is little room. No ordinary diode tester, it goes higher.
3. Read the current once it is steady. Then warm one clamp by about 20 C, read again, let it cool, and do the next.
4. The current must rise clearly for each clamp. One that changes little is suspect: replace all three. The bridge FETs conduct a little backwards too, and the heat reaches them. **So the zero is the change seen when the place of a missing clamp is warmed,** not no change at all. Bench test 22 measures it.

- **Not known yet:** how large the current is, how much the other parts on VM add, and how much a warmed clamp heats its neighbours. Bench test 22 decides whether this works.
- **It counts as working** (audit) when, on at least 3 boards or sets of parts and for each of the three places, the weakest good clamp shows at least 3 times the change of an open one.
- **If it does not work:** take the clamps off at service and measure them loose, or fit new ones. Vishay also says an open clamp has to be taken out of the circuit to be sure. Taking them off every 100 hours wears out the pads, so audit then looks at the interval again.

## Bridge overvoltage (15): what if a part of it fails

Added because number 9 opens the input while the motor may still be braking into VM. Firmware stops at 58.1 and 58.8 V, but not if it hangs.

- **Processor hung:** the comparator and the latch do not need it. R6-R8 are shared with its PA4 pin, which only listens. A hung processor does not change that.
- **Processor or 3.3 V without power:** the bridge is off already. ENABLE and all gate inputs fall to 0 V through resistors.
- **UC4 alone without supply:** TI does not say what its outputs do; most likely they stay open. Then 4 and 15 are missing, and the bridge **keeps running** on the other protections. If they pull low, the motor stops.
- **Output stuck low:** tripped, cannot be released. The motor stays off.
- **Output stuck open:** the bridge keeps running without this trip until the next start test.
- **R6 or R7 open, C14 shorted:** the reading falls to 0 V, trip 15 is blind. Firmware sees undervoltage and stops. **R8 open:** trips at once.
- **One hole left:** faulty firmware that switches PA4 to an output and drives it low. So after the start test firmware locks that pin's setting (the chip has a lock that holds until reset).

### Start test, bridge off, once after every restart of U1 (for firmware)

| Step | Must happen | Otherwise |
|---|---|---|
| 1. ENABLE low, wait 2 ms until U2 sleeps. Try to release the latch | **it stays tripped** (LATn low): UC4 reads the sleeping amplifiers as a trip | UC4 has no supply, or its outputs are open: do not start |
| 2. ENABLE high, wait for U2, release the latch. Then the six phase steps, the two sum steps and the three freeze steps, see below | LATn goes high; **low in each of the eleven steps** | a comparator is stuck low, **or a real fault is there**, such as overvoltage: report "still tripped", do not start |
| 3. PA4 as output, high for 10 us (3.3 V stands for 82 V) | **LATn goes low** | trip 15 is dead: do not start |
| 4. PA4 back to analog, wait 0.2 ms, lock the pins **and read the lock back**, release the latch. All this before the bridge is enabled for the first time. **If a trip was remembered from before the restart, release only on the clear command** | LATn goes high, voltage reading is normal | do not start |

Read LATn (PC13), not nFAULT: U2 can pull nFAULT low as well. Every failed step blocks the drive, and CAN names the step. A failure while running is noticed only at the next test.

- **After a cleared fault without a restart** U2 is woken again, and only step 1 and the plain release from step 2 are repeated. **All steps that drive a pin need unlocked pins,** so they run only after a restart of U1. A cleared fault therefore does not count as a passed start test.
- **The lock** works once for all of port A and once for port B. Firmware locks the current inputs PA0-PA3, PA4 and PA8-PA10, then PB0, PB5, PB6, PB10, ENABLE and PB13-PB15.
- **What the lock does not stop:** PA4 is also the output of DAC1, which can drive it even while locked as analog. Firmware never uses DAC1 and leaves its clock off. A reset of port A inside U1 removes the lock too. So it takes two mistakes instead of one.

### What the start test does not prove

It shows that a trip is alive, nothing more. **"Start test passed" does not mean everything works.** Tests are those in `../PHASE-SENSING.md`.

| | Not proven | Bench test |
|---|---|---|
| 1 | **The exact levels.** It only shows that the trips react. The sum test, for example, uses a signal worth about 41 A, and the trip is at 8 A | phase 4, sum 15, low side 6, overvoltage 17 |
| 2 | **That all three low-side channels work.** They share one output, so it shows only that at least one does | 6, each leg by itself |
| 3 | **The input switch U7 and its trips** | 9 trips it once, 18 measures its levels |
| 4 | **U2's own FET monitor** | 9 for a real trip, 10 for false trips |
| 5 | **A real freeze while the motor runs, with the processor halted.** The start test shows each freeze channel and its time, but with the bridge off | 9 |

What dies later stays hidden until the next start test. The levels are measured on the bench once, not on every board.

**How the phase and sum channels are tested (drawn 2026-12-22, agreed with firmware, not built):** ROA-ROC are 1k, COA-COC 220 pF, and the sum resistors RS2-RS4 sit on the amplifier side. After step 2, before the ADC and control loop start, U1 drives PA0, PA1 and PB0 one at a time to 3.3 V and to 0 V for 10 us, against at most 1.7 mA from the amplifier. Each time LATn must go low, then the latch is released again. **Then the sum:** PB10 high for 10 us, LATn low, release; PB10 low for 10 us, LATn low, release. It moves SUM by 0.41 V through RST. PB10 goes back to analog and is locked with port B. If a step fails, the drive does not start, and CAN names the step. A pin driven by mistake trips instead of blinding. Cost: 0.22 us more delay to the trip, about 0.3 A more at turn-off. **To be simulated:** how far the ADC's sampling charge moves the comparator inputs (firmware estimates 20 mV).

**How the freeze detector is tested (approved by the coordinator 2026-12-22, no new part, not built):** its timers hang on AH, BH and CH, which U1 drives itself. After the sum steps and before the lock:
1. U2 awake. Set COAST in its Driver Control register (bit 2: all FETs off) and read it back. All three low-side inputs stay low.
2. Latch released, AH, BH and CH low for at least 0.5 ms, so that the timer capacitors are empty.
3. All inputs still low: wait 150 us. **LATn must stay high.** Otherwise COAST itself causes a trip that could be taken for the freeze trip: do not start.
4. AH high as a plain output. **LATn must go low after 55 to 73 us.** Then AH low, release the latch. The same for BH, then CH.
5. Clear COAST and read it back. Then AH, BH and CH go back to the timer and are locked.

- **Rule (coordinator): reading COAST back is part of the protection,** after setting it and after clearing it. It must not be optimised away. If a read-back is wrong, no high-side signal goes high and the drive does not start.
- **No trip, or a time outside the window: no start,** and CAN names the phase. The window is calculated (`freeze.ts`): 63 us nominal, 56.7 to 71.2 us with every tolerance the wrong way, -10 to 125 C. Firmware adds its own reading delay. Not measured.
- **If COAST did not work:** one high side would turn on for about 63 us, with all low sides off. That only lifts the motor to VM. Current flows only if a motor wire touches ground, and then the phase trip cuts it off.
- **Not in the data sheet:** whether U2's current amplifiers keep working with COAST set. If not, UC4 holds the trip and the drive does not start: safe, but the test would have to change. Bench test 16.
- **Not shown:** an open discharge diode DTA-DTC. Then the timer starts from a part-charged capacitor and trips too early while running: the motor stops, the protection is not lost.
- If the simulation shows that UC3 is not needed and it goes, these steps go too.

**Firmware's own sum check, planned, not built:** firmware adds up the three measured currents and turns the bridge off after three bad periods in a row, about 125 us. It does not work if the processor hangs. Its limit is set on the bench.

**Rule (coordinator, 2026-12-22): without this start test, no motor runs on this board outside the bench.** As long as firmware does not have it, trips 4 and 15 count as unproven, because a dead one looks exactly like a working one.
- It counts as built only when test 14 in `../PHASE-SENSING.md` is passed: UC4 made dead on purpose, and the board refuses to start.
- Every firmware version that goes on a robot must contain it. A version without it is for the bench only.

### Repeating the start test: the drive asks, the robot decides

Principle from the coordinator, 2026-12-22. **The drive never restarts, disarms or weakens itself because time has passed.** A restart leaves a motor without control for a moment, so it must not happen while walking, with an arm raised, or while anything is held.

| Time since the last passed test | Drive | Robot |
|---|---|---|
| every ordinary power-up | runs the test | |
| over 24 h | keeps running normally, reports **"start test due"** over CAN | restarts it when that is safe and shown to be safe, see below. If that state does not come by itself, the robot brings it about: it finishes what it is doing, sits down and asks |
| over 48 h (proposal) | keeps running normally, reports **"trips unproven"** | **shows it on the panel with the joint's name for as long as it applies,** and in whatever people check before a test session. A log entry alone does not count. Finishes safely, sits down, and starts nothing new until the test is passed |

- **A drive that does not report counts as unknown, not as fine.**
- **A restart only in a state where losing the joint position is harmless, and the robot proves that state first instead of assuming it:** resting, no arm up, nothing in the hand, this joint carries no load, drive disabled, joint still. If it cannot be shown, no restart.
- **Who proves what:** the robot measures posture, tilt, standstill and motors off. **A person confirms the rest:** nothing in the hand, nobody close, nothing overhead, arms really resting. A sensor's guess is not to replace that later.
- **One restart command names exactly one drive.** There is no command for all. Switching a whole port is only for a drive that no longer answers.
- **Required before any session with torc drives, both still to be built:** the head names the joint that reports "trips unproven" or "turn count unknown", because the robot's panel can show codes but no names. And the check before a session shows it too.
- A drive that stays off after a failed test counts as a lost motor until a person has looked at it.
- The drive takes the restart command only while disabled, with the bridge off and the shaft standing still. It cannot see load or arms; that proof is the robot's job. Afterwards it is disabled and needs a new enable command.
- The robot is the only one that triggers the restart. A refused or missed request changes nothing in the drive except the message.
- "Unproven" stays until a test is passed. Nobody can click it away.
- If the test then fails, the drive stays off and names the step that failed. That is why the robot must already be sitting.
- "Passed" does not cover the list "What the start test does not prove".
- The time counts from the last passed test. A restart for another reason runs the test too and starts the count again.
- Two separate status bits, "start test due" and "trips unproven". 24 and 48 h are agreed with firmware and the robot's side. The time counts from the last test that really ran and passed.

**What every restart loses, planned or not, also a plain power loss:**
1. **The joint position.** The encoder sits on the motor shaft and knows the angle within one motor turn, not how many turns were made. So a sensor at the joint's output is planned in, see the next section. After every restart the drive reports "turn count unknown" until the count is known. **As long as it is unknown, the robot does not move that joint under power.**
2. **How hot the motor was.** The drive would allow the full peak again. Today: wait until the motor has cooled. Later: only holding current after every restart until the winding sensor shows it is cool enough. The winding sensor is then required for full current.

## Joint output sensor (decided by the coordinator 2026-12-22, drawn, not built)

- **Design (coordinator, 2026-12-22): magnets directly on the output, read from the side by an MA702** on its own small board in the motor. Nothing is measured yet. Reads the angle in 16 clocks, at any slow clock, 30 mT or more needed, ready 12 ms after power-up ([MPS sheet Rev 1.2](https://img.quarktwin.com/product/pdf/0a51625492e6524c32f518c8949d5276.pdf)). **No checksum.**
- **Its own four wires:** PB3 clock, PB4 data out of the sensor, PC14 chip select, PC15 data into the sensor. PC14 and PC15 may only be switched slowly: 2 MHz, 30 pF, 3 mA together with PC13 (ST). Not the motor encoder's bus: a damaged cable cannot take the motor encoder down.
- **Stock magnets only (Cam, 2026-12-22).** Calculated with stock magnets, not measured. If the measurement fails, the sensor changes again.
- **The sensor board must carry a Schmitt buffer for the three lines going to the chip** (SN74LVC3G17 or like). The MA702 has built-in resistors at its inputs, 43 to 97k. Behind 22k a high would be 2.2 V at worst where it needs 2.5 V, and a low on chip select 1.1 V where it needs 0.8. The buffer has no such resistors and accepts the slow edges. **On the buffer's side three resistors hold the lines at rest while U1 restarts:** 100k from chip select to 3.3 V, 100k from clock and from data in to ground. Checked against the 22k: a high is 2.6 V where the buffer needs 1.9, a low is 0.6 V where it needs 0.84. So noise cannot look like a command. In normal operation firmware only reads; settings are written by a bench build only.
- **The sensor board needs its own 3.3 V low-drop regulator.** About 3.35 to 3.7 V arrive there, the MA702 allows 3.0 to 3.6.
- **Firmware must leave U1's pull-up and pull-down on PB4 off while reading.** Against 22k, U1's pull-up (25 to 55k) would hold a low at 0.9 to 1.5 V, and U1 needs less than 1.0 V.
- **Any of its wires may touch a phase lead.** Signals: 22k each and UJ, 2.6 mA at 60 V. Supply: DJ blocks 60 V, RJ limits a short to ground to 90 mA. **The ground wire has no limit:** a phase lead touching it is a motor short and trips number 1.
- **60 V on all four signal wires and on the winding sensor's wire** pushes about 18 mA into 3.3 V. Both cables leave the motor through the same channel, so this counts as one fault. RV3 (220 ohm) and the dividers take it without counting on any chip: V3 stays at or below 3.42 V, 3.59 V with 63 V on the wires (C, tolerances the wrong way; U1 allows 3.6 V). Without the winding wire it is 2.1 V, so the running supply is not lifted. RV3 costs 15 mA and 50 mW all the time; U5 and U6 have room for that. **An open RV3 shows nowhere in operation,** so it is measured on every new board and at every service: bench test 20 (audit).
- **torc off and a wire at 60 V:** V3 is then fed through the wires alone: 0.5 V with one sensor wire, 1.1 V with two, 2.1 V with four, 1.4 V with the winding sensor's wire, about 3.4 V with all five. **The bridge stays off:** ENABLE rests low through R3, U2 sleeps, and UC4 reads that as a trip once it has supply. U1 may be half awake, but releasing the latch needs its full sequence. Reasoned from the circuit, to be shown by bench test 19.
- **Read slowly, at start and when firmware checks a joint standing still.** It does not run on USB power alone; then the position is unknown.
- **Before the first reading firmware must set `UCPD1_DBDIS`** (audit). After a reset PB4 has a pull-down for USB-C that switches on whenever PA10 is high, and PB6 has the same with PA9. Both are bridge outputs.
- **Missing or broken:** a dead line at 0 or 1 looks like a real angle. So before and after the angle firmware reads a register with a known value and the "field too low" flag. The position counts only if **all** of these hold: both register readings right, field flag clear, several angles agree, motor encoder unchanged before and after, and the best fit is within firmware's limit. Any doubt means "turn count unknown".
- **Rule (coordinator, 2026-12-22): if the sensor's drive can slip or jump teeth, a person confirms that joint's position at every start.** A jump can look like a perfect fit with the joint wrong by one or more motor turns, so no limit on the fit catches it. The resting-pose check does not count as a replacement unless someone has shown for that joint that it catches one wrong motor turn. Firmware's comparison while powered does not replace the person either: it cannot see a jump with the power off.
- **The aim is a sensor that cannot slip:** its magnet directly on the output, locked by shape against turning at **both** joints, magnet to holder and holder to output. Glue alone does not count. Someone must be able to check the lock after assembly and in service. The present design does this with a slot in the ring over a steel pin, visible from outside. Not built.
- **The robot's resting pose is a cross-check, not a source.** Both must agree at start. If not, that is reported, never averaged, and "turn count unknown" stays set.
- **Total error allowed:** half a motor turn at the joint; planned is at most a quarter of that, mounting and gear play included. **Firmware accepts a fit only up to about half the limit,** because just beyond the limit a wrong turn count can look like a good fit. To be confirmed by measuring the real error on the first joint.
- The joint's range must stay under 360 degrees.

## Latch reset: the motor stays off unless firmware acts

- **Every power-up and every wake-up of U2 ends tripped.** RSLA-C pull the three inputs to 0 V while U2 sleeps. The data sheet does not say what a sleeping amplifier output does, so the resistors are needed.
- **Release takes two pins:** TRIP_ARM (PB5) high, then a rising edge on TRIP_CLK (PB6). Both rest low through 10k. **If firmware never does this, the gates stay off and nFAULT stays low.**
- **It cannot release a fault that is still there:** TRIPn acts on the latch's clear input, which wins.
- **It cannot happen by accident:** a restart of U1, an ENABLE pulse or one stray pin does nothing. What is left is firmware running the full sequence on purpose. Firmware must allow it only with the bridge off, and after a real trip only on a command from outside.
- **Changed from the first version of this schematic.** There, ENABLE low released the latch. A pulse on it after a real trip would have released the trip, and while ENABLE was low the gates were not blocked by the latch at all.

## Finding: the input switch does not stay off (C)

- U7's cut-offs 6 and 7 are called "latches off" in `../DESIGN-BASIS.md`. **That is only true while VM stays up.** Toggling INP releases U7's latch, and INP comes from VM. After a cut-off VM collapses, INP goes low, RBY charges VM again, INP goes high, and Q7 closes again, after roughly half a second (E).
- **A fault that is there all the time stays off:** anything below about 1.15k from VM to ground keeps INP low.
- **A fault that needs voltage or running logic comes back** and is tried again each time. U1 restarts each time too, so the bridge stays off until the drive is armed again.
- **Decided 2026-12-22: it stays off, and only taking the 48 V away releases it.** No release pin, no extra wire: with the input open U1 has no power, so a command could not reach it. Drawn after the simulation of the present circuit.

### What the new latch has to do

1. After cut-off 6, 7 or 8 the input stays open **for as long as 48 V is there.** Nothing on the board releases it, and no CAN message.
2. It holds through short dips. Proposal: keeps its state above 12 V, and for at least 0.1 s below that. Final values from the simulated dips.
3. It is surely cleared once VBUS48 has fallen below 5 V.
4. A normal plug-in and bus dips from a neighbour that starts or brakes do not trip it.
5. **Cause:** the robot sees only a silent drive, and that is enough: "drive gone, input switch probably open". Two test pads on the latch side show overcurrent or temperature to a person with a meter, if that costs no more than a few small parts. No pins on U1.

### For the robot's power board: how to release it

**Provisional off time: at least 45 s, and the port must measure below 5 V before it goes on again** (C, not measured; to be confirmed once the latch is drawn).
- Worst case is one drive alone on the port: its 26 capacitors empty only through about 38k. That takes about 28 s to 5 V.
- Capacitors on the port's own side come on top. With 1 mF there it would take about 2 minutes. So the voltage counts, not the time alone. If the port cannot measure it, the time has to be set for its own capacitors.
- The robot side confirmed this order of size (calculated there): 1 mF through its own discharge resistors takes about 95 s from 57.6 to 5 V. **On a port that cannot measure its output, a person measures it.** The 45 s are only the minimum.
- A motor that is turned by hand or by a falling leg keeps the bus up.

**The port feeds several motors, and all of them lose power.** So, in this order:
1. **A person decides and starts it.** The power board never does this by itself, also not after a timeout or a restart.
2. The robot sits or hangs in its support, and a person confirms that. Nobody has hands in the joints.
3. All drives on this port are disabled over CAN and standing still. The silent one cannot answer; that is expected.
4. Port off. Wait until it is below 5 V and the time above has passed.
5. Port on. Every drive on it starts disabled and stays so until it gets a new enable command from a person's action. Angle and position are checked again first.
6. **If the same drive goes silent again: leave the port off and inspect the board.** No third try.

## Footprints of U1, U3, Y1 and L1

Drawn from the makers' drawings by `footprints.ts` into `Muni.pretty`, all with names starting `A30_`. Not checked by anyone else yet.

| Part | Drawing | Land, mm |
|---|---|---|
| U1 | ST DS12589 Rev 6, figure 50 | 1.20 x 0.30, pitch 0.50, 7.30 between rows. The old board used KiCad's generic land, 1.475 long |
| U3 | MagnTek MT6826S section 14, MT6835 section 13, same dimensions | **no land given by the maker.** 1.45 x 0.40, 4.25 between rows, 0.30 beyond the lead at both ends. Sensor in the package centre, +/-0.05 |
| Y1 | SCTF 3C series, "Solder pad layout" | 1.2 x 0.95, centres 2.2 x 1.75, pin 1 bottom left |
| L1 | cjiang FNR series, recommended land | 1.1 x 3.7, 1.9 between |

The lands for U1 and U3 in the old source are turned by 180 and 90 degrees. The new ones are not.

## Not covered, as before

Hard shorts at the bridge, resistive faults below about 20 A, phase to ground before the phase sensor (only U2's high-side FET monitor), a failed Q7 or Q8. See `../PHASE-SENSING.md` section 1 and the open items in `../DESIGN-BASIS.md`.

## KiCad's electrical check (10.0.9, all severities)

Repeated after the latest changes: 356 messages, no new kind; the added ones are one per part and the open pads. KiCad's own netlist has the same 819 connections as `netlist.csv`.

| Count | Message | Verdict |
|---|---|---|
| 304 | symbol library `vcad` not configured | one per part. The symbols are inside the schematic file |
| 44 | footprint not found | 23 `OPEN:` on purpose; 21 are KiCad standard footprints my scratch setup did not list, checked separately. Four more were missing for real at first (U1, U3, Y1, L1) and are drawn now, see below |
| 7 | power input not driven: U2.3, U2.4, U4.3, U5.1, U7.20, D6.2, D6.4 | no fault. These rails arrive through a FET, a diode, a coil or a pad, which KiCad does not count as a source. Traced by hand |
| 1 | tri-state and open-collector joined: MISO | intended: U2 and U3 share MISO, each has its own chip select, R2 pulls up |

KiCad also warns that names such as `IN+` have no number. Harmless for the check; it matters only if someone renumbers in KiCad.

**Second source for pin tables:** U1, U4, U5, UPA-C, ULAT, D5, QT and QNF match KiCad's own symbols pin for pin. No KiCad symbol was found for U2, U6, U7, UC1-4, UOV, UG1-2, QF, U3. Those rest on my reading of the data sheets.
