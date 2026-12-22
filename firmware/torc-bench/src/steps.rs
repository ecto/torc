//! The bench steps, in terms of a [`Link`].

use crate::link::{Ask, Bus, Error, Link};
use std::time::Duration;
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
