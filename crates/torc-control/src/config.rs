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
    pub limits: Limits,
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
    /// Bus levels, agreed with the A27c board side and PROVISIONAL until its
    /// clamp is final. A reading may be [`a27::BUS_ERROR`] off either way:
    ///
    /// | Step | Reading [V] | Real bus [V] |
    /// |---|---|---|
    /// | Full 12S pack | | 50.4 |
    /// | Regeneration tapers to zero | 50.5 to 52.5 | 49.0 to 54.0 |
    /// | Brake, off to full | 53 to 55 | 51.5 to 56.5 |
    /// | Fault | 56 | 54.5 to 57.5 |
    /// | Clamp conducts | | 60 or more |
    ///
    /// All steps use the same reading, so its error cannot change their order.
    /// On a full pack that reads high, regeneration may be cut by up to 70 %.
    /// The undervoltage trip stays below the 28 V a pack can sag to. 14S is not
    /// offered: a full 14S pack (58.8 V) is above the fault level.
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
            regen_taper: (50.5, 52.5),
            brake: (53.0, 55.0),
            bus_over: 56.0,
            bus_over_clear: 54.0,
            temperature: (85.0, 100.0),
            encoder_misses: 3,
            command_timeout: (0.1 * a27::PWM_HZ) as u32,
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
}

impl Config {
    /// Reject configurations that are not finite, out of order, or beyond what
    /// the board can measure.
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

        // The fault must come before the clamp conducts, even if the bus reads low.
        let bus_ok = l.bus_under > 9.0
            && l.bus_under_clear > l.bus_under
            && l.bus_over_clear > l.bus_under_clear
            && l.bus_over > l.bus_over_clear
            && l.bus_over < a27::BUS_CLAMP - a27::BUS_ERROR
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
        Ok(())
    }
}
