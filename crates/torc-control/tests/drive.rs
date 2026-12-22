//! The whole drive against a simulated motor: normal operation, then one test
//! per way of turning the bridge off. Motor numbers are made up.

use core::f32::consts::TAU;
use torc_control::{a27, *};
use torc_foc::MotorParams;
use torc_motor_model::MotorSim;

const STEPS: usize = 20;
/// What the board itself draws [W]. An estimate, not a measurement.
const BOARD_WATTS: f32 = 0.5;

fn config() -> Config {
    Config {
        motor: MotorParams {
            pole_pairs: 7,
            phase_resistance: 0.1,
            phase_inductance: 100e-6,
            flux_linkage: 0.01,
        },
        encoder_offset: 0.0,
        encoder_reversed: false,
        current_bandwidth: TAU * 1000.0,
        current_slew: 50_000.0,
        limits: Limits::a27_12s(),
    }
}

/// Battery (or an open bus with only its capacitors), motor, and the drive.
struct Rig {
    drive: Drive,
    motor: MotorSim,
    v_bus: f32,
    /// Bus capacitance when the battery is disconnected.
    open_bus: Option<f32>,
    /// Without it, only `BOARD_WATTS` pulls an open bus down.
    brake_fitted: bool,
    raw: RawInputs,
    out: Outputs,
    /// Overrides the simulated encoder.
    encoder: Option<Result<u32, EncoderError>>,
    /// Stop sending new commands.
    host_silent: bool,
    /// Error of the bus reading [V].
    bus_error: f32,
}

impl Rig {
    fn with(config: Config, reset: ResetCause) -> Self {
        let zero = a27::counts::current(0.0);
        Self {
            motor: MotorSim::new(config.motor, 1e-3),
            drive: Drive::new(config, reset).unwrap(),
            v_bus: 48.0,
            open_bus: None,
            brake_fitted: true,
            raw: RawInputs {
                phase: [zero; 3],
                bus: 0,
                battery: None,
                temperature: a27::counts::temperature(30.0),
                encoder: Ok(0),
                hardware_break: false,
                driver_fault: false,
                driver_ready: false,
                clock_ok: true,
                overrun: false,
                command: Command::default(),
            },
            out: Outputs { bridge: Bridge::Off, driver_enable: false, clear_break: false, brake: 0.0 },
            encoder: None,
            host_silent: false,
            bus_error: 0.0,
        }
    }

    fn new() -> Self {
        Self::with(config(), ResetCause::Normal)
    }

    /// Up to Ready.
    fn ready() -> Self {
        let mut rig = Self::new();
        rig.run(0.3);
        rig.rest(6.0);
        assert_eq!(rig.drive.state(), State::Ready, "{:?}", rig.drive.telemetry());
        rig
    }

    /// Running at the given current.
    fn running(i_q: f32) -> Self {
        let mut rig = Self::ready();
        rig.start(i_q);
        rig
    }

    /// Let time pass for the drive only. Much faster than simulating the motor.
    fn rest(&mut self, seconds: f32) {
        for _ in 0..(seconds * a27::PWM_HZ) as u32 {
            self.out = self.drive.tick(&self.raw);
        }
    }

    fn start(&mut self, i_q: f32) {
        self.raw.command.enable = true;
        self.raw.command.i_q = i_q;
        self.run(0.005);
        assert_eq!(self.drive.state(), State::Running, "{:?}", self.drive.telemetry());
        assert!(self.bridge_on());
    }

    fn bridge_on(&self) -> bool {
        matches!(self.out.bridge, Bridge::On { .. })
    }

    fn half_period(&mut self) {
        let dt = a27::DT / 2.0 / STEPS as f32;
        // Keep the angle small, or f32 rounding of the tiny steps bends the speed.
        self.motor.theta_mech = self.motor.theta_mech.rem_euclid(TAU);
        for _ in 0..STEPS {
            let mut bridge_load = 0.0;
            match self.out.bridge {
                Bridge::On { duty, .. } => {
                    self.motor.step(duty, self.v_bus, dt);
                    bridge_load = (0..3).map(|k| duty[k] * self.motor.i_abc[k]).sum();
                }
                Bridge::Off => {
                    // Freewheeling is not modelled: the current just stops.
                    self.motor.i_abc = [0.0; 3];
                    self.motor.theta_mech += self.motor.omega * dt;
                }
            }
            if let Some(farads) = self.open_bus {
                let own_load = if self.brake_fitted {
                    self.out.brake * self.v_bus / a27::BRAKE_OHMS
                } else {
                    BOARD_WATTS / self.v_bus
                };
                self.v_bus -= (bridge_load + own_load) * dt / farads;
            }
        }
    }

    fn tick(&mut self) {
        self.half_period();
        self.raw.phase = self.motor.i_abc.map(a27::counts::current);
        self.raw.bus = a27::counts::bus_voltage(self.v_bus + self.bus_error);
        let turns = (self.motor.theta_mech / TAU).rem_euclid(1.0);
        let angle = (turns * (1u32 << 21) as f32) as u32 & 0x1F_FFFF;
        self.raw.encoder = self.encoder.unwrap_or(Ok(angle));
        // The board configures the driver one period after enabling it.
        self.raw.driver_ready = self.out.driver_enable;
        if !self.host_silent {
            self.raw.command.seq = self.raw.command.seq.wrapping_add(1);
        }
        // Duties load half a period after the sample.
        let next = self.drive.tick(&self.raw);
        self.half_period();
        self.out = next;
    }

    fn run(&mut self, seconds: f32) {
        for _ in 0..(seconds * a27::PWM_HZ) as usize {
            self.tick();
        }
    }

    /// Tick until the bridge goes off; panics after `limit` ticks.
    fn ticks_to_off(&mut self, limit: usize) -> usize {
        for n in 1..=limit {
            self.tick();
            if !self.bridge_on() {
                return n;
            }
        }
        panic!("bridge still on after {limit} ticks: {:?}", self.drive.telemetry());
    }

    fn clear(&mut self) {
        self.raw.command.clear_faults = true;
        self.tick();
        self.raw.command.clear_faults = false;
    }

    /// The bridge is off for `fault`, stays off once the cause is gone and
    /// `enable` is still set, and only comes back after an explicit clear, a
    /// new self-check and a new enable.
    fn assert_latched(&mut self, fault: Fault, remove_cause: impl FnOnce(&mut Self)) {
        assert!(!self.bridge_on());
        assert!(!self.out.driver_enable, "driver must be disabled too");
        assert_eq!(self.drive.state(), State::Faulted);
        assert!(self.drive.faults().contains(fault), "{:?}", self.drive.faults());

        remove_cause(self);
        self.motor.omega = 0.0;
        for _ in 0..(0.5 * a27::PWM_HZ) as usize {
            self.tick();
            assert!(!self.bridge_on());
            assert_eq!(self.drive.state(), State::Faulted);
        }

        // Clearing is refused while enable is set.
        self.raw.command.clear_faults = true;
        self.run(0.01);
        assert_eq!(self.drive.state(), State::Faulted);
        self.raw.command.clear_faults = false;
        self.raw.command.enable = false;
        self.run(0.01);
        assert_eq!(self.drive.state(), State::Faulted);

        self.rest(drive::REARM_TICKS as f32 * a27::DT);
        self.clear();
        assert_eq!(self.drive.state(), State::SelfCheck);
        self.run(0.3);
        self.rest(1.0);
        assert_eq!(self.drive.state(), State::Ready, "{:?}", self.drive.telemetry());
        self.start(1.0);
    }
}

// --- Normal operation ---

#[test]
fn bridge_stays_off_until_every_check_passes() {
    let mut rig = Rig::new();
    rig.raw.command.enable = true; // held from power-up: must not start by itself
    for _ in 0..(0.5 * a27::PWM_HZ) as usize {
        rig.tick();
        assert!(!rig.bridge_on());
    }
    rig.rest(6.0);
    assert!(!rig.bridge_on(), "armed by itself once the re-arm wait was over");
    assert_eq!(rig.drive.state(), State::Ready);
    rig.raw.command.enable = false;
    rig.tick();
    rig.start(2.0);
}

#[test]
fn a_failing_check_blocks_arming() {
    type Spoil = fn(&mut Rig);
    let blockers: [(&str, Spoil); 7] = [
        ("bus low", |r| r.v_bus = 12.0),
        ("input FETs off", |r| r.raw.battery = Some(a27::counts::bus_voltage(52.0))),
        ("bus high", |r| r.v_bus = 55.0),
        ("hot", |r| r.raw.temperature = a27::counts::temperature(95.0)),
        ("ntc open", |r| r.raw.temperature = 4095),
        ("no encoder", |r| r.encoder = Some(Err(EncoderError::NoReply))),
        ("no clock", |r| r.raw.clock_ok = false),
    ];
    for (name, block) in blockers {
        let mut rig = Rig::new();
        block(&mut rig);
        for _ in 0..(0.5 * a27::PWM_HZ) as usize {
            rig.tick();
            assert!(!rig.bridge_on() && !rig.out.driver_enable, "{name}");
        }
        assert_eq!(rig.drive.state(), State::SelfCheck, "{name}");
    }
}

#[test]
fn waits_for_the_bus_ramp_to_finish() {
    let mut rig = Rig::new();
    for n in 0..(0.09 * a27::PWM_HZ) as usize {
        rig.v_bus = 0.6 * n as f32 * a27::DT * 1000.0; // 0.6 V/ms
        rig.tick();
        assert!(!rig.out.driver_enable, "at {} V", rig.v_bus);
    }
}

#[test]
fn bad_current_zero_faults() {
    let mut rig = Rig::new();
    rig.motor.params.flux_linkage = 1e-9;
    for _ in 0..(0.3 * a27::PWM_HZ) as usize {
        rig.tick();
        rig.raw.phase[1] = 2048 + 200;
        // Feed the bad reading directly: the rig overwrites phase each tick.
        rig.out = rig.drive.tick(&rig.raw);
    }
    assert_eq!(rig.drive.state(), State::Faulted);
    assert!(rig.drive.faults().contains(Fault::CurrentOffset));
}

#[test]
fn current_step_settles_without_large_overshoot() {
    let mut cfg = config();
    cfg.current_slew = 9e6;
    let mut rig = Rig::with(cfg, ResetCause::Normal);
    rig.motor.inertia = 1.0; // stays near standstill
    rig.run(0.3);
    rig.rest(5.0);
    rig.raw.command.enable = true;
    rig.raw.command.i_q = 20.0;
    let mut peak = 0.0f32;
    for n in 0..240 {
        rig.tick();
        let i_q = rig.drive.telemetry().foc.i_dq[1];
        peak = peak.max(i_q);
        if n > 48 {
            assert!((i_q - 20.0).abs() < 0.5, "tick {n}: {i_q}");
        }
    }
    assert!(peak < 24.0, "peak {peak}");
}

#[test]
fn makes_torque_both_ways_and_from_any_angle() {
    for start in 0..12 {
        for sign in [1.0, -1.0] {
            let mut rig = Rig::new();
            rig.motor.theta_mech = start as f32 / 12.0 * TAU / 7.0;
            rig.run(0.3);
            rig.rest(5.0);
            rig.start(sign * 5.0);
            rig.run(0.05);
            assert!(rig.motor.omega * sign > 1.0, "omega {}", rig.motor.omega);
        }
    }
}

#[test]
fn holds_current_at_speed() {
    let mut rig = Rig::running(10.0);
    // Torque 1.5·7·0.01·10 = 1.05 N·m; load it to settle at a useful speed.
    rig.motor.friction = 1.05 / 250.0;
    rig.run(1.5);
    let t = rig.drive.telemetry();
    assert!(rig.motor.omega > 200.0, "omega {}", rig.motor.omega);
    assert!((t.speed - rig.motor.omega).abs() < 2.0, "{} vs {}", t.speed, rig.motor.omega);
    assert!((t.foc.i_dq[1] - 10.0).abs() < 0.5, "{:?}", t.foc.i_dq);
    assert!(t.foc.i_dq[0].abs() < 0.5, "{:?}", t.foc.i_dq);
}

#[test]
fn unmeasurable_leg_is_ignored() {
    let mut rig = Rig::running(10.0);
    for _ in 0..2400 {
        rig.half_period();
        rig.raw.phase = rig.motor.i_abc.map(a27::counts::current);
        if let Bridge::On { unsampled, .. } = rig.out.bridge {
            rig.raw.phase[unsampled] = 4095;
        }
        rig.raw.bus = a27::counts::bus_voltage(rig.v_bus);
        rig.raw.encoder = Ok(((rig.motor.theta_mech / TAU).rem_euclid(1.0) * 2_097_152.0) as u32);
        rig.raw.command.seq += 1;
        let next = rig.drive.tick(&rig.raw);
        rig.half_period();
        rig.out = next;
        assert!(rig.bridge_on(), "{:?}", rig.drive.faults());
    }
}

#[test]
fn disabling_turns_the_bridge_off_at_once() {
    let mut rig = Rig::running(10.0);
    rig.raw.command.enable = false;
    rig.tick();
    assert!(!rig.bridge_on());
    assert_eq!(rig.drive.state(), State::Ready);
}

#[test]
fn same_inputs_give_same_outputs() {
    let mut a = Rig::running(10.0);
    let mut twin = a.drive.clone();
    for _ in 0..1000 {
        a.tick();
        assert_eq!(twin.tick(&a.raw), a.out);
    }
}

// --- Limits ---

#[test]
fn reference_is_capped_then_folds_back() {
    let mut rig = Rig::ready();
    rig.motor.inertia = 1e3;
    rig.start(500.0);
    assert!((rig.drive.telemetry().i_q_ref - 60.0).abs() < 0.1);
    assert!(rig.bridge_on());
    rig.run(25.0);
    let i = rig.drive.telemetry().i_q_ref;
    assert!((39.0..42.5).contains(&i), "after folding back: {i}");
}

#[test]
fn heat_reduces_current() {
    let mut rig = Rig::ready();
    rig.motor.inertia = 1e3;
    rig.start(30.0);
    rig.raw.temperature = a27::counts::temperature(94.0);
    rig.run(0.1);
    let i = rig.drive.telemetry().i_q_ref;
    assert!((15.0..29.0).contains(&i), "{i}");
}

/// Brake a spinning rotor with nothing on the bus but capacitors. Returns the
/// highest bus voltage.
fn regenerate_into(farads: f32, i_q: f32) -> (Rig, f32) {
    let mut rig = Rig::ready();
    rig.motor.omega = 300.0;
    rig.run(0.01);
    rig.start(0.0);
    rig.open_bus = Some(farads);
    rig.raw.command.i_q = i_q;
    let mut highest = 0.0f32;
    for _ in 0..4800 {
        rig.tick();
        highest = highest.max(rig.v_bus);
    }
    (rig, highest)
}

#[test]
fn regeneration_tapers_as_the_bus_rises() {
    // 1 mF, about ten times what the board carries.
    let (rig, highest) = regenerate_into(1e-3, -10.0);
    assert!(highest > 52.0, "the test never reached the taper: {highest}");
    assert!(highest < 56.0, "bus reached {highest} V");
    assert_eq!(rig.drive.state(), State::Running);
}

/// Not a protection claim: with only the board's own capacitance (about 92 µF
/// nominal) the taper is too slow to hold the bus, except at 5 A. The drive must
/// at least notice and shut down. The peaks printed here are too low, because the
/// rig leaves out the winding energy that follows a shutdown.
#[test]
fn open_bus_on_board_capacitance_ends_in_a_fault() {
    let (rig, highest) = regenerate_into(92e-6, -5.0);
    assert_eq!(rig.drive.state(), State::Running, "peak {highest} V");
    assert!(highest < 56.0, "{highest}");
    for i_q in [-10.0, -20.0, -40.0] {
        let (rig, highest) = regenerate_into(92e-6, i_q);
        println!("i_q {i_q} A: bus peaked at {highest:.1} V");
        assert_eq!(rig.drive.state(), State::Faulted, "peak {highest} V");
        assert!(rig.drive.faults().contains(Fault::OverVoltage));
    }
}

/// Brake a frictionless rotor on a bench supply that cannot absorb current, on a
/// board without a brake resistor, for half a second. The host never lets go of
/// enable. Returns how often the bridge started and the highest bus voltage.
fn brake_into_a_bench_supply(farads: f32, i_q: f32) -> (Rig, u32, f32) {
    let mut rig = Rig::ready();
    rig.brake_fitted = false;
    rig.motor.friction = 0.0;
    rig.motor.omega = 300.0;
    rig.run(0.01);
    rig.start(0.0);
    rig.open_bus = Some(farads);
    rig.raw.command.i_q = i_q;
    let (mut starts, mut highest) = (1, 0.0f32);
    for _ in 0..12_000 {
        let was_on = rig.bridge_on();
        rig.tick();
        rig.v_bus = rig.v_bus.max(48.0);
        highest = highest.max(rig.v_bus);
        starts += (rig.bridge_on() && !was_on) as u32;
    }
    println!("{:.0} uF, {i_q} A: {highest:.1} V, {:?}", farads * 1e6, rig.drive.state());
    (rig, starts, highest)
}

#[test]
fn a_supply_that_cannot_absorb_current_ends_in_a_coast() {
    // Gentle enough for the capacitance: the taper takes the torque away and the
    // drive keeps running.
    for (farads, i_q) in [(92e-6, -2.0), (330e-6, -5.0), (1e-3, -20.0)] {
        let (rig, _, highest) = brake_into_a_bench_supply(farads, i_q);
        assert_eq!(rig.drive.state(), State::Running, "{highest} V");
        assert!(rig.drive.telemetry().i_q_ref.abs() < 0.1);
        assert!(rig.motor.omega > 290.0, "still turning: {}", rig.motor.omega);
    }
    // Too hard: one fault, and the bridge stays off although enable is still set.
    for (farads, i_q) in [(92e-6, -40.0), (330e-6, -40.0), (1e-3, -40.0)] {
        let (rig, starts, highest) = brake_into_a_bench_supply(farads, i_q);
        assert_eq!((rig.drive.state(), starts), (State::Faulted, 1), "{highest} V");
        assert!(rig.drive.faults().contains(Fault::OverVoltage));
        assert!(rig.motor.omega > 290.0, "still turning: {}", rig.motor.omega);
    }
}

/// Following the slew limit, the taper let the bus reach 61.4 V here.
#[test]
fn the_taper_does_not_wait_for_the_slew_limit() {
    let (_, _, highest) = brake_into_a_bench_supply(92e-6, -40.0);
    assert!(highest < 60.0, "{highest} V");
}

// --- Every way to turn off ---

#[test]
fn hardware_break_latches() {
    let mut rig = Rig::running(5.0);
    rig.raw.hardware_break = true;
    assert_eq!(rig.ticks_to_off(1), 1);
    assert!(!rig.out.clear_break, "the break must not be cleared by itself");
    rig.assert_latched(Fault::HardwareBreak, |r| r.raw.hardware_break = false);
}

#[test]
fn break_latch_is_never_released_while_faulted() {
    let mut rig = Rig::running(5.0);
    rig.raw.hardware_break = true;
    for _ in 0..24_000 {
        rig.tick();
        assert!(!rig.out.clear_break && !rig.bridge_on());
    }
}

#[test]
fn driver_fault_latches() {
    let mut rig = Rig::running(5.0);
    rig.raw.driver_fault = true;
    assert_eq!(rig.ticks_to_off(1), 1);
    rig.assert_latched(Fault::GateDriver, |r| r.raw.driver_fault = false);
}

#[test]
fn overcurrent_latches() {
    // A winding short: the real inductance is far below the configured one.
    let mut rig = Rig::running(5.0);
    rig.motor.i_abc = [80.0, -40.0, -40.0];
    let off = rig.ticks_to_off(1);
    assert_eq!(off, 1);
    rig.assert_latched(Fault::OverCurrent, |_| {});
}

#[test]
fn overcurrent_is_caught_on_every_leg_and_sign() {
    for leg in 0..3 {
        for sign in [1.0, -1.0] {
            let mut rig = Rig::running(5.0);
            rig.motor.i_abc = [-40.0 * sign; 3];
            rig.motor.i_abc[leg] = 80.0 * sign;
            rig.ticks_to_off(1);
            assert!(rig.drive.faults().contains(Fault::OverCurrent), "leg {leg} sign {sign}");
        }
    }
}

#[test]
fn overvoltage_latches() {
    let mut rig = Rig::running(5.0);
    rig.v_bus = 57.0;
    assert_eq!(rig.ticks_to_off(2), 2);
    assert!(rig.out.brake > 0.0, "the brake must keep working after a fault");
    rig.assert_latched(Fault::OverVoltage, |r| r.v_bus = 48.0);
}

#[test]
fn undervoltage_latches() {
    let mut rig = Rig::running(5.0);
    rig.v_bus = 18.0;
    assert_eq!(rig.ticks_to_off(24), 24);
    rig.assert_latched(Fault::UnderVoltage, |r| r.v_bus = 48.0);
}

#[test]
fn overtemperature_latches() {
    let mut rig = Rig::running(5.0);
    rig.raw.temperature = a27::counts::temperature(105.0);
    rig.ticks_to_off(2400);
    rig.assert_latched(Fault::OverTemperature, |r| r.raw.temperature = a27::counts::temperature(30.0));
}

#[test]
fn broken_temperature_sensor_latches() {
    for counts in [0, 4095] {
        let mut rig = Rig::running(5.0);
        rig.raw.temperature = counts;
        rig.ticks_to_off(2400);
        let faults = rig.drive.faults();
        // A short passes through "very hot" on its way to "broken".
        assert!(faults.contains(Fault::TemperatureSensor) || faults.contains(Fault::OverTemperature));
    }
}

#[test]
fn encoder_loss_latches() {
    let errors =
        [EncoderError::NoReply, EncoderError::Crc, EncoderError::WeakMagnet, EncoderError::Sensor];
    for error in errors {
        let mut rig = Rig::running(5.0);
        rig.encoder = Some(Err(error));
        // Three misses are ridden through, the fourth trips.
        assert_eq!(rig.ticks_to_off(4), 4);
        rig.assert_latched(Fault::EncoderLost, |r| r.encoder = None);
    }
}

#[test]
fn short_encoder_dropout_is_ridden_through() {
    let mut rig = Rig::running(5.0);
    rig.encoder = Some(Err(EncoderError::Crc));
    rig.run(3.0 / a27::PWM_HZ + 1e-6);
    rig.encoder = None;
    rig.run(0.05);
    assert!(rig.bridge_on());
}

#[test]
fn silent_host_latches() {
    let mut rig = Rig::running(5.0);
    rig.host_silent = true;
    let ticks = rig.ticks_to_off(3000);
    assert!((2400..2404).contains(&ticks), "{ticks}");
    rig.assert_latched(Fault::CommandTimeout, |r| r.host_silent = false);
}

#[test]
fn bad_command_latches() {
    for bad in [f32::NAN, f32::INFINITY] {
        let mut rig = Rig::running(5.0);
        rig.raw.command.i_q = bad;
        assert_eq!(rig.ticks_to_off(1), 1);
        rig.assert_latched(Fault::BadNumber, |r| r.raw.command.i_q = 0.0);
    }
}

#[test]
fn overrun_latches() {
    let mut rig = Rig::running(5.0);
    rig.raw.overrun = true;
    assert_eq!(rig.ticks_to_off(1), 1);
    rig.assert_latched(Fault::Overrun, |r| r.raw.overrun = false);
}

#[test]
fn lost_clock_latches() {
    let mut rig = Rig::running(5.0);
    rig.raw.clock_ok = false;
    assert_eq!(rig.ticks_to_off(1), 1);
    rig.assert_latched(Fault::Clock, |r| r.raw.clock_ok = true);
}

/// A host that holds clear_faults high must not turn a latch into a retry.
#[test]
fn holding_clear_does_not_auto_clear() {
    let mut rig = Rig::ready();
    rig.raw.command.clear_faults = true;
    rig.run(0.01);
    rig.raw.driver_fault = true;
    rig.tick();
    rig.raw.driver_fault = false;
    rig.run(0.5);
    assert_eq!(rig.drive.state(), State::Faulted);
}

#[test]
fn open_input_latches() {
    let mut rig = Rig::new();
    rig.raw.battery = Some(a27::counts::bus_voltage(48.0));
    rig.run(0.3);
    rig.rest(5.0);
    rig.start(5.0);
    rig.raw.battery = Some(a27::counts::bus_voltage(44.0));
    assert_eq!(rig.ticks_to_off(240), 240);
    rig.assert_latched(Fault::InputOpen, |r| r.raw.battery = Some(a27::counts::bus_voltage(48.0)));
}

#[test]
fn watchdog_reset_needs_a_clear() {
    let mut rig = Rig::with(config(), ResetCause::Watchdog);
    rig.raw.command.enable = true;
    rig.tick();
    rig.assert_latched(Fault::Watchdog, |_| {});
}

// --- Configuration ---

#[test]
fn unsafe_configurations_are_rejected() {
    type Spoil = fn(&mut Config);
    let cases: [(Spoil, ConfigError); 9] = [
        (|c| c.motor.pole_pairs = 0, ConfigError::Motor),
        (|c| c.motor.phase_resistance = f32::NAN, ConfigError::Motor),
        (|c| c.current_bandwidth = 1e6, ConfigError::Loop),
        (|c| c.limits.current_trip = 75.0, ConfigError::Current),
        (|c| c.limits.current_peak = 68.0, ConfigError::Current),
        (|c| c.limits.bus_over = 61.0, ConfigError::Bus),
        (|c| c.limits.bus_over = f32::NAN, ConfigError::Bus),
        (|c| c.limits.regen_taper = (52.0, 57.0), ConfigError::Bus),
        (|c| c.limits.temperature = (100.0, 85.0), ConfigError::Temperature),
    ];
    for (n, (spoil, want)) in cases.into_iter().enumerate() {
        let mut cfg = config();
        spoil(&mut cfg);
        assert_eq!(Drive::new(cfg, ResetCause::Normal).err(), Some(want), "case {n}");
    }
}

/// A reset must not hand the brake a fresh energy budget: the resistors are
/// still hot. Bus stuck at 55 V, resets at every kind of interval.
#[test]
fn repeated_resets_cannot_cook_the_brake() {
    const SECONDS: f32 = 30.0;
    let watts = 55.0 * 55.0 / a27::BRAKE_OHMS;
    for interval in [0.05, 0.5, 1.6, 1.8, 2.5, 7.0f32] {
        for cause in [ResetCause::Normal, ResetCause::Watchdog] {
            let mut rig = Rig::with(config(), cause);
            rig.raw.bus = a27::counts::bus_voltage(55.0);
            let per_boot = (interval * a27::PWM_HZ) as u32;
            let (mut on, mut pulse, mut longest) = (0.0f32, 0.0f32, 0.0f32);
            for tick in 0..(SECONDS * a27::PWM_HZ) as u32 {
                if tick % per_boot == 0 {
                    rig.drive = Drive::new(config(), cause).unwrap();
                }
                let duty = rig.drive.tick(&rig.raw).brake;
                on += duty * a27::DT;
                pulse = if duty > 0.0 { pulse + a27::DT } else { 0.0 };
                longest = longest.max(pulse);
            }
            let average = on * watts / SECONDS;
            assert!(average <= 2.0 * a27::BRAKE_RESISTORS, "{average} W, reset every {interval} s, {cause:?}");
            assert!(longest <= 0.5, "{longest} s, reset every {interval} s, {cause:?}");
        }
    }
}

// --- Re-arming ---

/// Runs a host that always asks to clear and to run, as fast as it can, against
/// a cause that returns 5 ms after every start. Returns the times [s] at which
/// the bridge turned on.
fn hammer(rig: &mut Rig, seconds: f32, cause: impl Fn(&mut RawInputs, bool)) -> Vec<f32> {
    let (mut starts, mut on_for) = (vec![], 0);
    for tick in 0..(seconds * a27::PWM_HZ) as u32 {
        rig.raw.command.seq += 1;
        rig.raw.command.i_q = 0.0;
        // Every pattern of enable and clear, changing each tick.
        rig.raw.command.enable = rig.bridge_on() || tick & 1 != 0;
        rig.raw.command.clear_faults = tick & 2 != 0;
        rig.raw.driver_ready = rig.out.driver_enable;
        cause(&mut rig.raw, on_for > 120);
        let was_on = rig.bridge_on();
        rig.out = rig.drive.tick(&rig.raw);
        on_for = if rig.bridge_on() { on_for + 1 } else { 0 };
        if rig.bridge_on() && !was_on {
            starts.push(tick as f32 * a27::DT);
        }
    }
    starts
}

#[test]
fn a_hammering_host_gets_three_tries_then_none() {
    let over_voltage = |raw: &mut RawInputs, now: bool| {
        raw.bus = a27::counts::bus_voltage(if now { 57.0 } else { 48.0 });
    };
    let over_current = |raw: &mut RawInputs, now: bool| {
        raw.phase = [a27::counts::current(if now { 68.5 } else { 0.0 }); 3];
    };
    let hardware = |raw: &mut RawInputs, now: bool| raw.hardware_break = now;
    let causes: [&dyn Fn(&mut RawInputs, bool); 3] = [&over_voltage, &over_current, &hardware];
    for cause in causes {
        let mut rig = Rig::new();
        rig.raw.bus = a27::counts::bus_voltage(48.0);
        let starts = hammer(&mut rig, 200.0, cause);
        assert_eq!(starts.len(), 3, "{starts:?}");
        assert!(starts[0] >= 4.99, "armed {} s after a reset", starts[0]);
        assert!(starts.windows(2).all(|s| s[1] - s[0] >= 5.0), "{starts:?}");
        assert!(rig.drive.faults().contains(Fault::LockedOut));
        assert!(!rig.out.driver_enable);
    }
}

#[test]
fn faults_far_apart_do_not_lock_the_drive() {
    let mut rig = Rig::ready();
    for _ in 0..5 {
        rig.start(1.0);
        rig.raw.hardware_break = true;
        rig.tick();
        assert_eq!(rig.drive.state(), State::Faulted);
        assert!(!rig.drive.faults().contains(Fault::LockedOut));
        rig.raw.hardware_break = false;
        rig.raw.command.enable = false;
        rig.motor.omega = 0.0;
        rig.rest(61.0);
        rig.clear();
        rig.run(0.3);
        rig.rest(1.0);
    }
}

/// Disabling at high current dumps as much energy as a fault. At low current
/// there is nothing to wait for.
#[test]
fn re_enabling_waits_only_after_a_stop_at_high_current() {
    for (i_q, waits) in [(2.0, false), (30.0, true)] {
        let mut rig = Rig::running(i_q);
        rig.raw.command.enable = false;
        rig.tick();
        assert!(!rig.bridge_on());
        rig.raw.command.enable = true;
        rig.run(0.01);
        assert_eq!(!rig.bridge_on(), waits, "{i_q} A");
        rig.raw.command.enable = false;
        rig.motor.omega = 0.0;
        rig.tick();
        rig.rest(5.0);
        rig.start(1.0);
    }
}

#[test]
fn never_arms_above_the_clear_level() {
    let mut rig = Rig::ready();
    rig.v_bus = 55.0; // below the fault level, so the drive stays ready
    rig.raw.command.enable = true;
    rig.run(0.05);
    assert_eq!(rig.drive.state(), State::Ready);
    assert!(!rig.bridge_on());
    rig.v_bus = 48.0;
    rig.run(0.01);
    assert!(rig.bridge_on());
}

#[test]
fn a_remembered_lock_out_cannot_be_cleared() {
    let mut rig = Rig::new();
    rig.raw.bus = a27::counts::bus_voltage(48.0);
    rig.drive.lock_out();
    assert_eq!(hammer(&mut rig, 30.0, |_, _| {}), []);
    assert_eq!(rig.drive.state(), State::Faulted);
}

/// Found by the multisim worker: above about 2100 rad/s electrical the speed
/// tracker never locked, so a coasting motor blocked every restart.
#[test]
fn self_check_passes_while_the_motor_coasts_fast() {
    for omega in [-800.0, 800.0] {
        let mut rig = Rig::new();
        rig.motor.omega = omega; // 5600 rad/s electrical
        rig.run(0.3);
        assert_eq!(rig.drive.state(), State::Ready, "{:?}", rig.drive.telemetry());
        assert!((rig.drive.telemetry().speed - omega).abs() < 5.0);
    }
}

// --- Bus levels ---

/// Real bus voltages at which each step happens as the bus rises slowly while
/// the motor brakes at full current: taper starts, regeneration gone, brake
/// starts, brake full, fault.
fn bus_steps(bus_error: f32) -> [f32; 5] {
    let mut rig = Rig::ready();
    rig.bus_error = bus_error;
    rig.motor.inertia = 1e3; // holds its speed
    rig.motor.omega = 50.0;
    rig.run(0.01);
    rig.start(-60.0);
    rig.run(0.005);
    let mut steps = [None; 5];
    while rig.drive.state() == State::Running {
        rig.v_bus += 10.0 * a27::DT;
        assert!(rig.v_bus < 60.0, "no fault: {steps:?}");
        rig.tick();
        let i_q = rig.drive.telemetry().i_q_ref;
        let brake = rig.out.brake;
        let faulted = rig.drive.state() == State::Faulted;
        for (step, now) in steps.iter_mut().zip([i_q > -59.0, i_q >= 0.0, brake > 0.0, brake >= 1.0, faulted]) {
            if now {
                step.get_or_insert(rig.v_bus);
            }
        }
    }
    assert!(rig.drive.faults().contains(Fault::OverVoltage));
    steps.map(|s| s.unwrap_or_else(|| panic!("a step never came: {steps:?}")))
}

#[test]
fn bus_steps_keep_their_order_at_both_ends_of_the_reading_error() {
    const FULL_PACK: f32 = 50.4;
    for bus_error in [-a27::BUS_ERROR, 0.0, a27::BUS_ERROR] {
        let steps = bus_steps(bus_error);
        println!("reading off by {bus_error:+.1} V: {steps:.2?}");
        assert!(steps.windows(2).all(|s| s[0] < s[1]), "{steps:?}");
        for (step, reading) in steps.into_iter().zip([50.5, 52.5, 53.0, 55.0, 56.0]) {
            assert!((step + bus_error - reading).abs() < 0.1, "{steps:?}, off by {bus_error}");
        }
        let [_, _, brake, _, fault] = steps;
        assert!(brake > FULL_PACK, "a full pack must not run the brake: {steps:?}");
        assert!(fault < a27::BUS_CLAMP, "the fault must come before the clamp: {steps:?}");
    }
}
