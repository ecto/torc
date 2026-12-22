//! The encoder's self-calibration (MT6835 rev 1.3, section 9.2; MT6826S rev 1.1,
//! section 10.2). Only in builds with the `bench` feature.
//!
//! Somebody turns the shaft from outside. The MT6826S is started through a
//! register. The MT6835's data sheet knows only its CAL_EN pin, so there a person
//! starts it and this only looks. Afterwards the encoder needs a power cycle, and
//! its angle has shifted. So before it starts, the firmware makes the record in its
//! own flash void. That is all it can do to a record: no value and no "angle
//! checked" can be written this way.

use torc_control::a27::PWM_HZ;

const READ: u8 = 0b0011 << 4;
const WRITE: u8 = 0b0110 << 4;
/// Bits 6 to 4: the speed range. It never changes here, so it also shows whether
/// the encoder answers at all.
const RANGE: u16 = 0x00E;
/// Bits 7 and 6: idle, running, failed, done.
const STATUS: u16 = 0x113;
const KEY: u16 = 0x155;
const START: u8 = 0x5E;
const STOP: u8 = 0;

/// One register frame every 10 ms.
const POLL_TICKS: u32 = (0.01 * PWM_HZ) as u32;
/// The host is gone after 0.1 s without a new request.
const TIMEOUT: u32 = (0.1 * PWM_HZ) as u32;

const fn read(register: u16) -> [u8; 3] {
    [READ | (register >> 8) as u8, register as u8, 0]
}

const fn write(register: u16, value: u8) -> [u8; 3] {
    [WRITE | (register >> 8) as u8, register as u8, value]
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Look,
    /// A person is about to start it by the pin.
    Announce,
    /// Start it through the register. Only for the MT6826S.
    Start,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Request {
    /// Changes with every request.
    pub seq: u8,
    pub action: Action,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Progress {
    /// Speed range 0 to 7 and status 0 to 3, if the encoder answers properly.
    pub range: Option<u8>,
    pub status: Option<u8>,
    /// This firmware started it.
    pub started: bool,
    /// The bridge stays off until power-off, and the record has to become void.
    pub blocked: bool,
    /// Whether that worked, once it was tried.
    pub voided: Option<bool>,
}

/// Call [`Calibration::step`] once per tick. One frame at a time goes out; its
/// reply is passed to the next call.
#[derive(Debug, Clone, Default)]
pub struct Calibration {
    request: Option<Request>,
    age: u32,
    wait: u32,
    asked: u16,
    /// The whole byte that holds the range, as first read.
    known: Option<u8>,
    /// Read, but not yet confirmed by another look at the range.
    pending: Option<u8>,
    /// Asked to start, waiting for the record to be void.
    armed: bool,
    progress: Progress,
}

impl Calibration {
    /// `free` is bridge off and nobody else on the bus. `voided` is how making the
    /// record void went. Returns the next frame.
    #[inline(never)]
    #[cfg_attr(target_os = "none", link_section = ".text.bench")]
    pub fn step(
        &mut self,
        request: Option<Request>,
        free: bool,
        voided: Option<bool>,
        reply: Option<[u8; 3]>,
    ) -> Option<[u8; 3]> {
        self.progress.voided = voided;
        self.age = self.age.saturating_add(1);
        if request != self.request {
            self.request = request;
            self.age = 0;
        }
        if let Some([_, _, value]) = reply {
            self.take(value);
        }
        let request = self.request?;
        // At once, whether the encoder answers or not: if the host dies now, the
        // person may still connect the pin.
        if request.action == Action::Announce {
            self.progress.blocked = true;
        }
        self.wait = self.wait.saturating_sub(1);
        if !free || self.wait > 0 {
            return None;
        }

        if self.age > TIMEOUT {
            self.known = None;
            self.pending = None;
            let p = &mut self.progress;
            (p.range, p.status) = (None, None);
            // Not after it is done: then the encoder is storing the result.
            let stop = p.started;
            p.started = false;
            self.armed = false;
            self.asked = 0;
            return stop.then_some(write(KEY, STOP));
        }
        self.wait = POLL_TICKS;

        let p = &mut self.progress;
        let idle = p.range.is_some() && p.status == Some(0);
        if request.action == Action::Start && !p.blocked && idle {
            p.blocked = true;
            self.armed = true;
        }
        if self.armed && voided == Some(true) && idle {
            self.armed = false;
            p.started = true;
            self.pending = None;
            self.asked = 0;
            return Some(write(KEY, START));
        }
        self.asked = if self.asked == RANGE { STATUS } else { RANGE };
        Some(read(self.asked))
    }

    fn take(&mut self, value: u8) {
        let p = &mut self.progress;
        match self.asked {
            STATUS => self.pending = Some(value >> 6),
            RANGE => {
                // A dead line reads as all ones or all zeros, and all ones would
                // look like a finished calibration.
                let good = value != 0 && value != 0xFF && self.known.is_none_or(|k| k == value);
                if good {
                    self.known = Some(value);
                    p.range = Some(value >> 4 & 7);
                    p.status = self.pending.or(p.status);
                } else {
                    (p.range, p.status) = (None, None);
                }
                self.pending = None;
                if p.status.is_some_and(|s| s != 0) {
                    p.blocked = true;
                }
                if p.status == Some(3) {
                    // Nothing left to stop.
                    p.started = false;
                }
            }
            _ => {}
        }
    }

    pub fn progress(&self) -> Progress {
        self.progress
    }

    /// Whether the bridge may turn on.
    pub fn allows_bridge(&self) -> bool {
        !self.progress.blocked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START_IT: Action = Action::Start;

    /// The registers of an encoder. `None` on the line: it reads all ones.
    struct Encoder {
        key: u8,
        status: u8,
        range: u8,
        dead: bool,
        writes: u32,
    }

    impl Encoder {
        fn new() -> Self {
            Self { key: 0, status: 0, range: 0b0011_0101, dead: false, writes: 0 }
        }

        fn frame(&mut self, [a, b, value]: [u8; 3]) -> [u8; 3] {
            let register = (a as u16 & 0xF) << 8 | b as u16;
            if a & 0xF0 == WRITE {
                assert_eq!(register, KEY, "nothing else is ever written");
                self.writes += 1;
                self.key = value;
                self.status = if value == START { 1 } else { 0 };
                return [0; 3];
            }
            assert_eq!(a & 0xF0, READ);
            let value = match register {
                RANGE => self.range,
                STATUS => self.status << 6 | 0x15,
                _ => panic!("{register:x}"),
            };
            if self.dead { [0xFF; 3] } else { [0, 0, value] }
        }
    }

    struct Rig {
        calibration: Calibration,
        encoder: Encoder,
        seq: u8,
        reply: Option<[u8; 3]>,
        free: bool,
        /// What the flash says when asked.
        flash: bool,
        voided: Option<bool>,
    }

    impl Rig {
        fn new() -> Self {
            Self { calibration: Calibration::default(), encoder: Encoder::new(), seq: 0, reply: None, free: true, flash: true, voided: None }
        }

        /// 0.1 s with a request every 10 ms, or silence.
        fn run(&mut self, action: Option<Action>) -> Progress {
            for n in 0..2400 {
                if n % 240 == 0 && action.is_some() {
                    self.seq = self.seq.wrapping_add(1);
                }
                let request = match action {
                    Some(action) => Some(Request { seq: self.seq, action }),
                    None => self.calibration.request,
                };
                let frame = self.calibration.step(request, self.free, self.voided, self.reply.take());
                if frame.is_some_and(|f| f == write(KEY, START)) {
                    assert_eq!(self.voided, Some(true), "the record first");
                }
                if self.calibration.progress().blocked && self.voided.is_none() {
                    self.voided = Some(self.flash);
                }
                assert!(self.free || frame.is_none());
                self.reply = frame.map(|f| self.encoder.frame(f));
            }
            self.calibration.progress()
        }
    }

    #[test]
    fn frames_match_the_data_sheets() {
        assert_eq!(read(STATUS), [0x31, 0x13, 0]);
        assert_eq!(write(KEY, START), [0x61, 0x55, 0x5E]);
    }

    #[test]
    fn without_a_request_nothing_is_sent() {
        let mut c = Calibration::default();
        assert!((0..5000).all(|_| c.step(None, true, None, None).is_none()) && c.allows_bridge());
    }

    #[test]
    fn looking_changes_nothing() {
        let mut rig = Rig::new();
        let p = rig.run(Some(Action::Look));
        assert_eq!(p, Progress { range: Some(3), status: Some(0), ..Progress::default() });
        assert_eq!(rig.encoder.writes, 0);
    }

    #[test]
    fn starts_once_and_blocks_the_bridge_for_good() {
        let mut rig = Rig::new();
        let p = rig.run(Some(START_IT));
        assert_eq!((p.status, p.started, p.blocked), (Some(1), true, true));
        rig.encoder.status = 3;
        let p = rig.run(Some(START_IT));
        assert_eq!((p.status, p.blocked, rig.encoder.writes), (Some(3), true, 1));
        // The host leaves: a finished calibration is not stopped.
        rig.run(None);
        rig.run(None);
        assert_eq!(rig.encoder.writes, 1);
        assert!(!rig.calibration.allows_bridge());
    }

    #[test]
    fn a_silent_host_stops_it() {
        let mut rig = Rig::new();
        rig.run(Some(START_IT));
        rig.run(None);
        rig.run(None);
        assert_eq!((rig.encoder.key, rig.encoder.writes), (STOP, 2));
        assert!(!rig.calibration.allows_bridge());
        // And it does not start again without a power cycle.
        rig.run(Some(START_IT));
        assert_eq!(rig.encoder.writes, 2);
    }

    #[test]
    fn if_the_record_cannot_be_voided_nothing_starts() {
        let mut rig = Rig::new();
        rig.flash = false;
        let p = rig.run(Some(START_IT));
        assert_eq!((p.voided, p.started, rig.encoder.writes), (Some(false), false, 0));
        assert!(!rig.calibration.allows_bridge());
    }

    /// The host dies while the flash is written. Nothing starts later on.
    #[test]
    fn a_host_that_dies_before_the_start_starts_nothing() {
        let mut rig = Rig::new();
        rig.voided = Some(false);
        rig.run(Some(START_IT));
        rig.run(None);
        rig.run(None);
        rig.voided = Some(true);
        rig.run(Some(START_IT));
        assert_eq!(rig.encoder.writes, 0);
    }

    /// One announcement is enough, even if the encoder does not answer and the host
    /// dies right after it.
    #[test]
    fn an_announcement_blocks_the_bridge_at_once() {
        let mut c = Calibration::default();
        c.step(Some(Request { seq: 1, action: Action::Announce }), false, None, None);
        assert!(!c.allows_bridge());
        for _ in 0..10_000 {
            let frame = c.step(Some(Request { seq: 1, action: Action::Announce }), true, Some(true), None);
            assert!(frame.is_none_or(|f| f[0] & 0xF0 == READ));
        }
        assert!(!c.allows_bridge());
    }

    #[test]
    fn started_by_the_pin_blocks_the_bridge_too() {
        let mut rig = Rig::new();
        rig.run(Some(Action::Look));
        rig.encoder.status = 1;
        assert!(rig.run(Some(Action::Look)).blocked && rig.encoder.writes == 0);
    }

    #[test]
    fn a_dead_line_is_never_success() {
        let mut rig = Rig::new();
        rig.encoder.dead = true;
        assert_eq!(rig.run(Some(START_IT)), Progress::default());
        assert_eq!(rig.encoder.writes, 0);
        // It dies on the way.
        let mut rig = Rig::new();
        rig.run(Some(START_IT));
        rig.encoder.dead = true;
        assert_eq!(rig.run(Some(START_IT)).status, None);
    }

    #[test]
    fn waits_for_the_bridge_and_the_bus() {
        let mut rig = Rig::new();
        rig.free = false;
        assert_eq!(rig.run(Some(START_IT)), Progress::default());
        rig.free = true;
        assert!(rig.run(Some(START_IT)).started);
    }
}
