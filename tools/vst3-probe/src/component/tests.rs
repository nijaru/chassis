//! The package's real COM implementation, with a drop witness around its DSP.
use super::*;
use chassis_conformance_dsp::ConformanceEffect;
struct TestExport;
impl Export for TestExport {
    type Definition = Definition;
    fn create() -> Definition {
        Definition::new(2)
    }
    const EFFECT: TUID = vst3::uid(1, 2, 3, 4);
    const CONTROLLER: TUID = vst3::uid(1, 2, 3, 5);
    const NAME: &'static str = "Test";
    const CONTROLLER_NAME: &'static str = "Test Controller";
    const BINDINGS: Bindings = crate::queue::BINDINGS;
}
use crate::{
    heap::COUNTS,
    render::{OFFLINE, PREFETCH, REALTIME},
};
use chassis_runtime::process::ProcessMode;
use chassis_runtime::{
    parameters::ParameterStore,
    process::{ActivationConfig, ProcessBlock},
    runtime::{Component, Process, ProcessError, Processor},
    schema::{ComponentSchema, ComponentSchemaError},
    state::StateEntry,
};
use std::{cell::Cell, convert::Infallible, thread};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    Return,
    Panic,
}
thread_local! {
    static OBSERVED: Cell<Option<ProcessMode>> = const { Cell::new(None) };
    static FAULT: Cell<Fault> = const { Cell::new(Fault::None) };
    static PROCESSORS: Cell<usize> = const { Cell::new(0) };
    static PAYLOADS: Cell<usize> = const { Cell::new(0) };
}
struct Payload;
impl Drop for Payload {
    fn drop(&mut self) {
        PAYLOADS.set(PAYLOADS.get() + 1);
    }
}

pub(super) struct Definition(ConformanceEffect);
impl Definition {
    pub(super) fn new(digits: u8) -> Self {
        Self(ConformanceEffect::new(digits))
    }
}
impl Component for Definition {
    type Processor = TestProcessor;
    type ActivationError = Infallible;
    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        self.0.schema()
    }
    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        state: &[StateEntry],
    ) -> Result<TestProcessor, Infallible> {
        self.0
            .activate(config, parameters, state)
            .map(TestProcessor)
    }
}
pub(super) struct TestProcessor(chassis_conformance_dsp::ConformanceProcessor);
impl Processor for TestProcessor {}
impl Drop for TestProcessor {
    fn drop(&mut self) {
        PROCESSORS.set(PROCESSORS.get() + 1);
    }
}
impl<S: Copy + Into<f64>> Process<S> for TestProcessor
where
    chassis_conformance_dsp::ConformanceProcessor: Process<S>,
{
    fn process(&mut self, block: &mut ProcessBlock<'_, S>) -> Result<(), ProcessError> {
        let mut seen = 0;
        block.for_each_channel(|lane| {
            if let chassis_runtime::buffer::ChannelBuffer::InputOnly { input, samples } = lane {
                let expected = f64::from(input.channel()) + 2.0;
                assert!(
                    samples
                        .iter()
                        .all(|&x| x.into().to_bits() == expected.to_bits())
                );
                seen += 1;
            }
        });
        assert_eq!(seen, 2);
        OBSERVED.set(Some(block.mode()));
        self.0.process(block)?;
        match FAULT.replace(Fault::None) {
            Fault::None => Ok(()),
            Fault::Return => Err(ProcessError::Message("test failure")),
            Fault::Panic => std::panic::panic_any(Payload),
        }
    }
}

fn measured(call: impl FnOnce() -> tresult) -> tresult {
    COUNTS.set(Some((0, 0)));
    let status = call();
    assert_eq!(COUNTS.replace(None), Some((0, 0)));
    status
}

struct Changes([ComWrapper<crate::queue::Queue>; 2]);
impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}
impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> i32 {
        2
    }
    unsafe fn getParameterData(&self, index: i32) -> *mut IParamValueQueue {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.0.get(i))
            .and_then(ComWrapper::as_com_ref::<IParamValueQueue>)
            .map_or(null_mut(), |q| q.as_ptr())
    }
    unsafe fn addParameterData(&self, _: *const ParamID, _: *mut i32) -> *mut IParamValueQueue {
        null_mut()
    }
}

fn block(audio: &vst3::ComRef<'_, IAudioProcessor>, fault: Fault, mode: i32) {
    let frames = i32::try_from(MAX_FRAMES).unwrap();
    let changes = ComWrapper::new(Changes([
        ComWrapper::new(crate::queue::Queue::new(
            (0..frames).map(|i| (i, 0.5)).collect(),
        )),
        ComWrapper::new(crate::queue::Queue {
            id: crate::queue::BYPASS_ID,
            ..crate::queue::Queue::new((0..frames).map(|i| (i, f64::from(i % 2))).collect())
        }),
    ]));
    let mut samples = [(); 2].map(|()| vec![1.0_f64; MAX_FRAMES as usize]);
    let mut main = samples.each_mut().map(Vec::as_mut_ptr);
    let mut auxiliary = [2.0, 3.0].map(|x| vec![x; MAX_FRAMES as usize]);
    let mut side = auxiliary.each_mut().map(Vec::as_mut_ptr);
    let bus = |slots: &mut [*mut f64; 2]| AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 3,
        __field0: AudioBusBuffers__type0 {
            channelBuffers64: slots.as_mut_ptr(),
        },
    };
    let mut inputs = [bus(&mut main), bus(&mut side)];
    inputs[0].silenceFlags = 0;
    inputs[1].silenceFlags = 0;
    let mut output = bus(&mut main);
    let mut data = ProcessData {
        processMode: mode,
        symbolicSampleSize: F64,
        numSamples: frames,
        numInputs: 2,
        numOutputs: 1,
        inputs: inputs.as_mut_ptr(),
        outputs: &raw mut output,
        inputParameterChanges: changes.as_com_ref::<IParameterChanges>().unwrap().as_ptr(),
        outputParameterChanges: null_mut(),
        inputEvents: null_mut(),
        outputEvents: null_mut(),
        processContext: null_mut(),
    };
    // SAFETY: synchronous calls with live descriptors, exact in-place stereo
    // lanes, and two distinct read-only auxiliary channels. The parent retains the COM owner.
    let mut process = || unsafe { audio.process(&raw mut data) };
    FAULT.set(fault);
    match fault {
        Fault::None => assert_eq!(measured(&mut process), kResultOk),
        Fault::Return => assert_eq!(measured(&mut process), kResultFalse),
        // Panic machinery itself can allocate. Only check containment here.
        Fault::Panic => assert_eq!(process(), kInternalError),
    }
    let expected_mode = match mode {
        REALTIME => ProcessMode::Realtime,
        PREFETCH => ProcessMode::BufferedRealtime,
        OFFLINE => ProcessMode::Offline,
        _ => unreachable!(),
    };
    assert_eq!(OBSERVED.take(), Some(expected_mode));
    if fault != Fault::None {
        assert_eq!(measured(process), kResultFalse);
    }
    assert_eq!(
        output.silenceFlags,
        if fault == Fault::None { 0 } else { 3 }
    );
    for lane in samples {
        for (i, value) in lane.into_iter().enumerate() {
            let expected = if fault == Fault::None && i % 2 == 0 {
                0.25_f64
            } else {
                1.0
            };
            assert_eq!(value.to_bits(), expected.to_bits());
        }
    }
    for queue in &changes.0 {
        assert_eq!(queue.reads.get(), MAX_FRAMES as usize);
    }
    if fault == Fault::None {
        data.numInputs = 0;
        data.numOutputs = 0;
        data.inputs = null_mut();
        data.outputs = null_mut();
        // SAFETY: no audio tables, same two fully populated queues.
        assert_eq!(
            measured(|| unsafe { audio.process(&raw mut data) }),
            kResultOk
        );
        assert_eq!(OBSERVED.take(), None);
        for queue in &changes.0 {
            assert_eq!(queue.reads.get(), 2 * MAX_FRAMES as usize);
        }
    }
}

fn configured(mode: i32) -> ComWrapper<Effect<TestExport>> {
    let owner = ComWrapper::new(Effect::<TestExport>::new());
    let component = owner.as_com_ref::<IComponent>().unwrap();
    let audio = owner.as_com_ref::<IAudioProcessor>().unwrap();
    let mut setup = ProcessSetup {
        processMode: mode,
        symbolicSampleSize: F64,
        maxSamplesPerBlock: i32::try_from(MAX_FRAMES).unwrap(),
        sampleRate: 48_000.0,
    };
    // SAFETY: owner lives through all calls. The fixture ignores the context.
    unsafe {
        assert_eq!(component.initialize(null_mut()), kResultOk);
        assert_eq!(audio.setupProcessing(&raw mut setup), kResultOk);
        assert_eq!(component.activateBus(0, 0, 1, 1), kResultOk);
    }
    owner
}

#[test]
fn stop_retains_normal_and_failed_processors_until_control_deactivation() {
    for mode in [OFFLINE, REALTIME, PREFETCH] {
        lifecycle(mode);
    }
}

fn lifecycle(mode: i32) {
    let owner = configured(mode);
    let component = owner.as_com_ref::<IComponent>().unwrap();
    for fault in [Fault::None, Fault::Return, Fault::Panic, Fault::None] {
        let before = (PROCESSORS.get(), PAYLOADS.get());
        // SAFETY: the preceding activation is inactive and no worker is live.
        assert_eq!(unsafe { component.setActive(1) }, kResultOk);
        thread::scope(|scope| {
            scope.spawn(|| {
                let audio = owner.as_com_ref::<IAudioProcessor>().unwrap();
                // SAFETY: the parent retains the object and waits for stop.
                unsafe {
                    assert_eq!(measured(|| audio.setProcessing(1)), kResultOk);
                    if fault == Fault::None && mode != OFFLINE {
                        block(
                            &audio,
                            fault,
                            if mode == REALTIME { PREFETCH } else { REALTIME },
                        );
                    }
                    block(&audio, fault, mode);
                    assert_eq!(measured(|| audio.setProcessing(0)), kResultOk);
                    if fault != Fault::None {
                        assert_eq!(measured(|| audio.setProcessing(1)), kResultFalse);
                    }
                }
                assert_eq!((PROCESSORS.get(), PAYLOADS.get()), (0, 0));
            });
        });
        assert_eq!((PROCESSORS.get(), PAYLOADS.get()), before);
        // SAFETY: the worker has stopped and joined.
        assert_eq!(unsafe { component.setActive(0) }, kResultOk);
        assert_eq!(PROCESSORS.get(), before.0 + 1);
        assert_eq!(
            PAYLOADS.get(),
            before.1 + usize::from(fault == Fault::Panic)
        );
    }
    // SAFETY: no active processor or remaining calls.
    assert_eq!(unsafe { component.terminate() }, kResultOk);
}

#[test]
fn last_control_reference_reclaims_abandoned_activation() {
    let owner = configured(REALTIME);
    let component = owner.as_com_ref::<IComponent>().unwrap();
    // SAFETY: configured, with the owning wrapper retained by this thread.
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    thread::scope(|scope| {
        scope.spawn(|| {
            let audio = owner.as_com_ref::<IAudioProcessor>().unwrap();
            // SAFETY: no conflicting calls; parent keeps the owner alive.
            assert_eq!(unsafe { audio.setProcessing(1) }, kResultOk);
            block(&audio, Fault::Panic, REALTIME);
            assert_eq!((PROCESSORS.get(), PAYLOADS.get()), (0, 0));
        });
    });
    // Simulate a host skipping stop/deactivation after an error. It must
    // still finish every call and release the final owner off audio.
    let last = owner.to_com_ptr::<IComponent>().unwrap();
    drop(owner);
    let before = (PROCESSORS.get(), PAYLOADS.get());
    drop(last);
    assert_eq!(
        (PROCESSORS.get(), PAYLOADS.get()),
        (before.0 + 1, before.1 + 1)
    );
}

#[test]
fn unexpected_unwind_closes_the_lane() {
    let lane = Lane::new(());
    assert_eq!(lane.call(|()| panic!("outside DSP")), kInternalError);
    assert_eq!(lane.call(|()| kResultOk), kResultFalse);
}
