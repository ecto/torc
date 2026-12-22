//! d/q current loop: Clarke, Park, PI with decoupling, inverse Park, SVM.

use torc_foc::{clarke, math, park, pid::Pi, svm, FocState, MotorParams};

const INV_SQRT3: f32 = 0.577_350_26;

/// Fraction of the linear SVM range used. This keeps the second-highest duty
/// at or below [`MAX_SAMPLED_DUTY`](crate::a27::MAX_SAMPLED_DUTY), so two currents can always be read.
pub const MAX_MODULATION: f32 = 0.95;

/// Current loop for one motor.
#[derive(Debug, Clone, Copy)]
pub struct CurrentLoop {
    motor: MotorParams,
    d: Pi,
    q: Pi,
    dt: f32,
}

/// Rotor state for one step of the loop.
#[derive(Debug, Clone, Copy)]
pub struct RotorState {
    /// Electrical angle when the currents were sampled [rad].
    pub theta_sample: f32,
    /// Electrical angle at the middle of the period the duties apply to [rad].
    pub theta_apply: f32,
    /// Electrical speed [rad/s].
    pub omega: f32,
}

impl CurrentLoop {
    pub fn new(motor: MotorParams, bandwidth: f32, dt: f32) -> Self {
        // Pole-zero cancellation: the PI zero sits on the R/L pole, leaving a
        // first-order response at `bandwidth`.
        let kp = motor.phase_inductance * bandwidth;
        let ki = motor.phase_resistance * bandwidth;
        Self { motor, d: Pi::new(kp, ki, 0.0, 0.0), q: Pi::new(kp, ki, 0.0, 0.0), dt }
    }

    pub fn reset(&mut self) {
        self.d.reset();
        self.q.reset();
    }

    /// One step. `i_dq_ref` and `i_abc` in amps, `v_bus` in volts.
    pub fn step(&mut self, i_dq_ref: [f32; 2], i_abc: [f32; 3], rotor: RotorState, v_bus: f32) -> FocState {
        let i_ab = clarke::forward(i_abc[0], i_abc[1], i_abc[2]);
        let (sin_s, cos_s) = math::sin_cos(rotor.theta_sample);
        let i_dq = park::forward_sc(i_ab[0], i_ab[1], sin_s, cos_s);

        // Feed forward the speed voltages, so the PI only handles what is left.
        let l = self.motor.phase_inductance;
        let ff_d = -rotor.omega * l * i_dq[1];
        let ff_q = rotor.omega * (l * i_dq[0] + self.motor.flux_linkage);

        // d first, q gets what remains of the voltage circle.
        let v_max = MAX_MODULATION * v_bus * INV_SQRT3;
        let v_d = regulate(&mut self.d, i_dq_ref[0] - i_dq[0], ff_d, v_max, self.dt);
        let v_q_max = math::sqrt((v_max * v_max - v_d * v_d).max(0.0));
        let v_q = regulate(&mut self.q, i_dq_ref[1] - i_dq[1], ff_q, v_q_max, self.dt);

        let (sin_a, cos_a) = math::sin_cos(rotor.theta_apply);
        let v_ab = park::inverse_sc(v_d, v_q, sin_a, cos_a);
        FocState {
            theta_e: rotor.theta_sample,
            i_abc,
            i_alpha_beta: i_ab,
            i_dq,
            v_dq: [v_d, v_q],
            v_alpha_beta: v_ab,
            duty_abc: svm::modulate(v_ab[0], v_ab[1], v_bus),
        }
    }
}

/// PI plus feed-forward, clamped to ±`v_max` with anti-windup on the total.
fn regulate(pi: &mut Pi, error: f32, feed_forward: f32, v_max: f32, dt: f32) -> f32 {
    pi.output_min = -v_max - feed_forward;
    pi.output_max = v_max - feed_forward;
    pi.update(error, dt) + feed_forward
}

/// Phase currents from three low-side shunt readings. The leg with the highest
/// duty has the shortest low-side time, so it is derived from the other two.
pub fn reconstruct(measured: [f32; 3], duties: [f32; 3]) -> [f32; 3] {
    let mut i = measured;
    let skip = highest(duties);
    i[skip] = -(measured[(skip + 1) % 3] + measured[(skip + 2) % 3]);
    i
}

/// Index of the highest duty.
pub fn highest(duties: [f32; 3]) -> usize {
    if duties[0] >= duties[1] && duties[0] >= duties[2] {
        0
    } else if duties[1] >= duties[2] {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a27;

    #[test]
    fn two_legs_can_always_be_sampled() {
        let v_bus = 48.0;
        let v = MAX_MODULATION * v_bus * INV_SQRT3;
        for deg in 0..360 {
            let (s, c) = math::sin_cos((deg as f32).to_radians());
            let duties = svm::modulate(v * c, v * s, v_bus);
            let skip = highest(duties);
            for leg in (0..3).filter(|&leg| leg != skip) {
                assert!(duties[leg] <= a27::MAX_SAMPLED_DUTY, "{deg}°: {duties:?}");
            }
        }
    }

    fn motor() -> MotorParams {
        MotorParams { pole_pairs: 7, phase_resistance: 0.1, phase_inductance: 1e-4, flux_linkage: 0.01 }
    }

    /// With no current error the output is the feed-forward alone: back-EMF on
    /// q, cross-coupling on d, at the angle the duties will be applied at.
    #[test]
    fn feed_forward_and_delay_compensation() {
        let (omega, i_q) = (2000.0, 10.0);
        let rotor = RotorState { theta_sample: 0.4, theta_apply: 0.5, omega };
        let i_ab = park::inverse(0.0, i_q, rotor.theta_sample);
        let i_abc = clarke::inverse(i_ab[0], i_ab[1]);
        let mut current = CurrentLoop::new(motor(), 6000.0, 1.0 / 24e3);
        let foc = current.step([0.0, i_q], i_abc, rotor, 48.0);

        let want = [-omega * 1e-4 * i_q, omega * 0.01];
        let applied = park::forward(foc.v_alpha_beta[0], foc.v_alpha_beta[1], rotor.theta_apply);
        for axis in 0..2 {
            assert!((foc.v_dq[axis] - want[axis]).abs() < 1e-2, "{:?}", foc.v_dq);
            assert!((applied[axis] - want[axis]).abs() < 1e-2, "{applied:?}");
        }
    }

    #[test]
    fn reconstruct_ignores_the_unmeasurable_leg() {
        let i = reconstruct([99.0, -3.0, 1.0], [0.9, 0.5, 0.1]);
        assert_eq!(i, [2.0, -3.0, 1.0]);
    }
}
