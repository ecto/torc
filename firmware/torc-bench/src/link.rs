//! One drive on the bus.

use crate::frames::{self, Frame, Report};
use std::fmt;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use torc_a27_firmware::calibration::{Action, Progress};
use torc_control::{Faults, State};

pub trait Bus {
    fn send(&mut self, frame: Frame) -> io::Result<()>;
    /// Wait at most this long for a frame.
    fn receive(&mut self, wait: Duration) -> io::Result<Option<Frame>>;
    /// Since any fixed moment.
    fn now(&self) -> Duration;
}

/// Between two commands. The drive gives up after 100 ms.
const PERIOD: Duration = Duration::from_millis(5);
/// This program stood still, for example suspended: do not carry on.
const STALL: Duration = Duration::from_millis(80);
/// The drive reports every 10 ms.
const SILENCE: Duration = Duration::from_millis(100);
/// The drive waits up to 5 s before it arms again.
const ARMING: Duration = Duration::from_secs(7);
/// Requests before "enable", so that the drive never starts without one.
const LEAD: u32 = 6;

#[derive(Debug)]
pub enum Error {
    Bus(io::Error),
    /// No report from the drive.
    Silent,
    /// The drive is not ready to start.
    NotReady(State, Faults),
    Fault(Faults),
    /// It turned off by itself, without a fault.
    Stopped,
    /// This program was held up.
    Stalled,
    /// The user stopped it.
    Interrupted,
    NotBench,
    Refused(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Bus(e) => write!(f, "CAN: {e}"),
            Error::Silent => write!(f, "no reports from the drive. A bench build is node 127, for another give --node"),
            Error::NotReady(state, faults) => {
                write!(f, "the drive is not ready: {state:?}, faults: {}", frames::fault_names(*faults))
            }
            Error::Fault(faults) => write!(f, "the drive stopped: {}", frames::fault_names(*faults)),
            Error::Stopped => write!(f, "the drive turned off by itself"),
            Error::Stalled => write!(f, "this program was held up, so it stopped the drive"),
            Error::Interrupted => write!(f, "interrupted"),
            Error::NotBench => write!(f, "the drive does not run a bench build"),
            Error::Refused(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Bus(e)
    }
}

/// The newest reports.
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub state: State,
    pub faults: Faults,
    pub temperature: Option<i8>,
    pub v_bus: f32,
    pub i_q: f32,
    pub speed: f32,
    pub longest_tick: u32,
    pub bench: bool,
    pub encoder: u32,
    pub i_d: f32,
    /// Encoder reports so far.
    pub readings: u32,
    /// Of the encoder's calibration. Only while [`Link::calibrate`] asks for it.
    pub calibration: Progress,
}

/// What to ask of a running drive.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ask {
    /// Torque current [A].
    Torque(f32),
    /// Field along this electrical angle [turns], with this current [A].
    Field(f32, f32),
}

pub struct Link<'a, B: Bus> {
    bus: B,
    node: u8,
    seq: u8,
    /// Something other than "off" was sent since the last "off".
    live: bool,
    view: View,
    status_at: Option<Duration>,
    motion_seen: bool,
    interrupted: &'a AtomicBool,
    log: Option<Box<dyn Write + 'a>>,
}

impl<'a, B: Bus> Link<'a, B> {
    /// Sends nothing. `log` gets every frame, both ways.
    pub fn new(bus: B, node: u8, interrupted: &'a AtomicBool, log: Option<Box<dyn Write + 'a>>) -> Self {
        let view = View {
            state: State::SelfCheck,
            faults: Faults::NONE,
            temperature: None,
            v_bus: 0.0,
            i_q: 0.0,
            speed: 0.0,
            longest_tick: 0,
            bench: false,
            encoder: 0,
            i_d: 0.0,
            readings: 0,
            calibration: Progress::default(),
        };
        Self { bus, node, seq: 0, live: false, view, status_at: None, motion_seen: false, interrupted, log }
    }

    pub fn now(&self) -> Duration {
        self.bus.now()
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn bus(&mut self) -> &mut B {
        &mut self.bus
    }

    fn write_log(&mut self, way: &str, frame: &Frame) -> io::Result<()> {
        let Some(log) = &mut self.log else { return Ok(()) };
        let bytes: String = frame.bytes().iter().map(|b| format!("{b:02x}")).collect();
        writeln!(log, "{:.6},{way},{:03x},{bytes}", self.bus.now().as_secs_f64(), frame.id)
    }

    fn send(&mut self, frame: Frame) -> io::Result<()> {
        self.bus.send(frame)?;
        self.write_log("out", &frame)
    }

    /// Listen for this long. Sends nothing.
    pub fn listen(&mut self, time: Duration) -> Result<(), Error> {
        let end = self.bus.now() + time;
        loop {
            if self.interrupted.load(Ordering::Relaxed) {
                return Err(Error::Interrupted);
            }
            let left = end.saturating_sub(self.bus.now());
            if left.is_zero() {
                return Ok(());
            }
            let Some(frame) = self.bus.receive(left)? else { continue };
            self.write_log("in", &frame)?;
            let v = &mut self.view;
            match frames::report(self.node, &frame) {
                Some(Report::Status { state, temperature, faults, v_bus, i_q, .. }) => {
                    v.faults.0 = v.faults.0 & !0xFFFF | faults as u32;
                    (v.state, v.temperature, v.v_bus, v.i_q) = (state, temperature, v_bus, i_q);
                    self.status_at = Some(self.bus.now());
                }
                Some(Report::Motion { speed, longest_tick, faults, bench, .. }) => {
                    v.faults.0 = v.faults.0 & 0xFFFF | faults;
                    (v.speed, v.longest_tick, v.bench) = (speed, longest_tick, bench);
                    self.motion_seen = true;
                }
                Some(Report::Encoder { encoder, i_d, .. }) => {
                    (v.encoder, v.i_d) = (encoder, i_d);
                    v.readings += 1;
                }
                Some(Report::Calibration(progress)) => v.calibration = progress,
                None => {}
            }
        }
    }

    fn heard(&self) -> bool {
        self.motion_seen && self.status_at.is_some_and(|t| self.bus.now().saturating_sub(t) < SILENCE)
    }

    /// Wait until the drive reports. Sends nothing.
    pub fn find(&mut self) -> Result<(), Error> {
        for _ in 0..20 {
            self.listen(Duration::from_millis(50))?;
            if self.heard() {
                return Ok(());
            }
        }
        Err(Error::Silent)
    }

    /// Ask about the encoder's calibration, announce it or start it, and listen for
    /// 20 ms. Never turns the bridge on. When these stop, the drive cancels what it
    /// started.
    pub fn calibrate(&mut self, action: Action) -> Result<(), Error> {
        self.seq = self.seq.wrapping_add(1);
        self.send(frames::calibrate(self.node, self.seq, action))?;
        self.listen(Duration::from_millis(20))?;
        if self.heard() { Ok(()) } else { Err(Error::Silent) }
    }

    fn off(&mut self) -> io::Result<()> {
        self.seq = self.seq.wrapping_add(1);
        self.send(frames::command(self.node, self.seq, false, 0.0))?;
        self.live = false;
        Ok(())
    }

    /// Turn off, and wait until the drive says so.
    pub fn stop(&mut self) -> Result<(), Error> {
        for _ in 0..40 {
            self.off()?;
            self.listen(PERIOD)?;
        }
        if !self.heard() {
            return Err(Error::Silent);
        }
        if self.view.state == State::Running {
            return Err(Error::Refused("THE DRIVE STILL RUNS. Cut the power.".into()));
        }
        Ok(())
    }

    /// Start the drive, ask it for `ask(time since the start, view)` until that is
    /// `None`, and stop it. Every other way out stops it as well.
    pub fn run(&mut self, mut ask: impl FnMut(Duration, &View) -> Option<Ask>) -> Result<(), Error> {
        let result = self.drive(&mut ask);
        // Listening ends at once after an interrupt, so do not wait for the answer.
        let stopped = match result {
            Err(Error::Interrupted) => (0..3).try_for_each(|_| self.off()).map_err(Error::from),
            _ => self.stop(),
        };
        result.and(stopped)
    }

    fn drive(&mut self, ask: &mut dyn FnMut(Duration, &View) -> Option<Ask>) -> Result<(), Error> {
        self.find()?;
        if self.view.state != State::Ready || !self.view.faults.is_empty() {
            return Err(Error::NotReady(self.view.state, self.view.faults));
        }
        let begin = self.bus.now();
        let mut started = None;
        let mut last = begin;
        for n in 0.. {
            let now = self.bus.now();
            if now - last > STALL {
                return Err(Error::Stalled);
            }
            last = now;
            let since = started.map_or(Duration::ZERO, |t| now - t);
            let Some(wanted) = ask(since, &self.view) else { return Ok(()) };

            self.seq = self.seq.wrapping_add(1);
            let amps = match wanted {
                Ask::Torque(amps) => amps,
                Ask::Field(turn, amps) => {
                    if !self.view.bench {
                        return Err(Error::NotBench);
                    }
                    self.send(frames::fixed_angle(self.node, self.seq, turn, amps))?;
                    0.0
                }
            };
            let enable = n >= LEAD;
            self.live |= enable;
            // No torque before it runs, so that it does not start with a jolt.
            let amps = if started.is_some() { amps } else { 0.0 };
            self.send(frames::command(self.node, self.seq, enable, amps))?;
            self.listen(PERIOD)?;

            if !self.heard() {
                return Err(Error::Silent);
            }
            match (self.view.state, started) {
                (State::Running, None) => started = Some(self.bus.now()),
                (State::Running, Some(_)) => {}
                (State::Ready, None) if now - begin < ARMING => {}
                (State::Ready, None) => return Err(Error::NotReady(self.view.state, self.view.faults)),
                (State::Ready, Some(_)) => return Err(Error::Stopped),
                _ => return Err(Error::Fault(self.view.faults)),
            }
        }
        unreachable!()
    }
}

impl<B: Bus> Drop for Link<'_, B> {
    /// Also when unwinding. Tries more than once, because a queue may be full.
    fn drop(&mut self) {
        for _ in 0..5 {
            if !self.live {
                break;
            }
            if self.off().is_err() {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        if self.live {
            eprintln!("could not tell the drive to turn off. It does so by itself after 0.1 s of silence.");
        }
        if let Some(log) = &mut self.log {
            let _ = log.flush();
        }
    }
}
