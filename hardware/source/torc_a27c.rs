//! torc-a27 U1/U3 in-stock swap: STM32G431CBU6 (UFQFPN-48, 0 JLC stock) -> STM32G431CBT6
//! (LQFP-48, C529355) and MA730GQ-Z (QFN-16, 0 stock) -> MT6835GT-STD-R (TSSOP-16, C2932578).
//!
//! Reads <in>/torc-a27.vcad, swaps both footprints in place (same centers; U3 stays on the
//! motor axis at 30,30), remaps U1 pins for the LQFP-48 bond-out (PC4/PC6 don't exist on LQFP:
//! ENC_CS -> PB1 pin 17, ENABLE -> PB11 pin 25), nudges any part whose pads now collide,
//! rips only the copper the swap invalidates, re-routes the opened nets with the vcad router
//! (planes present, In1.Cu plane-only, through vias only), and exports the KiCad project to <out>.
//! Follow with clean_a27 + KiCad DRC until 0 violations.
//! Usage: a27c_swap <in_dir> <out_dir>

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use vcad_ecad_pcb::drc::{check_drc, net_copper_islands, net_islands, DrcSeverity};
use vcad_ecad_pcb::geometry::pad_world_position;
use vcad_ecad_pcb::router::auto::{route_all_with_opts, RouteOptions};
use vcad_ecad_symbols::{parse_kicad_pcb, write_kicad_project};
use vcad_ir::ecad::{
    CopperSource, Footprint, Net, Pad, PadShape, PadType, Pcb, PcbLayer, PcbLayer::*, PinType, SchematicPin, SchematicSheet,
    Keepout, Trace, Via, ViaType,
};
use vcad_ir::Vec2;

const U1C: (f64, f64) = (30.0, 42.35);

/// L1 centre: 4 x 4 mm body between Q9, R30A, C38 and R31.
const Y1C: (f64, f64) = (36.5, 48.05);
const L1C: (f64, f64) = (45.95, 49.9);

/// LQFP-48 (STM32G431CBT6, DS12589 Table 13 "LQFP48") pin -> net.
fn u1_net(pin: u32) -> Option<&'static str> {
    Some(match pin {
        1 => "V3",        // VBAT
        5 => "OSC_IN",    // PF0-OSC_IN, 25 MHz CMOS from Y1 (HSE bypass)
        7 => "NRST",      // PG10-NRST
        8 => "IA",        // PA0 ADC12_IN1
        9 => "IB",        // PA1 ADC12_IN2
        10 => "VBAT_MON", // PA2 ADC1_IN3, battery side of Q7/Q8, 1/25
        11 => "TEMP",     // PA3 ADC1_IN4
        12 => "BUS_MON",  // PA4 ADC2_IN17
        13 => "SCK",      // PA5 SPI1_SCK AF5
        14 => "MISO",     // PA6 SPI1_MISO AF5
        15 => "MOSI",     // PA7 SPI1_MOSI AF5
        16 => "IC",       // PB0 ADC1_IN15
        17 => "ENC_CS",   // PB1 GPIO (was PC4, absent on LQFP-48)
        19 => "GND",      // VSSA
        20 => "V3",       // VREF+
        21 => "V3",       // VDDA
        23 => "GND",      // VSS
        24 => "V3",       // VDD
        25 => "ENABLE",   // PB11 GPIO (was PC6, absent on LQFP-48)
        26 => "nFAULT",   // PB12 EXTI
        27 => "CL",       // PB13 TIM1_CH1N AF6
        28 => "BL",       // PB14 TIM1_CH2N AF6
        29 => "AL",       // PB15 TIM1_CH3N AF4
        30 => "CH",       // PA8 TIM1_CH1 AF6
        31 => "BH",       // PA9 TIM1_CH2 AF6
        32 => "AH",       // PA10 TIM1_CH3 AF6
        33 => "USB_DM",   // PA11 USB_DM
        34 => "USB_DP",   // PA12 USB_DP
        35 => "GND",      // VSS
        36 => "V3",       // VDD
        37 => "SWDIO",    // PA13
        38 => "SWCLK",    // PA14
        39 => "DRV_CS",   // PA15 GPIO
        43 => "BRK_O",    // PB6 TIM4_CH1 AF2
        44 => "LED",      // PB7
        45 => "CAN_RX",   // PB8-BOOT0 FDCAN1_RX AF9
        46 => "CAN_TX",   // PB9 FDCAN1_TX AF9
        47 => "GND",      // VSS
        48 => "V3",       // VDD
        _ => return None,
    })
}

/// MT6835GT TSSOP-16 pin -> net (datasheet v1.3 pin list). CAL_EN(4)/TEST(11)/TEST_EN(13)
/// have internal 250k pull-downs; ABZ/UVW/PWM outputs unused.
fn u3_net(pin: u32) -> Option<&'static str> {
    Some(match pin {
        5 => "MISO",
        6 => "MOSI",
        7 => "SCK",
        8 => "ENC_CS",
        9 => "V3",
        12 => "GND",
        _ => return None,
    })
}

fn rect_pad(num: u32, x: f64, y: f64, w: f64, h: f64, net: Option<&str>) -> Pad {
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

/// KiCad LQFP-48_7x7mm_P0.5mm lands (1.475 x 0.3 @ 4.1625), rotated 180 deg so pin 1 sits
/// where the UFQFPN's pin 1 was (east side, +y end) and every peripheral keeps its side.
fn lqfp48_pads() -> Vec<Pad> {
    (1..=48u32)
        .map(|n| {
            let side = (n - 1) / 12;
            let k = ((n - 1) % 12) as f64;
            let t = -2.75 + 0.5 * k;
            // KiCad library coords (pin 1 west/top, CCW), then rotate 180.
            let (x, y, w, h) = match side {
                0 => (-4.1625, t, 1.475, 0.3),
                1 => (t, 4.1625, 0.3, 1.475),
                2 => (4.1625, -t, 1.475, 0.3),
                _ => (-t, -4.1625, 0.3, 1.475),
            };
            rect_pad(n, -x, -y, w, h, u1_net(n))
        })
        .collect()
}

/// TSSOP-16 4.4x5 0.65 mm, turned 90 deg: pins 1-8 along the south row (SPI faces U1), 9-16 north.
/// Lands 0.4 x 1.07 at 2.30-3.37 mm from centre (MT6835 E/2 = 3.2, L 0.5-0.7: heel 0.3, toe 0.17), so
/// the north row keeps 0.15 mm to R21's Kelvin pads and the existing SNB escape via, and U2's
/// east-side signals can pass under the body.
/// Sensor centre = package centre (MT6835 DS sec. 13: X 2.5/5.0, Y 2.2/4.4) = magnet axis.
fn tssop16_pads() -> Vec<Pad> {
    (1..=16u32)
        .map(|n| {
            let (x, y) = if n <= 8 {
                (-2.275 + 0.65 * (n - 1) as f64, 2.835)
            } else {
                (2.275 - 0.65 * (n - 9) as f64, -2.835)
            };
            rect_pad(n, x, y, 0.4, 1.07, u3_net(n))
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
struct Bx {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}
impl Bx {
    fn grow(self, d: f64) -> Bx {
        Bx { x0: self.x0 - d, y0: self.y0 - d, x1: self.x1 + d, y1: self.y1 + d }
    }
    fn hit(&self, o: &Bx) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }
    fn dpt(&self, p: Vec2) -> f64 {
        let dx = (self.x0 - p.x).max(0.0).max(p.x - self.x1);
        let dy = (self.y0 - p.y).max(0.0).max(p.y - self.y1);
        dx.hypot(dy)
    }
    fn contains(&self, p: Vec2) -> bool {
        p.x >= self.x0 && p.x <= self.x1 && p.y >= self.y0 && p.y <= self.y1
    }
}

fn pad_bx(fp: &Footprint, pad: &Pad) -> Bx {
    let c = pad_world_position(fp, pad);
    let (mut hw, mut hh) = match pad.shape {
        PadShape::Rect { width, height }
        | PadShape::RoundRect { width, height, .. }
        | PadShape::Oval { width, height } => (width / 2.0, height / 2.0),
        PadShape::Circle { diameter } => (diameter / 2.0, diameter / 2.0),
        PadShape::Custom { .. } => (0.5, 0.5),
    };
    if ((fp.rotation + pad.rotation).rem_euclid(180.0) - 90.0).abs() < 1.0 {
        std::mem::swap(&mut hw, &mut hh);
    }
    Bx { x0: c.x - hw, y0: c.y - hh, x1: c.x + hw, y1: c.y + hh }
}

fn on_fcu(p: &Pad) -> bool {
    p.layers.contains(&FCu) || p.pad_type == PadType::THT
}

/// Distance from segment a-b to box (0 if crossing).
fn dseg_box(a: Vec2, b: Vec2, bx: &Bx) -> f64 {
    let n = (((b.x - a.x).hypot(b.y - a.y)) / 0.02).ceil().max(1.0) as usize;
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            bx.dpt(Vec2::new(a.x + t * (b.x - a.x), a.y + t * (b.y - a.y)))
        })
        .fold(f64::MAX, f64::min)
}

fn is_art(fp: &Footprint) -> bool {
    fp.properties.contains_key("art")
}

/// Remove FCu traces whose endpoint is free (not on a same-net pad, via, or other trace).
fn prune_dangling(pcb: &mut Pcb, nets: &BTreeSet<String>) -> usize {
    let mut removed = 0;
    loop {
        let pads: Vec<(String, Bx, bool)> = pcb
            .footprints
            .iter()
            .filter(|f| !is_art(f))
            .flat_map(|f| {
                f.pads.iter().filter_map(move |p| {
                    p.net.as_ref().map(|n| (n.clone(), pad_bx(f, p), p.pad_type == PadType::THT || p.pad_type == PadType::NPTH))
                })
            })
            .collect();
        let mut kill = BTreeSet::new();
        for (i, t) in pcb.traces.iter().enumerate() {
            for e in [t.start, t.end] {
                if !nets.contains(&t.net) {
                    continue;
                }
                let hw = t.width / 2.0;
                let on_pad = pads.iter().any(|(n, b, tht)| n == &t.net && (*tht || t.layer == FCu) && b.dpt(e) < hw);
                let on_via = pcb.vias.iter().any(|v| v.net == t.net && (v.position.x - e.x).hypot(v.position.y - e.y) < v.diameter / 2.0 + hw);
                let on_tr = pcb.traces.iter().enumerate().any(|(j, o)| {
                    j != i && o.net == t.net && o.layer == t.layer && {
                        let d = {
                            let (abx, aby) = (o.end.x - o.start.x, o.end.y - o.start.y);
                            let l2 = abx * abx + aby * aby;
                            let tt = if l2 < 1e-12 { 0.0 } else { (((e.x - o.start.x) * abx + (e.y - o.start.y) * aby) / l2).clamp(0.0, 1.0) };
                            (e.x - (o.start.x + tt * abx)).hypot(e.y - (o.start.y + tt * aby))
                        };
                        d < o.width / 2.0 + hw
                    }
                });
                if !(on_pad || on_via || on_tr) {
                    kill.insert(i);
                }
            }
        }
        // Vias with no trace attached on any layer are dead stubs (plane-only stitches included:
        // the swap only strands vias it orphaned, and the router re-stitches what it needs).
        let mut vkill = BTreeSet::new();
        for (j, v) in pcb.vias.iter().enumerate() {
            if !nets.contains(&v.net) {
                continue;
            }
            let touched = pcb.traces.iter().enumerate().any(|(i, t)| {
                !kill.contains(&i)
                    && t.net == v.net
                    && [t.start, t.end].iter().any(|e| (v.position.x - e.x).hypot(v.position.y - e.y) < (v.diameter + t.width) / 2.0)
            });
            let in_pad = pads.iter().any(|(n, b, _)| n == &v.net && b.dpt(v.position) < 1e-9);
            if !touched && !in_pad {
                vkill.insert(j);
            }
        }
        if kill.is_empty() && vkill.is_empty() {
            return removed;
        }
        removed += kill.len() + vkill.len();
        let mut i = 0;
        pcb.traces.retain(|_| {
            i += 1;
            !kill.contains(&(i - 1))
        });
        let mut j = 0;
        pcb.vias.retain(|_| {
            j += 1;
            !vkill.contains(&(j - 1))
        });
    }
}

fn hard_errors(pcb: &Pcb) -> Vec<String> {
    check_drc(pcb)
        .iter()
        .filter(|v| {
            v.severity == DrcSeverity::Error
                && matches!(format!("{:?}", v.rule).as_str(), "Clearance" | "Short" | "HoleClearance" | "HoleToHole" | "EdgeClearance")
        })
        .map(|v| format!("{:?} @ ({:.2},{:.2}): {}", v.rule, v.position.x, v.position.y, v.message))
        .collect()
}

fn via_in_pad(pcb: &Pcb) -> Vec<String> {
    pcb.vias
        .iter()
        .filter(|v| {
            pcb.footprints.iter().filter(|f| !is_art(f)).any(|f| {
                f.pads.iter().any(|p| p.pad_type == PadType::SMD && pad_bx(f, p).dpt(v.position) < 1e-9 && !(f.reference == "U2" && p.number == "41"))
            })
        })
        .map(|v| format!("{} ({:.2},{:.2})", v.net, v.position.x, v.position.y))
        .collect()
}

/// True when the island holding the pad at `p` touches a pour of `net` (a legal via can still
/// land in a pour cut-out, so "no DRC error" is not enough).
fn reaches_pour(pcb: &Pcb, net: &str, p: Vec2) -> bool {
    net_copper_islands(pcb, net)
        .iter()
        .any(|i| i.pours > 0 && i.pads.iter().any(|q| (q.position.x - p.x).hypot(q.position.y - p.y) < 1e-6))
}

fn dpt_seg(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-12 { 0.0 } else { (((p.x - a.x) * dx + (p.y - a.y) * dy) / l2).clamp(0.0, 1.0) };
    (p.x - a.x - t * dx).hypot(p.y - a.y - t * dy)
}

fn dseg_seg(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> f64 {
    let o = |p: Vec2, q: Vec2, r: Vec2| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    if o(a, b, c) * o(a, b, d) < 0.0 && o(c, d, a) * o(c, d, b) < 0.0 {
        return 0.0;
    }
    dpt_seg(a, c, d).min(dpt_seg(b, c, d)).min(dpt_seg(c, a, b)).min(dpt_seg(d, a, b))
}

/// Nets in `rippable` whose copper is closer than `clr` to `net`'s copper.
fn conflicts(pcb: &Pcb, net: &str, rippable: &BTreeSet<String>, clr: f64) -> BTreeSet<String> {
    // (start, end, width, layer; None = through via, every layer)
    let segs = |own: bool| -> Vec<(Vec2, Vec2, f64, Option<PcbLayer>, &str)> {
        let want = |n: &str| if own { n == net } else { n != net && rippable.contains(n) };
        pcb.traces
            .iter()
            .filter(|t| want(&t.net))
            .map(|t| (t.start, t.end, t.width, Some(t.layer), t.net.as_str()))
            .chain(pcb.vias.iter().filter(|v| want(&v.net)).map(|v| (v.position, v.position, v.diameter, None, v.net.as_str())))
            .collect()
    };
    let mine = segs(true);
    segs(false)
        .into_iter()
        .filter(|(c, d, w2, l2, _)| {
            mine.iter().any(|(a, b, w, l, _)| (l.is_none() || l2.is_none() || l == l2) && dseg_seg(*a, *b, *c, *d) < clr + (w + w2) / 2.0 - 1e-6)
        })
        .map(|x| x.4.to_string())
        .collect()
}

fn add_route(pcb: &mut Pcb, nets: &[String], opts: &RouteOptions) {
    add_route_w(pcb, pcb.rules.default_rules.trace_width, nets, opts)
}

fn add_route_w(pcb: &mut Pcb, width: f64, nets: &[String], opts: &RouteOptions) {
    let r = route_all_with_opts(pcb, width, nets, opts);
    let source = Some(CopperSource::Autoroute);
    let vias: Vec<Via> = r.vias.iter().map(|v| v.to_board_via(pcb, source)).collect();
    pcb.vias.extend(vias);
    pcb.traces.extend(r.traces.into_iter().map(|x| Trace { net: x.net, start: x.start, end: x.end, width: x.width, layer: x.layer, source }));
}

/// Plane copper with no pad and no pour (scraps the rip left behind) connects nothing: drop it, or it
/// counts as an open net the router can never close.
fn drop_scraps(pcb: &mut Pcb, planes: &[&str]) {
    for net in planes {
        for i in net_copper_islands(pcb, net).iter().filter(|i| i.pours == 0 && i.pads.is_empty()) {
            pcb.traces.retain(|t| t.net != *net || !i.traces.iter().any(|o| o == t));
            pcb.vias.retain(|v| v.net != *net || !i.vias.iter().any(|o| o == v));
        }
    }
}

/// Plane pads left without a path to their pour get an off-pad via + short stub (ring search
/// outward from the pad; first site that keeps hard DRC unchanged).
fn escape_planes(pcb: &mut Pcb, planes: &[&str]) {
    let vd = pcb.rules.default_rules.via_diameter;
    let vdr = pcb.rules.default_rules.via_drill;
    for net in planes {
        let islands = net_copper_islands(pcb, net);
        for isl in islands.iter().filter(|i| i.pours == 0 && !i.pads.is_empty()) {
            let p = isl.pads[0].position;
            let base = hard_errors(pcb).len();
            let mut done = false;
            'ring: for r in 4..=30 {
                let rad = r as f64 * 0.1;
                for a in 0..24 {
                    let ang = std::f64::consts::TAU * a as f64 / 24.0;
                    let c = Vec2::new(p.x + rad * ang.cos(), p.y + rad * ang.sin());
                    let in_pad = pcb
                        .footprints
                        .iter()
                        .filter(|f| !is_art(f))
                        .any(|f| f.pads.iter().any(|q| on_fcu(q) && pad_bx(f, q).dpt(c) < vd / 2.0 + 0.05));
                    if in_pad {
                        continue;
                    }
                    let mut t = pcb.clone();
                    t.traces.push(Trace { net: net.to_string(), start: p, end: c, width: 0.25, layer: FCu, source: Some(CopperSource::Manual) });
                    t.vias.push(Via {
                        position: c,
                        diameter: vd,
                        drill: vdr,
                        start_layer: FCu,
                        end_layer: BCu,
                        net: net.to_string(),
                        via_type: Some(ViaType::Through),
                        source: Some(CopperSource::Manual),
                    });
                    if hard_errors(&t).len() <= base && reaches_pour(&t, net, p) {
                        *pcb = t;
                        done = true;
                        break 'ring;
                    }
                }
            }
            let ip = &isl.pads[0];
            eprintln!("  plane escape {net} {}.{} ({:.2},{:.2}): {}", ip.reference, ip.number, p.x, p.y, if done { "ok" } else { "FAILED" });
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let in_dir = PathBuf::from(args.get(1).map(|s| s.as_str()).unwrap_or("hardware/A27"));
    let out_dir = PathBuf::from(args.get(2).map(|s| s.as_str()).unwrap_or("/tmp/a27c-out"));
    std::fs::create_dir_all(&out_dir)?;

    let raw = std::fs::read_to_string(in_dir.join("torc-a27.vcad"))?;
    let mut doc: Value = serde_json::from_str(&raw)?;
    let mut pcb: Pcb = serde_json::from_value(doc["nodes"]["1"]["op"]["board"].take())?;
    let mut sheet: SchematicSheet = serde_json::from_value(doc["schematic"].take())?;
    let clr = pcb.rules.default_rules.clearance;

    // 1. Swap footprints (centres unchanged), remembering old FCu pad boxes for rip-up.
    let mut old_boxes: Vec<(String, Bx)> = vec![];
    let mut changed: BTreeSet<String> = BTreeSet::new();
    for fp in pcb.footprints.iter_mut() {
        let (name, value, pads) = match fp.reference.as_str() {
            "U1" => ("Muni:A27_LQFP48", "STM32G431CBT6", lqfp48_pads()),
            "U3" => ("Muni:A27_TSSOP16", "MT6835GT-STD-R", tssop16_pads()),
            _ => continue,
        };
        for p in fp.pads.iter().filter(|p| on_fcu(p)) {
            old_boxes.push((p.net.clone().unwrap_or_default(), pad_bx(fp, p)));
        }
        fp.footprint_name = name.to_string();
        fp.value = value.to_string();
        fp.pads = pads;
        fp.properties.remove("kicad_mod");
        fp.properties.insert("footprint_id".to_string(), name.to_string());
        changed.insert(fp.reference.clone());
        let n = fp.pads.len();
        let c = sheet.components.iter_mut().find(|c| c.reference == fp.reference).expect("sch comp");
        c.value = value.to_string();
        c.footprint_id = name.to_string();
        let proto = c.pins[0].clone();
        c.pins = (1..=n)
            .map(|i| SchematicPin { number: i.to_string(), name: format!("P{i}"), pin_type: PinType::Passive, ..proto.clone() })
            .collect();
    }
    assert_eq!(changed.len(), 2);
    // L1 -> FNR4030S100MT (Isat 1.95 A rated / 2.40 typ vs LMR51606 peak limit 1.4 A max). Land from
    // the CJIANG datasheet: gap 1.9, pads 1.1 x 3.7. Moved (+0.45, +0.35) mm to clear Q9, R30A and C38.
    {
        let fp = pcb.footprints.iter_mut().find(|f| f.reference == "L1").unwrap();
        for p in fp.pads.iter().filter(|p| on_fcu(p)) {
            old_boxes.push((p.net.clone().unwrap_or_default(), pad_bx(fp, p)));
        }
        fp.position = Vec2::new(L1C.0, L1C.1);
        fp.footprint_name = "Muni:A27_FNR4030".into();
        fp.value = "FNR4030S100MT".into();
        fp.properties.remove("kicad_mod");
        fp.properties.insert("footprint_id".into(), "Muni:A27_FNR4030".into());
        fp.pads = fp.pads.iter().enumerate().map(|(i, p)| rect_pad(i as u32 + 1, [-1.5, 1.5][i], 0.0, 1.1, 3.7, p.net.as_deref())).collect();
        changed.insert("L1".into());
        let c = sheet.components.iter_mut().find(|c| c.reference == "L1").unwrap();
        c.value = "FNR4030S100MT".into();
        c.footprint_id = "Muni:A27_FNR4030".into();
    }
    // New parts (firmware review 2026-12-22). Y1: FDCAN needs HSE, HSI16 drifts -2/+1.5 %.
    // R37-R39/C48: battery-side sense. 60 V -> 2.4 V, 100 V -> 4.0 V (PA2 abs max, powered or not);
    // C48 with 9.6 k gives ~1 ms, which swallows hot-plug ringing.
    let mut fresh: BTreeSet<String> = BTreeSet::new();
    for n in ["OSC_IN", "VBAT_MID", "VBAT_MON", "BRK_B"] {
        pcb.nets.push(Net { id: n.into(), name: n.into() });
    }
    // U9: Q9 (FH1510GS) has no RDS(on) limit below VGS 4.5 V, so a 3.3 V pin cannot drive it in spec.
    // A 5 V TTL-input buffer on BUS5 (4.91 V min: Vfb 0.788, 1 % R23/R24) gives >= 4.81 V at the gate.
    // Pin 1 is OE (low = on); a 74AHCT1G32 has the same pinout with a second input there.
    {
        let mut f = pcb.footprints.iter().find(|f| f.reference == "U5").unwrap().clone();
        f.reference = "U9".into();
        f.value = "SN74AHCT1G125DBVR".into();
        f.position = Vec2::new(45.3, 40.4);
        f.rotation = 0.0;
        for p in f.pads.iter_mut() {
            p.net = Some(match p.number.as_str() { "1" | "3" => "GND", "2" => "BRK_O", "4" => "BRK_B", _ => "BUS5" }.into());
        }
        pcb.footprints.push(f);
        let mut c = sheet.components.iter().find(|c| c.reference == "U5").unwrap().clone();
        c.reference = "U9".into();
        c.value = "SN74AHCT1G125DBVR".into();
        c.position = Vec2::new(c.position.x + 400.0, c.position.y - 40.0);
        sheet.components.push(c);
        fresh.insert("U9".into());
        let r31 = pcb.footprints.iter_mut().find(|f| f.reference == "R31").unwrap();
        r31.pads.iter_mut().find(|p| p.number == "1").unwrap().net = Some("BRK_B".into());
    }
    for (r, donor, value, n1, n2, x, y) in [
        ("C49", "C14", "100n 50V", "BUS5", "GND", 47.6, 39.8),
        ("R40", "R32", "100k", "BRK_O", "GND", 43.4, 41.8),
        ("C47", "C14", "100n 50V", "V3", "GND", 36.65, 44.6),
        ("R37", "R7", "120k 0.1%", "VBUS48", "VBAT_MID", 42.4, 36.3),
        ("R38", "R7", "120k 0.1%", "VBAT_MID", "VBAT_MON", 36.9, 39.1),
        ("R39", "R7", "10k 0.1%", "VBAT_MON", "GND", 36.9, 40.4),
        ("C48", "C14", "100n 50V", "VBAT_MON", "GND", 38.3, 40.2),
    ] {
        let mut f = pcb.footprints.iter().find(|f| f.reference == donor).unwrap().clone();
        f.reference = r.into();
        f.value = value.into();
        f.position = Vec2::new(x, y);
        for p in f.pads.iter_mut() {
            p.net = Some(if p.number == "1" { n1 } else { n2 }.into());
        }
        pcb.footprints.push(f);
        let mut c = sheet.components.iter().find(|c| c.reference == donor).unwrap().clone();
        c.reference = r.into();
        c.value = value.into();
        c.position = Vec2::new(c.position.x + 400.0, c.position.y + 10.0 * fresh.len() as f64);
        sheet.components.push(c);
        fresh.insert(r.into());
    }
    {
        // SCTF SX3M 3225: land 2.2 x 1.75 pitch, pads 1.2 x 0.95; 1 OE (high), 2 GND, 3 OUT, 4 VDD.
        let mut f = pcb.footprints.iter().find(|f| f.reference == "C14").unwrap().clone();
        f.reference = "Y1".into();
        f.value = "SX3M25.000B10G40TNN".into();
        f.footprint_name = "Muni:A27_OSC3225".into();
        f.properties.remove("kicad_mod");
        f.properties.insert("footprint_id".into(), "Muni:A27_OSC3225".into());
        f.position = Vec2::new(Y1C.0, Y1C.1);
        f.rotation = 0.0;
        f.pads = [(-1.1, 0.875, "V3"), (1.1, 0.875, "GND"), (1.1, -0.875, "OSC_IN"), (-1.1, -0.875, "V3")]
            .iter().enumerate().map(|(i, (x, y, n))| rect_pad(i as u32 + 1, *x, *y, 1.2, 0.95, Some(n))).collect();
        pcb.footprints.push(f);
        let mut c = sheet.components.iter().find(|c| c.reference == "C14").unwrap().clone();
        c.reference = "Y1".into();
        c.value = "SX3M25.000B10G40TNN".into();
        c.footprint_id = "Muni:A27_OSC3225".into();
        c.position = Vec2::new(c.position.x + 400.0, c.position.y - 20.0);
        let proto = c.pins[0].clone();
        c.pins = (1..=4).map(|i| SchematicPin { number: i.to_string(), name: format!("P{i}"), pin_type: PinType::Passive, ..proto.clone() }).collect();
        sheet.components.push(c);
        changed.insert("Y1".into());
    }
    // Same-footprint value changes from the blind BOM review (U4 +-58V CAN, D6 VIH 0.5*VDD).
    for (r, v) in [("U4", "TJA1051T/3/1J"), ("D6", "XL-1515RGBC-WS2812B"), ("R6", "120k 0.1%"), ("R7", "120k 0.1%"), ("R8", "10k 0.1%"), ("R31", "330R")] {
        pcb.footprints.iter_mut().find(|f| f.reference == r).unwrap().value = v.to_string();
        sheet.components.iter_mut().find(|c| c.reference == r).unwrap().value = v.to_string();
    }

    // 2. Nudge any other part whose pads now sit within 0.25 mm of a swapped part's pads.
    let margin = 0.2;
    // Package bodies: LQFP-48 7x7, TSSOP-16 4.4 (x) x 5.0 (y). Nothing else may sit under them.
    let bodies = [
        Bx { x0: U1C.0 - 3.5, y0: U1C.1 - 3.5, x1: U1C.0 + 3.5, y1: U1C.1 + 3.5 },
        Bx { x0: 30.0 - 2.5, y0: 30.0 - 2.2, x1: 30.0 + 2.5, y1: 30.0 + 2.2 },
        Bx { x0: L1C.0 - 2.1, y0: L1C.1 - 2.1, x1: L1C.0 + 2.1, y1: L1C.1 + 2.1 },
        Bx { x0: Y1C.0 - 1.65, y0: Y1C.1 - 1.3, x1: Y1C.0 + 1.65, y1: Y1C.1 + 1.3 },
    ];
    let fixed: Vec<Bx> = pcb
        .footprints
        .iter()
        .filter(|f| changed.contains(&f.reference))
        .flat_map(|f| f.pads.iter().map(move |p| pad_bx(f, p)))
        .chain(bodies)
        .collect();
    let wide: Vec<(Vec2, Vec2, f64, String)> =
        pcb.traces.iter().filter(|t| t.width >= 0.4 && t.layer == FCu).map(|t| (t.start, t.end, t.width, t.net.clone())).collect();
    // Thin copper a nudge would cut (vias, FCu traces < 0.4): each hit costs 0.7 mm, so a part
    // slides a little further rather than forcing a rip of an existing route.
    let thin: Vec<(Vec2, Vec2, f64, String)> = pcb
        .traces
        .iter()
        .filter(|t| t.layer == FCu && t.width < 0.4)
        .map(|t| (t.start, t.end, t.width, t.net.clone()))
        .chain(pcb.vias.iter().map(|v| (v.position, v.position, v.diameter, v.net.clone())))
        .collect();
    // GND/VM pads over the encoder's plane void cannot reach their plane with a local via.
    let void: Vec<Vec2> = pcb.zones.iter().find(|z| z.layer == In2Cu).and_then(|z| z.holes.first().cloned()).expect("encoder void");
    let over_void = |p: Vec2| {
        let n = void.len();
        let inside = (0..n).filter(|&i| {
            let (a, b) = (void[i], void[(i + 1) % n]);
            (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y)
        }).count() % 2 == 1;
        inside || (0..n).any(|i| dpt_seg(p, void[i], void[(i + 1) % n]) < 0.3)
    };
    // C4 decouples U2 VM (pins 3-4 at 25, 32.5) and has to leave the U3 body and the void: search from
    // the nearest spot with plane under it, not from its old one.
    if let Some(f) = pcb.footprints.iter_mut().find(|f| f.reference == "C4") {
        old_boxes.extend(f.pads.iter().map(|p| (p.net.clone().unwrap_or_default(), pad_bx(f, p))));
        f.position = Vec2::new(28.0, 36.2);
        fresh.insert("C4".into());
    }
    let mut moves: Vec<(String, Vec2, Vec2, f64, f64)> = vec![];
    for k in 0..pcb.footprints.len() {
        let fp = &pcb.footprints[k];
        if is_art(fp) || changed.contains(&fp.reference) {
            continue;
        }
        let collides = |f: &Footprint| f.pads.iter().any(|p| fixed.iter().any(|b| b.grow(margin).hit(&pad_bx(f, p))));
        if !collides(fp) && !fresh.contains(&fp.reference) {
            continue;
        }
        // Power-stage parts never move: their copper is the A2.6 hand-laid stage.
        let r = fp.reference.as_str();
        if ["R20", "R21", "R22", "U2", "J1", "J4", "J5", "J6"].contains(&r) || r.starts_with('Q') {
            if fp.pads.iter().any(|p| fixed.iter().any(|b| b.grow(clr).hit(&pad_bx(fp, p)))) {
                panic!("{r} is pinned but now violates clearance to U1/U3");
            }
            continue;
        }
        let others: Vec<Bx> = pcb
            .footprints
            .iter()
            .enumerate()
            .filter(|(i, f)| *i != k && !is_art(f))
            .flat_map(|(_, f)| f.pads.iter().map(move |p| pad_bx(f, p)))
            .chain(bodies)
            .collect();
        // Smallest move (90-deg turn costs 0.4 mm) that clears every other pad by `margin`.
        let mut best: Option<(f64, Vec2, f64)> = None;
        for drot in [0.0, 90.0] {
            for r in 0..=160 {
                let rad = r as f64 * 0.05;
                let base_cost = rad + if drot > 0.0 { 0.4 } else { 0.0 };
                if best.map_or(false, |b| base_cost >= b.0) {
                    break;
                }
                for a in 0..32 {
                    let ang = std::f64::consts::TAU * a as f64 / 32.0;
                    let mut t = fp.clone();
                    t.rotation = (fp.rotation + drot).rem_euclid(360.0);
                    t.position = Vec2::new(fp.position.x + rad * ang.cos(), fp.position.y + rad * ang.sin());
                    if t.pads.iter().all(|p| {
                        let b0 = pad_bx(&t, p);
                        let b = b0.grow(margin);
                        !others.iter().any(|o| b.hit(o))
                            && !wide.iter().any(|(a, z, w, n)| p.net.as_deref() != Some(n.as_str()) && dseg_box(*a, *z, &b0) < margin + w / 2.0)
                    }) {
                        let hits: usize = t
                            .pads
                            .iter()
                            .filter(|p| on_fcu(p))
                            .map(|p| {
                                let b0 = pad_bx(&t, p);
                                thin.iter().filter(|(a, z, w, n)| p.net.as_deref() != Some(n.as_str()) && dseg_box(*a, *z, &b0) < clr + w / 2.0).count()
                            })
                            .sum();
                        let stranded = t.pads.iter().filter(|p| matches!(p.net.as_deref(), Some("GND" | "VM")) && over_void(pad_world_position(&t, p))).count();
                        let cost = base_cost + 0.7 * hits as f64 + 1.5 * stranded as f64;
                        if best.map_or(true, |b| cost < b.0) {
                            best = Some((cost, t.position, t.rotation));
                        }
                    }
                    if r == 0 {
                        break;
                    }
                }
            }
        }
        let (_, np, nrot) = best.unwrap_or_else(|| panic!("no legal nudge for {}", fp.reference));
        let fp = &mut pcb.footprints[k];
        for p in fp.pads.iter().filter(|p| on_fcu(p)) {
            old_boxes.push((p.net.clone().unwrap_or_default(), pad_bx(fp, p)));
        }
        moves.push((fp.reference.clone(), fp.position, np, fp.rotation, nrot));
        fp.position = np;
        fp.rotation = nrot;
        changed.insert(fp.reference.clone());
    }
    {
        let u9 = pcb.footprints.iter().find(|f| f.reference == "U9").unwrap();
        let (hx, hy) = if (u9.rotation.rem_euclid(180.0) - 90.0).abs() < 1.0 { (1.45, 0.8) } else { (0.8, 1.45) };
        let body = Bx { x0: u9.position.x - hx, y0: u9.position.y - hy, x1: u9.position.x + hx, y1: u9.position.y + hy };
        if let Some(f) = pcb.footprints.iter().find(|f| f.reference != "U9" && !is_art(f) && f.pads.iter().any(|p| on_fcu(p) && pad_bx(f, p).hit(&body))) {
            panic!("{} sits under U9", f.reference);
        }
    }
    for (r, a, b, ra, rb) in &moves {
        eprintln!("nudged {r}: ({:.2},{:.2}) r{ra} -> ({:.2},{:.2}) r{rb}", a.x, a.y, b.x, b.y);
    }

    // 3. Rip copper the swap invalidated. U1/U3 signal nets go whole (every layer) so the
    //    router gets clean corridors; power/plane nets (V3, GND) are only ripped locally.
    let vip_before = via_in_pad(&pcb);
    let full_rip: BTreeSet<String> = pcb
        .footprints
        .iter()
        .filter(|f| f.reference == "U1" || f.reference == "U3")
        .flat_map(|f| f.pads.iter().filter_map(|p| p.net.clone()))
        .filter(|n| n != "GND" && n != "V3")
        .collect();
    pcb.traces.retain(|t| !full_rip.contains(&t.net));
    pcb.vias.retain(|v| !full_rip.contains(&v.net));
    eprintln!("full-net rip: {:?}", full_rip);
    let new_pads: Vec<(Option<String>, Bx)> = pcb
        .footprints
        .iter()
        .filter(|f| changed.contains(&f.reference))
        .flat_map(|f| f.pads.iter().map(move |p| (p.net.clone(), pad_bx(f, p))))
        .collect();
    // Old U1 body (EP + its stitching): nothing belongs on FCu under the LQFP now. Under U3's body
    // traces may pass between the pin rows, so only pad-clearance rules apply there.
    let u1_body = Bx { x0: U1C.0 - 3.3, y0: U1C.1 - 3.3, x1: U1C.0 + 3.3, y1: U1C.1 + 3.3 };
    let (t0, v0) = (pcb.traces.len(), pcb.vias.len());
    let mut touched: BTreeSet<String> = BTreeSet::new();
    let keep: Vec<bool> = pcb.traces.iter().map(|t| {
        if t.layer == FCu {
            if old_boxes.iter().any(|(_, b)| b.grow(0.01).contains(t.start) || b.grow(0.01).contains(t.end)) {
                return false;
            }
            if dseg_box(t.start, t.end, &u1_body) < 1e-9 {
                return false;
            }
            if new_pads.iter().any(|(n, b)| n.as_deref() != Some(t.net.as_str()) && dseg_box(t.start, t.end, b) < clr + t.width / 2.0) {
                return false;
            }
        }
        true
    }).collect();
    for (t, k) in pcb.traces.iter().zip(&keep) {
        if !k {
            if t.width >= 0.4 {
                eprintln!("  rip wide {} w={} {:?} ({:.2},{:.2})->({:.2},{:.2})", t.net, t.width, t.layer, t.start.x, t.start.y, t.end.x, t.end.y);
            }
            touched.insert(t.net.clone());
        }
    }
    let mut it = keep.iter();
    pcb.traces.retain(|_| *it.next().unwrap());
    let vkeep: Vec<bool> = pcb.vias.iter().map(|v| {
        let r = v.diameter / 2.0;
        !(u1_body.dpt(v.position) < 1e-9 || new_pads.iter().any(|(_, b)| b.dpt(v.position) < clr + r))
    }).collect();
    for (v, k) in pcb.vias.iter().zip(&vkeep) {
        if !k {
            touched.insert(v.net.clone());
        }
    }
    let mut iv = vkeep.iter();
    pcb.vias.retain(|_| *iv.next().unwrap());
    // Brake drain is re-laid at 0.4 mm below (it was 0.15 mm signal track end to end).
    pcb.traces.retain(|t| t.net != "BRK_D");
    pcb.vias.retain(|v| v.net != "BRK_D");
    eprintln!("nets touched by rip: {:?}", touched);
    let pruned = prune_dangling(&mut pcb, &touched);
    eprintln!(
        "ripped {} traces + {} vias, pruned {} dangling -> traces={}, vias={}",
        t0 - pcb.traces.len() - 0,
        v0 - pcb.vias.len(),
        pruned,
        pcb.traces.len(),
        pcb.vias.len()
    );

    // 4. Re-route every net that is now split (planes present; In1.Cu plane-only, through vias).
    let names: Vec<String> = pcb.nets.iter().map(|n| n.name.clone()).collect();
    let open_nets = |p: &Pcb| -> Vec<String> {
        let isl = net_islands(p, &names);
        let mut v: Vec<String> = names.iter().filter(|n| isl.get(*n).copied().unwrap_or(1) > 1).cloned().collect();
        v.sort();
        v
    };
    let pre_hard = hard_errors(&pcb);
    eprintln!("pre-route hard DRC: {}", pre_hard.len());
    for e in pre_hard.iter().take(20) {
        eprintln!("  {e}");
    }
    let mut open = open_nets(&pcb);
    eprintln!("open before route ({}): {:?}", open.len(), open);
    let mut opts = RouteOptions {
        through_vias_only: true,
        microvia: None,
        effort: 2.0,
        no_route_layers: vec![In1Cu],
        use_push_shove: true,
        prestitch_planes: false,
        prune_dangling_copper: true,
        ..Default::default()
    };
    opts.pour_policy.enabled = false;
    let planes = ["GND", "VM"];
    // LQFP VSS/VSSA pins: short inward stub + via under the (now empty) package body, before
    // signals claim the perimeter. Same treatment ST's reference layouts use.
    let u1 = pcb.footprints.iter().find(|f| f.reference == "U1").unwrap().clone();
    let vd = pcb.rules.default_rules.via_diameter;
    let vdr = pcb.rules.default_rules.via_drill;
    for p in u1.pads.iter().filter(|p| p.net.as_deref() == Some("GND")) {
        let pp = pad_world_position(&u1, p);
        let (dx, dy) = (U1C.0 - pp.x, U1C.1 - pp.y);
        let (ux, uy) = if dx.abs() > dy.abs() { (dx.signum(), 0.0) } else { (0.0, dy.signum()) };
        let base = hard_errors(&pcb).len();
        let mut ok = false;
        'site: for inward in [1.45, 1.7, 1.95, 2.2] {
            for lat in [0.0, 0.5, -0.5, 1.0, -1.0] {
                let c = Vec2::new(pp.x + ux * inward + uy.abs() * lat, pp.y + uy * inward + ux.abs() * lat);
                let mut t = pcb.clone();
                t.traces.push(Trace { net: "GND".into(), start: pp, end: Vec2::new(pp.x + ux * inward, pp.y + uy * inward), width: 0.25, layer: FCu, source: Some(CopperSource::Manual) });
                if lat != 0.0 {
                    t.traces.push(Trace { net: "GND".into(), start: Vec2::new(pp.x + ux * inward, pp.y + uy * inward), end: c, width: 0.25, layer: FCu, source: Some(CopperSource::Manual) });
                }
                t.vias.push(Via { position: c, diameter: vd, drill: vdr, start_layer: FCu, end_layer: BCu, net: "GND".into(), via_type: Some(ViaType::Through), source: Some(CopperSource::Manual) });
                if hard_errors(&t).len() <= base {
                    pcb = t;
                    ok = true;
                    break 'site;
                }
            }
        }
        eprintln!("  U1.{} GND under-body via: {}", p.number, if ok { "ok" } else { "FAILED" });
    }
    // U3.12 sits over the 5 mm plane void under the encoder (both planes), so a via beside it hits
    // no copper. Take it north to the existing GND via at (31.00, 25.98), just outside the void.
    for (a, b) in [((30.325, 27.165), (30.325, 26.35)), ((30.325, 26.35), (31.0, 25.98))] {
        pcb.traces.push(Trace { net: "GND".into(), start: Vec2::new(a.0, a.1), end: Vec2::new(b.0, b.1), width: 0.2, layer: FCu, source: Some(CopperSource::Manual) });
    }
    eprintln!("U3.12 GND strap: hard DRC={}, reaches plane={}", hard_errors(&pcb).len(), reaches_pour(&pcb, "GND", Vec2::new(30.325, 27.165)));
    escape_planes(&mut pcb, &planes);
    drop_scraps(&mut pcb, &planes);
    open = open_nets(&pcb);
    // Zero via-in-pad (A27 rule): every SMD land is a no-via keepout while the router runs.
    // Q7 drain to the 2.4 mm VBUS48 trunks: the old board used one 0.15 mm track and one via for the
    // whole battery current. A 1.15 mm strap between C43's pads picks up all three trunk vias.
    pcb.traces.push(Trace { net: "VBUS48".into(), start: Vec2::new(45.97, 21.3), end: Vec2::new(45.97, 23.95), width: 1.15, layer: FCu, source: Some(CopperSource::Manual) });
    for e in hard_errors(&pcb) {
        eprintln!("  base hard: {e}");
    }
    let plane_report = |p: &Pcb, tag: &str| {
        for net in planes {
            for i in net_copper_islands(p, net).iter().filter(|i| i.pours == 0 || i.pads.is_empty()) {
                let at = i.pads.first().map(|q| format!("{}.{} ({:.2},{:.2})", q.reference, q.number, q.position.x, q.position.y)).or(i.vias.first().map(|v| format!("via ({:.2},{:.2})", v.position.x, v.position.y))).unwrap_or("copper only".into());
                eprintln!("  {tag} {net} island: pours={} pads={} at {at}", i.pours, i.pads.len());
            }
        }
    };
    plane_report(&pcb, "base");
    let saved_keepouts = pcb.keepouts.clone();
    let pad_keepouts: Vec<Keepout> = pcb
        .footprints
        .iter()
        .filter(|f| !is_art(f))
        .flat_map(|f| f.pads.iter().filter(|p| p.pad_type == PadType::SMD).map(move |p| pad_bx(f, p)))
        .map(|b| Keepout {
            outline: vec![Vec2::new(b.x0, b.y0), Vec2::new(b.x1, b.y0), Vec2::new(b.x1, b.y1), Vec2::new(b.x0, b.y1)],
            layers: vec![FCu],
            no_tracks: false,
            no_vias: true,
            no_pour: false,
            no_components: false,
        })
        .collect();
    pcb.keepouts.extend(pad_keepouts);
    // Brake path first, while the board is emptiest: BRK_D at 0.4 mm (outer layers if possible), and a
    // 0.5 mm stub + via from each R30 VM land to the plane.
    for layers in [vec![In1Cu, In2Cu], vec![In1Cu]] {
        let mut t = pcb.clone();
        let o = RouteOptions { no_route_layers: layers.clone(), ..opts.clone() };
        add_route_w(&mut t, 0.4, &["BRK_D".to_string()], &o);
        let isl = net_copper_islands(&t, "BRK_D").iter().filter(|i| !i.pads.is_empty()).count();
        let min = t.traces.iter().filter(|x| x.net == "BRK_D").map(|x| x.width).fold(f64::MAX, f64::min);
        let bad = hard_errors(&t).len();
        eprintln!("BRK_D at 0.4 mm avoiding {layers:?}: islands={isl}, narrowest={min}, hard DRC={bad}");
        if isl == 1 && bad == 0 {
            pcb = t;
            break;
        }
    }
    for r in ["R30A", "R30B", "R30C"] {
        let f = pcb.footprints.iter().find(|f| f.reference == r).unwrap().clone();
        let b = pad_bx(&f, f.pads.iter().find(|p| p.net.as_deref() == Some("VM")).unwrap());
        let c = Vec2::new((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
        let mut sites: Vec<(f64, Vec2)> = vec![];
        for i in -40..=40 {
            for j in -40..=40 {
                let q = Vec2::new(c.x + i as f64 * 0.1, c.y + j as f64 * 0.1);
                if b.dpt(q) > vd / 2.0 + 0.05 && b.dpt(q) < 1.5 {
                    sites.push((b.dpt(q), q));
                }
            }
        }
        sites.sort_by(|a, b| a.0.total_cmp(&b.0));
        let base = hard_errors(&pcb).len();
        let ok = sites.iter().find_map(|(_, q)| {
            // Cheap clearance screen before the full DRC.
            let start = Vec2::new(q.x.clamp(b.x0 + 0.3, b.x1 - 0.3), q.y.clamp(b.y0 + 0.3, b.y1 - 0.3));
            let near = pcb.traces.iter().filter(|t| t.net != "VM").any(|t| {
                dseg_seg(*q, *q, t.start, t.end) < vd / 2.0 + clr + t.width / 2.0 || (t.layer == FCu && dseg_seg(start, *q, t.start, t.end) < 0.25 + clr + t.width / 2.0)
            }) || pcb.vias.iter().any(|v| dpt_seg(v.position, start, *q) < 0.25 + clr + v.diameter / 2.0)
                || pcb.footprints.iter().filter(|g| !is_art(g)).any(|g| g.pads.iter().any(|p| on_fcu(p) && !(g.reference == r && p.net.as_deref() == Some("VM")) && dseg_box(start, *q, &pad_bx(g, p)) < 0.25 + clr));
            if near {
                return None;
            }
            let mut t = pcb.clone();
            t.traces.push(Trace { net: "VM".into(), start, end: *q, width: 0.5, layer: FCu, source: Some(CopperSource::Manual) });
            t.vias.push(Via { position: *q, diameter: vd, drill: vdr, start_layer: FCu, end_layer: BCu, net: "VM".into(), via_type: Some(ViaType::Through), source: Some(CopperSource::Manual) });
            (hard_errors(&t).len() <= base && reaches_pour(&t, "VM", c)).then_some((t, *q))
        });
        match ok {
            Some((t, q)) => {
                pcb = t;
                eprintln!("{r} VM stub 0.5 mm -> via ({:.2},{:.2})", q.x, q.y);
            }
            None => eprintln!("{r} VM stub FAILED"),
        }
    }
    open = open_nets(&pcb);
    // Targeted rip-up. Seed board: one full pass. Then repeatedly take a stuck net, route it as if
    // the other rippable nets were absent, rip only the nets that path really crosses, re-route
    // those, and keep the result unless it is worse. Several seeds run side by side.
    // Nets with hand-laid wide copper are never ripped: the router would relay them at 0.15 mm.
    let has_wide = |n: &str| pcb.traces.iter().any(|t| t.net == n && t.width >= 0.4);
    let rippable: BTreeSet<String> = open.iter().filter(|n| !planes.contains(&n.as_str()) && n.as_str() != "V3" && !has_wide(n)).cloned().collect();
    eprintln!("not rippable: {:?}", open.iter().filter(|n| !rippable.contains(*n)).collect::<Vec<_>>());
    {
        let mut d = doc.clone();
        d["nodes"]["1"]["op"]["board"] = serde_json::to_value(&pcb)?;
        std::fs::create_dir_all(&out_dir)?;
        std::fs::write(out_dir.join("base.vcad"), serde_json::to_string(&d)?)?;
        if std::env::var("A27C_BASE_ONLY").is_ok() {
            return Ok(());
        }
    }
    let gaps = |p: &Pcb| -> BTreeMap<String, usize> {
        net_islands(p, &names).into_iter().filter(|(_, c)| *c > 1).map(|(n, c)| (n, c - 1)).collect()
    };
    let score = |p: &Pcb| gaps(p).values().sum::<usize>() * 100 + hard_errors(p).len();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60 * std::env::var("A27C_MINUTES").ok().and_then(|s| s.parse().ok()).unwrap_or(40u64));
    let solved = std::sync::atomic::AtomicBool::new(false);
    let seeds: u64 = std::env::var("A27C_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(5);
    let run = |seed: u64| -> (usize, Pcb) {
        use std::sync::atomic::Ordering::Relaxed;
        let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut rand = move |n: usize| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            (rng >> 11) as usize % n.max(1)
        };
        let mut o = opts.clone();
        let mut order: Vec<String> = open.iter().filter(|n| !planes.contains(&n.as_str())).cloned().collect();
        if seed > 0 {
            for i in (1..order.len()).rev() {
                order.swap(i, rand(i + 1));
            }
            o.priority_nets = order.clone();
        }
        let mut cur = pcb.clone();
        add_route(&mut cur, &order, &o);
        escape_planes(&mut cur, &planes);
        drop_scraps(&mut cur, &planes);
        let mut cs = score(&cur);
        let mut best = (cs, cur.clone());
        eprintln!("[{seed}] start score={cs} {:?}", gaps(&cur));
        let mut it = 0;
        while best.0 > 0 && !solved.load(Relaxed) && std::time::Instant::now() < deadline {
            it += 1;
            let stuck: Vec<String> = gaps(&cur).into_keys().filter(|n| !planes.contains(&n.as_str())).collect();
            let mut t = cur.clone();
            let mut again: Vec<String> = vec![];
            let target = if stuck.is_empty() {
                // Only a plane is split: re-lay one random rippable net to reopen it.
                let v: Vec<&String> = rippable.iter().collect();
                v[rand(v.len())].clone()
            } else {
                stuck[rand(stuck.len())].clone()
            };
            if rippable.contains(&target) {
                t.traces.retain(|x| x.net != target);
                t.vias.retain(|x| x.net != target);
            }
            let mut ideal = t.clone();
            // Hide a random share of the rippable nets so repeats explore different corridors.
            let share = [100, 100, 60, 35][rand(4)];
            let hidden: BTreeSet<String> = rippable.iter().filter(|n| **n != target && rand(100) < share).cloned().collect();
            ideal.traces.retain(|x| !hidden.contains(&x.net));
            ideal.vias.retain(|x| !hidden.contains(&x.net));
            let (nt, nv) = (ideal.traces.len(), ideal.vias.len());
            o.priority_nets = vec![target.clone()];
            add_route(&mut ideal, &[target.clone()], &o);
            t.traces.extend(ideal.traces.drain(nt..));
            t.vias.extend(ideal.vias.drain(nv..));
            let victims = conflicts(&t, &target, &rippable, clr);
            t.traces.retain(|x| !victims.contains(&x.net));
            t.vias.retain(|x| !victims.contains(&x.net));
            again.extend(victims.iter().cloned());
            again.extend(stuck.iter().filter(|n| **n != target && !victims.contains(*n)).cloned());
            for i in (1..again.len()).rev() {
                again.swap(i, rand(i + 1));
            }
            o.priority_nets = again.clone();
            if !again.is_empty() {
                add_route(&mut t, &again, &o);
            }
            escape_planes(&mut t, &planes);
            drop_scraps(&mut t, &planes);
            let ts = score(&t);
            // Equal scores are accepted (plateau walk); one step worse now and then.
            if ts <= cs || (ts <= best.0 + 100 && rand(10) == 0) {
                cur = t;
                cs = ts;
            }
            if cs < best.0 {
                best = (cs, cur.clone());
                eprintln!("[{seed}] it {it}: score={cs} {:?}", gaps(&cur));
            }
        }
        if best.0 == 0 {
            solved.store(true, Relaxed);
        }
        eprintln!("[{seed}] done after {it} its, score={}", best.0);
        best
    };
    let mut results: Vec<(usize, Pcb)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..seeds).map(|k| { let run = &run; s.spawn(move || run(k)) }).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    results.sort_by_key(|r| r.0);
    pcb = results.swap_remove(0).1;
    plane_report(&pcb, "final");
    open = open_nets(&pcb);
    let in2: f64 = pcb.traces.iter().filter(|t| t.layer == In2Cu).map(|t| (t.end.x - t.start.x).hypot(t.end.y - t.start.y)).sum();
    eprintln!("signal length cut into the In2 VM plane: {in2:.1} mm");
    pcb.keepouts = saved_keepouts;
    let hard = hard_errors(&pcb);
    let vips: Vec<String> = via_in_pad(&pcb).into_iter().filter(|v| !vip_before.contains(v)).collect();
    eprintln!("final: hard DRC={}, open={:?}, new via-in-pad={:?}", hard.len(), open, vips);
    for e in hard.iter().take(30) {
        eprintln!("  {e}");
    }

    // 5. Save vcad + KiCad project (same export path as torc_a27.rs).
    doc["nodes"]["1"]["op"]["board"] = serde_json::to_value(&pcb)?;
    let mut sch_val = serde_json::to_value(&sheet)?;
    let mut sch_nets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for fp in pcb.footprints.iter().filter(|f| !is_art(f)) {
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
    for f in kpcb.footprints.iter_mut().filter(|f| !f.properties.contains_key("art")) {
        let c = sheet.components.iter().find(|c| c.reference == f.reference).unwrap();
        for p in f.pads.iter_mut().filter(|p| p.net.is_none() && !p.number.is_empty()) {
            let pin = c.pins.iter().find(|pin| pin.number == p.number).unwrap();
            let name = format!("unconnected-({}-{}-Pad{})", f.reference, pin.name, p.number);
            kpcb.nets.push(Net { id: name.clone(), name: name.clone() });
            p.net = Some(name);
        }
    }
    let files = write_kicad_project(&sheet, &kpcb, "torc-a27");
    let pcb_text = &files.iter().find(|(p, _)| p.ends_with(".kicad_pcb")).unwrap().1;
    let loaded = parse_kicad_pcb(pcb_text)?;
    eprintln!("KiCad round-trip OK: footprints={}, traces={}, vias={}", loaded.footprints.len(), loaded.traces.len(), loaded.vias.len());
    for (name, contents) in files {
        let p = out_dir.join(&name);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if name.ends_with(".kicad_pcb") {
            let contents = contents.replace("(clearance 0.44)", "(clearance 0.4)").replace("(min_thickness 0.44)", "(min_thickness 0.4)");
            // Zone fills are added by clean_a27, which re-exports this board.
            std::fs::write(&p, contents)?;
        } else {
            std::fs::write(&p, contents)?;
        }
    }
    eprintln!("Exported KiCad project to {}", out_dir.display());
    if !hard.is_empty() || !open.is_empty() {
        std::process::exit(2);
    }
    Ok(())
}
