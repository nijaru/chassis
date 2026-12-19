//! Parallel merge replacement with an off-thread, latency-changing edit.

use std::{
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    composition::parallel::{StereoMergeError, StereoMergePlan},
    parameters::ParameterValue,
    runtime::{BoundComponent, LatencySamples, TailLength},
};

use super::chain::{Delay, DelayedGain};
use super::*;

const BLOCK: usize = FRAMES as usize;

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
    request: bool,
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
                request: false,
                destruction: self.destruction,
                control: self.control,
            })
    }
}

impl Processor for TrackedDelayedGain<'_> {
    fn restart_requested(&self) -> bool {
        self.request
    }

    fn latency(&self) -> LatencySamples {
        self.inner.latency()
    }

    fn tail(&self) -> TailLength {
        self.inner.tail()
    }

    fn reset(&mut self) {
        self.request = false;
        self.inner.reset();
    }
}

impl Process<f64> for TrackedDelayedGain<'_> {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        self.inner.process(block)?;
        self.request = block.frame_count() == 2;
        Ok(())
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

// A fixed-latency effect can own a prepared plan directly. No render loop,
// external stage borrows or live replacement endpoints are needed.
struct Embedded<'a>(&'a Destruction);
struct EmbeddedProcessor<'a>(Box<StereoMergePlan<TrackedDelayedGain<'a>, f64>>);

impl<'a> Component for Embedded<'a> {
    type Processor = EmbeddedProcessor<'a>;
    type ActivationError = &'static str;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect_with_state(
            ComponentId::new("test.embedded-merge").unwrap(),
            StateSchemaVersion::new(1),
            vec![],
        )
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        _: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<Self::Processor, Self::ActivationError> {
        if config.process().max_frames().get() > FRAMES
            || config.process().sample_rate().to_bits() != 48_000_f64.to_bits()
        {
            return Err("unsupported fixture configuration");
        }
        Ok(EmbeddedProcessor(prepare(
            0,
            3,
            0.5,
            self.0,
            thread::current().id(),
        )))
    }
}

impl Processor for EmbeddedProcessor<'_> {
    fn restart_requested(&self) -> bool {
        self.0.restart_requested()
    }

    fn reset(&mut self) {
        self.0.reset().expect("outer activation owns a live plan");
    }

    fn latency(&self) -> LatencySamples {
        self.0.latency()
    }
    fn tail(&self) -> TailLength {
        self.0.tail().expect("embedded activation owns a live plan")
    }
}

impl Process<f64> for EmbeddedProcessor<'_> {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let frames = block.frame_count();
        let mut scratch = [[0.0; BLOCK]; 2];
        let mut audio = scratch
            .each_mut()
            .map(|channel| &mut channel[..frames as usize]);
        block.for_each_channel(|channel| {
            if let Some(input) = channel.input_endpoint() {
                audio[input.channel() as usize].copy_from_slice(channel.input().unwrap());
            }
        });
        self.0
            .process(frames, block.context(), &mut audio)
            .map_err(|_| ProcessError::Message("embedded merge failed"))?;
        block.for_each_channel(|mut channel| {
            if let Some(output) = channel.output_endpoint() {
                channel
                    .output_mut()
                    .unwrap()
                    .copy_from_slice(audio[output.channel() as usize]);
            }
        });
        Ok(())
    }
}

#[test]
fn embedded_plan_reports_and_processes_through_an_outer_activation() {
    let destruction = Destruction::default();
    let component = BoundComponent::new(Embedded(&destruction)).unwrap();
    let mut outer = component.instantiate();
    let config = ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 0).unwrap();
    outer
        .activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    assert_eq!(outer.active_latency(), Some(LatencySamples::new(3)));
    let probe = HeapProbe::start();
    assert!(!outer.restart_requested());
    let context = |frames| {
        ProcessContext::new(
            ProcessMode::Realtime,
            &TransportSnapshot::UNKNOWN,
            ParameterEvents::empty_for_block(frames),
        )
    };
    outer
        .process_stereo_in_place(context(2), &mut [[1., 0.], [0., -1.]])
        .unwrap();
    assert!(outer.restart_requested());
    outer.reset().unwrap();
    assert!(outer.restart_requested());
    let mut silence = [[0.; 3]; 2];
    outer
        .process_stereo_in_place(context(3), &mut silence)
        .unwrap();
    probe.assert_empty();
    assert!(outer.restart_requested());
    assert_eq!(silence, [[0.; 3]; 2]);
    assert_eq!(outer.active_latency(), Some(LatencySamples::new(3)));
    let mut samples = [[1.0, 0., 0., 0., 0.], [0., -1., 0., 0., 0.]];
    for range in [0..2, 2..5] {
        let probe = HeapProbe::start();
        let context = context(u32::try_from(range.len()).unwrap());
        outer
            .process_stereo_in_place(
                context,
                &mut samples.each_mut().map(|c| &mut c[range.clone()]),
            )
            .unwrap();
        assert_eq!(outer.active_tail(), Some(TailLength::FiniteSamples(3)));
        probe.assert_empty();
    }
    assert_eq!(samples, [[0., 0., 0., 1.5, 0.], [0., 0., 0., 0., -1.5]]);
    assert_eq!(destruction.control.load(Ordering::Relaxed), 0);
    outer.deactivate().unwrap();
    assert!(!outer.restart_requested());
    assert_eq!(destruction.control.load(Ordering::Relaxed), 1);
    assert_eq!(destruction.elsewhere.load(Ordering::Relaxed), 0);
}

#[test]
fn merge_rejects_an_active_sidechain_runtime() {
    let (linked, _) = active();
    assert!(matches!(
        StereoMergePlan::<LinkedProcessor, f64>::new(9, linked),
        Err(StereoMergeError::NotStereo)
    ));
}

#[cfg(feature = "shared-preparation")]
#[test]
#[allow(clippy::too_many_lines)]
fn late_plan_keeps_old_alignment_then_both_branches_change_together() {
    use chassis_runtime::{composition::parallel::StereoMergeAudio, prepared::PreparedReturn};
    use std::{sync::mpsc::sync_channel, time::Duration};
    const WAIT: Duration = Duration::from_secs(10);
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
        let Some(PreparedReturn::Retired(previous)) = publisher.take_return() else {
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
