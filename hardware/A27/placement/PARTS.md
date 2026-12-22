# A27: new parts for the 30 A design (2026-12-22)

Paper only. **Nothing was ordered or put in a cart.** Stock and prices are LCSC's on 2026-12-22, price at about 100 pieces. They change daily. Data sheets: `https://www.lcsc.com/product-detail/<LCSC number>.html`.

**Footprints:** "own" = already in `Muni.pretty`. "KiCad" = KiCad 10.0.9 library, land size read from the file. None of the KiCad ones is copied into the project yet, and pin 1 is not checked yet. Both happen before routing.

| Ref | Part | LCSC | Stock | $ | Package, land in mm | Footprint | Second source |
|---|---|---|---|---|---|---|---|
| B1-B26 | CL32Y106KCV6PNE, 10 uF 100 V X7S | C22380050 | 9,278 (**357 boards**) | 0.55 | 1210 | own | GRM32EC72A106KE05L C576517; its DC curve must be checked first |
| U7 | TPS48111LQDGXRQ1 | C17558994 | 10,295 | 2.46 | VSSOP-19, 5.85 x 5.1 | **to draw**, from TI drawing DGX | none |
| UC1-UC3 | TLV9024RTER, open drain, 0.1 us | C3658714 | **629 (209 boards)** | 1.14 | WQFN-16 3 x 3, 3.4 x 3.4 | KiCad `Texas_RTE...`; pad size to check | TSSOP-14 version C3658411: 5 in stock |
| UG1, UG2 | SN74LVC08APWR | C465737 | 13,528 | 0.26 | TSSOP-14, 7.3 x 4.3 | KiCad | 74LVC08APW Nexperia C6053, 6,145, same pins |
| ULAT | SN74LVC1G74DCUR | C70285 | 22,739 | 0.38 | VSSOP-8, 4.05 x 1.85 | KiCad | 74LVC1G74DC Nexperia C503431, 2,690 |
| UOV | TLV431BIDBZR | C398375 | 12,198 | 0.23 | SOT-23, 3.35 x 2.5 | KiCad | TLV431BQDBZR C398374, 27,065 |
| RS1 | 1 mOhm 3 W, HoLLR2512-3W-1mR-1% | C2994638 | 33,760 | 0.07 | 2512 | own | HoJLR2512 C2903470, 238,300 |
| R20-R22 (**with phase sensing: 1 mOhm, as RS1**) | 3 mOhm 3 W, HoLLR2512-3W-3mR-1% | C2994641 | 6,230 | 0.06 | 2512, four-wire land | own | HoYLR2512 C5375459, 76,470 |
| **RPA-RPC**, phase sensing | 3 mOhm 3 W, as R20-R22 | C2994641 | 6,230 | 0.06 | 2512, four-wire land | own | as R20-R22 |
| **UPA-UPC**, phase sensing | INA241B1IDDFR | C7433256 | **69 (23 boards)**; DigiKey about 11,900 | 2.80 (DigiKey, single) | SOT-23-8 thin, 3.7 x 3.3 | KiCad; to check | INA241A1IDDFR, same pads, DigiKey about 5,600 at $3.99 |
| **UC4**, phase sensing | TLV9024RTER, as UC1-UC3 | C3658714 | with four per board: 157 boards | 1.14 | as UC1-UC3 | as UC1-UC3 | goes if the freeze detector is not needed |
| DVM, **DVM2**, DBUS | 5.0SMDJ54A | C522700 | **152 (50 boards)** | 0.29 | SMC, 10.1 x 2.5 | KiCad | **none at LCSC** |
| QF | FDN86246, 150 V N-FET | C891118 | 1,232 | 0.50 | SOT-23 | KiCad | TM05N10MI, 100 V, C7422777, 3,000 |
| DZF | 60 V Zener LMSZ5264BT1G | C883189 | 2,420 | 0.03 | SOD-123 | own | none checked |
| DZG, DZI | 15 V Zener MMSZ5245B | C177050 | 6,880 | 0.04 | SOD-123 | own | BZT52C15 C668893, 7,800 |
| DCI | 12 V Zener LBZT52C12T1G | C12747 | 29,180 | 0.03 | SOD-123 | own | BZT52 types from several makers |
| QT | MMBT3904 | C374995 | 21,093 | 0.01 | SOT-23 | KiCad | MMBT3904X C5156716, 33,150 |
| QNF | BSS138 | C5190146 | 30,750 | 0.02 | SOT-23 | KiCad | 2N7002 C5224215, but it needs more gate voltage |
| DT, DW | BAS416 | C7502719 | 662,700 | 0.01 | SOD-323, 2.7 x 0.45 | KiCad | BAS416 Nexperia C89953, 2,061 |
| RBY, RW5 | **2.0k** 2 W surge, SR2512FK-7W2KL | C876851 | 3,315 | 0.16 | 2512 | own | none found at 2.2k or 2.0k with stock |
| RW1 | 10k 1 W, 25121WF1002T4E | C270956 | 5,130 | 0.06 | 2512 | own | none with stock |
| U3 | MT6835GT-STD-R | C2932578 | **0** | 3.56 | TSSOP-16 | own | **MT6826SGT, same 16 pins**, C49257134 1,251 and C27636731 236, $2.39 |

Small resistors and capacitors (0603, 0805) are standard values and not listed.

**Added when the schematic was drawn (2026-12-22), now in the fit check, not looked up at LCSC:** DZE 5.1 V Zener (MMSZ5231B) and DZFG 10 V Zener (MMSZ5240B), both SOD-123; REN3, RLFA-C, CLFA-C, RSLA-C, RCK, RARM, CD_ULAT (0603); CFG (0805). U3, C1 and R18 were known but missing there; U3 and C1 sit on the back. **R36 is not drawn:** it was the damping resistor of one bus capacitor on the old board, and all 26 now sit directly on VM. **DN0-DN3 are now BAS321 (200 V, SOD-323), not BAS416:** that one is rated 85 V, and the input can reach about 88 V. Leakage and stock still to be checked.

## Rules for the final layout, from the schematic (2026-12-22)

- **DVM3, a third 5.0SMDJ54A, is decided but not drawn** (audit). A board then takes four with DBUS, so 152 in stock is 38 boards. The three bus clamps of a board must come from at least two production lots, so one order from one reel is not enough: a second lot, or a second maker with the same limits whose sheet has been read, has to be found before an order.
- **All three bus clamps can be reached with a soldering iron** and taken off without removing other parts (audit). They may have to come off at service.
- **RST (10k) sits right at UC2.** Only its PB10 side may be long; SUM itself stays short. (Coordinator's condition.)
- **COA-COC (220 pF) sit at U1 and the comparators,** not at the amplifiers. They take the ADC's sampling charge.
- **R6-R8 and R37-R39 (supply and VM dividers) must be 0.1 % and 25 ppm or better.** With 100 ppm the two readings could differ by more than the 2 V limit for "input switch open", see `../schematic/PROTECTION.md`.
- **CVF sits at U2's supply pin.**
- UJ's pins are confirmed by [ST's sheet for the USBLC6-4](https://www.st.com/resource/en/datasheet/usblc6-4.pdf) (Rev 7): 1, 3, 4, 6 lines, 2 GND, 5 supply.
- RJS, RJC, RJD, RJI: 0.14 W each at 60 V. Take an 0805 rated 0.25 W whose sheet shows at least 0.16 W at 100 C, or 1206 (audit).
- UJ and RJS, RJC, RJD, RJI sit at the joint sensor's pads. No 60 V from the cable may run on into the board.
- Not in the fit check yet, places found for each on the free area of the present placement: RE7, DE6, RE8, RE9, RVF, CVF, ROV1, ROV2, DJ, RJ, RJS, RJC, RJD, RJI, UJ, RST, RV3, DVM2 and six pads. The places near their neighbours still have to be found.
- Not looked up at LCSC yet: the 22 ohm 2512 surge resistor, 47 ohm 0.5 W 1206, 22k 0.25 W 0805, USBLC6-4SC6 in ST's own version.

## What this changes

1. **Encoder:** the MT6835 was in stock earlier and shows 0 now. The MT6826S has the same pin list, the same field range (30-1,000 mT), and the same speed limit. It has 15 bits instead of 21, and +/-0.1 degree instead of +/-0.07 after self-calibration (typical). **Firmware confirmed from the data sheets that one driver reads both.** No real part has been tried.

   | | MT6835 | MT6826S |
   |---|---|---|
   | Steps per turn | 21 bits | 15 bits (0.011 degree) |
   | Angle error after self-calibration, typical | +/-0.07 degree | +/-0.1 degree |
   | Angle error without it | up to about 1 degree | +/-0.5 typical, up to about 1 degree |
   | Highest speed | 120,000 rpm | 120,000 rpm |
   | Speed ripple at a crawl, about 0.001 rad/s, step size only | 0.0005 rad/s | **0.07 rad/s** |
   | Speed ripple from 1 rad/s up, step size only | at most 0.0005 rad/s | under 0.01 rad/s |
   | The same with sensor noise | about 0.011 rad/s | about 0.02 rad/s |
   | LCSC stock on 2026-12-22 | 0 | 1,487 in two listings |

   Ripple is a peak value at the encoder's shaft, from firmware's simulation of its own speed filter. The noise is 0.0015 degree rms, stated for the ABZ output; SPI may differ. **The board is designed for both. The first motor gets the MT6826S,** because the MT6835 has no stock. The MT6835 is clearly better for very slow, smooth motion.
2. **Clamps:** the 5.0SMDJ58A planned for the input was not found at LCSC. The SMDJ58A (C43060991) is a 3 kW part and reaches 93.6 V already at 32 A. **Proposal: the 5.0SMDJ54A on both sides.** Both sides see the same bus voltage, and it clamps lower. To simulate: input clamp, unplugging, reversed supply.
3. **Bypass:** 2.0k instead of 2.2k. A permanent short then heats it with 1.3 W at 50.4 V and 1.7 W at 58 V, on a 2 W part. Faults on VM below about 1.15k keep the board off (was 1.25k).
4. **Sensor ground wire:** no fusible resistor with stock. The same 2.0k 2 W part goes there instead. It survives 60 V permanently (1.8 W), so nothing has to burn open. The price is resolution: about 0.33 C per ADC step at 100 C, and 1 % tolerance is about 0.8 C.
5. **Short for 100 boards:** the clamps (enough for 76) and the MT6835 (none). For a first batch of 10 everything except the MT6835 is available.
