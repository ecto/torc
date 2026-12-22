# First power-up of a torc A27

DRAFT, on paper only. No step has been done. Written for the 30 A design in
`hardware/A27/DESIGN-BASIS.md` (branch `hardware/torc-a27`), before its netlist
exists. Values marked (P) are planned and must be checked against the final board.
Do not use this for the A25, A26 or older A27 files: `hardware/DO-NOT-ORDER.md`.

The order goes from least energy to most. **Finish a step, write the numbers down,
then go on.** If a reading is outside its range, stop and explain it first. Do
not raise a limit to get past a step.

## Setup

- Bench supply with adjustable voltage and current limit, output floating. Set
  the limit before connecting, and switch at the supply, not at the plug.
- **A bench supply does not take energy back.** Until step 8, nothing on the
  bench may push energy into the bus.
- Oscilloscope with a differential probe for anything not referred to ground. A
  grounded clip on a phase or a high-side gate shorts the board.
- No USB between board and computer while the bus is live. Debug probe and CAN
  adapter isolated.
- 0.1 % voltmeter, current clamp for DC, thermocouple, CAN adapter (1 Mbit/s).
- Emergency stop: a switch that cuts the supply. Firmware does not count as one.

**Before each step,** set this and have this ready. The switch is the one that cuts
the supply: always within reach, tried once before the step.

| Step | Supply limit | Have ready |
|---|---|---|
| 1 | no supply | magnifier, meter |
| 2 | probe only, 3.3 V, 100 mA | bus and USB unplugged |
| 3 | 0.2 A | switch, eye protection, thermometer |
| 4 | 0.2 A | switch, eye protection, no motor connected |
| 5 | 0.3 A | switch, eye protection, cover, second person |
| 6 | 0.3 A for the first test, then 1 A, 2 A from 10 A phase current, 5 A from 20 A | the same, inductors on a surface that does not burn, fire extinguisher |
| 7 | 1 A | the same, **motor clamped, nothing on the shaft**, hair and sleeves away |
| 8 | 2 A, raised only as far as the test needs | the same, brake chopper tested on its own, rotating parts covered |
| 9 | 5 A | the same as 6 or 7, thermocouples fixed, never leave it alone |

The limits for steps 6 to 9 are estimates. If one is reached, find out why before
raising it.

## 1. No power

| Check | Expect |
|---|---|
| Parts and orientation against the placement drawing | U1, U2, U7, Q1-Q8, D6, both clamps right way round |
| VBUS48, VM, VGLS (about 11 V), 5 V, 3.3 V to ground, both polarities | no short |
| Each phase to VM and to ground, diode test | one diode drop one way, open the other. All three alike |
| Each gate to its source | no short, all six alike |

## 2. Processor only

Power 3.3 V from the debug probe, at most 100 mA. Nothing else is connected: **never
the probe's supply together with the bus or USB.** Only on a board with the diode
from 3.3 V to U5's input (P).

1. Read the chip's identity.
2. Program and read back the option bytes: nSWBOOT0 = 0, nBOOT0 = 1.
3. Flash the build without a motor. It never starts the bridge timer.
4. Read back: ENABLE low, all six gate inputs low.

The LED stays dark or glows faintly.

## 3. First bus voltage

No motor, build without a motor, supply limit 0.2 A.

1. 12 V. The input switch stays open. VM charges through 2.2 kΩ (P).
2. Raise slowly. The input closes at 18-24 V and opens again at 17-23 V going
   down (P). Note both.
3. At 26 V: measure 5 V and 3.3 V. LED blinks yellow about once a second. Note
   the supply current.
4. 36 V, 48 V, 50.4 V. Feel for heat with a thermometer, not with a finger.
5. Plug in at 26 V, then 36 V, then 50.4 V, with the real cable. Scope VBUS48 and
   VM. Stop if VBUS48 passes 64 V (the input clamps start there).
6. Scope all six gates during plug-in and unplugging: none may rise.

## 4. Sensors, bridge off

Build with `example-motor`, **no motor connected**. Send no enable. Read the CAN
status frame.

| Check | Expect |
|---|---|
| Bus reading at 26, 36, 48, 50.4 V against the meter | within 2.4 %. Note the factor at 48 V: it becomes the board's calibration. With it, within 1.4 % |
| Battery-side reading | within 2 V of the bus |
| Temperature against the thermocouple | within 5 °C, also after warming with a hot-air tool |
| Turn the magnet by hand, both ways | angle moves smoothly, no CRC errors. Note the direction |
| Self-check bits | all set, state "ready" |
| Current zero | within 80 counts on each phase |
| Interrupt length in frame 0x300 | below 3333 cycles, note it |

**Then every fault that needs no current.** Each must show its own fault bit, keep
ENABLE low and turn the LED steady yellow:

- pull nFAULT low through 1 kΩ
- unplug the encoder
- supply below and above the voltage limits (use a build with lowered upper
  limits, so that the bus never has to go above 52 V)
- warm the temperature sensor past its limit, open and short it
- hold the 25 MHz clock: bridge off and CAN silent
- halt the main loop with the debugger's help: watchdog resets in about 8 ms

## 5. Bridge on, nothing connected

26 V (needs the bench limits, see the end), then 48 V. Supply limit 0.3 A.
Command 0 A, enable.

1. All six gates: level, ringing, **dead time at least 0.2 µs in both
   directions**, no overlap. Measure from one gate falling below 2 V to the other
   rising above 2 V. Expect 0.25 to 0.35 µs of the 0.5 µs set, because a gate needs
   up to 0.36 µs to discharge (P).
2. Supply current against step 3. A jump means that two FETs conduct together.
3. Stop the commands: bridge off after 0.1 s, fault shown.
4. Pull nFAULT low while running: time from pin to all gates low.
5. Force the freeze detector (P): hold one high-side input high at 26 V. The
   latch must trip within 45-71 µs. Clear it with ENABLE low.

## 6. Current into inductors

Three equal power inductors in star, about 200 µH, that do not saturate below 45 A.
Not a motor: nothing can turn, and nothing can feed energy back for long. Set
their resistance and inductance as the motor, with a very small flux.

1. 26 V, 1 A. Compare all three phases with the clamp: sign, order, size. **A
   wrong sign makes the loop run away**, so start with the supply at 0.3 A and
   the software trip at 3 A.
2. Rotate the magnet by hand by a quarter electrical turn at a time: the current
   moves between the phases as it should.
3. 2, 5, 10, 15 A at 48 V. Error within 5 % + 0.5 A. Watch the temperature.
4. Current step: rise time and overshoot against the simulation. Look at the
   amplifier outputs at the sampling point: settled?
5. Move the software trip below the actual current: bridge off. Repeat for every
   phase and both directions.
6. **Hardware trip at low current first** (P). 1.0 kΩ across the phase threshold pads
   lowers the trip from 35.6 to about 9.9 A (±1 A plus shunt and gain error), 470 Ω
   across the sum pads from about 37.5 to 12.8 A (±3 A). Raise the current in 1 A
   steps until it trips, every phase, both directions: bridge off, latch set, fault
   shown. Then remove the resistors and check the real thresholds with a meter.
7. **Turn-off at 48 V, at 1, 2, 5, 10, 15 A.** Scope VM. The slope in the first
   microsecond grows in proportion to the current: expect about 0.2 V/µs at 15 A.
   **Go above 15 A only if it stays under 1.1 V/µs when scaled to 52 A.** The gate
   driver allows 2 V/µs, but hot, aged and at 59 V the capacitors hold less.
8. 20, 25, 30 A, each at most 0.5 s, with a minute between. Turn off at each and
   read slope and peak of VM again. **The peak cannot be scaled up:** the clamp
   takes over at about 60 V, so 15 A shows about 58 V and says nothing about 52 A.
   Stop at 88 V.
9. Hardware trip at its real threshold: raise the current in 1 A steps, 10 ms each,
   until it trips. Expect 34.0 to 38.5 A. Stop at 39 A.

## 7. Motor

Measure the motor first, not with this board: resistance and inductance with an
LCR meter, flux from the voltage when it is turned by a drill, pole pairs. Its data
does not go into this public repository.

Clamp the motor. Nothing on the shaft. Supply 36 V, limit 1 A.

1. Turn the shaft by hand forwards: speed in frame 0x300 must be positive when
   the phases go through U, V, W. If not, set `encoder_reversed`. **Wrong
   direction or offset makes the motor run away or lock, and nothing in the
   firmware detects that.**
2. Find the encoder offset with at most 2 A.
3. Command 0.5 A for 0.2 s, then stop the commands. The shaft must turn forwards.
   Then -0.5 A.
4. Compare torque at +2 A and -2 A at standstill with a lever and a scale. Equal
   within 10 %, and close to the calculated value: the offset is right.
5. Free running, low current, speed in steps to a third of the highest.
6. Unplug the encoder while it turns slowly: bridge off.

## 8. Braking and load

Only with something that takes the energy: a brake chopper with a resistor on the
bus, tested on its own first, or a pack that may be charged.

1. Brake from low speed. Watch VM. Then faster, in steps.
2. Disconnect the supply while braking lightly: braking is reduced, then a fault,
   VM stays below the clamp's level.
3. Reduced voltage: lower the supply under load through the reduction band.
4. Pull the supply while motoring, first at low current: the bridge turns off, no
   gate rises while the voltages collapse, and the board starts cleanly again.

## 9. Heat

Thermocouples on the hottest FET, on U1 and next to the temperature sensor.

1. One phase at standstill, 5, 10, 15 A until steady. FETs at most 125 °C, near
   U1 at most 93 °C.
2. 20, 25, 30 A from rest, timed, up to 2 s. Stop at 125 °C.
3. The same at a 70 °C housing.
4. Compare with the simulated curves, then set the heating model.

## What firmware still needs for this

None of it is written. It waits for the final netlist.

| Needed | For step | Why |
|---|---|---|
| Limits for the bench: arms at 26 V, low trip and current limits | 4 to 7 | Normal arming moves to 36 V |
| Motor data from a file outside the repository | 6, 7 | Today it would have to go into `src/settings.rs` |
| A command that drives current along a fixed angle | 7.2 | The only command today is torque current, so the offset cannot be found |
| A check that the motor turns the way it is driven, and an overspeed fault | 7.3 | A wrong encoder setting is not detected |
| Bus calibration stored per board | 4 | |
| Trip latch handling, new shunt and limits | 5, 6 | Planned for the 30 A design |
| A tool on the computer: sends commands, shows and records all frames | 4 on | There is none |

Nothing here has been checked against a real board. The hardware side has checked
it against the design; whether every test point fits is decided at placement.
