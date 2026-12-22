//! torc Si A2.3 silkscreen. Writes two art footprints (origin at the board centre) into a
//! footprint library: front legend and rear hold mark. Text is drawn with vcad's stroke font
//! as plain lines, so vcad, KiCad and the renders all show the same thing.
//!
//!   torc_a23_art A23/Muni.pretty CODE
//!
//! CODE is the short identifier printed on the rear: the first seven hex digits of the
//! SHA-256 of the Loon master. A git commit hash cannot be used, because the legend is
//! part of the commit it would name.
//!
//! Function first: polarity at both bus ports, U V W at the phase pads, pin 1 and a name at
//! the debug header, a pin legend for the keyed bus plug. The rest is a bezel.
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
    fn write(&self, dir: &str, name: &str, layer: &str, mirror: bool) -> std::io::Result<()> {
        let mut o = format!("(footprint \"{name}\" (version 20240108) (generator \"vcad\") (layer \"F.Cu\") (attr board_only exclude_from_pos_files exclude_from_bom)\n");
        let m = if mirror { -1. } else { 1. };
        for (a, z, w) in &self.0 {
            o += &format!(" (fp_line (start {:.4} {:.4}) (end {:.4} {:.4}) (stroke (width {w}) (type solid)) (layer \"{layer}\"))\n", m * a.0, a.1, m * z.0, z.1);
        }
        std::fs::write(format!("{dir}/{name}.kicad_mod"), o + ")\n")
    }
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
fn bezel(a: &mut Art, gap: f64, quiet: &[(f64, f64)]) {
    // Ring 1.2 mm inside the edge, open where the USB shell crosses it.
    a.arc((0., 0.), 28.8, 180. + gap, 540. - gap, W);
    for k in 0..72 {
        let deg = k as f64 * 5.;
        if (deg - 180.).abs() < gap + 1. || quiet.iter().any(|q| (deg - q.0).abs() < q.1 || (deg - 360. - q.0).abs() < q.1) {
            continue;
        }
        let len = if k % 18 == 0 { 1.3 } else if k % 3 == 0 { 0.8 } else { 0.4 };
        a.poly(&[polar((0., 0.), 28.8, deg), polar((0., 0.), 28.8 - len, deg)], W);
    }
}

fn main() -> std::io::Result<()> {
    let dir = std::env::args().nth(1).expect("footprint library directory");
    let mut f = Art(vec![]);
    bezel(&mut f, 14., &[(0., 13.), (206., 12.), (154., 12.)]);
    // Outside the high-side drain lands, whose corners reach 26.9 mm from the centre.
    f.arc_text("MUNI  TORC", 27.25, 0., 1.15, true, W);
    // What each bottom port is. No rating is printed: 48 V, 20 A and 60 A are unvalidated.
    f.arc_text("BUS + CAN", 27.2, 206., 1.0, false, W);
    f.arc_text("BUS + CAN", 27.2, 154., 1.0, false, W);
    // Mounting holes.
    for (x, y) in [(11.96878, 11.96878), (11.96878, 48.03122), (48.03122, 11.96878), (48.03122, 48.03122)] {
        f.arc(at(x, y), 2.0, 0., 360., W);
    }
    // Bus polarity, outside each connector body. J5 is turned half a turn, so it mirrors J4.
    for (s, x) in [("+", 17.5), ("-", 22.5), ("-", 37.5), ("+", 42.5)] {
        f.text(s, at(x, 51.85), 1.2, 0.2);
    }
    // Phase pads.
    for (s, x) in [("U", 35.55), ("V", 25.55), ("W", 15.55)] {
        f.text(s, at(x, 12.45), 1.3, 0.18);
    }
    // Debug header: name and pin 1.
    f.text("SWD", at(50.0, 37.1), 1.0, W);
    f.poly(&[at(46.75, 44.0), at(46.15, 43.6), at(46.15, 44.4), at(46.75, 44.0)], W);
    f.text("STAT", at(41.4, 44.75), 0.8, 0.12);
    // Pin legend for the keyed bus plug, drawn as J4 sits: half scale.
    let (lx, ly) = (8.0, 18.6);
    let k = 0.5;
    let body = [(-6.0, -2.6), (9.5, -2.6), (9.5, 2.6), (-6.0, 2.6), (-6.0, -2.6)];
    f.poly(&body.iter().map(|&(x, y)| at(lx - 0.9 + k * x, ly + k * y)).collect::<Vec<_>>(), W);
    for x in [-2.5, 2.5] {
        f.arc(at(lx - 0.9 + k * x, ly), 0.55, 0., 360., W);
    }
    for y in [-1.0, 1.0] {
        let c = (lx - 0.9 + k * 6.35, ly + k * y);
        f.poly(&[at(c.0 - 0.2, c.1 - 0.2), at(c.0 + 0.2, c.1 - 0.2), at(c.0 + 0.2, c.1 + 0.2), at(c.0 - 0.2, c.1 + 0.2), at(c.0 - 0.2, c.1 - 0.2)], 0.12);
    }
    f.text("+", at(lx - 0.9 - 1.25, ly - 2.2), 0.9, W);
    f.text("-", at(lx - 0.9 + 1.25, ly - 2.2), 0.9, W);
    f.text("H", at(lx + 3.0, ly - 2.2), 0.9, W);
    f.text("L", at(lx + 3.0, ly + 2.3), 0.9, W);
    f.text("J4  J5", at(lx - 0.6, ly + 3.9), 0.8, 0.12);
    f.write(&dir, "A23_silk_front", "F.SilkS", false)?;

    // Rear: the hold mark, mirrored so that it reads from the rear.
    let mut r = Art(vec![]);
    bezel(&mut r, 14., &[(0., 54.), (225., 9.)]);
    // Source identifier, rear only.
    let code = std::env::args().nth(2).expect("identifier").to_uppercase();
    r.arc_text(&code, 27.2, 225., 1.0, false, W);
    r.arc_text("TORC   ENGINEERING STUDY   NOT FOR FABRICATION", 27.25, 0., 1.15, true, W);
    r.write(&dir, "A23_silk_back", "B.SilkS", true)?;
    eprintln!("front {} strokes, rear {} strokes", f.0.len(), r.0.len());
    Ok(())
}
