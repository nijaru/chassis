use std::{error::Error, num::NonZeroU32};

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents, ParameterEventsError},
    process::{ProcessConfig, ProcessContext, ProcessMode},
    runtime::BoundComponent,
    state::StateLimits,
    transport::TransportSnapshot,
};
use stereo_gain::{GAIN, Gain};

const FRAMES: u32 = 4;
const MAX_EVENTS: u32 = 1;

fn offline(events: &[ParameterEvent]) -> Result<ProcessContext<'_>, ParameterEventsError> {
    Ok(ProcessContext::new(
        ProcessMode::Offline,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::new(events, FRAMES, MAX_EVENTS)?,
    ))
}

fn main() -> Result<(), Box<dyn Error>> {
    let component = BoundComponent::new(Gain)?;
    let config = ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), MAX_EVENTS)?;
    let mut runtime = component.instantiate();
    let gain = GAIN.resolve(runtime.parameters())?.index();
    runtime.activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)?;

    let input = [[1.0_f64; FRAMES as usize], [-1.0; FRAMES as usize]];
    let mut samples = input;
    let events = [ParameterEvent::set(
        2,
        gain,
        ParameterEventValue::Float(0.5),
    )];
    runtime.process_stereo_in_place(offline(&events)?, &mut samples)?;
    assert_eq!(samples, [[1.0, 1.0, 0.5, 0.5], [-1.0, -1.0, -0.5, -0.5]]);

    // A successful block commits its final base value. Save it off the audio
    // thread, then load the snapshot into a fresh runtime before activation.
    let limits = StateLimits::default();
    let saved = runtime.encode_state(limits)?;
    runtime.deactivate()?;
    let mut reopened = component.instantiate();
    reopened.apply_state_bytes(&component, &saved, limits)?;
    reopened.activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)?;
    let mut samples = input;
    reopened.process_stereo_in_place(offline(&[])?, &mut samples)?;
    assert_eq!(samples, [[0.5; FRAMES as usize], [-0.5; FRAMES as usize]]);
    reopened.deactivate()?;
    println!("Stereo gain rendered and restored successfully.");
    Ok(())
}
