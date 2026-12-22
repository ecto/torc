#!/usr/bin/env bash
# A2.1 driver and sense study. Separate from rebuild.sh so the A0.2, A1 and A2.0 evidence
# and its 12 hashes stay untouched. Run inside a clean vcad checkout at the same revision.
set -euo pipefail
bundle="$(cd "$(dirname "$0")" && pwd)"
test "$(git rev-parse HEAD)" = a5205cb184f0d52147569feb986a5a5554421ab6 || {
  echo "Run inside a disposable vcad checkout at the revision in README.md" >&2
  exit 1
}
test -z "$(git status --porcelain)" || { echo "Expected a clean checkout" >&2; exit 1; }
mkdir -p crates/vcad-ecad-{pcb,symbols}/examples
cp "$bundle"/source/{torc_a21.rs,torc_a21_place.rs,torc_a21_review.rs} crates/vcad-ecad-pcb/examples/
cp "$bundle/source/torc_kicad.rs" crates/vcad-ecad-symbols/examples/
export CARGO_PROFILE_DEV_DEBUG=0
cargo build -p vcad-loon --example loon2vcad
cargo build -p vcad-ecad-pcb -p vcad-ecad-symbols --example torc_a21 --example torc_a21_place --example torc_a21_review --example torc_kicad
out="$(mktemp -d)"
echo "Rebuild: $out"
e="$(cargo metadata --no-deps --format-version 1 | jq -r .target_directory)/debug/examples"
mkdir "$out/A21"
cp -R "$bundle/A21/Muni.pretty" "$bundle/A21/fp-lib-table" "$bundle/A21/torc.loon" "$out/A21/"
export VCAD_KICAD_FOOTPRINTS="$out/A21" TORC_DFM="$out/A21/dfm.json"
# The frozen Loon source is the master. The finish pass routes nothing.
"$e/loon2vcad" "$out/A21/torc.loon" | "$e/torc_a21" > "$out/A21/torc-a21.vcad" 2> "$out/A21/finish.txt"
cat "$out/A21/finish.txt"
"$e/torc_kicad" "$out/A21/torc-a21.kicad_pcb" < "$out/A21/torc-a21.vcad"
(cd "$out"; "$e/torc_a21_review" < A21/torc-a21.vcad > A21/review.txt)
for f in dfm.json finish.txt pins.csv bom.csv review.txt; do cmp "$out/A21/$f" "$bundle/A21/$f"; done
(cd "$out"; shasum -a 256 -c "$bundle/A21/boards.sha256")
if command -v kicad-cli >/dev/null; then
  (cd "$out/A21"
    kicad-cli pcb drc --exit-code-violations --schematic-parity --all-track-errors -o drc.rpt torc-a21.kicad_pcb
    kicad-cli sch erc -o erc.rpt torc-a21.kicad_sch
    grep -Eq 'Errors 0 +Warnings 1' erc.rpt && grep -q 'Open collector and Tri-state' erc.rpt || exit 1)
else
  echo "KiCad CLI not installed: external DRC, parity and ERC not run." >&2
fi
# Optional: measure any other native document with the same code, for example A2.0:
#   "$e/torc_a21" measure < A2/torc-a2.vcad
# Switching study (no board input; datasheet values and measured lengths are in the source):
#   cp "$bundle/source/torc_a21_sim.rs" crates/vcad-ecad-sim/examples/
#   cargo run --release -p vcad-ecad-sim --example torc_a21_sim > sim.txt
