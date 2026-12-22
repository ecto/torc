# A27 design basis (2026-12-22): PAUSED, DO NOT ORDER

A27 is paused on paper. No joint needs it today. The stated future need is 30 A peak, which points to **option 4** below. Recommended to Cam, not yet approved. No routing until a motor needs the board.

**Nothing here has been measured.** Each figure is marked:
- **S** = simulated (circuit simulation of the board, or a separate current-growth simulation)
- **C** = calculated by hand or from data sheets
- **E** = estimate or assumption

The committed board files are the older f46e6cc layout. **None of the changes below are in them.** That layout also has mirrored J4/J5 and an undersized input path; see `fab/jlc/README.md` and `POWER-COPPER.md`.

## Basis for all current figures

- 12S pack, 50.4 V full. Motor inductance at least 240 uH per phase, back-EMF up to the full pack voltage.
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
- Lower figures in options 1 and 2 allow for 17 A still arriving from the supply at turn-off.

## Circuit for option 4

- **Bus (VM):** nineteen 10 uF 100 V X7S 1210 (Samsung CL32Y106KCV6PNE, C22380050) and one 5.0SMDJ54A clamp. At 45 A turn-off, 14 capacitors, hot, highest-voltage part (S): 88 V on VM, 3.65 kW. About 4.5 kW is available hot (E, from typical curves).
- **U2 VM and U6:** on a 60 V follower rail, because their limits are 80 and 70 V.
- **Input:** TPS48111 (C17558994), 1 mOhm shunt, ISCP 2.1k (35-45 A), IWRN 53.6k and RSET 100 ohm (about 22 A), TMR 330 nF with 100k (about 5 ms, latches off).
- **Input gate:** PD straight to PGATE, PU through 150k, BST 220 nF, R18 47k, C35 100 nF to GND, 15 V Zener from PGATE to PSRC.
- **Input clamps:** 5.0SMDJ58A and 22 nF + 10 ohm from VBUS48 to GND. 100 ohm into VS; small low-leakage diodes from GND to VS, CS+, CS- and ISCP (those pins allow only -1 V).
- **Overvoltage detector:** TLV431B, 100k / 2.05k 0.1 %, 10 nF, trips at 60.1-63.3 V over temperature (C). It needs hysteresis, see below.
- **Hardware cut-off:** two TLV9024 quad comparators as window comparators on the three current amplifiers and on their sum, a latch, and a buffer that forces all six gate inputs low. Amplifier gain 20. About 2-4 us from a visible crossing to bridge off (E).
- **Trip:** about 33 A nominal for 30 A peak. Worst turn-off current about 43 A, against a limit of about 45 A with 19 capacitors (C).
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

Working basis, agreed in writing by the supply side. **Not agreed by firmware yet, so not final.**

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

1. **Freeze detector (part of option 4):** force the bridge off when any low side has not switched on for about 50 us. Not designed or simulated. Without it, the cut-off does not cover a firmware hang.
2. **Overvoltage detector hysteresis:** it reconnects about 170 us after a trip with VM still about 6 V higher (S). No values chosen.
3. **Short on VM at plug-in (blocker):** Q7 goes about 50 times over its safe area (S). Proposal: 2.2k from VBUS48 to VM, and INP released only once VM is above about 3 V. About 110 ms to charge, 1.2 W into a permanent short (C, scaled from a 10k run), so the resistor needs a larger package. The release circuit is not designed, and a short that appears only at a higher voltage is missed.
4. **Supply current added at turn-off:** with 17 A still arriving, 14 capacitors allow only about 30 A (C). Simulation was requested; no result yet.
5. **Bus reading within +/-1.5 %** and averaging: ripple is estimated at 4-8 V peak to peak (E). BUS_MON filters only 21 us.
6. **Board growth** and routing with full power copper; `POWER-COPPER.md` gate.
7. **Reversed supply:** TVS survival against the fuse is likely but not proven. Not simulated.
8. **Resistive faults below about 20 A**, see hard shorts.
9. **30 A continuous heating** and the RMS rating at the new size: not checked.
10. **PD to SRC reaches about -0.7 V in simulation** against -0.3 V. It may be the model.
11. **Motor inductance** must be measured before any motor runs at full rating.
12. **D6:** the XL-1515 LED needs a 180 degree rotation or its own footprint.
13. **Firmware has not answered** on the levels, the reading accuracy, the cut-off, the fixed current cap or a controlled stop.
14. **Polarity section of the README:** independent check requested, no answer yet.

## Picking this up again

1. Confirm the needed current, the outline and the height with the motor side.
2. Close items 1-5 on paper and in simulation.
3. Get approval, then do one final route. KiCad 10.0.9 DRC with refilled zones, read by type; the power-copper gate; a new JLC quote.
4. Bench checks in `fab/jlc/README.md`, starting at 1 A.
