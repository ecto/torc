//! What belongs to one board with one motor: motor values, encoder mounting,
//! voltage calibration. Kept outside the program, so the program can be public.
//!
//! The drive only reads this, once, so on the chip the code stays in flash
//! (`.text.setup`). A tool on a computer makes it.
//!
//! Layout, version 1, little-endian, 32-bit words:
//!
//! | Word | Content |
//! |------|---------|
//! | 0 | [`MAGIC`] |
//! | 1 | version |
//! | 2-4 | serial number of the chip |
//! | 5-8 | serial number of the motor, 16 bytes |
//! | 9 | pole pairs |
//! | 10-12 | f32: resistance [Ω], inductance [H], flux [Wb] |
//! | 13-14 | f32: loop bandwidth [rad/s], current slew [A/s] |
//! | 15 | f32: speed trip [rad/s] |
//! | 16-18 | f32: holding current [A], peak current [A], seconds at the peak |
//! | 19 | f32: bus voltage, true over read |
//! | 20-21 | f32 encoder offset [rad], 1 if it counts backwards |
//! | 22 | [`CHECKED`] once the angle was checked, else 0 |
//! | 23 | CRC-32 of everything before |

use crate::config::{Config, Limits, MotorLimit};
use crate::mounting::{self, Mounting, MountingError, Sample};
use core::f32::consts::TAU;
use torc_foc::{math::wrap_angle, MotorParams};

pub const MAGIC: u32 = u32::from_le_bytes(*b"TORC");
pub const VERSION: u32 = 1;
const CHECKED: u32 = 0x600D_A361;
/// A second run of the check may differ this much [rad, electrical]: 5°.
const REPEAT: f32 = TAU / 72.0;
const WORDS: usize = 24;
pub const BYTES: usize = WORDS * 4;
/// Zeros over the last 8 bytes, [`CHECKED`] and the CRC, make any record void.
/// Flash allows only that over something already written.
pub const VOID_AT: usize = BYTES - 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordError {
    /// Nothing there.
    Missing,
    /// Made for another version of the firmware.
    Version,
    Damaged,
    /// Made for another board.
    OtherBoard,
    /// The motor has no serial number.
    NoMotor,
    /// The encoder's mounting was not checked with this board and motor.
    AngleNotChecked,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Record {
    pub chip: [u32; 3],
    pub motor_serial: [u8; 16],
    pub motor: MotorParams,
    pub current_bandwidth: f32,
    pub current_slew: f32,
    pub speed_trip: f32,
    pub motor_limit: MotorLimit,
    pub bus_scale: f32,
    mounting: Mounting,
    checked: bool,
}

impl Record {
    /// For a board and a motor that have not been checked together.
    pub fn new(config: &Config, chip: [u32; 3], motor_serial: [u8; 16]) -> Self {
        Self {
            chip,
            motor_serial,
            motor: config.motor,
            current_bandwidth: config.current_bandwidth,
            current_slew: config.current_slew,
            speed_trip: config.speed_trip,
            motor_limit: config.motor_limit,
            bus_scale: config.bus_scale,
            mounting: Mounting {
                encoder_offset: config.encoder_offset,
                encoder_reversed: config.encoder_reversed,
            },
            checked: false,
        }
    }

    pub fn mounting(&self) -> Mounting {
        self.mounting
    }

    pub fn checked(&self) -> bool {
        self.checked
    }

    /// A new mounting has to be checked again.
    pub fn set_mounting(&mut self, mounting: Mounting) {
        self.mounting = mounting;
        self.checked = false;
    }

    /// Check the stored mounting with a new run of the fixed-angle check. It has
    /// to pass both ways and give the same offset and direction.
    ///
    /// `counts_down` is what a person saw when turning the shaft forwards by
    /// hand. Swapped phases turn the rotor the other way, so then it disagrees
    /// with the run. The run alone cannot tell.
    pub fn check_angle(&mut self, samples: &[Sample], counts_down: bool) -> Result<bool, MountingError> {
        self.checked = false;
        let found = mounting::find(self.motor.pole_pairs, samples)?;
        let half = TAU / 2.0;
        let apart = wrap_angle(found.encoder_offset - self.mounting.encoder_offset + half) - half;
        self.checked = found.encoder_reversed == self.mounting.encoder_reversed
            && found.encoder_reversed == counts_down
            && apart.abs() < REPEAT;
        Ok(self.checked)
    }

    /// Motor, encoder or board was changed, or the encoder calibrated itself.
    pub fn void_angle(&mut self) {
        self.checked = false;
    }

    pub fn encode(&self) -> [u8; BYTES] {
        let serial = |n: usize| u32::from_le_bytes(core::array::from_fn(|k| self.motor_serial[4 * n + k]));
        let m = &self.motor;
        let words: [u32; WORDS - 1] = [
            MAGIC,
            VERSION,
            self.chip[0],
            self.chip[1],
            self.chip[2],
            serial(0),
            serial(1),
            serial(2),
            serial(3),
            m.pole_pairs as u32,
            m.phase_resistance.to_bits(),
            m.phase_inductance.to_bits(),
            m.flux_linkage.to_bits(),
            self.current_bandwidth.to_bits(),
            self.current_slew.to_bits(),
            self.speed_trip.to_bits(),
            self.motor_limit.hold.to_bits(),
            self.motor_limit.peak.to_bits(),
            self.motor_limit.seconds.to_bits(),
            self.bus_scale.to_bits(),
            self.mounting.encoder_offset.to_bits(),
            self.mounting.encoder_reversed as u32,
            if self.checked { CHECKED } else { 0 },
        ];
        let mut bytes = [0; BYTES];
        for (to, word) in bytes.chunks_exact_mut(4).zip(words) {
            to.copy_from_slice(&word.to_le_bytes());
        }
        let crc = crc32(&bytes[..BYTES - 4]);
        bytes[BYTES - 4..].copy_from_slice(&crc.to_le_bytes());
        bytes
    }

    #[inline(never)]
    #[cfg_attr(target_os = "none", link_section = ".text.setup")]
    pub fn decode(bytes: &[u8; BYTES]) -> Result<Self, RecordError> {
        let word = |n: usize| u32::from_le_bytes(core::array::from_fn(|k| bytes[4 * n + k]));
        let float = |n: usize| f32::from_bits(word(n));
        if word(0) != MAGIC {
            return Err(RecordError::Missing);
        }
        if word(WORDS - 1) != crc32(&bytes[..BYTES - 4]) {
            return Err(RecordError::Damaged);
        }
        if word(1) != VERSION {
            return Err(RecordError::Version);
        }
        let pole_pairs = u8::try_from(word(9)).map_err(|_| RecordError::Damaged)?;
        let (encoder_reversed, checked) = match (word(21), word(22)) {
            (reversed @ 0..=1, 0) => (reversed == 1, false),
            (reversed @ 0..=1, CHECKED) => (reversed == 1, true),
            _ => return Err(RecordError::Damaged),
        };
        Ok(Self {
            chip: [word(2), word(3), word(4)],
            motor_serial: core::array::from_fn(|n| bytes[20 + n]),
            motor: MotorParams {
                pole_pairs,
                phase_resistance: float(10),
                phase_inductance: float(11),
                flux_linkage: float(12),
            },
            current_bandwidth: float(13),
            current_slew: float(14),
            speed_trip: float(15),
            motor_limit: MotorLimit { hold: float(16), peak: float(17), seconds: float(18) },
            bus_scale: float(19),
            mounting: Mounting { encoder_offset: float(20), encoder_reversed },
            checked,
        })
    }

    /// The configuration for the board with this `chip`. A bench build may use a
    /// record whose angle is not checked yet, because checking needs one.
    /// [`Config::validate`] still has to look at the values.
    #[inline(never)]
    #[cfg_attr(target_os = "none", link_section = ".text.setup")]
    pub fn config(&self, chip: [u32; 3], limits: Limits) -> Result<Config, RecordError> {
        if self.chip != chip {
            return Err(RecordError::OtherBoard);
        }
        if self.motor_serial == [0; 16] {
            return Err(RecordError::NoMotor);
        }
        if !self.checked && !cfg!(feature = "bench") {
            return Err(RecordError::AngleNotChecked);
        }
        Ok(Config {
            motor: self.motor,
            encoder_offset: self.mounting.encoder_offset,
            encoder_reversed: self.mounting.encoder_reversed,
            current_bandwidth: self.current_bandwidth,
            current_slew: self.current_slew,
            speed_trip: self.speed_trip,
            motor_limit: self.motor_limit,
            bus_scale: self.bus_scale,
            limits,
        })
    }
}

/// The common one (zip, Ethernet), bit by bit: it runs once.
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |crc, &byte| {
        (0..8).fold(crc ^ byte as u32, |c, _| if c & 1 != 0 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHIP: [u32; 3] = [1, 2, 3];

    /// Field once round and back, encoder mounted as given.
    fn run(offset: f32, reversed: bool) -> [Sample; 33] {
        core::array::from_fn(|n| {
            let field = (if n <= 16 { n } else { 32 - n }) as f32 * TAU / 16.0;
            let turn = ((field + offset) / 7.0 / TAU * 4_294_967_296.0) as i64 as u32;
            Sample { field, encoder: if reversed { turn.wrapping_neg() } else { turn } }
        })
    }

    /// Made-up numbers that belong to no real motor.
    fn record() -> Record {
        let config = Config {
            motor: MotorParams { pole_pairs: 7, phase_resistance: 0.1, phase_inductance: 1e-4, flux_linkage: 0.01 },
            encoder_offset: -1.25,
            encoder_reversed: true,
            current_bandwidth: 3000.0,
            current_slew: 20_000.0,
            speed_trip: 400.0,
            motor_limit: MotorLimit { hold: 5.0, peak: 20.0, seconds: 3.0 },
            bus_scale: 1.01,
            limits: Limits::a27_12s(),
        };
        let mut record = Record::new(&config, CHIP, *b"made-up motor 01");
        assert_eq!(record.check_angle(&run(-1.25, true), true), Ok(true));
        record
    }

    #[test]
    fn crc_matches_the_published_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn round_trips_and_gives_a_valid_configuration() {
        let got = Record::decode(&record().encode()).unwrap();
        assert_eq!(got, record());
        let config = got.config(CHIP, Limits::a27_12s()).unwrap();
        assert!(config.validate().is_ok());
        assert!(config.encoder_reversed && config.encoder_offset == -1.25);
    }

    #[test]
    fn every_flipped_bit_is_refused() {
        let good = record().encode();
        for bit in 0..BYTES * 8 {
            let mut bad = good;
            bad[bit / 8] ^= 1 << (bit % 8);
            assert!(Record::decode(&bad).is_err(), "bit {bit}");
        }
    }

    /// Zeros over the tail, also if the power fails on the way: then any of its set
    /// bits may have gone to zero, but none the other way.
    #[test]
    fn a_voided_record_is_refused_even_halfway() {
        let good = record().encode();
        let tail = u64::from_le_bytes(good[VOID_AT..].try_into().unwrap());
        let mut random = 1u64;
        for n in 0..100_000 {
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let left = if n == 0 { 0 } else { tail & (random ^ random >> 31) };
            let mut bad = good;
            bad[VOID_AT..].copy_from_slice(&left.to_le_bytes());
            assert!(left == tail || Record::decode(&bad).is_err(), "{left:x}");
        }
    }

    #[test]
    fn empty_flash_and_other_versions_are_refused() {
        assert_eq!(Record::decode(&[0xFF; BYTES]), Err(RecordError::Missing));
        assert_eq!(Record::decode(&[0; BYTES]), Err(RecordError::Missing));
        let mut newer = record().encode();
        newer[4] = 2;
        let crc = crc32(&newer[..BYTES - 4]);
        newer[BYTES - 4..].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(Record::decode(&newer), Err(RecordError::Version));
    }

    #[test]
    fn another_board_or_no_motor_is_refused() {
        let limits = Limits::a27_12s();
        assert_eq!(record().config([1, 2, 4], limits).err(), Some(RecordError::OtherBoard));
        let nameless = Record { motor_serial: [0; 16], ..record() };
        assert_eq!(nameless.config(CHIP, limits).err(), Some(RecordError::NoMotor));
    }

    #[test]
    fn only_a_matching_run_confirms_the_angle() {
        for (offset, reversed, want) in [
            (-1.2, true, Ok(true)),
            (-1.0, true, Ok(false)),
            (-1.25 + TAU / 2.0, true, Ok(false)),
            (-1.25, false, Ok(false)),
        ] {
            let mut r = record();
            assert_eq!(r.check_angle(&run(offset, reversed), true), want, "{offset} {reversed}");
            assert_eq!(r.checked(), want == Ok(true));
        }
        // Swapped phases: the run agrees with itself, not with the hand.
        let mut r = record();
        assert_eq!(r.check_angle(&run(-1.25, true), false), Ok(false));
        // One way only.
        let mut r = record();
        assert_eq!(r.check_angle(&run(-1.25, true)[..17], true), Err(MountingError::TooShort));
        assert!(!r.checked());
    }

    #[test]
    fn the_angle_has_to_be_checked_and_a_change_voids_it() {
        let limits = Limits::a27_12s();
        let want = if cfg!(feature = "bench") { None } else { Some(RecordError::AngleNotChecked) };
        let mut moved = record();
        moved.set_mounting(record().mounting());
        let mut changed = record();
        changed.void_angle();
        for r in [moved, changed] {
            let r = Record::decode(&r.encode()).unwrap();
            assert!(!r.checked());
            assert_eq!(r.config(CHIP, limits).err(), want);
        }
    }
}
