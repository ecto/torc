//! torc A2.4 silkscreen. Writes two art footprints (origin at the board centre) into a
//! footprint library. Text is vcad's stroke font drawn as plain lines, so vcad, KiCad and the
//! renders all show the same thing.
//!
//!   torc_a24_art A24/Muni.pretty CODE
//!
//! CODE is the short identifier on the rear: the first seven hex digits of the SHA-256 of the
//! Loon master. The front is nearly full of parts, so it carries only what a hand needs there
//! (phase order, button names). Everything else is on the rear: polarity and CAN at both bus
//! ports, phase order, test pad names, the identifier, the orc.
//! No ratings are printed: none are validated.
use std::f64::consts::PI;
use vcad_ir::stroke_font::{text_strokes, text_width};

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
    fn write(&self, dir: &str, name: &str, layer: &str, mirror: bool) -> std::io::Result<()> {
        write_groups(dir, name, &[(self, layer)], mirror)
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
/// One footprint holding several layers of line art.
fn write_groups(dir: &str, name: &str, groups: &[(&Art, &str)], mirror: bool) -> std::io::Result<()> {
    let mut o = format!("(footprint \"{name}\" (version 20240108) (generator \"vcad\") (layer \"F.Cu\") (attr board_only exclude_from_pos_files exclude_from_bom)\n");
    let m = if mirror { -1. } else { 1. };
    for (art, layer) in groups {
        for (a, z, w) in &art.0 {
            o += &format!(" (fp_line (start {:.4} {:.4}) (end {:.4} {:.4}) (stroke (width {w}) (type solid)) (layer \"{layer}\"))\n", m * a.0, a.1, m * z.0, z.1);
        }
    }
    std::fs::write(format!("{dir}/{name}.kicad_mod"), o + ")\n")
}
/// Round-ended strips of `nets` on `layer`, at least `min_w` wide, from a routed Loon board.
fn strips(loon: &str, layer: &str, net: &str, min_w: f64) -> Vec<(P, P, f64)> {
    let mut v = vec![];
    for part in loon.split("[EcadTrace ").skip(1) {
        let body = &part[..part.find(']').unwrap_or(part.len())];
        let t: Vec<&str> = body.split_whitespace().collect();
        if t.len() < 7 || t[5].trim_matches('"') != layer || t[6].trim_matches('"') != net { continue; }
        let n: Vec<f64> = t[..5].iter().map(|x| x.parse().unwrap()).collect();
        if n[4] >= min_w { v.push(((n[0], n[1]), (n[2], n[3]), n[4])); }
    }
    v
}
fn polar(c: P, r: f64, deg: f64) -> P {
    let a = deg.to_radians();
    (c.0 + r * a.sin(), c.1 - r * a.cos())
}
/// Board millimetres to the footprint frame.
fn at(x: f64, y: f64) -> P {
    (x - 30., y - 30.)
}

/// `quiet`: (centre, half-width) spans in degrees where lettering sits and ticks are left out.
/// Rear art is written mirrored so that it reads from the rear. Front-view board millimetres in.
fn rv(x: f64, y: f64) -> P {
    (30. - x, y - 30.)
}

/// Rim ring 0.9 mm inside the 28.5 mm edge with ticks every 5 degrees (long every 45, medium
/// every 15). `quiet`: (from, to) spans in degrees, clockwise from the top in this side's own
/// view, where pads or lettering reach the rim; ring and ticks both stop there.
fn bezel(a: &mut Art, quiet: &[(f64, f64)]) {
    const R: f64 = 27.6;
    let calm = |d: f64| quiet.iter().any(|&(s, e)| { let d = d.rem_euclid(360.); if s <= e { d >= s && d <= e } else { d >= s || d <= e } });
    let mut run: Vec<P> = vec![];
    for k in 0..=720 {
        let d = k as f64 * 0.5;
        if calm(d) || k == 720 {
            if k == 720 && !calm(d) { run.push(polar((0., 0.), R, d)); }
            if run.len() > 1 { a.poly(&run, W); }
            run.clear();
        } else {
            run.push(polar((0., 0.), R, d));
        }
    }
    for k in 0..72 {
        let d = k as f64 * 5.;
        if calm(d - 1.) || calm(d + 1.) { continue; }
        let len = if k % 9 == 0 { 1.1 } else if k % 3 == 0 { 0.7 } else { 0.35 };
        a.poly(&[polar((0., 0.), R, d), polar((0., 0.), R - len, d)], W);
    }
}
/// Warning triangle with a lightning bolt, side `s`, centred on `c`: marks bus voltage.
fn hazard(a: &mut Art, c: P, s: f64) {
    let h = s * 0.866;
    a.poly(&[(c.0, c.1 - h * 0.62), (c.0 + s / 2., c.1 + h * 0.38), (c.0 - s / 2., c.1 + h * 0.38), (c.0, c.1 - h * 0.62)], W);
    let k = s / 2.2;
    a.poly(&[(c.0 + 0.10 * k, c.1 - 0.55 * k), (c.0 - 0.22 * k, c.1 + 0.05 * k), (c.0 + 0.18 * k, c.1 + 0.02 * k), (c.0 - 0.12 * k, c.1 + 0.60 * k)], 0.12);
}

fn main() -> std::io::Result<()> {
    let dir = std::env::args().nth(1).expect("footprint library directory");
    let code = std::env::args().nth(2).expect("identifier").to_uppercase();
    let bundle = std::env::args().nth(3).expect("hardware/torc directory, for the art sources");
    let mut f = Art(vec![]);
    for (s, x) in [("W", 27.0), ("V", 30.0), ("U", 33.0)] {
        f.text(s, at(x, 9.25), 1.0, W);
    }
    // Muni squiggle, as on A2.3 (A1_muni), turned to stand in the gap between the gate driver
    // passives and the CAN transceiver.
    f.import(&format!("{bundle}/A23/Muni.pretty/A1_muni.kicad_mod"), 1.0, 90., at(37.0, 34.0), None)?;
    // Rim, front view angles. Quiet over the serial box, J1, the board name, the protection FET and its controller, the bus ports
    // (plug bodies sit on the rim), C38, USB, the status LED corner and the TVS.
    // Board name right of J1's tails and a write-on serial box left of them.
    f.text("TORC A2.4", at(40.2, 7.6), 1.0, W);
    f.poly(&[at(17.5, 6.3), at(23.2, 6.3), at(23.2, 8.9), at(17.5, 8.9), at(17.5, 6.3)], W);
    f.text("SN", at(18.5, 7.6), 0.7, 0.12);
    f.text("STAT", at(22.9, 53.0), 0.7, 0.12);
    // Chain direction by convention: in at J4, out at J5. The two ports are the same bus.
    f.arrow(at(6.0, 22.3), at(8.4, 22.3), 0.45, W);
    f.text("IN", at(10.1, 22.3), 0.9, W);
    f.text("OUT", at(49.2, 37.9), 0.9, W);
    f.arrow(at(51.0, 37.9), at(53.4, 37.9), 0.45, W);
    bezel(&mut f, &[(304., 60.), (68., 112.), (122., 135.), (164., 214.), (224., 232.), (248., 292.)]);
    for (x, y) in [(8.8, 18.7), (51.2, 18.7), (8.8, 41.3), (51.2, 41.3)] {
        f.arc(at(x, y), 2.35, 0., 360., W);
    }
    f.write(&dir, "A24_silk_front", "F.SilkS", false)?;

    let mut r = Art(vec![]);
    // Rear phase letters are bare copper on the strips (below); ink ones are on the front.
    // J4 at nine o'clock, J5 at three: + and - beside the power pin rows, H and L past the CAN pins.
    for (s, x, y) in [("+", 9.3, 27.0), ("-", 9.3, 30.0), ("H", 11.3, 35.0), ("L", 14.3, 35.0), ("+", 50.7, 33.0), ("-", 50.7, 30.0), ("H", 48.7, 25.0), ("L", 45.7, 25.0)] {
        r.text(s, rv(x, y), 0.9, W);
    }
    for (s, y) in [("3V3", 39.3), ("DIO", 41.3), ("CLK", 43.3), ("RST", 45.3), ("GND", 47.3)] {
        r.text(s, rv(16.4, y), 0.8, 0.12);
    }
    r.text("BOOT", rv(13.7, 51.1), 0.8, 0.12);
    // Rear-view angles: clockwise from the top as seen from the rear.
    r.arc_text(&code, 25.6, 213., 1.0, false, W);
    r.arc_text("MUNI  TORC", 25.3, 270., 1.15, true, W);
    r.arc_text("STUDY  NO FAB", 25.3, 90., 1.15, true, W);
    // Orc mask (source/orc_mask.kicad_mod, drawn for the rear legend) at 0.62 scale below the
    // encoder, clear of the J1 header and its plug, in a bolder stroke. The magnet target above
    // and D5 below set its size. Its own frame is already the rear view.
    r.import(&format!("{bundle}/source/orc_mask.kicad_mod"), 0.62, 0., (0., 41.4 - 30.), Some(0.2))?;
    // Power path: outlines of the rear phase and bus strips, read from the routed board, 0.3 mm
    // inside the copper edge. Left out under J1 and round the port pins.
    let loon = std::fs::read_to_string(format!("{bundle}/A24/torc.loon"))?;
    let pins: Vec<(P, f64)> = [(11.3, 27.), (14.3, 27.), (11.3, 30.), (14.3, 30.), (11.3, 33.), (14.3, 33.), (48.7, 27.), (45.7, 27.), (48.7, 30.), (45.7, 30.), (48.7, 33.), (45.7, 33.)]
        .iter().map(|&(x, y)| (rv(x, y), 1.7)).collect();
    for net in ["W", "V", "U", "VBUS48"] {
        let segs: Vec<(P, P, f64)> = strips(&loon, "BCu", net, 2.0).iter().map(|&(a, b, w)| (rv(a.0, a.1), rv(b.0, b.1), w)).collect();
        r.strip_outline(&segs, 0.3, &pins, &|p| p.1 > 11.6 - 30., W);
    }
    // Phase letters in bare copper: mask openings on the phase strips, which also take a probe.
    let mut gold = Art(vec![]);
    for (s, x) in [("W", 20.0), ("V", 30.0), ("U", 40.0)] {
        gold.text(s, rv(x, 14.2), 2.2, 0.35);
    }
    // Pin cards beside the encoder, one per port, each laid out as that port is seen from the
    // rear. By function, not by pin number.
    for (cx, rows) in [(22.5, [("+ +", "48V"), ("- -", "GND"), ("L H", "CAN")]), (37.5, [("H L", "CAN"), ("- -", "GND"), ("+ +", "48V")])] {
        let c = rv(cx, 30.);
        r.poly(&[(c.0 - 3.1, c.1 - 3.4), (c.0 + 3.1, c.1 - 3.4), (c.0 + 3.1, c.1 + 3.4), (c.0 - 3.1, c.1 + 3.4), (c.0 - 3.1, c.1 - 3.4)], 0.12);
        r.text("48V 13A", (c.0, c.1 - 2.45), 0.7, 0.12);
        r.poly(&[(c.0 - 3.1, c.1 - 1.6), (c.0 + 3.1, c.1 - 1.6)], 0.12);
        for (k, (pins, name)) in rows.iter().enumerate() {
            let y = c.1 - 0.6 + 1.45 * k as f64;
            r.text_left(pins, c.0 - 2.7, y, 0.7, 0.12);
            r.text_left(name, c.0 + 0.3, y, 0.7, 0.12);
        }
    }
    // Rim, rear view angles (360 minus the front angle). Quiet over J1, the protection parts,
    // D8, the test pad TP6, USB, and the three arcs of lettering.
    bezel(&mut r, &[(338., 22.), (300., 314.), (284., 290.), (247., 293.), (204., 233.), (164., 196.), (136., 142.), (67., 113.)]);
    for (x, y) in [(8.8, 18.7), (51.2, 18.7), (8.8, 41.3), (51.2, 41.3)] {
        r.arc(rv(x, y), 2.35, 0., 360., W);
    }
    // Bus voltage at both ports.
    hazard(&mut r, rv(9.2, 23.6), 1.8);
    hazard(&mut r, rv(50.8, 36.4), 1.8);
    // Magnet target round the encoder: a 6 mm ring (open at the top, over C1) and a crosshair.
    r.arc(rv(30., 30.), 3.0, 32., 328., W);
    for d in [90., 180., 270.] {
        r.poly(&[polar(rv(30., 30.), 3.0, d), polar(rv(30., 30.), 3.6, d)], W);
    }
    r.poly(&[polar(rv(30., 30.), 4.0, 0.), polar(rv(30., 30.), 4.6, 0.)], W);
    // SWD pin 1 (3V3): arrow outside the pad, pointing in.
    r.poly(&[rv(12.3, 39.3), rv(11.85, 39.02), rv(11.85, 39.58), rv(12.3, 39.3)], 0.12);
    r.arc_text("A2.4", 25.6, 228., 0.8, false, 0.12);
    write_groups(&dir, "A24_silk_back", &[(&r, "B.SilkS"), (&gold, "B.Mask")], true)?;
    eprintln!("front {} strokes, rear {} strokes", f.0.len(), r.0.len());
    Ok(())
}
