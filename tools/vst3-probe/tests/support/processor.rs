//! Fixed stereo offline VST3 fixture. No factory or controller class.

#[path = "component_state.rs"]
mod component_state;

use std::{
    any::Any,
    cell::RefCell,
    mem::size_of,
    num::NonZeroU32,
    ops::Range,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::copy_nonoverlapping,
};

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    process::ProcessConfig,
    runtime::{BoundComponent, Component, Process, Processor},
    state::StateLimits,
};
use vst3::{
    Class, ComRef,
    Steinberg::{
        TBool,
        Vst::{
            AudioBusBuffers, BusDirection, IAudioProcessor, IAudioProcessorTrait, IComponent,
            IParameterChangesTrait, ProcessData, ProcessModes_::kOffline, ProcessSetup,
            SpeakerArrangement, SymbolicSampleSizes_::kSample64,
        },
        kInternalError, kInvalidArgument, kNotImplemented, kNotInitialized, kResultFalse,
        kResultOk, tresult,
    },
};

use super::projection::{Error, HostQueue, MAX_FRAMES, Projection};

const SLOTS: usize = MAX_FRAMES as usize;
// The generated C++ enum has platform-dependent signedness; the SDK fields are i32.
pub const OFFLINE: i32 = i32::from_ne_bytes(kOffline.to_ne_bytes());
pub const F64: i32 = i32::from_ne_bytes(kSample64.to_ne_bytes());

enum Phase {
    New,
    Configured(ProcessConfig),
    Active {
        config: ProcessConfig,
        started: bool,
    },
}

struct State<P: Processor> {
    projection: Projection<P>,
    phase: Phase,
    // One terminal payload, reclaimed after stopping on the fixture's control side.
    panic: Option<Box<dyn Any + Send>>,
}

/// Only the test host may call this object. All calls (including the fixture's
/// control operations) are serialized on one thread. The COM bindings do not
/// make this `RefCell`-backed implementation safe for concurrent callers.
pub struct AudioProcessor<C: Component> {
    bound: BoundComponent<C>,
    state: RefCell<State<C::Processor>>,
}

impl<C: Component> AudioProcessor<C>
where
    C::Processor: Process<f64>,
{
    pub fn new(definition: C, seed: bool) -> Self {
        let bound = BoundComponent::new(definition).unwrap();
        let runtime = if seed {
            super::instantiate(&bound, true)
        } else {
            bound.instantiate()
        };
        Self {
            bound,
            state: RefCell::new(State {
                projection: Projection::new(runtime),
                phase: Phase::New,
                panic: None,
            }),
        }
    }

    // The test host substitutes this for IComponent::setActive(true).
    pub fn activate(&self)
    where
        C::ActivationError: std::fmt::Debug,
    {
        let mut state = self.state.borrow_mut();
        assert!(state.panic.is_none(), "fixture caught a control-side panic");
        let Phase::Configured(config) = state.phase else {
            panic!("fixture must configure before activation");
        };
        state
            .projection
            .runtime
            .activate(&self.bound, config, DEFAULT_EFFECT_CONFIGURATION)
            .unwrap();
        state.phase = Phase::Active {
            config,
            started: false,
        };
    }

    #[cfg(feature = "native-host")]
    pub fn activate_restored(&self)
    where
        C::ActivationError: std::fmt::Debug,
    {
        let anchor =
            super::projection::trim_position(self.state.borrow().projection.runtime.parameters())
                .expect("admitted trim has a source presentation");
        self.activate();
        self.state.borrow_mut().projection.restore_anchor = Some(anchor);
    }

    pub fn deactivate(&self) {
        let mut state = self.state.borrow_mut();
        let Phase::Active {
            config,
            started: false,
        } = state.phase
        else {
            panic!("fixture must stop before deactivation");
        };
        state.projection.runtime.deactivate().unwrap();
        state.projection.restore_anchor = None;
        state.phase = Phase::Configured(config);
        let payload = state.panic.take();
        drop(state);
        drop(payload);
    }

    pub fn state_bytes(&self) -> Vec<u8> {
        self.state
            .borrow()
            .projection
            .runtime
            .encode_state(StateLimits::default())
            .unwrap()
    }
}

impl<C: Component + 'static> Class for AudioProcessor<C>
where
    C::Processor: Process<f64>,
{
    type Interfaces = (IAudioProcessor, IComponent);
}

impl<C: Component> IAudioProcessorTrait for AudioProcessor<C>
where
    C::Processor: Process<f64>,
{
    unsafe fn setBusArrangements(
        &self,
        _: *mut SpeakerArrangement,
        _: i32,
        _: *mut SpeakerArrangement,
        _: i32,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn getBusArrangement(
        &self,
        _: BusDirection,
        _: i32,
        _: *mut SpeakerArrangement,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn canProcessSampleSize(&self, size: i32) -> tresult {
        if size == F64 { kResultOk } else { kResultFalse }
    }

    unsafe fn getLatencySamples(&self) -> u32 {
        0
    }

    unsafe fn getTailSamples(&self) -> u32 {
        0
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        if !aligned(setup) {
            return kInvalidArgument;
        }
        // SAFETY: The serialized host supplied an initialized readable SDK descriptor.
        let setup = unsafe { setup.read() };
        if setup.processMode != OFFLINE || setup.symbolicSampleSize != F64 {
            return kInvalidArgument;
        }
        let Some(max) = u32::try_from(setup.maxSamplesPerBlock)
            .ok()
            .filter(|n| *n <= MAX_FRAMES)
            .and_then(NonZeroU32::new)
        else {
            return kInvalidArgument;
        };
        let Ok(config) = ProcessConfig::new(setup.sampleRate, None, max, max.get()) else {
            return kInvalidArgument;
        };
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return kResultFalse;
        };
        if state.panic.is_some() || matches!(state.phase, Phase::Active { .. }) {
            return kResultFalse;
        }
        state.phase = Phase::Configured(config);
        kResultOk
    }

    unsafe fn setProcessing(&self, started: TBool) -> tresult {
        if started > 1 {
            return kInvalidArgument;
        }
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return kResultFalse;
        };
        let Phase::Active { config, .. } = state.phase else {
            return kNotInitialized;
        };
        if started != 0
            && (state.panic.is_some() || state.projection.runtime.check_processing().is_err())
        {
            return kResultFalse;
        }
        state.phase = Phase::Active {
            config,
            started: started != 0,
        };
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return kResultFalse;
        };
        let Phase::Active {
            config,
            started: true,
        } = state.phase
        else {
            return kNotInitialized;
        };
        if state.panic.is_some() || state.projection.runtime.check_processing().is_err() {
            return kResultFalse;
        }
        // SAFETY: Only the serialized test host calls this ABI. See `render`
        // for its pointer, borrowing and foreign-callback contract.
        let outcome = catch_unwind(AssertUnwindSafe(|| unsafe {
            render(&mut state.projection, config.max_frames().get(), data)
        }));
        match outcome {
            Ok(Ok(())) => kResultOk,
            Ok(Err(status)) => status,
            Err(payload) => {
                state.panic = Some(payload);
                kInternalError
            }
        }
    }
}

/// # Safety
/// For the duration of this call the host must keep the descriptor, accepted
/// bus/slot tables, queue objects, and sample storage live. Valid-shaped raw
/// pointers must have the provenance and extent claimed by the descriptor.
/// Inputs are initialized. Outputs (including output silence flags) have
/// exclusive write access; metadata and queue storage are disjoint from audio.
/// Foreign methods are synchronous, do not unwind or reenter, and do not
/// access the caller's runtime or buffers. Numeric and overlap checks cannot
/// establish those host obligations. No host pointer escapes the call.
unsafe fn render<P: Process<f64>>(
    projection: &mut Projection<P>,
    max: u32,
    data: *mut ProcessData,
) -> Result<(), tresult> {
    if !aligned(data) {
        return Err(kInvalidArgument);
    }
    // SAFETY: Initialized host descriptor for this call, copied before visiting tables.
    let data = unsafe { data.read() };
    let frames = usize::try_from(data.numSamples).map_err(|_| kInvalidArgument)?;
    if data.processMode != OFFLINE
        || data.symbolicSampleSize != F64
        || frames == 0
        || frames > max as usize
        || data.numInputs != 1
        || data.numOutputs != 1
        || !data.inputEvents.is_null()
    {
        return Err(kInvalidArgument);
    }
    // SAFETY: The validated shape selects exactly one f64 stereo bus per table;
    // the host provides the live descriptor and slot extents for that shape.
    let (inputs, outputs) = unsafe { (slots(data.inputs)?, slots(data.outputs)?) };
    validate_aliases(inputs, outputs, frames)?;
    // SAFETY: Live callable VST3 objects with stable queue data for this block.
    let queue = unsafe { host_queue(&data)? };
    // Two bounded copies avoid constructing Rust references into foreign audio.
    // Publish neither output samples nor output metadata until DSP succeeds.
    let mut samples = [[0.0_f64; SLOTS]; 2];
    for (input, scratch) in inputs.into_iter().zip(&mut samples) {
        // SAFETY: Initialized input extent is a host obligation. The scratch
        // allocation is independent of every host pointer.
        unsafe { copy_nonoverlapping(input, scratch.as_mut_ptr(), frames) };
    }
    projection
        .process(
            queue,
            samples.each_mut().map(|channel| &mut channel[..frames]),
        )
        .map_err(|error| {
            if matches!(error, Error::Runtime(_)) {
                kResultFalse
            } else {
                kInvalidArgument
            }
        })?;
    for (scratch, output) in samples.iter().zip(outputs) {
        // SAFETY: Exclusive output extent was supplied by the host. Each range
        // passed whole-topology validation; the source is independent scratch.
        unsafe { copy_nonoverlapping(scratch.as_ptr(), output, frames) };
    }
    // SAFETY: The output descriptor remains live and writable, separate from samples.
    unsafe { (&raw mut (*data.outputs).silenceFlags).write(0) };
    Ok(())
}

fn aligned<T>(ptr: *mut T) -> bool {
    !ptr.is_null() && ptr.is_aligned()
}

unsafe fn slots(bus: *mut AudioBusBuffers) -> Result<[*mut f64; 2], tresult> {
    if !aligned(bus) {
        return Err(kInvalidArgument);
    }
    // SAFETY: The accepted bus count is one. Its initialized descriptor is live.
    let bus = unsafe { bus.read() };
    if bus.numChannels != 2 {
        return Err(kInvalidArgument);
    }
    // SAFETY: The caller checked kSample64 before interpreting the tagged union.
    let slots = unsafe { bus.__field0.channelBuffers64 };
    if !aligned(slots) {
        return Err(kInvalidArgument);
    }
    // SAFETY: The host supplies two initialized slots after stereo shape admission.
    Ok(unsafe { slots.cast::<[*mut f64; 2]>().read() })
}

fn sample_range(ptr: *mut f64, frames: usize) -> Result<Range<usize>, tresult> {
    if !aligned(ptr) {
        return Err(kInvalidArgument);
    }
    let start = ptr.addr();
    let end = start
        .checked_add(frames * size_of::<f64>())
        .ok_or(kInvalidArgument)?;
    Ok(start..end)
}

fn validate_aliases(
    inputs: [*mut f64; 2],
    outputs: [*mut f64; 2],
    frames: usize,
) -> Result<(), tresult> {
    let inputs = [
        sample_range(inputs[0], frames)?,
        sample_range(inputs[1], frames)?,
    ];
    let outputs = [
        sample_range(outputs[0], frames)?,
        sample_range(outputs[1], frames)?,
    ];
    let overlap = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
    if overlap(&outputs[0], &outputs[1]) {
        return Err(kInvalidArgument);
    }
    for (out_index, output) in outputs.iter().enumerate() {
        for (in_index, input) in inputs.iter().enumerate() {
            if overlap(input, output) && !(in_index == out_index && input == output) {
                return Err(kInvalidArgument);
            }
        }
    }
    Ok(())
}

unsafe fn host_queue(data: &ProcessData) -> Result<Option<HostQueue<'_>>, tresult> {
    let changes = data.inputParameterChanges;
    if changes.is_null() {
        return Ok(None);
    }
    if !aligned(changes) {
        return Err(kInvalidArgument);
    }
    // SAFETY: The host lends a live vtable and object for this call only.
    let changes = unsafe { ComRef::from_raw_unchecked(changes) };
    // SAFETY: Read calls are legal synchronously on this thread.
    match unsafe { changes.getParameterCount() } {
        0 => Ok(None),
        1 => {
            // SAFETY: Queue 0 exists according to the list; verify its returned pointer shape.
            let queue = unsafe { changes.getParameterData(0) };
            if !aligned(queue) {
                return Err(kInvalidArgument);
            }
            // SAFETY: The queue owner keeps it live until this process call ends.
            Ok(Some(unsafe {
                HostQueue::borrow(ComRef::from_raw_unchecked(queue))
            }))
        }
        _ => Err(kInvalidArgument),
    }
}
