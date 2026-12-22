//! torc_slivers BOARD.kicad_pcb [WIDTH_MM MIN_LEN_MM ANGLE_DEG]: list acute copper spikes in the filled zones of a
//! KiCad export, with positions, using vcad's sliver check. KiCad's headless DRC counts slivers but
//! gives no position. Defaults are KiCad's: 0.08 mm, 0.0008 mm, 20 degrees.

use vcad_ecad_pcb::sliver::find_slivers;
use vcad_ir::Vec2;

fn main() -> std::io::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&a[1])?;
    let w: f64 = a.get(2).map_or(0.08, |s| s.parse().unwrap());
    let min: f64 = a.get(3).map_or(0.0008, |s| s.parse().unwrap());
    let ang: f64 = a.get(4).map_or(20.0, |s| s.parse().unwrap());
    let mut total = 0;
    for block in text.split("(filled_polygon").skip(1) {
        let layer = block.split('"').nth(1).unwrap_or("?").to_string();
        let body = block.split("(filled_polygon").next().unwrap();
        let body = &body[..body.find("\n\t\t)").unwrap_or(body.len())];
        let pts: Vec<Vec2> = body
            .split("(xy ")
            .skip(1)
            .filter_map(|s| {
                let mut it = s.split(|c| c == ' ' || c == ')');
                Some(Vec2::new(it.next()?.parse().ok()?, it.next()?.parse().ok()?))
            })
            .collect();
        for s in find_slivers(&pts, w, min, ang) {
            total += 1;
            println!("{layer} ({:.3}, {:.3}) angle {:.1} deg, reach {:.3} mm, thin for {:.3} mm", s.at.x, s.at.y, s.angle_deg, s.length, s.thin);
        }
    }
    eprintln!("{total} slivers under {ang} degrees thinner than {w} mm for over {min} mm");
    Ok(())
}
