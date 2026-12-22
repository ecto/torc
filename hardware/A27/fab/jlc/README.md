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

**Recommendation for Cam (2026-12-22): rate the board 12S and protect in two stages. No firmware in the protection path. Not implemented; needs approval.**

1. **Bus clamp:** replace D4 (SMAJ58A, 400 W) with a 5 kW 5.0SMDJ51A in SMC. Its rated clamp is 82.4 V at about 60 A, so the bus stays under the 100 V FETs and capacitors and U2's 102 V VDRAIN/SHx limit, with about 17 V to spare. The present SMAJ58A is rated for only 4.3 A; at 60 A it is far outside its rating and does not clamp usefully.
2. **Local supply for the weak parts:** feed U6 VIN and U2 VM (not VDRAIN) through a 100 V N-FET source follower with its gate held by a 60 V Zener (D8's part, already on the BOM), a 100 k resistor and a gate-source Zener. Those pins then stay below about 60 V while the bus is at 82 V.

| | Today (SMAJ58A) | 5 kW TVS only | Recommended (TVS + follower) |
|---|---|---|---|
| Bus at 60 A peak | not limited | <= 82.4 V | <= 82.4 V |
| FETs / caps, 100 V | not protected | OK | OK |
| U2 VM, 80 V | not protected | **exceeded** | OK, <= ~60 V |
| U6, 70 V | not protected | **exceeded** | OK, <= ~60 V |
| Added parts | - | swap 1 | swap 1, add 4 small |
| Added cost, estimate | - | ~$0.30 | ~$0.50 |
| Added area, estimate | - | ~35 mm2 | ~65 mm2 |

- **Energy:** stored winding energy is 0.75 x L x Ipk^2 (three-phase, L per phase). At 60 A peak and an *assumed* 100 uH that is 0.27 J. The ~90 uF nominal on VM alone would let 50.4 V rise to about 92 V, or about 120 V if DC bias halves it. A 5 kW (10/1000 us) TVS handles several joules in a single pulse. L must be confirmed per motor.
- **What it does not cover:** a motor that keeps being driven mechanically, with back-EMF above the clamp. No TVS absorbs continuous regen. That needs a speed limit for the motor/pack combination, or a larger brake.
- **Still to check before approval:** 5.0SMDJ51A stock at JLC (my search could not confirm it), follower FET choice, SOA and heating at the U6 + U2 current (~0.15 A assumed), and U2 behaviour with VM below VDRAIN.
- **Related fault, U7:** its SRC pin may not exceed VS. VS is clamped at 60 V by D8 while SRC follows the pack until the OV trip (up to 69.3 V). At 12S this does not arise in normal use; it does if the bus rises with the input FETs on. A 12S OV trip near 56-58 V reduces the exposure.
- **14S:** not supported. With 0.1 % dividers and VREFINT correction the worst-case bus reading is still about +/-1.2 V at 60 V (dividers 0.58 %, VREFINT temperature drift 0.62 %, calibration and ageing ~0.15 %, ADC errors ~0.65 % *assumed*, since ST gives no guaranteed maximum at our conditions). A full 14S pack (58.8 V) and the 60.60 V minimum OV trip are 1.8 V apart; two-sided error needs 2.4 V.

Earlier list of options, for reference (which can be combined):

1. **Raise the weak parts :** a 100 V buck in place of U6, and feed U2 VM from a filtered/clamped or regulated supply (VDRAIN stays on the bus). This is the only option that removes the U6 problem at the source. Footprint change.
2. **Firmware brake and regen limit (needed either way):** brake on near 60 V, below the 60.60 V OV minimum, with regen current cut back when the brake reaches its energy limit. Leaves about 1 V over a full 14S pack (58.8 V), so ADC tolerance matters. No protection if firmware is not running.
3. **Hardware comparator on the brake gate:** works without the MCU. Adds back the comparator A27 removed.
4. **Bigger TVS (SMBJ/SMCJ58A):** lower dynamic resistance, so a lower clamp at the same current, but breakdown alone can reach about 71 V. Cannot protect U6 by itself.
5. **Limit to 12S (50.4 V) with a 51 V TVS and lower OV trip:** more margin, but SMAJ51A still clamps near 82 V at rated current. Reduces the risk, does not close it.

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
