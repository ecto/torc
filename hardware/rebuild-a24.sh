#!/usr/bin/env bash
# A2.4 routed study (57 mm, RS00-class). Own Loon master (A24/torc.loon), own finish and pour passes.
# Separate from rebuild.sh and rebuild-a21/22/23.sh; their hashes are not touched.
# Run inside a clean vcad checkout at the same revision. This replays the frozen master: it does
# not place or route. To place and route again see "Regenerating" in A24/a24.md.
set -euo pipefail
bundle="$(cd "$(dirname "$0")" && pwd)"
test "$(git rev-parse HEAD)" = a5205cb184f0d52147569feb986a5a5554421ab6 || {
  echo "Run inside a disposable vcad checkout at the revision in README.md" >&2
  exit 1
}
test -z "$(git status --porcelain)" || { echo "Expected a clean checkout" >&2; exit 1; }
mkdir -p crates/vcad-ecad-pcb/examples
cp "$bundle"/source/{torc_a24_route.rs,torc_a24_art.rs,torc_a24_pour.rs} crates/vcad-ecad-pcb/examples/
export CARGO_PROFILE_DEV_DEBUG=0
cargo build -p vcad-loon --example loon2vcad
cargo build --release -p vcad-ecad-pcb --example torc_a24_route --example torc_a24_art --example torc_a24_pour
out="$(mktemp -d)"
echo "Rebuild: $out"
t="$(cargo metadata --no-deps --format-version 1 | jq -r .target_directory)"
mkdir "$out/A24"
cp -R "$bundle/A24/Muni.pretty" "$bundle/A24/fp-lib-table" "$bundle/A24/torc.loon" "$bundle/A24/place.loon" "$out/A24/"
# The silkscreen footprints are generated; they must come out as committed. The identifier on the
# rear is taken from place.loon (parts and nets), because the routed master contains the art.
"$t/release/examples/torc_a24_art" "$out/A24/Muni.pretty" "$(shasum -a 256 "$bundle/A24/place.loon" | cut -c1-7)" "$bundle"
diff -r "$out/A24/Muni.pretty" "$bundle/A24/Muni.pretty"
export VCAD_KICAD_FOOTPRINTS="$out/A24"
"$t/debug/examples/loon2vcad" "$out/A24/torc.loon" | "$t/release/examples/torc_a24_route" > "$out/A24/a24-finish.vcad" 2> "$out/A24/finish.txt"
cmp "$out/A24/finish.txt" "$bundle/A24/finish.txt"
TORC_REV=A2.4 TORC_DFM="$out/A24/dfm.json" "$t/release/examples/torc_a24_pour" < "$out/A24/a24-finish.vcad" > "$out/A24/torc-a24.vcad" 2> "$out/A24/pour.txt"
cat "$out/A24/pour.txt"
cmp "$out/A24/pour.txt" "$bundle/A24/pour.txt"
# The fab report lists example locations in an order that changes run to run; compare the counts.
q='[.rules[] | {rule, passed, violations}]'
cmp <(jq -c "$q" "$out/A24/dfm.json") <(jq -c "$q" "$bundle/A24/dfm.json")
(cd "$out"; shasum -a 256 -c "$bundle/A24/boards.sha256")
echo "A2.4 rebuild matches. KiCad export with fill needs A22/vcad-kicad-zones.patch and A24/vcad-sliver.patch (the sliver trim lives only in the exported fill); see A24/a24.md."
