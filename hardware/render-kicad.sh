#!/usr/bin/env bash
# Ray-traced pictures of an exported torc board with KiCad's own headless renderer.
#   render-kicad.sh board.kicad_pcb outdir
# Works on a copy: adds stackup colours (black mask, orange legend) and attaches the generic
# package models that ship with KiCad. The exported board itself is not changed.
# XT30(2+2) has no model in KiCad's library, so the bus ports show as bare holes here.
set -euo pipefail
K=/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli
M=/Applications/KiCad/KiCad.app/Contents/SharedSupport/3dmodels
src="$1"; out="$2"; mkdir -p "$out"
cp "$src" "$out/render.kicad_pcb"
SILK="${TORC_SILK:-#FF6A00FF}" M="$M" perl -0pi -e '
  my $m = $ENV{M}; my $silk = $ENV{SILK};
  my %model = (
    "A1_0603" => "Capacitor_SMD.3dshapes/C_0603_1608Metric.step",
    "A1_0805" => "Capacitor_SMD.3dshapes/C_0805_2012Metric.step",
    "A1_1210" => "Capacitor_SMD.3dshapes/C_1210_3225Metric.step",
    "A1_TDSON8" => "Package_TO_SOT_SMD.3dshapes/TDSON-8-1.step",
    "A1_UFQFPN48" => "Package_DFN_QFN.3dshapes/QFN-48-1EP_7x7mm_P0.5mm_EP5.15x5.15mm.step",
    "A1_WQFN40" => "Package_DFN_QFN.3dshapes/QFN-40-1EP_6x6mm_P0.5mm_EP4.6x4.6mm.step",
    "A1_QFN16" => "Package_DFN_QFN.3dshapes/MPS_QFN-16_3x3mm_P0.5mm.step",
    "A1_SOT23-5" => "Package_TO_SOT_SMD.3dshapes/SOT-23-5.step",
    "A21_2512" => "Resistor_SMD.3dshapes/R_2512_6332Metric.step",
    "A23_FTSH105" => "Connector_PinHeader_1.27mm.3dshapes/PinHeader_2x05_P1.27mm_Vertical_SMD.step",
  );
  s/\(setup\n/(setup\n\t\t(stackup\n\t\t\t(layer "F.SilkS" (type "Top Silk Screen") (color "$silk"))\n\t\t\t(layer "F.Mask" (type "Top Solder Mask") (color "Black") (thickness 0.01))\n\t\t\t(layer "F.Cu" (type "copper") (thickness 0.035))\n\t\t\t(layer "dielectric 1" (type "prepreg") (thickness 0.2) (material "FR4") (epsilon_r 4.5) (loss_tangent 0.02))\n\t\t\t(layer "In1.Cu" (type "copper") (thickness 0.035))\n\t\t\t(layer "dielectric 2" (type "core") (thickness 1.065) (material "FR4") (epsilon_r 4.5) (loss_tangent 0.02))\n\t\t\t(layer "In2.Cu" (type "copper") (thickness 0.035))\n\t\t\t(layer "dielectric 3" (type "prepreg") (thickness 0.2) (material "FR4") (epsilon_r 4.5) (loss_tangent 0.02))\n\t\t\t(layer "B.Cu" (type "copper") (thickness 0.035))\n\t\t\t(layer "B.Mask" (type "Bottom Solder Mask") (color "Black") (thickness 0.01))\n\t\t\t(layer "B.SilkS" (type "Bottom Silk Screen") (color "$silk"))\n\t\t\t(copper_finish "ENIG")\n\t\t)\n/;
  s{(\n\t\(footprint "Muni:([^"]+)"(?:(?!\n\t\().)*)(\n\t\))(?=\n\t\(|\n\))}{
    my ($body, $name, $end) = ($1, $2, $3);
    my ($k) = grep { index($name, $_) == 0 } sort { length($b) <=> length($a) } keys %model;
    $k ? "$body\n\t\t(model \"$m/$model{$k}\" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))$end" : "$body$end"
  }gse;
' "$out/render.kicad_pcb"
r() { "$K" pcb render --quality high --floor --width 2000 --height 1500 "$@" "$out/render.kicad_pcb" >/dev/null; }
r -o "$out/kicad-top.png" --side top --background opaque
r -o "$out/kicad-rear.png" --side bottom --background opaque
r -o "$out/kicad-hero.png" --side top --perspective --rotate 310,0,25 --background opaque
grep -c "(model" "$out/render.kicad_pcb"
