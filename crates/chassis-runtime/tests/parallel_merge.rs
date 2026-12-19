//! Public stereo merge publication, rejection and dry-compensation checks.

#[cfg(feature = "shared-preparation")]
use chassis_runtime::{composition::parallel::StereoMergeAudio, prepared::PreparedReturn};

#[path = "../../test-support/heap.rs"]
mod heap;
#[path = "../examples/support/stereo.rs"]
mod stereo;

use std::{convert::Infallible, num::NonZeroU32};

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents},
    buffer::ChannelBuffer,
    composition::parallel::{StereoMergeError, StereoMergePlan},
    parameters::{
        FloatParameter, ParameterDescriptor, ParameterIndex, ParameterStore, ParameterValue,
    },
    process::{ActivationConfig, ProcessBlock, ProcessConfig, ProcessContext, ProcessMode},
    runtime::{
        BoundComponent, Component, InstanceLifecycleError, LatencySamples, Process, ProcessError,
        Processor, TailLength,
    },
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::StateEntry,
    transport::TransportSnapshot,
};

struct Gain {
    latency: u32,
}

struct GainProcessor {
    gain: FloatParameter,
    latency: LatencySamples,
    tail: TailLength,
}

impl Component for Gain {
    type Processor = GainProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect_with_state(
            ComponentId::new("test.parallel-gain").unwrap(),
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
            latency: LatencySamples::new(self.latency),
            tail: TailLength::ZERO,
        })
    }
}

impl Processor for GainProcessor {
    fn restart_requested(&self) -> bool {
        self.tail == TailLength::Infinite
    }

    fn latency(&self) -> LatencySamples {
        self.latency
    }

    fn tail(&self) -> TailLength {
        self.tail
    }

    fn reset(&mut self) {
        self.tail = TailLength::ZERO;
    }
}

impl Process<f64> for GainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let gain = self.gain.cursor(block)?;
        block.try_for_each_channel(|mut channel| {
            let mut gain = gain.clone();
            channel.try_map_samples(|frame, sample| {
                let value = gain.value_at(frame)?;
                // Synthetic bounds distinguish completed control values from queued edits.
                self.tail = if value < 0.5 {
                    TailLength::Infinite
                } else if value > 0.5 {
                    TailLength::FiniteSamples(7)
                } else {
                    TailLength::ZERO
                };
                Ok(sample * value)
            })
        })
    }
}

fn config(maximum: u32) -> ProcessConfig {
    ProcessConfig::new(48_000.0, None, NonZeroU32::new(maximum).unwrap(), 1).unwrap()
}

fn prepare(
    revision: u64,
    latency: u32,
    gain: f64,
    maximum: u32,
) -> Box<StereoMergePlan<GainProcessor, f64>> {
    let component = BoundComponent::new(Gain { latency }).unwrap();
    let mut wet = component.instantiate();
    wet.parameters_mut()
        .set("gain", ParameterValue::Float(gain))
        .unwrap();
    wet.activate(&component, config(maximum), DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    StereoMergePlan::new(revision, wet).unwrap()
}

fn context(frames: u32, events: &[ParameterEvent]) -> ProcessContext<'_> {
    ProcessContext::new(
        ProcessMode::Offline,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::new(events, frames, 1).unwrap(),
    )
}

fn assert_bits<const N: usize>(actual: [[f64; N]; 2], expected: [[f64; N]; 2]) {
    assert_eq!(
        actual.map(|channel| channel.map(f64::to_bits)),
        expected.map(|channel| channel.map(f64::to_bits))
    );
}

#[test]
fn zero_latency_reset_preserves_completed_controls_and_plan_identity() {
    let mut plan = prepare(17, 0, 1.0, 8);
    let change = [ParameterEvent::set(
        0,
        ParameterIndex::new(0),
        ParameterEventValue::Float(0.25),
    )];
    let probe = heap::HeapProbe::start();
    plan.process(1, context(1, &change), &mut [[0.; 1]; 2])
        .unwrap();
    assert_eq!(plan.tail(), Ok(TailLength::Infinite));
    assert!(plan.restart_requested());
    plan.reset().unwrap();
    assert!(plan.restart_requested());
    assert_eq!(plan.tail(), Ok(TailLength::ZERO));
    assert_eq!(plan.revision(), 17);
    assert_eq!(plan.latency(), LatencySamples::ZERO);
    let mut audio = [[1.], [-1.]];
    plan.process(1, context(1, &[]), &mut audio).unwrap();
    probe.assert_empty();
    assert_bits(audio, [[1.25], [-1.25]]);
}

#[cfg(feature = "shared-preparation")]
#[test]
fn incompatible_and_stale_publications_preserve_the_live_plan() {
    let (mut merge, mut publisher) = StereoMergeAudio::connect(prepare(0, 0, 0.5, 8)).unwrap();
    let mut audio = [[1.0; 4]; 2];
    merge.process(4, context(4, &[]), &mut audio).unwrap();
    assert_bits(audio, [[1.5; 4]; 2]);

    let first = publisher.begin_preparation().unwrap();
    let incompatible = prepare(first.revision(), 0, 0.25, 4);
    let rejected = publisher.try_publish(first, incompatible).unwrap_err();
    assert_eq!(rejected.reason, StereoMergeError::Incompatible);
    assert_eq!(rejected.plan.revision(), first.revision());
    drop(rejected.plan);
    assert_eq!(merge.revision(), 0);

    let compatible = prepare(first.revision(), 0, 0.25, 8);
    publisher.try_publish(first, compatible).unwrap();
    let second = prepare(first.revision(), 0, 0.9, 8);
    let busy = publisher.try_publish(first, second).unwrap_err();
    assert_eq!(busy.reason, StereoMergeError::Busy);
    drop(busy.plan);

    let mut audio = [[1.0; 4]; 2];
    merge.process(4, context(4, &[]), &mut audio).unwrap();
    assert_eq!(merge.revision(), first.revision());
    assert_bits(audio, [[1.25; 4]; 2]);
    let Some(PreparedReturn::Retired(previous)) = publisher.take_return() else {
        panic!("adoption must return the displaced plan");
    };
    assert_eq!(previous.revision(), 0);
    drop(previous);

    let stale_ticket = publisher.begin_preparation().unwrap();
    let current_ticket = publisher.begin_preparation().unwrap();
    let stale = prepare(stale_ticket.revision(), 0, 0.4, 8);
    let rejected = publisher.try_publish(stale_ticket, stale).unwrap_err();
    assert_eq!(rejected.reason, StereoMergeError::Stale);
    drop(rejected.plan);
    assert_eq!(merge.revision(), first.revision());

    let current = prepare(current_ticket.revision(), 0, 0.75, 8);
    publisher.try_publish(current_ticket, current).unwrap();
    let mut audio = [[1.0; 4]; 2];
    merge.process(4, context(4, &[]), &mut audio).unwrap();
    assert_eq!(merge.revision(), current_ticket.revision());
    assert_bits(audio, [[1.75; 4]; 2]);
    assert!(publisher.take_return().is_some());
}

#[cfg(feature = "shared-preparation")]
#[test]
fn superseded_audio_handoff_returns_the_unadopted_plan() {
    let (mut merge, mut publisher) = StereoMergeAudio::connect(prepare(0, 0, 0.5, 8)).unwrap();
    let first = publisher.begin_preparation().unwrap();
    let mut pending = prepare(first.revision(), 3, 0.25, 8);
    pending
        .process(1, context(1, &[]), &mut [[0.; 1]; 2])
        .unwrap();
    assert!(pending.restart_requested());
    publisher.try_publish(first, pending).unwrap();
    assert!(!merge.restart_requested());
    let current = publisher.begin_preparation().unwrap();
    assert_eq!(merge.tail(), Ok(TailLength::ZERO));

    let mut audio = [[1.0; 4]; 2];
    merge.process(4, context(4, &[]), &mut audio).unwrap();
    assert_eq!(merge.revision(), 0);
    assert!(!merge.restart_requested());
    assert_eq!(merge.tail(), Ok(TailLength::ZERO));
    assert_bits(audio, [[1.5; 4]; 2]);
    let Some(PreparedReturn::Unadopted(plan)) = publisher.take_return() else {
        panic!("stale queued plan must return unadopted");
    };
    assert_eq!(plan.revision(), first.revision());
    drop(plan);

    publisher
        .try_publish(current, prepare(current.revision(), 0, 0.75, 8))
        .unwrap();
    let mut audio = [[1.0; 4]; 2];
    merge.process(4, context(4, &[]), &mut audio).unwrap();
    assert_eq!(merge.revision(), current.revision());
    assert_eq!(merge.tail(), Ok(TailLength::FiniteSamples(7)));
    assert_bits(audio, [[1.75; 4]; 2]);
}

#[test]
fn wet_rejection_preserves_audio_and_dry_compensation_position() {
    let mut merge = prepare(0, 2, 0.5, 4);
    let bad = [ParameterEvent::set(
        0,
        ParameterIndex::new(0),
        ParameterEventValue::Float(2.0),
    )];
    let mut rejected_audio = [[7.0; 4]; 2];
    let error = merge.process(4, context(4, &bad), &mut rejected_audio);
    assert!(matches!(error, Err(StereoMergeError::Wet(_))));
    assert_bits(rejected_audio, [[7.0; 4]; 2]);

    let mut audio = [[1.0; 4]; 2];
    merge.process(4, context(4, &[]), &mut audio).unwrap();
    assert_bits(audio, [[0.5, 0.5, 1.5, 1.5]; 2]);

    let mut next = [[1.0; 4]; 2];
    merge.process(4, context(4, &[]), &mut next).unwrap();
    assert_bits(next, [[1.5; 4]; 2]);

    let mut wrong_length = [[1.0; 3]; 2];
    assert!(matches!(
        merge.process(4, context(4, &[]), &mut wrong_length),
        Err(StereoMergeError::AudioLengthMismatch { channel: 0, .. })
    ));
}

#[cfg(feature = "shared-preparation")]
#[test]
fn tail_reads_follow_adoption_even_when_the_new_block_is_rejected() {
    let (mut audio, mut publisher) = StereoMergeAudio::connect(prepare(0, 2, 0.25, 8)).unwrap();
    audio
        .process(1, context(1, &[]), &mut [[0.; 1]; 2])
        .unwrap();
    assert!(audio.restart_requested());
    let ticket = publisher.begin_preparation().unwrap();
    publisher
        .try_publish(ticket, prepare(ticket.revision(), 5, 0.5, 8))
        .unwrap();
    let probe = heap::HeapProbe::start();
    assert!(audio.restart_requested());
    assert_eq!(audio.tail(), Ok(TailLength::Infinite));
    assert!(
        audio
            .process(2, context(2, &[]), &mut [[0.; 1]; 2])
            .is_err()
    );
    assert!(!audio.restart_requested());
    assert_eq!(audio.tail(), Ok(TailLength::FiniteSamples(5)));
    probe.assert_empty();
}

#[test]
fn finite_drain_keeps_the_last_wet_echo_after_dry_latency_trim() {
    let component = BoundComponent::new(stereo::Delay {
        echo_after: 5,
        ..stereo::Delay::pure(2)
    })
    .unwrap();
    let mut wet = component.instantiate();
    wet.activate(&component, config(8), DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    let mut merge = StereoMergePlan::new(0, wet).unwrap();
    let mut output = Vec::new();
    let render = chassis_runtime::render::RenderPlan {
        source: 0..1,
        max_frames: merge.max_frames(),
        latency: merge.latency(),
        trim_latency: true,
        tail_limit: 16,
    };
    let report = render
        .run(
            &[1, 3, 2],
            || false,
            |block| {
                let mut samples = [[0.; 8]; 2];
                if !block.input.is_empty() {
                    samples[0][0] = 1.;
                }
                let n = block.frames as usize;
                merge
                    .process(
                        block.frames,
                        stereo::context(ProcessMode::Offline, block.frames, &[]),
                        &mut samples.each_mut().map(|c| &mut c[..n]),
                    )
                    .unwrap();
                output.extend_from_slice(&samples[0][block.skip..n]);
                merge.tail()
            },
        )
        .unwrap();
    assert_eq!(
        report.status,
        chassis_runtime::render::RenderStatus::Complete
    );
    assert_eq!(report.drained, 7);
    assert_eq!(output, [2., 0., 0., 0., 0., 0.5]);
}

struct Delay(usize);
struct DelayProcessor {
    lines: [Vec<f64>; 2],
    position: usize,
}

impl Component for Delay {
    type Processor = DelayProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect_with_state(
            ComponentId::new("test.parallel-delay").unwrap(),
            StateSchemaVersion::new(1),
            Vec::new(),
        )
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        _: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<DelayProcessor, Infallible> {
        Ok(DelayProcessor {
            lines: [vec![0.0; self.0], vec![0.0; self.0]],
            position: 0,
        })
    }
}

impl Processor for DelayProcessor {
    fn latency(&self) -> LatencySamples {
        LatencySamples::new(u32::try_from(self.lines[0].len()).unwrap())
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.position = 0;
    }
}

#[test]
fn reset_cannot_revive_a_failed_wet_activation() {
    let component = BoundComponent::new(Delay(0)).unwrap();
    let mut wet = component.instantiate();
    wet.activate(&component, config(8), DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    let mut plan = StereoMergePlan::new(0, wet).unwrap();
    let mut audio = [[1.]; 2];
    assert!(matches!(
        plan.process(1, context(1, &[]), &mut audio),
        Err(StereoMergeError::Wet(_))
    ));
    assert!(!plan.restart_requested());
    assert_eq!(plan.tail(), Err(InstanceLifecycleError::ActivationFailed));
    assert_eq!(plan.reset(), Err(InstanceLifecycleError::ActivationFailed));
    assert!(plan.process(1, context(1, &[]), &mut audio).is_err());
    assert_bits(audio, [[1.]; 2]);
}

impl Process<f64> for DelayProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        if self.lines[0].is_empty() {
            return Err(ProcessError::Message("empty fixture delay"));
        }
        block.for_each_channel(|channel| {
            let (index, samples) = match channel {
                ChannelBuffer::Separate {
                    input_samples,
                    output,
                    output_samples,
                    ..
                } => {
                    output_samples.copy_from_slice(input_samples);
                    (output.channel() as usize, output_samples)
                }
                ChannelBuffer::InPlace {
                    output, samples, ..
                } => (output.channel() as usize, samples),
                _ => return,
            };
            let line = &mut self.lines[index];
            for (frame, sample) in samples.iter_mut().enumerate() {
                let position = (self.position + frame) % line.len();
                std::mem::swap(sample, &mut line[position]);
            }
        });
        self.position = (self.position + block.frame_count() as usize) % self.lines[0].len();
        Ok(())
    }
}

fn render_merge(mode: ProcessMode, blocks: &[usize]) -> [[f64; 16]; 2] {
    let component = BoundComponent::new(Delay(3)).unwrap();
    let mut wet = component.instantiate();
    wet.activate(&component, config(8), DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    let mut plan = StereoMergePlan::new(0, wet).unwrap();
    let mut source = [[0.0; 16]; 2];
    source[0][0] = 1.0;
    source[0][3] = 0.5;
    source[0][12] = 1.0;
    source[1][4] = -1.0;
    let mut start = 0;
    for &frames in blocks {
        let end = start + frames;
        let mut block = [
            source[0][start..end].to_vec(),
            source[1][start..end].to_vec(),
        ];
        let ctx = ProcessContext::new(
            mode,
            &TransportSnapshot::UNKNOWN,
            ParameterEvents::new(&[], u32::try_from(frames).unwrap(), 1).unwrap(),
        );
        plan.process(u32::try_from(frames).unwrap(), ctx, &mut block)
            .unwrap();
        source[0][start..end].copy_from_slice(&block[0]);
        source[1][start..end].copy_from_slice(&block[1]);
        start = end;
    }
    source
}

#[test]
fn offline_and_callback_merges_match_with_impulses_and_short_blocks() {
    let offline = render_merge(ProcessMode::Offline, &[8, 8]);
    let callback = render_merge(ProcessMode::Realtime, &[4, 6, 5, 1]);
    assert_bits(offline, callback);
    let mut expected = [[0.0; 16]; 2];
    expected[0][3] = 2.0;
    expected[0][6] = 1.0;
    expected[0][15] = 2.0;
    expected[1][7] = -2.0;
    assert_bits(offline, expected);
}
