# torc A2.7 firmware

Rust firmware for the STM32G431CB on torc A27c. The control code is
[`torc-control`](../../crates/torc-control); this crate connects it to the chip.

**Never run on hardware.** Nothing here has been flashed or measured.

**Never flash a build with the `bench` feature onto a drive in a robot.** It accepts a
record with an unchecked angle and has other limits. It is always node 127 and
ignores a robot's commands, so its bridge stays off there, but the joint is then dead.
**Bench builds from before this change obey a robot's commands:** replace them.

```sh
cargo test                                                   # host
cargo build --release --target thumbv7em-none-eabihf         # chip
cargo test --test netlist -- --ignored                       # pins against the board file
```

| Feature | Effect |
|---|---|
| (none) | Motor and board data come from their own flash page. Without a valid record the bridge timer never starts |
| `example-motor` | Made-up motor instead of the record, for simulation. Never run a motor with it |
| `bench` | Bench only: current along a fixed angle, at most 3 A for 10 s, to find how the encoder is mounted. Also the encoder's self-calibration, with the bridge off. Visible in CAN frame 0x300. Always node 127, and deaf to the normal command 0x100. A normal build cannot be switched into it. Also low limits: arms from 26 V, overvoltage at 52 V, and a peak current of 2 A, or `TORC_BENCH_AMPS=1` to `30` when building |
| `internal-clock` | Ignore Y1. The drive will not arm and CAN stays silent |

## What turns the bridge off

| Cause | By | Needs the CPU |
|---|---|---|
| Gate driver fault (nFAULT) | TIM1 break pin | no |
| Phase current above 69 A, into the motor | COMP1/3/4 to TIM1 break | no |
| Y1 stops | clock security to TIM1 break | no |
| CPU lockup, uncorrectable flash error | TIM1 break | no |
| Debugger halt | TIM1 freezes with outputs off | no |
| Everything in `torc_control::Fault` | the control tick | yes |
| Duties written too late | end of the control interrupt | yes |
| Sampling interrupt stops | main loop, after 4 periods | yes |
| Main loop or everything stops | watchdog reset, about 8 ms | no |

The break has no filter, so it works without a clock (RM0440 29.3.17), and no
automatic restart: the bridge stays off until the host clears the fault and
every self-check passes again. Current OUT of the motor is not seen by the
comparators, only by the software trip (67 A) and the driver's VDS monitor.
Firmware is not the protection against overvoltage.

Phase current is checked first, about 3 µs after the sample, and turns the bridge
off at once. Worst cases and other open questions: [NOTES.md](NOTES.md).

Every shutdown at high current dumps the motor's energy into the bus clamp. So
the drive waits 5 s after one, and after every reset, before it accepts a clear
or arms again. The third fault that stops a running bridge, each within 60 s of
the one before, locks it until power-off, across resets. Resets do forget the
first two. These numbers are provisional.

A wrong encoder offset or direction, swapped phases and a stuck encoder are found
by comparing the motor's voltage with the measured angle and speed. That needs a
turning motor. What it cannot see: [NOTES.md](NOTES.md).

How a drive that needs attention reaches a person by its joint's name, planned:
[REPORTS.md](REPORTS.md).

The brake does not work for about 1.5 s after any reset, power-on included. The
chip cannot know how hot the brake resistors are, so it assumes the worst and
lets them cool first. A high bus in that time is not braked.

## Motor and board data

The last 2 KB flash page, 0x0801F800, holds one record: motor values, encoder
mounting, the motor's own current limits, the board's voltage calibration, and
"angle checked". [`torc_control::record`](../../crates/torc-control/src/record.rs)
has the format. The program writes no values into it, and flashing the program does
not touch it. A bench build can only make it void, see below. No motor's data belongs
in this repository.

The drive refuses to start if the record is missing, damaged (CRC-32), of another
version, made for another chip, without a motor serial number, or out of range. A
normal build also refuses without "angle checked"; a bench build does not, because
it is what checks the angle.

"Angle checked" is only given by a second run of the fixed-angle check that agrees
with the stored mounting and with the direction a person saw when turning the shaft
by hand. Storing a mounting clears it. **The board cannot notice a changed motor or
encoder.** A person has to clear it then.

The encoder's self-calibration shifts the angle. So before a bench build starts one,
or as soon as it is told or sees that a person starts one by the pin, it writes zeros
over the last 8 bytes of the record in its flash. Every build refuses the board from
the next start on, until the debug probe writes a record again. If the zeros cannot be
written, no calibration starts. If the power fails while they are written, the CRC no
longer fits, or the 8 bytes cannot be read and the chip stops, with the bridge off. The
bridge is off while this happens and stays off until power-off. `torc-bench` clears "angle checked"
in the file as well.

**Stall.** The motor's limit counts all current, also what makes no torque. So it
also ends the peak of a joint that is held still, or that locks and swings because
its encoder is wrong. The bridge stays on with the holding current. It starts cold
after a reset, so a reset gives a hot motor a new peak.

## Timing

One interrupt per 24 kHz period, started by the ADC trigger at the counter's
peak. It has 3333 cycles until the duties load. It runs from CCM SRAM.

## Status LED

| D6 | Meaning |
|---|---|
| Blinking blue, about once a second | Running, no faults |
| Steady yellow | A fault, or stuck in start-up |
| Blinking yellow, about once a second | No usable motor data for this board, bridge timer never started |
| Blinking yellow, about 10 times a second | Wrong option bytes, refuses to run |
| Dark | No firmware, or no 5 V: the debug port's 3.3 V does not power the LED |
| Steady blue | The firmware has stopped. The LED keeps its last colour |

## Before the first power-up

Step by step, on paper only so far: [BRINGUP.md](BRINGUP.md).

- Option bytes: nSWBOOT0 = 0, nBOOT0 = 1, because CAN_RX shares the BOOT0 pin.
  With any other setting the firmware refuses to run and blinks fast.
- Bench checks: brake FET (Q9) drain voltage with the brake on, encoder CRC start value,
  data line high while the encoder listens (tells an angle of zero from a dead line), sample point and amplifier settling,
  comparator noise with no filter, interrupt length (sent in the 0x300 CAN
  message, in steps of 16 cycles), watchdog time, driver SPI rise time.
- The pin table (`src/pins.rs`) is provisional until A27c is published. Its
  check against the board file is ignored until then.
- The CAN messages (`src/can.rs`) are a proposal.
