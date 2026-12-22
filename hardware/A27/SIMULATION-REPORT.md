# torc A2.7b Pre-Fab Electrical, Copper & Thermal Simulation Report

> **Newer design basis (2026-12-22, on paper): target 24 A peak / 17 A RMS, 12S, at least 240 uH per phase; not confirmed and possibly lower.** The 40 A RMS / 60 A peak figures below are superseded. See "Current design basis" in `fab/jlc/README.md`.

**Board under test:** `hardware/A27/torc-a27.vcad` (`torc-a27b` patched build: 103 footprints, 76 routed electrical nets / 105 KiCad netlist nodes, 2,061 traces, 450 vias, 2 filled copper zones `In1.Cu` `GND` + `In2.Cu` `VM`, 4-layer 60 mm disc, 2 oz outer / 1 oz inner).  
**Simulator:** Native Rust `vcad-ecad-sim` (SPICE2 Trapezoidal MNA, microstrip/differential-pair impedance, via thermal resistance, STM32G4 pinmux + widest-path copper bottleneck audit) — source in `hardware/source/torc_a27_sim.rs`.  
> **DO NOT ORDER (2026-12-22).** The verdict below is withdrawn: the battery input reaches Q7 through one signal-width track and one via, which these passes did not check. See `POWER-COPPER.md`. The `vcad` DRC count is not evidence either; the DRC result that counts is KiCad 10.0.9, below. The 82.8 V hot-plug PASS is also wrong (see `fab/jlc/README.md`).

**Pre-Fab Verdict:** **READY FOR FAB — 0 CRITICAL SHOWSTOPPER FAILS, 0 WARNINGS ACROSS ALL 6 SIMULATION PASSES**, **0 `vcad` DRC errors**, **0 KiCad 9.0.3 DRC errors & 0 unconnected items (with filled `In1.Cu` and `In2.Cu` zones)**, and **0 CircuitHub blockers (`orderable: true` on Rev 2 `84631` at qty 10 & 25)**.

---

## Executive Scorecard (`torc-a27` -> `torc-a27b`)

| Pass | Subsystem | Pre-Patch (`torc-a27`) | Post-Patch (`torc-a27b`) | Key Verified Result |
|---|---|---|---|---|
| **1A** | `U1` (`STM32G431CBU6`) Pinmux | FAIL (Showstopper #1) | **PASS (0 fails)** | `CAN_RX = PB8` (pin 46, `AF9 FDCAN1_RX`) + `R15` 10 kΩ pull-down; `CAN_TX = PB9` (pin 47, `AF9 FDCAN1_TX`); `BRK_O = PB6` (pin 44, `TIM4_CH1`) per [ST DS12589](https://www.st.com/resource/en/datasheet/stm32g431c6.pdf). |
| **1B** | `U2–U7`, `D5`, `J6` Pinouts | PASS (1 warn) | **PASS (0 warns)** | All 8 supporting ICs & `USB4110-GF-A` match datasheets pin-for-pin; `R16` dropped from `10 kΩ` to `1 kΩ` (`0.60 V` max drop at `600 µA` `LM74502` charge-pump draw). |
| **2A** | Power Copper & Via Audit | FAIL (Showstopper #2) | **PASS (0 fails)** | Every high-current net locked at `2.00–2.60 mm` minimum width (`SA/SB/SC = 2.40 mm`, `U/V/W = 2.60 mm` + 13–15 vias/phase, `VBUS48 = 2.20–2.40 mm`, `PSRC = 2.35 mm`, `VM = 2.00 mm` + 55 vias); `0` sub-millimeter bottlenecks. |
| **2B/C** | Gate Loops & High-Speed SI | PASS | **PASS** | USB 2.0 FS (`161.2 ps` skew, `Zdiff = 114.2 Ω`, `L/λ < 0.02`) & CAN-FD (`35.1 ps` skew, `Zdiff = 115.1 Ω`) pass. Worst-leg gate loops: Leg A `GHA = 28.1 mm` (`29.3 nH`), `GLA = 36.1 mm` (`35.2 nH`). |
| **3** | MNA Half-Bridge Switching | PASS (with FW cap) | **PASS (with FW cap)** | `IDRIVE ≤ 150/300 mA` keeps `Vds_pk ≤ 73.6 V`, `dV/dt ≤ 0.90 V/ns`, `V_miller ≤ 0.78 V` at `60 V / 60 A`. Firmware rule: cap `DRV8353S` `IDRIVEP ≤ 150 mA / IDRIVEN ≤ 300 mA` (`100/200 mA` @ 60 V). |
| **4** | Power Tree & Hot-Plug Inrush | PASS (1 warn) | **PASS (0 warns)** | `BUS5 = 5.071 V`, `VBUS_MON = 1/25` (`82.5 V FS`), `LM74502` soft-start `0.60 V/ms` (`27 mA` inrush). `R29 = 1.96 kΩ 0.1%` raises OVLO to `65.03 V` typ (`60.60 V` min) — clears 14S Li-ion (`58.8 V` full charge). |
| **5** | MNA Regen Brake Chopper | WARN (LCSC fail) | **PASS (all corners)** | `Q9 = FH1510GS` ([LCSC `C5453924`](https://datasheet.lcsc.com/datasheet/pdf/c5dc313ab01d017b90f5fd276dd18372.pdf?productCode=C5453924)) / [`AONS66920`](https://www.aosmd.com/products/mosfets/medium-voltage-mosfets-40v-400v/aons66920) (`Vgs(th) max = 2.5 V`) fully saturates at `3.25 V` GPIO: `0.046–0.128 W` across typ, max, and `-10°C` cold corners. |
| **6** | 3-Phase FOC Thermal Stackup | PASS (post-fix) | **PASS** | 2 oz outer copper + flat-back `3 W/mK` thermal pad (`45°C` housing): **~38–40 A RMS continuous** (`Tj ≤ 125–128°C`), **60 A peak burst**, **~12 A RMS free air**. |

---

## Pass 1 — Silicon Pinmux & Datasheet Pin-for-Pin Audit

> **This pass covers the old parts** (`U1` STM32G431CBU6, `U3` MA730). Rechecked 2026-12-22 for the parts A27c uses, land net by land net against the datasheets:
> - **`U1` in LQFP-48** (ST DS12589 Table 12, LQFP48 column): all 26 port signals, clock, reset, supply and ground pins match. Pins run counterclockwise from above, as the package does. Unconnected: 2-4, 6, 18, 22, 40-42.
> - **`U3` MT6835GT** (MagnTek pin table, TSSOP-16): MISO 5, MOSI 6, SCK 7, CSN 8, VDD 9, VSS 12 match. Unconnected: 1-4, 10, 11, 13-16. Pins 4 (CAL_EN) and 13 (TEST_EN) have internal 250 kOhm pull-downs, and MagnTek's reference circuit without self-calibration leaves 4, 11 and 13 open, as here.
> - **`J4`, `J5`:** not covered by this pass, and **mirrored**. See `fab/jlc/README.md`.

- **`U1` ([STM32G431CBU6, ST DS12589 Table 12](https://www.st.com/resource/en/datasheet/stm32g431c6.pdf)):**
  - `CAN_RX` -> pin `46` (`PB8-BOOT0`, `AF9 FDCAN1_RX`) with `R15` (`10 kΩ`) pull-down to `GND` so `PB8-BOOT0` stays deterministically LOW during USB-only bring-up (also program `nSWBOOT0 = 0` at factory flash).
  - `CAN_TX` -> pin `47` (`PB9`, `AF9 FDCAN1_TX`).
  - `BRK_O` -> pin `44` (`PB6`, `TIM4_CH1`) -> `R31` (`10 Ω`) -> `Q9` gate.
  - All remaining `U1` peripherals verified: `TIM1` complementary PWM (`PA8/9/10`, `PB13/14/15`), `TIM1_BKIN` (`PB12 = nFAULT`), `SPI1` (`PA5/6/7`), `USB 2.0 FS` (`PA11/12`), `SWD` (`PA13/14`), ADCs (`PA0/PA1/PB0/PA3/PA4`), power & exposed-pad `GND`.
- **Supporting ICs & Connectors (100% pin-for-pin verified):** `U2` [DRV8353SRTAR](https://www.ti.com/lit/ds/symlink/drv8353.pdf) (40+EP), `U3` [MA730GQ-Z](https://www.mouser.com/datasheet/2/277/MA730GQ_Z-2945391.pdf) (QFN-16), `U4` [TJA1051T/3](https://www.mouser.com/datasheet/3/118/1/TJA1051.pdf) / [SIT1044T/3 (`C2922538`)](https://www.lcsc.com/product-detail/CAN-ICs_SIT-SIT1044T-3_C2922538.html) (SOIC-8), `U5` [TLV75733PDBVR](https://www.lcsc.com/datasheet/C485517.pdf) (SOT23-5), `U6` [LMR51606YDBVR](https://www.ti.com/lit/ds/symlink/lmr51606.pdf) (SOT23-6), `U7` [LM74502DDFR](https://www.ti.com/document-viewer/LM74502/datasheet) (TSOT23-8), `D5` [USBLC6-2SC6](https://www.st.com/resource/en/datasheet/usblc6-2.pdf) (SOT23-6), `J6` [USB4110-GF-A](https://www.mouser.com/datasheet/2/837/USB4110-2888203.pdf) (16-pin L→R all-SMT).
- **`U7.VS` series resistor (`R16`):** Reduced from `10 kΩ` to **`1 kΩ`** ([`RC0603FR-071KL`, LCSC `C22548`](https://www.lcsc.com/product-detail/C22548.html)), limiting max voltage drop at `600 µA` `LM74502` charge-pump current to **`0.60 V`** (safe for `12 V` bench bring-up).

---

## Pass 2 — High-Current Copper, Vias & High-Speed Signal Integrity

### 2A. Widest-Path Power Copper Bottleneck Audit (`torc-a27b`)
All high-current trunks are locked prior to signal routing and verified on the final exported `torc-a27.vcad` geometry:

| Path | Net | Min Width (mm) | Target (mm) | 2 oz Onderdonk Fuse @ 40 A | Vias on Net | Verdict |
|---|---|---:|---:|---:|---:|---|
| `Q2.S -> R20.1` | `SA` | **2.40** | 1.00 | 1,376.6 ms | 0 | **PASS** |
| `Q4.S -> R21.1` | `SB` | **2.40** | 1.00 | 1,376.6 ms | 0 | **PASS** |
| `Q6.S -> R22.1` | `SC` | **2.40** | 1.00 | 1,376.6 ms | 0 | **PASS** |
| `Q2.D -> J1.3` | `U` | **2.60** | 2.00 | 1,615.6 ms | 13 | **PASS** |
| `Q4.D -> J1.2` | `V` | **2.60** | 2.00 | 1,615.6 ms | 15 | **PASS** |
| `Q6.D -> J1.1` | `W` | **2.60** | 2.00 | 1,615.6 ms | 15 | **PASS** |
| `J4.1 -> Q7.D` | `VBUS48` | **2.20** | 2.00 | 1,156.7 ms | 7 | **PASS** |
| `J5.1 -> Q7.D` | `VBUS48` | **2.40** | 2.00 | 1,376.6 ms | 7 | **PASS** |
| `J4.1 -> J5.1` | `VBUS48` | **2.20** | 2.00 | 1,156.7 ms | 7 | **PASS** |
| `Q7.S -> Q8.S` | `PSRC` | **2.35** | 1.40 | 1,319.9 ms | 0 | **PASS** |
| `Q8.D -> Q5.D` | `VM` | **2.00** | 2.00 | 956.0 ms | 55 | **PASS** |

### 2B. Gate Drive Loops & 2C. High-Speed SI (2 oz outer, `h = 0.21 mm`)
- **Gate loops:** Leg A (worst) `GHA = 28.1 mm` (`6` vias, `L ≈ 29.3 nH`), `GLA = 36.1 mm` (`5` vias, `L ≈ 35.2 nH`); Leg B `GHB = 30.3 mm` (`3` vias), `GLB = 11.9 mm` (`2` vias); Leg C `GHC = 13.6 mm` (`2` vias), `GLC = 9.1 mm` (`2` vias).
- **USB 2.0 FS (12 Mbps, `83.3 ns` bit):** `DP = 32.3 mm`, `DM = 58.5 mm` (`skew = 161.2 ps`, `Z0 = 57.6 Ω`, `Zdiff = 114.2 Ω`, `L/λ < 0.02`) -> **PASS**.
- **CAN-FD (5 Mbps, `200 ns` bit):** `CAN_H = 98.5 mm`, `CAN_L = 92.7 mm` (`skew = 35.1 ps`, `Zdiff = 115.1 Ω` vs `120 Ω`) -> **PASS**.

---

## Pass 3 — SPICE2 MNA Half-Bridge Switching (`BSC040N10NS5` + `DRV8353S`)

Worst-leg extracted parasitics: `Lg_h = 29.3 nH`, `Lg_l = 35.2 nH`, `L_loop = 6.5 nH` (`9.6 nH` high corner):

| `DRV8353S` Drive / Operating Point | `t_r` (ns) | `dV/dt` (V/ns) | `Vds_pk` (V) | Miller Bump (V) | `E_sw` / leg (µJ) | Verdict |
|---|---:|---:|---:|---:|---:|---|
| `100/200 mA` @ `48 V, 40 A` | 98.5 | 0.49 | 57.2 | 0.62 | 174.2 | **PASS** |
| `100/200 mA` @ `60 V, 40 A` | 98.5 | 0.61 | 69.5 | 0.78 | 217.7 | **PASS** |
| `150/300 mA` @ `48 V, 40 A` | 66.5 | 0.72 | 57.2 | 0.62 | 117.8 | **PASS** |
| `150/300 mA` @ `60 V, 40 A` | 66.5 | 0.90 | 69.5 | 0.77 | 147.2 | **PASS** |
| `150/300 mA` @ `60 V, 60 A` | 66.5 | 0.90 | 73.6 | 0.77 | 219.7 | **PASS** |
| `300/600 mA` @ `48 V, 40 A` | 33.5 | 1.43 | 57.2 | 0.66 | 62.0 | **PASS** |
| `300/600 mA` @ `60 V, 60 A` | 33.5 | 1.79 | **96.8** | 0.82 | 115.0 | EXCEEDS 90 V LIMIT |
| `550/1100 mA` @ `60 V, 60 A` | 18.9 | 3.17 | **90.4** | 0.82 | 66.2 | EXCEEDS 90 V LIMIT |

- **Firmware requirement:** Program `DRV8353S` gate-drive registers to **`IDRIVEP ≤ 150 mA / IDRIVEN ≤ 300 mA`** (default **`100/200 mA`** for 14S / 60 V packs).

---

## Pass 4 — Power Tree, Divider Setpoints & SPICE2 Hot-Plug Inrush

- **5 V Buck (`U6` [LMR51606YDBVR](https://www.ti.com/lit/ds/symlink/lmr51606.pdf)):** `R23 = 118 kΩ`, `R24 = 22.1 kΩ`, `V_REF = 0.80 V` -> **`V_BUS5 = 5.071 V`** (`4.996–5.148 V`) -> **PASS**.
- **VBUS ADC divider (`R6+R7 = 240 kΩ`, `R8 = 10 kΩ`):** ratio `1/25` -> `48 V -> 1.92 V`, `60 V -> 2.40 V`, `3.3 V FS = 82.5 V` -> **PASS**.
- **`U7` [LM74502DDFR](https://www.ti.com/document-viewer/LM74502/datasheet) OVLO (`R28 = 100 kΩ`, `R29 = 1.96 kΩ 0.1%` [`ERA-3AEB1961V` / `RG1608P-1961-B-T5`](https://www.digikey.com/en/products/detail/susumu/RG1608P-1961-B-T5/1260442)):** Trips at **`65.03 V` typ** (`60.60 V` min, `69.34 V` max) -> cleanly passes 12S (`50.4 V`), 13S (`54.6 V`), and **14S Li-ion (`58.8 V` full charge)** with zero nuisance trips -> **PASS**.
- **Hot-Plug Inrush (`54 V`, `1.5 µH` harness):** With `C35 = 100 nF` `Cdvdt` + `60 µA` charge pump, `VM` ramps at **`0.60 V/ms`** (`90 ms` ramp, **`27 mA` inrush**, `< 0.1 V` overshoot); even an un-soft-started hard-plug peaks at `82.8 V` (`< 100 V` FET rating, clamped by `SMAJ58A`) -> **PASS**.

---

## Pass 5 — SPICE2 MNA Regen Brake Chopper (`3.25 V` GPIO -> `R31 10 Ω` -> `Q9` + `3× 220 Ω`)

Swapped LCSC `Q9` to logic-level **`FH1510GS`** ([LCSC `C5453924`](https://datasheet.lcsc.com/datasheet/pdf/c5dc313ab01d017b90f5fd276dd18372.pdf?productCode=C5453924), PDFN5x6-8L, 100 V, 50 A, `Vgs(th) = 1.5–2.5 V max`) for production and kept **`AONS66920`** ([AOS](https://www.aosmd.com/products/mosfets/medium-voltage-mosfets-40v-400v/aons66920), `Vgs(th) max = 2.5 V`) for US protos:

| Corner | `V_th` (V) | `Vds_on` (V) | `I_brk` (A) | `P_Q9` (W) | `P_bank` (W) | Verdict |
|---|---:|---:|---:|---:|---:|---|
| `AONS66920` typ (US proto) | 2.00 | 0.056 | 0.817 | 0.046 | 49.00 | **PASS (saturated)** |
| `AONS66920` max (US proto) | 2.50 | 0.097 | 0.817 | 0.080 | 48.93 | **PASS (saturated)** |
| `FH1510GS` typ (`C5453924`) | 1.80 | 0.058 | 0.817 | 0.047 | 49.00 | **PASS (saturated)** |
| `FH1510GS` max (`C5453924`) | 2.50 | 0.119 | 0.817 | 0.097 | 48.90 | **PASS (saturated)** |
| `FH1510GS` `-10°C` (`C5453924`) | 2.65 | 0.157 | 0.816 | 0.128 | 48.83 | **PASS (saturated)** |

- `3× 2512 220 Ω` bank (`73.3 Ω`, 3 W continuous): `49.0 W` @ `60 V` -> `6.1%` max continuous duty (`~150 ms` regen clamp pulses).

---

## Pass 6 — 3-Phase FOC Thermal Stackup (Self-Consistent `Rds(Tj)`, 24 kHz, 48 V, `M = 0.75`)

Thermal model: via `R_th = 264.6 °C/W` (`0.20 mm` drill, `1.6 mm` PCB), `120×` thermal vias || FR-4 + flat-back `1 mm` `3 W/mK` pad to `45°C` housing (`R_bd-case = 1.40 °C/W`); free-air `R_ba = 14.7 °C/W` (`25°C` ambient):

| Phase Current (RMS) | Copper | 6-FET Loss | `Q7+Q8` Loss | Shunts (3×) | Copper | Total Loss | `Tj` Free Air (25°C) | `Tj` Housing Pad (45°C) | Shunt / ea | Rating |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 10 A | 2 oz | 2.82 W | 0.41 W | 0.30 W | 0.29 W | 4.67 W | **100.0°C** | 52.1°C | 0.10 W / 3 W | FREE-AIR OK |
| 12 A | 2 oz | 3.68 W | 0.59 W | 0.43 W | 0.42 W | 5.98 W | **126.8°C** | 54.1°C | 0.14 W / 3 W | HOUSING CONT OK |
| 25 A | 2 oz | 12.43 W | 2.87 W | 1.88 W | 1.97 W | 20.00 W | — | **75.5°C** | 0.62 W / 3 W | HOUSING CONT OK |
| 35 A | 2 oz | 24.54 W | 6.49 W | 3.68 W | 4.25 W | 39.81 W | — | **105.6°C** | 1.23 W / 3 W | HOUSING CONT OK |
| 40 A | 2 oz | 33.50 W | 9.30 W | 4.80 W | 5.92 W | 54.37 W | — | **127.8°C** | 1.60 W / 3 W | HOUSING LIMIT |
| 40 A | 1 oz | 34.54 W | 9.66 W | 4.80 W | 11.30 W | 61.16 W | — | **137.5°C** | 1.60 W / 3 W | PEAK/BURST ONLY |
| 60 A | 2 oz | 121.96 W | 38.73 W | 10.80 W | 21.26 W | 193.60 W | — | — | 3.60 W / 3 W | PEAK/BURST ONLY |

- **Continuous rating (2 oz outer copper + flat-back pad on `45°C` housing):** **~38–40 A RMS continuous** (`Tj ≤ 125°C`), **60 A peak burst**, **~12 A RMS free air**. 2 oz outer copper is configured on CircuitHub Rev 2 (`84631`) and required for full 40 A continuous rating.

---

## DRC & Manufacturing Verification (`torc-a27b`)

- **KiCad 10.0.9 DRC (2026-12-22, `--refill-zones --severity-all --all-track-errors --schematic-parity`, scratch copy):** `0` errors, `0` unconnected, `0` parity, `1` `via_dangling` warning (VM). This is the result that counts.
- **`vcad` DRC (`hardware/A27/torc-a27.vcad`):** `0` errors, `0` split nets. Not DRC evidence: it skips several spacing checks, see `../README.md`.
- **KiCad 9.0.3 DRC (`hardware/A27/drc.json`, with filled `In1.Cu` `GND` and `In2.Cu` `VM` zones, `--severity-all --schematic-parity`):** **`0` violations of any severity, `0` unconnected items, `0` schematic-parity issues.** Was `170` warnings (57 `track_dangling`, 3 `via_dangling`, 6 `copper_sliver`, 1 `silk_over_copper`, 103 `lib_footprint_issues`); cleared by `hardware/source/torc_a27_clean.rs` (iterated against KiCad DRC until idempotent) plus a project-local `Muni.pretty` + `fp-lib-table`.
- **Gerbers & CPL (`hardware/A27/fab/`):** Regenerated from filled-zone `torc-a27.kicad_pcb` (`torc-a27-In1_Cu.g1` ~189 KB solid `GND` plane, `torc-a27-In2_Cu.g2` ~127 KB `VM` pours, Excellon PTH/NPTH drills, front-side `torc-a27-cpl.csv`).
- **CircuitHub Rev 2 (`372967`, rev `84631`, board `140129`, 2 oz/1 oz ENIG matte black):** **`orderable: true`, `0` blockers** at qty 10 (`$2,133.05` Flexible / `$2,245.32` Standard) and qty 25 (`$3,606.32` Flexible / `$3,796.13` Standard) — **quote-only, no order submitted**.
