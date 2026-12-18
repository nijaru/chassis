//! Parallel merge replacement with an off-thread, latency-changing edit.

use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::sync_channel,
    },
    thread,
    time::Duration,
};

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    composition::parallel::{
        StereoMergeAudio, StereoMergeError, StereoMergePlan, StereoMergeReturn,
    },
    parameters::ParameterValue,
    runtime::{BoundComponent, LatencySamples, TailLength},
};

use super::chain::{Delay, DelayedGain};
use super::*;

const BLOCK: usize = FRAMES as usize;
const WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Destruction {
    control: AtomicUsize,
    elsewhere: AtomicUsize,
}

struct TrackedDelay<'a> {
    latency: usize,
    destruction: &'a Destruction,
    control: thread::ThreadId,
}

struct TrackedDelayedGain<'a> {
    inner: DelayedGain,
    destruction: &'a Destruction,
    control: thread::ThreadId,
}

impl<'a> Component for TrackedDelay<'a> {
    type Processor = TrackedDelayedGain<'a>;
    type ActivationError = &'static str;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        Delay(self.latency).schema()
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        state: &[StateEntry],
    ) -> Result<Self::Processor, Self::ActivationError> {
        Delay(self.latency)
            .activate(config, parameters, state)
            .map(|inner| TrackedDelayedGain {
                inner,
                destruction: self.destruction,
                control: self.control,
            })
    }
}

impl Processor for TrackedDelayedGain<'_> {
    fn latency(&self) -> LatencySamples {
        self.inner.latency()
    }

    fn tail(&self) -> TailLength {
        self.inner.tail()
    }

    fn reset(&mut self) {
        self.inner.reset();
    }
}

impl Process<f64> for TrackedDelayedGain<'_> {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        self.inner.process(block)
    }
}

impl Drop for TrackedDelayedGain<'_> {
    fn drop(&mut self) {
        let count = if thread::current().id() == self.control {
            &self.destruction.control
        } else {
            &self.destruction.elsewhere
        };
        count.fetch_add(1, Ordering::Relaxed);
    }
}

fn prepare(
    revision: u64,
    latency: usize,
    initial_trim: f64,
    destruction: &Destruction,
    control: thread::ThreadId,
) -> Box<StereoMergePlan<TrackedDelayedGain<'_>, f64>> {
    let effect = BoundComponent::new(TrackedDelay {
        latency,
        destruction,
        control,
    })
    .unwrap();
    let mut wet = effect.instantiate();
    wet.parameters_mut()
        .set("trim", ParameterValue::Float(initial_trim))
        .unwrap();
    wet.activate(
        &effect,
        ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 1).unwrap(),
        DEFAULT_EFFECT_CONFIGURATION,
    )
    .unwrap();
    StereoMergePlan::new(revision, wet).unwrap()
}

#[test]
fn merge_rejects_an_active_sidechain_runtime() {
    let (linked, _) = active();
    assert!(matches!(
        StereoMergePlan::<LinkedProcessor, f64>::new(9, linked),
        Err(StereoMergeError::NotStereo)
    ));
}

#[test]
#[allow(clippy::too_many_lines)]
fn late_plan_keeps_old_alignment_then_both_branches_change_together() {
    let destruction = Destruction::default();
    let control = thread::current().id();
    let initial = prepare(0, 1, 0.5, &destruction, control);
    let (mut merge, mut publisher) = StereoMergeAudio::connect(initial).unwrap();
    let trim = BoundComponent::new(TrackedDelay {
        latency: 1,
        destruction: &destruction,
        control,
    })
    .unwrap()
    .schema()
    .parameter_index("trim")
    .unwrap();
    let (step, next_block) = sync_channel(1);
    let (result, output) = sync_channel(1);
    let (unblock, finish_late) = sync_channel(1);

    // Binary fractions and two distinct channels give a bit-exact oracle.
    let left: [f64; 4 * BLOCK] =
        std::array::from_fn(|n| f64::from(u32::try_from(n + 1).unwrap()) / 32.0);
    let right = left.map(|value| -value);
    let timed = [(3, 0.25), (5, 0.75), (2, 0.125), (4, 0.625)];
    thread::scope(|scope| {
        let witness = &destruction;
        let late_ticket = publisher.begin_preparation().unwrap();
        let late = scope.spawn(move || {
            finish_late.recv_timeout(WAIT).unwrap();
            prepare(late_ticket.revision(), 3, 0.75, witness, control)
        });
        let audio = scope.spawn(move || {
            for (block, (offset, value)) in timed.into_iter().enumerate() {
                next_block.recv_timeout(WAIT).unwrap();
                let range = block * BLOCK..(block + 1) * BLOCK;
                let mut mixed: [[f64; BLOCK]; 2] = [
                    left[range.clone()].try_into().unwrap(),
                    right[range].try_into().unwrap(),
                ];
                let event = [ParameterEvent::set(
                    offset,
                    trim,
                    ParameterEventValue::Float(value),
                )];
                let context = ProcessContext::new(
                    ProcessMode::Realtime,
                    &TransportSnapshot::UNKNOWN,
                    ParameterEvents::new(&event, FRAMES, 1).unwrap(),
                );
                let heap = HeapProbe::start();
                // Both branches and compensation belong to one plan, so the
                // callback cannot observe new latency with old compensation.
                merge.process(FRAMES, context, &mut mixed).unwrap();
                heap.assert_empty();
                result.send((merge.revision(), mixed)).unwrap();
            }
            merge // The audio thread must not reclaim plan storage.
        });
        let check_block = |block: usize, revision, latency, first_frame: usize| {
            step.send(()).unwrap();
            let (applied, samples) = output.recv_timeout(WAIT).unwrap();
            assert_eq!(applied, revision);
            for (rendered, source) in samples.into_iter().zip([left, right]) {
                let expected = std::array::from_fn(|frame| {
                    let n = block * BLOCK + frame;
                    let Some(input) = n.checked_sub(latency).filter(|&input| input >= first_frame)
                    else {
                        return 0.0;
                    };
                    let gain = match input {
                        0..=2 => 0.5,
                        3..=12 => 0.25,
                        13..=17 => 0.75,
                        18..=27 => 0.125,
                        _ => 0.625,
                    };
                    source[input] * (1.0 + gain)
                });
                assert_samples(rendered, expected);
            }
        };
        check_block(0, 0, 1, 0);
        check_block(1, 0, 1, 0); // Editing while the first preparation is blocked.
        assert!(publisher.take_return().is_none());
        let latest_ticket = publisher.begin_preparation().unwrap();
        let latest = prepare(latest_ticket.revision(), 2, 0.75, &destruction, control);
        let latest_revision = latest.revision();
        publisher.try_publish(latest_ticket, latest).unwrap();
        check_block(2, latest_revision, 2, 2 * BLOCK);
        unblock.send(()).unwrap();
        let stale = late.join().unwrap();
        let rejected = publisher.try_publish(late_ticket, stale).unwrap_err();
        assert_eq!(rejected.reason, StereoMergeError::Stale);
        assert!(rejected.plan.revision() < latest_revision);
        drop(rejected.plan); // Caller rejects a result superseded while its worker ran.
        assert_eq!(destruction.control.load(Ordering::Relaxed), 1);
        let Some(StereoMergeReturn::Retired(previous)) = publisher.take_return() else {
            panic!("replacement must return the displaced plan");
        };
        assert_eq!(previous.revision(), 0);
        drop(previous);
        assert_eq!(destruction.control.load(Ordering::Relaxed), 2);
        check_block(3, latest_revision, 2, 2 * BLOCK);
        drop(audio.join().unwrap());
    });
    assert_eq!(destruction.control.load(Ordering::Relaxed), 3);
    assert_eq!(destruction.elsewhere.load(Ordering::Relaxed), 0);
}
