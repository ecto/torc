//! PMSM motor electrical and mechanical simulation.
//!
//! Simulates a brushless motor for hardware-in-the-loop testing without real
//! hardware. Feed it PWM duty cycles, get back phase currents, RPM, and
//! mechanical position.
//!
//! Conventions match torc-foc's Park transform: the d axis lies on the magnet
//! flux, so phase A flux linkage is λ·cos(θe) and positive q current makes
//! positive torque. The winding is a star with a floating neutral, so phase
//! currents always sum to zero.

use torc_foc::MotorParams;

/// Simulated motor state.
pub struct MotorSim {
    pub params: MotorParams,
    /// Mechanical angle in radians.
    pub theta_mech: f32,
    /// Mechanical angular velocity in rad/s.
    pub omega: f32,
    /// Phase currents [A].
    pub i_abc: [f32; 3],
    /// Load torque in N·m.
    pub load_torque: f32,
    /// Rotor inertia in kg·m².
    pub inertia: f32,
    /// Friction coefficient.
    pub friction: f32,
}

impl MotorSim {
    pub fn new(params: MotorParams, inertia: f32) -> Self {
        Self {
            params,
            theta_mech: 0.0,
            omega: 0.0,
            i_abc: [0.0; 3],
            load_torque: 0.0,
            inertia,
            friction: 0.01,
        }
    }

    /// Step the simulation forward by `dt` seconds given applied phase voltages.
    pub fn step(&mut self, v_abc: [f32; 3], v_bus: f32, dt: f32) {
        let pp = self.params.pole_pairs as f32;
        let theta_e = torc_foc::math::wrap_angle(self.theta_mech * pp);

        // Back-EMF is d/dt of λ·cos(θe - phase): -λ·ωe·sin(θe - phase).
        let shape = [0.0, 2.0 * core::f32::consts::FRAC_PI_3, -2.0 * core::f32::consts::FRAC_PI_3]
            .map(|phase| -torc_foc::math::sin(theta_e - phase));
        let flux = self.params.flux_linkage;
        let bemf = shape.map(|s| flux * self.omega * pp * s);

        // The neutral floats to wherever the phase currents sum to zero.
        let v = v_abc.map(|x| x * v_bus);
        let v_neutral = (v.iter().sum::<f32>() - bemf.iter().sum::<f32>()) / 3.0;

        // V - Vn = IR + L di/dt + bemf → di/dt = (V - Vn - IR - bemf) / L
        let r = self.params.phase_resistance;
        let l = self.params.phase_inductance;
        for i in 0..3 {
            let di = (v[i] - v_neutral - self.i_abc[i] * r - bemf[i]) / l;
            self.i_abc[i] += di * dt;
        }

        // Electromagnetic torque (simplified)
        let torque_e = pp * flux * (0..3).map(|i| self.i_abc[i] * shape[i]).sum::<f32>();

        // Mechanical dynamics: J dω/dt = τ_e - τ_load - friction*ω
        let d_omega = (torque_e - self.load_torque - self.friction * self.omega) / self.inertia;
        self.omega += d_omega * dt;
        self.theta_mech += self.omega * dt;
    }

    /// Get simulated Hall sensor states for current position.
    pub fn hall_state(&self) -> (bool, bool, bool) {
        let theta_e =
            torc_foc::math::wrap_angle(self.theta_mech * self.params.pole_pairs as f32);
        let sector = (theta_e / (core::f32::consts::PI / 3.0)) as u8 % 6;
        // Standard Hall pattern for 6-step commutation
        match sector {
            0 => (true, false, true),
            1 => (true, false, false),
            2 => (true, true, false),
            3 => (false, true, false),
            4 => (false, true, true),
            5 => (false, false, true),
            _ => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f32::consts::TAU;
    use torc_foc::{clarke, park, svm};

    const V_BUS: f32 = 48.0;
    const DT: f32 = 1e-6;

    /// Made-up motor, not any real part.
    fn motor() -> MotorSim {
        let params = MotorParams {
            pole_pairs: 7,
            phase_resistance: 0.1,
            phase_inductance: 100e-6,
            flux_linkage: 0.01,
        };
        MotorSim::new(params, 1e-4)
    }

    fn i_dq(m: &MotorSim) -> [f32; 2] {
        let theta_e = m.theta_mech * m.params.pole_pairs as f32;
        let [alpha, beta] = clarke::forward(m.i_abc[0], m.i_abc[1], m.i_abc[2]);
        park::forward(alpha, beta, theta_e)
    }

    /// Equal duties put no voltage across a star winding, whatever the duty.
    #[test]
    fn common_mode_drives_no_current() {
        let mut m = motor();
        for _ in 0..1000 {
            m.step([0.5; 3], V_BUS, DT);
        }
        for i in m.i_abc {
            assert!(i.abs() < 1e-3, "{:?}", m.i_abc);
        }
    }

    #[test]
    fn phase_currents_sum_to_zero() {
        let mut m = motor();
        for _ in 0..1000 {
            m.step([0.55, 0.5, 0.48], V_BUS, DT);
        }
        assert!(m.i_abc[0] > 1.0);
        assert!(m.i_abc.iter().sum::<f32>().abs() < 1e-2, "{:?}", m.i_abc);
    }

    /// The same q voltage torc-foc would apply must push the rotor forwards.
    #[test]
    fn positive_q_current_gives_positive_torque() {
        for start in 0..12 {
            let mut m = motor();
            m.theta_mech = start as f32 / 12.0 * TAU / 7.0;
            for _ in 0..200 {
                let theta_e = m.theta_mech * 7.0;
                let [alpha, beta] = park::inverse(0.0, 1.0, theta_e);
                m.step(svm::modulate(alpha, beta, V_BUS), V_BUS, DT);
            }
            assert!(i_dq(&m)[1] > 0.5, "i_q = {}", i_dq(&m)[1]);
            assert!(m.omega > 0.0, "omega = {}", m.omega);
        }
    }

    /// Spinning forwards, back-EMF is along +q: shorted phases draw negative
    /// q current, which brakes.
    #[test]
    fn shorted_phases_brake() {
        let mut m = motor();
        m.omega = 100.0;
        for _ in 0..100 {
            m.step([0.0; 3], V_BUS, DT);
        }
        assert!(i_dq(&m)[1] < -1.0, "i_q = {}", i_dq(&m)[1]);
        assert!(m.omega < 100.0);
    }

    /// Current steady state against the closed form: i = V / R at standstill.
    #[test]
    fn standstill_current_matches_ohms_law() {
        let mut m = motor();
        m.inertia = 1e6;
        // d-axis at θ = 0 is phase A: no torque, so the rotor stays put.
        for _ in 0..20_000 {
            m.step(svm::modulate(1.0, 0.0, V_BUS), V_BUS, DT);
        }
        assert!((m.i_abc[0] - 10.0).abs() < 0.1, "{:?}", m.i_abc);
    }
}
