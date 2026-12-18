//! Public serial-chain validation and failure behavior.

use std::{
    convert::Infallible,
    num::NonZeroU32,
    panic::{AssertUnwindSafe, catch_unwind},
};

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents},
    composition::{SerialChain, SerialChainError, StereoStage},
    parameters::{FloatParameter, ParameterDescriptor, ParameterStore, ParameterValue},
    process::{ActivationConfig, ProcessBlock, ProcessConfig, ProcessContext, ProcessMode},
    runtime::{BoundComponent, Component, InstanceRuntime, Process, ProcessError, Processor},
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::StateEntry,
    transport::TransportSnapshot,
};

struct Gain(InstanceRuntime<GainProcessor>);

struct GainDefinition;
struct GainProcessor(FloatParameter);

impl Component for GainDefinition {
    type Processor = GainProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect_with_state(
            ComponentId::new("test.serial-gain").unwrap(),
            StateSchemaVersion::new(1),
            vec![ParameterDescriptor::float("gain", "Gain", 0.0, 1.0, 1.0).unwrap()],
        )
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<GainProcessor, Infallible> {
        Ok(GainProcessor(parameters.float_parameter("gain").unwrap()))
    }
}

impl Processor for GainProcessor {}

impl Process<f64> for GainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let gain = self.0.cursor(block)?;
        block.try_for_each_channel(|mut channel| {
            let mut gain = gain.clone();
            channel.try_map_samples(|frame, sample| Ok(sample * gain.value_at(frame)?))
        })
    }
}

fn config(rate: f64, maximum: u32) -> ProcessConfig {
    ProcessConfig::new(rate, None, NonZeroU32::new(maximum).unwrap(), 1).unwrap()
}

fn make_gain(rate: f64, maximum: u32) -> Gain {
    let definition = BoundComponent::new(GainDefinition).unwrap();
    let mut runtime = definition.instantiate();
    runtime
        .activate(
            &definition,
            config(rate, maximum),
            DEFAULT_EFFECT_CONFIGURATION,
        )
        .unwrap();
    Gain(runtime)
}

fn context(mode: ProcessMode, frames: u32, events: &[ParameterEvent]) -> ProcessContext<'_> {
    ProcessContext::new(
        mode,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::new(events, frames, 1).unwrap(),
    )
}

fn gain_stages<'a>(first: &'a mut Gain, second: &'a mut Gain) -> [&'a mut dyn StereoStage<f64>; 2] {
    [&mut first.0, &mut second.0]
}

#[test]
fn construction_rejects_empty_inactive_and_mismatched_stages() {
    let empty: [&mut dyn StereoStage<f64>; 0] = [];
    assert!(matches!(
        SerialChain::new(empty),
        Err(SerialChainError::EmptyStages)
    ));

    let definition = BoundComponent::new(GainDefinition).unwrap();
    let mut inactive = definition.instantiate();
    assert!(matches!(
        SerialChain::new([&mut inactive as &mut dyn StereoStage<f64>]),
        Err(SerialChainError::StageInactive { stage: 0 })
    ));

    let mut first = make_gain(48_000.0, 8);
    let mut second = make_gain(44_100.0, 8);
    assert!(matches!(
        SerialChain::new(gain_stages(&mut first, &mut second)),
        Err(SerialChainError::SampleRateMismatch { stage: 1 })
    ));
}

#[test]
fn block_validation_does_not_poison_and_stage_failure_does() {
    let mut first = make_gain(48_000.0, 8);
    let mut second = make_gain(48_000.0, 4);
    let first_parameter = first.0.schema().parameter_index("gain").unwrap();
    let second_parameter = second.0.schema().parameter_index("gain").unwrap();
    let mut chain = SerialChain::new(gain_stages(&mut first, &mut second)).unwrap();
    let empty = [
        context(ProcessMode::Offline, 4, &[]),
        context(ProcessMode::Offline, 4, &[]),
    ];
    let mut audio = [[1.0_f64; 4], [2.0_f64; 4]];

    // Capacity is the minimum across stages. Shape errors leave it usable.
    assert!(matches!(
        chain.process(5, &empty, &mut audio),
        Err(SerialChainError::FrameCountExceedsCapacity {
            actual: 5,
            maximum: 4
        })
    ));
    let wrong_frames = [
        context(ProcessMode::Offline, 3, &[]),
        context(ProcessMode::Offline, 3, &[]),
    ];
    assert!(matches!(
        chain.process(4, &wrong_frames, &mut audio),
        Err(SerialChainError::ContextFrameCountMismatch { stage: 0 })
    ));
    assert!(matches!(
        chain.process(4, &empty[..1], &mut audio),
        Err(SerialChainError::StageCountMismatch {
            expected: 2,
            actual: 1
        })
    ));
    let mut short = [[1.0_f64; 3], [2.0_f64; 3]];
    assert!(matches!(
        chain.process(4, &empty, &mut short),
        Err(SerialChainError::AudioLengthMismatch {
            channel: 0,
            expected: 4,
            actual: 3
        })
    ));
    chain.process(4, &empty, &mut audio).unwrap();
    assert_eq!(audio, [[1.0_f64; 4], [2.0_f64; 4]]);

    // Stage one accepts its edit and advances; stage two rejects its own edit.
    let first_edit = [ParameterEvent::set(
        0,
        first_parameter,
        ParameterEventValue::Float(0.5),
    )];
    let second_bad = [ParameterEvent::set(
        0,
        second_parameter,
        ParameterEventValue::Float(2.0),
    )];
    let contexts = [
        context(ProcessMode::Offline, 4, &first_edit),
        context(ProcessMode::Offline, 4, &second_bad),
    ];
    let before = audio;
    let error = chain.process(4, &contexts, &mut audio).unwrap_err();
    assert!(matches!(
        error,
        SerialChainError::Stage {
            stage: 1,
            error: chassis_runtime::runtime::InstanceProcessError::InvalidBlock(_)
        }
    ));
    assert_eq!(audio, before);
    assert!(matches!(
        chain.process(4, &empty, &mut audio),
        Err(SerialChainError::Poisoned)
    ));
    drop(chain);
    assert_eq!(
        first.0.parameters().get("gain"),
        Some(&ParameterValue::Float(0.5))
    );
    assert_eq!(
        second.0.parameters().get("gain"),
        Some(&ParameterValue::Float(1.0))
    );
    first.0.deactivate().unwrap();
    second.0.deactivate().unwrap();
}

struct PanicEffect;
struct PanicProcessor;

impl Component for PanicEffect {
    type Processor = PanicProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect_with_state(
            ComponentId::new("test.serial-panic").unwrap(),
            StateSchemaVersion::new(1),
            Vec::new(),
        )
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        _: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<PanicProcessor, Infallible> {
        Ok(PanicProcessor)
    }
}

impl Processor for PanicProcessor {}

impl Process<f64> for PanicProcessor {
    fn process(&mut self, _: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        panic!("processor panic")
    }
}

#[test]
fn panicking_stage_poisons_the_chain() {
    let definition = BoundComponent::new(PanicEffect).unwrap();
    let mut runtime = definition.instantiate();
    runtime
        .activate(
            &definition,
            config(48_000.0, 8),
            DEFAULT_EFFECT_CONFIGURATION,
        )
        .unwrap();
    let mut chain = SerialChain::new([&mut runtime as &mut dyn StereoStage<f64>]).unwrap();
    let contexts = [context(ProcessMode::Offline, 4, &[])];
    let mut audio = [[1.0_f64; 4]; 2];
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _ = chain.process(4, &contexts, &mut audio);
        }))
        .is_err()
    );
    assert!(matches!(
        chain.process(4, &contexts, &mut audio),
        Err(SerialChainError::Poisoned)
    ));
    drop(chain);
    runtime.deactivate().unwrap();
}
