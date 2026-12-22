//! Register values that decide safety and timing, as plain functions so the
//! host can test them. RM is RM0440 rev 9.

use crate::{clock::CORE_HZ, pins::PHASE_CHANNEL};
use stm32_metapac::adc::{regs::Jsqr, vals::Exten};
use stm32_metapac::flash::regs::Optr;
use stm32_metapac::spi::{regs::Cr1 as SpiCr1, vals as spi};
use stm32_metapac::timer::{regs, vals};
use torc_control::a27;

/// Counter peak: centre-aligned, so one PWM period is two of these.
pub const HALF_PERIOD: u16 = (CORE_HZ as f32 / (2.0 * a27::PWM_HZ)) as u16;
/// Core cycles in one PWM period.
pub const PERIOD_CYCLES: u32 = 2 * HALF_PERIOD as u32;

/// True if the chip boots from flash whatever the CAN_RX / BOOT0 pin does:
/// nSWBOOT0 = 0 (ignore the pin) and nBOOT0 = 1 (RM 2.6.1).
pub fn boots_from_flash(options: Optr) -> bool {
    !options.n_swboot0() && options.n_boot0()
}

/// Core cycles in one brake period: 4 kHz. A27c switches the brake FET through
/// 330 Ω with edges of about 1 µs, and asks for at most 5 kHz.
pub const BRAKE_PERIOD_CYCLES: u32 = CORE_HZ / 4_000;

/// Compare value for a brake duty.
pub fn brake_compare(duty: f32) -> u16 {
    (duty.clamp(0.0, 1.0) * BRAKE_PERIOD_CYCLES as f32) as u16
}

/// Core cycles for one bit of the status LED: 1.25 µs.
pub const LED_BIT_CYCLES: u16 = (CORE_HZ / 800_000) as u16;
/// How long the data line is high for a 0 and for a 1: 0.3 and 0.7 µs. Fits both
/// parts the board lists for D6: SK6805 (0.2 to 0.4, 0.6 to 1.0) and
/// XL-1515RGBC-WS2812B (below 0.47, 0.58 to 1.0).
const LED_HIGH_CYCLES: [u16; 2] = [(CORE_HZ / 10_000_000 * 3) as u16, (CORE_HZ / 10_000_000 * 7) as u16];

/// Compare values that send one colour: green, red, blue, high bit first, then
/// low for good. The LED takes the colour once the line has been low for 0.2 ms.
pub type LedBits = [u16; 25];

pub const fn led_bits(red: u8, green: u8, blue: u8) -> LedBits {
    let colour = (green as u32) << 16 | (red as u32) << 8 | blue as u32;
    let mut bits = [0; 25];
    let mut n = 0;
    while n < 24 {
        bits[n] = LED_HIGH_CYCLES[(colour >> (23 - n) & 1) as usize];
        n += 1;
    }
    bits
}

/// Phase current at which the comparators trip the break [A]. Between the
/// software trip (67 A) and the end of the amplifiers' range (70 A).
pub const COMPARATOR_AMPS: f32 = 69.0;

/// DAC code for the comparators' threshold: 3761 counts. The DAC and the
/// amplifiers share one reference, so the supply cancels out.
///
/// The comparators only see current INTO the motor. Current out of it is left
/// to the software trip and the gate driver's VDS monitor.
pub fn comparator_code() -> u16 {
    a27::counts::current(COMPARATOR_AMPS)
}

/// Compare value for a duty. The high side is on while the counter is below
/// it, so the low sides are on around the peak.
pub fn compare(duty: f32) -> u16 {
    (duty.clamp(0.0, 1.0) * HALF_PERIOD as f32 + 0.5) as u16
}

/// ADC clock is the core clock over this.
pub const ADC_DIVIDER: u16 = 4;
/// Trigger latency and 12.5 cycles of sampling, in core cycles: starting this
/// much before the peak ends the sample on the peak.
pub const SAMPLE_LEAD: u16 = (3 + 13) * ADC_DIVIDER;

/// Dead-time code. RM 29.6.20: up to 127 it counts timer clocks.
pub const fn dead_time_code() -> u8 {
    let clocks = (a27::DEAD_TIME * CORE_HZ as f32 + 0.5) as u32;
    assert!(clocks < 128);
    clocks as u8
}

/// Break and dead time, bridge off.
///
/// - BKF = 0 (no filter): the break then needs no clock (RM 29.3.17), so it
///   works with the CPU halted or the oscillator dead.
/// - AOE = 0: once tripped, MOE stays 0 until software sets it.
/// - OSSI and OSSR: with MOE = 0 every gate output is driven low, not floating.
/// - LOCK level 3 freezes all of this, polarities and modes until reset.
pub fn bdtr() -> regs::BdtrAdv {
    let mut w = regs::BdtrAdv(0);
    w.set_dtg(dead_time_code());
    w.set_bke(0, true);
    w.set_bkp(0, vals::Bkp::ACTIVE_HIGH);
    w.set_bkf(0, vals::FilterValue::NO_FILTER);
    w.set_aoe(false);
    w.set_ossi(vals::Ossi::IDLE_LEVEL);
    w.set_ossr(vals::Ossr::IDLE_LEVEL);
    w.set_lock(vals::Lock::LEVEL3);
    w.set_moe(false);
    w
}

/// Break sources: nFAULT on the pin (active low, hence inverted against
/// BKP = active high) and comparators 3, 1 and 4 for phases U, V and W.
pub fn break_sources() -> regs::Af1Adv {
    let mut w = regs::Af1Adv(0);
    w.set_bkine(true);
    w.set_bkinp(vals::Bkinp::INVERTED);
    for comparator in [1, 3, 4] {
        w.set_bkcmpe(comparator - 1, true);
    }
    w
}

/// Three complementary pairs, all active high.
pub fn outputs() -> regs::CcerAdv {
    let mut w = regs::CcerAdv(0);
    for channel in PHASE_CHANNEL {
        w.set_cce(channel, true);
        w.set_ccne(channel, true);
    }
    w
}

/// True if any break source has tripped since the flags were last cleared.
pub fn tripped(sr: regs::SrAdv) -> bool {
    sr.bif(0) || sr.bif(1) || sr.sbif()
}

/// The value that clears the break flags and touches nothing else.
pub fn clear_trip() -> regs::SrAdv {
    let mut w = regs::SrAdv(u32::MAX);
    w.set_bif(0, false);
    w.set_bif(1, false);
    w.set_sbif(false);
    w
}

/// The value that clears the channel 4 flag, which starts the control interrupt.
pub fn clear_sample_flag() -> regs::SrAdv {
    let mut w = regs::SrAdv(u32::MAX);
    w.set_ccif(3, false);
    w
}

/// Injected trigger 8 is TIM1_TRGO2 (RM table 167).
pub fn injected(channels: [u8; 2]) -> Jsqr {
    let mut w = Jsqr(0);
    w.set_jl(1);
    w.set_jextsel(8);
    w.set_jexten(Exten::RISING_EDGE);
    w.set_jsq(0, channels[0]);
    w.set_jsq(1, channels[1]);
    w
}

/// SPI1 runs at the core clock. The encoder takes 16 MHz in mode 3; 10 MHz.
pub fn encoder_spi() -> SpiCr1 {
    let mut w = SpiCr1(0);
    w.set_cpol(spi::Cpol::IDLE_HIGH);
    w.set_cpha(spi::Cpha::SECOND_EDGE);
    w.set_br(spi::Br::DIV16);
    host(w)
}

/// The gate driver uses mode 1. Its open-drain SDO rises through 4.7 kΩ,
/// so it gets 1.25 MHz.
pub fn driver_spi() -> SpiCr1 {
    let mut w = SpiCr1(0);
    w.set_cpol(spi::Cpol::IDLE_LOW);
    w.set_cpha(spi::Cpha::SECOND_EDGE);
    w.set_br(spi::Br::DIV128);
    host(w)
}

fn host(mut w: SpiCr1) -> SpiCr1 {
    w.set_mstr(spi::Mstr::MASTER);
    w.set_ssm(true);
    w.set_ssi(true);
    w.set_spe(true);
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pwm_is_24_khz() {
        let hz = CORE_HZ as f32 / PERIOD_CYCLES as f32;
        assert!((hz / a27::PWM_HZ - 1.0).abs() < 2e-4, "{hz}");
        assert_eq!(dead_time_code(), 80);
    }

    #[test]
    fn compare_covers_the_whole_range() {
        assert_eq!(compare(0.0), 0);
        assert_eq!(compare(1.0), HALF_PERIOD);
        assert_eq!(compare(-1.0), 0);
        assert_eq!(compare(2.0), HALF_PERIOD);
        assert_eq!(compare(f32::NAN), 0);
    }

    #[test]
    fn only_the_production_option_bytes_pass() {
        // Bits 26 and 27, RM 5.7.8.
        let options = |boot0: u32, swboot0: u32| boots_from_flash(Optr(boot0 << 27 | swboot0 << 26));
        assert!(options(1, 0));
        assert!(!options(1, 1), "factory setting: the pin decides");
        assert!(!options(0, 0) && !options(0, 1));
    }

    #[test]
    fn brake_is_slow_enough_and_fits_the_timer() {
        assert!(CORE_HZ / BRAKE_PERIOD_CYCLES <= 5_000);
        assert!(BRAKE_PERIOD_CYCLES <= u16::MAX as u32);
        assert_eq!(brake_compare(0.0), 0);
        assert_eq!(brake_compare(f32::NAN), 0);
        // Above the reload value, so fully on has no gap.
        assert_eq!(brake_compare(1.0) as u32, BRAKE_PERIOD_CYCLES);
    }

    /// Decode the pulses with the limits of both LED datasheets.
    #[test]
    fn led_pulses_fit_both_parts() {
        let us = |cycles: u16| cycles as f32 / (CORE_HZ as f32 / 1e6);
        assert!((us(LED_BIT_CYCLES) - 1.25).abs() < 1e-3);
        for colour in [[0, 0, 0], [255, 255, 255], [0x81, 0x42, 0x18]] {
            let [red, green, blue] = colour;
            let bits = led_bits(red, green, blue);
            let mut sent = 0u32;
            for &high in &bits[..24] {
                let (high, low) = (us(high), us(LED_BIT_CYCLES - high));
                let one = high > 0.5;
                if one {
                    assert!((0.6..=1.0).contains(&high) && low >= 0.4);
                } else {
                    assert!((0.2..=0.4).contains(&high) && low >= 0.8);
                }
                sent = sent << 1 | one as u32;
            }
            assert_eq!(sent, u32::from_be_bytes([0, green, red, blue]));
            assert_eq!(bits[24], 0, "the line must end low");
        }
    }

    /// Bit positions from RM 29.6.20, not from the register crate.
    #[test]
    fn break_latches_needs_no_clock_and_is_locked() {
        let v = bdtr().0;
        assert_eq!(v & 0xFF, 80, "dead time");
        assert_eq!(v >> 8 & 0b11, 3, "LOCK level 3");
        assert_eq!(v >> 10 & 0b11, 0b11, "OSSI and OSSR");
        assert_eq!(v >> 12 & 1, 1, "BKE");
        assert_eq!(v >> 13 & 1, 1, "BKP active high");
        assert_eq!(v >> 14 & 1, 0, "AOE: no automatic restart");
        assert_eq!(v >> 15 & 1, 0, "MOE: starts off");
        assert_eq!(v >> 16 & 0xF, 0, "BKF: no filter, so no clock");
    }

    /// Bit positions from RM 29.6.26.
    #[test]
    fn every_overcurrent_source_reaches_the_break() {
        let v = break_sources().0;
        assert_eq!(v & 0x1FF, 1 | 1 << 1 | 1 << 3 | 1 << 4, "BKIN, COMP1, COMP3, COMP4");
        assert_eq!(v >> 9 & 1, 1, "BKIN inverted: nFAULT is active low");
        assert_eq!(v >> 10 & 0xF, 0, "comparators active high");
    }

    #[test]
    fn trip_flags_are_read_and_cleared() {
        for bit in [7, 8, 13] {
            assert!(tripped(regs::SrAdv(1 << bit)));
            assert_eq!(clear_trip().0 >> bit & 1, 0);
        }
        assert!(!tripped(regs::SrAdv(!(1 << 7 | 1 << 8 | 1 << 13))));
        assert_eq!(clear_trip().0.count_zeros(), 3);
        // Starting a period must never clear a trip.
        assert_eq!(!clear_sample_flag().0, 1 << 4);
    }

    #[test]
    fn outputs_are_complementary_and_active_high() {
        // CCxE and CCxNE for channels 1 to 3, no polarity bits.
        assert_eq!(outputs().0, 0x0555);
    }

    #[test]
    fn comparators_trip_between_software_and_full_scale() {
        let limits = torc_control::Limits::a27_12s();
        let amps = a27::current(comparator_code(), a27::CURRENT_ZERO_COUNTS);
        assert!(amps > limits.current_trip && amps < a27::CURRENT_FULL_SCALE, "{amps}");
        assert_eq!(comparator_code(), 3761);
    }

    #[test]
    fn sample_fits_the_shortest_low_side_pulse() {
        let half_pulse = a27::MIN_LOW_SIDE_TIME / 2.0 * CORE_HZ as f32;
        assert!((SAMPLE_LEAD as f32) < half_pulse);
    }
}
