#!/usr/bin/env bash
# A2.2 pour study. A2.1's frozen Loon source and finish pass, then two inner-layer pours.
# Separate from rebuild.sh and rebuild-a21.sh; their hashes are not touched.
# Run inside a clean vcad checkout at the same revision. Takes about ten minutes.
set -euo pipefail
bundle="$(cd "$(dirname "$0")" && pwd)"
test "$(git rev-parse HEAD)" = a5205cb184f0d52147569feb986a5a5554421ab6 || {
  echo "Run inside a disposable vcad checkout at the revision in README.md" >&2
  exit 1
}
test -z "$(git status --porcelain)" || { echo "Expected a clean checkout" >&2; exit 1; }
mkdir -p crates/vcad-ecad-pcb/examples
cp "$bundle"/source/{torc_a21.rs,torc_a22.rs} crates/vcad-ecad-pcb/examples/
export CARGO_PROFILE_DEV_DEBUG=0
cargo build -p vcad-loon --example loon2vcad
cargo build -p vcad-ecad-pcb --example torc_a21
cargo build --release -p vcad-ecad-pcb --example torc_a22
out="$(mktemp -d)"
echo "Rebuild: $out"
t="$(cargo metadata --no-deps --format-version 1 | jq -r .target_directory)"
mkdir "$out/A22"
# Same frozen source as A2.1: the pours are added by torc_a22, since Loon has no zone form.
cp -R "$bundle/A21/Muni.pretty" "$bundle/A21/fp-lib-table" "$bundle/A21/torc.loon" "$out/A22/"
export VCAD_KICAD_FOOTPRINTS="$out/A22"
# A2.1 finish pass, unchanged: all of its controls run again here.
"$t/debug/examples/loon2vcad" "$out/A22/torc.loon" | "$t/debug/examples/torc_a21" > "$out/A22/a21.vcad" 2> "$out/A22/finish.txt"
cmp "$out/A22/finish.txt" "$bundle/A21/finish.txt"
"$t/release/examples/torc_a22" measure < "$out/A22/a21.vcad" 2> "$out/A22/a21-sheet.txt"
TORC_DFM="$out/A22/dfm.json" "$t/release/examples/torc_a22" < "$out/A22/a21.vcad" > "$out/A22/torc-a22.vcad" 2> "$out/A22/pour.txt"
cat "$out/A22/pour.txt"
for f in a21-sheet.txt pour.txt dfm.json; do cmp "$out/A22/$f" "$bundle/A22/$f"; done
(cd "$out"; shasum -a 256 -c "$bundle/A22/boards.sha256")
echo "A2.2 rebuild matches. KiCad export with fill needs A22/vcad-kicad-zones.patch; see A22/a22.md."
