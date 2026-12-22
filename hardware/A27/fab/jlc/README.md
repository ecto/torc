# torc-a27 — JLCPCB package and quote (2026-12-22)

Files (all from the `f46e6cc` fab package, 0-violation DRC):

- `torc-a27-gerbers.zip` — 11 layers + PTH/NPTH drills + job file (sha256 `070b7ee1…72c37e67`)
- `torc-a27-jlc-bom.csv` — `Comment,Designator,Footprint,LCSC Part #` (46 lines, 93 placements; JP1 DNP dropped, R29 has no LCSC part)
- `torc-a27-jlc-cpl.csv` — `Designator,Mid X,Mid Y,Layer,Rotation` (93 rows, top side; J1 and TP1–6 are copper only)

Regenerate: `cargo run --release --manifest-path hardware/tools/Cargo.toml --bin jlc_a27 -- hardware/A27`

## Quote status: PCB only. Assembly is blocked by the BOM.

Quote only. No order, no cart item, no payment. JLC auto-saved the SMT draft as "torc-a27-gerbers".

### Bare PCB (JLC Standard PCB, 4L 57×57 mm, 1.6 mm, FR4 TG155, black, ENIG 1u", 2 oz outer / 1 oz inner, plugged vias, 0.2/0.35 mm min via)

| Qty | PCB price | Standard build time | Notes |
|---|---|---|---|
| 10 | $129.20 ($131.82 with PCBA edge rails, 71×71 mm) | 3–4 days | 2–3 days +$66.20 |
| 50 | $178.66 | 3–4 days | incl. $25 engineering fee |
| 100 | $259.49 | 7–8 days | 4–5 days +$39.90, 3–4 days +$44.80, 2–3 days +$79.70 |

Qty-10 adders: ENIG $17.30, TG155 $3.47, black $8.00, 2 oz outer $35.30, 1 oz inner $16.81, 0.2 mm via $17.35, 4-wire Kelvin test $16.97 (added automatically with the 0.2 mm via option).

### Assembly: not quoted

JLC matched the BOM's `LCSC_Part` numbers (copied from `torc-a27-bom-lcsc.csv`) to these parts:

| Ref | BOM intent | LCSC # | JLC resolves to |
|---|---|---|---|
| C1,C7–C10,C13,C24,C35,C37,C39,C40 | 100n 100V X7R 0603 | C14858 | 100 pF 50 V C0G |
| C4,C20–C22 | 100n 100V X7R 0805 | C377773 | 2.2 µF 50 V X5R |
| D2,D3,D7 | MBR0540 Schottky SOD-123 | C85097 | DMP2305U P-MOSFET SOT-23 |
| D4 | SMAJ58A TVS | C78388 | P6KE22CA, DO-15 **THT**, 22 V bidirectional |
| D6 | IN-PI15 RGB 1515 | C5349953 | XL-1010RGBC 1×1 mm (wrong footprint) |
| D8 | MMSZ5264B 60V Zener | C176097 | 2512 0.82 Ω resistor |
| L1 | 10 µH 3015 | C169386 | 33 µH 12.5 mm SWRB1205S |
| R23 | 118k 0603 | C124383 | 2×20 pin header |
| R28 | 100k 0.1% 0603 | C146350 | TC7MBL3253 mux |
| R30A–C | 220R 1W 2512 | C294466 | SLD-12-501 slide switch |
| C38 | 2u2 100V 1210 | C133391 | HY4306B6 TO-263 MOSFET |
| U3 | MA730GQ-Z | C1966081 | T95C 10 µF tantalum |
| U5 | TLV75733P LDO | C2054565 | XMC1403 MCU |
| U6 | LMR51606 buck | C5155551 | SS-12D10 slide switch |

No part matched for C2, C33, R24, R29 or R36. Dielectric drift (not wrong parts): C5/C6/C11 and C12/C25/C26 are X5R instead of X7R; C14 is X7R instead of C0G.

The BOM is unusable for JLC assembly until these lines are corrected. The `torc-a27-bom-lcsc.csv` per-board BOM costs (and the COST-DOWN-SPEC JLC COGS rows built on them) use the same numbers.

### Stock problems with correctly matched parts (qty 10)

- U1 STM32G431CBU6 (C529356): 10 short at JLC
- J6 USB4110-GF-A (C5143397): 0 in JLC stock
- C30–C32, C41–C46 10 µF 100 V 1210 (C3891756): 3 in stock, need 90
- D6 (whichever part ends up chosen): the current match shows 0 stock

### Process flags

- **THT / hand-solder:** J4, J5 XT30PW(2+2) right-angle THT, hand-soldering fee. D4 is THT only because of the wrong LCSC number.
- **Extended parts:** everything except the plain 0603/0805 resistors and caps is Extended, so each unique extended part carries JLC's loading fee.
- **PCBA type:** Economic is disabled for this spec, so the quote is Standard, which adds edge rails (71×71 mm). Depanel service is optional and extra.
- **Stackup / finish vs spec:** material switched to FR4 TG155 automatically. JLC defaults to the 7628 prepreg stackup, and no impedance stackup was specified. Vias are plugged, not tented (tented isn't offered at 4 layers). JLC only offers "Black" (no matte option; spec says matte black), and it flags the black + 2 oz + ENIG combination as rare, with an extra charge.
