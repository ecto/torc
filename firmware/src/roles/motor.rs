//! Motor controller role — FOC loop.
//!
//! Subscribes to /drive/cmd for velocity targets.
//! Publishes /drive/status with RPM, current, voltage, temperature.
//! Listens to /drive/estop and immediately ceases output.
//!
//! The FOC loop runs at 10–20 kHz via a timer interrupt. The network pub/sub
//! runs in the main loop at 50–100 Hz.

/// Motor-specific configuration received from the brain.
#[derive(Debug)]
pub struct MotorConfig {
    /// Motor pole pairs.
    pub pole_pairs: u8,
    /// Phase resistance (ohms). From motor detection or datasheet.
    pub phase_resistance: f32,
    /// Phase inductance (henries).
    pub phase_inductance: f32,
    /// Maximum phase current (amps). Safety limit.
    pub max_current: f32,
    /// Motor direction. true = reverse.
    pub reverse: bool,
    /// PI gains for d-axis current controller.
    pub pid_d: (f32, f32),
    /// PI gains for q-axis current controller.
    pub pid_q: (f32, f32),
}

// TODO: Implement the motor control loop.
//
// High-level structure:
//
// fn run(config: MotorConfig) {
//     let motor = MotorParams { pole_pairs, ... };
//     let mut pid_d = Pi::new(config.pid_d.0, config.pid_d.1, -v_bus, v_bus);
//     let mut pid_q = Pi::new(config.pid_q.0, config.pid_q.1, -v_bus, v_bus);
//     let mut hall = HallDecoder::new();
//     let mut state = FocState::default();
//
//     // 10 kHz FOC interrupt:
//     // 1. Read Hall sensors → update electrical angle
//     // 2. Read 3× ADC → phase currents
//     // 3. Clarke → Park → PI(d,q) → InvPark → SVM → PWM duty
//
//     // 50 Hz main loop:
//     // 1. Receive DriveCmd from /drive/cmd
//     // 2. Convert linear/angular velocity to this motor's RPM target
//     // 3. Update I_q setpoint (current ∝ torque)
//     // 4. Publish DriveStatus to /drive/status
//     // 5. Check /drive/estop → zero PWM immediately
// }
