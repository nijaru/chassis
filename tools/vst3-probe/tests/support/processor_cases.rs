//! Rust host of `IAudioProcessor`: exercise the vtable with real `ProcessData`.

use std::{ptr::null_mut, sync::atomic::AtomicUsize};

use vst3::{
    ComRef,
    Steinberg::{
        Vst::{
            AudioBusBuffers, AudioBusBuffers__type0, IAudioProcessor, IAudioProcessorTrait,
            IParameterChanges, IParameterChangesTrait, ProcessData, ProcessSetup,
            SymbolicSampleSizes_::kSample32,
        },
        kInternalError, kNotInitialized, kResultFalse,
    },
};

#[path = "state_cases.rs"]
mod state_cases;

use super::{
    processor::{AudioProcessor, F64, OFFLINE},
    *,
};

const F32: i32 = i32::from_ne_bytes(kSample32.to_ne_bytes());

struct Changes {
    queue: Option<ComWrapper<Queue>>,
    count: i32,
    requests: Cell<usize>,
}

impl Changes {
    fn one(points: Vec<(i32, f64)>) -> ComWrapper<Self> {
        ComWrapper::new(Self {
            queue: Some(ComWrapper::new(Queue::new(points))),
            count: 1,
            requests: Cell::new(0),
        })
    }
}

impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}

impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> i32 {
        self.count
    }

    unsafe fn getParameterData(&self, index: i32) -> *mut IParamValueQueue {
        self.requests.set(self.requests.get().saturating_add(1));
        if index != 0 {
            return null_mut();
        }
        self.queue
            .as_ref()
            .and_then(ComWrapper::as_com_ref::<IParamValueQueue>)
            .map_or(null_mut(), |queue| queue.as_ptr())
    }

    unsafe fn addParameterData(&self, _: *const ParamID, _: *mut i32) -> *mut IParamValueQueue {
        null_mut()
    }
}

fn setup(max: i32) -> ProcessSetup {
    ProcessSetup {
        processMode: OFFLINE,
        symbolicSampleSize: F64,
        maxSamplesPerBlock: max,
        sampleRate: 48_000.0,
    }
}

fn configured<C>(definition: C, max: i32) -> ComWrapper<AudioProcessor<C>>
where
    C: Component + 'static,
    C::Processor: Process<f64>,
    C::ActivationError: std::fmt::Debug,
{
    let fixture = ComWrapper::new(AudioProcessor::new(definition, true));
    let audio: ComRef<'_, IAudioProcessor> = fixture.as_com_ref().unwrap();
    let mut config = setup(max);
    // SAFETY: Serialized call into the live fixture with initialized config.
    assert_eq!(unsafe { audio.setupProcessing(&raw mut config) }, kResultOk);
    fixture.activate();
    fixture
}

fn with_block(
    frames: i32,
    mut inputs: [*mut f64; 2],
    mut outputs: [*mut f64; 2],
    changes: Option<&ComWrapper<Changes>>,
    call: impl FnOnce(&mut ProcessData) -> tresult,
) -> (tresult, u64) {
    let bus = |slots: &mut [*mut f64; 2]| AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 3,
        __field0: AudioBusBuffers__type0 {
            channelBuffers64: slots.as_mut_ptr(),
        },
    };
    let mut input_bus = bus(&mut inputs);
    input_bus.silenceFlags = 0;
    let mut output_bus = bus(&mut outputs);
    let mut data = ProcessData {
        processMode: OFFLINE,
        symbolicSampleSize: F64,
        numSamples: frames,
        numInputs: 1,
        numOutputs: 1,
        inputs: &raw mut input_bus,
        outputs: &raw mut output_bus,
        inputParameterChanges: changes.map_or(null_mut(), |c| {
            c.as_com_ref::<IParameterChanges>().unwrap().as_ptr()
        }),
        outputParameterChanges: null_mut(),
        inputEvents: null_mut(),
        outputEvents: null_mut(),
        processContext: null_mut(),
    };
    (call(&mut data), output_bus.silenceFlags)
}

#[test]
fn flush_commits_only_the_last_point_without_invoking_dsp() {
    let fixture = configured(FailSecond(ConformanceEffect::new(1), Fault::Return), 4);
    let audio: ComRef<'_, IAudioProcessor> = fixture.as_com_ref().unwrap();
    let changes = Changes::one(vec![(0, 0.25), (3, 0.5)]);
    let flush = || {
        with_block(
            4,
            [null_mut(); 2],
            [null_mut(); 2],
            Some(&changes),
            |data| {
                data.numInputs = 0;
                data.numOutputs = 0;
                data.inputs = null_mut();
                data.outputs = null_mut();
                // SAFETY: no bus descriptors are requested and changes remains live.
                unsafe { audio.process(data) }
            },
        )
    };
    assert_eq!(flush(), (kNotInitialized, 3));
    assert_eq!(changes.requests.get(), 0);
    // SAFETY: the fixture stays alive and all lifecycle calls are serialized.
    assert_eq!(unsafe { audio.setProcessing(1) }, kResultOk);
    COUNTS.set(Some((0, 0)));
    let status = flush();
    let counts = COUNTS.replace(None);
    assert_eq!(status, (kResultOk, 3));
    assert_eq!(counts, Some((0, 0)));

    // The second DSP invocation fails. Only the first real audio block may succeed.
    let mut samples = [[1.0; 4]; 2];
    for expected in [(kResultOk, 0), (kResultFalse, 3)] {
        let slots = samples.each_mut().map(|lane| lane.as_mut_ptr());
        let result = with_block(4, slots, slots, None, |data| {
            // SAFETY: two initialized, disjoint lanes with exact in-place pairing.
            unsafe { audio.process(data) }
        });
        assert_eq!(result, expected);
        assert_eq!(
            samples.map(|c| c.map(f64::to_bits)),
            [[0.25_f64.to_bits(); 4]; 2]
        );
    }
    assert_eq!(flush(), (kResultFalse, 3));
    assert_eq!(changes.requests.get(), 1);
    // SAFETY: stop processing before reclaiming the failed processor.
    assert_eq!(unsafe { audio.setProcessing(0) }, kResultOk);
    fixture.deactivate();
}

#[test]
fn processor_vtable_matches_shared_reference_with_disjoint_and_exact_in_place_audio() {
    let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let dry = dry_stereo();
    let knots = [(RAMP_END, trim_reference::coordinate(RAMP_END))];
    for (in_place, partitions) in [false, true]
        .into_iter()
        .flat_map(|alias| PARTITIONS.map(|p| (alias, p)))
    {
        let fixture = configured(
            ConformanceEffect::new(1),
            i32::try_from(MAX_FRAMES).unwrap(),
        );
        let audio: ComRef<'_, IAudioProcessor> = fixture.as_com_ref().unwrap();
        // SAFETY: Serialized start on the live, activated fixture.
        assert_eq!(unsafe { audio.setProcessing(1) }, kResultOk);
        let mut output = if in_place { dry } else { [[f64::NAN; 16]; 2] };
        let mut start = 0;
        for &frames in partitions {
            let block = start..start + frames;
            let changes = Changes::one(host_points(block.clone(), &knots));
            let outputs = output.each_mut().map(|c| c[block.clone()].as_mut_ptr());
            let inputs = if in_place {
                outputs
            } else {
                dry.each_ref().map(|c| c[block.clone()].as_ptr().cast_mut())
            };
            COUNTS.set(Some((0, 0)));
            let result = with_block(
                i32::try_from(frames).unwrap(),
                inputs,
                outputs,
                Some(&changes),
                |data| {
                    // SAFETY: Live stereo buffers of `frames` samples, exact
                    // corresponding aliases or disjoint output, and live COM list.
                    unsafe { audio.process(&raw mut *data) }
                },
            );
            let heap = COUNTS.replace(None);
            assert_eq!(result, (kResultOk, 0));
            assert_eq!(heap, Some((0, 0)));
            assert_eq!(changes.requests.get(), 1);
            for channel in 0..2 {
                for frame in block.clone() {
                    assert_eq!(
                        output[channel][frame].to_bits(),
                        (dry[channel][frame] * gain(frame)).to_bits(),
                        "{partitions:?}, channel {channel}, sample {frame}"
                    );
                }
            }
            start = block.end;
        }
        assert_eq!(fixture.state_bytes(), preset(&bound, gain(RAMP_END)));
        // SAFETY: Serialized stop precedes control-side teardown.
        assert_eq!(unsafe { audio.setProcessing(0) }, kResultOk);
        fixture.deactivate();
    }
}

#[test]
fn setup_rejects_unsupported_precision_and_invalid_blocks_do_not_end_activation() {
    let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let fixture = ComWrapper::new(AudioProcessor::new(ConformanceEffect::new(1), true));
    let audio: ComRef<'_, IAudioProcessor> = fixture.as_com_ref().unwrap();
    // SAFETY: Live fixture, same-thread capability and setup calls, local descriptors.
    unsafe {
        assert_eq!(audio.canProcessSampleSize(F64), kResultOk);
        assert_eq!(audio.canProcessSampleSize(F32), kResultFalse);
        let mut unsupported = ProcessSetup {
            symbolicSampleSize: F32,
            ..setup(4)
        };
        assert_eq!(
            audio.setupProcessing(&raw mut unsupported),
            kInvalidArgument
        );
        let mut oversized = setup(i32::try_from(MAX_FRAMES).unwrap() + 1);
        assert_eq!(audio.setupProcessing(&raw mut oversized), kInvalidArgument);
        let mut invalid_rate = ProcessSetup {
            sampleRate: f64::NAN,
            ..setup(4)
        };
        assert_eq!(
            audio.setupProcessing(&raw mut invalid_rate),
            kInvalidArgument
        );
        assert_eq!(audio.setProcessing(1), kNotInitialized);
        let mut valid = setup(4);
        assert_eq!(audio.setupProcessing(&raw mut valid), kResultOk);
    }
    fixture.activate();
    let input = [[1.0_f64; 5], [-0.5; 5]];
    let mut output = [[-99.0_f64; 5]; 2];
    let inputs = input.each_ref().map(|c| c.as_ptr().cast_mut());
    let outputs = output.each_mut().map(|c| c.as_mut_ptr());
    let changes = Changes::one(vec![(0, 0.5)]);
    // SAFETY: Synchronous test calls. All populated buffers and list are live;
    // malformed fields below do not require reading out of any allocation.
    unsafe {
        let process = |data: &mut ProcessData| audio.process(&raw mut *data);
        assert_eq!(
            with_block(4, inputs, outputs, Some(&changes), process),
            (kNotInitialized, 3)
        );
        assert_eq!(audio.setProcessing(1), kResultOk);
        assert_eq!(
            with_block(5, inputs, outputs, Some(&changes), process),
            (kInvalidArgument, 3)
        );
        assert_eq!(
            with_block(0, inputs, outputs, Some(&changes), process),
            (kInvalidArgument, 3)
        );
        assert_eq!(
            with_block(4, inputs, outputs, Some(&changes), |data| {
                data.symbolicSampleSize = F32;
                process(data)
            }),
            (kInvalidArgument, 3)
        );
        assert_eq!(
            with_block(4, inputs, outputs, Some(&changes), |data| {
                data.numOutputs = 0;
                process(data)
            }),
            (kInvalidArgument, 3)
        );
        assert_eq!(changes.requests.get(), 0);
        assert_eq!(
            output.map(|c| c.map(f64::to_bits)),
            [[(-99.0_f64).to_bits(); 5]; 2]
        );
        assert_eq!(fixture.state_bytes(), preset(&bound, INITIAL_GAIN));
        let outputs = output.each_mut().map(|c| c.as_mut_ptr());
        assert_eq!(
            with_block(4, inputs, outputs, Some(&changes), process),
            (kResultOk, 0)
        );
        assert_eq!(audio.setProcessing(0), kResultOk);
    }
    fixture.deactivate();
}

#[test]
fn invalid_aliases_and_parameter_lists_are_rejected_before_touching_output() {
    let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let fixture = configured(ConformanceEffect::new(1), 4);
    let audio: ComRef<'_, IAudioProcessor> = fixture.as_com_ref().unwrap();
    let mut samples = [[1.0_f64; 5], [-0.5; 5]];
    let mut output = [[-99.0_f64; 5]; 2];
    let inputs = samples.each_mut().map(|c| c.as_mut_ptr());
    let outputs = output.each_mut().map(|c| c.as_mut_ptr());
    let changes = Changes::one(vec![(0, 0.5)]);
    // SAFETY: Serialized calls with live descriptors and sample storage. Invalid
    // cases ask the fixture to reject incompatible addresses before any write.
    unsafe {
        assert_eq!(audio.setProcessing(1), kResultOk);
        let process = |data: &mut ProcessData| audio.process(&raw mut *data);
        for invalid in [
            [inputs[0].add(1), outputs[1]],
            [inputs[1], outputs[1]],
            [outputs[0], outputs[0]],
            [outputs[0], null_mut()],
        ] {
            assert_eq!(
                with_block(4, inputs, invalid, Some(&changes), process),
                (kInvalidArgument, 3)
            );
        }
        assert_eq!(
            with_block(4, inputs, outputs, Some(&changes), |data| {
                data.inputs = null_mut();
                process(data)
            }),
            (kInvalidArgument, 3)
        );
        assert_eq!(
            with_block(4, inputs, outputs, Some(&changes), |data| {
                (*data.inputs).numChannels = 1;
                process(data)
            }),
            (kInvalidArgument, 3)
        );
        assert_eq!(
            with_block(4, inputs, outputs, Some(&changes), |data| {
                (*data.inputs).__field0.channelBuffers64 = null_mut();
                process(data)
            }),
            (kInvalidArgument, 3)
        );
        assert_eq!(changes.requests.get(), 0);
        for (count, requests) in [(-1, 0), (3, 0), (2, 1), (1, 1)] {
            let malformed = ComWrapper::new(Changes {
                count,
                queue: None,
                requests: Cell::new(0),
            });
            assert_eq!(
                with_block(4, inputs, outputs, Some(&malformed), process),
                (kInvalidArgument, 3)
            );
            assert_eq!(malformed.requests.get(), requests);
        }
        assert_eq!(
            samples.map(|c| c.map(f64::to_bits)),
            [[1.0_f64.to_bits(); 5], [(-0.5_f64).to_bits(); 5]]
        );
        assert_eq!(
            output.map(|c| c.map(f64::to_bits)),
            [[(-99.0_f64).to_bits(); 5]; 2]
        );
        assert_eq!(fixture.state_bytes(), preset(&bound, INITIAL_GAIN));
        assert_eq!(audio.setProcessing(0), kResultOk);
    }
    fixture.deactivate();
}

#[test]
fn failed_dsp_returns_unsuccessful_status_and_only_reactivation_recovers() {
    let drops = Arc::new(AtomicUsize::new(0));
    for (fault, expected, reclaimed) in [
        (Fault::Return, kResultFalse, 0),
        (Fault::Panic(Arc::clone(&drops)), kInternalError, 1),
    ] {
        let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
        let fixture = configured(FailSecond(ConformanceEffect::new(1), fault), 4);
        let audio: ComRef<'_, IAudioProcessor> = fixture.as_com_ref().unwrap();
        let first = Changes::one(vec![(3, 0.5)]);
        let second = Changes::one(vec![(3, 0.75)]);
        let input = [[1.0_f64; 4]; 2];
        let inputs = input.each_ref().map(|c| c.as_ptr().cast_mut());
        let mut output = [[-99.0_f64; 4]; 2];
        // SAFETY: Serialized calls into live fixture. Descriptor, separate buffers
        // and lists are live across each call. The outputs are not borrowed elsewhere.
        unsafe {
            let process = |data: &mut ProcessData| audio.process(&raw mut *data);
            assert_eq!(audio.setProcessing(1), kResultOk);
            let outputs = output.each_mut().map(|c| c.as_mut_ptr());
            assert_eq!(
                with_block(4, inputs, outputs, Some(&first), process),
                (kResultOk, 0)
            );
            let committed = fixture.state_bytes();
            assert_eq!(committed, preset(&bound, 0.25));
            output.fill([-99.0; 4]);
            let outputs = output.each_mut().map(|c| c.as_mut_ptr());
            assert_eq!(
                with_block(4, inputs, outputs, Some(&second), process),
                (expected, 3)
            );
            assert_eq!(
                with_block(4, inputs, outputs, Some(&second), process),
                (kResultFalse, 3)
            );
            assert_eq!(second.requests.get(), 1);
            assert_eq!(audio.setProcessing(0), kResultOk);
            assert_eq!(audio.setProcessing(1), kResultFalse);
            assert_eq!(
                output.map(|c| c.map(f64::to_bits)),
                [[(-99.0_f64).to_bits(); 4]; 2]
            );
            assert_eq!(fixture.state_bytes(), committed);
            assert_eq!(drops.load(Ordering::Relaxed), 0);
            fixture.deactivate();
            assert_eq!(drops.load(Ordering::Relaxed), reclaimed);

            fixture.activate();
            assert_eq!(audio.setProcessing(1), kResultOk);
            let outputs = output.each_mut().map(|c| c.as_mut_ptr());
            assert_eq!(
                with_block(4, inputs, outputs, None, process),
                (kResultOk, 0)
            );
            assert_eq!(
                output.map(|c| c.map(f64::to_bits)),
                [[0.25_f64.to_bits(); 4]; 2]
            );
            assert_eq!(audio.setProcessing(0), kResultOk);
        }
        fixture.deactivate();
    }
}
