//! Run a prepared stereo gain/delay/gain chain offline and by callback blocks.

#[path = "support/stereo.rs"]
mod stereo;

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue},
    composition::{SerialChain, StereoStage},
    process::{ProcessConfig, ProcessMode},
    runtime::BoundComponent,
};
use std::{error::Error, num::NonZeroU32};
use stereo::{Delay, Gain, context};

const FRAMES: u32 = 8;

fn render(mode: ProcessMode, blocks: &[u32]) -> Result<[f64; 16], Box<dyn Error>> {
    let gain = BoundComponent::new(Gain)?;
    let mut first = gain.instantiate();
    first.parameters_mut().set(
        "gain",
        chassis_runtime::parameters::ParameterValue::Float(0.5),
    )?;
    first.activate(
        &gain,
        ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 1)?,
        DEFAULT_EFFECT_CONFIGURATION,
    )?;
    let delay = BoundComponent::new(Delay::pure(3))?;
    let mut middle = delay.instantiate();
    middle
        .activate(
            &delay,
            ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 1)?,
            DEFAULT_EFFECT_CONFIGURATION,
        )
        .map_err(|error| format!("{error:?}"))?;
    let mut last = gain.instantiate();
    last.parameters_mut().set(
        "gain",
        chassis_runtime::parameters::ParameterValue::Float(0.25),
    )?;
    last.activate(
        &gain,
        ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 1)?,
        DEFAULT_EFFECT_CONFIGURATION,
    )?;

    let trim = first.parameters().float_parameter("gain")?.index();
    let mut audio = [0.0; 16];
    audio[12] = 1.0;
    let mut chain = SerialChain::new([
        &mut first as &mut dyn StereoStage<f64>,
        &mut middle,
        &mut last,
    ])?;
    let mut start = 0;
    for &frames in blocks {
        let end = start + frames as usize;
        let event = (start..end).contains(&4).then(|| {
            ParameterEvent::set(
                4 - u32::try_from(start).unwrap(),
                trim,
                ParameterEventValue::Float(0.75),
            )
        });
        let contexts = [
            context(mode, frames, event.as_slice()),
            context(mode, frames, &[]),
            context(mode, frames, &[]),
        ];
        let mut right = [0.0; FRAMES as usize];
        let mut stereo = [&mut audio[start..end], &mut right[..frames as usize]];
        chain.process(frames, &contexts, &mut stereo)?;
        start = end;
    }
    drop(chain);
    first.deactivate()?;
    middle.deactivate()?;
    last.deactivate()?;
    Ok(audio)
}

#[allow(clippy::float_cmp, reason = "identical operations on dyadic samples")]
fn main() -> Result<(), Box<dyn Error>> {
    let offline = render(ProcessMode::Offline, &[8, 8])?;
    let callback = render(ProcessMode::Realtime, &[4, 6, 5, 1])?;
    assert_eq!(offline, callback);
    assert_eq!(offline[15], 0.75 * 0.25);
    println!("Serial chain rendered the delayed impulse identically in both schedules.");
    Ok(())
}
