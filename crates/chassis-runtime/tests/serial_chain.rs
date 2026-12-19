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
    runtime::{
        BoundComponent, Component, InstanceRuntime, LatencySamples, Process, ProcessError,
        Processor, TailLength,
    },
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::StateEntry,
    transport::TransportSnapshot,
};

#[path = "../../test-support/heap.rs"]
mod heap;

struct Gain(InstanceRuntime<GainProcessor>);

struct GainDefinition(u32);
struct GainProcessor {
    gain: FloatParameter,
    latency: LatencySamples,
    tail: TailLength,
}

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
        Ok(GainProcessor {
            gain: parameters.float_parameter("gain").unwrap(),
            latency: LatencySamples::new(self.0),
            tail: TailLength::FiniteSamples(u64::from(self.0)),
        })
    }
}

impl Processor for GainProcessor {
    fn restart_requested(&self) -> bool {
        self.tail == TailLength::FiniteSamples(7)
    }

    fn latency(&self) -> LatencySamples {
        self.latency
    }
    fn reset(&mut self) {
        self.tail = TailLength::FiniteSamples(u64::from(self.latency.get()));
    }
    fn tail(&self) -> TailLength {
        self.tail
    }
}

impl Process<f64> for GainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let gain = self.gain.cursor(block)?;
        // Synthetic conservative bounds exercise snapshot replacement and overflow.
        if let Some(last) = block.frame_count().checked_sub(1) {
            let value = gain.clone().value_at(last)?;
            self.tail = if value == 0.0 {
                TailLength::Infinite
            } else if value < 0.5 {
                TailLength::FiniteSamples(u64::MAX)
            } else if value < 1.0 {
                TailLength::FiniteSamples(7)
            } else {
                TailLength::FiniteSamples(u64::from(self.latency.get()))
            };
        }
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
    make_timed_gain(rate, maximum, 0)
}

fn make_timed_gain(rate: f64, maximum: u32, latency: u32) -> Gain {
    let definition = BoundComponent::new(GainDefinition(latency)).unwrap();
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

    let definition = BoundComponent::new(GainDefinition(0)).unwrap();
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

    assert_eq!(chain.tail().unwrap(), TailLength::ZERO);
    assert_eq!(chain.sample_rate().to_bits(), 48_000_f64.to_bits());
    assert_eq!(chain.max_frames().get(), 4);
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
    assert_eq!(chain.tail().unwrap(), TailLength::ZERO);
    chain.reset().unwrap();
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
    assert!(!chain.restart_requested());
    assert!(matches!(chain.reset(), Err(SerialChainError::Poisoned)));
    assert!(matches!(chain.latency(), Err(SerialChainError::Poisoned)));
    assert!(matches!(chain.tail(), Err(SerialChainError::Poisoned)));
    assert!(matches!(
        chain.process(4, &empty, &mut audio),
        Err(SerialChainError::Poisoned)
    ));
    drop(chain);
    assert!(first.0.restart_requested());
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

#[test]
fn later_stage_request_survives_reset_and_subsequent_processing() {
    let mut first = make_gain(48_000.0, 8);
    let mut second = make_timed_gain(48_000.0, 4, 1);
    let gain = second.0.schema().parameter_index("gain").unwrap();
    let mut chain = SerialChain::new(gain_stages(&mut first, &mut second)).unwrap();
    let probe = heap::HeapProbe::start();
    assert!(!chain.restart_requested());
    for value in [0.5, 1.0] {
        let edit = [ParameterEvent::set(
            0,
            gain,
            ParameterEventValue::Float(value),
        )];
        let contexts = [
            context(ProcessMode::Realtime, 1, &[]),
            context(ProcessMode::Realtime, 1, &edit),
        ];
        chain.process(1, &contexts, &mut [[1.]; 2]).unwrap();
        assert!(chain.restart_requested());
        chain.reset().unwrap();
        assert!(chain.restart_requested());
        assert_eq!(chain.latency().unwrap(), LatencySamples::new(1));
    }
    probe.assert_empty();
    drop(chain);
    assert!(!first.0.restart_requested());
    assert!(second.0.restart_requested());
}

#[test]
fn completed_controls_replace_tail_bounds_without_changing_latency() {
    let mut first = make_gain(48_000.0, 8);
    let mut second = make_timed_gain(48_000.0, 4, 1);
    let gain = first.0.schema().parameter_index("gain").unwrap();
    let mut chain = SerialChain::new(gain_stages(&mut first, &mut second)).unwrap();
    assert_eq!(chain.tail().unwrap(), TailLength::FiniteSamples(1));
    for (value, expected) in [
        (0.5, TailLength::FiniteSamples(8)),
        (0.0, TailLength::Infinite),
        (1.0, TailLength::FiniteSamples(1)),
        (0.25, TailLength::Infinite),
    ] {
        let events = [ParameterEvent::set(
            0,
            gain,
            ParameterEventValue::Float(value),
        )];
        let contexts = [
            context(ProcessMode::Offline, 1, &events),
            context(ProcessMode::Offline, 1, &[]),
        ];
        chain.process(1, &contexts, &mut [[1.0]; 2]).unwrap();
        assert_eq!(chain.tail().unwrap(), expected);
        chain.reset().unwrap();
        assert_eq!(chain.tail().unwrap(), TailLength::FiniteSamples(1));
        assert_eq!(chain.latency().unwrap(), LatencySamples::new(1));
    }
}

#[test]
fn latency_overflow_does_not_disable_block_processing() {
    let mut first = make_timed_gain(48_000.0, 8, u32::MAX);
    let mut second = make_timed_gain(48_000.0, 4, 1);
    let mut chain = SerialChain::new(gain_stages(&mut first, &mut second)).unwrap();
    assert!(matches!(
        chain.latency(),
        Err(SerialChainError::LatencyOverflow)
    ));
    assert_eq!(
        chain.tail().unwrap(),
        TailLength::FiniteSamples(1_u64 << 32)
    );
    let contexts = [(); 2].map(|()| context(ProcessMode::Offline, 1, &[]));
    chain.process(1, &contexts, &mut [[1.0]; 2]).unwrap();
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

impl Processor for PanicProcessor {
    fn reset(&mut self) {
        panic!("reset panic");
    }
}

#[test]
fn partial_reset_poisons_chain_and_stops_at_panicking_stage() {
    let mut first = make_gain(48_000.0, 8);
    let mut last = make_gain(48_000.0, 8);
    let definition = BoundComponent::new(PanicEffect).unwrap();
    let mut middle = definition.instantiate();
    middle
        .activate(
            &definition,
            config(48_000.0, 8),
            DEFAULT_EFFECT_CONFIGURATION,
        )
        .unwrap();
    for stage in [&mut first.0, &mut last.0] {
        let events = [ParameterEvent::set(
            0,
            stage.schema().parameter_index("gain").unwrap(),
            ParameterEventValue::Float(0.5),
        )];
        stage
            .process_stereo_in_place(context(ProcessMode::Offline, 1, &events), &mut [[1.]; 2])
            .unwrap();
        assert_eq!(stage.active_tail(), Some(TailLength::FiniteSamples(7)));
    }
    let mut chain = SerialChain::new([
        &mut first.0 as &mut dyn StereoStage<f64>,
        &mut middle,
        &mut last.0,
    ])
    .unwrap();
    assert!(catch_unwind(AssertUnwindSafe(|| chain.reset())).is_err());
    assert!(matches!(chain.reset(), Err(SerialChainError::Poisoned)));
    assert!(matches!(chain.tail(), Err(SerialChainError::Poisoned)));
    assert!(matches!(chain.latency(), Err(SerialChainError::Poisoned)));
    let contexts = [(); 3].map(|()| context(ProcessMode::Offline, 1, &[]));
    assert!(matches!(
        chain.process(1, &contexts, &mut [[1.]; 2]),
        Err(SerialChainError::Poisoned)
    ));
    drop(chain);
    assert_eq!(first.0.active_tail(), Some(TailLength::ZERO));
    assert_eq!(
        middle.check_processing(),
        Err(chassis_runtime::runtime::InstanceLifecycleError::ActivationFailed)
    );
    assert_eq!(last.0.active_tail(), Some(TailLength::FiniteSamples(7)));
}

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
