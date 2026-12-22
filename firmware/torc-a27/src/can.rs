//! CAN messages: classic frames, 1 Mbit/s, 11-bit identifiers. PROPOSAL, no
//! host speaks it yet.
//!
//! | id           | dir | bytes                                                       |
//! |--------------|-----|-------------------------------------------------------------|
//! | 0x100 + node | in  | flags (1 enable, 2 clear faults), seq, q current i16 [10 mA] |
//! | 0x200 + node | out | state + checks, temperature i8 [°C], faults u16 (the lower 16 bits), bus u16 [10 mV], q current i16 [10 mA] |
//! | 0x300 + node | out | speed f32 [rad/s], q reference i16 [10 mA], longest tick u8 [16 cycles], faults from bit 16 up u8 |
//!
//! Numbers are little-endian. `seq` must change with every command: a host
//! that repeats itself counts as silent.

use torc_control::{Command, State, Telemetry};

pub const COMMAND_ID: u16 = 0x100;
pub const STATUS_ID: u16 = 0x200;
pub const MOTION_ID: u16 = 0x300;
/// Node numbers run from 0 to this.
pub const MAX_NODE: u8 = 0x7F;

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
    [s0, s1, s2, s3, i0, i1, ticks, (t.faults.0 >> 16) as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_timing_is_one_megabit() {
        let bit = PRESCALER * (1 + SEGMENT_1 + SEGMENT_2);
        assert_eq!(crate::clock::CAN_HZ / bit, 1_000_000);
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
        assert_eq!(motion(&t, 1_000_000)[6..], [0xFF, 0]);
        t.faults.insert(torc_control::Fault::WrongAngle);
        assert_eq!(motion(&t, 3333)[6..], [209, 2]);
    }
}
