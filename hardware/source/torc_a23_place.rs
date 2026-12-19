//! A2.3 development tool: A2.1's copper with board connectors and a 2512 shunt land.
//! Not part of the rebuild; A23/torc.loon is the master because the router's output
//! differs between machines.
//!
//!   torc_a23_place base < A21/torc.loon > base.loon          placement and nets, no copper
//!   loon2vcad base.loon > base.json ; loon2vcad A21/torc.loon > a21.json
//!   torc_a23_place route base.loon base.json < a21.json > A23/torc.loon
#![allow(dead_code)]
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

/// (ref, footprint, value). Lands are from manufacturer drawings; see A23/a23.md.
const PARTS: [(&str, &str, &str); 4] = [
    ("J4", "Muni:A23_XT30_22PB_M", "XT30(2+2)PB-M"),
    ("J5", "Muni:A23_XT30_22PB_M_R", "XT30(2+2)PB-M"),
    ("J6", "Muni:A23_USB4105", "USB4105-GF-A"),
    ("J7", "Muni:A23_FTSH105", "FTSH-105-01-L-DV-K"),
];
/// Moved parts, mm. J6's origin is the board-edge reference of the USB4105 land.
const PLACE: [(&str, f64, f64); 12] = [
    ("J4", 20.0, 48.4),
    ("J5", 40.0, 48.4),
    ("J6", 30.0, 59.67),
    ("J7", 50.0, 42.0),
    ("U5", 17.2, 43.0),
    ("C25", 13.6, 43.0),
    ("C26", 17.2, 40.7),
    ("R13", 22.8, 53.3),
    ("R14", 37.2, 53.3),
    ("D2", 20.5, 54.4),
    ("D3", 30.0, 55.6),
    ("D4", 20.0, 51.4),
];
/// Connection edits: (net, old pin, new pins).
const CONN: [(&str, &str, &[&str]); 9] = [
    ("CC1", "J6.3", &["J6.4"]),
    ("CC2", "J6.9", &["J6.10"]),
    ("USB_DM", "J6.6", &["J6.5"]),
    ("USB_DM", "J6.8", &["J6.7"]),
    ("USB_DP", "J6.5", &["J6.6"]),
    ("USB_DP", "J6.7", &["J6.8"]),
    ("GND", "J6.12", &["J6.12", "J6.13", "J6.14", "J6.15", "J6.16"]),
    ("SWCLK", "J7.3", &["J7.4"]),
    ("NRST", "J7.4", &["J7.10"]),
];
/// The shunt lands stay as A2.1 drew them: a real 2512 land is 2.3 mm longer and does not fit
/// between the FET sources and the driver (tried; see A23/a23.md).
const SHUNT: [(&str, f64); 0] = [];
/// Nets whose A2.1 copper is discarded and rebuilt around the new parts.
const RIP: [&str; 10] = [
    "CAN_H", "CAN_L", "CC1", "CC2", "USB5", "OR5", "BUS5", "SWDIO", "SWCLK", "NRST",
];

fn base(a21: &str) -> String {
    let mut out = String::new();
    for line in a21.lines() {
        let t = line.trim_start();
        if t.starts_with("[EcadTrace") || t.starts_with("[EcadVia") || t == "]" || t.starts_with("; A2.1 copper") {
            continue;
        }
        let mut line = line.replace("torc Si A2.1  |  DRIVER AND SENSE STUDY ONLY.", "torc Si A2.3  |  CONNECTOR STUDY ONLY.");
        if t.starts_with("[EcadArt \"LOGO1\"") {
            line += "\n  [EcadArt \"ART1\" \"Muni:A23_silk_front\" 30 30 0]\n  [EcadArt \"ART2\" \"Muni:A23_silk_back\" 30 30 0]";
        }
        let f: Vec<&str> = t.split('"').collect();
        if t.starts_with("[EcadComponent") {
            if let Some((r, fp, val)) = PARTS.iter().find(|p| p.0 == f[1]) {
                line = format!("  [EcadComponent \"{r}\" \"{val}\" \"{fp}\"{}", f[6]);
            }
        }
        if t.starts_with("[EcadPlace") {
            if let Some((r, x, y)) = PLACE.iter().find(|p| p.0 == f[1]) {
                line = format!("  {}\"{r}\" {x} {y} 0]", f[0]);
            }
        }
        if t.starts_with("[EcadConn") {
            if let Some((net, _, new)) = CONN.iter().find(|c| c.0 == f[1] && c.1 == f[3]) {
                line = new.iter().map(|p| format!("  [EcadConn \"{net}\" \"{p}\"]")).collect::<Vec<_>>().join("\n");
            }
            if (f[1], f[3]) == ("GND", "J7.5") {
                line = ["J7.3", "J7.5", "J7.9"].iter().map(|p| format!("  [EcadConn \"GND\" \"{p}\"]")).collect::<Vec<_>>().join("\n");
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

use vcad_ecad_pcb::{router::maze::route_net_maze, RouteSession};

const SIG: f64 = 0.15;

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
/// The maze leaves a short hop from its grid to each exact end; fold it into the next segment
/// so that no acute junction is left at a via.
fn tidy(mut p: Vec<Vec2>) -> Vec<Vec2> {
    let d = |a: Vec2, z: Vec2| (a.x - z.x).hypot(a.y - z.y);
    while p.len() > 2 && d(p[p.len() - 2], p[p.len() - 1]) < 0.25 {
        p.remove(p.len() - 2);
    }
    while p.len() > 2 && d(p[0], p[1]) < 0.25 {
        p.remove(1);
    }
    p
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

fn zone(net: &str, layer: PcbLayer) -> vcad_ir::ecad::Zone {
    // Same pours as A2.2 (torc_a22.rs), so that GND and VBUS48 closure is judged with them.
    let outline: Vec<Vec2> = (0..120)
        .map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 120.;
            Vec2::new(30. + 29.2 * a.cos(), 30. + 29.2 * a.sin())
        })
        .collect();
    let hole: Vec<Vec2> = (0..48)
        .map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 48.;
            Vec2::new(30. + 5. * a.cos(), 30. + 5. * a.sin())
        })
        .collect();
    serde_json::from_value(serde_json::json!({
        "outline": outline, "holes": [hole], "net": net, "layer": layer, "clearance": 0.41, "minArea": 0.8,
        "fillType": "Solid", "thermalRelief": "Direct", "thermalGap": 0.3, "thermalSpokeWidth": 0.4, "priority": 0
    }))
    .unwrap()
}
fn poured(b: &Pcb) -> Pcb {
    let mut p = b.clone();
    p.zones = vec![zone("GND", In1Cu), zone("VBUS48", In2Cu)];
    p
}
fn pad_at(b: &Pcb, r: &str, n: &str) -> (Vec2, Option<String>) {
    let f = b.footprints.iter().find(|f| f.reference == r).unwrap();
    let p = f.pads.iter().find(|p| p.number == n).unwrap();
    (Vec2::new(f.position.x + p.position.x, f.position.y + p.position.y), p.net.clone())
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
    let old: Pcb = serde_json::from_value(serde_json::from_str::<Value>(&input)?["pcb"].take())?;
    assert!(b.traces.is_empty() && b.vias.is_empty());
    assert_eq!((old.traces.len(), old.vias.len()), (776, 148));
    finish_rules(&mut b);
    courtyard_rects(&mut b);

    // 1. Carry A2.1 copper except the nets that are rebuilt.
    b.traces = old.traces.iter().filter(|t| !RIP.contains(&t.net.as_str())).cloned().collect();
    b.vias = old.vias.iter().filter(|v| !RIP.contains(&v.net.as_str())).cloned().collect();
    let carried = (b.traces.len(), b.vias.len());

    // 2. Drop carried copper that the moved or changed footprints now collide with.
    let moved: Vec<&str> = PLACE.iter().map(|p| p.0).chain(SHUNT.iter().map(|s| s.0)).collect();
    let pads = rects(&b, Some(&moved));
    let clr = b.rules.default_rules.clearance;
    let hits = |net: &str, a: Vec2, z: Vec2, half: f64, layer: Option<PcbLayer>| {
        pads.iter().any(|r| {
            let same_layer = match layer {
                None => true,
                Some(l) => r.thru || (r.front && l == FCu) || (!r.front && l == BCu),
            };
            same_layer && r.net.as_deref() != Some(net) && seg_rect(a, z, r) < half + clr + 0.05
        })
    };
    b.traces.retain(|t| !hits(&t.net, t.start, t.end, t.width / 2., Some(t.layer)));
    b.vias.retain(|v| !hits(&v.net, v.position, v.position, v.diameter / 2., None));
    eprintln!("carried {carried:?} of (776, 148); after pad collisions ({}, {})", b.traces.len(), b.vias.len());

    // USB shell: the two outer ground pads join the rear shell tabs.
    for (p, s) in [("1", "13"), ("12", "14")] {
        let (a, z) = (pad_at(&b, "J6", p).0, pad_at(&b, "J6", s).0);
        tr(&mut b, "GND", FCu, 0.3, &[(a.x, a.y), (z.x, z.y)]);
    }
    // USB 2.0 pairs: D- (pads 5, 7) joins on the shell side of the pad row, D+ (6, 8) on the board side.
    for (net, a, z, dy) in [("USB_DM", "5", "7", 1.0), ("USB_DP", "6", "8", -1.0)] {
        let (p, q) = (pad_at(&b, "J6", a).0, pad_at(&b, "J6", z).0);
        tr(&mut b, net, FCu, SIG, &[(p.x, p.y), (p.x, p.y + dy), (q.x, q.y + dy), (q.x, q.y)]);
    }
    // TVS beside J4 on the rear.
    for (p, j) in [("1", "2"), ("2", "1")] {
        let (a, net) = pad_at(&b, "D4", p);
        let z = pad_at(&b, "J4", j);
        assert_eq!(net, z.1);
        tr(&mut b, &net.unwrap(), BCu, 1.0, &[(a.x, a.y), (z.0.x, z.0.y)]);
    }
    loop {
        let a = prune_spur_copper(&mut b);
        let d = prune_dangling_copper(&mut b);
        if a == (0, 0) && d == (0, 0) {
            break;
        }
        eprintln!("pruned spurs {a:?}, dangling {d:?}");
    }
    // D- leaves under the shell through a via and keeps A2.1's escape at the MCU; after the
    // prune, which would take both as dangling. The maze helper joins the two on the rear.
    let m = pad_at(&b, "J6", "6").0;
    let m = Vec2::new(29.76, m.y); // on the maze grid, so the rear run ends on the via centre
    tr(&mut b, "USB_DM", FCu, SIG, &[(m.x, m.y + 1.0), (m.x, 54.5)]);
    via(&mut b, "USB_DM", m.x, 54.5, 0.55, 0.25);
    tr(&mut b, "USB_DM", FCu, SIG, &[(26.52, 41.6), (25.56, 41.6)]);
    via(&mut b, "USB_DM", 25.56, 41.6, 0.55, 0.2);
    // D+ leaves on the board side between the two power ports and meets A2.1's via at the MCU.
    tr(&mut b, "USB_DP", FCu, SIG, &[(30.74, m.y - 1.0), (30.74, 50.3)]);
    via(&mut b, "USB_DP", 30.74, 50.3, 0.55, 0.25);
    b.traces.retain(|t| !(t.net == "USB_DP" && t.layer == BCu));
    if !b.vias.iter().any(|v| v.net == "USB_DP" && (v.position.x - 24.61).abs() < 0.01) {
        tr(&mut b, "USB_DP", FCu, SIG, &[(26.52, 42.1), (24.6, 42.1)]);
        via(&mut b, "USB_DP", 24.6, 42.1, 0.55, 0.2);
    }
    if let Some(p) = try_maze(&b, BCu, "USB_DP", (24.6, 42.1), (30.74, 50.3), SIG) {
        run(&mut b, "USB_DP", BCu, SIG, &tidy(p));
    } else {
        eprintln!("USB_DP: no rear path");
    }
    if let Some(p) = try_maze(&b, BCu, "USB_DM", (25.56, 41.6), (m.x, 54.5), SIG) {
        run(&mut b, "USB_DM", BCu, SIG, &tidy(p));
    } else {
        eprintln!("USB_DM: no rear path");
    }
    for i in check_drc(&b).iter().filter(|i| matches!(format!("{:?}", i.rule).as_str(), "Clearance" | "Short" | "HoleClearance" | "HoleToHole" | "SameNetBypass")).take(40) {
        eprintln!("pre-route {:?} ({:.2}, {:.2}) {}", i.rule, i.position.x, i.position.y, i.message);
    }

    {
        let r = vcad_ecad_pcb::dfm::check_dfm(&b, vcad_ecad_pcb::dfm::PcbFabProfile::Generic4Layer, None).unwrap();
        let v = serde_json::to_value(&r).unwrap();
        for r in v["rules"].as_array().unwrap().iter().filter(|r| r["passed"] == false && r["rule"] != "via_in_pad") {
            eprintln!("pre-route fab finding: {}", serde_json::to_string(r).unwrap().chars().take(600).collect::<String>());
        }
    }
    // 4. Ground and bus pads of moved surface-mount parts drop to their pour through a via.
    let base = hard(&b);
    for net in ["GND", "VBUS48"] {
        let isl = vcad_ecad_pcb::drc::net_copper_islands(&poured(&b), net);
        let main = isl.iter().map(|i| i.pads.len()).max().unwrap();
        for i in isl.iter().filter(|i| i.pads.len() < main && i.vias.is_empty()) {
            let p = &i.pads[0];
            let ok = ring(p.position, 160).into_iter().any(|c| escape(&mut b, net, p.position, c, base));
            eprintln!("{net} {}.{} ({:.2}, {:.2}): via {}", p.reference, p.number, p.position.x, p.position.y, if ok { "added" } else { "NOT PLACED" });
        }
    }

    // 5. The router closes the rebuilt nets.
    let names: Vec<String> = b.nets.iter().map(|n| n.name.clone()).collect();
    let islands = net_islands(&poured(&b), &names);
    let mut open: Vec<String> = names.iter().filter(|n| islands[*n] != 1).cloned().collect();
    open.sort();
    eprintln!("open before router ({}): {open:?}", open.len());
    assert!(!open.iter().any(|n| n == "GND" || n == "VBUS48"), "pour nets must be closed before the router runs");
    if std::env::var("TORC_NO_ROUTER").is_err() && hard(&b) == 0 && !open.is_empty() {
        let mut opts = RouteOptions {
            through_vias_only: true,
            effort: 1.0,
            use_push_shove: std::env::var("TORC_NO_SHOVE").is_err(),
            ..Default::default()
        };
        opts.pour_policy.enabled = false;
        for pass in 0..4 {
            if open.is_empty() {
                break;
            }
            let r = route_all_with_opts(&b, b.rules.default_rules.trace_width, &open, &opts);
            eprintln!("router pass {pass}: {} segments + {} vias, incomplete {:?}", r.traces.len(), r.vias.len(), r.unrouted_nets);
            let source = Some(CopperSource::Autoroute);
            for v in &r.vias {
                b.vias.push(v.to_board_via(&b, source));
            }
            b.traces.extend(r.traces.into_iter().map(|t| Trace { net: t.net, start: t.start, end: t.end, width: t.width, layer: t.layer, source }));
            let islands = net_islands(&poured(&b), &names);
            open = names.iter().filter(|n| islands[*n] != 1).cloned().collect();
            if r.unrouted_nets.is_empty() {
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
    loop {
        let a = prune_spur_copper(&mut b);
        let d = prune_dangling_copper(&mut b);
        if a == (0, 0) && d == (0, 0) {
            break;
        }
        eprintln!("final prune: spurs {a:?}, dangling {d:?}");
    }
    eprintln!("open-ended segments removed: {}", prune_open_ends(&mut b));
    eprintln!("overshooting ends pulled onto their joint: {}", snap_open_ends(&mut b));
    let p = poured(&b);
    let issues = check_drc(&p);
    for i in issues.iter().take(40) {
        eprintln!("post {:?} ({:.2}, {:.2}) {}", i.rule, i.position.x, i.position.y, i.message);
    }
    let islands = net_islands(&p, &names);
    eprintln!("still open: {:?}", names.iter().filter(|n| islands[*n] != 1).collect::<Vec<_>>());
    eprintln!("fab-profile findings other than via-in-pad: {}", dfm_faults(&b));
    eprintln!("{} segments, {} vias, {} DRC issues with pours", b.traces.len(), b.vias.len(), issues.len());
    if let Ok(path) = std::env::var("TORC_PREVIEW") {
        std::fs::write(path, serde_json::to_vec(&serde_json::json!({"nodes":{"1":{"op":{"board":p}}}}))?)?;
    }
    let mut out = base_loon.trim_end().trim_end_matches(']').to_owned();
    out += "\n  ; A2.3 copper. Carried A2.1 segments first, then manual and router-derived additions.\n";
    for t in &b.traces {
        out += &format!("  [EcadTrace {} {} {} {} {} \"{:?}\" \"{}\"]\n", n(t.start.x), n(t.start.y), n(t.end.x), n(t.end.y), t.width, t.layer, t.net);
    }
    for v in &b.vias {
        out += &format!("  [EcadVia {} {} {} {} \"{}\"]\n", n(v.position.x), n(v.position.y), v.diameter, v.drill, v.net);
    }
    print!("{out}]\n");
    Ok(())
}

fn n(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}
