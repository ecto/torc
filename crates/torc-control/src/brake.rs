//! Brake chopper with an energy budget for the resistors.
//!
//! The board has no hardware limit on brake time, so this is the only thing
//! keeping the bank inside its pulse rating.

use crate::a27;

#[derive(Debug, Clone, Copy)]
pub struct Brake {
    /// Energy in the resistors above what they shed continuously [J].
    energy: f32,
    exhausted: bool,
    /// Energy burnt with the bridge off since the bus was last below the band [J].
    burnt: f32,
}

/// A bus that is still high after this much energy, with the bridge off, is most
/// likely held up by a supply (a full 13S or 14S pack), not by regeneration.
const SUPPLY_JOULES: f32 = 2.0 * a27::BRAKE_JOULES;

/// Starts with the budget used up. Nothing remembers how hot the resistors were
/// before a reset, and with a fresh budget a repeating reset under a high bus
/// would cook them. So the brake first works about 1.5 s after start-up.
impl Default for Brake {
    fn default() -> Self {
        Self { energy: a27::BRAKE_JOULES, exhausted: true, burnt: 0.0 }
    }
}

impl Brake {
    /// Duty for this period. `band` is where the duty goes from 0 to 1 [V].
    ///
    /// Stops once a supply seems to hold the bus up, until the bus has been
    /// below the band again.
    pub fn update(&mut self, v_bus: f32, band: (f32, f32), bridge_on: bool, dt: f32) -> f32 {
        let wanted = ((v_bus - band.0) / (band.1 - band.0)).clamp(0.0, 1.0);

        if self.energy >= a27::BRAKE_JOULES {
            self.exhausted = true;
        } else if self.energy < a27::BRAKE_JOULES / 2.0 {
            self.exhausted = false;
        }
        if v_bus < band.0 {
            self.burnt = 0.0;
        }
        let stopped = self.exhausted || self.burnt >= SUPPLY_JOULES;
        let duty = if stopped { 0.0 } else { wanted };

        let power = duty * v_bus * v_bus / a27::BRAKE_OHMS;
        if !bridge_on {
            self.burnt += power * dt;
        }
        self.energy = (self.energy + (power - a27::BRAKE_WATTS) * dt).max(0.0);
        duty
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    const BAND: (f32, f32) = (53.0, 55.0);

    /// The board's limits: 0.5 s fully on, 14 % in the long run at 55 V.
    #[test]
    fn stays_inside_the_board_limits() {
        let mut brake = cool();
        let mut on = |seconds: f32| {
            let ticks = (seconds * a27::PWM_HZ) as u32;
            (0..ticks).map(|_| brake.update(55.0, BAND, true, a27::DT) as f64).collect::<std::vec::Vec<_>>()
        };
        let first = on(2.0).iter().take_while(|&&d| d > 0.0).count() as f32 * a27::DT;
        assert!(first < 0.5, "{first} s");
        let long = on(60.0);
        // Whole on-off cycles only: from one start to the last.
        let starts = || (1..long.len()).filter(|&n| long[n] > 0.0 && long[n - 1] == 0.0);
        let cycles = &long[starts().next().unwrap()..starts().last().unwrap()];
        let mean = cycles.iter().sum::<f64>() / cycles.len() as f64;
        assert!(mean > 0.12 && mean <= 0.14, "{mean}");
    }

    /// A brake that has had time to cool.
    fn cool() -> Brake {
        let mut brake = Brake::default();
        for _ in 0..(4.0 * a27::PWM_HZ) as u32 {
            brake.update(48.0, BAND, true, a27::DT);
        }
        brake
    }

    #[test]
    fn off_below_the_band_full_above() {
        let mut brake = cool();
        assert_eq!(brake.update(50.4, BAND, true, a27::DT), 0.0);
        assert!((brake.update(54.0, BAND, true, a27::DT) - 0.5).abs() < 1e-3);
        assert_eq!(brake.update(58.0, BAND, true, a27::DT), 1.0);
    }

    #[test]
    fn stuck_high_bus_cannot_cook_the_resistors() {
        let mut brake = cool();
        let (mut joules, mut longest, mut run) = (0.0f64, 0u32, 0u32);
        let seconds = 60;
        for _ in 0..seconds * a27::PWM_HZ as u32 {
            let duty = brake.update(55.0, BAND, true, a27::DT);
            joules += (duty * 55.0 * 55.0 / a27::BRAKE_OHMS * a27::DT) as f64;
            run = if duty > 0.0 { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        let average = joules / seconds as f64;
        assert!(average < 1.1 * a27::BRAKE_WATTS as f64, "average {average} W");
        assert!(longest as f32 * a27::DT < 0.51, "longest {} s", longest as f32 * a27::DT);
    }

    /// Seconds of full braking within `seconds`.
    fn on_time(brake: &mut Brake, volts: f32, bridge_on: bool, seconds: f32) -> f32 {
        let ticks = (seconds * a27::PWM_HZ) as u32;
        (0..ticks).map(|_| brake.update(volts, BAND, bridge_on, a27::DT) * a27::DT).sum()
    }

    #[test]
    fn a_supply_that_holds_the_bus_up_stops_the_brake() {
        // Full 13S and 14S packs, one before and one after power-up.
        for (mut brake, volts) in [(cool(), 58.8), (Brake::default(), 54.6)] {
            let watts = volts * volts / a27::BRAKE_OHMS;
            let joules = on_time(&mut brake, volts, false, 30.0) * watts;
            assert!((joules / SUPPLY_JOULES - 1.0).abs() < 0.02, "{joules} J at {volts} V");
            assert_eq!(on_time(&mut brake, volts, false, 60.0), 0.0);
            // Turning the bridge on does not bring it back; a lower bus does.
            assert_eq!(on_time(&mut brake, volts, true, 1.0), 0.0);
            brake.update(52.9, BAND, false, a27::DT);
            assert!(on_time(&mut brake, volts, false, 1.0) > 0.1);
        }
    }

    #[test]
    fn regeneration_with_the_bridge_on_never_looks_like_a_supply() {
        let mut brake = cool();
        on_time(&mut brake, 55.0, true, 60.0);
        assert!(on_time(&mut brake, 55.0, true, 5.0) > 0.4);
    }
}
