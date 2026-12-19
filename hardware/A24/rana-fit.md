# torc A2.4 in rana-60c: first fit (paper study, no model yet)

Target: rana-60c v9 (`~/Developer/rana` c037661, DESIGN-60c.md), read only. torc as a rear
cap behind the cup floor (the RS00-style bay in a24.md). Labels: **measured** = read from the
torc layout or rana's design text; **estimated** = arithmetic on those; **untested** = needs a
model, a part or a bench.

## a. Encoder axis

- rana: the cup floor is flat underneath, z0..2.5. A fixed journal boss ⌀8.6 sits on the axis
  up to z9.3. The first rotor-fixed part is the sun-spider plate at z3.5..5.1 (⌀8.9 bore). The
  60c has no encoder recess and no magnet. (measured)
- So an on-axis magnet is impossible. A diametric ring magnet (ID ≥ 9) under the spider at
  z3.5 is the only rotor-fixed spot facing torc's central MA732. That is a rana change. (estimated)
- MA730 (the stocked part): 40 to 60 mT applied field, 45 to 100 mT for the full spec. (measured, datasheet)
- With the board's rear face g mm under the floor and a 0.9 mm package, the sensor-to-magnet
  gap is about 2.6 + g. At g = 0.5 that is about 3.1 mm. Whether a ring that fits gives 40 mT
  there is untested; it needs a field solve or a gaussmeter. (estimated)

## b. Rear face: J1 blocks the fit as laid out

- J1 (43045-0612, vertical) is on the rear face at r ≈ 22.5. Its body stands about 10.9 mm
  (Molex STEP), and the mating plug enters from the top, adding more. (measured)
- Behind the floor at that radius there is 2.5 mm of floor, then 2.6 mm to the rotor disc
  (r15.8..27.3 from z5.1). The lead port is 8 wide at 45°; J1 with pegs is 12 wide. (measured)
- A rear-facing vertical J1 forces g above about 11 mm, leaving the MA732 roughly 14 mm from any
  magnet: far under 40 mT. **The encoder and J1 cannot share the rear face in this cap.** (estimated)
- Ways out, each a re-layout (routing is not reproducible, so this needs a decision):
  1. J1 to the front face (vertical, leads come round the board edge through a cap wall slot).
  2. J1 as a right-angle 43045-0600 at the rim on the rear face, so it stands ~3 mm, not 11.
  3. Drop J1: solder the stator leads into pads (as rana-drv planned), no connector.

## c. Mounting

- torc: four ⌀2.8 holes at r ≈ 24.0, ±28° and ±152° from the board x axis. rana: M4 dyno holes
  at r21.6, rim notch at 30°, lead port at 45°. They do not line up. (measured)
- New holes in the cup floor at r24 are possible; a screw past the 2.5 mm floor meets the rotor
  2.6 mm above it, so use inserts or blind holes in the cap instead. (estimated)

## d. Radial

- J4, J5 pin rows sit 9.8 mm from the board edge: inside Molex's 10.16 limit (note 7). (measured)
- The cap wall needs three openings: two Micro-Fit plugs and USB-C at the rim. (measured)
- ⌀57 board inside a cap matching the ⌀62.8 cup leaves 2.9 mm radial for the wall. (estimated)

## e. Front depth

- Tallest front parts: C30/C31 at 11.5 mm; the right-angle Micro-Fit is lower. (measured)
- Cap stack: 0.5 gap + 1.6 board + 11.5 + 1.0 clearance + 2.0 lid, about 16.6 mm.
  rana-60c grows from 30.4 to about 47 mm end to end. (estimated)
- MLCC bulk in place of the cans (a24.md) would take about 9 mm off that. (estimated)

Untested: everything above as geometry. Next step is a Loon model of the cap once J1 is decided.
