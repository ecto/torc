//! Headless layer view: native board on stdin, one SVG with a panel per copper layer.
//! Usage: torc_view out.svg [x0 y0 x1 y1] [px_per_mm] [label-nets]
use std::fmt::Write;
use vcad_ir::ecad::{PadShape, Pcb, PcbLayer};

fn color(net: &str) -> String {
    match net {
        "GND" => "#5a6b7a".into(),
        "VBUS48" => "#c0392b".into(),
        "V3" => "#d98880".into(),
        "U" | "V" | "W" => "#d4ac0d".into(),
        "SA" | "SB" | "SC" => "#a04000".into(),
        _ => {
            let h = net
                .bytes()
                .fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
            format!("hsl({},75%,50%)", h % 360)
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let doc: serde_json::Value = serde_json::from_reader(std::io::stdin()).unwrap();
    let b: Pcb = serde_json::from_value(doc["nodes"]["1"]["op"]["board"].clone()).unwrap();
    let f = |i: usize, d: f64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    let (x0, y0, x1, y1, s) = (f(1, 0.), f(2, 0.), f(3, 60.), f(4, 60.), f(5, 14.));
    let label = args.get(6).map(|s| s != "0").unwrap_or(true);
    let (w, h) = ((x1 - x0) * s, (y1 - y0) * s);
    let mut o = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{}' height='{}' font-family='monospace'>",
        2. * w + 30.,
        2. * h + 50.
    );
    for (k, layer) in [
        PcbLayer::FCu,
        PcbLayer::In1Cu,
        PcbLayer::In2Cu,
        PcbLayer::BCu,
    ]
    .into_iter()
    .enumerate()
    {
        let (ox, oy) = ((k % 2) as f64 * (w + 10.) + 10., (k / 2) as f64 * (h + 20.) + 20.);
        write!(o, "<svg x='{ox}' y='{oy}' width='{w}' height='{h}' viewBox='{x0} {y0} {} {}'><rect x='{x0}' y='{y0}' width='100' height='100' fill='#111'/>", x1 - x0, y1 - y0).unwrap();
        let pts: Vec<String> = b
            .outline
            .vertices
            .iter()
            .map(|p| format!("{},{}", p.x, p.y))
            .collect();
        write!(o, "<polygon points='{}' fill='#1d1d1d' stroke='#666' stroke-width='0.05'/>", pts.join(" ")).unwrap();
        for c in &b.outline.cutouts {
            let pts: Vec<String> = c.iter().map(|p| format!("{},{}", p.x, p.y)).collect();
            write!(o, "<polygon points='{}' fill='#000' stroke='#666' stroke-width='0.05'/>", pts.join(" ")).unwrap();
        }
        for t in b.traces.iter().filter(|t| t.layer == layer) {
            write!(o, "<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='{}' stroke-width='{}' stroke-linecap='round' opacity='0.8'/>", t.start.x, t.start.y, t.end.x, t.end.y, color(&t.net), t.width).unwrap();
        }
        for fp in &b.footprints {
            let on = if fp.front { PcbLayer::FCu } else { PcbLayer::BCu };
            assert_eq!(fp.rotation, 0.);
            for p in &fp.pads {
                let thru = p.drill.is_some();
                if !(thru || on == layer) {
                    continue;
                }
                let (cx, cy) = (fp.position.x + p.position.x, fp.position.y + p.position.y);
                let net = p.net.clone().unwrap_or_default();
                let fill = if net.is_empty() { "#444".into() } else { color(&net) };
                match &p.shape {
                    PadShape::Rect { width, height }
                    | PadShape::Oval { width, height }
                    | PadShape::RoundRect { width, height, .. } => write!(o, "<rect x='{}' y='{}' width='{width}' height='{height}' fill='{fill}' stroke='#fff' stroke-width='0.03'/>", cx - width / 2., cy - height / 2.).unwrap(),
                    PadShape::Circle { diameter } => write!(o, "<circle cx='{cx}' cy='{cy}' r='{}' fill='{fill}' stroke='#fff' stroke-width='0.03'/>", diameter / 2.).unwrap(),
                    _ => {}
                }
                if label && s >= 30. {
                    write!(o, "<text x='{cx}' y='{}' font-size='0.22' fill='#fff' text-anchor='middle'>{}</text>", cy + 0.08, p.number).unwrap();
                }
            }
            if on == layer && label {
                write!(o, "<text x='{}' y='{}' font-size='{}' fill='#0f0' text-anchor='middle'>{}</text>", fp.position.x, fp.position.y, (9. / s).max(0.35), fp.reference).unwrap();
            }
        }
        for v in &b.vias {
            write!(o, "<circle cx='{}' cy='{}' r='{}' fill='{}' stroke='#fff' stroke-width='0.04'/><circle cx='{}' cy='{}' r='{}' fill='#000'/>", v.position.x, v.position.y, v.diameter / 2., color(&v.net), v.position.x, v.position.y, v.drill / 2.).unwrap();
        }
        if label && s >= 30. {
            for t in b.traces.iter().filter(|t| t.layer == layer) {
                let len = (t.start.x - t.end.x).hypot(t.start.y - t.end.y);
                if len > 1.6 {
                    write!(o, "<text x='{}' y='{}' font-size='0.25' fill='#fff' text-anchor='middle'>{}</text>", (t.start.x + t.end.x) / 2., (t.start.y + t.end.y) / 2., t.net).unwrap();
                }
            }
        }
        // 5 mm grid ticks
        let mut g = (x0 / 5.).ceil() * 5.;
        while g <= x1 {
            write!(o, "<line x1='{g}' y1='{y0}' x2='{g}' y2='{y1}' stroke='#fff' stroke-width='0.02' opacity='0.25'/><text x='{}' y='{}' font-size='{}' fill='#aaa'>{g}</text>", g + 0.05, y0 + 12. / s, 10. / s).unwrap();
            g += 5.;
        }
        let mut g = (y0 / 5.).ceil() * 5.;
        while g <= y1 {
            write!(o, "<line x1='{x0}' y1='{g}' x2='{x1}' y2='{g}' stroke='#fff' stroke-width='0.02' opacity='0.25'/><text x='{}' y='{}' font-size='{}' fill='#aaa'>{g}</text>", x0 + 0.05, g - 0.05, 10. / s).unwrap();
            g += 5.;
        }
        write!(o, "</svg><text x='{ox}' y='{}' font-size='13' fill='#000'>{layer:?}</text>", oy - 5.).unwrap();
    }
    o += "</svg>";
    std::fs::write(&args[0], o).unwrap();
}
