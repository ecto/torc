//! A2.1 development tool, in the role torc_migrate.rs played for A1. Not part of the rebuild.
//!
//!   torc_a21_place base  < A1/torc.loon           > base.loon   placement and nets, no copper
//!   loon2vcad base.loon                           > base.json
//!   torc_a21_place route base.loon base.json < A2/torc-a2.vcad > A21/torc.loon
//!
//! `route` carries the A2.0 copper that still applies, removes what the moved parts
//! invalidate, adds the hand-placed gate, sense and supply copper below, lets the vcad
//! router close the remaining slow nets and bakes every segment into Loon. The router's
//! output differs between machines, so A21/torc.loon is the master, not this pass.
use serde_json::Value;
use std::io::Read;
use vcad_ecad_pcb::{
    drc::{check_drc, net_islands, prune_dangling_copper, prune_spur_copper},
    router::auto::{route_all_with_opts, RouteOptions},
};
use vcad_ir::{
    ecad::{
        CopperSource, PadShape, Pcb,
        PcbLayer::{self, *},
        Trace, Via, ViaType,
    },
    Vec2,
};

/// Front placements, mm. C32 is on the rear.
const PLACE: [(&str, f64, f64); 7] = [
    ("U2", 24.25, 29.0),
    ("C3", 30.9, 28.95),
    ("C4", 30.2, 30.7),
    ("C2", 28.4, 33.15),
    ("C5", 26.6, 35.75),
    ("C6", 26.6, 34.5),
    ("C32", 34.8, 33.9),
];
/// Shunt, split-land variant, sense-high net, sense-low net.
const SHUNT: [(&str, &str, &str, &str); 3] = [
    ("R20", "L", "SPA", "SNA"),
    ("R21", "L", "SPB", "SNB"),
    ("R22", "R", "SPC", "SNC"),
];
/// Nets whose A2.0 copper is discarded outright and rebuilt.
const RIP: [&str; 21] = [
    "ENABLE", "nFAULT", "AH", "AL", "BH", "BL", "CH", "CL", "ENC_CS", "TEMP", "GHA", "GHB", "GHC", "GLA", "GLB", "GLC", "CPL", "CPH", "VCP", "DVDD", "VGLS",
];

fn base(a1: &str) -> String {
    let mut out = String::new();
    for line in a1.lines() {
        let t = line.trim_start();
        if t.starts_with("[EcadTrace") || t.starts_with("[EcadVia") || t == "]" {
            continue;
        }
        if t.starts_with("; U2 exposed-pad return")
            || t.starts_with("; Native short route")
            || t.starts_with("; Retain A02 copper")
        {
            continue;
        }
        let mut line = line
            .replace(
                "torc Si A1  |  ROUTING STUDY ONLY.",
                "torc Si A2.1  |  DRIVER AND SENSE STUDY ONLY.",
            )
            .replace("10u 100V TBD", "10u 100V TBD, effective C unverified")
            // KiCad's hole-to-hole floor, which A1 met by nudging vias after routing.
            .replace("[EcadRules 0.15 0.15 0.55 0.25 0.5 0.4]", "[EcadRules 0.15 0.15 0.55 0.25 0.5 0.5]")
            // TI asks for 16 V on the VCP capacitor; 25 V keeps more of the 1 uF under bias.
            .replace("\"C3\" \"1u\" ", "\"C3\" \"1u 25V\" ");
        if t.starts_with("[EcadPlace") {
            let f: Vec<&str> = t.split_whitespace().collect();
            let r = f[1].trim_matches('"');
            if let Some((_, x, y)) = PLACE.iter().find(|p| p.0 == r) {
                line = format!("  {} \"{r}\" {x} {y:.5} 0]", f[0]);
            }
        }
        for (r, side, sp, sn) in SHUNT {
            let leg = &sp[2..];
            if t.starts_with(&format!("[EcadComponent \"{r}\"")) {
                line = line.replace(
                    "Muni:A1_2512_trial_R20",
                    &format!("Muni:A21_2512_split_trial_{side}"),
                );
            }
            let (hi, lo) = match leg {
                "A" => ("U2.9", "U2.10"),
                "B" => ("U2.12", "U2.11"),
                _ => ("U2.19", "U2.20"),
            };
            if t == format!("[EcadConn \"S{leg}\" \"{hi}\"]") {
                line = format!("  [EcadConn \"{sp}\" \"{hi}\"]\n  [EcadConn \"{sp}\" \"{r}.3\"]");
            }
            if t == format!("[EcadConn \"GND\" \"{lo}\"]") {
                line = format!("  [EcadConn \"{sn}\" \"{lo}\"]\n  [EcadConn \"{sn}\" \"{r}.4\"]");
            }
        }
        out += &line;
        out.push('\n');
    }
    out + "]\n"
}

struct Rect {
    front: bool,
    thru: bool,
    net: Option<String>,
    c: Vec2,
    hw: f64,
    hh: f64,
}
fn rects(b: &Pcb, only: Option<&[&str]>) -> Vec<Rect> {
    let mut v = vec![];
    for f in &b.footprints {
        if only.is_some_and(|o| !o.contains(&f.reference.as_str())) {
            continue;
        }
        assert_eq!(f.rotation, 0.);
        for p in &f.pads {
            let (w, h) = match p.shape {
                PadShape::Rect { width, height }
                | PadShape::Oval { width, height }
                | PadShape::RoundRect { width, height, .. } => (width, height),
                PadShape::Circle { diameter } => (diameter, diameter),
                _ => panic!("pad shape"),
            };
            v.push(Rect {
                front: f.front,
                thru: p.drill.is_some(),
                net: p.net.clone(),
                c: Vec2::new(f.position.x + p.position.x, f.position.y + p.position.y),
                hw: w / 2.,
                hh: h / 2.,
            });
        }
    }
    v
}
fn seg_rect(a: Vec2, z: Vec2, r: &Rect) -> f64 {
    let n = (((a.x - z.x).hypot(a.y - z.y) / 0.02).ceil() as usize).max(1);
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let (x, y) = (a.x + (z.x - a.x) * t, a.y + (z.y - a.y) * t);
            let dx = ((x - r.c.x).abs() - r.hw).max(0.);
            let dy = ((y - r.c.y).abs() - r.hh).max(0.);
            dx.hypot(dy)
        })
        .fold(f64::MAX, f64::min)
}

/// vcad at the pinned revision reads only Rect courtyards, and the kicad_mod loader turns
/// fp_rect into four lines. Restore the rectangle so DRC uses the authored courtyard.
pub fn courtyard_rects(board: &mut Pcb) {
    use vcad_ir::ecad::FootprintGraphic as G;
    for f in &mut board.footprints {
        let pts: Vec<(Vec2, PcbLayer)> = f
            .graphics
            .iter()
            .filter_map(|g| match g {
                G::Line { start, end, layer, .. } if matches!(layer, FCrtYd | BCrtYd) => {
                    Some([(*start, *layer), (*end, *layer)])
                }
                _ => None,
            })
            .flatten()
            .collect();
        if pts.is_empty() {
            continue;
        }
        let fold = |f: fn(f64, f64) -> f64, i: f64, x: bool| {
            pts.iter().map(|p| if x { p.0.x } else { p.0.y }).fold(i, f)
        };
        f.graphics.push(G::Rect {
            start: Vec2::new(fold(f64::min, f64::MAX, true), fold(f64::min, f64::MAX, false)),
            end: Vec2::new(fold(f64::max, f64::MIN, true), fold(f64::max, f64::MIN, false)),
            width: 0.05,
            layer: pts[0].1,
        });
    }
}

pub fn finish_rules(board: &mut Pcb) {
    board.rules.min_annular_ring = 0.14;
    for (l, gap) in board
        .stackup
        .layers
        .iter_mut()
        .zip([Some(0.2), Some(1.06), Some(0.2), None])
    {
        l.dielectric_thickness = gap;
        l.dielectric_er = gap.map(|_| 4.3);
        l.material = gap.map(|_| "FR4".into());
    }
}

fn tr(b: &mut Pcb, net: &str, layer: PcbLayer, width: f64, pts: &[(f64, f64)]) {
    for s in pts.windows(2) {
        b.traces.push(Trace {
            layer,
            net: net.into(),
            width,
            source: Some(CopperSource::Manual),
            start: Vec2::new(s[0].0, s[0].1),
            end: Vec2::new(s[1].0, s[1].1),
        });
    }
}
fn via(b: &mut Pcb, net: &str, x: f64, y: f64, d: f64, drill: f64) {
    b.vias.push(Via {
        net: net.into(),
        position: Vec2::new(x, y),
        diameter: d,
        drill,
        start_layer: FCu,
        end_layer: BCu,
        via_type: Some(ViaType::Through),
        source: Some(CopperSource::Manual),
    });
}

// A2.1 hand-placed copper. Coordinates in mm, KiCad top view.
// U2 is at (24.25, 29.00). Right-side pads 1..10 run y 31.25..26.75 at x 27.22; top pads
// 11..20 run x 26.5..22.0 at y 26.03; bottom pads 31..40 run x 22.0..26.5 at y 31.97.
use vcad_ecad_pcb::{router::maze::route_net_maze, RouteSession};

const SIG: f64 = 0.15;

/// Edits to carried A2.0 copper that the moved driver and split shunt lands require.
fn edit_carried(b: &mut Pcb) {
    // The old 0.15 mm VM feed and its vias; A2.1 feeds VM on its own In2 branch.
    b.traces.retain(|t| {
        !(t.net == "VBUS48"
            && t.width < 0.2
            && t.start.x > 19.5
            && t.start.x < 30.
            && t.start.y > 18.5
            && t.start.y < 33.)
    });
    let at = |v: &Via, x: f64, y: f64| (v.position.x - x).hypot(v.position.y - y) < 0.01;
    b.vias.retain(|v| {
        !(v.net == "VBUS48" && (at(v, 22., 21.) || at(v, 25.92, 31.6) || at(v, 27.7, 30.)))
            && !(v.net == "GND" && (at(v, 27.87, 24.35) || at(v, 22.25, 30.4)))
    });
    b.traces.retain(|t| {
        !(t.net == "GND" && t.layer == In1Cu && t.width < 0.2 && t.start.x == 22.25)
            && !(t.net == "GND" && t.layer == FCu && t.start.x == 27.87 && t.end.x == 27.87)
    });
    // A rear GND stub that ended on a via the old driver position owned.
    b.traces.retain(|t| !(t.net == "GND" && t.layer == BCu && (t.end.x - 23.4).abs() < 1e-6 && (t.end.y - 34.8).abs() < 1e-6));
    // Source stubs: the outer stub of each low FET would land on the new sense pad.
    // Stop it short of the pad and join it to the middle stub instead.
    for (net, x_outer, x_mid, y_pad, y_join) in [
        ("SA", 38.095, 39.365, 19.0, 20.2),
        ("SB", 28.095, 29.365, 17.2, 18.47),
        ("SC", 20.635, 19.365, 19.0, 20.2),
    ] {
        b.traces
            .retain(|t| !(t.net == net && t.width > 0.7 && (t.start.x - x_outer).abs() < 1e-6));
        tr(b, net, FCu, 0.76, &[(x_outer, y_pad), (x_outer, y_join), (x_mid, y_join)]);
    }
}

fn maze(b: &Pcb, layer: PcbLayer, net: &str, a: (f64, f64), z: (f64, f64), w: f64) -> Vec<Vec2> {
    try_maze(b, layer, net, a, z, w).unwrap_or_else(|| panic!("maze failed: {net} {layer:?} {a:?} -> {z:?}"))
}
fn try_maze(b: &Pcb, layer: PcbLayer, net: &str, a: (f64, f64), z: (f64, f64), w: f64) -> Option<Vec<Vec2>> {
    let s = RouteSession::from_pcb(b);
    let r = route_net_maze(
        &s,
        &b.outline.vertices,
        layer,
        net,
        Vec2::new(a.0, a.1),
        Vec2::new(z.0, z.1),
        w,
    );
    if !r.success || r.segments.is_empty() {
        return None;
    }
    let mut pts = vec![r.segments[0].0];
    for (p, q) in &r.segments {
        assert!((p.x - pts.last().unwrap().x).hypot(p.y - pts.last().unwrap().y) < 1e-6);
        pts.push(*q);
    }
    // Merge collinear runs so offsets see real corners only.
    let mut out: Vec<Vec2> = vec![];
    for p in pts {
        if let [.., a, m] = out[..] {
            let cross = (m.x - a.x) * (p.y - m.y) - (m.y - a.y) * (p.x - m.x);
            if cross.abs() < 1e-9 {
                out.pop();
            }
        }
        if out.last().is_none_or(|l| (l.x - p.x).hypot(l.y - p.y) > 1e-9) {
            out.push(p);
        }
    }
    Some(out)
}
fn run(b: &mut Pcb, net: &str, layer: PcbLayer, w: f64, pts: &[Vec2]) {
    let v: Vec<(f64, f64)> = pts.iter().map(|p| (p.x, p.y)).collect();
    tr(b, net, layer, w, &v);
}
fn offset(pts: &[Vec2], d: f64) -> Vec<Vec2> {
    let normal = |a: Vec2, z: Vec2| {
        let l = (z.x - a.x).hypot(z.y - a.y);
        Vec2::new(-(z.y - a.y) / l, (z.x - a.x) / l)
    };
    (0..pts.len())
        .map(|i| {
            let n1 = normal(pts[i.max(1) - 1], pts[i.max(1)]);
            let n2 = normal(pts[i.min(pts.len() - 2)], pts[i.min(pts.len() - 2) + 1]);
            let (mx, my) = (n1.x + n2.x, n1.y + n2.y);
            let k = d / (0.5 * (mx * mx + my * my));
            Vec2::new(pts[i].x + mx * k, pts[i].y + my * k)
        })
        .collect()
}
/// The shortest single-layer run from a via at `a` to any of `ends`, on any layer but F.Cu.
fn shortest(b: &mut Pcb, net: &str, a: (f64, f64), ends: &[(f64, f64)], w: f64) {
    let len = |p: &[Vec2]| p.windows(2).map(|s| (s[0].x - s[1].x).hypot(s[0].y - s[1].y)).sum::<f64>();
    let (l, p) = [In1Cu, In2Cu, BCu]
        .into_iter()
        .flat_map(|l| ends.iter().filter_map(move |z| Some((l, *z))))
        .filter_map(|(l, z)| try_maze(b, l, net, a, z, w).map(|p| (l, p)))
        .min_by(|x, y| len(&x.1).total_cmp(&len(&y.1)))
        .unwrap_or_else(|| panic!("no run for {net} from {a:?}"));
    eprintln!("{net} from {a:?}: {l:?}, {:.2} mm", len(&p));
    run(b, net, l, w, &p);
}
/// Route a gate and its return side by side: one wide search down the middle, split in two.
#[allow(clippy::too_many_arguments)]
fn pair(
    b: &mut Pcb,
    layer: PcbLayer,
    (gate, ret): (&str, &str),
    from: (f64, f64),
    to: (f64, f64),
    gate_ends: [(f64, f64); 2],
    ret_ends: [(f64, f64); 2],
) {
    let mid = maze(b, layer, gate, from, to, 3. * SIG);
    let (l, r) = (offset(&mid, SIG), offset(&mid, -SIG));
    let fan = |side: &[Vec2], ends: [(f64, f64); 2]| {
        (side[0].x - ends[0].0).hypot(side[0].y - ends[0].1)
            + (side[side.len() - 1].x - ends[1].0).hypot(side[side.len() - 1].y - ends[1].1)
    };
    let (g, s) = if fan(&l, gate_ends) + fan(&r, ret_ends) <= fan(&r, gate_ends) + fan(&l, ret_ends)
    {
        (l, r)
    } else {
        (r, l)
    };
    for (net, side, ends) in [(gate, g, gate_ends), (ret, s, ret_ends)] {
        let mut pts = vec![Vec2::new(ends[0].0, ends[0].1)];
        pts.extend(side);
        pts.push(Vec2::new(ends[1].0, ends[1].1));
        run(b, net, layer, SIG, &pts);
    }
}

/// Gate/return pairs, sense pairs and driver supply copper.
fn manual_copper(b: &mut Pcb) {
    let sv = |b: &mut Pcb, net: &str, x: f64, y: f64| via(b, net, x, y, 0.55, 0.25);

    // --- Driver supply, right and bottom sides -------------------------------------
    tr(b, "VCP", FCu, 0.2, &[(27.22, 29.25), (29.6, 29.25)]);
    tr(b, "VBUS48", FCu, 0.2, &[(27.22, 30.25), (28.8, 30.25)]); // VM into C4.1
    // VDRAIN is tied to VM just outside the pins (single-supply form in TI 11.1) and runs
    // between C3 and C4 into C3.2, so the pump capacitor sits across VCP and VDRAIN on F.Cu.
    tr(b, "VBUS48", FCu, SIG, &[(27.22, 29.75), (27.7, 29.75), (27.78, 29.83), (31.9, 29.83), (31.9, 28.95)]);
    tr(b, "VBUS48", FCu, 0.2, &[(27.5, 29.75), (27.5, 30.25)]);
    tr(b, "CPL", FCu, SIG, &[(27.22, 31.25), (27.85, 31.25), (27.85, 32.2), (27.6, 32.45), (27.6, 32.8)]);
    tr(b, "CPH", FCu, SIG, &[(27.22, 30.75), (28.3, 30.75), (28.3, 32.7), (28.6, 33.0), (29.1, 33.0)]);
    tr(b, "DVDD", FCu, 0.2, &[(25.5, 31.97), (25.5, 32.45), (25.8, 32.75), (25.8, 34.4)]);
    tr(b, "VGLS", FCu, SIG, &[(26.5, 31.97), (26.5, 33.8), (26.6, 33.9), (26.6, 35.2), (26.25, 35.55), (26.0, 35.55)]);
    // VM feed: two vias outside the encoder's rear footprint, F.Cu into C4.1, rear into C32.1.
    via(b, "VBUS48", 32.65, 31.85, 0.7, 0.35);
    via(b, "VBUS48", 33.55, 31.85, 0.7, 0.35);
    tr(b, "VBUS48", FCu, 0.4, &[(33.55, 31.85), (29.18, 31.85), (29.18, 31.2)]);
    tr(b, "VBUS48", BCu, 0.6, &[(32.65, 31.85), (33.55, 31.85)]);
    tr(b, "VBUS48", BCu, 0.6, &[(33.3, 31.85), (33.3, 32.9)]);
    // Local return: C4.2 and C32.2 share one via; In1 carries it to the exposed pad below.
    sv(b, "GND", 33.4, 30.7);
    tr(b, "GND", FCu, 0.3, &[(31.22, 30.7), (33.4, 30.7)]);
    tr(b, "GND", BCu, 0.4, &[(33.4, 30.7), (34.9, 30.7), (36.5, 32.3), (36.5, 32.8)]);
    // Exposed pad: four vias, In1 square and two risers to the trunk. AGND and pin 39 join it.
    for (x, y) in [(23.2, 28.2), (25.1, 28.0), (25.3, 29.9), (23.2, 29.9)] {
        sv(b, "GND", x, y);
    }
    // One 2.6 mm In1 strap covers all four vias and lands on the shunt return trunk.
    tr(b, "GND", In1Cu, 2.6, &[(24.25, 29.9), (24.25, 24.0)]);
    tr(b, "GND", FCu, 0.2, &[(26.0, 31.97), (26.0, 31.0)]);
    tr(b, "GND", FCu, 0.2, &[(21.28, 28.75), (22.3, 28.75)]);

    // --- Leg C, all on F.Cu ----------------------------------------------------------
    tr(b, "SNC", FCu, SIG, &[(22.0, 26.03), (22.0, 25.35), (21.55, 24.9), (21.2, 24.9)]);
    tr(b, "SPC", FCu, SIG, &[(22.5, 26.03), (22.5, 25.35), (21.9, 24.75), (21.9, 22.0), (21.6, 21.7), (21.2, 21.7)]);
    tr(b, "GLC", FCu, SIG, &[(23.0, 26.03), (23.0, 25.35), (22.22, 24.57), (22.22, 20.3), (22.0, 20.08), (22.0, 19.4)]);
    tr(b, "W", FCu, SIG, &[(23.5, 26.03), (23.5, 25.35), (22.85, 24.7), (22.85, 13.7), (22.41, 13.26), (20.9, 13.26)]);
    tr(b, "GHC", FCu, SIG, &[(24.0, 26.03), (24.0, 25.35), (23.17, 24.52), (23.17, 13.17), (22.6, 12.6), (22.1, 12.6)]);

    // --- Leg B: sense pair on F.Cu, gates and high return drop to B.Cu north of the trunk
    tr(b, "SNB", FCu, SIG, &[(26.5, 26.03), (26.5, 25.4), (27.12, 24.78), (27.12, 23.1), (27.4, 22.82), (27.6, 22.82)]);
    tr(b, "SPB", FCu, SIG, &[(26.0, 26.03), (26.0, 25.4), (26.8, 24.6), (26.8, 20.18), (27.1, 19.88), (27.6, 19.88)]);
    tr(b, "GLB", FCu, SIG, &[(25.5, 26.03), (25.5, 22.7), (25.85, 22.35), (25.85, 21.9)]);
    tr(b, "V", FCu, SIG, &[(25.0, 26.03), (25.0, 22.5), (25.1, 22.4), (25.1, 21.9)]);
    tr(b, "GHB", FCu, SIG, &[(24.5, 26.03), (24.5, 20.9)]);
    sv(b, "GLB", 25.85, 21.9);
    sv(b, "V", 25.1, 21.9);
    sv(b, "GHB", 24.5, 20.9);
    sv(b, "GLB", 31.7, 17.2); // in Q4.4, as A2.0
    sv(b, "GHB", 31.905, 10.45); // in Q3.4
    sv(b, "V", 30.635, 11.46); // on the source stub between Q3.3 and Q4.5, not in a pad
    // Q3's gate is east of its source and U2's GHB is west of SHB, so the return swings
    // round the gate via once on B.Cu and then runs 0.3 mm from the gate to the FET.
    tr(b, "GHB", BCu, SIG, &[(24.5, 20.9), (31.3, 14.1), (31.3, 11.055), (31.905, 10.45)]);
    tr(b, "V", BCu, SIG, &[(25.1, 21.9), (24.2, 21.9), (23.8, 21.5), (23.8, 20.843), (25.25, 19.393), (25.553, 19.393), (30.98, 13.966), (30.98, 11.6), (30.84, 11.46), (30.635, 11.46)]);
    tr(b, "GLB", BCu, SIG, &[(25.85, 21.9), (30.55, 17.2), (31.7, 17.2)]);

    // --- Leg A: five traces fan north-east round the encoder's GND via, run east under the
    // shunt return trunk's south edge, then the sense pair turns north to R20.
    tr(b, "SNA", FCu, SIG, &[(27.22, 26.75), (27.55, 26.75), (29.3, 25.0), (35.95, 25.0), (36.1, 24.85), (36.1, 22.9), (35.85, 22.65), (35.85, 22.4)]);
    sv(b, "SNA", 35.85, 22.4);
    tr(b, "SNA", BCu, SIG, &[(35.85, 22.4), (36.95, 22.4)]); // hop under SPA: pin order forces one crossing
    sv(b, "SNA", 36.95, 22.4);
    tr(b, "SNA", FCu, SIG, &[(36.95, 22.4), (36.95, 24.5), (37.1, 24.65), (37.6, 24.65)]);
    tr(b, "SPA", FCu, SIG, &[(27.22, 27.25), (27.57, 27.25), (29.52, 25.3), (36.25, 25.3), (36.4, 25.15), (36.4, 21.9), (36.65, 21.65), (37.6, 21.65)]);
    tr(b, "GLA", FCu, SIG, &[(27.22, 27.75), (27.59, 27.75), (29.74, 25.6), (35.45, 25.6), (36.0, 26.15)]);
    tr(b, "U", FCu, SIG, &[(27.22, 28.25), (27.61, 28.25), (29.96, 25.9), (34.65, 25.9), (35.2, 26.45)]);
    tr(b, "GHA", FCu, SIG, &[(27.22, 28.75), (28.56, 28.75), (31.11, 26.2), (33.85, 26.2), (34.4, 26.75)]);
    sv(b, "GLA", 36.0, 26.15);
    sv(b, "U", 35.2, 26.45);
    sv(b, "GHA", 34.4, 26.75);
    sv(b, "GLA", 42.2, 20.75); // beside Q2.4: the pad itself sits over the In2 bus
    sv(b, "GHA", 41.905, 12.25); // in Q1.4, as A2.0
    sv(b, "U", 38.095, 13.26); // outer source stub between Q1.1 and Q2's tab, clear of the In2 bus
    tr(b, "GHA", BCu, SIG, &[(34.4, 26.75), (34.4, 20.0), (37.45, 16.95), (37.45, 12.55), (37.75, 12.25), (41.905, 12.25)]);
    tr(b, "U", BCu, SIG, &[(35.2, 26.45), (35.2, 26.3), (34.72, 25.82), (34.72, 20.134), (37.77, 17.084), (37.77, 13.585), (38.095, 13.26)]);
    tr(b, "GLA", BCu, SIG, &[(36.0, 26.15), (36.8, 26.15), (42.2, 20.75)]);
    tr(b, "GLA", FCu, SIG, &[(42.2, 20.75), (42.2, 20.1), (41.905, 19.8), (41.905, 19.0)]);
    // VM feed to the same trunk, wide.
    let p = maze(b, In2Cu, "VBUS48", (33.55, 31.85), (49.1, 31.85), 0.8);
    run(b, "VBUS48", In2Cu, 0.8, &p);

    // --- Ground joins the move left open, done by hand so the router never touches GND ----
    // DVDD and VGLS caps: shared via, In1 run back to the strap under the exposed pad.
    tr(b, "GND", FCu, 0.3, &[(27.4, 34.5), (27.4, 35.75)]);
    tr(b, "GND", FCu, 0.3, &[(27.4, 34.5), (28.25, 34.5)]);
    sv(b, "GND", 28.25, 34.5);
    shortest(b, "GND", (28.25, 34.5), &[(25.3, 29.9), (25.1, 28.0), (23.2, 29.9)], 0.3);
    // Encoder ground: a via in U3's exposed pad (as A2.0 had), now under C4's body on the
    // front, with an In1 run to the local return via.
    sv(b, "GND", 30.2, 30.7);
    let p = maze(b, In1Cu, "GND", (30.2, 30.7), (33.4, 30.7), 0.3);
    run(b, "GND", In1Cu, 0.3, &p);
    // The same via is 1 mm from C4.2: tie it on the front and give the VM bypass its own
    // return to the driver's exposed pad instead of the long way round the shunt trunk.
    tr(b, "GND", FCu, 0.3, &[(31.22, 30.7), (30.2, 30.7)]);
    shortest(b, "GND", (30.2, 30.7), &[(25.3, 29.9), (25.1, 28.0)], 0.4);

    // --- Logic pins on the west side: short straight escapes so no pin gets boxed in -------
    // Fanned from 0.5 to 0.56 mm pitch into two staggered via columns.
    for (k, net) in ["IC", "IB", "IA", "V3", "", "nFAULT", "MISO", "MOSI", "SCK", "DRV_CS"].into_iter().enumerate() {
        if net.is_empty() {
            continue;
        }
        let y = 26.75 + 0.5 * k as f64;
        let yf = 28.75 + 0.56 * (k as f64 - 4.);
        let xv = if k % 2 == 0 { 20.3 } else { 19.6 };
        if net == "DRV_CS" {
            // A rear MISO run crosses under the regular site; step the via north-west of it.
            tr(b, net, FCu, SIG, &[(21.28, y), (20.9, y), (20.6, yf), (19.5, yf), (18.95, 31.0)]);
            sv(b, net, 18.95, 31.0);
            continue;
        }
        tr(b, net, FCu, SIG, &[(21.28, y), (20.9, y), (20.9 - (yf - y).abs(), yf), (xv, yf)]);
        sv(b, net, xv, yf);
    }

    // The MCU's ENABLE pin gets its own escape too: the cap ground via sits just north of it.
    tr(b, "ENABLE", FCu, SIG, &[(28.25, 36.87), (28.25, 35.55)]);
    sv(b, "ENABLE", 28.25, 35.55);
    tr(b, "ENABLE", FCu, SIG, &[(22.0, 31.97), (22.0, 33.3), (21.6, 33.7), (21.6, 34.3)]);
    sv(b, "ENABLE", 21.6, 34.3);

    // --- PWM inputs: fan to 0.51 mm pitch, two staggered via rows, inner layer to the MCU ---
    // (net, U2 pad x, row y, MCU pin y, MCU-side via x)
    let pwm = [
        ("AH", 22.5, 34.36, 40.1, 24.58),
        ("AL", 23.0, 33.8, 38.1, 24.58),
        ("BH", 23.5, 34.36, 40.6, 25.56),
        ("BL", 24.0, 33.8, 38.6, 25.56),
        ("CH", 24.5, 34.36, 41.1, 24.58),
        ("CL", 25.0, 33.8, 39.1, 24.58),
    ];
    for (k, (net, x, row, _, _)) in pwm.iter().enumerate() {
        let xv = 22.5 + 0.51 * k as f64;
        tr(b, net, FCu, SIG, &[(*x, 31.97), (*x, 32.45), (xv, 32.45 + (xv - x)), (xv, *row)]);
        sv(b, net, xv, *row);
    }
    for (_, (net, _, _, y, x)) in pwm.iter().enumerate() {
        tr(b, net, FCu, SIG, &[(26.52, *y), (*x, *y)]);
        sv(b, net, *x, *y);
    }
    for (k, (net, _, row, y, x)) in pwm.iter().enumerate() {
        let from = (22.5 + 0.51 * k as f64, *row);
        let hit = [In2Cu, In1Cu, BCu]
            .into_iter()
            .find_map(|l| try_maze(b, l, net, from, (*x, *y), SIG).map(|p| (l, p)));
        match hit {
            Some((l, mut p)) => {
                // A sub-land final jog only makes an acute junction inside the via.
                let n = p.len();
                if n > 2 && (p[n - 1].x - p[n - 2].x).hypot(p[n - 1].y - p[n - 2].y) < 0.3 {
                    p.remove(n - 2);
                }
                eprintln!("pwm {net}: {l:?}");
                run(b, net, l, SIG, &p)
            }
            None => eprintln!("pwm {net}: no single-layer path"),
        }
    }
}

/// Fab-profile findings other than via-in-pad. vcad's DRC at the pinned revision does not see
/// clearance to pads that have no net, and nothing else here watches acute junctions.
fn dfm_faults(b: &Pcb) -> usize {
    let r = vcad_ecad_pcb::dfm::check_dfm(b, vcad_ecad_pcb::dfm::PcbFabProfile::Generic4Layer, None).unwrap();
    let v = serde_json::to_value(&r).unwrap();
    v["rules"].as_array().unwrap().iter().filter(|r| r["passed"] == false && r["rule"] != "via_in_pad").map(|r| r["violations"].as_u64().unwrap() as usize).sum()
}

/// Count of hard copper faults; pre-routing steps must never raise it.
fn hard(b: &Pcb) -> usize {
    check_drc(b)
        .iter()
        .filter(|i| matches!(format!("{:?}", i.rule).as_str(), "Clearance" | "Short" | "HoleClearance" | "HoleToHole" | "SameNetBypass"))
        .count()
        + dfm_faults(b)
}

/// Legal via sites near `p`, nearest first, each with an F.Cu path back to `p`.
fn ring(p: Vec2, n: usize) -> Vec<(f64, f64)> {
    let mut c: Vec<(f64, f64)> = vec![];
    for ix in -20..=20 {
        for iy in -20..=20 {
            let (dx, dy) = (0.25 * ix as f64, 0.25 * iy as f64);
            if dx.hypot(dy) >= 0.8 {
                c.push((p.x + dx, p.y + dy));
            }
        }
    }
    c.sort_by(|a, z| (a.0 - p.x).hypot(a.1 - p.y).total_cmp(&(z.0 - p.x).hypot(z.1 - p.y)));
    c.truncate(n);
    c
}

/// Add a via at `c` with an F.Cu escape from pad `p`; false (and no change) if illegal.
fn escape(b: &mut Pcb, net: &str, p: Vec2, c: (f64, f64), base: usize) -> bool {
    let (nt, nv) = (b.traces.len(), b.vias.len());
    via(b, net, c.0, c.1, 0.55, 0.25);
    if std::env::var("TORC_DBG").is_ok() {
        eprintln!("  esc {net} {c:?}: via_ok {} maze {}", hard(b) == base, try_maze(b, FCu, net, (p.x, p.y), c, SIG).is_some());
    }
    if hard(b) == base {
        if let Some(path) = try_maze(b, FCu, net, (p.x, p.y), c, SIG) {
            run(b, net, FCu, SIG, &path);
            if hard(b) == base {
                return true;
            }
        }
    }
    b.traces.truncate(nt);
    b.vias.truncate(nv);
    false
}

/// Join the driver's lone pad of `net` to the rest of the net: an F.Cu escape to a via
/// (unless the pad already has one), one inner- or rear-layer run, and either an existing
/// via or pad on that layer or a second via beside a front-side pad.
fn patch_open(b: &mut Pcb, net: &str) -> bool {
    let isl = vcad_ecad_pcb::drc::net_copper_islands(b, net);
    if isl.len() < 2 {
        return false;
    }
    let single = |u2: bool| isl.iter().find(|i| i.pads.len() == 1 && (i.pads[0].reference == "U2") == u2);
    let Some(lone) = single(true).or_else(|| single(false)) else {
        return false;
    };
    let pad = lone.pads[0].position;
    let all = [FCu, In1Cu, In2Cu, BCu];
    let mut targets: Vec<(Vec2, Vec<PcbLayer>)> = isl
        .iter()
        .filter(|i| !std::ptr::eq(*i, lone))
        .flat_map(|i| {
            i.vias
                .iter()
                .map(|v| (v.position, all.to_vec()))
                .chain(i.pads.iter().map(|p| (p.position, p.layers.clone())))
        })
        .collect();
    targets.sort_by(|p, q| (p.0.x - pad.x).hypot(p.0.y - pad.y).total_cmp(&(q.0.x - pad.x).hypot(q.0.y - pad.y)));
    let base = hard(b);
    let own: Vec<(f64, f64)> = lone.vias.iter().map(|v| (v.position.x, v.position.y)).collect();
    let starts = if own.is_empty() { ring(pad, 120) } else { own.clone() };
    for c in starts {
        let (nt, nv) = (b.traces.len(), b.vias.len());
        if own.is_empty() && !escape(b, net, pad, c, base) {
            continue;
        }
        // Direct: an existing via or a pad on the run layer.
        for l in [In2Cu, In1Cu, BCu] {
            for (t, _) in targets.iter().filter(|t| t.1.contains(&l)) {
                let n = b.traces.len();
                if let Some(p) = try_maze(b, l, net, c, (t.x, t.y), SIG) {
                    run(b, net, l, SIG, &p);
                    if hard(b) == base {
                        eprintln!("patched {net}: {l:?} to ({:.2}, {:.2})", t.x, t.y);
                        return true;
                    }
                    b.traces.truncate(n);
                }
            }
        }
        // Two vias: land beside a front-side pad.
        for (t, _) in targets.iter().filter(|t| !t.1.contains(&BCu)) {
            for c2 in ring(*t, 60) {
                let (nt2, nv2) = (b.traces.len(), b.vias.len());
                if !escape(b, net, *t, c2, base) {
                    continue;
                }
                if std::env::var("TORC_DBG").is_ok() {
                    eprintln!("  {net}: landing ({:.2},{:.2}) for pad ({:.2},{:.2}) ok; from {c:?}", c2.0, c2.1, t.x, t.y);
                }
                for l in [In2Cu, In1Cu, BCu] {
                    let n = b.traces.len();
                    if let Some(p) = try_maze(b, l, net, c, c2, SIG) {
                        run(b, net, l, SIG, &p);
                        if hard(b) == base {
                            eprintln!("patched {net}: {l:?} to new via ({:.2}, {:.2})", c2.0, c2.1);
                            return true;
                        }
                        b.traces.truncate(n);
                    }
                }
                b.traces.truncate(nt2);
                b.vias.truncate(nv2);
            }
        }
        b.traces.truncate(nt);
        b.vias.truncate(nv);
    }
    false
}

/// Remove zero-length segments and segments with an end that touches no pad, via or other
/// copper of its net (what KiCad reports as a dangling track). Repeats until stable.
fn prune_open_ends(b: &mut Pcb) -> usize {
    let pads = rects(b, None);
    let before = b.traces.len();
    b.traces.retain(|t| (t.start.x - t.end.x).hypot(t.start.y - t.end.y) > 1e-6);
    loop {
        let seg = |p: Vec2, s: Vec2, e: Vec2| {
            let l2 = (e.x - s.x).powi(2) + (e.y - s.y).powi(2);
            let u = (((p.x - s.x) * (e.x - s.x) + (p.y - s.y) * (e.y - s.y)) / l2).clamp(0., 1.);
            (p.x - s.x - (e.x - s.x) * u).hypot(p.y - s.y - (e.y - s.y) * u)
        };
        let open: Vec<usize> = (0..b.traces.len())
            .filter(|&i| {
                let t = &b.traces[i];
                [t.start, t.end].into_iter().any(|p| {
                    let pad = pads.iter().any(|r| {
                        r.net.as_deref() == Some(t.net.as_str())
                            && (r.thru || r.front == (t.layer == FCu) && matches!(t.layer, FCu | BCu))
                            && (p.x - r.c.x).abs() <= r.hw + t.width / 2.
                            && (p.y - r.c.y).abs() <= r.hh + t.width / 2.
                    });
                    let via = b.vias.iter().any(|v| v.net == t.net && (p.x - v.position.x).hypot(p.y - v.position.y) <= v.diameter / 2. + t.width / 2.);
                    let other = b.traces.iter().enumerate().any(|(j, o)| j != i && o.net == t.net && o.layer == t.layer && seg(p, o.start, o.end) <= (o.width + t.width) / 2. - 1e-6);
                    !(pad || via || other)
                })
            })
            .collect();
        // A body can still join a pad its end overshoots: only drop what leaves every net whole.
        let opens = |b: &Pcb| check_drc(b).iter().filter(|i| format!("{:?}", i.rule) == "UnconnectedNet").count();
        let base = opens(b);
        let mut dropped = false;
        for i in open.into_iter().rev() {
            let t = b.traces.remove(i);
            if opens(b) > base {
                b.traces.insert(i, t);
            } else {
                dropped = true;
            }
        }
        if !dropped {
            break;
        }
    }
    before - b.traces.len()
}

/// What `prune_open_ends` had to keep: a segment whose body, not its end, makes the joint.
/// Pull each such end onto the nearest same-net via, pad or trace end that the body touches,
/// so the joint is a shared point that any tool agrees on. Returns how many ends moved.
fn snap_open_ends(b: &mut Pcb) -> usize {
    let pads = rects(b, None);
    let d = |a: Vec2, z: Vec2| (a.x - z.x).hypot(a.y - z.y);
    let seg = |p: Vec2, s: Vec2, e: Vec2| {
        let l2 = (e.x - s.x).powi(2) + (e.y - s.y).powi(2);
        let u = (((p.x - s.x) * (e.x - s.x) + (p.y - s.y) * (e.y - s.y)) / l2).clamp(0., 1.);
        (p.x - s.x - (e.x - s.x) * u).hypot(p.y - s.y - (e.y - s.y) * u)
    };
    let mut moved = 0;
    for i in 0..b.traces.len() {
        for end in 0..2 {
            let t = b.traces[i].clone();
            let (p, q) = if end == 0 { (t.start, t.end) } else { (t.end, t.start) };
            // (point, reach from the point to this segment's centreline, strict reach for the end)
            let mut c: Vec<(Vec2, f64, f64)> = Vec::new();
            for v in b.vias.iter().filter(|v| v.net == t.net) {
                c.push((v.position, v.diameter / 2. + t.width / 2., v.diameter / 2. + t.width / 2.));
            }
            for r in pads.iter().filter(|r| r.net.as_deref() == Some(t.net.as_str()) && (r.thru || r.front == (t.layer == FCu) && matches!(t.layer, FCu | BCu))) {
                c.push((r.c, r.hw.min(r.hh) + t.width / 2., r.hw.max(r.hh) + t.width / 2.));
            }
            for (j, o) in b.traces.iter().enumerate() {
                if j != i && o.net == t.net && o.layer == t.layer {
                    c.push((o.start, (o.width + t.width) / 2., o.width / 2.));
                    c.push((o.end, (o.width + t.width) / 2., o.width / 2.));
                    // An end resting inside another trace's body is already a joint.
                    if seg(p, o.start, o.end) <= (o.width + t.width) / 2. - 1e-6 {
                        c.push((p, 0., 1.));
                    }
                }
            }
            if c.iter().any(|x| d(x.0, p) <= x.2) {
                continue;
            }
            let near = c.iter().filter(|x| seg(x.0, p, q) <= x.1 && d(x.0, q) > 1e-6).min_by(|x, y| d(x.0, p).total_cmp(&d(y.0, p)));
            if let Some(x) = near {
                // A short tail onto another trace's end would leave a sharp elbow: carry that
                // trace to this segment's far end and drop the tail instead.
                let x = *x;
                let tail = d(x.0, q) < 0.5;
                let owner = b.traces.iter().position(|o| o.net == t.net && o.layer == t.layer && !(d(o.start, t.start) < 1e-9 && d(o.end, t.end) < 1e-9) && (d(o.start, x.0) < 1e-9 || d(o.end, x.0) < 1e-9));
                if let (true, Some(j)) = (tail, owner) {
                    if d(b.traces[j].start, x.0) < 1e-9 {
                        b.traces[j].start = q;
                    } else {
                        b.traces[j].end = q;
                    }
                    b.traces[i].start = q;
                    b.traces[i].end = q;
                    moved += 1;
                    break;
                }
                if end == 0 {
                    b.traces[i].start = x.0;
                } else {
                    b.traces[i].end = x.0;
                }
                moved += 1;
            }
        }
    }
    b.traces.retain(|t| (t.start.x - t.end.x).hypot(t.start.y - t.end.y) > 1e-6);
    moved
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    if args[0] == "base" {
        print!("{}", base(&input));
        return Ok(());
    }
    let base_loon = std::fs::read_to_string(&args[1])?;
    let mut doc: Value = serde_json::from_str(&std::fs::read_to_string(&args[2])?)?;
    let mut b: Pcb = serde_json::from_value(doc["pcb"].take())?;
    let old: Pcb =
        serde_json::from_value(serde_json::from_str::<Value>(&input)?["nodes"]["1"]["op"]["board"].take())?;
    assert!(b.traces.is_empty() && b.vias.is_empty());
    assert_eq!((old.traces.len(), old.vias.len()), (690, 150));
    finish_rules(&mut b);
    courtyard_rects(&mut b);

    // 1. Carry A2.0 copper. Thin phase and source copper was only ever the old pickoffs.
    let thin_only = ["U", "V", "W", "SA", "SB", "SC"];
    let extra = std::env::var("TORC_RIP").unwrap_or_default();
    let rip: Vec<&str> = RIP.iter().copied().chain(extra.split(',')).collect();
    b.traces = old
        .traces
        .iter()
        .filter(|t| !rip.contains(&t.net.as_str()))
        .filter(|t| !(thin_only.contains(&t.net.as_str()) && t.width < 0.7))
        .cloned()
        .collect();
    b.vias = old
        .vias
        .iter()
        .filter(|v| !rip.contains(&v.net.as_str()) && !thin_only.contains(&v.net.as_str()))
        .cloned()
        .collect();
    let carried = (b.traces.len(), b.vias.len());

    // 2. Drop carried copper that the moved or changed footprints now collide with.
    let moved: Vec<&str> = PLACE
        .iter()
        .map(|p| p.0)
        .chain(SHUNT.iter().map(|s| s.0))
        .collect();
    let pads = rects(&b, Some(&moved));
    let clr = b.rules.default_rules.clearance;
    let hits = |net: &str, a: Vec2, z: Vec2, half: f64, layer: Option<PcbLayer>| {
        pads.iter().any(|r| {
            let same_layer = match layer {
                None => true,
                Some(l) => r.thru || (r.front && l == FCu) || (!r.front && l == BCu),
            };
            same_layer && r.net.as_deref() != Some(net) && seg_rect(a, z, r) < half + clr - 1e-9
        })
    };
    let before = (b.traces.len(), b.vias.len());
    b.traces
        .retain(|t| !hits(&t.net, t.start, t.end, t.width / 2., Some(t.layer)));
    b.vias
        .retain(|v| !hits(&v.net, v.position, v.position, v.diameter / 2., None));
    eprintln!(
        "carried {carried:?} of (690, 150); pad collisions removed ({}, {})",
        before.0 - b.traces.len(),
        before.1 - b.vias.len()
    );
    edit_carried(&mut b);
    loop {
        let a = prune_spur_copper(&mut b);
        let d = prune_dangling_copper(&mut b);
        if a == (0, 0) && d == (0, 0) {
            break;
        }
        eprintln!("pruned spurs {a:?}, dangling {d:?}");
    }

    // 3. Hand-placed copper, then the router for whatever is still open.
    manual_copper(&mut b);
    for n in std::env::var("TORC_PRE").unwrap_or_else(|_| "DRV_CS,SCK,MOSI,MISO,nFAULT,IA,IB,IC,V3,ENABLE".into()).split(',') {
        for _ in 0..3 {
            if n.is_empty() || !patch_open(&mut b, n) {
                break;
            }
        }
    }
    let names: Vec<String> = b.nets.iter().map(|n| n.name.clone()).collect();
    let hard: Vec<_> = check_drc(&b)
        .into_iter()
        .filter(|i| !format!("{:?}", i.rule).contains("nconnected") && !format!("{:?}", i.rule).contains("NetIslands"))
        .collect();
    for i in hard.iter().take(40) {
        eprintln!("pre-route {:?} ({:.2}, {:.2}) {}", i.rule, i.position.x, i.position.y, i.message);
    }
    let islands = net_islands(&b, &names);
    let mut open: Vec<String> = names.iter().filter(|n| islands[*n] != 1).cloned().collect();
    open.sort();
    assert!(!open.iter().any(|n| n == "GND"), "GND must be closed by hand before the router runs");
    eprintln!("open before router ({}): {open:?}", open.len());
    if std::env::var("TORC_A21_NO_ROUTER").is_err() && hard.is_empty() && !open.is_empty() {
        let mut opts = RouteOptions {
            through_vias_only: true,
            effort: 1.0,
            negotiation_rounds: std::env::var("TORC_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(RouteOptions::default().negotiation_rounds),
            use_push_shove: std::env::var("TORC_NO_SHOVE").is_err(),
            priority_nets: std::env::var("TORC_PRIO").map(|v| v.split(',').map(str::to_owned).collect()).unwrap_or_default(),
            ..Default::default()
        };
        opts.pour_policy.enabled = false;
        opts.prestitch_planes = std::env::var("TORC_STITCH").is_ok();
        for pass in 0..4 {
            if open.is_empty() {
                break;
            }
            let r = route_all_with_opts(&b, b.rules.default_rules.trace_width, &open, &opts);
            eprintln!(
                "router pass {pass}: {} segments + {} vias, incomplete {:?}",
                r.traces.len(),
                r.vias.len(),
                r.unrouted_nets
            );
            let source = Some(CopperSource::Autoroute);
            for v in &r.vias {
                b.vias.push(v.to_board_via(&b, source));
            }
            b.traces.extend(r.traces.into_iter().map(|t| Trace {
                net: t.net,
                start: t.start,
                end: t.end,
                width: t.width,
                layer: t.layer,
                source,
            }));
            let islands = net_islands(&b, &names);
            open = names.iter().filter(|n| islands[*n] != 1).cloned().collect();
            if r.unrouted_nets.is_empty() || std::env::var("TORC_ONEPASS").is_ok() {
                break;
            }
            opts.priority_nets = open.clone();
        }
        for n in open.clone() {
            if !patch_open(&mut b, &n) {
                eprintln!("could not patch {n}");
            }
        }
    }
    // Two rear MOSI fragments that led to the old driver position; the new route crosses one.
    b.traces.retain(|t| !(t.net == "MOSI" && t.layer == BCu && (t.end.x - 31.8).abs() < 1e-6 && (t.end.y - 35.9).abs() < 1e-6));
    loop {
        let a = prune_spur_copper(&mut b);
        let d = prune_dangling_copper(&mut b);
        if a == (0, 0) && d == (0, 0) {
            break;
        }
        eprintln!("final prune: spurs {a:?}, dangling {d:?}");
    }
    eprintln!("open-ended segments removed: {}", prune_open_ends(&mut b));
    for i in vcad_ecad_pcb::drc::single_layer_vias(&b) {
        eprintln!("single-layer via: {} ({:.2}, {:.2}) {:?}", b.vias[i].net, b.vias[i].position.x, b.vias[i].position.y, b.vias[i].source);
    }
    loop {
        let mut s = vcad_ecad_pcb::drc::single_layer_vias(&b);
        if s.is_empty() {
            break;
        }
        s.sort_unstable_by(|a, z| z.cmp(a));
        for i in s {
            // Traces that met inside the via's land are joined at its centre instead.
            let v = b.vias.remove(i);
            let ends: Vec<(Vec2, PcbLayer, f64)> = b
                .traces
                .iter()
                .filter(|t| t.net == v.net)
                .flat_map(|t| [(t.start, t.layer, t.width), (t.end, t.layer, t.width)])
                .filter(|e| {
                    let d = (e.0.x - v.position.x).hypot(e.0.y - v.position.y);
                    let at = |p: Vec2, q: Vec2| (p.x - q.x).hypot(p.y - q.y) < 1e-9;
                    // Skip ends that an existing trace already carries to the centre.
                    let joined = b.traces.iter().any(|t| t.net == v.net && t.layer == e.1 && ((at(t.start, e.0) && at(t.end, v.position)) || (at(t.end, e.0) && at(t.start, v.position))));
                    d > 1e-9 && d <= v.diameter / 2. + e.2 / 2. && !joined
                })
                .collect();
            for (p, layer, width) in ends {
                b.traces.push(Trace { net: v.net.clone(), start: p, end: v.position, width, layer, source: Some(CopperSource::Manual) });
            }
        }
        let a = prune_spur_copper(&mut b);
        let d = prune_dangling_copper(&mut b);
        eprintln!("dropped single-layer vias, then spurs {a:?}, dangling {d:?}");
    }
    for n in &names {
        let isl = vcad_ecad_pcb::drc::net_copper_islands(&b, n);
        if isl.len() > 1 {
            for (k, i) in isl.iter().enumerate() {
                let p: Vec<String> = i.pads.iter().map(|p| format!("{}.{}({:.2},{:.2})", p.reference, p.number, p.position.x, p.position.y)).collect();
                eprintln!("island {n} #{k}: {} tr {} via {}", i.traces.len(), i.vias.len(), p.join(" "));
            }
        }
    }
    for (i, a) in b.vias.iter().enumerate() {
        for z in &b.vias[..i] {
            let gap = (a.position.x - z.position.x).hypot(a.position.y - z.position.y) - (a.drill + z.drill) / 2.;
            if gap < 0.5 {
                eprintln!("drill spacing {gap:.3}: {} ({:.2}, {:.2}) {:?} / {} ({:.2}, {:.2}) {:?}", a.net, a.position.x, a.position.y, a.source, z.net, z.position.x, z.position.y, z.source);
            }
        }
    }
    let issues = check_drc(&b);
    for i in issues.iter().take(40) {
        eprintln!("post {:?} ({:.2}, {:.2}) {}", i.rule, i.position.x, i.position.y, i.message);
    }
    eprintln!("open-ended segments removed after via cleanup: {}", prune_open_ends(&mut b));
    eprintln!("overshooting ends pulled onto their joint: {}", snap_open_ends(&mut b));
    eprintln!("fab-profile findings other than via-in-pad: {}", dfm_faults(&b));
    eprintln!(
        "{} segments, {} vias, {} DRC issues",
        b.traces.len(),
        b.vias.len(),
        issues.len()
    );
    if let Ok(path) = std::env::var("TORC_A21_PREVIEW") {
        let preview = serde_json::json!({"nodes":{"1":{"op":{"board":b}}}});
        std::fs::write(path, serde_json::to_vec(&preview)?)?;
    }
    let mut out = base_loon.trim_end().trim_end_matches(']').to_owned();
    out += "\n  ; A2.1 copper. Carried A2.0 segments first, then manual and router-derived additions.\n";
    for t in &b.traces {
        out += &format!(
            "  [EcadTrace {} {} {} {} {} \"{:?}\" \"{}\"]\n",
            n(t.start.x),
            n(t.start.y),
            n(t.end.x),
            n(t.end.y),
            t.width,
            t.layer,
            t.net
        );
    }
    for v in &b.vias {
        out += &format!(
            "  [EcadVia {} {} {} {} \"{}\"]\n",
            n(v.position.x),
            n(v.position.y),
            v.diameter,
            v.drill,
            v.net
        );
    }
    print!("{out}]\n");
    Ok(())
}

fn n(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}
