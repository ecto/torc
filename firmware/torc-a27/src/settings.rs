//! What differs from one drive to the next.

use torc_control::record::{Record, RecordError, BYTES};
use torc_control::{Config, Limits, MotorLimit};
use torc_foc::MotorParams;

/// CAN node number.
#[cfg(not(feature = "bench"))]
pub const NODE: u8 = 1;
#[cfg(feature = "bench")]
pub const NODE: u8 = crate::can::bench::NODE;

/// The motor and board data from its own flash page, for the chip it runs on.
/// There is no default: without it the firmware blinks and never touches the
/// bridge.
pub fn config(page: &[u8; BYTES], chip: [u32; 3]) -> Result<Config, RecordError> {
    if cfg!(feature = "example-motor") {
        return Ok(example());
    }
    Record::decode(page)?.config(chip, limits())
}

/// Made-up numbers that belong to no real motor.
pub const fn example() -> Config {
    Config {
        motor: MotorParams {
            pole_pairs: 7,
            phase_resistance: 0.1,
            phase_inductance: 100e-6,
            flux_linkage: 0.01,
        },
        encoder_offset: 0.0,
        encoder_reversed: false,
        current_bandwidth: 3000.0,
        current_slew: 20_000.0,
        speed_trip: 400.0,
        motor_limit: MotorLimit { hold: 5.0, peak: 20.0, seconds: 3.0 },
        bus_scale: 1.0,
        limits: limits(),
    }
}

#[cfg(not(feature = "bench"))]
const fn limits() -> Limits {
    Limits::a27_12s()
}

/// `TORC_BENCH_AMPS` when building, or 2 A.
#[cfg(feature = "bench")]
const fn limits() -> Limits {
    Limits::bench(match option_env!("TORC_BENCH_AMPS") {
        Some(text) => number(text),
        None => 2,
    })
}

/// One or two digits. Anything else stops the build.
#[cfg(feature = "bench")]
const fn number(text: &str) -> u8 {
    match text.as_bytes() {
        [a @ b'0'..=b'9'] => *a - b'0',
        [a @ b'0'..=b'9', b @ b'0'..=b'9'] => (*a - b'0') * 10 + *b - b'0',
        _ => panic!("TORC_BENCH_AMPS must be a whole number of amps"),
    }
}

#[cfg(all(test, feature = "bench"))]
mod tests {
    use super::*;

    #[test]
    fn bench_current_is_read_as_written() {
        assert_eq!([number("5"), number("07"), number("30")], [5, 7, 30]);
    }
}

#[cfg(all(test, not(feature = "example-motor")))]
mod record_tests {
    use super::*;

    const CHIP: [u32; 3] = [7, 8, 9];

    #[test]
    fn an_empty_page_gives_no_configuration() {
        assert_eq!(config(&[0xFF; BYTES], CHIP).err(), Some(RecordError::Missing));
    }

    /// Only a bench build runs without "angle checked": it is what checks it.
    #[test]
    fn a_record_has_to_be_for_this_chip_and_checked() {
        let page = Record::new(&example(), CHIP, *b"made-up motor 01").encode();
        assert_eq!(config(&page, [7, 8, 1]).err(), Some(RecordError::OtherBoard));
        let got = config(&page, CHIP);
        if cfg!(feature = "bench") {
            assert!(got.unwrap().validate().is_ok());
        } else {
            assert_eq!(got.err(), Some(RecordError::AngleNotChecked));
        }
    }
}
