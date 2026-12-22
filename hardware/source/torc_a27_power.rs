//! DC resistance / drop / loss of torc-a27's high-current paths on the shipped copper.
//!
//! DRC proves a net is connected, not that it can carry current. This reads the .kicad_pcb
//! (tracks, vias, pads and the *filled* zone polygons), rasterises each net on all four layers,
//! solves the DC potential with conjugate gradients and prints R, drop and power per path.
//! Each path is solved again without signal-width tracks (< 0.3 mm): if that opens the path or
//! raises R by > 25 %, a signal track is carrying power and the path is a BLOCKER.
//!
//! Assumptions: copper from the board stackup (2 oz outer, 1 oz inner), 20 um via plating, vias
//! not filled, 20 C resistivity for R and 100 C for drop/power. Component pads are equipotential
//! (soldered lead). DC only: no skin effect, no capacitor ripple current.
//!
//! Grid error: exact on axis-aligned tracks; a lone diagonal track reads high (0.15 mm: up to 31 %
//! at 0.05, 13 % at 0.025), so thin necks err on the pessimistic side. See --self-test.
//!
//! Usage: power_a27 <board.kicad_pcb> [grid_mm=0.05]     power_a27 --self-test
//! One path on any board: power_a27 <board> <grid> <net> <src pads a+b> <sink pads> [name:cu_mm:dielectric_below_mm,...]

use std::collections::{BTreeMap, HashMap};
use vcad_ecad_pcb::geometry::pad_world_position;
use vcad_ecad_symbols::parse_kicad_pcb;
use vcad_ir::ecad::{PadShape, PadType, Pcb, PcbLayer};

const RHO20: f64 = 1.72e-5; // ohm mm
const HOT: f64 = 1.0 + 0.00393 * 80.0; // 100 C / 20 C
const PLATING: f64 = 0.020;

/// Copper layers top to bottom: KiCad name, copper thickness, dielectric below (mm).
struct Stack {
    names: Vec<String>,
    cu: Vec<f64>,
    di: Vec<f64>,
}
static STACK: std::sync::OnceLock<Stack> = std::sync::OnceLock::new();
fn stack() -> &'static Stack {
    // torc-a27: 2 oz outer, 1 oz inner, 1.6 mm.
    STACK.get_or_init(|| Stack {
        names: ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"].map(String::from).to_vec(),
        cu: vec![0.070, 0.035, 0.035, 0.070],
        di: vec![0.2, 1.06, 0.2],
    })
}
const SIGNAL_W: f64 = 0.3;
const THREADS: usize = 4;

type P = (f64, f64);
#[derive(Clone)]
enum Shape {
    Cap(P, P, f64),
    Poly(Vec<P>),
}
#[derive(Clone)]
struct Item {
    layers: Vec<usize>,
    shape: Shape,
}
struct ViaI {
    c: P,
    drill: f64,
    dia: f64,
}
#[derive(Default)]
struct NetCu {
    items: Vec<Item>,
    signal: Vec<Item>,
    vias: Vec<ViaI>,
    pads: HashMap<String, Vec<(Item, Option<(P, f64)>)>>,
}

fn layer_ix(l: &PcbLayer) -> Option<usize> {
    let d = format!("{l:?}"); // FCu, In1Cu, BCu
    stack().names.iter().position(|n| n.replace('.', "") == d)
}

/// `filled_polygon`s of every zone: (net, layer, outline). KiCad bridges holes into the outline.
fn fills(text: &str) -> Vec<(String, usize, Vec<P>)> {
    let (mut out, mut net) = (vec![], String::new());
    let (mut in_fill, mut layer, mut pts) = (false, 0usize, vec![]);
    let quoted = |s: &str| s.split('"').nth(1).unwrap_or("").to_string();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("(net_name ") {
            net = quoted(t);
        } else if t.starts_with("(filled_polygon") {
            in_fill = true;
            pts = vec![];
        } else if in_fill && t.starts_with("(layer ") {
            layer = stack().names.iter().position(|l| *l == quoted(t)).expect("copper layer");
        } else if in_fill && line == "\t\t)" {
            out.push((net.clone(), layer, std::mem::take(&mut pts)));
            in_fill = false;
        }
        if in_fill {
            for s in t.split("(xy ").skip(1) {
                let mut n = s.split(')').next().unwrap().split_whitespace().map(|v| v.parse::<f64>().unwrap());
                pts.push((n.next().unwrap(), n.next().unwrap()));
            }
        }
    }
    out
}

fn collect(pcb: &Pcb, text: &str) -> BTreeMap<String, NetCu> {
    let mut m: BTreeMap<String, NetCu> = BTreeMap::new();
    for t in &pcb.traces {
        let Some(l) = layer_ix(&t.layer) else { continue };
        let it = Item { layers: vec![l], shape: Shape::Cap((t.start.x, t.start.y), (t.end.x, t.end.y), t.width / 2.0) };
        let n = m.entry(t.net.clone()).or_default();
        if t.width < SIGNAL_W { n.signal.push(it) } else { n.items.push(it) }
    }
    for v in &pcb.vias {
        m.entry(v.net.clone()).or_default().vias.push(ViaI { c: (v.position.x, v.position.y), drill: v.drill, dia: v.diameter });
    }
    for (net, l, pts) in fills(text) {
        m.entry(net).or_default().items.push(Item { layers: vec![l], shape: Shape::Poly(pts) });
    }
    for f in &pcb.footprints {
        for p in &f.pads {
            let Some(net) = p.net.clone().filter(|n| !n.is_empty()) else { continue };
            let c = pad_world_position(f, p);
            let tht = p.pad_type == PadType::THT;
            let layers: Vec<usize> = if tht { (0..stack().cu.len()).collect() } else { p.layers.iter().filter_map(layer_ix).collect() };
            if layers.is_empty() {
                continue;
            }
            let a = -(f.rotation + p.rotation).to_radians();
            let rot = |x: f64, y: f64| (c.x + x * a.cos() - y * a.sin(), c.y + x * a.sin() + y * a.cos());
            let rect = |w: f64, h: f64| Shape::Poly(vec![rot(-w / 2.0, -h / 2.0), rot(w / 2.0, -h / 2.0), rot(w / 2.0, h / 2.0), rot(-w / 2.0, h / 2.0)]);
            let shape = match &p.shape {
                PadShape::Circle { diameter } => Shape::Cap((c.x, c.y), (c.x, c.y), diameter / 2.0),
                PadShape::Rect { width, height } | PadShape::RoundRect { width, height, .. } => rect(*width, *height),
                PadShape::Oval { width, height } => {
                    let (r, d) = (width.min(*height) / 2.0, (width - height) / 2.0);
                    if d > 0.0 { Shape::Cap(rot(-d, 0.0), rot(d, 0.0), r) } else { Shape::Cap(rot(0.0, d), rot(0.0, -d), r) }
                }
                PadShape::Custom { vertices } => Shape::Poly(vertices.iter().map(|v| rot(v.x, v.y)).collect()),
            };
            let it = Item { layers, shape };
            let n = m.entry(net).or_default();
            n.items.push(it.clone());
            let drill = tht.then(|| ((c.x, c.y), 1.0));
            n.pads.entry(format!("{}.{}", f.reference, p.number)).or_default().push((it, drill));
        }
    }
    m
}

struct Grid {
    h: f64,
    x0: f64,
    y0: f64,
    nx: usize,
    ny: usize,
}
impl Grid {
    fn cells(&self, s: &Shape, mut f: impl FnMut(usize)) {
        let (ax, ay, bx, by) = match s {
            Shape::Cap(a, b, r) => (a.0.min(b.0) - r, a.1.min(b.1) - r, a.0.max(b.0) + r, a.1.max(b.1) + r),
            Shape::Poly(p) => p.iter().fold((1e9, 1e9, -1e9, -1e9), |q: (f64, f64, f64, f64), v| (q.0.min(v.0), q.1.min(v.1), q.2.max(v.0), q.3.max(v.1))),
        };
        let clampi = |v: f64, n: usize| v.max(0.0).min(n as f64 - 1.0) as usize;
        for j in clampi((ay - self.y0) / self.h, self.ny)..=clampi((by - self.y0) / self.h, self.ny) {
            let y = self.y0 + (j as f64 + 0.5) * self.h;
            let xs: Vec<f64> = if let Shape::Poly(p) = s {
                let mut v: Vec<f64> = (0..p.len())
                    .filter_map(|k| {
                        let (a, b) = (p[k], p[(k + 1) % p.len()]);
                        ((a.1 > y) != (b.1 > y)).then(|| a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1))
                    })
                    .collect();
                v.sort_by(|a, b| a.total_cmp(b));
                v
            } else {
                vec![]
            };
            for i in clampi((ax - self.x0) / self.h, self.nx)..=clampi((bx - self.x0) / self.h, self.nx) {
                let x = self.x0 + (i as f64 + 0.5) * self.h;
                let hit = match s {
                    Shape::Poly(_) => xs.partition_point(|v| *v < x) % 2 == 1,
                    Shape::Cap(a, b, r) => {
                        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                        let l2 = dx * dx + dy * dy;
                        let t = if l2 < 1e-12 { 0.0 } else { (((x - a.0) * dx + (y - a.1) * dy) / l2).clamp(0.0, 1.0) };
                        (x - a.0 - t * dx).hypot(y - a.1 - t * dy) <= *r
                    }
                };
                if hit {
                    f(j * self.nx + i);
                }
            }
        }
    }
}

struct Sol {
    /// Volts at each sink pad group relative to the source at `amps` total.
    drops: Vec<f64>,
    power: f64,
    max_via: f64,
}

/// Inject `amps` at the source pads and take it out in equal shares at each sink.
fn solve(net: &NetCu, with_signal: bool, src: &[String], sinks: &[Vec<String>], amps: f64, h: f64) -> Option<Sol> {
    let (cu, di) = (&stack().cu, &stack().di);
    let nlay = cu.len();
    let all: Vec<usize> = (0..nlay).collect();
    let mut bb = (1e9f64, 1e9f64, -1e9f64, -1e9f64);
    let mut grow = |p: P, r: f64| bb = (bb.0.min(p.0 - r), bb.1.min(p.1 - r), bb.2.max(p.0 + r), bb.3.max(p.1 + r));
    for it in net.items.iter().chain(&net.signal).chain(net.pads.values().flatten().map(|p| &p.0)) {
        match &it.shape {
            Shape::Cap(a, b, r) => {
                grow(*a, *r);
                grow(*b, *r)
            }
            Shape::Poly(p) => p.iter().for_each(|q| grow(*q, 0.0)),
        }
    }
    net.vias.iter().for_each(|v| grow(v.c, v.dia));
    // Snap the origin so results do not depend on the net's extent.
    let (x0, y0) = (((bb.0 / h).floor() - 2.0) * h, ((bb.1 / h).floor() - 2.0) * h);
    let g = Grid { h, x0, y0, nx: ((bb.2 - x0) / h) as usize + 3, ny: ((bb.3 - y0) / h) as usize + 3 };
    
    let nl = g.nx * g.ny;
    // Union cells joined by solder or a barrel wall, then number the live ones.
    let mut id = vec![u32::MAX; nl * nlay];
    let mut paint = |it: &Item| for &l in &it.layers { g.cells(&it.shape, |c| id[l * nl + c] = 0) };
    net.items.iter().for_each(&mut paint);
    if with_signal {
        net.signal.iter().for_each(&mut paint);
    }
    for v in &net.vias {
        paint(&Item { layers: all.clone(), shape: Shape::Cap(v.c, v.c, (v.dia / 2.0).max(h)) });
    }
    let mut n = 0u32;
    for v in id.iter_mut().filter(|v| **v == 0) {
        *v = n;
        n += 1;
    }
    let mut dsu: Vec<u32> = (0..n).collect();
    fn find(d: &mut [u32], mut a: u32) -> u32 {
        while d[a as usize] != a {
            d[a as usize] = d[d[a as usize] as usize];
            a = d[a as usize];
        }
        a
    }
    let merge = |dsu: &mut Vec<u32>, s: &Shape, ls: &[usize], join_layers: bool| -> Vec<u32> {
        let mut reps = vec![];
        let mut first = None;
        for &l in ls {
            if !join_layers {
                first = None;
            }
            g.cells(s, |c| {
                let k = id[l * nl + c];
                if k != u32::MAX {
                    let k = find(dsu, k);
                    match first {
                        None => first = Some(k),
                        Some(f) => {
                            let r = find(dsu, f);
                            dsu[k as usize] = r;
                        }
                    }
                }
            });
            reps.push(first.unwrap_or(u32::MAX));
        }
        reps
    };
    let mut barrels = vec![];
    for v in &net.vias {
        let r = merge(&mut dsu, &Shape::Cap(v.c, v.c, (v.drill / 2.0).max(h * 0.75)), &all, false);
        let area = std::f64::consts::PI * v.drill * PLATING;
        for k in 0..nlay - 1 {
            barrels.push((r[k], r[k + 1], area / (RHO20 * di[k])));
        }
    }
    // Soldered pads are equipotential; a THT pin also joins the layers.
    let group = |dsu: &mut Vec<u32>, names: &[String]| -> u32 {
        let mut root = u32::MAX;
        for name in names {
            for (it, tht) in net.pads.get(name).unwrap_or_else(|| panic!("no pad {name}")) {
                for k in merge(dsu, &it.shape, &it.layers, tht.is_some()) {
                    if k == u32::MAX {
                        continue;
                    }
                    if root == u32::MAX {
                        root = k;
                    } else {
                        let (a, b) = (find(dsu, k), find(dsu, root));
                        dsu[a as usize] = b;
                    }
                }
            }
        }
        root
    };
    let s = group(&mut dsu, src);
    let ts: Vec<u32> = sinks.iter().map(|t| group(&mut dsu, t)).collect();
    // Edges between merged nodes.
    let mut e: Vec<(u32, u32, f64)> = vec![];
    for l in 0..nlay {
        let gs = cu[l] / RHO20;
        for j in 0..g.ny {
            for i in 0..g.nx {
                let a = id[l * nl + j * g.nx + i];
                if a == u32::MAX {
                    continue;
                }
                let right = if i + 1 < g.nx { id[l * nl + j * g.nx + i + 1] } else { u32::MAX };
                let down = if j + 1 < g.ny { id[l * nl + (j + 1) * g.nx + i] } else { u32::MAX };
                for b in [right, down] {
                    if b != u32::MAX {
                        e.push((find(&mut dsu, a), find(&mut dsu, b), gs));
                    }
                }
            }
        }
    }
    let ne = e.len();
    e.extend(barrels.into_iter().map(|(a, b, gv)| (find(&mut dsu, a), find(&mut dsu, b), gv)));
    let s = find(&mut dsu, s);
    let ts: Vec<u32> = ts.into_iter().map(|t| find(&mut dsu, t)).collect();
    // Keep only copper connected to the source; an unreached sink means the path is open.
    let mut comp: Vec<u32> = (0..n).collect();
    for (a, b, _) in &e {
        let (x, y) = (find(&mut comp, *a), find(&mut comp, *b));
        comp[x as usize] = y;
    }
    let root = find(&mut comp, s);
    if ts.iter().any(|t| find(&mut comp, *t) != root) {
        return None;
    }
    let mut map = vec![u32::MAX; n as usize];
    let mut m = 0u32;
    for k in 0..n {
        if find(&mut dsu, k) == k && find(&mut comp, k) == root && k != s {
            map[k as usize] = m;
            m += 1;
        }
    }
    // CSR Laplacian with the source grounded.
    let m = m as usize;
    let (mut diag, mut deg) = (vec![0.0f64; m], vec![0usize; m + 1]);
    let idx = |k: u32| map[k as usize];
    let live: Vec<(u32, u32, f64)> = e.iter().filter(|x| x.0 != x.1 && (idx(x.0) != u32::MAX || idx(x.1) != u32::MAX)).map(|x| (idx(x.0), idx(x.1), x.2)).collect();
    for (a, b, w) in &live {
        for (p, q) in [(*a, *b), (*b, *a)] {
            if p != u32::MAX {
                diag[p as usize] += w;
                if q != u32::MAX {
                    deg[p as usize + 1] += 1;
                }
            }
        }
    }
    for k in 0..m {
        deg[k + 1] += deg[k];
    }
    let mut fill = deg.clone();
    let (mut col, mut val) = (vec![0u32; deg[m]], vec![0.0f64; deg[m]]);
    for (a, b, w) in &live {
        if *a != u32::MAX && *b != u32::MAX {
            for (p, q) in [(*a, *b), (*b, *a)] {
                col[fill[p as usize]] = q;
                val[fill[p as usize]] = *w;
                fill[p as usize] += 1;
            }
        }
    }
    let mut r = vec![0.0; m];
    for t in &ts {
        r[idx(*t) as usize] += amps / ts.len() as f64;
    }
    let rhs = r.clone();
    let mut x = vec![0.0; m];
    let mut z: Vec<f64> = r.iter().zip(&diag).map(|(a, d)| a / d).collect();
    let mut p = z.clone();
    let mut rz: f64 = r.iter().zip(&z).map(|(a, b)| a * b).sum();
    let mut ap = vec![0.0; m];
    let mut last = 0.0;
    for it in 0..60_000 {
        for k in 0..m {
            let mut s = diag[k] * p[k];
            for q in deg[k]..deg[k + 1] {
                s -= val[q] * p[col[q] as usize];
            }
            ap[k] = s;
        }
        let a = rz / p.iter().zip(&ap).map(|(a, b)| a * b).sum::<f64>();
        for k in 0..m {
            x[k] += a * p[k];
            r[k] -= a * ap[k];
            z[k] = r[k] / diag[k];
        }
        let n = r.iter().zip(&z).map(|(a, b)| a * b).sum::<f64>();
        let b = n / rz;
        rz = n;
        for k in 0..m {
            p[k] = z[k] + b * p[k];
        }
        // Stop when the dissipated power (our output) is flat over 200 iterations.
        if it % 200 == 199 {
            let pw: f64 = x.iter().zip(&rhs).map(|(a, b)| a * b).sum();
            if (pw - last).abs() < 1e-5 * pw {
                break;
            }
            last = pw;
        }
    }
    let volt = |k: u32| if k == u32::MAX || idx(k) == u32::MAX { 0.0 } else { x[idx(k) as usize] };
    let max_via = e[ne..].iter().filter(|(a, _, _)| find(&mut comp, *a) == root).map(|(a, b, w)| ((volt(*a) - volt(*b)) * w).abs()).fold(0.0, f64::max);
    Some(Sol { drops: ts.iter().map(|t| volt(*t)).collect(), power: x.iter().zip(&rhs).map(|(a, b)| a * b).sum(), max_via })
}

fn self_test() {
    let pad = |x: f64, y0: f64, y1: f64, l: usize| Item { layers: vec![l], shape: Shape::Poly(vec![(x - 0.5, y0), (x + 0.5, y0), (x + 0.5, y1), (x - 0.5, y1)]) };
    let names = |s: &str| vec![s.to_string()];
    let mut ok = true;
    let mut check = |what: &str, got: f64, want: f64| {
        let e = (got / want - 1.0) * 100.0;
        ok &= e.abs() < 3.0;
        println!("{what}: {got:.4} mOhm, analytic {want:.4}, error {e:+.2} %");
    };
    // 1. 2 mm wide, 20 mm between pads, 2 oz.
    let mut n = NetCu::default();
    n.items.push(Item { layers: vec![0], shape: Shape::Poly(vec![(10.0, 10.0), (32.0, 10.0), (32.0, 12.0), (10.0, 12.0)]) });
    n.pads.insert("A".into(), vec![(pad(10.5, 10.0, 12.0, 0), None)]);
    n.pads.insert("B".into(), vec![(pad(31.5, 10.0, 12.0, 0), None)]);
    check("strip 20x2 mm 2 oz", solve(&n, true, &names("A"), &[names("B")], 1.0, 0.05).unwrap().drops[0] * 1e3, RHO20 * 20.0 / (2.0 * 0.070) * 1e3);
    // 2. Concentric ring on 1 oz: r 0.5 -> 10 mm.
    let circle = |r: f64| Shape::Cap((30.0, 30.0), (30.0, 30.0), r);
    let mut n = NetCu::default();
    n.items.push(Item { layers: vec![1], shape: circle(10.0) });
    n.pads.insert("A".into(), vec![(Item { layers: vec![1], shape: circle(0.5) }, None)]);
    let seg = |a: f64| (30.0 + 10.0 * a.cos(), 30.0 + 10.0 * a.sin());
    let rim = (0..720).map(|k| (Item { layers: vec![1], shape: Shape::Cap(seg(k as f64 * 0.0087266), seg((k + 1) as f64 * 0.0087266), 0.05) }, None)).collect();
    n.pads.insert("B".into(), rim);
    check("annulus 0.5->9.95 mm 1 oz", solve(&n, true, &names("A"), &[names("B")], 1.0, 0.05).unwrap().drops[0] * 1e3, RHO20 / (std::f64::consts::TAU * 0.035) * (9.95f64 / 0.5).ln() * 1e3);
    // 3. One 0.2 mm via, F.Cu pad to B.Cu pad directly on it (barrel only).
    let mut n = NetCu::default();
    n.vias.push(ViaI { c: (30.0, 30.0), drill: 0.2, dia: 0.5 });
    n.items.push(pad(30.0, 29.5, 30.5, 0));
    n.items.push(pad(30.0, 29.5, 30.5, 3));
    n.pads.insert("A".into(), vec![(pad(30.0, 29.5, 30.5, 0), None)]);
    n.pads.insert("B".into(), vec![(pad(30.0, 29.5, 30.5, 3), None)]);
    check("0.2 mm via barrel", solve(&n, true, &names("A"), &[names("B")], 1.0, 0.05).unwrap().drops[0] * 1e3, RHO20 * 1.46 / (std::f64::consts::PI * 0.2 * PLATING) * 1e3);
    // 4. Lone thin tracks, 10 mm between pad edges, at worst-case grid offsets and angles.
    for (w, h) in [(0.1, 0.05), (0.1, 0.025), (0.15, 0.05), (0.15, 0.025)] {
        let mut errs: Vec<f64> = vec![];
        for (deg, off) in [(0.0f64, 0.0f64), (0.0, 0.011), (0.0, 0.024), (30.0, 0.0), (45.0, 0.013)] {
            let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
            let at = |x: f64, y: f64| (20.0 + off + x * c - y * s, 20.0 + off + x * s + y * c);
            let mut n = NetCu::default();
            n.signal.push(Item { layers: vec![0], shape: Shape::Cap(at(0.0, 0.0), at(12.0, 0.0), w / 2.0) });
            for (name, a, b) in [("A", 0.0, 1.0), ("B", 11.0, 12.0)] {
                let p = Item { layers: vec![0], shape: Shape::Poly(vec![at(a, -0.5), at(b, -0.5), at(b, 0.5), at(a, 0.5)]) };
                n.items.push(p.clone());
                n.pads.insert(name.into(), vec![(p, None)]);
            }
            let want = RHO20 * 10.0 / (w * 0.070);
            errs.push((solve(&n, true, &names("A"), &[names("B")], 1.0, h).map_or(f64::INFINITY, |r| r.drops[0]) / want - 1.0) * 100.0);
        }
        println!("lone {w} mm track, grid {h}: error {}", errs.iter().map(|e| format!("{e:+.0} %")).collect::<Vec<_>>().join(", "));
    }
    if !ok {
        std::process::exit(1);
    }
}

struct Path {
    name: &'static str,
    net: &'static str,
    src: &'static str,
    sinks: &'static [&'static str],
    cont: f64,
    peak: f64,
}

// Phase: 40 A RMS continuous / 60 A burst (COST-DOWN-SPEC). DC: 34 / 51 A, the bus current behind
// the Q7+Q8 loss in SIMULATION-REPORT pass 6. Brake: 0.82 A bank at 60 V, a third per resistor.
const PATHS: &[Path] = &[
    Path { name: "Input J4 -> Q7", net: "VBUS48", src: "J4.1", sinks: &["Q7.5"], cont: 34.0, peak: 51.0 },
    Path { name: "Input J5 -> Q7", net: "VBUS48", src: "J5.1", sinks: &["Q7.5"], cont: 34.0, peak: 51.0 },
    Path { name: "Q7 -> Q8", net: "PSRC", src: "Q7.1+Q7.2+Q7.3", sinks: &["Q8.1+Q8.2+Q8.3"], cont: 34.0, peak: 51.0 },
    Path { name: "VM Q8 -> Q1,Q3,Q5", net: "VM", src: "Q8.5", sinks: &["Q1.5", "Q3.5", "Q5.5"], cont: 34.0, peak: 51.0 },
    Path { name: "Phase U Q1 -> J1", net: "U", src: "Q1.1+Q1.2+Q1.3", sinks: &["J1.3"], cont: 40.0, peak: 60.0 },
    Path { name: "Phase U Q2 -> J1", net: "U", src: "Q2.5", sinks: &["J1.3"], cont: 40.0, peak: 60.0 },
    Path { name: "Phase V Q3 -> J1", net: "V", src: "Q3.1+Q3.2+Q3.3", sinks: &["J1.2"], cont: 40.0, peak: 60.0 },
    Path { name: "Phase V Q4 -> J1", net: "V", src: "Q4.5", sinks: &["J1.2"], cont: 40.0, peak: 60.0 },
    Path { name: "Phase W Q5 -> J1", net: "W", src: "Q5.1+Q5.2+Q5.3", sinks: &["J1.1"], cont: 40.0, peak: 60.0 },
    Path { name: "Phase W Q6 -> J1", net: "W", src: "Q6.5", sinks: &["J1.1"], cont: 40.0, peak: 60.0 },
    Path { name: "Shunt Q2 -> R20", net: "SA", src: "Q2.1+Q2.2+Q2.3", sinks: &["R20.1"], cont: 40.0, peak: 60.0 },
    Path { name: "Shunt Q4 -> R21", net: "SB", src: "Q4.1+Q4.2+Q4.3", sinks: &["R21.1"], cont: 40.0, peak: 60.0 },
    Path { name: "Shunt Q6 -> R22", net: "SC", src: "Q6.1+Q6.2+Q6.3", sinks: &["R22.1"], cont: 40.0, peak: 60.0 },
    Path { name: "GND shunts -> J4", net: "GND", src: "J4.2", sinks: &["R20.2", "R21.2", "R22.2"], cont: 34.0, peak: 51.0 },
    Path { name: "GND shunts -> J5", net: "GND", src: "J5.2", sinks: &["R20.2", "R21.2", "R22.2"], cont: 34.0, peak: 51.0 },
    Path { name: "Brake VM Q8 -> R30A-C", net: "VM", src: "Q8.5", sinks: &["R30A.2", "R30B.2", "R30C.2"], cont: 0.82, peak: 0.82 },
    Path { name: "Brake R30A-C -> Q9", net: "BRK_D", src: "Q9.5", sinks: &["R30A.1", "R30B.1", "R30C.1"], cont: 0.82, peak: 0.82 },
    Path { name: "Brake GND Q9 -> J4", net: "GND", src: "J4.2", sinks: &["Q9.1+Q9.2+Q9.3"], cont: 0.82, peak: 0.82 },
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arg = std::env::args().nth(1).ok_or("usage: power_a27 <board.kicad_pcb> [grid_mm] | --self-test")?;
    if arg == "--self-test" {
        self_test();
        return Ok(());
    }
    let args: Vec<String> = std::env::args().collect();
    let h: f64 = args.get(2).map_or(Ok(0.05), |s| s.parse())?;
    if let Some(spec) = args.get(6) {
        let mut st = Stack { names: vec![], cu: vec![], di: vec![] };
        for l in spec.split(',') {
            let f: Vec<&str> = l.split(':').collect();
            st.names.push(f[0].into());
            st.cu.push(f[1].parse()?);
            st.di.push(f[2].parse()?);
        }
        let _ = STACK.set(st);
    }
    let text = std::fs::read_to_string(&arg)?;
    let nets = collect(&parse_kicad_pcb(&text)?, &text);
    if !text.contains("(filled_polygon") {
        return Err("board has no zone fills; fill it (clean_a27 / KiCad) first".into());
    }
    if let [_, _, _, net, src, sink, ..] = args.as_slice() {
        let split = |s: &str| s.split('+').map(String::from).collect::<Vec<_>>();
        for sig in [true, false] {
            let r = solve(&nets[net.as_str()], sig, &split(src), &[split(sink)], 1.0, h).map_or("OPEN".into(), |s| format!("{:.3} mOhm (20 C)", s.drops[0] * 1e3));
            println!("{net} {src} -> {sink}, grid {h}, {}: {r}", if sig { "all copper" } else { "without tracks < 0.3 mm" });
        }
        return Ok(());
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(vec![(String::new(), false); PATHS.len()]);
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(p) = PATHS.get(k) else { break };
                let split = |s: &str| s.split('+').map(String::from).collect::<Vec<_>>();
                let (src, sinks) = (split(p.src), p.sinks.iter().map(|x| split(x)).collect::<Vec<_>>());
                let net = &nets[p.net];
                let full = solve(net, true, &src, &sinks, 1.0, h);
                let wide = solve(net, false, &src, &sinks, 1.0, h);
                let row = match (&full, &wide) {
                    (None, _) => (format!("| {} | {} | OPEN | | | | | **BLOCKER: open** |", p.name, p.net), true),
                    (Some(f), w) => {
                        let worst = f.drops.iter().cloned().fold(0.0, f64::max);
                        let bad = w.as_ref().map_or(true, |w| w.power > 1.25 * f.power);
                        let verdict = match w {
                            None => "**BLOCKER: only signal-width tracks**".into(),
                            Some(w) if bad => format!("**BLOCKER: R x{:.1} without signal tracks**", w.power / f.power),
                            Some(_) => "no signal-width neck".to_string(),
                        };
                        let c = |a: f64| format!("{:.1} mV / {:.2} W", worst * a * HOT * 1e3, f.power * a * a * HOT);
                        (format!("| {} | {} | {:.3} | {} A: {} | {} A: {} | {:.1} / {:.1} A | {} |", p.name, p.net, worst * 1e3, p.cont, c(p.cont), p.peak, c(p.peak), f.max_via * p.cont, f.max_via * p.peak, verdict), bad)
                    }
                };
                rows.lock().unwrap()[k] = row;
            });
        }
    });
    println!("| Path | Net | mOhm (20 C, worst sink) | Continuous drop / loss (100 C) | Peak drop / loss (100 C) | Hottest via cont / peak | Signal-width check |");
    println!("|---|---|---:|---|---|---:|---|");
    let rows = rows.into_inner().unwrap();
    rows.iter().for_each(|r| println!("{}", r.0));
    if rows.iter().any(|r| r.1) {
        std::process::exit(2);
    }
    Ok(())
}
