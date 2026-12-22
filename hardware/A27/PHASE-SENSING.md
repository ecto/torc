# Phase-wire current sensing (2026-12-22)

**Decided: it goes into the board, as the way for motors under 240 uH.** **The schematic is drawn: `schematic/torc-a27-30a.loon`.** The KiCad board does not have it yet. **A bench test on a switching half bridge must pass before any robot use.** Nothing is measured. Marks as in `DESIGN-BASIS.md`: **S** simulated, **C** calculated, **E** estimate.

**Limit of the board without it: a motor needs at least 240 uH per phase, measured at the trip current and hot, not the small-signal value on a data sheet.**

## Result

- Phase-wire sensing fixes the cause for low-inductance motors: at most 45 A at turn-off down to about 50 uH at the trip current (S). Today's board reaches 88 A there.
- **48 kHz PWM with low-side shunts does not help (S).** The earlier hand estimate here was wrong: it left out that the shunts then have less time to be read.
- It does not make hard shorts survivable, and it is blind to shorts on the board before the sensor. The low-side shunts therefore stay.
- Cost about +$10 a board at DigiKey's single price, about +2.7 W at 30 A. Eight fewer bus capacitors would save about $4.40 (C), if the ripple allows it.
- Weak point: TI gives **no maximum** for how the amplifier behaves during a switching edge. Section 3 shows why that is a risk for false trips, not for the FETs.

## Circuit

| Part | Value | Notes |
|---|---|---|
| RPA-RPC, phase wires | 3 mOhm 3 W 2512, four-wire, as R20-R22 | between the bridge and the motor pad |
| UPA-UPC | **INA241B1IDDFR**, gain 10, SOT-23-8, 3.3 V supply, both references for 1.65 V at zero | 30 mV/A, linear to about +/-48 A; 100 nF each; INA241A1IDDFR fits the same pads |
| ROA-ROC, COA-COC | **1k and 220 pF, 0.22 us** (were 0 ohm and empty) | lets the start test trip each phase channel; the capacitor takes the ADC's sampling charge. The bench may change it, **at most 1 us**, see section 4 |
| R20-R22, low side | **1 mOhm** instead of 3 | U2 amplifiers at gain 20, to comparators only, no longer to the ADC |
| RLFA-RLFC, CLFA-CLFC | 220 ohm, 1 nF | 0.22 us in front of the low-side comparators, start value |
| UC1, UC2 | unchanged | windows on the three phases and on the sum |
| Phase thresholds | unchanged, 2.00k / 7.32k / 2.00k | nominal 35.6 A, 34.5 to 36.6 A with all errors (C) |
| Sum thresholds | 2.00k / **205 ohm** / 2.00k | +/-8 A, was 37.5 A. Start value, the bench decides |
| UC4, new TLV9024 | one threshold, RL7 **8.06k** over RL8 **1.96k**: 0.646 V | low-side trip at 50 A nominal, about 45-55 A (C). **Trips when the signal falls below it** |
| UC3, freeze detector | **stays for now** | if the simulation shows it is not needed, UC3 takes over UC4's job and UC4 goes |
| B1-B26 | **26 stay** | 18 only after the ripple simulation |
| ADC pins | the same three | two new outputs on U1, PB5 and PB6, release the latch |

- A sensor's zero is read before each start with the bridge off, as today.
- **Corrected 2026-12-22: the low-side threshold was upside down here** (2.65 V). Current from the bridge to ground pulls U2's output down (DRV8353 data sheet, equation 3). At 2.65 V a short through a half bridge would never have tripped it.
- At 1 mOhm the shunt's own inductance weighs three times as much against its resistance as at 3 mOhm. The low-side comparators therefore have a filter of their own, to be set on the bench.
- **Every start ends latched, and the motor stays off until firmware releases the latch** on two pins of its own, PB5 and PB6. ENABLE does not release it. Details and every other protection: `schematic/PROTECTION.md`.
- **It fits on the 78 mm board (C):** `placement/phase-sensing-fit.csv` and `.svg`, 282 parts and pads plus screws, with all 26 capacitors and the parts added in the schematic, no overlap, at least 0.22 mm apart, 0.6 mm to the edge. This is only a fit check. The final placement follows once the motor pads and the capacitor count are settled.

## 1. What it does not see, and what catches it

A short **in the motor or its wires** passes through the sensor, also to ground or to the bus. A short **before** the sensor does not.

| Fault | Seen by phase sensor? | Caught by | At | Decision to gates off |
|---|---|---|---|---|
| Phase to phase, in the wires | yes | phase comparators | 34-36.6 A | 1.9 us typical, 3.3 us worst, 4.3 us with the longest filter (E) |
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
- **Filter:** none at first, up to 1 us allowed. Each 0.5 us costs about 0.7 A at about 50 uH at the trip current (C).
- **Room for false trips:** 34 A lowest trip, minus 30 A, minus ripple below. At 70 uH saturated 0.6 A is left at 24 kHz, less than the disturbance above. **So very low inductance limits the usable peak to about 28-29 A, even with phase sensing** (C/E).
- **ADC sample costs top speed.** The second-highest phase must have settled when firmware samples. Share of today's top voltage that is left (firmware, C): waiting 2 us 98 %, **4 us 75 %**, 5 us 63 %. If firmware holds the lowest phase at ground at high speed: 100, **98** and 92 %. 4 us is the planning value until the bench shows the real one.

**What a missing maximum means (C).** At about 50 uH and 59.3 V the current opens at 45 A (S) and may reach 59 A. Rising by at most 1.4 A/us, that leaves about 10 us more than the 4 us assumed, **or about 9 us with the longest filter allowed.** Section 4 has the worst cases. TI's own 48 V, 85 A inverter design measured about 1.0 us of settling at worst (TIDUF82B, figure 3-28, one board). So a slower amplifier costs a few amps, not the FETs. **What can really go wrong is a false trip from the disturbance,** which stops the motor. The bench test is for that.

### Choice of the amplifier

| | What TI states about edges | Trip delay | Can be bought | Size, three | Verdict |
|---|---|---|---|---|---|
| **INA241B1 / A1** | holds 1 us after an edge, works up to 125 kHz with edges 3 us apart; typical, no maximum | 3.4 us worst (E) | **yes:** DigiKey about 11,900 B1 at $2.80 and 5,600 A1 at $3.99; LCSC 69 | about 45 mm2 | **chosen** |
| AMC0100R, isolated | **guaranteed:** 150 V/ns, delay at most 2.1 us to half, 3 us to 90 % | about 3.5 us worst (C/E) | **no:** 50 at LCSC, none at TI | about 45 mm2, plus three floating supplies | first choice if stock appears |
| AMC1300B, isolated | guaranteed: 100 V/ns, same delay | as above | 634 at LCSC, $2.30 | about 230 mm2, three floating supplies, three more amplifiers | too large |
| TMCS1123A1, magnetic | typical only: under 200 mV for under 1 us at 150 V/ns | **0.25 us maximum** for its own trip output | about 1,700 at Mouser, $4.35 | about 320 mm2 | second choice; trip tolerance 34-41.6 A |
| INA296A3 | nothing | - | 1,618 at LCSC, $3.33 | about 45 mm2 | out |
| ACS37220 | nothing found | 4 us maximum | 25-45 at LCSC | about 50 mm2 | out, too slow |
| INA240 | as INA241 | - | - | - | out: 80 V limit, the bus reaches 88 V or more (S) |

- DigiKey and Mouser figures come from search results without a date. **Check them live before any order.**
- JLC would have to buy the INA241 from outside or get it sent. Not asked yet.
- AMC0100R's catch: without its floating supply it reads exactly zero, which looks like no current.

## 4. Trip chain and peak current

| Step | Typical | Worst used | Source of the worst value |
|---|---|---|---|
| Hold after an edge | 1.0 us | 1.5 us | E, no maximum given |
| Amplifier lag on a rising current | 0.15 us | 0.5 us | E |
| Filter | 0 | **1.0 us**, the longest allowed | C |
| Comparator | 0.1-0.15 us | 0.5 us | E, no maximum given; slower with a slow signal |
| Latch and gate buffer | 0.02 us | 0.05 us | gate 4.1 ns maximum, latch E |
| U2 input to gate | 0.2 us | 0.4 us | E, no maximum given |
| FET gate discharge | 0.25 us | 0.36 us | C |
| **Sum** | **about 1.8 us** | **about 4.3 us**, 3.3 us without a filter | |

**Trip level:** lowest 34 A, nominal 35.0 A, highest 36.0 A with shunt 1 %, drift, reference and comparator offset (C). 36.6 A is used below.

### What is left in the worst case (C)

All at once: 59.3 V, full back-EMF, trip level at its highest, 1 us filter, capacitors hot, aged and at their lowest (that is the 59 A limit). The model behind the simulation is used, because it is the harsher one: trip at 38.5 A instead of 36.6 A, and 4 us plus the filter instead of 4.3 us.

| L per phase at the trip current | Rises by | Bridge opens at | Left until 59 A |
|---|---|---|---|
| 50 uH, simulated 45.0 A plus the filter | 1.4 A/us | 46.4 A | **9.2 us** |
| 40 uH | 1.7 A/us | 47.1 A | 7.0 us |
| 35 uH | 2.0 A/us | 48.3 A | 5.5 us |
| 17 uH | 4.0 A/us | 59 A | nothing |

- **The inductance at the trip current decides this, more than any tolerance.** 30 % saturation is an assumption. **It is measured on the motor before 30 A are allowed.**
- The reserve is for the amplifier, whose behaviour has no guaranteed maximum. It is not free for more filter.
- If the capacitors were worse than assumed and the limit were 54 A, 5.5 us would be left at 50 uH.

**Current when the bridge opens (C), older hand model with 3.4 us.** Fastest rise at 59.3 V bus with full back-EMF against it: 68.6 V across one phase. Saturation taken as 30 % less inductance (E).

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
- **The phase-sensing column assumes an amplifier that edges do not disturb.** That is the part to prove. The 4 us covers the chain above without a filter (3.3 us). A filter comes on top.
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
| Added parts | about $10 | $0 | about $15-30 (E), no part found |
| Board space | about 120 mm2, fits (C) | none | does not fit: at least 170 uH each that holds 52 A, 0.23 J per choke |
| Firmware | small, plus bench work | loop stays at 24 kHz, sample every second period; a 48 kHz loop does not fit | new motor values only |
| Other effects | all duties measurable, freeze visible | highest duty drops, dead time doubles, ripple halves | a choke that saturates gives the fast rise back |
| Shorts in the motor wires | seen within 3.3 us, 4.3 us with the longest filter | hidden up to 24 us or more | hidden up to 45 us |

**Result:** phase sensing for motors below 240 uH at the trip current. A board for a motor above that does not need it. A choke is out. 48 kHz alone is out too. Together with phase sensing it halves the ripple, which is its only use here.

## 6. Bench test: pass mark, set before the test

A false trip lets a leg fall, so it counts as a failure just like a missed trip. **All points must pass. No point may be relaxed after seeing results.**

**Conditions for all points**
- Three boards, INA241B1. One more board with INA241A1 before A1 may be used.
- Bus at 36, 50.4 and 59.3 V. Board at 0 C or colder, at room temperature, and at 85 C at the temperature sensor.
- "Full current" is the highest peak current firmware will allow with the motor in question, ripple included. At least 30 A for motors from 240 uH.
- Duty from the lowest to the highest that firmware can command, so that edges closer than 3 us occur.
- The filter that was chosen is fitted. **Changing the filter or a threshold starts every count again from zero.**

| | Test | Pass |
|---|---|---|
| 1 | **False trips, real thresholds,** switching at full current, duty and direction changing all the time | **none in 100 hours on each board,** 300 in total. At least 10 of the 100 hours hot and 10 at 59.3 V |
| 2 | **False trips with the phase trip lowered,** same switching | see below: levels found first, then **no false trip in the hours that follow from them** |
| 3 | Disturbance after an edge, scope on TP_IA to TP_IC, 100 MHz or more | at most half the distance from full current to the lowest trip, never above 45 mV (1.5 A) |
| 4 | Real trip, ramp through the threshold at a known rate, 50 per phase and direction, some timed right after an edge and some between two close edges | all trip, at 34.5 to 36.6 A, corrected for the rate |
| 5 | Delay from the crossing to the last gate below 2 V, in test 4 | **every one at most 4.0 us plus the filter.** Above that: stop and look for the cause, even though the reserve is larger |
| 6 | Low-side trip, current from the bridge to ground, 50 per leg | all trip, at 45 to 55 A |
| 7 | Low-side comparators in test 1 | no false trip either. The latch does not say which one tripped, so record TRIPn with all six amplifier outputs |

### Hours at the lowered trip

Goal for a leg: fewer than one false trip in **1,000 robot hours with twelve drives**, so one in 12,000 hours per drive. With 95 % confidence and no trip seen, that takes three times as long: **36,000 drive hours at the real level. Not testable.** The 300 hours of test 1 alone show only one in 100 hours per drive, one in about 8 hours for the robot.

So the trip is lowered until false trips do appear, which shows how fast they get rarer per ampere:

1. Lower the trip in steps, at full current, until at least three levels give 10 or more false trips each. Across TP_HI and TP_LO: 43k = 33.6 A nominal, 27k = 32.5 A, 20k = 31.5 A, 16k = 30.6 A, 13k = 29.7 A (C).
2. From those rates: by what factor does 1 A make them rarer? Use the lowest value that the scatter allows.
3. Run at 2 A below the real level for these hours, all boards added up, **without a false trip:**

| 1 A makes false trips rarer by | Hours needed at 2 A below |
|---|---|
| 3 times | 3,600: fail, change filter or current |
| **10 times** | **360, so 120 on each of three boards** |
| 30 times | 36 |
| 100 times or more | 30, never less |

**The lowered-trip test does not cover loose contacts.** It holds only for disturbance that gets steadily rarer with distance, such as switching noise. A loose contact, a cracked joint or a discharge does not follow it. The shake test below is for contacts and joints. Test 1 is there for the rest, and it cannot show more than its 300 hours. Longer running on a stand adds to it. The first robot hours belong on a stand or a tether.

### Shake test, for loose contacts and cracked joints

The levels are a proposal (E), not taken from a standard or from the robot. **Measure the acceleration at the housing on the first robot and repeat the test if it is higher.**

- **Two complete boards,** mounted as in the motor: same screws, thermal pad, cover and the real wires with their strain relief. First 20 temperature cycles from -10 to 85 C, without power.
- **Shaking:** random, 10 to 500 Hz, 5 g rms, one hour in each of three directions. Then 18 shocks of 30 g for 11 ms, three each way per direction.
- **Running meanwhile:** 50.4 V, bridge switching into a coil at 15 A peak, trip at its real level. For 10 minutes per direction at full current.
- **Recorded:** latch state, nFAULT, resets, CAN errors, the sum of the three phase currents, and 3.3 V with a fast scope trigger.
- **Pass: no trip, no reset, no lost CAN message, no jump in the current sum above 2 A, no dip on 3.3 V below 3.0 V.** Afterwards the resistance from pad to pad of every power path has changed by less than 5 %, and no crack shows under the microscope at the shunts, the bus capacitors, the large inductor and the wire pads.
- One event is a failure. Find the cause, fix it, start again with two boards.

### Proof that every protection works (audit)

The tests above show that nothing trips by mistake. These show that everything trips when it must. On a complete board, limits set beforehand:

| | Test | Pass |
|---|---|---|
| 8 | Start and restart at 36 V, 100 times cold and 100 times at 85 C. Then ten bus dips each to 20, 12 and 5 V, 1 to 200 ms long | starts every time within 1 s. After a dip: running, or off and tripped. Never on and off by turns |
| 9 | Trip each path once for real: freeze (while running, U1 halted), sum, U2's FET monitor at 0.3 V, U7, overvoltage with firmware halted, U2 losing its supply while running | all gates stay off. **Neither a restart of U1 nor a pulse on ENABLE releases it.** U2's FET monitor alone may be released by ENABLE, that is how the chip works |
| 10 | False trips of U2's FET monitor at full current, board at 85 C, 10 hours | none |
| 11 | Short in the motor wires through about 20 uH, 10 times, 50.4 V then 59.3 V | trips, board works afterwards, **drain to source at each FET below 90 V, spike included** (audit), measured right at its pins, slope on VM below 2 V/us |
| 12 | Voltage at the INA241 inputs during dead time, at 30 A | never below -5 V |
| 13 | Standing still with 30 A in one phase: 2.7 W in a 3 W shunt | resistor stays within its maker's derating curve at the measured board temperature. Otherwise firmware limits current or time at standstill |
| 14 | Start test of PROTECTION.md, with UC4's supply lifted, with its fourth output lifted, with one phase output of UC1 and of UC2 lifted, **with each of UC2's two sum outputs and each of UC3's three outputs lifted in turn** | refuses to start every time. **Until this is passed, no motor runs on the board outside the bench** |
| 15 | Sum trip level, both directions, 20 times each, current into one phase that does not come back through the others | corrected for the rate: **7 to 9 A is good, 6.5 to 9.5 A needs a look, outside is a fail.** Calculated 8.0 A, 7.4 to 8.7 A with tolerances (audit). The start test only shows that this trip is alive |
| 16 | **U2 with COAST set,** needed for the freeze steps of the start test: read the three current amplifiers, release the latch, hold each high-side input high | amplifiers stay at 1.65 V, the latch releases, no FET turns on, U2 reports no fault of its own, LATn falls after 55 to 73 us |
| 17 | Overvoltage trip level: raise VM slowly from 58 V, bridge switching without a motor, input switch's own overvoltage cut-off bypassed, 20 times | trips at 60.5 to 62.6 V, every time |
| 18 | Input switch U7: short-circuit level, overcurrent level and time, 20 times each. Temperature trip once, by heating QT | 35 to 45 A; about 22 A for about 5 ms, both limits to be set after the simulation; about 150 C. Stays off until 48 V is taken away, once its latch is drawn |
| 19 | torc without supply, 60 V on one, two, then all four joint sensor wires, then those four and the winding sensor's wire, 10 s each, also while 48 V is switched on and off | V3 never above 3.6 V, all six gates stay below 0.5 V, latch tripped once V3 is up, board works afterwards |
| 20 | **RV3 in place** (audit), on every new board and at every service: supply off, all cables off, wait until V3 is at 0 V, ohmmeter from V3 to ground, both ways round. Nobody would notice an open RV3, and then nothing holds V3 down if the sensor wires touch 60 V | about 195 ohm (calculated, resistors only). Without RV3 about 1.7 kohm, less if the chips conduct. Note the first good board's value; **more than 10 % above it is a fail** |
| 21 | **Burn test, one of its runs** (audit): VM shorted at a clamp while the motor is turned from outside at full speed and kept turning. The other runs of the burn test are still to be written. **Needs its own written procedure and the yes of Cam and audit first** | the board may die, but nothing burns: no flame, nothing burning drops off |
| 22 | **Can an open clamp be found on the board?** Needs all three clamps, so after DVM3 is drawn. Steps and limits: `schematic/PROTECTION.md`, "Testing each clamp on the board". At most 0.25 V between GND (plus) and VM (minus), measured at U2's pins. Warm each clamp in turn by about 20 C. Then, for each of the three places: take the clamp off and warm the empty place (the zero), fit one known to be open and warm that. At least 3 boards or sets of parts | the weakest good clamp changes the current at least 3 times as much as an open one, in each of the three places (audit). Otherwise the clamps come off at service |

A half bridge covers one phase at a time. The sum threshold needs all three: repeat test 1 on a complete board for at least 100 hours before a leg carries weight.

## Open before the board is final

1. Simulation, requested: bus ripple at 30 A with 18 and 26 capacitors, and frozen outputs without the freeze detector.
2. **Bench test on a switching half bridge, before any robot use:** pass mark in section 6. INA241B1, and TMCS1123A1 as the fallback.
3. JLC's way to get the INA241. Stock is checked live before an order.
4. Final placement after the motor pads and the capacitor count are settled. The phase shunts sit in the 30 A path.
5. **Voltage peaks at the bridge FETs are provisional (multisim, 2026-12-22).** Its runs had no stray inductance in the bridge or at the clamp. Not valid: drain-source peaks while switching and at the 45 A turn-off, and the negative swing at U2's phase pins. The FETs are 100 V types. Audit's limit is **90 V at the FET itself, spike included.** Bus peaks and the way to get under it: next section. **No layout is finished before the run with stray inductance.** Loop in the present, unrouted placement, measured round the pads from the nearest 10 uF capacitor: phase A 42 mm, B 57 mm, C 47 mm; from the nearest 100 nF 43 to 45 mm. The clamp DVM sits 32 to 47 mm away. Estimate: 5 to 10 nH with an unbroken ground plane right below, 20 or more if the plane is cut there.

## Bus peak after the bridge opens, and the 90 V limit (2026-12-22)

After the bridge opens, the motor current runs through the clamp DVM. The capacitors set how fast the bus rises, **the clamp sets how high.** All values: one hot 5.0SMDJ54A at the top of its breakdown range, 26 capacitors 35 % low, highest real trip, full back-EMF. The clamp's worst part cannot be ruled out, it is within its sheet.

| Case | Current | Bus from | Bus peak | Still possible? |
|---|---|---|---|---|
| Low-side sensing, 240 uH | 51 A | 57.5 V | 89.0 V (S) | no, replaced by phase sensing |
| Low-side sensing, lower inductance | 57 to 88 A | 57.5 to 59.3 V | **89.9 to 96.1 V** (S) | no, same reason |
| **Phase sensing, about 50 uH** | 45 A | 59.3 V | **82.0 V** (S) | yes, when a trip meets full speed |
| **Phase sensing, 240 uH** | 40 A | 57.5 V | **about 85 V** (C, not simulated) | yes. The current lasts longer and heats the clamp more |
| Phase sensing, 12 to 18 capacitors | up to 45 A | up to 59.3 V | 83 to 86 V (S) | only with fewer capacitors |
| Working limit of 59 A | 59 A | 59.3 V | **87 to 92 V** (C) | not reached by a known case, but it was allowed |
| Hard short on the board or in the motor wires | 120 A and more | any | over 90 V | yes. "May die, must not burn", see the burn test |

**So every simulated case over 90 V belongs to the sensing we dropped.** But 82 to 87 V leaves only 3 to 8 V for the spike, and **59 A no longer holds as a limit with one clamp.** The supply lead was 1 to 3 uH; it hardly matters here.

What helps, for 40 to 45 A and for 59 A:

| | Bus peak | Heat | Space and cost |
|---|---|---|---|
| Today, one clamp | 81 to 87 V, 87 to 92 V | - | - |
| Two of the same clamp in parallel (drawn: DVM, DVM2) | 73 to 79 V, 77 to 81 V (C, both at the top of their range) | none in operation | 10.4 x 6.3 mm more, about $0.30 |
| **Three in parallel (audit decided, DVM3 not drawn yet)** | **71 to 76 V, 73 to 78 V** (C, all at the top of their range) | none in operation | 10.4 x 6.3 mm more again, about $0.30 |
| Clamp one step lower, 5.0SMDJ51A | about 4 V less | starts at 56.7 V, so it conducts at bus levels allowed today: **no** | same |
| More capacitors | hardly less, they fill within microseconds | - | - |
| Slower turn-off | same bus, but smaller spike | half the gate current: about 0.3 W more per phase at 28 A (C) | none |
| **120 V FETs, ISC030N12NM6** | same bus, limit 108 V by the same rule | less: 3.04 instead of 4.0 mOhm. Output charge 139 instead of 75 nC | about the same size, **land not compared,** stock and price not known |
| 150 V FETs, BSC093N15NS5 | same bus, limit 135 V | **2.3 times the conduction heat:** 10 instead of 4.3 W in the worst FET standing at 28 A (C) | same size. **No:** too hot |

- Parallel clamps do not share evenly: the lower one takes more. The bus then stays below these values, but that one part gets hotter. To be checked in the run.
- FETs with a higher voltage help only the FETs. The bus capacitors stay 100 V parts, U2 102 V.
- **Spike, rough (C):** at 200 mA gate current about 1.4 V per nH, at 300 mA about 2.2 V per nH. **Plan the loop for 6 nH at 200 mA or 4 nH at 300 mA** (audit): the bus can reach 81 V at 59 A, which leaves 9 V.
- **Order:** three clamps and a tight loop first. If the run says that is not enough, slower turn-off, then 120 V FETs.

**What the run has to show** (audit), each with the loop at 5 and 10 nH and the gate current really used:

| | Case | Limit |
|---|---|---|
| 1 | three clamps at the top of their range, hot, up to 59 A | at most 90 V |
| 2 | two clamps, one missing, up to 59 A | at most 100 V, 90 V is the aim |
| 3 | one clamp, two missing, 45 A (the highest known trip) | at most 100 V. Above 45 A: may die, must not burn |
| 4 | uneven: one clamp at the bottom of its range, the others at the top | the low one survives on its own, hot |
| 5 | 240 uH at 40 A, one clamp | none, it checks the estimate of 85 V |

All voltages at the FET's own pins, spike included. Estimate with 9 V of spike, for 45 and 59 A: three clamps 85 and 87 V, two 88 and 90 V, one 96 and 101 V.

**59 A stays withdrawn with one clamp, and open with two or three until this run.**

**Aim for the placement, whatever the run says** (audit): 10 uF and 100 nF capacitors right at each half bridge, VM pad at the high-side drain, ground pad at the shunt, unbroken ground plane directly below, no vias in between. All three clamps next to the bridge, each with its own short return. The present 42 to 57 mm are too long.
