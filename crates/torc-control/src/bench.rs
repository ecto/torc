//! Current along a fixed angle. Only in builds with the `bench` feature.
//!
//! The rotor turns to where the field points, whatever the encoder says. So a
//! slowly turning field shows how the encoder is mounted: see
//! [`mounting`](crate::mounting).

use crate::a27::{self, DT};
use crate::config::Limits;
use core::f32::consts::TAU;

/// Largest current [A]. Higher requests are cut to it.
pub const MAX_CURRENT: f32 = 3.0;
/// Longest time in one go [ticks]: 10 s. Then `enable` has to go low.
pub const MAX_TICKS: u32 = (10.0 * a27::PWM_HZ) as u32;
/// How fast the current rises [A/s], and the field turns [rad/s, electrical]. Slow, so
/// that the rotor follows instead of swinging.
pub const CURRENT_SLEW: f32 = 10.0;
pub const TURN_RATE: f32 = 10.0;

/// The shorter way round, for an angle within a turn and a half of zero.
fn near(angle: f32) -> f32 {
    if angle > TAU / 2.0 {
        angle - TAU
    } else if angle < -TAU / 2.0 {
        angle + TAU
    } else {
        angle
    }
}

/// What the host asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FixedAngle {
    /// Changes with every request. A constant value means the host is gone.
    pub seq: u32,
    /// Electrical angle, 0 to 2π [rad].
    pub angle: f32,
    /// [A]
    pub current: f32,
}

// Its functions stay in flash: the chip's fast memory is full with what a normal
// build needs.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Fixed {
    request: Option<FixedAngle>,
    age: u32,
    ticks: u32,
    active: bool,
    pub(crate) angle: f32,
    pub(crate) current: f32,
}

impl Fixed {
    #[inline(never)]
    #[cfg_attr(target_os = "none", link_section = ".text.bench")]
    pub(crate) fn request(&mut self, request: Option<FixedAngle>) {
        if request.map(|r| r.seq) != self.request.map(|r| r.seq) {
            self.age = 0;
        }
        self.request = request;
    }

    pub(crate) fn active(&self) -> bool {
        self.active
    }

    fn fresh(&self, limits: &Limits) -> Option<FixedAngle> {
        self.request
            .filter(|r| self.age <= limits.command_timeout && (0.0..=TAU).contains(&r.angle) && r.current >= 0.0)
    }

    /// The bridge is about to turn on: along a fixed angle, or as usual?
    #[inline(never)]
    #[cfg_attr(target_os = "none", link_section = ".text.bench")]
    pub(crate) fn start(&mut self, limits: &Limits) {
        let request = self.fresh(limits);
        self.active = request.is_some();
        self.ticks = 0;
        self.current = 0.0;
        self.angle = request.map_or(0.0, |r| r.angle);
    }

    /// Count time. Returns whether the bridge has to go off: the time is up, the
    /// host is gone, or it also asks for torque.
    #[inline(never)]
    #[cfg_attr(target_os = "none", link_section = ".text.bench")]
    pub(crate) fn tick(&mut self, i_q: f32, limits: &Limits) -> bool {
        self.age = self.age.saturating_add(1);
        if !self.active {
            return false;
        }
        self.ticks += 1;
        let Some(request) = self.fresh(limits) else { return true };
        let step = CURRENT_SLEW * DT;
        self.current += (request.current.min(MAX_CURRENT) - self.current).clamp(-step, step);
        // Both are within a turn, so one correction is enough.
        let way = near(request.angle - self.angle);
        self.angle += way.clamp(-TURN_RATE * DT, TURN_RATE * DT);
        self.angle = near(self.angle);
        self.ticks > MAX_TICKS || i_q != 0.0
    }

    pub(crate) fn stop(&mut self) {
        self.active = false;
    }
}
