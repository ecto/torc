# torc A2.5: replacing the bulk cans (C30, C31)

Desk estimate, nothing measured. Inputs from a24.md: motor 4.7 A rated, 15.5 A peak phase
current; switched bus 48 V nominal, 50.4 V full; today's bulk is C30 + C31 (22 µF 100 V
Rubycon 100YXM22MEFR8X11.5, 8 x 11.5 mm radial) plus C32 10 µF 1210 and C20-C22, C38, C4
on VM. PWM frequency is not set yet (firmware); 25 kHz is assumed below.

## Ripple current
Three-phase SVPWM bus-capacitor current peaks near 0.65 x phase rms (modulation about 0.6,
unity power factor). At 4.7 A rated that is about 3 A rms continuous; peak current bursts
give roughly 7 A rms. The YXM cans are rated for a few hundred mA, so the MLCCs already
carry the ripple today (a24.md says as much). A bank of 1210 100 V X7S parts shares it
easily: each takes amps at PWM frequency.

## Capacitance at 48 V
100 V X7S 1210 4.7 µF parts (TDK C3225X7S2A475, Murata GRM32 class) keep roughly 40-50 %
at 48 V. Read the exact curve for the chosen part before ordering. Eight of them give about
17 µF working; today's bus has about 50 µF working (44 µF of it the cans, which lose nothing
to bias).
Voltage ripple, conservative bound 0.25 x I_pk / (f x C), at 6.6 A peak (rated):
| Bank | Working C | Ripple at 25 kHz |
|---|---|---|
| Today (cans + MLCCs) | about 50 µF | about 1.3 V p-p |
| 8 x 4.7 µF MLCC only | about 17 µF | about 3.9 V p-p |
| 16 x 4.7 µF MLCC only | about 34 µF | about 1.9 V p-p |

## The real catch: damping
The cans' ESR is what damps the bus. An all-ceramic bus plus the supply cable (about 1 µH
for a metre of pair) is a high-Q LC: with 17 µF it rings near 39 kHz, in the PWM band, and
every load step excites it. 48 V boards that drop their electrolytics need a damper
(Middlebrook: a series R-C leg with Rd about sqrt(L/C), Cd at least 4 x the ceramic C).

## Proposal
1. Ripple: 8 x 4.7 µF 100 V 1210 X7S, in pairs at the three half-bridges and the bus entry,
   tight VM-GND loops on the rana side. About 2.5 mm tall, all SMD.
2. Damping and bulk: one SMD aluminium electrolytic, 100 V, about 47 µF, ESR in the
   0.3-1 ohm range, on the side where the XT30 plug bodies already set the height. Polymer
   and hybrid-polymer parts are too low in ESR to damp and Panasonic's hybrid lines top out
   below 100 V, so a plain wet electrolytic is the right part here.
3. Result: both 11.5 mm cans gone from the rana face, no through-hole step, ripple held
   near today's figure, bus resonance damped.

## Open before choosing parts
- Exact DC-bias curve of the chosen MLCC at 48 V.
- The SMD electrolytic: part number, height against the rear bay, ripple rating, ESR.
- PWM frequency (firmware). At 40 kHz the ripple figures above drop by 0.6.
- Inrush: the new total working C goes into the Cdvdt sum in a24.md.

## Board work
Remove C30, C31 and their THT lands; place eight 1210s and one SMD can; re-route the VM/GND
corner; re-pour; DRC with parity; refresh BOM. The routing runs on a remote build server.

## Status (2026-12-19)
Built in `bank/` (`bank-remote.sh` runs the route, pour and DRC): eight 1210 bulk caps, C44 moved to
(53.50, 29.25) on the back to clear U1. DRC: 0 errors, 0 unconnected, 67 silk_over_copper warnings
(ART1/ART2). `bank/vcad-patches/` holds the vcad example fixes this needed (pour rotation, via sites
near no-net pads).

## Update (2026-12-19, front-only bank + solid-state R-C damper)
- Moved C44 (38.50, 7.50 F), C45 (13.25, 22.00 F), and C46 (18.75, 8.50 F) to the front so all eight 1210 bulk caps sit on the rana side and the rear behind Q1-Q6 stays clear for thermal coupling.
- Added solid-state R-C damper R36 (1.0 ohm 0.5 W 0805 at 6.10, 41.00 F) in series with C30 on net `VM_DAMP` at the J4 XT30 entry.
- Regenerated front/rear silkscreen art (`torc_a25_art`, code `AA55B3B`) against the updated board.
- KiCad DRC: **0 violations, 0 unconnected pads, 0 footprint errors**.
- Path-traced matte-black + gold renders (`torc_render` with `TORC_SILK=gold`) saved in `bank/render/`.
