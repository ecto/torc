//! Hall sensor decoding.
//!
//! Standard 3-sensor configuration gives 6 valid states per electrical
//! revolution (60° sectors). This module maps Hall state to electrical angle
//! and provides interpolation between edges for smoother control.

use crate::math;
use core::f32::consts::PI;

/// Sector angle for each Hall state (0-7). States 0 and 7 are invalid.
///
/// Standard mapping for most BLDC motors. May need reordering per motor.
/// Angles are the CENTER of each 60° sector.
const SECTOR_ANGLES: [f32; 8] = [
    0.0,             // 0b000 — invalid
    5.0 * PI / 3.0,  // 0b001 — 300°
    1.0 * PI / 3.0,  // 0b010 — 60°
    0.0,             // 0b011 — 0°
    3.0 * PI / 3.0,  // 0b100 — 180°
    4.0 * PI / 3.0,  // 0b101 — 240°
    2.0 * PI / 3.0,  // 0b110 — 120°
    0.0,             // 0b111 — invalid
];

/// Decode 3 Hall sensor pins into a 3-bit state (0–7).
#[inline]
pub fn state(h1: bool, h2: bool, h3: bool) -> u8 {
    (h1 as u8) | ((h2 as u8) << 1) | ((h3 as u8) << 2)
}

/// Look up the electrical angle for a Hall state. Returns `None` for invalid
/// states (0b000, 0b111).
#[inline]
pub fn angle(hall_state: u8) -> Option<f32> {
    match hall_state {
        0 | 7 => None,
        s => Some(SECTOR_ANGLES[s as usize]),
    }
}

/// Hall decoder with interpolation. Tracks sector transitions and interpolates
/// the angle between Hall edges using elapsed time.
pub struct HallDecoder {
    /// Current Hall state.
    pub current_state: u8,
    /// Angle at last Hall transition.
    pub sector_angle: f32,
    /// Electrical angular velocity estimate (rad/s).
    pub velocity: f32,
    /// Timestamp of last Hall edge (microseconds).
    last_edge_us: u64,
    /// Custom sector angle table. If `None`, uses default.
    table: Option<[f32; 8]>,
}

impl HallDecoder {
    pub fn new() -> Self {
        Self {
            current_state: 0,
            sector_angle: 0.0,
            velocity: 0.0,
            last_edge_us: 0,
            table: None,
        }
    }

    /// Set a custom Hall-to-angle mapping table (from motor detection).
    pub fn with_table(mut self, table: [f32; 8]) -> Self {
        self.table = Some(table);
        self
    }

    /// Update with new Hall readings. Call on every Hall edge interrupt.
    pub fn update(&mut self, h1: bool, h2: bool, h3: bool, now_us: u64) {
        let new_state = state(h1, h2, h3);
        if new_state == self.current_state || new_state == 0 || new_state == 7 {
            return;
        }

        let table = self.table.as_ref().unwrap_or(&SECTOR_ANGLES);
        let new_angle = table[new_state as usize];

        if self.last_edge_us > 0 {
            let dt_us = now_us.saturating_sub(self.last_edge_us);
            if dt_us > 0 {
                // Each sector is 60° = π/3 rad
                let dt_s = dt_us as f32 * 1e-6;
                self.velocity = (PI / 3.0) / dt_s;
            }
        }

        self.current_state = new_state;
        self.sector_angle = new_angle;
        self.last_edge_us = now_us;
    }

    /// Get interpolated electrical angle at time `now_us`.
    pub fn angle(&self, now_us: u64) -> f32 {
        if self.last_edge_us == 0 {
            return self.sector_angle;
        }
        let dt_s = (now_us.saturating_sub(self.last_edge_us)) as f32 * 1e-6;
        math::wrap_angle(self.sector_angle + self.velocity * dt_s)
    }
}

impl Default for HallDecoder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_states() {
        for s in 1..=6u8 {
            assert!(angle(s).is_some(), "state {s} should be valid");
        }
        assert!(angle(0).is_none());
        assert!(angle(7).is_none());
    }
}
