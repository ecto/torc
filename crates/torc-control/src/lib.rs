//! Motor drive core for torc: everything between raw samples and PWM duties.
//!
//! No hardware access and no allocation, so the chip and a simulator run the
//! same code. Call [`Drive::tick`] once per PWM period:
//!
//! ```text
//!   RawInputs ──► scale ──► faults ──► state machine ──► current loop ──► Outputs
//!   (ADC counts,                       SelfCheck                         (bridge off or
//!    encoder,                          Ready                              3 duties, driver
//!    fault flags)                      Running                            enable, brake)
//!                                      Faulted
//! ```
//!
//! # Timing contract
//!
//! - Phase currents and rotor angle are sampled together, at the middle of the
//!   low-side on-time.
//! - The duties returned by tick N are applied from the start of period N+1.
//!
//! # Sign conventions
//!
//! - Phase current is positive INTO the motor.
//! - The d axis lies on the magnet flux: phase A flux linkage is λ·cos(θe).
//!   Positive q current makes positive torque and θe increases through A, B, C.
//!
//! # Safety behaviour
//!
//! The bridge is off in every state except [`State::Running`]. A fault turns it
//! off in the same tick and latches until the host clears it, after which every
//! self-check runs again. The hardware trips (gate driver, comparators, timer
//! break) act without this code; it only records them.

#![no_std]

pub mod a27;
pub mod angle;
#[cfg(feature = "bench")]
pub mod bench;
pub mod brake;
pub mod config;
pub mod current;
pub mod drive;
pub mod fault;
pub mod mounting;
pub mod record;
pub mod rotor;

pub use config::{Config, ConfigError, Limits, MotorLimit};
pub use drive::{Bridge, Checks, Command, Drive, EncoderError, Outputs, RawInputs, ResetCause, State, Telemetry};
pub use fault::{Fault, Faults};
