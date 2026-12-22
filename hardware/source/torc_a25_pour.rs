//! torc A2.4: ground (In1) and switched-bus VM (In2) pours over the routed copper, and the A2.2
//! DC sheet solve to score them. Derived from torc_a22.rs with the bus net and the 57 mm outline
//! changed; VM is fed from the protection FET Q8, ground returns to J4 and J5.
//! Reads the routed board on stdin (nodes.1.op.board), writes the poured document to stdout.
use serde_json::{json, Value};
use vcad_ecad_pcb::copper_pour::fill_zones;
use vcad_ecad_pcb::dfm::{check_dfm, PcbFabProfile};
use vcad_ecad_pcb::drc::{check_drc, net_islands};
use vcad_ir::ecad::{
    PadShape, PadType, Pcb,
    PcbLayer::{self, *},
    ThermalReliefStyle, Zone,
};
use vcad_ir::Vec2;

const LAYERS: [PcbLayer; 4] = [FCu, In1Cu, In2Cu, BCu];
/// Layer heights (mm) from the stackup: 0.2 / 1.06 / 0.2 mm dielectric, 35 um copper.
const Z: [f64; 4] = [0., -0.235, -1.33, -1.565];
const H: f64 = 0.2; // cell, mm
const N: usize = 300; // 60 mm board
const RHO: f64 = 1.72e-8; // ohm m, copper at 20 C
const T_CU: f64 = 35e-6;
const T_PLATE: f64 = 20e-6; // ASSUMED barrel plating
/// Pour to foreign copper, mm. 0.40 is the requirement. The pour approximates round voids
/// with chords that cut up to 5 um inside (KiCad measured 0.395 mm when 0.40 was asked), so
/// ask for 0.41 and let the KiCad export declare 0.40.
const CLEAR: f64 = 0.44;
// MA732 die about 0.5 mm into the package (ASSUMED). A2.5 moved U3 to the rana (front) side to read the
// magnet through the floor, so the die sits above F.Cu (A2.4: rear, z -2.1). main() checks U3 is there.
const SENSOR: (f64, f64, f64) = (30., 30., 0.535);

fn zone(net: &str, layer: PcbLayer, holes: Vec<Vec<Vec2>>) -> Zone {
    // Board is 60 mm round about (30, 30). Stay 0.8 mm inside the edge.
    let outline: Vec<Vec2> = (0..120).map(|i| (i as f64) * std::f64::consts::TAU / 120.).map(|a| Vec2::new(30. + 28.1 * a.cos(), 30. + 28.1 * a.sin())).collect();
    let mut z: Zone = serde_json::from_value(json!({"net": net, "layer": layer, "clearance": CLEAR, "outline": outline, "minArea": 0.8, "priority": 1})).unwrap();
    z.thermal_relief = ThermalReliefStyle::Direct;
    z.holes = holes;
    z
}

fn inside(rings: &[Vec<Vec2>], x: f64, y: f64) -> bool {
    let mut c = false;
    for r in rings {
        for (a, b) in r.iter().zip(r.iter().cycle().skip(1)) {
            if (a.y > y) != (b.y > y) && x < (b.x - a.x) * (y - a.y) / (b.y - a.y) + a.x {
                c = !c;
            }
        }
    }
    c
}

/// Copper of one net as a cell mask per layer, plus vertical links (cell, upper layer, siemens).
struct Net {
    mask: Vec<Vec<bool>>,
    /// Cells holding a connector pin barrel.
    pins: Vec<usize>,
    links: Vec<(usize, usize, f64)>,
}
fn cell(x: f64, y: f64) -> Option<usize> {
    let (i, j) = ((x / H).floor(), (y / H).floor());
    (i >= 0. && j >= 0. && (i as usize) < N && (j as usize) < N).then(|| j as usize * N + i as usize)
}
fn centre(c: usize) -> (f64, f64) {
    (((c % N) as f64 + 0.5) * H, ((c / N) as f64 + 0.5) * H)
}
fn pad_cells(b: &Pcb, r: &str, net: &str) -> Vec<(usize, usize)> {
    let f = b.footprints.iter().find(|f| f.reference == r).unwrap_or_else(|| panic!("{r}"));
    assert_eq!(f.rotation, 0.);
    let mut out = vec![];
    for p in f.pads.iter().filter(|p| p.net.as_deref() == Some(net)) {
        let (w, h) = match p.shape {
            PadShape::Circle { diameter } => (diameter, diameter),
            PadShape::Rect { width, height } | PadShape::Oval { width, height } | PadShape::RoundRect { width, height, .. } => (width, height),
            _ => (0.3, 0.3),
        };
        let (cx, cy) = (f.position.x + p.position.x, f.position.y + p.position.y);
        let layers: Vec<usize> = if p.pad_type == PadType::THT { vec![0, 1, 2, 3] } else { LAYERS.iter().enumerate().filter(|(_, l)| p.layers.contains(l)).map(|(i, _)| i).collect() };
        let (nx, ny) = ((w / H).ceil() as i64, (h / H).ceil() as i64);
        for l in layers {
            for j in -ny..=ny {
                for i in -nx..=nx {
                    let (x, y) = (cx + i as f64 * H / 2., cy + j as f64 * H / 2.);
                    if (x - cx).abs() <= w / 2. && (y - cy).abs() <= h / 2. {
                        if let Some(c) = cell(x, y) {
                            out.push((l, c));
                        }
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    assert!(!out.is_empty(), "{r} has no pad on {net}");
    out
}
fn raster(b: &Pcb, net: &str) -> Net {
    let fills = fill_zones(b);
    let mut mask = vec![vec![false; N * N]; 4];
    for (l, layer) in LAYERS.iter().enumerate() {
        let rings: Vec<Vec<Vec2>> = fills.iter().filter(|f| f.net == net && f.layer == *layer).flat_map(|f| f.polygons.clone()).collect();
        let tr: Vec<_> = b.traces.iter().filter(|t| t.net == net && t.layer == *layer).collect();
        for c in 0..N * N {
            let (x, y) = centre(c);
            let on_trace = tr.iter().any(|t| {
                let (dx, dy) = (t.end.x - t.start.x, t.end.y - t.start.y);
                let k = if dx == 0. && dy == 0. { 0. } else { (((x - t.start.x) * dx + (y - t.start.y) * dy) / (dx * dx + dy * dy)).clamp(0., 1.) };
                (x - t.start.x - k * dx).hypot(y - t.start.y - k * dy) <= (t.width / 2.).max(0.75 * H) // keep thin traces unbroken on the grid
            });
            mask[l][c] = on_trace || (!rings.is_empty() && inside(&rings, x, y));
        }
    }
    let mut links = vec![];
    let mut pins = vec![];
    let gaps = [0.2e-3, 1.06e-3, 0.2e-3];
    let mut barrel = |mask: &mut Vec<Vec<bool>>, p: Vec2, d: f64, drill: f64| {
        let n = (d / H).ceil() as i64;
        for l in 0..4 {
            for j in -n..=n {
                for i in -n..=n {
                    let (x, y) = (p.x + i as f64 * H / 2., p.y + j as f64 * H / 2.);
                    if (x - p.x).hypot(y - p.y) <= d / 2. {
                        if let Some(c) = cell(x, y) {
                            mask[l][c] = true;
                        }
                    }
                }
            }
        }
        if let Some(c) = cell(p.x, p.y) {
            for l in 0..3 {
                links.push((c, l, std::f64::consts::PI * drill * 1e-3 * T_PLATE / (RHO * gaps[l])));
            }
        }
    };
    for v in b.vias.iter().filter(|v| v.net == net) {
        barrel(&mut mask, v.position, v.diameter, v.drill);
    }
    for f in &b.footprints {
        for p in f.pads.iter().filter(|p| p.net.as_deref() == Some(net)) {
            let at = Vec2::new(f.position.x + p.position.x, f.position.y + p.position.y);
            if p.pad_type == PadType::THT {
                barrel(&mut mask, at, 1.2, 1.0); // ASSUMED 1 mm barrel for connector pins
                pins.extend(cell(at.x, at.y));
            }
        }
        if f.pads.iter().any(|p| p.net.as_deref() == Some(net)) {
            for (l, c) in pad_cells(b, &f.reference, net) {
                mask[l][c] = true;
            }
        }
    }
    Net { mask, pins, links }
}

/// Solve with `src` cells tied together carrying 1 A and `snk` cells tied to 0 V.
/// Returns (resistance in ohms, node potentials).
fn solve(n: &Net, src: &[(usize, usize)], snk: &[(usize, usize)]) -> (f64, Vec<f64>) {
    let g = T_CU / RHO; // siemens per square
    let tie = 1e6;
    let m = 4 * N * N;
    let id = |l: usize, c: usize| l * N * N + c;
    let on = |l: usize, c: usize| n.mask[l][c];
    let s = m; // source supernode
    let mut vert: Vec<Vec<(usize, f64)>> = vec![vec![]; m + 1];
    for &(c, l, k) in &n.links {
        if on(l, c) && on(l + 1, c) {
            vert[id(l, c)].push((id(l + 1, c), k));
            vert[id(l + 1, c)].push((id(l, c), k));
        }
    }
    let mut gnd = vec![0.; m + 1];
    for &(l, c) in snk {
        gnd[id(l, c)] = tie;
    }
    for &(l, c) in src {
        vert[id(l, c)].push((s, tie));
        vert[s].push((id(l, c), tie));
    }
    let apply = |x: &[f64], y: &mut [f64], diag: &mut [f64], want_diag: bool| {
        for l in 0..4 {
            for c in 0..N * N {
                if !on(l, c) {
                    continue;
                }
                let i = id(l, c);
                let (cx, cy) = (c % N, c / N);
                let (mut acc, mut d) = (gnd[i] * x[i], gnd[i]);
                let mut nb = |ok: bool, c2: usize| {
                    if ok && on(l, c2) {
                        acc += g * (x[i] - x[id(l, c2)]);
                        d += g;
                    }
                };
                nb(cx > 0, c.wrapping_sub(1));
                nb(cx + 1 < N, c + 1);
                nb(cy > 0, c.wrapping_sub(N));
                nb(cy + 1 < N, c + N);
                for &(j, k) in &vert[i] {
                    acc += k * (x[i] - x[j]);
                    d += k;
                }
                y[i] = acc;
                if want_diag {
                    diag[i] = if d > 0. { d } else { 1. };
                }
            }
        }
        let (mut acc, mut d) = (0., 0.);
        for &(j, k) in &vert[s] {
            acc += k * (x[s] - x[j]);
            d += k;
        }
        y[s] = acc;
        if want_diag {
            diag[s] = d;
        }
    };
    let mut x = vec![0.; m + 1];
    let mut diag = vec![1.; m + 1];
    let mut r = vec![0.; m + 1];
    apply(&x, &mut r, &mut diag, true);
    let mut bvec = vec![0.; m + 1];
    bvec[s] = 1.;
    for i in 0..=m {
        r[i] = bvec[i] - r[i];
    }
    let mut zv: Vec<f64> = r.iter().zip(&diag).map(|(a, d)| a / d).collect();
    let mut p = zv.clone();
    let mut rz: f64 = r.iter().zip(&zv).map(|(a, b)| a * b).sum();
    let mut ap = vec![0.; m + 1];
    let mut scratch = vec![0.; 0];
    for it in 0..40000 {
        apply(&p, &mut ap, &mut scratch, false);
        let pap: f64 = p.iter().zip(&ap).map(|(a, b)| a * b).sum();
        if pap == 0. {
            break;
        }
        let alpha = rz / pap;
        for i in 0..=m {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
        }
        let rn: f64 = r.iter().map(|a| a * a).sum::<f64>().sqrt();
        assert!(rn.is_finite(), "sheet solve diverged");
        if rn < 1e-9 {
            break;
        }
        assert!(it < 39999, "sheet solve did not converge: residual {rn:e}");
        for i in 0..=m {
            zv[i] = r[i] / diag[i];
        }
        let rz2: f64 = r.iter().zip(&zv).map(|(a, b)| a * b).sum();
        let beta = rz2 / rz;
        rz = rz2;
        for i in 0..=m {
            p[i] = zv[i] + beta * p[i];
        }
    }
    assert!(x[s].is_finite() && x[s] > 0. && x[s] < 10., "terminals are not joined by copper");
    (x[s], x)
}

/// In-plane flux density (tesla per amp, x and y) at the encoder from the in-plane sheet
/// currents of one solution. Via currents are left out.
fn field(n: &Net, v: &[f64]) -> (f64, f64) {
    let g = T_CU / RHO;
    let (mut bx, mut by) = (0., 0.);
    for l in 0..4 {
        for c in 0..N * N {
            if !n.mask[l][c] {
                continue;
            }
            let (x, y) = centre(c);
            let i = l * N * N + c;
            for (c2, dx, dy) in [(c + 1, H, 0.), (c + N, 0., H)] {
                if (dx > 0. && c % N + 1 >= N) || (dy > 0. && c / N + 1 >= N) || !n.mask[l][c2] {
                    continue;
                }
                let cur = g * (v[i] - v[l * N * N + c2]); // amps from c to c2
                let (rx, ry, rz) = ((SENSOR.0 - x - dx / 2.) * 1e-3, (SENSOR.1 - y - dy / 2.) * 1e-3, (SENSOR.2 - Z[l]) * 1e-3);
                let r3 = (rx * rx + ry * ry + rz * rz).powf(1.5);
                // dl x r, with dl in the plane
                let (lx, ly) = (dx * 1e-3, dy * 1e-3);
                bx += 1e-7 * cur * (ly * rz) / r3;
                by += 1e-7 * cur * (-lx * rz) / r3;
            }
        }
    }
    (bx, by)
}

/// Copper reachable from `from` through in-plane neighbours and barrels.
fn reach(n: &Net, from: &[(usize, usize)]) -> Vec<Vec<bool>> {
    let mut seen = vec![vec![false; N * N]; 4];
    let mut vert: std::collections::HashMap<(usize, usize), Vec<usize>> = Default::default();
    for &(c, l, _) in &n.links {
        vert.entry((l, c)).or_default().push(l + 1);
        vert.entry((l + 1, c)).or_default().push(l);
    }
    let mut q: Vec<(usize, usize)> = from.iter().copied().filter(|&(l, c)| n.mask[l][c]).collect();
    for &(l, c) in &q {
        seen[l][c] = true;
    }
    while let Some((l, c)) = q.pop() {
        let (cx, cy) = (c % N, c / N);
        let mut go = |l2: usize, c2: usize, q: &mut Vec<(usize, usize)>| {
            if n.mask[l2][c2] && !seen[l2][c2] {
                seen[l2][c2] = true;
                q.push((l2, c2));
            }
        };
        if cx > 0 { go(l, c - 1, &mut q); }
        if cx + 1 < N { go(l, c + 1, &mut q); }
        if cy > 0 { go(l, c - N, &mut q); }
        if cy + 1 < N { go(l, c + N, &mut q); }
        if let Some(ls) = vert.get(&(l, c)) {
            for &l2 in ls { go(l2, c, &mut q); }
        }
    }
    seen
}

/// The most loaded via segment: (amps per amp of load, x, y, upper layer index, ohms).
fn hot(n: &Net, v: &[f64]) -> (f64, f64, f64, usize, f64) {
    let mut best = (0., 0., 0., 0, 0.);
    for &(c, l, k) in &n.links {
        if !n.pins.contains(&c) && n.mask[l][c] && n.mask[l + 1][c] {
            let i = (k * (v[l * N * N + c] - v[(l + 1) * N * N + c])).abs();
            if i > best.0 {
                let (x, y) = centre(c);
                best = (i, x, y, l, 1. / k);
            }
        }
    }
    best
}

/// (largest barrel current, barrels above `limit`, peak in-plane current per mm) per amp.
fn stress(n: &Net, v: &[f64], limit: f64) -> (f64, usize, f64) {
    let g = T_CU / RHO;
    let mut per: std::collections::HashMap<usize, f64> = Default::default();
    for &(c, l, k) in &n.links {
        // Connector pins are 1 mm barrels; only plated vias are scored here.
        if !n.pins.contains(&c) && n.mask[l][c] && n.mask[l + 1][c] {
            let i = (k * (v[l * N * N + c] - v[(l + 1) * N * N + c])).abs();
            let e = per.entry(c).or_default();
            *e = e.max(i);
        }
    }
    let mut sheet = 0f64;
    for l in 0..4 {
        for c in 0..N * N {
            if !n.mask[l][c] { continue; }
            if c % N + 1 < N && n.mask[l][c + 1] { sheet = sheet.max((g * (v[l * N * N + c] - v[l * N * N + c + 1])).abs()); }
            if c / N + 1 < N && n.mask[l][c + N] { sheet = sheet.max((g * (v[l * N * N + c] - v[l * N * N + c + N])).abs()); }
        }
    }
    (per.values().fold(0f64, |a, b| a.max(*b)), per.values().filter(|i| **i > limit).count(), sheet / H)
}

/// Add through vias joining a net's front copper to its pour near the named parts. Only where
/// the whole land sits on that net's front copper, off every pad, and clear of all other
/// copper on every layer. Returns how many were placed.
fn stitch(b: &mut Pcb, net: &str, near: &[&str], reach_mm: f64) -> usize {
    const DIA: f64 = 0.6;
    const DRILL: f64 = 0.3;
    let own = raster(b, net);
    let centres: Vec<Vec2> = near.iter().map(|r| b.footprints.iter().find(|f| f.reference == *r).unwrap().position).collect();
    let seg = |p: Vec2, a: Vec2, z: Vec2| {
        let (dx, dy) = (z.x - a.x, z.y - a.y);
        let k = if dx == 0. && dy == 0. { 0. } else { (((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy)).clamp(0., 1.) };
        (p.x - a.x - k * dx).hypot(p.y - a.y - k * dy)
    };
    let mut template = b.vias.iter().find(|v| v.net == net).unwrap().clone();
    template.diameter = DIA;
    template.drill = DRILL;
    let mut placed = 0;
    for j in 0..240 {
        for i in 0..240 {
            let p = Vec2::new(i as f64 * 0.25, j as f64 * 0.25);
            if !centres.iter().any(|c| (c.x - p.x).hypot(c.y - p.y) <= reach_mm) || (p.x - 30.).hypot(p.y - 30.) > 27.0 {
                continue;
            }
            let on_front = [(0., 0.), (0.3, 0.), (-0.3, 0.), (0., 0.3), (0., -0.3)].iter().all(|(dx, dy)| cell(p.x + dx, p.y + dy).map_or(false, |c| own.mask[0][c]));
            // Off every pad, or well inside a large land of the same net (a FET tab or a shunt
            // force land) on a 1.5 mm pitch (lands of 1.2 to 2 mm take what fits): those are filled and capped with the other in-pad vias.
            let off_pads = b.footprints.iter().all(|f| {
                f.pads.iter().all(|pad| {
                    let (w, h) = match pad.shape {
                        PadShape::Circle { diameter } => (diameter, diameter),
                        PadShape::Rect { width, height } | PadShape::Oval { width, height } | PadShape::RoundRect { width, height, .. } => (width, height),
                        _ => (1., 1.),
                    };
                    let (ax, ay) = ((p.x - f.position.x - pad.position.x).abs(), (p.y - f.position.y - pad.position.y).abs());
                    let pitch_ok = if w.min(h) >= 2. { i % 6 == 0 && j % 6 == 0 } else { true };
                    let in_big_own = pad.net.as_deref() == Some(net) && w.min(h) >= 1.2 && ax <= w / 2. - 0.35 && ay <= h / 2. - 0.35 && pitch_ok;
                    in_big_own || ax > w / 2. + 0.65 || ay > h / 2. + 0.65
                })
            });
            let clear_traces = b.traces.iter().filter(|t| t.net != net).all(|t| seg(p, t.start, t.end) >= t.width / 2. + DIA / 2. + 0.45);
            let clear_vias = b.vias.iter().all(|v| (v.position.x - p.x).hypot(v.position.y - p.y) >= (v.drill + DRILL) / 2. + 0.7);
            if on_front && off_pads && clear_traces && clear_vias {
                let mut v = template.clone();
                v.position = p;
                b.vias.push(v);
                placed += 1;
            }
        }
    }
    placed
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut doc: Value = serde_json::from_reader(std::io::stdin())?;
    let mut b: Pcb = serde_json::from_value(doc["nodes"]["1"]["op"]["board"].take())?;
    let u3 = b.footprints.iter().find(|f| f.reference == "U3").ok_or("no U3")?;
    if !u3.front || (u3.position.x - SENSOR.0).hypot(u3.position.y - SENSOR.1) > 1e-6 {
        return Err(format!("U3 at ({}, {}) front {}: the field solve assumes the front at ({}, {})", u3.position.x, u3.position.y, u3.front, SENSOR.0, SENSOR.1).into());
    }
    let baseline = std::env::args().nth(1).as_deref() == Some("measure");
    assert!(b.zones.is_empty());
    let (traces, vias) = (b.traces.len(), b.vias.len());
    if !baseline {
        // Round void under the encoder so supply and return split around it. Without it the
        // return passes under the sensor: 10.1 uT/A against 1.8 with a 5 mm void, and 1.7 with
        // 8 mm at 0.15 mOhm more. TORC_VOID overrides the radius (0 for none).
        // On the 57 mm board the leg B shunt ground vias sit at y 25.7, inside a full 5 mm circle, which
        // left that leg returning through a signal-width track (15.5 mOhm measured in this solve). The
        // void is cut flat at TORC_VOID_TOP so the plane reaches them.
        let top = std::env::var("TORC_VOID_TOP").ok().and_then(|r| r.parse::<f64>().ok()).unwrap_or(27.2);
        let void: Vec<Vec<Vec2>> = Some(std::env::var("TORC_VOID").ok().and_then(|r| r.parse::<f64>().ok()).unwrap_or(5.)).filter(|r| *r > 0.).map(|r| vec![(0..48).map(|i| (i as f64) * std::f64::consts::TAU / 48.).map(|a| Vec2::new(30. + r * a.cos(), (30. + r * a.sin()).max(top))).collect()]).unwrap_or_default();
        b.zones.push(zone("GND", In1Cu, void.clone()));
        b.zones.push(zone("VM", In2Cu, void));
        let sb = stitch(&mut b, "VM", &["Q1", "Q3", "Q5", "C20", "C21", "C22"], 5.);
        let sg = stitch(&mut b, "GND", &["R20", "R21", "R22", "C20", "C21", "C22"], 5.);
        eprintln!("stitching vias added (0.6 mm land, 0.3 mm drill, through): {sb} on VBUS48 near the high-side drains, {sg} on GND near the shunts and bridge capacitors");
        let names: Vec<_> = b.nets.iter().map(|n| n.name.clone()).collect();
        let issues = check_drc(&b);
        for v in issues.iter().take(20) {
            eprintln!("{:?}: {:?} {}", v.position, v.rule, v.message);
        }
        let isl = net_islands(&b, &names);
        let open: Vec<_> = names.iter().filter(|n| isl[*n] != 1).collect();
        let rev = std::env::var("TORC_REV").unwrap_or_else(|_| "A2.2".into());
        eprintln!("{rev}: {} segments and {} vias carried from {}; 2 pours added; {} vias now; {} DRC issues; split/absent: {:?}", traces, vias, if rev == "A2.2" { "A2.1 unchanged" } else { "the Loon source" }, b.vias.len(), issues.len(), open);
        for z in fill_zones(&b) {
            let area: f64 = z.polygons.iter().map(|p| p.iter().zip(p.iter().cycle().skip(1)).map(|(a, c)| (a.x * c.y - a.y * c.x) * 0.5).sum::<f64>()).sum();
            eprintln!("pour {} {:?}: {} rings, {:.0} mm2 net of voids, of 2481 mm2 pour outline", z.net, z.layer, z.polygons.len(), area);
        }
        let dfm = check_dfm(&b, PcbFabProfile::Generic4Layer, None)?;
        let dv = serde_json::to_value(&dfm)?;
        let failed: Vec<_> = dv["rules"].as_array().unwrap().iter().filter(|r| r["passed"] == false).map(|r| format!("{} x{}", r["rule"], r["violations"])).collect();
        eprintln!("Generic 4L errors {}, warning classes {}: {:?}", dv["error_count"], dv["warning_count"], failed);
        if let Ok(path) = std::env::var("TORC_DFM") {
            std::fs::write(path, serde_json::to_vec_pretty(&dv)?)?;
        }
        // No courtyard overlap is allowed since J1 moved to the rear.
        let rest = issues.iter().filter(|i| !(i.message.starts_with("courtyards of") && [""; 0].iter().any(|p| i.message.contains(p)))).count();
        eprintln!("known courtyard overlaps: {}; other DRC issues: {rest}", issues.len() - rest);
        for i in issues.iter().filter(|i| !i.message.starts_with("Same-net")).take(60) {
            eprintln!("issue {:?} {}", i.position, i.message);
        }
        eprintln!("open {:?}", open);
        if (rest != 0 || !open.is_empty()) && std::env::var("TORC_FORCE").is_err() {
            return Err("not writing a failed board".into());
        }
    }
    let bus = raster(&b, "VM");
    let gnd = raster(&b, "GND");
    // TORC_MASK=DIR writes each plane raster as a PGM (0.2 mm cells) for looking at necks.
    if let Ok(dir) = std::env::var("TORC_MASK") {
        for (name, n) in [("VM", &bus), ("GND", &gnd)] {
            for l in 0..4 {
                let px: Vec<u8> = n.mask[l].iter().map(|m| if *m { 255 } else { 0 }).collect();
                let mut f = format!("P5 {N} {N} 255\n").into_bytes();
                f.extend(px);
                std::fs::write(format!("{dir}/{name}-{l}.pgm"), f)?;
            }
        }
    }
    for (name, n) in [("VM", &bus), ("GND", &gnd)] {
        eprintln!("{name} copper by layer, mm2: {:?}", n.mask.iter().map(|m| (m.iter().filter(|x| **x).count() as f64 * H * H).round()).collect::<Vec<_>>());
    }
    // Ground under the commutation loop of each leg: cap, high FET, low FET, shunt.
    for (leg, parts, cap) in [("A", ["Q1", "Q2", "R20"], "C20"), ("B", ["Q3", "Q4", "R21"], "C21"), ("C", ["Q5", "Q6", "R22"], "C22")] {
        let mut pts: Vec<Vec2> = parts.iter().chain([&cap]).map(|r| b.footprints.iter().find(|f| f.reference == **r).unwrap().position).collect();
        pts.sort_by(|a, c| a.x.total_cmp(&c.x));
        let (x0, x1) = (pts[0].x - 1., pts[3].x + 1.);
        let (y0, y1) = (pts.iter().map(|p| p.y).fold(f64::MAX, f64::min) - 1., pts.iter().map(|p| p.y).fold(f64::MIN, f64::max) + 1.);
        let (mut all, mut cu) = (0, 0);
        for c in 0..N * N {
            let (x, y) = centre(c);
            if x >= x0 && x <= x1 && y >= y0 && y <= y1 {
                all += 1;
                cu += gnd.mask[1][c] as usize;
            }
        }
        let (r, v) = solve(&gnd, &pad_cells(&b, parts[2], "GND"), &pad_cells(&b, cap, "GND"));
        // Return current crossing the line midway up the box, and how much of it is on In1 inside the box.
        let row = (((y0 + y1) / 2.) / H) as usize;
        let g = T_CU / RHO;
        let (mut tot, mut under) = (0., 0.);
        for l in 0..4 {
            for i in 0..N {
                let (c, c2) = (row * N + i, (row + 1) * N + i);
                if gnd.mask[l][c] && gnd.mask[l][c2] {
                    let cur = (g * (v[l * N * N + c] - v[l * N * N + c2])).abs();
                    tot += cur;
                    let x = (i as f64 + 0.5) * H;
                    if l == 1 && x >= x0 && x <= x1 { under += cur; }
                }
            }
        }
        let mut slots: Vec<String> = b.traces.iter().filter(|t| t.layer == In1Cu && t.net != "GND" && t.start.x.min(t.end.x) <= x1 && t.start.x.max(t.end.x) >= x0 && t.start.y.min(t.end.y) <= y1 && t.start.y.max(t.end.y) >= y0).map(|t| t.net.clone()).collect();
        slots.sort();
        slots.dedup();
        eprintln!("leg {leg} commutation loop: In1 ground covers {:.0}% of the {:.1} x {:.1} mm box around {cap}, {}, {}, {}; shunt ground to {cap} ground {:.2} mOhm; {:.0}% of the return crossing mid-box runs on In1 inside the box; other nets on In1 in the box: {:?}", 100. * cu as f64 / all as f64, x1 - x0, y1 - y0, parts[0], parts[1], parts[2], r * 1e3, 100. * under / tot, slots);
    }
    // Daisy chain through the board, J4 to J5: every layer and via of the net in the raster solve,
    // contact and connector resistance not included.
    {
        let vb = raster(&b, "VBUS48");
        let (rp, vp) = solve(&vb, &pad_cells(&b, "J4", "VBUS48"), &pad_cells(&b, "J5", "VBUS48"));
        // Return solved in the opposite direction so the two fields add as they would in use.
        let (rn, vn) = solve(&gnd, &pad_cells(&b, "J5", "GND"), &pad_cells(&b, "J4", "GND"));
        let (fp, fn_) = (field(&vb, &vp), field(&gnd, &vn));
        let both = (fp.0 + fn_.0).hypot(fp.1 + fn_.1);
        eprintln!("chain current, field at the encoder in plane: {:.1} uT/A (positive alone {:.1}, return alone {:.1}): {:.2} mT at 15 A, {:.2} degrees against 40 mT", both * 1e6, fp.0.hypot(fp.1) * 1e6, fn_.0.hypot(fn_.1) * 1e6, both * 15e3, (both * 15. / 40e-3).atan().to_degrees());
        eprintln!("chain through the board, J4 to J5: positive {:.2} mOhm, return {:.2} mOhm", rp * 1e3, rn * 1e3);
        for i in [8.0f64, 15., 30.] {
            eprintln!("  {i:.0} A through: {:.0} mV positive, {:.0} mV return, {:.2} W in board copper", i * rp * 1e3, i * rn * 1e3, i * i * (rp + rn));
        }
    }
    let tap = pad_cells(&b, "U2", "VM");
    let mut worst = (0f64, 0f64);
    // Raster check: all copper of each net reachable from the connector, tap included.
    for (name, n, net) in [("VM", &bus, "VM"), ("GND", &gnd, "GND")] {
        let seen = reach(n, &pad_cells(&b, if net == "VM" { "Q8" } else { "J4" }, net));
        let lost: Vec<f64> = (0..4).map(|l| (0..N * N).filter(|&c| n.mask[l][c] && !seen[l][c]).count() as f64 * H * H).collect();
        eprintln!("{name} raster: copper not reachable from its feed (Q8 for VM, J4 for GND) by layer, mm2: {:?}", lost.iter().map(|a| (a * 10.).round() / 10.).collect::<Vec<_>>());
        for l in 0..4 {
            let cells: Vec<usize> = (0..N * N).filter(|&c| n.mask[l][c] && !seen[l][c]).collect();
            if cells.is_empty() { continue; }
            // Each unreached island over 1 mm2, by size, with its centre.
            let mut done = std::collections::HashSet::new();
            let mut isl: Vec<(f64, f64, f64)> = vec![];
            for &c0 in &cells {
                if !done.insert(c0) { continue; }
                let (mut st, mut k, mut sx, mut sy) = (vec![c0], 0usize, 0f64, 0f64);
                while let Some(c) = st.pop() {
                    k += 1;
                    sx += (c % N) as f64 * H;
                    sy += (c / N) as f64 * H;
                    let (x, y) = (c % N, c / N);
                    for (dx, dy) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                        let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                        if nx < 0 || ny < 0 || nx >= N as i64 || ny >= N as i64 { continue; }
                        let m = ny as usize * N + nx as usize;
                        if n.mask[l][m] && !seen[l][m] && done.insert(m) { st.push(m); }
                    }
                }
                isl.push((k as f64 * H * H, sx / k as f64, sy / k as f64));
            }
            isl.sort_by(|a, b| b.0.total_cmp(&a.0));
            let big: Vec<String> = isl.iter().filter(|i| i.0 >= 1.).map(|i| format!("{:.1} mm2 at ({:.1}, {:.1})", i.0, i.1, i.2)).collect();
            eprintln!("  layer {l}: {} unreached islands; over 1 mm2: {:?}", isl.len(), big);
        }
        if net == "VM" {
            assert!(tap.iter().any(|&(l, c)| seen[l][c]), "VDRAIN tap is not joined to J4 in the raster");
        }
    }
    const VIA_A: f64 = 2.0; // ASSUMED planning limit per 0.25 mm barrel
    let mut stress_worst = (0f64, 0usize, 0f64);
    let mut by_net = [0f64; 2];
    let mut hottest = [(0., 0., 0., 0, 0.); 2];
    let mut fields: Vec<((f64, f64), (f64, f64))> = vec![];
    for (tag, srcs) in [("J4", vec!["J4"]), ("J4+J5", vec!["J4", "J5"])] {
        let src = pad_cells(&b, "Q8", "VM");
        let ret: Vec<_> = srcs.iter().flat_map(|j| pad_cells(&b, j, "GND")).collect();
        for (q, r) in [("Q1", "R20"), ("Q3", "R21"), ("Q5", "R22")] {
            let drain = pad_cells(&b, q, "VM");
            let (rb, vb) = solve(&bus, &src, &drain);
            let (rg, vg) = solve(&gnd, &pad_cells(&b, r, "GND"), &ret);
            let vt = tap.iter().map(|&(l, c)| vb[l * N * N + c]).sum::<f64>() / tap.len() as f64;
            // Supply current runs connector to drain; return current runs shunt to connector.
            let (fb, fg) = (field(&bus, &vb), field(&gnd, &vg));
            if tag == "J4" { fields.push((fb, fg)); }
            for (k, (n, v)) in [(&bus, &vb), (&gnd, &vg)].into_iter().enumerate() {
                let s = stress(n, v, VIA_A / 20.);
                by_net[k] = by_net[k].max(s.0);
                let h = hot(n, v);
                if h.0 > hottest[k].0 { hottest[k] = h; }
                stress_worst = (stress_worst.0.max(s.0), stress_worst.1.max(s.1), stress_worst.2.max(s.2));
            }
            let (bx, by) = (fb.0 + fg.0, fb.1 + fg.1);
            let bt = bx.hypot(by);
            eprintln!(
                "Q8 drain to {q} drain (return to {tag}) {:.2} mOhm; {r} ground back to {tag} {:.2} mOhm; VDRAIN tap sits {:.2} mOhm above the drain ({:.0} mV at 20 A, {:.0} at 60 A); field at the encoder {:.1} uT/A in plane (bus alone {:.1}, return alone {:.1})",
                rb * 1e3, rg * 1e3, vt * 1e3, vt * 20e3, vt * 60e3, bt * 1e6, fb.0.hypot(fb.1) * 1e6, fg.0.hypot(fg.1) * 1e6
            );
            worst = (worst.0.max((rb + rg) * 1e3), worst.1.max(bt * 1e6));
        }
    }
    eprintln!(
        "worst supply plus return {:.2} mOhm: {:.1} W at 20 A, {:.0} W at 60 A in board copper. Worst encoder field {:.1} uT/A: {:.2} mT at 20 A, {:.2} mT at 60 A; against the MA732 datasheet minimum of 40 mT that is {:.2} and {:.2} degrees worst case.",
        worst.0, worst.0 * 0.4, worst.0 * 3.6, worst.1, worst.1 * 0.02, worst.1 * 0.06,
        (worst.1 * 0.02 / 40.).atan().to_degrees(), (worst.1 * 0.06 / 40.).atan().to_degrees()
    );
    let mut cross = 0f64;
    for (i, a) in fields.iter().enumerate() {
        for (j, z) in fields.iter().enumerate() {
            if i != j { cross = cross.max((a.0 .0 + z.1 .0).hypot(a.0 .1 + z.1 .1)); }
        }
    }
    let lead = |n: &str| { let f = b.footprints.iter().find(|f| f.reference == "J1").unwrap(); let q = f.pads.iter().find(|p| p.number == n).unwrap().position; let p = Vec2::new(f.position.x + q.x, f.position.y + q.y); 1e-7 / ((p.x - SENSOR.0).hypot(p.y - SENSOR.1) * 1e-3) * 1e6 };
    eprintln!("field, in on one leg and back through another (J4 feed): worst {:.1} uT/A from the pours. For scale, a phase lead leaving square to the board as a half-infinite wire gives {:.1} / {:.1} / {:.1} uT/A at the sensor from J1 pins 1 / 2 / 3 (not in the solve; the three sum toward zero only as far as their distances match).", cross * 1e6, lead("1"), lead("2"), lead("3"));
    eprintln!("largest via current at 20 A: {:.1} A on VBUS48, {:.1} A on GND", by_net[0] * 20., by_net[1] * 20.);
    for (name, h) in [("VM", hottest[0]), ("GND", hottest[1])] {
        eprintln!("  {name} worst segment at ({:.1}, {:.1}) between {:?} and {:?}: {:.2} mOhm of barrel, {:.0} mW at 20 A, {:.0} A/mm2 in the plating", h.1, h.2, LAYERS[h.3], LAYERS[h.3 + 1], h.4 * 1e3, h.0 * h.0 * 400. * h.4 * 1e3, h.0 * 20. * h.4 / (RHO * [0.2e-3, 1.06e-3, 0.2e-3][h.3]) * 1e-6);
    }
    eprintln!("largest barrel current {:.2} A per amp of load ({:.1} A at 20 A); barrels above {VIA_A} A at 20 A in the worst solve: {}; peak sheet current {:.2} A/mm per amp ({:.1} A/mm at 20 A)", stress_worst.0, stress_worst.0 * 20., stress_worst.1, stress_worst.2, stress_worst.2 * 20.);
    if !baseline {
        doc["nodes"]["1"]["op"]["board"] = serde_json::to_value(&b)?;
        doc["nodes"]["1"]["name"] = match std::env::var("TORC_REV") {
            Ok(r) => json!(format!("torc {r} / ROUTED STUDY / NO FAB")),
            Err(_) => json!("torc Si A2.2 / POUR STUDY / NO FAB"),
        };
        serde_json::to_writer(std::io::stdout(), &doc)?;
    }
    Ok(())
}
