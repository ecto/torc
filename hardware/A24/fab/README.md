# torc A2.4 fab package: ENGINEERING HOLD

Not released. Do not order, fabricate, assemble or power. No bench data exists.

Files (all exported from `../torc-a24.kicad_pcb`, the exact file KiCad DRC judged with
0 findings; no zone refill on export, hash in `fab.sha256`):
- `gerbers/`: 4 copper, mask, paste, silk, edge, PTH/NPTH drill, job file.
- `torc-a24-cpl.csv`: placement, both sides (KiCad pos export).
- `torc-a24-bom.csv`: from `source/torc_bom.rs` + `bom-map.tsv`. Passives are generic specs.
  The tool exits 1 while any line has no part number; today none does.
- `torc-a24-bom-circuithub.csv`: the BOM as uploaded to CircuitHub for a quote on 2026-12-17
  (project `torc-a24`, quote only, nothing ordered). Same lines with CircuitHub's column
  names and a stocked part number for every generic passive. Two are not what the design
  asks for: C35 was 100 nF where the design wanted 120 nF (the design is now 100 nF), and C33 is
  X7S (the design now allows X7R or X7S). The divider R29 in that upload is 2k15; now 2k10. Test pads are left out, so they are not fitted.

Fab notes: 4 layers, 1.6 mm, black mask, orange legend (CircuitHub offers white only: ask or
accept white), ENIG. 98 vias sit in SMD pads: order vias filled and capped (VIPPO).
Connectors are Molex Micro-Fit 3.0 through-hole (J1 43045-0612, J4 and J5 43045-0600): 1.02 mm
drill, 1.5 mm pads, plus unplated peg holes (3.0 mm at each port, 2 x 1.02 mm at J1).
The fill carries vcad's sliver trim: never let the fab or anyone refill zones.

Blocking release:
1. C30, C31 bulk: now 22 uF 100 V (Rubycon 100YXM22MEFR8X11.5, 8x11.5). Half the planned
   capacitance; its 3.5 mm pitch is from the distributor listing, not a drawing.
2. SW1, SW2 removed: reset and boot use the NRST and BOOT0 pads, and firmware can jump to the
   USB bootloader. If buttons come back, C&K PTS810 land per its drawing (1.05x0.65 pads at
   +-2.075, +-1.075) and nets NRST-GND, BOOT0-3V3 need routing.
3. CSSK0612 shunt land checked: matches the Stackpole CSSK datasheet (rev 5/7/2021, p2: current
   pads 1.00x2.30, gap 0.70; sense pads 1.00x0.80, 0.40 from the current pads). Closed.
4. Micro-Fit lands. J4, J5 (43045-0600) checked against Molex SD-43045-001 rev H1: 3.00 pitch,
   1.02 +-0.05 drill, 3.00 +-0.05 peg 4.32 +-0.08 from the near row, centred on the 6-circuit
   row: the dimension values read from the PDF text agree with the footprint, but which feature
   each value dimensions was inferred, not seen. J1 (43045-0612) pins and pegs match the Molex
   STEP model (pegs ⌀0.86 at -3 and 9, 3.94 off the pin-1 row). Pin 1 row on both: confirm on a sample.
5. VM clamp: SMAJ58A is for spikes only; regen is handled in firmware (56 V fault, regen
   limit, flux braking, no charger on the bus while driving). See a24.md. Needs nerv and a bench.
6. OV trip moved to 60.8 V nominal, 56.6 to 64.8 V worst case (R29 2k10): the low corner now
   clears the 56 V firmware fault by 0.6 V and the 55.4 V brake peak by 1.2 V. Thin, not closed:
   nerv owns the thresholds and a bench run has to show the peak.
7. Bench: everything. Nothing here is measured.
