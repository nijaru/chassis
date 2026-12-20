//! A directly hosted stereo insert using the standalone compressor.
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
    audio::{
        AudioIoConfigurationSpec, AudioIoPolicy, DEFAULT_EFFECT_CONFIGURATION,
        DEFAULT_EFFECT_CONFIGURATION_PORTS, DEFAULT_EFFECT_PORTS,
    },
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents},
    buffer::ChannelBuffer,
    parameters::{FloatParameter, ParameterDescriptor, ParameterStore},
    process::{ActivationConfig, ProcessBlock, ProcessConfig, ProcessContext, ProcessMode},
    runtime::{
        BoundComponent, Component, LatencySamples, Process, ProcessError, Processor, TailLength,
    },
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::StateEntry,
    transport::TransportSnapshot,
};

const MIX: &str = "mix";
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
        ComponentSchema::new(
            ComponentId::new("org.nijaru.chassis.example.embedded-compressor").unwrap(),
            StateSchemaVersion::new(1),
            DEFAULT_EFFECT_PORTS.to_vec(),
            AudioIoPolicy::enumerated(vec![AudioIoConfigurationSpec::new(
                DEFAULT_EFFECT_CONFIGURATION_PORTS.to_vec(),
            )]),
            vec![],
            vec![ParameterDescriptor::float(MIX, "Wet", 0., 1., 0.).unwrap()],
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
            mix: parameters.float_parameter(MIX).expect("declared float"),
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

impl Process<f64> for Active {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let mut mix = self.mix.cursor(block)?;
        block.with_channels(|channels| {
            // One stereo port in each direction. Endpoint order is not guaranteed.
            // For in-place channels read the output slice before overwriting it.
            let mut inputs = [None, None];
            let mut outputs = [None, None];
            for view in channels {
                match view {
                    ChannelBuffer::InPlace {
                        output, samples, ..
                    } => outputs[output.channel() as usize] = Some(samples),
                    ChannelBuffer::Separate {
                        input,
                        input_samples,
                        output,
                        output_samples,
                    } => {
                        inputs[input.channel() as usize] = Some(input_samples);
                        outputs[output.channel() as usize] = Some(output_samples);
                    }
                    ChannelBuffer::InputOnly { input, samples } => {
                        inputs[input.channel() as usize] = Some(samples);
                    }
                    ChannelBuffer::OutputOnly { output, samples } => {
                        outputs[output.channel() as usize] = Some(samples);
                    }
                }
            }
            let [Some(left), Some(right)] = outputs else {
                return Err(ProcessError::Message("missing stereo output"));
            };
            for (offset, (l, r)) in (0_u32..).zip(left.iter_mut().zip(right)) {
                let i = offset as usize;
                let dry = [
                    inputs[0].map_or(*l, |x| x[i]),
                    inputs[1].map_or(*r, |x| x[i]),
                ];
                // Do not freeze the detector when fully dry.
                let wet = self.compressor.process_stereo(dry);
                let amount = mix.value_at(offset)?;
                *l = dry[0] * (1. - amount) + wet[0] * amount;
                *r = dry[1] * (1. - amount) + wet[1] * amount;
            }
            Ok(())
        })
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

fn verify(chunk: usize) {
    let component = BoundComponent::new(Insert).unwrap();
    let mut runtime = component.instantiate();
    let index = runtime.parameters().index(MIX).unwrap();
    let config =
        ProcessConfig::new(RATE, None, NonZeroU32::new(MAX_FRAMES).unwrap(), MAX_EVENTS).unwrap();
    runtime
        .activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    assert_eq!(runtime.active_latency(), Some(LatencySamples::ZERO));
    assert_eq!(runtime.active_tail(), Some(TailLength::ZERO));

    let mut left = [0.05; LENGTH];
    let mut right = [-0.025; LENGTH];
    right[16] = -1.;
    left[97] = 2.;
    let mut reference = fixed(RATE).unwrap();
    let mut frozen = fixed(RATE).unwrap();
    let mut expected = [[0.; 2]; LENGTH];
    for i in 0..LENGTH {
        let amount = match i {
            0..17 | 64..98 => 0.,
            17..42 => 1.,
            42..64 => 0.25,
            _ => 0.75,
        };
        let dry = [left[i], right[i]];
        let wet = reference.process_stereo(dry);
        if amount > 0. {
            let wrong = frozen.process_stereo(dry);
            if i == 17 || i == 98 {
                assert_ne!(wrong, wet);
            }
        }
        expected[i] = std::array::from_fn(|c| dry[c] * (1. - amount) + wet[c] * amount);
    }

    for start in (0..LENGTH).step_by(chunk) {
        let end = (start + chunk).min(LENGTH);
        #[cfg(test)]
        let probe = heap::HeapProbe::start();
        let mut events =
            [ParameterEvent::set(0, index, ParameterEventValue::Float(0.)); CHANGES.len()];
        let mut count = 0;
        for (at, value) in CHANGES {
            if (start..end).contains(&at) {
                events[count] = ParameterEvent::set(
                    u32::try_from(at - start).unwrap(),
                    index,
                    ParameterEventValue::Float(value),
                );
                count += 1;
            }
        }
        let ctx = context(u32::try_from(end - start).unwrap(), &events[..count]);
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
        assert_eq!([left[i], right[i]], expected[i]);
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
        let mut pair = [[0.05, 1.], [-0.025, 0.]];
        runtime
            .process_stereo_in_place(context(2, &[]), &mut pair)
            .unwrap();
        assert_eq!([pair[0][0], pair[1][0]], [0.05, -0.025]);
        let wet = fixed(RATE).unwrap().process_stereo([1., 0.]);
        assert_eq!(pair[0][1].to_bits(), (0.25 + 0.75 * wet[0]).to_bits());
    }
    runtime.deactivate().unwrap();
}

#[cfg_attr(test, test)]
fn linked_history_automation_and_lifecycle() {
    for chunk in [1, 17, 31, 64] {
        verify(chunk);
    }
    println!("Embedded compressor matches the continuously running standalone path.");
}

fn main() {
    linked_history_automation_and_lifecycle();
    range_render::verify();
}

#[test]
fn split_and_paired_views_can_arrive_out_of_order() {
    use chassis_runtime::{
        audio::{MAIN_INPUT, MAIN_OUTPUT},
        buffer::{InputEndpoint, OutputEndpoint},
    };
    let component = BoundComponent::new(Insert).unwrap();
    let mut runtime = component.instantiate();
    let input = component.schema().audio_port_index(&MAIN_INPUT).unwrap();
    let output = component.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
    let events = [ParameterEvent::set(
        0,
        runtime.parameters().index(MIX).unwrap(),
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
