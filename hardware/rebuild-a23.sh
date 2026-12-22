#!/usr/bin/env bash
# A2.3 connector study. Own Loon source (A23/torc.loon), own finish pass, A2.2's pour pass.
# Separate from rebuild.sh, rebuild-a21.sh and rebuild-a22.sh; their hashes are not touched.
# Run inside a clean vcad checkout at the same revision. Takes about fifteen minutes.
set -euo pipefail
bundle="$(cd "$(dirname "$0")" && pwd)"
test "$(git rev-parse HEAD)" = a5205cb184f0d52147569feb986a5a5554421ab6 || {
  echo "Run inside a disposable vcad checkout at the revision in README.md" >&2
  exit 1
}
test -z "$(git status --porcelain)" || { echo "Expected a clean checkout" >&2; exit 1; }
mkdir -p crates/vcad-ecad-pcb/examples
cp "$bundle"/source/{torc_a23.rs,torc_a23_art.rs,torc_a22.rs} crates/vcad-ecad-pcb/examples/
export CARGO_PROFILE_DEV_DEBUG=0
cargo build -p vcad-loon --example loon2vcad
cargo build --release -p vcad-ecad-pcb --example torc_a23 --example torc_a23_art --example torc_a22
out="$(mktemp -d)"
echo "Rebuild: $out"
t="$(cargo metadata --no-deps --format-version 1 | jq -r .target_directory)"
mkdir "$out/A23"
cp -R "$bundle/A23/Muni.pretty" "$bundle/A23/fp-lib-table" "$bundle/A23/torc.loon" "$out/A23/"
# The silkscreen footprints are generated; they must come out as committed.
"$t/release/examples/torc_a23_art" "$out/A23/Muni.pretty" "$(shasum -a 256 "$bundle/A23/torc.loon" | cut -c1-7)"
diff -r "$out/A23/Muni.pretty" "$bundle/A23/Muni.pretty"
export VCAD_KICAD_FOOTPRINTS="$out/A23"
"$t/debug/examples/loon2vcad" "$out/A23/torc.loon" | "$t/release/examples/torc_a23" > "$out/A23/a23-finish.vcad" 2> "$out/A23/finish.txt"
cmp "$out/A23/finish.txt" "$bundle/A23/finish.txt"
TORC_REV=A2.3 TORC_DFM="$out/A23/dfm.json" "$t/release/examples/torc_a22" < "$out/A23/a23-finish.vcad" > "$out/A23/torc-a23.vcad" 2> "$out/A23/pour.txt"
cat "$out/A23/pour.txt"
for f in pour.txt dfm.json; do cmp "$out/A23/$f" "$bundle/A23/$f"; done
(cd "$out"; shasum -a 256 -c "$bundle/A23/boards.sha256")
echo "A2.3 rebuild matches. KiCad export with fill needs A22/vcad-kicad-zones.patch; see A23/a23.md."
