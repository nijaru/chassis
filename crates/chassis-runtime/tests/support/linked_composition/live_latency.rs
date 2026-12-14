//! Caller-owned parallel merge with an off-thread, latency-changing edit.

use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::sync_channel,
    },
    thread,
    time::Duration,
};

use chassis_runtime::runtime::{BoundComponent, TailLength};
use chassis_runtime::{audio::DEFAULT_EFFECT_CONFIGURATION, runtime::LatencySamples};

use super::*;

const BLOCK: usize = FRAMES as usize;
const WAIT: Duration = Duration::from_secs(10);

// This fixture accepts only nonzero delays and resets both branch histories at
// the swap. It tests alignment, not a seamless transition between old and new.
struct DelayLines([Vec<f64>; 2], usize);

impl DelayLines {
    fn new(samples: usize) -> Self {
        Self([vec![0.0; samples], vec![0.0; samples]], 0)
    }

    fn delay(&mut self, channel: usize, samples: &mut [f64]) {
        let line = &mut self.0[channel];
        for (frame, sample) in samples.iter_mut().enumerate() {
            let index = (self.1 + frame) % line.len();
            std::mem::swap(sample, &mut line[index]);
        }
    }

    fn advance(&mut self, frames: usize) {
        self.1 = (self.1 + frames) % self.0[0].len();
    }
}

struct Delay(usize);

impl Component for Delay {
    type Processor = DelayLines;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect(vec![])
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        _: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<DelayLines, Infallible> {
        Ok(DelayLines::new(self.0))
    }
}

impl Processor for DelayLines {
    fn tail(&self) -> TailLength {
        TailLength::FiniteSamples(u64::from(self.latency().get()))
    }

    fn latency(&self) -> LatencySamples {
        LatencySamples::new(u32::try_from(self.0[0].len()).unwrap())
    }
}

impl Process<f64> for DelayLines {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        block.for_each_channel(|mut channel| {
            let output = channel.output_endpoint().unwrap().channel() as usize;
            self.delay(output, channel.copy_input_to_output().unwrap());
        });
        self.advance(block.frame_count() as usize);
        Ok(())
    }
}

#[derive(Default)]
struct Destruction {
    control: AtomicUsize,
    elsewhere: AtomicUsize,
}

struct MergePlan<'a> {
    revision: usize,
    wet: InstanceRuntime<DelayLines>,
    endpoints: [(InputEndpoint, OutputEndpoint); 2],
    dry: DelayLines,
    destruction: &'a Destruction,
    control: thread::ThreadId,
}

impl<'a> MergePlan<'a> {
    fn prepare(
        revision: usize,
        latency: usize,
        destruction: &'a Destruction,
        control: thread::ThreadId,
    ) -> Box<Self> {
        let effect = BoundComponent::new(Delay(latency)).unwrap();
        let mut wet = effect.instantiate();
        wet.activate(
            &effect,
            ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 0).unwrap(),
            DEFAULT_EFFECT_CONFIGURATION,
        )
        .unwrap();
        let input = wet.schema().audio_port_index(&MAIN_INPUT).unwrap();
        let output = wet.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
        let endpoints = [0, 1].map(|index| {
            (
                InputEndpoint::new(input, index),
                OutputEndpoint::new(output, index),
            )
        });
        let dry = DelayLines::new(wet.active_latency().unwrap().get() as usize);
        Box::new(Self {
            revision,
            wet,
            endpoints,
            dry,
            destruction,
            control,
        })
    }

    fn mix(&mut self, mut dry: [[f64; BLOCK]; 2], mut wet: [[f64; BLOCK]; 2]) -> [[f64; BLOCK]; 2] {
        let [left, right] = &mut wet;
        let mut channels = [(0, left), (1, right)].map(|(index, samples)| {
            let (input, output) = self.endpoints[index];
            ChannelBuffer::in_place(input, output, samples, FRAMES).unwrap()
        });
        self.wet
            .process(
                FRAMES,
                ProcessContext::new(
                    ProcessMode::Realtime,
                    &TransportSnapshot::UNKNOWN,
                    ParameterEvents::new(&[], FRAMES, 0).unwrap(),
                ),
                &mut channels,
            )
            .unwrap();
        for (index, (dry, wet)) in dry.iter_mut().zip(wet).enumerate() {
            self.dry.delay(index, dry);
            for (sample, wet) in dry.iter_mut().zip(wet) {
                *sample += wet;
            }
        }
        self.dry.advance(BLOCK);
        dry
    }
}

impl Drop for MergePlan<'_> {
    fn drop(&mut self) {
        let count = if thread::current().id() == self.control {
            &self.destruction.control
        } else {
            &self.destruction.elsewhere
        };
        count.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn late_plan_keeps_old_alignment_then_both_branches_change_together() {
    let destruction = Destruction::default();
    let control = thread::current().id();
    let initial = MergePlan::prepare(0, 1, &destruction, control);
    let (mut publish, mut ready) = rtrb::RingBuffer::<Box<MergePlan<'_>>>::new(1);
    let (mut retire, mut retired) = rtrb::RingBuffer::new(1);
    let (step, next_block) = sync_channel(1);
    let (result, output) = sync_channel(1);
    let (unblock, finish_late) = sync_channel(1);
    let (mut gain, ports) = active();

    // Binary fractions and two distinct channels give a bit-exact oracle.
    let left: [f64; 4 * BLOCK] =
        std::array::from_fn(|n| f64::from(u32::try_from(n + 1).unwrap()) / 32.0);
    let right = left.map(|value| -value);
    let timed = [(3, 0.25), (5, 0.75), (2, 0.125), (4, 0.625)];
    thread::scope(|scope| {
        let witness = &destruction;
        let late = scope.spawn(move || {
            finish_late.recv_timeout(WAIT).unwrap();
            MergePlan::prepare(1, 3, witness, control)
        });
        let audio = scope.spawn(move || {
            let mut plan = initial;
            let trim = gain.parameters().float_parameter("trim").unwrap().index();
            for (block, (offset, value)) in timed.into_iter().enumerate() {
                next_block.recv_timeout(WAIT).unwrap();
                let range = block * BLOCK..(block + 1) * BLOCK;
                let dry: [[f64; BLOCK]; 2] = [
                    left[range.clone()].try_into().unwrap(),
                    right[range].try_into().unwrap(),
                ];
                let mut wet = [[0.0; BLOCK]; 2];
                let silence = [0.0; BLOCK];
                let heap = HeapProbe::start();
                // Only control submits a current plan, and it needs the single
                // returned credit before submitting again. Both branches are
                // part of the same plan, so the callback can't see mixed latency.
                if let Ok(replacement) = ready.pop() {
                    assert!(
                        retire
                            .push(std::mem::replace(&mut plan, replacement))
                            .is_ok()
                    );
                }
                let [left_out, right_out] = &mut wet;
                render(
                    &mut gain,
                    ports,
                    [&dry[0], &dry[1], &silence, &silence],
                    [left_out, right_out],
                    &[ParameterEvent::set(
                        offset,
                        trim,
                        ParameterEventValue::Float(value),
                    )],
                );
                let mixed = plan.mix(dry, wet);
                heap.assert_empty();
                result.send((plan.revision, mixed)).unwrap();
            }
            (gain, plan, ready, retire) // The audio thread must not reclaim their storage.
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
        assert!(retired.pop().is_err());
        let latest = MergePlan::prepare(2, 2, &destruction, control);
        let latest_revision = latest.revision;
        assert!(publish.push(latest).is_ok());
        check_block(2, 2, 2, 2 * BLOCK);
        unblock.send(()).unwrap();
        let stale = late.join().unwrap();
        assert!(stale.revision < latest_revision);
        drop(stale); // Caller rejects a result superseded while its worker ran.
        assert_eq!(destruction.control.load(Ordering::Relaxed), 1);
        let previous = retired.pop().unwrap();
        assert_eq!(previous.revision, 0);
        drop(previous);
        check_block(3, 2, 2, 2 * BLOCK);
        drop(audio.join().unwrap());
    });
    assert_eq!(destruction.control.load(Ordering::Relaxed), 3);
    assert_eq!(destruction.elsewhere.load(Ordering::Relaxed), 0);
}
