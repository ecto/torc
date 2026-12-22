//! JLCPCB assembly files for torc-a27: BOM (Comment,Designator,Footprint,LCSC Part #) and
//! CPL (Designator,Mid X,Mid Y,Layer,Rotation) from torc-a27-bom-lcsc.csv + fab/torc-a27-cpl.csv.
//! DNP rows (value contains "DNP") are dropped; CPL rows without a BOM line (test pads, J1) are dropped.
//! Usage: jlc_a27 [hardware/A27]
use std::collections::BTreeSet;
use std::path::PathBuf;

fn is_lcsc(p: &str) -> bool {
    p.len() > 1 && p.starts_with('C') && p[1..].chars().all(|c| c.is_ascii_digit())
}

/// JLC/EasyEDA 0-degree orientation vs our footprint drawings (degrees CCW, added to the KiCad
/// angle). JLC's zero: 2-terminal polarised parts cathode/pin 1 on the LEFT; ICs pin 1 top-left
/// with pins 1..n down the left side. UNVERIFIED: derived from the
/// drawings only; every polarized part (incl. D6, Qs, U1, U2) still has to be checked in JLC's preview.
fn jlc_rot_offset(pkg: &str) -> f64 {
    match pkg {
        // pad 1 (cathode) drawn on the RIGHT (+x); SMA (A24_SMA) has it on the left -> no offset.
        "A24_SOD123" => 180.0,
        // U3 TSSOP-16 drawn turned 90 deg (pin 1 bottom-left, pins 1-8 along the south row).
        "A27_TSSOP16" => 90.0,
        _ => 0.0,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "hardware/A27".into()));
    let out = dir.join("fab/jlc");
    std::fs::create_dir_all(&out)?;

    let mut bom_in = csv::Reader::from_path(dir.join("torc-a27-bom-lcsc.csv"))?;
    let h = bom_in.headers()?.clone();
    let col = |n: &str| h.iter().position(|c| c == n).ok_or(format!("BOM missing column {n}"));
    let (c_ref, c_val, c_pkg, c_lcsc) = (col("RefDes")?, col("Value")?, col("Package")?, col("LCSC_Part")?);

    let mut bom = csv::Writer::from_path(out.join("torc-a27-jlc-bom.csv"))?;
    bom.write_record(["Comment", "Designator", "Footprint", "LCSC Part #"])?;
    let mut placed: BTreeSet<String> = BTreeSet::new();
    for r in bom_in.records() {
        let r = r?;
        let refs: Vec<&str> = r[c_ref].split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        if r[c_val].contains("DNP") {
            eprintln!("DNP, skipped: {}", refs.join(","));
            continue;
        }
        let lcsc = r[c_lcsc].trim();
        if !is_lcsc(lcsc) {
            eprintln!("no LCSC part (consign/global-source): {} = {} [{}]", refs.join(","), &r[c_val], lcsc);
        }
        bom.write_record([&r[c_val], &refs.join(","), &r[c_pkg], if is_lcsc(lcsc) { lcsc } else { "" }])?;
        placed.extend(refs.iter().map(|s| s.to_string()));
    }
    bom.flush()?;

    let mut pos = csv::Reader::from_path(dir.join("fab/torc-a27-cpl.csv"))?;
    let mut cpl = csv::Writer::from_path(out.join("torc-a27-jlc-cpl.csv"))?;
    cpl.write_record(["Designator", "Mid X", "Mid Y", "Layer", "Rotation"])?;
    let (mut n, mut seen) = (0, BTreeSet::new());
    for r in pos.records() {
        let r = r?;
        let rf = r[0].to_string();
        if !placed.contains(&rf) { continue; }
        let x: f64 = r[3].parse()?;
        let y: f64 = r[4].parse()?;
        let rot = (r[5].parse::<f64>()? + jlc_rot_offset(&r[2])).rem_euclid(360.0);
        let layer = if &r[6] == "top" { "Top" } else { "Bottom" };
        cpl.write_record([rf.clone(), format!("{x:.4}mm"), format!("{y:.4}mm"), layer.into(), format!("{rot:.0}")])?;
        seen.insert(rf);
        n += 1;
    }
    cpl.flush()?;
    let missing: Vec<_> = placed.difference(&seen).collect();
    if !missing.is_empty() {
        return Err(format!("BOM refs with no placement: {missing:?}").into());
    }
    eprintln!("wrote {} BOM placements, {} CPL rows to {}", placed.len(), n, out.display());
    Ok(())
}
