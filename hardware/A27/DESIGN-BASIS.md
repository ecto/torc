# A27 design basis (2026-12-22): IN PROGRESS, DO NOT ORDER

Work resumed on 2026-12-22: Cam wants the board finished. The stated need is 30 A peak, so **option 4** below is the working target. Cam has not picked an option by name. **Shape: round board in a rear bay, limits to be agreed with the motor side.** It replaces the 60 x 63 mm outline below. Routing starts once the blocking open items are closed and the outline is agreed. Ordering needs separate approval.

**Nothing here has been measured.** Each figure is marked:
- **S** = simulated (circuit simulation of the board, or a separate current-growth simulation)
- **C** = calculated by hand or from data sheets
- **E** = estimate or assumption

The committed board files are the older f46e6cc layout. **None of the changes below are in them.** The circuit of the 30 A version is drawn in `schematic/torc-a27-30a.loon`, with phase-wire sensing. That layout also has mirrored J4/J5 and an undersized input path; see `fab/jlc/README.md` and `POWER-COPPER.md`.

## Basis for all current figures

- 12S pack, 50.4 V full. Back-EMF up to the full pack voltage.
- **Limit of this board: the motor needs at least 240 uH per phase, hot and at the trip current.** Data sheet values are usually small-signal and higher.
- **A motor below 240 uH per phase is not covered (C, 2026-12-22).** Current grows faster while a phase is hidden. Growth after the trip is about 8.9 A x 240 uH / L, so the turn-off current is about 42.7 A plus that. Against the 59 A limit with 26 capacitors, L must stay above about 130 uH with no margin, 160 uH with 3 A. Simulated (S): 63.8 A at 112 uH and 59.3 V, so too much. The only way found to allow less is sensing in the phase wires (45 A at about 50 uH, S); 48 kHz PWM does not help (S). **Decided: phase-wire sensing goes in; circuit and values in `PHASE-SENSING.md`.** The trip section below still describes the low-side version.
- **Bus capacitors 35 % below their data sheet curve** (C): 10 % tolerance, 22 % X7S temperature change and about 7 % ageing, all at worst.
- Current-sense error 4 % + 0.5 A (E).
- **The limit:** U2's drain-sense pin allows 2 V/us. If the bridge opens under current, the motor current charges the bus capacitors, so the current at turn-off sets the rate. With fourteen 10 uF parts the limit is about 33 A (S: 34 A passes, 36 A fails).

## Options

| | Peak | Added parts per board at 100 (C) | Smallest outline where the parts fit (C) | Trip without firmware? |
|---|---|---|---|---|
| 1. 14 capacitors, firmware trip as today | 11-13 A (C) | $0 | 60 mm round | no |
| 2. 14 capacitors + hardware cut-off | 18-20 A (S/C) | about $2.80 | 60 x 61 mm | yes, with the freeze detector |
| 3. 20 capacitors, firmware trip as today | 24 A (C) | about $3.30 | 60 x 61 mm | no |
| **4. 19 capacitors + hardware cut-off** | **30 A** (S/C) | about $5.60 + freeze detector | **60 x 63 mm** | yes, with the freeze detector |

- Prices are on top of about $6 for the input protection, clamp and first 14 capacitors.
- Outlines come from land and body checks only. Nothing is routed; expect a few mm more. The freeze detector and the larger bypass resistor are not in the fit check.
- **Interface question for the motor side: option 4 does not fit the 60 mm round outline.** The board grows at the motor-lead edge.
- Lower figures in options 1 and 2 allow for 17 A still arriving from the supply at turn-off. They used a hand limit of about 30 A; simulation later gave 32 A, so they are slightly low.

- **Option 4 has changed since this table:** 26 capacitors instead of 19 and 3 mOhm shunts, see the trip section below. The table keeps the older figures.

## Circuit for option 4

- **Bus (VM):** twenty-six (was nineteen) 10 uF 100 V X7S 1210 (Samsung CL32Y106KCV6PNE, C22380050) and **two 5.0SMDJ54A clamps in parallel, a third decided but not drawn yet** (audit, 2026-12-22, see `PHASE-SENSING.md`, last section). With one clamp, at 45 A turn-off, 14 capacitors, hot, highest-voltage part (S): 88 V on VM, 3.65 kW. About 4.5 kW is available hot (E, from typical curves).
- **U2 VM and U6:** on a 60 V follower rail, because their limits are 80 and 70 V.
- **Input:** TPS48111 (C17558994), 1 mOhm shunt, ISCP 2.1k (35-45 A), IWRN 53.6k and RSET 100 ohm (about 22 A), TMR 330 nF with 100k (about 5 ms). **It latches off only while VM stays up; otherwise it tries again after about half a second,** see `schematic/PROTECTION.md`.
- **Input gate:** PD straight to PGATE, PU through 150k, BST 220 nF, R18 47k, C35 100 nF to GND, 15 V Zener from PGATE to PSRC.
- **Input clamps:** 5.0SMDJ58A (not found in stock; the 5.0SMDJ54A is proposed instead, not simulated) and 22 nF + 10 ohm from VBUS48 to GND. 100 ohm into VS; small low-leakage diodes from GND to VS, CS+, CS- and ISCP (those pins allow only -1 V).
- **Overvoltage detector:** TLV431B, 100k / 2.05k 0.1 %, 10 nF, trips at 60.1-63.3 V over temperature (C). It needs hysteresis, see below. **Wiring, new:** it pulls down a node ENK between 100k from VBUS48 and 10k / 10k to GND, with a 5.1 V Zener; the middle of the two 10k feeds EN/UVLO. Its lowest output is about 1.25 V, too high to switch EN or INP off directly, so EN gets half of it. Normal turn-on is then at about 14 V.
- **Hardware cut-off:** two TLV9024 quad comparators as window comparators on the three current amplifiers and on their sum, a latch, and a buffer that forces all six gate inputs low. Amplifier gain 10. About 2-4 us from a visible crossing to bridge off (E).
- **Trip, corrected 2026-12-22.** 34 A is the lowest value the hardware may ever trip at, not the nominal. The amplifier input offset is +/-3 mV and the comparators do not get firmware's zero calibration. On the summed currents three offsets add up. Gain 10, all errors at worst (C); turn-off current with PWM running, 240 uH, 4 us to bridge off (S, two seeds, half step agrees within 0.2 A):

  | Shunt | Phase trip, nominal | Phase trip, highest real | Sum trip, nominal | Sum trip, highest real | Worst turn-off | Shunt heat, all three |
  |---|---|---|---|---|---|---|
  | 2 mOhm | 36.2 A | 40.0 A | 39.2 A | 46.1 A | **54.9 A** | 1.4 W |
  | **3 mOhm (proposed)** | 35.5 A | 38.5 A | 37.5 A | 42.7 A | **51.6 A** | 2.0 W |

  Turn-off limit, scaled from about 45 A with 19 capacitors, 35 % capacitor loss included (C). The second column adds the lower capacitance at 59.3 V, the highest fault level:

  | Capacitors | From 57.5 V | From 59.3 V |
  |---|---|---|
  | 19 | 45 A | 43 A |
  | 22 | 52 A | 50 A |
  | 24 | 57 A | 54 A |
  | **26 (proposed)** | 62 A | **59 A** |

  **22 capacitors do not hold.** 26 with 3 mOhm leaves about 7 A. Four more cost about $2.20 per board (C). The amplifiers stay linear to about 47 A. Earlier figures (44-45 A at turn-off) used too small an offset.
- **No brake on the board.** R30A-C, Q9, U9, C49, R31, R32 and R40 go.
- **J4 and J5:** corrected lands and CAN order as in `fab/jlc/README.md`.

## Faults (option 2 figures, trip 23 A; the types behave the same in option 4)

| Fault | Current at turn-off | Covered? |
|---|---|---|
| Motor overcurrent, PWM running, any wrong duty firmware allows | about 33 A (S); up to about 8.5 A above the trip | yes |
| Outputs frozen with two or three high sides on | 68-74 A, no trip in 400 us (S) | only with the freeze detector: about 35 A (C) |
| Phase to phase through 20 uH or more | about 32 A, 2.3-2.8 V/us with the supply connected (S) | borderline |
| Phase to phase, hard | 120-310 A in about 2 us, 4-9 V/us (S) | **not survivable** |
| Phase to ground, hard | 235-430 A, 5-6 V/us (S) | **not survivable** |
| Phase to bus, hard | about 120-310 A (by analogy, E) | **not survivable** |

- **Why some faults are invisible:** the shunts sit under the low-side FETs. A phase is visible only while its low side is on. This also applies to the comparators inside U1.
- **Phase to ground:** the TPS48111 is too late. The capacitors feed the short first; the supply current reaches 40 A only after about 4-17 us (S), and the TPS48111 opens the input, not the bridge.

### Hard shorts: may destroy the board, must not start a fire

Accepted as a requirement. **Evidence is missing, and it is needed before any order.** What clears the fault once bridge FETs have failed shorted (C):

| What clears it | Acts at | Time | Notes |
|---|---|---|---|
| TPS48111 on the board | 35-45 A | up to 1.6 us, plus FET turn-off | only if Q7 and Q8 still work |
| | about 22 A | about 5 ms | |
| Port of the robot's power board | 25-32 A | up to 1.6 us, plus FET turn-off | retries by itself after about 340 s |
| | about 20 A | about 0.2 s | |
| Supply fuse PV-20A10F | 400-900 A (stiff pack) | melts in about 0.1-0.3 ms | |
| | 100 A | about 0.2 s | |
| | 50 A | about 5 s | |
| | 30 A | minutes | |
| **Nothing** | **below about 20 A** | **never** | **a partly shorted part can take up to about 1 kW** |

- **Hot meanwhile:** the failed FETs, then the shunts, the input copper and the XT30 contacts.
- **Open gap:** a resistive fault below about 20 A is not cleared by any hardware here. Possible answers are a board temperature cut-off that opens the input without firmware, or an average current limit. Neither is designed.
- **To test:** a board with one shorted leg, on a fused pack and on a current-limited supply at 10, 20 and 30 A, watched for flame and temperature.

## Bus voltage levels

Working basis, agreed in writing by the supply side. **Firmware accepts it only while the supply brake works, not as the plan for a failed brake. Not final.**

| Real voltage | Nominal | Range |
|---|---|---|
| Pack, highest normal | 50.4 | - |
| Pack stops charging | 51.0 | 50.7-51.3 |
| Pack cuts off, robot loses power | 51.6 | 51.4-51.8 (51.0-52.2 outside 0-60 C) |
| Supply brake on, sensed at each limb output | 53.2 | 52.56-53.84 |
| Supply brake off | 52.6 | 51.97-53.23 |
| Regen taper starts | 56.4 | 55.27-57.53 |
| Regen fully off, motoring continues | 57.5 | 56.35-58.65 |
| Fault, bridge off | 58.1 | 56.94-59.26 |
| Fault without delay, even when motoring | 58.8 | 57.92-59.68 (at +/-1.5 %) |
| VM clamp starts | 60.0 min at 25 C | about 58.5 at 0 C (E) |

- Board levels assume a +/-2 % reading, except the 58.8 V row. **+/-1.5 % is the requirement.** If firmware cannot reach it, keep the levels, drop the motoring delay (up to 10 ms above 58.1 V) and raise the question again.
- **With a failed supply brake these levels do not keep motoring boards alive** (S, firmware's simulation, two braking and two motoring boards): the motoring ones faulted in every case from 1 to 5 mF when readings differed by +/-1.5 %, even with the 10 ms delay. A board reading 1.5 % low lets the bus reach 58.4 V, which one reading 1.5 % high sees as 59.3 V, above the 58.8 V immediate fault. With equal readings it works from 1 mF (2 x 10 A) or 3 mF (2 x 20 A). So the regen limit sent by the supply has to do this job.
- **Known behaviour:** on long cables above about 15 A the taper can start before the supply brake has taken over, and braking weakens. The fault stays at least 1.1 V clear (C).
- A cold clamp can conduct below the fault level. It warms and limits itself after about 0.4 J at 0 C and 1.1 J at -20 C (C, checked twice).
- The supply brake needs at least 1,000 uF at end of life. It does not exist yet.
- The table assumes that energy cannot return to the pack. Redo it if that changes.

## Requirements on the supply

- 12S max, fused, 20 A. Fuse, holder and first power-up: `fab/jlc/README.md`.
- A working hardware brake sized for the whole robot's regeneration, which reports a failure. If it fails completely, this board can only stop adding energy itself. It cannot hold other motors below 60 V.
- Current budget per supply port: 17 A for up to 1 s, 10 A average over 10 s, shared by all boards on it. Each board also needs a fixed cap that does not depend on CAN; 7 A with three motors is a proposal.
- Regen limit from the supply: zero before the first message, reduced when the message is lost, zero when the brake has failed. The reduced figure is open; 1 A for at most 1 s was proposed.
- Silent CAN means coast: 0.1 s without a command, then a latched fault. A loaded joint falls.

## Open items

1. **Freeze detector (part of the 30 A design):** watches for a high side that stays on too long, one timer per leg on the high-side input before the buffer. Not for a missing low side: all low sides are off in valid idle states.
   - At full modulation the high-side input is high for at most 40.1 us and low for at least 1.54 us; the low-side input is high for 0.54 us. Dead time (0.5 us) delays only rising edges (firmware, corrected).
   - Draft: 22.6k and 2.2 nF C0G, threshold 0.72 of the 3.3 V rail, reset through 150 ohm and a low-leakage silicon diode (BAS416). Trips after **45-71 us** (C: 1 % resistor, 5 % capacitor, 1 % threshold, 0.55-0.80 V left by the diode).
   - **No Schottky diode.** Their hot leakage charges the capacitor and shortens the time. The BAS70 leaks about 0.4 uA at 85 C but about 18 uA at 125 C (data sheet curve, typical, no maximum given); a BAT54 leaks far more.
   - Turn-off after a freeze that starts at up to 32 A: 47 A at worst (S, 70 us timer; 48 A at 76 us). A freeze during an overcurrent is not covered.
2. **Overvoltage detector hysteresis:** it reconnects about 170 us after a trip with VM still about 6 V higher (S). No values chosen.
3. **Short on VM at plug-in (blocker, drafted, not simulated):** without a bypass Q7 goes about 50 times over its safe area (S).
   - 2.0k (was 2.2k) from VBUS48 to VM charges the capacitors: about 0.6 s to 44 V, 0.26 J, 1.3 W into a permanent short, 1.7 W at 58 V (C). 2 W surge part.
   - INP comes from VM through a 15 V Zener and 100k / 36k, with a 12 V clamp on INP. Q7 turns on once VM passes 18-24 V and off below 17-23 V (C: 5 % Zener, its drift from -20 to 105 C, INP limits). Required: off at 28 V or less, tolerance and cold included. A 20 V Zener would reach 28.4 V when hot. **Any fault on VM below about 1.15k keeps the board off at 50.4 V**, so this also catches partial shorts, not only hard ones. Without the clamp INP would reach 19.7 V with VM at 88 V, against a limit of 20 V.
   - U6 must not start before Q7 is on: it draws more power than the bypass can supply, and VM would stall. So U2 stays asleep (ENABLE low), and U6 starts only after INP. **Corrected 2026-12-22 (audit):** EN followed INP through 100k and 470 nF, but EN can switch on at 1.10 V while INP may need 2.0 V. In a simple time model (`schematic/start.ts`, C) 101 of 270 tolerance corners then hang at 36 V, VM near 18 V, and 16 at 50.4 V. EN now has its own divider from the 15 V Zener: INP is at 2.04 V before U6 can start. No corner fails from 28 V up; the slowest start at 36 V takes 0.6 s. U6 stops at VM below about 23 V, up to 24.7 V with the highest Zener and hot, so there a little before the planned 24.5 V fault.
   - **EN's limit is U6's input + 0.3 V (audit).** When VM collapses, the 470 nF would hold EN above it. A diode to VF alone still leaves 0.6-0.9 V, so EN sits behind it on a divider: at most 0.27 V (C).
   - **U2's supply pin now has 13.3 uF nominal** (audit; its sheet asks for 10 uF, there were 3.3). RVF, 22 ohm before the follower, limits what flows back through QF when VM collapses to 2.7 A; QF is rated 6 A pulsed. It costs about 1.3 V at 60 mA (E). RVF takes about 25 mJ in 0.3 ms (C), its pulse rating is still to be checked.
   - To check: EN against VIN + 0.3 V when the supply is removed, repeated restarts after a fault that clears itself, brown-out at low pack voltage, the overvoltage detector on the same node.
   - It protects at plug-in only. A part that fails while running is item 8.
4. **Supply current added at turn-off: simulated (S).** Highest phase current that stays under 2 V/us at 50.4 V, capacitors 35 % low, 1 uH and 40 mOhm of lead:

   | Supply current | 14 capacitors | 19 capacitors |
   |---|---|---|
   | 0 A | 49 A | above 48 A |
   | 10 A | 39 A | 55 A |
   | 17 A | 32 A | 49 A |

   - Rule: phase peak + supply current stays under about 49 A with 14 capacitors, about 65 A with 19. If the supply current ripples, use its peak; that ripple is not simulated.
   - With 14 capacitors, motoring at 17 A is slightly tighter than braking (32 A against 34 A). With 19, braking stays the tighter case, so option 4's limit of about 45 A does not change.
   - Bench check: scope VM to ground while disabling the bridge at a known supply and phase current, starting low. The slope in the first microsecond gives the real capacitance.
   - **Pass limit for that check with 26 capacitors: 1.1 V/us at 48 V, scaled to 52 A** (C), not 2 V/us. At 59 V the capacitors have about 1.26 times less capacitance than at 48 V (curve of a sister part), and hot and aged ones another 28 % less. New parts at room temperature should give about 0.75 V/us, so about 0.2 V/us at 15 A.
   - The slope scales with the current, **the peak voltage does not**, because the clamp takes over. From 48 V at 15 A the bus stays near 60 V. Read the peak again at each step. 88 V is the simulated peak at 45 A with 14 capacitors, not a damage limit; the lowest limits are 100 V (FETs, capacitors) and 102 V (U2).
5. **Bus reading within +/-1.5 %:** needs VREFINT correction plus one calibration point per board: 1.4 % with all errors added (C, firmware). VREFINT alone gives 2.4 % added up, so **the +/-2 % ranges above are not guaranteed without calibration either.** Ripple is estimated at 4-8 V peak to peak (E); averaging over a period is possible and adds about 21 us plus the wait for the next tick.
6. **Outline and height:** round, 78 mm, in a rear bay, parts at most 3.3 mm high. **All parts fit (placement on paper, `placement/`, not routed):** 243 items including 26 bus capacitors and 40 test pads fill about half of one side. Only the encoder sits on the back.
   - Checked: at least 0.24 mm between outlines, 0.5 mm to the edge, capacitor edges at least 3.6 mm from a screw centre. USB overhangs the edge at its corners on purpose, toward its slot.
   - New parts, stock, footprints and second sources: `placement/PARTS.md`. Coordinates: board centre, x right, y up, seen from the parts side. B1-B26 are the bus capacitors.
   - Eight M2.5 screws on radius 28 mm. Six would strain the board more under the thermal pad.
   - XT30 connectors do not fit. Power, CAN and phases become solder pads.
   - **Current past the encoder: solved by placement.** The input switch now sits beside the bridge. The encoder senses only fields parallel to the board, at least 30 mT; its magnet gives about 90-105 mT there (C). Error by hand (C, strips without iron; magnet 90 mT):

     | Path | Error, shaft degrees | Copper loss at 100 C | Length |
     |---|---|---|---|
     | Old: switch right of the encoder, 25 A straight to the farthest leg | 0.53 | 0.4 W | 37 mm to the nearest leg |
     | **New: switch beside the bridge, 25 A** | **0.005** | **0.1 W** | **8 mm** |
     | All bridge currents together, new | 0.007 | | |
     | Feed-through 20 A straight across, supply alone | 0.51 | | |
     | Feed-through straight, return on top | 0.09 | 1.0 W at 20 A | 68 mm |
     | **Feed-through round the edge, return on top (chosen)** | **0.003** | 2.1 W at 20 A, 0.5 W at 10 A | 99 mm |

     For comparison, the encoder's own linearity is stated as 0.07 degrees (MT6835) or 0.1 degrees (MT6826S), typical, and only after self-calibration. The feed-through strip is 8 mm wide at radius 33 mm on the right-hand side, supply on F and In1, return on In2 and B. It passes under the USB socket. The motor's own field is a separate check.
7. **Reversed supply:** TVS survival against the fuse is likely but not proven. Not simulated.
8. **Resistive faults below about 20 A (blocker), candidate found:** U7 (TPS48111) has a temperature input for one MMBT3904 on the board. It opens the input at 150 C (140-160 C) and stays off until its EN or supply is cycled, without firmware. Limits: one spot only, and Q7/Q8 must still work. Whether it is fast enough and where it has to sit comes from the requested simulation. More spots would need NTCs and comparators pulling INP low. The burn test stays.
9. **Heat (C, not simulated, 12-18 K/W from one FET to the housing assumed, 24 kHz, highest on-resistance):**

   | Housing | Running, 30 A peak: FET | Running, FET at most 110 C | Standing still, one phase at 30 A: FET | Standing still, FET at most 110 C |
   |---|---|---|---|---|
   | 70 C | 96-110 C | 30-38.5 A peak | 119-150 C | 20.5-26.5 A |
   | 85 C | 112-126 C | 22-28.5 A peak | 136-168 C | 15-19.5 A |
   About 19 W of loss at 30 A peak (E). U1 (STM32G431CBT6) is limited to 105 C junction. At about 0.2 W (E) and 58 K/W that allows about 93 C next to it; the 85 C ambient figure applies at maximum dissipation only. J6 is rated to 85 C, Y1 to 105 C, U3 to 125 C, U4 to 150 C. The 125 C grade in the same package (CBT3) was out of stock everywhere checked on 2026-12-22; the LQFP-64 version (STM32G431RBT3) had about 660 at LCSC. **Design target: housing at most 70 C.** Working limits at standstill: 15 A without a time limit, 30 A for 2 s from rest, then reduced gradually. The same after a long 15 A hold is a goal, not a requirement. Both are unproven; if the heating curves do not allow them, current or time gets lower and the 125 C junction limit stays; from 80 C reduce, do not stop. **Firmware today refuses to arm at 85 C on the NTC and cuts current to zero at 100 C, so the drive would not start at an 85 C housing.** Nothing protects a motor standing still at 30 A yet; a heating model per phase is planned and needs simulated or measured heating curves.
10. **PD to SRC reaches about -0.7 V in simulation** against -0.3 V. It may be the model.
11. **Motor inductance** must be measured before any motor runs at full rating. **Its inductance at 30 A, hot, is measured before 30 A are allowed.**
12. **D6:** three parts lists name three different LEDs: `torc-a27-bom-lcsc.csv` XL-1515RGBC-WS2812B (C48586673), `fab/jlc/torc-a27-jlc-bom.csv` SK6805-EC15 (C2890035), `fab/torc-a27-bom-circuithub.csv` IN-PI15TAT5R5G5B. The first is the newest choice, because the SK6805 needs 0.78 x VDD at its data input, more than U1 can guarantee. The footprint is drawn for the SK6805, and the pinouts differ. Settle the part, then its footprint and rotation, and make all lists agree.
13. **Cut-off time:** settling from 1.6 to 2.6 us changes the turn-off current by 0.2 A at most (S). An independent simulation is requested.
14. **Polarity section of the README:** independent check requested, no answer yet.

15. **What firmware needs from the board:**
    - Latch pulls nFAULT low (open drain), state on PC13. **It is set after every power-up and wake-up. Firmware releases it with PB5 high and a rising edge on PB6, only once the trip condition is gone.** ENABLE does not touch it. See `schematic/PROTECTION.md`.
    - Gate buffer: outputs low at power-up and while U1 is in reset. See item 19.
    - Filter between amplifiers and U1: none at first, up to 1 us if the bench needs it.
    - A VM test pad with a GND pad beside it, reachable with the cover off, for one calibration reading per board with a 0.1 % meter. Part of the list in item 20.
    - D6: one part with matching footprint and rotation.
    - Continuous current rating, then the final netlist commit.
    - The battery-side divider (R37-R39, C48) stays: firmware compares it with VM before it raises ENABLE.
16. **Low supply voltage, levels accepted, not built.** The pack lowers its current limit gradually; that is the main limit. A healthy pack can be below 36 V under load, down to about 32.4 V, and 33 V for 0.3 s in a stumble is to be allowed. So reducing from 36 V would take torque away at the worst moment. Levels: arm above 36 V, reduce motoring from 29.5 V to zero at 27 V, fault at 26 V after 0.5 s, fault at once at 24.5 V (23.9 V real with a 2.4 % reading error). The input switches off at 23 V at most, see item 3. Braking keeps working. Today's code faults at 20 V.
    - **The board works at 24 V (C, data sheets):** the 60 V follower drops up to about 4 V (E), so U2 and U6 see about 20 V. U2 needs 9 V and gives full gate voltage from 15 V, U6 needs 4 V, U7 3.5 V. U7's EN/UVLO is on at about 14 V.
    - **Supply current limits first, at any voltage:** 30 A phase current at full modulation draws up to 24.7 A, and U7 switches off, latched, after about 5 ms at about 22 A. A sagging pack gets there sooner, because the same power needs more current. So the per-drive supply current limit must always be active and stay clearly below 22 A. Firmware plans 17 A as an upper bound that no command can raise, about 15.6 A after its error reserve. It aims to react within 3 ms. A sudden jump in speed or load at high current is not simulated.
17. **Temperature reduction, accepted, not built:** from 80 C at the NTC, zero current at 90 C, fault at 93 C. The top follows from U1 (about 93 C next to it), not from the FETs. Arming gets its own limit, planned at 80 C and never below about 75 C. A joint at zero current sinks, so the first version warns over CAN before the current goes down, with the limit now, the reason and the time until it drops further. The text belongs in `PROTOCOL.md`.
18. **Supply current per drive:** calculated by firmware from duty and phase current. U7 has a current monitor output and U1 has a free analog pin (PB2, pin 18), but the monitor shows current drawn only, not fed back. It has 0.2 A offset at 1 mOhm and about 4 % error with shunt and resistor (C). Not worth adding. The pin now goes to the motor's temperature sensor, item 21.
19. **Gate buffer (proposed):** two SN74LVC08A quad AND gates on 3.3 V, each gate input ANDed with "not tripped". Pull-downs on all six inputs keep the outputs low while U1 is in reset.
    - Delay 1 to 5.5 ns at 3.3 V up to 125 C, at most 1.5 ns between gates of one chip (TI data sheet). It takes nothing noticeable from the dead time.
    - **Dead time at the FETs (C):** U1 gives 0.5 us. The gate needs up to 0.36 us to discharge (72 nC at 200 mA). Measured from one gate falling below 2 V to the other rising above 2 V, expect about 0.25-0.35 us. U2 also waits for the gate to be off and then adds 0.1 us, so overlap is prevented even if the input dead time runs short. U2's delay is given as 0.2 us typical, without a maximum or a matching figure.
20. **Test points, reachable with the board running:** VBUS48, VM, 12 V, 5 V and 3.3 V, each with a GND pad beside it; all six gates, each with its source; the three current amplifier outputs; latch state, nFAULT, ENABLE; one high-side gate input before the buffer; the four trip thresholds below. 41 pads, 1.1 mm, the CAL_EN pair 1.5 mm; see item 22. The gate and amplifier pads sit directly on the existing trace, without a branch. All fit in the placement.
    - "12 V" is U2's low-side gate supply (VGLS), about 11 V typical. There is no separate 12 V rail.
    - **Trip test at low current:** the thresholds come from two resistor ladders on 3.3 V: 2.00k / 7.32k / 2.00k for the phases, 2.00k / 1.18k / 2.00k for the sum. Pads on both sides of each middle resistor. A 1.0k resistor across the phase pads lowers the trip from 35.6 A to 9.9 A in both directions; 470 ohm across the sum pads lowers the sum trip from about 37.5 A to 12.8 A (C, nominal). The errors stay about 1 A per phase and 3 A on the sum. With the resistor removed, a meter on the pads checks the real thresholds without current. **It can only make the trip more sensitive, except when a pad is shorted to a rail.**
    - **3.3 V from a debug probe with the bus off:** U5 must not see more than 0.3 V from output to input. It needs one more Schottky diode (MBR0540T1G, already on the parts list) from 3.3 V to its input. Without it, do not power the board from the probe. Current limit 100 mA; never together with the bus or USB.
21. **Input for a temperature sensor in the motor (proposed), PB2, pin 18:** 10k NTC to GND, same curve as R10. 10k pull-up to 3.3 V on the wire side, then 47k, a clamp of two BAS416 to 3.3 V and GND with 22 nF, then 10k to the pin and 68k from the pin to GND. About 0.7 ms.
    - **Winding shorted to the sensor wire (C):** at 60 V the pin sees about 3.8 V against a 4.0 V limit, and 6.9 mA flows into the 3.3 V rail, which U1 and the encoder take up. The pull-up gets 0.32 W, 0.72 W for the short moments at 88 V, so it is a 1 W part. At 0 V or slightly below, the pin current stays below 0.1 mA.
    - **Winding shorted to the sensor's ground wire** is a phase-to-ground short through a thin wire. A 2.0k 2 W resistor in that wire limits it to 30 mA. It takes 1.8 W at 60 V, so nothing has to burn open. Firmware subtracts the 2.0k.
    - Readings (C), 2.0k included: 0.94 V at 25 C, 0.47 V at 80 C, 0.41 V at 100 C, 0.37 V at 120 C, 0.34 V at 140 C. One ADC step is 0.33 C at 100 C and 0.5 C at 120 C. The resistor's 1 % adds 0.8 C at 100 C and 1.5 C at 120 C. Open wire 1.66 V, shorted sensor 0.30 V, short to a winding at bus voltage above 3 V.
22. **Encoder U3: MT6835 or MT6826S, same pins, same firmware** (data sheets, no part tried). Error and speed side by side: `placement/PARTS.md`. **The first motor gets the MT6826S;** the MT6835 has no stock.
    - **Limit with the MT6826S: up to 0.07 rad/s of speed ripple at a crawl** (peak at the encoder shaft, about 0.001 rad/s, step size only; calculated by firmware). From 1 rad/s up about 0.02 rad/s, noise included.
    - **R2 (4.7k from MISO to 3.3 V) must stay.** Firmware needs the line high while the encoder is still listening. U2 and U3 share this line. On the back of the board the encoder keeps the same line.
    - **Self-calibration is needed:** without it the angle can be off by up to 1 degree at the shaft. The shaft is turned steadily from outside with the bridge off, at 400 to 800 rpm (factory setting): more than 64 turns for the MT6835, more than 18 for the MT6826S. Then wait more than 6 s, switch the whole board off and on, and measure the angle offset again. An earlier angle check no longer counts.
    - **Debug access with the motor mounted (firmware PR #23):** calibration voids the stored record, so the debug probe is needed once after it and once more after the angle step. There is no debug connector, only the pads TP_SWDIO, TP_SWCLK, TP_NRST, TP_V3 and TP_G2 on the parts side, away from the motor. They must stay reachable with the rear cover off. Solder the probe wires before mounting, with the power off.
    - The MT6826S can start it over SPI. **The MT6835 data sheet names only pin 4 (CAL_EN), which was not connected.** New: a test pad for it, and RCAL, 10k to GND. **Beside it, 2.5 mm away, a pad TP_CAL3 with 3.3 V through 1k (RCS):** the pin then sees 3.0 V, it needs 2.64 V. A slip to GND draws 3.3 mA. **Solder two wires to the pair with the power off and lead them to a switch away from the board.** No clips and no hands on the live board; the 48 V clamp DVM is about 1 mm away. Both parts have only a weak 250k pull-down inside, and a disturbance on that pin could overwrite the stored calibration.

## Firmware answers (2026-12-22, draft PR #10, `firmware/torc-a27/NOTES.md`)

Not measured on hardware; cycle counts come from a CPU emulator.

- **From crossing the trip to gates off, worst case:** about 54 us on `main`; about 45 us with PR #10; about 24 us at 48 kHz PWM (E, not built). The comparators in U1 take about 1.1 us, but only for current into the motor while its low side is on, and up to about 42 us when the phase is hidden.
- **10 us cannot be guaranteed with shunts under the low-side FETs, by any comparator.** That needs current sensing in the phase wires, estimated at 2-4 us. No part chosen. Option 4 accepts the hidden time instead, which is where its 8.5 A of growth comes from.
- **At full modulation** one high side stays on for up to 40.6 us and two for up to 38.0 us. All three low sides are on together for only 1.0 us.
- **Frozen duties** keep switching. The main loop stops the bridge after 4 missed periods, and the watchdog after about 8 ms if that is dead too.
- **Hardware cut-off wiring:** the buffer forces the gates off, and the latch also pulls nFAULT low (open drain) so TIM1 breaks. PC13 reads which of the two it was.
- **Gate driver FET monitor:** 0.6 V, 2 us, about 150 A cold. Short circuits only.
- **Bus current sign** is usable above about 1 A.
- **Fixed bus current cap:** 5-6 % error, so 7 A means up to about 7.4 A steady, settling in roughly 0.2 ms. Overshoot is not simulated, so do not count on a port total of 24 A in the first millisecond. Reporting cap and position while disabled is possible.
- **Zero regen limit:** the board can still brake by as much as the windings turn into heat.
- **CAN silence:** the 0.1 s timeout is always on, the host cannot change it, and only a new motion command resets it. Firmware would prefer a stop within the limits, then low sides held on so that a loaded joint sinks slowly. That damps, it does not hold. Not built.

## Simulations that were requested but never run

Dropped during a short pause on 2026-12-22 and requested again. Do not count these as checked:
- an independent check of the hardware cut-off (the figures above come from one simulation only)
- bus ripple and the error it causes in the bus reading
- reversed supply, including the 5.0SMDJ58A
- several boards on one bus with the supply brake, on the board model
- the 2.0k plug-in bypass with its release circuit, and the freeze detector

## Steps to finish

1. Confirm the needed current, the outline and the height with the motor side.
2. Close items 1-5 on paper and in simulation.
3. Get approval, then do one final route. KiCad 10.0.9 DRC with refilled zones, read by type; the power-copper gate; a new JLC quote.
4. Bench checks in `fab/jlc/README.md`, starting at 1 A.

**Boot pin:** PB8 is BOOT0 and CAN_RX, and CAN_RX rests high against R15. So the chip must ignore the pin: option bytes nSWBOOT0 = 0 and nBOOT0 = 1. Firmware refuses to run otherwise. They must be set on every new chip before the first start on the bus.
