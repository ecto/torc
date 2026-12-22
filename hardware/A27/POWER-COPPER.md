# torc-a27 power-copper check: **DO NOT ORDER**

Board: committed `f46e6cc` layout (`torc-a27.kicad_pcb`), 2026-12-22. KiCad 10.0.9 DRC (`--refill-zones`) gives 0 errors, 0 unconnected and 1 `via_dangling` warning on this board; DRC does not check current.
Tool: `cargo run --release --manifest-path hardware/tools/Cargo.toml --bin power_a27 -- hardware/A27/torc-a27.kicad_pcb 0.1`

| Path | Net | mOhm (20 C, worst sink) | Continuous drop / loss (100 C) | Peak drop / loss (100 C) | Hottest via cont / peak | Signal-width check |
|---|---|---:|---|---|---:|---|
| Input J4 -> Q7 | VBUS48 | 18.807 | 34 A: 840.5 mV / 28.58 W | 51 A: 1260.7 mV / 64.30 W | 34.0 / 51.0 A | **BLOCKER: only signal-width tracks** |
| Input J5 -> Q7 | VBUS48 | 1.968 | 34 A: 87.9 mV / 2.99 W | 51 A: 131.9 mV / 6.73 W | 34.0 / 51.0 A | **BLOCKER: only signal-width tracks** |
| Q7 -> Q8 | PSRC | 0.136 | 34 A: 6.1 mV / 0.21 W | 51 A: 9.1 mV / 0.46 W | 0.0 / 0.0 A | no signal-width neck |
| VM Q8 -> Q1,Q3,Q5 | VM | 0.586 | 34 A: 26.2 mV / 0.54 W | 51 A: 39.3 mV / 1.22 W | 2.2 / 3.3 A | no signal-width neck |
| Phase U Q1 -> J1 | U | 0.828 | 40 A: 43.5 mV / 1.74 W | 60 A: 65.3 mV / 3.92 W | 9.2 / 13.9 A | no signal-width neck |
| Phase U Q2 -> J1 | U | 0.901 | 40 A: 47.4 mV / 1.90 W | 60 A: 71.1 mV / 4.26 W | 9.5 / 14.2 A | no signal-width neck |
| Phase V Q3 -> J1 | V | 0.700 | 40 A: 36.8 mV / 1.47 W | 60 A: 55.2 mV / 3.31 W | 10.7 / 16.1 A | no signal-width neck |
| Phase V Q4 -> J1 | V | 0.763 | 40 A: 40.1 mV / 1.60 W | 60 A: 60.2 mV / 3.61 W | 10.7 / 16.1 A | no signal-width neck |
| Phase W Q5 -> J1 | W | 0.877 | 40 A: 46.1 mV / 1.85 W | 60 A: 69.2 mV / 4.15 W | 10.7 / 16.1 A | no signal-width neck |
| Phase W Q6 -> J1 | W | 0.940 | 40 A: 49.4 mV / 1.98 W | 60 A: 74.2 mV / 4.45 W | 10.7 / 16.1 A | no signal-width neck |
| Shunt Q2 -> R20 | SA | 0.069 | 40 A: 3.6 mV / 0.15 W | 60 A: 5.5 mV / 0.33 W | 0.0 / 0.0 A | no signal-width neck |
| Shunt Q4 -> R21 | SB | 0.069 | 40 A: 3.6 mV / 0.15 W | 60 A: 5.5 mV / 0.33 W | 0.0 / 0.0 A | no signal-width neck |
| Shunt Q6 -> R22 | SC | 0.069 | 40 A: 3.6 mV / 0.15 W | 60 A: 5.5 mV / 0.33 W | 0.0 / 0.0 A | no signal-width neck |
| GND shunts -> J4 | GND | 0.793 | 34 A: 35.4 mV / 0.94 W | 51 A: 53.1 mV / 2.11 W | 4.7 / 7.1 A | no signal-width neck |
| GND shunts -> J5 | GND | 0.768 | 34 A: 34.3 mV / 1.08 W | 51 A: 51.5 mV / 2.43 W | 4.7 / 7.1 A | no signal-width neck |
| Brake VM Q8 -> R30A-C | VM | 47.684 | 0.82 A: 51.4 mV / 0.03 W | 0.82 A: 51.4 mV / 0.03 W | 0.5 / 0.5 A | **BLOCKER: only signal-width tracks** |
| Brake R30A-C -> Q9 | BRK_D | 28.108 | 0.82 A: 30.3 mV / 0.02 W | 0.82 A: 30.3 mV / 0.02 W | 0.3 / 0.3 A | **BLOCKER: only signal-width tracks** |
| Brake GND Q9 -> J4 | GND | 1.503 | 0.82 A: 1.6 mV / 0.00 W | 0.82 A: 1.6 mV / 0.00 W | 0.3 / 0.3 A | no signal-width neck |

## Blockers

1. **Battery input to Q7 (VBUS48).** The 2.4 mm trunks are on B.Cu and In2 only. Q7's drain pad joins them through one 0.15 mm F.Cu track (about 0.35 mm long outside the pad) and one 0.3 mm via, which carry the full input current. A26 has six 0.3 mm vias in that pad; A27 has none.
2. **J4 feed.** Even with the Q7 neck fixed, J4 reaches Q7 only through a long 2.2 mm track around the board on 1 oz In2. As drawn, this path dissipates **28.6 W at 34 A with the copper at 100 C** (21.7 W at 20 C). An independent audit of the same board got 18.1 mOhm, 27.4 W at 100 C, with a 0.05 mm grid.  A26 has a similar problem (8.9 mOhm, 13.5 W). In a robot, nerv limits each port to 10 A continuous and 20 A for 200 ms, and the XT30(2+2) itself is rated 15 A continuous, so 34 A through one connector is not a real case. At 10 A the path dissipates 2.5 W hot, still too much. Proposed target: both ports 5 mOhm or less, 10 A continuous / 20 A short (0.7 W at 10 A, hot).
3. **Brake path (VM to R30A-C, and R30A-C to Q9).** 0.15 mm tracks and single 0.2 mm vias throughout. Electrical loss is tiny at 0.82 A total, but they are the only link. A26 has the same fault.

4. **J4 and J5 are mirrored** and cannot be fitted on the top side (A26 too; A25's are wrong for its rear side). Correcting them moves both VBUS48 holes, so the input copper must be redone around the new positions. See `fab/jlc/README.md`.

## Assumptions and limits

- Fill polygons, tracks, vias and pads as shipped. 2 oz outer, 1 oz inner, 20 um via plating, unfilled vias. R at 20 C; drop and loss at 100 C.
- Phase 40 A RMS continuous / 60 A burst, applied to one FET at a time (worst case). DC input 34 / 51 A, inferred from the Q7+Q8 loss in `SIMULATION-REPORT.md` pass 6. Higher modulation draws more (about 49 A at 40 A phase at full modulation).
- DC only: no capacitor ripple current, connector resistance or temperature solve. "Hottest via" is current, not a pass/fail; phase vias near the FET pads carry up to about 11 A continuous and need a thermal check.
- The zones connect solid (no thermal spokes), so there are none to count.
- Self-test matches a strip, an annulus and a via barrel within 1.3 %. Thin diagonal tracks read high. Cross-checked with nerv's independent solver on nerv's VIN_F: 350 mOhm here at 0.025 mm vs 325 there at 0.0125 mm, converging from opposite sides.
