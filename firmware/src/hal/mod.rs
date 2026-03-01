//! Hardware abstraction layer.
//!
//! Traits for PWM, ADC, GPIO, and Ethernet. Implemented per-platform.
//! The firmware's role implementations use these traits, not platform-specific APIs.

/// PWM output for motor phases.
pub trait PwmOutput {
    /// Set duty cycle for 3 phases. Values in [0.0, 1.0].
    fn set_duties(&mut self, duties: [f32; 3]);
    /// Set dead time in nanoseconds.
    fn set_dead_time_ns(&mut self, ns: u32);
    /// Enable/disable all outputs.
    fn set_enabled(&mut self, enabled: bool);
}

/// ADC for current sensing.
pub trait CurrentAdc {
    /// Read 3 phase currents in amps (after calibration).
    fn read_currents(&mut self) -> [f32; 3];
}

/// GPIO for Hall sensors and general I/O.
pub trait GpioInput {
    fn read(&self) -> bool;
}

/// Bus voltage measurement.
pub trait VoltageAdc {
    fn read_voltage(&mut self) -> f32;
}

/// Temperature sensor (board or motor).
pub trait TemperatureSensor {
    fn read_celsius(&mut self) -> f32;
}
