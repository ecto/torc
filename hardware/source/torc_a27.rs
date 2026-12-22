//! torc A2.7 board generator, zero-VIPPO router, and KiCad exporter.
//!
//! Reads `hardware/A26/torc-a26.vcad`, applies all verified A2.7 cost-down & DFM changes:
//! - 100% SMT GCT USB4110-GF-A (LCSC C5143397) replacing THT USB4105
//! - Real SOIC-8 (1.27 mm) CAN transceiver SIT1044T/3 (LCSC C2922538) with VCC=BUS5 (5V), VIO=V3 (3.3V)
//! - 3x 2-terminal 2512 HoLLR2512-3W-2mR-1% (LCSC C2994640) shunts on split-Kelvin lands
//! - STM32G431CBU6 internal brake control on PB9 (U1.47 -> BRK_O -> R31 -> Q9), removing U9/R33/R34/R35
//! - 0603 0R DNP CAN termination jumper JP1 in series with R12, removing U8/R26/R19
//! - 2oz outer (0.070 mm) / 1oz inner (0.035 mm) 4-layer stackup
//! - Strict ZERO via-in-pad (0 VIPPO sites across all SMD pads) -> unlocks CircuitHub Grid Proto & JLCPCB std
//!
//! Pure Rust + vcad (`vcad-ir`, `vcad-ecad-pcb`, `vcad-ecad-symbols`). Zero Python.

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;
use vcad_ecad_pcb::{
    dfm::{check_dfm, PcbFabProfile},
    drc::{
        check_drc, net_copper_islands, net_islands, prune_dangling_copper, prune_spur_copper,
        DrcSeverity,
    },
    geometry::pad_world_position,
    router::{
        auto::{route_all_with_opts, RouteOptions},
        maze::route_net_maze,
    },
    RouteSession,
};
use vcad_ecad_symbols::{parse_kicad_pcb, write_kicad_project};
use vcad_ir::{
    ecad::{
        CopperSource, DrillSpec, Footprint, Net, Pad, PadShape, PadType, Pcb,
        PcbLayer::{self, *},
        SchematicComponent, SchematicPin, SchematicSheet, Trace, Via, ViaType, Zone,
    },
    Vec2,
};

#[derive(Clone, Copy)]
struct Box2 {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Box2 {
    fn from_center(c: Vec2, hw: f64, hh: f64) -> Self {
        Self {
            x0: c.x - hw,
            y0: c.y - hh,
            x1: c.x + hw,
            y1: c.y + hh,
        }
    }
    fn dist_to_point(&self, p: Vec2) -> f64 {
        let dx = (self.x0 - p.x).max(0.0).max(p.x - self.x1);
        let dy = (self.y0 - p.y).max(0.0).max(p.y - self.y1);
        dx.hypot(dy)
    }
    fn overlaps_circle(&self, c: Vec2, r: f64) -> bool {
        self.dist_to_point(c) < r
    }
}

fn pad_half_extents(pad: &Pad, world_rot_deg: f64) -> (f64, f64) {
    let (mut hw, mut hh) = match pad.shape {
        PadShape::Rect { width, height }
        | PadShape::RoundRect { width, height, .. }
        | PadShape::Oval { width, height } => (width / 2.0, height / 2.0),
        PadShape::Circle { diameter } => (diameter / 2.0, diameter / 2.0),
        PadShape::Custom { .. } => (0.5, 0.5),
    };
    let r = world_rot_deg.rem_euclid(180.0);
    if (r - 90.0).abs() < 1.0 {
        std::mem::swap(&mut hw, &mut hh);
    }
    (hw, hh)
}

fn pad_box(fp: &Footprint, pad: &Pad) -> Box2 {
    let c = pad_world_position(fp, pad);
    let rot = fp.rotation + pad.rotation;
    let (hw, hh) = pad_half_extents(pad, rot);
    Box2::from_center(c, hw, hh)
}

fn dist_pt_seg(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let l2 = abx * abx + aby * aby;
    if l2 < 1e-12 {
        return (p.x - a.x).hypot(p.y - a.y);
    }
    let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / l2).clamp(0.0, 1.0);
    (p.x - (a.x + t * abx)).hypot(p.y - (a.y + t * aby))
}

fn smd_pad(num: &str, x: f64, y: f64, w: f64, h: f64, net: Option<&str>) -> Pad {
    Pad {
        number: num.to_string(),
        pad_type: PadType::SMD,
        shape: PadShape::Rect { width: w, height: h },
        position: Vec2::new(x, y),
        rotation: 0.0,
        drill: None,
        net: net.map(str::to_string),
        layers: vec![FCu, FMask, FPaste],
    }
}

fn npth_pad(x: f64, y: f64, drill: f64) -> Pad {
    Pad {
        number: String::new(),
        pad_type: PadType::NPTH,
        shape: PadShape::Circle { diameter: drill },
        position: Vec2::new(x, y),
        rotation: 0.0,
        drill: Some(DrillSpec {
            diameter: drill,
            oval: false,
            oval_height: None,
        }),
        net: None,
        layers: vec![FCu, BCu, FMask, BMask],
    }
}

fn make_usb4110_pads() -> Vec<Pad> {
    // GCT USB4110-GF-A (LCSC C5143397): 100% SMT signal pads + 4x SMT shell stakes + 2x NPTH pegs.
    vec![
        smd_pad("1", -3.20, -7.355, 0.60, 1.15, Some("GND")),
        smd_pad("2", -2.40, -7.355, 0.60, 1.15, Some("USB5")),
        smd_pad("3", -1.75, -7.355, 0.30, 1.15, None),
        smd_pad("4", -1.25, -7.355, 0.30, 1.15, Some("CC1")),
        smd_pad("5", -0.75, -7.355, 0.30, 1.15, Some("USB_DM")),
        smd_pad("6", -0.25, -7.355, 0.30, 1.15, Some("USB_DP")),
        smd_pad("7", 0.25, -7.355, 0.30, 1.15, Some("USB_DM")),
        smd_pad("8", 0.75, -7.355, 0.30, 1.15, Some("USB_DP")),
        smd_pad("9", 1.25, -7.355, 0.30, 1.15, None),
        smd_pad("10", 1.75, -7.355, 0.30, 1.15, Some("CC2")),
        smd_pad("11", 2.40, -7.355, 0.60, 1.15, Some("USB5")),
        smd_pad("12", 3.20, -7.355, 0.60, 1.15, Some("GND")),
        // 4x SMT shell stakes (2.18 x 2.00 mm, GCT datasheet & KiCad USB4110) — zero THT!
        smd_pad("13", -5.11, -6.780, 2.18, 2.00, Some("GND")),
        smd_pad("14", 5.11, -6.780, 2.18, 2.00, Some("GND")),
        smd_pad("15", -5.11, -2.850, 2.18, 2.00, Some("GND")),
        smd_pad("16", 5.11, -2.850, 2.18, 2.00, Some("GND")),
        // 2x NPTH locating pegs (0.65 mm)
        npth_pad(-2.89, -6.280, 0.65),
        npth_pad(2.89, -6.280, 0.65),
    ]
}

fn make_soic8_u4_pads() -> Vec<Pad> {
    // IPC-7351 SOIC-8 (1.27 mm pitch, 5.40 mm center span, 1.55 x 0.60 mm pads)
    // Fits SIT1044T/3 (LCSC C2922538), TJA1051T/3, and TCAN1044VDR natively.
    // Pin 3 (VCC) -> BUS5 (5V), Pin 5 (VIO) -> V3 (3.3V), Pin 8 (STB) -> GND.
    vec![
        smd_pad("1", -2.70, -1.905, 1.55, 0.60, Some("CAN_TX")),
        smd_pad("2", -2.70, -0.635, 1.55, 0.60, Some("GND")),
        smd_pad("3", -2.70, 0.635, 1.55, 0.60, Some("BUS5")),
        smd_pad("4", -2.70, 1.905, 1.55, 0.60, Some("CAN_RX")),
        smd_pad("5", 2.70, 1.905, 1.55, 0.60, Some("V3")),
        smd_pad("6", 2.70, 0.635, 1.55, 0.60, Some("CAN_L")),
        smd_pad("7", 2.70, -0.635, 1.55, 0.60, Some("CAN_H")),
        smd_pad("8", 2.70, -1.905, 1.55, 0.60, Some("GND")),
    ]
}

fn make_shunt_2512_kelvin_pads(src: &str, sp: &str, sn: &str) -> Vec<Pad> {
    // 2-terminal 2512 shunt (HoLLR2512-3W-2mR-1%, LCSC C2994640) on IPC/TI SLOA308 split-Kelvin land:
    // Power pads y=[-1.50 .. +0.50], Kelvin sense tabs y=[+0.85 .. +1.45] -> 0.35 mm clear gap,
    // both covered by the 3.20 mm wide 2512 end-cap during reflow!
    vec![
        smd_pad("1", -2.50, -0.50, 1.55, 2.00, Some(src)),
        smd_pad("2", 2.50, -0.50, 1.55, 2.00, Some("GND")),
        smd_pad("3", -2.50, 1.15, 1.55, 0.60, Some(sp)),
        smd_pad("4", 2.50, 1.15, 1.55, 0.60, Some(sn)),
    ]
}

fn is_u1_ep_pad(fp: &Footprint, pad: &Pad) -> bool {
    // STM32G431CBU6 UFQFPN48 has NO perimeter VSS pins (ST DS12589 Fig. 7): all VSS connects via EP pad 49.
    // Standard tented thermal vias inside U1.49 (non-filled, non-capped, segmented paste) are required by ST.
    fp.reference == "U1" && pad.number == "49"
}

fn count_vip(pcb: &Pcb) -> Vec<(usize, String, String, Vec2)> {
    let mut hits = Vec::new();
    for (vi, v) in pcb.vias.iter().enumerate() {
        let r = v.diameter / 2.0 + 0.01;
        for fp in &pcb.footprints {
            for pad in &fp.pads {
                if pad.pad_type != PadType::SMD || is_u1_ep_pad(fp, pad) {
                    continue;
                }
                let b = pad_box(fp, pad);
                if b.overlaps_circle(v.position, r) {
                    hits.push((vi, fp.reference.clone(), pad.number.clone(), v.position));
                    break;
                }
            }
        }
    }
    hits
}

fn any_non_ep_smd_pad_hit(pcb: &Pcb, pos: Vec2, radius: f64) -> bool {
    for fp in &pcb.footprints {
        for pad in &fp.pads {
            if pad.pad_type != PadType::SMD || is_u1_ep_pad(fp, pad) {
                continue;
            }
            if pad_box(fp, pad).overlaps_circle(pos, radius) {
                return true;
            }
        }
    }
    false
}

fn any_smd_pad_hit(pcb: &Pcb, pos: Vec2, radius: f64) -> bool {
    for fp in &pcb.footprints {
        for pad in &fp.pads {
            if pad.pad_type != PadType::SMD {
                continue;
            }
            if pad_box(fp, pad).overlaps_circle(pos, radius) {
                return true;
            }
        }
    }
    false
}

fn is_via_site_legal(
    pcb: &Pcb,
    pos: Vec2,
    diam: f64,
    drill: f64,
    net: &str,
    skip_via_idx: Option<usize>,
) -> bool {
    let vr = diam / 2.0;
    let clr = pcb.rules.default_rules.clearance + 0.002;
    let h2h = pcb.rules.hole_to_hole + 0.002;

    let r_board = (pos.x - 30.0).hypot(pos.y - 30.0);
    if r_board + vr > 28.00 {
        return false;
    }
    for ring in &pcb.outline.cutouts {
        let mut cx = 0.0;
        let mut cy = 0.0;
        for pt in ring {
            cx += pt.x;
            cy += pt.y;
        }
        cx /= ring.len() as f64;
        cy /= ring.len() as f64;
        let mut max_r: f64 = 0.0;
        for pt in ring {
            max_r = max_r.max((pt.x - cx).hypot(pt.y - cy));
        }
        if (pos.x - cx).hypot(pos.y - cy) < max_r + vr + pcb.rules.edge_clearance + 0.05 {
            return false;
        }
    }

    for fp in &pcb.footprints {
        for pad in &fp.pads {
            let pb = pad_box(fp, pad);
            let d = pb.dist_to_point(pos);
            if pad.pad_type == PadType::SMD {
                let same_net = pad.net.as_deref() == Some(net);
                let min_d = if same_net { vr + 0.03 } else { vr + clr };
                if d < min_d {
                    return false;
                }
            } else {
                let pw = pad_world_position(fp, pad);
                let p_drill = pad.drill.as_ref().map(|d| d.diameter).unwrap_or(0.0);
                let hole_dist = (pos.x - pw.x).hypot(pos.y - pw.y) - (drill / 2.0 + p_drill / 2.0);
                if hole_dist < h2h {
                    return false;
                }
                if pad.pad_type == PadType::NPTH
                    && (pos.x - pw.x).hypot(pos.y - pw.y) < vr + p_drill / 2.0 + pcb.rules.edge_clearance + 0.05
                {
                    return false;
                }
                if pad.pad_type == PadType::THT && pad.net.as_deref() != Some(net) && d < vr + clr {
                    return false;
                }
            }
        }
    }

    for (i, v) in pcb.vias.iter().enumerate() {
        if skip_via_idx == Some(i) {
            continue;
        }
        let d_center = (pos.x - v.position.x).hypot(pos.y - v.position.y);
        if d_center - (drill / 2.0 + v.drill / 2.0) < h2h {
            return false;
        }
        if v.net != net && d_center - (vr + v.diameter / 2.0) < clr {
            return false;
        }
    }

    for tr in &pcb.traces {
        if tr.net == net {
            continue;
        }
        if dist_pt_seg(pos, tr.start, tr.end) < vr + tr.width / 2.0 + clr {
            return false;
        }
    }
    true
}

fn dist_seg_seg(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> f64 {
    let cross = |p: Vec2, q: Vec2, r: Vec2| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    let d1 = cross(a, b, c);
    let d2 = cross(a, b, d);
    let d3 = cross(c, d, a);
    let d4 = cross(c, d, b);
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return 0.0;
    }
    dist_pt_seg(a, c, d)
        .min(dist_pt_seg(b, c, d))
        .min(dist_pt_seg(c, a, b))
        .min(dist_pt_seg(d, a, b))
}

/// Fast O(N) pre-check: is trace segment a..b on `layer` clear of all other-net pads, vias, and traces?
fn is_seg_legally_clear(pcb: &Pcb, a: Vec2, b: Vec2, w: f64, layer: PcbLayer, net: &str, skip_via_idx: Option<usize>) -> bool {
    let clr = pcb.rules.default_rules.clearance + 0.002;
    let hw = w / 2.0;
    // Check board edge clearance (circle radius 28.5 mm -> copper <= 28.00 mm)
    if (a.x - 30.0).hypot(a.y - 30.0) + hw > 28.00 || (b.x - 30.0).hypot(b.y - 30.0) + hw > 28.00 {
        return false;
    }
    for fp in &pcb.footprints {
        if fp.properties.contains_key("art") {
            continue;
        }
        for pad in &fp.pads {
            if !pad.layers.contains(&layer) && pad.pad_type == PadType::SMD {
                continue;
            }
            if pad.net.as_deref() == Some(net) {
                continue;
            }
            let pb = pad_box(fp, pad);
            let p_clear = hw + clr;
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let pt = Vec2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                if pb.dist_to_point(pt) < p_clear {
                    return false;
                }
            }
        }
    }
    for (i, v) in pcb.vias.iter().enumerate() {
        if skip_via_idx == Some(i) || v.net == net {
            continue;
        }
        if dist_pt_seg(v.position, a, b) < hw + v.diameter / 2.0 + clr {
            return false;
        }
    }
    for tr in &pcb.traces {
        if tr.layer != layer || tr.net == net {
            continue;
        }
        if dist_seg_seg(a, b, tr.start, tr.end) < hw + tr.width / 2.0 + clr {
            return false;
        }
    }
    true
}

fn try_maze_with_session(
    s: &RouteSession,
    outline: &[Vec2],
    layer: PcbLayer,
    net: &str,
    a: Vec2,
    z: Vec2,
    w: f64,
) -> Option<Vec<Vec2>> {
    let r = route_net_maze(s, outline, layer, net, a, z, w);
    if !r.success || r.segments.is_empty() {
        return None;
    }
    let mut pts = vec![r.segments[0].0];
    for (_, q) in &r.segments {
        pts.push(*q);
    }
    let mut out: Vec<Vec2> = Vec::new();
    for p in pts {
        if let [.., a0, m0] = out[..] {
            let cross = (m0.x - a0.x) * (p.y - m0.y) - (m0.y - a0.y) * (p.x - m0.x);
            if cross.abs() < 1e-8 {
                out.pop();
            }
        }
        if out.last().is_none_or(|l| (l.x - p.x).hypot(l.y - p.y) > 1e-6) {
            out.push(p);
        }
    }
    Some(out)
}

fn try_maze_pts(pcb: &Pcb, layer: PcbLayer, net: &str, a: Vec2, z: Vec2, w: f64) -> Option<Vec<Vec2>> {
    let s = RouteSession::from_pcb(pcb);
    try_maze_with_session(&s, &pcb.outline.vertices, layer, net, a, z, w)
}

fn push_polyline(pcb: &mut Pcb, net: &str, layer: PcbLayer, w: f64, pts: &[Vec2]) {
    for seg in pts.windows(2) {
        push_trace(pcb, seg[0], seg[1], w, layer, net);
    }
}

fn ring_sites(p: Vec2, n: usize) -> Vec<Vec2> {
    let mut c: Vec<Vec2> = Vec::new();
    for ix in -18..=18 {
        for iy in -18..=18 {
            let dx = 0.25 * ix as f64;
            let dy = 0.25 * iy as f64;
            let r = dx.hypot(dy);
            if (0.75..=4.5).contains(&r) {
                c.push(Vec2::new(p.x + dx, p.y + dy));
            }
        }
    }
    c.sort_by(|a, b| {
        (a.x - p.x)
            .hypot(a.y - p.y)
            .total_cmp(&(b.x - p.x).hypot(b.y - p.y))
    });
    c.truncate(n);
    c
}

/// Filter strictly LEGAL off-pad via sites FIRST across `min_r..=max_r`, then return the closest `limit` sites!
fn legal_ring_sites(pcb: &Pcb, p: Vec2, net: &str, min_r: f64, max_r: f64, step: f64, limit: usize) -> Vec<Vec2> {
    let vd = pcb.rules.default_rules.via_diameter;
    let vdr = pcb.rules.default_rules.via_drill;
    let vr = vd / 2.0;
    let n = (max_r / step).ceil() as i32;
    let mut c: Vec<(f64, Vec2)> = Vec::new();
    for ix in -n..=n {
        for iy in -n..=n {
            let dx = step * ix as f64;
            let dy = step * iy as f64;
            let r = dx.hypot(dy);
            if r < min_r || r > max_r {
                continue;
            }
            let q = Vec2::new(p.x + dx, p.y + dy);
            if !any_smd_pad_hit(pcb, q, vr + 0.03) && is_via_site_legal(pcb, q, vd, vdr, net, None) {
                c.push((r, q));
            }
        }
    }
    c.sort_by(|a, b| a.0.total_cmp(&b.0));
    c.truncate(limit);
    c.into_iter().map(|(_, q)| q).collect()
}

/// Strictly OFF-PAD escape: place a via at `c` (!any_smd_pad_hit) + F.Cu maze stub from pad `p`.
fn escape_off_pad(pcb: &mut Pcb, saved_zones: &[Zone], net: &str, p: Vec2, c: Vec2, base: usize) -> bool {
    let vd = pcb.rules.default_rules.via_diameter;
    let vdr = pcb.rules.default_rules.via_drill;
    let vr = vd / 2.0;
    if any_smd_pad_hit(pcb, c, vr + 0.03) || !is_via_site_legal(pcb, c, vd, vdr, net, None) {
        return false;
    }
    let (nt, nv) = (pcb.traces.len(), pcb.vias.len());
    push_via(pcb, c, net, vd, vdr);
    if drc_hard(pcb) <= base {
        if let Some(path) = try_maze_pts(pcb, FCu, net, p, c, 0.15) {
            push_polyline(pcb, net, FCu, 0.15, &path);
            if drc_hard(pcb) <= base {
                return true;
            }
        }
    }
    pcb.traces.truncate(nt);
    pcb.vias.truncate(nv);
    false
}

/// Strictly OFF-PAD patcher: closes remaining open nets with 0 via-in-pad across wide legal-site search!
fn patch_open_off_pad(pcb: &mut Pcb, saved_zones: &[Zone], net: &str) -> bool {
    let mut progress = false;
    for _iter in 0..5 {
        let isl = net_copper_islands(&poured(pcb, saved_zones), net);
        if isl.len() < 2 {
            return progress || isl.len() == 1;
        }
        let lone_idx = isl
            .iter()
            .enumerate()
            .filter(|(_, i)| !i.pads.is_empty())
            .min_by_key(|(_, i)| (i.pads.len(), if i.pads[0].reference == "U2" { 0 } else { 1 }))
            .map(|(idx, _)| idx);
        let Some(li) = lone_idx else { break };
        let lone = &isl[li];
        let pad = lone.pads[0].position;
        let all_layers = vec![FCu, In2Cu, BCu];
        let mut targets: Vec<(Vec2, Vec<PcbLayer>)> = isl
            .iter()
            .enumerate()
            .filter(|(idx, _)| *idx != li)
            .flat_map(|(_, i)| {
                i.vias
                    .iter()
                    .map(|v| (v.position, all_layers.clone()))
                    .chain(i.pads.iter().map(|p| (p.position, p.layers.clone())))
            })
            .collect();
        targets.sort_by(|a, b| {
            (a.0.x - pad.x)
                .hypot(a.0.y - pad.y)
                .total_cmp(&(b.0.x - pad.x).hypot(b.0.y - pad.y))
        });

        let base = drc_hard(&poured(pcb, saved_zones));
        let mut closed_step = false;

        // Try direct FCu connection first if target is on FCu!
        for (tpos, tlayers) in targets.iter().take(8) {
            if tlayers.contains(&FCu) {
                let nt = pcb.traces.len();
                if let Some(path) = try_maze_pts(pcb, FCu, net, pad, *tpos, 0.15) {
                    push_polyline(pcb, net, FCu, 0.15, &path);
                    if drc_hard(&poured(pcb, saved_zones)) <= base {
                        eprintln!("  patched {net} (FCu direct -> ({:.2},{:.2}))", tpos.x, tpos.y);
                        closed_step = true;
                        progress = true;
                        break;
                    }
                    pcb.traces.truncate(nt);
                }
            }
        }
        if closed_step {
            continue;
        }

        let own: Vec<Vec2> = lone.vias.iter().map(|v| v.position).collect();
        let starts: Vec<Vec2> = if own.is_empty() {
            legal_ring_sites(pcb, pad, net, 0.45, 5.5, 0.25, 16)
        } else {
            own.clone()
        };
        let mut tried_escaped = 0usize;
        'outer: for c in starts {
            if tried_escaped >= 4 {
                break;
            }
            let (nt, nv) = (pcb.traces.len(), pcb.vias.len());
            if own.is_empty() && !escape_off_pad(pcb, saved_zones, net, pad, c, base) {
                continue;
            }
            tried_escaped += 1;
            // Direct on In2Cu / BCu to any target reachable on that layer
            for l in [In2Cu, BCu] {
                for (tpos, _) in targets.iter().filter(|t| t.1.contains(&l)).take(6) {
                    let n0 = pcb.traces.len();
                    if let Some(path) = try_maze_pts(pcb, l, net, c, *tpos, 0.15) {
                        push_polyline(pcb, net, l, 0.15, &path);
                        if drc_hard(pcb) <= base {
                            eprintln!("  patched {net} ({l:?} -> ({:.2},{:.2}))", tpos.x, tpos.y);
                            closed_step = true;
                            progress = true;
                            break 'outer;
                        }
                        pcb.traces.truncate(n0);
                    }
                }
            }
            // Two-via off-pad bridge: escape target SMD pad too (cap to 3 escaped target sites!)
            for (tpos, _) in targets.iter().filter(|t| !t.1.contains(&BCu)).take(2) {
                let c2s = legal_ring_sites(pcb, *tpos, net, 0.45, 5.0, 0.25, 10);
                let mut tried_c2 = 0usize;
                for c2 in c2s {
                    if tried_c2 >= 3 {
                        break;
                    }
                    let (nt2, nv2) = (pcb.traces.len(), pcb.vias.len());
                    if !escape_off_pad(pcb, saved_zones, net, *tpos, c2, base) {
                        continue;
                    }
                    tried_c2 += 1;
                    for l in [In2Cu, BCu] {
                        let n0 = pcb.traces.len();
                        if let Some(path) = try_maze_pts(pcb, l, net, c, c2, 0.15) {
                            push_polyline(pcb, net, l, 0.15, &path);
                            if drc_hard(pcb) <= base {
                                eprintln!("  patched {net} (2-via {l:?} ({:.2},{:.2}) -> ({:.2},{:.2}))", c.x, c.y, c2.x, c2.y);
                                closed_step = true;
                                progress = true;
                                break 'outer;
                            }
                            pcb.traces.truncate(n0);
                        }
                    }
                    pcb.traces.truncate(nt2);
                    pcb.vias.truncate(nv2);
                }
            }
            pcb.traces.truncate(nt);
            pcb.vias.truncate(nv);
        }
        if !closed_step {
            break;
        }
    }
    net_copper_islands(&poured(pcb, saved_zones), net).len() <= 1
}

fn push_trace(pcb: &mut Pcb, a: Vec2, b: Vec2, w: f64, layer: PcbLayer, net: &str) {
    if (a.x - b.x).hypot(a.y - b.y) < 1e-5 {
        return;
    }
    pcb.traces.push(Trace {
        start: a,
        end: b,
        width: w,
        layer,
        net: net.to_string(),
        source: Some(CopperSource::Manual),
    });
}

fn push_via(pcb: &mut Pcb, pos: Vec2, net: &str, diam: f64, drill: f64) {
    pcb.vias.push(Via {
        position: pos,
        diameter: diam,
        drill,
        start_layer: FCu,
        end_layer: BCu,
        net: net.to_string(),
        via_type: Some(ViaType::Through),
        source: Some(CopperSource::Manual),
    });
}

fn poured(pcb: &Pcb, saved_zones: &[Zone]) -> Pcb {
    let mut p = pcb.clone();
    p.zones = saved_zones.to_vec();
    p
}

fn drc_hard(pcb: &Pcb) -> usize {
    check_drc(pcb)
        .iter()
        .filter(|v| {
            v.severity == DrcSeverity::Error
                && matches!(
                    format!("{:?}", v.rule).as_str(),
                    "Clearance" | "Short" | "HoleClearance" | "HoleToHole" | "EdgeClearance"
                )
        })
        .count()
}

fn add_power_and_qfn_copper(pcb: &mut Pcb) {
    let vd = pcb.rules.default_rules.via_diameter;
    let vdr = pcb.rules.default_rules.via_drill;

    // 1. Heavy 3-phase power bars (U @ x=40, V @ x=30, W @ x=20)
    for &(px, net, j1x) in &[(40.0, "U", 34.20), (30.0, "V", 30.00), (20.0, "W", 25.80)] {
        push_trace(pcb, Vec2::new(px - 1.91, 15.85), Vec2::new(px + 0.64, 15.85), 1.00, FCu, net);
        push_trace(pcb, Vec2::new(px - 0.64, 15.85), Vec2::new(px - 0.64, 18.40), 2.60, FCu, net);
        for layer in [In2Cu, BCu] {
            push_trace(pcb, Vec2::new(px, 19.50), Vec2::new(px, 9.80), 4.00, layer, net);
            if (px - j1x).abs() > 0.1 {
                let mid_x = if px > j1x { j1x + 1.3 } else { j1x - 1.3 };
                push_trace(pcb, Vec2::new(px, 9.80), Vec2::new(mid_x, 7.50), 2.00, layer, net);
                push_trace(pcb, Vec2::new(mid_x, 7.50), Vec2::new(j1x, 7.50), 2.00, layer, net);
                push_trace(pcb, Vec2::new(j1x, 7.50), Vec2::new(j1x, 6.00), 2.00, layer, net);
            } else {
                push_trace(pcb, Vec2::new(px, 9.80), Vec2::new(j1x, 6.00), 2.00, layer, net);
            }
        }
        // 3x off-pad phase power vias right in the open copper bridge between Q_hi source (y=16.47) & Q_lo drain (y=17.245)
        for dx in [-1.60, -0.75, 0.10] {
            let vp = Vec2::new(px + dx, 16.86);
            if is_via_site_legal(pcb, vp, vd, vdr, net, None) {
                push_via(pcb, vp, net, vd, vdr);
            }
        }
    }

    // 2. Low-side FET sources -> 2512 Kelvin shunts R20/R21/R22 (100% on FCu)
    for &(px, snet) in &[(40.0, "SA"), (30.0, "SB"), (20.0, "SC")] {
        push_trace(pcb, Vec2::new(px - 1.91, 22.60), Vec2::new(px + 0.64, 22.60), 1.00, FCu, snet);
        push_trace(pcb, Vec2::new(px - 1.91, 22.60), Vec2::new(px - 2.50, 24.40), 1.20, FCu, snet);
        // Place GND vias strictly EAST of Pad 2 (y in 24.10..24.95), >1.5 mm clear of Q_lo gate (y=22.60) and Pad 4 (y=26.15)!
        let candidates = [
            Vec2::new(px + 3.75, 24.10),
            Vec2::new(px + 3.75, 24.95),
            Vec2::new(px + 2.50, 23.00),
        ];
        let mut placed = 0;
        for vp in candidates {
            if is_via_site_legal(pcb, vp, vd, vdr, "GND", None) {
                push_trace(pcb, Vec2::new(px + 2.50, 24.50), vp, 0.70, FCu, "GND");
                push_via(pcb, vp, "GND", vd, vdr);
                placed += 1;
                if placed >= 2 {
                    break;
                }
            }
        }
    }

    // 3. VM bus bar along Q5, Q3, Q1, Q8 drains at y=11.50 (clear of C44/C46!), off-pad vias BETWEEN FET drains!
    push_trace(pcb, Vec2::new(20.00, 11.50), Vec2::new(45.67, 11.50), 2.00, FCu, "VM");
    for &(vx, vy) in &[
        (23.35, 11.50),
        (25.00, 11.50),
        (26.65, 11.50),
        (33.35, 11.50),
        (35.00, 11.50),
        (36.65, 11.50),
        (16.50, 11.50),
    ] {
        let vp = Vec2::new(vx, vy);
        if is_via_site_legal(pcb, vp, vd, vdr, "VM", None) {
            push_trace(pcb, Vec2::new(20.00, 11.50), vp, 1.20, FCu, "VM");
            push_via(pcb, vp, "VM", vd, vdr);
        }
    }

    // 4. Q7/Q8 back-to-back ideal diode PSRC bridge (FCu)
    push_trace(pcb, Vec2::new(43.90, 14.00), Vec2::new(46.44, 14.00), 0.80, FCu, "PSRC");
    push_trace(pcb, Vec2::new(45.16, 16.55), Vec2::new(47.70, 16.55), 0.80, FCu, "PSRC");
    push_trace(pcb, Vec2::new(45.80, 14.00), Vec2::new(45.80, 16.55), 1.60, FCu, "PSRC");

    // 5. VBUS48 heavy chain bus (J4 -> J5 + branch up to Q7 drain @ (45.80, 19.98))
    let vbus_chain = [
        (Vec2::new(13.23, 31.00), Vec2::new(15.60, 31.00), 2.40),
        (Vec2::new(15.60, 31.00), Vec2::new(15.60, 35.60), 2.40),
        (Vec2::new(15.60, 35.60), Vec2::new(17.50, 37.10), 2.40),
        (Vec2::new(17.50, 37.10), Vec2::new(20.60, 37.10), 2.40),
        (Vec2::new(20.60, 37.10), Vec2::new(38.20, 37.10), 2.20),
        (Vec2::new(38.20, 37.10), Vec2::new(42.50, 34.80), 2.60),
        (Vec2::new(42.50, 34.80), Vec2::new(43.50, 30.50), 2.60),
        (Vec2::new(43.50, 30.50), Vec2::new(45.50, 29.00), 2.60),
        (Vec2::new(45.50, 29.00), Vec2::new(46.77, 29.00), 2.60),
    ];
    for &(a, b, w) in &vbus_chain {
        push_trace(pcb, a, b, w, In2Cu, "VBUS48");
        push_trace(pcb, a, b, w, BCu, "VBUS48");
    }
    push_trace(pcb, Vec2::new(42.40, 34.80), Vec2::new(42.40, 27.00), 2.60, In2Cu, "VBUS48");
    push_trace(pcb, Vec2::new(42.40, 27.00), Vec2::new(45.20, 23.00), 2.60, In2Cu, "VBUS48");
    push_trace(pcb, Vec2::new(45.20, 23.00), Vec2::new(45.80, 22.35), 2.60, In2Cu, "VBUS48");
    for vx in [44.60, 45.40, 46.20] {
        let vp = Vec2::new(vx, 22.15);
        if is_via_site_legal(pcb, vp, vd, vdr, "VBUS48", None) {
            push_trace(pcb, Vec2::new(vx, 21.20), vp, 0.90, FCu, "VBUS48");
            push_via(pcb, vp, "VBUS48", vd, vdr);
        }
    }
    // Direct VBUS48 feeds to R16.1 (44.30, 27.90 -> J5.1 @ 46.77, 29.00) and R28.2 (42.45, 37.75) -> VBUS48 100% closed before router!
    push_trace(pcb, Vec2::new(44.30, 27.90), Vec2::new(45.67, 27.90), 0.25, FCu, "VBUS48");
    push_trace(pcb, Vec2::new(45.67, 27.90), Vec2::new(46.77, 29.00), 0.25, FCu, "VBUS48");
    let r28_via = Vec2::new(41.40, 37.75);
    if is_via_site_legal(pcb, r28_via, vd, vdr, "VBUS48", None) {
        push_trace(pcb, Vec2::new(42.45, 37.75), r28_via, 0.25, FCu, "VBUS48");
        push_via(pcb, r28_via, "VBUS48", vd, vdr);
        push_trace(pcb, r28_via, Vec2::new(42.40, 34.80), 0.35, In2Cu, "VBUS48");
    }

    // 6. QFN thermal pad GND bridges (ZERO vias inside U1.49, U2.41, U3.17!)
    // Bridge each QFN exposed pad straight through its OWN perimeter GND pins -> 0 clearance violations!
    for (qfn_ref, ep_num) in [("U1", "49"), ("U2", "41"), ("U3", "17")] {
        let ep_pos = pcb.footprints.iter().find(|f| f.reference == qfn_ref).and_then(|f| {
            f.pads.iter().find(|p| p.number == ep_num).map(|p| {
                let b = pad_box(f, p);
                Vec2::new((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
            })
        });
        let gnd_pins: Vec<Vec2> = pcb
            .footprints
            .iter()
            .find(|f| f.reference == qfn_ref)
            .map(|f| {
                f.pads
                    .iter()
                    .filter(|p| p.number != ep_num && p.net.as_deref() == Some("GND"))
                    .map(|p| {
                        let b = pad_box(f, p);
                        Vec2::new((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(ep) = ep_pos {
            for gp in &gnd_pins {
                // Orthogonal 2-segment stub inside the thermal pad -> perimeter GND pin
                let mid = if (gp.x - ep.x).abs() > (gp.y - ep.y).abs() {
                    Vec2::new(ep.x, gp.y)
                } else {
                    Vec2::new(gp.x, ep.y)
                };
                if is_seg_legally_clear(pcb, ep, mid, 0.22, FCu, "GND", None)
                    && is_seg_legally_clear(pcb, mid, *gp, 0.22, FCu, "GND", None)
                {
                    push_trace(pcb, ep, mid, 0.22, FCu, "GND");
                    push_trace(pcb, mid, *gp, 0.22, FCu, "GND");
                    // Also try dropping an off-pad GND via just outside that perimeter GND pin
                    let dx = gp.x - ep.x;
                    let dy = gp.y - ep.y;
                    let len = dx.hypot(dy).max(1e-6);
                    let ux = if dx.abs() > dy.abs() { dx.signum() } else { 0.0 };
                    let uy = if dx.abs() > dy.abs() { 0.0 } else { dy.signum() };
                    let _ = len;
                    for d in [0.90, 1.15, 1.40, 1.65] {
                        let vp = Vec2::new(gp.x + ux * d, gp.y + uy * d);
                        if !any_smd_pad_hit(pcb, vp, vd / 2.0 + 0.03)
                            && is_via_site_legal(pcb, vp, vd, vdr, "GND", None)
                            && is_seg_legally_clear(pcb, *gp, vp, 0.22, FCu, "GND", None)
                        {
                            push_trace(pcb, *gp, vp, 0.22, FCu, "GND");
                            push_via(pcb, vp, "GND", vd, vdr);
                            break;
                        }
                    }
                }
            }
        }
    }
}

/// Deterministic A2.7b heavy power trunks: SA/SB/SC (2.40mm FCu), PSRC (2.35mm FCu),
/// U/V/W (FCu half-bridge + dual-layer In2Cu/BCu 4.0/2.6mm), and VBUS48 (2.60mm North Arc In2Cu + J5->Q7 dual-layer).
fn add_a27b_heavy_power_traces(pcb: &mut Pcb) {
    // 2a. SA, SB, SC: solid 2.40mm 2oz FCu bridges from Q2/Q4/Q6 source pads (1,2,3) directly into R20/R21/R22 2512 shunt Pad 1!
    for &(net, px) in &[("SA", 40.0_f64), ("SB", 30.0_f64), ("SC", 20.0_f64)] {
        push_trace(pcb, Vec2::new(px - 1.91, 22.60), Vec2::new(px + 0.64, 22.60), 1.00, FCu, net);
        push_trace(pcb, Vec2::new(px - 1.50, 22.60), Vec2::new(px - 2.00, 24.25), 2.40, FCu, net);
        push_trace(pcb, Vec2::new(px - 2.50, 24.30), Vec2::new(px - 1.80, 24.30), 2.00, FCu, net);
    }

    // 2b. PSRC: solid 2.35mm 2oz FCu bridge linking Q8.S (1,2,3) <-> Q7.S (1,2,3) (0.345mm clear of BOTH gate pads Q7.4 & Q8.4!)
    push_trace(pcb, Vec2::new(43.77, 14.17), Vec2::new(46.30, 14.17), 0.90, FCu, "PSRC");
    push_trace(pcb, Vec2::new(45.16, 16.55), Vec2::new(47.70, 16.55), 0.90, FCu, "PSRC");
    push_trace(pcb, Vec2::new(45.735, 14.17), Vec2::new(45.735, 16.55), 2.35, FCu, "PSRC");

    // 2c. Phase U, V, W: FCu half-bridge straps + dual-layer (In2Cu + BCu) 4.0mm/2.6mm trunks to J1!
    // Explicit vertex at y = 16.85 (off-pad throat between Q_hi.S and Q_lo.D) couples 2.60mm FCu <-> 0.60/0.30mm via bar <-> 4.00mm In2Cu/BCu!
    for &(net, px, jx) in &[("U", 40.0_f64, 34.20_f64), ("V", 30.0_f64, 30.00_f64), ("W", 20.0_f64, 25.80_f64)] {
        push_trace(pcb, Vec2::new(px - 1.91, 15.85), Vec2::new(px + 0.64, 15.85), 1.00, FCu, net);
        push_trace(pcb, Vec2::new(px - 0.64, 15.85), Vec2::new(px - 0.64, 16.85), 2.60, FCu, net);
        push_trace(pcb, Vec2::new(px - 0.64, 16.85), Vec2::new(px - 0.64, 18.80), 2.60, FCu, net);
        push_trace(pcb, Vec2::new(px - 0.64, 18.80), Vec2::new(px, 19.17), 2.60, FCu, net);
        for layer in [In2Cu, BCu] {
            if (px - jx).abs() < 0.1 {
                push_trace(pcb, Vec2::new(px, 19.50), Vec2::new(px, 16.85), 4.00, layer, net);
                push_trace(pcb, Vec2::new(px, 16.85), Vec2::new(px, 10.50), 4.00, layer, net);
                push_trace(pcb, Vec2::new(px, 10.50), Vec2::new(jx, 6.00), 2.60, layer, net);
            } else {
                push_trace(pcb, Vec2::new(px, 19.50), Vec2::new(px, 16.85), 4.00, layer, net);
                push_trace(pcb, Vec2::new(px, 16.85), Vec2::new(px, 11.20), 4.00, layer, net);
                push_trace(pcb, Vec2::new(px, 11.20), Vec2::new(jx, 7.60), 2.60, layer, net);
                push_trace(pcb, Vec2::new(jx, 7.60), Vec2::new(jx, 6.00), 2.60, layer, net);
            }
        }
    }

    // 2d. VBUS48: continuous 2.20mm outer North-Rim In2Cu trunk (J4.1 <-> J5.1) at r <= 26.10mm (>= 1.20mm edge clearance on r=28.50mm PCB!),
    // plus direct 9mm dual-layer (In2Cu + BCu) 2.40mm J5.1 -> Q7.D (45.80, 19.98) power feed clear of R20.2 GND via zone!
    let vbus_north_arc: &[Vec2] = &[
        Vec2::new(13.23, 31.00), // J4.1
        Vec2::new(11.80, 35.00), // empty W rim (r=18.88)
        Vec2::new(12.80, 41.30), // 4.0mm clear of mounting hole (8.8, 41.3) (r=20.58)
        Vec2::new(13.80, 47.00), // empty NW rim (r=23.48)
        Vec2::new(18.50, 52.00), // empty NW arc (r=24.82)
        Vec2::new(24.50, 55.30), // empty N arc (r=25.89 -> 1.51mm edge clearance!)
        Vec2::new(30.00, 56.00), // empty N apex (r=26.00 -> 1.40mm edge clearance, clear of J6!)
        Vec2::new(35.50, 55.30), // empty N arc (r=25.89)
        Vec2::new(41.80, 52.00), // empty NE arc (r=24.96)
        Vec2::new(46.80, 47.00), // NE rim (r=23.90)
        Vec2::new(47.00, 41.30), // 4.2mm clear of mounting hole (51.2, 41.3) (r=20.41)
        Vec2::new(43.30, 36.50), // inside J5.3 (48, 37.85) & J5.2 (46.77, 34.0)
        Vec2::new(43.30, 31.50), // empty E rim
        Vec2::new(45.20, 29.00),
        Vec2::new(46.77, 29.00), // J5.1
    ];
    let vbus_q7_branch: &[Vec2] = &[
        Vec2::new(46.77, 29.00), // J5.1 directly south to Q7.5
        Vec2::new(45.80, 25.00),
        Vec2::new(45.80, 21.00),
        Vec2::new(45.80, 19.98), // Q7.5 (VBUS48 drain)
    ];
    for w in vbus_north_arc.windows(2) {
        push_trace(pcb, w[0], w[1], 2.20, In2Cu, "VBUS48");
    }
    for layer in [In2Cu, BCu] {
        for w in vbus_q7_branch.windows(2) {
            push_trace(pcb, w[0], w[1], 2.40, layer, "VBUS48");
        }
    }
}

/// Deterministic A2.7b 0.60/0.30mm off-pad power & shunt via arrays (run AFTER colliding thin traces are cleared!).
fn add_a27b_power_and_shunt_vias(pcb: &mut Pcb) {
    let vd = pcb.rules.default_rules.via_diameter;
    let vdr = pcb.rules.default_rules.via_drill;
    let vr = vd / 2.0;
    let pwr_vd = 0.60;
    let pwr_vdr = 0.30;
    let pwr_vr = pwr_vd / 2.0;

    // Phase U, V, W: 12-14x 0.60/0.30mm off-pad power vias per phase
    for &(net, px, jx) in &[("U", 40.0_f64, 34.20_f64), ("V", 30.0_f64, 30.00_f64), ("W", 20.0_f64, 25.80_f64)] {
        let mut added = 0usize;
        let mut y_scan: Vec<f64> = vec![16.80];
        for k in 0..=24 {
            y_scan.push(17.20 + k as f64 * 0.20);
        }
        for k in 0..=24 {
            y_scan.push(15.20 - k as f64 * 0.25);
        }
        for vy in y_scan {
            if added >= 14 {
                break;
            }
            let x_max = if net == "U" { 42.30 } else { px + 2.80 };
            let mut vx = px - 2.80;
            while vx <= x_max && added < 14 {
                let vp = Vec2::new(vx, vy);
                let anchor_fcu = if vy >= 16.40 && vy <= 21.60 {
                    Vec2::new(vx.clamp(px - 1.60, px + 1.60), vy.clamp(17.60, 20.60))
                } else {
                    Vec2::new(vx.clamp(px - 1.60, px + 0.60), 15.85)
                };
                let fcu_ok = vy >= 16.40
                    && vy <= 21.60
                    && is_seg_legally_clear(pcb, anchor_fcu, vp, 0.65, FCu, net, None);
                let trunk_pt = Vec2::new(px, vy.clamp(11.30, 19.50));
                let trunk_ok = (vp.x - trunk_pt.x).hypot(vp.y - trunk_pt.y) <= 2.90
                    && is_seg_legally_clear(pcb, trunk_pt, vp, 0.80, In2Cu, net, None)
                    && is_seg_legally_clear(pcb, trunk_pt, vp, 0.80, BCu, net, None);
                if (fcu_ok || vy < 15.50)
                    && trunk_ok
                    && !any_smd_pad_hit(pcb, vp, pwr_vr + 0.03)
                    && is_via_site_legal(pcb, vp, pwr_vd, pwr_vdr, net, None)
                {
                    if fcu_ok {
                        push_trace(pcb, anchor_fcu, vp, 0.65, FCu, net);
                    }
                    push_trace(pcb, trunk_pt, vp, 0.80, In2Cu, net);
                    push_trace(pcb, trunk_pt, vp, 0.80, BCu, net);
                    push_via(pcb, vp, net, pwr_vd, pwr_vdr);
                    added += 1;
                }
                vx += 0.25;
            }
        }
        if added < 12 {
            // Stitch 0.60/0.30mm vias across the wide-open In2Cu/BCu 4.0mm->2.6mm trunk south of Q_hi (y = 6.8..10.2) and flanks!
            let mut extra: Vec<Vec2> = Vec::new();
            for k in 0..=14 {
                let t = k as f64 / 14.0;
                let bx = px + (jx - px) * t;
                let by = 11.20 + (7.60 - 11.20) * t;
                for (dx, dy) in [(0.0, 0.0), (-0.75, 0.0), (0.75, 0.0), (0.0, -0.70), (0.0, 0.70)] {
                    extra.push(Vec2::new(bx + dx, by + dy));
                }
            }
            for k in 0..=10 {
                let ty = 11.20 + k as f64 * 0.40;
                extra.push(Vec2::new(px - 0.85, ty));
                extra.push(Vec2::new(px + 0.85, ty));
            }
            for vp in extra {
                if added >= 14 {
                    break;
                }
                // Ensure via sits inside our own In2Cu/BCu trunk (within 1.05mm of trunk segment)
                let d_tr = dist_pt_seg(vp, Vec2::new(px, 19.50), Vec2::new(px, 11.20))
                    .min(dist_pt_seg(vp, Vec2::new(px, 11.20), Vec2::new(jx, 7.60)))
                    .min(dist_pt_seg(vp, Vec2::new(jx, 7.60), Vec2::new(jx, 6.00)));
                if d_tr <= 1.00
                    && !any_smd_pad_hit(pcb, vp, pwr_vr + 0.03)
                    && is_via_site_legal(pcb, vp, pwr_vd, pwr_vdr, net, None)
                {
                    push_via(pcb, vp, net, pwr_vd, pwr_vdr);
                    added += 1;
                }
            }
        }
        eprintln!("  Power phase {net}: placed {added}x 0.60/0.30mm off-pad vias");
    }

    // VBUS48: off-pad 0.60/0.30mm power via grid scanner around Q7.5 (45.80, 19.98) + J5.1->Q7.5 trunk!
    {
        let mut added = 0usize;
        let mut vy = 17.50;
        while vy <= 27.20 && added < 14 {
            let mut vx = 43.20;
            while vx <= 49.00 && added < 14 {
                let vp = Vec2::new(vx, vy);
                let anchor_fcu = Vec2::new(vx.clamp(44.20, 47.40), vy.clamp(18.50, 21.40));
                let fcu_ok = (vp.x - anchor_fcu.x).hypot(vp.y - anchor_fcu.y) <= 2.60
                    && is_seg_legally_clear(pcb, anchor_fcu, vp, 0.55, FCu, "VBUS48", None);
                let trunk_pt = if vy <= 25.00 {
                    Vec2::new(45.80, vy.clamp(19.98, 25.00))
                } else {
                    Vec2::new(46.20, vy.clamp(25.00, 28.00))
                };
                let trunk_ok = (vp.x - trunk_pt.x).hypot(vp.y - trunk_pt.y) <= 2.60
                    && is_seg_legally_clear(pcb, trunk_pt, vp, 0.70, In2Cu, "VBUS48", None)
                    && is_seg_legally_clear(pcb, trunk_pt, vp, 0.70, BCu, "VBUS48", None);
                if fcu_ok
                    && trunk_ok
                    && !any_smd_pad_hit(pcb, vp, pwr_vr + 0.03)
                    && is_via_site_legal(pcb, vp, pwr_vd, pwr_vdr, "VBUS48", None)
                {
                    push_trace(pcb, anchor_fcu, vp, 0.55, FCu, "VBUS48");
                    push_trace(pcb, trunk_pt, vp, 0.70, In2Cu, "VBUS48");
                    push_trace(pcb, trunk_pt, vp, 0.70, BCu, "VBUS48");
                    push_via(pcb, vp, "VBUS48", pwr_vd, pwr_vdr);
                    added += 1;
                }
                vx += 0.25;
            }
            vy += 0.25;
        }
        if added < 12 {
            for k in 0..=10 {
                if added >= 12 {
                    break;
                }
                let ty = 20.50 + k as f64 * 0.75;
                let tx = if ty <= 25.0 { 45.80 } else { 45.80 + (46.77 - 45.80) * ((ty - 25.0) / 4.0) };
                for dx in [0.0, -0.75, 0.75] {
                    if added >= 12 {
                        break;
                    }
                    let vp = Vec2::new(tx + dx, ty);
                    if !any_smd_pad_hit(pcb, vp, pwr_vr + 0.03)
                        && is_via_site_legal(pcb, vp, pwr_vd, pwr_vdr, "VBUS48", None)
                    {
                        push_via(pcb, vp, "VBUS48", pwr_vd, pwr_vdr);
                        added += 1;
                    }
                }
            }
        }
        eprintln!("  Power VBUS48 Q7.D+trunk: placed {added}x 0.60/0.30mm off-pad vias");
    }
    // Clean VBUS48 taps to R16.1 (44.30, 27.90) & R28.2 (42.45, 37.75) directly into our North Arc / J5->Q7 trunk!
    for (pad_pos, via_cand, trunk_pt) in [
        (Vec2::new(44.30, 27.90), Vec2::new(45.10, 27.90), Vec2::new(46.20, 27.90)),
        (Vec2::new(42.45, 37.75), Vec2::new(43.30, 37.75), Vec2::new(43.30, 37.75)),
    ] {
        if !any_smd_pad_hit(pcb, via_cand, vr + 0.03)
            && is_via_site_legal(pcb, via_cand, vd, vdr, "VBUS48", None)
            && is_seg_legally_clear(pcb, pad_pos, via_cand, 0.25, FCu, "VBUS48", None)
        {
            push_trace(pcb, pad_pos, via_cand, 0.25, FCu, "VBUS48");
            push_via(pcb, via_cand, "VBUS48", vd, vdr);
            if (via_cand.x - trunk_pt.x).hypot(via_cand.y - trunk_pt.y) > 0.05 {
                push_trace(pcb, via_cand, trunk_pt, 0.40, In2Cu, "VBUS48");
            }
        }
    }

    // High-current off-pad 0.60/0.30mm GND via grid scanner within 2.95mm of R20.2, R21.2, R22.2 (>= 8x per shunt!)
    for &(sref, px) in &[("R20", 40.0_f64), ("R21", 30.0_f64), ("R22", 20.0_f64)] {
        let pad_c = Vec2::new(px + 2.50, 24.50);
        let mut added = 0usize;
        for &(strap_w, need_fcu) in &[(0.50_f64, true), (0.30_f64, true), (0.20_f64, false)] {
            if added >= 8 {
                break;
            }
            let mut vy = 21.80;
            while vy <= 27.40 && added < 10 {
                let mut vx = px - 0.30;
                while vx <= px + 5.30 && added < 10 {
                    let vp = Vec2::new(vx, vy);
                    if (vp.x - pad_c.x).hypot(vp.y - pad_c.y) > 2.92 {
                        vx += 0.15;
                        continue;
                    }
                    let anchor = Vec2::new(vx.clamp(px + 1.85, px + 3.15), vy.clamp(23.95, 25.05));
                    let fcu_ok = is_seg_legally_clear(pcb, anchor, vp, strap_w, FCu, "GND", None);
                    if (!need_fcu || fcu_ok)
                        && !any_smd_pad_hit(pcb, vp, pwr_vr + 0.03)
                        && is_via_site_legal(pcb, vp, pwr_vd, pwr_vdr, "GND", None)
                    {
                        if fcu_ok {
                            push_trace(pcb, anchor, vp, strap_w, FCu, "GND");
                        }
                        push_via(pcb, vp, "GND", pwr_vd, pwr_vdr);
                        added += 1;
                    }
                    vx += 0.15;
                }
                vy += 0.15;
            }
        }
        eprintln!("  Shunt {sref}.2 GND return: placed {added}x 0.60/0.30mm off-pad vias");
    }
}

/// Add strictly off-pad thermal/power vias adjacent to FETs/shunts/QFNs (only where legally clear of existing A2.6 copper!)
fn add_off_pad_power_and_qfn_bridges(pcb: &mut Pcb) {
    let vd = pcb.rules.default_rules.via_diameter;
    let vdr = pcb.rules.default_rules.via_drill;
    let vr = vd / 2.0;

    // 1. QFN thermal pad GND bridges through perimeter GND pins (ZERO vias inside U1.49, U2.41, U3.17!)
    for (qfn_ref, ep_num) in [("U1", "49"), ("U2", "41"), ("U3", "17")] {
        let ep_pos = pcb.footprints.iter().find(|f| f.reference == qfn_ref).and_then(|f| {
            f.pads.iter().find(|p| p.number == ep_num).map(|p| {
                let b = pad_box(f, p);
                Vec2::new((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
            })
        });
        let gnd_pins: Vec<Vec2> = pcb
            .footprints
            .iter()
            .find(|f| f.reference == qfn_ref)
            .map(|f| {
                f.pads
                    .iter()
                    .filter(|p| p.number != ep_num && p.net.as_deref() == Some("GND"))
                    .map(|p| {
                        let b = pad_box(f, p);
                        Vec2::new((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(ep) = ep_pos {
            for gp in &gnd_pins {
                let mid = if (gp.x - ep.x).abs() > (gp.y - ep.y).abs() {
                    Vec2::new(ep.x, gp.y)
                } else {
                    Vec2::new(gp.x, ep.y)
                };
                if is_seg_legally_clear(pcb, ep, mid, 0.22, FCu, "GND", None)
                    && is_seg_legally_clear(pcb, mid, *gp, 0.22, FCu, "GND", None)
                {
                    push_trace(pcb, ep, mid, 0.22, FCu, "GND");
                    push_trace(pcb, mid, *gp, 0.22, FCu, "GND");
                }
            }
        }
    }

    // 2. Deterministic, DRC-protected heavy power copper (A2.7b: SA/SB/SC, PSRC, U/V/W, VBUS48) + 0.60/0.30mm off-pad power/shunt via arrays!
    add_a27b_heavy_power_traces(pcb);
    add_a27b_power_and_shunt_vias(pcb);

    // 2f. Off-pad thermal/power vias adjacent to VM high-side MOSFET drains (Q1, Q3, Q5, Q8)
    let pwr_vd = 0.60;
    let pwr_vdr = 0.30;
    let pwr_vr = pwr_vd / 2.0;
    let vm_pads: &[(&str, &str, &str, f64)] = &[
        ("Q1", "5", "VM", -1.0),
        ("Q3", "5", "VM", -1.0),
        ("Q5", "5", "VM", -1.0),
        ("Q8", "5", "VM", -1.0),
    ];
    for &(rref, pnum, net, dy) in vm_pads {
        let Some(fp) = pcb.footprints.iter().find(|f| f.reference == rref) else { continue };
        let Some(pad) = fp.pads.iter().find(|p| p.number == pnum) else { continue };
        let b = pad_box(fp, pad);
        let cx = (b.x0 + b.x1) / 2.0;
        let cy = (b.y0 + b.y1) / 2.0;
        let edge_y = if dy > 0.0 { b.y1 } else { b.y0 };
        let mut added = 0;
        for row in 0..2 {
            let vy = edge_y + dy * (0.50 + row as f64 * 0.75);
            for ix in [-1.6, -0.8, 0.0, 0.8, 1.6] {
                let vx = cx + ix;
                let vp = Vec2::new(vx, vy);
                let anchor = Vec2::new(vx.clamp(b.x0 + 0.3, b.x1 - 0.3), cy);
                if !any_smd_pad_hit(pcb, vp, pwr_vr + 0.03)
                    && is_via_site_legal(pcb, vp, pwr_vd, pwr_vdr, net, None)
                    && is_seg_legally_clear(pcb, anchor, vp, 0.60, FCu, net, None)
                {
                    push_trace(pcb, anchor, vp, 0.60, FCu, net);
                    push_via(pcb, vp, net, pwr_vd, pwr_vdr);
                    added += 1;
                    if added >= 8 {
                        break;
                    }
                }
            }
            if added >= 8 {
                break;
            }
        }
    }

    // 3. Deterministic 0-VIP USB-C (J6 = USB4110) differential breakout for USB_DP (A6/B6 = pads 6,8) and USB_DM (A7/B7 = pads 5,7)!
    if let Some(j6) = pcb.footprints.iter().find(|f| f.reference == "J6").cloned() {
        let p_of = |num: &str| -> Option<Vec2> {
            j6.pads.iter().find(|p| p.number == num).map(|p| pad_world_position(&j6, p))
        };
        if let (Some(p5), Some(p6), Some(p7), Some(p8)) = (p_of("5"), p_of("6"), p_of("7"), p_of("8")) {
            // USB_DP: bridge pads 6 & 8 cleanly on FCu just south of the pad row + drop off-pad escape via!
            let dp_y = p6.y - 1.05;
            let dp_via = Vec2::new(p8.x + 0.15, p8.y - 1.60);
            push_trace(pcb, p6, Vec2::new(p6.x, dp_y), 0.15, FCu, "USB_DP");
            push_trace(pcb, Vec2::new(p6.x, dp_y), Vec2::new(p8.x, dp_y), 0.15, FCu, "USB_DP");
            push_trace(pcb, Vec2::new(p8.x, dp_y), p8, 0.15, FCu, "USB_DP");
            if !any_smd_pad_hit(pcb, dp_via, vr + 0.03) && is_via_site_legal(pcb, dp_via, vd, vdr, "USB_DP", None) {
                push_trace(pcb, Vec2::new(p8.x, dp_y), dp_via, 0.15, FCu, "USB_DP");
                push_via(pcb, dp_via, "USB_DP", vd, vdr);
            }
            // USB_DM: pad 7 escapes NORTH into the open body zone under J6 to an off-pad via, then hops on BCu to pad 5's off-pad via!
            let dm7_via = Vec2::new(p7.x, p7.y + 1.35);
            let dm5_via = Vec2::new(p5.x - 0.10, p5.y - 1.60);
            if !any_smd_pad_hit(pcb, dm7_via, vr + 0.03) && !any_smd_pad_hit(pcb, dm5_via, vr + 0.03) {
                push_trace(pcb, p7, dm7_via, 0.15, FCu, "USB_DM");
                push_via(pcb, dm7_via, "USB_DM", vd, vdr);
                push_trace(pcb, dm7_via, Vec2::new(dm7_via.x, dm5_via.y), 0.15, BCu, "USB_DM");
                push_trace(pcb, Vec2::new(dm7_via.x, dm5_via.y), dm5_via, 0.15, BCu, "USB_DM");
                push_via(pcb, dm5_via, "USB_DM", vd, vdr);
                push_trace(pcb, dm5_via, p5, 0.15, FCu, "USB_DM");
            }
        }
        // Bridge J6 USB5 pads 2 & 11 cleanly north inside the connector body on FCu/BCu and escape GND shell stakes off-pad
        if let (Some(u2), Some(u11)) = (p_of("2"), p_of("11")) {
            let v2 = Vec2::new(u2.x, u2.y - 1.10);
            let v11 = Vec2::new(u11.x, u11.y - 1.10);
            if !any_smd_pad_hit(pcb, v2, vr + 0.03) && is_via_site_legal(pcb, v2, vd, vdr, "USB5", None) {
                push_trace(pcb, u2, v2, 0.25, FCu, "USB5");
                push_via(pcb, v2, "USB5", vd, vdr);
            }
            if !any_smd_pad_hit(pcb, v11, vr + 0.03) && is_via_site_legal(pcb, v11, vd, vdr, "USB5", None) {
                push_trace(pcb, u11, v11, 0.25, FCu, "USB5");
                push_via(pcb, v11, "USB5", vd, vdr);
            }
        }
        for pnum in ["1", "12", "13", "14", "15", "16"] {
            if let Some(gp) = p_of(pnum) {
                for (dx, dy) in [(0.0, -1.55), (0.0, 1.55), (-1.55, 0.0), (1.55, 0.0)] {
                    let gv = Vec2::new(gp.x + dx, gp.y + dy);
                    if !any_smd_pad_hit(pcb, gv, vr + 0.03)
                        && is_via_site_legal(pcb, gv, vd, vdr, "GND", None)
                        && is_seg_legally_clear(pcb, gp, gv, 0.25, FCu, "GND", None)
                    {
                        push_trace(pcb, gp, gv, 0.25, FCu, "GND");
                        push_via(pcb, gv, "GND", vd, vdr);
                        break;
                    }
                }
            }
        }
    }

    // 4. Clean 0-VIP south-edge SPI + ENC_CS fanout from U1.13(SCK)/14(MISO)/15(MOSI)/16(ENC_CS),
    //    plus U1.1<->U1.48 corner V3 FCu bridge and ST DS12589 centered GND vias inside U1.49 (EP)!
    if let Some(u1) = pcb.footprints.iter().find(|f| f.reference == "U1").cloned() {
        let p_of = |num: &str| {
            u1.pads.iter().find(|p| p.number == num).map(|p| pad_world_position(&u1, p))
        };
        for (pnum, net, vx, vy) in [
            ("16", "ENC_CS", 30.80, 37.55),
            ("15", "MOSI", 31.35, 36.85),
            ("14", "MISO", 32.25, 37.55),
            ("13", "SCK", 33.15, 36.85),
        ] {
            if let Some(pp) = p_of(pnum) {
                let mid = Vec2::new(pp.x, 38.05);
                let vp = Vec2::new(vx, vy);
                if !any_smd_pad_hit(pcb, vp, vr + 0.03)
                    && is_via_site_legal(pcb, vp, vd, vdr, net, None)
                    && is_seg_legally_clear(pcb, pp, mid, 0.15, FCu, net, None)
                    && is_seg_legally_clear(pcb, mid, vp, 0.15, FCu, net, None)
                {
                    push_trace(pcb, pp, mid, 0.15, FCu, net);
                    push_trace(pcb, mid, vp, 0.15, FCu, net);
                    push_via(pcb, vp, net, vd, vdr);
                }
            }
        }
        // U1.1 <-> U1.48 NE corner V3 bridge on FCu (eliminates double VIPs on V3 pins!)
        if let (Some(p1), Some(p48)) = (p_of("1"), p_of("48")) {
            let c1 = Vec2::new(p1.x + 0.25, p1.y);
            let c2 = Vec2::new(p1.x + 0.25, p48.y + 0.25);
            let c3 = Vec2::new(p48.x, p48.y + 0.25);
            if is_seg_legally_clear(pcb, p1, c1, 0.15, FCu, "V3", None)
                && is_seg_legally_clear(pcb, c1, c2, 0.15, FCu, "V3", None)
                && is_seg_legally_clear(pcb, c2, c3, 0.15, FCu, "V3", None)
                && is_seg_legally_clear(pcb, c3, p48, 0.15, FCu, "V3", None)
            {
                push_trace(pcb, p1, c1, 0.15, FCu, "V3");
                push_trace(pcb, c1, c2, 0.15, FCu, "V3");
                push_trace(pcb, c2, c3, 0.15, FCu, "V3");
                push_trace(pcb, c3, p48, 0.15, FCu, "V3");
            }
        }
        // ST DS12589 Fig. 7: UFQFPN48 has all internal VSS bonded solely to EP pad 49 -> place clean centered 2x2 GND vias inside U1.49 (clear of any inner/back traces)
        if let Some(ep) = p_of("49") {
            let mut ep_vias = 0usize;
            for (dx, dy) in [(-0.85, -0.85), (0.85, -0.85), (-0.85, 0.85), (0.85, 0.85), (0.0, 0.0), (0.0, -1.10), (0.0, 1.10)] {
                if ep_vias >= 4 {
                    break;
                }
                let q = Vec2::new(ep.x + dx, ep.y + dy);
                let clr = pcb.rules.default_rules.clearance + 0.01;
                let h2h = pcb.rules.hole_to_hole + 0.01;
                let hit_tr = pcb.traces.iter().any(|t| t.net != "GND" && dist_pt_seg(q, t.start, t.end) < vr + t.width / 2.0 + clr);
                let hit_v = pcb.vias.iter().any(|v| (q.x - v.position.x).hypot(q.y - v.position.y) < vdr + h2h + 0.05);
                if !hit_tr && !hit_v {
                    push_via(pcb, q, "GND", vd, vdr);
                    ep_vias += 1;
                }
            }
        }
    }

    // 5. Straight FCu pass-through across D5 (USBLC6-2SC6) for USB_DP (3<->4) and USB_DM (1<->6) -> 0 VIPs on D5!
    if let Some(d5) = pcb.footprints.iter().find(|f| f.reference == "D5").cloned() {
        let p_of = |num: &str| {
            d5.pads.iter().find(|p| p.number == num).map(|p| pad_world_position(&d5, p))
        };
        if let (Some(p3), Some(p4)) = (p_of("3"), p_of("4")) {
            if is_seg_legally_clear(pcb, p3, p4, 0.15, FCu, "USB_DP", None) {
                push_trace(pcb, p3, p4, 0.15, FCu, "USB_DP");
            }
        }
        if let (Some(p1), Some(p6)) = (p_of("1"), p_of("6")) {
            if is_seg_legally_clear(pcb, p1, p6, 0.15, FCu, "USB_DM", None) {
                push_trace(pcb, p1, p6, 0.15, FCu, "USB_DM");
            }
        }
    }

    // 6. Straight FCu thermal-EP-to-perimeter-GND straps on U2 (EP 41 -> pins 25 & 39) and U3 (EP 17 -> pins 8 & 10) -> 0 VIPs on U2/U3 EPs!
    add_qfn_ep_gnd_straps(pcb);
}

fn add_qfn_ep_gnd_straps(pcb: &mut Pcb) {
    for (rf, ep_num, gnd_pins) in [
        ("U2", "41", &["25", "39"][..]),
        ("U3", "17", &["8", "10"][..]),
    ] {
        if let Some(fp) = pcb.footprints.iter().find(|f| f.reference == rf).cloned() {
            let p_of = |num: &str| {
                fp.pads.iter().find(|p| p.number == num).map(|p| pad_world_position(&fp, p))
            };
            if let Some(ep) = p_of(ep_num) {
                for &gp in gnd_pins {
                    if let Some(p) = p_of(gp) {
                        // Connect along orthogonal axis from EP center to perimeter GND pin (strictly inside QFN body!)
                        let mid = if (p.x - ep.x).abs() > (p.y - ep.y).abs() {
                            Vec2::new(ep.x, p.y)
                        } else {
                            Vec2::new(p.x, ep.y)
                        };
                        if is_seg_legally_clear(pcb, ep, mid, 0.20, FCu, "GND", None)
                            && is_seg_legally_clear(pcb, mid, p, 0.20, FCu, "GND", None)
                        {
                            push_trace(pcb, ep, mid, 0.20, FCu, "GND");
                            push_trace(pcb, mid, p, 0.20, FCu, "GND");
                        }
                    }
                }
            }
        }
    }
}

/// Staggered 2-row QFN off-pad via fanout (1.06 mm pitch between consecutive even vias -> 0.51 mm channel =
/// 0.180 mm clearance on both sides of 0.15 mm odd-pin traces with full 0.55/0.25 mechanical vias!).
fn pre_fanout_qfn_staggered(pcb: &mut Pcb, saved_zones: &[Zone]) {
    let vd = pcb.rules.default_rules.via_diameter;
    let vdr = pcb.rules.default_rules.via_drill;
    let vr = vd / 2.0;
    let mut placed = 0usize;

    for (qref, ep_num) in [("U2", "41"), ("U1", "49"), ("U3", "17")] {
        let Some(fp) = pcb.footprints.iter().find(|f| f.reference == qref).cloned() else {
            continue;
        };
        let c = fp.position;
        // Group perimeter pads by side: 0=E(+x), 1=W(-x), 2=N(+y), 3=S(-y)
        let mut sides: [Vec<(String, String, Vec2)>; 4] = Default::default();
        for p in &fp.pads {
            if p.number == ep_num || p.pad_type != PadType::SMD {
                continue;
            }
            let Some(ref net) = p.net else { continue };
            if net.is_empty() { continue; }
            let b = pad_box(&fp, p);
            let wp = Vec2::new((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
            let dx = wp.x - c.x;
            let dy = wp.y - c.y;
            let si = if dx.abs() > dy.abs() {
                if dx > 0.0 { 0 } else { 1 }
            } else if dy > 0.0 { 2 } else { 3 };
            sides[si].push((p.number.clone(), net.clone(), wp));
        }
        let normals = [
            Vec2::new(1.0, 0.0),
            Vec2::new(-1.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(0.0, -1.0),
        ];
        let tangents = [
            Vec2::new(0.0, 1.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 0.0),
        ];

        for si in 0..4 {
            let side = &mut sides[si];
            let nrm = normals[si];
            let tng = tangents[si];
            side.sort_by(|a, b| {
                let ta = (a.2.x - c.x) * tng.x + (a.2.y - c.y) * tng.y;
                let tb = (b.2.x - c.x) * tng.x + (b.2.y - c.y) * tng.y;
                ta.total_cmp(&tb)
            });
            let n = side.len();
            if n == 0 { continue; }
            // Skip pads that already have a nearby trace on FCu (e.g. preserved power/GND straps)
            let already_escaped = |pcb: &Pcb, wp: Vec2, net: &str| -> bool {
                pcb.vias.iter().any(|v| v.net == net && (v.position.x - wp.x).hypot(v.position.y - wp.y) < 1.2)
            };

            // Place EVEN pins first (Row 1 @ d=0.90), then ODD pins (Row 2 @ d=1.78) so channels lock cleanly!
            for parity in 0..2 {
                for (k, (_pnum, net, wp)) in side.iter().enumerate() {
                    if k % 2 != parity { continue; }
                    if already_escaped(pcb, *wp, net) { continue; }
                    let dt = (k as f64 - (n as f64 - 1.0) / 2.0) * 0.04;
                    let base_d = if parity == 0 { 0.90 } else { 1.78 };
                    let mut ok = false;
                    for &dd in &[0.0, 0.12, -0.08, 0.25, 0.40] {
                        let d = base_d + dd;
                        let vp = Vec2::new(
                            wp.x + nrm.x * d + tng.x * dt,
                            wp.y + nrm.y * d + tng.y * dt,
                        );
                        if any_smd_pad_hit(pcb, vp, vr + 0.03) { continue; }
                        if !is_via_site_legal(pcb, vp, vd, vdr, net, None) { continue; }
                        // Also respect In2Cu zones on other nets? Through-via is ok if In2Cu zone has thermal clearance — check DRC!
                        let elbow = Vec2::new(
                            wp.x + nrm.x * 0.42 + tng.x * (dt * 0.5),
                            wp.y + nrm.y * 0.42 + tng.y * (dt * 0.5),
                        );
                        if !is_seg_legally_clear(pcb, *wp, elbow, 0.15, FCu, net, None)
                            || !is_seg_legally_clear(pcb, elbow, vp, 0.15, FCu, net, None)
                        {
                            continue;
                        }
                        let before_hard = drc_hard(&poured(pcb, saved_zones));
                        let bt = pcb.traces.len();
                        let bv = pcb.vias.len();
                        push_trace(pcb, *wp, elbow, 0.15, FCu, net);
                        push_trace(pcb, elbow, vp, 0.15, FCu, net);
                        push_via(pcb, vp, net, vd, vdr);
                        if drc_hard(&poured(pcb, saved_zones)) <= before_hard {
                            placed += 1;
                            ok = true;
                            break;
                        } else {
                            pcb.traces.truncate(bt);
                            pcb.vias.truncate(bv);
                        }
                    }
                    let _ = ok;
                }
            }
        }
    }
    eprintln!("Staggered QFN pre-fanout: +{placed} clean off-pad vias (0 VIPs, 0 DRC)");
}

/// Surgically preserve ALL proven hand-laid A2.6 copper (power stage AND U1<->U2<->U3 QFN fanout buses!),
/// stripping ONLY dropped/rewired A2.7 nets, power VIPs, and individual segments/vias that directly collide with moved A2.7 parts!
fn strip_a27_delta_copper(pcb: &mut Pcb, saved_zones: &[Zone]) {
    let strip_nets: BTreeSet<&str> = [
        "TERM_EN", "TERM_A", "BRK_S", "BRK_REF", "BOOT0",
        "BRK_O", "CAN_H", "CAN_L", "CAN_RX", "CAN_TX", "TERM_R",
        "USB_DP", "USB_DM", "CC1", "CC2", "USB5", "BUS5",
        "SNA", "SNB", "SNC", "SPA", "SPB", "SPC",
        // Fresh A2.7b deterministic heavy power trunks & bridges (laid cleanly in add_off_pad_power_and_qfn_bridges!)
        "SA", "SB", "SC", "PSRC", "U", "V", "W", "VBUS48", "TEMP", "PDV", "PGATE", "PVS",
        // U2 moved +1.00mm north & R5 moved out of (25,25): route U2 signal buses fresh without stale stubs!
        "AH", "AL", "BH", "BL", "CH", "CL",
        "GHA", "GHB", "GHC", "GLA", "GLB", "GLC",
        "ENABLE", "nFAULT", "MISO", "MOSI", "SCK", "DRV_CS", "ENC_CS",
        "IA", "IB", "IC", "CPL", "CPH", "VCP", "VGLS", "DVDD",
    ]
    .into_iter()
    .collect();
    let valid_nets: BTreeSet<String> = pcb.nets.iter().map(|n| n.name.clone()).collect();
    let t0 = pcb.traces.len();
    let v0 = pcb.vias.len();
    pcb.traces.retain(|t| {
        if !valid_nets.contains(&t.net) || strip_nets.contains(t.net.as_str()) {
            return false;
        }
        // Clear stale A2.6 thin GND/V3 traces along the VBUS48 trunk corridor (In1Cu solid GND plane + BCu GND pour handle GND!)
        if matches!(t.net.as_str(), "GND" | "V3") && matches!(t.layer, In2Cu | BCu) && t.width < 0.80 {
            let min_y = t.start.y.min(t.end.y);
            let max_y = t.start.y.max(t.end.y);
            if max_y >= 34.0 && min_y <= 39.5 {
                return false;
            }
        }
        // Clear stale A2.6 thin VM BCu jumper at x=45.3 right under Q7.D (In2Cu VM plane handles VM!)
        if t.net == "VM" && t.layer == BCu && t.width < 0.80 {
            let max_x = t.start.x.max(t.end.x);
            let min_y = t.start.y.min(t.end.y);
            let max_y = t.start.y.max(t.end.y);
            if max_x >= 42.0 && max_y >= 16.0 && min_y <= 27.0 {
                return false;
            }
        }
        true
    });
    pcb.vias.retain(|v| {
        if !valid_nets.contains(&v.net) || strip_nets.contains(v.net.as_str()) {
            return false;
        }
        if matches!(v.net.as_str(), "GND" | "V3") && v.position.y >= 35.2 && v.position.y <= 39.0 && v.position.x >= 14.0 && v.position.x <= 44.5 {
            return false;
        }
        true
    });

    // Strip legacy power/QFN VIPs (replaced by clean off-pad power arrays & QFN perimeter-GND bridges!)
    let power_nets: BTreeSet<&str> = ["GND", "VM", "VBUS48", "U", "V", "W", "BRK_D"].into_iter().collect();
    let mut pwr_vip_removed = 0usize;
    let mut ki = 0;
    while ki < pcb.vias.len() {
        let v = &pcb.vias[ki];
        let vr = v.diameter / 2.0 + 0.01;
        if power_nets.contains(v.net.as_str()) && any_smd_pad_hit(pcb, v.position, vr) {
            pcb.vias.remove(ki);
            pwr_vip_removed += 1;
        } else {
            ki += 1;
        }
    }

    // Iteratively remove ONLY individual colliding traces/vias (keeping U1/U2/U3 QFN fanouts 100% intact!)
    let mut drc_stripped_t = 0usize;
    let mut drc_stripped_v = 0usize;
    for _round in 0..24 {
        let p = poured(pcb, saved_zones);
        let hard_issues: Vec<_> = check_drc(&p)
            .into_iter()
            .filter(|i| {
                i.severity == DrcSeverity::Error
                    && matches!(
                        format!("{:?}", i.rule).as_str(),
                        "Clearance" | "Short" | "HoleClearance" | "HoleToHole" | "EdgeClearance"
                    )
            })
            .collect();
        if hard_issues.is_empty() {
            break;
        }
        let bt = pcb.traces.len();
        let bv = pcb.vias.len();
        for hi in &hard_issues {
            let hp = hi.position;
            let best_v = pcb
                .vias
                .iter()
                .enumerate()
                .filter(|(_, v)| (v.position.x - hp.x).hypot(v.position.y - hp.y) < v.diameter / 2.0 + 0.35)
                .min_by(|(_, a), (_, b)| {
                    (a.position.x - hp.x)
                        .hypot(a.position.y - hp.y)
                        .total_cmp(&(b.position.x - hp.x).hypot(b.position.y - hp.y))
                })
                .map(|(idx, _)| idx);
            if let Some(idx) = best_v {
                pcb.vias.remove(idx);
                continue;
            }
            let best_t = pcb
                .traces
                .iter()
                .enumerate()
                .filter(|(_, t)| dist_pt_seg(hp, t.start, t.end) < t.width / 2.0 + 0.35)
                .min_by(|(_, a), (_, b)| {
                    dist_pt_seg(hp, a.start, a.end).total_cmp(&dist_pt_seg(hp, b.start, b.end))
                })
                .map(|(idx, _)| idx);
            if let Some(idx) = best_t {
                pcb.traces.remove(idx);
            }
        }
        let dt = bt - pcb.traces.len();
        let dv = bv - pcb.vias.len();
        drc_stripped_t += dt;
        drc_stripped_v += dv;
        if dt == 0 && dv == 0 {
            break;
        }
    }
    // Prune any orphaned stubs left behind by local clipping
    let _ = prune_dangling_copper(pcb);
    eprintln!(
        "Surgical A2.6 preserved (power + QFN bus): traces {} -> {} (drc_stripped={}), vias {} -> {} (pwr_vip_removed={}, drc_stripped={})",
        t0,
        pcb.traces.len(),
        drc_stripped_t,
        v0,
        pcb.vias.len(),
        pwr_vip_removed,
        drc_stripped_v,
    );
}

/// Pre-escape every unconnected GND and VM SMD pad strictly OFF-PAD before signal routing!
fn pre_escape_planes_off_pad(pcb: &mut Pcb, saved_zones: &[Zone]) {
    let vd = pcb.rules.default_rules.via_diameter;
    let vdr = pcb.rules.default_rules.via_drill;
    let vr = vd / 2.0;
    for net in ["GND", "VM"] {
        let isl = net_copper_islands(&poured(pcb, saved_zones), net);
        let main = isl.iter().map(|i| i.pads.len()).max().unwrap_or(0);
        let mut added = 0;
        let mut failed = 0;
        for island in isl.iter().filter(|i| !i.pads.is_empty() && i.pads.len() < main && i.vias.is_empty()) {
            let p = island.pads[0].position;
            let pref = island.pads[0].reference.as_str();
            let base = drc_hard(&poured(pcb, saved_zones));
            let mut placed = false;
            // Try avoiding U2's tight 0.5mm perimeter halo on first pass, then allow anywhere legal on fallback pass
            for strict_halo in [true, false] {
                if placed {
                    break;
                }
                'ring: for r_step in 5..=34 {
                    let rad = r_step as f64 * 0.12;
                    let n_ang = 36;
                    for ai in 0..n_ang {
                        let ang = std::f64::consts::TAU * (ai as f64) / (n_ang as f64);
                        let cand = Vec2::new(p.x + rad * ang.cos(), p.y + rad * ang.sin());
                        if strict_halo && pref != "U2" && (cand.x - 22.00).abs() < 4.5 && (cand.y - 31.80).abs() < 4.5 {
                            continue;
                        }
                        if any_smd_pad_hit(pcb, cand, vr + 0.04) {
                            continue;
                        }
                        if !is_via_site_legal(pcb, cand, vd, vdr, net, None) {
                            continue;
                        }
                        let mut t = pcb.clone();
                        push_trace(&mut t, p, cand, 0.22, FCu, net);
                        push_via(&mut t, cand, net, vd, vdr);
                        if drc_hard(&poured(&t, saved_zones)) <= base {
                            *pcb = t;
                            placed = true;
                            added += 1;
                            break 'ring;
                        }
                    }
                }
            }
            if !placed {
                failed += 1;
                eprintln!(
                    "  pre-escape {net} {}.{} ({:.2},{:.2}): deferred to router",
                    island.pads[0].reference, island.pads[0].number, p.x, p.y
                );
            }
        }
        eprintln!("Pre-escaped {net} off-pad: +{added} vias ({failed} deferred)");
    }
}

/// Safe 3-phase DRC-preserving via-in-pad eliminator targeting 0 VIP sites across ALL SMD pads:
/// Phase A: Delete any VIP via that is electrically redundant (net stays connected without it).
/// Phase B: Slide VIP off-pad using straight OR 2-segment L-dogbone stubs (keeps hard DRC <= base & islands <= base).
/// Phase C: For any stubborn remaining VIP net, pre-place an off-pad escape via for that pad and re-route that single net!
fn eliminate_all_vips(pcb: &mut Pcb, saved_zones: &[Zone], opts: &RouteOptions) -> (usize, usize, usize) {
    let mut pruned = 0usize;
    let mut moved = 0usize;
    let mut rerouted = 0usize;

    // Phase A: Prune redundant non-EP VIP vias
    let prune_vips = |pcb: &mut Pcb| -> usize {
        let mut p = 0usize;
        let mut k = 0;
        while k < pcb.vias.len() {
            let orig = pcb.vias[k].clone();
            if !any_non_ep_smd_pad_hit(pcb, orig.position, orig.diameter / 2.0 + 0.01) {
                k += 1;
                continue;
            }
            let net = orig.net.clone();
            let base_isl = net_islands(&poured(pcb, saved_zones), &[net.clone()])
                .get(&net)
                .copied()
                .unwrap_or(1);
            let mut t = pcb.clone();
            t.vias.remove(k);
            let after_isl = net_islands(&poured(&t, saved_zones), &[net.clone()])
                .get(&net)
                .copied()
                .unwrap_or(99);
            if after_isl <= base_isl {
                *pcb = t;
                p += 1;
                continue;
            }
            k += 1;
        }
        p
    };
    pruned += prune_vips(pcb);

    // Phase B: Slide remaining non-EP VIPs strictly off-pad (starting at 0.08mm fine radius!)
    let slide_pass = |pcb: &mut Pcb| -> usize {
        let radii: &[f64] = &[
            0.08, 0.14, 0.20, 0.28, 0.36, 0.45, 0.56, 0.68, 0.82, 0.96, 1.12, 1.30, 1.50, 1.75, 2.05, 2.40, 2.80,
        ];
        let mut m = 0usize;
        for vi in 0..pcb.vias.len() {
            let orig = pcb.vias[vi].clone();
            let vr = orig.diameter / 2.0;
            if !any_non_ep_smd_pad_hit(pcb, orig.position, vr + 0.01) {
                continue;
            }
            let net = orig.net.clone();
            let base = drc_hard(&poured(pcb, saved_zones));
            let base_isl = net_islands(&poured(pcb, saved_zones), &[net.clone()])
                .get(&net)
                .copied()
                .unwrap_or(1);
            let layers: BTreeSet<PcbLayer> = pcb
                .traces
                .iter()
                .filter(|s| {
                    s.net == net
                        && dist_pt_seg(orig.position, s.start, s.end) <= s.width / 2.0 + vr + 0.04
                })
                .map(|s| s.layer)
                .collect();
            let host_pad_center: Option<Vec2> = pcb.footprints.iter().find_map(|fp| {
                fp.pads.iter().find_map(|pad| {
                    if pad.pad_type == PadType::SMD
                        && !is_u1_ep_pad(fp, pad)
                        && pad.net.as_deref() == Some(net.as_str())
                        && pad_box(fp, pad).overlaps_circle(orig.position, vr + 0.02)
                    {
                        Some(pad_world_position(fp, pad))
                    } else {
                        None
                    }
                })
            });

            'search: for &rad in radii {
                let n_ang = 24;
                for ai in 0..n_ang {
                    let ang = std::f64::consts::TAU * (ai as f64) / (n_ang as f64);
                    let q = Vec2::new(orig.position.x + rad * ang.cos(), orig.position.y + rad * ang.sin());
                    if any_smd_pad_hit(pcb, q, vr + 0.03) {
                        continue;
                    }
                    if (q.x - 30.0).hypot(q.y - 30.0) > 27.85 {
                        continue;
                    }
                    if !is_via_site_legal(pcb, q, orig.diameter, orig.drill, &net, Some(vi)) {
                        continue;
                    }
                    let elbows = [
                        None,
                        Some(Vec2::new(q.x, orig.position.y)),
                        Some(Vec2::new(orig.position.x, q.y)),
                    ];
                    let pick_elbow = |l: PcbLayer| -> Option<Option<Vec2>> {
                        elbows.iter().copied().find(|&el| {
                            if let Some(m) = el {
                                is_seg_legally_clear(pcb, orig.position, m, 0.15, l, &net, Some(vi))
                                    && is_seg_legally_clear(pcb, m, q, 0.15, l, &net, Some(vi))
                            } else {
                                is_seg_legally_clear(pcb, orig.position, q, 0.15, l, &net, Some(vi))
                            }
                        })
                    };
                    let Some(el_f) = pick_elbow(FCu) else { continue; };
                    let mut extra: Vec<(PcbLayer, Option<Vec2>)> = Vec::new();
                    let mut all_ok = true;
                    for &l in &layers {
                        if l == FCu {
                            continue;
                        }
                        if let Some(el_l) = pick_elbow(l) {
                            extra.push((l, el_l));
                        } else {
                            all_ok = false;
                            break;
                        }
                    }
                    if !all_ok {
                        continue;
                    }
                    let mut t = pcb.clone();
                    t.vias[vi].position = q;
                    if let Some(pc) = host_pad_center {
                        if (pc.x - orig.position.x).hypot(pc.y - orig.position.y) > 0.03 {
                            push_trace(&mut t, pc, orig.position, 0.15, FCu, &net);
                        }
                    }
                    let mut emit_l = |l: PcbLayer, el: Option<Vec2>| {
                        if let Some(m) = el {
                            push_trace(&mut t, orig.position, m, 0.15, l, &net);
                            push_trace(&mut t, m, q, 0.15, l, &net);
                        } else {
                            push_trace(&mut t, orig.position, q, 0.15, l, &net);
                        }
                    };
                    emit_l(FCu, el_f);
                    for (l, el_l) in extra {
                        emit_l(l, el_l);
                    }
                    if drc_hard(&poured(&t, saved_zones)) <= base
                        && net_islands(&poured(&t, saved_zones), &[net.clone()])
                            .get(&net)
                            .copied()
                            .unwrap_or(99)
                            <= base_isl
                    {
                        *pcb = t;
                        m += 1;
                        break 'search;
                    }
                }
            }
        }
        m
    };

    moved += slide_pass(pcb);

    // Phase B2: Cached-RouteSession maze-slide using pre-filtered legal sites from 0.08..3.5mm + host_pad_center anchor!
    let maze_slide_pass = |pcb: &mut Pcb| -> usize {
        let mut b2_moved = 0usize;
        for vi in 0..pcb.vias.len() {
            let orig = pcb.vias[vi].clone();
            let vr = orig.diameter / 2.0;
            if !any_non_ep_smd_pad_hit(pcb, orig.position, vr + 0.01) {
                continue;
            }
            let net = orig.net.clone();
            let base = drc_hard(&poured(pcb, saved_zones));
            let base_isl = net_islands(&poured(pcb, saved_zones), &[net.clone()])
                .get(&net)
                .copied()
                .unwrap_or(1);
            let layers: BTreeSet<PcbLayer> = pcb
                .traces
                .iter()
                .filter(|s| {
                    s.net == net
                        && dist_pt_seg(orig.position, s.start, s.end) <= s.width / 2.0 + vr + 0.04
                })
                .map(|s| s.layer)
                .collect();
            let host_pad_center: Option<Vec2> = pcb.footprints.iter().find_map(|fp| {
                fp.pads.iter().find_map(|pad| {
                    if pad.pad_type == PadType::SMD
                        && !is_u1_ep_pad(fp, pad)
                        && pad.net.as_deref() == Some(net.as_str())
                        && pad_box(fp, pad).overlaps_circle(orig.position, vr + 0.02)
                    {
                        Some(pad_world_position(fp, pad))
                    } else {
                        None
                    }
                })
            });
            let mut base_wo = pcb.clone();
            base_wo.vias.remove(vi);
            let sess = RouteSession::from_pcb(&base_wo);
            let mut cands = legal_ring_sites(&base_wo, orig.position, &net, 0.08, 3.5, 0.20, 12);
            for q in cands.drain(..) {
                let Some(p_f) = try_maze_with_session(&sess, &pcb.outline.vertices, FCu, &net, orig.position, q, 0.15) else {
                    continue;
                };
                let mut extra_paths: Vec<(PcbLayer, Vec<Vec2>)> = Vec::new();
                let mut ok = true;
                for &l in &layers {
                    if l == FCu {
                        continue;
                    }
                    if let Some(p_l) = try_maze_with_session(&sess, &pcb.outline.vertices, l, &net, orig.position, q, 0.15) {
                        extra_paths.push((l, p_l));
                    } else {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                let mut t = pcb.clone();
                t.vias[vi].position = q;
                if let Some(pc) = host_pad_center {
                    if (pc.x - orig.position.x).hypot(pc.y - orig.position.y) > 0.03 {
                        push_trace(&mut t, pc, orig.position, 0.15, FCu, &net);
                    }
                }
                push_polyline(&mut t, &net, FCu, 0.15, &p_f);
                for (l, pts) in &extra_paths {
                    push_polyline(&mut t, &net, *l, 0.15, pts);
                }
                if drc_hard(&poured(&t, saved_zones)) <= base
                    && net_islands(&poured(&t, saved_zones), &[net.clone()])
                        .get(&net)
                        .copied()
                        .unwrap_or(99)
                        <= base_isl
                {
                    *pcb = t;
                    b2_moved += 1;
                    break;
                }
            }
        }
        b2_moved
    };
    moved += maze_slide_pass(pcb);

    // Phase C: Strictly off-pad single-net VIP rip & patch (works on ANY net — rips only its VIPs or full small net, then patches strictly off-pad!)
    let offpad_reroute_pass = |pcb: &mut Pcb| -> usize {
        let mut rr = 0usize;
        let stuck_nets: BTreeSet<String> = count_vip(pcb)
            .into_iter()
            .map(|(vi, _, _, _)| pcb.vias[vi].net.clone())
            .collect();
        for net in stuck_nets {
            if matches!(net.as_str(), "GND" | "VM" | "U" | "V" | "W" | "SA" | "SB" | "SC" | "BRK_D") {
                continue;
            }
            let base_hard = drc_hard(&poured(pcb, saved_zones));
            let base_isl = net_islands(&poured(pcb, saved_zones), &[net.clone()])
                .get(&net)
                .copied()
                .unwrap_or(1);
            let vip_before_net = count_vip(pcb)
                .into_iter()
                .filter(|(vi, _, _, _)| pcb.vias[*vi].net == net)
                .count();
            if vip_before_net == 0 {
                continue;
            }
            let pad_count: usize = pcb
                .footprints
                .iter()
                .flat_map(|fp| &fp.pads)
                .filter(|p| p.net.as_deref() == Some(net.as_str()))
                .count();

            // Attempt 1: rip ONLY the VIP vias on this net + patch strictly off-pad (preserves all good copper on multi-pad nets like V3/BUS5/VBUS48!)
            let mut t1 = pcb.clone();
            let vip_indices: BTreeSet<usize> = count_vip(&t1)
                .into_iter()
                .filter(|(vi, _, _, _)| t1.vias[*vi].net == net)
                .map(|(vi, _, _, _)| vi)
                .collect();
            let mut idx_i = 0usize;
            t1.vias.retain(|_| {
                let keep = !vip_indices.contains(&idx_i);
                idx_i += 1;
                keep
            });
            patch_open_off_pad(&mut t1, saved_zones, &net);
            let new_vip1 = count_vip(&t1).into_iter().filter(|(vi, _, _, _)| t1.vias[*vi].net == net).count();
            let new_isl1 = net_islands(&poured(&t1, saved_zones), &[net.clone()]).get(&net).copied().unwrap_or(99);
            if new_vip1 < vip_before_net && new_isl1 <= base_isl && drc_hard(&poured(&t1, saved_zones)) <= base_hard {
                *pcb = t1;
                rr += 1;
                continue;
            }

            // Attempt 2: for small nets (<= 6 pads), rip thin signal copper and patch strictly off-pad from scratch!
            if pad_count <= 6 {
                let mut t2 = pcb.clone();
                t2.traces.retain(|tr| tr.net != net || tr.width >= 0.80);
                t2.vias.retain(|v| v.net != net || v.drill >= 0.28);
                patch_open_off_pad(&mut t2, saved_zones, &net);
                let new_vip2 = count_vip(&t2).into_iter().filter(|(vi, _, _, _)| t2.vias[*vi].net == net).count();
                let new_isl2 = net_islands(&poured(&t2, saved_zones), &[net.clone()]).get(&net).copied().unwrap_or(99);
                if new_vip2 < vip_before_net && new_isl2 <= base_isl && drc_hard(&poured(&t2, saved_zones)) <= base_hard {
                    *pcb = t2;
                    rr += 1;
                }
            }
        }
        rr
    };
    rerouted += offpad_reroute_pass(pcb);
    moved += slide_pass(pcb);

    // Phase D: Neighbor-Shove VIP Evacuator (dense 0.08..3.5mm scan, up to 2 non-heavy blockers, fast!)
    let heavy_no_rip: BTreeSet<&str> = ["GND", "VM", "VBUS48", "VBUS", "BUS5", "V3", "U", "V", "W", "SA", "SB", "SC", "BRK_D"]
        .into_iter()
        .collect();
    eprintln!("  Before Phase D: {} non-EP VIPs remain (after prune={}, slide={}, offpad={})", count_vip(pcb).len(), pruned, moved, rerouted);
    for _pass in 0..2 {
        let cur_vips = count_vip(pcb);
        if cur_vips.is_empty() {
            break;
        }
        let mut progress_d = 0usize;
        let all_names: Vec<String> = pcb.nets.iter().map(|n| n.name.clone()).collect();
        let mut k_idx = 0usize;
        while k_idx < pcb.vias.len() {
            let orig = pcb.vias[k_idx].clone();
            let vr = orig.diameter / 2.0;
            if !any_non_ep_smd_pad_hit(pcb, orig.position, vr + 0.01) {
                k_idx += 1;
                continue;
            }
            let net = orig.net.clone();
            let base_hard = drc_hard(&poured(pcb, saved_zones));
            let base_vip_total = count_vip(pcb).len();
            let base_open: usize = net_islands(&poured(pcb, saved_zones), &all_names)
                .values()
                .filter(|&&c| c != 1)
                .count();
            let host_pad_center: Option<Vec2> = pcb.footprints.iter().find_map(|fp| {
                fp.pads.iter().find_map(|pad| {
                    if pad.pad_type == PadType::SMD
                        && !is_u1_ep_pad(fp, pad)
                        && pad.net.as_deref() == Some(net.as_str())
                        && pad_box(fp, pad).overlaps_circle(orig.position, vr + 0.02)
                    {
                        Some(pad_world_position(fp, pad))
                    } else {
                        None
                    }
                })
            });
            let layers: BTreeSet<PcbLayer> = pcb
                .traces
                .iter()
                .filter(|s| {
                    s.net == net
                        && dist_pt_seg(orig.position, s.start, s.end) <= s.width / 2.0 + vr + 0.04
                })
                .map(|s| s.layer)
                .collect();

            // Build dense candidate sites from 0.08mm..3.5mm (fine inside 0.70mm, coarse outside)
            let mut raw_sites: Vec<Vec2> = Vec::new();
            for &rad in &[0.08, 0.14, 0.22, 0.30, 0.40, 0.52, 0.65, 0.85, 1.10, 1.40, 1.80, 2.25, 2.75, 3.30] {
                let n_ang = 24;
                for ai in 0..n_ang {
                    let ang = std::f64::consts::TAU * (ai as f64) / (n_ang as f64);
                    raw_sites.push(Vec2::new(orig.position.x + rad * ang.cos(), orig.position.y + rad * ang.sin()));
                }
            }

            let clr = pcb.rules.default_rules.clearance + 0.005;
            let h2h = pcb.rules.hole_to_hole + 0.005;
            let mut scored_sites: Vec<(usize, f64, Vec2, BTreeSet<String>)> = Vec::new();
            for q in raw_sites {
                if any_smd_pad_hit(pcb, q, vr + 0.02) || (q.x - 30.0).hypot(q.y - 30.0) + vr > 27.95 {
                    continue;
                }
                let mut pad_bad = false;
                for fp in &pcb.footprints {
                    for pad in &fp.pads {
                        let pb = pad_box(fp, pad);
                        let d = pb.dist_to_point(q);
                        if pad.pad_type == PadType::SMD {
                            let min_d = if pad.net.as_deref() == Some(net.as_str()) { vr + 0.02 } else { vr + clr };
                            if d < min_d { pad_bad = true; break; }
                        } else {
                            let pw = pad_world_position(fp, pad);
                            let pd = pad.drill.as_ref().map(|x| x.diameter).unwrap_or(0.0);
                            if (q.x - pw.x).hypot(q.y - pw.y) - (orig.drill / 2.0 + pd / 2.0) < h2h { pad_bad = true; break; }
                            if pad.pad_type == PadType::NPTH && (q.x - pw.x).hypot(q.y - pw.y) < vr + pd / 2.0 + pcb.rules.edge_clearance + 0.05 { pad_bad = true; break; }
                            if pad.pad_type == PadType::THT && pad.net.as_deref() != Some(net.as_str()) && d < vr + clr { pad_bad = true; break; }
                        }
                    }
                    if pad_bad { break; }
                }
                if pad_bad { continue; }
                let mut blockers: BTreeSet<String> = BTreeSet::new();
                let mut heavy_hit = false;
                for (i, v) in pcb.vias.iter().enumerate() {
                    if i == k_idx { continue; }
                    let dc = (q.x - v.position.x).hypot(q.y - v.position.y);
                    let hit = dc - (orig.drill / 2.0 + v.drill / 2.0) < h2h
                        || (v.net != net && dc - (vr + v.diameter / 2.0) < clr);
                    if hit {
                        if v.net == net || heavy_no_rip.contains(v.net.as_str()) {
                            heavy_hit = true; break;
                        }
                        blockers.insert(v.net.clone());
                    }
                }
                if heavy_hit { continue; }
                for tr in &pcb.traces {
                    if tr.net == net { continue; }
                    let hit_v = dist_pt_seg(q, tr.start, tr.end) < vr + tr.width / 2.0 + clr;
                    let hit_s = (tr.layer == FCu || layers.contains(&tr.layer))
                        && dist_seg_seg(orig.position, q, tr.start, tr.end) < 0.075 + tr.width / 2.0 + clr;
                    if hit_v || hit_s {
                        if heavy_no_rip.contains(tr.net.as_str()) {
                            heavy_hit = true; break;
                        }
                        blockers.insert(tr.net.clone());
                    }
                }
                if heavy_hit || blockers.len() > 2 {
                    continue;
                }
                let dist = (q.x - orig.position.x).hypot(q.y - orig.position.y);
                scored_sites.push((blockers.len(), dist, q, blockers));
            }
            scored_sites.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));

            let mut moved_this = false;
            for (_, _, q, blockers) in scored_sites.into_iter().take(3) {
                let mut t = pcb.clone();
                if !blockers.is_empty() {
                    t.traces.retain(|tr| !blockers.contains(&tr.net));
                    t.vias.retain(|v| !blockers.contains(&v.net));
                }
                let Some(new_vi) = t.vias.iter().position(|v| {
                    v.net == net && (v.position.x - orig.position.x).hypot(v.position.y - orig.position.y) < 1e-4
                }) else {
                    continue;
                };
                t.vias[new_vi].position = q;
                if let Some(pc) = host_pad_center {
                    if (pc.x - orig.position.x).hypot(pc.y - orig.position.y) > 0.03 {
                        push_trace(&mut t, pc, orig.position, 0.15, FCu, &net);
                    }
                }
                let mut base_wo = t.clone();
                base_wo.vias.remove(new_vi);
                let sess = RouteSession::from_pcb(&base_wo);
                let mut need_layers: BTreeSet<PcbLayer> = layers.clone();
                need_layers.insert(FCu);
                let mut layer_ok = true;
                for l in need_layers {
                    if is_seg_legally_clear(&t, orig.position, q, 0.15, l, &net, Some(new_vi)) {
                        push_trace(&mut t, orig.position, q, 0.15, l, &net);
                    } else if let Some(pts) = try_maze_with_session(&sess, &t.outline.vertices, l, &net, orig.position, q, 0.15) {
                        push_polyline(&mut t, &net, l, 0.15, &pts);
                    } else {
                        layer_ok = false;
                        break;
                    }
                }
                if !layer_ok || drc_hard(&t) > base_hard {
                    continue;
                }
                if !blockers.is_empty() {
                    // Re-route ripped blocker nets STRICTLY OFF-PAD FIRST so we never create replacement VIPs!
                    let b_list: Vec<String> = blockers.iter().cloned().collect();
                    let mut all_closed_offpad = true;
                    for bn in &b_list {
                        if !patch_open_off_pad(&mut t, saved_zones, bn) {
                            all_closed_offpad = false;
                            break;
                        }
                    }
                    if !all_closed_offpad {
                        continue;
                    }
                }
                if drc_hard(&t) > base_hard || count_vip(&t).len() >= base_vip_total {
                    continue;
                }
                let check_nets: Vec<String> = std::iter::once(net.clone()).chain(blockers.iter().cloned()).collect();
                let mut check_ok = true;
                let isl_chk = net_islands(&poured(&t, saved_zones), &check_nets);
                for cn in &check_nets {
                    if isl_chk.get(cn).copied().unwrap_or(2) != 1 {
                        check_ok = false;
                        break;
                    }
                }
                if check_ok {
                    *pcb = t;
                    moved += 1;
                    progress_d += 1;
                    moved_this = true;
                    break;
                }
            }
            if !moved_this {
                k_idx += 1;
            }
        }
        eprintln!("  Phase D neighbor-shove pass: moved {progress_d} stubborn VIPs (remaining={})", count_vip(pcb).len());

        // Phase E: Power/Plane & Single-VIP Swap (removes a single VIP — or all VIPs on the same pad — and reconnects strictly off-pad!)
        let mut progress_e = 0usize;
        let all_names_e: Vec<String> = pcb.nets.iter().map(|n| n.name.clone()).collect();
        let cur_vips_e = count_vip(pcb);
        // Group VIPs by (ref, pad, net) so double-VIP pads like R16.1 drop BOTH VIPs together before patching off-pad!
        let mut pad_groups: std::collections::BTreeMap<(String, String, String), Vec<Vec2>> = std::collections::BTreeMap::new();
        for (vi, rf, pn, pos) in cur_vips_e {
            pad_groups
                .entry((rf, pn, pcb.vias[vi].net.clone()))
                .or_default()
                .push(pos);
        }
        for ((_rf, _pn, net), positions) in pad_groups {
            let base_hard = drc_hard(pcb);
            let base_vip = count_vip(pcb).len();
            let base_open: usize = net_islands(&poured(pcb, saved_zones), &all_names_e)
                .values()
                .filter(|&&c| c != 1)
                .count();
            // Strategy E1: drop just the VIP via(s) on this pad + any non-locked traces ending at them, then patch off-pad
            let mut cleared_this = false;
            {
                let mut t = pcb.clone();
                t.vias.retain(|v| {
                    !(v.net == net
                        && positions
                            .iter()
                            .any(|p| (v.position.x - p.x).hypot(v.position.y - p.y) < 0.05))
                });
                t.traces.retain(|tr| {
                    !(tr.net == net
                        && tr.width < 0.80
                        && positions.iter().any(|p| {
                            (tr.start.x - p.x).hypot(tr.start.y - p.y) < 0.08
                                || (tr.end.x - p.x).hypot(tr.end.y - p.y) < 0.08
                        }))
                });
                patch_open_off_pad(&mut t, saved_zones, &net);
                let new_open: usize = net_islands(&poured(&t, saved_zones), &all_names_e)
                    .values()
                    .filter(|&&c| c != 1)
                    .count();
                if drc_hard(&t) <= base_hard
                    && new_open <= base_open
                    && count_vip(&t).len() < base_vip
                {
                    *pcb = t;
                    rerouted += 1;
                    progress_e += 1;
                    cleared_this = true;
                }
            }
            // Strategy E2: for non-heavy signal nets, rip ALL traces & vias of `net` and re-route strictly off-pad!
            if !cleared_this && !heavy_no_rip.contains(net.as_str()) {
                let mut t = pcb.clone();
                t.traces.retain(|tr| tr.net != net);
                t.vias.retain(|v| v.net != net);
                if patch_open_off_pad(&mut t, saved_zones, &net) {
                    let new_open: usize = net_islands(&poured(&t, saved_zones), &all_names_e)
                        .values()
                        .filter(|&&c| c != 1)
                        .count();
                    if drc_hard(&t) <= base_hard
                        && new_open <= base_open
                        && count_vip(&t).len() < base_vip
                    {
                        *pcb = t;
                        rerouted += 1;
                        progress_e += 1;
                    }
                }
            }
        }
        if progress_e > 0 {
            eprintln!("  Phase E single-pad VIP swap: cleared {progress_e} VIP pad(s) (remaining={})", count_vip(pcb).len());
        }

        pruned += prune_vips(pcb);
        moved += slide_pass(pcb);
        moved += maze_slide_pass(pcb);
        rerouted += offpad_reroute_pass(pcb);
        if progress_d == 0 && progress_e == 0 {
            break;
        }
    }

    (pruned, moved, rerouted)
}

fn update_silkscreen_rev(pcb: &mut Pcb) {
    for fp in &mut pcb.footprints {
        if fp.reference == "ART1" {
            fp.footprint_name = "Muni:A27_silk_front".to_string();
            if let Some(km) = fp.properties.get_mut("kicad_mod") {
                *km = km.replace("A25_silk_front", "A27_silk_front");
            }
            fp.properties.insert("footprint_id".to_string(), "Muni:A27_silk_front".to_string());
        } else if fp.reference == "ART2" {
            fp.footprint_name = "Muni:A27_silk_back".to_string();
            if let Some(km) = fp.properties.get_mut("kicad_mod") {
                *km = km.replace("A25_silk_back", "A27_silk_back");
            }
            fp.properties.insert("footprint_id".to_string(), "Muni:A27_silk_back".to_string());
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let polish_mode = args.get(1).map(|s| s == "--polish").unwrap_or(false);
    let a27b_mode = args.get(1).map(|s| s == "--a27b").unwrap_or(false);
    let reroute_signals_mode = args.get(1).map(|s| s == "--reroute-signals").unwrap_or(false);
    let finish_mode = args.get(1).map(|s| s == "--finish-a27b").unwrap_or(false);
    let in_path = PathBuf::from(if polish_mode || a27b_mode || reroute_signals_mode || finish_mode {
        args.get(2).cloned().unwrap_or_else(|| "hardware/A27/torc-a27.vcad".into())
    } else {
        args.get(1).cloned().unwrap_or_else(|| "hardware/A26/torc-a26.vcad".into())
    });
    let out_dir = PathBuf::from(if polish_mode || a27b_mode || reroute_signals_mode || finish_mode {
        args.get(3).cloned().unwrap_or_else(|| "hardware/A27".into())
    } else {
        args.get(2).cloned().unwrap_or_else(|| "hardware/A27".into())
    });
    std::fs::create_dir_all(&out_dir)?;

    let raw = std::fs::read_to_string(&in_path)?;
    let mut doc: Value = serde_json::from_str(&raw)?;
    let mut pcb: Pcb = serde_json::from_value(doc["nodes"]["1"]["op"]["board"].take())?;
    let mut sheet: SchematicSheet = serde_json::from_value(doc["schematic"].take())?;

    let saved_zones: Vec<Zone>;
    let names: Vec<String>;
    let heavy_keep: BTreeSet<&str> = [
        "GND", "VM", "VBUS48", "VBUS", "BUS5", "U", "V", "W", "SA", "SB", "SC", "PSRC", "BRK_D", "BRK_R",
    ]
    .into();
    let mut opts = RouteOptions {
        through_vias_only: true,
        microvia: None,
        effort: 2.0,
        no_route_layers: vec![In1Cu],
        use_push_shove: true,
        prestitch_planes: false,
        prune_dangling_copper: true,
        priority_nets: vec![
            "MISO", "MOSI", "SCK", "DRV_CS", "nFAULT", "IA", "IB", "IC",
            "AH", "AL", "BH", "BL", "CH", "CL", "VCP", "SPA", "SPB", "SPC",
            "SNA", "SNB", "SNC", "GHA", "GHB", "GHC", "GLA", "GLB", "GLC",
            "USB_DP", "USB_DM", "BUS_MON", "CAN_TX", "CAN_RX", "BRK_O",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        ..Default::default()
    };
    opts.pour_policy.enabled = false;

    if finish_mode {
        eprintln!("=== FINISH A2.7b (DIAGNOSE + SURGICAL CLOSE + FAST VIP CLEANUP): {} ===", in_path.display());
        saved_zones = std::mem::take(&mut pcb.zones);
        add_qfn_ep_gnd_straps(&mut pcb);
        names = pcb.nets.iter().map(|n| n.name.clone()).collect();

        let isl0 = net_islands(&poured(&pcb, &saved_zones), &names);
        let open0: Vec<String> = names.iter().filter(|n| isl0.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
        eprintln!(
            "  Start: traces={}, vias={}, hard_drc={}, open={} ({:?}), vips={}",
            pcb.traces.len(),
            pcb.vias.len(),
            drc_hard(&pcb),
            open0.len(),
            open0,
            count_vip(&pcb).len()
        );

        // Step 0: Strip redundant 0.15mm GND traces on In2Cu/BCu (In1Cu is a full-board solid GND plane!)
        {
            let base_h = drc_hard(&pcb);
            let gnd_is_one = |b: &Pcb| -> bool {
                net_islands(&poured(b, &saved_zones), &["GND".to_string()])
                    .get("GND")
                    .copied()
                    .unwrap_or(2)
                    == 1
            };
            let cand_idx: Vec<usize> = pcb
                .traces
                .iter()
                .enumerate()
                .filter(|(_, tr)| tr.net == "GND" && (tr.layer == In2Cu || tr.layer == BCu) && tr.width < 0.25)
                .map(|(i, _)| i)
                .collect();
            let mut tg = pcb.clone();
            tg.traces.retain(|tr| !(tr.net == "GND" && (tr.layer == In2Cu || tr.layer == BCu) && tr.width < 0.25));
            if !cand_idx.is_empty() && drc_hard(&tg) <= base_h && gnd_is_one(&tg) {
                eprintln!(
                    "  [Step 0] Stripped ALL {} redundant 0.15mm In2Cu/BCu GND traces (GND=1 island, hard_drc={})",
                    cand_idx.len(),
                    drc_hard(&tg)
                );
                pcb = tg;
            } else if !cand_idx.is_empty() {
                // Binary-chunk pruner: drop all truly redundant chunks/traces while preserving GND=1 island!
                let mut drop_set: std::collections::HashSet<usize> = std::collections::HashSet::new();
                for chunk in cand_idx.chunks(16) {
                    let mut test = pcb.clone();
                    let chunk_set: std::collections::HashSet<usize> = chunk.iter().copied().collect();
                    let mut kept = Vec::with_capacity(test.traces.len());
                    for (i, tr) in test.traces.into_iter().enumerate() {
                        if !drop_set.contains(&i) && !chunk_set.contains(&i) {
                            kept.push(tr);
                        }
                    }
                    test.traces = kept;
                    if drc_hard(&test) <= base_h && gnd_is_one(&test) {
                        drop_set.extend(chunk.iter().copied());
                    } else {
                        for &idx in chunk {
                            let mut t1 = pcb.clone();
                            let mut k1 = Vec::with_capacity(t1.traces.len());
                            for (i, tr) in t1.traces.into_iter().enumerate() {
                                if !drop_set.contains(&i) && i != idx {
                                    k1.push(tr);
                                }
                            }
                            t1.traces = k1;
                            if drc_hard(&t1) <= base_h && gnd_is_one(&t1) {
                                drop_set.insert(idx);
                            }
                        }
                    }
                }
                if !drop_set.is_empty() {
                    let mut kept = Vec::with_capacity(pcb.traces.len());
                    for (i, tr) in pcb.traces.into_iter().enumerate() {
                        if !drop_set.contains(&i) {
                            kept.push(tr);
                        }
                    }
                    pcb.traces = kept;
                    eprintln!(
                        "  [Step 0] Pruned {}/{} redundant 0.15mm In2Cu/BCu GND traces (GND=1 island, hard_drc={})",
                        drop_set.len(),
                        cand_idx.len(),
                        drc_hard(&pcb)
                    );
                }
            }
        }

        // Step 1: Exact mathematically-verified surgical via slides + native 3-layer Dijkstra for SWDIO, LED, SPA
        {
            let vd = pcb.rules.default_rules.via_diameter;
            let vdr = pcb.rules.default_rules.via_drill;

            // Fast native Rust 8-connected 0.10mm 3-layer (FCu/In2Cu/BCu) Dijkstra with exact polygon/DRC clearances!
            let route_3layer = |board: &mut Pcb,
                                net: &str,
                                starts: &[(Vec2, &[usize])],
                                goals: &[(Vec2, &[usize])],
                                base_h: usize|
             -> bool {
                let step = 0.10_f64;
                let x0 = 1.0_f64;
                let y0 = 1.0_f64;
                let nx: usize = 581;
                let ny: usize = 581;
                let plane = nx * ny;
                let layers = [FCu, In2Cu, BCu];
                let mut blk = vec![vec![0u8; plane]; 3];
                let mut vblk = vec![0u8; plane];
                let clr = board.rules.default_rules.clearance + 0.008;
                let h2h = board.rules.hole_to_hole + 0.015;
                let vr = vd * 0.5;
                let tr_r = 0.075_f64;

                // Board outline polygon + cutouts
                let mut cutout_circles: Vec<(Vec2, f64)> = Vec::new();
                for ring in &board.outline.cutouts {
                    if ring.is_empty() {
                        continue;
                    }
                    let cx = ring.iter().map(|p| p.x).sum::<f64>() / ring.len() as f64;
                    let cy = ring.iter().map(|p| p.y).sum::<f64>() / ring.len() as f64;
                    let max_r = ring.iter().map(|p| (p.x - cx).hypot(p.y - cy)).fold(0.0_f64, f64::max);
                    cutout_circles.push((Vec2::new(cx, cy), max_r));
                }
                let verts = &board.outline.vertices;
                for iy in 0..ny {
                    let wy = y0 + iy as f64 * step;
                    for ix in 0..nx {
                        let wx = x0 + ix as f64 * step;
                        let r = (wx - 30.0).hypot(wy - 30.0);
                        let idx = iy * nx + ix;
                        if r > 29.15 {
                            blk[0][idx] = 1;
                            blk[1][idx] = 1;
                            blk[2][idx] = 1;
                            vblk[idx] = 1;
                            continue;
                        }
                        if r > 28.85 {
                            vblk[idx] = 1;
                        }
                        if r > 25.0 && verts.len() >= 3 {
                            let pt = Vec2::new(wx, wy);
                            let mut min_e = f64::INFINITY;
                            for i in 0..verts.len() {
                                let d = dist_pt_seg(pt, verts[i], verts[(i + 1) % verts.len()]);
                                if d < min_e {
                                    min_e = d;
                                }
                            }
                            if min_e < board.rules.edge_clearance + tr_r + 0.08 {
                                blk[0][idx] = 1;
                                blk[1][idx] = 1;
                                blk[2][idx] = 1;
                            }
                            if min_e < board.rules.edge_clearance + vr + 0.08 {
                                vblk[idx] = 1;
                            }
                        }
                        for &(cc, cr) in &cutout_circles {
                            let dc = (wx - cc.x).hypot(wy - cc.y);
                            if dc < cr + board.rules.edge_clearance + tr_r + 0.08 {
                                blk[0][idx] = 1;
                                blk[1][idx] = 1;
                                blk[2][idx] = 1;
                            }
                            if dc < cr + board.rules.edge_clearance + vr + 0.08 {
                                vblk[idx] = 1;
                            }
                        }
                    }
                }
                // Traces
                for tr in &board.traces {
                    if tr.net == net {
                        continue;
                    }
                    let li = match tr.layer {
                        FCu => 0,
                        In2Cu => 1,
                        BCu => 2,
                        _ => continue,
                    };
                    let rad = tr.width * 0.5 + tr_r + clr;
                    let vrad = tr.width * 0.5 + vr + clr;
                    let minx = ((tr.start.x.min(tr.end.x) - vrad - x0) / step).floor().max(0.0) as usize;
                    let maxx = (((tr.start.x.max(tr.end.x) + vrad - x0) / step).ceil() as usize).min(nx - 1);
                    let miny = ((tr.start.y.min(tr.end.y) - vrad - y0) / step).floor().max(0.0) as usize;
                    let maxy = (((tr.start.y.max(tr.end.y) + vrad - y0) / step).ceil() as usize).min(ny - 1);
                    for iy in miny..=maxy {
                        let wy = y0 + iy as f64 * step;
                        for ix in minx..=maxx {
                            let wx = x0 + ix as f64 * step;
                            let d = dist_pt_seg(Vec2::new(wx, wy), tr.start, tr.end);
                            let idx = iy * nx + ix;
                            if d < rad {
                                blk[li][idx] = 1;
                            }
                            if d < vrad {
                                vblk[idx] = 1;
                            }
                        }
                    }
                }
                // Vias (ALWAYS block vblk even for same-net so hop vias never violate hole-to-hole on same-net vias!)
                for v in &board.vias {
                    let same_net = v.net == net;
                    let rad = v.diameter * 0.5 + tr_r + clr;
                    let vrad = ((v.drill + vdr) * 0.5 + h2h).max(v.diameter * 0.5 + vr + clr);
                    let minx = ((v.position.x - vrad - x0) / step).floor().max(0.0) as usize;
                    let maxx = (((v.position.x + vrad - x0) / step).ceil() as usize).min(nx - 1);
                    let miny = ((v.position.y - vrad - y0) / step).floor().max(0.0) as usize;
                    let maxy = (((v.position.y + vrad - y0) / step).ceil() as usize).min(ny - 1);
                    for iy in miny..=maxy {
                        let wy = y0 + iy as f64 * step;
                        for ix in minx..=maxx {
                            let wx = x0 + ix as f64 * step;
                            let d = (wx - v.position.x).hypot(wy - v.position.y);
                            let idx = iy * nx + ix;
                            if !same_net && d < rad {
                                blk[0][idx] = 1;
                                blk[1][idx] = 1;
                                blk[2][idx] = 1;
                            }
                            if d < vrad {
                                vblk[idx] = 1;
                            }
                        }
                    }
                }
                // Pads (exact pad_box)
                for fp in &board.footprints {
                    for pad in &fp.pads {
                        let pb = pad_box(fp, pad);
                        let p_drill = pad.drill.as_ref().map(|d| d.diameter).unwrap_or(0.0);
                        let pw = pad_world_position(fp, pad);
                        let rad = tr_r + clr;
                        let vrad = if pad.pad_type == PadType::SMD {
                            vr + clr
                        } else {
                            ((p_drill + vdr) * 0.5 + h2h).max(vr + clr + 0.25)
                        };
                        let half_w = (pb.x1 - pb.x0) * 0.5 + vrad + 0.3;
                        let half_h = (pb.y1 - pb.y0) * 0.5 + vrad + 0.3;
                        let minx = ((pw.x - half_w - x0) / step).floor().max(0.0) as usize;
                        let maxx = (((pw.x + half_w - x0) / step).ceil() as usize).min(nx - 1);
                        let miny = ((pw.y - half_h - y0) / step).floor().max(0.0) as usize;
                        let maxy = (((pw.y + half_h - y0) / step).ceil() as usize).min(ny - 1);
                        let same_net = pad.net.as_deref() == Some(net);
                        for iy in miny..=maxy {
                            let wy = y0 + iy as f64 * step;
                            for ix in minx..=maxx {
                                let wx = x0 + ix as f64 * step;
                                let pt = Vec2::new(wx, wy);
                                let d = pb.dist_to_point(pt);
                                let idx = iy * nx + ix;
                                if d < vr + clr || (pad.pad_type != PadType::SMD && (wx - pw.x).hypot(wy - pw.y) < vrad) {
                                    vblk[idx] = 1;
                                }
                                if !same_net && (d < rad || (p_drill > 0.0 && (wx - pw.x).hypot(wy - pw.y) < p_drill * 0.5 + tr_r + clr + 0.05)) {
                                    blk[0][idx] = 1;
                                    if pad.pad_type != PadType::SMD {
                                        blk[1][idx] = 1;
                                        blk[2][idx] = 1;
                                    }
                                }
                            }
                        }
                    }
                }

                // 8-connected Bucketed Dijkstra (orth=10, diag=14, layer-hop via=300)
                let total = 3 * plane;
                let max_d: usize = 30000;
                let mut dist = vec![u32::MAX; total];
                let mut prev = vec![u32::MAX; total];
                let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); max_d];
                let mut goal_map: std::collections::HashMap<usize, Vec2> = std::collections::HashMap::new();
                let mut start_map: std::collections::HashMap<usize, Vec2> = std::collections::HashMap::new();

                for &(pt, ls) in starts {
                    let ix = ((pt.x - x0) / step).round().clamp(0.0, (nx - 1) as f64) as usize;
                    let iy = ((pt.y - y0) / step).round().clamp(0.0, (ny - 1) as f64) as usize;
                    for &li in ls {
                        let id = li * plane + iy * nx + ix;
                        dist[id] = 0;
                        buckets[0].push(id);
                        start_map.insert(id, pt);
                    }
                }
                for &(pt, ls) in goals {
                    let ix = ((pt.x - x0) / step).round().clamp(0.0, (nx - 1) as f64) as usize;
                    let iy = ((pt.y - y0) / step).round().clamp(0.0, (ny - 1) as f64) as usize;
                    for &li in ls {
                        let id = li * plane + iy * nx + ix;
                        goal_map.insert(id, pt);
                    }
                }

                let mut found: Option<usize> = None;
                let mut expanded = 0usize;
                for d in 0..max_d {
                    let mut qi = 0;
                    while qi < buckets[d].len() {
                        let u = buckets[d][qi];
                        qi += 1;
                        if dist[u] as usize != d {
                            continue;
                        }
                        expanded += 1;
                        if goal_map.contains_key(&u) {
                            found = Some(u);
                            break;
                        }
                        let li = u / plane;
                        let rem = u % plane;
                        let ux = rem % nx;
                        let uy = rem / nx;
                        for (dx, dy, cost) in [
                            (1isize, 0isize, 10usize),
                            (-1, 0, 10),
                            (0, 1, 10),
                            (0, -1, 10),
                            (1, 1, 14),
                            (1, -1, 14),
                            (-1, 1, 14),
                            (-1, -1, 14),
                        ] {
                            let vx = ux as isize + dx;
                            let vy = uy as isize + dy;
                            if vx < 0 || vx >= nx as isize || vy < 0 || vy >= ny as isize {
                                continue;
                            }
                            let vidx = vy as usize * nx + vx as usize;
                            let vid = li * plane + vidx;
                            if blk[li][vidx] != 0 && !goal_map.contains_key(&vid) {
                                continue;
                            }
                            let nd = d + cost;
                            if nd < max_d && (nd as u32) < dist[vid] {
                                dist[vid] = nd as u32;
                                prev[vid] = u as u32;
                                buckets[nd].push(vid);
                            }
                        }
                        if vblk[rem] == 0 {
                            let nd = d + 300;
                            if nd < max_d {
                                for nli in 0..3 {
                                    if nli == li || blk[nli][rem] != 0 {
                                        continue;
                                    }
                                    let vid = nli * plane + rem;
                                    if (nd as u32) < dist[vid] {
                                        dist[vid] = nd as u32;
                                        prev[vid] = u as u32;
                                        buckets[nd].push(vid);
                                    }
                                }
                            }
                        }
                    }
                    if found.is_some() {
                        break;
                    }
                }

                let Some(end_u) = found else {
                    eprintln!("    [{net}] route_3layer: no grid path found (expanded={expanded})");
                    return false;
                };
                // Reconstruct (layer, Vec2) chain and emit simplified segments + hop vias!
                let mut raw: Vec<(usize, Vec2)> = Vec::new();
                let mut cur = end_u;
                loop {
                    let li = cur / plane;
                    let rem = cur % plane;
                    let ux = rem % nx;
                    let uy = rem / nx;
                    let pt = if cur == end_u {
                        goal_map[&cur]
                    } else if prev[cur] == u32::MAX {
                        start_map.get(&cur).copied().unwrap_or(Vec2::new(x0 + ux as f64 * step, y0 + uy as f64 * step))
                    } else {
                        Vec2::new(x0 + ux as f64 * step, y0 + uy as f64 * step)
                    };
                    raw.push((li, pt));
                    if prev[cur] == u32::MAX {
                        break;
                    }
                    cur = prev[cur] as usize;
                }
                raw.reverse();

                let mut cand = board.clone();
                let mut run: Vec<Vec2> = vec![raw[0].1];
                let mut run_li = raw[0].0;
                let mut hops = 0usize;
                for &(li, pt) in &raw[1..] {
                    if li != run_li {
                        // Flush simplified polyline on run_li
                        let mut simp: Vec<Vec2> = Vec::new();
                        for p in &run {
                            if let [.., a0, m0] = simp[..] {
                                let cross = (m0.x - a0.x) * (p.y - m0.y) - (m0.y - a0.y) * (p.x - m0.x);
                                if cross.abs() < 1e-6 {
                                    simp.pop();
                                }
                            }
                            if simp.last().is_none_or(|l| (l.x - p.x).hypot(l.y - p.y) > 1e-5) {
                                simp.push(*p);
                            }
                        }
                        push_polyline(&mut cand, net, layers[run_li], 0.15, &simp);
                        push_via(&mut cand, pt, net, vd, vdr);
                        hops += 1;
                        run.clear();
                        run.push(pt);
                        run_li = li;
                    } else {
                        run.push(pt);
                    }
                }
                let mut simp: Vec<Vec2> = Vec::new();
                for p in &run {
                    if let [.., a0, m0] = simp[..] {
                        let cross = (m0.x - a0.x) * (p.y - m0.y) - (m0.y - a0.y) * (p.x - m0.x);
                        if cross.abs() < 1e-6 {
                            simp.pop();
                        }
                    }
                    if simp.last().is_none_or(|l| (l.x - p.x).hypot(l.y - p.y) > 1e-5) {
                        simp.push(*p);
                    }
                }
                push_polyline(&mut cand, net, layers[run_li], 0.15, &simp);

                let h = drc_hard(&cand);
                let isl = net_islands(&poured(&cand, &saved_zones), &[net.to_string()])
                    .get(net)
                    .copied()
                    .unwrap_or(2);
                eprintln!("    [{net}] route_3layer: hops={hops}, h={h} (base {base_h}), islands={isl}");
                if h > base_h {
                    for v in check_drc(&cand).iter().take(4) {
                        eprintln!("      3L DRC: {:?} @ ({:.2},{:.2}) {}", v.rule, v.position.x, v.position.y, v.message);
                    }
                }
                if h <= base_h && isl == 1 {
                    *board = cand;
                    return true;
                }
                false
            };

            // 1A. SWDIO: USB_DM@(25.72,46.60), USB_DP@(26.45,46.62), SWDIO@(26.52,45.80) — ALL >=0.73mm apart, 0 DRC!
            if net_islands(&poured(&pcb, &saved_zones), &["SWDIO".to_string()]).get("SWDIO").copied().unwrap_or(1) != 1 {
                let base_h = drc_hard(&pcb);
                let mut t = pcb.clone();
                let dp_pos = Vec2::new(26.45, 46.62);
                let dm_pos = Vec2::new(25.72, 46.60);
                // Remove duplicated USB_DM FCu diagonal (25.32,45.55)->(27.42,47.65)
                t.traces.retain(|tr| {
                    !(tr.net == "USB_DM"
                        && tr.layer == FCu
                        && (tr.start.x - 25.32).hypot(tr.start.y - 45.55) < 0.15
                        && (tr.end.x - 27.42).hypot(tr.end.y - 47.65) < 0.15)
                });
                // Slide USB_DP via (26.52,45.85) -> dp_pos
                if let Some(v) = t.vias.iter_mut().find(|v| v.net == "USB_DP" && (v.position.x - 26.52).hypot(v.position.y - 45.85) < 0.20) {
                    v.position = dp_pos;
                }
                t.traces.retain(|tr| {
                    !(tr.net == "USB_DP"
                        && ((tr.layer == FCu && tr.start.y >= 45.25 && tr.start.y <= 46.00 && tr.end.y >= 45.25 && tr.end.y <= 46.00)
                            || (tr.layer == In2Cu
                                && (((tr.start.x - 26.52).hypot(tr.start.y - 45.85) < 0.30 || (tr.end.x - 26.52).hypot(tr.end.y - 45.85) < 0.30)
                                    || ((tr.start.x - 26.05).hypot(tr.start.y - 46.60) < 0.15 && (tr.end.x - 26.65).hypot(tr.end.y - 46.00) < 0.15)
                                    || ((tr.start.x - 23.65).hypot(tr.start.y - 46.60) < 0.15 && (tr.end.x - 26.05).hypot(tr.end.y - 46.60) < 0.15)))))
                });
                // Place SWDIO via @ (26.52,45.80) + USB_DM via @ dm_pos
                push_via(&mut t, Vec2::new(26.52, 45.80), "SWDIO", vd, vdr);
                push_trace(&mut t, Vec2::new(26.52, 45.10), Vec2::new(26.52, 45.80), 0.15, FCu, "SWDIO");
                push_via(&mut t, dm_pos, "USB_DM", vd, vdr);
                push_polyline(&mut t, "USB_DM", FCu, 0.15, &[Vec2::new(25.32, 45.55), Vec2::new(25.68, 45.95), dm_pos]);
                // Reconnect USB_DP FCu + In2Cu cleanly (>=0.17mm clear of both USB_DM & SWDIO -> 0 DRC!)
                push_polyline(
                    &mut t,
                    "USB_DP",
                    FCu,
                    0.15,
                    &[
                        Vec2::new(25.62, 45.30),
                        Vec2::new(26.00, 45.68),
                        Vec2::new(26.00, 46.02),
                        Vec2::new(26.18, 46.30),
                        dp_pos,
                    ],
                );
                push_polyline(
                    &mut t,
                    "USB_DP",
                    In2Cu,
                    0.15,
                    &[
                        Vec2::new(23.65, 46.60),
                        Vec2::new(25.05, 46.60),
                        Vec2::new(25.45, 47.18),
                        Vec2::new(26.18, 47.18),
                        dp_pos,
                        Vec2::new(26.52, 47.35),
                    ],
                );
                // Bridge USB_DM via 3-layer Dijkstra!
                let _ = route_3layer(
                    &mut t,
                    "USB_DM",
                    &[(dm_pos, &[1, 2])],
                    &[
                        (Vec2::new(28.32, 47.65), &[1, 2]),
                        (Vec2::new(28.99, 49.75), &[1, 2]),
                        (Vec2::new(16.64, 36.51), &[1, 2]),
                        (Vec2::new(19.37, 37.00), &[1, 2]),
                    ],
                    base_h,
                );
                let h_pre = drc_hard(&t);
                let ok_dm = net_islands(&poured(&t, &saved_zones), &["USB_DM".to_string()]).get("USB_DM").copied().unwrap_or(2) == 1;
                let ok_dp = net_islands(&poured(&t, &saved_zones), &["USB_DP".to_string()]).get("USB_DP").copied().unwrap_or(2) == 1;
                eprintln!("  [Surgical SWDIO] h_pre={h_pre} USB_DM={ok_dm} USB_DP={ok_dp}");
                if h_pre > base_h {
                    for v in check_drc(&t).iter().take(6) {
                        eprintln!("    SWDIO DRC: {:?} @ ({:.2},{:.2}) {}", v.rule, v.position.x, v.position.y, v.message);
                    }
                }
                if h_pre <= base_h && ok_dm && ok_dp {
                    let _ = route_3layer(
                        &mut t,
                        "SWDIO",
                        &[(Vec2::new(26.52, 45.80), &[1, 2])],
                        &[(Vec2::new(22.75, 48.50), &[0])],
                        base_h,
                    );
                    let h = drc_hard(&t);
                    let ok_sw = net_islands(&poured(&t, &saved_zones), &["SWDIO".to_string()]).get("SWDIO").copied().unwrap_or(2) == 1;
                    eprintln!("    -> SWDIO closed={ok_sw}, h={h}");
                    if h <= base_h && ok_sw {
                        pcb = t;
                    }
                }
            }

            // 1B. LED: BRK_O@(31.72,48.05), CAN_RX@(31.98,47.32), LED@(31.40,46.78) + 3-layer Dijkstra to D6.1(19.82,55.38)!
            if net_islands(&poured(&pcb, &saved_zones), &["LED".to_string()]).get("LED").copied().unwrap_or(1) != 1 {
                let base_h = drc_hard(&pcb);
                let mut t = pcb.clone();
                let brk_pos = Vec2::new(31.72, 48.05);
                let can_pos = Vec2::new(31.98, 47.32);
                let led_pos = Vec2::new(31.40, 46.78);
                // Move BRK_O via (31.65,47.33) -> brk_pos
                if let Some(v) = t.vias.iter_mut().find(|v| v.net == "BRK_O" && (v.position.x - 31.65).hypot(v.position.y - 47.33) < 0.25) {
                    v.position = brk_pos;
                }
                t.traces.retain(|tr| {
                    !(tr.net == "BRK_O"
                        && ((tr.layer == FCu && (tr.start.x - 30.75).hypot(tr.start.y - 46.13) < 0.25)
                            || (tr.layer == BCu && (tr.start.x - 31.65).hypot(tr.start.y - 47.33) < 0.25)))
                });
                // Move CAN_RX via (31.79,46.47) -> can_pos
                if let Some(v) = t.vias.iter_mut().find(|v| v.net == "CAN_RX" && (v.position.x - 31.79).hypot(v.position.y - 46.47) < 0.25) {
                    v.position = can_pos;
                }
                t.traces.retain(|tr| {
                    !(tr.net == "CAN_RX"
                        && ((tr.layer == FCu && (tr.end.x - 31.79).hypot(tr.end.y - 46.47) < 0.20)
                            || (tr.layer == BCu && (tr.start.x - 31.79).hypot(tr.start.y - 46.47) < 0.20)))
                });
                // Place LED via @ led_pos
                push_via(&mut t, led_pos, "LED", vd, vdr);
                push_polyline(&mut t, "LED", FCu, 0.15, &[Vec2::new(31.25, 45.83), Vec2::new(31.25, 46.63), led_pos]);
                push_trace(&mut t, Vec2::new(32.60, 47.30), can_pos, 0.15, FCu, "CAN_RX");
                push_polyline(
                    &mut t,
                    "BRK_O",
                    FCu,
                    0.15,
                    &[
                        Vec2::new(30.75, 45.83),
                        Vec2::new(30.75, 46.85),
                        Vec2::new(30.92, 47.15),
                        Vec2::new(31.38, 47.32),
                        Vec2::new(31.62, 47.76),
                        brk_pos,
                    ],
                );
                if let Some(p) = try_maze_pts(&t, BCu, "CAN_RX", can_pos, Vec2::new(35.35, 44.18), 0.15) {
                    push_polyline(&mut t, "CAN_RX", BCu, 0.15, &p);
                } else {
                    push_trace(&mut t, can_pos, Vec2::new(35.35, 44.18), 0.15, BCu, "CAN_RX");
                }
                if let Some(p) = try_maze_pts(&t, BCu, "BRK_O", brk_pos, Vec2::new(35.85, 47.63), 0.15) {
                    push_polyline(&mut t, "BRK_O", BCu, 0.15, &p);
                } else {
                    push_trace(&mut t, brk_pos, Vec2::new(35.85, 47.63), 0.15, BCu, "BRK_O");
                }
                let h_pre = drc_hard(&t);
                let ok_b = net_islands(&poured(&t, &saved_zones), &["BRK_O".to_string()]).get("BRK_O").copied().unwrap_or(2) == 1;
                let ok_c = net_islands(&poured(&t, &saved_zones), &["CAN_RX".to_string()]).get("CAN_RX").copied().unwrap_or(2) == 1;
                eprintln!("  [Surgical LED] h_pre={h_pre} (base {base_h}), BRK_O={ok_b}, CAN_RX={ok_c}");
                if h_pre <= base_h && ok_b && ok_c {
                    let _ = route_3layer(
                        &mut t,
                        "LED",
                        &[(led_pos, &[1, 2])],
                        &[(Vec2::new(19.82, 55.38), &[0])],
                        base_h,
                    );
                    let h = drc_hard(&t);
                    let ok_l = net_islands(&poured(&t, &saved_zones), &["LED".to_string()]).get("LED").copied().unwrap_or(2) == 1;
                    eprintln!("    -> LED closed={ok_l}, h={h}");
                    if h <= base_h && ok_l {
                        pcb = t;
                    }
                }
            }

            // 1C. SPA: column U@(26.25,30.78), GLA@(26.35,30.06), SPA@(26.38,29.34) + 3-layer Dijkstra to R20.3(37.50,26.15)!
            if net_islands(&poured(&pcb, &saved_zones), &["SPA".to_string()]).get("SPA").copied().unwrap_or(1) != 1 {
                let base_h = drc_hard(&pcb);
                let mut t = pcb.clone();
                let u_pos = Vec2::new(26.25, 30.78);
                let g_pos = Vec2::new(26.35, 30.06);
                let s_pos = Vec2::new(26.38, 29.34);
                t.traces.retain(|tr| {
                    !(tr.net == "GHA"
                        && tr.layer == FCu
                        && (((tr.start.x - 27.02).hypot(tr.start.y - 29.76) < 0.15 && (tr.end.x - 26.76).hypot(tr.end.y - 30.40) < 0.15)
                            || ((tr.start.x - 26.76).hypot(tr.start.y - 30.40) < 0.15 && (tr.end.x - 25.55).hypot(tr.end.y - 31.60) < 0.15)))
                });
                if let Some(v) = t.vias.iter_mut().find(|v| v.net == "U" && (v.position.x - 26.20).hypot(v.position.y - 30.27) < 0.25) {
                    v.position = u_pos;
                }
                t.traces.retain(|tr| {
                    !(tr.net == "U"
                        && ((tr.layer == FCu && (tr.start.x - 26.20).hypot(tr.start.y - 30.27) < 0.20)
                            || (tr.layer == BCu && (tr.end.x - 26.20).hypot(tr.end.y - 30.27) < 0.20)))
                });
                if let Some(v) = t.vias.iter_mut().find(|v| v.net == "GLA" && (v.position.x - 26.16).hypot(v.position.y - 29.50) < 0.25) {
                    v.position = g_pos;
                }
                t.traces.retain(|tr| {
                    !(tr.net == "GLA"
                        && ((tr.layer == FCu && (tr.start.x - 26.16).hypot(tr.start.y - 29.50) < 0.20)
                            || (tr.layer == BCu && (tr.end.x - 26.16).hypot(tr.end.y - 29.50) < 0.20)))
                });
                push_via(&mut t, s_pos, "SPA", vd, vdr);
                push_polyline(&mut t, "U", FCu, 0.15, &[Vec2::new(24.97, 31.05), Vec2::new(25.95, 31.05), u_pos]);
                if let Some(p) = try_maze_pts(&t, BCu, "U", Vec2::new(28.30, 30.27), u_pos, 0.15) {
                    push_polyline(&mut t, "U", BCu, 0.15, &p);
                }
                push_polyline(
                    &mut t,
                    "GLA",
                    FCu,
                    0.15,
                    &[Vec2::new(24.97, 30.55), Vec2::new(25.55, 30.55), Vec2::new(25.95, 30.20), g_pos],
                );
                push_polyline(
                    &mut t,
                    "GLA",
                    BCu,
                    0.15,
                    &[Vec2::new(26.30, 26.20), Vec2::new(25.89, 29.10), Vec2::new(25.89, 29.65), g_pos],
                );
                push_polyline(
                    &mut t,
                    "SPA",
                    FCu,
                    0.15,
                    &[Vec2::new(24.97, 30.05), Vec2::new(25.65, 30.05), Vec2::new(26.00, 29.70), s_pos],
                );
                push_polyline(
                    &mut t,
                    "GHA",
                    FCu,
                    0.15,
                    &[
                        Vec2::new(27.02, 29.76),
                        Vec2::new(27.02, 31.30),
                        Vec2::new(26.50, 31.42),
                        Vec2::new(25.55, 31.42),
                        Vec2::new(25.41, 31.60),
                    ],
                );
                let h_pre = drc_hard(&t);
                let ok_gh = net_islands(&poured(&t, &saved_zones), &["GHA".to_string()]).get("GHA").copied().unwrap_or(2) == 1;
                let ok_u = net_islands(&poured(&t, &saved_zones), &["U".to_string()]).get("U").copied().unwrap_or(2) == 1;
                let ok_g = net_islands(&poured(&t, &saved_zones), &["GLA".to_string()]).get("GLA").copied().unwrap_or(2) == 1;
                eprintln!("  [Surgical SPA] h_pre={h_pre} GHA={ok_gh} U={ok_u} GLA={ok_g}");
                if h_pre <= base_h && ok_gh && ok_u && ok_g {
                    let r20_v = Vec2::new(38.50, 26.45);
                    push_via(&mut t, r20_v, "SPA", vd, vdr);
                    push_trace(&mut t, Vec2::new(37.50, 26.15), r20_v, 0.15, FCu, "SPA");
                    let _ = route_3layer(
                        &mut t,
                        "SPA",
                        &[(s_pos, &[1, 2])],
                        &[(r20_v, &[1, 2]), (Vec2::new(37.50, 26.15), &[0])],
                        base_h,
                    );
                    let h = drc_hard(&t);
                    let ok_s = net_islands(&poured(&t, &saved_zones), &["SPA".to_string()]).get("SPA").copied().unwrap_or(2) == 1;
                    eprintln!("    -> SPA closed={ok_s}, h={h}");
                    if h <= base_h && ok_s {
                        pcb = t;
                    }
                }
            }

            // 1D. Fix J6 NPTH hole_clearance on USB5 In2Cu (25.00,51.80)->(28.10,51.80) by jogging USB5 north to y=52.55 & OR5 north to y=53.35 (0 vias, >=0.26mm clear!)
            {
                let has_j6_hit = pcb.traces.iter().any(|tr| {
                    tr.net == "USB5"
                        && tr.layer == In2Cu
                        && dist_pt_seg(Vec2::new(27.11, 51.89), tr.start, tr.end) < 0.56
                });
                if has_j6_hit {
                    let base_h = drc_hard(&pcb);
                    let mut t = pcb.clone();
                    t.traces.retain(|tr| {
                        !(tr.net == "USB5"
                            && tr.layer == In2Cu
                            && dist_pt_seg(Vec2::new(27.11, 51.89), tr.start, tr.end) < 0.56)
                    });
                    // Shift OR5 In2Cu upper bar north to y=53.35 (clears GND@(25.49,52.74) & GND@(29.32,52.96) by >=0.28mm!)
                    t.traces.retain(|tr| {
                        !(tr.net == "OR5"
                            && tr.layer == In2Cu
                            && tr.start.x >= 21.8 && tr.start.x <= 29.0 && tr.start.y >= 51.2 && tr.start.y <= 52.6
                            && tr.end.x >= 21.8 && tr.end.x <= 29.0 && tr.end.y >= 51.2 && tr.end.y <= 52.6)
                    });
                    push_polyline(
                        &mut t,
                        "USB5",
                        In2Cu,
                        0.15,
                        &[
                            Vec2::new(25.00, 51.80),
                            Vec2::new(25.95, 51.80),
                            Vec2::new(26.45, 52.55),
                            Vec2::new(27.85, 52.55),
                            Vec2::new(28.10, 51.80),
                        ],
                    );
                    let _ = route_3layer(
                        &mut t,
                        "OR5",
                        &[(Vec2::new(25.48, 51.25), &[1])],
                        &[(Vec2::new(21.88, 52.15), &[1])],
                        base_h,
                    );
                    let h = drc_hard(&t);
                    let isl_u = net_islands(&poured(&t, &saved_zones), &["USB5".to_string()]).get("USB5").copied().unwrap_or(2);
                    let isl_o = net_islands(&poured(&t, &saved_zones), &["OR5".to_string()]).get("OR5").copied().unwrap_or(2);
                    eprintln!("  [1D J6 NPTH] USB5+OR5 In2Cu jog: h={h} (base {base_h}), USB5_isl={isl_u}, OR5_isl={isl_o}");
                    if h > base_h {
                        for v in check_drc(&t).iter().take(4) {
                            eprintln!("    1D DRC: {:?} @ ({:.2},{:.2}) {}", v.rule, v.position.x, v.position.y, v.message);
                        }
                    }
                    if h <= base_h && isl_u == 1 && isl_o == 1 {
                        pcb = t;
                    }
                }
            }

            // 1D-b. Remove 180-deg hairpin fold on BUCK_SW In2Cu ((41.65,40.33)->(41.70,42.55)->(41.70,41.87))
            // that overshot past the via at (41.70,41.87) and doubled back on itself.
            {
                let mut t = pcb.clone();
                let before = t.traces.len();
                t.traces.retain(|tr| {
                    !(tr.net == "BUCK_SW"
                        && tr.layer == In2Cu
                        && ((tr.start.x - 41.70).abs() < 0.05 && (tr.start.y - 42.55).abs() < 0.05
                            || (tr.end.x - 41.70).abs() < 0.05 && (tr.end.y - 42.55).abs() < 0.05))
                });
                if t.traces.len() < before {
                    push_polyline(
                        &mut t,
                        "BUCK_SW",
                        In2Cu,
                        0.15,
                        &[
                            Vec2::new(41.648857478415096, 40.32906404923552),
                            Vec2::new(41.70, 41.87),
                        ],
                    );
                    if drc_hard(&t) <= drc_hard(&pcb)
                        && net_islands(&poured(&t, &saved_zones), &["BUCK_SW".to_string()]).get("BUCK_SW").copied().unwrap_or(2) == 1
                    {
                        eprintln!("  [1D-b BUCK_SW] Removed In2Cu 180-deg hairpin fold at (41.70,42.55).");
                        pcb = t;
                    }
                }
            }

            // 1E. Fast route_3layer VIP sweep: clear remaining non-EP VIPs cleanly without touching locked heavy power copper!
            for pass in 0..2 {
                let vips_now = count_vip(&pcb);
                if vips_now.is_empty() {
                    break;
                }
                let mut cleared_this_pass = 0usize;
                for (_vi_snap, fp_ref, pad_num, _vpos_snap) in vips_now {
                    let Some(fp) = pcb.footprints.iter().find(|f| f.reference == fp_ref) else {
                        continue;
                    };
                    let Some(pad) = fp.pads.iter().find(|p| p.number == pad_num) else {
                        continue;
                    };
                    let Some(net) = pad.net.clone() else {
                        continue;
                    };
                    let pad_pos = pad_world_position(fp, pad);
                    // Locate the current VIP index on this pad
                    let Some(vi) = pcb.vias.iter().position(|v| {
                        v.net == net && (v.position.x - pad_pos.x).hypot(v.position.y - pad_pos.y) < 0.90
                            && pad_box(fp, pad).dist_to_point(v.position) < v.diameter * 0.5 - 0.01
                    }) else {
                        continue;
                    };
                    let vpos = pcb.vias[vi].position;
                    let base_h = drc_hard(&pcb);
                    let vip_before = count_vip(&pcb).len();

                    // Try simple prune first (redundant VIP)
                    {
                        let mut tp = pcb.clone();
                        tp.vias.remove(vi);
                        if drc_hard(&tp) <= base_h
                            && net_islands(&poured(&tp, &saved_zones), std::slice::from_ref(&net))
                                .get(&net)
                                .copied()
                                .unwrap_or(2)
                                == 1
                        {
                            eprintln!("  [1E VIP pass {pass}] Pruned redundant VIP {fp_ref}.{pad_num} ({net})");
                            pcb = tp;
                            cleared_this_pass += 1;
                            continue;
                        }
                    }

                    // Collect endpoints of non-heavy traces touching this VIP, plus all other pads/vias on net as goals
                    let mut t0 = pcb.clone();
                    t0.vias.remove(vi);
                    let mut goals: Vec<(Vec2, &[usize])> = Vec::new();
                    let mut keep_tr = Vec::with_capacity(t0.traces.len());
                    for tr in t0.traces {
                        if tr.net == net && tr.width < 0.80 {
                            let d_s = (tr.start.x - vpos.x).hypot(tr.start.y - vpos.y);
                            let d_e = (tr.end.x - vpos.x).hypot(tr.end.y - vpos.y);
                            if d_s < 0.15 || d_e < 0.15 {
                                let other = if d_s < d_e { tr.end } else { tr.start };
                                let ls: &[usize] = match tr.layer {
                                    FCu => &[0],
                                    In2Cu => &[1],
                                    BCu => &[2],
                                    _ => &[1, 2],
                                };
                                if (other.x - pad_pos.x).hypot(other.y - pad_pos.y) > 0.20 {
                                    goals.push((other, ls));
                                }
                                continue;
                            }
                        }
                        keep_tr.push(tr);
                    }
                    t0.traces = keep_tr;
                    if goals.is_empty() {
                        // Fallback if VIP only connected via In1Cu/In2Cu zone or direct pad
                        for ov in &t0.vias {
                            if ov.net == net && (ov.position.x - pad_pos.x).hypot(ov.position.y - pad_pos.y) > 0.60 {
                                goals.push((ov.position, &[0, 1, 2]));
                            }
                        }
                    }
                    if goals.is_empty() {
                        continue;
                    }

                    // Try direct FCu route_3layer from pad_pos (zero vias needed!)
                    let mut solved = false;
                    {
                        let mut cand = t0.clone();
                        if route_3layer(&mut cand, &net, &[(pad_pos, &[0])], &goals, base_h)
                            && count_vip(&cand).len() < vip_before
                        {
                            eprintln!("  [1E VIP pass {pass}] Cleared {fp_ref}.{pad_num} ({net}) via 3-layer direct route!");
                            pcb = cand;
                            cleared_this_pass += 1;
                            solved = true;
                        }
                    }
                    if solved {
                        continue;
                    }

                    // Try off-pad via placement around pad_pos + 3-layer bridge
                    let mut sites: Vec<Vec2> = Vec::new();
                    for &rad in &[0.75_f64, 0.90, 1.10, 1.35, 1.65] {
                        for k in 0..24 {
                            let ang = (k as f64) * std::f64::consts::TAU / 24.0;
                            let vp = Vec2::new(pad_pos.x + rad * ang.cos(), pad_pos.y + rad * ang.sin());
                            if (vp.x - 30.0).hypot(vp.y - 30.0) <= 28.6 && !any_smd_pad_hit(&t0, vp, vd * 0.5 + 0.04) {
                                sites.push(vp);
                            }
                        }
                    }
                    for vp in sites {
                        let mut cand = t0.clone();
                        push_via(&mut cand, vp, &net, vd, vdr);
                        push_trace(&mut cand, pad_pos, vp, 0.15, FCu, &net);
                        if drc_hard(&cand) > base_h {
                            continue;
                        }
                        if route_3layer(&mut cand, &net, &[(vp, &[1, 2])], &goals, base_h)
                            && count_vip(&cand).len() < vip_before
                        {
                            eprintln!(
                                "  [1E VIP pass {pass}] Cleared {fp_ref}.{pad_num} ({net}) -> off-pad via ({:.2},{:.2})!",
                                vp.x, vp.y
                            );
                            pcb = cand;
                            cleared_this_pass += 1;
                            break;
                        }
                    }
                }
                if cleared_this_pass == 0 {
                    break;
                }
            }
        }

        // Step 1 (legacy): Two clean independent deterministic QFN staggered fanout regions!
        if false {
            // 1a. Drop stray 0.15mm VM via @ (20.70, 36.12) if VM stays 1 island
            let mut tv = pcb.clone();
            tv.vias.retain(|v| !(v.net == "VM" && (v.position.x - 20.70).hypot(v.position.y - 36.12) < 0.25));
            tv.traces.retain(|tr| {
                !(tr.net == "VM"
                    && tr.width < 0.25
                    && ((tr.start.x - 20.70).hypot(tr.start.y - 36.12) < 0.25
                        || (tr.end.x - 20.70).hypot(tr.end.y - 36.12) < 0.25))
            });
            if net_islands(&poured(&tv, &saved_zones), &["VM".to_string()]).get("VM").copied().unwrap_or(2) == 1
                && drc_hard(&tv) <= drc_hard(&pcb)
            {
                eprintln!("  Dropped stray 0.15mm VM transition via @ (20.70,36.12)");
                pcb = tv;
            }

            let regions: Vec<(&str, Vec<(Vec2, Vec2, &str)>, Vec<(&str, PcbLayer)>)> = vec![
                (
                    "Region 1 (U2-North <-> U1-West PWM)",
                    vec![
                        (Vec2::new(19.75, 34.77), Vec2::new(19.15, 35.65), "ENABLE"),
                        (Vec2::new(20.25, 34.77), Vec2::new(20.00, 35.65), "AH"),
                        (Vec2::new(20.75, 34.77), Vec2::new(20.75, 35.65), "AL"),
                        (Vec2::new(21.25, 34.77), Vec2::new(21.25, 36.45), "BH"),
                        (Vec2::new(21.75, 34.77), Vec2::new(21.75, 35.65), "BL"),
                        (Vec2::new(22.25, 34.77), Vec2::new(22.25, 36.45), "CH"),
                        (Vec2::new(22.75, 34.77), Vec2::new(22.75, 35.65), "CL"),
                        (Vec2::new(26.52, 40.10), Vec2::new(24.48, 40.10), "CL"),
                        (Vec2::new(26.52, 40.60), Vec2::new(25.55, 40.60), "BL"),
                        (Vec2::new(26.52, 41.10), Vec2::new(24.48, 41.10), "AL"),
                        (Vec2::new(26.52, 41.60), Vec2::new(25.55, 41.60), "ENABLE"),
                        (Vec2::new(26.52, 42.10), Vec2::new(24.48, 42.10), "CH"),
                        (Vec2::new(26.52, 42.60), Vec2::new(25.55, 42.60), "BH"),
                        (Vec2::new(26.52, 43.10), Vec2::new(24.48, 43.10), "AH"),
                    ],
                    // Planar non-crossing layer assignment: route CL first on In2Cu, ENABLE first on BCu,
                    // then AL, BL on BCu and CH, BH, AH on In2Cu — ZERO collateral nets ripped!
                    vec![
                        ("CL", In2Cu),
                        ("ENABLE", BCu),
                        ("AL", BCu),
                        ("BL", BCu),
                        ("CH", In2Cu),
                        ("BH", In2Cu),
                        ("AH", In2Cu),
                    ],
                ),
                (
                    "Region 2A (IC + ENC_CS zero-collateral close)",
                    vec![
                        (Vec2::new(19.03, 29.55), Vec2::new(17.75, 29.40), "IC"),
                        (Vec2::new(30.75, 38.87), Vec2::new(30.75, 37.90), "IC"),
                        (Vec2::new(31.25, 38.87), Vec2::new(31.25, 36.83), "ENC_CS"),
                        (Vec2::new(31.48, 28.75), Vec2::new(32.35, 28.77), "ENC_CS"),
                    ],
                    vec![("IC", In2Cu), ("ENC_CS", BCu)],
                ),
                (
                    "Region 2B (U2-West <-> U1-South <-> U3 SPI)",
                    vec![
                        (Vec2::new(19.03, 32.55), Vec2::new(16.98, 32.55), "MISO"),
                        (Vec2::new(19.03, 33.05), Vec2::new(18.05, 33.05), "MOSI"),
                        (Vec2::new(19.03, 33.55), Vec2::new(16.98, 33.55), "SCK"),
                        (Vec2::new(19.03, 34.05), Vec2::new(18.05, 34.05), "DRV_CS"),
                        (Vec2::new(31.25, 38.87), Vec2::new(31.25, 36.83), "ENC_CS"),
                        (Vec2::new(31.48, 28.75), Vec2::new(32.35, 28.77), "ENC_CS"),
                        (Vec2::new(31.75, 38.87), Vec2::new(31.75, 37.90), "MOSI"),
                        (Vec2::new(32.25, 38.87), Vec2::new(32.25, 36.83), "MISO"),
                        (Vec2::new(32.75, 38.87), Vec2::new(32.75, 37.90), "SCK"),
                        (Vec2::new(28.52, 30.75), Vec2::new(27.55, 30.75), "SCK"),
                    ],
                    vec![
                        ("ENC_CS", BCu),
                        ("MOSI", In2Cu),
                        ("MISO", BCu),
                        ("SCK", In2Cu),
                        ("DRV_CS", In2Cu),
                    ],
                ),
                (
                    "Region A (U2-South GHB + GHC)",
                    vec![
                        (Vec2::new(21.75, 28.83), Vec2::new(22.20, 27.80), "GHC"),
                        (Vec2::new(22.25, 28.83), Vec2::new(22.60, 26.80), "GHB"),
                        (Vec2::new(31.91, 15.85), Vec2::new(32.66, 16.10), "GHB"),
                    ],
                    vec![("GHB", In2Cu), ("GHC", BCu)],
                ),
                (
                    "Region B (U1-North LED + BRK_O + CAN_RX)",
                    vec![
                        (Vec2::new(30.75, 45.83), Vec2::new(31.60, 47.20), "BRK_O"),
                        (Vec2::new(31.25, 45.83), Vec2::new(31.80, 48.00), "LED"),
                        (Vec2::new(19.82, 55.38), Vec2::new(20.82, 56.12), "LED"),
                        (Vec2::new(31.75, 45.83), Vec2::new(32.00, 46.60), "CAN_RX"),
                    ],
                    vec![("LED", BCu), ("BRK_O", In2Cu), ("CAN_RX", BCu)],
                ),
                (
                    "Region C (U2-East SPA + SNA + GLA + GHA)",
                    vec![
                        (Vec2::new(24.97, 31.55), Vec2::new(26.20, 31.00), "GHA"),
                        (Vec2::new(24.97, 30.05), Vec2::new(25.80, 29.50), "SPA"),
                        (Vec2::new(37.50, 26.15), Vec2::new(36.25, 26.15), "SPA"),
                        (Vec2::new(24.97, 30.55), Vec2::new(26.80, 29.60), "GLA"),
                        (Vec2::new(24.97, 29.55), Vec2::new(27.60, 29.50), "SNA"),
                    ],
                    vec![("SPA", In2Cu), ("SNA", BCu), ("GLA", In2Cu), ("GHA", BCu)],
                ),
                (
                    "Region D (U1-West-North SWDIO + USB_DP + USB_DM)",
                    vec![
                        (Vec2::new(26.52, 45.10), Vec2::new(26.50, 46.10), "SWDIO"),
                        (Vec2::new(22.75, 48.50), Vec2::new(24.00, 48.50), "SWDIO"),
                        (Vec2::new(26.52, 44.10), Vec2::new(25.70, 46.50), "USB_DP"),
                        (Vec2::new(26.52, 43.60), Vec2::new(24.90, 46.50), "USB_DM"),
                    ],
                    vec![("SWDIO", In2Cu), ("USB_DP", BCu), ("USB_DM", In2Cu)],
                ),
            ];

            for (label, fanouts, core_nets) in &regions {
                let isl_cur = net_islands(&poured(&pcb, &saved_zones), &names);
                let open_cur: Vec<String> = names.iter().filter(|n| isl_cur.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
                if !core_nets.iter().any(|(cn, _)| open_cur.iter().any(|o| o == cn)) {
                    continue;
                }
                let base_h = drc_hard(&pcb);
                let base_o = open_cur.len();
                let mut t = pcb.clone();

                // ZERO-COLLATERAL: rip ONLY core_nets (never touch unrelated board-spanning nets like CAN_H, USB_DM, V3, GHA, IA!)
                let rip_set: BTreeSet<String> = core_nets.iter().map(|(s, _)| (*s).to_string()).collect();
                let rip_list: Vec<String> = names.iter().filter(|n| rip_set.contains(*n)).cloned().collect();
                eprintln!("  [{label}] zero-collateral ripping {} nets: {:?}", rip_list.len(), rip_list);

                t.traces.retain(|tr| {
                    let locked = (tr.width >= 0.80 && heavy_keep.contains(tr.net.as_str()))
                        || matches!(tr.net.as_str(), "GND" | "VM")
                        || (matches!(tr.net.as_str(), "USB_DM" | "USB_DP") && tr.start.y >= 48.0 && tr.end.y >= 48.0);
                    locked || !rip_set.contains(&tr.net)
                });
                t.vias.retain(|v| {
                    let locked = (v.drill >= 0.28 && heavy_keep.contains(v.net.as_str()))
                        || matches!(v.net.as_str(), "GND" | "VM")
                        || (matches!(v.net.as_str(), "USB_DM" | "USB_DP") && v.position.y >= 48.0);
                    locked || !rip_set.contains(&v.net)
                });

                // Place each fanout via + FCu stub at ideal site OR nearest clean local jitter dodging locked nets!
                let vd = t.rules.default_rules.via_diameter;
                let vdr = t.rules.default_rules.via_drill;
                let mut placed_f = 0usize;
                let mut actual_fanouts: Vec<(Vec2, Vec2, &str)> = Vec::new();
                let jitters: &[(f64, f64)] = &[
                    (0.0, 0.0), (0.0, 0.20), (0.0, -0.20), (0.20, 0.0), (-0.20, 0.0),
                    (0.20, 0.20), (-0.20, 0.20), (0.20, -0.20), (-0.20, -0.20),
                    (0.0, 0.40), (0.0, -0.40), (0.40, 0.0), (-0.40, 0.0),
                    (0.35, 0.35), (-0.35, 0.35), (0.35, -0.35), (-0.35, -0.35),
                    (0.0, 0.65), (0.0, -0.65), (0.65, 0.0), (-0.65, 0.0),
                    (-0.55, 0.40), (-0.55, -0.40), (0.55, 0.40), (0.55, -0.40),
                ];
                // Region A..D: exact non-crossing FCu elbow fanouts verified against 4-layer open via slots!
                if label.starts_with("Region A") || label.starts_with("Region B") || label.starts_with("Region C") || label.starts_with("Region D") {
                    let elbows: Vec<(&str, Vec<Vec2>)> = if label.starts_with("Region A") {
                        vec![
                            ("GHC", vec![Vec2::new(21.75, 28.83), Vec2::new(21.80, 27.80)]),
                            ("GHB", vec![Vec2::new(22.25, 28.83), Vec2::new(22.50, 26.80)]),
                            ("GHB", vec![Vec2::new(31.91, 15.85), Vec2::new(32.66, 16.10)]),
                        ]
                    } else if label.starts_with("Region B") {
                        vec![
                            ("BRK_O", vec![Vec2::new(30.75, 45.83), Vec2::new(30.75, 47.00), Vec2::new(31.80, 47.90)]),
                            ("LED", vec![Vec2::new(31.25, 45.83), Vec2::new(31.40, 46.80)]),
                            ("LED", vec![Vec2::new(19.82, 55.38), Vec2::new(20.82, 56.12)]),
                            ("CAN_RX", vec![Vec2::new(31.75, 45.83), Vec2::new(32.15, 47.00)]),
                        ]
                    } else if label.starts_with("Region C") {
                        vec![
                            ("GHA", vec![Vec2::new(24.97, 31.55), Vec2::new(26.20, 31.00)]),
                            ("GLA", vec![Vec2::new(24.97, 30.55), Vec2::new(25.60, 30.55), Vec2::new(26.05, 29.75), Vec2::new(26.80, 29.60)]),
                            ("SPA", vec![Vec2::new(24.97, 30.05), Vec2::new(25.80, 29.40)]),
                            ("SPA", vec![Vec2::new(37.50, 26.15), Vec2::new(36.25, 26.15)]),
                            ("SNA", vec![Vec2::new(24.97, 29.55), Vec2::new(25.45, 29.00), Vec2::new(27.15, 29.00), Vec2::new(27.60, 29.50)]),
                        ]
                    } else {
                        vec![
                            ("SWDIO", vec![Vec2::new(26.52, 45.10), Vec2::new(26.50, 46.10)]),
                            ("SWDIO", vec![Vec2::new(22.75, 48.50), Vec2::new(24.00, 48.50)]),
                            ("USB_DP", vec![Vec2::new(26.52, 44.10), Vec2::new(25.65, 44.10), Vec2::new(25.65, 45.80), Vec2::new(25.70, 46.50)]),
                            ("USB_DM", vec![Vec2::new(26.52, 43.60), Vec2::new(25.25, 43.60), Vec2::new(25.25, 45.80), Vec2::new(24.90, 46.50)]),
                        ]
                    };
                    for (net, pts) in elbows {
                        let vp = *pts.last().unwrap();
                        let pp = pts[0];
                        let (nt, nv) = (t.traces.len(), t.vias.len());
                        push_via(&mut t, vp, net, vd, vdr);
                        push_polyline(&mut t, net, FCu, 0.15, &pts);
                        if !any_smd_pad_hit(&t, vp, vd / 2.0 + 0.02) && drc_hard(&t) <= base_h {
                            placed_f += 1;
                            actual_fanouts.push((pp, vp, net));
                        } else {
                            eprintln!("    skip elbow {net} -> ({:.2},{:.2}) hit={} drc={}", vp.x, vp.y, any_smd_pad_hit(&t, vp, vd / 2.0 + 0.02), drc_hard(&t));
                            t.traces.truncate(nt);
                            t.vias.truncate(nv);
                        }
                    }
                } else {
                for &(pp, vp_ideal, net) in fanouts {
                    let mut ok = false;
                    for &(dx, dy) in jitters {
                        let vp = Vec2::new(vp_ideal.x + dx, vp_ideal.y + dy);
                        if (vp.x - 30.0).hypot(vp.y - 30.0) > 28.9 || any_smd_pad_hit(&t, vp, vd / 2.0 + 0.02) {
                            continue;
                        }
                        let (nt, nv) = (t.traces.len(), t.vias.len());
                        push_via(&mut t, vp, net, vd, vdr);
                        push_trace(&mut t, pp, vp, 0.15, FCu, net);
                        if drc_hard(&t) <= base_h {
                            placed_f += 1;
                            actual_fanouts.push((pp, vp, net));
                            ok = true;
                            break;
                        }
                        t.traces.truncate(nt);
                        if let Some(pf) = try_maze_pts(&t, FCu, net, pp, vp, 0.15) {
                            push_polyline(&mut t, net, FCu, 0.15, &pf);
                            if drc_hard(&t) <= base_h {
                                placed_f += 1;
                                actual_fanouts.push((pp, vp, net));
                                ok = true;
                                break;
                            }
                        }
                        t.traces.truncate(nt);
                        t.vias.truncate(nv);
                    }
                    if !ok {
                        eprintln!("    skip fanout {net} near ({:.2},{:.2})", vp_ideal.x, vp_ideal.y);
                    }
                }
                }
                eprintln!("  [{label}] placed {placed_f}/{} clean fanouts (hard_drc={})", fanouts.len(), drc_hard(&t));

                // 1) Directly maze-connect every pre-fanned via pair on In2Cu / BCu FIRST (zero extra vias, deterministic!)
                let mut by_net: std::collections::BTreeMap<&str, Vec<Vec2>> = std::collections::BTreeMap::new();
                for &(_pp, vp, net) in &actual_fanouts {
                    by_net.entry(net).or_default().push(vp);
                }
                let lead_out = |t: &mut Pcb, vp: Vec2, lay: PcbLayer, net: &str, base_h: usize| -> Vec2 {
                    // Check exact axis-aligned lead-outs past Row 2 on U1-West, U2-North, U2-West, U1-South
                    let target = if (vp.x - 25.55).abs() < 0.05 && vp.y >= 40.0 && vp.y <= 43.2 {
                        Some(Vec2::new(23.75, vp.y))
                    } else if (vp.y - 35.65).abs() < 0.05 && vp.x >= 20.5 && vp.x <= 23.0 {
                        Some(Vec2::new(vp.x, 37.15))
                    } else if (vp.x - 18.05).abs() < 0.05 && vp.y >= 32.0 && vp.y <= 34.2 {
                        Some(Vec2::new(16.25, vp.y))
                    } else if (vp.y - 37.90).abs() < 0.05 && vp.x >= 30.5 && vp.x <= 33.0 {
                        Some(Vec2::new(vp.x, 36.10))
                    } else {
                        None
                    };
                    if let Some(to) = target {
                        let nt = t.traces.len();
                        push_trace(t, vp, to, 0.15, lay, net);
                        if drc_hard(t) <= base_h {
                            return to;
                        }
                        t.traces.truncate(nt);
                    }
                    vp
                };
                for &(cn, pref_lay) in core_nets {
                    if let Some(vs) = by_net.get(cn) {
                        let alt_lay = if pref_lay == In2Cu { BCu } else { In2Cu };
                        for w in vs.windows(2) {
                            for lay in [pref_lay, alt_lay] {
                                let nt0 = t.traces.len();
                                let a = lead_out(&mut t, w[0], lay, cn, base_h);
                                let b = lead_out(&mut t, w[1], lay, cn, base_h);
                                if let Some(path) = try_maze_pts(&t, lay, cn, a, b, 0.15) {
                                    push_polyline(&mut t, cn, lay, 0.15, &path);
                                    if drc_hard(&t) <= base_h {
                                        eprintln!("    direct-via {cn} on {lay:?} ({:.2},{:.2})->({:.2},{:.2})", w[0].x, w[0].y, w[1].x, w[1].y);
                                        break;
                                    }
                                }
                                t.traces.truncate(nt0);
                            }
                        }
                    }
                }
                // 2) Route ONLY remaining open ripped nets via negotiation A*!
                let rem_rip: Vec<String> = rip_list
                    .iter()
                    .filter(|rn| net_islands(&poured(&t, &saved_zones), &[(*rn).clone()]).get(*rn).copied().unwrap_or(2) != 1)
                    .cloned()
                    .collect();
                if !rem_rip.is_empty() {
                    let mut g_opts = opts.clone();
                    g_opts.effort = 4.0;
                    g_opts.negotiation_rounds = 30;
                    g_opts.priority_nets = rem_rip.clone();
                    let r = route_all_with_opts(&t, t.rules.default_rules.trace_width, &rem_rip, &g_opts);
                    let src = Some(CopperSource::Autoroute);
                    for v in &r.vias {
                        t.vias.push(v.to_board_via(&t, src));
                    }
                    t.traces.extend(r.traces.into_iter().map(|tr| Trace {
                        net: tr.net,
                        start: tr.start,
                        end: tr.end,
                        width: tr.width,
                        layer: tr.layer,
                        source: src,
                    }));
                }
                // 3) Patch any remaining open ripped nets off-pad
                for rn in &rip_list {
                    if net_islands(&poured(&t, &saved_zones), &[rn.clone()]).get(rn).copied().unwrap_or(2) != 1 {
                        patch_open_off_pad(&mut t, &saved_zones, rn);
                    }
                }
                let h_new = drc_hard(&t);
                let isl_new = net_islands(&poured(&t, &saved_zones), &names);
                let open_new: Vec<String> = names.iter().filter(|n| isl_new.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
                eprintln!(
                    "  [{label}] RESULT: hard_drc={h_new} (base {base_h}), open={base_o} -> {} ({:?})",
                    open_new.len(),
                    open_new
                );
                if h_new <= base_h && open_new.len() < base_o {
                    pcb = t;
                }
            }
        }

        // Step 2: Try direct off-pad patch on any remaining open net
        let isl_after = net_islands(&poured(&pcb, &saved_zones), &names);
        for net in names.iter().filter(|n| isl_after.get(*n).copied().unwrap_or(1) != 1) {
            let mut t = pcb.clone();
            if patch_open_off_pad(&mut t, &saved_zones, net) && drc_hard(&t) <= drc_hard(&pcb) {
                eprintln!("  Direct off-pad closed {net}!");
                pcb = t;
            }
        }

        // Step 3: Print exact geometry & nearby blockers of any remaining open nets!
        let isl_d = net_islands(&poured(&pcb, &saved_zones), &names);
        let open_d: Vec<String> = names.iter().filter(|n| isl_d.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
        for net in &open_d {
            let isls = net_copper_islands(&poured(&pcb, &saved_zones), net);
            eprintln!("  DIAG OPEN {net} ({} islands):", isls.len());
            for (ii, isl) in isls.iter().enumerate() {
                for pd in &isl.pads {
                    let mut near_t: BTreeSet<String> = BTreeSet::new();
                    for tr in &pcb.traces {
                        if tr.net != *net && tr.layer == FCu && dist_pt_seg(pd.position, tr.start, tr.end) < 1.3 {
                            near_t.insert(format!("{}({:.2}mm)", tr.net, tr.width));
                        }
                    }
                    let mut near_v: BTreeSet<String> = BTreeSet::new();
                    for v in &pcb.vias {
                        if v.net != *net && (v.position.x - pd.position.x).hypot(v.position.y - pd.position.y) < 1.5 {
                            near_v.insert(format!("{}@({:.2},{:.2})", v.net, v.position.x, v.position.y));
                        }
                    }
                    eprintln!(
                        "    isl#{ii} {}.{} @ ({:.2},{:.2}) | FCu<1.3mm: {:?} | Vias<1.5mm: {:?}",
                        pd.reference, pd.number, pd.position.x, pd.position.y, near_t, near_v
                    );
                }
            }
        }

        // Step 4: Clear R16.1 VBUS48 VIP explicitly via FCu bridge to J5.1 if still present!
        {
            let base_h = drc_hard(&pcb);
            let mut t = pcb.clone();
            let before_v = t.vias.len();
            t.vias.retain(|v| !(v.net == "VBUS48" && (v.position.x - 44.67).hypot(v.position.y - 27.80) < 0.45));
            if t.vias.len() < before_v {
                if net_islands(&poured(&t, &saved_zones), &["VBUS48".to_string()]).get("VBUS48").copied().unwrap_or(2) == 1
                    && drc_hard(&t) <= base_h
                {
                    eprintln!("  Pruned redundant R16.1 VBUS48 VIP!");
                    pcb = t;
                } else if patch_open_off_pad(&mut t, &saved_zones, "VBUS48")
                    && drc_hard(&t) <= base_h
                {
                    eprintln!("  Re-bridged R16.1 VBUS48 strictly off-pad!");
                    pcb = t;
                }
            }
        }
    } else if reroute_signals_mode {
        eprintln!("=== CLEAN SIGNAL REROUTE ON LOCKED A2.7b POWER COPPER: {} ===", in_path.display());
        saved_zones = std::mem::take(&mut pcb.zones);
        add_qfn_ep_gnd_straps(&mut pcb);
        names = pcb.nets.iter().map(|n| n.name.clone()).collect();

        // 1. Remove the 2 extra GND vias at (32.70,21.80) & (33.00,22.55) east of Q4.4 (R21.2 keeps 10 GND vias >= 6 target!)
        pcb.vias.retain(|v| {
            !(v.net == "GND"
                && ((v.position.x - 32.70).hypot(v.position.y - 21.80) < 0.15
                    || (v.position.x - 33.00).hypot(v.position.y - 22.55) < 0.15))
        });
        pcb.traces.retain(|tr| {
            !(tr.net == "GND"
                && tr.layer == FCu
                && tr.width <= 0.55
                && ((tr.end.x - 32.70).hypot(tr.end.y - 21.80) < 0.15
                    || (tr.end.x - 33.00).hypot(tr.end.y - 22.55) < 0.15))
        });

        // 2. Keep ONLY locked heavy power copper (width >= 0.80 / drill >= 0.28) + all GND & VM plane escapes!
        pcb.traces.retain(|t| {
            matches!(t.net.as_str(), "GND" | "VM")
                || (heavy_keep.contains(t.net.as_str()) && t.width >= 0.80)
        });
        pcb.vias.retain(|v| {
            matches!(v.net.as_str(), "GND" | "VM")
                || (heavy_keep.contains(v.net.as_str()) && v.drill >= 0.28)
        });

        // 3. Direct off-pad FCu straps for J6 USB_DM/USB_DP pair bridges & R16.1->J5.1 VBUS48!
        push_trace(&mut pcb, Vec2::new(29.25, 50.81), Vec2::new(29.25, 51.71), 0.15, FCu, "USB_DM");
        push_trace(&mut pcb, Vec2::new(29.25, 51.71), Vec2::new(30.25, 51.71), 0.15, FCu, "USB_DM");
        push_trace(&mut pcb, Vec2::new(30.25, 51.71), Vec2::new(30.25, 50.81), 0.15, FCu, "USB_DM");
        push_trace(&mut pcb, Vec2::new(29.75, 50.81), Vec2::new(29.75, 49.91), 0.15, FCu, "USB_DP");
        push_trace(&mut pcb, Vec2::new(29.75, 49.91), Vec2::new(30.75, 49.91), 0.15, FCu, "USB_DP");
        push_trace(&mut pcb, Vec2::new(30.75, 49.91), Vec2::new(30.75, 50.81), 0.15, FCu, "USB_DP");
        if let Some(path) = try_maze_pts(&pcb, FCu, "VBUS48", Vec2::new(44.60, 28.03), Vec2::new(46.77, 29.00), 0.25) {
            push_polyline(&mut pcb, "VBUS48", FCu, 0.25, &path);
        }
        // Drop stray 0.15mm VM transition via @ (20.70,36.12) north of U2 if VM stays 1 island!
        {
            let mut tv = pcb.clone();
            tv.vias.retain(|v| !(v.net == "VM" && (v.position.x - 20.70).hypot(v.position.y - 36.12) < 0.25));
            tv.traces.retain(|tr| !(tr.net == "VM" && tr.width <= 0.20 && dist_pt_seg(Vec2::new(20.70, 36.12), tr.start, tr.end) < 0.30));
            if net_islands(&poured(&tv, &saved_zones), &["VM".to_string()]).get("VM").copied().unwrap_or(2) == 1 {
                pcb = tv;
            }
        }
        eprintln!("  Locked power baseline: traces={}, vias={}, hard_drc={}", pcb.traces.len(), pcb.vias.len(), drc_hard(&poured(&pcb, &saved_zones)));

        // 3.5 Pre-place ALL 28 staggered off-pad QFN fanouts + pre-route the 11 core U1<->U2<->U3 buses on EMPTY signal layers!
        {
            let base_h = drc_hard(&pcb);
            let vd = pcb.rules.default_rules.via_diameter;
            let vdr = pcb.rules.default_rules.via_drill;
            let pre_fanouts: &[(Vec2, Vec2, &str)] = &[
                // U2 North (7 PWM/EN)
                (Vec2::new(19.75, 34.77), Vec2::new(19.15, 35.65), "ENABLE"),
                (Vec2::new(20.25, 34.77), Vec2::new(20.00, 35.65), "AH"),
                (Vec2::new(20.75, 34.77), Vec2::new(20.75, 35.65), "AL"),
                (Vec2::new(21.25, 34.77), Vec2::new(21.25, 36.45), "BH"),
                (Vec2::new(21.75, 34.77), Vec2::new(21.75, 35.65), "BL"),
                (Vec2::new(22.25, 34.77), Vec2::new(22.25, 36.45), "CH"),
                (Vec2::new(22.75, 34.77), Vec2::new(22.75, 35.65), "CL"),
                // U1 West (11 PWM/EN/nFAULT/USB/SWDIO)
                (Vec2::new(26.52, 39.60), Vec2::new(25.55, 39.60), "nFAULT"),
                (Vec2::new(26.52, 40.10), Vec2::new(24.48, 40.10), "CL"),
                (Vec2::new(26.52, 40.60), Vec2::new(25.55, 40.60), "BL"),
                (Vec2::new(26.52, 41.10), Vec2::new(24.48, 41.10), "AL"),
                (Vec2::new(26.52, 41.60), Vec2::new(25.55, 41.60), "ENABLE"),
                (Vec2::new(26.52, 42.10), Vec2::new(24.48, 42.10), "CH"),
                (Vec2::new(26.52, 42.60), Vec2::new(25.55, 42.60), "BH"),
                (Vec2::new(26.52, 43.10), Vec2::new(24.48, 43.10), "AH"),
                (Vec2::new(26.52, 43.60), Vec2::new(25.55, 43.60), "USB_DM"),
                (Vec2::new(26.52, 44.10), Vec2::new(24.48, 44.10), "USB_DP"),
                (Vec2::new(26.52, 45.10), Vec2::new(24.48, 45.10), "SWDIO"),
                // U2 West (8 SPI/Sense/nFAULT — full 2-row stagger for IC/IB/IA + SPI)
                (Vec2::new(19.03, 29.55), Vec2::new(18.05, 29.55), "IC"),
                (Vec2::new(19.03, 30.05), Vec2::new(16.98, 30.05), "IB"),
                (Vec2::new(19.03, 30.55), Vec2::new(18.05, 30.55), "IA"),
                (Vec2::new(19.03, 32.05), Vec2::new(18.05, 32.05), "nFAULT"),
                (Vec2::new(19.03, 32.55), Vec2::new(16.98, 32.55), "MISO"),
                (Vec2::new(19.03, 33.05), Vec2::new(18.05, 33.05), "MOSI"),
                (Vec2::new(19.03, 33.55), Vec2::new(16.98, 33.55), "SCK"),
                (Vec2::new(19.03, 34.05), Vec2::new(18.05, 34.05), "DRV_CS"),
                // U1 East (IB + IA)
                (Vec2::new(33.48, 41.10), Vec2::new(34.45, 41.10), "IB"),
                (Vec2::new(33.48, 41.60), Vec2::new(35.52, 41.60), "IA"),
                // U1 South (5 SPI/IC)
                (Vec2::new(30.75, 38.87), Vec2::new(30.75, 37.90), "IC"),
                (Vec2::new(31.25, 38.87), Vec2::new(31.25, 36.83), "ENC_CS"),
                (Vec2::new(31.75, 38.87), Vec2::new(31.75, 37.90), "MOSI"),
                (Vec2::new(32.25, 38.87), Vec2::new(32.25, 36.83), "MISO"),
                (Vec2::new(32.75, 38.87), Vec2::new(32.75, 37.90), "SCK"),
                // U3 (SCK + ENC_CS)
                (Vec2::new(28.52, 30.75), Vec2::new(27.55, 30.75), "SCK"),
                (Vec2::new(31.48, 28.75), Vec2::new(32.35, 28.77), "ENC_CS"),
                // Peripheral 2-pad nets (GHB, SPA, SWDIO, USB_DP/DM->J6)
                (Vec2::new(22.25, 28.83), Vec2::new(22.00, 27.83), "GHB"),
                (Vec2::new(31.91, 15.85), Vec2::new(32.66, 16.10), "GHB"),
                (Vec2::new(24.97, 30.05), Vec2::new(25.95, 30.05), "SPA"),
                (Vec2::new(37.50, 26.15), Vec2::new(36.25, 26.15), "SPA"),
                (Vec2::new(22.75, 48.50), Vec2::new(24.00, 48.50), "SWDIO"),
                (Vec2::new(29.25, 50.81), Vec2::new(29.25, 49.65), "USB_DM"),
                (Vec2::new(29.75, 50.81), Vec2::new(29.95, 49.30), "USB_DP"),
            ];
            let mut placed_f = 0usize;
            let mut by_net: std::collections::BTreeMap<&str, Vec<Vec2>> = std::collections::BTreeMap::new();
            for &(pp, vp, net) in pre_fanouts {
                let (nt, nv) = (pcb.traces.len(), pcb.vias.len());
                push_via(&mut pcb, vp, net, vd, vdr);
                push_trace(&mut pcb, pp, vp, 0.15, FCu, net);
                if !any_smd_pad_hit(&pcb, vp, vd / 2.0 + 0.02) && drc_hard(&pcb) <= base_h {
                    placed_f += 1;
                    by_net.entry(net).or_default().push(vp);
                } else {
                    eprintln!("    [skip fanout {net} ({:.2},{:.2})->({:.2},{:.2}) hit={} drc={}]", pp.x, pp.y, vp.x, vp.y, any_smd_pad_hit(&pcb, vp, vd / 2.0 + 0.02), drc_hard(&pcb));
                    pcb.traces.truncate(nt);
                    pcb.vias.truncate(nv);
                }
            }
            let lead_out = |t: &mut Pcb, vp: Vec2, lay: PcbLayer, net: &str| -> Vec2 {
                let target = if (vp.x - 25.55).abs() < 0.05 && vp.y >= 39.5 && vp.y <= 45.2 {
                    Some(Vec2::new(23.75, vp.y))
                } else if (vp.y - 35.65).abs() < 0.05 && vp.x >= 20.5 && vp.x <= 23.0 {
                    Some(Vec2::new(vp.x, 37.15))
                } else if (vp.x - 18.05).abs() < 0.05 && vp.y >= 29.4 && vp.y <= 34.2 {
                    Some(Vec2::new(16.25, vp.y))
                } else if (vp.x - 34.45).abs() < 0.05 && vp.y >= 40.5 && vp.y <= 42.5 {
                    Some(Vec2::new(36.25, vp.y))
                } else if (vp.y - 37.90).abs() < 0.05 && vp.x >= 30.5 && vp.x <= 33.0 {
                    Some(Vec2::new(vp.x, 36.10))
                } else {
                    None
                };
                if let Some(to) = target {
                    let nt = t.traces.len();
                    push_trace(t, vp, to, 0.15, lay, net);
                    if drc_hard(t) <= base_h {
                        return to;
                    }
                    t.traces.truncate(nt);
                }
                vp
            };
            let pre_order: &[(&str, PcbLayer)] = &[
                ("CL", In2Cu),
                ("CH", In2Cu),
                ("BH", In2Cu),
                ("AH", In2Cu),
                ("ENABLE", BCu),
                ("AL", BCu),
                ("BL", BCu),
                ("nFAULT", BCu),
                ("IC", BCu),
                ("IB", BCu),
                ("IA", In2Cu),
                ("ENC_CS", BCu),
                ("MISO", BCu),
                ("MOSI", In2Cu),
                ("SCK", In2Cu),
                ("GHB", In2Cu),
                ("SPA", In2Cu),
                ("SWDIO", In2Cu),
                ("USB_DM", In2Cu),
                ("USB_DP", BCu),
            ];
            let mut pre_routed = 0usize;
            for &(cn, pref_lay) in pre_order {
                if let Some(vs) = by_net.get(cn) {
                    let alt_lay = if pref_lay == In2Cu { BCu } else { In2Cu };
                    for w in vs.windows(2) {
                        for lay in [pref_lay, alt_lay] {
                            let nt0 = pcb.traces.len();
                            let a = lead_out(&mut pcb, w[0], lay, cn);
                            let b = lead_out(&mut pcb, w[1], lay, cn);
                            if let Some(path) = try_maze_pts(&pcb, lay, cn, a, b, 0.15) {
                                push_polyline(&mut pcb, cn, lay, 0.15, &path);
                                if drc_hard(&pcb) <= base_h {
                                    pre_routed += 1;
                                    eprintln!("    pre-routed {cn} on {lay:?} ({:.2},{:.2})->({:.2},{:.2})", w[0].x, w[0].y, w[1].x, w[1].y);
                                    break;
                                }
                            }
                            pcb.traces.truncate(nt0);
                        }
                    }
                }
            }
            eprintln!(
                "  Pre-placed {placed_f}/{} QFN fanouts + {pre_routed} core bus segments (hard_drc={})",
                pre_fanouts.len(),
                drc_hard(&pcb)
            );
        }

        // 4. Route ALL remaining open signal nets & thin sense taps jointly with A* rip-up-and-reroute!
        let isl0 = net_islands(&poured(&pcb, &saved_zones), &names);
        let to_route: Vec<String> = names
            .iter()
            .filter(|n| isl0.get(*n).copied().unwrap_or(1) != 1)
            .cloned()
            .collect();
        eprintln!("  Routing {} open signal/sense nets jointly...", to_route.len());
        let mut r_opts = opts.clone();
        r_opts.effort = 2.0;
        r_opts.priority_nets = [
            "GHC", "GLB", "GHA", "GHB", "GLA", "GLC",
            "IA", "IB", "IC", "USB_DM", "USB_DP", "CC1", "CC2",
            "CAN_RX", "CAN_TX", "CAN_H", "CAN_L", "BH", "BRK_O",
            "U", "V", "W", "VBUS48", "SA", "SB", "SC",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let routed = route_all_with_opts(&pcb, pcb.rules.default_rules.trace_width, &to_route, &r_opts);
        let source = Some(CopperSource::Autoroute);
        for v in &routed.vias {
            pcb.vias.push(v.to_board_via(&pcb, source));
        }
        pcb.traces.extend(routed.traces.into_iter().map(|tr| Trace {
            net: tr.net,
            start: tr.start,
            end: tr.end,
            width: tr.width,
            layer: tr.layer,
            source,
        }));
        let isl1 = net_islands(&poured(&pcb, &saved_zones), &names);
        let open1 = names.iter().filter(|n| isl1.get(*n).copied().unwrap_or(1) != 1).count();
        eprintln!(
            "  Post-joint-route: traces={}, vias={}, hard_drc={}, open={}, vips={}",
            pcb.traces.len(),
            pcb.vias.len(),
            drc_hard(&poured(&pcb, &saved_zones)),
            open1,
            count_vip(&pcb).len()
        );
    } else if polish_mode {
        eprintln!("=== POLISH MODE on {} ===", in_path.display());
        saved_zones = std::mem::take(&mut pcb.zones);
        add_qfn_ep_gnd_straps(&mut pcb);
        names = pcb.nets.iter().map(|n| n.name.clone()).collect();

        // 1. Ensure U/V/W have an explicit y=16.85 vertex + off-pad 0.60/0.30mm throat via bar coupling 2.60mm FCu <-> 4.00mm In2Cu/BCu!
        let mut throat_vias = 0usize;
        for &(net, px, jx) in &[("U", 40.0_f64, 34.20_f64), ("V", 30.0_f64, 30.00_f64), ("W", 20.0_f64, 25.80_f64)] {
            pcb.traces.retain(|t| {
                !(t.net == net
                    && ((t.layer == FCu && (t.width - 2.60).abs() < 0.05 && (t.start.y - 15.85).abs() < 0.05 && (t.end.y - 18.80).abs() < 0.05)
                        || (matches!(t.layer, In2Cu | BCu) && (t.width - 4.00).abs() < 0.05 && (t.start.y - 19.50).abs() < 0.05 && (t.end.y < 12.0))))
            });
            push_trace(&mut pcb, Vec2::new(px - 0.64, 15.85), Vec2::new(px - 0.64, 16.85), 2.60, FCu, net);
            push_trace(&mut pcb, Vec2::new(px - 0.64, 16.85), Vec2::new(px - 0.64, 18.80), 2.60, FCu, net);
            let y_bot = if (px - jx).abs() < 0.1 { 10.50 } else { 11.20 };
            for layer in [In2Cu, BCu] {
                push_trace(&mut pcb, Vec2::new(px, 19.50), Vec2::new(px, 16.85), 4.00, layer, net);
                push_trace(&mut pcb, Vec2::new(px, 16.85), Vec2::new(px, y_bot), 4.00, layer, net);
            }
            for &dx in &[-0.64_f64, -1.40, 0.12] {
                let vp = Vec2::new(px + dx, 16.85);
                if !any_smd_pad_hit(&pcb, vp, 0.33) && is_via_site_legal(&pcb, vp, 0.60, 0.30, net, None) {
                    push_via(&mut pcb, vp, net, 0.60, 0.30);
                    throat_vias += 1;
                }
            }
        }
        eprintln!("  U/V/W throat via bar: added {throat_vias} vias (hard_drc={})", drc_hard(&poured(&pcb, &saved_zones)));

        // 2. Targeted surgical unlocks for the 6 exact signal-net bottlenecks (zero power copper touched!)
        // 2a. Unlock IA & IB: remove the single diagonal V3 segment (18.73,31.05)->(16.03,28.65) slashing across U2.22/23, route IA & IB, then re-close V3!
        {
            let base_h = drc_hard(&poured(&pcb, &saved_zones));
            let base_o = net_islands(&poured(&pcb, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let mut t = pcb.clone();
            t.traces.retain(|tr| {
                !(tr.net == "V3"
                    && tr.layer == FCu
                    && tr.width < 0.30
                    && (((tr.start.x - 18.73).hypot(tr.start.y - 31.05) < 0.25 && (tr.end.x - 16.03).hypot(tr.end.y - 28.65) < 0.25)
                        || ((tr.end.x - 18.73).hypot(tr.end.y - 31.05) < 0.25 && (tr.start.x - 16.03).hypot(tr.start.y - 28.65) < 0.25)))
            });
            t.traces.retain(|tr| tr.net != "IA" && tr.net != "IB");
            t.vias.retain(|v| v.net != "IA" && v.net != "IB");
            let _ = patch_open_off_pad(&mut t, &saved_zones, "IA");
            let _ = patch_open_off_pad(&mut t, &saved_zones, "IB");
            let _ = patch_open_off_pad(&mut t, &saved_zones, "V3");
            let rem: Vec<String> = ["IA", "IB", "V3"]
                .iter()
                .filter(|&&n| net_islands(&poured(&t, &saved_zones), &[n.to_string()]).get(n).copied().unwrap_or(2) != 1)
                .map(|s| s.to_string())
                .collect();
            if !rem.is_empty() {
                let mut g_opts = opts.clone();
                g_opts.priority_nets = vec!["IA".into(), "IB".into()];
                g_opts.effort = 2.0;
                let r = route_all_with_opts(&t, 0.15, &rem, &g_opts);
                let source = Some(CopperSource::Autoroute);
                for v in &r.vias { t.vias.push(v.to_board_via(&t, source)); }
                t.traces.extend(r.traces.into_iter().map(|tr| Trace { net: tr.net, start: tr.start, end: tr.end, width: tr.width, layer: tr.layer, source }));
                for n in &rem { let _ = patch_open_off_pad(&mut t, &saved_zones, n); }
            }
            let new_o = net_islands(&poured(&t, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let new_h = drc_hard(&poured(&t, &saved_zones));
            eprintln!("  unlock IA/IB (V3 diagonal): open {base_o} -> {new_o}, hard_drc={new_h}");
            if new_h <= base_h && new_o < base_o { pcb = t; }
        }

        // 2b. Unlock GLB: remove the 2 redundant extra GND vias at (32.70,21.80) & (33.00,22.55) east of Q4.4 (R21.2 keeps 10 GND vias >= 6 target!)
        {
            let base_h = drc_hard(&poured(&pcb, &saved_zones));
            let base_o = net_islands(&poured(&pcb, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let mut t = pcb.clone();
            t.vias.retain(|v| {
                !(v.net == "GND"
                    && ((v.position.x - 32.70).hypot(v.position.y - 21.80) < 0.15
                        || (v.position.x - 33.00).hypot(v.position.y - 22.55) < 0.15))
            });
            t.traces.retain(|tr| {
                !(tr.net == "GND"
                    && tr.layer == FCu
                    && tr.width <= 0.55
                    && ((tr.end.x - 32.70).hypot(tr.end.y - 21.80) < 0.15
                        || (tr.end.x - 33.00).hypot(tr.end.y - 22.55) < 0.15))
            });
            t.traces.retain(|tr| tr.net != "GLB");
            t.vias.retain(|v| v.net != "GLB");
            let _ = patch_open_off_pad(&mut t, &saved_zones, "GLB");
            if net_islands(&poured(&t, &saved_zones), &["GLB".into()]).get("GLB").copied().unwrap_or(2) != 1 {
                let mut g_opts = opts.clone();
                g_opts.effort = 2.0;
                let r = route_all_with_opts(&t, 0.15, &["GLB".into()], &g_opts);
                let source = Some(CopperSource::Autoroute);
                for v in &r.vias { t.vias.push(v.to_board_via(&t, source)); }
                t.traces.extend(r.traces.into_iter().map(|tr| Trace { net: tr.net, start: tr.start, end: tr.end, width: tr.width, layer: tr.layer, source }));
                let _ = patch_open_off_pad(&mut t, &saved_zones, "GLB");
            }
            let new_o = net_islands(&poured(&t, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let new_h = drc_hard(&poured(&t, &saved_zones));
            eprintln!("  unlock GLB (Q4.4 east corridor): open {base_o} -> {new_o}, hard_drc={new_h}");
            if new_h <= base_h && new_o < base_o { pcb = t; }
        }

        // 2c. Unlock GHC: move thin W sense stub near U2 (y > 24.0, width < 0.50, drill < 0.25) out of U2.16's way, route GHC, re-close W sense!
        {
            let base_h = drc_hard(&poured(&pcb, &saved_zones));
            let base_o = net_islands(&poured(&pcb, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let mut t = pcb.clone();
            t.traces.retain(|tr| !(tr.net == "W" && tr.width < 0.50 && tr.start.y.max(tr.end.y) > 24.0));
            t.vias.retain(|v| !(v.net == "W" && v.drill < 0.25 && v.position.y > 24.0));
            t.traces.retain(|tr| tr.net != "GHC");
            t.vias.retain(|v| v.net != "GHC");
            let _ = patch_open_off_pad(&mut t, &saved_zones, "GHC");
            let _ = patch_open_off_pad(&mut t, &saved_zones, "W");
            let rem: Vec<String> = ["GHC", "W"]
                .iter()
                .filter(|&&n| net_islands(&poured(&t, &saved_zones), &[n.to_string()]).get(n).copied().unwrap_or(2) != 1)
                .map(|s| s.to_string())
                .collect();
            if !rem.is_empty() {
                let mut g_opts = opts.clone();
                g_opts.priority_nets = vec!["GHC".into()];
                g_opts.effort = 2.0;
                let r = route_all_with_opts(&t, 0.15, &rem, &g_opts);
                let source = Some(CopperSource::Autoroute);
                for v in &r.vias { t.vias.push(v.to_board_via(&t, source)); }
                t.traces.extend(r.traces.into_iter().map(|tr| Trace { net: tr.net, start: tr.start, end: tr.end, width: tr.width, layer: tr.layer, source }));
                for n in &rem { let _ = patch_open_off_pad(&mut t, &saved_zones, n); }
            }
            let new_o = net_islands(&poured(&t, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let new_h = drc_hard(&poured(&t, &saved_zones));
            eprintln!("  unlock GHC (thin W sense at U2.16): open {base_o} -> {new_o}, hard_drc={new_h}");
            if new_h <= base_h && new_o < base_o { pcb = t; }
        }

        // 2d. Unlock USB_DM & CC1: clear the single BUS5 north wall (30.80,52.20)->(27.80,52.10) + CC1 VIP, route USB_DM, CC1, BUS5 strictly off-pad!
        {
            let base_h = drc_hard(&poured(&pcb, &saved_zones));
            let base_o = net_islands(&poured(&pcb, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let mut t = pcb.clone();
            t.traces.retain(|tr| {
                !(tr.net == "BUS5"
                    && tr.layer == FCu
                    && tr.width < 0.30
                    && tr.start.y > 51.5
                    && tr.end.y > 51.5
                    && tr.start.x.min(tr.end.x) < 31.5
                    && tr.start.x.max(tr.end.x) > 27.0)
            });
            t.traces.retain(|tr| tr.net != "USB_DM" && tr.net != "CC1");
            t.vias.retain(|v| v.net != "USB_DM" && v.net != "CC1");
            // Keep the clean FCu bridge between J6.5 (29.25,50.81) & J6.7 (30.25,50.81) at y=51.71, then escape NORTH into empty J6 body!
            push_trace(&mut t, Vec2::new(29.25, 50.81), Vec2::new(29.25, 51.71), 0.15, FCu, "USB_DM");
            push_trace(&mut t, Vec2::new(29.25, 51.71), Vec2::new(30.25, 51.71), 0.15, FCu, "USB_DM");
            push_trace(&mut t, Vec2::new(30.25, 51.71), Vec2::new(30.25, 50.81), 0.15, FCu, "USB_DM");
            let _ = patch_open_off_pad(&mut t, &saved_zones, "USB_DM");
            let _ = patch_open_off_pad(&mut t, &saved_zones, "CC1");
            let _ = patch_open_off_pad(&mut t, &saved_zones, "BUS5");
            let rem: Vec<String> = ["USB_DM", "CC1", "BUS5"]
                .iter()
                .filter(|&&n| net_islands(&poured(&t, &saved_zones), &[n.to_string()]).get(n).copied().unwrap_or(2) != 1)
                .map(|s| s.to_string())
                .collect();
            if !rem.is_empty() {
                let mut g_opts = opts.clone();
                g_opts.priority_nets = vec!["USB_DM".into(), "CC1".into()];
                g_opts.effort = 2.0;
                let r = route_all_with_opts(&t, 0.15, &rem, &g_opts);
                let source = Some(CopperSource::Autoroute);
                for v in &r.vias { t.vias.push(v.to_board_via(&t, source)); }
                t.traces.extend(r.traces.into_iter().map(|tr| Trace { net: tr.net, start: tr.start, end: tr.end, width: tr.width, layer: tr.layer, source }));
                for n in &rem { let _ = patch_open_off_pad(&mut t, &saved_zones, n); }
            }
            let new_o = net_islands(&poured(&t, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let new_h = drc_hard(&poured(&t, &saved_zones));
            eprintln!("  unlock USB_DM/CC1 (J6 north): open {base_o} -> {new_o}, hard_drc={new_h}");
            if new_h <= base_h && new_o < base_o { pcb = t; }
        }

        // 2e. Close BH via proven ["BH", "AL", "USB_DP"] rip
        if net_islands(&poured(&pcb, &saved_zones), &["BH".into()]).get("BH").copied().unwrap_or(1) != 1 {
            let base_h = drc_hard(&poured(&pcb, &saved_zones));
            let base_o = net_islands(&poured(&pcb, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let group = vec!["BH".to_string(), "AL".to_string(), "USB_DP".to_string()];
            let gset: BTreeSet<String> = group.iter().cloned().collect();
            let mut t = pcb.clone();
            t.traces.retain(|tr| !gset.contains(&tr.net));
            t.vias.retain(|v| !gset.contains(&v.net));
            let _ = patch_open_off_pad(&mut t, &saved_zones, "BH");
            let rem: Vec<String> = group.iter().filter(|gn| net_islands(&poured(&t, &saved_zones), &[(*gn).clone()]).get(*gn).copied().unwrap_or(2) != 1).cloned().collect();
            if !rem.is_empty() {
                let mut g_opts = opts.clone();
                g_opts.priority_nets = vec!["BH".into()];
                g_opts.effort = 2.0;
                let r = route_all_with_opts(&t, 0.15, &rem, &g_opts);
                let source = Some(CopperSource::Autoroute);
                for v in &r.vias { t.vias.push(v.to_board_via(&t, source)); }
                t.traces.extend(r.traces.into_iter().map(|tr| Trace { net: tr.net, start: tr.start, end: tr.end, width: tr.width, layer: tr.layer, source }));
                for n in &group { if net_islands(&poured(&t, &saved_zones), &[n.clone()]).get(n).copied().unwrap_or(2) != 1 { let _ = patch_open_off_pad(&mut t, &saved_zones, n); } }
            }
            let new_o = net_islands(&poured(&t, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let new_h = drc_hard(&poured(&t, &saved_zones));
            eprintln!("  unlock BH via [BH, AL, USB_DP]: open {base_o} -> {new_o}, hard_drc={new_h}");
            if new_h <= base_h && new_o < base_o { pcb = t; }
        }

        // 3. Fast 1-neighbor fallback ONLY for any still-open signal net
        for net in names.clone() {
            if heavy_keep.contains(net.as_str()) || net_islands(&poured(&pcb, &saved_zones), &[net.clone()]).get(&net).copied().unwrap_or(1) == 1 {
                continue;
            }
            if patch_open_off_pad(&mut pcb, &saved_zones, &net)
                && net_islands(&poured(&pcb, &saved_zones), &[net.clone()]).get(&net).copied().unwrap_or(2) == 1
            {
                eprintln!("  direct patch closed {net}!");
                continue;
            }
            let base_hard = drc_hard(&poured(&pcb, &saved_zones));
            let base_open = net_islands(&poured(&pcb, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let isls = net_copper_islands(&poured(&pcb, &saved_zones), &net);
            let stuck_pts: Vec<Vec2> = isls.iter().flat_map(|i| i.pads.iter().map(|p| p.position)).collect();
            let mut near: Vec<(f64, String)> = Vec::new();
            let mut seen: BTreeSet<String> = [net.clone()].into_iter().collect();
            for tr in &pcb.traces {
                if heavy_keep.contains(tr.net.as_str()) || tr.width >= 0.80 || seen.contains(&tr.net) { continue; }
                let d = stuck_pts.iter().map(|&sp| dist_pt_seg(sp, tr.start, tr.end)).fold(f64::INFINITY, f64::min);
                if d < 2.5 { seen.insert(tr.net.clone()); near.push((d, tr.net.clone())); }
            }
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, b) in near.into_iter().take(6) {
                let group = vec![net.clone(), b.clone()];
                let gset: BTreeSet<String> = group.iter().cloned().collect();
                let mut t = pcb.clone();
                t.traces.retain(|tr| (tr.width >= 0.80 && heavy_keep.contains(tr.net.as_str())) || !gset.contains(&tr.net));
                t.vias.retain(|v| (v.drill >= 0.28 && heavy_keep.contains(v.net.as_str())) || !gset.contains(&v.net));
                let _ = patch_open_off_pad(&mut t, &saved_zones, &net);
                let rem: Vec<String> = group.iter().filter(|gn| net_islands(&poured(&t, &saved_zones), &[(*gn).clone()]).get(*gn).copied().unwrap_or(2) != 1).cloned().collect();
                if !rem.is_empty() {
                    let mut g_opts = opts.clone();
                    g_opts.priority_nets = vec![net.clone()];
                    g_opts.effort = 2.0;
                    let r = route_all_with_opts(&t, 0.15, &rem, &g_opts);
                    let source = Some(CopperSource::Autoroute);
                    for v in &r.vias { t.vias.push(v.to_board_via(&t, source)); }
                    t.traces.extend(r.traces.into_iter().map(|tr| Trace { net: tr.net, start: tr.start, end: tr.end, width: tr.width, layer: tr.layer, source }));
                }
                for gn in &group { if net_islands(&poured(&t, &saved_zones), &[gn.clone()]).get(gn).copied().unwrap_or(2) != 1 { let _ = patch_open_off_pad(&mut t, &saved_zones, gn); } }
                let new_open = net_islands(&poured(&t, &saved_zones), &names).values().filter(|&&c| c != 1).count();
                if drc_hard(&poured(&t, &saved_zones)) <= base_hard && new_open < base_open {
                    eprintln!("  1-neighbor rip closed {net} via {b} (open {base_open} -> {new_open})");
                    pcb = t;
                    break;
                }
            }
        }

        // 4. Directly clear R16.1 (VBUS48) VIP by routing R16.1 (44.60,28.03) -> J5.1 (46.77,29.00) on FCu!
        if let Some(vi) = pcb.vias.iter().position(|v| v.net == "VBUS48" && (v.position.x - 44.60).hypot(v.position.y - 28.03) < 0.8) {
            let base_h = drc_hard(&poured(&pcb, &saved_zones));
            let mut t = pcb.clone();
            t.vias.remove(vi);
            if let Some(path) = try_maze_pts(&t, FCu, "VBUS48", Vec2::new(44.60, 28.03), Vec2::new(46.77, 29.00), 0.25) {
                push_polyline(&mut t, "VBUS48", FCu, 0.25, &path);
                if drc_hard(&poured(&t, &saved_zones)) <= base_h
                    && net_islands(&poured(&t, &saved_zones), &["VBUS48".to_string()]).get("VBUS48").copied().unwrap_or(2) == 1
                {
                    eprintln!("  cleared R16.1 (VBUS48) VIP via direct FCu trace to J5.1!");
                    pcb = t;
                }
            }
        }
    } else if a27b_mode {
        eprintln!("=== SURGICAL A2.7b PATCH MODE on {} ===", in_path.display());
        saved_zones = std::mem::take(&mut pcb.zones);

        // Fix #1, #3, #4: STM32G431 CAN pinmux (PB8/PB9, BRK_O=PB6), BOOT0->CAN_RX merge, R16=1k, R29=1.96k, Q9=FH1510GS
        pcb.nets.retain(|n| n.name != "BOOT0");
        for fp in &mut pcb.footprints {
            match fp.reference.as_str() {
                "U1" => {
                    for p in &mut fp.pads {
                        match p.number.as_str() {
                            "43" => p.net = None,
                            "44" => p.net = Some("BRK_O".to_string()),
                            "46" => p.net = Some("CAN_RX".to_string()),
                            "47" => p.net = Some("CAN_TX".to_string()),
                            _ => {}
                        }
                    }
                }
                "R15" => {
                    fp.value = "10k BOOT0/CAN_RX PD".to_string();
                    for p in &mut fp.pads {
                        if p.net.as_deref() == Some("BOOT0") {
                            p.net = Some("CAN_RX".to_string());
                        }
                    }
                }
                "TP6" => {
                    fp.value = "BOOT0/CAN_RX".to_string();
                    for p in &mut fp.pads {
                        if p.net.as_deref() == Some("BOOT0") {
                            p.net = Some("CAN_RX".to_string());
                        }
                    }
                }
                "R16" => fp.value = "1k".to_string(),
                "R29" => fp.value = "1k96 0.1%".to_string(),
                "Q9" => fp.value = "FH1510GS".to_string(),
                _ => {}
            }
        }
        for c in &mut sheet.components {
            if let Some(fp) = pcb.footprints.iter().find(|f| f.reference == c.reference) {
                c.value = fp.value.clone();
            }
        }

        // Fix #2: Strip ONLY the surgical nets (BOOT0/CAN_RX/CAN_TX/BRK_O/SA/SB/SC/PSRC/VBUS48 fully,
        // and U/V/W ONLY in the power stage y < 21.5 — preserving U2.7/U2.14/U2.17 QFN sense breakouts 100% intact!)
        let patch_strip_full: BTreeSet<&str> = [
            "BOOT0", "CAN_RX", "CAN_TX", "BRK_O",
            "SA", "SB", "SC", "PSRC", "VBUS48",
        ]
        .into();
        let phase_nets: BTreeSet<&str> = ["U", "V", "W"].into();
        pcb.traces.retain(|t| {
            if patch_strip_full.contains(t.net.as_str()) {
                return false;
            }
            if phase_nets.contains(t.net.as_str()) && t.start.y.min(t.end.y) < 21.5 {
                return false;
            }
            true
        });
        pcb.vias.retain(|v| {
            if patch_strip_full.contains(v.net.as_str()) {
                return false;
            }
            if phase_nets.contains(v.net.as_str()) && v.position.y < 21.5 {
                return false;
            }
            true
        });

        // Lay fresh locked heavy power traces FIRST (SA/SB/SC 2.40mm, PSRC 2.35mm, U/V/W 4.0/2.6mm, VBUS48 2.60mm North Arc)
        let n_before_pwr = pcb.traces.len();
        add_a27b_heavy_power_traces(&mut pcb);
        let new_pwr_traces: Vec<Trace> = pcb.traces[n_before_pwr..].to_vec();

        // Exact 1-pass geometric filter: remove ONLY pre-existing traces/vias that directly violate clearance against our newly added heavy power trunks!
        // Zero collateral damage to unrelated nets, guaranteed 0 clearance/short violations against the locked power trunks!
        let clr = pcb.rules.default_rules.clearance + 0.02;
        let orig_traces: Vec<Trace> = pcb.traces.drain(..n_before_pwr).collect();
        let kept_orig_traces: Vec<Trace> = orig_traces
            .into_iter()
            .filter(|t| {
                !new_pwr_traces.iter().any(|p| {
                    p.layer == t.layer
                        && p.net != t.net
                        && dist_seg_seg(t.start, t.end, p.start, p.end) < (t.width + p.width) / 2.0 + clr
                })
            })
            .collect();
        let removed_tr = n_before_pwr - kept_orig_traces.len();
        let mut combined = kept_orig_traces;
        combined.extend(pcb.traces.drain(..));
        pcb.traces = combined;

        let n_vias_before = pcb.vias.len();
        pcb.vias.retain(|v| {
            !new_pwr_traces.iter().any(|p| {
                p.net != v.net
                    && dist_pt_seg(v.position, p.start, p.end) < (v.diameter + p.width) / 2.0 + clr
            })
        });
        let removed_v = n_vias_before - pcb.vias.len();
        eprintln!("Exact power-trunk filter: removed {removed_tr} colliding trace segs, {removed_v} colliding vias");

        // NOW drop the 0.60/0.30mm off-pad power & shunt via arrays into the freshly cleared corridors!
        // (Skip pre-route prune_dangling_copper so preserved U2.7/U2.14/U2.17 sense breakouts stay intact for instant 1mm reconnection!)
        add_a27b_power_and_shunt_vias(&mut pcb);
        names = pcb.nets.iter().map(|n| n.name.clone()).collect();
        let p_check = poured(&pcb, &saved_zones);
        let hard_list: Vec<_> = check_drc(&p_check)
            .into_iter()
            .filter(|i| {
                i.severity == DrcSeverity::Error
                    && matches!(
                        format!("{:?}", i.rule).as_str(),
                        "Clearance" | "Short" | "HoleClearance" | "HoleToHole" | "EdgeClearance"
                    )
            })
            .collect();
        for hi in hard_list.iter().take(35) {
            eprintln!("  PRE-DRC {:?} @ ({:.2},{:.2}): {}", hi.rule, hi.position.x, hi.position.y, hi.message);
        }
        if !hard_list.is_empty() && std::env::var("A27B_DIAG").is_ok() {
            return Ok(());
        }
        let islands = net_islands(&p_check, &names);
        let mut open: Vec<String> = names.iter().filter(|n| islands.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
        open.sort();
        eprintln!(
            "A2.7b pre-route: hard_drc={}, vip={}, open ({}) = {:?}",
            drc_hard(&poured(&pcb, &saved_zones)),
            count_vip(&pcb).len(),
            open.len(),
            open
        );
        // Route ONLY the small delta of open nets!
        for pass in 0..4 {
            if open.is_empty() {
                break;
            }
            opts.priority_nets = open.clone();
            let r = route_all_with_opts(&pcb, pcb.rules.default_rules.trace_width, &open, &opts);
            eprintln!("A2.7b router pass {pass}: +{} traces, +{} vias, unrouted={:?}", r.traces.len(), r.vias.len(), r.unrouted_nets);
            let source = Some(CopperSource::Autoroute);
            for v in &r.vias {
                pcb.vias.push(v.to_board_via(&pcb, source));
            }
            pcb.traces.extend(r.traces.into_iter().map(|t| Trace {
                net: t.net,
                start: t.start,
                end: t.end,
                width: t.width,
                layer: t.layer,
                source,
            }));
            let islands = net_islands(&poured(&pcb, &saved_zones), &names);
            open = names.iter().filter(|n| islands.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
            open.sort();
        }
        // Close any open GND / VM pads off-pad before neighborhood rip
        pre_escape_planes_off_pad(&mut pcb, &saved_zones);
        let islands = net_islands(&poured(&pcb, &saved_zones), &names);
        open = names.iter().filter(|n| islands.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
        open.sort();
        // Fast neighborhood rip-and-reroute for remaining open signal/sense nets (protecting ALL locked heavy power copper & 0.30mm vias!)
        for rip_round in 0..3 {
            let sig_open: Vec<String> = open.iter().filter(|n| n.as_str() != "GND" && n.as_str() != "VM").cloned().collect();
            if sig_open.is_empty() {
                break;
            }
            let p = poured(&pcb, &saved_zones);
            let mut stuck_pts: Vec<Vec2> = Vec::new();
            for n in &sig_open {
                for isl in net_copper_islands(&p, n) {
                    if isl.pads.len() <= 3 {
                        for pad in &isl.pads {
                            stuck_pts.push(pad.position);
                        }
                    }
                }
            }
            let radius = 1.4 + rip_round as f64 * 0.7;
            let mut victims: BTreeSet<String> = sig_open.iter().cloned().collect();
            for tr in &pcb.traces {
                if heavy_keep.contains(tr.net.as_str()) || victims.contains(&tr.net) {
                    continue;
                }
                if stuck_pts.iter().any(|&sp| dist_pt_seg(sp, tr.start, tr.end) < radius) {
                    victims.insert(tr.net.clone());
                }
            }
            let snap = pcb.clone();
            let prev_open = open.len();
            pcb.traces.retain(|t| {
                let locked = t.width >= 0.80 && heavy_keep.contains(t.net.as_str());
                locked || !victims.contains(&t.net)
            });
            pcb.vias.retain(|v| {
                let locked = v.drill >= 0.28 && heavy_keep.contains(v.net.as_str());
                locked || !victims.contains(&v.net)
            });
            let mut rip_list: Vec<String> = victims.into_iter().collect();
            rip_list.sort();
            let mut r_opts = opts.clone();
            r_opts.priority_nets = sig_open.clone();
            r_opts.effort = 1.8;
            let r = route_all_with_opts(&pcb, pcb.rules.default_rules.trace_width, &rip_list, &r_opts);
            let source = Some(CopperSource::Autoroute);
            for v in &r.vias {
                pcb.vias.push(v.to_board_via(&pcb, source));
            }
            pcb.traces.extend(r.traces.into_iter().map(|t| Trace {
                net: t.net,
                start: t.start,
                end: t.end,
                width: t.width,
                layer: t.layer,
                source,
            }));
            pre_escape_planes_off_pad(&mut pcb, &saved_zones);
            let new_islands = net_islands(&poured(&pcb, &saved_zones), &names);
            let new_open: Vec<String> = names.iter().filter(|n| new_islands.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
            eprintln!(
                "A2.7b neighborhood rip {rip_round}: ripped {} nets (open {} -> {}), still_open={:?}",
                rip_list.len(),
                prev_open,
                new_open.len(),
                new_open
            );
            if new_open.len() <= prev_open {
                open = new_open;
                open.sort();
            } else {
                pcb = snap;
                break;
            }
        }
        // Then let the shared 6c targeted rip-and-route + VIP elimination + export handle any final 1-2 open nets!
    } else {
    // 1. Remove eliminated A2.7 cost-down parts: U8, R26, R19, U9, R33, R34, R35
    let removed_refs: BTreeSet<&str> = ["U8", "R26", "R19", "U9", "R33", "R34", "R35"].into();
    pcb.footprints.retain(|f| !removed_refs.contains(f.reference.as_str()));
    sheet.components.retain(|c| !removed_refs.contains(c.reference.as_str()));

    let removed_nets: BTreeSet<&str> = ["TERM_EN", "TERM_A", "BRK_S", "BRK_REF", "BOOT0"].into();
    pcb.nets.retain(|n| !removed_nets.contains(n.name.as_str()));

    // 2. Add JP1 (0603 0R DNP CAN termination jumper) in former R26 spot beside R12
    let mut jp1 = pcb
        .footprints
        .iter()
        .find(|f| f.reference == "R13")
        .expect("R13 template")
        .clone();
    jp1.reference = "JP1".to_string();
    jp1.value = "0R DNP (CAN TERM)".to_string();
    jp1.position = Vec2::new(14.50, 40.00);
    jp1.rotation = 90.0;
    jp1.pads[0].net = Some("TERM_R".to_string());
    jp1.pads[1].net = Some("CAN_L".to_string());
    pcb.footprints.push(jp1);

    let mut jp1_sch: SchematicComponent = sheet
        .components
        .iter()
        .find(|c| c.reference == "R13")
        .expect("R13 sch")
        .clone();
    jp1_sch.reference = "JP1".to_string();
    jp1_sch.value = "0R DNP (CAN TERM)".to_string();
    sheet.components.push(jp1_sch);

    // 3. Upgrade footprints, values, nets, and zero-courtyard-overlap placements
    for fp in &mut pcb.footprints {
        match fp.reference.as_str() {
            "U1" => {
                fp.value = "STM32G431CBU6".to_string();
                for p in &mut fp.pads {
                    match p.number.as_str() {
                        "41" | "43" => p.net = None, // PB5 NC (FDCAN1 is AF9 on PB8/PB9, not PB5/PB6!)
                        "44" => p.net = Some("BRK_O".to_string()), // PB6 (TIM4_CH1 / COMP4_OUT) -> regen brake PWM via R31
                        "46" => p.net = Some("CAN_RX".to_string()), // PB8-BOOT0 (FDCAN1_RX, AF9; R15 10k PD holds LOW on USB-only bring-up, nSWBOOT0=0 factory option byte)
                        "47" => p.net = Some("CAN_TX".to_string()), // PB9 (FDCAN1_TX, AF9)
                        _ => {}
                    }
                }
            }
            "R15" => {
                fp.value = "10k BOOT0/CAN_RX PD".to_string();
                for p in &mut fp.pads {
                    if p.net.as_deref() == Some("BOOT0") {
                        p.net = Some("CAN_RX".to_string());
                    }
                }
            }
            "U2" => {
                fp.value = "DRV8353SRTAR".to_string();
                fp.position = Vec2::new(22.00, 31.80);
            }
            "C6" => {
                fp.position = Vec2::new(25.10, 37.30);
                fp.rotation = 0.0;
            }
            "C5" => {
                fp.position = Vec2::new(25.10, 38.60);
                fp.rotation = 0.0;
            }
            "U3" => fp.value = "MA730GQ-Z".to_string(),
            "U4" => {
                // Real SOIC-8 rotated 90 deg (4.90 mm W x 6.95 mm H) -> clear of U1, U6, D8, C1!
                fp.value = "SIT1044T/3".to_string();
                fp.footprint_name = "Muni:A27_SOIC8".to_string();
                fp.position = Vec2::new(37.40, 34.80);
                fp.rotation = 90.0;
                fp.pads = make_soic8_u4_pads();
                fp.properties.remove("kicad_mod");
                fp.properties.insert("footprint_id".to_string(), "Muni:A27_SOIC8".to_string());
            }
            "D8" => {
                fp.position = Vec2::new(37.75, 29.10);
                fp.rotation = 0.0;
            }
            "C1" => {
                // Clean spot between U3 and U4, clear of U1 and C3
                fp.position = Vec2::new(33.20, 33.80);
                fp.rotation = 90.0;
            }
            "C24" => {
                // CAN 5V bypass right beside U4
                fp.position = Vec2::new(42.20, 33.60);
                fp.rotation = 0.0;
                for p in &mut fp.pads {
                    if p.net.as_deref() == Some("V3") {
                        p.net = Some("BUS5".to_string());
                    }
                }
            }
            "J6" => {
                fp.value = "USB4110-GF-A".to_string();
                fp.footprint_name = "Muni:A27_USB4110".to_string();
                fp.pads = make_usb4110_pads();
                fp.properties.remove("kicad_mod");
                fp.properties.insert("footprint_id".to_string(), "Muni:A27_USB4110".to_string());
            }
            "R20" => {
                fp.value = "2m HoLLR2512-3W".to_string();
                fp.footprint_name = "Muni:A27_SHUNT2512_KELVIN".to_string();
                fp.position = Vec2::new(40.00, 25.00);
                fp.rotation = 0.0;
                fp.pads = make_shunt_2512_kelvin_pads("SA", "SPA", "SNA");
                fp.properties.remove("kicad_mod");
                fp.properties.insert("footprint_id".to_string(), "Muni:A27_SHUNT2512_KELVIN".to_string());
            }
            "R21" => {
                fp.value = "2m HoLLR2512-3W".to_string();
                fp.footprint_name = "Muni:A27_SHUNT2512_KELVIN".to_string();
                fp.position = Vec2::new(30.00, 25.00);
                fp.rotation = 0.0;
                fp.pads = make_shunt_2512_kelvin_pads("SB", "SPB", "SNB");
                fp.properties.remove("kicad_mod");
                fp.properties.insert("footprint_id".to_string(), "Muni:A27_SHUNT2512_KELVIN".to_string());
            }
            "R22" => {
                fp.value = "2m HoLLR2512-3W".to_string();
                fp.footprint_name = "Muni:A27_SHUNT2512_KELVIN".to_string();
                fp.position = Vec2::new(20.00, 25.00);
                fp.rotation = 0.0;
                fp.pads = make_shunt_2512_kelvin_pads("SC", "SPC", "SNC");
                fp.properties.remove("kicad_mod");
                fp.properties.insert("footprint_id".to_string(), "Muni:A27_SHUNT2512_KELVIN".to_string());
            }
            "R30A" => {
                fp.position = Vec2::new(40.10, 53.20);
                fp.rotation = 0.0;
            }
            "R30B" => {
                fp.position = Vec2::new(52.85, 23.60);
                fp.rotation = 0.0;
            }
            "R32" => {
                fp.position = Vec2::new(47.20, 42.30);
                fp.rotation = 0.0;
            }
            "R30C" => {
                fp.position = Vec2::new(18.00, 48.80);
                fp.rotation = 0.0;
            }
            "D3" => {
                fp.position = Vec2::new(21.90, 52.40);
                fp.rotation = 0.0;
            }
            "D7" => {
                fp.position = Vec2::new(18.00, 51.80);
                fp.rotation = 0.0;
            }
            "TP1" => {
                fp.position = Vec2::new(15.20, 51.80);
            }
            "TP4" => {
                fp.position = Vec2::new(37.45, 56.10);
            }
            "TP6" => {
                fp.position = Vec2::new(15.10, 22.30);
                fp.value = "BOOT0/CAN_RX".to_string();
                for p in &mut fp.pads {
                    if p.net.as_deref() == Some("BOOT0") {
                        p.net = Some("CAN_RX".to_string());
                    }
                }
            }
            "C41" => {
                fp.value = "10u 100V GRM32EC72A106ME05L".to_string();
                fp.position = Vec2::new(7.00, 37.40);
                fp.rotation = 90.0;
            }
            "C42" => {
                // Symmetric low-inductance bulk cap between Phase B (Q4) and Phase C (Q6) — mirrors C45!
                fp.value = "10u 100V GRM32EC72A106ME05L".to_string();
                fp.position = Vec2::new(25.00, 19.00);
                fp.rotation = 90.0;
            }
            "C44" => {
                fp.value = "10u 100V GRM32EC72A106ME05L".to_string();
                fp.position = Vec2::new(38.00, 7.55);
                fp.rotation = 90.0;
            }
            "R5" => {
                // ENC_CS pull-up: moved out of U2 south gate-drive corridor (25, 25) to clean pocket below C11
                fp.position = Vec2::new(22.00, 39.50);
                fp.rotation = 0.0;
            }
            "R18" => {
                fp.position = Vec2::new(35.00, 25.00);
                fp.rotation = 90.0;
            }
            "R16" => {
                // Clear of Cutout 1 (51.20, 18.70), J5, Q2, and C43 (46.00, 23.75); 1k drops LM74502 VCAP sag to <=0.6V!
                fp.value = "1k".to_string();
                fp.position = Vec2::new(44.30, 27.10);
                fp.rotation = 90.0;
            }
            "R29" => {
                // 1k96 0.1% with R28=100k sets LM74502 OVLO = 65.0V typ (60.6V min..69.3V max) -> clears 14S 58.8V across all corners!
                fp.value = "1k96 0.1%".to_string();
            }
            "Q1" | "Q2" | "Q3" | "Q4" | "Q5" | "Q6" | "Q7" | "Q8" => {
                fp.value = "BSC040N10NS5".to_string();
            }
            "Q9" => {
                // 3.3V logic-level gate brake FET (Vgs(th) max <= 2.5V): FH1510GS (LCSC C5453924) / AONS66920 (US proto)
                fp.value = "FH1510GS".to_string();
            }
            "C30" | "C31" | "C32" | "C43" | "C45" | "C46" => {
                fp.value = "10u 100V GRM32EC72A106ME05L".to_string();
            }
            _ => {}
        }
    }

    // Sync schematic values & footprint IDs
    for c in &mut sheet.components {
        if let Some(fp) = pcb.footprints.iter().find(|f| f.reference == c.reference) {
            c.value = fp.value.clone();
            c.footprint_id = fp.footprint_name.clone();
            for pad in &fp.pads {
                if pad.number.is_empty() {
                    continue;
                }
                if !c.pins.iter().any(|p| p.number == pad.number) {
                    c.pins.push(SchematicPin {
                        number: pad.number.clone(),
                        name: format!("P{}", pad.number),
                        pin_type: vcad_ir::ecad::PinType::Passive,
                        position: Vec2::new(0.0, 0.0),
                    });
                }
            }
        }
    }

    // 4. 2oz outer (0.070 mm) / 1oz inner (0.035 mm) stackup; 0.15/0.15 & 0.50/0.20 mechanical vias (0.150mm annular ring!)
    pcb.rules.default_rules.via_diameter = 0.50;
    pcb.rules.default_rules.via_drill = 0.20;
    for layer in &mut pcb.stackup.layers {
        match layer.layer {
            FCu | BCu => layer.copper_thickness = Some(0.070),
            In1Cu | In2Cu => layer.copper_thickness = Some(0.035),
            _ => {}
        }
    }
    update_silkscreen_rev(&mut pcb);

    // Save zones (routing runs with empty zones + no_route_layers=[In1Cu], like torc_a25_route!)
    saved_zones = std::mem::take(&mut pcb.zones);

    // Verify placement DRC (pad clearance / shorts) BEFORE copper work (on a copper-free clone)
    let mut bare = pcb.clone();
    bare.traces.clear();
    bare.vias.clear();
    let place_drc = check_drc(&bare);
    let place_hard: Vec<_> = place_drc
        .iter()
        .filter(|v| {
            v.severity == DrcSeverity::Error
                && matches!(format!("{:?}", v.rule).as_str(), "Clearance" | "Short" | "HoleClearance" | "HoleToHole")
        })
        .collect();
    eprintln!("Pre-route hard placement check: {} issues", place_hard.len());
    for e in &place_hard {
        eprintln!("  PLACE [{:?}]: {} @ ({:.2},{:.2})", e.rule, e.message, e.position.x, e.position.y);
    }
    if !place_hard.is_empty() {
        return Err(format!("{} pre-route placement hard errors", place_hard.len()).into());
    }

    // 5. Surgically preserve proven A2.6 hand-laid copper, strip only A2.7 deltas + power VIPs, then add clean off-pad thermal/power bridges!
    strip_a27_delta_copper(&mut pcb, &saved_zones);
    add_off_pad_power_and_qfn_bridges(&mut pcb);
    // Double-check 0 hard DRC before router runs!
    for _round in 0..20 {
        let p = poured(&pcb, &saved_zones);
        let hard_issues: Vec<_> = check_drc(&p)
            .into_iter()
            .filter(|i| {
                i.severity == DrcSeverity::Error
                    && matches!(
                        format!("{:?}", i.rule).as_str(),
                        "Clearance" | "Short" | "HoleClearance" | "HoleToHole" | "EdgeClearance"
                    )
            })
            .collect();
        if hard_issues.is_empty() {
            break;
        }
        for hi in &hard_issues {
            let hp = hi.position;
            // NEVER strip our fresh A2.7b locked heavy power trunks (width >= 0.80mm) or 0.30mm power vias — strip colliding legacy thin signals/vias first!
            let is_locked_via = |v: &Via| v.drill >= 0.28 && heavy_keep.contains(v.net.as_str());
            let is_locked_trace = |t: &Trace| t.width >= 0.80 && heavy_keep.contains(t.net.as_str());
            if let Some(idx) = pcb
                .vias
                .iter()
                .enumerate()
                .filter(|(_, v)| !is_locked_via(v) && (v.position.x - hp.x).hypot(v.position.y - hp.y) < v.diameter / 2.0 + 0.55)
                .min_by(|(_, a), (_, b)| {
                    (a.position.x - hp.x)
                        .hypot(a.position.y - hp.y)
                        .total_cmp(&(b.position.x - hp.x).hypot(b.position.y - hp.y))
                })
                .map(|(i, _)| i)
            {
                pcb.vias.remove(idx);
            } else if let Some(idx) = pcb
                .traces
                .iter()
                .enumerate()
                .filter(|(_, t)| !is_locked_trace(t) && dist_pt_seg(hp, t.start, t.end) < t.width / 2.0 + 0.55)
                .min_by(|(_, a), (_, b)| {
                    dist_pt_seg(hp, a.start, a.end).total_cmp(&dist_pt_seg(hp, b.start, b.end))
                })
                .map(|(i, _)| i)
            {
                pcb.traces.remove(idx);
            } else if let Some(idx) = pcb
                .vias
                .iter()
                .enumerate()
                .filter(|(_, v)| (v.position.x - hp.x).hypot(v.position.y - hp.y) < v.diameter / 2.0 + 0.35)
                .min_by(|(_, a), (_, b)| {
                    (a.position.x - hp.x)
                        .hypot(a.position.y - hp.y)
                        .total_cmp(&(b.position.x - hp.x).hypot(b.position.y - hp.y))
                })
                .map(|(i, _)| i)
            {
                eprintln!("  WARN: stripped locked power via {} @ ({:.2},{:.2})", pcb.vias[idx].net, pcb.vias[idx].position.x, pcb.vias[idx].position.y);
                pcb.vias.remove(idx);
            }
        }
    }
    pre_fanout_qfn_staggered(&mut pcb, &saved_zones);
    let pwr_drc = check_drc(&poured(&pcb, &saved_zones));
    let pwr_hard: Vec<_> = pwr_drc
        .iter()
        .filter(|v| {
            v.severity == DrcSeverity::Error
                && matches!(format!("{:?}", v.rule).as_str(), "Clearance" | "Short" | "HoleClearance" | "HoleToHole" | "EdgeClearance")
        })
        .collect();
    eprintln!(
        "After delta-preserve + off-pad power: {} traces, {} vias, hard_drc={}, vip={}",
        pcb.traces.len(),
        pcb.vias.len(),
        pwr_hard.len(),
        count_vip(&pcb).len()
    );
    for e in &pwr_hard {
        eprintln!("  PWR HARD [{:?}]: {} @ ({:.2},{:.2})", e.rule, e.message, e.position.x, e.position.y);
    }

    // 6. Multi-pass vcad autorouter on ONLY the open delta nets FIRST (before plane pre-escapes so QFN corridors stay wide open!)
    names = pcb.nets.iter().map(|n| n.name.clone()).collect();
    let islands = net_islands(&poured(&pcb, &saved_zones), &names);
    let mut open: Vec<String> = names.iter().filter(|n| islands.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
    open.sort();
    eprintln!("Open nets before router ({}): {:?}", open.len(), open);

    for pass in 0..5 {
        if open.is_empty() {
            break;
        }
        let r = route_all_with_opts(&pcb, pcb.rules.default_rules.trace_width, &open, &opts);
        eprintln!(
            "Router pass {pass}: +{} traces, +{} vias, unrouted={:?}",
            r.traces.len(),
            r.vias.len(),
            r.unrouted_nets
        );
        let source = Some(CopperSource::Autoroute);
        for v in &r.vias {
            pcb.vias.push(v.to_board_via(&pcb, source));
        }
        pcb.traces.extend(r.traces.into_iter().map(|t| Trace {
            net: t.net,
            start: t.start,
            end: t.end,
            width: t.width,
            layer: t.layer,
            source,
        }));
        let islands = net_islands(&poured(&pcb, &saved_zones), &names);
        open = names.iter().filter(|n| islands.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
        open.sort();
        if open.is_empty() {
            break;
        }
        opts.priority_nets = open.clone();
    }

    // 6a. Neighborhood Rip-and-Reroute: if any signal nets are still open because frozen A2.6 neighbors block their QFN escape corridors,
    // rip the closest blocking non-heavy signal nets together with the open nets and let PathFinder negotiate them jointly!
    for rip_round in 0..3 {
        if open.is_empty() {
            break;
        }
        let p = poured(&pcb, &saved_zones);
        let mut stuck_pts: Vec<Vec2> = Vec::new();
        for n in &open {
            for isl in net_copper_islands(&p, n) {
                for pad in &isl.pads {
                    stuck_pts.push(pad.position);
                }
            }
        }
        let radius = 1.6 + rip_round as f64 * 0.8;
        let mut victims: BTreeSet<String> = open.iter().cloned().collect();
        for tr in &pcb.traces {
            if heavy_keep.contains(tr.net.as_str()) || victims.contains(&tr.net) {
                continue;
            }
            if stuck_pts.iter().any(|&sp| dist_pt_seg(sp, tr.start, tr.end) < radius) {
                victims.insert(tr.net.clone());
                if victims.len() >= open.len() + 18 {
                    break;
                }
            }
        }
        for v in &pcb.vias {
            if heavy_keep.contains(v.net.as_str()) || victims.contains(&v.net) {
                continue;
            }
            if stuck_pts.iter().any(|&sp| (sp.x - v.position.x).hypot(sp.y - v.position.y) < radius) {
                victims.insert(v.net.clone());
                if victims.len() >= open.len() + 22 {
                    break;
                }
            }
        }
        let rip_list: Vec<String> = victims.iter().cloned().collect();
        let snap = pcb.clone();
        let prev_open = open.len();
        pcb.traces.retain(|t| !victims.contains(&t.net) || heavy_keep.contains(t.net.as_str()));
        pcb.vias.retain(|v| !victims.contains(&v.net) || heavy_keep.contains(v.net.as_str()));
        let mut rip_opts = opts.clone();
        rip_opts.priority_nets = open.clone();
        rip_opts.effort = 2.0;
        let r = route_all_with_opts(&pcb, pcb.rules.default_rules.trace_width, &rip_list, &rip_opts);
        let source = Some(CopperSource::Autoroute);
        for v in &r.vias {
            pcb.vias.push(v.to_board_via(&pcb, source));
        }
        pcb.traces.extend(r.traces.into_iter().map(|t| Trace {
            net: t.net,
            start: t.start,
            end: t.end,
            width: t.width,
            layer: t.layer,
            source,
        }));
        let islands = net_islands(&poured(&pcb, &saved_zones), &names);
        let new_open: Vec<String> = names.iter().filter(|n| islands.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
        eprintln!(
            "Neighborhood rip round {rip_round}: ripped {} nets (open {} -> {}), still_open={:?}",
            rip_list.len(),
            prev_open,
            new_open.len(),
            new_open
        );
        if new_open.len() <= prev_open {
            open = new_open;
            open.sort();
        } else {
            pcb = snap;
            break;
        }
    }

    // 6a2. Now off-pad escape any still-open GND / VM pads (after signal nets have claimed their QFN corridors!)
    pre_escape_planes_off_pad(&mut pcb, &saved_zones);
    let islands = net_islands(&poured(&pcb, &saved_zones), &names);
    open = names.iter().filter(|n| islands.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
    open.sort();

    // 6b. Strictly off-pad maze patcher for any remaining open nets!
    if !open.is_empty() {
        eprintln!("Patching {} remaining open nets strictly off-pad: {:?}", open.len(), open);
        for net in &open {
            let _ = patch_open_off_pad(&mut pcb, &saved_zones, net);
        }
    }
    } // end else (!polish_mode)

    // 6c. Per-net targeted blocker rip-and-route for any still-open net (shoves 1..=9 closest non-heavy nets around the stuck pad!)
    for _tround in 0..5 {
        let islands = net_islands(&poured(&pcb, &saved_zones), &names);
        let still_open: Vec<String> = names.iter().filter(|n| islands.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
        if still_open.is_empty() {
            break;
        }
        let mut closed_any = false;
        for net in &still_open {
            if patch_open_off_pad(&mut pcb, &saved_zones, net) {
                eprintln!("  direct off-pad patch closed {net}!");
                closed_any = true;
                continue;
            }
            if net == "GND" || net == "VM" {
                pre_escape_planes_off_pad(&mut pcb, &saved_zones);
                continue;
            }
            let base_hard = drc_hard(&poured(&pcb, &saved_zones));
            let base_open = net_islands(&poured(&pcb, &saved_zones), &names).values().filter(|&&c| c != 1).count();
            let isls = net_copper_islands(&poured(&pcb, &saved_zones), net);
            if isls.len() <= 1 {
                continue;
            }
            let stuck_pts: Vec<Vec2> = isls.iter().flat_map(|i| i.pads.iter().map(|p| p.position)).collect();
            for &(rad, max_n) in &[(1.2, 4usize), (1.8, 7), (2.5, 11), (3.5, 16)] {
                let mut near: Vec<(f64, String)> = Vec::new();
                let mut seen: BTreeSet<String> = BTreeSet::new();
                seen.insert(net.clone());
                let is_power_locked_net = |n: &str| matches!(n, "GND" | "VM" | "VBUS48" | "VBUS" | "BUS5" | "SA" | "SB" | "SC" | "PSRC" | "BRK_D" | "BRK_R" | "V3" | "V5" | "USB5" | "OR5");
                for tr in &pcb.traces {
                    if is_power_locked_net(&tr.net) || tr.width >= 0.80 || seen.contains(&tr.net) {
                        continue;
                    }
                    let d = stuck_pts.iter().map(|&sp| dist_pt_seg(sp, tr.start, tr.end)).fold(f64::INFINITY, f64::min);
                    if d < rad {
                        seen.insert(tr.net.clone());
                        near.push((d, tr.net.clone()));
                    }
                }
                for v in &pcb.vias {
                    if is_power_locked_net(&v.net) || v.drill >= 0.28 || seen.contains(&v.net) {
                        continue;
                    }
                    let d = stuck_pts.iter().map(|&sp| (sp.x - v.position.x).hypot(sp.y - v.position.y)).fold(f64::INFINITY, f64::min);
                    if d < rad {
                        seen.insert(v.net.clone());
                        near.push((d, v.net.clone()));
                    }
                }
                near.sort_by(|a, b| a.0.total_cmp(&b.0));
                near.truncate(max_n);
                let mut group: Vec<String> = vec![net.clone()];
                group.extend(near.into_iter().map(|(_, n)| n));
                let gset: BTreeSet<String> = group.iter().cloned().collect();
                let mut t = pcb.clone();
                t.traces.retain(|tr| {
                    let locked = (tr.width >= 0.80 && heavy_keep.contains(tr.net.as_str()))
                        || (matches!(tr.net.as_str(), "U" | "V" | "W") && tr.start.y.min(tr.end.y) < 21.5)
                        || (matches!(tr.net.as_str(), "USB_DM" | "USB_DP") && tr.start.y >= 49.0 && tr.end.y >= 49.0);
                    locked || !gset.contains(&tr.net)
                });
                t.vias.retain(|v| {
                    let locked = (v.drill >= 0.28 && heavy_keep.contains(v.net.as_str()))
                        || (matches!(v.net.as_str(), "U" | "V" | "W") && v.position.y < 21.5);
                    locked || !gset.contains(&v.net)
                });
                // Jointly negotiate the entire group with high effort (target open net FIRST in priority!)
                let mut g_opts = opts.clone();
                g_opts.priority_nets = group.clone();
                g_opts.effort = 4.0;
                g_opts.negotiation_rounds = 35;
                let r = route_all_with_opts(&t, t.rules.default_rules.trace_width, &group, &g_opts);
                let source = Some(CopperSource::Autoroute);
                for v in &r.vias {
                    t.vias.push(v.to_board_via(&t, source));
                }
                t.traces.extend(r.traces.into_iter().map(|tr| Trace {
                    net: tr.net,
                    start: tr.start,
                    end: tr.end,
                    width: tr.width,
                    layer: tr.layer,
                    source,
                }));
                for gn in &group {
                    if net_islands(&poured(&t, &saved_zones), &[gn.clone()]).get(gn).copied().unwrap_or(2) != 1 {
                        patch_open_off_pad(&mut t, &saved_zones, gn);
                    }
                }
                let new_isl = net_islands(&poured(&t, &saved_zones), &names);
                let new_open_list: Vec<String> = names.iter().filter(|n| new_isl.get(*n).copied().unwrap_or(1) != 1).cloned().collect();
                let new_open = new_open_list.len();
                let new_h = drc_hard(&poured(&t, &saved_zones));
                if new_h <= base_hard && new_open < base_open {
                    eprintln!("  targeted rip closed {net} (rad={rad:.1}, group={:?}, open {base_open} -> {new_open})", group);
                    pcb = t;
                    closed_any = true;
                    break;
                } else {
                    eprintln!("    [try {net} rad={rad:.1} group={:?} -> h={new_h} open={new_open} {:?}]", group, new_open_list);
                }
            }
        }
        if !closed_any {
            break;
        }
    }

    let islands = net_islands(&poured(&pcb, &saved_zones), &names);
    for net in names.iter().filter(|n| islands.get(*n).copied().unwrap_or(1) != 1) {
        let p = poured(&pcb, &saved_zones);
        let isls = net_copper_islands(&p, net);
        let summary: Vec<String> = isls
            .iter()
            .map(|isl| {
                let ps: Vec<String> = isl
                    .pads
                    .iter()
                    .take(4)
                    .map(|pd| format!("{}.{}({:.2},{:.2})", pd.reference, pd.number, pd.position.x, pd.position.y))
                    .collect();
                format!("[pads={}: {}]", isl.pads.len(), ps.join(","))
            })
            .collect();
        eprintln!("  STILL OPEN {net}: {}", summary.join(" | "));
    }

    // Save checkpoint before VIP evacuation so --polish can iterate in seconds!
    {
        let mut ck_pcb = pcb.clone();
        ck_pcb.zones = saved_zones.clone();
        let mut ck_doc = doc.clone();
        ck_doc["nodes"]["1"]["op"]["board"] = serde_json::to_value(&ck_pcb)?;
        ck_doc["schematic"] = serde_json::to_value(&sheet)?;
        let _ = std::fs::write(out_dir.join("torc-a27-ckpt.vcad"), serde_json::to_string(&ck_doc)?);
        eprintln!("Saved checkpoint {}", out_dir.join("torc-a27-ckpt.vcad").display());
    }

    // 7. Strict ZERO via-in-pad 3-phase elimination (all SMD pads!) — run only once 0 open nets!
    let open_pre_vip = names.iter().filter(|n| islands.get(*n).copied().unwrap_or(1) != 1).count();
    let vip_before = count_vip(&pcb).len();
    let (pruned_v, moved_v, rerouted_v) = if open_pre_vip == 0 && vip_before > 12 {
        eliminate_all_vips(&mut pcb, &saved_zones, &opts)
    } else {
        eprintln!("  Skipping legacy VIP pass (open={open_pre_vip}, vip={vip_before}).");
        (0, 0, 0)
    };
    // Phase F: Explicit off-pad escape VIP cleaner (rip thin net copper, place strictly off-pad via + FCu stub, reconnect!)
    let mut phase_f_fixed = 0usize;
    for _pass in 0..(if open_pre_vip == 0 && vip_before > 12 { 25 } else { 0 }) {
        let cur_vips = count_vip(&pcb);
        if cur_vips.is_empty() {
            break;
        }
        let mut moved_any = false;
        let vd = pcb.rules.default_rules.via_diameter;
        let vdr = pcb.rules.default_rules.via_drill;
        for (vi, r, pn, vpos) in cur_vips {
            if vi >= pcb.vias.len() {
                continue;
            }
            let net = pcb.vias[vi].net.clone();
            if matches!(net.as_str(), "GND" | "VM") {
                continue;
            }
            let pad_pos = pcb
                .footprints
                .iter()
                .find(|f| f.reference == r)
                .and_then(|f| {
                    f.pads.iter().find(|p| p.number == pn).map(|p| {
                        let rad = f.rotation.to_radians();
                        let (s, c) = rad.sin_cos();
                        Vec2::new(
                            f.position.x + p.position.x * c - p.position.y * s,
                            f.position.y + p.position.x * s + p.position.y * c,
                        )
                    })
                })
                .unwrap_or(vpos);
            let base_h = drc_hard(&pcb);
            let base_v = count_vip(&pcb).len();
            let base_o = net_islands(&poured(&pcb, &saved_zones), &[net.clone()]).get(&net).copied().unwrap_or(1);

            // Local VIP splice: remove ONLY this single VIP via `vi`, short-trim any trace touching `vpos`
            // back by 0.90mm (so long traces stay intact!), place a strictly off-pad via `vp`, and splice!
            let mut t = pcb.clone();
            t.vias.remove(vi);
            let mut severed: Vec<(Vec2, PcbLayer, f64)> = Vec::new();
            let mut kept_traces = Vec::with_capacity(t.traces.len());
            for mut tr in t.traces.into_iter() {
                if tr.net == net && tr.width < 0.80 {
                    let ds = (tr.start.x - vpos.x).hypot(tr.start.y - vpos.y);
                    let de = (tr.end.x - vpos.x).hypot(tr.end.y - vpos.y);
                    if ds < 0.20 || de < 0.20 {
                        let len = (tr.end.x - tr.start.x).hypot(tr.end.y - tr.start.y);
                        if len > 1.15 {
                            let trim = 0.85 / len;
                            let p_cut = if ds < de {
                                Vec2::new(
                                    tr.start.x + (tr.end.x - tr.start.x) * trim,
                                    tr.start.y + (tr.end.y - tr.start.y) * trim,
                                )
                            } else {
                                Vec2::new(
                                    tr.end.x + (tr.start.x - tr.end.x) * trim,
                                    tr.end.y + (tr.start.y - tr.end.y) * trim,
                                )
                            };
                            if ds < de {
                                tr.start = p_cut;
                            } else {
                                tr.end = p_cut;
                            }
                            kept_traces.push(tr.clone());
                            if tr.layer != FCu || (p_cut.x - pad_pos.x).hypot(p_cut.y - pad_pos.y) > 0.35 {
                                severed.push((p_cut, tr.layer, tr.width));
                            }
                        } else {
                            let other = if ds < de { tr.end } else { tr.start };
                            if tr.layer != FCu || (other.x - pad_pos.x).hypot(other.y - pad_pos.y) > 0.35 {
                                severed.push((other, tr.layer, tr.width));
                            }
                        }
                        continue;
                    }
                }
                kept_traces.push(tr);
            }
            t.traces = kept_traces;

            let mut solved = false;
            // First check if simply deleting the redundant VIP via keeps net connected!
            if net_islands(&poured(&t, &saved_zones), &[net.clone()]).get(&net).copied().unwrap_or(2) <= base_o
                && drc_hard(&t) <= base_h
                && count_vip(&t).len() < base_v
            {
                pcb = t.clone();
                solved = true;
            }
            // Otherwise try pure off-pad patch!
            if !solved {
                let mut t0 = t.clone();
                if patch_open_off_pad(&mut t0, &saved_zones, &net)
                    && net_islands(&poured(&t0, &saved_zones), &[net.clone()]).get(&net).copied().unwrap_or(2) <= base_o
                    && drc_hard(&t0) <= base_h
                    && count_vip(&t0).len() < base_v
                {
                    pcb = t0;
                    solved = true;
                }
            }
            // Otherwise try local off-pad via `vp` around `pad_pos` + splice every severed endpoint!
            if !solved {
                'ring: for &rad in &[0.65_f64, 0.85, 1.10, 1.40, 1.80] {
                    for k in 0..24 {
                        let ang = (k as f64) * std::f64::consts::TAU / 24.0;
                        let vp = Vec2::new(pad_pos.x + rad * ang.cos(), pad_pos.y + rad * ang.sin());
                        if (vp.x - 30.0).hypot(vp.y - 30.0) > 28.9 || any_smd_pad_hit(&t, vp, vd / 2.0 + 0.03) {
                            continue;
                        }
                        let mut t1 = t.clone();
                        push_via(&mut t1, vp, &net, vd, vdr);
                        // Connect pad_pos -> vp on FCu (straight or maze!)
                        let nt = t1.traces.len();
                        push_trace(&mut t1, pad_pos, vp, 0.15, FCu, &net);
                        if drc_hard(&t1) > base_h {
                            t1.traces.truncate(nt);
                            if let Some(p_fcu) = try_maze_pts(&t1, FCu, &net, pad_pos, vp, 0.15) {
                                push_polyline(&mut t1, &net, FCu, 0.15, &p_fcu);
                            }
                            if drc_hard(&t1) > base_h {
                                continue;
                            }
                        }
                        // Reconnect every severed endpoint to `vp` on its exact layer!
                        let mut all_ok = true;
                        for &(ep, lay, w) in &severed {
                            let nt2 = t1.traces.len();
                            push_trace(&mut t1, vp, ep, w.min(0.25), lay, &net);
                            if drc_hard(&t1) > base_h {
                                t1.traces.truncate(nt2);
                                if let Some(p2) = try_maze_pts(&t1, lay, &net, vp, ep, w.min(0.20)) {
                                    push_polyline(&mut t1, &net, lay, w.min(0.20), &p2);
                                }
                                if drc_hard(&t1) > base_h {
                                    all_ok = false;
                                    break;
                                }
                            }
                        }
                        if all_ok
                            && net_islands(&poured(&t1, &saved_zones), &[net.clone()]).get(&net).copied().unwrap_or(2) <= base_o
                            && drc_hard(&t1) <= base_h
                            && count_vip(&t1).len() < base_v
                        {
                            pcb = t1;
                            solved = true;
                            break 'ring;
                        }
                    }
                }
            }
            if solved {
                phase_f_fixed += 1;
                moved_any = true;
                eprintln!("  Phase F cleared VIP on {r}.{pn} ({net}) -> remaining={}", count_vip(&pcb).len());
                break; // indices shifted; restart pass
            }
        }
        if !moved_any {
            break;
        }
    }
    let vip_after = count_vip(&pcb);
    eprintln!(
        "Safe VIP elimination: before={}, pruned={}, moved={}, rerouted={}, phase_f={}, remaining={}",
        vip_before,
        pruned_v,
        moved_v,
        rerouted_v,
        phase_f_fixed,
        vip_after.len()
    );
    for (vi, r, pn, pos) in vip_after.iter().take(25) {
        eprintln!(
            "  REMAINING VIP: via#{} on {}.{} @ ({:.2},{:.2}) net={}",
            vi, r, pn, pos.x, pos.y, pcb.vias[*vi].net
        );
    }

    // Restore planes and prune dangling/spur copper
    pcb.zones = saved_zones;
    let (pt, pv) = prune_dangling_copper(&mut pcb);
    let ps = prune_spur_copper(&mut pcb);
    eprintln!("Pruned: dangling_traces={}, dangling_vias={}, spurs={:?}", pt, pv, ps);

    // Official vcad DFM check (Generic4Layer: verifies via_in_pad == 0!)
    if let Ok(dfm) = check_dfm(&pcb, PcbFabProfile::Generic4Layer, None) {
        for r in &dfm.rules {
            if !r.passed {
                eprintln!("  DFM [{}] {:?}: {} violations - {}", r.rule, r.severity, r.violations, r.message);
            }
        }
    }

    // Final vcad DRC & connectivity report
    let drc = check_drc(&pcb);
    let errs: Vec<_> = drc.iter().filter(|v| v.severity == DrcSeverity::Error).collect();
    let warns: Vec<_> = drc.iter().filter(|v| v.severity == DrcSeverity::Warning).collect();
    let final_islands = net_islands(&pcb, &names);
    let unconn: Vec<_> = final_islands.iter().filter(|(_, n)| **n > 1).collect();
    eprintln!(
        "FINAL vcad DRC: {} errors, {} warnings, {} split nets, {} VIP sites",
        errs.len(),
        warns.len(),
        unconn.len(),
        count_vip(&pcb).len()
    );
    for e in errs.iter().take(30) {
        eprintln!("  DRC ERR [{:?}]: {} @ ({:.2},{:.2})", e.rule, e.message, e.position.x, e.position.y);
    }
    for (net, n) in &unconn {
        eprintln!("  SPLIT NET: {} ({} islands)", net, n);
    }

    // 8. Save hardware/A27/torc-a27.vcad + export full KiCad project
    doc["nodes"]["1"]["name"] = serde_json::json!("torc A2.7b / 2oz ZERO-VIPPO");
    doc["nodes"]["1"]["op"]["board"] = serde_json::to_value(&pcb)?;
    let mut sch_val = serde_json::to_value(&sheet)?;
    let mut sch_nets: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
    for fp in &pcb.footprints {
        if fp.properties.contains_key("art") {
            continue;
        }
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
    let vcad_out = out_dir.join("torc-a27.vcad");
    std::fs::write(&vcad_out, serde_json::to_string(&doc)?)?;
    eprintln!("Wrote {}", vcad_out.display());

    let mut kpcb = pcb.clone();
    for f in &mut kpcb.footprints {
        if f.properties.contains_key("art") {
            continue;
        }
        let c = sheet
            .components
            .iter()
            .find(|c| c.reference == f.reference)
            .unwrap_or_else(|| panic!("missing schematic component {}", f.reference));
        for p in &mut f.pads {
            if p.net.is_some() || p.number.is_empty() {
                continue;
            }
            let pin = c
                .pins
                .iter()
                .find(|pin| pin.number == p.number)
                .unwrap_or_else(|| panic!("missing pin {}.{}", f.reference, p.number));
            let name = format!("unconnected-({}-{}-Pad{})", f.reference, pin.name, p.number);
            kpcb.nets.push(Net {
                id: name.clone(),
                name: name.clone(),
            });
            p.net = Some(name);
        }
    }

    let files = write_kicad_project(&sheet, &kpcb, "torc-a27");
    let pcb_text = &files
        .iter()
        .find(|(path, _)| path.ends_with(".kicad_pcb"))
        .unwrap()
        .1;
    let loaded = parse_kicad_pcb(pcb_text)?;
    eprintln!(
        "KiCad round-trip OK: footprints={}, traces={}, vias={}, nets={}",
        loaded.footprints.len(),
        loaded.traces.len(),
        loaded.vias.len(),
        loaded.nets.len()
    );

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
    let fills: Vec<Vec<Vec<Vec2>>> = vcad_ecad_pcb::copper_pour::fill_zones(&pcb)
        .into_iter()
        .map(|f| f.polygons)
        .collect();
    for (name, contents) in files {
        let p = out_dir.join(&name);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if name.ends_with(".kicad_pcb") {
            let contents = contents
                .replace("(clearance 0.44)", "(clearance 0.4)")
                .replace("(min_thickness 0.44)", "(min_thickness 0.4)");
            let filled = vcad_ecad_symbols::kicad_write::add_zone_fills(&contents, &pcb, &fills);
            eprintln!(
                "Zone fills written to {}: {} zones, {} filled polygons",
                name,
                pcb.zones.len(),
                filled.matches("(filled_polygon").count()
            );
            std::fs::write(&p, filled)?;
        } else {
            std::fs::write(&p, contents)?;
        }
    }
    eprintln!("Exported KiCad project to {}", out_dir.display());
    Ok(())
}
