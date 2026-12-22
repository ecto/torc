//! torc Si A2.1 finish pass. Reads loon2vcad of A21/torc.loon on stdin and writes a checked
//! native board. Every segment and via comes from the Loon source: this pass does not route.
//!
//!   loon2vcad A21/torc.loon | torc_a21 > A21/torc-a21.vcad
//!   torc_a21 measure < any torc .vcad        routed gate, return, sense and bypass geometry
//!
//! `measure` uses one method for A2.0 and A2.1 so the two can be compared. All numbers are
//! routed copper geometry. None is an extracted inductance or a current rating.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use vcad_ecad_pcb::dfm::{check_dfm, PcbFabProfile};
use vcad_ecad_pcb::drc::{check_drc, net_copper_islands, net_islands, single_layer_vias, DrcRuleType};
use vcad_ir::ecad::{
    CopperSource, FootprintGraphic, PadShape, Pcb,
    PcbLayer::{self, *},
    Trace, ViaType,
};
use vcad_ir::Vec2;

const WIDE: f64 = 0.70;
const LAYERS: [PcbLayer; 4] = [FCu, In1Cu, In2Cu, BCu];
/// (leg, high FET, low FET, shunt, GH, SH, GL, SP, SN) from the DRV8353S pinout.
const LEGS: [(&str, &str, &str, &str, u8, u8, u8, u8, u8); 3] = [
    ("A", "Q1", "Q2", "R20", 6, 7, 8, 9, 10),
    ("B", "Q3", "Q4", "R21", 15, 14, 13, 12, 11),
    ("C", "Q5", "Q6", "R22", 16, 17, 18, 19, 20),
];

fn dist(a: Vec2, b: Vec2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}
fn pad_id(r: &str, n: u8) -> String {
    format!("{r}.{n}")
}
fn pad_at(b: &Pcb, r: &str, n: u8) -> (Vec2, Option<String>) {
    let f = b.footprints.iter().find(|f| f.reference == r).unwrap();
    assert_eq!(f.rotation, 0.);
    let p = f.pads.iter().find(|p| p.number == n.to_string()).unwrap();
    (Vec2::new(f.position.x + p.position.x, f.position.y + p.position.y), p.net.clone())
}

// ---- Routed path measurement -------------------------------------------------------

#[derive(Clone, Default)]
struct Route {
    len: f64,
    /// Length on copper at least WIDE across: power copper shared with load current.
    wide: f64,
    vias: usize,
    /// Squares of copper (length over width) along the route, and along its WIDE part only.
    sq: f64,
    sq_wide: f64,
    /// Squares and length on copper at least 1.5 mm across: the bus trunks, not branch feeds.
    sq_trunk: f64,
    len_trunk: f64,
    pts: Vec<(Vec2, PcbLayer)>,
}

/// Shortest route through one net's copper from pad `from` to the nearest of `to`.
/// Traces are followed on their centre lines; a via costs nothing but is counted.
fn route(b: &Pcb, net: &str, from: &str, to: &[String]) -> Option<(String, Route)> {
    // Node: position, layer (None for a via barrel).
    let mut nodes: Vec<(Vec2, Option<PcbLayer>)> = vec![];
    let mut edges: Vec<Vec<(usize, f64, f64)>> = vec![]; // (to, length, width)
    let add = |nodes: &mut Vec<(Vec2, Option<PcbLayer>)>, edges: &mut Vec<Vec<(usize, f64, f64)>>, p: Vec2, l: Option<PcbLayer>| {
        nodes.push((p, l));
        edges.push(vec![]);
        nodes.len() - 1
    };
    fn link(edges: &mut [Vec<(usize, f64, f64)>], a: usize, z: usize, len: f64, w: f64) {
        edges[a].push((z, len, w));
        edges[z].push((a, len, w));
    }
    // Anchors: things a trace can touch. (node, position, layer, reach, half-size for pads)
    let mut anchors: Vec<(usize, Vec2, PcbLayer, f64, Option<(f64, f64)>)> = vec![];
    let mut pads: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for f in &b.footprints {
        for p in f.pads.iter().filter(|p| p.net.as_deref() == Some(net)) {
            let (w, h) = match p.shape {
                PadShape::Rect { width, height }
                | PadShape::Oval { width, height }
                | PadShape::RoundRect { width, height, .. } => (width, height),
                PadShape::Circle { diameter } => (diameter, diameter),
                _ => panic!("pad shape"),
            };
            let c = Vec2::new(f.position.x + p.position.x, f.position.y + p.position.y);
            let on: Vec<PcbLayer> = if p.drill.is_some() {
                LAYERS.to_vec()
            } else {
                vec![if f.front { FCu } else { BCu }]
            };
            let hub = add(&mut nodes, &mut edges, c, None);
            for l in on {
                let n = add(&mut nodes, &mut edges, c, Some(l));
                link(&mut edges, hub, n, 0., f64::MAX);
                anchors.push((n, c, l, 0., Some((w / 2., h / 2.))));
            }
            pads.entry(format!("{}.{}", f.reference, p.number)).or_default().push(hub);
        }
    }
    let mut barrels = BTreeSet::new();
    for v in b.vias.iter().filter(|v| v.net == net) {
        let hub = add(&mut nodes, &mut edges, v.position, None);
        barrels.insert(hub);
        for l in LAYERS {
            let n = add(&mut nodes, &mut edges, v.position, Some(l));
            link(&mut edges, hub, n, 0., f64::MAX);
            anchors.push((n, v.position, l, v.diameter / 2., None));
        }
    }
    // Via in pad: no trace joins them.
    for i in 0..anchors.len() {
        for j in 0..anchors.len() {
            let (p, v) = (anchors[i], anchors[j]);
            if let (Some((hw, hh)), None) = (p.4, v.4) {
                if p.2 == v.2 && (v.1.x - p.1.x).abs() <= hw + v.3 && (v.1.y - p.1.y).abs() <= hh + v.3 {
                    link(&mut edges, p.0, v.0, dist(p.1, v.1), f64::MAX);
                }
            }
        }
    }
    let traces: Vec<&Trace> = b.traces.iter().filter(|t| t.net == net).collect();
    for t in &traces {
        for p in [t.start, t.end] {
            let n = add(&mut nodes, &mut edges, p, Some(t.layer));
            anchors.push((n, p, t.layer, t.width / 2., None));
        }
    }
    for t in &traces {
        let (a, z) = (t.start, t.end);
        let l = dist(a, z).max(1e-9);
        let mut chain: Vec<(f64, usize)> = vec![];
        for &(n, p, layer, reach, rect) in anchors.iter().filter(|x| x.2 == t.layer) {
            let s = (((p.x - a.x) * (z.x - a.x) + (p.y - a.y) * (z.y - a.y)) / (l * l)).clamp(0., 1.);
            let q = Vec2::new(a.x + (z.x - a.x) * s, a.y + (z.y - a.y) * s);
            let touch = match rect {
                Some((hw, hh)) => {
                    // Any point of the segment inside the pad, grown by half the trace width.
                    (0..=((l / 0.02) as usize).max(1)).any(|i| {
                        let u = i as f64 / ((l / 0.02) as usize).max(1) as f64;
                        let (x, y) = (a.x + (z.x - a.x) * u, a.y + (z.y - a.y) * u);
                        (x - p.x).abs() <= hw + t.width / 2. && (y - p.y).abs() <= hh + t.width / 2.
                    })
                }
                None => dist(p, q) <= reach + t.width / 2. - 1e-6,
            };
            if touch {
                let m = add(&mut nodes, &mut edges, q, Some(layer));
                link(&mut edges, m, n, dist(p, q), if rect.is_some() { f64::MAX } else { t.width });
                chain.push((s, m));
            }
        }
        chain.sort_by(|x, y| x.0.total_cmp(&y.0));
        for w in chain.windows(2) {
            link(&mut edges, w[0].1, w[1].1, (w[1].0 - w[0].0) * l, t.width);
        }
    }
    // Dijkstra from the source pad.
    let src = pads.get(from)?[0];
    let mut best = vec![f64::MAX; nodes.len()];
    let mut prev: Vec<Option<(usize, f64, f64)>> = vec![None; nodes.len()];
    let mut heap = BinaryHeap::new();
    best[src] = 0.;
    heap.push((std::cmp::Reverse((0.0_f64 * 1e6) as u64), src));
    while let Some((std::cmp::Reverse(d), n)) = heap.pop() {
        if d as f64 / 1e6 > best[n] + 1e-6 {
            continue;
        }
        for &(m, len, w) in &edges[n] {
            let nd = best[n] + len + 1e-6;
            if nd < best[m] {
                best[m] = nd;
                prev[m] = Some((n, len, w));
                heap.push((std::cmp::Reverse((nd * 1e6) as u64), m));
            }
        }
    }
    let (name, end) = to
        .iter()
        .filter_map(|id| pads.get(id).map(|h| (id.clone(), h[0])))
        .filter(|(_, h)| best[*h] < f64::MAX)
        .min_by(|a, z| best[a.1].total_cmp(&best[z.1]))?;
    let mut r = Route::default();
    let mut n = end;
    while let Some((p, len, w)) = prev[n] {
        r.len += len;
        if w < f64::MAX {
            r.sq += len / w;
        }
        if w >= WIDE && w < f64::MAX {
            r.wide += len;
            r.sq_wide += len / w;
            if w >= 1.5 {
                r.sq_trunk += len / w;
                r.len_trunk += len;
            }
        }
        if barrels.contains(&n) {
            r.vias += 1;
        }
        if let Some(l) = nodes[n].1 {
            r.pts.push((nodes[n].0, l));
        }
        n = p;
    }
    r.pts.reverse();
    Some((name, r))
}

/// Mean and maximum plan-view distance from `a` to `z`, the plan-view area between them,
/// and the share of `a` whose nearest part of `z` is on the same copper layer.
fn spacing(a: &Route, z: &Route) -> (f64, f64, f64, f64) {
    let seg = |p: Vec2, s: Vec2, e: Vec2| {
        let l2 = (e.x - s.x).powi(2) + (e.y - s.y).powi(2);
        let t = if l2 < 1e-12 { 0. } else { (((p.x - s.x) * (e.x - s.x) + (p.y - s.y) * (e.y - s.y)) / l2).clamp(0., 1.) };
        dist(p, Vec2::new(s.x + (e.x - s.x) * t, s.y + (e.y - s.y) * t))
    };
    let (mut sum, mut max, mut same, mut n) = (0., 0_f64, 0., 0.);
    for w in a.pts.windows(2) {
        let steps = ((dist(w[0].0, w[1].0) / 0.1).ceil() as usize).max(1);
        for i in 0..steps {
            let t = (i as f64 + 0.5) / steps as f64;
            let p = Vec2::new(w[0].0.x + (w[1].0.x - w[0].0.x) * t, w[0].0.y + (w[1].0.y - w[0].0.y) * t);
            let weight = dist(w[0].0, w[1].0) / steps as f64;
            let (d, layer) = z
                .pts
                .windows(2)
                .map(|q| (seg(p, q[0].0, q[1].0), q[1].1))
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .unwrap_or((f64::NAN, FCu));
            sum += d * weight;
            max = max.max(d);
            same += if layer == w[1].1 { weight } else { 0. };
            n += weight;
        }
    }
    (sum / n, max, sum, same / n)
}

fn measure(b: &Pcb) {
    let net_of = |r: &str, n: u8| pad_at(b, r, n).1.unwrap();
    let srcs = |q: &str| (1..=3).map(|n| pad_id(q, n)).collect::<Vec<_>>();
    eprintln!("leg  loop       gate mm via | return mm via shared-wide | mean max mm  area mm2  same-layer");
    let (mut tot_len, mut tot_area) = (0., 0.);
    for (leg, qh, ql, r, gh, sh, gl, sp, sn) in LEGS {
        // High side: GHx to the gate, SHx to the nearest source pad of the same FET.
        let g = route(b, &net_of("U2", gh), &pad_id("U2", gh), &[pad_id(qh, 4)]).unwrap().1;
        let s = route(b, &net_of("U2", sh), &pad_id("U2", sh), &srcs(qh)).unwrap().1;
        // Low side: GLx to the gate; return is SPx. With a split shunt land SPx ends on the
        // shunt's high sense pad and reaches the source through the element and force land.
        let gl_r = route(b, &net_of("U2", gl), &pad_id("U2", gl), &[pad_id(ql, 4)]).unwrap().1;
        let spn = net_of("U2", sp);
        let mut lo = if spn.starts_with("SP") {
            let mut k = route(b, &spn, &pad_id("U2", sp), &[pad_id(r, 3)]).unwrap().1;
            let f = route(b, &net_of(r, 1), &pad_id(r, 1), &srcs(ql)).unwrap().1;
            let hop = dist(pad_at(b, r, 3).0, pad_at(b, r, 1).0);
            k.len += hop + f.len;
            k.wide += hop + f.wide;
            k.vias += f.vias;
            k.pts.extend(f.pts);
            k
        } else {
            route(b, &spn, &pad_id("U2", sp), &srcs(ql)).unwrap().1
        };
        lo.pts.dedup_by(|a, z| dist(a.0, z.0) < 1e-9);
        for (name, g, s) in [("high", &g, &s), ("low ", &gl_r, &lo)] {
            let (mean, max, area, same) = spacing(g, s);
            eprintln!(
                "{leg}    {name}  {:9.2} {:3} | {:9.2} {:3} {:11.2} | {mean:4.2} {max:5.2} {area:9.1} {:9.0}%",
                g.len, g.vias, s.len, s.vias, s.wide, same * 100.
            );
            tot_len += g.len + s.len;
            tot_area += area;
        }
        // Sense pair.
        let snn = net_of("U2", sn);
        let p = if spn.starts_with("SP") {
            route(b, &spn, &pad_id("U2", sp), &[pad_id(r, 3)])
        } else {
            route(b, &spn, &pad_id("U2", sp), &[pad_id(r, 1)])
        }
        .unwrap()
        .1;
        let n = route(b, &snn, &pad_id("U2", sn), &[pad_id(r, if snn.starts_with("SN") { 4 } else { 2 })]).unwrap().1;
        let (mean, max, area, same) = spacing(&p, &n);
        eprintln!(
            "{leg}    sense {:9.2} {:3} | {:9.2} {:3} {:11.2} | {mean:4.2} {max:5.2} {area:9.1} {:9.0}%   SP on {spn}, SN on {snn}",
            p.len, p.vias, n.len, n.vias, n.wide, same * 100.
        );
    }
    eprintln!("six gate loops: {tot_len:.1} mm of gate plus return, {tot_area:.0} mm2 plan area between them");
    // Driver supply.
    for (what, net, from, to) in [
        ("VM pin to C4.1", "VBUS48", pad_id("U2", 3), vec![pad_id("C4", 1)]),
        ("VM pin to C32.1", "VBUS48", pad_id("U2", 3), vec![pad_id("C32", 1)]),
        ("C4.2 to driver GND", "GND", pad_id("C4", 2), vec![pad_id("U2", 39), pad_id("U2", 41), pad_id("U2", 25)]),
        ("C32.2 to driver GND", "GND", pad_id("C32", 2), vec![pad_id("U2", 39), pad_id("U2", 41), pad_id("U2", 25)]),
        ("VDRAIN pin to a high FET drain", "VBUS48", pad_id("U2", 4), vec![pad_id("Q1", 5), pad_id("Q3", 5), pad_id("Q5", 5)]),
        ("VCP pin to C3", "VCP", pad_id("U2", 5), vec![pad_id("C3", 1), pad_id("C3", 2)]),
        ("C3 supply side to VM pin", "VBUS48", pad_id("C3", 2), vec![pad_id("U2", 3)]),
        ("C3 supply side to VDRAIN pin", "VBUS48", pad_id("C3", 2), vec![pad_id("U2", 4)]),
        ("VM pin to VDRAIN pin through copper", "VBUS48", pad_id("U2", 3), vec![pad_id("U2", 4)]),
        ("CPH pin to C2", "CPH", pad_id("U2", 2), vec![pad_id("C2", 1), pad_id("C2", 2)]),
        ("CPL pin to C2", "CPL", pad_id("U2", 1), vec![pad_id("C2", 1), pad_id("C2", 2)]),
        ("DVDD pin to C6", "DVDD", pad_id("U2", 38), vec![pad_id("C6", 1), pad_id("C6", 2)]),
        ("VGLS pin to C5", "VGLS", pad_id("U2", 40), vec![pad_id("C5", 1), pad_id("C5", 2)]),
    ] {
        match route(b, net, &from, &to) {
            Some((end, r)) => {
                let thin = b
                    .traces
                    .iter()
                    .filter(|t| t.net == net)
                    .filter(|t| r.pts.windows(2).any(|w| dist(w[0].0, t.start) + dist(w[1].0, t.end) < 1e-6 || dist(w[0].0, t.end) + dist(w[1].0, t.start) < 1e-6))
                    .map(|t| t.width)
                    .fold(f64::MAX, f64::min);
                let thin = if thin == f64::MAX { "pad to pad".to_owned() } else { format!("narrowest whole segment {thin:.2} mm") };
                eprintln!("{what}: {:.2} mm routed to {end}, {} vias, {thin}", r.len, r.vias);
            }
            None => eprintln!("{what}: no copper path"),
        }
    }
    // Copper resistance along single routed paths at 35 um, 20 C: 0.493 mOhm per square.
    // One path only, so parallel copper makes the real figure lower.
    const SHEET: f64 = 0.493;
    if let Some((end, r)) = route(b, "VBUS48", &pad_id("U2", 3), &[pad_id("C30", 1), pad_id("C31", 1)]) {
        eprintln!("VM pin to bus bulk: {:.2} mm routed to {end}, {} vias, {:.1} mOhm of trace", r.len, r.vias, r.sq * SHEET);
    }
    for q in ["Q1", "Q3", "Q5"] {
        if let Some((_, r)) = route(b, "VBUS48", &pad_id("U2", 4), &[pad_id(q, 5)]) {
            let m = r.sq_trunk * SHEET;
            eprintln!("VDS reference error {q}: {:.1} mm of bus trunk between the VDRAIN tap and the drain, {:.2} mOhm; {:.0} mV at 20 A, {:.0} mV at 60 A, against {:.0} and {:.0} mV across 3.5 mOhm", r.len_trunk, m, m * 20., m * 60., 70., 210.);
        }
    }
}

// ---- Checks carried from A1 and A2.0 -------------------------------------------------

fn check_trunks(board: &Pcb) {
    let mut thick = board.clone();
    thick.traces.retain(|t| t.width >= WIDE);
    assert!(thick.zones.is_empty());
    for (net, terminals) in [
        ("VBUS48", "J4.1 J5.1 C30.1 C31.1 Q1.5 Q3.5 Q5.5"),
        ("GND", "J4.2 J5.2 C30.2 C31.2 R20.2 R21.2 R22.2"),
        ("U", "J1.1 Q1.1 Q1.2 Q1.3 Q2.5"),
        ("V", "J2.1 Q3.1 Q3.2 Q3.3 Q4.5"),
        ("W", "J3.1 Q5.1 Q5.2 Q5.3 Q6.5"),
        ("SA", "Q2.1 Q2.2 Q2.3 R20.1"),
        ("SB", "Q4.1 Q4.2 Q4.3 R21.1"),
        ("SC", "Q6.1 Q6.2 Q6.3 R22.1"),
    ] {
        let joined = net_copper_islands(&thick, net).iter().any(|island| {
            let ids: BTreeSet<_> = island.pads.iter().map(|p| format!("{}.{}", p.reference, p.number)).collect();
            terminals.split_whitespace().all(|s| ids.contains(s))
        });
        assert!(joined, "{net}: missing wide copper between {terminals}");
    }
}

fn links(b: &Pcb, width: f64) -> [bool; 3] {
    let mut t = b.clone();
    t.traces.retain(|s| s.width >= width);
    let joined = |net: &str, a: String, z: String| {
        net_copper_islands(&t, net).iter().any(|island| {
            let has = |id: &str| island.pads.iter().any(|p| format!("{}.{}", p.reference, p.number) == id);
            has(&a) && has(&z)
        })
    };
    [0, 1, 2].map(|i| {
        joined("VBUS48", format!("C{}.1", 20 + i), format!("Q{}.5", 1 + 2 * i))
            && joined("GND", format!("C{}.2", 20 + i), format!("R{}.2", 20 + i))
    })
}

/// vcad at the pinned revision reads only Rect courtyards, and its kicad_mod loader turns
/// fp_rect into four lines. Restore the rectangle so DRC uses the authored courtyard.
fn courtyard_rects(board: &mut Pcb) {
    use FootprintGraphic as G;
    for f in &mut board.footprints {
        let pts: Vec<(Vec2, PcbLayer)> = f
            .graphics
            .iter()
            .filter_map(|g| match g {
                G::Line { start, end, layer, .. } if matches!(layer, FCrtYd | BCrtYd) => Some([(*start, *layer), (*end, *layer)]),
                _ => None,
            })
            .flatten()
            .collect();
        if pts.is_empty() {
            continue;
        }
        let fold = |f: fn(f64, f64) -> f64, i: f64, x: bool| pts.iter().map(|p| if x { p.0.x } else { p.0.y }).fold(i, f);
        f.graphics.push(G::Rect {
            start: Vec2::new(fold(f64::min, f64::MAX, true), fold(f64::min, f64::MAX, false)),
            end: Vec2::new(fold(f64::max, f64::MIN, true), fold(f64::max, f64::MIN, false)),
            width: 0.05,
            layer: pts[0].1,
        });
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut doc: Value = serde_json::from_reader(std::io::stdin())?;
    if std::env::args().nth(1).as_deref() == Some("measure") {
        let b: Pcb = serde_json::from_value(doc["nodes"]["1"]["op"]["board"].take())?;
        eprintln!("{}: {} segments, {} vias", doc["nodes"]["1"]["name"], b.traces.len(), b.vias.len());
        measure(&b);
        return Ok(());
    }
    let mut board: Pcb = serde_json::from_value(doc["pcb"].take())?;
    assert_eq!(board.footprints.len(), 64);
    assert_eq!(board.outline.cutouts.len(), 4);
    assert_eq!(board.stackup.layers.len(), 4);
    // A1's 55 nets plus a Kelvin pair per leg.
    assert_eq!(board.nets.len(), 61);
    assert!(board.zones.is_empty() && board.trace_arcs.is_empty());
    board.rules.min_annular_ring = 0.14;
    for (l, gap) in board.stackup.layers.iter_mut().zip([Some(0.2), Some(1.06), Some(0.2), None]) {
        l.dielectric_thickness = gap;
        l.dielectric_er = gap.map(|_| 4.3);
        l.material = gap.map(|_| "FR4".into());
    }
    courtyard_rects(&mut board);
    for v in &mut board.vias {
        assert_eq!((v.start_layer, v.end_layer), (FCu, BCu));
        v.via_type = Some(ViaType::Through);
    }
    let names: Vec<_> = board.nets.iter().map(|n| n.name.clone()).collect();
    for n in &names {
        let specified: BTreeSet<_> = doc["schematic"]["nets"][n].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
        let actual: BTreeSet<_> = board
            .footprints
            .iter()
            .flat_map(|f| f.pads.iter().filter(|p| p.net.as_ref() == Some(n)).map(|p| format!("{}.{}", f.reference, p.number)))
            .collect();
        assert_eq!(specified, actual, "{n}: schematic disagrees with pads");
    }
    assert!(board.rules.default_rules.via_diameter >= 0.55);
    assert!(board.vias.iter().all(|v| v.diameter >= 0.55));
    assert!(single_layer_vias(&board).is_empty());
    for f in &mut board.footprints {
        if f.properties.contains_key("ref_layer") {
            if !f.front {
                f.properties.insert("ref_layer".into(), "B.Fab".into());
            }
            continue;
        }
        let offset = match f.reference.as_str() {
            "U1" => "0 -4.6",
            "U2" => "-4.6 -3.6",
            "U3" => "0 -2.6",
            "U4" => "0 -1.95",
            "U5" => "3.2 0",
            "D1" => "0 -1.4",
            "D2" | "D3" => "0 -1.6",
            "U6" => "0 -2.1",
            "Q1" | "Q3" | "Q5" => "0 3.55",
            "Q4" => "3 -5.8",
            "Q2" | "Q6" => "3.9 -2.1",
            "J1" | "J2" | "J3" => "0 -2.4",
            "J4" | "J5" => "0 -3.1",
            "J6" => "0 -1.6",
            "J7" => "0 1.55",
            _ => continue,
        };
        let (x, y) = offset.split_once(' ').unwrap();
        f.properties.insert("ref_at".into(), format!("{x} {}", -y.parse::<f64>().unwrap()));
    }
    let issues = check_drc(&board);
    for v in issues.iter().take(20) {
        eprintln!("{:?}: {:?} {}", v.position, v.rule, v.message);
    }
    let islands = net_islands(&board, &names);
    let open: Vec<_> = names.iter().filter(|n| islands[*n] != 1).collect();
    eprintln!(
        "{} parts; {} nets; {} segments; {} vias; {} DRC issues; split/absent: {:?}",
        board.footprints.len(),
        names.len(),
        board.traces.len(),
        board.vias.len(),
        issues.len(),
        open
    );
    if !issues.is_empty() || !open.is_empty() {
        return Err("not writing a failed board".into());
    }
    // KiCad's hole-to-hole floor, which A1 met by nudging. Here the source must already meet it.
    for (i, a) in board.vias.iter().enumerate() {
        for z in &board.vias[..i] {
            let gap = dist(a.position, z.position) - (a.drill + z.drill) / 2.;
            assert!(gap >= 0.5, "drill spacing {gap:.3} mm at {:?} / {:?}", a.position, z.position);
        }
    }

    check_trunks(&board);
    eprintln!("All eight trunk checks pass without traces under 0.70 mm; not a current rating.");
    assert_eq!(links(&board, WIDE), [true; 3]);
    for i in 0..3 {
        // The A2.0 return pair of each bridge capacitor, found by position.
        let (cx, cy) = [(43.85, 12.55), (33.85, 12.55), (24.22, 12.45)][i];
        let mut fault = board.clone();
        let n = fault.vias.len();
        fault.vias.retain(|v| !(v.net == "GND" && (v.position.y - cy).abs() < 1e-6 && ((v.position.x - cx).abs() - 0.5).abs() < 1e-6));
        assert_eq!(n - fault.vias.len(), 2);
        let mut want = [true; 3];
        want[i] = false;
        assert_eq!(links(&fault, 0.), want, "unexpected alternate return at C{}", 20 + i);
    }
    eprintln!("Wide cap links 3/3. All three return-pair removal controls passed.");
    let mut bad = board.clone();
    bad.traces.push(Trace {
        start: Vec2::new(17.55, 50.0),
        end: Vec2::new(8.4, 40.85),
        layer: In2Cu,
        width: 2.5,
        net: "VBUS48".into(),
        source: Some(CopperSource::Manual),
    });
    assert!(check_drc(&bad).iter().any(|v| v.rule == DrcRuleType::EdgeClearance && v.message.contains("VBUS48")));
    eprintln!("Negative control: original 2.5 mm J4 escape rejected by EdgeClearance.");

    // ---- A2.1: Kelvin sense and gate returns -------------------------------------------
    for (leg, qh, _, r, _, sh, _, sp, sn) in LEGS {
        for (net, pin, land) in [(format!("SP{leg}"), sp, 3), (format!("SN{leg}"), sn, 4)] {
            // The sense net is exactly one driver pin and one sense land: nothing else can load it.
            let pads: BTreeSet<_> = doc["schematic"]["nets"][&net].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
            assert_eq!(pads, BTreeSet::from([pad_id("U2", pin), pad_id(r, land)]), "{net}");
            // Removing its copper opens that net and no other.
            let mut cut = board.clone();
            cut.traces.retain(|t| t.net != net);
            cut.vias.retain(|v| v.net != net);
            let isl = net_islands(&cut, &names);
            let opened: Vec<_> = names.iter().filter(|n| isl[*n] != 1).cloned().collect();
            assert_eq!(opened, vec![net.clone()], "pickoff {net} is not the only path");
        }
        // A copper bridge from the low sense land to the shunt's ground land must be a short.
        let (a, z) = (pad_at(&board, r, 4).0, pad_at(&board, r, 2).0);
        let mut bridged = board.clone();
        bridged.traces.push(Trace { start: a, end: z, layer: FCu, width: 0.15, net: format!("SN{leg}"), source: Some(CopperSource::Manual) });
        assert!(
            check_drc(&bridged).iter().any(|v| format!("{:?}", v.rule) == "Short" && v.message.contains(&format!("SN{leg}")) && v.message.contains("GND")),
            "DRC accepted SN{leg} joined to GND at the shunt"
        );
        // SHx is the phase net by necessity. Its thin trace must land at the high FET's own
        // source pins, not on the lug or the low FET's tab.
        let phase = pad_at(&board, "U2", sh).1.unwrap();
        let (end, s) = route(&board, &phase, &pad_id("U2", sh), &(1..=3).map(|n| pad_id(qh, n)).collect::<Vec<_>>()).unwrap();
        assert!(s.wide <= 1.5, "SH{leg} shares {:.2} mm of power copper before {end}", s.wide);
    }
    eprintln!("Kelvin controls: 6 sense nets are single pin to single land, 6 single-pickoff removals open only their own net, 3 injected SN-to-GND bridges rejected as shorts, 3 SH returns land within 1.5 mm of a high-side source pad.");
    measure(&board);

    let dfm = check_dfm(&board, PcbFabProfile::Generic4Layer, None)?;
    let report = serde_json::to_value(&dfm)?;
    let failed: Vec<_> = report["rules"].as_array().unwrap().iter().filter(|r| r["passed"] == false).collect();
    eprintln!("Generic 4L errors {}, warning classes {}: {:?}", report["error_count"], report["warning_count"], failed.iter().map(|r| format!("{} x{}", r["rule"], r["violations"])).collect::<Vec<_>>());
    if let Some(path) = std::env::var_os("TORC_DFM") {
        std::fs::write(path, serde_json::to_string_pretty(&dfm)?)?;
    }
    assert_eq!(report["error_count"], 0);
    assert!(failed.iter().all(|r| r["rule"] == "via_in_pad"));

    let label = "torc Si A2.1 / DRIVER AND SENSE STUDY / NO FAB";
    doc.as_object_mut().unwrap().remove("pcb");
    doc["schematic"]["title"] = json!(label);
    for c in doc["schematic"]["components"].as_array_mut().unwrap() {
        let r = c["ref"].as_str().unwrap();
        let f = board.footprints.iter().find(|f| f.reference == r).unwrap();
        let labels: Vec<_> = match r {
            "U1" => "VBAT PC13 PC14 PC15 PF0 PF1 NRST PA0 PA1 PA2 PA3 PA4 PA5 PA6 PA7 PC4 PB0 PB1 PB2 VREF+ VDDA PB10 VDD PB11 PB12 PB13 PB14 PB15 PC6 PA8 PA9 PA10 PA11 PA12 VDD PA13 PA14 PA15 PC10 PC11 PB3 PB4 PB5 PB6 PB7 PB8_BOOT0 PB9 VDD VSS_EP",
            "U2" => "CPL CPH VM VDRAIN VCP GHA SHA GLA SPA SNA SNB SPB GLB SHB GHB GHC SHC GLC SPC SNC SOC SOB SOA VREF AGND nFAULT SDO SDI SCLK nSCS ENABLE INHA INLA INHB INLB INHC INLC DVDD GND VGLS EP",
            "U3" => "SSD A Z MOSI CS B MISO GND PWM TEST MGL SCLK VDD NC SSCK MGH EP",
            "U4" => "TXD GND VCC RXD VIO CANL CANH STB",
            "U5" => "IN GND EN NC OUT",
            "U6" => "VIN GND OUT",
            "D1" | "D2" | "D3" | "D4" => "A K",
            "J4" | "J5" => "VBUS48 GND CAN_H CAN_L",
            "J6" => "GND USB5 CC1 SBU DP DM DP DM CC2 SBU USB5 GND",
            "J7" => "VREF SWDIO SWCLK NRST GND",
            "R20" | "R21" | "R22" => "F+ F- S+ S-",
            _ if r.starts_with('Q') => "S S S G D",
            _ => "",
        }
        .split_whitespace()
        .collect();
        let pins: Vec<_> = f
            .pads
            .iter()
            .map(|p| {
                let n = p.number.parse::<usize>().unwrap();
                let name = labels.get(n - 1).copied().unwrap_or(&p.number);
                let typ = match (r, n) {
                    ("J4", 1 | 2) | ("J6", 2) | ("D3", 2) => "PowerOutput",
                    ("U1", 1 | 20 | 21 | 23 | 35 | 48 | 49) | ("U2", 3 | 24 | 25 | 39 | 41) | ("U3", 8 | 13 | 17) | ("U4", 2 | 3 | 5) | ("U5" | "U6", 1 | 2) => "PowerInput",
                    ("U2", 5 | 38 | 40) | ("U5", 5) | ("U6", 3) => "PowerOutput",
                    ("U2", 6 | 8 | 13 | 15 | 16 | 18 | 21..=23) | ("U3", 1..=3 | 6 | 9 | 11 | 16) | ("U4", 4) => "Output",
                    ("U3", 7) => "TriState",
                    ("U2", 26 | 27) => "OpenCollector",
                    ("U5", 4) | ("U3", 14) => "NotConnected",
                    ("U2", 4 | 7 | 9..=12 | 14 | 17 | 19 | 20 | 28..=37) | ("U3", 4 | 5 | 10 | 12 | 15) | ("U4", 1 | 8) | ("U5", 3) => "Input",
                    ("U1", _) | ("U4", 6 | 7) => "Bidirectional",
                    _ => "Passive",
                };
                json!({"number":p.number,"name":name,"pin_type":typ,"position":{"x":0.0,"y":0.0}})
            })
            .collect();
        c["pins"] = json!(pins);
        c["position"] = json!({"x":0.0,"y":0.0});
    }
    doc["nodes"] = json!({"1":{"id":1,"name":label,"op":{"type":"PcbBoard","board":board}}});
    doc["materials"] = json!({"__pcb_fr4__":{"name":"__pcb_fr4__","color":[0.055,0.06,0.067],"roughness":0.6,"metallic":0}});
    doc["roots"] = json!([{"root":1,"material":"__pcb_fr4__"}]);
    doc["partIds"] = json!({"1":"0:1"});
    serde_json::to_writer(std::io::stdout(), &doc)?;
    Ok(())
}
