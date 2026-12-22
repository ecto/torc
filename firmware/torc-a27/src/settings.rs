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
        limits: Limits::a27_12s(),
    }
}
