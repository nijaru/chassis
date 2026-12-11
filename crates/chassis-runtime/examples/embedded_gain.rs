//! Render and reopen a stereo gain effect without a plugin host or audio device.

use std::{error::Error, num::NonZeroU32};

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents, ParameterEventsError},
    buffer::ChannelBuffer,
    parameters::{FloatParameter, ParameterDescriptor, ParameterStore, ParameterStoreError},
    process::{ActivationConfig, ProcessBlock, ProcessConfig, ProcessContext, ProcessMode},
    runtime::{BoundComponent, Component, Process, ProcessError, Processor},
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::{StateEntry, StateLimits},
    transport::TransportSnapshot,
};

const GAIN: &str = "gain";
const FRAMES: u32 = 4;
const MAX_EVENTS: u32 = 1;

struct Gain;

impl Component for Gain {
    type Processor = GainProcessor;
    type ActivationError = ParameterStoreError;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect_with_state(
            ComponentId::new("org.nijaru.chassis.example.embedded-gain").unwrap(),
            StateSchemaVersion::new(1),
            vec![ParameterDescriptor::float(GAIN, "Gain", 0.0, 1.0, 1.0).unwrap()],
        )
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<GainProcessor, ParameterStoreError> {
        Ok(GainProcessor(parameters.float_parameter(GAIN)?))
    }
}

struct GainProcessor(FloatParameter);

impl Processor for GainProcessor {}

impl Process<f64> for GainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let gain = self.0.cursor(block)?;
        let frames = block.frame_count();
        block.try_for_each_channel(|mut channel| {
            if matches!(channel, ChannelBuffer::InputOnly { .. }) {
                return Ok(()); // This effect does not use the optional sidechain.
            }
            // Each independent channel starts at the beginning of the same curve.
            let mut gain = gain.clone();
            let samples = channel
                .copy_input_to_output()
                .map_err(|_| ProcessError::Message("gain needs paired main input and output"))?;
            for (frame, sample) in (0..frames).zip(samples) {
                *sample *= gain.value_at(frame)?;
            }
            Ok(())
        })
    }
}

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
    let gain = runtime.parameters().float_parameter(GAIN)?.index();
    runtime.activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)?;

    let input = [[1.0; FRAMES as usize], [-1.0; FRAMES as usize]];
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
