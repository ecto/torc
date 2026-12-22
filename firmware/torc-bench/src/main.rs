//! See `--help` and README.md.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    app::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("torc-bench needs Linux SocketCAN");
}

#[cfg(target_os = "linux")]
mod app {
    use clap::{Args, Parser, Subcommand};
    use std::fs::{self, OpenOptions};
    use std::io::{self, BufWriter, Write};
    use std::path::PathBuf;
    use std::process::ExitCode;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use torc_bench::link::{Bus, Error, Link, View};
    use torc_bench::{file, frames, socket::Socket, steps, steps::Moment};
    use torc_control::record::Record;

    /// Bench tool for torc A2.7. Sends nothing unless a command says so, and asks first.
    #[derive(Parser)]
    struct Cli {
        #[command(subcommand)]
        what: What,
    }

    #[derive(Args)]
    struct Wire {
        /// CAN interface, up at 1 Mbit/s
        #[arg(long, default_value = "can0")]
        can: String,
        /// A bench build is always 127
        #[arg(long, default_value_t = torc_a27_firmware::can::bench::NODE, value_parser = clap::value_parser!(u8).range(1..=127))]
        node: u8,
        /// Write every frame, both ways, to this new CSV file
        #[arg(long)]
        log: Option<PathBuf>,
    }

    #[derive(Subcommand)]
    enum What {
        /// Show what the drive reports. Sends nothing.
        Watch {
            #[command(flatten)]
            wire: Wire,
        },
        /// Torque current for a time. THE MOTOR TURNS.
        Torque {
            #[command(flatten)]
            wire: Wire,
            #[arg(allow_negative_numbers = true)]
            amps: f32,
            seconds: f32,
        },
        /// Find and check the encoder's mounting (bench build), and store it. THE MOTOR TURNS.
        Angle {
            #[command(flatten)]
            wire: Wire,
            record: PathBuf,
            #[arg(long, default_value_t = 2.0)]
            amps: f32,
        },
        /// The encoder's self-calibration (bench build). SOMEBODY TURNS THE SHAFT from
        /// outside, the bridge stays off. Takes back "angle checked", in the file and in
        /// the board's flash.
        Calibrate {
            #[command(flatten)]
            wire: Wire,
            record: PathBuf,
            #[arg(long)]
            encoder: Encoder,
            /// Motor turns per output turn. 1 if you turn the motor itself
            #[arg(long, value_parser = gear)]
            gear: f32,
        },
        /// Make a record for a board with its motor. Sends nothing.
        New {
            record: PathBuf,
            /// Motor values, see README.md. Keep them out of the public repository.
            #[arg(long)]
            motor: PathBuf,
            /// The chip's serial number: three words of hex from 0x1FFF7590
            #[arg(long)]
            chip: String,
            /// True bus voltage over the one the drive reports
            #[arg(long)]
            bus_scale: f32,
        },
        /// Show a record. Sends nothing.
        Show { record: PathBuf },
        /// Take back "angle checked": the encoder, board or wiring changed, or the
        /// encoder calibrated itself. A new motor needs a new record. Sends nothing.
        Clear { record: PathBuf },
    }

    #[derive(Clone, Copy, clap::ValueEnum)]
    enum Encoder {
        Mt6826s,
        Mt6835,
    }

    fn gear(text: &str) -> Result<f32, String> {
        let gear = text.parse().map_err(|_| "not a number")?;
        if (1.0..=1000.0).contains(&gear) { Ok(gear) } else { Err("1 to 1000".into()) }
    }

    static INTERRUPTED: AtomicBool = AtomicBool::new(false);

    extern "C" fn interrupt(_: libc::c_int) {
        INTERRUPTED.store(true, Ordering::Relaxed);
    }

    pub fn main() -> ExitCode {
        let handler = interrupt as extern "C" fn(libc::c_int);
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            // SAFETY: the handler only stores to an atomic.
            unsafe { libc::signal(signal, handler as libc::sighandler_t) };
        }
        match run(Cli::parse().what) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        }
    }

    fn open(wire: &Wire) -> Result<Link<'static, Socket>, Error> {
        let log = match &wire.log {
            Some(path) => {
                let mut log = BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?);
                writeln!(log, "seconds,way,id,data")?;
                Some(Box::new(log) as Box<dyn Write>)
            }
            None => None,
        };
        Ok(Link::new(Socket::open(&wire.can)?, wire.node, &INTERRUPTED, log))
    }

    fn line(v: &View) -> String {
        format!(
            "{:?}{} | {:.1} V | {} °C | {:.2} A | {:.1} rad/s | encoder {:.4} | tick {} | faults: {}",
            v.state,
            if v.bench { " (bench)" } else { "" },
            v.v_bus,
            v.temperature.map_or("?".into(), |t| t.to_string()),
            v.i_q,
            v.speed,
            v.encoder as f64 / 4_294_967_296.0,
            v.longest_tick,
            frames::fault_names(v.faults),
        )
    }

    /// One line from the keyboard. Unlike `read_line` it ends at once on Ctrl-C.
    fn ask(question: &str) -> Result<String, Error> {
        print!("{question} ");
        io::stdout().flush()?;
        let mut answer = vec![];
        loop {
            if INTERRUPTED.load(Ordering::Relaxed) {
                println!();
                return Err(Error::Interrupted);
            }
            let mut poll = libc::pollfd { fd: libc::STDIN_FILENO, events: libc::POLLIN, revents: 0 };
            let mut byte = 0u8;
            // SAFETY: one `pollfd`, and one byte to read into. Not through `io::stdin`,
            // whose buffer would hide the rest of the input from `poll`. The time
            // limit covers a signal that comes just before `poll`.
            let got = unsafe {
                match libc::poll(&mut poll, 1, 200) {
                    n if n > 0 => libc::read(libc::STDIN_FILENO, (&raw mut byte).cast(), 1),
                    0 => continue,
                    _ => -1,
                }
            };
            match got {
                1 if byte != b'\n' => answer.push(byte),
                n if n >= 0 => return Ok(String::from_utf8_lossy(&answer).trim().to_string()),
                _ => {
                    let e = io::Error::last_os_error();
                    if e.kind() != io::ErrorKind::Interrupted {
                        return Err(e.into());
                    }
                }
            }
        }
    }

    fn agree(question: &str) -> Result<(), Error> {
        match ask(&format!("{question} Type yes:"))?.as_str() {
            "yes" => Ok(()),
            _ => Err(Error::Refused("nothing done".into())),
        }
    }

    /// The motor in front of the person, not the one the file was made for.
    fn same_motor(record: &Record) -> Result<(), Error> {
        let serial = file::parse_serial(&ask("Serial number on the motor:")?)?;
        if serial != record.motor_serial {
            return Err(Error::Refused("this record is for another motor. Make a new one".into()));
        }
        Ok(())
    }

    fn state<B: Bus>(link: &mut Link<B>) -> Result<(), Error> {
        link.find()?;
        println!("{}", line(link.view()));
        if link.view().bench {
            println!("BENCH BUILD. Never put this board on a robot like this: flash the normal build first.");
        }
        Ok(())
    }

    fn run(what: What) -> Result<(), Error> {
        match what {
            What::Watch { wire } => {
                let mut link = open(&wire)?;
                state(&mut link)?;
                loop {
                    match link.listen(Duration::from_millis(500)) {
                        Err(Error::Interrupted) => return Ok(()),
                        other => other?,
                    }
                    println!("{}", line(link.view()));
                }
            }
            What::Torque { wire, amps, seconds } => {
                if !(amps.abs() <= 30.0 && seconds > 0.0 && seconds <= 60.0) {
                    return Err(Error::Refused("at most 30 A and 60 s".into()));
                }
                let mut link = open(&wire)?;
                state(&mut link)?;
                agree(&format!("{amps} A for {seconds} s. The motor turns."))?;
                let done = steps::torque(&mut link, amps, Duration::from_secs_f32(seconds));
                println!("{}", line(link.view()));
                done
            }
            What::Angle { wire, record: path, amps } => {
                if !(amps > 0.0 && amps <= torc_control::bench::MAX_CURRENT) {
                    return Err(Error::Refused(format!("at most {} A", torc_control::bench::MAX_CURRENT)));
                }
                let mut record = file::read(&path)?;
                same_motor(&record)?;
                let mut link = open(&wire)?;
                state(&mut link)?;
                println!("Turn the shaft FORWARDS by hand, a quarter turn or more. The bridge is off.");
                let counts_down = steps::hand_direction(&mut link, Duration::from_secs(60))?;
                println!("The encoder counts {}. Let go of the shaft.", if counts_down { "down" } else { "up" });
                agree(&format!("Two runs of 9 s with {amps} A along a fixed angle. The motor turns."))?;
                steps::check_angle(&mut link, &mut record, counts_down, amps)?;
                print!("Both runs agree.\n{}", file::show(&record));
                agree(&format!("Write this to {}?", path.display()))?;
                file::write(&path, &record, true)?;
                done(&path);
                Ok(())
            }
            What::Calibrate { wire, record: path, encoder, gear } => {
                let mut record = file::read(&path)?;
                same_motor(&record)?;
                let mut link = open(&wire)?;
                state(&mut link)?;
                println!("The bridge stays off until the board is powered off and on. The angle shifts, so when");
                println!("it starts, \"angle checked\" is taken back in {} and the record in the", path.display());
                println!("board's flash becomes void.");
                if matches!(encoder, Encoder::Mt6835) {
                    println!("Two wires must already lead from TP_CAL and TP_CAL3 to an open switch away from the");
                    println!("board, soldered with the power off. No clips and no hands on the live board.");
                }
                agree("Calibrate the encoder?")?;
                let encoder = match encoder {
                    Encoder::Mt6826s => steps::Encoder::Mt6826s,
                    Encoder::Mt6835 => steps::Encoder::Mt6835,
                };
                let mut started = false;
                let result = steps::calibrate(&mut link, encoder, |moment| {
                    match moment {
                        Moment::Turn(low, high) => {
                            println!("Turn the shaft steadily, {low:.0} to {high:.0} rpm at the MOTOR, and keep going.");
                            println!("With {gear} motor turns per output turn: {:.0} to {:.0} rpm at the OUTPUT.", low / gear, high / gear);
                        }
                        Moment::Starting => {
                            record.void_angle();
                            file::write(&path, &record, true)?;
                            started = true;
                            println!("\"Angle checked\" is taken back in the file. Now the board's flash.");
                        }
                        Moment::CloseSwitch => println!("The board is ready. Close the switch now. Keep turning."),
                        Moment::Running => println!("Calibrating. Keep turning."),
                        Moment::Storing => println!("Done. Wait, the encoder stores the result."),
                    }
                    Ok(())
                });
                println!("{}", line(link.view()));
                if started && link.view().calibration.voided != Some(false) {
                    println!("Stop the shaft, open the switch if there is one, and power the board off.");
                    println!("Its record is void: the board does not start again until {} is in its flash at", path.display());
                    println!("0x0801F800, written with the debug probe. Then run `angle`, and write the file again.");
                }
                result
            }
            What::New { record: path, motor, chip, bus_scale } => {
                let config = file::parse_motor(&fs::read_to_string(motor)?, bus_scale)?;
                let chip = file::parse_chip(&chip)?;
                let serial = file::parse_serial(&ask("Serial number on the motor:")?)?;
                let record = Record::new(&config, chip, serial);
                print!("{}", file::show(&record));
                agree(&format!("Write this to {}?", path.display()))?;
                file::write(&path, &record, false)?;
                done(&path);
                Ok(())
            }
            What::Show { record } => {
                print!("{}", file::show(&file::read(&record)?));
                Ok(())
            }
            What::Clear { record: path } => {
                let mut record = file::read(&path)?;
                same_motor(&record)?;
                record.void_angle();
                print!("{}", file::show(&record));
                agree(&format!("Write this to {}?", path.display()))?;
                file::write(&path, &record, true)?;
                done(&path);
                Ok(())
            }
        }
    }

    fn done(path: &std::path::Path) {
        println!("Written. The board does not have it yet: put {} into its flash at 0x0801F800 with the debug probe.", path.display());
    }
}
