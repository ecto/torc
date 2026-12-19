//! torc_bom CPL.csv MAP.tsv > BOM.csv: group a KiCad placement file by value and footprint and
//! attach manufacturer part numbers from MAP.tsv (`value<TAB>footprint<TAB>mpn<TAB>maker<TAB>note`,
//! footprint `*` matches any). A group with no map entry or an MPN of `TBD` is reported on stderr
//! and the exit code is 1, so an incomplete BOM cannot pass silently.
//! Build: rustc -O source/torc_bom.rs -o torc_bom
use std::collections::BTreeMap;

fn fields(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut q) = (vec![], String::new(), false);
    for c in line.chars() {
        match c {
            '"' => q = !q,
            ',' if !q => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cpl = std::fs::read_to_string(&a[1]).expect("cpl");
    let map = std::fs::read_to_string(&a[2]).expect("map");
    let map: Vec<Vec<&str>> = map.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(|l| l.split('\t').collect()).collect();
    let mut groups: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for l in cpl.lines().skip(1) {
        let f = fields(l);
        groups.entry((f[1].clone(), f[2].clone())).or_default().push(f[0].clone());
    }
    let mut bad = 0;
    println!("Qty,References,Value,Footprint,MPN,Manufacturer,Note");
    for ((val, fp), mut refs) in groups {
        refs.sort_by_key(|r| (r.trim_end_matches(|c: char| c.is_ascii_digit()).to_string(), r.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<u32>().unwrap_or(0)));
        let hit = map.iter().find(|m| m[0] == val && (m[1] == "*" || m[1] == fp));
        let (mpn, mk, note) = hit.map_or(("", "", ""), |m| (m[2], m.get(3).copied().unwrap_or(""), m.get(4).copied().unwrap_or("")));
        if mpn.is_empty() || mpn == "TBD" {
            bad += 1;
            eprintln!("no part number: {val} ({fp}): {}", refs.join(" "));
        }
        println!("{},\"{}\",\"{}\",{},\"{}\",\"{}\",\"{}\"", refs.len(), refs.join(" "), val, fp, mpn, mk, note);
    }
    if bad > 0 {
        eprintln!("{bad} groups without a part number");
        std::process::exit(1);
    }
}
