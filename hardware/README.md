# muni / torc Si · A2 bridge study

**HOLD · Do not fabricate, populate or power.** Start with the [A2.0 bridge change and placement comparison](A2/bridge.md), then the [A1 electrical audit and release blockers](A2/review.md). The 60 mm Si controller explores a nominal 48 V bus, two 2+2 power/CAN connectors, direct USB and a centered rear encoder. It is not the Ethernet firmware target.

**A2.7: don't plug in USB while the 48 V bus is live.** If the upper transistor in the 5 V converter `U6` shorts, the full bus voltage lands on the 5 V line, and only the 40 V diode `D2` stands between that and the computer. Program and debug with the bus disconnected.

**A2.7, open, blocks the next order:** the 5 V line has no protection against that fault. There's no clamp, no fuse and no cut-off behind `U6` (LMR51606). The voltage reaches the CAN transceiver `U4` and the 3.3 V regulator `U5` (6 V at most), and the processor behind it. Read from the schematic on 2026-12-22, not measured. Either add the protection or write down why it isn't needed.

[A2.2 pour study](A22/a22.md) adds ground and bus pours over A2.1's copper and measures the result; `rebuild-a22.sh`.

[A2.3 connector study](A23/a23.md) replaces the bus, USB and debug solder pads with plugs and adds a generated legend; `rebuild-a23.sh`. Unbuilt, on hold.

[A2.4 routed study](A24/a24.md) is a 57 mm RS00-class candidate with bus protection, a 5 V buck and one phase connector; `rebuild-a24.sh`. Unbuilt, on hold.

A separate routed candidate, [A2.1 driver and sense study](A21/a21.md), moves the gate driver and splits the shunt lands. It has its own source, finish pass, hashes and `rebuild-a21.sh`; nothing below changed for it.

A2.0 changes only the bypass return copper relative to A1. KiCad CLI 9.0.8 reports [zero board violations, opens or parity errors](A2/drc.rpt) and [one unresolved SPI warning](A2/erc.rpt). The board has 690 segments and 150 through vias. All three local capacitors now retain both connections in the 0.70 mm width screen. The inherited silk still identifies the A1 base. **The driver move and Kelvin redesign are proposals, not routed changes.**

## DRC evidence

Only KiCad 10.0.9 `pcb drc --refill-zones --severity-all --all-track-errors`, read by type, counts. **vcad DRC, the vcad pour gate and the vcad fab screen are not DRC evidence:** vcad does not check via-to-via or via-to-pad spacing or copper-to-hole, skips pads with no net, and ignores the larger class clearance between two nets. Any "vcad DRC", "Native DRC", `finish.txt` or `pour.txt` zero in these notes means only what that tool checks.

Run 2026-12-22 on scratch copies of the boards committed at `0ad8982`:

| Board | Errors | Unconnected | Parity | Warnings |
|---|---:|---:|---:|---|
| A22 | 0 | 0 | not run | 64 `lib_footprint_issues` (library not committed) |
| A23 | 0 | 0 | not run | 0 |
| A24 | 0 | 0 | 0 | 0 |
| A25 | 0 | 0 | 0 | 2 `lib_footprint_mismatch` (silkscreen art) |
| A25/bank | 0 | 0 | 1 warning (J1 value text) | 104 `lib_footprint_issues` |
| A26 | 0 | 0 | 0 | 1 `via_dangling`, 1 `copper_sliver` |
| A27 (`f46e6cc` layout) | 0 | 0 | 0 | 1 `via_dangling` |

A22 and A23 have no committed KiCad project or schematic, so they were checked with A24's project rules and without parity; under KiCad's default limits they report track-width, drill-size and hole-clearance errors. A0.2, A1, A2.0 and A2.1 have no committed KiCad board and have not been checked with 10.0.9.

DRC does not check current capacity or overlapping pours of equal priority. A27 fails the separate [power-copper check](A27/POWER-COPPER.md): do not order.

**Connector hand, also not caught by DRC:** the XT30PW(2+2) lands J4 and J5 are mirrored for the side they are assigned to on **A25 (rear), A26 (top) and A27 (top)**. Do not order any of the three as they stand. Evidence and fix: [A27 notes](A27/fab/jlc/README.md).

## A0.2 and A1

| Check | A0.2 | A1 |
|---|---:|---:|
| Electrical references / connected nets | 58 / 53 | 63 / 55 |
| Trace segments / through vias | 673 / 139 | 685 / 144 |
| Native (vcad) DRC issues / split nets, not DRC evidence | 0 / 0 | 0 / 0 |
| KiCad 9.0.3 board violations / opens / parity mismatches | 0 / 0 / 0 | 0 / 0 / 0 |
| KiCad ERC errors / warnings | 0 / 1 | 0 / 1 |
| GHB routed length, no barrels | 33.60 mm | 23.75 mm |
| Generic four-layer manufacturing screen | not the release candidate | 0 error rules, 1 warning rule |

**A0.2** preserves the legacy trial pad winding. It is a regression fixture, not a fallback build. Starting with the 0.55 mm A0.1 via floor, the opt-in cleanup removed three contained traces and 13 single-layer vias. Three exposed escape tails were separately tested and deleted by coordinate. Generated library tables, linked schematic pins, unconnected-pad names and moved references permit a real project-level parity check. See A02/route.log, drc.rpt and erc.rpt.

**A1** corrects the top-view winding of the provisional IC and transistor patterns by reflecting the circuit and local pad coordinates together. The four-hole perimeter is symmetric. USB is now at the bottom in KiCad, phases at the top. A separate LOGO1 footprint uses the Muni SVG artwork, independent of J7. The phase, polarity, revision and NO FAB strokes remain with J7; moving it moves that legend. The FR4 preview is dark; black mask and orange ink are cosmetic requests, not ordered finishes. The silkscreen layer itself specifies no ink color.

**A2/** contains the shared BOM and pad inventory, baseline dfm.json and A2.0 bridge-dfm.json. The rebuild also writes a separate native-only A1 pour experiment. Neither A1 nor A2.0 includes that alternate fill.

## Reproduction

Use Bash, Rust, jq, shasum and a disposable clean [vcad checkout](https://github.com/muni-works/vcad/pull/1295). KiCad CLI 9 is optional for the external checks. The script copies examples into that checkout and Cargo can update its lockfile. Run from this directory:

~~~sh
here=$PWD
work=$(mktemp -d)
git clone --depth 1 --filter=blob:none --no-checkout https://github.com/muni-works/vcad.git "$work/vcad"
cd "$work/vcad"
git sparse-checkout set crates fuzz lib mecheval/graders shared third_party
git fetch --depth 1 origin a5205cb184f0d52147569feb986a5a5554421ab6
git checkout --detach FETCH_HEAD
bash "$here/rebuild.sh"
~~~

Look for the printed Rebuild directory. It contains the A02, A1 and A2 native documents, linked KiCad projects, local libraries and reports. The source tree tracks their inputs and 12 board/project hashes rather than generated CAD. A2/torc-a2.vcad and A2/torc-a2.kicad_pro are the new study. They are produced from the checked A1 document by [torc_bridge.rs](source/torc_bridge.rs).

The editable inputs are each revision's torc.loon and Muni.pretty, plus the Rust finish passes. The migration tool reconstructs the A1 starting layout from A0.2 and source/torc_power.loon; it is not needed to edit A1. Run it on a scratch copy only. torc_probe.rs records the coarse pad-row search and gate-route candidates, not a mechanical fit test. torc_review.rs runs from a directory with A2/ and takes the A1 native document on stdin. Its connectivity matrix tests the intended wiring, not a vendor CAD database.

For the external checks, from a copy of A1 with both project library tables:

~~~sh
kicad-cli pcb drc --schematic-parity --all-track-errors -o drc.rpt torc-a1.kicad_pcb
kicad-cli sch erc -o erc.rpt torc-a1.kicad_sch
~~~

No exclusions were added. Review ERC even when the process exits successfully. The linked schematic uses generated symbols and named nets; the power-source typing models harness input at J4, USB input at J6 and the bus-fed diode cathode D3.2 as an OR5 source. It does not simulate branch behavior. KiCad adds 28 unconnected-pad names, not 28 functional nets. The vcad KiCad reader loses the four interior rings on reimport. The exporter verifies all Edge.Cuts coordinates directly, including every cutout. Retain the native source as master.

## vcad development

The pinned vcad revision adds circular Loon cutouts, edge checks, KiCad via-size preflight, a contact-layer detector, opt-in redundant-copper pruning and annulus-to-assigned-pad checks. A former D1 position left 0.073 mm beside an LED via against 0.150 mm required. This is not a comprehensive via-to-via or unassigned-pad audit. Cleanup skips zones, arcs and net ties, requires an approval predicate for vias and retests connectivity and DRC. It cannot infer thermal intent. Keep intentional via arrays protected. The A1 drill adjustments are board-specific.

No production plots, orders or machine instructions are included.
