//! Store vcad's pour in an exported KiCad board so a headless KiCad DRC checks the real fill.
//! Copy to crates/vcad-ecad-pcb/examples/ in a vcad checkout carrying A22/vcad-kicad-zones.patch.
//!   torc_a24_fill board.kicad_pcb < torc-a22.vcad     (rewrites the board in place)
use vcad_ecad_pcb::copper_pour::fill_zones;
use vcad_ecad_pcb::sliver::trim_slivers;
use vcad_ir::ecad::Pcb;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut doc: serde_json::Value = serde_json::from_reader(std::io::stdin())?;
    let board: Pcb = serde_json::from_value(doc["nodes"]["1"]["op"]["board"].take())?;
    let path = std::env::args().nth(1).unwrap();
    let text = std::fs::read_to_string(&path)?;
    assert!(!text.contains("(filled_polygon"));
    let fills: Vec<_> = fill_zones(&board).into_iter().map(|f| f.polygons).collect();
    // Trim acute spikes thinner than 0.08 mm (KiCad's copper_sliver test) back to 0.08 mm wide.
    // Copper sits on the same side of every ring: the side the largest (outer) ring winds to.
    let area = |r: &Vec<vcad_ir::Vec2>| (0..r.len()).map(|i| { let (a, b) = (r[i], r[(i + 1) % r.len()]); a.x * b.y - b.x * a.y }).sum::<f64>();
    let fills: Vec<Vec<Vec<vcad_ir::Vec2>>> = fills
        .into_iter()
        .map(|rings| {
            let left = rings.iter().map(area).max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(1.0) > 0.0;
            rings.iter().map(|r| trim_slivers(r, left, 0.08, 0.0008, 20.0)).collect()
        })
        .collect();
    // The pours are drawn at 0.44 mm for margin; 0.40 mm is the rule KiCad should enforce.
    assert_eq!(text.matches("(clearance 0.44)").count(), board.zones.len());
    let text = text.replace("(clearance 0.44)", "(clearance 0.4)").replace("(min_thickness 0.44)", "(min_thickness 0.4)");
    let out = vcad_ecad_symbols::kicad_write::add_zone_fills(&text, &board, &fills);
    eprintln!("{} zones, {} filled polygons written", board.zones.len(), out.matches("(filled_polygon").count());
    std::fs::write(path, out)?;
    Ok(())
}
