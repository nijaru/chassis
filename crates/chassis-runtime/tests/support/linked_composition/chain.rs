//! A consumer-owned stereo chain. Only the delayed stage has history.
use super::*;
use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    composition::{
        SerialChain, StereoStage,
        routing::{ParameterRoute, ParameterRoutes},
    },
    controls::{ControlError, ControlValue},
    parameters::{ParameterIndex, ParameterValue},
    runtime::{ActivateError, BoundComponent, LatencySamples, TailLength},
    state::StateLimits,
};

pub(super) struct DelayLines([Vec<f64>; 2], usize);

impl DelayLines {
    pub(super) fn new(samples: usize) -> Self {
        Self([vec![0.0; samples], vec![0.0; samples]], 0)
    }

    pub(super) fn delay(&mut self, channel: usize, samples: &mut [f64]) {
        let line = &mut self.0[channel];
        for (frame, sample) in samples.iter_mut().enumerate() {
            let index = (self.1 + frame) % line.len();
            std::mem::swap(sample, &mut line[index]);
        }
    }

    pub(super) fn advance(&mut self, frames: usize) {
        self.1 = (self.1 + frames) % self.0[0].len();
    }
}

struct Gain;
struct Trim(FloatParameter);

fn schema(id: &str) -> Result<ComponentSchema, ComponentSchemaError> {
    ComponentSchema::stereo_effect_with_state(
        ComponentId::new(id).unwrap(),
        StateSchemaVersion::new(1),
        vec![
            ParameterDescriptor::float("trim", "Trim", 0.0, 1.0, 1.0)
                .unwrap()
                .with_global_modulation()
                .unwrap(),
        ],
    )
}

impl Component for Gain {
    type Processor = Trim;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        schema("test.chain-gain")
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<Trim, Infallible> {
        Ok(Trim(parameters.float_parameter("trim").unwrap()))
    }
}

impl Processor for Trim {}
impl Process<f64> for Trim {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let cursor = self.0.cursor(block)?;
        block.try_for_each_channel(|mut channel| {
            let mut gain = cursor.clone();
            channel.try_map_samples(|frame, sample| Ok(sample * gain.value_at(frame)?))
        })
    }
}

pub(super) struct Delay(pub(super) usize);
pub(super) struct DelayedGain {
    trim: Trim,
    lines: DelayLines,
}

impl Component for Delay {
    type Processor = DelayedGain;
    type ActivationError = &'static str;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        schema("test.chain-delay")
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        state: &[StateEntry],
    ) -> Result<DelayedGain, Self::ActivationError> {
        if !(1..=8).contains(&self.0) {
            return Err("unsupported delay");
        }
        Ok(DelayedGain {
            trim: Gain.activate(config, parameters, state).unwrap(),
            lines: DelayLines::new(self.0),
        })
    }
}

impl Processor for DelayedGain {
    fn tail(&self) -> TailLength {
        TailLength::FiniteSamples(u64::from(self.latency().get()))
    }

    fn latency(&self) -> LatencySamples {
        LatencySamples::new(u32::try_from(self.lines.0[0].len()).unwrap())
    }

    fn reset(&mut self) {
        for line in &mut self.lines.0 {
            line.fill(0.0);
        }
    }
}

impl Process<f64> for DelayedGain {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        self.trim.process(block)?;
        block.for_each_channel(|mut channel| {
            let output = channel.output_endpoint().unwrap().channel() as usize;
            self.lines.delay(output, channel.output_mut().unwrap());
        });
        self.lines.advance(block.frame_count() as usize);
        Ok(())
    }
}

fn config() -> ProcessConfig {
    ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 1).unwrap()
}

fn context(mode: ProcessMode, frames: usize, points: &[ParameterEvent]) -> ProcessContext<'_> {
    ProcessContext::new(
        mode,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::new(points, u32::try_from(frames).unwrap(), 1).unwrap(),
    )
}

#[test]
#[allow(clippy::float_cmp, reason = "exact impulse position and sample rate")]
fn nested_delays_report_the_observed_impulse_position() {
    struct Outer<'a>(SerialChain<'a, f64>);
    impl Processor for Outer<'_> {
        fn latency(&self) -> LatencySamples {
            self.0.latency().unwrap()
        }
        fn tail(&self) -> TailLength {
            self.0.tail().unwrap()
        }
    }
    let mut stages = [2, 3].map(|samples| {
        let effect = BoundComponent::new(Delay(samples)).unwrap();
        let mut instance = effect.instantiate();
        instance
            .activate(&effect, config(), DEFAULT_EFFECT_CONFIGURATION)
            .unwrap();
        instance
    });
    let mut outer = Outer(
        SerialChain::new(
            stages
                .each_mut()
                .map(|stage| stage as &mut dyn StereoStage<f64>),
        )
        .unwrap(),
    );
    let mut audio = [[0.0; 6]; 2];
    audio[0][0] = 1.0;
    let heap = HeapProbe::start();
    assert_eq!(outer.latency(), LatencySamples::new(5));
    assert_eq!(outer.tail(), TailLength::FiniteSamples(5));
    let limit = outer.0.max_frames().get() as usize;
    for start in (0..6).step_by(limit) {
        let end = (start + limit).min(6);
        let contexts = [(); 2].map(|()| context(ProcessMode::Realtime, end - start, &[]));
        let mut block = audio.each_mut().map(|channel| &mut channel[start..end]);
        outer
            .0
            .process(u32::try_from(end - start).unwrap(), &contexts, &mut block)
            .unwrap();
    }
    assert_eq!(outer.tail(), TailLength::FiniteSamples(5));
    heap.assert_empty();
    assert_eq!(audio[0], [0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
}

#[test]
#[allow(clippy::float_cmp, reason = "exact impulse position and sample rate")]
fn reset_routed_delays_match_a_fresh_chain_with_completed_controls() {
    fn render(reuse: bool, blocks: &[usize]) -> [[f64; 9]; 2] {
        let mut stages = [2, 3].map(|samples| {
            let effect = BoundComponent::new(Delay(samples)).unwrap();
            let mut instance = effect.instantiate();
            if !reuse && samples == 2 {
                instance
                    .parameters_mut()
                    .set("trim", ParameterValue::Float(0.5))
                    .unwrap();
            }
            instance
                .activate(&effect, config(), DEFAULT_EFFECT_CONFIGURATION)
                .unwrap();
            instance
        });
        let source = ParameterIndex::new(9);
        let trim = stages[0].schema().parameter_index("trim").unwrap();
        let routes = ParameterRoutes::new([ParameterRoute::new(source, 0, trim)], 1).unwrap();
        let mut chain = SerialChain::with_routes(
            stages.each_mut().map(|s| s as &mut dyn StereoStage<f64>),
            routes,
            None,
        )
        .unwrap();
        let heap = HeapProbe::start();
        if reuse {
            // Leave nonzero samples in both rings and a completed routed edit.
            let events = [ParameterEvent::set(
                1,
                source,
                ParameterEventValue::Float(0.5),
            )];
            chain
                .process_routed(
                    4,
                    ProcessMode::Realtime,
                    &TransportSnapshot::UNKNOWN,
                    ParameterEvents::new(&events, 4, 1).unwrap(),
                    &mut [[1.; 4]; 2],
                )
                .unwrap();
            chain.reset().unwrap();
        }
        assert_eq!(chain.latency().unwrap(), LatencySamples::new(5));
        assert_eq!(chain.tail().unwrap(), TailLength::FiniteSamples(5));
        assert_eq!(chain.sample_rate(), 48_000.0);
        assert_eq!(chain.max_frames().get(), FRAMES);
        let mut audio = [[0.; 9]; 2];
        audio[0][0] = 1.;
        audio[1][3] = -1.;
        let mut start = 0;
        for &frames in blocks {
            let end = start + frames;
            let edit = (start..end).contains(&2).then(|| {
                ParameterEvent::set(
                    u32::try_from(2 - start).unwrap(),
                    source,
                    ParameterEventValue::Float(0.25),
                )
            });
            let count = u32::try_from(frames).unwrap();
            chain
                .process_routed(
                    count,
                    ProcessMode::Realtime,
                    &TransportSnapshot::UNKNOWN,
                    ParameterEvents::new(edit.as_slice(), count, 1).unwrap(),
                    &mut audio.each_mut().map(|c| &mut c[start..end]),
                )
                .unwrap();
            start = end;
        }
        heap.assert_empty();
        audio
    }
    let reused = render(true, &[2, 1, 4, 2]);
    assert_eq!(reused, render(false, &[4, 4, 1]));
    let mut expected = [[0.; 9]; 2];
    expected[0][5] = 0.5;
    expected[1][8] = -0.25;
    assert_eq!(reused, expected);
}

#[test]
fn trimmed_preview_matches_a_full_crop_with_replayed_history() {
    use chassis_runtime::render::{RenderPlan, RenderStatus};
    let render = |end: usize, partitions: &[u32], trim_latency| {
        let definition = BoundComponent::new(Delay(3)).unwrap();
        let mut instance = definition.instantiate();
        instance
            .activate(&definition, config(), DEFAULT_EFFECT_CONFIGURATION)
            .unwrap();
        let trim = instance.schema().parameter_index("trim").unwrap();
        let source = ParameterIndex::new(9);
        let routes = ParameterRoutes::new([ParameterRoute::new(source, 0, trim)], 1).unwrap();
        let mut chain =
            SerialChain::with_routes([&mut instance as &mut dyn StereoStage<f64>], routes, None)
                .unwrap();
        let plan = RenderPlan {
            source: 0..end,
            max_frames: chain.max_frames(),
            latency: chain.latency().unwrap(),
            trim_latency,
            tail_limit: 3,
        };
        let mut output = [f64::NAN; 16];
        let heap = HeapProbe::start();
        let report = plan
            .run(
                partitions,
                || false,
                |block| {
                    let mut scratch = [[0.0; FRAMES as usize]; 2];
                    let mut stereo = scratch.each_mut().map(|c| &mut c[..block.frames as usize]);
                    for (sample, frame) in stereo[0].iter_mut().zip(block.input.clone()) {
                        *sample = f64::from(u32::try_from(frame + 1).unwrap());
                    }
                    let event = block.offset(4).map(|offset| {
                        ParameterEvent::set(offset, source, ParameterEventValue::Float(0.5))
                    });
                    let parameters =
                        ParameterEvents::new(event.as_slice(), block.frames, 1).unwrap();
                    chain.process_routed(
                        block.frames,
                        ProcessMode::Offline,
                        &TransportSnapshot::UNKNOWN,
                        parameters,
                        &mut stereo,
                    )?;
                    output[block.output.clone()].copy_from_slice(&stereo[0][block.skip..]);
                    chain.tail()
                },
            )
            .unwrap();
        heap.assert_empty();
        assert_eq!(report.status, RenderStatus::Complete);
        assert_eq!((report.consumed, report.drained), (end, 3));
        assert_eq!(report.written, if trim_latency { end } else { end + 3 });
        assert!(output[report.written..].iter().all(|v| v.is_nan()));
        drop(chain);
        assert_eq!(
            instance.parameters().get("trim"),
            Some(&ParameterValue::Float(0.5))
        );
        output
    };
    let full = render(13, &[8, 5], true);
    let raw = render(13, &[1; 16], false);
    let preview = render(9, &[0, 4, 3, 2, 1], true);
    assert_eq!(&raw[3..], &full[..13]);
    assert_eq!(&preview[3..9], &full[3..9]);
    assert_eq!(
        &preview[..9],
        &[1.0, 2.0, 3.0, 4.0, 2.5, 3.0, 3.5, 4.0, 4.5]
    );
}

enum Stage {
    Gain(InstanceRuntime<Trim>),
    Delay(InstanceRuntime<DelayedGain>),
}

enum Spec {
    Gain(f64),
    Delay(usize),
}

#[allow(clippy::too_many_lines)]
fn render_chain(mode: ProcessMode, blocks: &[usize]) -> [[f64; 16]; 2] {
    let gain = BoundComponent::new(Gain).unwrap();
    let plan = [Spec::Gain(0.5), Spec::Delay(3), Spec::Gain(0.25)];
    let mut stages = plan.map(|spec| match spec {
        Spec::Gain(value) => {
            let mut instance = gain.instantiate();
            instance
                .parameters_mut()
                .set("trim", ParameterValue::Float(value))
                .unwrap();
            instance
                .activate(&gain, config(), DEFAULT_EFFECT_CONFIGURATION)
                .unwrap();
            Stage::Gain(instance)
        }
        Spec::Delay(samples) => {
            let effect = BoundComponent::new(Delay(samples)).unwrap();
            let mut instance = effect.instantiate();
            instance
                .activate(&effect, config(), DEFAULT_EFFECT_CONFIGURATION)
                .unwrap();
            Stage::Delay(instance)
        }
    });
    let [Stage::Gain(first), Stage::Delay(delay), Stage::Gain(third)] = &mut stages else {
        unreachable!()
    };
    let trim = first.schema().parameter_index("trim").unwrap();
    let routes =
        ParameterRoutes::new([ParameterRoute::new(ParameterIndex::new(9), 0, trim)], 1).unwrap();
    let mut chain = SerialChain::with_routes(
        [
            first as &mut dyn StereoStage<f64>,
            delay as &mut dyn StereoStage<f64>,
            third as &mut dyn StereoStage<f64>,
        ],
        routes,
        None,
    )
    .unwrap();
    let latency = chain.latency().unwrap().get() as usize;
    let TailLength::FiniteSamples(tail) = chain.tail().unwrap() else {
        panic!("needs a cutoff")
    };
    let mut dry = DelayLines::new(latency);
    // 13 source frames, then silence. The last impulse must emerge on frame 15.
    let mut audio = [[0.0; 16]; 2];
    audio[0][..13].fill(0.5);
    audio[0][12] = 1.0;
    audio[1][4] = -1.0;
    let mut start = 0;
    for &frames in blocks {
        let heap = HeapProbe::start();
        let end = start + frames;
        let mut wet = audio.each_mut().map(|channel| &mut channel[start..end]);
        let mut aligned = [[0.0; FRAMES as usize]; 2];
        for (index, channel) in aligned.iter_mut().enumerate() {
            channel[..frames].copy_from_slice(wet[index]);
            dry.delay(index, &mut channel[..frames]);
        }
        dry.advance(frames);
        // Frame 4 belongs to the first gain, before the delay, not to both trims.
        let event = (start..end).contains(&4).then(|| {
            ParameterEvent::set(
                u32::try_from(4 - start).unwrap(),
                ParameterIndex::new(9),
                ParameterEventValue::Float(0.75),
            )
        });
        let frame_count = u32::try_from(frames).unwrap();
        let parameters = ParameterEvents::new(event.as_slice(), frame_count, 1).unwrap();
        chain
            .process_routed(
                frame_count,
                mode,
                &TransportSnapshot::UNKNOWN,
                parameters,
                &mut wet,
            )
            .unwrap();
        for (wet, dry) in wet.into_iter().zip(aligned) {
            for (sample, aligned) in wet.iter_mut().zip(dry) {
                *sample += aligned;
            }
        }
        heap.assert_empty();
        start = end;
    }
    assert_eq!(start, 13 + usize::try_from(tail).unwrap());
    drop(chain);
    for (stage, expected) in stages.iter_mut().zip([0.75, 1.0, 0.25]) {
        let value = match stage {
            Stage::Gain(gain) => {
                gain.deactivate().unwrap();
                gain.parameters()
            }
            Stage::Delay(delay) => {
                delay.deactivate().unwrap();
                delay.parameters()
            }
        };
        assert_eq!(value.get("trim"), Some(&ParameterValue::Float(expected)));
    }
    audio
}

#[test]
fn stereo_chain_aligns_both_branches_and_drains_once() {
    let offline = render_chain(ProcessMode::Offline, &[8, 8]);
    let live = render_chain(ProcessMode::Realtime, &[4, 6, 5, 1]);
    let expected: [[f64; 16]; 2] = [
        std::array::from_fn(|i| match i {
            0..=2 => 0.0,
            3..=6 => 0.5 + 0.5 * 0.5 * 0.25,
            7..=14 => 0.5 + 0.5 * 0.75 * 0.25,
            _ => 1.0 + 0.75 * 0.25,
        }),
        std::array::from_fn(|i| if i == 7 { -1.1875 } else { 0.0 }),
    ];
    for actual in [offline, live] {
        assert_eq!(
            actual.map(|c| c.map(f64::to_bits)),
            expected.map(|c| c.map(f64::to_bits))
        );
    }

    // A sidechain-required stage cannot join this stereo-only route.
    let side = BoundComponent::new(LinkedEffect).unwrap();
    assert!(matches!(
        side.instantiate()
            .activate(&side, config(), DEFAULT_EFFECT_CONFIGURATION),
        Err(ActivateError::UnsupportedAudioIo)
    ));
}

fn process<const N: usize>(
    runtime: &mut InstanceRuntime<DelayedGain>,
    input: [f64; N],
) -> [f64; N] {
    let mut audio = [input; 2];
    let heap = HeapProbe::start();
    runtime
        .process_stereo_in_place(context(ProcessMode::Realtime, N, &[]), &mut audio)
        .unwrap();
    heap.assert_empty();
    audio[0]
}

#[test]
fn failed_replacement_keeps_history_controls_and_latency_on_the_live_instance() {
    let effect = BoundComponent::new(Delay(3)).unwrap();
    let mut live = effect.instantiate();
    let trim = effect.schema().parameter_index("trim").unwrap();
    let (token, _) = live.controls().begin(trim).unwrap();
    let _initial = live
        .controls()
        .change(&token, ControlValue::Normalized(0.5))
        .unwrap();
    live.set_modulation(trim, 0.125).unwrap();
    live.activate(&effect, config(), DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    let limits = StateLimits::default();
    let first = process(&mut live, [1.0]);
    assert_eq!(first.map(f64::to_bits), [0]);
    let preset = live.encode_state(limits).unwrap();

    // The application owns the edit. Snapshot the exact source and external
    // amount between calls; neither can be reconstructed from a preset.
    let prepare = |live: &InstanceRuntime<DelayedGain>, samples| {
        let coordinate = live
            .parameters()
            .normalized_coordinate(trim)
            .unwrap()
            .unwrap();
        let amount = live.modulation(trim).unwrap();
        let candidate = BoundComponent::new(Delay(samples)).unwrap();
        let mut next = candidate.instantiate();
        let key = candidate.schema().parameter_index("trim").unwrap();
        next.parameters_mut()
            .set_normalized_index(key, coordinate)
            .unwrap();
        next.set_modulation(key, amount).unwrap();
        next.activate(&candidate, config(), DEFAULT_EFFECT_CONFIGURATION)?;
        let dry = DelayLines::new(next.active_latency().unwrap().get() as usize);
        Ok::<_, ActivateError<_>>((next, dry))
    };
    assert!(matches!(
        prepare(&live, 9),
        Err(ActivateError::Product("unsupported delay"))
    ));
    assert_eq!(live.active_latency(), Some(LatencySamples::new(3)));
    assert_eq!(live.active_tail(), Some(TailLength::FiniteSamples(3)));
    assert_eq!(live.encode_state(limits).unwrap(), preset);
    assert_eq!(
        live.parameters().normalized_coordinate(trim).unwrap(),
        Some(0.5)
    );
    assert_eq!(live.modulation(trim), Some(0.125));

    // A restored instance has the right base but no delayed impulse. Drain
    // exactly tail frames, then discard the first latency frames for alignment.
    let mut restored = effect.instantiate();
    restored
        .apply_state_bytes(&effect, &preset, limits)
        .unwrap();
    restored
        .activate(&effect, config(), DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    assert_eq!(
        restored.parameters().normalized_coordinate(trim).unwrap(),
        None
    );
    assert_eq!(restored.modulation(trim), Some(0.0));
    assert_eq!(process(&mut restored, [0.0; 3]).map(f64::to_bits), [0; 3]);
    let drain = process(&mut live, [0.0; 3]);
    assert_eq!(drain.map(f64::to_bits), [0, 0, 0.625_f64.to_bits()]);
    let aligned = [first.as_slice(), drain.as_slice()].concat();
    assert_eq!(
        &aligned[live.active_latency().unwrap().get() as usize..],
        &[0.625]
    );
    let _edit = live
        .controls()
        .change(&token, ControlValue::Normalized(0.25))
        .unwrap();

    // An accepted replacement is a new instance. Finish the old gesture
    // before switching and reset both histories; never transplant a token.
    let (mut next, mut dry) = prepare(&live, 2).unwrap();
    assert!(matches!(
        next.controls()
            .change(&token, ControlValue::Normalized(0.25)),
        Err(ControlError::InvalidGesture)
    ));
    let _end = live.controls().end(&token).unwrap();
    live.deactivate().unwrap();
    assert_eq!(
        next.encode_state(limits).unwrap(),
        live.encode_state(limits).unwrap()
    );
    let next_trim = next.schema().parameter_index("trim").unwrap();
    assert_eq!(
        next.parameters().normalized_coordinate(next_trim).unwrap(),
        Some(0.25)
    );
    let mut impulse = [1.0, 0.0, 0.0];
    let wet = process(&mut next, impulse);
    dry.delay(0, &mut impulse);
    assert_eq!(impulse.map(f64::to_bits), [0, 0, 1.0_f64.to_bits()]);
    assert_eq!(wet.map(f64::to_bits), [0, 0, 0.375_f64.to_bits()]);
    next.deactivate().unwrap();
    restored.deactivate().unwrap();
}
