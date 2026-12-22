//! How is the encoder mounted? Found from readings taken while the field turned
//! slowly at known angles (`bench` builds make that current).
//!
//! Turn the field at least one electrical turn forwards and the same way back.
//! Friction makes the rotor lag, and the two directions cancel that.

use core::f32::consts::TAU;
use torc_foc::math::{sin_cos, sqrt, wrap_angle};

/// The rotor may lag this far behind on its own [rad, electrical]: 30°.
const SCATTER: f32 = TAU / 12.0;

/// One reading, with the rotor at rest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// Electrical angle of the field [rad].
    pub field: f32,
    /// Encoder reading as a fraction of a turn, 2^32 for a whole one.
    pub encoder: u32,
}

/// For [`Config`](crate::Config).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mounting {
    pub encoder_offset: f32,
    pub encoder_reversed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MountingError {
    /// The field turned less than one electrical turn, or did not come back.
    TooShort,
    /// The rotor did not follow: blocked, too little current, no phase
    /// connected, or the encoder is stuck.
    NotTurning,
    /// The rotor moved, but not as far as this many pole pairs would.
    /// Holds the number that would fit.
    PolePairs(f32),
    /// Single readings are too far from the rest.
    Scattered,
}

/// Work out offset and direction. Consecutive samples must be less than half an
/// electrical turn apart.
pub fn find(pole_pairs: u8, samples: &[Sample]) -> Result<Mounting, MountingError> {
    let half = TAU / 2.0;
    let near = |x: f32| wrap_angle(x + half) - half;
    let turned = |a: u32, b: u32| b.wrapping_sub(a) as i32 as f32 / 4_294_967_296.0 * TAU;

    // Movement along with the field, whichever way that turns.
    let (mut field, mut forwards, mut rotor) = (0.0f32, 0.0f32, 0.0f32);
    for pair in samples.windows(2) {
        let step = near(pair[1].field - pair[0].field);
        field += step.abs();
        forwards += step;
        rotor += step.signum() * turned(pair[0].encoder, pair[1].encoder);
    }
    // Written so that a NaN fails.
    if !(field >= 1.9 * TAU && forwards.abs() < 0.1 * field) {
        return Err(MountingError::TooShort);
    }
    let ratio = field / rotor.abs();
    if !(ratio < 10.0 * pole_pairs as f32) {
        return Err(MountingError::NotTurning);
    }
    if (ratio / pole_pairs as f32 - 1.0).abs() > 0.2 {
        return Err(MountingError::PolePairs(ratio));
    }

    let encoder_reversed = rotor < 0.0;
    let offset = |s: &Sample| {
        let reading = if encoder_reversed { s.encoder.wrapping_neg() } else { s.encoder };
        reading.wrapping_mul(pole_pairs as u32) as f32 / 4_294_967_296.0 * TAU - s.field
    };
    // Angles wrap, so average them as directions.
    let (mut x, mut y) = (0.0, 0.0);
    for s in samples {
        let (sin, cos) = sin_cos(offset(s));
        x += cos;
        y += sin;
    }
    let length = sqrt(x * x + y * y);
    if !(length > 0.5 * samples.len() as f32) {
        return Err(MountingError::Scattered);
    }
    let encoder_offset = libm::atan2f(y, x);
    if samples.iter().any(|s| near(offset(s) - encoder_offset).abs() > SCATTER) {
        return Err(MountingError::Scattered);
    }
    Ok(Mounting { encoder_offset, encoder_reversed })
}
