//! The tool against the real drive code with a simulated motor. Time is
//! simulated too. Motor numbers are made up.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::io;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use torc_a27_firmware::{can, settings};
use torc_bench::frames::Frame;
use torc_bench::link::{Ask, Bus, Error, Link};
use torc_bench::steps;
use torc_control::record::Record;
use torc_control::{a27, bench::FixedAngle, *};
use torc_motor_model::MotorSim;

const NODE: u8 = 1;
const STEPS: usize = 6;
static NEVER: AtomicBool = AtomicBool::new(false);

struct Board {
    drive: Drive,
    motor: MotorSim,
    out: Outputs,
    command: Command,
    fixed: Option<FixedAngle>,
    ticks: u64,
    replies: VecDeque<Frame>,
    /// Every frame the tool sent.
    heard: Vec<Frame>,
    counts_down: bool,
    swapped: bool,
    /// Turned by hand [rad/s].
    hand: f32,
    /// Turn the encoder on its shaft when the drive starts for the second time.
    slips: bool,
    starts: u32,
    slipped: f32,
    fault: bool,
    /// The board stops talking, or the adapter stops sending.
    mute: bool,
    send_fails: bool,
}

impl Board {
    /// `change` comes before start-up: an encoder that turns round later is a lost one.
    fn new(change: impl FnOnce(&mut Self)) -> Self {
        let config = Config { limits: Limits::bench(5), ..settings::example() };
        let mut board = Self {
            drive: Drive::new(config, ResetCause::Normal).unwrap(),
            motor: MotorSim::new(config.motor, 1e-3),
            out: Outputs { bridge: Bridge::Off, driver_enable: false, clear_break: false, brake: 0.0 },
            command: Command::default(),
            fixed: None,
            ticks: 0,
            replies: VecDeque::new(),
            heard: vec![],
            counts_down: false,
            swapped: false,
            hand: 0.0,
            slips: false,
            starts: 0,
            slipped: 0.0,
            fault: false,
            mute: false,
            send_fails: false,
        };
        board.motor.theta_mech = 0.4;
        change(&mut board);
        board.run(5.3);
        assert_eq!(board.drive.state(), State::Ready, "{:?}", board.drive.telemetry());
        board
    }

    fn on(&self) -> bool {
        matches!(self.out.bridge, Bridge::On { .. })
    }

    fn half_period(&mut self) {
        let dt = a27::DT / 2.0 / STEPS as f32;
        self.motor.theta_mech = self.motor.theta_mech.rem_euclid(TAU);
        let Bridge::On { mut duty, .. } = self.out.bridge else {
            self.motor.i_abc = [0.0; 3];
            self.motor.omega = 0.0;
            self.motor.theta_mech += self.hand * a27::DT / 2.0;
            return;
        };
        if self.swapped {
            duty.swap(1, 2);
        }
        for _ in 0..STEPS {
            self.motor.load_torque = 0.015 * (self.motor.omega / 0.02).clamp(-1.0, 1.0);
            self.motor.step(duty, 48.0, dt);
        }
    }

    fn tick(&mut self) {
        self.half_period();
        let mut phase = self.motor.i_abc.map(a27::counts::current);
        if self.swapped {
            phase.swap(1, 2);
        }
        let turns = (self.motor.theta_mech + self.slipped) / TAU * if self.counts_down { -1.0 } else { 1.0 };
        let raw = RawInputs {
            phase,
            bus: a27::counts::bus_voltage(48.0),
            battery: None,
            temperature: a27::counts::temperature(30.0),
            encoder: Ok((turns.rem_euclid(1.0) * (1u32 << 21) as f32) as u32 & 0x1F_FFFF),
            hardware_break: false,
            driver_fault: self.fault,
            driver_ready: self.out.driver_enable,
            clock_ok: true,
            overrun: false,
            command: self.command,
        };
        self.drive.fix_angle(self.fixed);
        let was_on = self.on();
        let next = self.drive.tick(&raw);
        self.half_period();
        self.out = next;
        if self.on() && !was_on {
            self.starts += 1;
            if self.slips && self.starts == 2 {
                self.slipped = 0.05;
            }
        }
        self.ticks += 1;
        if self.ticks % 240 == 0 && !self.mute {
            let t = self.drive.telemetry();
            self.replies.push_back(Frame::new(can::STATUS_ID + NODE as u16, &can::status(&t)));
            self.replies.push_back(Frame::new(can::MOTION_ID + NODE as u16, &can::motion(&t, 2800)));
            self.replies.push_back(Frame::new(can::bench::ENCODER_ID + NODE as u16, &can::bench::encoder(&t)));
        }
    }

    fn run(&mut self, seconds: f32) {
        for _ in 0..(seconds * a27::PWM_HZ) as usize {
            self.tick();
        }
    }
}

#[derive(Clone)]
struct Wire(Rc<RefCell<Board>>);

impl Wire {
    fn new(change: impl FnOnce(&mut Board)) -> Self {
        let mut board = Board::new(change);
        board.replies.clear();
        Self(Rc::new(RefCell::new(board)))
    }

    fn link(&self) -> Link<'static, Wire> {
        Link::new(self.clone(), NODE, &NEVER, None)
    }

    fn on(&self) -> bool {
        self.0.borrow().on()
    }
}

impl Bus for Wire {
    fn send(&mut self, frame: Frame) -> io::Result<()> {
        let mut board = self.0.borrow_mut();
        if board.send_fails {
            return Err(io::Error::other("adapter unplugged"));
        }
        board.heard.push(frame);
        if frame.id == can::COMMAND_ID + NODE as u16 {
            board.command = can::command(frame.bytes()).expect("a command the firmware accepts");
        } else if frame.id == can::bench::FIXED_ID + NODE as u16 {
            board.fixed = can::bench::fixed_angle(frame.bytes());
        } else {
            panic!("{frame:?}");
        }
        Ok(())
    }

    fn receive(&mut self, wait: Duration) -> io::Result<Option<Frame>> {
        let mut board = self.0.borrow_mut();
        for _ in 0..(wait.as_secs_f32() * a27::PWM_HZ).ceil() as usize {
            if !board.replies.is_empty() {
                break;
            }
            board.tick();
        }
        Ok(board.replies.pop_front())
    }

    fn now(&self) -> Duration {
        Duration::from_secs_f64(self.0.borrow().ticks as f64 / a27::PWM_HZ as f64)
    }
}

fn record() -> Record {
    Record::new(&settings::example(), [1, 2, 3], *b"made-up motor 01")
}

#[test]
fn listening_sends_nothing() {
    let wire = Wire::new(|_| {});
    let mut link = wire.link();
    link.find().unwrap();
    link.listen(Duration::from_secs(1)).unwrap();
    assert!((link.view().v_bus - 48.0).abs() < 0.1 && link.view().bench && link.view().readings > 90);
    drop(link);
    assert!(wire.0.borrow().heard.is_empty());
}

#[test]
fn torque_runs_and_ends() {
    let wire = Wire::new(|b| b.motor.inertia = 0.1);
    let mut link = wire.link();
    let mut most = 0.0f32;
    link.run(|t, v| {
        most = most.max(v.i_q);
        (t < Duration::from_millis(300)).then_some(Ask::Torque(1.5))
    })
    .unwrap();
    assert!((most - 1.5).abs() < 0.2, "{most}");
    assert!(!wire.on() && link.view().state == State::Ready);
}

/// Hangs, is killed or suspended: nobody sends "off", the drive does it alone.
#[test]
fn a_dead_program_stops_the_drive() {
    let wire = Wire::new(|_| {});
    let mut link = wire.link();
    let watch = wire.clone();
    let mut off_after = 0.0;
    let result = link.run(|t, _| {
        if t > Duration::from_millis(100) {
            // No sending and no listening from in here: the program hangs.
            let mut board = watch.0.borrow_mut();
            assert!(board.on());
            while board.on() {
                board.tick();
                off_after += a27::DT;
            }
            board.run(0.1);
        }
        Some(Ask::Torque(1.0))
    });
    println!("off after {:.0} ms", off_after * 1e3);
    assert!(off_after < 0.11, "{off_after}");
    // Once awake again it does not carry on.
    assert!(matches!(result, Err(Error::Stalled | Error::Fault(_))), "{result:?}");
    assert!(!wire.on());
}

#[test]
fn a_short_hang_stops_the_drive_as_well() {
    let wire = Wire::new(|_| {});
    let watch = wire.clone();
    let result = wire.link().run(|t, _| {
        if t > Duration::from_millis(100) {
            watch.0.borrow_mut().run(0.09);
        }
        Some(Ask::Torque(1.0))
    });
    assert!(matches!(result, Err(Error::Stalled)), "{result:?}");
    assert!(!wire.on());
}

#[test]
fn a_crash_sends_off() {
    let wire = Wire::new(|_| {});
    let inside = wire.clone();
    let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        inside.link().run(|t, _| {
            assert!(t < Duration::from_millis(100), "made to crash");
            Some(Ask::Torque(1.0))
        })
    }));
    assert!(crash.is_err());
    wire.0.borrow_mut().run(0.001);
    assert!(!wire.on() && wire.0.borrow().drive.faults().is_empty());
}

#[test]
fn an_interrupt_sends_off() {
    let wire = Wire::new(|_| {});
    let flag = AtomicBool::new(false);
    let mut link = Link::new(wire.clone(), NODE, &flag, None);
    let result = link.run(|t, _| {
        flag.store(t > Duration::from_millis(100), Ordering::Relaxed);
        Some(Ask::Torque(1.0))
    });
    assert!(matches!(result, Err(Error::Interrupted)), "{result:?}");
    wire.0.borrow_mut().run(0.001);
    assert!(!wire.on() && wire.0.borrow().drive.faults().is_empty());
}

#[test]
fn an_unplugged_adapter_stops_the_drive() {
    let wire = Wire::new(|_| {});
    let watch = wire.clone();
    let result = wire.link().run(|t, _| {
        watch.0.borrow_mut().send_fails = t > Duration::from_millis(100);
        Some(Ask::Torque(1.0))
    });
    assert!(matches!(result, Err(Error::Bus(_))), "{result:?}");
    wire.0.borrow_mut().run(0.11);
    assert!(!wire.on());
}

#[test]
fn a_silent_board_or_a_fault_ends_the_run() {
    let wire = Wire::new(|_| {});
    let watch = wire.clone();
    let result = wire.link().run(|t, _| {
        watch.0.borrow_mut().mute = t > Duration::from_millis(100);
        Some(Ask::Torque(1.0))
    });
    assert!(matches!(result, Err(Error::Silent)), "{result:?}");
    assert!(!wire.on());

    let wire = Wire::new(|_| {});
    let watch = wire.clone();
    let result = wire.link().run(|t, _| {
        watch.0.borrow_mut().fault = t > Duration::from_millis(100);
        Some(Ask::Torque(1.0))
    });
    let Err(Error::Fault(faults)) = result else { panic!("{result:?}") };
    assert!(faults.contains(Fault::GateDriver));
    // A faulted drive is not started again, and faults are not cleared.
    assert!(matches!(steps::torque(&mut wire.link(), 1.0, Duration::from_secs(1)), Err(Error::NotReady(..))));
    assert!(wire.0.borrow().heard.iter().all(|f| f.id & 0x700 != 0x100 || f.data[0] & 2 == 0));
}

#[test]
fn nobody_there() {
    let wire = Wire::new(|b| b.mute = true);
    assert!(matches!(steps::torque(&mut wire.link(), 1.0, Duration::from_secs(1)), Err(Error::Silent)));
    assert!(wire.0.borrow().heard.iter().all(|f| f.data[0] & 1 == 0), "never enabled");
}

/// Turn by hand, two runs, and the record's mounting drives the motor forwards.
#[test]
fn the_angle_is_found_and_checked() {
    for counts_down in [false, true] {
        let wire = Wire::new(|b| {
            b.counts_down = counts_down;
            b.hand = 2.0;
        });
        let mut link = wire.link();
        let seen = steps::hand_direction(&mut link, Duration::from_secs(3)).unwrap();
        assert_eq!(seen, counts_down);
        assert!(wire.0.borrow().heard.is_empty(), "only listened");
        wire.0.borrow_mut().hand = 0.0;

        let mut r = record();
        steps::check_angle(&mut link, &mut r, seen, 2.0).unwrap();
        assert!(r.checked() && r.mounting().encoder_reversed == counts_down);
        let offset = r.mounting().encoder_offset;
        println!("counts down {counts_down}: offset {:.1} degrees electrical", offset.to_degrees());
        assert!(offset.abs() < 0.05, "{offset}");
        assert!(!wire.on());
    }
}

#[test]
fn swapped_phases_are_refused() {
    let wire = Wire::new(|b| b.swapped = true);
    let mut r = record();
    let e = steps::check_angle(&mut wire.link(), &mut r, false, 2.0).unwrap_err();
    assert!(e.to_string().contains("swapped") && !r.checked(), "{e}");
}

#[test]
fn an_encoder_that_slips_between_the_runs_is_refused() {
    let wire = Wire::new(|b| b.slips = true);
    let mut r = record();
    let e = steps::check_angle(&mut wire.link(), &mut r, false, 2.0).unwrap_err();
    assert!(e.to_string().contains("another angle") && !r.checked(), "{e}");
}

#[test]
fn a_shaft_nobody_turns_gives_no_direction() {
    let wire = Wire::new(|_| {});
    assert!(steps::hand_direction(&mut wire.link(), Duration::from_secs(1)).is_err());
}
