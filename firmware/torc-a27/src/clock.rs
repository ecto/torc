//! Clock tree numbers. Both sources give the same 160 MHz core clock.

/// PLL settings: VCO = input / m * n, core = VCO / 2, CAN = VCO / 4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pll {
    pub input_hz: u32,
    pub m: u8,
    pub n: u8,
}

/// Y1 on A27c.
pub const EXTERNAL: Pll = Pll { input_hz: 25_000_000, m: 5, n: 64 };
/// The chip's own oscillator. Its 1 % error is too much for CAN.
pub const INTERNAL: Pll = Pll { input_hz: 16_000_000, m: 4, n: 80 };

impl Pll {
    pub const fn vco_hz(&self) -> u32 {
        self.input_hz / self.m as u32 * self.n as u32
    }
}

pub const CORE_HZ: u32 = EXTERNAL.vco_hz() / 2;
pub const CAN_HZ: u32 = EXTERNAL.vco_hz() / 4;

/// How long to wait for Y1 [s]. Its datasheet allows 5 ms.
pub const EXTERNAL_START: f32 = 0.02;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sources_give_the_same_clocks_within_limits() {
        assert_eq!(EXTERNAL.vco_hz(), INTERNAL.vco_hz());
        assert_eq!((CORE_HZ, CAN_HZ), (160_000_000, 80_000_000));
        for pll in [EXTERNAL, INTERNAL] {
            // DS12589: PLL input 2.66 to 16 MHz, VCO 96 to 344 MHz, core up to 170 MHz.
            let input = pll.input_hz / pll.m as u32;
            assert!((2_660_000..=16_000_000).contains(&input));
            assert!((96_000_000..=344_000_000).contains(&pll.vco_hz()));
            assert_eq!(pll.input_hz % pll.m as u32, 0);
        }
    }
}
