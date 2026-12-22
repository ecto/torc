//! What differs from one drive to the next.

use torc_control::{Config, Limits};
use torc_foc::MotorParams;

/// CAN node number.
pub const NODE: u8 = 1;

/// The motor. There is no default: without one the firmware blinks and never
/// touches the bridge.
pub const CONFIG: Option<Config> =
    if cfg!(feature = "example-motor") { Some(example()) } else { None };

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
