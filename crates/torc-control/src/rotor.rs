//! Rotor angle and speed from an absolute encoder.
//!
//! Angles are kept as u32 fractions of a turn, so wrapping is exact and the
//! electrical angle is a wrapping multiply.

use core::f32::consts::TAU;

/// Fraction-of-turn units per radian (2^32 / 2π).
const UNITS_PER_RAD: f32 = 4_294_967_296.0 / TAU;

/// Convert an angle in radians (within half a turn of zero) to turn units.
#[inline]
fn units(rad: f32) -> u32 {
    (rad * UNITS_PER_RAD) as i32 as u32
}

/// Signed radians in [-π, π) from turn units.
#[inline]
fn radians(units: u32) -> f32 {
    units as i32 as f32 / UNITS_PER_RAD
}

/// Tracks the rotor through occasional bad readings.
#[derive(Debug, Clone, Copy)]
pub struct Rotor {
    pole_pairs: u32,
    offset: u32,
    reversed: bool,
    dt: f32,
    kp: f32,
    ki: f32,
    /// Filtered mechanical angle, used to predict through misses.
    position: u32,
    /// Mechanical angle now: the reading if it was good, else the prediction.
    angle: u32,
    /// Mechanical speed [rad/s].
    speed: f32,
    misses: u8,
    track: Track,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Track {
    /// No reading yet.
    None,
    /// One reading: the angle is known, the speed is not.
    Angle,
    Locked,
}

impl Rotor {
    /// `bandwidth` is that of the speed tracking loop [rad/s].
    pub fn new(pole_pairs: u8, offset: f32, reversed: bool, bandwidth: f32, dt: f32) -> Self {
        Self {
            pole_pairs: pole_pairs as u32,
            offset: units(torc_foc::math::wrap_angle(offset + TAU / 2.0) - TAU / 2.0),
            reversed,
            dt,
            // Critically damped: both poles at `bandwidth`.
            kp: 2.0 * bandwidth * dt,
            ki: bandwidth * bandwidth * dt,
            position: 0,
            angle: 0,
            speed: 0.0,
            misses: u8::MAX,
            track: Track::None,
        }
    }

    /// Feed one period's reading (`bits`-wide), or `None` if it was bad.
    pub fn update(&mut self, reading: Option<u32>, bits: u32) {
        let measured = reading.map(|raw| {
            let angle = raw << (32 - bits);
            if self.reversed { angle.wrapping_neg() } else { angle }
        });

        // The first speed comes from the first two readings in a row, so the
        // tracker also locks onto a rotor that is already spinning fast.
        if self.track != Track::Locked {
            let Some(angle) = measured else {
                return self.reset();
            };
            if self.track == Track::Angle {
                self.speed = radians(angle.wrapping_sub(self.position)) / self.dt;
                self.track = Track::Locked;
            } else {
                self.track = Track::Angle;
            }
            self.position = angle;
            self.angle = angle;
            self.misses = 0;
            return;
        }

        let predicted = self.position.wrapping_add(units(self.speed * self.dt));
        // A reading far from the prediction is as bad as none: 45° electrical in
        // one period is not motion a current loop could follow.
        let limit = TAU / 8.0 / self.pole_pairs as f32;
        let good = measured.filter(|a| radians(a.wrapping_sub(predicted)).abs() < limit);

        match good {
            Some(angle) => {
                let error = radians(angle.wrapping_sub(predicted));
                self.position = predicted.wrapping_add(units(self.kp * error));
                self.speed += self.ki * error;
                self.angle = angle;
                self.misses = 0;
            }
            None => {
                self.position = predicted;
                self.angle = predicted;
                self.misses = self.misses.saturating_add(1);
            }
        }
    }

    /// Forget the track. The next good reading starts a new one.
    pub fn reset(&mut self) {
        self.track = Track::None;
        self.speed = 0.0;
        self.misses = u8::MAX;
    }

    /// Consecutive bad readings; `u8::MAX` before the first good one.
    pub fn misses(&self) -> u8 {
        self.misses
    }

    /// Mechanical speed [rad/s].
    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Electrical speed [rad/s].
    pub fn electrical_speed(&self) -> f32 {
        self.speed * self.pole_pairs as f32
    }

    /// Electrical angle [rad, -π..π) `ahead` seconds after this sample.
    pub fn electrical_angle(&self, ahead: f32) -> f32 {
        let mechanical = self.angle.wrapping_add(units(self.speed * ahead));
        radians(mechanical.wrapping_mul(self.pole_pairs).wrapping_sub(self.offset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_onto_a_rotor_that_is_already_spinning() {
        const DT: f32 = 1.0 / 24_000.0;
        // Up to 14000 rad/s electrical, far above any speed the board can drive.
        for speed in [-2000.0f32, -400.0, 400.0, 2000.0] {
            let mut rotor = Rotor::new(7, 0.0, false, 1000.0, DT);
            let mut turns = 0.9f64;
            for n in 0..2400 {
                turns += (speed * DT / TAU) as f64;
                let raw = (turns.rem_euclid(1.0) * 2_097_152.0) as u32 & 0x1F_FFFF;
                rotor.update(Some(raw), 21);
                assert_eq!(rotor.misses(), 0, "lost at reading {n}, {speed} rad/s");
            }
            assert!((rotor.speed() - speed).abs() < 1.0, "{} for {speed}", rotor.speed());
        }
    }

    const DT: f32 = 1.0 / 24_000.0;
    const BITS: u32 = 21;

    fn raw(turns: f64) -> u32 {
        (turns.rem_euclid(1.0) * (1u32 << BITS) as f64) as u32 & ((1 << BITS) - 1)
    }

    fn angle_error(a: f32, b: f64) -> f32 {
        let tau = core::f64::consts::TAU;
        let d = (a as f64 - b).rem_euclid(tau);
        (if d > tau / 2.0 { d - tau } else { d }) as f32
    }

    fn spin(rotor: &mut Rotor, speed: f64, ticks: usize, bad: impl Fn(usize) -> bool) -> f64 {
        let mut turns = 0.3;
        for i in 0..ticks {
            turns += speed * DT as f64 / core::f64::consts::TAU;
            rotor.update((!bad(i)).then(|| raw(turns)), BITS);
        }
        turns
    }

    #[test]
    fn tracks_both_directions_through_wraps() {
        for speed in [-400.0, 400.0] {
            let mut rotor = Rotor::new(7, 0.0, false, 1000.0, DT);
            let turns = spin(&mut rotor, speed, 24_000, |_| false);
            assert!((rotor.speed() as f64 - speed).abs() < 1.0, "{}", rotor.speed());
            let want = turns * 7.0 * core::f64::consts::TAU;
            assert!(angle_error(rotor.electrical_angle(0.0), want).abs() < 1e-3);
        }
    }

    #[test]
    fn coasts_through_misses() {
        let mut rotor = Rotor::new(7, 0.0, false, 1000.0, DT);
        let turns = spin(&mut rotor, 300.0, 10_000, |i| i >= 9_997);
        assert_eq!(rotor.misses(), 3);
        let want = turns * 7.0 * core::f64::consts::TAU;
        assert!(angle_error(rotor.electrical_angle(0.0), want).abs() < 0.02);
    }

    #[test]
    fn jump_counts_as_a_miss() {
        let mut rotor = Rotor::new(7, 0.0, false, 1000.0, DT);
        rotor.update(Some(raw(0.1)), BITS);
        rotor.update(Some(raw(0.1)), BITS);
        rotor.update(Some(raw(0.4)), BITS);
        assert_eq!(rotor.misses(), 1);
        rotor.update(Some(raw(0.1)), BITS);
        assert_eq!(rotor.misses(), 0);
    }

    #[test]
    fn offset_and_direction() {
        let mut rotor = Rotor::new(1, 0.5, true, 1000.0, DT);
        rotor.update(Some(raw(0.25)), BITS);
        let want = -core::f32::consts::FRAC_PI_2 - 0.5;
        assert!((rotor.electrical_angle(0.0) - want).abs() < 1e-4);
    }
}
