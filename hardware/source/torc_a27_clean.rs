//! torc-a27 DRC cleanup: reads <in>/torc-a27.vcad + <in>/drc.json (KiCad 9 `pcb drc --format json`),
//! drops dangling tracks/vias, trims copper slivers, unifies A24_SOD123 silk, gives R30A its own
//! A27_2512_BRAKE footprint, re-exports the KiCad project and emits Muni.pretty + fp-lib-table.
//! Re-run DRC on <out> and feed it back until "0 dangling" and 0 violations (6 passes from 3ff30b4).
//! Usage: clean_a27 <in_dir> <out_dir>

use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use vcad_ecad_pcb::copper_pour::fill_zones;
use vcad_ecad_pcb::drc::{check_drc, net_islands, DrcSeverity};
use vcad_ecad_symbols::{parse_kicad_pcb, write_kicad_project};
use vcad_ir::ecad::{Net, Pcb, PcbLayer, PcbLayer::*, SchematicSheet};
use vcad_ir::Vec2;

fn layer_name(l: PcbLayer) -> &'static str {
    match l { FCu => "F.Cu", In1Cu => "In1.Cu", In2Cu => "In2.Cu", BCu => "B.Cu", _ => "F.Cu" }
}
fn num(v: f64) -> String {
    let s = format!("{:.6}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".to_string() } else { s.to_string() }
}
fn key(p: Vec2) -> (i64, i64) { ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64) }
fn uuid_num(u: &str) -> u64 {
    u64::from_str_radix(u.rsplit('-').next().unwrap(), 16).unwrap()
}

fn trim_slivers(ring: &[Vec2], copper_left: bool, width_tol: f64, min_len: f64, angle_tol_deg: f64) -> Vec<Vec2> {
    let mut r = ring.to_vec();
    for _ in 0..8 {
        let mut p: Vec<Vec2> = Vec::with_capacity(r.len());
        for &q in &r { if p.last().map_or(true, |l: &Vec2| key(*l) != key(q)) { p.push(q); } }
        while p.len() > 1 && key(p[0]) == key(p[p.len() - 1]) { p.pop(); }
        let n = p.len();
        if n < 3 { return p; }
        let edges: HashSet<((i64, i64), (i64, i64))> = (0..n).map(|i| (key(p[i]), key(p[(i + 1) % n]))).collect();
        let bridge = |i: usize| { let (a, b) = (key(p[i]), key(p[(i + 1) % n])); edges.contains(&(b, a)) };
        let mut tips: HashSet<(i64, i64)> = HashSet::new();
        for i in 0..n {
            let prev = (i + n - 1) % n;
            if bridge(prev) || bridge(i) { continue; }
            let (a, b, c) = (p[prev], p[i], p[(i + 1) % n]);
            let (v1, v2) = (Vec2::new(a.x - b.x, a.y - b.y), Vec2::new(c.x - b.x, c.y - b.y));
            let (l1, l2) = (v1.x.hypot(v1.y), v2.x.hypot(v2.y));
            if l1 < 1e-9 || l2 < 1e-9 { continue; }
            let mut ang = (v2.x * v1.y - v2.y * v1.x).atan2(v2.x * v1.x + v2.y * v1.y);
            if !copper_left { ang = -ang; }
            if ang < 0.0 { ang += std::f64::consts::TAU; }
            let deg = ang.to_degrees();
            let short = l1.min(l2);
            let thin = (width_tol / (2.0 * (ang / 2.0).sin()).max(1e-12)).min(short);
            if deg < angle_tol_deg && thin > min_len { tips.insert(key(b)); }
        }
        if tips.is_empty() { return p; }
        let mut next = Vec::with_capacity(n + tips.len());
        for i in 0..n {
            let b = p[i];
            if !tips.contains(&key(b)) { next.push(b); continue; }
            let (a, c) = (p[(i + n - 1) % n], p[(i + 1) % n]);
            let (l1, l2) = ((a.x - b.x).hypot(a.y - b.y), (c.x - b.x).hypot(c.y - b.y));
            let ang = {
                let (v1, v2) = (Vec2::new(a.x - b.x, a.y - b.y), Vec2::new(c.x - b.x, c.y - b.y));
                (v2.x * v1.y - v2.y * v1.x).atan2(v2.x * v1.x + v2.y * v1.y).abs()
            };
            let d = (width_tol / (2.0 * (ang / 2.0).sin()).max(1e-9)).min(l1.min(l2));
            next.push(Vec2::new(b.x + (a.x - b.x) * d / l1, b.y + (a.y - b.y) * d / l1));
            next.push(Vec2::new(b.x + (c.x - b.x) * d / l2, b.y + (c.y - b.y) * d / l2));
        }
        r = next;
    }
    r
}
fn ring_area(r: &[Vec2]) -> f64 { r.iter().zip(r.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - a.y * b.x).sum::<f64>() / 2.0 }
fn ring_contains(r: &[Vec2], p: Vec2) -> bool {
    let mut inside = false;
    for (a, b) in r.iter().zip(r.iter().cycle().skip(1)) {
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x { inside = !inside; }
    }
    inside
}
fn fracture_fill(rings: &[Vec<Vec2>]) -> Vec<Vec<Vec2>> {
    let rings: Vec<&Vec<Vec2>> = rings.iter().filter(|r| r.len() >= 3).collect();
    let Some(sign) = rings.iter().map(|r| ring_area(r)).max_by(|a, b| a.abs().total_cmp(&b.abs())).map(f64::signum) else { return Vec::new(); };
    let (outers, holes): (Vec<_>, Vec<_>) = rings.into_iter().partition(|r| ring_area(r) * sign > 0.0);
    let mut islands: Vec<(Vec<Vec2>, Vec<&Vec<Vec2>>)> = outers.iter().map(|o| ((*o).clone(), Vec::new())).collect();
    for h in holes {
        let owner = outers.iter().enumerate().filter(|(_, o)| ring_contains(o, h[0]))
            .min_by(|a, b| ring_area(a.1).abs().total_cmp(&ring_area(b.1).abs())).map(|(i, _)| i);
        if let Some(i) = owner { islands[i].1.push(h); }
    }
    let max_x = |r: &[Vec2]| r.iter().map(|v| v.x).fold(f64::MIN, f64::max);
    islands.into_iter().map(|(mut poly, mut holes)| {
        holes.sort_by(|a, b| max_x(b).total_cmp(&max_x(a)));
        for h in holes {
            let m = (0..h.len()).max_by(|&a, &b| h[a].x.total_cmp(&h[b].x)).unwrap();
            let hm = h[m];
            let mut best: Option<(f64, usize)> = None;
            for i in 0..poly.len() {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                if (a.y > hm.y) != (b.y > hm.y) || (a.y == hm.y && b.y == hm.y) {
                    let x = if a.y == b.y { a.x.max(b.x) } else { a.x + (hm.y - a.y) * (b.x - a.x) / (b.y - a.y) };
                    if x >= hm.x && best.map_or(true, |(bx, _)| x < bx) {
                        best = Some((x, if a.x > b.x { i } else { (i + 1) % poly.len() }));
                    }
                }
            }
            let Some((ix, mut p)) = best else { continue };
            let pp = poly[p];
            let tri = [hm, Vec2::new(ix, hm.y), pp];
            let mut tan = f64::MAX;
            for (i, v) in poly.iter().enumerate() {
                if v.x >= hm.x && v.x <= pp.x.max(ix) && (v.x != pp.x || v.y != pp.y) && ring_contains(&tri, *v) {
                    let t = (v.y - hm.y).abs() / (v.x - hm.x).max(1e-12);
                    if t < tan { tan = t; p = i; }
                }
            }
            let mut joined = Vec::with_capacity(poly.len() + h.len() + 2);
            joined.extend_from_slice(&poly[..=p]);
            joined.extend(h[m..].iter().chain(h[..=m].iter()).copied());
            joined.extend_from_slice(&poly[p..]);
            poly = joined;
        }
        poly
    }).collect()
}
fn add_zone_fills(text: &str, pcb: &Pcb, fills: &[Vec<Vec<Vec2>>]) -> String {
    assert_eq!(fills.len(), pcb.zones.len(), "one fill per zone");
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    for (zone, rings) in pcb.zones.iter().zip(fills) {
        let start = rest.find("\t(zone\n").expect("zone block");
        let end = start + rest[start..].find("\n\t)\n").expect("zone end") + 1;
        out.push_str(&rest[..end]);
        for island in fracture_fill(rings) {
            out.push_str("\t\t(filled_polygon\n");
            out.push_str(&format!("\t\t\t(layer \"{}\")\n", layer_name(zone.layer)));
            out.push_str("\t\t\t(pts\n");
            for v in &island { out.push_str(&format!("\t\t\t\t(xy {} {})\n", num(v.x), num(v.y))); }
            out.push_str("\t\t\t)\n\t\t)\n");
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let in_dir = PathBuf::from(args.get(1).map(|s| s.as_str()).unwrap_or("hardware/A27"));
    let out_dir = PathBuf::from(args.get(2).map(|s| s.as_str()).unwrap_or("/tmp/a27-clean"));
    std::fs::create_dir_all(&out_dir)?;

    let raw = std::fs::read_to_string(in_dir.join("torc-a27.vcad"))?;
    let mut doc: Value = serde_json::from_str(&raw)?;
    let mut pcb: Pcb = serde_json::from_value(doc["nodes"]["1"]["op"]["board"].take())?;
    let mut sheet: SchematicSheet = serde_json::from_value(doc["schematic"].take())?;
    let drc: Value = serde_json::from_str(&std::fs::read_to_string(in_dir.join("drc.json"))?)?;

    // UUID base offsets from the exported board: writer numbers every item sequentially.
    let ktext_old = std::fs::read_to_string(in_dir.join("torc-a27.kicad_pcb"))?;
    let seg_lines: Vec<&str> = ktext_old.lines().collect();
    let mut trace_base = None;
    let mut via_base = None;
    let mut seg_seen = 0usize;
    for (i, l) in seg_lines.iter().enumerate() {
        let t = l.trim();
        if t == "(segment" && trace_base.is_none() {
            for l2 in seg_lines.iter().skip(i + 1).take(8) {
                if l2.contains("(uuid ") {
                    let u = l2.split('"').nth(1).unwrap();
                    trace_base = Some(uuid_num(u));
                    break;
                }
            }
        }
        if t == "(segment" { seg_seen += 1; }
        if t == "(via" && via_base.is_none() {
            for l2 in seg_lines.iter().skip(i + 1).take(8) {
                if l2.contains("(uuid ") {
                    let u = l2.split('"').nth(1).unwrap();
                    via_base = Some(uuid_num(u));
                    break;
                }
            }
        }
    }
    let trace_base = trace_base.expect("first segment uuid");
    let via_base = via_base.expect("first via uuid");
    eprintln!("uuid bases: trace={:#x} via={:#x}; kicad segments={} vias={}",
        trace_base, via_base, seg_seen,
        ktext_old.lines().filter(|l| l.trim() == "(via").count());

    let mut tidx: Vec<usize> = vec![];
    let mut vidx: Vec<usize> = vec![];
    for v in drc["violations"].as_array().unwrap() {
        match v["type"].as_str().unwrap_or("") {
            "track_dangling" => {
                for it in v["items"].as_array().unwrap() {
                    let n = uuid_num(it["uuid"].as_str().unwrap());
                    assert!(n >= trace_base);
                    tidx.push((n - trace_base) as usize);
                }
            }
            "via_dangling" => {
                for it in v["items"].as_array().unwrap() {
                    let n = uuid_num(it["uuid"].as_str().unwrap());
                    assert!(n >= via_base);
                    vidx.push((n - via_base) as usize);
                }
            }
            _ => {}
        }
    }
    tidx.sort_unstable();
    tidx.dedup();
    vidx.sort_unstable();
    vidx.dedup();
    eprintln!("to remove: {} dangling traces, {} dangling vias", tidx.len(), vidx.len());
    for &i in &tidx {
        assert!(i < pcb.traces.len());
        let t = &pcb.traces[i];
        eprintln!("  rm trace[{}] {} {:?} ({:.2},{:.2})->({:.2},{:.2})", i, t.net, t.layer, t.start.x, t.start.y, t.end.x, t.end.y);
    }
    for &j in &vidx {
        assert!(j < pcb.vias.len());
        let v = &pcb.vias[j];
        eprintln!("  rm via[{}] {} ({:.2},{:.2})", j, v.net, v.position.x, v.position.y);
    }

    // Islands + DRC before
    let names: Vec<String> = pcb.nets.iter().map(|n| n.name.clone()).collect();
    let open_before: Vec<(String, usize)> = {
        let isl = net_islands(&pcb, &names);
        isl.into_iter().filter(|(_, n)| *n != 1).collect()
    };
    let drc_before: Vec<_> = check_drc(&pcb).into_iter().filter(|v| v.severity == DrcSeverity::Error).collect();
    eprintln!("before: vcad errors={} open_nets={:?}", drc_before.len(), open_before);
    for e in drc_before.iter().take(10) {
        eprintln!("  ERR [{:?}] {} @ ({:.2},{:.2})", e.rule, e.message, e.position.x, e.position.y);
    }

    // Apply removals. Two flagged tracks carry a mid-trace T-junction: trim
    // their dangling tail instead of deleting the whole connecting track.
    let mut trimmed_special = 0usize;
    let tset: HashSet<usize> = tidx.iter().copied().collect();
    let mut ti = 0usize;
    pcb.traces.retain_mut(|tr| {
        let i = ti; ti += 1;
        if !tset.contains(&i) { return true; }
        if tr.net == "nFAULT" && tr.layer == BCu
            && (tr.start.x - 26.08).abs() < 0.01 && (tr.start.y - 35.95).abs() < 0.01
            && (tr.end.x - 26.08).abs() < 0.01 && (tr.end.y - 38.95).abs() < 0.01 {
            tr.end = Vec2::new(26.08, 36.30);
            trimmed_special += 1;
            return true;
        }
        if tr.net == "PGATE" && tr.layer == BCu
            && (tr.start.x - 44.125).abs() < 0.01 && (tr.start.y - 16.57).abs() < 0.01
            && (tr.end.x - 44.373466).abs() < 0.01 && (tr.end.y - 17.497289).abs() < 0.01 {
            tr.start = Vec2::new(44.195, 16.85);
            trimmed_special += 1;
            return true;
        }
        false
    });
    eprintln!("trimmed {} T-junction carrier track(s)", trimmed_special);
    let vset: HashSet<usize> = vidx.iter().copied().collect();
    let mut vi = 0usize;
    pcb.vias.retain(|_| { let k = !vset.contains(&vi); vi += 1; k });

    // A24_SOD123 silkscreen (D2/D3/D7/D8): shift the cathode band line 1.85 -> 1.76 mm.
    // It was clipping J6.13's mask opening at D3; keep all four instances on the same library footprint.
    let mut silk_fixed = 0usize;
    for fp in pcb.footprints.iter_mut().filter(|f| f.footprint_name == "Muni:A24_SOD123") {
        let mut changed = false;
        for g in &mut fp.graphics {
            if let vcad_ir::ecad::FootprintGraphic::Line { start, end, layer: vcad_ir::ecad::PcbLayer::FSilkS, .. } = g {
                if (start.x - 1.85).abs() < 1e-6 && (end.x - 1.85).abs() < 1e-6 {
                    start.x = 1.76;
                    end.x = 1.76;
                    changed = true;
                }
            }
        }
        if let Some(km) = fp.properties.get_mut("kicad_mod") {
            if km.contains("(fp_line (start 1.85 -0.75) (end 1.85 0.75)") {
                *km = km.replace("(fp_line (start 1.85 -0.75) (end 1.85 0.75)", "(fp_line (start 1.76 -0.75) (end 1.76 0.75)");
                changed = true;
            }
        }
        if changed { silk_fixed += 1; }
    }
    eprintln!("A24_SOD123 silk footprints shifted: {}", silk_fixed);

    // R30A uses the IPC-7351B 2512 brake pads (1.3x3.0 at +/-2.85), unlike R30B/C's A26_2512.
    // Give it its own footprint name so the Muni library matches every placed instance.
    let mut r30a_renamed = false;
    if let Some(fp) = pcb.footprints.iter_mut().find(|f| f.reference == "R30A" && f.footprint_name == "Muni:A26_2512") {
        fp.footprint_name = "Muni:A27_2512_BRAKE".to_string();
        r30a_renamed = true;
    }
    if let Some(c) = sheet.components.iter_mut().find(|c| c.reference == "R30A") {
        if c.footprint_id == "Muni:A26_2512" {
            c.footprint_id = "Muni:A27_2512_BRAKE".to_string();
        }
    }
    eprintln!("R30A footprint renamed: {}", r30a_renamed);

    // Islands + DRC after
    let open_after: Vec<(String, usize)> = {
        let isl = net_islands(&pcb, &names);
        isl.into_iter().filter(|(_, n)| *n != 1).collect()
    };
    let drc_after: Vec<_> = check_drc(&pcb).into_iter().filter(|v| v.severity == DrcSeverity::Error).collect();
    eprintln!("after: traces={} vias={} vcad errors={} open_nets={:?}",
        pcb.traces.len(), pcb.vias.len(), drc_after.len(), open_after);
    for (net, _) in &open_after {
        let isl = vcad_ecad_pcb::drc::net_copper_islands(&pcb, net);
        for (k, g) in isl.iter().enumerate() {
            let pads: Vec<String> = g.pads.iter().map(|p| format!("{}.{}@({:.2},{:.2})", p.reference, p.number, p.position.x, p.position.y)).collect();
            eprintln!("  island {} of {}: pads={:?} traces={} vias={}", k, net, pads, g.traces.len(), g.vias.len());
        }
    }
    for e in drc_after.iter().take(20) {
        eprintln!("  ERR [{:?}] {} @ ({:.2},{:.2})", e.rule, e.message, e.position.x, e.position.y);
    }
    assert_eq!(drc_after.len(), 0, "vcad DRC must stay at 0 errors");
    assert!(open_after.is_empty(), "cleanup must not split any net: {:?}", open_after);

    // Save vcad + zone-filled KiCad project
    doc["nodes"]["1"]["op"]["board"] = serde_json::to_value(&pcb)?;
    let mut sch_val = serde_json::to_value(&sheet)?;
    let mut sch_nets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for fp in &pcb.footprints {
        if fp.properties.contains_key("art") { continue; }
        for pad in &fp.pads {
            if let Some(ref net) = pad.net {
                if !net.is_empty() && !pad.number.is_empty() {
                    sch_nets.entry(net.clone()).or_default().push(format!("{}.{}", fp.reference, pad.number));
                }
            }
        }
    }
    sch_val["nets"] = serde_json::to_value(&sch_nets)?;
    doc["schematic"] = sch_val;
    std::fs::write(out_dir.join("torc-a27.vcad"), serde_json::to_string(&doc)?)?;

    let mut kpcb = pcb.clone();
    for f in &mut kpcb.footprints {
        if f.properties.contains_key("art") { continue; }
        let c = sheet.components.iter().find(|c| c.reference == f.reference).unwrap();
        for p in &mut f.pads {
            if p.net.is_some() || p.number.is_empty() { continue; }
            let pin = c.pins.iter().find(|pin| pin.number == p.number).unwrap();
            let name = format!("unconnected-({}-{}-Pad{})", f.reference, pin.name, p.number);
            kpcb.nets.push(Net { id: name.clone(), name: name.clone() });
            p.net = Some(name);
        }
    }

    let files = write_kicad_project(&sheet, &kpcb, "torc-a27");
    let plain_pcb = files.iter().find(|(p, _)| p.ends_with(".kicad_pcb")).unwrap().1.clone();
    // Keep the schematic symbol library table like the main exporter does.
    let sch = &files.iter().find(|(p, _)| p.ends_with(".kicad_sch")).unwrap().1;
    if let Some((_, rest)) = sch.split_once("\n\t(lib_symbols\n") {
        if let Some((lib, _)) = rest.split_once("\n\t)\n") {
            let lib = lib.replace("(symbol \"vcad:", "(symbol \"");
            std::fs::write(
                out_dir.join("vcad.kicad_sym"),
                format!("(kicad_symbol_lib (version 20241209) (generator vcad)\n{lib}\n)\n"),
            )?;
            std::fs::write(
                out_dir.join("sym-lib-table"),
                "(sym_lib_table (version 7)\n (lib (name \"vcad\")(type \"KiCad\")(uri \"${KIPRJMOD}/vcad.kicad_sym\")(options \"\")(descr \"Generated torc connectivity symbols\")))\n",
            )?;
        }
    }

    for (name, mut contents) in files {
        if name.ends_with(".kicad_pcb") {
            let _ = parse_kicad_pcb(&contents)?;
            let fills: Vec<_> = fill_zones(&kpcb).into_iter().map(|f| f.polygons).collect();
            let area = |r: &Vec<Vec2>| (0..r.len()).map(|i| { let (a, b) = (r[i], r[(i + 1) % r.len()]); a.x * b.y - b.x * a.y }).sum::<f64>();
            let fills: Vec<Vec<Vec<Vec2>>> = fills.into_iter().map(|rings| {
                let left = rings.iter().map(area).max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(1.0) > 0.0;
                rings.iter().map(|r| trim_slivers(r, left, 0.08, 0.0008, 20.0)).collect()
            }).collect();
            contents = contents.replace("(clearance 0.44)", "(clearance 0.4)").replace("(min_thickness 0.44)", "(min_thickness 0.4)");
            contents = add_zone_fills(&contents, &kpcb, &fills);
        } else if name.ends_with(".kicad_pro") {
            let mut pro: Value = serde_json::from_str(&contents)?;
            pro["board"]["design_settings"]["rules"]["min_via_diameter"] = serde_json::json!(0.50);
            pro["board"]["design_settings"]["rules"]["min_via_annular_width"] = serde_json::json!(0.14);
            pro["board"]["design_settings"]["rules"]["min_through_hole_diameter"] = serde_json::json!(0.20);
            pro["board"]["design_settings"]["rules"]["min_hole_to_hole"] = serde_json::json!(0.50);
            pro["board"]["design_settings"]["rules"]["min_copper_edge_clearance"] = serde_json::json!(0.50);
            pro["board"]["design_settings"]["rules"]["min_clearance"] = serde_json::json!(0.15);
            pro["board"]["design_settings"]["rules"]["min_track_width"] = serde_json::json!(0.15);
            pro["net_settings"]["classes"][0]["via_diameter"] = serde_json::json!(0.50);
            pro["net_settings"]["classes"][0]["via_drill"] = serde_json::json!(0.20);
            contents = serde_json::to_string_pretty(&pro)?;
        }
        let p = out_dir.join(&name);
        if let Some(parent) = p.parent() { std::fs::create_dir_all(parent)?; }
        std::fs::write(&p, contents)?;
        eprintln!("wrote {}", p.display());
    }

    write_muni_library(&out_dir, &pcb, &plain_pcb)?;
    Ok(())
}

fn skip_sexpr(s: &str, start: usize) -> usize {
    let b = s.as_bytes();
    let mut depth = 0i32;
    let mut in_q = false;
    let mut i = start;
    while i < b.len() {
        let c = b[i] as char;
        if in_q {
            if c == '\\' { i += 2; continue; }
            if c == '"' { in_q = false; }
        } else if c == '"' {
            in_q = true;
        } else if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth == 0 { return i + 1; }
        }
        i += 1;
    }
    s.len()
}

fn strip_sexpr_tokens(s: &str, keys: &[&str]) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    let mut in_q = false;
    while i < b.len() {
        let c = b[i] as char;
        if in_q {
            out.push(c);
            if c == '\\' && i + 1 < b.len() {
                out.push(b[i + 1] as char);
                i += 2;
                continue;
            }
            if c == '"' { in_q = false; }
            i += 1;
            continue;
        }
        if c == '"' { in_q = true; out.push(c); i += 1; continue; }
        if c == '(' {
            let rest = &s[i + 1..];
            let tok: String = rest.chars().take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_' || *ch == '-').collect();
            let after = i + 1 + tok.len();
            let delim_ok = after >= b.len() || matches!(b[after] as char, ' ' | '\t' | '\n' | '\r' | ')');
            if keys.iter().any(|k| *k == tok) && delim_ok {
                i = skip_sexpr(s, i);
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Angle of the first `(at x y [a])` in `s`, plus its byte span.
fn first_at(s: &str) -> Option<(usize, usize, Vec<f64>)> {
    let pos = s.find("(at ")?;
    let end = skip_sexpr(s, pos);
    let nums = s[pos + 4..end - 1].split_whitespace().filter_map(|t| t.parse::<f64>().ok()).collect();
    Some((pos, end, nums))
}

/// kicad_pcb stores pad angles absolute (footprint rotation folded in);
/// a library footprint needs them relative to the footprint.
fn relativize_pad_angle(pad: &str, fp_rot: f64) -> String {
    if fp_rot == 0.0 { return pad.to_string(); }
    let Some((s, e, n)) = first_at(pad) else { return pad.to_string() };
    if n.len() < 2 { return pad.to_string(); }
    let rel = (n.get(2).copied().unwrap_or(0.0) - fp_rot).rem_euclid(360.0);
    let at = if rel.abs() < 1e-9 || (rel - 360.0).abs() < 1e-9 {
        format!("(at {} {})", num(n[0]), num(n[1]))
    } else {
        format!("(at {} {} {})", num(n[0]), num(n[1]), num(rel))
    };
    format!("{}{}{}", &pad[..s], at, &pad[e..])
}

fn block_to_kicad_mod(block: &str, short: &str) -> String {
    let body = match block.find('\n') { Some(n) => &block[n + 1..], None => block };
    let b = body.as_bytes();
    let mut out = String::new();
    let mut fp_rot = 0.0;
    let mut i = 0usize;
    while i < b.len() {
        if b[i] as char == '(' {
            let end = skip_sexpr(body, i);
            let child = &body[i..end];
            let tok: String = child[1..].chars().take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_' || *ch == '-').collect();
            if tok == "at" {
                fp_rot = first_at(child).and_then(|(_, _, n)| n.get(2).copied()).unwrap_or(0.0);
            }
            if tok == "pad" || tok.starts_with("fp_") {
                let child = if tok == "pad" { relativize_pad_angle(child, fp_rot) } else { child.to_string() };
                let clean = strip_sexpr_tokens(&child, &["net", "uuid", "tstamp"]);
                out.push_str("  ");
                out.push_str(clean.trim());
                out.push('\n');
            }
            i = end;
        } else {
            i += 1;
        }
    }
    format!("(footprint \"{}\" (version 20240108) (generator \"vcad\") (layer \"F.Cu\")\n{})\n", short, out)
}

fn extract_fp_block(text: &str, full_name: &str) -> Option<String> {
    let needle = format!("(footprint \"{}\"", full_name);
    let pos = text.find(&needle)?;
    let end = skip_sexpr(text, pos);
    Some(text[pos..end].to_string())
}

fn write_muni_library(out_dir: &std::path::Path, pcb: &Pcb, plain_pcb: &str) -> std::io::Result<()> {
    let lib_dir = out_dir.join("Muni.pretty");
    std::fs::create_dir_all(&lib_dir)?;
    let mut names: BTreeMap<String, Option<String>> = BTreeMap::new();
    for fp in &pcb.footprints {
        let e = names.entry(fp.footprint_name.clone()).or_insert(None);
        if let Some(km) = fp.properties.get("kicad_mod") {
            match e {
                Some(prev) if prev != km => eprintln!("WARN differing kicad_mod for {}", fp.footprint_name),
                _ => *e = Some(km.clone()),
            }
        }
    }
    for (full, km) in &names {
        let short = full.split_once(':').map(|(_, s)| s).unwrap_or(full.as_str());
        let content = if let Some(k) = km {
            let mut s = k.clone();
            if !s.ends_with('\n') { s.push('\n'); }
            s
        } else {
            let block = extract_fp_block(plain_pcb, full)
                .unwrap_or_else(|| panic!("no kicad_mod and no exported block for {full}"));
            block_to_kicad_mod(&block, short)
        };
        std::fs::write(lib_dir.join(format!("{short}.kicad_mod")), content)?;
    }
    std::fs::write(
        out_dir.join("fp-lib-table"),
        "(fp_lib_table\n  (version 7)\n  (lib (name \"Muni\")(type \"KiCad\")(uri \"${KIPRJMOD}/Muni.pretty\")(options \"\")(descr \"Muni trial land patterns; not production approved\"))\n)\n",
    )?;
    eprintln!("wrote Muni.pretty ({} footprints) and fp-lib-table", names.len());
    Ok(())
}
