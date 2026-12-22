# torc-a27 — JLCPCB package and quote (2026-12-22)

> **DO NOT ORDER:** power-copper blockers, see `../../POWER-COPPER.md`.

> **Stale (2026-12-22):** this package and quote are for the `f46e6cc` board (UFQFPN U1, MA730 U3). `../../torc-a27-bom-lcsc.csv` already carries the A27c parts (LQFP-48 STM32G431CBT6, MT6835, review fixes); the matching board is not routed yet, so do not pair that BOM with these gerbers.

Files (all from the `f46e6cc` fab package; KiCad 10.0.9 DRC with refilled zones: 0 errors, 0 unconnected, 0 parity, 1 `via_dangling` warning):

- `torc-a27-gerbers.zip`: 11 layers + PTH/NPTH drills + job file (sha256 `070b7ee1…72c37e67`)
- `torc-a27-jlc-bom.csv`: `Comment,Designator,Footprint,LCSC Part #` (46 lines, 93 placements; JP1 DNP)
- `torc-a27-jlc-cpl.csv`: `Designator,Mid X,Mid Y,Layer,Rotation` (93 rows, top side; J1 and TP1–6 are copper only)

Regenerate from `../../torc-a27-bom-lcsc.csv` + `../torc-a27-cpl.csv`:
`cargo run --release --manifest-path hardware/tools/Cargo.toml --bin jlc_a27 -- hardware/A27`

## Quote: JLCPCB Standard PCBA, top side (quote only; drafts saved, nothing ordered or carted)

PCB: 4L 57×57 mm (71×71 mm with JLC edge rails), 1.6 mm, FR4 TG155, black, ENIG 1u", 2 oz outer / 1 oz inner, plugged vias, 0.2/0.35 mm min via.

| | qty 10 | qty 50 | qty 100 |
|---|---|---|---|
| PCB | $131.82 | $202.16 | $314.13 |
| Parts (42 lines; U1, U3 not placed) | $191.52 | $834.12 | $1,454.26 |
| Assembly (SMT + hand-solder J4/J5 + manual) | $10.89 | $36.32 | $68.17 |
| Fees (setup $25.75 + stencil $8.27 + extended-part feeder loading $63.55 + packaging) | $98.08 | $98.14 | $98.22 |
| **JLC total** | **$432.31** | **$1,170.74** | **$1,934.78** |
| JLC per board | $43.23 | $23.41 | $19.35 |
| + U1 + U3 at JLC list price (0 stock; pre-order or consign) | ~$99 | ~$478 | ~$857 |
| **All-in per board (est.)** | **~$53.15** | **~$32.98** | **~$27.92** |
| Lead time (standard) | PCB 3 d + assembly 5–6 d | PCB 3 d + assembly 4–5 d | PCB 3–4 d + assembly 4–5 d |

Faster assembly at qty 10: 4–5 days for +$49.63, 3–4 days for +$99.25. Shipping is not included (UPS DDP was estimated at about $26 for a bare PCB order at qty 10). Drafts on the account: `038b83cc…` (qty 10), `0e9c70cf…` (qty 50), `1831cb0f…` (qty 100). JLC's "Change PCB specifications" drops the gerber and spec, so changing qty means making a new draft.

Lines placed: 44 of 46. U1 `STM32G431CBU6` (C529356) and U3 `MA730GQ-Z` (C161798) have 0 JLC stock, and so does every same-footprint variant (CBU6U, CBU3; MA730/MA732). JLC will only place them via pre-order/global sourcing, which is a parts purchase, so they were set to "do not place". The LQFP `STM32G431CBT6` (C529355, 1.2k stock) would need a footprint change.

## 0.2 mm vias vs 0.3 mm

The board has 336 vias at 0.2/0.5 mm, 36 at 0.25/0.55 mm and 72 at 0.3/0.6 mm. JLC's 0.3 mm tier would mean re-drilling 372 vias, and a 0.3 drill in the existing 0.5 mm pads leaves a 0.10 mm annular ring, below the board's 0.14 mm rule. So it isn't a free switch, and 0.2 mm stays: +$17.79 for the via option and +$17.21 for the four-wire test at qty 10.

## Substitutions (old LCSC number → new; stock is JLC's, 2026-12-22)

| Ref | Old LCSC (what JLC resolved it to) | New part | LCSC | JLC type | Stock | Key specs |
|---|---|---|---|---|---|---|
| C1,C7–C10,C13,C24,C35,C37,C39,C40 | C14858 (100 pF C0G) | Yageo CC0603KRX7R0BB104 | C113803 | Ext | 202k | 100 nF 100 V X7R 0603; no 100 V 0603 Basic exists |
| C2 | unmatched | Yageo CC0805KKX7R0BB473 | C107126 | Ext | 82k | 47 nF 100 V X7R 0805 |
| C4,C20–C22 | C377773 (2.2 µF 50 V) | Samsung CL21B104KCFNNNE | C28233 | **Basic** | 2.9M | 100 nF 100 V X7R 0805 |
| C14 | C1604 (2.2 nF X7R) | Samsung CL10C222JB8NNNC | C33353 | Ext | 5.3k | 2.2 nF 50 V C0G 0603 |
| C30–C32,C41–C46 | C3891756 (3 in stock) | Murata GRM32EC72A106KE05L | C576517 | Ext | 148k | 10 µF 100 V X7S ±10% 1210 (K-tolerance sibling, same footprint) |
| C33 | unmatched | Murata GCM21BC72A105KE36L | C126585 | Ext | 32k | 1 µF 100 V X7S 0805 |
| **C38** | C133391 (TO-263 MOSFET) | Samsung CL32B225KCJSNNE | C55151 | Ext | 29k | 2.2 µF 100 V X7R ±10% 1210 |
| D2,D3,D7 | C85097 (P-MOSFET) | onsemi MBR0540T1G | C21353 | Ext | 228k | 40 V 0.5 A Schottky SOD-123, 20 µA @ 40 V. Basic B5819W (C8598) fits the footprint but leaks up to 1 mA |
| **D4** | C78388 (P6KE22CA, THT) | MDD SMAJ58A | C123816 | Ext | 13k | 400 W, 58 V Vrwm, 64.4 V min Vbr, 93.6 V Vc @ 4.3 A, unidirectional, SMA |
| **D6** | C5349953 (1×1 mm LED) | OPSCO SK6805-EC15 | C2890035 | Ext | 198k | 1.5×1.5 mm addressable RGB (WS2812-protocol), 3.5–5.5 V; footprint `A24_SK6805_EC15` is drawn for this part. IN-PI15TAT5R5G5B (C7429437) 0 stock |
| D8 | C176097 (2512 resistor) | LRC LMSZ5264BT1G | C883189 | Ext | 2.4k | 60 V 500 mW Zener SOD-123 (onsemi C14098 has 4 in stock) |
| **L1** | C169386 (33 µH 12.5 mm) | TDK VLS3015CX-100M-1 | C2044430 | Ext | 2.2k | 10 µH ±20%, 239 mΩ, 0.92 A Isat/Irms, shielded 3×3×1.5 mm (the BOM's own MPN) |
| Q1–Q8 | C53262891 (HXY, 510 stock) | Infineon BSC040N10NS5 | C534334 | Ext | 7.7k | 100 V, 4.0 mΩ @ 10 V, TDSON-8 5×6; $0.58 @ 100, about the clone's price |
| R1,R3–R5,R8,R9,R15 | C98220 | Uniroyal 0603WAF1002T5E | C25804 | **Basic** | 46M | 10 k 1% 0603 |
| R16 | C22548 | Uniroyal 0603WAF1001T5E | C21190 | **Basic** | 32M | 1 k 1% 0603 |
| R23 | C124383 (pin header) | Uniroyal 0603WAF1183T5E | C25806 | Ext | 142k | 118 k 1% 0603 |
| R24 | unmatched | Yageo RC0603FR-0722K1L | C137768 | Ext | 122k | 22.1 k 1% 0603 |
| R28 | C146350 (analog mux) | Yageo RT0603BRD07100KL | C122538 | Ext | 757k | 100 k 0.1% 25 ppm thin film |
| R29 | unmatched | Yageo RT0603BRE071K96L | C861742 | Ext | 1.9k | 1.96 k 0.1% **50 ppm** (25 ppm part C861213 has 1 in stock) |
| R30A–C | C294466 (slide switch) | Yageo RC2512FK-07220RL | C877859 | Ext | 813 | 220 Ω 1% 1 W 2512 (300 needed for 100 boards) |
| R36 | unmatched | Vishay CRCW08051R00FKEAHP | C313850 | Ext | 4.9k | 1 Ω 1% 0.5 W pulse 0805 |
| U3 | C1966081 (tantalum cap) | MPS MA730GQ-Z | C161798 | Ext | **0** | correct part; not stocked |
| U5 | C2054565 (XMC1403 MCU) | TI TLV75733PDBVR | C485517 | Ext | 48k | 3.3 V 1 A LDO SOT-23-5 |
| U6 | C5155551 (slide switch) | TI LMR51606YFDBVR | C22439294 | Ext | 3.2k | Same pinout and 1.1 MHz as YDBVR (2 in stock), but forced-PWM: no PFM at light load, so a few mA more quiescent at idle |

Unchanged lines (stock fine at qty 100): C3, C5/C6/C11, C12/C25/C26, C34, C36 (Basic); D5, J4/J5, J6 (USB4110-GF-A, 13.6k), Q9, R10, R20–R22, U2, U4, U7 (Ext); R2, R6/R7, R12, R13/R14, R18, R31, R32 (Basic). Dielectric drift kept: C5/C6/C11 and C12/C25/C26 are X5R Basic parts on 3.3/5 V rails (BOM said X7R); C3 is a 50 V part (BOM said 25 V).

## Process flags

- THT / hand-solder: J4/J5 XT30PW(2+2) right-angle, $3.61 hand-solder fee per order.
- Extended parts: 29 unique extended lines placed, $63.55 feeder loading per order. Basic swaps saved three extended lines (R1-group, R16, C4-group).
- Economic PCBA is disabled for this spec, so Standard PCBA with edge rails (depanel optional, extra).
- Stackup/finish: TG155 is forced, JLC default 7628 stackup (no impedance stackup specified), vias plugged (tented isn't offered at 4L), plain black (accepted in place of matte).
- Placement rotations were not visually checked in JLC's preview. Enable "Confirm Parts Placement" on the first order.

## Open design risks and bring-up requirements (blind review, 2026-12-22)

### DO NOT ORDER: J4 and J5 are mirrored

The XT30PW(2+2)-M lands on A27 are the mirror image of the part, so **the connector cannot be fitted on the top side**, where the board file, CPL and quote all put it. **A26 has the same fault. A25 is wrong the other way round:** its connectors are assigned to the rear, but its holes fit the part only on the top.

- **Evidence:** the Amass drawing, LCSC's land for the part and nerv's footprint all agree with each other, and both A27 lands are the opposite hand. Every IC on A25-A27, including A25's rear-side U8, has the right hand for its side in the same check, and so do A23's top-side J4 and J5. The view is settled: Amass's front view (looking into the plug, pins down, signals on the right), its product photo and LCSC's 3D model all give the same hand, and none of those depends on how the hole drawing is viewed. LCSC's photos of the real part agree too (checked separately by the audit).
- **Order checklist:** lay a real connector on a 1:1 print; check all four contacts with a meter on a real mated pair.
- **Polarity:** the plug's power cavity is chamfered at the signal end. KiCad's XT30 footprints mark the chamfered end -, so + is the pin farthest from the signals. RobStride's RS02 manual shows the same. With the corrected lands that is pin 1 (VBUS48) on J4 and J5.
- **Fix (approved for the final route, not implemented):** top side, same body position, un-mirrored holes, **and CAN_H/CAN_L swapped**. The company standard is now RobStride's order: CAN_H is the solder hole nearer the mating face. Un-mirroring moves only the holes; the net swap is a separate change on both connectors.

| | Centre | 1 VBUS48 | 2 GND | 3 **CAN_L** | 4 **CAN_H** |
|---|---|---|---|---|---|
| J4 | (13.23, 25.0) | (0, -2.5) | (0, 2.5) | (-1.23, 6.35) | (-3.23, 6.35) |
| J5 | (46.77, 35.0) | (0, 2.5) | (0, -2.5) | (1.23, -6.35) | (3.23, -6.35) |

- **Effect on the layout:** TP6 must move, and the VBUS48, VM, brake, OV, BUS5 and CAN copper near the new holes must be re-laid. This belongs in the same final route as the power-copper fix.

### 14S pack or wrong bench supply (12S board)

Calculated for the proposed board (two 5.0SMDJ54A, 60 V follower, U7 on a floating ground), not tested. Clamp heating assumes 0.1 %/C drift and the datasheet's typical 75 C/W; neither is guaranteed.

| Bus, held by the source | Clamps | U6 / U2 supply | Brake, firmware running |
|---|---|---|---|
| 54.6 V (full 13S) | off | normal | about 80 % duty until the energy budget is used, then held to 5.75 W average |
| 58.8 V (full 14S) | off at 25 C; a cold, low-tolerance part settles near 0.3 W | normal, about 56 V | full on (47 W) in bursts of about 0.4 s, 5.75 W average, **for as long as the pack is connected** |
| 60-66 V | weakest part heats until its breakdown matches the supply: up to about 125 C and 2 W | held at or below 62 V | as above |
| above about 67 V | **weakest part passes 150 C and probably fails short** | held until then | as above |

- **Bridge:** firmware faults at 56 V and will not arm, so the motor does not run on a 14S pack.
- **Brake overheating:** the firmware budget is the only limit. Full on, each 220 Ohm, 2 W resistor takes 15.7 W at 58.8 V and lasts about half a second. The hardware watchdog covers a hung MCU: reset releases PB6 and R40 turns Q9 off. **Nothing covers Q9 failing short.**
- **Proposed firmware fix:** with the bridge off, stop the brake once the bus has stayed above 53 V for two full energy budgets, and re-enable it only below 53 V. A bus that stays high with the bridge off is a supply, not regen.
- **Proposed hardware fix for a supply above 60 V:** cut the input off near 62 V. The clamps protect VM, so opening the input during regen is then acceptable. Either controller needs an added voltage detector for this: on EN for the floating-ground U7, on INP for the TPS48111, which has **no overvoltage pin**. Neither is simulated yet. The TPS48110 has one (within 2 %), but LCSC stock is 14.
- **Without that cut-off:** bench supplies must be set to 50.4 V or less and current-limited.

### OPEN: bus capacitance and the U2 drain-sense slew limit

U2's VDRAIN pin allows at most 2 V/us (absolute maximum). If the bridge opens at full current with no battery connected, the bus capacitors set the rate: 60 A needs about 30 uF, 69 A about 34 uF, 85 A about 42 uF, **at the voltage the bus reaches**.

Samsung publishes the bias curve for its 10 uF 100 V X7S 1210 parts (weblib.samsungsem.com, 25 C, no AC). Murata's curve for the part fitted here was not available, but it has the same rating, dielectric and size.

| Samsung part | 48 V | 50 V | 57.5 V | 65 V | 75 V |
|---|---:|---:|---:|---:|---:|
| CL32Y106KCJ6PJ | 2.77 uF | 2.61 uF | 2.17 uF | 1.84 uF | 1.52 uF |

Eight such parts on VM give about 17 uF at 57.5 V and 12 uF at 75 V, so the slew is roughly 3.5-5 V/us at 60 A. **The limit is not met, and more ceramics cannot fix it:** it would take about 16 of them at 65 V. It needs a bulk capacitor, a lower current, or TI's agreement. An RC filter on the pin is not an option: it is also the charge-pump reference, and the phase pins may not exceed it by more than 5 V.

### OPEN: plug-in protection

Nothing clamps VBUS48 when a live supply is plugged in, and no nearby site was found for a clamp. **A27 is not orderable until this is solved** and simulated.

### First power-up

1. With nothing connected to the board, check polarity at the plug with a meter, against the **+ and - moulded on the connector housing**. + is the power contact farthest from the two signal contacts. Do not use the chamfer to tell them apart. If the marks and the contact position disagree, stop.
2. Use a bench supply set to 48 V with its **current limit at 1 A**, no motor connected. Do not connect a battery yet.
3. If the supply goes into current limit or the voltage stays near zero, switch off at once and check polarity again.
4. Only then use a fused battery.

**Why 1 A:** a reversed supply conducts through the input TVS. At 1 A it dissipates about 1 W and reaches about 115 C in a 40 C room, against a 150 C limit. At 2 A it would reach about 190 C, so 2 A is not safe for long. This assumes a 1 V forward drop (the data sheet only gives 3.5 V at 100 A) and the data sheet's 75 C/W on 8x8 mm copper pads. Not tested.

### Supply fuse and reversed polarity

**Reversed polarity can destroy the board and overheat it, even with the right fuse.** With about 20 to 100 A of reverse current the fuse may take a fraction of a second, seconds or minutes, or never open, while the input TVS overheats. The fuse covers hard shorts; it does not make a reversed connection safe.

- **Fuse:** Eaton Bussmann PV-20A10F, 10x38 mm, 20 A, 1000 V DC, breaks 50 kA (Eaton data sheet 10121).
- **Holder:** Eaton Bussmann CHPV1U, DIN rail, 1000 V DC, 30 A, 33 kA DC, terminals for AWG 18 to 4 (0.8-21.1 mm2), so AWG 16 fits directly (Eaton data sheet 10430).
- **Any other fuse:** 20 A, at least 60 V DC, with a DC breaking current above the pack's short-circuit current. 32 V automotive blade fuses are not suitable, and small 20 A surface-mount fuses are only rated to break 50-500 A.
- **Load:** the data sheet curves show about 17.6 A continuous at 60 C and 15 A at 80 C. That covers 10 A average; 17 A for 1 s is far below the melting curve.
- **TVS against the fuse:** the planned 5.0SMDJ58A is rated 300 A for 8.3 ms, about 370 A2s. The fuse melts at 34 A2s and clears within 350 A2s at 1000 V; no figure is published for 50 V, and a stiff pack can push the peak above 300 A. Survival of a hard reversed connection is likely but not proven.
- **Wire:** published ratings for the XT30(2+2) use AWG 16 (some sellers say AWG 18). Do not plan on AWG 14.

### Bench checks before the design is trusted

1. **Two-clamp sharing:** breakdown spread within one reel, current split, and heating at 60 A and 69 A pulses.
2. **69 A hardware trip:** trips at the right current on each phase, and the bridge turns off.
3. **Braking current:** the on-chip comparators see only current *into* the motor. Measure the peak while braking, and what limits it.
4. **Clamp event:** bus peak with the battery disconnected and the bridge switched off at rising current. Confirm the bridge stays off.
5. **U7 on a floating ground:** plug-in, turn-on, clamp event, and SRC never above VS. Only after the simulation passes; keep room for the TPS48111 until then.
6. **Hot plug:** VBUS48 peak with the real cable and pack.
7. **Brake:** Q9 drain voltage and gate level while on, off during reset and power-up, and resistor temperature at the full energy budget.
8. **Over-voltage supply:** current-limited, 54 V to 64 V. Clamp and brake temperatures.
9. **Connectors:** a real XT30PW(2+2)-M in J4 and J5, with + and - checked against nerv's cable.

### OPEN: VM overvoltage protection sits above the ratings of parts on VM (Cam to decide; no design change made)

| Part | Pin / rail | Abs max (TI datasheet) |
|---|---|---|
| U6 LMR51606 | VIN on VM | **70 V** (65 V recommended) |
| U2 DRV8353S | VM on VM | **80 V** (VDRAIN and SHx 102 V) |
| U7 LM74502 | VS on PVS (input side, 60 V Zener D8) | **65 V** |

- D4 (SMAJ58A) breaks down at 64.4 V min and clamps at 93.6 V @ 4.3 A. At rated pulse current that is 24 V over U6's limit and 14 V over U2's.
- The LM74502 OV trip is 65.03 V typ (60.60–69.34 V). It overlaps TVS breakdown and U7's own 65 V rating. It also opens the *input* FETs: during regen that removes the battery as a sink, so it does not limit VM.
- The brake (3× 220 Ω, about 49 W at 60 V, about 6% long-run duty) depends on firmware. With the MCU halted or in reset it does nothing.
- `SIMULATION-REPORT.md` pass 4 calls an 82.8 V hard-plug peak a PASS against the 100 V FETs only. That peak exceeds U6 (70 V) and U2 VM (80 V), so the PASS should not be relied on.

> **A27 is being redesigned, do not order. `../../DESIGN-BASIS.md` is the current design basis** (options, faults, voltage levels, open items) and wins over anything below. The target there is 30 A peak on a larger board; the notes below describe the smaller 14-capacitor version and are kept for detail.
> - **Hard shorts between phases, or from a phase to ground or bus, are not survivable.** They may destroy the board. That they cannot start a fire is a requirement, not yet shown.
> - **Target rating: 12S, 24 A peak / 17 A RMS phase current, motor inductance at least 240 uH per phase. NOT confirmed.** Simulation meets the 2 V/us limit on U2's drain-sense pin only up to 46 A at turn-off with the bus capacitors 10 % low, and a fault can reach about 45 A with a 27 A trip. X7S temperature drift and ageing add to that 10 %; if they all add up, today's firmware timing supports only about 14 A peak, and a fast cut-off about 20 A. Higher motor inductance helps. Do not quote 24 A until capacitor data, cut-off time and motor inductance are settled.
> - **30 A peak is not supported** by these numbers.
> - **OPEN, blocks ordering: plugging in with a short already on VM** puts Q7 far outside its safe operating area. It needs a check for a short before the input FETs turn on, or a precharge path.
> - **Bus:** fourteen 10 uF 100 V ceramics and one 5.0SMDJ54A clamp on VM. More current than this exceeds the 2 V/us limit on U2's drain-sense pin or the clamp's hot capability.
> - **Input:** TPS48111 with a current shunt instead of the LM74502, because it detects a short circuit. Its VS and current-sense pins only tolerate -1 V, so it needs added protection against a reversed supply. Not simulated yet.
> - **No brake on the board.** The board may then only be used on a supply with a working hardware brake sized for the whole robot's regeneration, and which reports a failed brake. The supply brake must turn on before the board's own regen taper and fault; the levels are still being agreed.
> - **Supply must be fused; there is no fuse on the board.** Silkscreen: `12S max. Fused supply only, 20 A.` See "Supply fuse and reversed polarity" below.
> - **Input current limit:** 17 A for up to 1 s, 10 A average over 10 s, in firmware. This is the budget for everything on one supply port, so boards that share a port must share it. Each board has the TPS48111's slow timer (about 22 A) as its own backup.
> - **A joint held up against gravity falls when the board loses power or faults.** The board has no holding brake.
> - **Silent CAN means coast.** In the firmware on `main`, 0.1 s without a new command while running latches a fault and turns the bridge off. The joint is neither damped nor held.
> - **Accepted limit:** if the supply's brake fails completely, this board can only stop adding energy itself. It cannot keep other motors on the same bus below 60 V.

**Earlier recommendation (superseded, kept for the analysis): option C. Rate the board 12S and protect in two stages, with no firmware in the protection path. Not implemented; needs approval.**

Worst case used: all bridge FETs turn off at 60 A peak with the battery disconnected, so 60 A flows into VM. Bus capacitors are ignored (they only help). Clamp voltages are datasheet maximum at 25 C, interpolated between breakdown and rated current. At about 100 C add roughly 6 V (typical TVS drift).

| | A: today | B: 5 kW TVS | **C: B + 60 V supply for U6/U2** | D: C + hardware brake |
|---|---|---|---|---|
| Change | SMAJ58A | D4 -> 5.0SMDJ51A | + FET follower, 60 V + 10 V Zener, R, C | + comparator into U9 (as OR gate) |
| Bus at 60 A, 25 C / hot | not limited | 82 / 88 V | 82 / 88 V | 82 / 88 V |
| FETs and bus caps, 100 V; U2 VDRAIN/SHx, 102 V | fail | OK | OK | OK |
| U2 VM, 80 V max | fail | **fail** | OK, <= 62 V | OK, <= 62 V |
| U6 VIN, 70 V max | fail | **fail** | OK, <= 62 V | OK, <= 62 V |
| Works with MCU dead | no | bus only | **yes** | yes, brake too |
| Added parts cost at 100 | - | $0.19 | **$0.36** | ~$0.70 (est.) |
| Added area (est.) | - | ~35 mm2 | **~70 mm2** | ~95 mm2 |

- **Parts for C, LCSC stock 2026-12-22:** 5.0SMDJ51A, Liown C2990373 (2,438; $0.23) or LGE C49009620 (1,825). Follower TM05N10MI, 100 V SOT-23, C7422777 (3,000; $0.06; on-resistance specified at 4.5 V). 60 V Zener as D8. 10 V gate Zener BZX384-B10 C118044. Costs exclude JLC per-part loading fees.
- **Why not a smaller TVS at 60 A:** SMCJ51A (1.5 kW) extrapolates to about 128 V and SMDJ51A (3 kW) to about 95 V, about 102 V hot. Two SMDJ51A in parallel match the 5 kW part but cost and occupy more.
- **Energy:** 0.75 x L x Ipk^2 = 0.27 J at 60 A and an *assumed* 100 uH per phase. The TVS is rated for several joules per pulse at 25 C. Measure L for each motor.
- **The brake is not the clamp.** Three 220 Ohm resistors take only about 1.2 A at 82 V, against 60 A. The U9 gate fix makes the brake dependable for slow regen, but it changes no clamp figure above.
- **Why not D now:** a hardware brake has no time limit, and the resistors survive full-on for only about 0.5 s. U9's footprint keeps the option open: a 74AHCT1G32 fits it, but pin 1 must then be cut from GND.
- **Follower:** drops about 2-3 V in normal use (U2 VM and U6 stay in range at 12S; U2 allows VM separate from VDRAIN). Heat is about 0.2 W at an estimated 70 mA. Pulse SOA still to be checked before layout.
- **What it does not cover:** a motor that keeps being driven mechanically, with back-EMF above the clamp. No TVS absorbs continuous regen. That needs a speed limit for the motor/pack combination, or a larger brake.
- **Related fault, U7:** its SRC pin may not exceed VS. VS is clamped at 60 V by D8 while SRC follows the pack until the OV trip (up to 69.3 V). At 12S this does not arise in normal use; it does if the bus rises with the input FETs on. A 12S OV trip near 56-58 V reduces the exposure.
- **14S:** not supported. With 0.1 % dividers and VREFINT correction the worst-case bus reading is still about +/-1.2 V at 60 V (dividers 0.58 %, VREFINT temperature drift 0.62 %, calibration and ageing ~0.15 %, ADC errors ~0.65 % *assumed*, since ST gives no guaranteed maximum at our conditions). A full 14S pack (58.8 V) and the 60.60 V minimum OV trip are 1.8 V apart; two-sided error needs 2.4 V.

#### Every part on the bus against the clamp voltage

The TVS datasheets guarantee a maximum clamp only at 25 C: **82.4 V at 60.7 A**. Neither supplier states a hot maximum or a temperature coefficient, so 88 V is not guaranteed. A 0.1 %/C allowance (typical for this class) gives 90.6 V with the TVS at 125 C; that is the number to design to. The battery side (VBUS48) follows VM only while Q7/Q8 are on. U7 opens them within 1 us of its OV trip, so with the present divider VBUS48 and PSRC reach about 71 V, not 88 V.

| Part | Net | Abs max | Sees | Result with option C |
|---|---|---|---|---|
| Q1-Q6, Q8, Q9 | VM / BRK_D | 100 V | 90.6 V | OK, 9 V left |
| Bus caps C20-C22, C4, C31, C32, C38, C41-C46, C30; pump cap C2 | VM | 100 V rated | 90.6 V | OK |
| U2 VDRAIN, SHx | VM / phases | 102 V | 90.6 V | OK |
| U2 VM | VM | 80 V | <= 62 V behind the follower | OK (fails without it) |
| U6 VIN, EN, SW | VM | 70 V | <= 62 V behind the follower | OK (fails without it) |
| R6, R7 bus divider | VM | 100 V each | 43 V each | OK |
| R30A-C, R36 | VM | pulse-rated | 1.3 A total | OK for <= 0.5 s |
| U1 PA4 (BUS_MON) | VM / 25 | 4.0 V | 3.62 V | OK, see below |
| Q7 | VBUS48 | 100 V | ~71 V | OK |
| R37, R38 battery divider; U1 PA2 (VBAT_MON) | VBUS48 | 100 V each; 4.0 V | 34 V each; 2.8 V | OK |
| **R28 OV divider** | VBUS48 | **75 V working** | ~70 V now, 86 V if VBUS48 followed the clamp | marginal: use a 100 V part |
| **U7 VS, EN** | PVS | **65 V** | D8 57-63 V plus its rise at ~13 mA | marginal |
| **U7 SRC** | PSRC | **must not exceed VS** | up to ~71 V while VS is held near 60 V | **FAIL, today and with option C** |
| C33 | PVS | 100 V | <= 65 V | OK |

- **MCU pins:** PA2 and PA4 are TT_a pins. ST rates them to 4.0 V absolute and states that positive injection does not occur below that, so no current is injected. 4.0 V corresponds to a 100 V bus. The *operating* limit is VDD + 0.3 V (3.53 V at minimum V3, an 88 V bus), so a hot clamp event can exceed it briefly without reaching the absolute maximum. The ADC reads full scale above about 81-83 V.
- **U7 fix, revised: no overvoltage trip, floating ground (proposal, needs simulation).** Lowering the trip does not work: the window clashes with the firmware's regen and brake steps, only just closes at the top, and needs a 62 V 2 % Zener that was not found in stock. Instead, move D8 and R16 (now 10 k) from U7's supply into its ground return, and tie OV to U7's ground. U7 then rides up with the bus: VS to its own ground stays at the Zener voltage (63 V max, limit 65 V) and SRC cannot exceed VS. Same parts, no extra area; R28/R29 go away. This is not TI's application circuit, so it must be simulated (plug-in, turn-on, clamp event) and tested on the bench.
- **Fallback:** TPS48111 (100 V absolute maximum, drives back-to-back FETs, 10 k in LCSC stock, $2.46 at 100). It is the controller nerv uses. It has no overvoltage pin. About +$1.8, a larger package and a new pin map.
- **What is lost either way:** U7 no longer disconnects a supply that is too high. A 14S pack or wrong charger would push current into the TVS until something fails. nerv's own 60 V cut-off covers the robot, not the bench.
- **Battery-side clamp:** nothing protects VBUS48 today. Move the existing SMAJ58A there when the 5 kW part takes its place on VM. Its site has not been checked.

#### Energy, repetition and fit

- **The 0.27 J figure above is too low.** It assumed 100 uH and a stationary motor. The real motor's inductance is higher, and a spinning motor's back-EMF keeps adding energy while the current decays.
- **One 5 kW TVS is not enough at 60 A with a hot board:** about 5.4 kW needed against about 4.7 kW available at 100 C for the longer pulse. At 45 A it is about 3.8 kW against 5.1 kW, with the bus at 77 V (85 V hot). See the current proposal above for the two-clamp version.
- **Repeated events:** at most one per 5 seconds, latching off after three, until measured.
- **FET overshoot:** the TVS lead inductance adds under 0.1 V, because the bus capacitors limit its current rise to a few A/us. The bridge loop (5.7-10.6 nH estimated on A2.2) can add about 24 V at 45 A or 32 V at 60 A if a FET switches at 3 A/ns (assumed). That is acceptable at the 57 V maximum software fault level, but **not on top of a clamped bus: 85 + 24 = 109 V.** The bridge must therefore stay off during a clamp event.
- **Fit (land and body check only, not routed):** the SMC part does not fit in D4's present place. It fits at about (14, 15) turned 90 degrees, only if C32 moves to about (14, 9). The follower, Zeners, R and C fit beside U2 and U6. U2 and U6 are about 20 mm apart, so the 60 V rail between them still has to be routed.

Earlier list of options, for reference (which can be combined):

1. **Raise the weak parts :** a 100 V buck in place of U6, and feed U2 VM from a filtered/clamped or regulated supply (VDRAIN stays on the bus). This is the only option that removes the U6 problem at the source. Footprint change.
2. **Firmware brake and regen limit (needed either way):** brake on near 60 V, below the 60.60 V OV minimum, with regen current cut back when the brake reaches its energy limit. Leaves about 1 V over a full 14S pack (58.8 V), so ADC tolerance matters. No protection if firmware is not running.
3. **Hardware comparator on the brake gate:** works without the MCU. Adds back the comparator A27 removed.
4. **Bigger TVS (SMBJ/SMCJ58A):** lower dynamic resistance, so a lower clamp at the same current, but breakdown alone can reach about 71 V. Cannot protect U6 by itself.
5. **Limit to 12S (50.4 V) with a 51 V TVS and lower OV trip:** more margin, but SMAJ51A still clamps near 82 V at rated current. Reduces the risk, does not close it.

### Brake gate drive: U9 added (A27c)

Q9 (FH1510GS) specifies on-resistance only at VGS 10 V (10 mOhm max) and 4.5 V (13 mOhm max), with a 2.5 V maximum threshold. Earlier revisions drove it from a 3.3 V pin, so no datasheet limit covered it. It probably worked; "MNA-verified" in `SIMULATION-REPORT.md` was a model, not a guarantee.

- **Fix:** U9 (SN74AHCT1G125, 5 V supply from BUS5, TTL input) between PB6 and R31. No 100 V FET specified at 2.5 V or 3.3 V was found in stock.
- **Gate voltage, worst case:** BUS5 >= 4.91 V (Vfb 0.788 V, 1 % divider), U9 drops <= 0.1 V at the R32 load: **>= 4.81 V**, over -40 to 125 C. BUS5 max is 5.24 V (U9 limit 5.5 V).
- **Input, worst case:** U9 needs 2.0 V. PB6 gives at least 2.8 V with V3 at its 3.23 V minimum.
- **On-state:** 13 mOhm max at 25 C, about 26 mOhm hot (x2 assumed). At 1.18 A (82.4 V clamp, resistors 5 % low): 31 mV, 0.04 W.
- **Off by default:** with the MCU in reset or V3 missing, R40 holds U9's input at <= 0.1 V (1 uA maximum leakage; limit 0.8 V) and U9 holds the gate low. While BUS5 is absent or rising, TI does not specify U9's output below 4.5 V; its input and enable are both low, so it can only pull low or float, and **R32 (100 k, at the gate itself) holds Q9 off**. VM rises at about 0.6 V/ms through Q7/Q8, which couples only about 6 mV onto the gate.
- **Firmware:** R31 is now 330 Ohm, so edges take about 1 us. Keep brake PWM at or below about 5 kHz (about 0.2 W switching loss at 5 kHz).

### Production programming: BOOT0 option bytes (required)

CAN_RX is on PB8/BOOT0. The transceiver holds RXD high when the bus is idle, and R15 (10 k) cannot override it. With factory option bytes the MCU can therefore start in the system bootloader instead of flash. Program every board once over SWD:

`STM32_Programmer_CLI -c port=SWD -ob nSWBOOT0=0 nBOOT0=1`

No STM32 firmware or programming script lives in this repo, so nothing sets this today.

### Other notes

- **U3 firmware:** the MT6835 needs a new driver (SPI mode 3, ≤16 MHz, 24-bit commands). It is not register- or frame-compatible with the MA730. Pin moves: ENC_CS PC4 → PB1, ENABLE PC6 → PB11.
- **U6 idle current:** LMR51606**YF** is forced-PWM, so no-load input current is in the mA range instead of the µA range of the PFM part (YDBVR, 2 in stock). Matters for battery storage; not measured.
- **R30A–C:** 13.75 W each at 55 V full-on. The AS12 choice assumes ≤0.5 s full-on events (≤7 J per resistor) and ≤14% long-run duty. Firmware must enforce both.
- **L1:** changed to FNR4030S100MT (approved by Cam). Rated saturation 1.95 A (2.40 A is the typical figure LCSC lists) against U6's 1.4 A maximum peak limit. 3.0 mm tall.
- **Clock:** Y1 (25 MHz CMOS) drives PF0/OSC_IN; +/-50 ppm all-in to 105 C. FDCAN cannot meet tolerance from HSI16 (-2/+1.5 % over temperature).
- **Battery-side sense:** VBUS48 /25 on PA2 with 100 nF (about 1 ms). 100 V gives 4.0 V, the pin's abs max, and there is no clamp diode to back-feed an unpowered MCU. Slow state checks only.
- **Not added:** motor thermistor input (no free connector position) and a W-leg temperature sensor (would widen the reroute).
- **Placement rotations:** not verified yet. Every polarized part must be checked in JLC's preview, and "Confirm Parts Placement" turned on, before any order.
