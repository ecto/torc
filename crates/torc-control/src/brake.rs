//! Brake chopper with an energy budget for the resistors.
//!
//! The board has no hardware limit on brake time, so this is the only thing
//! keeping the bank inside its pulse rating.

use crate::a27;

#[derive(Debug, Clone, Copy, Default)]
pub struct Brake {
    /// Energy in the resistors above what they shed continuously [J].
    energy: f32,
    exhausted: bool,
}

impl Brake {
    /// Duty for this period. `band` is where the duty goes from 0 to 1 [V].
    pub fn update(&mut self, v_bus: f32, band: (f32, f32), dt: f32) -> f32 {
        let wanted = ((v_bus - band.0) / (band.1 - band.0)).clamp(0.0, 1.0);

        if self.energy >= a27::BRAKE_JOULES {
            self.exhausted = true;
        } else if self.energy < a27::BRAKE_JOULES / 2.0 {
            self.exhausted = false;
        }
        let duty = if self.exhausted { 0.0 } else { wanted };

        let power = duty * v_bus * v_bus / a27::BRAKE_OHMS;
        self.energy = (self.energy + (power - a27::BRAKE_WATTS) * dt).max(0.0);
        duty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAND: (f32, f32) = (53.0, 55.0);

    #[test]
    fn off_below_the_band_full_above() {
        let mut brake = Brake::default();
        assert_eq!(brake.update(50.4, BAND, a27::DT), 0.0);
        assert!((brake.update(54.0, BAND, a27::DT) - 0.5).abs() < 1e-3);
        assert_eq!(brake.update(58.0, BAND, a27::DT), 1.0);
    }

    #[test]
    fn stuck_high_bus_cannot_cook_the_resistors() {
        let mut brake = Brake::default();
        let (mut joules, mut longest, mut run) = (0.0f64, 0u32, 0u32);
        let seconds = 60;
        for _ in 0..seconds * a27::PWM_HZ as u32 {
            let duty = brake.update(55.0, BAND, a27::DT);
            joules += (duty * 55.0 * 55.0 / a27::BRAKE_OHMS * a27::DT) as f64;
            run = if duty > 0.0 { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        let average = joules / seconds as f64;
        assert!(average < 1.1 * a27::BRAKE_WATTS as f64, "average {average} W");
        assert!(longest as f32 * a27::DT < 0.51, "longest {} s", longest as f32 * a27::DT);
    }
}
