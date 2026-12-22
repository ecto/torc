//! torc A2.5 copper (from torc_a24_route.rs). Power stage and bus by hand, re-aimed at A2.5's sockets and
//! XT30PW ports; the driver, MCU and encoder legs of A2.4 are dropped (the encoder moved to the front, under
//! A2.4's phase-A fan) and left to the router.
//! Was: torc A2.4 copper. Reads the placed board (loon2vcad output of A24/place.loon, no copper),
//! lays the power stage and bus by hand, lets the vcad router close the signal nets, and prints
//! the Loon source with copper appended. Study candidate only: do not fabricate or power.
//!
//! Layers: F parts and local straps, In1 ground plane, In2 switched bus (VM) pour with the chain
//! bus and phase strips cut into it, B phase strips and the chain bus again.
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

/// A2.5 moved the gate driver 1.5 mm west (U2 24.25 -> 22.75) to open a channel beside the encoder. A2.4's hand
/// legs are kept and moved with it: any point inside the driver's box shifts, except the chain bus, which keeps clear of J4.
fn sh(net: &str, p: (f64, f64)) -> (f64, f64) {
    // Full shift above y 27.4, none below 26.3 (the shunt pads end at 26.2), linear between. The shift depends only
    // on y, so at any height the order of tracks is kept. The chain bus moves 1.2 mm, which keeps 0.15 from J4's pad.
    if (["SNC", "SPC", "GLC", "W", "GHC", "SNB", "SPB", "GHB", "V", "GLB"].contains(&net) && p.1 < 28.2) || ["DVDD", "VGLS"].contains(&net) {
        return p; // phase C legs are drawn for A2.5 below
    }
    if (["SNA", "SPA", "GLA", "U", "GHA", "VCP"].contains(&net) && p.0 >= 25.6) || (net == "VM" && (25.6..=29.0).contains(&p.0) && (31.5..=32.6).contains(&p.1)) {
        return p; // phase A legs are drawn for A2.5 below
    }
    if !(16.0..=28.3).contains(&p.0) || !(26.3..=39.4).contains(&p.1) {
        return p;
    }
    // Tapered at the bottom too, to nothing at 39.4 where the MCU legs land.
    let t = ((p.1 - 26.3) / 1.1).min(1.0).min((39.4 - p.1) / 3.4);
    let d = if net == "VBUS48" { 1.2 + 0.3 * ((p.1 - 31.0) / 2.0).clamp(0.0, 1.0) } else { 1.5 };
    (p.0 - d * t, p.1)
}
fn tr(b: &mut Pcb, net: &str, layer: PcbLayer, width: f64, pts: &[(f64, f64)]) {
    // Split into 0.1 mm pieces first so that the shift bends tracks smoothly, then merge collinear pieces back.
    let mut fine: Vec<(f64, f64)> = vec![pts[0]];
    for s in pts.windows(2) {
        let n = (((s[1].0 - s[0].0).hypot(s[1].1 - s[0].1)) / 0.1).ceil().max(1.0) as usize;
        for k in 1..=n {
            let u = k as f64 / n as f64;
            fine.push((s[0].0 + (s[1].0 - s[0].0) * u, s[0].1 + (s[1].1 - s[0].1) * u));
        }
    }
    let moved: Vec<(f64, f64)> = fine.iter().map(|p| sh(net, *p)).collect();
    let mut pts: Vec<(f64, f64)> = vec![moved[0]];
    for k in 1..moved.len() {
        if k + 1 < moved.len() {
            let (a, m, z) = (pts[pts.len() - 1], moved[k], moved[k + 1]);
            if ((m.0 - a.0) * (z.1 - a.1) - (m.1 - a.1) * (z.0 - a.0)).abs() < 1e-6 {
                continue;
            }
        }
        pts.push(moved[k]);
    }
    let pts = &pts[..];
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
    let (x, y) = sh(net, (x, y));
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
    drc_hard(b) + dfm_faults(b)
}

/// Copper faults alone. Hand legs are judged on these; an acute joint is a fab finding fixed afterwards.
fn drc_hard(b: &Pcb) -> usize {
    check_drc(b)
        .iter()
        .filter(|i| matches!(format!("{:?}", i.rule).as_str(), "Clearance" | "Short" | "HoleClearance" | "HoleToHole" | "SameNetBypass"))
        .count()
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
            Vec2::new(30. + 28.1 * a.cos(), 30. + 28.1 * a.sin())
        })
        .collect();
    let hole: Vec<Vec2> = (0..48)
        .map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 48.;
            // Cut flat at y 27.2 as in torc_a25_pour.rs, so the plane reaches the leg B shunt ground vias at y 25.7.
            Vec2::new(30. + 5. * a.cos(), (30. + 5. * a.sin()).max(27.2))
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
    p.zones = vec![zone("GND", In1Cu), zone("VM", In2Cu)];
    p
}
fn pad_at(b: &Pcb, r: &str, n: &str) -> (Vec2, Option<String>) {
    let f = b.footprints.iter().find(|f| f.reference == r).unwrap();
    let p = f.pads.iter().find(|p| p.number == n).unwrap();
    (Vec2::new(f.position.x + p.position.x, f.position.y + p.position.y), p.net.clone())
}


fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let base_loon = args.first().map(std::fs::read_to_string).transpose()?.unwrap_or_default();
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let mut doc: Value = serde_json::from_str(&input)?;
    let mut b: Pcb = serde_json::from_value(doc["pcb"].take())?;
    finish_rules(&mut b);
    courtyard_rects(&mut b);
    // TORC_RESUME: the input already carries copper from an earlier run; keep it and go on routing.
    let resume = std::env::var("TORC_RESUME").is_ok();
    if !b.traces.is_empty() && !resume {
        // Finish mode: the input is the routed Loon master. Nothing is routed; the board gets the
        // stackup and courtyards, is checked against its own netlist and the rules, and is written
        // as a document for the pour pass (torc_a24_pour.rs).
        for v in &mut b.vias {
            v.via_type = Some(ViaType::Through);
        }
        // The front is too full for designators: they go to the fab layers, and the silk carries function.
        for f in &mut b.footprints {
            f.properties.insert("ref_layer".into(), if f.front { "F.Fab" } else { "B.Fab" }.into());
        }
        let names: Vec<String> = b.nets.iter().map(|n| n.name.clone()).collect();
        for n in &names {
            let mut want: Vec<String> = doc["schematic"]["nets"][n].as_array().map(|a| a.iter().map(|v| v.as_str().unwrap().to_owned()).collect()).unwrap_or_default();
            let mut have: Vec<String> = b.footprints.iter().flat_map(|f| f.pads.iter().filter(|p| p.net.as_ref() == Some(n)).map(|p| format!("{}.{}", f.reference, p.number))).collect();
            want.sort();
            have.sort();
            assert_eq!(want, have, "{n}: schematic disagrees with pads");
        }
        let p = poured(&b);
        let issues = check_drc(&p);
        for i in &issues {
            eprintln!("{:?} ({:.2}, {:.2}) {}", i.rule, i.position.x, i.position.y, i.message);
        }
        let islands = net_islands(&p, &names);
        let open: Vec<&String> = names.iter().filter(|n| islands[*n] != 1).collect();
        let mut tight = 0;
        for (i, a) in b.vias.iter().enumerate() {
            for z in &b.vias[..i] {
                let gap = (a.position.x - z.position.x).hypot(a.position.y - z.position.y) - (a.drill + z.drill) / 2.;
                if gap < 0.5 - 1e-9 {
                    tight += 1;
                    eprintln!("drill spacing {gap:.3} mm at ({:.2}, {:.2})", a.position.x, a.position.y);
                }
            }
        }
        let on_plane = b.traces.iter().filter(|t| t.layer == In1Cu && t.net != "GND").count();
        eprintln!(
            "{} parts; {} nets; {} segments; {} vias; {} DRC issues with pours; split/absent: {:?}; drill pairs under 0.5 mm: {tight}; signal segments on the In1 ground plane: {on_plane}",
            b.footprints.len(),
            names.len(),
            b.traces.len(),
            b.vias.len(),
            issues.len(),
            open
        );
        // Not waived, counted: the MR60 body sits 0.30 mm from the high-side FET lands (place.txt), so
        // their courtyards overlap. Every other finding fails the board.
        let known = |m: &str| m.starts_with("courtyards of") && [""; 0].iter().any(|p| m.contains(p));
        let rest = issues.iter().filter(|i| !known(&i.message)).count();
        eprintln!("known courtyard overlaps (none allowed since J1 moved to the rear): {}; other DRC issues: {rest}", issues.len() - rest);
        if rest != 0 || !open.is_empty() || tight != 0 {
            return Err("not writing a failed board".into());
        }
        // Schematic pins for the KiCad export (one per numbered pad, named P and its number, all
        // passive: this gives netlist parity, it is not an ERC model).
        for c in doc["schematic"]["components"].as_array_mut().unwrap() {
            let r = c["ref"].as_str().unwrap().to_owned();
            let Some(f) = b.footprints.iter().find(|f| f.reference == r) else { continue };
            let mut seen = std::collections::BTreeSet::new();
            let pins: Vec<Value> = f.pads.iter().filter(|p| !p.number.is_empty() && seen.insert(p.number.clone()))
                .map(|p| serde_json::json!({"number": p.number, "name": format!("P{}", p.number), "pin_type": "Passive", "position": {"x": 0.0, "y": 0.0}})).collect();
            c["pins"] = Value::Array(pins);
        }
        doc["nodes"] = serde_json::json!({"1": {"name": "torc A2.5", "op": {"board": b}}});
        println!("{}", serde_json::to_string(&doc)?);
        return Ok(());
    }
    if !resume {
    let pv = |b: &mut Pcb, net: &str, pts: &[(f64, f64)]| {
        for p in pts {
            via(b, net, p.0, p.1, 0.6, 0.3);
        }
    };

    // Half bridges. Columns U 40, V 30, W 20.
    for (net, x, jx, s) in [("U", 40.0, 33.5, 1.0), ("V", 30.0, 30.0, -1.0), ("W", 20.0, 26.5, 1.0)] {
        // High-side sources to the low-side drain tab.
        tr(&mut b, net, FCu, 1.0, &[(x - 1.905, 15.85), (x + 0.635, 15.85)]);
        tr(&mut b, net, FCu, 2.6, &[(x - 0.635, 15.85), (x - 0.635, 18.4)]);
        // Tab vias carry the phase to In2 and B, which run under the high-side FET and neck to 2.0 mm
        // for J1's pin pair (3.0 mm pitch, 1.0 mm between phases).
        for vy in [18.3, 19.9] {
            pv(&mut b, net, &[(x - 1.8, vy), (x - 0.6, vy), (x + 0.6, vy), (x + 1.8, vy)]);
        }
        for l in [In2Cu, BCu] {
            if jx == x {
                tr(&mut b, net, l, 4.0, &[(x, 19.5), (x, 10.3)]);
                tr(&mut b, net, l, 2.0, &[(x, 10.3), (x, 6.0)]);
            } else {
                tr(&mut b, net, l, 4.0, &[(x, 19.5), (x, 9.3)]);
                // The dog-leg keeps the neck clear of the ground vias at (37, 10) and (22.95, 10.07).
                tr(&mut b, net, l, 2.0, &[(x, 9.3), (jx + 2.0 * (x - jx).signum(), 7.5), (jx, 7.5), (jx, 6.0)]);
            }
        }
        // Low-side sources to the shunt, shunt to the ground plane.
        let low = match net { "U" => "SA", "V" => "SB", _ => "SC" };
        tr(&mut b, low, FCu, 1.0, &[(x - 1.905, 22.6), (x + 0.635, 22.6)]);
        let px = x - 0.6 * s;
        tr(&mut b, low, FCu, 1.4, &[(px + 0.3 * s, 22.6), (px + 0.3 * s, 24.0)]);
        pv(&mut b, "GND", &[(px - 0.45, 25.7), (px + 0.45, 25.7)]);
    }
    // Switched bus on the front, along the high-side drains to the protection FET.
    // The bar is drawn through its vias so that each via sits on a vertex of it.
    tr(&mut b, "VM", FCu, 2.0, &[(20.0, 11.5), (23.3, 11.5), (24.15, 11.5), (25.0, 11.5), (25.85, 11.5), (26.7, 11.5), (33.3, 11.5), (34.15, 11.5), (35.0, 11.5), (35.85, 11.5), (36.7, 11.5), (45.8, 11.5)]);
    for gx in [25.0, 35.0] {
        pv(&mut b, "VM", &[(gx - 1.7, 11.5), (gx - 0.85, 11.5), (gx, 11.5), (gx + 0.85, 11.5), (gx + 1.7, 11.5)]);
    }
    pv(&mut b, "VM", &[(44.6, 9.6), (45.8, 9.6), (47.0, 9.6), (47.8, 10.8)]);
    // Protection pair, common source.
    tr(&mut b, "PSRC", FCu, 0.8, &[(43.895, 14.0), (46.435, 14.0)]);
    tr(&mut b, "PSRC", FCu, 0.8, &[(45.165, 16.55), (47.705, 16.55)]);
    for x in [45.165, 46.435] {
        tr(&mut b, "PSRC", FCu, 0.7, &[(x, 14.0), (x, 16.55)]);
    }
    // Chain bus: J4 to J5 on In2, over the In1 ground plane, with a branch to the input FET.
    // The corridor runs between the gate driver and the MCU so that neither loses its via field, and
    // clear of the encoder axis. In2 and B carry it in parallel over the same footprint.
    tr(&mut b, "VBUS48", In2Cu, 2.4, &[(13.23, 26.0), (14.3, 27.0), (17.3, 28.0), (17.7, 34.3), (20.6, 37.1)]);
    tr(&mut b, "VBUS48", In2Cu, 2.6, &[(38.2, 37.1), (42.5, 34.8), (45.7, 33.0), (46.77, 34.0)]);
    // B stops short of the middle on each leg. The gap is a gate: rear signals cross the strip there,
    // which otherwise walls the driver's logic pins in on the west and the CAN corner in on the east.
    tr(&mut b, "VBUS48", BCu, 2.4, &[(13.23, 26.0), (14.3, 27.0), (17.3, 28.0), (17.7, 34.3), (18.92, 35.48)]);
    tr(&mut b, "VBUS48", BCu, 2.6, &[(40.2, 36.03), (42.5, 34.8), (45.7, 33.0), (46.77, 34.0)]);
    // Between the two the rear is left open so that MCU-to-driver signals can cross, and In2 carries it
    // alone, necked to 2.2 mm: any wider and no through via fits between the driver and the MCU.
    tr(&mut b, "VBUS48", In2Cu, 2.2, &[(20.6, 37.1), (38.2, 37.1)]);
    pv(&mut b, "VBUS48", &[(17.9, 35.25), (18.75, 35.15), (18.45, 36.0), (40.7, 36.15), (41.55, 36.0), (41.15, 36.95)]);
    tr(&mut b, "VBUS48", In2Cu, 2.6, &[(42.4, 34.8), (42.4, 27.0), (45.2, 23.0), (45.8, 21.0)]);
    tr(&mut b, "VBUS48", In2Cu, 2.6, &[(44.6, 20.0), (47.0, 20.0)]);
    for vy in [19.2, 20.8] {
        pv(&mut b, "VBUS48", &[(44.6, vy), (45.8, vy), (47.0, vy)]);
    }

    // Driver outputs by hand: gates 0.3 mm, phase sense and Kelvin pairs 0.2 mm.
    // Phase C (W) sits beside the driver and stays on the front.
    // A2.5: the driver pins moved 1.5 mm west. Every leg leaves its pin at 45 degrees and the run east never shrinks from
    // left to right, so neighbours at 0.5 pitch keep 0.354 centre spacing and never close in.
    tr(&mut b, "SNC", FCu, 0.2, &[(20.5, 28.03), (20.5, 27.6), (21.35, 26.75), (21.35, 25.7)]);
    tr(&mut b, "SPC", FCu, 0.2, &[(21.0, 28.03), (21.0, 27.6), (22.3, 26.3), (22.3, 24.4), (21.75, 24.0), (21.35, 24.0)]);
    tr(&mut b, "GLC", FCu, 0.2, &[(21.5, 28.03), (21.5, 27.6), (22.9, 26.2), (22.9, 23.3), (22.3, 22.7), (21.905, 22.6)]);
    tr(&mut b, "W", FCu, 0.2, &[(22.0, 28.03), (22.0, 27.6), (23.4, 26.2), (23.4, 21.3), (22.4, 20.3)]);
    tr(&mut b, "GHC", FCu, 0.2, &[(22.5, 28.03), (22.5, 27.6), (23.9, 26.2), (23.9, 16.9), (22.9, 15.95), (21.905, 15.85)]);
    // Phase B (V): Kelvin pair on the front; gates and sense drop through vias beside the driver.
    // A2.5: phase B legs, same 45 degree rule. Their layer-change vias sit at the end of each diagonal.
    tr(&mut b, "GHB", FCu, 0.2, &[(23.0, 28.03), (23.0, 27.6), (24.45, 26.15), (24.45, 25.5)]);
    tr(&mut b, "V", FCu, 0.2, &[(23.5, 28.03), (23.5, 27.6), (25.25, 25.85), (25.25, 25.3)]);
    tr(&mut b, "GLB", FCu, 0.2, &[(24.0, 28.03), (24.0, 27.6), (26.05, 25.55), (26.25, 25.1)]);
    tr(&mut b, "SPB", FCu, 0.2, &[(24.5, 28.03), (24.5, 27.6), (27.7, 24.4), (28.25, 24.0), (28.65, 24.0)]);
    tr(&mut b, "SNB", FCu, 0.2, &[(25.0, 28.03), (25.0, 27.6), (26.9, 25.7), (28.65, 25.7)]);
    for (net, x, y) in [("GHB", 24.45, 25.5), ("V", 25.25, 25.3), ("GLB", 26.25, 25.1), ("GLB", 31.905, 22.6), ("GHB", 32.75, 15.85)] {
        via(&mut b, net, x, y, 0.55, 0.25);
    }
    tr(&mut b, "V", In2Cu, 0.2, &[(25.25, 25.3), (27.6, 21.4), (28.6, 20.0)]);
    tr(&mut b, "GLB", BCu, 0.3, &[(26.25, 25.1), (27.6, 24.0), (30.5, 24.0), (31.905, 22.6)]);
    tr(&mut b, "GHB", BCu, 0.3, &[(24.45, 25.5), (24.45, 26.4), (27.0, 26.4), (28.5, 24.9), (31.6, 24.9), (32.8, 23.7), (32.8, 16.4), (32.75, 15.85)]);
    tr(&mut b, "GHB", FCu, 0.3, &[(32.75, 15.85), (31.905, 15.85)]);
    // Phase A (U), A2.5: the driver's east pins drop to two staggered via columns in the 2 mm channel the driver shift
    // opened (U2 pads end at 26.1, encoder pads start at 28.18), then run on the rear under the encoder at 45 degrees
    // to A2.4's rows and on to the FETs as before.
    for (net, w, py, vx, vy) in [("SNA", 0.2_f64, 28.75, 26.75, 28.35), ("SPA", 0.2, 29.25, 27.55, 29.05), ("GLA", 0.3, 29.75, 26.75, 29.7), ("U", 0.2, 30.25, 27.55, 30.45), ("GHA", 0.3, 30.75, 26.75, 30.75)] {
        tr(&mut b, net, FCu, if net == "U" { 0.15 } else { w.min(0.2) }, &(if net == "U" { vec![(25.72, py), (27.35, py), (vx, vy)] } else { vec![(25.72, py), (vx, vy)] }));
        via(&mut b, net, vx, vy, 0.55, 0.25);
    }
    // Escape only: the rear runs clear the encoder and stop at x 34.5; the router finishes each net to its FET.
    tr(&mut b, "SNA", BCu, 0.2, &[(26.75, 28.35), (28.5, 26.6), (41.2, 26.6), (41.2, 25.7)]);
    tr(&mut b, "SPA", BCu, 0.2, &[(27.55, 29.05), (29.55, 27.05), (41.95, 27.05), (41.95, 24.45), (41.5, 24.0), (41.2, 24.0)]);
    tr(&mut b, "GLA", BCu, 0.3, &[(26.75, 29.7), (28.35, 29.7), (30.55, 27.5), (42.5, 27.5), (42.5, 23.2), (41.905, 22.6)]);
    tr(&mut b, "U", BCu, 0.2, &[(27.55, 30.45), (28.5, 30.45), (31.0, 27.95), (42.95, 27.95), (42.95, 21.2), (41.8, 19.9)]);
    tr(&mut b, "GHA", BCu, 0.3, &[(26.75, 30.75), (27.2, 31.2), (29.25, 31.2), (32.05, 28.4), (43.4, 28.4), (43.4, 16.5), (42.75, 15.85)]);
    tr(&mut b, "GHA", FCu, 0.3, &[(42.75, 15.85), (41.905, 15.85)]);
    for (net, x, y) in [("SNA", 41.2, 25.7), ("SPA", 41.2, 24.0), ("GLA", 41.905, 22.6), ("GHA", 42.75, 15.85)] {
        via(&mut b, net, x, y, 0.55, 0.25);
    }
    // Phase A (U): A2.4 fanned it east across the encoder, which now sits on the front there; left to the router.
    // Driver logic side. The chain bus keeps through vias out of its own footprint, so the via
    // sites for everything that must change layer here are placed by hand, beside the driver.
    let s = 0.15;
    for (net, y, vy) in [("IC", 28.75, 28.1), ("IB", 29.25, 28.85), ("IA", 29.75, 29.6), ("nFAULT", 31.25, 31.1), ("MISO", 31.75, 31.85), ("MOSI", 32.25, 32.6), ("SCK", 32.75, 33.35)] {
        tr(&mut b, net, FCu, s, &[(21.28, y), (if net == "IC" { 20.8 } else { 20.7 }, y), (20.15, vy)]);
        via(&mut b, net, 20.15, vy, 0.55, 0.25);
    }
    tr(&mut b, "DRV_CS", FCu, s, &[(21.28, 33.25), (20.85, 33.3), (20.6, 34.05)]);
    via(&mut b, "DRV_CS", 20.6, 34.05, 0.55, 0.25);
    tr(&mut b, "DRV_CS", FCu, s, &[(20.6, 34.05), (20.0, 34.05), (19.5, 33.8)]);
    tr(&mut b, "nFAULT", FCu, s, &[(20.15, 31.1), (19.3, 31.0)]);
    tr(&mut b, "MISO", FCu, s, &[(20.15, 31.85), (19.7, 32.2), (19.3, 32.3)]);
    tr(&mut b, "V3", FCu, 0.2, &[(21.28, 30.25), (17.6, 30.25)]);
    tr(&mut b, "V3", FCu, 0.25, &[(17.6, 28.4), (17.6, 33.6)]);
    tr(&mut b, "GND", FCu, 0.2, &[(21.28, 30.75), (22.5, 30.75)]);
    tr(&mut b, "GND", FCu, 0.2, &[(26.0, 33.97), (26.0, 32.8)]);
    tr(&mut b, "ENABLE", FCu, 0.2, &[(22.0, 33.97), (22.0, 34.6), (17.0, 34.6)]);
    tr(&mut b, "ENABLE", FCu, 0.2, &[(22.0, 34.6), (21.4, 35.25)]);
    via(&mut b, "ENABLE", 21.4, 35.25, 0.55, 0.25);
    // PWM: high sides stay on the front and nest into the MCU; low sides hop under them on the rear.
    for (net, x, vx, ex, ey) in [("AL", 23.0, 23.0, 25.55, 41.4), ("BL", 24.0, 24.1, 24.85, 40.6), ("CL", 25.0, 25.2, 25.55, 39.85)] {
        tr(&mut b, net, FCu, s, &[(x, 33.97), (x, 34.6), (vx, 35.25)]);
        via(&mut b, net, vx, 35.25, 0.55, 0.25);
        via(&mut b, net, ex, ey, 0.55, 0.25);
    }
    tr(&mut b, "AL", BCu, s, &[(23.0, 35.25), (23.0, 40.2), (24.2, 41.4), (25.55, 41.4)]);
    tr(&mut b, "BL", BCu, s, &[(24.1, 35.25), (24.1, 39.85), (24.85, 40.6)]);
    tr(&mut b, "CL", BCu, s, &[(25.2, 35.25), (25.2, 39.5), (25.55, 39.85)]);
    tr(&mut b, "AL", FCu, s, &[(25.55, 41.4), (25.9, 41.1), (26.52, 41.1)]);
    tr(&mut b, "BL", FCu, s, &[(24.85, 40.6), (26.52, 40.6)]);
    tr(&mut b, "CL", FCu, s, &[(25.55, 39.85), (25.9, 40.1), (26.52, 40.1)]);
    tr(&mut b, "AH", FCu, s, &[(22.5, 33.97), (22.5, 34.5), (22.45, 34.7), (22.45, 35.8), (23.45, 36.8), (23.45, 42.75), (23.8, 43.1), (26.52, 43.1)]);
    tr(&mut b, "BH", FCu, s, &[(23.5, 33.97), (23.5, 34.5), (23.55, 34.7), (23.55, 35.8), (23.8, 36.05), (23.8, 42.25), (24.15, 42.6), (26.52, 42.6)]);
    tr(&mut b, "CH", FCu, s, &[(24.5, 33.97), (24.5, 34.5), (24.65, 34.7), (24.65, 35.8), (24.15, 36.3), (24.15, 41.75), (24.5, 42.1), (26.52, 42.1)]);
    // Driver supplies and charge pump, each straight to its capacitor.
    tr(&mut b, "DVDD", FCu, 0.15, &[(24.0, 33.97), (24.0, 34.5), (24.25, 34.75), (24.25, 36.3)]);
    tr(&mut b, "VGLS", FCu, 0.15, &[(25.0, 33.97), (25.0, 35.9), (25.1, 36.0), (25.1, 37.0), (24.6, 37.5)]);
    tr(&mut b, "CPL", FCu, 0.2, &[(27.22, 33.25), (27.8, 33.25), (27.8, 34.2), (27.5, 34.7)]);
    tr(&mut b, "CPH", FCu, 0.2, &[(27.22, 32.75), (28.2, 32.75), (28.2, 33.9), (29.1, 34.8)]);
    // A2.5: VM joins pins 4 and 3 at the pads and leaves on pin 3's row, leaving pin 4's row for the VCP via.
    tr(&mut b, "VM", FCu, 0.24, &[(25.72, 31.75), (25.72, 32.25)]);
    tr(&mut b, "VM", FCu, 0.3, &[(25.72, 32.25), (27.0, 32.25), (28.9, 32.4)]);
    // VCP: out east, a via clear of pin 4 and the GHA via, across on In2 (the SPI layer) to a via beside C3.
    tr(&mut b, "VCP", FCu, 0.15, &[(25.72, 31.25), (26.3, 31.25), (26.55, 31.5)]);
    via(&mut b, "VCP", 26.55, 31.5, 0.55, 0.25);
    via(&mut b, "VCP", 32.6, 31.1, 0.55, 0.25);
    tr(&mut b, "VCP", FCu, 0.2, &[(32.6, 31.1), (32.58, 30.0)]);

    }
    let names: Vec<String> = b.nets.iter().map(|n| n.name.clone()).collect();
    for i in check_drc(&b).iter().filter(|i| matches!(format!("{:?}", i.rule).as_str(), "Clearance" | "Short" | "HoleClearance" | "HoleToHole" | "SameNetBypass")).take(40) {
        eprintln!("pre-route {:?} ({:.2}, {:.2}) {}", i.rule, i.position.x, i.position.y, i.message);
    }
    {
        let r = vcad_ecad_pcb::dfm::check_dfm(&b, vcad_ecad_pcb::dfm::PcbFabProfile::Generic4Layer, None).unwrap();
        let v = serde_json::to_value(&r).unwrap();
        for r in v["rules"].as_array().unwrap().iter().filter(|r| r["passed"] == false && r["rule"] != "via_in_pad") {
            eprintln!("fab finding: {}", serde_json::to_string(r).unwrap().chars().take(700).collect::<String>());
        }
    }
    // TORC_RIP=NET,NET removes those nets' copper; TORC_RIPBOX=x0,y0,x1,y1 removes whatever lies wholly inside.
    if let Ok(nets) = std::env::var("TORC_RIP") {
        let nets: Vec<&str> = nets.split(',').collect();
        b.traces.retain(|t| !nets.contains(&t.net.as_str()));
        b.vias.retain(|v| !nets.contains(&v.net.as_str()));
    }
    if let Ok(bx) = std::env::var("TORC_RIPBOX") {
        for one in bx.split(';') {
            let q: Vec<f64> = one.split(',').map(|v| v.parse().unwrap()).collect();
            let inside = |p: Vec2| p.x >= q[0] && p.y >= q[1] && p.x <= q[2] && p.y <= q[3];
            b.traces.retain(|t| !(inside(t.start) && inside(t.end)));
            b.vias.retain(|v| !inside(v.position));
        }
    }
    // TORC_HOPS: a list of hand-chosen via sites and maze legs, one per line, applied in order:
    //   NET via X Y            NET F|B|In2 X1 Y1 X2 Y2
    // A step that adds a hard fault is undone and reported.
    if let Ok(path) = std::env::var("TORC_HOPS") {
        for line in std::fs::read_to_string(path)?.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
            let w: Vec<&str> = line.split_whitespace().collect();
            let f = |i: usize| w[i].parse::<f64>().unwrap();
            let (nt, nv, h0) = (b.traces.len(), b.vias.len(), drc_hard(&b));
            let was: Vec<String> = check_drc(&b).iter().map(|i| i.message.clone()).collect();
            let ok = if w[1] == "via" {
                via(&mut b, w[0], f(2), f(3), 0.55, 0.25);
                true
            } else if w[1] == "tr" {
                // NET tr F|B WIDTH X Y X Y ...: an explicit polyline.
                let l = if w[2] == "F" { FCu } else { BCu };
                let pts: Vec<(f64, f64)> = w[4..].chunks(2).map(|c| (c[0].parse().unwrap(), c[1].parse().unwrap())).collect();
                tr(&mut b, w[0], l, f(3), &pts);
                true
            } else if w[1] == "drop" {
                // NET drop F|B X Y PX PY: the nearest legal via site to (X, Y) with a path on that layer to (PX, PY).
                let l = if w[2] == "F" { FCu } else { BCu };
                let mut c: Vec<(f64, f64)> = vec![];
                for ix in -16..=16 {
                    for iy in -16..=16 {
                        c.push((f(3) + 0.15 * ix as f64, f(4) + 0.15 * iy as f64));
                    }
                }
                c.sort_by(|p, q| (p.0 - f(3)).hypot(p.1 - f(4)).total_cmp(&(q.0 - f(3)).hypot(q.1 - f(4))));
                let mut clean = 0;
                let mut done = false;
                for s in c {
                    via(&mut b, w[0], s.0, s.1, 0.55, 0.25);
                    if drc_hard(&b) == h0 {
                        clean += 1;
                        if let Some(p) = try_maze(&b, l, w[0], s, (f(5), f(6)), SIG) {
                            run(&mut b, w[0], l, SIG, &p);
                            if drc_hard(&b) == h0 {
                                eprintln!("    drop at ({:.2}, {:.2})", s.0, s.1);
                                done = true;
                                break;
                            }
                        }
                    }
                    b.traces.truncate(nt);
                    b.vias.truncate(nv);
                }
                if !done {
                    eprintln!("    {clean} clean via sites, none with a path");
                }
                done
            } else if w[1] == "bridge" {
                // NET bridge AX AY BX BY CAX CAY CBX CBY: front pads A and B, a via near each centre, B.Cu between.
                let sites = |b: &mut Pcb, c: (f64, f64), pad: (f64, f64)| -> Vec<((f64, f64), Vec<Vec2>)> {
                    let mut c2: Vec<(f64, f64)> = vec![];
                    for ix in -12..=12 {
                        for iy in -12..=12 {
                            c2.push((c.0 + 0.15 * ix as f64, c.1 + 0.15 * iy as f64));
                        }
                    }
                    c2.sort_by(|p, q| (p.0 - c.0).hypot(p.1 - c.1).total_cmp(&(q.0 - c.0).hypot(q.1 - c.1)));
                    let mut out = vec![];
                    for s in c2 {
                        if out.len() >= 8 {
                            break;
                        }
                        if out.iter().any(|(o, _): &((f64, f64), _)| (o.0 - s.0).hypot(o.1 - s.1) < 0.4) {
                            continue;
                        }
                        via(b, w[0], s.0, s.1, 0.55, 0.25);
                        if drc_hard(b) == h0 {
                            if let Some(p) = try_maze(b, FCu, w[0], s, pad, SIG) {
                                out.push((s, p));
                            }
                        }
                        b.vias.truncate(nv);
                    }
                    out
                };
                let sa = sites(&mut b, (f(6), f(7)), (f(2), f(3)));
                let sb = sites(&mut b, (f(8), f(9)), (f(4), f(5)));
                eprintln!("    sites {} and {}", sa.len(), sb.len());
                let mut done = false;
                'outer: for (a, pa) in &sa {
                    for (z, pz) in &sb {
                        via(&mut b, w[0], a.0, a.1, 0.55, 0.25);
                        via(&mut b, w[0], z.0, z.1, 0.55, 0.25);
                        run(&mut b, w[0], FCu, SIG, pa);
                        run(&mut b, w[0], FCu, SIG, pz);
                        if drc_hard(&b) == h0 {
                            if let Some(p) = try_maze(&b, BCu, w[0], *a, *z, SIG) {
                                run(&mut b, w[0], BCu, SIG, &p);
                                if drc_hard(&b) == h0 {
                                    eprintln!("    bridge ({:.2}, {:.2}) to ({:.2}, {:.2})", a.0, a.1, z.0, z.1);
                                    done = true;
                                    break 'outer;
                                }
                            }
                        }
                        b.traces.truncate(nt);
                        b.vias.truncate(nv);
                    }
                }
                done
            } else if w[1] == "link" {
                // NET link F|B|In2 X Y: from the via placed last to the point.
                let l = match w[2] { "F" => FCu, "B" => BCu, _ => In2Cu };
                let a = b.vias.last().map(|v| (v.position.x, v.position.y)).unwrap();
                match try_maze(&b, l, w[0], a, (f(3), f(4)), SIG) {
                    Some(p) => { run(&mut b, w[0], l, SIG, &p); true }
                    None => false,
                }
            } else if w[1] == "join" {
                // NET join F|B X Y: from any existing via of the net to the point, first that works.
                let l = match w[2] { "F" => FCu, "B" => BCu, _ => In2Cu };
                let from: Vec<(f64, f64)> = b.vias.iter().filter(|v| v.net == w[0]).map(|v| (v.position.x, v.position.y)).collect();
                match from.iter().find_map(|a| try_maze(&b, l, w[0], *a, (f(3), f(4)), SIG)) {
                    Some(p) => { run(&mut b, w[0], l, SIG, &p); true }
                    None => false,
                }
            } else {
                let l = match w[1] { "F" => FCu, "B" => BCu, _ => In2Cu };
                match try_maze(&b, l, w[0], (f(2), f(3)), (f(4), f(5)), SIG) {
                    Some(p) => { run(&mut b, w[0], l, SIG, &p); true }
                    None => false,
                }
            };
            let h1 = drc_hard(&b);
            if !ok || h1 > h0 {
                if ok {
                    eprintln!("    dfm faults now {}", dfm_faults(&b));
                    for i in check_drc(&b).iter().filter(|i| !was.contains(&i.message) && matches!(format!("{:?}", i.rule).as_str(), "Clearance" | "Short" | "HoleClearance" | "HoleToHole" | "SameNetBypass")).take(3) {
                        eprintln!("    {:?} ({:.2}, {:.2}) {}", i.rule, i.position.x, i.position.y, i.message.chars().take(110).collect::<String>());
                    }
                }
                b.traces.truncate(nt);
                b.vias.truncate(nv);
                eprintln!("hop FAILED ({}): {line}", if ok { "fault" } else { "no path" });
            } else {
                eprintln!("hop ok: {line}");
            }
        }
    }
    // TORC_UNPAD: move each via that sits in a small SMD land (under 2 mm2) to the nearest clean site
    // beside it. The land keeps a short track to the via; tracks that ended on the via on other layers
    // get a link to the new position. A move is kept only if copper faults do not rise and the net
    // stays whole. Vias in FET tabs and shunt force lands are left: those are power vias, filled and capped.
    if std::env::var("TORC_UNPAD").is_ok() {
        let lands = rects(&b, None);
        let small: Vec<&Rect> = lands.iter().filter(|r| !r.thru && r.hw * r.hh * 4. < 2.0).collect();
        let hit = |r: &Rect, p: Vec2, m: f64| (p.x - r.c.x).abs() < r.hw + m && (p.y - r.c.y).abs() < r.hh + m;
        let (mut moved, mut stuck) = (0, vec![]);
        let n = b.vias.len();
        for k in 0..n {
            let (p, net, rad) = (b.vias[k].position, b.vias[k].net.clone(), b.vias[k].diameter / 2.);
            let Some(land) = small.iter().find(|r| r.net.as_deref() == Some(net.as_str()) && hit(r, p, rad - 0.05)) else { continue };
            let base = drc_hard(&poured(&b));
            let mut sites: Vec<(f64, f64)> = vec![];
            for ring in 1..=10 {
                for a in 0..24 {
                    let (r, t) = (0.5 + 0.12 * ring as f64, a as f64 * std::f64::consts::TAU / 24.);
                    sites.push((p.x + r * t.cos(), p.y + r * t.sin()));
                }
            }
            let mut done = false;
            for q in sites {
                let qv = Vec2::new(q.0, q.1);
                if lands.iter().any(|r| !r.thru && hit(r, qv, rad + 0.08)) || (q.0 - 30.).hypot(q.1 - 30.) > 27.4 {
                    continue;
                }
                let mut t = b.clone();
                t.vias[k].position = qv;
                let layers: std::collections::BTreeSet<PcbLayer> = t.traces.iter().filter(|s| s.net == net && ((s.start.x - p.x).hypot(s.start.y - p.y) < 1e-3 || (s.end.x - p.x).hypot(s.end.y - p.y) < 1e-3)).map(|s| s.layer).collect();
                let own = if land.front { FCu } else { BCu };
                tr(&mut t, &net, own, 0.2, &[(land.c.x, land.c.y), (p.x, p.y), q]);
                for l in layers.into_iter().filter(|l| *l != own) {
                    tr(&mut t, &net, l, SIG, &[(p.x, p.y), q]);
                }
                if drc_hard(&poured(&t)) <= base && net_islands(&poured(&t), &[net.clone()])[&net] == 1 {
                    b = t;
                    moved += 1;
                    done = true;
                    break;
                }
            }
            if !done {
                stuck.push(format!("{net} ({:.2}, {:.2})", p.x, p.y));
            }
        }
        eprintln!("unpad: moved {moved} vias out of small lands; no clean site for {}: {:?}", stuck.len(), stuck);
    }
    // TORC_UNBYPASS: take out router leftovers that DRC reports as same-net bypasses, one segment at a
    // time, keeping a removal only if the net stays whole and the count of bypasses falls.
    if std::env::var("TORC_UNBYPASS").is_ok() {
        let count = |b: &Pcb| check_drc(&poured(b)).iter().filter(|i| format!("{:?}", i.rule) == "SameNetBypass").count();
        loop {
            let before = count(&b);
            let issues: Vec<(String, Vec2)> = check_drc(&poured(&b)).iter().filter(|i| format!("{:?}", i.rule) == "SameNetBypass")
                .filter_map(|i| i.message.split('\'').nth(1).map(|n| (n.to_string(), i.position))).collect();
            let mut gain = false;
            'find: for (net, at) in &issues {
                let cand: Vec<usize> = (0..b.traces.len()).filter(|&k| {
                    let t = &b.traces[k];
                    t.net == *net && t.width < 0.5 && ((t.start.x + t.end.x) / 2.0 - at.x).hypot((t.start.y + t.end.y) / 2.0 - at.y) < 1.5
                }).collect();
                for k in cand {
                    let t = b.traces.remove(k);
                    if net_islands(&poured(&b), &[net.clone()])[net] == 1 && count(&b) < before {
                        eprintln!("unbypass: removed {} segment ({:.2}, {:.2}) to ({:.2}, {:.2})", net, t.start.x, t.start.y, t.end.x, t.end.y);
                        gain = true;
                        break 'find;
                    }
                    b.traces.insert(k, t);
                }
            }
            if !gain {
                break;
            }
        }
        eprintln!("same-net bypasses left: {}", count(&b));
    }
    let base = hard(&b);
    eprintln!("hard faults after hand copper: {base}");
    for net in ["GND", "VM"] {
        let isl = vcad_ecad_pcb::drc::net_copper_islands(&poured(&b), net);
        let main = isl.iter().map(|i| i.pads.len()).max().unwrap();
        for i in isl.iter().filter(|i| !i.pads.is_empty() && i.pads.len() < main && i.vias.is_empty()) {
            let p = &i.pads[0];
            let ok = ring(p.position, 160).into_iter().any(|c| escape(&mut b, net, p.position, c, base));
            eprintln!("{net} {}.{} ({:.2}, {:.2}): via {}", p.reference, p.number, p.position.x, p.position.y, if ok { "added" } else { "NOT PLACED" });
        }
    }
    let islands = net_islands(&poured(&b), &names);
    let mut open: Vec<String> = names.iter().filter(|n| islands[*n] != 1).cloned().collect();
    open.sort();
    eprintln!("open before router ({}): {open:?}", open.len());
    if std::env::var("TORC_NO_ROUTER").is_err() && !open.is_empty() {
        let mut opts = RouteOptions { through_vias_only: true, effort: 1.0, no_route_layers: vec![In1Cu], use_push_shove: std::env::var("TORC_NO_SHOVE").is_err(), ..Default::default() };
        opts.pour_policy.enabled = false;
        for pass in 0..std::env::var("TORC_PASSES").ok().and_then(|p| p.parse().ok()).unwrap_or(4usize) {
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
        for n in open.clone().into_iter().filter(|_| std::env::var("TORC_NO_PATCH").is_err()) {
            if !patch_open(&mut b, &n) {
                eprintln!("could not patch {n}");
            }
        }
        // Pruning must never open a net that was closed: if it does, the copper is kept as routed.
        let keep = b.clone();
        let before = net_islands(&poured(&b), &names);
        loop {
            let a = prune_spur_copper(&mut b);
            let d = prune_dangling_copper(&mut b);
            if a == (0, 0) && d == (0, 0) {
                break;
            }
        }
        eprintln!("open-ended segments removed: {}", prune_open_ends(&mut b));
        eprintln!("overshooting ends pulled onto their joint: {}", snap_open_ends(&mut b));
        let after = net_islands(&poured(&b), &names);
        let broke: Vec<&String> = names.iter().filter(|n| after[*n] > before[*n]).collect();
        if !broke.is_empty() {
            eprintln!("pruning opened {broke:?}; pruning undone");
            b = keep;
        }
    }
    let p = poured(&b);
    let issues = check_drc(&p);
    for i in issues.iter().take(60) {
        eprintln!("post {:?} ({:.2}, {:.2}) {}", i.rule, i.position.x, i.position.y, i.message);
    }
    let islands = net_islands(&p, &names);
    eprintln!("still open: {:?}", names.iter().filter(|n| islands[*n] != 1).collect::<Vec<_>>());
    for n in names.iter().filter(|n| islands[*n] != 1) {
        for (k, i) in vcad_ecad_pcb::drc::net_copper_islands(&p, n).iter().enumerate() {
            eprintln!("  {n} group {k}: pads {:?}; vias {:?}", i.pads.iter().map(|q| format!("{}.{} ({:.2}, {:.2})", q.reference, q.number, q.position.x, q.position.y)).collect::<Vec<_>>(), i.vias.iter().map(|v| format!("({:.2}, {:.2})", v.position.x, v.position.y)).collect::<Vec<_>>());
        }
    }
    eprintln!("fab-profile findings other than via-in-pad: {}", dfm_faults(&b));
    eprintln!("{} segments, {} vias, {} DRC issues with pours", b.traces.len(), b.vias.len(), issues.len());
    if let Ok(path) = std::env::var("TORC_PREVIEW") {
        std::fs::write(path, serde_json::to_vec(&serde_json::json!({"nodes":{"1":{"op":{"board":p}}}}))?)?;
    }
    let mut out = base_loon.trim_end().trim_end_matches(']').to_owned();
    out += "\n  ; A2.4 copper: hand-laid power stage and bus first, then router-derived signal copper.\n";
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
