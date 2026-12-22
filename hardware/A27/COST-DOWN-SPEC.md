# torc A2.7 Cost-Down & Production Engineering Spec

Target product: `torc pro` ($139 MSRP) — 60 mm round 100V / 38–40 A RMS continuous, **60 A peak** burst (peak, not RMS) single-sided FOC motor controller.  

> **Newer design basis (2026-12-22, on paper): target 24 A peak / 17 A RMS, 12S, at least 240 uH per phase; not confirmed and possibly lower.** The 40 A RMS / 60 A peak figures below are superseded. See "Current design basis" in `fab/jlc/README.md`.
>
> **Rating (2026-12-22): 12S maximum (50.4 V), 40 A RMS, 60 A peak.** 60 A is a *peak* value: the DRV8353 sense amplifier is linear to about 70 A peak with 2 mΩ shunts at gain 10, so 60 A RMS (85 A peak) cannot be measured. Current ratings are still subject to the power-copper check (`POWER-COPPER.md`), which this board fails. 14S claims below are withdrawn. Do not order.
Status: **`torc-a26` proto order ON HOLD** (CircuitHub project [`372959`](https://app.circuithub.com/project/372959/torc-a26)). **`torc-a27b` patched, routed in vcad, 6-pass simulation verified (0 fails / 0 warnings), KiCad 10.0.9 DRC with refilled zones: 0 errors / 0 unconnected / 1 `via_dangling` warning (fails the power-copper check), and quote-verified on CircuitHub** (project [`372967`](https://app.circuithub.com/project/372967/torc-a27), Rev 2 `84631`, board `140129`, **2 oz outer / 1 oz inner ENIG matte black**, **quote-only — no order submitted**).

---

## 1. `torc-a27b` Layout, Routing, DRC & Simulation Proof

Laid out and routed natively in vcad/Rust (`hardware/source/torc_a27.rs` -> `hardware/A27/torc-a27.vcad` -> `torc-a27.kicad_pcb`), preserving the 60 mm round matte-black single-sided SMD + flat thermal-pad back mechanical standard, opposing 3 & 9 o'clock `XT30PW(2+2)-M` exits, `MA730GQ-Z` magnetic encoder dead-center at `(30.00, 30.00)`, and full-scale gold orc back silkscreen stamped `REV A2.7`.

| Check | `torc-a26` | `torc-a27b` (Patched Final) |
|---|---|---|
| KiCad 10.0.9 DRC errors (`--refill-zones`, 2026-12-22) | 0 (1 `via_dangling`, 1 `copper_sliver` warning) | **0** (`0` unconnected, `0` parity, 1 `via_dangling` warning) |
| `vcad` DRC errors (not DRC evidence, see [`../README.md`](../README.md#drc-evidence)) | 0 | 0 (`0` split nets) |
| Native Rust 6-pass sim (`torc_a27_sim.rs`) | Not run | **0 critical fails, 0 warnings** (all 6 passes clean) |
| Power copper min width (`SA/SB/SC`, `U/V/W`, `VBUS48`, `PSRC`, `VM`) | Unverified | **2.00–2.60 mm locked** (`13–15` vias/phase, `55` `VM` vias) |
| Assembly process | Mixed SMT + THT (`USB4105`) + VIPPO | **100% single-sided SMT** (`USB4110-GF-A`), `J4`/`J5` consigned/DNP on US runs |
| Electrical placements | 101 (99 SMT + 2 XT30) | **94** (`91` SMT + `2` consigned XT30 + `1` `JP1` DNP) |
| CircuitHub Rev 2 (`84631`, 2 oz/1 oz) status | `fb=1` | **`orderable: true`, `0` blockers** at qty 10 & 25 (`fb=0` at qty 25) |

Deliverables in `hardware/A27/`:
- Native CAD/ECAD: `torc-a27.vcad`, `torc-a27.kicad_pcb` (with filled `In1.Cu` `GND` & `In2.Cu` `VM` zones), `torc-a27.kicad_sch`, `torc-a27.kicad_pro`, `drc.json`, `drc.rpt`.
- Simulation report: [`SIMULATION-REPORT.md`](./SIMULATION-REPORT.md) + source `hardware/source/torc_a27_sim.rs`.
- Custom silkscreen modules: `Muni.pretty/A27_silk_front.kicad_mod` (902 strokes), `A27_silk_back.kicad_mod` (2,304 strokes, `REV A2.7` + 1.0× gold orc at `(30.00, 30.00)`).
- Fab package (`fab/`): `gerbers/` (filled-zone 4-layer Gerbers + Excellon PTH/NPTH drills), `torc-a27-cpl.csv` (front-side CPL), `torc-a27-bom-circuithub.csv`, and [`torc-a27-bom-lcsc.csv`](./torc-a27-bom-lcsc.csv).
- 3D STEP renders (`render-3d/`): `kicad-3d-top.png`, `kicad-3d-hero.png`, `kicad-3d-rear.png`, `kicad-3d-rear-hero.png`.

---

## 2. `torc-a27b` Schematic, BOM & DFM Changes (vs `torc-a26` + Pre-Fab Sim Patches)

Full production BOM with verified LCSC part numbers and qty 100 / 500 pricing is in [`torc-a27-bom-lcsc.csv`](./torc-a27-bom-lcsc.csv) (47 BOM lines, 94 placements — 1:1 match with `fab/torc-a27-bom-circuithub.csv` and `torc-a27.kicad_pcb`).

1. **All-SMT USB-C (`J6`)**: Swapped `USB4105-GF-A` (4 through-hole shell stakes) to GCT **`USB4110-GF-A`** ([datasheet](https://www.mouser.com/datasheet/2/837/USB4110-2888203.pdf), LCSC `C5143397`, KiCad footprint [`USB_C_Receptacle_GCT_USB4110`](https://gitlab.com/kicad/libraries/kicad-footprints/-/blob/8.0.9/Connector_USB.pretty/USB_C_Receptacle_GCT_USB4110.kicad_mod)) — 100% SMT contacts and SMT shell stakes, eliminating the THT wave/hand-solder pass on US builds.
2. **Standard 0.50/0.20 mm vias (no VIPPO surcharge)**: All 450 vias use `0.50/0.20 mm` (`0.15 mm` annular ring), eliminating CircuitHub `viaFillAndCap` VIPPO fees and [JLCPCB 4-layer](https://jlcpcb.com/features/4-layer-pcb) resin-plug surcharges ([JLCPCB cost drivers](https://jlcpcb.com/blog/custom-pcb-cost)).
3. **Locked 2.00–2.60 mm power copper + filled inner planes (`torc-a27b` patch #2)**: Protected high-current trunks (`SA/SB/SC = 2.40 mm`, `U/V/W = 2.60 mm` + `13–15` stitched vias per phase, `VBUS48 = 2.20–2.40 mm`, `PSRC = 2.35 mm`, `VM = 2.00 mm` + `55` vias) plus solid filled `In1.Cu` `GND` and `In2.Cu` `VM` pours. Verified `~38–40 A RMS` continuous on 2 oz outer copper + flat-back thermal pad (`45°C` housing).
4. **STM32G431 FDCAN1 pinmux + BOOT0 pull-down (`torc-a27b` patch #1)**: Wired `CAN_RX -> U1.46` (`PB8-BOOT0`, `AF9 FDCAN1_RX`) with `R15` (`10 kΩ`) pull-down to `GND`, `CAN_TX -> U1.47` (`PB9`, `AF9 FDCAN1_TX`), and `BRK_O -> U1.44` (`PB6`, `TIM4_CH1`) per [ST DS12589 Table 12](https://www.st.com/resource/en/datasheet/stm32g431c6.pdf).
5. **CAN-FD transceiver (`U4`) & termination (`JP1`)**: Wired `U4.3` (`VCC`) to `BUS5` (5V) and `U4.5` (`VIO`) to `V3` (3.3V) for SOIC-8 5 Mbps CAN-FD parts — **`SIT1044T/3`** ([LCSC `C2922538`](https://www.lcsc.com/product-detail/CAN-ICs_SIT-SIT1044T-3_C2922538.html), $0.276 @ 100 / $0.238 @ 500) on Shenzhen runs and NXP **`TJA1051T/3/1J`** ([datasheet](https://www.mouser.com/datasheet/3/118/1/TJA1051.pdf)) on CircuitHub US builds. Replaced the $2.77 `AQY212GS` opto-relay with **`JP1`** (`0603 0R DNP` jumper in series with `R12` 120 Ω).
6. **Current shunts (`R20–R22`)**: 2-terminal 2512 3W 2 mΩ ±1% ±50 ppm shunts (**`HoLLR2512-3W-2mR-1%`**, [LCSC `C2994640`](https://www.lcsc.com/product-detail/C2994640.html), $0.051 @ 50+ / $0.042 @ 500+; US proto drop-in `CSNL2512FT2L00`) with split Kelvin sense routing on the PCB pads.
7. **Regen brake chopper (`Q9` `torc-a27b` patch #3)**: Removed standalone `TLV3012` comparator (`U9`) and resistors (`R33–R35`); `U1.44` (`PB6 TIM4_CH1`) drives `Q9` through `R31` (`10 Ω`). Swapped LCSC `Q9` to logic-level **`FH1510GS`** ([LCSC `C5453924`](https://datasheet.lcsc.com/datasheet/pdf/c5dc313ab01d017b90f5fd276dd18372.pdf?productCode=C5453924), PDFN5x6-8L, 100 V, 50 A, `Vgs(th) max = 2.5 V`, $0.275 @ 100 / $0.238 @ 500) and US proto `Q9` to **`AONS66920`** ([AOS](https://www.aosmd.com/products/mosfets/medium-voltage-mosfets-40v-400v/aons66920)) — MNA-verified full saturation (`< 0.13 W` across typ, max, and `-10°C`).
8. **`LM74502` `VS` & OVLO resistors (`R16`, `R29` — `torc-a27b` patches #4 & #5)**: Dropped `R16` to **`1 kΩ`** ([`RC0603FR-071KL`, LCSC `C22548`](https://www.lcsc.com/product-detail/C22548.html)) for `0.60 V` max charge-pump drop on `12 V` bench supplies, and updated `R29` to **`1.96 kΩ 0.1% 25 ppm`** (`ERA-3AEB1961V` Panasonic / [`RG1608P-1961-B-T5`](https://www.digikey.com/en/products/detail/susumu/RG1608P-1961-B-T5/1260442) Susumu) so [LM74502](https://www.ti.com/document-viewer/LM74502/datasheet) OVLO trips at **`65.03 V` typ (`60.60 V` min)**, cleanly clearing 14S Li-ion (`58.8 V` full charge).
9. **Core silicon & connectors**: `U1` **`STM32G431CBU6`** (`C529356`), `U2` **`DRV8353SRTAR`** ([datasheet](https://www.ti.com/lit/ds/symlink/drv8353.pdf), `C701785`), `U3` **`MA730GQ-Z`** ([datasheet](https://www.mouser.com/datasheet/2/277/MA730GQ_Z-2945391.pdf), dead-center `(30.00, 30.00)`), `Q1–Q8` Infineon `BSC040N10NS5` (`C534334`, $0.58 @100, 7.7k JLC stock; HXY clone `C53262891` has only 510 in stock), `J4`/`J5` Amass **`XT30PW(2+2)-M.G.B`** ([LCSC `C19268030`](https://www.lcsc.com/product-detail/C19268030.html), **$0.578/ea = $1.16/bd** at qty 10–100; $0.482/ea at 500+, DNP on CircuitHub US runs).

---

## 3. Live CircuitHub Quote Comparison (`torc-a27b` 2 oz vs `torc-a26` — Quote-Only, No Order Placed)

`torc-a27b` Rev 2 is configured at the **true 2 oz outer / 1 oz inner production thermal stackup** (4-layer 1.6 mm FR-4, ENIG, matte black soldermask, `J4`/`J5`/`JP1` DNP; **`orderable: true`, `0` blockers** at both qty 10 and qty 25):
- **`torc-a26` (ON HOLD)**: Project [`372959`](https://app.circuithub.com/project/372959/torc-a26), rev `84600`, board `140098` (1 oz/1 oz, VIPPO, THT USB-C).
- **`torc-a27b` (READY)**: Project [`372967`](https://app.circuithub.com/project/372967/torc-a27), **Rev 2 `84631`, board `140129` (2 oz outer / 1 oz inner, no VIPPO, all-SMT USB-C, 6-pass sim verified)**.

| Qty & Tier | `torc-a26` (1 oz, ON HOLD) | `torc-a27b` Rev 2 (2 oz/1 oz Live) | Savings vs `A2.6` (even with 2 oz upgrade) | + LCSC `C19268030` (`J4`/`J5`) |
|---|---|---|---|---|
| **Qty 10 — Priority** (2027-01-19) | $2,571.95 ($257.20/bd) | **$2,363.50 ($236.35/bd)** | **-$208.45 (-8.1%)** | +$11.56 ($1.16/bd) + ship |
| **Qty 10 — Standard** (2027-01-20) | $2,443.35 ($244.34/bd) | **$2,245.32 ($224.53/bd)** | **-$198.03 (-8.1%)** | +$11.56 ($1.16/bd) + ship |
| **Qty 10 — Flexible** (2027-01-25) | $2,321.18 ($232.12/bd) | **$2,133.05 ($213.31/bd)** | **-$188.13 (-8.1%)** | +$11.56 ($1.16/bd) + ship |
| **Qty 25 — Priority** (2027-01-19) | $4,387.69 ($175.51/bd) | **$3,995.93 ($159.84/bd)** | **-$391.76 (-8.9%)** | +$28.90 ($1.16/bd) + ship |
| **Qty 25 — Standard** (2027-01-20) | $4,168.30 ($166.73/bd) | **$3,796.13 ($151.85/bd)** | **-$372.17 (-8.9%)** | +$28.90 ($1.16/bd) + ship |
| **Qty 25 — Flexible** (2027-01-26) | $3,959.88 ($158.40/bd) | **$3,606.32 ($144.25/bd)** | **-$353.56 (-8.9%)** | +$28.90 ($1.16/bd) + ship |

- Breakdown (2 oz/1 oz Rev 2): Qty 10 Flexible = Boards `$574.06` + Parts `$710.22` + Assembly `$848.77`; Qty 25 Flexible = Boards `$1,054.66` + Parts `$1,753.02` + Assembly `$798.64`.
- Note on 1 oz Grid Proto vs 2 oz: Dropping outer copper to `1 oz` saves ~$200 at qty 10 (and enables CircuitHub Grid Proto when capacity opens), but Pass 6 thermal sim shows `1 oz` derates continuous current below `40 A` (`137.5°C` vs `127.8°C` on `2 oz`), so `2 oz` outer / `1 oz` inner remains the recommended build setting. At qty 100 on CircuitHub, `U6` (`LMR51606YDBVR`) currently hits a US distributor stock cap; qty 100+ production targets JLCPCB + LCSC.

---

## 4. End-to-End COGS & Gross Margin Summary (`torc pro` @ $139 MSRP)

| Build Configuration | Qty | BOM / bd | PCB + Asm / bd | Freight / Tariff Est. | Est. Landed / bd | Gross Margin @ $139 |
|---|---|---|---|---|---|---|
| `torc-a26` CircuitHub Standard (1 oz, ON HOLD) | 10 | $84.81 | $159.53 | — | $245.50* | -76.6% (proto) |
| **`torc-a27b` CircuitHub Flexible (2 oz live `84631`)** | **10** | **$71.02** | **$142.28** | — | **$214.46*** | **-54.3% (US 2 oz proto)** |
| **`torc-a27b` CircuitHub Flexible (2 oz live `84631`)** | **25** | **$70.12** | **$74.13** | — | **$145.41*** | **-4.6% (US 2 oz pilot)** |
| **`torc-a27b` JLCPCB Standard PCBA (live quote 2026-12-22, Infineon FETs, 2 oz)** | **10** | **$28.63†** | **$24.52** | ~$4.00 | **~$57.15** | **58.9%** |
| **`torc-a27b` JLCPCB Standard PCBA (live quote 2026-12-22, Infineon FETs, 2 oz)** | **50** | **$26.16†** | **$6.82** | ~$4.00 | **~$36.98** | **73.4%** |
| **`torc-a27b` JLCPCB Standard PCBA (live quote 2026-12-22, Infineon FETs, 2 oz)** | **100** | **$23.07†** | **$4.85** | ~$4.00 | **~$31.92** | **77.0%** |
| `torc-a27b` JLCPCB + LCSC (not quoted; JLC 500-pc list prices) | 500 | $22.47 | ~$3.50 (est.) | ~$3.50 | ~$29.47 | 78.8% |

Source: JLCPCB Standard PCBA quotes for qty 10 / 50 / 100 (drafts only, not ordered). Totals $432.31 / $1,170.74 / $1,934.78 with U1/U3 not placed; breakdown and lead times in `fab/jlc/README.md`. "BOM / bd" = JLC components ÷ qty, plus U1 `STM32G431CBU6` and U3 `MA730GQ-Z` at JLC list price ($9.48/bd at 10–50, $8.53/bd at 100). Both have 0 JLC stock, so they need JLC global-sourcing/pre-order or consignment. "PCB + Asm / bd" = PCB (with 71×71 mm edge rails) + setup, stencil, extended-part feeder loading ($63.55/order), SMT, hand-solder (J4/J5) and packaging, ÷ qty. Freight is an estimate, not quoted. The earlier $23–31 JLC BOM rows used LCSC numbers that resolved to the wrong parts (see `fab/jlc/README.md`); the HXY FET row is dropped because C53262891 has only 510 in stock and genuine Infineon `C534334` is now $0.58 @100.

† Includes U1 + U3 at JLC list price; actual cost depends on how they are sourced.

Note: US rows include $1.16/bd for 2× `XT30PW(2+2)-M.G.B` (`LCSC C19268030`) hand-soldered in-house; Shenzhen JLCPCB/LCSC rows include `J4`/`J5` in BOM + JLC hand-solder assembly, 2 oz outer copper, and `MA730GQ-Z` for zero firmware delta.
