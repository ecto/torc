//! Back-EMF observer for sensorless FOC.
//!
//! Placeholder — BVR hub motors use Hall sensors so this isn't critical path.
//! Will be needed for sensorless operation at higher speeds.

// TODO: Implement Luenberger or sliding-mode observer for back-EMF estimation.
// For now, Hall sensors (hall.rs) or encoders (encoder.rs) provide rotor angle.
