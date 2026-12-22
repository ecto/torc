//! Drive configuration and its validity checks.

use crate::a27;
use torc_foc::MotorParams;

/// Everything the drive needs to know about the motor and its limits.
#[derive(Debug, Clone, Copy)]
pub struct Config {
    pub motor: MotorParams,
    /// Electrical angle that the encoder reads when the rotor is at θe = 0 [rad].
    pub encoder_offset: f32,
    /// Set when the encoder counts down for positive rotation.
    pub encoder_reversed: bool,
    /// Current loop bandwidth [rad/s].
    pub current_bandwidth: f32,
    /// Largest change of the current reference [A/s].
    pub current_slew: f32,
    /// Mechanical speed that turns the bridge off [rad/s].
    pub speed_trip: f32,
    pub motor_limit: MotorLimit,
    /// True bus voltage over the one read, measured once per board.
    pub bus_scale: f32,
    pub limits: Limits,
}

/// What the motor's winding can take, whatever the board can. Phase amplitudes at
/// standstill, where one phase carries the most.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotorLimit {
    /// Without a time limit [A].
    pub hold: f32,
    /// [A]
    pub peak: f32,
    /// How long the peak may last from cold [s].
    pub seconds: f32,
}

impl MotorLimit {
    /// For an average of current squared that starts to fold the peak back at
    /// 0.8 hold². Slightly short of the exact `seconds / -ln(1 - x)`, so the
    /// peak never lasts longer than asked for.
    pub(crate) fn time_constant(&self) -> f32 {
        let x = 0.8 * self.hold * self.hold / (self.peak * self.peak);
        self.seconds * (1.0 - x) / x
    }
}

/// Operating limits. Currents are phase amplitudes (peak, not RMS).
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Largest current reference [A].
    pub current_peak: f32,
    /// Current the motor and board may carry indefinitely [A].
    pub current_continuous: f32,
    /// Time constant of the I²t average that folds peak back to continuous [s].
    pub thermal_time: f32,
    /// Software overcurrent trip [A].
    pub current_trip: f32,

    /// Undervoltage fault, and the level needed to leave self-check [V].
    pub bus_under: f32,
    pub bus_under_clear: f32,
    /// Regenerating current is scaled from full to zero between these [V].
    pub regen_taper: (f32, f32),
    /// Brake duty goes from 0 to 1 between these [V].
    pub brake: (f32, f32),
    /// Overvoltage fault, and the level needed to leave self-check [V].
    pub bus_over: f32,
    pub bus_over_clear: f32,

    /// Current is scaled from full to zero between these board temperatures;
    /// the upper one is also the fault level [°C].
    pub temperature: (f32, f32),

    /// Consecutive bad encoder readings tolerated before faulting.
    pub encoder_misses: u8,
    /// Running without a new command for this many ticks is a fault.
    pub command_timeout: u32,
}

impl Limits {
    /// Defaults for A2.7 on a 12S pack (50.4 V full).
    ///
    /// Bus levels follow `hardware/A24/a24.md`: taper 52 to 55 V, fault at
    /// 56 V, clear below 54 V, no undervoltage trip above the 28 V a pack can sag
    /// to. 14S is not offered: a full 14S pack (58.8 V) is 1.8 V under the input
    /// controller's lowest cut-off (60.6 V), about the bus reading's own error.
    ///
    /// Temperatures and the I²t time are placeholders until a bench measures them.
    pub const fn a27_12s() -> Self {
        Self {
            // 60 A peak is the board rating. The amplifiers are linear to 70 A.
            current_peak: 60.0,
            current_trip: 67.0,
            current_continuous: 40.0,
            thermal_time: 5.0,
            bus_under: 20.0,
            bus_under_clear: 24.0,
            regen_taper: (52.0, 55.0),
            brake: (53.0, 55.0),
            bus_over: 56.0,
            bus_over_clear: 54.0,
            temperature: (85.0, 100.0),
            encoder_misses: 3,
            command_timeout: (0.1 * a27::PWM_HZ) as u32,
        }
    }

    /// For the bench: as little energy as a step needs. Peak current `amps`, 1 to
    /// 30 A, at most 15 A of it for long. Arms from 26 V, and the upper bus faults
    /// can be tried without going above 52 V.
    #[cfg(feature = "bench")]
    pub const fn bench(amps: u8) -> Self {
        assert!(amps >= 1 && amps <= 30, "bench current must be 1 to 30 A");
        Self {
            current_peak: amps as f32,
            current_trip: 1.2 * amps as f32 + 2.0,
            current_continuous: if amps < 15 { amps as f32 } else { 15.0 },
            // 30 A for just over 0.5 s, then down to 15 A.
            thermal_time: 2.5,
            bus_under: 23.0,
            bus_under_clear: 25.0,
            regen_taper: (49.0, 51.0),
            brake: (50.0, 51.5),
            bus_over: 52.0,
            bus_over_clear: 51.0,
            ..Self::a27_12s()
        }
    }
}

/// Why a [`Config`] was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigError {
    Motor,
    Loop,
    Current,
    Bus,
    Temperature,
    Speed,
    MotorLimit,
    Calibration,
}

impl Config {
    /// Reject configurations that are not finite, out of order, or beyond what
    /// the board can measure.
    #[inline(never)]
    #[cfg_attr(target_os = "none", link_section = ".text.setup")]
    pub fn validate(&self) -> Result<(), ConfigError> {
        // Comparisons with NaN are false, so each range check also rejects NaN.
        let within = |x: f32, lo: f32, hi: f32| x > lo && x < hi;
        let m = &self.motor;
        let l = &self.limits;

        let motor_ok = m.pole_pairs > 0
            && within(m.phase_resistance, 0.0, 100.0)
            && within(m.phase_inductance, 0.0, 1.0)
            && within(m.flux_linkage, 0.0, 10.0)
            && within(self.encoder_offset, -10.0, 10.0);
        if !motor_ok {
            return Err(ConfigError::Motor);
        }

        // One period of delay leaves little phase margin above PWM_HZ / 10.
        let max_bandwidth = core::f32::consts::TAU * a27::PWM_HZ / 10.0;
        if !(within(self.current_bandwidth, 0.0, max_bandwidth) && within(self.current_slew, 0.0, 1e7)) {
            return Err(ConfigError::Loop);
        }

        let current_ok = within(l.current_continuous, 0.0, a27::CURRENT_FULL_SCALE)
            && l.current_peak >= l.current_continuous
            && l.current_trip > l.current_peak
            && l.current_trip < a27::CURRENT_FULL_SCALE
            && within(l.thermal_time, 0.0, 1e4);
        if !current_ok {
            return Err(ConfigError::Current);
        }

        // 60.6 V is the lowest level at which the input controller (U7) may cut
        // the battery off, which would leave regeneration nowhere to go.
        let bus_ok = l.bus_under > 9.0
            && l.bus_under_clear > l.bus_under
            && l.bus_over_clear > l.bus_under_clear
            && l.bus_over > l.bus_over_clear
            && l.bus_over < 60.6
            && l.regen_taper.0 < l.regen_taper.1
            && l.regen_taper.1 < l.bus_over
            && l.brake.0 < l.brake.1
            && l.brake.1 < l.bus_over
            && l.brake.0 > l.bus_under_clear;
        if !bus_ok {
            return Err(ConfigError::Bus);
        }

        if !(l.temperature.0 < l.temperature.1 && l.temperature.1 <= 125.0) {
            return Err(ConfigError::Temperature);
        }

        // Turned off at this speed, the motor must not charge the bus through
        // the FETs' diodes up to the overvoltage fault.
        let line_volts = 1.732_050_8 * m.flux_linkage * m.pole_pairs as f32 * self.speed_trip;
        if !(self.speed_trip > 0.0 && line_volts < l.bus_over) {
            return Err(ConfigError::Speed);
        }

        let w = &self.motor_limit;
        if !(w.hold > 0.0 && w.hold <= w.peak && within(w.peak, 0.0, 1e3) && within(w.seconds, 0.0, 600.0)) {
            return Err(ConfigError::MotorLimit);
        }
        // The reading's own error is under 3 %. More is a broken divider.
        if !within(self.bus_scale, 0.95, 1.05) {
            return Err(ConfigError::Calibration);
        }
        Ok(())
    }
}
