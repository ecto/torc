//! Field-oriented control (FOC) for BLDC and PMSM motors.
//!
//! This crate is **pure math** with zero dependencies beyond `libm`. It has no
//! knowledge of hardware, networking, or the TORC protocol. Use it anywhere:
//! ESP32, STM32, Linux, simulation, a VESC fork, whatever.
//!
//! # FOC Pipeline
//!
//! ```text
//! Hall/Encoder → θ_e (electrical angle)
//!
//! 3× ADC → [I_a, I_b, I_c]
//!       → Clarke → [I_α, I_β]
//!       → Park(θ_e) → [I_d, I_q]
//!
//! I_d_ref (= 0), I_q_ref (from cmd)
//!       → PI controllers → [V_d, V_q]
//!       → InvPark(θ_e) → [V_α, V_β]
//!       → SVM → [duty_a, duty_b, duty_c]
//!       → PWM hardware
//! ```

#![no_std]

pub mod clarke;
pub mod encoder;
pub mod hall;
pub mod math;
pub mod observer;
pub mod park;
pub mod pid;
pub mod svm;

/// Motor electrical parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotorParams {
    /// Number of pole pairs.
    pub pole_pairs: u8,
    /// Phase resistance in ohms.
    pub phase_resistance: f32,
    /// Phase inductance in henries.
    pub phase_inductance: f32,
    /// Flux linkage in Wb (V·s).
    pub flux_linkage: f32,
}

/// Complete FOC state for one control loop iteration.
#[derive(Debug, Clone, Copy, Default)]
pub struct FocState {
    /// Electrical angle in radians [0, 2π).
    pub theta_e: f32,
    /// Measured phase currents [A].
    pub i_abc: [f32; 3],
    /// Clarke transform output.
    pub i_alpha_beta: [f32; 2],
    /// Park transform output (d-q frame).
    pub i_dq: [f32; 2],
    /// PI controller outputs (d-q voltages).
    pub v_dq: [f32; 2],
    /// Inverse Park output.
    pub v_alpha_beta: [f32; 2],
    /// SVM duty cycles for 3 phases [0.0, 1.0].
    pub duty_abc: [f32; 3],
}
