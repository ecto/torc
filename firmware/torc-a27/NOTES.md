# Open design notes, December 2026

Work on A27 is paused. These are the firmware answers the board design was
waiting for. Nothing here was measured on hardware.

## Overcurrent: from crossing the trip to all gates off

Worst case, with the crossing just after a sample.

| | Current into the motor | Current out of the motor |
|---|---|---|
| a. Firmware before this change | 54 µs | 54 µs |
| b. This change: check right after the sample | 45 µs | 45 µs |
| b2. The same at 48 kHz PWM (estimate, not built) | 24 µs | 24 µs |
| c. On-chip comparators into the timer break | 1.1 µs while the low side is on; about 42 µs if the phase is hidden | not seen, so as a or b |
| d. Current sensing in the phase wires (board change) | about 2 to 4 µs (estimate, no part chosen) | the same |

**10 µs is out of reach with the shunts under the low-side FETs.** A phase is
invisible while its high side is on, for any comparator, on the chip or outside.
At full modulation the highest leg is on for 97.5 % of the period (40.6 µs), two
legs together for up to 38.0 µs, and all three low sides are on together for only
1.0 µs, less than dead time and settling need. Two phases stay readable by the
ADC in every period.

Where the numbers come from:

- Sample to MOE off: 1829 cycles (11.4 µs) before, 435 cycles (2.7 µs) after.
  From a CPU emulator with estimated cycle counts, all three phases, both
  directions, including 175 cycles in which the main loop masks interrupts.
- One period between samples: 41.7 µs.
- MOE off to gate off: 0.2 µs typical driver delay (DRV8353 table 7.5, no maximum
  given) plus 0.36 µs to discharge 72 nC at 200 mA.
- Comparator: 0.5 µs amplifier settling, 31 ns maximum delay, then the same 0.56 µs.
  There is no filter between the amplifiers and the chip.

More about the options:

- **ADC watchdog:** it reaches TIM1's ETR input, not the break, and only saves
  about 1 µs. The wait between samples stays.
- **Two samples per period:** no use. At the other end of the period all high
  sides are on and the shunts carry nothing.
- **Both directions on the existing pins:** each comparator has one polarity. The
  firmware could switch it to follow the sign of each phase current, with DAC1 as
  the second threshold. Same blind time. Not built.
- **While two legs are high, the current circulating between them is hidden, but
  only the motor's back-EMF drives it.** Both sit on the same rail. Its growth
  depends on speed, not on the bus voltage, and is worth simulating.
- **Frozen duties** still give the low sides their time in every period. The main
  loop turns the bridge off after 4 missed periods, the watchdog after about 8 ms
  if the main loop is dead too. A stopped timer counter is only caught by those two.
- **Driver VDS monitor:** set to 0.6 V with 2 µs deglitch, about 150 A through a
  cold FET. Short circuits only.
- **Gain 20** would halve the range to 35 A and double the settling to 1 µs. The
  firmware uses gain 10.

## Trip level and usable current

Overshoot is at most 1.7 A at 53 A peak and 1.0 A at 30 A, with 30 % more
inductance than configured (simulated, made-up motor). Offset drift adds about
0.3 A. Switching noise is unknown; 2 A is assumed.

- Trip at 60 A: about 55 A peak on the drive's own readings, 53 A guaranteed after
  amplifier (3 %) and shunt (1 %) error.
- 30 A peak: trip at 34 A or higher.

## Bus reading

| | Worst case, all errors added | Root sum of squares |
|---|---|---|
| Today | 1.5 V at 55 V (2.7 %) | |
| Corrected with VREFINT, no calibration | 2.4 % | 1.0 % |
| VREFINT and one calibration point per board | 1.4 % | 0.8 % |

So ±1.5 % needs both. Without calibration even ±2 % is only likely, not guaranteed.

- Dividers 0.58 %, of which 0.19 % is initial tolerance.
- VREFINT: factory value 0.33 % (3.0 V ±10 mV), drift 0.62 % (7.5 mV maximum), ageing 0.1 %.
- ADC offset, gain and linearity on both readings: about 0.7 %.
- Calibration with a 0.1 % meter removes the initial errors.

Averaging the bus over a whole PWM period with ADC2's oversampler would remove
most of the ripple and add about 21 µs of delay, plus the wait for the next tick.

## Several drives on one bus

Taper 56.4 to 57.5 V, fault 58.1 V, or 58.8 V while motoring. Simulated with four
drives, two braking and two motoring, and the supply's brake failed.

- With equal readings, motoring drives stay on if the bus has enough capacitance:
  1 mF for 2 x 10 A of braking current, 3 mF for 2 x 20 A. The taper needs a few
  periods to act.
- With readings 1.5 % apart in the wrong directions, **the motoring drives fault
  in every case tried** (1 to 5 mF). A drive that reads low lets the bus rise to
  57.5 / 0.985 = 58.4 V, and one that reads high sees that as 59.3 V. Moving the
  taper down by 0.6 to 0.8 V only helped in the gentlest case.

So these levels keep the drives' order only while the supply's brake works.

## When commands stop

Today: 0.1 s (2400 ticks) without a new command while running latches a fault and
turns the bridge off, so **the joint coasts, and falls if gravity pulls on it**.
Always on. The host cannot change it. Only a valid motion command with a new
sequence number counts, no other CAN frame does.

Proposed, not built: brake to a stop within the current and bus limits, then hold
all low sides on below a speed set per motor, so that a loaded joint sinks slowly
instead of falling. If the encoder is lost too, coast. This damps a joint; it does
not hold it. Holding needs a mechanical brake or a position loop.

## A motor that does not turn the way it is driven

Simulated with a made-up motor (0.01 Wb, 7 pole pairs, 1e-3 kg m², no load) and
a speed limit of 450 rad/s. Tests: `crates/torc-control/tests/drive.rs`.

| Error | What happens | Bridge off after | Highest speed |
|---|---|---|---|
| Offset 180° off, 5 A | runs the wrong way | 43 ms | 18 rad/s |
| Offset 180° off, 20 A | runs the wrong way | 15 ms | 29 rad/s |
| Offset 180° off, 60 A | runs the wrong way | 10 ms | 57 rad/s |
| Offset 180° off, 1 A | friction holds it at 10 rad/s | **never** | 10 rad/s |
| Encoder reversed, or two phases swapped | swings about one spot | **never, while nothing turns it** | 40 rad/s at 60 A |
| The same, load turns it at 30 or 200 rad/s | | about 2 ms | |
| Encoder reversed and phases swapped | works, but forwards is backwards | at the speed limit | limit + 2 % |
| Encoder frozen at 30 to 400 rad/s | | 0.5 to 7 ms | no gain |
| Encoder jumps 43° electrical or more at 200 rad/s | | within 20 ms | |

- **At standstill a wrong angle is invisible**, and a locked motor looks like a
  joint that is held still. The check on the bench, with current along a fixed
  angle, has to find it before the motor is used.
- Errors below about 29° electrical are never reported. The torque is then at
  most 13 % low. Below 90° it keeps its direction, so the motor cannot run away.
- At low speed the magnets' voltage drowns in what dead time and a hot winding
  explain. This motor shows a half-turn error from about 14 rad/s.
- A real motor that is up to 40 % higher in resistance, 30 % off in inductance and
  25 % off in flux is not reported, with full current steps in both directions.
- The speed limit must be low enough that a motor switched off at that speed does
  not charge the bus up to the overvoltage fault. Other limits are rejected.
