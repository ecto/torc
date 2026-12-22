set -e
export PATH=$HOME/.cargo/bin:$PATH
w=$HOME/torc-a25/target; h=$HOME/torc-a25/bank
cd $h
grep -vE "EcadTrace|EcadVia" b.loon > base.loon
VCAD_KICAD_FOOTPRINTS=$h $w/release/examples/loon2vcad b.loon > pre.vcad 2>/dev/null
TORC_RESUME=1 TORC_NO_ROUTER=1 TORC_HOPS=$h/hand.hops VCAD_KICAD_FOOTPRINTS=$h $w/release/examples/torc_a25_route base.loon < pre.vcad > hop.loon 2> hop.txt
grep -E "^hop" hop.txt || true
VCAD_KICAD_FOOTPRINTS=$h $w/release/examples/loon2vcad hop.loon > a.vcad 2>/dev/null
jq '.pcb.footprints|=map(.properties.ref_layer=(if .front then "F.Fab" else "B.Fab" end)) | (.pcb.footprints) as $fp | .schematic.components |= map(. as $c | ($fp[] | select(.ref==$c.ref)) as $f | .pins = ([$f.pads[].number | select(. != "")] | unique | map({number:., name:("P"+.), pin_type:"Passive", position:{x:0,y:0}}))) | .nodes["1"]={op:{board:.pcb}}' a.vcad > b.vcad
TORC_FORCE=1 TORC_REV=A2.5 $w/release/examples/torc_a25_pour < b.vcad > p.vcad 2> pour.err || { tail -5 pour.err; exit 1; }
VCAD_KICAD_FOOTPRINTS=$h $w/release/examples/torc_kicad $h/r.kicad_pcb < p.vcad > /dev/null 2>&1
$w/release/examples/torc_a25_fill $h/r.kicad_pcb < p.vcad 2>&1 | tail -1
docker run --rm --user $(id -u):$(id -g) -e HOME=/tmp -v $h:$h -w $h kicad/kicad:9.0.3 kicad-cli pcb drc --severity-all --schematic-parity -o drc.rpt r.kicad_pcb > /dev/null 2>&1
grep -E '^\*\* Found' drc.rpt; grep -oE '^\[[a-z_]+\]' drc.rpt | sort | uniq -c
echo DONE
