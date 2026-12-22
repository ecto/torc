//! The other end of `torc_a27_firmware::can`.

use torc_a27_firmware::calibration::{Action, Progress};
use torc_a27_firmware::can::{bench, COMMAND_ID, MOTION_ID, STATUS_ID};
use torc_control::{Fault, Faults, State};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub id: u16,
    pub data: [u8; 8],
    pub length: usize,
}

impl Frame {
    pub fn new(id: u16, bytes: &[u8]) -> Self {
        let mut data = [0; 8];
        data[..bytes.len()].copy_from_slice(bytes);
        Self { id, data, length: bytes.len() }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.data[..self.length]
    }
}

/// `amps` along q. Rounded to 10 mA. A bench build only listens to its own identifier.
pub fn command(node: u8, seq: u8, enable: bool, amps: f32) -> Frame {
    let [lo, hi] = ((amps * 100.0).round() as i16).to_le_bytes();
    let id = if node == bench::NODE { bench::COMMAND_ID } else { COMMAND_ID };
    Frame::new(id + node as u16, &[enable as u8, seq, lo, hi])
}

/// `turn` is the field's electrical angle, 1 for a whole turn.
pub fn fixed_angle(node: u8, seq: u8, turn: f32, amps: f32) -> Frame {
    let [a0, a1] = ((turn.rem_euclid(1.0) * 65_536.0) as u32 as u16).to_le_bytes();
    let [c0, c1] = ((amps * 100.0).round() as u16).to_le_bytes();
    Frame::new(bench::FIXED_ID + node as u16, &[seq, a0, a1, c0, c1])
}

/// Ask about the encoder's calibration, announce it or start it.
pub fn calibrate(node: u8, seq: u8, action: Action) -> Frame {
    let action = match action {
        Action::Look => 0,
        Action::Start => 1,
        Action::Announce => 2,
    };
    Frame::new(bench::CALIBRATE_ID + node as u16, &[seq, action])
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Report {
    Status { state: State, checks: u8, temperature: Option<i8>, faults: u16, v_bus: f32, i_q: f32 },
    Motion { speed: f32, i_q_ref: f32, longest_tick: u32, faults: u32, bench: bool },
    Encoder { encoder: u32, i_d: f32, v_d: f32 },
    Calibration(Progress),
}

/// What `node` says, or `None` for anything else on the bus.
pub fn report(node: u8, frame: &Frame) -> Option<Report> {
    let &[a, b, c, d, e, f, g, h] = frame.bytes() else { return None };
    let centi = |lo, hi| i16::from_le_bytes([lo, hi]) as f32 * 0.01;
    let id = frame.id.checked_sub(node as u16)?;
    Some(match id {
        STATUS_ID => Report::Status {
            state: [State::SelfCheck, State::Ready, State::Running, State::Faulted][(a & 3) as usize],
            checks: a >> 2,
            temperature: (b as i8 != i8::MIN).then_some(b as i8),
            faults: u16::from_le_bytes([c, d]),
            v_bus: u16::from_le_bytes([e, f]) as f32 * 0.01,
            i_q: centi(g, h),
        },
        MOTION_ID => Report::Motion {
            speed: f32::from_le_bytes([a, b, c, d]),
            i_q_ref: centi(e, f),
            longest_tick: g as u32 * 16,
            faults: ((h & 0x7F) as u32) << 16,
            bench: h & 0x80 != 0,
        },
        bench::ENCODER_ID => Report::Encoder {
            encoder: u32::from_le_bytes([a, b, c, d]),
            i_d: centi(e, f),
            v_d: centi(g, h),
        },
        bench::PROGRESS_ID => {
            let known = |x: u8| (x != 255).then_some(x);
            let voided = match c & 12 {
                0 => None,
                4 => Some(true),
                _ => Some(false),
            };
            Report::Calibration(Progress { range: known(a), status: known(b), started: c & 1 != 0, blocked: c & 2 != 0, voided })
        }
        _ => return None,
    })
}

const FAULTS: [Fault; 18] = [
    Fault::HardwareBreak,
    Fault::GateDriver,
    Fault::OverCurrent,
    Fault::OverVoltage,
    Fault::UnderVoltage,
    Fault::OverTemperature,
    Fault::TemperatureSensor,
    Fault::EncoderLost,
    Fault::CurrentOffset,
    Fault::CommandTimeout,
    Fault::BadNumber,
    Fault::Overrun,
    Fault::Watchdog,
    Fault::Clock,
    Fault::InputOpen,
    Fault::LockedOut,
    Fault::OverSpeed,
    Fault::WrongAngle,
];

pub fn fault_names(faults: Faults) -> String {
    let named = FAULTS.iter().filter(|&&f| faults.contains(f)).map(|f| format!("{f:?}"));
    let known = FAULTS.iter().fold(0, |bits, &f| bits | 1 << f as u8);
    let unknown = (faults.0 & !known != 0).then(|| format!("unknown {:#x}", faults.0 & !known));
    let names: Vec<_> = named.chain(unknown).collect();
    if names.is_empty() { "none".into() } else { names.join(", ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use torc_a27_firmware::{can, settings};
    use torc_control::{Drive, ResetCause};

    #[test]
    fn the_firmware_reads_what_this_sends() {
        let c = can::command(command(3, 9, true, -1.5).bytes()).unwrap();
        assert_eq!(command(3, 9, true, 0.0).id, 0x103);
        assert_eq!(command(bench::NODE, 9, true, 0.0).id, can::listens(bench::NODE)[0]);
        assert!(c.enable && !c.clear_faults && c.seq == 9 && (c.i_q + 1.5).abs() < 1e-3);
        let f = bench::fixed_angle(fixed_angle(3, 9, 1.25, 2.0).bytes()).unwrap();
        assert!((f.angle - core::f32::consts::FRAC_PI_2).abs() < 1e-3 && (f.current - 2.0).abs() < 1e-3);
        // Just below a whole turn must not become out of range.
        assert!(bench::fixed_angle(fixed_angle(3, 9, -1e-9, 2.0).bytes()).unwrap().angle < 6.2832);
    }

    #[test]
    fn this_reads_what_the_firmware_sends() {
        let mut t = Drive::new(settings::example(), ResetCause::Watchdog).unwrap().telemetry();
        (t.v_bus, t.speed, t.encoder, t.temperature) = (47.5, -12.5, 0x1234_5678, None);
        (t.foc.i_dq, t.foc.v_dq) = ([1.5, -2.5], [0.25, 0.0]);
        t.faults.insert(Fault::WrongAngle);
        let read = |id, data: [u8; 8]| report(5, &Frame::new(id + 5, &data)).unwrap();
        let Report::Status { state, temperature, faults, v_bus, i_q, .. } = read(STATUS_ID, can::status(&t)) else { panic!() };
        assert!(state == State::Faulted && temperature.is_none() && (v_bus - 47.5).abs() < 0.02 && (i_q + 2.5).abs() < 0.02);
        let Report::Motion { speed, faults: upper, bench, .. } = read(MOTION_ID, can::motion(&t, 2800)) else { panic!() };
        assert!(speed == -12.5 && bench);
        assert_eq!(fault_names(Faults(faults as u32 | upper)), "Watchdog, WrongAngle");
        let Report::Encoder { encoder, i_d, v_d } = read(bench::ENCODER_ID, bench::encoder(&t)) else { panic!() };
        assert!(encoder == 0x1234_5678 && (i_d - 1.5).abs() < 0.02 && (v_d - 0.25).abs() < 0.02);
        assert_eq!(report(6, &Frame::new(STATUS_ID + 5, &[0; 8])), None);
    }

    #[test]
    fn calibration_goes_both_ways() {
        use torc_a27_firmware::calibration::Request;
        for action in [Action::Look, Action::Announce, Action::Start] {
            assert_eq!(bench::calibrate(calibrate(3, 9, action).bytes()), Some(Request { seq: 9, action }));
        }
        let p = Progress { range: Some(3), status: Some(2), started: true, blocked: true, voided: Some(true) };
        for p in [p, Progress { voided: Some(false), ..p }, Progress::default()] {
            assert_eq!(report(5, &Frame::new(bench::PROGRESS_ID + 5, &bench::progress(&p))), Some(Report::Calibration(p)));
        }
    }

    #[test]
    fn unknown_faults_are_shown() {
        assert_eq!(fault_names(Faults(1 << 20)), "unknown 0x100000");
        assert_eq!(fault_names(Faults::NONE), "none");
    }
}
