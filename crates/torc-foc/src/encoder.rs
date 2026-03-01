//! Incremental and absolute encoder support.

use crate::math;

/// Incremental encoder tracker.
pub struct IncrementalEncoder {
    /// Counts per revolution (CPR, after quadrature = 4× PPR).
    pub cpr: u32,
    /// Motor pole pairs (for electrical angle).
    pub pole_pairs: u8,
    /// Raw count (wraps).
    count: i64,
}

impl IncrementalEncoder {
    pub fn new(cpr: u32, pole_pairs: u8) -> Self {
        Self {
            cpr,
            pole_pairs,
            count: 0,
        }
    }

    /// Update with a new raw count from hardware.
    pub fn update(&mut self, count: i64) {
        self.count = count;
    }

    /// Mechanical angle in radians [0, 2π).
    pub fn mechanical_angle(&self) -> f32 {
        let frac = (self.count.rem_euclid(self.cpr as i64)) as f32 / self.cpr as f32;
        frac * core::f32::consts::TAU
    }

    /// Electrical angle in radians [0, 2π).
    pub fn electrical_angle(&self) -> f32 {
        math::wrap_angle(self.mechanical_angle() * self.pole_pairs as f32)
    }
}
