# What each protection does when it trips (2026-12-22)

Gone through part by part from the drawn circuit and the data sheets. **Nothing is measured or simulated here** unless marked S. Marks as in `../DESIGN-BASIS.md`. "Latch" is ULAT.

| # | Protection | Sees | When it trips | How it gets released |
|---|---|---|---|---|
| 1 | Phase trip: RPA-C, UPA-C, UC1, UC2 | more than 34.5-36.6 A in a motor wire, both directions | TRIPn low, latch sets, UG1/UG2 pull all six gate inputs low, U2 turns all FETs off, QNF pulls nFAULT low, U1's timer stops too. Motor current runs back into the bus through the body diodes | latch reset, see below |
| 2 | Sum trip: RS2-4, UC2 | the three phases do not add up to zero, about 8 A | as 1 | as 1 |
| 3 | Freeze detector: RTx, CTx, UC3 | a high-side input that stays high for 45-71 us | as 1. Stays tripped while U1 still holds the input high | as 1, once the input is low |
| 4 | Low-side trip: R20-22, U2's amplifiers, UC4 | 45-55 A from the bridge to ground: short through a half bridge, or phase to bus | as 1. Also trips if U2 sleeps, loses its supply, or an amplifier wire is open | as 1, once U2 is awake |
| 5 | U2's FET and shunt monitors | FET drop above 0.3 V for 2 us; the shunt monitor only from about 250 A | U2 turns all FETs off by itself and pulls nFAULT low, U1's timer stops. **The latch does not set** | firmware over SPI, or an ENABLE pulse. **Without firmware's settings (after a U2 reset) it retries by itself** |
| 6 | U7 short-circuit: RS1, RISCP | 35-45 A from the supply | PD pulls the gates of Q7 and Q8 to their source: input open, both directions. The bridge is not told | see the finding below |
| 7 | U7 overcurrent: RIWRN, CTMR, RTMR | about 22 A for about 5 ms | as 6 | see the finding below |
| 8 | U7 temperature: QT | 150 C at QT | as 6 | EN low or supply off. INP does not release it |
| 9 | Overvoltage: UOV, REN1-3, DZE | VBUS48 above 60.1-63.3 V | EN/UVLO drops to about 0.63 V, input opens. RBY still charges VM slowly, DVM and the follower hold | **by itself, at once, because it has no hysteresis (open).** It may also release number 8: 0.63 V lies inside the 0.3-0.9 V band where U7 shuts down |
| 10 | Plug-in: RBY, DZI, RI1, RI2, DCI | VM below 17-23 V | Q7 and Q8 stay off, or go off. RBY alone feeds VM, at most 1.7 W into a short. U6 stays off, so no logic runs | by itself when VM passes 18-24 V |
| 11 | Bus clamps DVM, DBUS | above about 60 V | conduct. Nothing is switched | by itself. A clamp that fails shorted is caught by 6, 7 and 10 |
| 12 | Follower QF, DZF, DZFG | VM above about 60 V | VF stays below 60 V, the rest drops across QF | by itself |
| 13 | 3.3 V missing | U5, U6 or VF gone | U1 stops, ENABLE falls through R3, U2 sleeps, FETs off through U2's internal resistors | back into the tripped state, see below |
| 14 | Motor sensor wires: RW1-5, DW1, DW2 | winding touches a sensor wire | current limited to about 5 mA on the signal wire (10k) and 30 mA on the ground wire (2.0k) | by itself; the bridge does not trip |

## Latch reset: the motor stays off unless firmware acts

- **Every power-up and every wake-up of U2 ends tripped.** RSLA-C pull the three inputs to 0 V while U2 sleeps. The data sheet does not say what a sleeping amplifier output does, so the resistors are needed.
- **Release takes two pins:** TRIP_ARM (PB5) high, then a rising edge on TRIP_CLK (PB6). Both rest low through 10k. **If firmware never does this, the gates stay off and nFAULT stays low.**
- **It cannot release a fault that is still there:** TRIPn acts on the latch's clear input, which wins.
- **It cannot happen by accident:** a restart of U1, an ENABLE pulse or one stray pin does nothing. What is left is firmware running the full sequence on purpose. Firmware must allow it only with the bridge off, and after a real trip only on a command from outside.
- **Changed from the first version of this schematic.** There, ENABLE low released the latch. A pulse on it after a real trip would have released the trip, and while ENABLE was low the gates were not blocked by the latch at all.

## Finding: the input switch does not stay off (C)

- U7's cut-offs 6 and 7 are called "latches off" in `../DESIGN-BASIS.md`. **That is only true while VM stays up.** Toggling INP releases U7's latch, and INP comes from VM. After a cut-off VM collapses, INP goes low, RBY charges VM again, INP goes high, and Q7 closes again, after roughly half a second (E).
- **A fault that is there all the time stays off:** anything below about 1.15k from VM to ground keeps INP low.
- **A fault that needs voltage or running logic comes back** and is tried again each time. U1 restarts each time too, so the bridge stays off until the drive is armed again.
- **Decided 2026-12-22: it must stay off.** It is drawn after the simulation of the present circuit. Requirements:
  1. After cut-off 6, 7 or 8 the input stays open until the 48 V has been gone, or until the robot's power board sends a clear, separate command. Never by itself, and not through a restart of U1.
  2. It must not trip or lock at a normal plug-in, nor in bus dips when a neighbour starts or brakes. Those get simulated.
  3. The cause is stored where the power board can read it, as long as the board still has 3.3 V.
- **Catch with 1 and 3:** with the input open, 3.3 V lasts only as long as the bus capacitors do. After a short on VM it is gone at once, and RBY alone cannot run U6. So a command over CAN reaches the board only if the logic is still alive. Otherwise only switching the 48 V off helps, and the power board sees a silent drive. U7 has two fault outputs (FLT_I, FLT_T), open today, that can tell overcurrent from temperature.
- **Three ways to release and read it, decision open** (firmware pointed out that U1 is dead in that state):

  | | Release | Cause readable | Price |
  |---|---|---|---|
  | Only by switching the 48 V off | works always | only if U1 managed to write it to flash first (about 0.13 ms, E). Doubtful after a hard short | simplest |
  | Own wire from the power board | works always | over that wire | one more wire and contact per drive |
  | **Logic supply from before Q7 (proposed)** | over CAN, and by switching the 48 V off | at leisure: the U7 latch keeps the cause, U1 reads it | QF, U6 and U2's supply pin are then no longer behind U7. That branch needs its own current limit and protection against a reversed supply |

  With the third way RBY no longer has to carry U6 at plug-in either. Pins for it, from firmware: PC14 and PC15 for the cause, PB10 with a pull-down for the release. Not PB3 or PB4.
- **"48 V has been gone" needs a level and a time,** longer than any dip on the bus. Comes from the simulation.

## Footprints of U1, U3, Y1 and L1

Drawn from the makers' drawings by `footprints.ts` into `Muni.pretty`, all with names starting `A30_`. Not checked by anyone else yet.

| Part | Drawing | Land, mm |
|---|---|---|
| U1 | ST DS12589 Rev 6, figure 50 | 1.20 x 0.30, pitch 0.50, 7.30 between rows. The old board used KiCad's generic land, 1.475 long |
| U3 | MagnTek MT6826S section 14, MT6835 section 13, same dimensions | **no land given by the maker.** 1.45 x 0.40, 4.25 between rows, 0.30 beyond the lead at both ends. Sensor in the package centre, +/-0.05 |
| Y1 | SCTF 3C series, "Solder pad layout" | 1.2 x 0.95, centres 2.2 x 1.75, pin 1 bottom left |
| L1 | cjiang FNR series, recommended land | 1.1 x 3.7, 1.9 between |

The lands for U1 and U3 in the old source are turned by 180 and 90 degrees. The new ones are not.

## Not covered, as before

Hard shorts at the bridge, resistive faults below about 20 A, phase to ground before the phase sensor (only U2's high-side FET monitor), a failed Q7 or Q8. See `../PHASE-SENSING.md` section 1 and the open items in `../DESIGN-BASIS.md`.

## KiCad's electrical check (10.0.9, all severities)

328 messages, every one looked at. KiCad's own netlist has the same 775 connections as `netlist.csv`.

| Count | Message | Verdict |
|---|---|---|
| 284 | symbol library `vcad` not configured | one per part. The symbols are inside the schematic file |
| 36 | footprint not found | 18 `OPEN:` on purpose; 18 are KiCad standard footprints my scratch setup did not list, checked separately. Four more were missing for real at first (U1, U3, Y1, L1) and are drawn now, see below |
| 7 | power input not driven: U2.3, U2.4, U4.3, U5.1, U7.20, D6.2, D6.4 | no fault. These rails arrive through a FET, a diode, a coil or a pad, which KiCad does not count as a source. Traced by hand |
| 1 | tri-state and open-collector joined: MISO | intended: U2 and U3 share MISO, each has its own chip select, R2 pulls up |

KiCad also warns that names such as `IN+` have no number. Harmless for the check; it matters only if someone renumbers in KiCad.

**Second source for pin tables:** U1, U4, U5, UPA-C, ULAT, D5, QT and QNF match KiCad's own symbols pin for pin. No KiCad symbol was found for U2, U6, U7, UC1-4, UOV, UG1-2, QF, U3. Those rest on my reading of the data sheets.
