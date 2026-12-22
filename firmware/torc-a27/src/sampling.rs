//! Which ADC measures what.
//!
//! The two phases that matter are always converted at the same instant, one on
//! each ADC, followed by the leftover phase and the bus. Phase W reaches only
//! ADC1, so the order depends on which phase may be skipped.

/// ADC channels of phases U V W.
const CHANNEL: [u8; 3] = [1, 2, 15];
pub const BUS_CHANNEL: u8 = 17;
pub const BATTERY_CHANNEL: u8 = 3;
pub const TEMPERATURE_CHANNEL: u8 = 4;

/// Two injected conversions on each ADC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sequence {
    /// Phases on ADC1, in order.
    pub adc1: [usize; 2],
    /// Phase on ADC2, before the bus.
    pub adc2: usize,
}

impl Sequence {
    /// The sequence that samples both phases other than `unsampled` first.
    pub const fn skipping(unsampled: usize) -> Self {
        match unsampled {
            0 => Self { adc1: [2, 0], adc2: 1 },
            1 => Self { adc1: [2, 1], adc2: 0 },
            _ => Self { adc1: [0, 2], adc2: 1 },
        }
    }

    pub fn adc1_channels(&self) -> [u8; 2] {
        self.adc1.map(|phase| CHANNEL[phase])
    }

    pub fn adc2_channels(&self) -> [u8; 2] {
        [CHANNEL[self.adc2], BUS_CHANNEL]
    }

    /// Sort results into phases U V W and the bus.
    pub fn sort(&self, adc1: [u16; 2], adc2: [u16; 2]) -> ([u16; 3], u16) {
        let mut phase = [0; 3];
        phase[self.adc1[0]] = adc1[0];
        phase[self.adc1[1]] = adc1[1];
        phase[self.adc2] = adc2[0];
        (phase, adc2[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_needed_pair_is_simultaneous_and_reachable() {
        for skip in 0..3 {
            let s = Sequence::skipping(skip);
            assert_ne!(s.adc1[0], skip);
            assert_ne!(s.adc2, skip);
            assert_eq!(s.adc1[1], skip);
            // Phase W has no ADC2 input, and one channel must not be on both ADCs at once.
            assert_ne!(s.adc2, 2);
            let (a, b) = (s.adc1_channels(), s.adc2_channels());
            assert!(a[0] != b[0] && a[1] != b[1]);
        }
    }

    #[test]
    fn results_land_on_their_phase() {
        for skip in 0..3 {
            let s = Sequence::skipping(skip);
            // Pretend each channel reads its own number.
            let read = |channels: [u8; 2]| channels.map(u16::from);
            let (phase, bus) = s.sort(read(s.adc1_channels()), read(s.adc2_channels()));
            assert_eq!(phase, [1, 2, 15]);
            assert_eq!(bus, 17);
        }
    }
}
