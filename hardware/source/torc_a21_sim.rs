//! torc Si A2.1 switching study: one half-bridge leg on vcad's MNA transient solver.
//! Copy to crates/vcad-ecad-sim/examples/ and run with no arguments.
//!
//! What is what:
//!   datasheet   BSC035N10NS5 Rev. 2.5 and DRV835x SLVSDY6A values, quoted where used
//!   geometry    gate and return lengths and spacing from A21/finish.txt and A21/a20-measure.txt
//!   assumed     everything marked ASSUMED: no extraction, no bench data
//!
//! The FET is a Level-1 channel with constant capacitors and an ideal body diode. It has no
//! reverse recovery and no voltage-dependent capacitance, so turn-on overshoot and the first
//! tens of volts of each edge read optimistic. Use the numbers to compare settings and
//! layouts and to find margins, not as a waveform prediction.
use vcad_ecad_sim::circuit::{Circuit, CircuitEnv, Device, DiodeModel, Integrator, MosfetModel, Polarity};

// ---- BSC035N10NS5, typical, 25 C --------------------------------------------------------
const GFS: f64 = 130.; // S at 50 A
const VPLATEAU: f64 = 4.5; // V at 50 A
const QGS: f64 = 22e-9;
const QGD: f64 = 14e-9; // at VDD = 50 V
const QOSS: f64 = 91e-9; // at 50 V
const RG_INT: f64 = 1.5;
const RDS_ON: f64 = 3.0e-3; // ASSUMED typical; the sheet gives 3.5 mOhm maximum at 10 V
const VSD: f64 = 0.82; // at 50 A
const VTH_MIN: f64 = 2.2;
// Level-1 fit: gm = sqrt(2 kp Id) at 50 A, and the plateau sets the threshold.
const KP: f64 = GFS * GFS / (2. * 50.);
fn vt0() -> f64 {
    VPLATEAU - (2. * 50. / KP).sqrt()
}
const CGS: f64 = QGS / VPLATEAU;
const CGD: f64 = QGD / 50.; // charge-equivalent over the 50 V swing
const CDS: f64 = QOSS / 50. - QGD / 50.;

// ---- DRV8353, typical --------------------------------------------------------------------
const VGSH: f64 = 10.5;
const VGSL: f64 = 11.0;
const ISTRONG: f64 = 2.0;
const SH_SLEW_MAX: f64 = 2.0; // V/ns, recommended operating range
const R_OUT: f64 = 2.0; // ASSUMED output-stage resistance once out of current limit
const C_PIN: f64 = 100e-12; // ASSUMED driver output and pad capacitance
const T_EDGE: f64 = 2e-9; // ASSUMED time for the output stage to reach its set current
// Backward Euler: at 10 ps a step is 1/2500 of the 40 MHz loop ring, so its damping is small,
// and it does not ring on the switched current limits the way the trapezoidal rule does.
const INTEG: Integrator = Integrator::BackwardEuler;

#[derive(Clone, Copy)]
struct Par {
    vbus: f64,
    iload: f64,
    idrivep: f64,
    idriven: f64,
    /// Gate loop inductance, high and low side (H). Geometry estimate.
    lg_h: f64,
    lg_l: f64,
    /// Commutation loop inductance: local 100 nF cap, both FETs, shunt, return. ASSUMED.
    lloop: f64,
    /// Source inductance shared by power current and gate return. Geometry plus package.
    lcs_h: f64,
    lcs_l: f64,
    /// Inductance inside the shunt's sense loop. ASSUMED.
    lshunt: f64,
    dead: f64,
}

/// One current-limited push-pull output: a saturating FET pair between `rail` and `ret`.
struct Stage {
    up: usize,
    down: usize,
    kp_up: f64,
    kp_dn: f64,
}
const VT_DRV: f64 = 1.0;
fn stage(c: &mut Circuit, out: usize, ret: usize, vdrive: f64, ip: f64, i_n: f64) -> Stage {
    let rail = c.node();
    c.add(Device::VSource { p: rail, n: ret, v: vdrive });
    // Saturation current I and triode resistance R give vov = 2 I R, kp = 1 / (2 I R^2).
    let kp_up = 1. / (2. * ip * R_OUT * R_OUT);
    let kp_dn = 1. / (2. * i_n * R_OUT * R_OUT);
    let (gu, gd) = (c.node(), c.node());
    let up = c.add(Device::VSource { p: gu, n: rail, v: 0. });
    let down = c.add(Device::VSource { p: gd, n: ret, v: 0. });
    c.add(Device::Mosfet { d: out, g: gu, s: rail, model: MosfetModel { kp: kp_up, vt0: -VT_DRV, lambda: 0., polarity: Polarity::P } });
    c.add(Device::Mosfet { d: out, g: gd, s: ret, model: MosfetModel { kp: kp_dn, vt0: VT_DRV, lambda: 0., polarity: Polarity::N } });
    c.add(Device::Resistor { p: out, n: ret, r: 150e3 }); // ROFF, datasheet
    c.add(Device::Capacitor { p: out, n: ret, c: C_PIN });
    Stage { up, down, kp_up, kp_dn }
}
impl Stage {
    /// Source `ip` (0 for off) and sink `i_n` (0 for off).
    fn set(&self, e: &mut CircuitEnv, ip: f64, i_n: f64) {
        let v = |i: f64, kp: f64| if i > 0. { VT_DRV + (2. * i / kp).sqrt() } else { 0. };
        e.set_value(self.up, -v(ip, self.kp_up));
        e.set_value(self.down, v(i_n, self.kp_dn));
    }
}

/// Power FET: channel plus series resistance, three capacitors, body diode, gate resistance.
/// Returns (gate pin, gate at the die, channel device id).
fn fet(c: &mut Circuit, d: usize, s: usize) -> (usize, usize, usize) {
    let (gp, gi, di) = (c.node(), c.node(), c.node());
    let r_ch = 1. / (KP * (10. - vt0()));
    c.add(Device::Resistor { p: d, n: di, r: (RDS_ON - r_ch).max(1e-5) });
    c.add(Device::Resistor { p: gp, n: gi, r: RG_INT });
    let ch = c.add(Device::Mosfet { d: di, g: gi, s, model: MosfetModel { kp: KP, vt0: vt0(), lambda: 0., polarity: Polarity::N } });
    c.add(Device::Capacitor { p: gi, n: s, c: CGS });
    c.add(Device::Capacitor { p: gi, n: di, c: CGD });
    c.add(Device::Capacitor { p: di, n: s, c: CDS });
    let is = 50. / (VSD / 0.025852).exp();
    c.add(Device::Diode { p: s, n: di, model: DiodeModel { is, n: 1. } });
    (gp, gi, ch)
}

#[derive(Default, Debug, Clone, Copy)]
struct Out {
    rise_ns: f64,
    fall_ns: f64,
    dvdt_on: f64,
    dvdt_off: f64,
    vds_hs_peak: f64,
    vds_ls_peak: f64,
    miller_ls: f64,
    cs_bump_ls: f64,
    ring_left_mv: f64,
    miller_hs: f64,
    vgs_hs_max: f64,
    vgs_ls_min: f64,
    gl_pin_min: f64,
    gh_pin_min: f64,
    shoot: f64,
    e_on: f64,
    e_off: f64,
    off_done_ns: f64,
    sense_spike_mv: f64,
    sense_settle_ns: f64,
    sp_common_mv: f64,
}

/// Motoring double pulse: load current leaves the phase node. Dead time with the low-side
/// diode carrying it, high side turns on hard, turns off, then the low side turns on.
fn run(p: Par, dt: f64) -> Out {
    let mut c = Circuit::new();
    let (src, dh, ph, hs_s, ls_s, sh) = (c.node(), c.node(), c.node(), c.node(), c.node(), c.node());
    let vb = c.add(Device::VSource { p: src, n: 0, v: 0. });
    let rl = c.node();
    c.add(Device::Resistor { p: src, n: rl, r: 0.02 }); // ASSUMED cap ESR plus copper
    c.add(Device::Inductor { p: rl, n: dh, l: p.lloop });
    let (gh, gih, ch_h) = fet(&mut c, dh, hs_s);
    c.add(Device::Inductor { p: hs_s, n: ph, l: p.lcs_h });
    let (gl, gil, ch_l) = fet(&mut c, ph, ls_s);
    c.add(Device::Inductor { p: ls_s, n: sh, l: p.lcs_l });
    let sm = c.node();
    c.add(Device::Resistor { p: sh, n: sm, r: 1e-3 });
    c.add(Device::Inductor { p: sm, n: 0, l: p.lshunt });
    let load = c.add(Device::ISource { p: 0, n: ph, i: 0. });
    // Drivers: GH returns to SH at the phase node, GL returns to SP at the shunt's high side.
    let (oh, ol) = (c.node(), c.node());
    c.add(Device::Inductor { p: oh, n: gh, l: p.lg_h });
    c.add(Device::Inductor { p: ol, n: gl, l: p.lg_l });
    let sh_stage = stage(&mut c, oh, ph, VGSH, p.idrivep, p.idriven);
    let sl_stage = stage(&mut c, ol, sh, VGSL, p.idrivep, p.idriven);

    let mut e = CircuitEnv::new(c, 1e-9);
    e.set_integrator(INTEG);
    e.reset();
    sh_stage.set(&mut e, 0., ISTRONG);
    sl_stage.set(&mut e, 0., ISTRONG);
    // Pre-roll: bring the bus and the load up slowly so the loop does not ring at t = 0.
    let ramp = 4e-6;
    while e.observe().time < ramp + 1e-6 {
        let k = (e.observe().time / ramp).min(1.);
        e.set_value(vb, p.vbus * k);
        e.set_value(load, p.iload * k);
        e.step();
    }
    e.set_dt(dt);
    let t0 = e.observe().time;
    // Long enough on-time for the slowest drive to finish its gate charge.
    let (t_on, t_off) = (20e-9, 20e-9 + (40e-9 / p.idrivep + 150e-9).max(300e-9));
    let t_ls = t_off + p.dead;
    let t_end = t_ls + 300e-9;
    let mut o = Out { vgs_ls_min: f64::MAX, gl_pin_min: f64::MAX, gh_pin_min: f64::MAX, ..Default::default() };
    let (mut t10, mut t90, mut f90, mut f10) = (None, None, None, None);
    let mut last_bad = t_ls;
    let mut state = 0;
    loop {
        let ob = e.step();
        let t = ob.time - t0;
        if t > t_end {
            break;
        }
        let v = &ob.node_voltages;
        // Events. The opposite gate keeps the strong pull-down while one switches (datasheet).
        // Each output ramps to its set current over T_EDGE.
        let k = |t_ev: f64| ((t - t_ev) / T_EDGE).clamp(0.02, 1.);
        if t >= t_ls {
            state = 3;
            sh_stage.set(&mut e, 0., ISTRONG);
            sl_stage.set(&mut e, p.idrivep * k(t_ls), 0.);
        } else if t >= t_off {
            state = 2;
            sh_stage.set(&mut e, 0., p.idriven * k(t_off));
        } else if t >= t_on {
            state = 1;
            sh_stage.set(&mut e, p.idrivep * k(t_on), 0.);
        }
        let vph = v[ph];
        let (i_h, i_l) = (ob.device_currents[ch_h], ob.device_currents[ch_l]);
        let vds_h = v[dh] - v[hs_s];
        let vds_l = v[ph] - v[ls_s];
        // Gate to source at the die, behind the internal gate resistance.
        let (vgs_h, vgs_l) = (v[gih] - v[hs_s], v[gil] - v[ls_s]);
        let _ = (gh, gl);
        o.vds_hs_peak = o.vds_hs_peak.max(vds_h);
        o.vds_ls_peak = o.vds_ls_peak.max(vds_l);
        o.vgs_hs_max = o.vgs_hs_max.max(vgs_h);
        o.vgs_ls_min = o.vgs_ls_min.min(vgs_l);
        o.gl_pin_min = o.gl_pin_min.min(v[ol] - v[sh]);
        o.gh_pin_min = o.gh_pin_min.min(v[oh] - v[ph]);
        // High side turning on: dV/dt through Cgd lifts the low gate (the shoot-through case).
        if state == 1 {
            o.miller_ls = o.miller_ls.max(vgs_l);
        }
        // High side turning off: load current slewing in the shared source inductance lifts
        // the low gate while its diode conducts. Reverse conduction, not shoot-through.
        if state == 2 {
            o.cs_bump_ls = o.cs_bump_ls.max(vgs_l);
        }
        if state == 3 {
            o.miller_hs = o.miller_hs.max(vgs_h);
        }
        o.shoot = o.shoot.max(i_h.min(i_l));
        let pw = vds_h * i_h;
        if state == 1 && t < t_on + 250e-9 {
            o.e_on += pw * dt;
        }
        if state == 2 {
            o.e_off += pw * dt;
            if i_h.abs() > 0.02 * p.iload {
                o.off_done_ns = (t - t_off) * 1e9;
            }
        }
        if state == 1 {
            if t10.is_none() && vph > 0.1 * p.vbus {
                t10 = Some(t);
            }
            if t90.is_none() && vph > 0.9 * p.vbus {
                t90 = Some(t);
            }
        }
        if state == 2 {
            if f90.is_none() && vph < 0.9 * p.vbus {
                f90 = Some(t);
            }
            if f10.is_none() && vph < 0.1 * p.vbus {
                f10 = Some(t);
            }
        }
        // Current sense: the amplifier sees SP minus SN, here the shunt's high side to ground.
        // With the load leaving the phase node the low side carries -iload through the shunt.
        o.sp_common_mv = o.sp_common_mv.max(v[sh].abs() * 1e3);
        if state == 3 {
            let ideal = -p.iload * 1e-3;
            let err = v[sh] - ideal;
            o.sense_spike_mv = o.sense_spike_mv.max(err.abs() * 1e3);
            if err.abs() > 0.05 * ideal.abs() {
                last_bad = t;
            }
            if t > t_end - 50e-9 {
                o.ring_left_mv = o.ring_left_mv.max(err.abs() * 1e3);
            }
        }
    }
    o.rise_ns = (t90.unwrap_or(f64::NAN) - t10.unwrap_or(f64::NAN)) * 1e9;
    o.fall_ns = (f10.unwrap_or(f64::NAN) - f90.unwrap_or(f64::NAN)) * 1e9;
    o.sense_settle_ns = (last_bad - t_ls) * 1e9;
    o.dvdt_on = 0.8 * p.vbus / o.rise_ns;
    o.dvdt_off = 0.8 * p.vbus / o.fall_ns;
    o
}

/// Infineon's gate-charge and switching-time test conditions, to see what the fit misses.
fn calibrate() {
    // Gate charge: 50 V, 50 A clamped inductive, constant gate current, VGS 0 to 10 V.
    let mut c = Circuit::new();
    let (vdd, d) = (c.node(), c.node());
    c.add(Device::VSource { p: vdd, n: 0, v: 50. });
    c.add(Device::ISource { p: d, n: vdd, i: 50. });
    c.add(Device::Diode { p: d, n: vdd, model: DiodeModel { is: 1e-12, n: 1. } });
    let (g, _, _) = fet(&mut c, d, 0);
    let ig = 0.01;
    let isrc = c.add(Device::ISource { p: g, n: 0, i: 0. });
    let hold = c.add(Device::Resistor { p: g, n: 0, r: 0.1 });
    let mut e = CircuitEnv::new(c, 2e-9);
    e.set_integrator(INTEG);
    e.reset();
    // Let the drain charge to 50 V with the gate held, then release it and start counting.
    for _ in 0..500 {
        e.step();
    }
    e.set_value(hold, 1e12);
    e.set_value(isrc, ig);
    let t_start = e.observe().time;
    let (mut q_plateau_start, mut q_plateau_end, mut plateau) = (0., 0., 0.);
    let q10;
    loop {
        let ob = e.step();
        let (vg, vd, q) = (ob.node_voltages[g], ob.node_voltages[d], ig * (ob.time - t_start));
        if vd > 45. {
            q_plateau_start = q;
        }
        if vd > 5. {
            q_plateau_end = q;
            plateau = vg;
        }
        if vg >= 10. || ob.time > 30e-6 {
            q10 = q;
            break;
        }
    }
    println!("calibration, gate charge at 50 V 50 A: model Qgs {:.1} nC (sheet 22), Qgd {:.1} nC (sheet 14), plateau {:.2} V (sheet 4.5), Qg to 10 V {:.1} nC (sheet 70)", q_plateau_start * 1e9, (q_plateau_end - q_plateau_start) * 1e9, plateau, q10 * 1e9);
    // Switching times: 50 V, 50 A, resistive load, 10 V gate step through 3 ohm external.
    let mut c = Circuit::new();
    let (vdd, d, gs) = (c.node(), c.node(), c.node());
    c.add(Device::VSource { p: vdd, n: 0, v: 50. });
    c.add(Device::Resistor { p: vdd, n: d, r: 1. });
    let (g, _, _) = fet(&mut c, d, 0);
    let vg = c.add(Device::VSource { p: gs, n: 0, v: 0. });
    c.add(Device::Resistor { p: gs, n: g, r: 3. });
    let mut e = CircuitEnv::new(c, 0.05e-9);
    e.set_integrator(INTEG);
    e.reset();
    for _ in 0..2000 {
        e.step();
    }
    let t0 = e.observe().time;
    e.set_value(vg, 10.);
    let (mut a, mut z) = (None, None);
    while e.observe().time - t0 < 300e-9 {
        let ob = e.step();
        let vd = ob.node_voltages[d];
        if a.is_none() && vd < 45. {
            a = Some(ob.time);
        }
        if z.is_none() && vd < 5. {
            z = Some(ob.time);
        }
    }
    let t1 = e.observe().time;
    e.set_value(vg, 0.);
    let (mut a2, mut z2) = (None, None);
    while e.observe().time - t1 < 400e-9 {
        let ob = e.step();
        let vd = ob.node_voltages[d];
        if a2.is_none() && vd > 5. {
            a2 = Some(ob.time);
        }
        if z2.is_none() && vd > 45. {
            z2 = Some(ob.time);
        }
    }
    println!(
        "calibration, 50 V 50 A resistive, 3 ohm: model td(on) {:.0} ns (sheet 22), tr {:.0} ns (sheet 13), td(off) {:.0} ns (sheet 47), tf {:.0} ns (sheet 15)",
        (a.unwrap() - t0) * 1e9,
        (z.unwrap() - a.unwrap()) * 1e9,
        (a2.unwrap() - t1) * 1e9,
        (z2.unwrap() - a2.unwrap()) * 1e9
    );
}

/// Loop inductance of a trace over its return: two flat conductors `d` apart, `w` wide.
fn pair_l(len_mm: f64, d_mm: f64) -> f64 {
    let (w, t) = (0.15, 0.035);
    4e-7 * (std::f64::consts::PI * d_mm / (w + t) + 1.).ln() * len_mm * 1e-3
}

fn main() {
    println!("FET fit: kp {:.0} A/V2, vt0 {:.2} V, Cgs {:.2} nF, Cgd {:.0} pF, Cds {:.2} nF, channel {:.2} mOhm of {:.1}", KP, vt0(), CGS * 1e9, CGD * 1e12, CDS * 1e9, 1e3 / (KP * (10. - vt0())), RDS_ON * 1e3);
    calibrate();
    // Gate loops from routed geometry: mean of gate and return length, mean plan separation.
    // (leg, A2.0 high, A2.0 low, A2.1 high, A2.1 low) as (mm, mm)
    let legs = [
        ("A", (27.39, 2.78), (22.29, 1.09), (26.75, 0.64), (20.11, 1.05)),
        ("B", (23.15, 3.53), (15.29, 0.71), (19.38, 0.41), (12.42, 0.78)),
        ("C", (20.81, 4.43), (12.69, 1.11), (15.46, 0.38), (9.01, 0.79)),
    ];
    println!("gate loop inductance from geometry (no planes, so an upper estimate), nH:");
    for (leg, a, b, c, d) in legs {
        println!("  leg {leg}: A2.0 high {:.0} low {:.0}; A2.1 high {:.0} low {:.0}", pair_l(a.0, a.1) * 1e9, pair_l(b.0, b.1) * 1e9, pair_l(c.0, c.1) * 1e9, pair_l(d.0, d.1) * 1e9);
    }
    // Worst A2.1 leg is A. Shared source copper: 1.0 mm high side, 4.8 mm low side, at an
    // ASSUMED 0.6 nH/mm, plus an ASSUMED 0.5 nH in the package.
    let base = Par {
        vbus: 48.,
        iload: 20.,
        idrivep: 0.3,
        idriven: 0.6,
        lg_h: pair_l(26.75, 0.64),
        lg_l: pair_l(20.11, 1.05),
        lloop: 10e-9,
        lcs_h: 0.5e-9 + 1.0 * 0.6e-9,
        lcs_l: 0.5e-9 + 4.8 * 0.6e-9,
        lshunt: 0.5e-9,
        dead: 100e-9,
    };
    let head = "  IDRIVE mA   I A | rise fall ns | mean dV/dt on off V/ns | VDS pk hs ls | Miller ls hs V | src bump V | GL,GH pin min V | shoot A | Eon Eoff uJ | off done ns | sense spike mV, left at 250 ns mV | SP swing mV";
    let row = |tag: &str, p: Par, o: Out| {
        println!(
            "{tag} {:4.0}/{:4.0} {:3.0} | {:5.1} {:5.1} | {:5.2} {:5.2} | {:5.1} {:5.1} | {:5.2} {:5.2} | {:5.2} | {:6.2} {:6.2} | {:5.2} | {:5.1} {:5.1} | {:5.0} | {:6.1} {:6.1} | {:5.0}",
            p.idrivep * 1e3, p.idriven * 1e3, p.iload, o.rise_ns, o.fall_ns, o.dvdt_on, o.dvdt_off, o.vds_hs_peak, o.vds_ls_peak, o.miller_ls, o.miller_hs, o.cs_bump_ls, o.gl_pin_min, o.gh_pin_min, o.shoot, o.e_on * 1e6, o.e_off * 1e6, o.off_done_ns, o.sense_spike_mv, o.ring_left_mv, o.sp_common_mv
        );
    };
    let dt = 10e-12;
    if std::env::args().nth(1).as_deref() == Some("a22") {
        // A2.2 puts a ground pour 0.2 mm under the front copper of each switching loop
        // (86 to 93 % of the loop footprint, no other net crossing it on In1: A22/pour.txt).
        // At the edge frequencies the return runs in the plane under the forward path, so the
        // loop is a strip over a plane: L = mu0 * h * len / w. Path C20, Q1, Q2, R20 is about
        // 23.5 mm of front copper (3.9 + 6.75 + 6.6 + 6.3). h = 0.235 mm copper centre to centre.
        // Width is the uncertain term: 4 mm at the FET tabs, nearer 2 mm at the necks.
        let strip = |w_mm: f64| 4e-7 * std::f64::consts::PI * 0.235e-3 * 23.5e-3 / (w_mm * 1e-3);
        let parts = 4e-9; // ASSUMED: two FET packages, shunt, capacitor, vias
        let (lo, hi) = (strip(4.) + parts, strip(1.5) + parts * 1.5);
        println!("A2.2 commutation loop, strip over plane: copper {:.1} to {:.1} nH for 4 to 1.5 mm effective width, plus {:.0} to {:.0} nH assumed for packages, shunt, capacitor and vias: {:.1} to {:.1} nH. A formula estimate, not an extraction. A2.1 has no plane: about 21 nH.", strip(4.) * 1e9, strip(1.5) * 1e9, parts * 1e9, parts * 1.5e9, lo * 1e9, hi * 1e9);
        println!("gate loops are unchanged from A2.1 (the plane also lowers them; not credited here)\n{head}");
        for (ip, i_n, dead) in [(0.1, 0.2, 600e-9), (0.3, 0.6, 200e-9)] {
            for i in [20., 60.] {
                for l in [lo, hi, 21e-9] {
                    let p = Par { idrivep: ip, idriven: i_n, dead, iload: i, lloop: l, ..base };
                    row(&format!("{:4.1}nH", l * 1e9), p, run(p, dt));
                }
            }
        }
        return;
    }
    println!("\nstep check, 300/600 mA, 20 A: dt 20 ps, 10 ps, 5 ps");
    for d in [20e-12, 10e-12, 5e-12] {
        let o = run(base, d);
        println!("  dt {:2.0} ps: rise {:.2} ns, VDS hs peak {:.2} V, Miller ls {:.3} V, Eoff {:.2} uJ", d * 1e12, o.rise_ns, o.vds_hs_peak, o.miller_ls, o.e_off * 1e6);
    }
    println!("\nIDRIVE sweep, leg A, nominal inductances, 100 ns fixed dead time (rows with fall NaN did not finish turning off: see the candidate sets below)\n{head}");
    let drives = [(0.1, 0.2), (0.15, 0.3), (0.3, 0.6), (0.55, 1.1), (1.0, 2.0)];
    for i in [20., 60.] {
        for (ip, i_n) in drives {
            let p = Par { idrivep: ip, idriven: i_n, iload: i, ..base };
            row(" ", p, run(p, dt));
        }
    }
    println!("\ninductance bracket at 60 A, 300/600 mA: every layout inductance scaled together\n{head}");
    for k in [0.5, 1., 2., 4.] {
        let p = Par { iload: 60., lg_h: base.lg_h * k, lg_l: base.lg_l * k, lloop: base.lloop * k, lcs_h: base.lcs_h * k, lcs_l: base.lcs_l * k, lshunt: base.lshunt * k, ..base };
        row(&format!("x{k:<3}"), p, run(p, dt));
    }
    println!("\ncommutation loop alone at 60 A, 300/600 mA (nH): the term the model is most sensitive to\n{head}");
    for l in [5e-9, 10e-9, 20e-9, 40e-9] {
        let p = Par { iload: 60., lloop: l, ..base };
        row(&format!("{:3.0} ", l * 1e9), p, run(p, dt));
    }
    println!("\nA2.0 against A2.1, leg A gate loops only, 60 A, 300/600 mA\n{head}");
    for (tag, lh, ll, cs) in [("A2.0", pair_l(27.39, 2.78), pair_l(22.29, 1.09), 0.5e-9 + 5.48 * 0.6e-9), ("A2.1", base.lg_h, base.lg_l, base.lcs_h)] {
        let p = Par { iload: 60., lg_h: lh, lg_l: ll, lcs_h: cs, ..base };
        row(tag, p, run(p, dt));
    }
    println!("\ndead time at 60 A, 300/600 mA\n{head}");
    for d in [50e-9, 100e-9, 200e-9] {
        let p = Par { iload: 60., dead: d, ..base };
        row(&format!("{:3.0} ", d * 1e9), p, run(p, dt));
    }
    // Commutation loop from placement: C20 (100 nF) to Q1 3.9 mm, Q1 to Q2 6.75 mm, Q2 to R20
    // 6.6 mm, shunt 6.3 mm, about 14 mm back. As an open 4 x 14 mm rectangle of 1 mm copper
    // that is about 17 nH, over a ground plane 0.2 mm below about 3 nH; add an ASSUMED 4 nH
    // for two packages, shunt and capacitor. So 7 to 21 nH; the return path was not traced.
    println!("\ncommutation loop from placement (C20, Q1, Q2, R20 and back): 7 nH if the return is the plane beneath, 21 nH if it is not; 10 nH is the nominal used above");
    println!("\n20 A, 300/600 mA, 200 ns dead time, commutation loop alone (nH)\n{head}");
    for l in [5e-9, 10e-9, 20e-9, 40e-9] {
        let p = Par { lloop: l, dead: 200e-9, ..base };
        row(&format!("{:3.0} ", l * 1e9), p, run(p, dt));
    }
    println!("\n20 A, 300/600 mA, 200 ns dead time, every layout inductance scaled together\n{head}");
    for k in [0.5, 2., 4.] {
        let p = Par { dead: 200e-9, lg_h: base.lg_h * k, lg_l: base.lg_l * k, lloop: base.lloop * k, lcs_h: base.lcs_h * k, lcs_l: base.lcs_l * k, lshunt: base.lshunt * k, ..base };
        row(&format!("x{k:<3}"), p, run(p, dt));
    }
    println!("\ncandidate register sets, turn-off allowed to finish (dead time ns, loop nH in the tag)\n{head}");
    for (ip, i_n, dead) in [(0.3, 0.6, 200e-9), (0.15, 0.3, 400e-9), (0.1, 0.2, 600e-9)] {
        for i in [20., 60.] {
            for l in [10e-9, 20e-9] {
                let p = Par { idrivep: ip, idriven: i_n, dead, iload: i, lloop: l, ..base };
                row(&format!("{:3.0}/{:2.0}", dead * 1e9, l * 1e9), p, run(p, dt));
            }
        }
    }
    println!("\nlimits used: SHx slew {SH_SLEW_MAX} V/ns recommended maximum; VDS 100 V; VGS(th) minimum {VTH_MIN} V; GLx -1 V continuous, -5 V for 200 ns; GHx to SHx -5 V continuous, -10 V for 200 ns; amplifier common mode +/-150 mV.");
}
