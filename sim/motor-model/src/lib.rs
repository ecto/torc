//! PMSM motor electrical and mechanical simulation.
//!
//! Simulates a brushless motor for hardware-in-the-loop testing without real
//! hardware. Feed it PWM duty cycles, get back phase currents, RPM, and
//! mechanical position.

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

        // Simplified: compute back-EMF and phase currents
        let bemf_a = self.params.flux_linkage * self.omega * pp * torc_foc::math::sin(theta_e);
        let bemf_b = self.params.flux_linkage
            * self.omega
            * pp
            * torc_foc::math::sin(theta_e - 2.0 * core::f32::consts::FRAC_PI_3);
        let bemf_c = self.params.flux_linkage
            * self.omega
            * pp
            * torc_foc::math::sin(theta_e + 2.0 * core::f32::consts::FRAC_PI_3);

        // V = IR + L di/dt + bemf → di/dt = (V - IR - bemf) / L
        let r = self.params.phase_resistance;
        let l = self.params.phase_inductance;
        for (i, (v, bemf)) in [
            (v_abc[0] * v_bus, bemf_a),
            (v_abc[1] * v_bus, bemf_b),
            (v_abc[2] * v_bus, bemf_c),
        ]
        .iter()
        .enumerate()
        {
            let di = (v - self.i_abc[i] * r - bemf) / l;
            self.i_abc[i] += di * dt;
        }

        // Electromagnetic torque (simplified)
        let torque_e = pp * self.params.flux_linkage
            * (self.i_abc[0] * torc_foc::math::sin(theta_e)
                + self.i_abc[1]
                    * torc_foc::math::sin(theta_e - 2.0 * core::f32::consts::FRAC_PI_3)
                + self.i_abc[2]
                    * torc_foc::math::sin(theta_e + 2.0 * core::f32::consts::FRAC_PI_3));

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
