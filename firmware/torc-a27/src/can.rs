//! CAN messages: classic frames, 1 Mbit/s, 11-bit identifiers. PROPOSAL, so
//! far only `torc-bench` speaks it.
//!
//! | id           | dir | bytes                                                       |
//! |--------------|-----|-------------------------------------------------------------|
//! | 0x100 + node | in  | flags (1 enable, 2 clear faults), seq, q current i16 [10 mA] |
//! | 0x200 + node | out | state + checks, temperature i8 [°C], faults u16 (the lower 16 bits), bus u16 [10 mV], q current i16 [10 mA] |
//! | 0x300 + node | out | speed f32 [rad/s], q reference i16 [10 mA], longest tick u8 [16 cycles], faults from bit 16 up u8, its top bit set in a bench build |
//!
//! Bench builds only (feature `bench`). They are always node 127, which no robot
//! uses, and ignore 0x100: a robot cannot turn their bridge on.
//!
//! | id           | dir | bytes                                                       |
//! |--------------|-----|-------------------------------------------------------------|
//! | 0x500 + node | in  | seq, field angle u16 [turn / 65536, electrical], current u16 [10 mA] |
//! | 0x540 + node | in  | what 0x100 is for a normal build |
//! | 0x580 + node | out | encoder as it reads u32 [turn / 2^32], d current i16 [10 mA], d voltage i16 [10 mV] |
//! | 0x600 + node | in  | encoder calibration: seq, 0 look, 1 start, 2 a person will start it by the pin |
//! | 0x680 + node | out | instead of 0x580 after the first 0x600: speed range, status (each 255 if the encoder does not answer), flags (1 started here, 2 bridge off until power-off, 4 record in flash void, 8 that failed) |
//!
//! Nothing over CAN can write a record. 0x600 can only make it void.
//!
//! Numbers are little-endian. `seq` must change with every command: a host
//! that repeats itself counts as silent.

use torc_control::{Command, State, Telemetry};

pub const COMMAND_ID: u16 = 0x100;
pub const STATUS_ID: u16 = 0x200;
pub const MOTION_ID: u16 = 0x300;
/// Node numbers of normal builds run from 1 to this.
pub const MAX_NODE: u8 = 0x7E;

/// Identifiers this build listens to. Everything else is dropped by the hardware.
#[cfg(not(feature = "bench"))]
pub const fn listens(node: u8) -> [u16; 1] {
    [COMMAND_ID + node as u16]
}

/// None of these is one a robot sends.
#[cfg(feature = "bench")]
pub const fn listens(node: u8) -> [u16; 3] {
    [bench::COMMAND_ID + node as u16, bench::FIXED_ID + node as u16, bench::CALIBRATE_ID + node as u16]
}

/// Bit time in CAN clock cycles: prescaler 4, 1 + 15 + 4 quanta, sampled at 80 %.
pub const PRESCALER: u32 = 4;
pub const SEGMENT_1: u32 = 15;
pub const SEGMENT_2: u32 = 4;

/// Decode a command. `None` if it is malformed.
pub fn command(data: &[u8]) -> Option<Command> {
    let &[flags, seq, lo, hi] = data else { return None };
    // Unknown flags mean a host with other ideas about this message.
    if flags & !0b11 != 0 {
        return None;
    }
    Some(Command {
        seq: seq as u32,
        enable: flags & 1 != 0,
        clear_faults: flags & 2 != 0,
        i_q: i16::from_le_bytes([lo, hi]) as f32 * 0.01,
    })
}

/// Float-to-integer casts saturate, and NaN becomes zero.
fn centi(x: f32) -> [u8; 2] {
    ((x * 100.0) as i16).to_le_bytes()
}

pub fn status(t: &Telemetry) -> [u8; 8] {
    let state = match t.state {
        State::SelfCheck => 0,
        State::Ready => 1,
        State::Running => 2,
        State::Faulted => 3,
    };
    let c = &t.checks;
    let checks = [c.clock, c.bus, c.temperature, c.encoder, c.driver, c.current_offset];
    let first = checks.iter().enumerate().fold(state, |b, (i, &ok)| b | (ok as u8) << (i + 2));

    let [f0, f1, _, _] = t.faults.0.to_le_bytes();
    let [v0, v1] = ((t.v_bus * 100.0) as u16).to_le_bytes();
    let [i0, i1] = centi(t.foc.i_dq[1]);
    // -128 marks a broken sensor.
    let temperature = t.temperature.map_or(i8::MIN, |c| (c as i8).max(-127));
    [first, temperature as u8, f0, f1, v0, v1, i0, i1]
}

pub fn motion(t: &Telemetry, longest_tick: u32) -> [u8; 8] {
    let [s0, s1, s2, s3] = t.speed.to_le_bytes();
    let [i0, i1] = centi(t.i_q_ref);
    // Rounded up, so that a tick at the limit never reads as below it.
    let ticks = longest_tick.div_ceil(16).min(u8::MAX as u32) as u8;
    let last = (t.faults.0 >> 16) as u8 | (t.bench as u8) << 7;
    [s0, s1, s2, s3, i0, i1, ticks, last]
}

#[cfg(feature = "bench")]
pub mod bench {
    use super::*;
    use core::f32::consts::TAU;
    use crate::calibration::{Action, Progress, Request};
    use torc_control::bench::FixedAngle;

    /// Bench builds only, and always.
    pub const NODE: u8 = 0x7F;
    pub const FIXED_ID: u16 = 0x500;
    /// Clear of the others, as the node is always [`NODE`].
    pub const COMMAND_ID: u16 = 0x540;
    pub const ENCODER_ID: u16 = 0x580;
    pub const CALIBRATE_ID: u16 = 0x600;
    pub const PROGRESS_ID: u16 = 0x680;

    /// Decode a request for current along a fixed angle.
    pub fn fixed_angle(data: &[u8]) -> Option<FixedAngle> {
        let &[seq, a0, a1, c0, c1] = data else { return None };
        Some(FixedAngle {
            seq: seq as u32,
            angle: u16::from_le_bytes([a0, a1]) as f32 / 65_536.0 * TAU,
            current: u16::from_le_bytes([c0, c1]) as f32 * 0.01,
        })
    }

    pub fn calibrate(data: &[u8]) -> Option<Request> {
        match *data {
            [seq, 0] => Some(Request { seq, action: Action::Look }),
            [seq, 1] => Some(Request { seq, action: Action::Start }),
            [seq, 2] => Some(Request { seq, action: Action::Announce }),
            _ => None,
        }
    }

    pub fn progress(p: &Progress) -> [u8; 8] {
        let voided = match p.voided {
            None => 0,
            Some(true) => 4,
            Some(false) => 8,
        };
        let flags = p.started as u8 | (p.blocked as u8) << 1 | voided;
        [p.range.unwrap_or(255), p.status.unwrap_or(255), flags, 0, 0, 0, 0, 0]
    }

    pub fn encoder(t: &Telemetry) -> [u8; 8] {
        let [e0, e1, e2, e3] = t.encoder.to_le_bytes();
        let [i0, i1] = centi(t.foc.i_dq[0]);
        let [v0, v1] = centi(t.foc.v_dq[0]);
        [e0, e1, e2, e3, i0, i1, v0, v1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_timing_is_one_megabit() {
        let bit = PRESCALER * (1 + SEGMENT_1 + SEGMENT_2);
        assert_eq!(crate::clock::CAN_HZ / bit, 1_000_000);
    }

    /// A robot sends to 0x000-0x4FF. A bench build must hear none of it, for any
    /// node number.
    #[cfg(feature = "bench")]
    #[test]
    fn a_bench_build_is_deaf_to_a_robot() {
        let ids = listens(crate::settings::NODE);
        assert_eq!(ids, [0x5BF, 0x57F, 0x67F]);
        for node in 0..=0x7F {
            assert!(!ids.contains(&(COMMAND_ID + node)));
        }
        assert!(crate::settings::NODE > MAX_NODE);
    }

    #[cfg(not(feature = "bench"))]
    #[test]
    fn a_normal_build_hears_only_its_own_command() {
        assert_eq!(listens(5), [0x105]);
        assert!((1..=MAX_NODE).contains(&crate::settings::NODE));
    }

    #[test]
    fn commands_decode() {
        let c = command(&[1, 7, 0x18, 0xFC]).unwrap();
        assert!(c.enable && !c.clear_faults && c.seq == 7);
        assert!((c.i_q + 10.0).abs() < 1e-3);
        assert!(command(&[2, 0, 0, 0]).unwrap().clear_faults);
    }

    #[test]
    fn malformed_commands_are_dropped() {
        assert!(command(&[]).is_none());
        assert!(command(&[1, 7, 0]).is_none());
        assert!(command(&[1, 7, 0, 0, 0]).is_none());
        assert!(command(&[4, 7, 0, 0]).is_none());
    }

    #[test]
    fn status_layout() {
        use torc_control::{Drive, ResetCause};
        let config = crate::settings::example();
        let mut t = Drive::new(config, ResetCause::Watchdog).unwrap().telemetry();
        t.v_bus = 48.0;
        t.checks.clock = true;
        t.temperature = Some(25.4);
        t.foc.i_dq[1] = -1.5;
        let watchdog = (1u16 << 12).to_le_bytes();
        let [v0, v1] = 4800u16.to_le_bytes();
        let [i0, i1] = (-150i16).to_le_bytes();
        assert_eq!(status(&t), [3 | 1 << 2, 25, watchdog[0], watchdog[1], v0, v1, i0, i1]);
        t.temperature = None;
        assert_eq!(status(&t)[1] as i8, i8::MIN);
        let bench = (cfg!(feature = "bench") as u8) << 7;
        assert_eq!(motion(&t, 1_000_000)[6..], [0xFF, bench]);
        t.faults.insert(torc_control::Fault::WrongAngle);
        assert_eq!(motion(&t, 3333)[6..], [209, 2 | bench]);
    }

    #[cfg(feature = "bench")]
    #[test]
    fn fixed_angle_decodes() {
        let f = super::bench::fixed_angle(&[9, 0, 0x40, 200, 0]).unwrap();
        assert_eq!(f.seq, 9);
        assert!((f.angle - core::f32::consts::FRAC_PI_2).abs() < 1e-6 && (f.current - 2.0).abs() < 1e-6);
        assert!(super::bench::fixed_angle(&[9, 0, 0x40, 200]).is_none());
    }

    #[cfg(feature = "bench")]
    #[test]
    fn calibration_layout() {
        use crate::calibration::{Action, Progress, Request};
        assert_eq!(super::bench::calibrate(&[7, 1]), Some(Request { seq: 7, action: Action::Start }));
        for bad in [&[7u8, 3][..], &[7], &[7, 1, 0]] {
            assert_eq!(super::bench::calibrate(bad), None);
        }
        let p = Progress { range: Some(3), status: Some(1), started: true, blocked: true, voided: Some(true) };
        assert_eq!(super::bench::progress(&p)[..3], [3, 1, 7]);
        assert_eq!(super::bench::progress(&Progress::default())[..3], [255, 255, 0]);
    }
}
