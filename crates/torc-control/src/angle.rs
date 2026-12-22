//! Does the measured rotor angle belong to the motor that is really turning?
//!
//! Every reading of a wrongly mounted or wrongly configured encoder looks fine.
//! Only the torque is wrong, and with the angle half a turn off it speeds the
//! motor up the wrong way. A turning motor gives it away: its magnets induce a
//! voltage whose size and direction follow from angle and speed. This compares
//! that with the voltage the current loop needs.
//!
//! A motor that does not turn induces nothing, so **at standstill a wrong angle
//! cannot be seen here**.

use torc_foc::{math, FocState, MotorParams};

/// Periods with a mismatch, less those without, that make a fault: 2 ms.
const TICKS: u32 = 48;
/// Tolerated mismatch as a fraction of the magnets' voltage. Allows an angle
/// about 29° electrical off, or the flux wrong by half.
const RELATIVE: f32 = 0.5;
/// Resistance error, mostly a hot winding.
const RESISTANCE: f32 = 0.5;
/// Voltage lost to 0.5 µs of dead time at 24 kHz, with some reserve, as a
/// fraction of the bus.
const DEAD_TIME: f32 = 0.02;
/// Current noise between two samples [A].
const NOISE: f32 = 0.1;
/// Everything else [V].
const FLOOR: f32 = 0.3;

#[derive(Debug, Clone, Copy, Default)]
pub struct AngleCheck {
    /// Current and voltage of the period before.
    last: Option<([f32; 2], [f32; 2])>,
    count: u32,
}

impl AngleCheck {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Feed one period while the bridge runs. `omega` is electrical [rad/s].
    pub fn update(&mut self, foc: &FocState, motor: &MotorParams, omega: f32, v_bus: f32, dt: f32) {
        // The voltage of the period before drove the current to where it is now.
        let Some((i_before, [v_d, v_q])) = self.last.replace((foc.i_dq, foc.v_dq)) else {
            return;
        };
        let (r, l) = (motor.phase_resistance, motor.phase_inductance);
        let [i_d, i_q] = foc.i_dq;
        let rise = [i_d - i_before[0], i_q - i_before[1]].map(|di| l * di / dt);
        let magnets = omega * motor.flux_linkage;

        let d = v_d - r * i_d - rise[0] + omega * l * i_q;
        let q = v_q - r * i_q - rise[1] - omega * l * i_d - magnets;
        let allowed = RELATIVE * magnets.abs()
            + RESISTANCE * r * math::sqrt(i_d * i_d + i_q * i_q)
            + DEAD_TIME * v_bus
            + NOISE * l / dt
            + FLOOR;

        // Written so that a NaN counts as a mismatch.
        let fits = d * d + q * q <= allowed * allowed;
        self.count = if fits { self.count.saturating_sub(1) } else { self.count + 1 };
    }

    pub fn wrong(&self) -> bool {
        self.count >= TICKS
    }
}
