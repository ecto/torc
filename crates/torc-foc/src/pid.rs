//! PI/PID controller with anti-windup.

use crate::math;

/// PI controller with integral anti-windup (clamping).
#[derive(Debug, Clone, Copy)]
pub struct Pi {
    pub kp: f32,
    pub ki: f32,
    pub output_min: f32,
    pub output_max: f32,
    integral: f32,
}

impl Pi {
    pub const fn new(kp: f32, ki: f32, output_min: f32, output_max: f32) -> Self {
        Self {
            kp,
            ki,
            output_min,
            output_max,
            integral: 0.0,
        }
    }

    /// Run one iteration. `dt` is the loop period in seconds.
    pub fn update(&mut self, error: f32, dt: f32) -> f32 {
        self.integral += error * dt;

        let output = self.kp * error + self.ki * self.integral;
        let clamped = math::clamp(output, self.output_min, self.output_max);

        // Anti-windup: if output is saturated, don't integrate further
        if (clamped - output).abs() > 1e-6 {
            self.integral -= error * dt;
        }

        clamped
    }

    /// Reset integrator state.
    pub fn reset(&mut self) {
        self.integral = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proportional_only() {
        let mut pi = Pi::new(2.0, 0.0, -10.0, 10.0);
        let out = pi.update(3.0, 0.001);
        assert!((out - 6.0).abs() < 1e-6);
    }

    #[test]
    fn integral_accumulates() {
        let mut pi = Pi::new(0.0, 100.0, -10.0, 10.0);
        let dt = 0.001;
        for _ in 0..10 {
            pi.update(1.0, dt);
        }
        let out = pi.update(1.0, dt);
        // integral should be ~0.011 * 100 = 1.1
        assert!(out > 1.0);
    }

    #[test]
    fn anti_windup() {
        let mut pi = Pi::new(0.0, 1000.0, -1.0, 1.0);
        for _ in 0..1000 {
            pi.update(10.0, 0.001);
        }
        let out = pi.update(10.0, 0.001);
        assert!((out - 1.0).abs() < 1e-6, "should be clamped to max");

        // After error reversal, output should respond immediately (no windup lag)
        let out = pi.update(-10.0, 0.001);
        assert!(out < 1.0, "should decrease after error reversal");
    }
}
