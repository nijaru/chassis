//! Offline stereo translation shared with the in-process tests.
use super::{
    MAX_FRAMES,
    projection::{Error, HostQueue, Projection},
};
use chassis_runtime::runtime::Process;
use std::{ops::Range, ptr::copy_nonoverlapping};
use vst3::{
    ComRef,
    Steinberg::{
        Vst::{
            AudioBusBuffers, IParameterChangesTrait, ProcessData,
            ProcessModes_::kOffline,
            SymbolicSampleSizes_::{kSample32, kSample64},
        },
        kInvalidArgument, kResultFalse, tresult,
    },
};

const SLOTS: usize = MAX_FRAMES as usize;
// The generated C++ enum has platform-dependent signedness; the SDK fields are i32.
pub const OFFLINE: i32 = i32::from_ne_bytes(kOffline.to_ne_bytes());
pub const F32: i32 = i32::from_ne_bytes(kSample32.to_ne_bytes());
pub const F64: i32 = i32::from_ne_bytes(kSample64.to_ne_bytes());

/// # Safety
/// `FORMAT`, the channel pointer field and the exact SDK sample representation
/// must agree: the renderer uses `Self` for both overlap checks and raw copies.
pub(crate) unsafe trait Sample: Copy + Default {
    const FORMAT: i32;
    /// # Safety
    /// The descriptor must be tagged with this sample's format.
    unsafe fn channels(bus: &AudioBusBuffers) -> *mut *mut Self;
}
// SAFETY: kSample32 selects the SDK's float channel table.
unsafe impl Sample for f32 {
    const FORMAT: i32 = F32;
    unsafe fn channels(bus: &AudioBusBuffers) -> *mut *mut Self {
        // SAFETY: render checked the block's format before visiting any bus.
        unsafe { bus.__field0.channelBuffers32 }
    }
}
// SAFETY: kSample64 selects the SDK's double channel table.
unsafe impl Sample for f64 {
    const FORMAT: i32 = F64;
    unsafe fn channels(bus: &AudioBusBuffers) -> *mut *mut Self {
        // SAFETY: render checked the block's format before visiting any bus.
        unsafe { bus.__field0.channelBuffers64 }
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
pub(crate) unsafe fn render<S: Sample, P: Process<S>>(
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
        || data.symbolicSampleSize != S::FORMAT
        || frames == 0
        || frames > max as usize
        || frames > SLOTS
        || data.numInputs != super::INPUT_BUSES
        || data.numOutputs != 1
        || !data.inputEvents.is_null()
    {
        return Err(kInvalidArgument);
    }
    // SAFETY: The first entry of each validated table is the stereo main bus;
    // the host provides the live descriptor and slot extents for that shape.
    let (inputs, outputs) = unsafe { (slots::<S>(data.inputs)?, slots::<S>(data.outputs)?) };
    if super::INPUT_BUSES == 2 {
        // SAFETY: the package advertises a second stereo input. Its descriptor
        // and slots are required even while inactive. Never follow its samples.
        let _ = unsafe { slots::<S>(data.inputs.add(1))? };
    }
    validate_aliases(inputs, outputs, frames)?;
    // SAFETY: Live callable VST3 objects with stable queue data for this block.
    let queue = unsafe { host_queue(&data)? };
    // Two bounded copies avoid constructing Rust references into foreign audio.
    // Publish neither output samples nor output metadata until DSP succeeds.
    let mut samples = [[S::default(); SLOTS]; 2];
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

pub(crate) fn aligned<T>(ptr: *mut T) -> bool {
    !ptr.is_null() && ptr.is_aligned()
}

unsafe fn slots<S: Sample>(bus: *mut AudioBusBuffers) -> Result<[*mut S; 2], tresult> {
    if !aligned(bus) {
        return Err(kInvalidArgument);
    }
    // SAFETY: The caller has validated the table extent for this descriptor.
    let bus = unsafe { bus.read() };
    if bus.numChannels != 2 {
        return Err(kInvalidArgument);
    }
    // SAFETY: The caller checked S::FORMAT before interpreting the tagged union.
    let slots = unsafe { S::channels(&bus) };
    if !aligned(slots) {
        return Err(kInvalidArgument);
    }
    // SAFETY: The host supplies two initialized slots after stereo shape admission.
    Ok(unsafe { slots.cast::<[*mut S; 2]>().read() })
}

fn sample_range<S>(ptr: *mut S, frames: usize) -> Result<Range<usize>, tresult> {
    if !aligned(ptr) {
        return Err(kInvalidArgument);
    }
    let start = ptr.addr();
    let end = start
        .checked_add(frames * size_of::<S>())
        .ok_or(kInvalidArgument)?;
    Ok(start..end)
}

fn validate_aliases<S>(
    inputs: [*mut S; 2],
    outputs: [*mut S; 2],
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
