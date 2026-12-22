//! The drive: state machine, protection and the once-per-period tick.

use crate::a27::{self, DT};
use crate::angle::AngleCheck;
use crate::brake::Brake;
use crate::config::{Config, ConfigError};
use crate::current::{highest, reconstruct, CurrentLoop, RotorState};
use crate::fault::{Fault, Faults};
use crate::rotor::Rotor;
use torc_foc::FocState;

/// Bandwidth of the speed estimate [rad/s].
const SPEED_BANDWIDTH: f32 = 1000.0;
/// The bus must hold still this long before the drive arms. The input
/// controller ramps VM over about 90 ms (SIMULATION-REPORT.md pass 4) and must
/// not be loaded during the ramp.
const BUS_SETTLE_TICKS: u32 = (0.1 * a27::PWM_HZ) as u32;
/// How far the bus may wander during that time [V].
const BUS_SETTLE_BAND: f32 = 1.0;
/// Consecutive samples that make a bus fault. One is a glitch; overvoltage has
/// to be fast because regeneration can lift the bus volts per period.
const OVER_VOLTAGE_TICKS: u32 = 2;
const UNDER_VOLTAGE_TICKS: u32 = 24;
/// Current-sense zero: periods to wait after the gate driver is ready, then average.
const OFFSET_SETTLE_TICKS: u32 = 240;
const OFFSET_SAMPLES: u32 = 1024;
/// The temperature filter's length, and how often it is converted [ticks].
const TEMPERATURE_TICKS: u32 = 64;
/// The bus and the battery side agree this closely when the input FETs are on [V].
const INPUT_MATCH: f32 = 2.0;
/// They must disagree for this long before it is a fault. The battery reading
/// is filtered at about 1 ms, so shorter differences are only lag.
const INPUT_OPEN_TICKS: u32 = (0.01 * a27::PWM_HZ) as u32;

/// Turning the bridge off at high current dumps the motor's energy into the bus
/// clamp, which needs time to cool. The next arming, and the clearing of a
/// fault, wait this long. The time also runs after a reset, because nothing
/// tells what happened before it. PROVISIONAL, from the A27 clamp sizing.
pub const REARM_TICKS: u32 = (5.0 * a27::PWM_HZ) as u32;
/// Turning off below this current [A] dumps too little to need the wait.
const QUIET_CURRENT: f32 = 10.0;
/// Shortest time between two clears.
const CLEAR_TICKS: u32 = a27::PWM_HZ as u32;
/// This many faults that stopped a running bridge lock the drive...
const STRIKES: u8 = 3;
/// ...unless this much time passed since the one before.
const STRIKE_TICKS: u32 = (60.0 * a27::PWM_HZ) as u32;

/// Why the processor last reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetCause {
    Normal,
    Watchdog,
}

/// A bad encoder reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncoderError {
    NoReply,
    Crc,
    WeakMagnet,
    /// The sensor flags overspeed or undervoltage.
    Sensor,
}

/// Latest command from the host.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Command {
    /// Changes with every command received. A constant value means the host is gone.
    pub seq: u32,
    /// Run the bridge. Must be seen low once after every self-check.
    pub enable: bool,
    /// Clear latched faults, on its rising edge and only with `enable` low.
    /// Ignored until [`REARM_TICKS`] after the bridge turned off: send it again.
    pub clear_faults: bool,
    /// Torque-producing current [A, phase amplitude]. Positive is forwards.
    pub i_q: f32,
}

/// What the hardware saw in one PWM period.
#[derive(Debug, Clone, Copy)]
pub struct RawInputs {
    /// Phase current ADC counts, U V W. While the bridge is on, the entry of
    /// the leg with the highest applied duty is ignored (see [`Bridge::On`]).
    pub phase: [u16; 3],
    /// Bus voltage ADC counts.
    pub bus: u16,
    /// Battery-side voltage ADC counts, before the input FETs, scaled like
    /// `bus`. `None` on boards without that divider. Slow (about 1 ms).
    pub battery: Option<u16>,
    /// Board temperature ADC counts.
    pub temperature: u16,
    /// Encoder angle, [`a27::ENCODER_BITS`] wide, latched with the currents.
    pub encoder: Result<u32, EncoderError>,
    /// The timer break has tripped and is latched: the bridge is already off.
    pub hardware_break: bool,
    /// The gate driver holds its fault line active.
    pub driver_fault: bool,
    /// The gate driver is enabled and its registers read back as written.
    pub driver_ready: bool,
    /// The clock the board was built for is running.
    pub clock_ok: bool,
    /// The previous tick finished too late for its duties to be used.
    pub overrun: bool,
    pub command: Command,
}

/// What the bridge must do in the next period.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bridge {
    /// All six gates off.
    Off,
    /// Complementary PWM.
    On {
        /// High-side duties, U V W.
        duty: [f32; 3],
        /// Leg (0..3) whose current need not be sampled in that period: its
        /// low side may be on too briefly. The other two must be sampled together.
        unsampled: usize,
    },
}

/// What the hardware must do from the start of the next period.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outputs {
    pub bridge: Bridge,
    /// Gate driver ENABLE pin. Goes high during self-check, with the bridge
    /// off, because the driver cannot be configured or its amplifiers zeroed
    /// otherwise. Low in [`State::Faulted`], as a second way to hold the gates off.
    pub driver_enable: bool,
    /// Clear the latched timer break. Only ever set in [`State::SelfCheck`]
    /// before the driver is ready, because the driver pulls its fault line
    /// low while it wakes up.
    pub clear_break: bool,
    /// Brake chopper duty.
    pub brake: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    SelfCheck,
    /// Checks passed, bridge off, waiting for `enable`.
    Ready,
    Running,
    Faulted,
}

/// Self-checks passed so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Checks {
    pub clock: bool,
    pub bus: bool,
    pub temperature: bool,
    pub encoder: bool,
    pub driver: bool,
    pub current_offset: bool,
}

/// Snapshot for logging and the host.
#[derive(Debug, Clone, Copy)]
pub struct Telemetry {
    pub state: State,
    pub faults: Faults,
    pub checks: Checks,
    pub v_bus: f32,
    /// Board temperature [°C]; `None` if the sensor is broken.
    pub temperature: Option<f32>,
    /// Mechanical speed [rad/s].
    pub speed: f32,
    /// Last good encoder reading, before direction and offset. 2^32 is a turn.
    pub encoder: u32,
    /// This build can do things that only belong on a bench.
    pub bench: bool,
    /// q current reference after every limit [A].
    pub i_q_ref: f32,
    /// Last current loop step.
    pub foc: FocState,
}

/// One motor drive. Plain data: no globals, no clock reads, same inputs give
/// the same outputs.
#[derive(Debug, Clone)]
pub struct Drive {
    config: Config,
    state: State,
    faults: Faults,
    checks: Checks,

    rotor: Rotor,
    current: CurrentLoop,
    angle: AngleCheck,
    #[cfg(feature = "bench")]
    fixed: crate::bench::Fixed,
    /// Last good encoder reading as a fraction of a turn, as it came.
    encoder: u32,
    brake: Brake,

    /// Duties in force while the current inputs were sampled.
    applied: Option<[f32; 3]>,
    zero: [f32; 3],
    i_q_ref: f32,
    foc: FocState,
    /// Running average of current squared [A²]. Only updated while running, so it
    /// does not cool while the bridge is off. That errs on the safe side.
    heat: f32,
    /// The same for the motor, which has its own limit and time constant.
    motor_heat: f32,
    /// Share of the difference that the motor's average takes on per tick.
    motor_alpha: f32,

    v_bus: f32,
    bus_reference: f32,
    bus_settled: u32,
    over_voltage: u32,
    under_voltage: u32,
    input_open: u32,

    temperature_counts: f32,
    temperature: Option<f32>,
    temperature_tick: u32,

    offset_tick: u32,
    offset_sum: [u32; 3],

    /// Ticks until the drive may arm, or a fault be cleared.
    hold: u32,
    /// Faults that stopped a running bridge, and the time since the last.
    strikes: u8,
    since_strike: u32,

    last_seq: Option<u32>,
    command_age: u32,
    seen_disabled: bool,
    last_clear: bool,
}

impl Drive {
    #[inline(never)]
    #[cfg_attr(target_os = "none", link_section = ".text.setup")]
    pub fn new(config: Config, reset: ResetCause) -> Result<Self, ConfigError> {
        config.validate()?;
        let mut faults = Faults::NONE;
        let mut state = State::SelfCheck;
        if reset == ResetCause::Watchdog {
            faults.insert(Fault::Watchdog);
            state = State::Faulted;
        }
        Ok(Self {
            state,
            faults,
            checks: Checks::default(),
            rotor: Rotor::new(
                config.motor.pole_pairs,
                config.encoder_offset,
                config.encoder_reversed,
                SPEED_BANDWIDTH,
                DT,
            ),
            current: CurrentLoop::new(config.motor, config.current_bandwidth, DT),
            angle: AngleCheck::default(),
            #[cfg(feature = "bench")]
            fixed: Default::default(),
            encoder: 0,
            brake: Brake::default(),
            applied: None,
            zero: [a27::CURRENT_ZERO_COUNTS; 3],
            i_q_ref: 0.0,
            foc: FocState::default(),
            heat: 0.0,
            motor_heat: 0.0,
            motor_alpha: DT / config.motor_limit.time_constant(),
            v_bus: 0.0,
            bus_reference: 0.0,
            bus_settled: 0,
            over_voltage: 0,
            under_voltage: 0,
            input_open: 0,
            temperature_counts: -1.0,
            temperature: None,
            temperature_tick: 0,
            offset_tick: 0,
            offset_sum: [0; 3],
            hold: REARM_TICKS,
            strikes: 0,
            since_strike: 0,
            last_seq: None,
            command_age: 0,
            seen_disabled: false,
            // A clear request already present at power-up is not an edge.
            last_clear: true,
            config,
        })
    }

    /// Lock the drive until power-off. For a board that remembers a
    /// [`Fault::LockedOut`] from before a reset.
    pub fn lock_out(&mut self) {
        self.faults.insert(Fault::LockedOut);
        self.state = State::Faulted;
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn faults(&self) -> Faults {
        self.faults
    }

    pub fn telemetry(&self) -> Telemetry {
        Telemetry {
            state: self.state,
            faults: self.faults,
            checks: self.checks,
            v_bus: self.v_bus,
            temperature: self.temperature,
            speed: self.rotor.speed(),
            encoder: self.encoder,
            bench: cfg!(feature = "bench"),
            i_q_ref: self.i_q_ref,
            foc: self.foc,
        }
    }

    /// Run one PWM period.
    ///
    /// # Timing
    ///
    /// The PWM is centre-aligned with the low sides on around the counter's
    /// peak. Inputs are sampled at the peak; duties load at the next zero, half
    /// a period (20.8 µs) after the sample. So the tick has half a period to
    /// finish, and its duties are centred one full period after its sample.
    pub fn tick(&mut self, raw: &RawInputs) -> Outputs {
        self.prepare(raw);
        self.finish(raw)
    }

    /// The second half of [`Drive::tick`]. Call it after [`Drive::prepare`], with
    /// the same inputs plus the encoder reading.
    pub fn finish(&mut self, raw: &RawInputs) -> Outputs {
        self.rotor.update(raw.encoder.ok(), a27::ENCODER_BITS);
        self.encoder = raw.encoder.map_or(self.encoder, |r| r << (32 - a27::ENCODER_BITS));
        let new_command = self.track_command(&raw.command);
        self.hold = self.hold.saturating_sub(1);
        self.since_strike = self.since_strike.saturating_add(1);
        let was_running = self.state == State::Running;

        let mut clear_break = false;
        match self.state {
            State::SelfCheck => clear_break = self.self_check(raw),
            State::Ready | State::Running => {
                self.faults = self.find_faults(raw);
                if !self.faults.is_empty() {
                    self.state = State::Faulted;
                }
            }
            State::Faulted => {}
        }

        let command = &raw.command;
        match self.state {
            State::Ready => {
                self.seen_disabled |= !command.enable;
                // Above the clear level the bus may be on its clamp, where
                // switching a FET could exceed the FETs' rating.
                let allowed = self.hold == 0
                    && self.v_bus < self.config.limits.bus_over_clear
                    && !self.too_fast();
                if command.enable && self.seen_disabled && new_command && allowed {
                    self.state = State::Running;
                    self.i_q_ref = 0.0;
                    self.current.reset();
                    self.angle.reset();
                    #[cfg(feature = "bench")]
                    self.fixed.start(&self.config.limits);
                }
            }
            State::Running if !command.enable => self.state = State::Ready,
            State::Faulted
                if command.clear_faults
                    && !self.last_clear
                    && !command.enable
                    && self.hold == 0
                    && !self.faults.contains(Fault::LockedOut) =>
            {
                self.hold = CLEAR_TICKS;
                self.faults = Faults::NONE;
                self.start_self_check();
            }
            _ => {}
        }
        self.last_clear = command.clear_faults;

        #[cfg(feature = "bench")]
        if self.fixed.tick(command.i_q, &self.config.limits) && self.state == State::Running {
            self.state = State::Ready;
            self.seen_disabled = false;
        }

        let mut bridge = Bridge::Off;
        if self.state == State::Running {
            bridge = self.regulate(raw);
        }
        #[cfg(feature = "bench")]
        if self.state != State::Running {
            self.fixed.stop();
        }
        if was_running && self.state != State::Running {
            self.bridge_stopped();
        }
        self.applied = match bridge {
            Bridge::On { duty, .. } => Some(duty),
            Bridge::Off => None,
        };

        Outputs {
            bridge,
            driver_enable: self.driver_enable(),
            clear_break,
            // The brake only takes energy out of the bus, so it stays available
            // in every state. Its energy budget applies throughout.
            brake: self.brake.update(self.v_bus, self.config.limits.brake, DT),
        }
    }

    /// The first half of [`Drive::tick`]: everything that does not need
    /// `raw.encoder`, which it ignores. Lets a board use the time in which the
    /// encoder is still answering.
    pub fn prepare(&mut self, raw: &RawInputs) {
        self.v_bus = self.config.bus_scale * a27::bus_voltage(raw.bus);
        let count = |n: u32, bad: bool| if bad { n.saturating_add(1) } else { 0 };
        self.over_voltage = count(self.over_voltage, self.v_bus >= self.config.limits.bus_over);
        self.under_voltage = count(self.under_voltage, self.v_bus <= self.config.limits.bus_under);
        let apart = raw
            .battery
            .is_some_and(|b| (self.config.bus_scale * a27::bus_voltage(b) - self.v_bus).abs() > INPUT_MATCH);
        self.input_open = count(self.input_open, apart);

        // About the period before. Here, because the encoder is still answering
        // and the time is free.
        if self.state == State::Running && !self.fixed_angle() {
            let omega = self.rotor.electrical_speed();
            self.angle.update(&self.foc, &self.config.motor, omega, self.v_bus, DT);
        }

        let t = raw.temperature as f32;
        if self.temperature_counts < 0.0 {
            self.temperature_counts = t;
        }
        self.temperature_counts += (t - self.temperature_counts) / TEMPERATURE_TICKS as f32;
        if self.temperature_tick == 0 {
            self.temperature = a27::temperature(self.temperature_counts);
        }
        self.temperature_tick = (self.temperature_tick + 1) % TEMPERATURE_TICKS;
    }

    /// Returns true if this command is new.
    fn track_command(&mut self, command: &Command) -> bool {
        let new = self.last_seq.is_some_and(|seq| seq != command.seq);
        self.last_seq = Some(command.seq);
        self.command_age = if new { 0 } else { self.command_age.saturating_add(1) };
        new
    }

    fn start_self_check(&mut self) {
        self.state = State::SelfCheck;
        self.checks = Checks::default();
        self.bus_settled = 0;
        self.rotor.reset();
        self.restart_offsets();
    }

    fn restart_offsets(&mut self) {
        self.checks.driver = false;
        self.checks.current_offset = false;
        self.offset_tick = 0;
        self.offset_sum = [0; 3];
    }

    /// The driver wakes once everything that can be checked without it passes.
    fn driver_enable(&self) -> bool {
        let c = &self.checks;
        match self.state {
            State::SelfCheck => c.clock && c.bus && c.temperature && c.encoder,
            State::Ready | State::Running => true,
            State::Faulted => false,
        }
    }

    /// Advance the self-check. Only runs with the bridge off, so on the chip it stays
    /// in flash (`.text.standby`). Returns whether to clear the timer break.
    #[inline(never)]
    #[cfg_attr(target_os = "none", link_section = ".text.standby")]
    fn self_check(&mut self, raw: &RawInputs) -> bool {
        let limits = &self.config.limits;

        if (self.v_bus - self.bus_reference).abs() > BUS_SETTLE_BAND {
            self.bus_reference = self.v_bus;
            self.bus_settled = 0;
        }
        self.bus_settled = self.bus_settled.saturating_add(1);
        let in_range = self.v_bus > limits.bus_under_clear && self.v_bus < limits.bus_over_clear;

        if self.rotor.misses() > limits.encoder_misses {
            self.rotor.reset();
        }
        self.checks.clock = raw.clock_ok;
        self.checks.bus =
            in_range && self.bus_settled >= BUS_SETTLE_TICKS && self.input_open == 0;
        self.checks.temperature = self.temperature.is_some_and(|t| t < limits.temperature.0);
        self.checks.encoder = self.rotor.misses() <= limits.encoder_misses;

        if !self.driver_enable() || !raw.driver_ready {
            self.restart_offsets();
            return true;
        }
        self.checks.driver = true;

        // From here on a trip is a real fault, and overruns count too.
        if raw.driver_fault || raw.hardware_break || raw.overrun {
            self.faults = self.find_faults(raw);
            self.state = State::Faulted;
            return false;
        }

        self.offset_tick += 1;
        if self.offset_tick <= OFFSET_SETTLE_TICKS {
            return false;
        }
        for (sum, counts) in self.offset_sum.iter_mut().zip(raw.phase) {
            *sum += counts as u32;
        }
        if self.offset_tick < OFFSET_SETTLE_TICKS + OFFSET_SAMPLES {
            return false;
        }

        self.zero = self.offset_sum.map(|sum| sum as f32 / OFFSET_SAMPLES as f32);
        let bad = |zero: f32| (zero - a27::CURRENT_ZERO_COUNTS).abs() > a27::CURRENT_OFFSET_MAX;
        if self.zero.into_iter().any(bad) {
            self.faults.insert(Fault::CurrentOffset);
            self.state = State::Faulted;
            return false;
        }
        self.checks.current_offset = true;
        self.seen_disabled = false;
        self.state = State::Ready;
        false
    }

    /// Start the wait, and count the fault if there was one. In flash, as above.
    #[inline(never)]
    #[cfg_attr(target_os = "none", link_section = ".text.standby")]
    fn bridge_stopped(&mut self) {
        let [i_d, i_q] = self.foc.i_dq;
        let faulted = self.state == State::Faulted;
        // Written so that a NaN counts as a high current.
        let quiet = i_d * i_d + i_q * i_q < QUIET_CURRENT * QUIET_CURRENT;
        if faulted || !quiet {
            self.hold = REARM_TICKS;
        }
        if !faulted {
            return;
        }
        if self.since_strike >= STRIKE_TICKS {
            self.strikes = 0;
        }
        self.since_strike = 0;
        self.strikes += 1;
        if self.strikes >= STRIKES {
            self.lock_out();
        }
    }

    /// Everything wrong in this period.
    fn find_faults(&self, raw: &RawInputs) -> Faults {
        let limits = &self.config.limits;
        let mut faults = Faults::NONE;
        let mut check = |fault, bad: bool| {
            if bad {
                faults.insert(fault)
            }
        };
        check(Fault::HardwareBreak, raw.hardware_break);
        check(Fault::GateDriver, raw.driver_fault || !raw.driver_ready);
        check(Fault::Clock, !raw.clock_ok);
        check(Fault::Overrun, raw.overrun);
        check(Fault::OverVoltage, self.over_voltage >= OVER_VOLTAGE_TICKS);
        check(Fault::UnderVoltage, self.under_voltage >= UNDER_VOLTAGE_TICKS);
        check(Fault::InputOpen, self.input_open >= INPUT_OPEN_TICKS);
        check(Fault::EncoderLost, self.rotor.misses() > limits.encoder_misses);
        check(Fault::TemperatureSensor, self.temperature.is_none());
        check(Fault::OverTemperature, self.temperature.is_some_and(|t| t >= limits.temperature.1));

        let running = self.state == State::Running;
        check(Fault::CommandTimeout, running && self.command_age > limits.command_timeout);
        check(Fault::BadNumber, !raw.command.i_q.is_finite());
        check(Fault::OverSpeed, running && self.too_fast());
        check(Fault::WrongAngle, running && self.angle.wrong());

        if let Some(duty) = self.applied {
            let skip = highest(duty);
            let currents = self.phase_currents(raw, duty);
            // `max` would hide a NaN, so test each current for being inside.
            let inside = |i: &f32| (-limits.current_trip..=limits.current_trip).contains(i);
            let over = !currents.iter().all(inside);
            let clipped = (0..3).any(|leg| leg != skip && a27::current_saturated(raw.phase[leg]));
            check(Fault::OverCurrent, over || clipped);
        }
        faults
    }

    /// True if two phases sampled with the bridge on, or the third that follows
    /// from them, are over the trip level. A board can ask this as soon as it
    /// has the pair, and turn the bridge off long before [`Drive::tick`] is done.
    /// The tick then finds and latches the same fault.
    #[inline(always)]
    pub fn over_trip(&self, legs: [usize; 2], counts: [u16; 2]) -> bool {
        let trip = self.config.limits.current_trip;
        let a = a27::current(counts[0], self.zero[legs[0]]);
        let b = a27::current(counts[1], self.zero[legs[1]]);
        // `max` would hide a NaN, so test each current for being inside.
        let inside = |i: f32| (-trip..=trip).contains(&i);
        !(inside(a) && inside(b) && inside(a + b)) || counts.into_iter().any(a27::current_saturated)
    }

    /// Written so that a NaN is too fast.
    fn too_fast(&self) -> bool {
        let trip = self.config.speed_trip;
        !(-trip..trip).contains(&self.rotor.speed())
    }

    fn phase_currents(&self, raw: &RawInputs, duty: [f32; 3]) -> [f32; 3] {
        let measured = core::array::from_fn(|leg| a27::current(raw.phase[leg], self.zero[leg]));
        reconstruct(measured, duty)
    }

    fn fixed_angle(&self) -> bool {
        #[cfg(feature = "bench")]
        return self.fixed.active();
        #[cfg(not(feature = "bench"))]
        false
    }

    /// What the host wants along a fixed angle, or `None`. Call it before every
    /// tick. It takes effect when the bridge turns on, with an `i_q` of 0.
    #[cfg(feature = "bench")]
    pub fn fix_angle(&mut self, request: Option<crate::bench::FixedAngle>) {
        self.fixed.request(request);
    }

    /// Limit the reference and run the current loop.
    fn regulate(&mut self, raw: &RawInputs) -> Bridge {
        // The first period after enabling has no bridge-on samples yet.
        let currents = self.applied.map_or([0.0; 3], |duty| self.phase_currents(raw, duty));

        let target = self.limit_current(raw.command.i_q);
        let step = self.config.current_slew * DT;
        self.i_q_ref += (target - self.i_q_ref).clamp(-step, step);

        let rotor = RotorState {
            theta_sample: self.rotor.electrical_angle(a27::ENCODER_DELAY),
            theta_apply: self.rotor.electrical_angle(a27::ENCODER_DELAY + DT),
            omega: self.rotor.electrical_speed(),
        };
        let reference = [0.0, self.i_q_ref];
        #[cfg(feature = "bench")]
        let (reference, rotor) = if self.fixed.active() {
            let angle = self.fixed.angle;
            ([self.fixed.current, 0.0], RotorState { theta_sample: angle, theta_apply: angle, omega: 0.0 })
        } else {
            (reference, rotor)
        };
        self.foc = self.current.step(reference, currents, rotor, self.v_bus);

        let [i_d, i_q] = self.foc.i_dq;
        let alpha = DT / self.config.limits.thermal_time;
        let squared = i_d * i_d + i_q * i_q;
        self.heat += alpha * (squared - self.heat);
        self.motor_heat += self.motor_alpha * (squared - self.motor_heat);

        let duty = self.foc.duty_abc;
        if !duty.iter().all(|d| (0.0..=1.0).contains(d)) {
            self.faults.insert(Fault::BadNumber);
            self.state = State::Faulted;
            return Bridge::Off;
        }
        Bridge::On { duty, unsampled: highest(duty) }
    }

    /// Apply the peak, I²t, motor, temperature and regeneration limits.
    fn limit_current(&self, wanted: f32) -> f32 {
        let limits = &self.config.limits;
        /// 1 below `band.0`, 0 above `band.1`, linear between.
        fn taper(x: f32, band: (f32, f32)) -> f32 {
            ((band.1 - x) / (band.1 - band.0)).clamp(0.0, 1.0)
        }

        // Peak current until the I² average nears continuous², then fold back.
        let fold = |heat: f32, continuous: f32, peak: f32| {
            let full = continuous * continuous;
            continuous + (peak - continuous) * taper(heat, (0.8 * full, full))
        };
        let motor = &self.config.motor_limit;
        let mut limit = fold(self.heat, limits.current_continuous, limits.current_peak)
            .min(fold(self.motor_heat, motor.hold, motor.peak));

        // A missing sensor is a fault, handled before this runs.
        limit *= taper(self.temperature.unwrap_or(f32::MAX), limits.temperature);

        if wanted * self.rotor.speed() < 0.0 {
            limit *= taper(self.v_bus, limits.regen_taper);
        }
        wanted.clamp(-limit, limit)
    }
}
