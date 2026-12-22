//! The whole drive against a simulated motor: normal operation, then one test
//! per way of turning the bridge off. Motor numbers are made up.

use core::f32::consts::TAU;
use torc_control::{a27, *};
use torc_foc::MotorParams;
use torc_motor_model::MotorSim;

const STEPS: usize = 20;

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
        speed_trip: 450.0,
        motor_limit: MotorLimit { hold: 60.0, peak: 60.0, seconds: 1.0 },
        bus_scale: 1.0,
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
    raw: RawInputs,
    out: Outputs,
    /// Overrides the simulated encoder.
    encoder: Option<Result<u32, EncoderError>>,
    /// Stop sending new commands.
    host_silent: bool,
    /// What the encoder reads for a mechanical angle [rad].
    mount: fn(f32) -> f32,
    /// Phases V and W swapped between board and motor.
    swapped: bool,
    /// Voltage each phase loses to dead time [V].
    dead_volts: f32,
}

impl Rig {
    fn with(config: Config, reset: ResetCause) -> Self {
        let zero = a27::counts::current(0.0);
        Self {
            motor: MotorSim::new(config.motor, 1e-3),
            drive: Drive::new(config, reset).unwrap(),
            v_bus: 48.0,
            open_bus: None,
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
            mount: |angle| angle,
            swapped: false,
            dead_volts: 0.0,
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

    /// Up to Ready with the motor already turning, held at that speed by a load.
    fn spinning(config: Config, omega: f32) -> Self {
        let mut rig = Self::with(config, ResetCause::Normal);
        rig.motor.inertia = 1.0;
        rig.motor.friction = 0.0;
        rig.motor.omega = omega;
        rig.run(0.3);
        // Skip the re-arm wait without losing the encoder: tell it the truth.
        rig.run(5.0);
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
                Bridge::On { mut duty, .. } => {
                    if self.swapped {
                        duty.swap(1, 2);
                    }
                    for (d, i) in duty.iter_mut().zip(self.motor.i_abc) {
                        *d -= (i / 0.2).clamp(-1.0, 1.0) * self.dead_volts / self.v_bus;
                    }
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
                let brake_load = self.out.brake * self.v_bus / a27::BRAKE_OHMS;
                self.v_bus -= (bridge_load + brake_load) * dt / farads;
            }
        }
    }

    fn tick(&mut self) {
        self.half_period();
        self.raw.phase = self.motor.i_abc.map(a27::counts::current);
        if self.swapped {
            self.raw.phase.swap(1, 2);
        }
        self.raw.bus = a27::counts::bus_voltage(self.v_bus);
        let turns = ((self.mount)(self.motor.theta_mech) / TAU).rem_euclid(1.0);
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

/// A winding that takes far less than the board.
fn small_motor() -> Config {
    let motor_limit = MotorLimit { hold: 5.0, peak: 20.0, seconds: 3.0 };
    Config { motor_limit, ..config() }
}

/// Current in the winding, whatever its direction [A].
fn amplitude(rig: &Rig) -> f32 {
    let [d, q] = rig.drive.telemetry().foc.i_dq;
    d.hypot(q)
}

/// Joint held still against its load: the motor's own limit ends the peak in
/// time and leaves what the winding takes for ever.
#[test]
fn a_stalled_motor_keeps_only_its_holding_current() {
    let mut rig = Rig::with(small_motor(), ResetCause::Normal);
    rig.motor.inertia = 1e6;
    rig.run(0.3);
    rig.rest(6.0);
    rig.start(60.0);
    rig.run(2.7);
    assert!((amplitude(&rig) - 20.0).abs() < 0.3, "{}", amplitude(&rig));
    rig.run(0.4);
    assert!(amplitude(&rig) < 19.5, "still {} A after the time is up", amplitude(&rig));
    rig.run(10.0);
    let i = amplitude(&rig);
    println!("stalled for 13 s: {i:.2} A");
    assert!((4.8..5.8).contains(&i), "{i}");
    assert!(rig.bridge_on());
}

/// The same for the joint that locks and swings because its encoder is wrong,
/// which nothing else ends. Its current is not all torque current.
#[test]
fn a_locked_and_swinging_motor_keeps_only_its_holding_current() {
    for (mount, swapped) in [(REVERSED, false), (RIGHT, true)] {
        let mut rig = Rig::with(small_motor(), ResetCause::Normal);
        rig.mount = mount;
        rig.swapped = swapped;
        rig.motor.theta_mech = 0.31;
        rig.run(0.3);
        rig.rest(6.0);
        rig.start(60.0);
        rig.run(13.0);
        let mut squares = 0.0;
        for _ in 0..2400 {
            rig.tick();
            squares += rig.motor.i_abc.iter().map(|i| i * i).sum::<f32>() * 2.0 / 3.0;
        }
        let rms = (squares / 2400.0).sqrt();
        println!("swinging for 13 s: {rms:.2} A");
        assert!(rms < 5.8, "{rms}");
        assert!(rig.bridge_on());
    }
}

#[test]
fn bus_reading_is_calibrated() {
    let mut rig = Rig::with(Config { bus_scale: 1.02, ..config() }, ResetCause::Normal);
    rig.run(0.01);
    assert!((rig.drive.telemetry().v_bus - 48.96).abs() < 0.03);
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
/// nominal) the taper is too slow to hold the bus. The drive must at least
/// notice and shut down.
#[test]
fn open_bus_on_board_capacitance_ends_in_a_fault() {
    for i_q in [-5.0, -10.0, -20.0, -40.0] {
        let (rig, highest) = regenerate_into(92e-6, i_q);
        println!("i_q {i_q} A: bus peaked at {highest:.1} V");
        assert_eq!(rig.drive.state(), State::Faulted, "peak {highest} V");
        assert!(rig.drive.faults().contains(Fault::OverVoltage));
    }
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

/// The early check must agree with the tick: every leg, both signs, any pair.
#[test]
fn early_overcurrent_check_covers_the_third_leg() {
    let rig = Rig::running(0.0);
    for (amps, want) in [(66.0, false), (68.5, true)] {
        for sign in [1.0, -1.0] {
            for leg in 0..3 {
                let phase: [u16; 3] = core::array::from_fn(|n| {
                    a27::counts::current(sign * if n == leg { amps } else { -amps / 2.0 })
                });
                for legs in [[0, 1], [2, 0], [2, 1]] {
                    let got = rig.drive.over_trip(legs, legs.map(|n| phase[n]));
                    assert_eq!(got, want, "{amps} A, sign {sign}, leg {leg}, read {legs:?}");
                }
            }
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
    let cases: [(Spoil, ConfigError); 17] = [
        (|c| c.motor.pole_pairs = 0, ConfigError::Motor),
        (|c| c.motor.phase_resistance = f32::NAN, ConfigError::Motor),
        (|c| c.current_bandwidth = 1e6, ConfigError::Loop),
        (|c| c.limits.current_trip = 75.0, ConfigError::Current),
        (|c| c.limits.current_peak = 68.0, ConfigError::Current),
        (|c| c.limits.bus_over = 61.0, ConfigError::Bus),
        (|c| c.limits.bus_over = f32::NAN, ConfigError::Bus),
        (|c| c.limits.regen_taper = (52.0, 57.0), ConfigError::Bus),
        (|c| c.limits.temperature = (100.0, 85.0), ConfigError::Temperature),
        (|c| c.speed_trip = f32::NAN, ConfigError::Speed),
        (|c| c.speed_trip = 470.0, ConfigError::Speed),
        (|c| c.motor_limit.hold = 0.0, ConfigError::MotorLimit),
        (|c| c.motor_limit.hold = f32::NAN, ConfigError::MotorLimit),
        (|c| c.motor_limit.peak = 1.0, ConfigError::MotorLimit),
        (|c| c.motor_limit.seconds = 0.0, ConfigError::MotorLimit),
        (|c| c.bus_scale = 1.06, ConfigError::Calibration),
        (|c| c.bus_scale = f32::NAN, ConfigError::Calibration),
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

// --- A motor that does not turn the way it is driven ---

/// Run at `i_q` until the bridge goes off or `seconds` pass. Returns the time and
/// the highest speed.
fn run_away(mut rig: Rig, i_q: f32, seconds: f32) -> (Rig, f32, f32) {
    rig.raw.command.enable = true;
    rig.raw.command.i_q = i_q;
    let mut fastest = 0.0f32;
    let mut ran = false;
    for n in 0..(seconds * a27::PWM_HZ) as usize {
        rig.tick();
        fastest = fastest.max(rig.motor.omega.abs());
        ran |= rig.bridge_on();
        if ran && !rig.bridge_on() {
            return (rig, n as f32 * a27::DT, fastest);
        }
    }
    (rig, seconds, fastest)
}

/// Ready, with the encoder mounted wrongly.
fn mounted(mount: fn(f32) -> f32, swapped: bool, theta: f32) -> Rig {
    let mut rig = Rig::new();
    rig.mount = mount;
    rig.swapped = swapped;
    rig.motor.theta_mech = theta;
    rig.run(0.3);
    rig.rest(6.0);
    assert_eq!(rig.drive.state(), State::Ready, "a wrong angle is invisible at standstill");
    rig
}

const HALF_TURN: fn(f32) -> f32 = |a| a + TAU / 14.0;
const REVERSED: fn(f32) -> f32 = |a| -a;
const RIGHT: fn(f32) -> f32 = |a| a;

/// Half a turn off, the motor speeds up the wrong way.
#[test]
fn offset_half_a_turn_off_is_caught_before_overspeed() {
    for (i_q, seconds) in [(5.0, 0.2), (-20.0, 0.1), (60.0, 0.1)] {
        for theta in [0.01, 0.4] {
            let (rig, time, fastest) = run_away(mounted(HALF_TURN, false, theta), i_q, seconds);
            println!("half a turn off, {i_q} A: off after {:.1} ms at {fastest:.0} rad/s", time * 1e3);
            assert!(!rig.bridge_on());
            assert!(rig.drive.faults().contains(Fault::WrongAngle), "{:?}", rig.drive.faults());
            assert!(fastest < 0.2 * config().speed_trip, "{fastest} rad/s");
        }
    }
}

/// Too slow to induce enough voltage: friction holds this motor at 10 rad/s the
/// wrong way, and nothing notices.
#[test]
fn offset_half_a_turn_off_is_not_seen_at_a_crawl() {
    let (rig, _, fastest) = run_away(mounted(HALF_TURN, false, 0.01), 1.0, 0.5);
    println!("half a turn off, 1 A: bridge still on, {fastest:.0} rad/s");
    assert!(rig.bridge_on() && fastest < 15.0);
}

/// With the direction wrong the torque changes sign as the rotor turns, so it
/// swings about one spot instead of running away. That looks like a joint that is
/// held still, and the bridge stays on.
fn locks_without_running_away(mount: fn(f32) -> f32, swapped: bool) {
    for i_q in [5.0, -20.0, 60.0] {
        for theta in [0.01, 0.31, 0.61] {
            let (_, _, fastest) = run_away(mounted(mount, swapped, theta), i_q, 0.15);
            println!("{i_q} A from {theta}: at most {fastest:.0} rad/s");
            assert!(fastest < 0.1 * config().speed_trip, "{fastest} rad/s");
        }
    }
}

#[test]
fn reversed_encoder_locks_without_running_away() {
    locks_without_running_away(REVERSED, false);
}

#[test]
fn swapped_phases_lock_without_running_away() {
    locks_without_running_away(RIGHT, true);
}

/// Once something turns the motor, a wrong direction shows.
#[test]
fn wrong_direction_is_caught_when_a_load_turns_the_motor() {
    for (mount, swapped) in [(REVERSED, false), (RIGHT, true)] {
        for (omega, i_q) in [(30.0, 2.0), (-30.0, 2.0), (200.0, 10.0), (-200.0, -10.0)] {
            let mut rig = mounted(mount, swapped, 0.01);
            rig.motor.inertia = 1.0; // the load decides the speed
            rig.motor.omega = omega;
            let (rig, time, _) = run_away(rig, i_q, 0.1);
            println!("wrong direction, {omega} rad/s, {i_q} A: off after {:.1} ms", time * 1e3);
            assert!(!rig.bridge_on(), "{omega} rad/s, {i_q} A");
            assert_ne!(rig.drive.faults(), Faults::NONE);
        }
    }
}

/// A limit this motor can pass by itself at 48 V.
fn slow_config() -> Config {
    Config { speed_trip: 200.0, ..config() }
}

/// Encoder reversed and phases swapped is a motor that works, only its forwards
/// is the other way. The drive cannot know that, but it still limits the speed.
#[test]
fn two_errors_that_cancel_end_in_overspeed() {
    let mut rig = Rig::with(slow_config(), ResetCause::Normal);
    rig.mount = REVERSED;
    rig.swapped = true;
    rig.run(0.3);
    rig.rest(6.0);
    let (rig, time, fastest) = run_away(rig, 40.0, 0.4);
    println!("both, 40 A: off after {:.1} ms at {fastest:.0} rad/s", time * 1e3);
    assert!(rig.drive.faults().contains(Fault::OverSpeed), "{:?}", rig.drive.telemetry());
    assert!(fastest < 1.03 * slow_config().speed_trip);
}

#[test]
fn overspeed_latches_both_ways() {
    for i_q in [40.0, -40.0] {
        let mut rig = Rig::with(slow_config(), ResetCause::Normal);
        rig.run(0.3);
        rig.rest(6.0);
        let (mut rig, _, fastest) = run_away(rig, i_q, 0.4);
        println!("overspeed at {i_q} A: {fastest:.0} rad/s");
        assert!(rig.drive.faults().contains(Fault::OverSpeed), "{:?}", rig.drive.telemetry());
        assert!(fastest < 1.03 * slow_config().speed_trip);
        rig.assert_latched(Fault::OverSpeed, |r| r.raw.command.i_q = 0.0);
    }
}

#[test]
fn never_arms_above_the_speed_limit() {
    let mut rig = Rig::spinning(config(), 500.0);
    rig.raw.command.enable = true;
    rig.run(0.02);
    assert!(!rig.bridge_on());
    assert_eq!(rig.drive.state(), State::Ready);
}

/// The encoder keeps sending its last angle, with a good checksum.
#[test]
fn frozen_encoder_is_caught_while_turning() {
    for (omega, i_q) in [(30.0, 2.0), (-30.0, 10.0), (150.0, 5.0), (400.0, -10.0)] {
        let mut rig = Rig::spinning(config(), omega);
        rig.start(i_q);
        rig.encoder = Some(rig.raw.encoder);
        let start = rig.motor.omega.abs();
        let ticks = rig.ticks_to_off(480);
        let gained = rig.motor.omega.abs() - start;
        println!("frozen at {omega} rad/s, {i_q} A: off after {:.1} ms, {gained:+.1} rad/s, {:?}", ticks as f32 * a27::DT * 1e3, rig.drive.faults());
        assert!(gained < 5.0);
    }
}

/// A frozen encoder on a motor at rest gives a field that stands still.
#[test]
fn encoder_frozen_from_the_start_does_not_run_away() {
    for theta in [0.01, 0.31, 0.61] {
        let mut rig = mounted(RIGHT, false, theta);
        rig.encoder = Some(rig.raw.encoder);
        let (_, _, fastest) = run_away(rig, 20.0, 0.15);
        assert!(fastest < 0.1 * config().speed_trip, "{fastest} rad/s");
    }
}

/// The magnet slips and stays there. Below 90° electrical the torque only gets
/// weaker, so a small slip may take more speed to be seen.
#[test]
fn jumping_encoder_is_caught_while_turning() {
    type Jump = (f32, fn(f32) -> f32, &'static [f32]);
    let jumps: [Jump; 4] = [
        (43.0, |a| a + 0.75 / 7.0, &[200.0, -200.0]),
        (60.0, |a| a + 1.05 / 7.0, &[200.0, -200.0]),
        (-90.0, |a| a - TAU / 28.0, &[60.0, -200.0]),
        (180.0, HALF_TURN, &[60.0, -200.0]),
    ];
    for (degrees, mount, speeds) in jumps {
        for &omega in speeds {
            let mut rig = Rig::spinning(config(), omega);
            rig.start(10.0);
            rig.mount = mount;
            let ticks = rig.ticks_to_off(480);
            let faults = rig.drive.faults();
            println!("jump of {degrees}° at {omega} rad/s: off after {:.2} ms, {faults:?}", ticks as f32 * a27::DT * 1e3);
            assert!(faults.contains(Fault::WrongAngle) || faults.contains(Fault::EncoderLost), "{faults:?}");
        }
    }
}

/// A healthy motor whose real values are far from the configured ones, with dead
/// time, hard current steps and both directions, must not be called wrong.
fn healthy_motor_is_left_alone(resistance: f32, inductance: f32, flux: f32, fast: f32) {
    for omega in [-fast, -60.0, 0.0, 60.0, fast] {
        let mut rig = Rig::spinning(config(), omega);
        rig.motor.params.phase_resistance *= resistance;
        rig.motor.params.phase_inductance *= inductance;
        rig.motor.params.flux_linkage *= flux;
        rig.dead_volts = 0.6;
        rig.start(0.0);
        for i_q in [50.0, -50.0, 5.0, -5.0, 50.0, 0.0] {
            rig.raw.command.i_q = i_q;
            rig.run(0.01);
            assert!(
                rig.bridge_on(),
                "{omega} rad/s, {i_q} A, R {resistance} L {inductance} flux {flux}: {:x}",
                rig.drive.faults().0
            );
        }
    }
}

#[test]
fn a_hot_motor_is_left_alone() {
    healthy_motor_is_left_alone(1.4, 1.0, 0.8, 380.0);
}

/// Slower, because its voltage would exceed the bus.
#[test]
fn a_cold_strong_motor_is_left_alone() {
    healthy_motor_is_left_alone(0.8, 1.3, 1.25, 250.0);
}

#[test]
fn a_saturated_motor_is_left_alone() {
    healthy_motor_is_left_alone(1.0, 0.7, 1.0, 380.0);
}
