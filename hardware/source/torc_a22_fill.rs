//! Store vcad's pour in an exported KiCad board so a headless KiCad DRC checks the real fill.
//! Copy to crates/vcad-ecad-pcb/examples/ in a vcad checkout carrying A22/vcad-kicad-zones.patch.
//!   torc_a22_fill board.kicad_pcb < torc-a22.vcad     (rewrites the board in place)
use vcad_ecad_pcb::copper_pour::fill_zones;
use vcad_ir::ecad::Pcb;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut doc: serde_json::Value = serde_json::from_reader(std::io::stdin())?;
    let board: Pcb = serde_json::from_value(doc["nodes"]["1"]["op"]["board"].take())?;
    let path = std::env::args().nth(1).unwrap();
    let text = std::fs::read_to_string(&path)?;
    assert!(!text.contains("(filled_polygon"));
    let fills: Vec<_> = fill_zones(&board).into_iter().map(|f| f.polygons).collect();
    // The pours are drawn at 0.41 mm for margin; 0.40 mm is the rule KiCad should enforce.
    assert_eq!(text.matches("(clearance 0.41)").count(), board.zones.len());
    let text = text.replace("(clearance 0.41)", "(clearance 0.4)").replace("(min_thickness 0.41)", "(min_thickness 0.4)");
    let out = vcad_ecad_symbols::kicad_write::add_zone_fills(&text, &board, &fills);
    eprintln!("{} zones, {} filled polygons written", board.zones.len(), out.matches("(filled_polygon").count());
    std::fs::write(path, out)?;
    Ok(())
}
