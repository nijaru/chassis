//! Direct render and state references for the separately loaded module.
use chassis_conformance_dsp::ConformanceEffect;
use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEvents},
    parameters::ParameterValue,
    process::{ProcessConfig, ProcessContext, ProcessMode},
    runtime::BoundComponent,
    state::StateLimits,
    transport::TransportSnapshot,
};
use std::{env, error::Error, fs, num::NonZeroU32, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let destination = PathBuf::from(env::args_os().nth(1).ok_or("missing reference directory")?);
    let bound = BoundComponent::new(ConformanceEffect::new(2))?;
    let mut instance = bound.instantiate();
    let trim = instance.parameters().float_parameter("trim")?.index();
    instance
        .parameters_mut()
        .set("trim", ParameterValue::Float(0.3))?;
    let limits = StateLimits::default();
    fs::write(
        destination.join("initial.chss"),
        instance.encode_state(limits)?,
    )?;
    let config = ProcessConfig::new(48000., None, NonZeroU32::new(4).unwrap(), 2)?;
    instance.activate(&bound, config, DEFAULT_EFFECT_CONFIGURATION)?;
    let from = 0.3_f64.sqrt();
    let first = from + (0.5 - from) / 4.;
    let events = [
        ParameterEvent::normalized_set(0, trim, first),
        ParameterEvent::normalized_linear(3, trim, 0.5),
    ];
    let mut samples = [[1.0_f64; 4], [-1.; 4]];
    instance.process_stereo_in_place(
        ProcessContext::new(
            ProcessMode::Offline,
            &TransportSnapshot::UNKNOWN,
            ParameterEvents::new(&events, 4, 2)?,
        ),
        &mut samples,
    )?;
    for (i, left) in (1..=4).zip(samples[0]) {
        let position = from + (0.5 - from) * f64::from(i) / 4.;
        assert!((left - position * position).abs() <= 4e-16);
    }
    instance.deactivate()?;
    fs::write(
        destination.join("expected.chss"),
        instance.encode_state(limits)?,
    )?;
    Ok(())
}
