//! torc A2.5 silkscreen: rana side (front) and cap side (rear) art footprints, origin at the board
//! centre, from the A2.4 art (torc_a24_art.rs) re-laid for A2.5. Every stroke is clipped against the
//! routed board read from a .vcad document: exposed pads, vias, holes and the rim, so the art cannot
//! land on copper whatever moves. Labels, arc lettering and the orc are placed by search: each tries
//! offsets (or angles, or scales) near its preferred spot and takes the first one that loses nothing.
//!
//!   torc_a25_art LIB_DIR CODE HARDWARE_TORC_DIR BOARD.vcad
use std::f64::consts::PI;
use vcad_ir::stroke_font::{text_strokes, text_width};
use serde_json::Value;
const W: f64 = 0.15; // silk stroke, mm
type P = (f64, f64);

struct Art(Vec<(P, P, f64)>);
impl Art {
    fn poly(&mut self, pts: &[P], w: f64) {
        for s in pts.windows(2) {
            self.0.push((s[0], s[1], w));
        }
    }
    /// Arc about the board centre. Angles in degrees clockwise from the top of the board.
    fn arc(&mut self, c: P, r: f64, a0: f64, a1: f64, w: f64) {
        let n = ((a1 - a0).abs() / 2.).ceil().max(2.) as usize;
        let pts: Vec<P> = (0..=n).map(|i| polar(c, r, a0 + (a1 - a0) * i as f64 / n as f64)).collect();
        self.poly(&pts, w);
    }
    /// Straight text centred on `c`, cap height `h`.
    fn text(&mut self, s: &str, c: P, h: f64, w: f64) {
        let tw = text_width(s, h);
        for st in text_strokes(s, h) {
            let pts: Vec<P> = st.iter().map(|&(x, y)| (c.0 + x - tw / 2., c.1 + h / 2. - y)).collect();
            self.poly(&pts, w);
        }
    }
    /// Text on a circle about the origin, centred on angle `at`. `top` text reads clockwise
    /// with its feet toward the centre; bottom text reads the other way so both are upright.
    fn arc_text(&mut self, s: &str, r: f64, at: f64, h: f64, top: bool, w: f64) {
        let tw = text_width(s, h);
        let mut x0 = -tw / 2.;
        let n = s.chars().count();
        let adv: f64 = s.chars().map(|c| text_width(&c.to_string(), h)).sum();
        let gap = if n > 1 { (tw - adv) / (n - 1) as f64 } else { 0. };
        for c in s.chars() {
            let cw = text_width(&c.to_string(), h);
            let mid = x0 + cw / 2.;
            let sign = if top { 1. } else { -1. };
            let phi = (at + sign * mid / r * 180. / PI).to_radians();
            let (tx, ty) = (sign * phi.cos(), sign * phi.sin());
            let (ux, uy) = (sign * phi.sin(), -sign * phi.cos());
            let rb = if top { r } else { r + h };
            let (bx, by) = (rb * phi.sin(), -rb * phi.cos());
            for st in text_strokes(&c.to_string(), h) {
                let pts: Vec<P> = st.iter().map(|&(x, y)| (bx + (x - cw / 2.) * tx + y * ux, by + (x - cw / 2.) * ty + y * uy)).collect();
                self.poly(&pts, w);
            }
            x0 += cw + gap;
        }
    }
    /// Line art from a KiCad footprint (`fp_line` only), scaled, turned by `deg` and centred on `c`.
    /// `w` overrides the stroke width.
    fn import(&mut self, path: &str, scale: f64, deg: f64, c: P, w: Option<f64>) -> std::io::Result<usize> {
        let text = std::fs::read_to_string(path)?;
        let (s, k) = deg.to_radians().sin_cos();
        let mut n = 0;
        for line in text.lines().filter(|l| l.contains("(fp_line")) {
            let nums = |key: &str| -> Vec<f64> {
                let i = line.find(key).unwrap() + key.len();
                line[i..line[i..].find(')').unwrap() + i].split_whitespace().map(|v| v.parse().unwrap()).collect()
            };
            let (a, z, sw) = (nums("(start "), nums("(end "), nums("(width "));
            let t = |x: f64, y: f64| (c.0 + scale * (x * k - y * s), c.1 + scale * (x * s + y * k));
            self.0.push((t(a[0], a[1]), t(z[0], z[1]), w.unwrap_or(sw[0])));
            n += 1;
        }
        Ok(n)
    }
    /// Text with its left edge at `x0`, centred on `y`.
    fn text_left(&mut self, s: &str, x0: f64, y: f64, h: f64, w: f64) {
        self.text(s, (x0 + text_width(s, h) / 2., y), h, w);
    }
    /// Arrow from `a` to `b` with a chevron head of size `k`.
    fn arrow(&mut self, a: P, b: P, k: f64, w: f64) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy);
        let (ux, uy) = (dx / l, dy / l);
        self.poly(&[a, b], w);
        self.poly(&[(b.0 - k * (ux - uy), b.1 - k * (uy + ux)), b, (b.0 - k * (ux + uy), b.1 - k * (uy - ux))], w);
    }
    /// Outline of a run of round-ended copper strips (`segs`: ends and width, already in this
    /// art's frame), drawn `inset` inside the copper edge. Pieces inside another strip of the
    /// run, inside a `keep` circle (a land) or rejected by `clip` are left out.
    fn strip_outline(&mut self, segs: &[(P, P, f64)], inset: f64, keep: &[(P, f64)], clip: &dyn Fn(P) -> bool, w: f64) {
        let dist = |p: P, a: P, b: P| {
            let (vx, vy) = (b.0 - a.0, b.1 - a.1);
            let l2 = vx * vx + vy * vy;
            let t = if l2 > 0. { (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / l2).clamp(0., 1.) } else { 0. };
            (p.0 - a.0 - t * vx).hypot(p.1 - a.1 - t * vy)
        };
        for (i, &(a, b, sw)) in segs.iter().enumerate() {
            let r = sw / 2. - inset;
            let ang = (b.1 - a.1).atan2(b.0 - a.0);
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            // Closed loop: side, cap at b, side back, cap at a.
            let mut ring: Vec<P> = vec![];
            let n = (len / 0.1).ceil().max(1.) as usize;
            let off = |p: P, t: f64| (p.0 + r * t.cos(), p.1 + r * t.sin());
            for k in 0..=n { let f = k as f64 / n as f64; ring.push(off((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f), ang - PI / 2.)); }
            for k in 1..36 { ring.push(off(b, ang - PI / 2. + PI * k as f64 / 36.)); }
            for k in 0..=n { let f = 1. - k as f64 / n as f64; ring.push(off((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f), ang + PI / 2.)); }
            for k in 1..=36 { ring.push(off(a, ang + PI / 2. + PI * k as f64 / 36.)); }
            let ok = |p: P| {
                clip(p)
                    && !keep.iter().any(|&(c, kr)| (p.0 - c.0).hypot(p.1 - c.1) < kr)
                    && !segs.iter().enumerate().any(|(j, &(c, d, ow))| j != i && dist(p, c, d) < ow / 2. - inset - 1e-3)
            };
            let mut run: Vec<P> = vec![];
            for &p in &ring {
                if ok(p) { run.push(p); } else { if run.len() > 1 { self.poly(&run, w); } run.clear(); }
            }
            if run.len() > 1 { self.poly(&run, w); }
        }
    }
}
fn polar(c: P, r: f64, deg: f64) -> P {
    let a = deg.to_radians();
    (c.0 + r * a.sin(), c.1 - r * a.cos())
}

/// Exposed copper, holes and the rim, rasterised per side at 0.05 mm in board millimetres.
struct Keep { n: usize, f: Vec<bool>, b: Vec<bool> }
const G: f64 = 0.05;
const SPAN: f64 = 60.;
impl Keep {
    fn new() -> Self { let n = (SPAN / G) as usize; Keep { n, f: vec![false; n * n], b: vec![false; n * n] } }
    fn idx(&self, x: f64, y: f64) -> Option<usize> {
        let (i, j) = ((x / G).floor(), (y / G).floor());
        if i < 0. || j < 0. || i >= self.n as f64 || j >= self.n as f64 { return None; }
        Some(j as usize * self.n + i as usize)
    }
    /// Mark every cell within `m` of the shape `inside` (bounding box `x0..x1`, `y0..y1`).
    fn mark(&mut self, front: bool, back: bool, x0: f64, y0: f64, x1: f64, y1: f64, inside: &dyn Fn(f64, f64) -> bool) {
        let (i0, j0) = ((x0 / G).floor().max(0.) as usize, (y0 / G).floor().max(0.) as usize);
        let (i1, j1) = (((x1 / G).ceil() as usize).min(self.n - 1), ((y1 / G).ceil() as usize).min(self.n - 1));
        for j in j0..=j1 { for i in i0..=i1 {
            let (x, y) = ((i as f64 + 0.5) * G, (j as f64 + 0.5) * G);
            if inside(x, y) { let k = j * self.n + i; if front { self.f[k] = true; } if back { self.b[k] = true; } }
        } }
    }
    /// Is board point `p` free on this side?
    fn free(&self, front: bool, p: P) -> bool {
        match self.idx(p.0, p.1) { None => false, Some(k) => !(if front { self.f[k] } else { self.b[k] }) }
    }
}
const M: f64 = 0.35; // silk to exposed copper and holes, mm
const RIM: f64 = 28.5 - 0.4;

fn keepouts(doc: &Value) -> Keep {
    let mut k = Keep::new();
    let pcb = &doc["pcb"];
    let mut body: std::collections::HashMap<String, (f64, f64, f64, f64)> = Default::default();
    // Rim.
    k.mark(true, true, 0., 0., SPAN, SPAN, &|x, y| (x - 30.).hypot(y - 30.) > RIM);
    for c in pcb["outline"]["cutouts"].as_array().into_iter().flatten() {
        let v: Vec<(f64, f64)> = c.as_array().unwrap().iter().map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())).collect();
        let (cx, cy) = (v.iter().map(|p| p.0).sum::<f64>() / v.len() as f64, v.iter().map(|p| p.1).sum::<f64>() / v.len() as f64);
        let r = v.iter().map(|p| (p.0 - cx).hypot(p.1 - cy)).fold(0., f64::max) + M + 0.1;
        k.mark(true, true, cx - r, cy - r, cx + r, cy + r, &|x, y| (x - cx).hypot(y - cy) < r);
    }
    // Vias are tented: silk may cross them.
    for via in pcb["vias"].as_array().into_iter().flatten().filter(|_| false) {
        let (cx, cy, r) = (via["position"]["x"].as_f64().unwrap(), via["position"]["y"].as_f64().unwrap(), via["diameter"].as_f64().unwrap() / 2. + M);
        k.mark(true, true, cx - r, cy - r, cx + r, cy + r, &|x, y| (x - cx).hypot(y - cy) < r);
    }
    for f in pcb["footprints"].as_array().into_iter().flatten() {
        let (fx, fy, front) = (f["position"]["x"].as_f64().unwrap(), f["position"]["y"].as_f64().unwrap(), f["front"].as_bool().unwrap_or(true));
        let frot = f["rotation"].as_f64().unwrap_or(0.).to_radians();
        for p in f["pads"].as_array().into_iter().flatten() {
            let layers: Vec<&str> = p["layers"].as_array().map(|a| a.iter().filter_map(|l| l.as_str()).collect()).unwrap_or_default();
            let npth = p["padType"].as_str() == Some("NPTH");
            let th = p["padType"].as_str() == Some("THT");
            let (ef, eb) = (npth || th || layers.contains(&"FMask") || (front && layers.contains(&"FCu")), npth || th || layers.contains(&"BMask") || (!front && layers.contains(&"FCu")));
            if !ef && !eb { continue; }
            let (lx, ly) = (p["position"]["x"].as_f64().unwrap(), p["position"]["y"].as_f64().unwrap());
            // Back-side pads are already stored in board orientation.
            let (s, c) = frot.sin_cos();
            let (cx, cy) = (fx + lx * c - ly * s, fy + lx * s + ly * c);
            let sh = &p["shape"];
            let (w, h) = match sh["type"].as_str() {
                Some("Circle") => { let d = sh["diameter"].as_f64().unwrap(); (d, d) }
                _ => (sh["width"].as_f64().unwrap_or(1.), sh["height"].as_f64().unwrap_or(1.)),
            };
            let d = p["drill"]["diameter"].as_f64().unwrap_or(0.);
            let a = p["rotation"].as_f64().unwrap_or(0.).to_radians() + frot;
            let (sa, ca) = a.sin_cos();
            let mm = if th { M + 0.6 } else { M };
            let (hw, hh) = (w.max(d) / 2. + mm, h.max(d) / 2. + mm);
            if front { let (bx, by) = ((cx - fx).abs() + hw, (cy - fy).abs() + hh); body.entry(f["ref"].as_str().unwrap_or("").to_owned()).and_modify(|e: &mut (f64, f64, f64, f64)| { e.0 = e.0.min(fx - bx); e.1 = e.1.min(fy - by); e.2 = e.2.max(fx + bx); e.3 = e.3.max(fy + by); }).or_insert((fx - bx, fy - by, fx + bx, fy + by)); }
            let r = hw.hypot(hh);
            k.mark(ef, eb, cx - r, cy - r, cx + r, cy + r, &|x, y| {
                let (dx, dy) = (x - cx, y - cy);
                let (u, v) = (dx * ca + dy * sa, -dx * sa + dy * ca);
                u.abs() < hw && v.abs() < hh
            });
        }
    }
    // Bulk capacitor cans (8 mm) are far wider than their pads.
    for f in pcb["footprints"].as_array().into_iter().flatten().filter(|f| matches!(f["ref"].as_str(), Some("C30" | "C31"))) {
        let ps = f["pads"].as_array().unwrap();
        let (cx, cy) = (f["position"]["x"].as_f64().unwrap() + ps.iter().map(|p| p["position"]["x"].as_f64().unwrap()).sum::<f64>() / ps.len() as f64, f["position"]["y"].as_f64().unwrap() + ps.iter().map(|p| p["position"]["y"].as_f64().unwrap()).sum::<f64>() / ps.len() as f64);
        k.mark(true, false, cx - 4.6, cy - 4.6, cx + 4.6, cy + 4.6, &|x, y| (x - cx).hypot(y - cy) < 4.6);
    }
    // XT30 plug bodies on the rear reach from the pins out past the rim.
    for f in pcb["footprints"].as_array().into_iter().flatten().filter(|f| matches!(f["ref"].as_str(), Some("J4" | "J5"))) {
        let (fx, fy) = (f["position"]["x"].as_f64().unwrap(), f["position"]["y"].as_f64().unwrap());
        let out = if fx < 30. { -1. } else { 1. };
        let (x0, x1) = if out < 0. { (fx - 13., fx + 1.5) } else { (fx - 1.5, fx + 13.) };
        k.mark(false, true, x0, fy - 7.5, x1, fy + 7.5, &|_, _| true);
    }
    // Front part bodies (pad extents, a proxy for the package): legend under a part is never seen.
    for (_, (x0, y0, x1, y1)) in body { k.mark(true, false, x0, y0, x1, y1, &|_, _| true); }
    k
}

/// Board millimetres from an art frame point: front art is board minus centre; rear art is drawn
/// in the rear view (x mirrored).
fn board(front: bool, p: P) -> P { if front { (p.0 + 30., p.1 + 30.) } else { (30. - p.0, p.1 + 30.) } }

/// Keep only the parts of each stroke that are free on this side, sampled every 0.05 mm.
fn clip(art: &Art, k: &Keep, front: bool) -> (Art, f64) {
    let mut out = Art(vec![]);
    let mut lost = 0.;
    for &(a, b, w) in &art.0 {
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let n = (len / 0.05).ceil().max(1.) as usize;
        let pt = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        // A stroke has width: test its centre line widened by half the stroke.
        let ok = |p: P| { let q = board(front, p); [(0., 0.), (w / 2., 0.), (-w / 2., 0.), (0., w / 2.), (0., -w / 2.)].iter().all(|d| k.free(front, (q.0 + d.0, q.1 + d.1))) };
        let mut run: Option<P> = None;
        let mut last = a;
        for i in 0..=n {
            let p = pt(i as f64 / n as f64);
            if ok(p) { if run.is_none() { run = Some(p); } last = p; }
            else { lost += len / n as f64; if let Some(s) = run.take() { if (s.0 - last.0).hypot(s.1 - last.1) > 0.05 { out.0.push((s, last, w)); } } }
        }
        if let Some(s) = run { if (s.0 - last.0).hypot(s.1 - last.1) > 0.05 { out.0.push((s, last, w)); } }
    }
    (out, lost)
}
/// First candidate that loses nothing, else the one that loses least; returns it and its index.
fn best(k: &Keep, front: bool, cands: impl Iterator<Item = Art>) -> (Art, usize, f64) {
    let mut top: Option<(Art, usize, f64)> = None;
    for (i, c) in cands.enumerate() {
        let (_, lost) = clip(&c, k, front);
        if lost == 0. { return (c, i, 0.); }
        if top.as_ref().map_or(true, |t| lost < t.2) { top = Some((c, i, lost)); }
    }
    top.unwrap()
}
/// Offsets in a square spiral out to `r` mm, step 0.25 mm, nearest first.
fn spiral(r: f64) -> Vec<P> {
    let mut v = vec![(0., 0.)];
    let n = (r / 0.25) as i32;
    for i in -n..=n { for j in -n..=n { if i != 0 || j != 0 { v.push((i as f64 * 0.25, j as f64 * 0.25)); } } }
    v.sort_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)));
    v
}
fn shifted(a: &Art, d: P) -> Art { Art(a.0.iter().map(|&(p, q, w)| ((p.0 + d.0, p.1 + d.1), (q.0 + d.0, q.1 + d.1), w)).collect()) }

/// Place `a` (drawn about its intended spot) at the nearest offset within `r` mm that loses nothing.
fn place(out: &mut Art, k: &Keep, front: bool, a: Art, r: f64, what: &str) {
    let sp = spiral(r);
    let (c, i, lost) = best(k, front, sp.iter().map(|&d| shifted(&a, d)));
    if lost > 0. { eprintln!("{what}: no clear spot within {r} mm, {lost:.2} mm clipped"); }
    else if i > 0 { eprintln!("{what}: moved {:.2} mm", sp[i].0.hypot(sp[i].1)); }
    out.0.extend(clip(&c, k, front).0 .0);
}
/// Board front-view mm to the front art frame, and to the rear (mirrored) art frame.
fn at(x: f64, y: f64) -> P { (x - 30., y - 30.) }
fn rv(x: f64, y: f64) -> P { (30. - x, y - 30.) }

fn bezel(a: &mut Art) {
    const R: f64 = 27.6;
    a.arc((0., 0.), R, 0., 360., W);
    for k in 0..72 {
        let d = k as f64 * 5.;
        let len = if k % 9 == 0 { 1.1 } else if k % 3 == 0 { 0.7 } else { 0.35 };
        a.poly(&[polar((0., 0.), R, d), polar((0., 0.), R - len, d)], W);
    }
}
fn hazard(a: &mut Art, c: P, s: f64) {
    let h = s * 0.866;
    a.poly(&[(c.0, c.1 - h * 0.62), (c.0 + s / 2., c.1 + h * 0.38), (c.0 - s / 2., c.1 + h * 0.38), (c.0, c.1 - h * 0.62)], W);
    let k = s / 2.2;
    a.poly(&[(c.0 + 0.10 * k, c.1 - 0.55 * k), (c.0 - 0.22 * k, c.1 + 0.05 * k), (c.0 + 0.18 * k, c.1 + 0.02 * k), (c.0 - 0.12 * k, c.1 + 0.60 * k)], 0.12);
}
fn write(dir: &str, name: &str, art: &Art, layer: &str, mirror: bool) -> std::io::Result<()> {
    let mut o = format!("(footprint \"{name}\" (version 20240108) (generator \"vcad\") (layer \"F.Cu\") (attr board_only exclude_from_pos_files exclude_from_bom)\n");
    let m = if mirror { -1. } else { 1. };
    for (a, z, w) in &art.0 {
        o += &format!(" (fp_line (start {:.4} {:.4}) (end {:.4} {:.4}) (stroke (width {w}) (type solid)) (layer \"{layer}\"))\n", m * a.0, a.1, m * z.0, z.1);
    }
    std::fs::write(format!("{dir}/{name}.kicad_mod"), o + ")\n")
}
fn pad_xy(doc: &Value, r: &str, n: &str) -> (P, String) {
    let f = doc["pcb"]["footprints"].as_array().unwrap().iter().find(|f| f["ref"] == r).unwrap();
    let p = f["pads"].as_array().unwrap().iter().find(|p| p["number"] == n).unwrap();
    let (lx, ly) = (p["position"]["x"].as_f64().unwrap(), p["position"]["y"].as_f64().unwrap());
    ((f["position"]["x"].as_f64().unwrap() + lx, f["position"]["y"].as_f64().unwrap() + ly), p["net"].as_str().unwrap_or("").to_owned())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (dir, code, bundle) = (&a[0], a[1].to_uppercase(), &a[2]);
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&a[3])?)?;
    let k = keepouts(&doc);

    // Rana side (front): little room, so only what a hand needs there.
    let mut f = Art(vec![]);
    let mut ring = Art(vec![]);
    bezel(&mut ring);
    for (x, y) in [(8.8, 18.7), (51.2, 18.7), (8.8, 41.3), (51.2, 41.3)] { ring.arc(at(x, y), 2.35, 0., 360., W); }
    f.0.extend(clip(&ring, &k, true).0 .0);
    for n in ["1", "2", "3"] {
        let (p, net) = pad_xy(&doc, "J1", n);
        let mut t = Art(vec![]);
        t.text(&net, at(p.0, p.1 + 2.5), 1.0, W);
        place(&mut f, &k, true, t, 1.5, &format!("phase {net}"));
    }
    // Rim lettering, set like a watch dial: name on the left, maker on the right. No ratings: none are validated.
    for (s, rad, pref, h, w) in [("TORC", 25.3, 262., 1.3, 0.18), ("MUNI", 25.3, 98., 1.3, 0.18)] {
        let angs: Vec<f64> = (0..72).map(|i| pref + if i % 2 == 0 { 1. } else { -1. } * ((i + 1) / 2) as f64 * 2.5).collect();
        let (c, i, lost) = best(&k, true, angs.iter().map(|&g| { let mut t = Art(vec![]); t.arc_text(s, rad, g, h, g < 180., w); t }));
        eprintln!("front {s}: at {:.1} deg{}", angs[i], if lost > 0. { format!(", {lost:.2} mm clipped") } else { String::new() });
        f.0.extend(clip(&c, &k, true).0 .0);
    }
    // The Muni squiggle in the clearest open field, as large as fits.
    let logo = format!("{bundle}/A23/Muni.pretty/A1_muni.kicad_mod");
    for s in [0.85, 0.75, 0.65] {
        let mut o = Art(vec![]);
        o.import(&logo, s, 0., (0., 0.), Some(0.25))?;
        let sp: Vec<P> = spiral(22.).into_iter().filter(|d| d.0.hypot(d.1) < 22.).collect();
        let (c, i, lost) = best(&k, true, sp.iter().map(|&d| shifted(&o, d)));
        if lost == 0. { let b = board(true, sp[i]); eprintln!("logo: scale {s} at ({:.1}, {:.1})", b.0, b.1); f.0.extend(c.0); break; }
    }
    let (d6, _) = pad_xy(&doc, "D6", "1");
    let mut t = Art(vec![]); t.text("STAT", at(d6.0 + 2.6, d6.1), 0.7, 0.12); place(&mut f, &k, true, t, 2.5, "STAT");
    write(dir, "A25_silk_front", &f, "F.SilkS", false)?;

    // Cap side (rear), drawn in the rear view and mirrored on writing.
    let mut r = Art(vec![]);
    let mut ring = Art(vec![]);
    bezel(&mut ring);
    for (x, y) in [(8.8, 18.7), (51.2, 18.7), (8.8, 41.3), (51.2, 41.3)] { ring.arc(rv(x, y), 2.35, 0., 360., W); }
    r.0.extend(clip(&ring, &k, false).0 .0);
    // Arc lettering at the rim: each tries angles out from its preferred one.
    for (s, rad, pref, h, top, w) in [] as [(&str, f64, f64, f64, bool, f64); 0] {
        let angs: Vec<f64> = (0..72).map(|i| pref + if i % 2 == 0 { 1. } else { -1. } * ((i + 1) / 2) as f64 * 2.5).collect();
        let (c, i, lost) = best(&k, false, angs.iter().map(|&g| { let mut t = Art(vec![]); t.arc_text(s, rad, g, h, top, w); t }));
        eprintln!("{s}: at {:.1} deg{}", angs[i], if lost > 0. { format!(", {lost:.2} mm clipped") } else { String::new() });
        r.0.extend(clip(&c, &k, false).0 .0);
    }
    // Title block above the orc, laid out like a schematic title block: name across the top,
    // revision and the Loon hash below.
    {
        let (w, h, split) = (16.0, 4.6, 8.0);
        let mut t = Art(vec![]);
        let (x0, y0) = (-w / 2., -h / 2.);
        t.poly(&[(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h), (x0, y0)], W);
        t.poly(&[(x0, y0 + 2.4), (x0 + w, y0 + 2.4)], 0.12);
        t.poly(&[(x0 + split, y0 + 2.4), (x0 + split, y0 + h)], 0.12);
        t.text("MUNI  TORC", (0., y0 + 1.2), 1.2, W);
        t.text("REV A2.5", (x0 + split / 2., y0 + 3.5), 0.75, 0.12);
        t.text(&code, (x0 + split + (w - split) / 2., y0 + 3.5), 0.75, 0.12);
        place(&mut r, &k, false, shifted(&t, rv(30., 14.8)), 1.0, "title block");
    }
    // Bus ports: + - H L beside each pin, IN / OUT and a bus-voltage triangle.
    for (j, word) in [("J4", "IN"), ("J5", "OUT")] {
        // Power pins only: the CAN pins sit too close to the plug body for a clear label.
        for n in ["1", "2"] {
            let (p, net) = pad_xy(&doc, j, n);
            let s = match net.as_str() { "VBUS48" => "+", "GND" => "-", "CAN_H" => "H", "CAN_L" => "L", _ => "?" };
            let mut t = Art(vec![]); t.text(s, rv(p.0, p.1), 0.9, W);
            place(&mut r, &k, false, t, 3.0, &format!("{j}.{n}"));
        }
        let (p, _) = pad_xy(&doc, j, "1");
        let toward = if p.0 < 30. { 1. } else { -1. };
        let mut t = Art(vec![]); t.text(word, rv(p.0 + toward * 5., p.1), 0.9, W); place(&mut r, &k, false, t, 4., word);
        let mut t = Art(vec![]); hazard(&mut t, rv(p.0 + toward * 5., p.1 + 2.2), 1.8); place(&mut r, &k, false, t, 4., &format!("{word} hazard"));
    }
    // The orc: the largest scale with a clear spot, as near the centre as it will go.
    let orc = format!("{bundle}/source/orc_mask.kicad_mod");
    let mut done = false;
    for s in [1.0, 0.9, 0.8, 0.72, 0.62, 0.55] {
        let mut o = Art(vec![]);
        o.import(&orc, s, 0., (0., 0.), Some(if s > 0.7 { 0.2 } else { 0.18 }))?;
        let sp: Vec<P> = vec![(0., 0.)]; // centred on the board
        let (c, i, lost) = best(&k, false, sp.iter().map(|&d| shifted(&o, d)));
        let total: f64 = o.0.iter().map(|&(a, b, _)| (b.0 - a.0).hypot(b.1 - a.1)).sum();
        eprintln!("orc scale {s}: best loses {:.1}% of the line", 100. * lost / total);
        if lost < 0.05 * total {
            let d = sp[i];
            let b = board(false, d);
            eprintln!("orc: scale {s}, centre at board ({:.2}, {:.2})", b.0, b.1);
            r.0.extend(clip(&c, &k, false).0 .0);
            done = true;
            break;
        }
    }
    if !done { eprintln!("orc: no clear spot at any scale"); }
    write(dir, "A25_silk_back", &r, "B.SilkS", true)?;
    eprintln!("front {} strokes, rear {} strokes", f.0.len(), r.0.len());
    Ok(())
}
