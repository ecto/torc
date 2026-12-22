# Phase-wire current sensing: comparison on paper (2026-12-22)

**Not decided, nothing in the schematic, nothing measured.** Simulated on 2026-12-22, see section 4. Marks as in `DESIGN-BASIS.md`: **S** simulated, **C** calculated, **E** estimate.

**Limit of today's board: a motor needs at least 240 uH per phase, measured at the trip current and hot, not the small-signal value on a data sheet.**

## Result

- Phase-wire sensing fixes the cause for low-inductance motors: at most 45 A at turn-off down to about 50 uH at the trip current (S). Today's board reaches 88 A there.
- **48 kHz PWM with low-side shunts does not help (S).** The earlier hand estimate here was wrong: it left out that the shunts then have less time to be read.
- It does not make hard shorts survivable, and it is blind to shorts on the board before the sensor. The low-side shunts therefore stay.
- Cost about +$15 a board, about +2.7 W at 30 A, three amplifiers and three more shunts. Eight fewer bus capacitors would save about $4.40 of that (C), if the ripple allows it.
- Weak points: thin amplifier stock (69), and TI gives **no maximum** for how the amplifier behaves during a switching edge. That needs a bench test before it can count as protection.

## Proposed circuit

| Part | Now | With phase sensing |
|---|---|---|
| Phase wires | nothing | 3 x 3 mOhm 2512 + 3 x INA241B1 (gain 10, -5 to 110 V, C7433256) |
| Under the low-side FETs | 3 x 3 mOhm, U2 amplifiers to the ADC and comparators | 3 x 1 mOhm, U2 amplifiers at gain 20, to comparators only |
| Comparators | windows on three phases and the sum | windows on the phase sensors, the sum near zero, one-sided on the low-side shunts; about one more TLV9024 |
| ADC pins | U2 amplifiers | same three pins, fed by the new amplifiers |
| Freeze detector | needed | probably not: a frozen phase stays visible (to be simulated) |
| Bus capacitors | 26 | 18 pass the turn-off slope with 23-27 % left (S); **ripple at 30 A not checked** |

## 1. What it does not see, and what catches it

A short **in the motor or its wires** passes through the sensor, also to ground or to the bus. A short **before** the sensor does not.

| Fault | Seen by phase sensor? | Caught by | At | Decision to gates off |
|---|---|---|---|---|
| Phase to phase, in the wires | yes | phase comparators | 34-36.6 A | 1.9 us typical, 3.4 us worst (E) |
| Phase to ground or bus, in the wires | yes | the same, plus the sum | 34-36.6 A | same |
| Short through one half bridge | no | low-side shunt and comparator | about 50 A, to be set | about 1.5-2.5 us (E) |
| | | U2 shunt monitor, 0.25 V | about 250 A at 1 mOhm (83 A at 3 mOhm) | below |
| | | U2 FET monitor | below | below |
| Phase to bus, before the sensor | no | low-side shunt, as above | about 50 A | about 1.5-2.5 us (E) |
| **Phase to ground, before the sensor** | no | **U2 high-side FET monitor only** | below | below |
| | | TPS48111, opens the input, not the bridge | 35-45 A from the supply | 4-17 us before it even sees that current (S) |

**U2's FET monitor in numbers.** It compares the FET's voltage drop, so the current depends on FET temperature. On-resistance assumed 2.8 mOhm (cold, typical part) to 6.8 mOhm (hot, worst part) (E).

| Setting | Trips at (C) | Time |
|---|---|---|
| Firmware today: 0.6 V, 2 us | 79-236 A | 2 us + 0.2 us + up to 0.36 us gate discharge |
| **Agreed first setting: 0.3 V, 2 us** | 40-118 A | 2 us + 0.2 us + up to 0.36 us |
| Later, only if the bench shows clear margin: 0.3 V, 1 us | 40-118 A | 1 us + 0.2 us + up to 0.36 us |
| Chip default after a reset, TI contradicts itself: 0.6 V, 4 us (Table 17) or **1 V, 2 us** (Figure 60) | 79-236 A or **132-393 A** | 4 us or 2 us, + 0.2 us + up to 0.36 us |

- TI gives the 1, 2 and 4 us as typical only, no tolerance.
- **Why not 1 us at once:** at turn-on the full gate charge takes about 0.72 us (72 nC at 100 mA), and the FET drops below 0.3 V only near the end of that. About 0.3 us would be left if the timer starts with the gate command; TI does not say when it starts. The same time also applies to the shunt monitor.
- 0.3 V needs a bench check for false trips at full current, hot and cold. At its lowest, 40 A, it is 3.4 A above the highest phase-sensor trip (36.6 A), and only 1.5 A above the highest phase trip of today's circuit (38.5 A). Either may then fire first; both latch.
- **Gap: a U2 reset without a fault signal goes unnoticed.** Firmware checks the registers only at each start. The defaults then also bring gate drive at 1 A / 2 A and gain 20. In today's circuit (gain 10) current then reads double: the comparators trip at about half the current, the safe direction, but torque current is halved. With the circuit proposed here gain 20 is already the setting, and the phase sensors do not depend on U2. Agreed, to be built after the final netlist: firmware reads one register every 10 ms while running, interrupt time measured first. Wrong settings mean bridge off, a named fault and no automatic restart; a failed read counts only after a few in a row.
- **Gap that stays:** phase to ground before the sensor has one fast catcher. A second would need a shunt between the bus capacitors and the high sides, which adds inductance exactly where it hurts. Better: keep that copper short and well spaced, and cover the case in the burn test.
- **None of these saves the board in a hard short.** The current is in the hundreds of amps before anything reacts, and opening then exceeds U2's 2 V/us. "May die, must not burn" still needs the burn test.
- In the motor wires, phase sensing covers shorts with a loop of at least about 15 uH at a 50 A limit, 9 uH at 59 A (C, worst case).

## 2. Two sensors or three: three

| | Two | Three |
|---|---|---|
| Third phase | calculated | measured |
| Leak or short to ground in the third phase | invisible | sum is no longer zero |
| One sensor fails or drifts | looks like a real current | sum is no longer zero |
| Saves | about $4.50 and 1.4 W | |

What the sum check does (firmware's estimate, not built):
- Sudden failure: three periods in a row, about 125 us. Slow drift: an average allows a tighter limit.
- Limit about a few amps to start with; ripple between the samples sets it, and low inductance makes it worse.
- **At standstill it works too,** except for a dead sensor in a phase that carries no current. It shows once that phase carries more than the limit.
- **It never sees** the same gain error in all three, nor which sensor is wrong. A shifted common reference shows threefold.
- One dead phase sensor: the other two still see the return current, at least half of the fault current in one of them. The low-side comparators stay as a coarse backup: about 50 A instead of 35 A, with today's hidden time. Below 240 uH that is too late to protect the board. Keeping 3 mOhm there gives today's 35 A backup and costs 1.35 W more.
- Offset is read again each time before the bridge switches on. Worst sensor offset is 0.15 mV, 0.05 A (C).

## 3. The amplifier during a 48 V edge

INA241 data sheet:

| | Typical | Maximum |
|---|---|---|
| Holds its output after an edge | 1 us | **not given** |
| Settling to 1 % / 0.5 % | 1 / 1.5 us | **not given** |
| Bandwidth | 1.1 MHz | no minimum given |
| Input range | | -5 to 110 V (absolute -20 to 120 V) |
| Offset, B grade | 0.025 mV | 0.15 mV |

- **Trip:** the hold comes on top. A fault right after an edge is seen 1 us later; 1.5 us is assumed as worst (E).
- **Second edge within 3 us:** no hold, the edge goes through to the output. That happens at duty below about 7 % or above 93 % at 24 kHz, twice that at 48 kHz.
- **Size of the disturbance:** 89 dB at 1 MHz (typical) and a 59 V edge give about 2 mV, **0.7 A** at 3 mOhm (E). Real edges contain higher frequencies, so it can be more.
- **Filter:** 0.1 us RC before the comparator, adds 0.1 us. More filter is affordable: 0.5 us costs 0.5 A at 70 uH and 30 % saturation (C).
- **Room for false trips:** 34 A lowest trip, minus 30 A, minus ripple below. At 70 uH saturated 0.6 A is left at 24 kHz, less than the disturbance above. **So very low inductance limits the usable peak to about 28-29 A, even with phase sensing** (C/E).
- **ADC sample:** half a period after the middle of the pulses, normally more than 1.5 us from any edge except at the extremes of duty.

| Amplifier | Stock, price (LCSC) | For | Against |
|---|---|---|---|
| **INA241B1** | 69, $4.40 | made for switching edges | 23 boards in stock |
| INA296A3 with 0.5 mOhm | 1,618, $3.33 | stock, 3.4 W less heat | no hold; TI says nothing about edges, and the same millivolts are six times the amps |
| TMCS1123 magnetic sensor | 13-61, $4.84-7.79 | own trip output, 0.25 us **maximum**, both directions, unaffected by edges | trip tolerance 10 %: 34-41.6 A; three parts of 10.3 x 10.3 mm |
| INA240 | none found | well known | 80 V limit, the bus reaches 88 V (S) |

## 4. Trip chain and peak current

| Step | Typical | Worst used | Source of the worst value |
|---|---|---|---|
| Hold after an edge | 1.0 us | 1.5 us | E, no maximum given |
| Amplifier lag on a rising current | 0.15 us | 0.5 us | E |
| Filter | 0.1 us | 0.13 us | C |
| Comparator | 0.1-0.15 us | 0.5 us | E, no maximum given; slower with a slow signal |
| Latch and gate buffer | 0.02 us | 0.05 us | gate 4.1 ns maximum, latch E |
| U2 input to gate | 0.2 us | 0.4 us | E, no maximum given |
| FET gate discharge | 0.25 us | 0.36 us | C |
| **Sum** | **about 1.9 us** | **about 3.4 us** | |

**Trip level:** lowest 34 A, nominal 35.0 A, highest 36.0 A with shunt 1 %, drift, reference and comparator offset (C). 36.6 A is used below.

**Current when the bridge opens (C).** Fastest rise at 59.3 V bus with full back-EMF against it: 68.6 V across one phase. Saturation taken as 30 % less inductance (E).

| L per phase, small signal | At trip current | Today, 24 kHz | 48 kHz, low-side shunts | **Phase sensing, worst** | Ripple peak 24 / 48 kHz |
|---|---|---|---|---|---|
| 240 uH | 240 uH | 51.6 A | 47.6 A | **37.6 A** | 0.7 / 0.3 A |
| 240 uH | 168 uH | 55.4 A | 49.7 A | **38.0 A** | 1.0 / 0.5 A |
| 160 uH | 112 uH | 61.8 A | 53.2 A | **38.7 A** | 1.5 / 0.7 A |
| 100 uH | 70 uH | 73.2 A | 59.5 A | **39.9 A** | 2.4 / 1.2 A |
| 70 uH | 49 uH | 86.3 A | 66.7 A | **41.4 A** | 3.4 / 1.7 A |
| 50 uH | 35 uH | 103.7 A | 76.3 A | **43.3 A** | 4.7 / 2.4 A |

- Column "today" scales the simulated 8.9 A at 240 uH. **Ignore the 48 kHz column: the simulation below contradicts it.** It assumed 24 us blind instead of 45.
- Hand limit at 59.3 V: 59 A with 26 capacitors.
- A sensor that fails unnoticed brings the "today" column back, or worse with 1 mOhm low-side shunts (backup trip about 50 A).

### Simulated (S), a second model that is independent of the one behind `DESIGN-BASIS.md`

Highest phase trip 38.5 A, sum 42.7 A, 4 us to bridge off, 2.6 us for the shunts to settle, worst of three searches. **Bold** is over 59 A.

| L per phase at the trip current | Bus | Shunts, 24 kHz | Shunts, 48 kHz | Phase sensing, 24 kHz |
|---|---|---|---|---|
| 240 uH | 50.4 V | 51.1 A | 53.2 A | 39.6 A |
| 160 uH | 50.4 V | 54.8 A | 54.0 A | 40.2 A |
| 168 uH (240 less 30 %) | 59.3 V | 55.9 A | 57.3 A | 40.3 A |
| 112 uH (160 less 30 %) | 59.3 V | **63.8 A** | **68.8 A** | 41.3 A |
| about 50 uH | 59.3 V | **88.2 A** | **88.7 A** | 45.0 A |

- 240 uH gives 51.1 A here and 51.6 A in the other model.
- The 48 kHz values are "at least": the searches differ by up to 13 A.
- **The phase-sensing column assumes an amplifier that edges do not disturb.** That is the part to prove. The 4 us covers the 3.4 us chain above.
- A motor with 240 uH small-signal that loses 30 % still stays under 59 A today, by 3 A. The stated limit is not relaxed on that basis.
- **Turn-off limit:** this model allows about 70 A with 26 capacitors, but at 92-96 V on the bus. **59 A stays the working limit** until the slope is measured.

**Capacitors with phase sensing,** about 50 uH at the trip current, 59.3 V:

| Capacitors | Slope, limit 2 V/us |
|---|---|
| 12 | **2.08** |
| 14 | 1.87 |
| 16 | 1.69 |
| **18** | **1.54** |

- Peak 83-86 V. This is the turn-off slope only.
- **Not checked: ripple at 30 A.** Going from 26 to 18 raises the bus ripple by about 45 % (C), and the bridge draws its pulses from the same capacitors.

**Ripple peak at 24 kHz:** 0.7 A at 240 uH, 1.0 A at 160 uH (50.4 V), 1.2 A and 1.8 A with 30 % less inductance at 59.3 V. **About 50 uH at 59.3 V: 4.1 A.** At 30 A that is 34.1 A, above the lowest trip of 34 A, so it trips falsely even before any overshoot. 48 kHz halves the ripple.

## 5. The three ways side by side

Example: 100 uH small signal, 70 uH at the trip current.

| | Phase sensing | 48 kHz PWM | Choke in each phase |
|---|---|---|---|
| Current at turn-off, worst | **about 42 A** (S/C) | **above 69 A** (S: 68.8 A already at 112 uH) | 51.6 A if it brings the total to 240 uH (C) |
| Smallest L at trip current, 26 capacitors | about 50 uH simulated | between 112 and 168 uH, no better than today (S) | 131 uH in total, no margin |
| Added heat at 30 A | about 2.7 W | about 4-7 W switching (E) | about 4-10 W (E) |
| Added parts at LCSC prices | about $15 | $0 | about $15-30 (E), no part found |
| Board space | about 120 mm2 (E) | none | does not fit: at least 170 uH each that holds 52 A, 0.23 J per choke |
| Firmware | small, plus bench work | loop stays at 24 kHz, sample every second period; a 48 kHz loop does not fit | new motor values only |
| Other effects | all duties measurable, freeze visible | highest duty drops, dead time doubles, ripple halves | a choke that saturates gives the fast rise back |
| Shorts in the motor wires | seen within 3.4 us | hidden up to 24 us or more | hidden up to 45 us |

**Recommendation:** phase sensing if the motor is below 240 uH at the trip current. If the motor is above that, leave the board as it is. A choke is out. 48 kHz alone is out too. Together with phase sensing it halves the ripple, which is its only use here.

## Before it could go into the schematic

1. Simulation of what is still open: bus ripple at 30 A with 18 capacitors, and the freeze case without a freeze detector.
2. A bench test of INA241B1 and INA296A3 on a switching leg: disturbance, hold time and false trips at 88 V edges.
3. An amplifier source for more than 23 boards.
4. A placement check on the 78 mm board. About 120 mm2 is estimated, not placed; the phase shunts sit in the 30 A path to the motor pads.
