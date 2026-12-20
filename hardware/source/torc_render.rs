//! Path-traced picture of a torc board from its real geometry.
//!
//!   torc_render out.png [hero|top|rear] [width height spp] < board.vcad
//!
//! Board, copper, pads, mask openings, silkscreen and the small parts are vcad's own PCB
//! preview meshes. The four connectors are drawn here as plain blocks from drawing
//! dimensions (outline and height only; no vendor model). Board Y is flipped so that the
//! picture is not mirrored. The picture shows a study candidate that has not been built.
use std::sync::Arc;
use vcad_ir::ecad::Pcb;
use vcad_kernel::vcad_kernel_math::{Point3, Vec3};
use vcad_kernel_raytrace::pathtrace::{self, Camera, Environment, Ground, Object, PathTraceOptions, Pbr, Scene};
use vcad_kernel_raytrace::{BrepBvh, Bvh};
use vcad_kernel::vcad_kernel_tessellate::TriangleMesh;

fn flip(positions: &[f32], indices: &[u32], dz: f32) -> TriangleMesh {
    let mut m = TriangleMesh::default();
    m.vertices = positions.chunks(3).flat_map(|p| [p[0], 60. - p[1], p[2] + dz]).collect();
    m.indices = indices.chunks(3).flat_map(|t| [t[0], t[2], t[1]]).collect();
    m
}
/// Axis-aligned block, board coordinates, z from the board surface (negative: below the rear).
fn block(x: f64, y: f64, w: f64, d: f64, z0: f64, z1: f64) -> TriangleMesh {
    let (x0, x1, y0, y1) = ((x - w / 2.) as f32, (x + w / 2.) as f32, (y - d / 2.) as f32, (y + d / 2.) as f32);
    let (z0, z1) = (z0 as f32, z1 as f32);
    let v = [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]];
    let f = [[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];
    let pos: Vec<f32> = v.iter().flatten().copied().collect();
    let idx: Vec<u32> = f.iter().flatten().copied().collect();
    // `flip` reverses winding along with Y, which keeps these outward.
    flip(&pos, &idx.chunks(3).flat_map(|t| [t[0], t[2], t[1]]).collect::<Vec<_>>(), 0.)
}
fn pbr(c: [f32; 3], metallic: f32, roughness: f32) -> Pbr {
    Pbr { base_color: c, metallic, roughness, ..Default::default() }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let out = a.get(1).expect("output png");
    let view = a.get(2).map(String::as_str).unwrap_or("hero");
    let n = |i: usize, d: u32| a.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    let (w, h, spp) = (n(3, 1600), n(4, 1200), n(5, 128));
    let mut doc: serde_json::Value = serde_json::from_reader(std::io::stdin())?;
    let b: Pcb = serde_json::from_value(doc["nodes"]["1"]["op"]["board"].take())?;
    let t = (b.outline.thickness / 2.) as f32;

    let mut objects: Vec<Object> = Vec::new();
    let mut add = |m: TriangleMesh, p: Pbr| {
        if !m.indices.is_empty() {
            objects.push(Object::new(Arc::new(Bvh::build_mesh(&m)), p));
        }
    };
    let black_mask = Pbr { clearcoat: 0.6, clearcoat_roughness: 0.25, ..pbr([0.012, 0.012, 0.014], 0., 0.45) };
    let mask_on_copper = Pbr { clearcoat: 0.6, clearcoat_roughness: 0.25, ..pbr([0.03, 0.03, 0.034], 0., 0.4) };
    let gold = pbr([0.95, 0.72, 0.33], 1., 0.3);
    let connectors = ["J4", "J5", "J6", "J7"];
    for m in vcad_eval::pcb_preview::pcb_preview_meshes(&b) {
        let outer = matches!(m.layer.as_deref(), Some("FCu") | Some("BCu"));
        let sign = if m.positions.chunks(3).map(|p| p[2]).sum::<f32>() < 0. { -1. } else { 1. };
        match m.role.as_str() {
            "laminate" | "substrate" => add(flip(&m.positions, &m.indices, 0.), pbr(m.color, 0., m.roughness)),
            "mask" => add(flip(&m.positions, &m.indices, 0.), black_mask.clone()),
            // Black mask over copper: slightly lighter, standing a foil thickness proud.
            "copper_masked" if outer => add(flip(&m.positions, &m.indices, 0.025 * sign), mask_on_copper.clone()),
            "copper_masked" => {}
            "copper" => add(flip(&m.positions, &m.indices, 0.004 * sign), gold.clone()),
            // Drawn below from the footprints: the preview leaves footprint silk untransformed.
            "silkscreen" => {}
            "component" => {}
            _ => add(flip(&m.positions, &m.indices, 0.), pbr(m.color, m.metalness, m.roughness)),
        }
    }
    for c in vcad_ecad_pcb::component_mesh::generate_component_meshes(&b) {
        if connectors.contains(&c.footprint_ref.as_str()) || c.footprint_ref.starts_with("ART") || c.footprint_ref.starts_with("LOGO") {
            continue;
        }
        // vcad places part meshes on a 1.6 mm board whose rear face is z = 0.
        add(flip(&c.positions, &c.indices, -t), pbr(c.color, c.metalness, c.roughness));
    }
    // Silkscreen: footprint graphics at their stroke widths, and the designators that the
    // KiCad export puts on silk, both in board coordinates.
    let (mut sp, mut si): (Vec<f32>, Vec<u32>) = (vec![], vec![]);
    let mut ribbon = |a: (f64, f64), z: (f64, f64), w: f64, front: bool| {
        let (dx, dy) = (z.0 - a.0, z.1 - a.1);
        let l = (dx * dx + dy * dy).sqrt();
        if l < 1e-9 {
            return;
        }
        let (ux, uy) = (dx / l * w / 2., dy / l * w / 2.);
        let h = if front { t + 0.07 } else { -t - 0.07 };
        let k = (sp.len() / 3) as u32;
        for (x, y) in [(a.0 - ux + uy, a.1 - uy - ux), (z.0 + ux + uy, z.1 + uy - ux), (z.0 + ux - uy, z.1 + uy + ux), (a.0 - ux - uy, a.1 - uy + ux)] {
            sp.extend([x as f32, y as f32, h]);
        }
        si.extend([k, k + 1, k + 2, k, k + 2, k + 3, k, k + 2, k + 1, k, k + 3, k + 2]);
    };
    for f in &b.footprints {
        let (s, c) = f.rotation.to_radians().sin_cos();
        let world = |x: f64, y: f64| (f.position.x + x * c - y * s, f.position.y + x * s + y * c);
        for g in &f.graphics {
            if let vcad_ir::ecad::FootprintGraphic::Line { start, end, layer, width, .. } = g {
                let front = match layer {
                    vcad_ir::ecad::PcbLayer::FSilkS => true,
                    vcad_ir::ecad::PcbLayer::BSilkS => false,
                    _ => continue,
                };
                ribbon(world(start.x, start.y), world(end.x, end.y), *width, front);
            }
        }
        let layer = f.properties.get("ref_layer").map(String::as_str).unwrap_or(if f.front { "F.SilkS" } else { "B.SilkS" });
        if f.properties.contains_key("art") || !layer.ends_with("SilkS") {
            continue;
        }
        let at: Vec<f64> = f.properties.get("ref_at").map(|s| s.split_whitespace().filter_map(|v| v.parse().ok()).collect()).unwrap_or_default();
        let o = world(*at.first().unwrap_or(&0.), *at.get(1).unwrap_or(&0.));
        let (front, m) = (layer.starts_with("F."), if layer.starts_with("F.") { 1. } else { -1. });
        let tw = vcad_ir::stroke_font::text_width(&f.reference, 1.0);
        for st in vcad_ir::stroke_font::text_strokes(&f.reference, 1.0) {
            for q in st.windows(2) {
                let p = |v: (f64, f64)| (o.0 + m * (v.0 - tw / 2.), o.1 + 0.5 - v.1);
                ribbon(p(q[0]), p(q[1]), 0.15, front);
            }
        }
    }
    // Legend ink: orange on black by default (linear RGB). TORC_SILK=white for stock white.
    let ink_pbr = match std::env::var("TORC_SILK").as_deref() { Ok("white") => pbr([0.93, 0.93, 0.9], 0., 0.8), Ok("gold") => gold.clone(), _ => pbr([1.0, 0.22, 0.012], 0., 0.8) };
    add(flip(&sp, &si, 0.), ink_pbr);

    // Connector blocks. Heights: XT30(2+2)PB-M and USB4105 from their drawings; FTSH shroud nominal.
    let (yel, steel, blk) = (pbr([0.93, 0.62, 0.04], 0., 0.5), pbr([0.72, 0.73, 0.75], 1., 0.28), pbr([0.02, 0.02, 0.022], 0., 0.5));
    let top = t as f64;
    for f in &b.footprints {
        let (x, y) = (f.position.x, f.position.y);
        // A2.4 placement study: bodies by footprint. MR60PB-M and XT30PW(2+2)-M sizes are from
        // their drawings; placeholder and capacitor heights are nominal.
        let grey = pbr([0.33, 0.34, 0.36], 0., 0.6);
        let name = f.footprint_name.trim_start_matches("Muni:");
        if name.starts_with("A24_") || name == "A1_Bulk_trial_C30" {
            let z = |h: f64| if f.front { (top, top + h) } else { (-top - h, -top) };
            match name {
                "A24_MR60PB_M" => {
                    add(block(x, y, 20.2, 9.8, top, top + 13.7), yel.clone());
                    for dx in [-5.5, 0., 5.5] {
                        add(block(x + dx, y, 3.0, 3.0, top + 13.7, top + 13.8), gold.clone());
                        add(block(x + dx, y, 2.6, 2.6, -top - 3.0, -top), gold.clone());
                    }
                }
                "A24_XT30PW22_L" | "A24_XT30PW22_R" => {
                    let s = if name.ends_with("_L") { 1. } else { -1. };
                    add(block(x - s * 5.865, y + s * 4.25, 11.73, 15.5, top, top + 5.2), blk.clone());
                    for dy in [0., 5.] {
                        add(block(x, y + s * dy, 1.6, 1.6, -top - 1.9, -top), gold.clone());
                    }
                }
                "A24_PH_button" => add(block(x, y, 3.0, 4.0, z(2.0).0, z(2.0).1), grey.clone()),
                "A24_PH_sot" => add(block(x, y, 3.0, 3.0, z(1.1).0, z(1.1).1), grey.clone()),
                "A24_PH_led" => add(block(x, y, 2.0, 2.0, z(0.8).0, z(0.8).1), pbr([0.9, 0.9, 0.85], 0., 0.4)),
                "A24_PH_fet" => add(block(x, y, 5.2, 6.0, z(1.0).0, z(1.0).1), grey.clone()),
                "A24_PH_buck" => add(block(x, y, 6.0, 5.0, z(2.5).0, z(2.5).1), grey.clone()),
                "A24_PH_conn6" => add(block(x, y, 3.0, 8.0, z(3.0).0, z(3.0).1), grey.clone()),
                "A24_CSSK0612_L" | "A24_CSSK0612_R" => add(block(x, y, 3.05, 1.65, z(0.65).0, z(0.65).1), blk.clone()),
                "A1_Bulk_trial_C30" => add(block(x, y, 6.6, 6.6, top, top + 10.0), pbr([0.08, 0.08, 0.1], 0.3, 0.4)),
                _ => {}
            }
            continue;
        }
        match f.reference.as_str() {
            "J4" | "J5" => {
                let s = if f.reference == "J4" { -1. } else { 1. };
                let (zb0, zb1, zt0, zt1) = if f.front { (top, top + 11.3, -top - 2.0, -top) } else { (-top - 11.3, -top, top, top + 1.8) };
                if f.footprint_name.contains("A25_XT30PW") {
                    add(block(x + s * 0.6, y + s * 1.75, 5.2, 15.5, zb0, zb1), blk.clone());
                    for dy in [-2.5, 2.5] {
                        add(block(x, y + dy, 1.6, 1.6, zt0, zt1), gold.clone());
                    }
                    for dx in [1.23, 3.23] {
                        add(block(x + s * dx, y + s * 6.35, 0.6, 0.6, zt0, zt1), gold.clone());
                    }
                } else {
                    add(block(x - s * 1.75, y, 15.5, 5.2, zb0, zb1), yel.clone());
                }
            }
            "J6" => {
                add(block(x, y - 3.675 + 0.6, 8.94, 7.35, top + 0.02, top + 3.26), steel.clone());
                add(block(x, y + 0.61, 8.3, 0.04, top + 0.35, top + 2.9), blk.clone());
            }
            "J7" => {
                add(block(x, y, 6.35, 3.43, top + 0.3, top + 2.6), blk.clone());
                for i in 0..5 {
                    for r in [-0.635, 0.635] {
                        add(block(x - 2.54 + 1.27 * i as f64, y + r, 0.4, 0.4, top + 2.6, top + 4.4), gold.clone());
                    }
                }
            }
            _ => {}
        }
    }

    let c = Point3::new(30., 30., 0.);
    let (eye, target, up, fov) = match view {
        "top" => (Point3::new(30., 29.9, 150.), c, Vec3::new(0., 1., 0.), 26.),
        "rear" => (Point3::new(30., 29.9, -150.), c, Vec3::new(0., 1., 0.), 26.),
        "rear-hero" => (Point3::new(-4., -46., -84.), Point3::new(30., 28., -1.), Vec3::new(0., 0., -1.), 30.),
        _ => (Point3::new(64., -46., 84.), Point3::new(30., 28., 1.), Vec3::new(0., 0., 1.), 30.),
    };
    let mut camera = Camera::look_at(eye, target, up, fov);
    if view != "hero" && view != "rear-hero" {
        camera.ortho_half_height = Some(32.5);
    }
    if view == "hero" || view == "rear-hero" {
        camera.focus_dist = (target - eye).norm();
        camera.aperture = 0.35;
    }
    let mut lights = pathtrace::studio_rig(c, 34.);
    if view == "rear" || view == "rear-hero" {
        // The rig lights from above; mirror it through the board plane for the rear.
        for l in &mut lights {
            let z = |v: Vec3| Vec3::new(v.x, v.y, -v.z);
            (l.center, l.u, l.v) = (Point3::new(l.center.x, l.center.y, -l.center.z), z(l.v), z(l.u));
        }
    }
    let scene = Scene {
        objects,
        lights,
        env: Environment::default(),
        sun: None,
        ground: (view != "rear" && view != "rear-hero").then(|| Ground { z: -12., material: pbr([0.16, 0.165, 0.17], 0., 0.55), shadow_catcher: false }),
        splats: None,
    };
    let film = pathtrace::render(&scene, &camera, w, h, &PathTraceOptions { spp, max_depth: 8, denoise: true, show_background: true, ..Default::default() });
    image::save_buffer(out, &film.to_srgb8(1.0, false), w, h, image::ColorType::Rgba8)?;
    Ok(())
}
