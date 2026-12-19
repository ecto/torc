# torc A2.5 concept: flipped board inside rana-60c

Concept note, not a design. Nothing is placed, routed or checked. All sizes are
estimates unless a source is named. A2.4 stays frozen; A2.5 starts as a copy.

## Decided

- **Bus port: XT30(2+2)** (Cam, 2026-12-17). Standard across torc and the
  robot-computer board. Board side XT30PW(2+2)-M; pins 1 VBUS48, 2 GND, 3 CAN_H,
  4 CAN_L; IN and OUT wired in parallel. Sourcing: LCSC C19268030; CircuitHub lists
  LCSC as "not preferred but potential", so ask first, or consign.
- **CAN: 1 Mbit/s classic.** 120 Ω on each torc, switchable, on only at the bus ends.
  hart runs a separate 250 kbit/s bus.
- **Regen brake lives in torc**, not on the robot-computer board (agreed with the nerv session).

## Direction (being iterated, not signed off)

1. **Flip the board.** Parts face into rana. FETs, 1210 ceramics, MA730 and the brake
   sit in pockets in rana's 2.5 mm printed floor. The bare back of the board gets an aluminium skin,
   which is both heatsink (through thermal vias) and the back face. No bay, no lid.
   Length is about 33 mm (can 30.4 + board 1.6 + skin ~1), against about 51 for the RobStride 00.
2. **Blind-mate phases.** J1 is replaced by 3 Mill-Max #36 high-current receptacles
   (0639-type press-fit, about 16 A at 30 °C rise per listings; datasheet not read).
   The stator leads end in pins that drop through the floor's lead port. Seating the board makes the motor connection.
3. **Bus ports out the back** (Cam, 2026-12-17; replaces the ears). No 48 V header fits inside
   (≤ 1.7 mm outboard of the rotor, ≈ 1 mm under the spider; JST LBT 3.0 mm is 50 V, Hirose DF57 is
   2.5 A). So two vertical XT30(2+2)PB-M (LCSC C19268029, 18,545 stock. Amass sheet: 11.3 mm above board, 15.5 x 5.2 body, power 2 x ⌀1.6 pins at 5.0 pitch in ⌀1.8 holes, signal 0.6 sq, 2.5 mm tails, 15 A, 30 A 1 min, 500 V DC withstand. So it stands ≈ 8.7 mm proud of the skin, plus the mated plug) sit on the
   outward face and poke through cutouts in the aluminium skin; plugs enter axially from behind.
   The can stays round; the back face is no longer a flat mount face. Stator leads stay on the
   outer route (45° port, r ≈ 28, outboard of the rotor): a hollow sun cannot carry them, since
   every path to the centre crosses the spinning spider, planets or rotor.
4. **C30/C31 to a 100 V 1210 MLCC bank** (see a24.md "Bus overvoltage").

## Regen brake (new)

Firmware handles controlled deceleration. Hardware handles forced back-driving: falls and
shoves with the drive off or faulted, when the FET body diodes rectify back-EMF onto the bus.

- **Firmware** (already planned in a24.md; nerv work):
  - fault at 56 V;
  - regen current ramps from 52 V down to 0 at 55 V;
  - flux braking (winding dissipation) whenever the pack can't take charge.
- **Hardware chopper:**
  - a comparator independent of the MCU (reference and divider on the switched bus) drives a 100 V N-FET
    (SOT-23 / 3x3 class) and a resistor across the bulk caps;
  - **on at about 53.5 V, off at about 52.5 V**;
  - the MCU reads BRAKE_ACTIVE and can force the brake on.
- **Why 53.5 V and not 55 V:** the LM74502 input cutoff's low corner is 55.1 V. The brake must
  act before the cutoff isolates the switched bus. Full charge is 50.4 V, so normal use never trips it.
- **Resistor:**
  - about 10 Ω (5.5 A at 55 V, above the 4.7 A rated current), 300 W peak, pulse duty only;
  - a 20–35 W-class thick-film power resistor in TO-252 or TO-263 (Bourns PWR163/PWR263 type; not datasheet-checked);
  - sized for pulse energy; about 2–3 W average into the skin.
- **Area:** about 100 mm². In the flipped layout it fits a floor pocket (TO-252 is about 2.3 mm tall), with heat
  through vias to the aluminium skin.
- **Brake firmware:** a brake-temperature estimate, with derating. On 2-bay robots (LM5050 front end, never
  accepts regen) every decel lands on torc, so normal decel must stay in the windings.
- **Multiple torcs on one bus:** the lowest threshold brakes first. That's acceptable with temperature derating.
- **Bus backstop:** the robot-computer board keeps only a TVS and bulk caps as a ms-scale backstop. Check that
  its TVS doesn't conduct inside the 52.5–53.5 V band.

## Open

- **Floor:** pocket depths against part heights; floor strength around the journal boss.
- **MA730:** field strength through the floor (or move the sensor into a pocket).
- **Heat:** FETs and brake through vias into the skin; ceramic count at 48 V DC bias, and ripple.
- **XT30PW:** real height (not printed on the Amass drawing); which small pin is CAN_H vs CAN_L.
- **Brake parts:** resistor pulse-energy rating from its datasheet; comparator and reference choice.
- **Fusing/inrush:** owner per port (proposed: robot-computer board).
- **Mill-Max:** receptacle pin range; press-fit vs solder-tail at CircuitHub.

Renders, in /private/tmp/claude-501/s/045372448964/scratchpad/floor/:
flip.png, ports.png, bm.png, gan.png.

## Update 2026-12-17: flat ports, round board, aluminium body

Supersedes items 2 and 3 above where they differ.

- **Ports flat on the outward face.** Right-angle XT30PW(2+2)-M (LCSC C19268030), the same
  part the robot-computer board uses, with its mating face at the rim; plugs enter sideways.
  Height about 5.2 mm. That figure is inferred: the PW sheet doesn't print it, so it's taken from
  the PB sheet's 15.5 x 5.2 housing. The back becomes a shallow aluminium cap about 6 mm deep,
  with a slot in its edge for each plug. Length about 38 mm with nothing protruding but cables.
  The cap's 5 mm cavity also houses the former rear-face parts (CAN termination, LM74502 parts).
- **Round ⌀57 board, option B.** The board is clocked 45° in rana so that the lead port lines
  up with the board's top edge. The stator leads drop through the port outboard of the rotor
  (r ≈ 28.2), then run inward about 4 mm in grooves on the floor's underside to sockets at
  J1's old pin positions (x 27/30/33, y ≈ 6; r ≈ 24). A2.4's phase strips already end there.
  Option A, a ⌀60 board with sockets at r 28.2, is the fallback.
- **Final body is aluminium, not printed** (Cam). Consequences:
  - Floor pockets become the heat path. Put a thermal pad between the FETs and brake resistor
    and the aluminium floor. The cap pedestal may be unnecessary, so the cap could go thin.
  - Insulation rule: phase leads (up to ≈ 55 V, 15.5 A peak) need sleeving or a groove liner and
    a lined lead port. Every pocket needs clearance or an insulating film over pads and exposed copper.
    Check creepage against the aluminium.
  - MA730 reads the magnet through aluminium, which is non-magnetic. Eddy currents are expected
    to be minor at actuator speed. Not checked.
  - New loss: rear-rotor stray field over an aluminium floor causes eddy drag. Probably small.
    Not checked.
- **Encoder must move** to the floor-facing side. With the flip it currently faces the cap.

Still open: XT30PW real height, port and pedestal positions, the mated plug's length, the groove
liner part, and floor thickness and strength in aluminium.

## Update 2026-12-17: A2.5 placement and brake (source/torc_a25_place.rs, A25/)

Placement and nets only, no copper. Fit check: 98 parts, 0 failures.

- J1: three phase sockets on the rana side at A2.4's J1 pins (W, V, U = 1, 2, 3). Land is a placeholder.
- J4, J5: XT30PW(2+2) on the cap side at 3 and 9 o'clock (1 VBUS48, 2 GND, 3 CAN_H, 4 CAN_L).
  Power holes are from the Amass sheet; the signal-pin offsets are guesses.
- U3 MA730 and C1 moved to the rana side. C3 moved; C33 and D8 moved off a screw head.
- Brake, independent of the MCU: TLV3012 (U9), VM over 422k/10k against its 1.242 V reference,
  with 2.49M from OUT to IN+. On at 53.9 V, off at 53.0 V nominal, below the LM74502's 55.1 V.
  U9 drives Q9 (BSC035N10NS5) through 10R, with a 100k pull-down; Q9 dumps VM into R30.
  R30, a 10 R power resistor of 20 to 35 W, sits by the floor pad at 9 o'clock.
- Brake checks, resolved 2026-12-17:
  - TLV3012 DBV pins confirmed against TI SBOS300: 1 OUT, 2 V-, 3 IN+, 4 IN-, 5 REF, 6 V+.
  - Q9: BSC035N10NS5 is rated for 6 V drive (VGS(th) 2.2 to 3.8 V). At 5 V its RDS(on) is not
    specified; with about 5 A of brake current the loss stays under a watt. Accepted for the study.
  - R30: Bourns PWR163S-25-10R0F (10 R, 1%, 25 W, DPAK). BRK_D is closed. Its land is generic DPAK,
    not read from the Bourns drawing.
  - Still open before a build: about 290 W flows while Q9 is on, so check the hysteresis duty
    against the PWR163 pulse curve; check the land against the Bourns drawing; tolerance puts
    turn-on at about 53.2 to 54.5 V.
- Lands, updated 2026-12-17:
  - J4, J5 XT30PW from the Amass drawing: power holes 2x 1.90 at 5.00, signal pins 3.85 past
    them and set back 1.23 and 3.23, 11.73 to the mating face, 5.20 tall (the height is now
    confirmed). The ports sit at (13.23, 28.5) and (46.77, 31.5); J5 is J4 turned 180 degrees.
  - J1 is three Mill-Max 0301-1-15-01-47-14-10-0 receptacles (15 A, 1.676 mm hole) at 3.5 pitch,
    x 26.5/30/33.5. Their pin diameter range is not yet checked against the stator-lead pin.
  - R30 is Bourns PWR163S-25-75R0F, on the Bourns pad layout, on the cap side at (30, 35.5) with
    the backplate pad toward the aluminium cap. 10 R was rejected: the sheet caps operating
    voltage at sqrt(P R), 16 V for 10 R, and overload at 1.5x that. 75 R takes 39 W at 54 V,
    within the 1.6x short-term overload. The hardware brake is a 0.7 A backstop; the bulk of
    regen must be handled by firmware (flux braking, current limit), so check that against the
    worst-case regen energy.
- Headless KiCad check, 2026-12-17: A25/place.loon converted with loon2vcad (vcad a5205cb),
  exported with source/torc_kicad.rs, then `kicad-cli pcb drc --severity-all` (A25/drc-place.rpt).
  Results: 0 errors except 266 unconnected items (expected, nothing is routed) and 13 silk warnings
  (reference labels over pads; the silkscreen art pass will replace them). The first run found J5's
  signal pins shorting the brake divider: vcad mirrors rear footprints in Y, and the fit check had
  assumed otherwise. Rear footprints are now written pre-mirrored (footprint_rear).
  - Two local workarounds on that vcad checkout, not committed to vcad:
    - torc_kicad skips pads with no schematic pin; place.loon lists only connected pins.
    - The board is wrapped as nodes."1".op.board, which torc_kicad expects.
- Next is routing A2.5. The A2.4 router run plus hand edits is not reproducible (see a24.md).

## 2026-12-18 decisions and checks

- R30 moved to the SE rim on the cap side, turned 90 deg, leads west (Cam). CAN termination cluster (U8, R12, R19, R26) moved west of it.
- XT30PW pin 3 (signal pin nearer the power pins) is CAN_H, pin 4 CAN_L (Cam).
- Q9 changed to a logic-level FET (Cam): BSC082N10LS G, 100 V, PG-TDSON-8. Distributor copies of the datasheet give RDS(on) 11 mOhm max at VGS 4.5 V, 8.2 mOhm max at 10 V (to confirm against the Infineon PDF). One distributor marks it Not For New Designs: pick a current OptiMOS logic-level part with the same land before any release.
- Still open: stator-lead pin diameter vs the Mill-Max 0301 socket range; A2.5 routing (22 unconnected pads in the centre at feafdec, KiCad --severity-all).
