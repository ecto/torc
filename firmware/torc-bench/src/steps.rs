//! The bench steps, in terms of a [`Link`].

use crate::link::{Ask, Bus, Error, Link, View};
use std::time::Duration;
use torc_a27_firmware::calibration::Action;
use torc_control::mounting::{self, Mounting, Sample};
use torc_control::record::Record;

/// Fixed-angle current: 1¼ electrical turns forwards and back, an eighth at a time.
const STEPS: u32 = 10;
/// Per step. The field needs 0.08 s to turn, the rest is for the rotor to settle.
/// All 21 together stay below the drive's own 10 s limit.
const DWELL: Duration = Duration::from_millis(400);

/// Torque current for a time.
pub fn torque<B: Bus>(link: &mut Link<B>, amps: f32, time: Duration) -> Result<(), Error> {
    link.run(|t, _| (t < time).then_some(Ask::Torque(amps)))
}

/// Turn the field slowly forwards and back, and note what the encoder reads.
pub fn sweep<B: Bus>(link: &mut Link<B>, amps: f32) -> Result<Vec<Sample>, Error> {
    let mut samples = vec![];
    link.run(|t, view| {
        let n = (t.as_nanos() / DWELL.as_nanos()) as u32;
        let turn = |n: u32| n.min(2 * STEPS - n) as f32 / 8.0;
        // The newest reading before the field moves on belongs to the old angle.
        if n as usize > samples.len() {
            samples.push(Sample {
                field: turn(samples.len() as u32) * std::f32::consts::TAU,
                encoder: view.encoder,
            });
        }
        (n <= 2 * STEPS).then(|| Ask::Field(turn(n), amps))
    })?;
    Ok(samples)
}

/// A person turns the shaft forwards by hand, a quarter turn or more. Returns
/// whether the encoder counts down. Sends nothing.
pub fn hand_direction<B: Bus>(link: &mut Link<B>, time: Duration) -> Result<bool, Error> {
    link.find()?;
    let end = link.now() + time;
    let (mut last, mut moved) = (None, 0i64);
    while link.now() < end {
        let before = link.view().readings;
        link.listen(Duration::from_millis(20))?;
        if link.view().readings == before {
            continue;
        }
        let encoder = link.view().encoder;
        moved += last.map_or(0, |l: u32| encoder.wrapping_sub(l) as i32 as i64);
        last = Some(encoder);
        if moved.abs() > 1 << 30 {
            return Ok(moved < 0);
        }
    }
    Err(Error::Refused("the shaft did not turn a quarter turn".into()))
}

fn mounting<B: Bus>(link: &mut Link<B>, pole_pairs: u8, amps: f32) -> Result<(Vec<Sample>, Mounting), Error> {
    let samples = sweep(link, amps)?;
    let found = mounting::find(pole_pairs, &samples)
        .map_err(|e| Error::Refused(format!("the rotor did not follow the field as it should: {e:?}")))?;
    Ok((samples, found))
}

/// Find the encoder's mounting, then check it with a second run and with the
/// direction seen by hand. Only if all agree is `record` marked as checked.
pub fn check_angle<B: Bus>(link: &mut Link<B>, record: &mut Record, counts_down: bool, amps: f32) -> Result<(), Error> {
    let (_, found) = mounting(link, record.motor.pole_pairs, amps)?;
    record.set_mounting(found);
    if found.encoder_reversed != counts_down {
        return Err(Error::Refused("the field turns the shaft the wrong way: two phases are swapped. Correct the wiring".into()));
    }
    let samples = sweep(link, amps)?;
    match record.check_angle(&samples, counts_down) {
        Ok(true) => Ok(()),
        Ok(false) => Err(Error::Refused("the second run gave another angle than the first".into())),
        Err(e) => Err(Error::Refused(format!("the second run failed: {e:?}"))),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Encoder {
    /// Started through a register.
    Mt6826s,
    /// Started by a person, with a switch between CAL_EN and 3.3 V.
    Mt6835,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Moment {
    /// The shaft has to turn at a steady speed between these [rpm].
    Turn(f32, f32),
    /// From here on the stored mounting is void, in the file and in the board's flash.
    Starting,
    /// The drive knows, blocks its bridge and has made its own record void.
    CloseSwitch,
    Running,
    /// Done, but the encoder still stores the result.
    Storing,
}

/// Look at the encoder's calibration for this long, or until `until` is true.
fn watch<B: Bus>(link: &mut Link<B>, action: Action, seconds: f32, mut until: impl FnMut(&View) -> bool) -> Result<bool, Error> {
    let end = link.now() + Duration::from_secs_f32(seconds);
    while link.now() < end {
        link.calibrate(action)?;
        if until(link.view()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The encoder's self-calibration, with the bridge off and the shaft turned from
/// outside. `tell` hears what happens; if it fails, nothing further is started.
/// Afterwards the board has to be powered off and on.
pub fn calibrate<B: Bus>(
    link: &mut Link<B>,
    encoder: Encoder,
    mut tell: impl FnMut(Moment) -> Result<(), Error>,
) -> Result<(), Error> {
    let refused = |why: &str| Err(Error::Refused(why.into()));
    link.find()?;
    if !link.view().bench {
        return Err(Error::NotBench);
    }
    if link.view().state == torc_control::State::Running {
        return refused("the bridge is on");
    }
    if !watch(link, Action::Look, 2.0, |v| v.calibration.status.is_some())? {
        return refused("the encoder does not answer");
    }
    let progress = link.view().calibration;
    if progress.blocked || progress.status != Some(0) {
        return refused("the encoder was calibrated since power-on, or CAL_EN is high. Power off and on first");
    }

    // Data sheets: 3200 to 6400 rpm for 0, half of that for each step up.
    let slowest = 3200.0 / (1 << progress.range.unwrap_or(0)) as f32;
    let (low, high) = (1.1 * slowest, 1.8 * slowest);
    tell(Moment::Turn(low, high))?;
    // Two seconds in a row.
    let mut since = None;
    let mut now = link.now();
    let steady = watch(link, Action::Look, 120.0, |v| {
        now += Duration::from_millis(20);
        let rpm = v.speed.abs() * 60.0 / std::f32::consts::TAU;
        if !(low..=high).contains(&rpm) {
            since = None;
            return false;
        }
        now - *since.get_or_insert(now) >= Duration::from_secs(2)
    })?;
    if !steady {
        return refused("the shaft did not turn at a steady speed in that range. Nothing was started");
    }

    tell(Moment::Starting)?;
    // Either way the drive makes the record in its own flash void first.
    let action = match encoder {
        Encoder::Mt6826s => Action::Start,
        Encoder::Mt6835 => Action::Announce,
    };
    watch(link, action, 2.0, |v| v.calibration.voided.is_some())?;
    if link.view().calibration.voided != Some(true) {
        return refused("the board could not make the record in its flash void. Nothing was started");
    }
    if encoder == Encoder::Mt6835 {
        tell(Moment::CloseSwitch)?;
    }
    let time = if encoder == Encoder::Mt6835 { 60.0 } else { 2.0 };
    if !watch(link, action, time, |v| v.calibration.status.is_some_and(|s| s != 0))? {
        return refused("the calibration did not start");
    }
    tell(Moment::Running)?;

    // The speed is no guide from here: no data sheet says that the angle stays valid.
    // Three times the turns the MT6835 needs, at the slowest speed.
    let mut lost = 0;
    let mut failed = false;
    let ended = watch(link, action, 3.0 * 64.0 * 60.0 / slowest, |v| {
        lost = if v.calibration.status.is_none() { lost + 1 } else { 0 };
        failed = v.calibration.status == Some(2);
        failed || lost > 25 || v.calibration.status == Some(3)
    })?;
    if failed {
        return refused("the encoder reports a failed calibration. Power off and on, and turn it more steadily");
    }
    if !ended {
        return refused("the calibration did not end. Power off and on");
    }
    if lost > 0 {
        return refused("the encoder stopped answering. Power off and on");
    }
    tell(Moment::Storing)?;
    // The data sheet asks for more than 6 s.
    watch(link, action, 8.0, |_| false)?;
    Ok(())
}
