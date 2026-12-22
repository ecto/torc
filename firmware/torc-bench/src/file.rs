//! Motor values and records as files. They stay outside this repository.

use crate::link::Error;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use torc_a27_firmware::settings;
use torc_control::record::{Record, BYTES};
use torc_control::{Config, Limits, MotorLimit};
use torc_foc::MotorParams;

/// Names and order in a motor file: `name = value`, `#` starts a comment.
const NAMES: [&str; 10] = [
    "pole_pairs",
    "resistance_ohm",
    "inductance_h",
    "flux_wb",
    "current_bandwidth_rad_s",
    "current_slew_a_s",
    "speed_trip_rad_s",
    "hold_current_a",
    "peak_current_a",
    "peak_time_s",
];

fn refused<T>(why: impl Into<String>) -> Result<T, Error> {
    Err(Error::Refused(why.into()))
}

/// Every value has to be there exactly once. There are no defaults.
pub fn parse_motor(text: &str, bus_scale: f32) -> Result<Config, Error> {
    let mut values = [None; NAMES.len()];
    for line in text.lines() {
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else { return refused(format!("not `name = value`: {line}")) };
        let (name, value) = (name.trim(), value.trim());
        let Some(n) = NAMES.iter().position(|&known| known == name) else { return refused(format!("unknown name: {name}")) };
        let Ok(value) = value.parse::<f32>() else { return refused(format!("not a number: {line}")) };
        if values[n].replace(value).is_some() {
            return refused(format!("twice: {name}"));
        }
    }
    if let Some(n) = values.iter().position(Option::is_none) {
        return refused(format!("missing: {}", NAMES[n]));
    }
    let [pairs, phase_resistance, phase_inductance, flux_linkage, current_bandwidth, current_slew, speed_trip, hold, peak, seconds] =
        values.map(Option::unwrap);
    if pairs.fract() != 0.0 || !(1.0..=255.0).contains(&pairs) {
        return refused("pole_pairs must be a whole number");
    }
    let config = Config {
        motor: MotorParams { pole_pairs: pairs as u8, phase_resistance, phase_inductance, flux_linkage },
        encoder_offset: 0.0,
        encoder_reversed: false,
        current_bandwidth,
        current_slew,
        speed_trip,
        motor_limit: MotorLimit { hold, peak, seconds },
        bus_scale,
        limits: Limits::a27_12s(),
    };
    match config.validate() {
        Ok(_) => Ok(config),
        Err(e) => refused(format!("the drive would refuse these values: {e:?}")),
    }
}

/// Three words of hex, as read from 0x1FFF7590.
pub fn parse_chip(text: &str) -> Result<[u32; 3], Error> {
    let words: Vec<_> = text.split([' ', '-', ',']).filter(|w| !w.is_empty()).collect();
    let numbers: Vec<_> = words.iter().filter_map(|w| u32::from_str_radix(w.trim_start_matches("0x"), 16).ok()).collect();
    match <[u32; 3]>::try_from(numbers) {
        Ok(chip) if words.len() == 3 && chip != [0; 3] && chip != [!0; 3] => Ok(chip),
        _ => refused("the chip's serial number is three words of hex, as read from 0x1FFF7590"),
    }
}

/// Up to 16 plain characters.
pub fn parse_serial(text: &str) -> Result<[u8; 16], Error> {
    let text = text.trim();
    if text.is_empty() || text.len() > 16 || !text.bytes().all(|b| b.is_ascii_graphic()) {
        return refused("a motor serial number has 1 to 16 letters, digits or signs, no spaces");
    }
    let mut serial = [0; 16];
    serial[..text.len()].copy_from_slice(text.as_bytes());
    Ok(serial)
}

fn serial_text(serial: &[u8; 16]) -> String {
    serial.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect()
}

/// Everything in the record, to be read before it is written.
pub fn show(r: &Record) -> String {
    let m = &r.motor;
    let mounting = r.mounting();
    let mut s = String::new();
    let mut line = |name: &str, value: String| writeln!(s, "  {name:<26}{value}").unwrap();
    line("chip", r.chip.map(|w| format!("{w:08x}")).join("-"));
    line("motor serial number", serial_text(&r.motor_serial));
    line(NAMES[0], m.pole_pairs.to_string());
    let rest = [
        m.phase_resistance,
        m.phase_inductance,
        m.flux_linkage,
        r.current_bandwidth,
        r.current_slew,
        r.speed_trip,
        r.motor_limit.hold,
        r.motor_limit.peak,
        r.motor_limit.seconds,
    ];
    for (name, value) in NAMES[1..].iter().zip(rest) {
        line(name, value.to_string());
    }
    line("bus voltage, true / read", r.bus_scale.to_string());
    line("encoder offset", format!("{:.4} rad electrical", mounting.encoder_offset));
    line("encoder counts", if mounting.encoder_reversed { "down" } else { "up" }.into());
    line("angle checked", if r.checked() { "yes" } else { "NO: a normal build will not start" }.into());
    s
}

pub fn read(path: &Path) -> Result<Record, Error> {
    let bytes = fs::read(path)?;
    let Ok(bytes) = <[u8; BYTES]>::try_from(bytes) else { return refused(format!("a record has {BYTES} bytes")) };
    Record::decode(&bytes).map_err(|e| Error::Refused(format!("not a usable record: {e:?}")))
}

/// Only what a drive with this chip would accept. An existing file is only
/// replaced if `replace` is set, and then in one step.
pub fn write(path: &Path, record: &Record, replace: bool) -> Result<(), Error> {
    let bytes = record.encode();
    let accepted = Record::decode(&bytes)
        .and_then(|r| r.config(record.chip, settings::example().limits))
        .map_err(|e| Error::Refused(format!("the drive would refuse this record: {e:?}")))?;
    accepted.validate().map_err(|e| Error::Refused(format!("the drive would refuse these values: {e:?}")))?;

    let mut name = path.as_os_str().to_owned();
    name.push(if replace { ".new" } else { "" });
    let mut file = OpenOptions::new().write(true).create_new(true).open(&name)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    if replace {
        fs::rename(&name, path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made-up numbers that belong to no real motor.
    const MOTOR: &str = "
        # made up
        pole_pairs = 7
        resistance_ohm = 0.1
        inductance_h = 1e-4   # per phase
        flux_wb = 0.01
        current_bandwidth_rad_s = 3000
        current_slew_a_s = 20000
        speed_trip_rad_s = 400
        hold_current_a = 5
        peak_current_a = 20
        peak_time_s = 3
    ";

    fn why<T>(r: Result<T, Error>) -> String {
        r.err().expect("must be refused").to_string()
    }

    #[test]
    fn motor_files_are_complete_or_refused() {
        let c = parse_motor(MOTOR, 1.0).unwrap();
        assert!(c.motor.pole_pairs == 7 && c.motor.phase_inductance == 1e-4 && c.motor_limit.seconds == 3.0);
        assert_eq!(why(parse_motor(&MOTOR.replace("hold_current_a = 5", ""), 1.0)), "missing: hold_current_a");
        assert_eq!(why(parse_motor(&format!("{MOTOR}\nflux_wb = 0.02"), 1.0)), "twice: flux_wb");
        assert_eq!(why(parse_motor(&format!("{MOTOR}\nflux = 0.02"), 1.0)), "unknown name: flux");
        assert!(why(parse_motor(&MOTOR.replace("= 7", "= 7.5"), 1.0)).contains("whole number"));
        assert!(why(parse_motor(&MOTOR.replace("= 0.1", "= 0,1"), 1.0)).contains("not a number"));
        assert!(why(parse_motor(&MOTOR.replace("= 400", "= 4000"), 1.0)).contains("Speed"));
        assert!(why(parse_motor(&MOTOR.replace("= 0.1", "= NaN"), 1.0)).contains("Motor"));
        assert!(why(parse_motor(MOTOR, 1.2)).contains("Calibration"));
    }

    #[test]
    fn serial_numbers() {
        assert_eq!(parse_chip("0x00000001-1234abcd ffffffff").unwrap(), [1, 0x1234_ABCD, u32::MAX]);
        for bad in ["", "1-2", "1-2-3-4", "1-2-x", "0-0-0", "ffffffff-ffffffff-ffffffff"] {
            assert!(parse_chip(bad).is_err(), "{bad}");
        }
        assert_eq!(serial_text(&parse_serial(" M-001\n").unwrap()), "M-001");
        for bad in ["", "  ", "has space", "12345678901234567", "ä"] {
            assert!(parse_serial(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn records_are_not_overwritten_by_accident() {
        let dir = std::env::temp_dir().join(format!("torc-bench-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("record.bin");
        let mut record = Record::new(&parse_motor(MOTOR, 1.01).unwrap(), [1, 2, 3], parse_serial("M-001").unwrap());
        write(&path, &record, false).unwrap();
        assert!(write(&path, &record, false).is_err());
        assert_eq!(read(&path).unwrap(), record);
        record.bus_scale = 0.99;
        write(&path, &record, true).unwrap();
        assert_eq!(read(&path).unwrap().bus_scale, 0.99);
        // What the drive would refuse is never written.
        record.bus_scale = 2.0;
        assert!(why(write(&path, &record, true)).contains("Calibration"));
        fs::write(&path, [0; 5]).unwrap();
        assert!(read(&path).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn everything_is_shown() {
        let record = Record::new(&parse_motor(MOTOR, 1.01).unwrap(), [1, 2, 3], parse_serial("M-001").unwrap());
        let text = show(&record);
        for want in NAMES.iter().chain(&["M-001", "00000001-00000002-00000003", "1.01", "NO: a normal build"]) {
            assert!(text.contains(want), "{want} not in\n{text}");
        }
    }
}
