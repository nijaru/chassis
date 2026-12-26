//! Stereo translation shared with the in-process tests.
use super::{
    MAX_FRAMES,
    projection::{Error, HostQueue, Projection, Queues},
};
use chassis_runtime::{process::ProcessMode, runtime::Process};
use std::{ops::Range, ptr::copy_nonoverlapping};
use vst3::{
    ComRef,
    Steinberg::{
        Vst::{
            AudioBusBuffers, IParameterChangesTrait, ProcessData,
            ProcessModes_::{kOffline, kPrefetch, kRealtime},
            SymbolicSampleSizes_::{kSample32, kSample64},
        },
        kInvalidArgument, kResultFalse, tresult,
    },
};

// The generated C++ enum has platform-dependent signedness; the SDK fields are i32.
pub const OFFLINE: i32 = i32::from_ne_bytes(kOffline.to_ne_bytes());
pub const REALTIME: i32 = i32::from_ne_bytes(kRealtime.to_ne_bytes());
pub const PREFETCH: i32 = i32::from_ne_bytes(kPrefetch.to_ne_bytes());

// VST3 permits realtime <-> prefetch without another setup. Only the
// scheduling family is fixed for the activation, not the per-block mode.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModeFamily {
    Realtime,
    Offline,
}

impl ModeFamily {
    pub fn decode(raw: i32) -> Option<(Self, ProcessMode)> {
        match raw {
            REALTIME => Some((Self::Realtime, ProcessMode::Realtime)),
            PREFETCH => Some((Self::Realtime, ProcessMode::BufferedRealtime)),
            OFFLINE => Some((Self::Offline, ProcessMode::Offline)),
            _ => None,
        }
    }
}

pub const F32: i32 = i32::from_ne_bytes(kSample32.to_ne_bytes());
pub const F64: i32 = i32::from_ne_bytes(kSample64.to_ne_bytes());

/// # Safety
/// `FORMAT`, the channel pointer field and the exact SDK sample representation
/// must agree: the renderer uses `Self` for both overlap checks and raw copies.
pub(crate) unsafe trait Sample: Copy + Default + PartialEq {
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
/// Foreign methods are synchronous, do not unwind, and must not
/// access the caller's runtime or buffers. Numeric and overlap checks cannot
/// establish those host obligations. No host pointer escapes the call.
pub(crate) unsafe fn render<S: Sample, P: Process<S>>(
    projection: &mut Projection<P>,
    scratch: &mut [S],
    family: ModeFamily,
    data: *mut ProcessData,
) -> Result<(), tresult> {
    if !aligned(data) {
        return Err(kInvalidArgument);
    }
    // SAFETY: Initialized host descriptor for this call, copied before visiting tables.
    let data = unsafe { data.read() };
    let frames = u32::try_from(data.numSamples).map_err(|_| kInvalidArgument)?;
    let (requested, mode) = ModeFamily::decode(data.processMode).ok_or(kInvalidArgument)?;
    if requested != family
        || data.symbolicSampleSize != S::FORMAT
        || frames as usize > scratch.len() / 4
        || frames > MAX_FRAMES
        || !data.inputEvents.is_null()
    {
        return Err(kInvalidArgument);
    }
    // Hosts may omit both tables or supply the full topology with zero
    // channels on every bus. Reject partial shapes; do not follow any slots.
    let omitted = (data.numInputs, data.numOutputs) == (0, 0);
    let min_inputs = if projection.sidechain.is_some() { 2 } else { 1 };
    if !omitted
        && (!(min_inputs..=projection.input_buses).contains(&data.numInputs)
            || data.numOutputs != 1)
    {
        return Err(kInvalidArgument);
    }
    // SAFETY: the full tables have the validated extents if present.
    if omitted
        || unsafe { zero_channels(data.inputs, data.numInputs)? && zero_channels(data.outputs, 1)? }
    {
        // SAFETY: only synchronous parameter objects are borrowed, no audio.
        let queues = unsafe { host_queues(&data, projection.controls.ids)? };
        return projection
            .flush(queues, frames)
            .map_err(|_| kInvalidArgument);
    }
    if frames == 0 {
        return Err(kInvalidArgument);
    }
    let frames = frames as usize;
    // SAFETY: The first entry of each validated table is the stereo main bus;
    // the host provides the live descriptor and slot extents for that shape.
    let (inputs, outputs) = unsafe { (slots::<S>(data.inputs)?, slots::<S>(data.outputs)?) };
    let auxiliary = if projection.sidechain.is_some() {
        // SAFETY: active auxiliary requires two descriptors. Never read
        // inactive slots; the host may omit the trailing bus altogether.
        Some(unsafe { slots::<S>(data.inputs.add(1))? })
    } else {
        None
    };
    validate_aliases(inputs, auxiliary, outputs, frames)?;
    // SAFETY: Live callable VST3 objects with stable queue data for this block.
    let queues = unsafe { host_queues(&data, projection.controls.ids)? };
    // Two bounded copies avoid constructing Rust references into foreign audio.
    // Publish neither output samples nor output metadata until DSP succeeds.
    let (main, aux) = scratch.split_at_mut(2 * frames);
    let auxiliary = auxiliary.map(|slots| {
        let (a, b) = aux[..2 * frames].split_at_mut(frames);
        for (source, target) in slots.into_iter().zip([&mut *a, &mut *b]) {
            // SAFETY: admitted active inputs have initialized frame extents;
            // scratch is private to this processor lane.
            unsafe { copy_nonoverlapping(source, target.as_mut_ptr(), frames) };
        }
        [&*a, &*b]
    });
    let (left, right) = main.split_at_mut(frames);
    let mut samples = [left, right];
    for (input, scratch) in inputs.into_iter().zip(&mut samples) {
        // SAFETY: Initialized input extent is a host obligation. The scratch
        // allocation is independent of every host pointer.
        unsafe { copy_nonoverlapping(input, scratch.as_mut_ptr(), frames) };
    }
    projection
        .process(
            mode,
            queues,
            samples.each_mut().map(|channel| &mut channel[..frames]),
            auxiliary,
        )
        .map_err(|error| {
            if matches!(error, Error::Runtime(_)) {
                kResultFalse
            } else {
                kInvalidArgument
            }
        })?;
    let mut silence = 0;
    for (index, (scratch, output)) in samples.iter().zip(outputs).enumerate() {
        if scratch.iter().all(|&sample| sample == S::default()) {
            silence |= 1 << index;
        }
        // SAFETY: Exclusive output extent was supplied by the host. Each range
        // passed whole-topology validation; the source is independent scratch.
        unsafe { copy_nonoverlapping(scratch.as_ptr(), output, frames) };
    }
    // SAFETY: The output descriptor remains live and writable, separate from samples.
    unsafe { (&raw mut (*data.outputs).silenceFlags).write(silence) };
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
    auxiliary: Option<[*mut S; 2]>,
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
    for ptr in auxiliary.into_iter().flatten() {
        let side = sample_range(ptr, frames)?;
        if outputs.iter().any(|out| overlap(out, &side)) {
            return Err(kInvalidArgument);
        }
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

unsafe fn zero_channels(buses: *mut AudioBusBuffers, count: i32) -> Result<bool, tresult> {
    if !aligned(buses) {
        return Err(kInvalidArgument);
    }
    for index in 0..usize::try_from(count).map_err(|_| kInvalidArgument)? {
        // SAFETY: the host supplies the validated number of descriptors.
        if unsafe { (&raw const (*buses.add(index)).numChannels).read() } != 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

unsafe fn host_queues(
    data: &ProcessData,
    ids: super::controls::Bindings,
) -> Result<Queues<'_>, tresult> {
    let mut result = Queues::default();
    let changes = data.inputParameterChanges;
    if changes.is_null() {
        return Ok(result);
    }
    if !aligned(changes) {
        return Err(kInvalidArgument);
    }
    // SAFETY: The host lends a live vtable and object for this call only.
    let changes = unsafe { ComRef::from_raw_unchecked(changes) };
    // SAFETY: Read calls are legal synchronously on this thread.
    let count = unsafe { changes.getParameterCount() };
    if !(0..=2).contains(&count) {
        return Err(kInvalidArgument);
    }
    for index in 0..count {
        // SAFETY: The index is inside the host's declared list.
        let queue = unsafe { changes.getParameterData(index) };
        if !aligned(queue) {
            return Err(kInvalidArgument);
        }
        // SAFETY: the host keeps each queue stable until process returns.
        let queue = unsafe { HostQueue::borrow(ComRef::from_raw_unchecked(queue)) };
        result.insert(queue, ids).map_err(|_| kInvalidArgument)?;
    }
    Ok(result)
}
