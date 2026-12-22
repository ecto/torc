# torc A2.7 firmware

Rust firmware for the STM32G431CB on torc A27c. The control code is
[`torc-control`](../../crates/torc-control); this crate connects it to the chip.

**Never run on hardware.** Nothing here has been flashed or measured.

```sh
cargo test                                                   # host
cargo build --release --target thumbv7em-none-eabihf         # chip, no motor: only blinks
cargo test --test netlist -- --ignored                       # pins against the board file
```

| Feature | Effect |
|---|---|
| (none) | No motor is configured (`src/settings.rs`), so the bridge timer never starts |
| `example-motor` | Made-up motor, so that everything gets compiled. Never run a motor with it |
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

Every shutdown at high current dumps the motor's energy into the bus clamp. So
the drive waits 5 s after one, and after every reset, before it accepts a clear
or arms again. The third fault that stops a running bridge, each within 60 s of
the one before, locks it until power-off, across resets. These numbers are
provisional.

A reset forgets the first two faults. So a host that resets or power-cycles the
chip gets more tries, without limit, but still at least 5 s apart. The clamp must
survive that, or the count has to survive a reset too.

The brake does not work for about 1.5 s after any reset, power-on included. The
chip cannot know how hot the brake resistors are, so it assumes the worst and
lets them cool first. A high bus in that time is not braked.

With the bridge off, the brake also stops after two energy budgets (35 J) if the
bus has not been below 53 V in between: something like a full 14S pack is then
holding it up. It comes back once the bus has dropped below 53 V.
Until then the drive can still arm between 53 and 54 V, without a brake:
regeneration then ends in an overvoltage fault.

## Timing

One interrupt per 24 kHz period, started by the ADC trigger at the counter's
peak. It has 3333 cycles until the duties load. It runs from CCM SRAM.

## Before the first power-up

- Option bytes: nSWBOOT0 = 0, nBOOT0 = 1, because CAN_RX shares the BOOT0 pin.
  With any other setting the firmware refuses to run and blinks fast (about 10
  times a second; about once a second means no motor is configured).
- Bench checks: brake FET (Q9) drain voltage with the brake on, encoder CRC start value, sample point and amplifier settling,
  comparator noise with no filter, interrupt length (sent in the 0x300 CAN
  message), watchdog time, driver SPI rise time.
- The pin table (`src/pins.rs`) is provisional until A27c is published. Its
  check against the board file is ignored until then.
- The CAN messages (`src/can.rs`) are a proposal.
