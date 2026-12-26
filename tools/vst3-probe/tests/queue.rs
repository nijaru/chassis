//! In-process host fixtures for VST3 queue and audio processor vtables.

#[cfg(feature = "native-host")]
#[path = "support/native_host.rs"]
mod native_host;
#[path = "support/processor.rs"]
mod processor;
#[path = "support/processor_cases.rs"]
mod processor_cases;
const MAX_FRAMES: u32 = 8;
#[path = "../src/controls.rs"]
mod controls;
#[path = "../src/projection.rs"]
mod projection;
#[path = "../src/render.rs"]
mod render;
#[path = "../src/state_stream.rs"]
mod state_stream;
#[path = "../../../examples/clap-conformance/dsp/qualification/trim.rs"]
mod trim_reference;

use std::{
    cell::Cell,
    convert::Infallible,
    num::NonZeroU32,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use chassis_conformance_dsp::{ConformanceEffect, ConformanceProcessor};
use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    parameters::{ParameterStore, ParameterValue},
    process::{ActivationConfig, ProcessBlock, ProcessConfig, ProcessMode},
    runtime::{BoundComponent, Component, InstanceProcessError, Process, ProcessError, Processor},
    schema::{ComponentSchema, ComponentSchemaError},
    state::{StateEntry, StateLimits},
};
use projection::{Error, HostQueue, Projection, Queues};
use queue::{BINDINGS, BYPASS_ID};
use trim_reference::{INITIAL_COORDINATE, INITIAL_GAIN, PARTITIONS, RAMP_END, dry_stereo, gain};
use vst3::{
    Class, ComWrapper,
    Steinberg::{
        Vst::{IParamValueQueue, ParamID},
        kInvalidArgument, kNotImplemented, kResultOk, tresult,
    },
};

#[path = "support/heap.rs"]
mod heap;
use heap::COUNTS;

#[path = "support/queue.rs"]
mod queue;
use queue::Queue;

fn borrow(queue: &ComWrapper<Queue>) -> HostQueue<'_> {
    // SAFETY: Our read-only queue and its vtable are kept live by the borrow.
    // The fixture calls it on this thread and its methods never keep the slots.
    unsafe { HostQueue::borrow(queue.as_com_ref().unwrap()) }
}

fn queues(queue: &ComWrapper<Queue>) -> Result<Queues<'_>, Error> {
    let mut queues = Queues::default();
    queues.insert(borrow(queue), BINDINGS)?;
    Ok(queues)
}

fn trim_position(store: &ParameterStore) -> Option<f64> {
    store
        .normalized_value(store.float_parameter("trim").ok()?.index())
        .ok()
}

fn limits() -> StateLimits {
    StateLimits::default()
}

fn preset<C: Component>(bound: &BoundComponent<C>, gain: f64) -> Vec<u8> {
    let mut instance = bound.instantiate();
    instance
        .parameters_mut()
        .set("trim", ParameterValue::Float(gain))
        .unwrap();
    instance.encode_state(limits()).unwrap()
}

fn instantiate<C: Component>(
    bound: &BoundComponent<C>,
    seed: bool,
) -> chassis_runtime::runtime::InstanceRuntime<C::Processor> {
    let state = preset(bound, INITIAL_GAIN);
    let mut instance = bound.instantiate();
    instance.apply_state_bytes(bound, &state, limits()).unwrap();
    if seed {
        // Off callback: the fixture nominates the initial VST3 coordinate.
        // CHSS stores plain values and does not reconstruct source history.
        instance
            .parameters_mut()
            .set_normalized("trim", INITIAL_COORDINATE)
            .unwrap();
        assert_eq!(instance.encode_state(limits()).unwrap(), state);
    }
    instance
}

fn activate<C: Component>(bound: &BoundComponent<C>, seed: bool) -> Projection<C::Processor>
where
    C::Processor: Process<f64>,
    C::ActivationError: std::fmt::Debug,
{
    let mut instance = instantiate(bound, seed);
    let config = ProcessConfig::new(
        48_000.0,
        None,
        NonZeroU32::new(MAX_FRAMES).unwrap(),
        projection::MAX_EVENTS,
    )
    .unwrap();
    instance
        .activate(bound, config, DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    let mut projection = Projection::new(instance, BINDINGS);
    projection.prepare(MAX_FRAMES);
    projection
}

fn at(frame: usize, knots: &[(usize, f64)]) -> f64 {
    // Independent host/reference evaluation on the absolute sample timeline.
    let frame = i32::try_from(frame).unwrap();
    let mut prior = (-1, INITIAL_COORDINATE);
    for &(end, value) in knots {
        let end = i32::try_from(end).unwrap();
        if frame == end {
            return value;
        }
        if frame < end {
            let fraction = f64::from(frame - prior.0) / f64::from(end - prior.0);
            return prior.1 + fraction * (value - prior.1);
        }
        prior = (end, value);
    }
    prior.1
}

fn host_points(block: Range<usize>, knots: &[(usize, f64)]) -> Vec<(i32, f64)> {
    let offset = |frame| i32::try_from(frame - block.start).unwrap();
    let mut points: Vec<_> = knots
        .iter()
        .filter(|(frame, _)| block.contains(frame))
        .map(|&(frame, value)| (offset(frame), value))
        .collect();
    // Host supplies a final sample when the next segment endpoint is beyond
    // this block, not a lookahead point or a manufactured offset-zero point.
    let end = block.end - 1;
    if end < knots.last().unwrap().0 && points.last().is_none_or(|point| point.0 != offset(end)) {
        points.push((offset(end), at(end, knots)));
    }
    points
}

fn check_trajectory(knots: &[(usize, f64)], expected_gain: impl Fn(usize) -> f64, tolerance: f64) {
    let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let dry = dry_stereo();
    for partitions in PARTITIONS {
        let mut probe = activate(&bound, true);
        let mut audio = dry;
        let mut start = 0;
        for &frames in partitions {
            let block = start..start + frames;
            let queue = ComWrapper::new(Queue::new(host_points(block.clone(), knots)));
            probe
                .process(
                    ProcessMode::Offline,
                    queues(&queue).unwrap(),
                    audio.each_mut().map(|c| &mut c[block.clone()]),
                    None,
                )
                .unwrap();
            for channel in 0..2 {
                for frame in block.clone() {
                    let want = expected_gain(frame) * dry[channel][frame];
                    let actual = audio[channel][frame];
                    if tolerance == 0.0 {
                        assert_eq!(
                            actual.to_bits(),
                            want.to_bits(),
                            "{partitions:?}, channel {channel}, sample {frame}"
                        );
                    } else {
                        assert!(
                            (actual - want).abs() <= tolerance,
                            "{partitions:?}, channel {channel}, sample {frame}: {actual} != {want}"
                        );
                    }
                }
            }
            start = block.end;
        }
        let &(end, endpoint) = knots.last().unwrap();
        let trim = probe
            .runtime
            .parameters()
            .float_parameter("trim")
            .unwrap()
            .index();
        assert_eq!(
            probe
                .runtime
                .parameters()
                .normalized_coordinate(trim)
                .unwrap()
                .unwrap()
                .to_bits(),
            endpoint.to_bits()
        );
        let state = probe.runtime.encode_state(limits()).unwrap();
        assert_eq!(state, preset(&bound, expected_gain(end)));
        probe.runtime.deactivate().unwrap();

        let mut recalled = bound.instantiate();
        recalled
            .apply_state_bytes(&bound, &state, limits())
            .unwrap();
        assert_eq!(recalled.encode_state(limits()).unwrap(), state);
    }
}

#[test]
fn shared_trim_matches_the_plain_and_offline_reference_bit_for_bit() {
    check_trajectory(
        &[(RAMP_END, trim_reference::coordinate(RAMP_END))],
        gain,
        0.0,
    );
}

#[test]
fn multiple_slopes_adjacent_jump_carried_anchor_and_empty_hold() {
    let knots = [(2, 0.7), (5, 0.3), (6, 0.8), (10, 0.2)];
    // Different partition/local interpolation order can round differently.
    check_trajectory(
        &knots,
        |frame| {
            let v = at(frame, &knots);
            v * v
        },
        8.0 * f64::EPSILON,
    );
}

#[test]
fn active_replacement_preserves_plain_bits_without_callback_heap_traffic() {
    let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let mut probe = activate(&bound, true);
    let mut preset = bound.instantiate();
    preset
        .parameters_mut()
        .set(
            "trim",
            chassis_runtime::parameters::ParameterValue::Float(0.3),
        )
        .unwrap();
    let controls = probe.controls;
    let publication = controls::Publication::default();
    publication.replace(controls.read(preset.parameters()));
    COUNTS.set(Some((0, 0)));
    let (start, pending) = publication.begin();
    controls.apply(&mut probe.runtime, start);
    let anchor = probe
        .runtime
        .parameters()
        .normalized_value(controls.level)
        .unwrap();
    publication.finish(start, controls.read(probe.runtime.parameters()));
    let counts = COUNTS.replace(None);
    assert!(pending);
    assert_eq!(counts, Some((0, 0)));
    assert_eq!(anchor.to_bits(), 0.3_f64.sqrt().to_bits());
    assert_eq!(publication.latest().level().to_bits(), 0.3_f64.to_bits());
    probe.runtime.deactivate().unwrap();
}

#[test]
fn maximum_point_budget_includes_the_synthesized_anchor_without_heap_traffic() {
    let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let mut probe = activate(&bound, true);
    let points = (1..MAX_FRAMES)
        .map(|i| {
            (
                i32::try_from(i).unwrap(),
                trim_reference::coordinate(usize::try_from(i).unwrap()),
            )
        })
        .collect();
    let queue = ComWrapper::new(Queue::new(points));
    let bypass = ComWrapper::new(Queue {
        id: BYPASS_ID,
        ..Queue::new(
            (0..MAX_FRAMES)
                .map(|i| (i32::try_from(i).unwrap(), f64::from(i % 2)))
                .collect(),
        )
    });
    let mut borrowed = queues(&queue).unwrap();
    borrowed.insert(borrow(&bypass), BINDINGS).unwrap();
    let mut samples = [[1.0; MAX_FRAMES as usize]; 2];
    COUNTS.set(Some((0, 0)));
    let result = probe.process(
        ProcessMode::Offline,
        borrowed,
        samples.each_mut().map(|c| &mut c[..]),
        None,
    );
    let counts = COUNTS.replace(None);
    result.unwrap();
    assert_eq!(counts, Some((0, 0)));
    assert_eq!(queue.reads.get(), MAX_FRAMES as usize - 1);
    assert_eq!(bypass.reads.get(), MAX_FRAMES as usize);
    let expected = std::array::from_fn(|frame| {
        if frame % 2 == 0 {
            gain(frame).to_bits()
        } else {
            1f64.to_bits()
        }
    });
    assert_eq!(
        samples.map(|channel| channel.map(f64::to_bits)),
        [expected; 2]
    );
    probe.runtime.deactivate().unwrap();
}

#[test]
fn malformed_and_unseeded_queues_are_rejected_before_dsp() {
    let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let mut probe = activate(&bound, false);
    let initial = probe.runtime.encode_state(limits()).unwrap();
    let mut audio = [[1.0_f64; 4], [-0.5; 4]];
    let input = audio.map(|channel| channel.map(f64::to_bits));
    let cases = [
        (Queue::new(vec![(2, 0.5)]), Error::MissingAnchor, 1),
        (
            Queue {
                count: Some(-1),
                ..Queue::new(vec![])
            },
            Error::PointCount,
            0,
        ),
        (
            Queue {
                count: Some(5),
                ..Queue::new(vec![])
            },
            Error::PointCount,
            0,
        ),
        (
            Queue {
                id: BYPASS_ID + 1,
                ..Queue::new(vec![])
            },
            Error::WrongParameter,
            0,
        ),
        (
            Queue {
                reject_read: true,
                ..Queue::new(vec![(0, 0.5)])
            },
            Error::PointRead,
            1,
        ),
        (Queue::new(vec![(-1, 0.5)]), Error::InvalidPoint, 1),
        (Queue::new(vec![(0, 0.5), (0, 0.7)]), Error::InvalidPoint, 2),
        (Queue::new(vec![(0, 0.5), (4, 0.7)]), Error::InvalidPoint, 2),
        (
            Queue::new(vec![(0, 0.5), (1, f64::NAN)]),
            Error::InvalidPoint,
            2,
        ),
    ];
    for (queue, error, reads) in cases {
        let queue = ComWrapper::new(queue);
        assert_eq!(
            queues(&queue).and_then(|input| probe.process(
                ProcessMode::Offline,
                input,
                audio.each_mut().map(|c| &mut c[..]),
                None,
            )),
            Err(error)
        );
        assert_eq!(queue.reads.get(), reads);
        assert_eq!(audio.map(|channel| channel.map(f64::to_bits)), input);
        assert_eq!(probe.runtime.encode_state(limits()).unwrap(), initial);
    }
    // An explicit offset-zero source value can reseed after a CHSS load.
    let queue = ComWrapper::new(Queue::new(vec![(0, 0.5)]));
    probe
        .process(
            ProcessMode::Offline,
            queues(&queue).unwrap(),
            audio.each_mut().map(|c| &mut c[..]),
            None,
        )
        .unwrap();
    assert_eq!(
        audio.map(|c| c.map(f64::to_bits)),
        [[0.25_f64.to_bits(); 4], [(-0.125_f64).to_bits(); 4]]
    );
    probe.runtime.deactivate().unwrap();
}

#[derive(Clone)]
enum Fault {
    Return,
    Panic(Arc<AtomicUsize>),
}

struct PanicWitness(Arc<AtomicUsize>);

impl Drop for PanicWitness {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

struct FailSecond(ConformanceEffect, Fault);
struct FailProcessor {
    effect: ConformanceProcessor,
    first: bool,
    fault: Option<Fault>,
}

impl Component for FailSecond {
    type Processor = FailProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        self.0.schema()
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        state: &[StateEntry],
    ) -> Result<FailProcessor, Infallible> {
        Ok(FailProcessor {
            effect: self.0.activate(config, parameters, state)?,
            first: true,
            fault: Some(self.1.clone()),
        })
    }
}

impl Processor for FailProcessor {}
impl Process<f64> for FailProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        self.effect.process(block)?;
        if std::mem::take(&mut self.first) {
            return Ok(());
        }
        match self
            .fault
            .take()
            .expect("runtime must not re-enter a failed activation")
        {
            Fault::Return => Err(ProcessError::Message("injected DSP failure")),
            Fault::Panic(drops) => std::panic::panic_any(PanicWitness(drops)),
        }
    }
}

#[test]
fn dsp_failure_reaches_the_caller_without_committing_the_failed_queue() {
    let bound = BoundComponent::new(FailSecond(ConformanceEffect::new(1), Fault::Return)).unwrap();
    let mut probe = activate(&bound, true);
    let mut audio = [[1.0; 4]; 2];
    let first = ComWrapper::new(Queue::new(vec![(3, 0.5)]));
    probe
        .process(
            ProcessMode::Offline,
            queues(&first).unwrap(),
            audio.each_mut().map(|c| &mut c[..]),
            None,
        )
        .unwrap();
    let committed = probe.runtime.encode_state(limits()).unwrap();
    let second = ComWrapper::new(Queue::new(vec![(3, 0.75)]));
    assert_eq!(
        probe.process(
            ProcessMode::Offline,
            queues(&second).unwrap(),
            audio.each_mut().map(|c| &mut c[..]),
            None,
        ),
        Err(Error::Runtime(InstanceProcessError::Processor(
            ProcessError::Message("injected DSP failure")
        )))
    );
    assert_eq!(probe.runtime.encode_state(limits()).unwrap(), committed);
    let trim = probe
        .runtime
        .parameters()
        .float_parameter("trim")
        .unwrap()
        .index();
    assert_eq!(
        probe
            .runtime
            .parameters()
            .normalized_coordinate(trim)
            .unwrap()
            .map(f64::to_bits),
        Some(0.5_f64.to_bits())
    );
    assert_eq!(
        probe.process(
            ProcessMode::Offline,
            Queues::default(),
            audio.each_mut().map(|c| &mut c[..]),
            None,
        ),
        Err(Error::Runtime(InstanceProcessError::ActivationFailed))
    );
    probe.runtime.deactivate().unwrap();
}
