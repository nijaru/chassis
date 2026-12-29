//! Render a source envelope through a restored trim instance, without a host.

#[path = "../qualification/trim.rs"]
mod trim;

use std::{error::Error, num::NonZeroU32};

use chassis_conformance_dsp::ConformanceEffect;
use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::ParameterEvents,
    parameters::{ParameterKind, ParameterValue},
    process::{ProcessConfig, ProcessContext, ProcessMode},
    render::{Ramp, RenderPlan, RenderStatus},
    runtime::BoundComponent,
    state::StateLimits,
    transport::TransportSnapshot,
};

use trim::{INITIAL_COORDINATE, INITIAL_GAIN, PARTITIONS, RAMP_END, coordinate, dry_stereo, gain};

type Stereo = [[f64; 16]; 2];
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn preset(effect: &BoundComponent<ConformanceEffect>) -> Result<Vec<u8>> {
    let schema = effect.schema();
    let trim = schema.parameter_index("trim").ok_or("no trim control")?;
    let descriptor = schema.parameter(trim).unwrap();
    assert!(matches!(
        descriptor.kind(),
        ParameterKind::Float {
            minimum: 0.0,
            maximum: 1.0,
            ..
        }
    ));
    let plain = descriptor.parse_value("6.25 %")?;
    assert_eq!(plain, ParameterValue::Float(INITIAL_GAIN));
    let mut source = effect.instantiate();
    source
        .parameters_mut()
        .set_normalized_index(trim, INITIAL_COORDINATE)?;
    assert_eq!(source.parameters().get_index(trim), Some(&plain));
    Ok(source.encode_state(StateLimits::default())?)
}

fn render(
    effect: &BoundComponent<ConformanceEffect>,
    saved: &[u8],
    partitions: &[usize],
    omit_anchor_at: Option<usize>,
) -> Result<(Stereo, Vec<u8>)> {
    let trim = effect.schema().parameter_index("trim").unwrap();
    let mut instance = effect.instantiate();
    let limits = StateLimits::default();
    instance.apply_state_bytes(effect, saved, limits)?;
    assert_eq!(instance.parameters().normalized_coordinate(trim)?, None);
    let config = ProcessConfig::new(48_000.0, None, NonZeroU32::new(8).unwrap(), 2)?;
    instance.activate(effect, config, DEFAULT_EFFECT_CONFIGURATION)?;

    let ramp = Ramp::Normalized(trim)
        .linear((0, coordinate(0)), (RAMP_END, coordinate(RAMP_END)))
        .ok_or("invalid trim envelope")?;
    let mut audio = dry_stereo();
    let plan = RenderPlan {
        source: 0..audio[0].len(),
        max_frames: config.max_frames(),
        latency: instance.active_latency().unwrap(),
        trim_latency: true,
        tail_limit: 0,
    };
    let sizes = partitions
        .iter()
        .map(|&n| u32::try_from(n))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let report = plan.run(
        &sizes,
        || false,
        |block| -> Result<_> {
            let points = ramp.in_block(block);
            // Negative control: remove the source anchor but retain the endpoint.
            let omit = usize::from(points.len() == 2 && omit_anchor_at == Some(block.input.start));
            let context = ProcessContext::new(
                ProcessMode::Offline,
                &TransportSnapshot::UNKNOWN,
                ParameterEvents::new(&points.as_slice()[omit..], block.frames, 2)?,
            );
            let mut stereo = audio
                .each_mut()
                .map(|channel| &mut channel[block.input.clone()]);
            instance.process_stereo_in_place(context, &mut stereo)?;
            Ok(instance.active_tail().unwrap())
        },
    )?;
    assert_eq!(report.status, RenderStatus::Complete);
    assert_eq!(report.written, audio[0].len());
    assert_eq!(
        instance.parameters().normalized_coordinate(trim)?,
        Some(coordinate(RAMP_END))
    );
    assert_eq!(
        instance.parameters().get_index(trim),
        Some(&ParameterValue::Float(gain(RAMP_END)))
    );
    instance.deactivate()?;
    Ok((audio, instance.encode_state(limits)?))
}

fn main() -> Result<()> {
    let effect = BoundComponent::new(ConformanceEffect::new(2))?;
    let saved = preset(&effect)?;
    let expected: [[u64; 16]; 2] =
        dry_stereo().map(|channel| std::array::from_fn(|i| (channel[i] * gain(i)).to_bits()));
    let mut final_state = None;
    for partition in [PARTITIONS[0], PARTITIONS[1], &[5, 5, 5, 1], &[1; 16]] {
        let (audio, state) = render(&effect, &saved, partition, None)?;
        assert_eq!(audio.map(|channel| channel.map(f64::to_bits)), expected);
        if let Some(previous) = final_state.replace(state) {
            assert_eq!(Some(previous), final_state);
        }
    }
    println!("Four block schedules produced identical stereo audio and preset bytes.");
    Ok(())
}

#[test]
fn partition_invariance() -> Result<()> {
    main()
}

#[test]
fn missing_anchor_can_fail_admission_or_silently_change_the_audio() -> Result<()> {
    use chassis_runtime::{
        parameters::ParameterAutomationError, process::ProcessBlockError,
        runtime::InstanceProcessError,
    };
    let effect = BoundComponent::new(ConformanceEffect::new(2))?;
    let saved = preset(&effect)?;
    let blocks = &[3, 5, 8];
    let error = render(&effect, &saved, blocks, Some(0)).unwrap_err();
    assert_eq!(
        error.downcast_ref::<InstanceProcessError>(),
        Some(&InstanceProcessError::InvalidBlock(
            ProcessBlockError::InvalidParameterEvents(
                ParameterAutomationError::MissingSourceCoordinate { index: 0 }
            )
        ))
    );
    let (correct, state) = render(&effect, &saved, blocks, None)?;
    let (shifted, same_state) = render(&effect, &saved, blocks, Some(3))?;
    assert_ne!(correct[0][3].to_bits(), shifted[0][3].to_bits());
    assert_eq!(state, same_state);
    Ok(())
}
