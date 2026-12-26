//! Direct render and state references for the separately loaded module.
#[path = "../../../examples/stereo-gain/gain.rs"]
mod gain;
#[path = "../../../examples/clap-conformance/dsp/qualification/trim.rs"]
mod trim;
use chassis_conformance_dsp::{ConformanceEffect, ConformanceProcessor};
use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents},
    parameters::ParameterValue,
    process::{ProcessConfig, ProcessContext, ProcessMode},
    runtime::{BoundComponent, Process},
    state::StateLimits,
    transport::TransportSnapshot,
};
use std::{
    env,
    error::Error,
    fs,
    io::Write,
    num::NonZeroU32,
    path::{Path, PathBuf},
};

// Use a single block of independent plain steps as the reference for every
// partition of the module's normalized trajectory. Never cast the rendered audio.
fn reference<S: Copy + Into<f64>>(
    bound: &BoundComponent<ConformanceEffect>,
    mode: ProcessMode,
    file: &mut Vec<u8>,
    sample: &impl Fn(f64) -> S,
) -> Result<[Vec<u8>; 4], Box<dyn Error>>
where
    ConformanceProcessor: Process<S>,
{
    let mut instance = bound.instantiate();
    let trim = instance.parameters().float_parameter("trim")?.index();
    let limits = StateLimits::default();
    let config = ProcessConfig::new(48000., None, NonZeroU32::new(16).unwrap(), 18)?;
    let dry = trim::dry_stereo().map(|channel| channel.map(sample));
    let render =
        |instance: &mut chassis_runtime::runtime::InstanceRuntime<ConformanceProcessor>,
         events: &[ParameterEvent]| {
            let mut audio = dry;
            instance.process_stereo_in_place(
                ProcessContext::new(
                    mode,
                    &TransportSnapshot::UNKNOWN,
                    ParameterEvents::new(events, 16, 18)?,
                ),
                &mut audio,
            )?;
            Ok::<_, Box<dyn Error>>(audio)
        };
    instance
        .parameters_mut()
        .set("trim", ParameterValue::Float(0.3))?;
    instance.activate(bound, config, DEFAULT_EFFECT_CONFIGURATION)?;
    let rounded = render(&mut instance, &[])?;
    instance.deactivate()?;
    instance
        .parameters_mut()
        .set("trim", ParameterValue::Float(trim::INITIAL_GAIN))?;
    let before = instance.encode_state(limits)?;
    instance.activate(bound, config, DEFAULT_EFFECT_CONFIGURATION)?;
    let events: [_; 16] = std::array::from_fn(|i| {
        ParameterEvent::set(
            u32::try_from(i).unwrap(),
            trim,
            ParameterEventValue::Float(trim::gain(i)),
        )
    });
    let ramp = render(&mut instance, &events)?;
    let held = render(&mut instance, &[])?;
    instance.deactivate()?;
    let after = instance.encode_state(limits)?;

    // Model the flush as direct control writes, then use one block of plain
    // steps as the oracle for the host's two independently ordered queues.
    // The module exposes no mode queue. Active saves must still retain it.
    instance.parameters_mut().set(
        "mode",
        ParameterValue::Choice(chassis_runtime::parameters::ChoiceId::new("warm")?),
    )?;
    let bypass = instance.parameters().boolean_parameter("bypass")?.index();
    instance.activate(bound, config, DEFAULT_EFFECT_CONFIGURATION)?;
    instance
        .parameters_mut()
        .set_normalized_index(trim, trim::INITIAL_COORDINATE)?;
    instance
        .parameters_mut()
        .set_event_value(bypass, ParameterEventValue::Boolean(true))?;
    let flushed = instance.encode_state(limits)?;
    let mut mixed = events.to_vec();
    for (at, on) in [(3, false), (5, true)] {
        mixed.push(ParameterEvent::set(
            at,
            bypass,
            ParameterEventValue::Boolean(on),
        ));
    }
    mixed.sort_by_key(|event| event.offset());
    let bypassed = render(&mut instance, &mixed)?;
    instance.deactivate()?;
    let saved = instance.encode_state(limits)?;
    for block in [dry, rounded, ramp, held, bypassed] {
        for channel in block {
            for value in channel {
                write!(file, "{} ", value.into())?;
            }
            writeln!(file)?;
        }
    }
    for partition in trim::PARTITIONS {
        let mut start = 0;
        writeln!(file, "{}", partition.len())?;
        for &frames in partition {
            let last = (start + frames - 1).min(trim::RAMP_END);
            if start <= last {
                writeln!(file, "{frames} {} {}", last - start, trim::coordinate(last))?;
            } else {
                writeln!(file, "{frames} -1 0")?;
            }
            start += frames;
        }
        assert_eq!(start, 16);
    }
    Ok([before, after, flushed, saved])
}

// This effect has no mode-dependent quality path. Share the host oracle only
// after direct renders agree in all three modes, including their state bytes.
fn checked_reference<S: Copy + Into<f64>>(
    bound: &BoundComponent<ConformanceEffect>,
    path: &Path,
    sample: impl Fn(f64) -> S,
) -> Result<[Vec<u8>; 4], Box<dyn Error>>
where
    ConformanceProcessor: Process<S>,
{
    let mut offline = Vec::new();
    let states = reference(bound, ProcessMode::Offline, &mut offline, &sample)?;
    for mode in [ProcessMode::Realtime, ProcessMode::BufferedRealtime] {
        let mut output = Vec::new();
        assert_eq!(reference(bound, mode, &mut output, &sample)?, states);
        assert_eq!(output, offline);
    }
    fs::write(path, offline)?;
    Ok(states)
}

// Use plain per-sample steps as an oracle for the host's implicit ramp.
fn gain_reference<S: Copy + Into<f64>>(
    path: &Path,
    sample: impl Fn(f64) -> S,
) -> Result<Vec<u8>, Box<dyn Error>>
where
    gain::GainProcessor: Process<S>,
{
    let bound = BoundComponent::new(gain::Gain)?;
    let mut instance = bound.instantiate();
    let index = gain::GAIN.resolve(instance.parameters())?.index();
    let config = ProcessConfig::new(48000., None, NonZeroU32::new(16).unwrap(), 9)?;
    instance.activate(&bound, config, DEFAULT_EFFECT_CONFIGURATION)?;
    let dry = trim::dry_stereo().map(|lane| lane.map(&sample));
    let mut wet = dry;
    let events: [_; 9] = std::array::from_fn(|i| {
        let offset = u32::try_from(i).unwrap();
        let level = if i == 8 {
            0.3
        } else {
            0.25 + f64::from(offset + 1) / 16.0
        };
        ParameterEvent::set(offset, index, ParameterEventValue::Float(level))
    });
    instance.process_stereo_in_place(
        ProcessContext::new(
            ProcessMode::Realtime,
            &TransportSnapshot::UNKNOWN,
            ParameterEvents::new(&events, 16, 9)?,
        ),
        &mut wet,
    )?;
    let mut output = fs::File::create(path)?;
    for value in [dry, wet].into_iter().flatten().flatten() {
        writeln!(output, "{}", value.into())?;
    }
    instance.deactivate()?;
    Ok(instance.encode_state(StateLimits::default())?)
}

fn main() -> Result<(), Box<dyn Error>> {
    let destination = PathBuf::from(env::args_os().nth(1).ok_or("missing reference directory")?);
    #[allow(
        clippy::cast_possible_truncation,
        reason = "convert dry input before processing"
    )]
    let gain = gain_reference(&destination.join("gain32.txt"), |x| x as f32)?;
    assert_eq!(
        gain,
        gain_reference(&destination.join("gain64.txt"), std::convert::identity)?
    );
    fs::write(destination.join("gain.chss"), gain)?;
    let bound = BoundComponent::new(ConformanceEffect::new(2))?;
    #[allow(
        clippy::cast_possible_truncation,
        reason = "convert dry input before processing"
    )]
    let single = checked_reference(&bound, &destination.join("single.txt"), |x| x as f32)?;
    let double = checked_reference(
        &bound,
        &destination.join("double.txt"),
        std::convert::identity,
    )?;
    assert_eq!(single, double);
    for (name, bytes) in ["ramp.chss", "held.chss", "flushed.chss", "bypassed.chss"]
        .into_iter()
        .zip(double)
    {
        fs::write(destination.join(name), bytes)?;
    }

    let mut instance = bound.instantiate();
    instance.parameters_mut().set(
        "mode",
        ParameterValue::Choice(chassis_runtime::parameters::ChoiceId::new("warm")?),
    )?;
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
