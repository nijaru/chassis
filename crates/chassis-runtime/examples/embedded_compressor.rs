//! A directly hosted stereo insert using the standalone compressor.
//! Supply finite PCM with headroom for the mix in the destination format.
//! Detection and blending use f64; only the final output rounds to f32.
//! Run with `cargo run -p chassis-runtime --example embedded_compressor`.

#[cfg(test)]
#[path = "../../test-support/heap.rs"]
mod heap;

#[cfg(test)]
#[path = "support/compressor_ramp.rs"]
mod compressor_ramp;

#[path = "support/range_render.rs"]
mod range_render;

use std::num::NonZeroU32;

use chassis_dsp::dynamics::{Compressor, CompressorError};
use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents},
    parameters::{FloatParameter, FloatSpec, ParameterStore},
    process::{ActivationConfig, ProcessBlock, ProcessConfig, ProcessContext, ProcessMode},
    render::FloatSteps,
    runtime::{
        BoundComponent, Component, LatencySamples, Process, ProcessError, Processor, TailLength,
    },
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::StateEntry,
    transport::TransportSnapshot,
};

const MIX: FloatSpec = FloatSpec::new("mix", "Wet", 0., 1., 0.);
const RATE: f64 = 48_000.;
const MAX_FRAMES: u32 = 64;
const MAX_EVENTS: u32 = 4;

fn fixed(rate: f64) -> Result<Compressor, CompressorError> {
    Compressor::new(rate, -18., 4., 0., 100.)
}

struct Insert;

impl Component for Insert {
    type Processor = Active;
    type ActivationError = CompressorError;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_main_with_state(
            ComponentId::new("org.nijaru.chassis.example.embedded-compressor").unwrap(),
            StateSchemaVersion::new(1),
            vec![MIX.descriptor()?],
        )
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<Active, CompressorError> {
        Ok(Active {
            compressor: fixed(config.process().sample_rate())?,
            mix: MIX.resolve(parameters).expect("declared float"),
        })
    }
}

struct Active {
    compressor: Compressor,
    mix: FloatParameter,
}

impl Processor for Active {
    fn reset(&mut self) {
        self.compressor.reset();
    }
    // Default zero latency and zero tail: silence advances release but emits silence.
}

impl Active {
    fn apply<S: Copy + Into<f64>>(
        &mut self,
        block: &mut ProcessBlock<'_, S>,
        output: impl Fn(f64) -> S,
    ) -> Result<(), ProcessError> {
        let mut mix = self.mix.cursor(block)?;
        block.try_map_stereo(|offset, frame| {
            let dry = frame.map(Into::into);
            // Do not freeze the detector when fully dry.
            let wet = self.compressor.process_stereo(dry);
            let amount = mix.value_at(offset)?;
            Ok(std::array::from_fn(|i| {
                output(dry[i] * (1. - amount) + wet[i] * amount)
            }))
        })
    }
}

impl Process<f64> for Active {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        self.apply(block, std::convert::identity)
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "round once at the f32 output"
)]
fn single(sample: f64) -> f32 {
    sample as f32
}

impl Process<f32> for Active {
    fn process(&mut self, block: &mut ProcessBlock<'_, f32>) -> Result<(), ProcessError> {
        self.apply(block, single)
    }
}

const CHANGES: [(usize, f64); 4] = [(17, 1.), (42, 0.25), (64, 0.), (98, 0.75)];
const LENGTH: usize = 103;

fn context(frames: u32, events: &[ParameterEvent]) -> ProcessContext<'_> {
    ProcessContext::new(
        ProcessMode::Realtime,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::new(events, frames, MAX_EVENTS).unwrap(),
    )
}

fn prepared() -> chassis_runtime::runtime::InstanceRuntime<Active> {
    let component = BoundComponent::new(Insert).unwrap();
    let mut runtime = component.instantiate();
    let max_frames = NonZeroU32::new(MAX_FRAMES).unwrap();
    runtime
        .activate(
            &component,
            ProcessConfig::new(RATE, None, max_frames, MAX_EVENTS).unwrap(),
            DEFAULT_EFFECT_CONFIGURATION,
        )
        .unwrap();
    runtime
}

fn direct<S: Copy + Into<f64>>(
    left: &[S; LENGTH],
    right: &[S; LENGTH],
    sample: fn(f64) -> S,
) -> [[u64; 2]; LENGTH] {
    let mut reference = fixed(RATE).unwrap();
    let mut frozen = fixed(RATE).unwrap();
    let mut expected = [[0_u64; 2]; LENGTH];
    let bits = |x: S| x.into().to_bits();
    for i in 0..LENGTH {
        let amount = match i {
            0..17 | 64..98 => 0.,
            17..42 => 1.,
            42..64 => 0.25,
            _ => 0.75,
        };
        let dry = [left[i].into(), right[i].into()];
        let wet = reference.process_stereo(dry);
        if amount > 0. {
            let wrong = frozen.process_stereo(dry);
            if i == 17 || i == 98 {
                assert_ne!(wrong.map(sample).map(bits), wet.map(sample).map(bits));
            }
        }
        expected[i] =
            std::array::from_fn(|c| bits(sample(dry[c] * (1. - amount) + wet[c] * amount)));
    }
    expected
}

fn verify<S: Copy + Into<f64>>(chunk: usize, sample: fn(f64) -> S)
where
    Active: Process<S>,
{
    let component = BoundComponent::new(Insert).unwrap();
    let mut runtime = component.instantiate();
    let index = MIX.resolve(runtime.parameters()).unwrap().index();
    let steps = FloatSteps::new(&CHANGES).unwrap();
    // The busiest 64-frame window contains three mix edits. Check both
    // the local scratch and the instance budget before activation.
    let mut scratch = [ParameterEvent::set(0, index, ParameterEventValue::Float(0.)); 3];
    let required = steps.max_events(MAX_FRAMES);
    assert!(required <= scratch.len() && required <= MAX_EVENTS as usize);
    let config =
        ProcessConfig::new(RATE, None, NonZeroU32::new(MAX_FRAMES).unwrap(), MAX_EVENTS).unwrap();
    runtime
        .activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    assert_eq!(runtime.active_latency(), Some(LatencySamples::ZERO));
    assert_eq!(runtime.active_tail(), Some(TailLength::ZERO));

    let mut left = [sample(0.05); LENGTH];
    let mut right = [sample(-0.025); LENGTH];
    right[16] = sample(-1.);
    left[97] = sample(2.);
    let expected = direct(&left, &right, sample);
    let bits = |x: S| x.into().to_bits();

    for start in (0..LENGTH).step_by(chunk) {
        let end = (start + chunk).min(LENGTH);
        #[cfg(test)]
        let probe = heap::HeapProbe::start();
        let events = steps.project(start..end, index, &mut scratch).unwrap();
        let ctx = context(u32::try_from(end - start).unwrap(), events);
        runtime
            .process_stereo_in_place(ctx, &mut [&mut left[start..end], &mut right[start..end]])
            .unwrap();
        #[cfg(test)]
        probe.assert_empty();
        let completed = CHANGES
            .iter()
            .rev()
            .find(|(at, _)| *at < end)
            .map_or(0., |&(_, value)| value);
        assert_eq!(
            runtime.parameters().get_event_value(index),
            Some(ParameterEventValue::Float(completed))
        );
    }
    for i in 0..LENGTH {
        assert_eq!([left[i], right[i]].map(bits), expected[i]);
    }

    for reactivate in [false, true] {
        if reactivate {
            runtime.deactivate().unwrap();
            runtime
                .activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)
                .unwrap();
        } else {
            #[cfg(test)]
            let probe = heap::HeapProbe::start();
            runtime.reset().unwrap();
            #[cfg(test)]
            probe.assert_empty();
        }
        assert_eq!(
            runtime.parameters().get_event_value(index),
            Some(ParameterEventValue::Float(0.75))
        );
        let mut pair = [[0.05, 1.], [-0.025, 0.]].map(|lane| lane.map(sample));
        runtime
            .process_stereo_in_place(context(2, &[]), &mut pair)
            .unwrap();
        assert_eq!(
            [pair[0][0], pair[1][0]].map(bits),
            [0.05, -0.025].map(sample).map(bits)
        );
        let wet = fixed(RATE).unwrap().process_stereo([1., 0.]);
        assert_eq!(bits(pair[0][1]), bits(sample(0.25 + 0.75 * wet[0])));
    }
    runtime.deactivate().unwrap();
}

#[cfg_attr(test, test)]
fn linked_history_automation_and_lifecycle() {
    for chunk in [1, 17, 31, 64] {
        verify(chunk, std::convert::identity::<f64>);
        verify(chunk, single);
    }
    println!("Both f32 and f64 inserts match the continuously running standalone compressor.");
}

fn main() {
    linked_history_automation_and_lifecycle();
    range_render::verify();
}

#[test]
fn rejected_rate_allows_retry_on_the_same_instance() {
    use chassis_runtime::runtime::ActivateError;

    let component = BoundComponent::new(Insert).unwrap();
    let mut runtime = component.instantiate();
    let config = |rate| {
        ProcessConfig::new(rate, None, NonZeroU32::new(MAX_FRAMES).unwrap(), MAX_EVENTS).unwrap()
    };
    for (bad, good) in [(999., 1000.), (768_001., 768_000.)] {
        assert!(matches!(
            runtime.activate(&component, config(bad), DEFAULT_EFFECT_CONFIGURATION),
            Err(ActivateError::Product(CompressorError::SampleRate))
        ));
        runtime
            .activate(&component, config(good), DEFAULT_EFFECT_CONFIGURATION)
            .unwrap();
        runtime
            .process_stereo_in_place(context(1, &[]), &mut [[1.], [-1.]])
            .unwrap();
        runtime.deactivate().unwrap();
    }
}

#[test]
#[allow(
    clippy::float_cmp,
    reason = "identical detector history, exact samples"
)]
fn split_and_paired_views_can_arrive_out_of_order() {
    use chassis_runtime::{
        audio::{MAIN_INPUT, MAIN_OUTPUT},
        buffer::{ChannelBuffer, InputEndpoint, OutputEndpoint},
    };
    let component = BoundComponent::new(Insert).unwrap();
    let mut runtime = component.instantiate();
    let input = component.schema().audio_port_index(&MAIN_INPUT).unwrap();
    let output = component.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
    let events = [ParameterEvent::set(
        0,
        MIX.resolve(runtime.parameters()).unwrap().index(),
        ParameterEventValue::Float(1.),
    )];
    let config = ProcessConfig::new(RATE, None, NonZeroU32::new(1).unwrap(), MAX_EVENTS).unwrap();
    runtime
        .activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    let mut left = [f64::NAN];
    let mut right = [f64::NAN];
    let mut views = [
        ChannelBuffer::output_only(OutputEndpoint::new(output, 1), &mut right, 1).unwrap(),
        ChannelBuffer::separate(
            InputEndpoint::new(input, 0),
            &[0.1],
            OutputEndpoint::new(output, 0),
            &mut left,
            1,
        )
        .unwrap(),
        ChannelBuffer::input_only(InputEndpoint::new(input, 1), &[-1.], 1).unwrap(),
    ];
    let probe = heap::HeapProbe::start();
    runtime.process(1, context(1, &events), &mut views).unwrap();
    probe.assert_empty();
    assert_eq!(
        [left[0], right[0]],
        fixed(RATE).unwrap().process_stereo([0.1, -1.])
    );
    runtime.deactivate().unwrap();
}

#[test]
fn replay_matches_continuous_range() {
    range_render::verify();
}
