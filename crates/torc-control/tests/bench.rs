//! Current along a fixed angle, and finding out how the encoder is mounted.
//! Needs `--features bench`. Motor numbers are made up.

use core::f32::consts::TAU;
use torc_control::bench::{FixedAngle, MAX_CURRENT, MAX_TICKS};
use torc_control::mounting::{find, Mounting, MountingError, Sample};
use torc_control::{a27, *};
use torc_foc::MotorParams;
use torc_motor_model::MotorSim;

const STEPS: usize = 6;
const POLE_PAIRS: u8 = 7;

fn config() -> Config {
    Config {
        motor: MotorParams {
            pole_pairs: POLE_PAIRS,
            phase_resistance: 0.1,
            phase_inductance: 100e-6,
            flux_linkage: 0.01,
        },
        encoder_offset: 0.0,
        encoder_reversed: false,
        current_bandwidth: 3000.0,
        current_slew: 20_000.0,
        speed_trip: 400.0,
        motor_limit: MotorLimit { hold: 60.0, peak: 60.0, seconds: 1.0 },
        bus_scale: 1.0,
        limits: Limits::a27_12s(),
    }
}

struct Bench {
    drive: Drive,
    motor: MotorSim,
    out: Outputs,
    seq: u32,
    enable: bool,
    i_q: f32,
    request: Option<FixedAngle>,
    /// What the encoder reads for a mechanical angle [rad].
    mount: fn(f32) -> f32,
    swapped: bool,
    /// Friction that does not depend on speed [N·m].
    friction: f32,
    blocked: bool,
    v_bus: f32,
}

impl Bench {
    fn ready(config: Config, theta: f32) -> Self {
        Self::mounted(config, theta, |angle| angle, false)
    }

    fn mounted(config: Config, theta: f32, mount: fn(f32) -> f32, swapped: bool) -> Self {
        let mut bench = Self {
            drive: Drive::new(config, ResetCause::Normal).unwrap(),
            motor: MotorSim::new(config.motor, 1e-3),
            out: Outputs { bridge: Bridge::Off, driver_enable: false, clear_break: false, brake: 0.0 },
            seq: 0,
            enable: false,
            i_q: 0.0,
            request: None,
            mount,
            swapped,
            friction: 0.015,
            blocked: false,
            v_bus: 48.0,
        };
        bench.motor.theta_mech = theta;
        bench.run(5.3);
        assert_eq!(bench.drive.state(), State::Ready, "{:?}", bench.drive.telemetry());
        bench
    }

    fn half_period(&mut self) {
        let dt = a27::DT / 2.0 / STEPS as f32;
        let Bridge::On { mut duty, .. } = self.out.bridge else {
            self.motor.i_abc = [0.0; 3];
            self.motor.omega = 0.0;
            return;
        };
        if self.swapped {
            duty.swap(1, 2);
        }
        self.motor.theta_mech = self.motor.theta_mech.rem_euclid(TAU);
        for _ in 0..STEPS {
            self.motor.load_torque = self.friction * (self.motor.omega / 0.02).clamp(-1.0, 1.0);
            self.motor.step(duty, self.v_bus, dt);
            if self.blocked {
                self.motor.omega = 0.0;
            }
        }
    }

    fn tick(&mut self) {
        self.half_period();
        let mut phase = self.motor.i_abc.map(a27::counts::current);
        if self.swapped {
            phase.swap(1, 2);
        }
        let turns = ((self.mount)(self.motor.theta_mech) / TAU).rem_euclid(1.0);
        let raw = RawInputs {
            phase,
            bus: a27::counts::bus_voltage(self.v_bus),
            battery: None,
            temperature: a27::counts::temperature(30.0),
            encoder: Ok((turns * (1u32 << 21) as f32) as u32 & 0x1F_FFFF),
            hardware_break: false,
            driver_fault: false,
            driver_ready: self.out.driver_enable,
            clock_ok: true,
            overrun: false,
            command: Command { seq: self.seq, enable: self.enable, clear_faults: false, i_q: self.i_q },
        };
        self.seq += 1;
        self.drive.fix_angle(self.request);
        let next = self.drive.tick(&raw);
        self.half_period();
        self.out = next;
    }

    fn run(&mut self, seconds: f32) {
        for _ in 0..(seconds * a27::PWM_HZ) as usize {
            self.tick();
        }
    }

    fn ask(&mut self, angle: f32, current: f32) {
        self.request = Some(FixedAngle { seq: self.seq, angle: angle.rem_euclid(TAU), current });
    }

    fn on(&self) -> bool {
        matches!(self.out.bridge, Bridge::On { .. })
    }

    /// One and a quarter electrical turns forwards and back.
    fn sweep(&mut self, current: f32) -> Vec<Sample> {
        self.enable = true;
        let mut samples = vec![];
        for n in (0..=10).chain((0..10).rev()) {
            let field = n as f32 / 8.0 * TAU;
            for _ in 0..25 {
                self.ask(field, current);
                self.run(if n == 0 && samples.is_empty() { 0.02 } else { 0.008 });
            }
            assert!(self.on(), "{:?}", self.drive.telemetry());
            samples.push(Sample { field, encoder: self.drive.telemetry().encoder });
        }
        self.enable = false;
        self.tick();
        samples
    }
}

fn near(a: f32, b: f32) -> f32 {
    ((a - b + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0).abs()
}

/// Find the mounting, then let a drive with the result push the motor.
fn found_and_usable(mount: fn(f32) -> f32, swapped: bool, theta: f32) -> Mounting {
    let mut bench = Bench::mounted(config(), theta, mount, swapped);
    let found = find(POLE_PAIRS, &bench.sweep(2.0)).unwrap();

    let Mounting { encoder_offset, encoder_reversed } = found;
    let right = Config { encoder_offset, encoder_reversed, ..config() };
    let mut fixed = Bench::mounted(right, theta, mount, swapped);
    fixed.run(0.01);
    fixed.enable = true;
    fixed.i_q = 5.0;
    fixed.run(0.15);
    assert!(fixed.on(), "{:?}", fixed.drive.telemetry());
    let speed = fixed.drive.telemetry().speed;
    // 0.52 N·m on 1e-3 kg·m², less friction, for 0.15 s with the right angle.
    assert!(speed > 30.0, "{found:?}: only {speed} rad/s");
    found
}

#[test]
fn finds_a_right_mounting() {
    for theta in [0.0, 0.3, 0.7] {
        let found = found_and_usable(|a| a, false, theta);
        println!("{found:?}");
        assert!(!found.encoder_reversed && near(found.encoder_offset, 0.0) < 0.05, "{found:?}");
    }
}

#[test]
fn finds_an_offset_of_half_a_turn() {
    let found = found_and_usable(|a| a + TAU / 14.0, false, 0.3);
    println!("{found:?}");
    assert!(!found.encoder_reversed && near(found.encoder_offset, TAU / 2.0) < 0.05, "{found:?}");
}

#[test]
fn finds_a_reversed_encoder() {
    let found = found_and_usable(|a| 0.2 - a, false, 0.3);
    println!("{found:?}");
    assert!(found.encoder_reversed && near(found.encoder_offset, -1.4) < 0.05, "{found:?}");
}

/// Swapped phases turn the field round. Reversing the encoder makes up for it.
#[test]
fn finds_swapped_phases() {
    let found = found_and_usable(|a| a, true, 0.3);
    println!("{found:?}");
    assert!(found.encoder_reversed);
}

#[test]
fn wrong_motor_data_and_dead_encoders_are_refused() {
    let mut bench = Bench::ready(config(), 0.3);
    let samples = bench.sweep(2.0);
    assert!(matches!(find(5, &samples), Err(MountingError::PolePairs(n)) if (n - 7.0).abs() < 0.3));
    assert_eq!(find(7, &samples[..8]), Err(MountingError::TooShort));
    let stuck: Vec<_> = samples.iter().map(|s| Sample { encoder: 5, ..*s }).collect();
    assert_eq!(find(7, &stuck), Err(MountingError::NotTurning));
    let mut one_off = samples.clone();
    one_off[4].encoder = one_off[4].encoder.wrapping_add(1 << 28);
    assert_eq!(find(7, &one_off), Err(MountingError::Scattered));

    let mut bench = Bench::ready(config(), 0.3);
    bench.blocked = true;
    assert_eq!(find(7, &bench.sweep(2.0)), Err(MountingError::NotTurning));
}

#[test]
fn current_has_its_own_limit() {
    let mut bench = Bench::ready(config(), 0.3);
    bench.enable = true;
    let mut highest = 0.0f32;
    for n in 0..100 {
        bench.ask(n as f32 * 0.05, 50.0);
        for _ in 0..240 {
            bench.tick();
            highest = highest.max(bench.motor.i_abc.iter().fold(0.0, |m, i| m.max(i.abs())));
        }
    }
    println!("asked for 50 A, got at most {highest:.2} A");
    assert!(bench.on() && highest > 2.5 && highest < 1.1 * MAX_CURRENT);
}

#[test]
fn time_is_limited_and_enable_must_go_low() {
    let mut bench = Bench::ready(config(), 0.3);
    bench.blocked = true;
    bench.enable = true;
    let mut on = 0;
    for _ in 0..MAX_TICKS + 4800 {
        bench.ask(0.0, 1.0);
        bench.tick();
        on += bench.on() as u32;
    }
    assert!(!bench.on());
    assert!((MAX_TICKS - 1..=MAX_TICKS + 1).contains(&on), "{on}");
    bench.enable = false;
    bench.ask(0.0, 1.0);
    bench.tick();
    bench.enable = true;
    bench.tick();
    assert!(bench.on());
}

#[test]
fn a_silent_or_unclear_host_turns_it_off() {
    type Spoil = fn(&mut Bench);
    let cases: [(Spoil, usize); 4] = [
        (|_| {}, 2410), // the same request over and over
        (|b| b.request = None, 2),
        (|b| b.i_q = 1.0, 2),
        (|b| b.ask(f32::NAN, 1.0), 2),
    ];
    for (n, (spoil, limit)) in cases.into_iter().enumerate() {
        let mut bench = Bench::ready(config(), 0.3);
        bench.enable = true;
        bench.ask(0.0, 1.0);
        bench.run(0.05);
        assert!(bench.on());
        spoil(&mut bench);
        let ticks = (0..).take_while(|_| { bench.tick(); bench.on() }).take(5000).count();
        assert!(ticks <= limit, "case {n}: {ticks}");
        bench.run(0.05);
        assert!(!bench.on(), "case {n} came back by itself");
    }
}

fn low_energy(amps: u8, v_bus: f32) -> Bench {
    let config = Config { limits: Limits::bench(amps), ..config() };
    let mut bench = Bench::ready(config, 0.3);
    bench.blocked = true;
    bench.v_bus = v_bus;
    bench.run(0.2);
    bench.enable = true;
    bench
}

#[test]
fn every_bench_current_is_a_valid_configuration() {
    for amps in 1..=30 {
        let config = Config { limits: Limits::bench(amps), ..config() };
        assert!(config.validate().is_ok(), "{amps} A");
    }
}

#[test]
fn bench_limits_hold_the_current_down() {
    for (amps, v_bus) in [(2, 26.0), (5, 26.0), (10, 48.0)] {
        let mut bench = low_energy(amps, v_bus);
        bench.i_q = 60.0;
        bench.run(0.05);
        assert!(bench.on(), "{amps} A at {v_bus} V: {:?}", bench.drive.telemetry());
        let i = bench.drive.telemetry().foc.i_dq[1];
        assert!((i - amps as f32).abs() < 0.3, "{i} A instead of {amps}");
    }
}

#[test]
fn bench_limits_fold_back_to_what_a_board_holds() {
    let mut bench = low_energy(30, 48.0);
    bench.i_q = 30.0;
    bench.run(0.5);
    assert!(bench.drive.telemetry().i_q_ref > 29.0);
    bench.run(8.0);
    let i = bench.drive.telemetry().i_q_ref;
    assert!(bench.on() && (14.5..16.5).contains(&i), "{i} A");
}

#[test]
fn bench_bus_levels_trip_early() {
    for (v_bus, fault) in [(22.0, Fault::UnderVoltage), (52.5, Fault::OverVoltage)] {
        let mut bench = low_energy(2, 48.0);
        bench.run(0.01);
        assert!(bench.on());
        bench.v_bus = v_bus;
        bench.run(0.01);
        assert!(!bench.on() && bench.drive.faults().contains(fault), "{:?}", bench.drive.faults());
    }
}
