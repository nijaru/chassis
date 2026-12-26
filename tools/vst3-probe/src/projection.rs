//! Continuous trim and stepped bypass for the stereo fixture.

use chassis_runtime::{
    audio::{AudioPortIndex, MAIN_INPUT, MAIN_OUTPUT},
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents},
    buffer::{ChannelBuffer, InputEndpoint, OutputEndpoint},
    process::{ProcessContext, ProcessMode},
    runtime::{InstanceProcessError, InstanceRuntime, Process, Processor},
    transport::TransportSnapshot,
};
use vst3::{
    ComRef,
    Steinberg::{
        Vst::{IParamValueQueue, IParamValueQueueTrait, ParamID},
        kResultOk,
    },
};

use super::{MAX_FRAMES, controls::Controls};
pub const TRIM_ID: ParamID = 7002;
pub const BYPASS_ID: ParamID = 7003;
pub const MAX_EVENTS: u32 = 2 * MAX_FRAMES;

// Match the runtime's Boolean normalization for controller, flush and audio.
pub fn bypass_on(normalized: f64) -> bool {
    normalized >= 0.5
}

#[derive(Default)]
pub struct Queues<'a> {
    trim: Option<HostQueue<'a>>,
    bypass: Option<HostQueue<'a>>,
}

impl<'a> Queues<'a> {
    pub fn insert(&mut self, queue: HostQueue<'a>) -> Result<(), Error> {
        // SAFETY: the caller lends the queue for this block.
        let slot = match unsafe { queue.0.getParameterId() } {
            TRIM_ID => &mut self.trim,
            BYPASS_ID => &mut self.bypass,
            _ => return Err(Error::WrongParameter),
        };
        if slot.is_some() {
            return Err(Error::WrongParameter);
        }
        *slot = Some(queue);
        Ok(())
    }
}

#[cfg_attr(all(test, not(feature = "native-host")), allow(dead_code))]
pub(super) fn trim_position(store: &chassis_runtime::parameters::ParameterStore) -> Option<f64> {
    let trim = store.float_parameter("trim").ok()?.index();
    store.normalized_value(trim).ok()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    AudioShape,
    WrongParameter,
    PointCount,
    PointRead,
    InvalidPoint,
    MissingAnchor,
    Runtime(InstanceProcessError),
}

/// A synchronous host borrow; never retain it or acquire/release a COM owner on audio.
pub struct HostQueue<'a>(ComRef<'a, IParamValueQueue>);

impl<'a> HostQueue<'a> {
    /// # Safety
    /// The queue's VST3 methods must be callable on this thread, without
    /// unwinding or reentering the projection. Its contents must remain stable
    /// across the read. Methods must not access the runtime or audio slices
    /// borrowed by the caller. `getPoint` must honor the SDK's out parameters
    /// and not retain the two pointers.
    pub unsafe fn borrow(queue: ComRef<'a, IParamValueQueue>) -> Self {
        Self(queue)
    }

    fn read(&self, index: i32, frames: u32) -> Result<(u32, f64), Error> {
        let mut offset = -1;
        let mut value = f64::NAN;
        // SAFETY: The host borrow promises valid synchronous calls and the two
        // out slots are writable and distinct for the duration of this call.
        if unsafe { self.0.getPoint(index, &raw mut offset, &raw mut value) } != kResultOk {
            return Err(Error::PointRead);
        }
        let offset = u32::try_from(offset).map_err(|_| Error::InvalidPoint)?;
        if offset >= frames || !(0.0..=1.0).contains(&value) {
            return Err(Error::InvalidPoint);
        }
        Ok((offset, value))
    }

    fn visit(
        &self,
        offsets: u32,
        mut point: impl FnMut(u32, f64) -> Result<(), Error>,
    ) -> Result<(), Error> {
        // SAFETY: The host borrow promises the read method is callable here.
        let count = unsafe { self.0.getPointCount() };
        if u32::try_from(count)
            .ok()
            .is_none_or(|count| count > offsets)
        {
            return Err(Error::PointCount);
        }
        let mut previous = None;
        for index in 0..count {
            let (offset, value) = self.read(index, offsets)?;
            if previous.is_some_and(|prior| offset <= prior) {
                return Err(Error::InvalidPoint);
            }
            point(offset, value)?;
            previous = Some(offset);
        }
        Ok(())
    }

    fn endpoint(&self, offsets: u32) -> Result<Option<f64>, Error> {
        let mut last = None;
        self.visit(offsets, |_, value| {
            last = Some(value);
            Ok(())
        })?;
        Ok(last)
    }
}

pub struct Projection<P: Processor> {
    pub runtime: InstanceRuntime<P>,
    // A newly agreed host position after restore, not preceding DSP history.
    pub restore_anchor: Option<f64>,
    pub(super) controls: Controls,
    events: Vec<ParameterEvent>,
    pub(super) sidechain: Option<AudioPortIndex>,
    input: AudioPortIndex,
    output: AudioPortIndex,
}

impl<P: Processor> Projection<P> {
    pub fn new(runtime: InstanceRuntime<P>) -> Self {
        // Setup for the known trim/bypass fixture and its exact stereo layout.
        let controls = Controls::bind(runtime.parameters());
        let input = runtime.schema().audio_port_index(&MAIN_INPUT).unwrap();
        let output = runtime.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
        Self {
            runtime,
            restore_anchor: None,
            sidechain: None,
            controls,
            events: Vec::new(),
            input,
            output,
        }
    }

    pub fn prepare(&mut self, max_frames: u32) {
        self.events.clear();
        self.events.reserve_exact(2 * max_frames as usize);
    }

    pub fn flush(&mut self, queues: Queues<'_>, frames: u32) -> Result<(), Error> {
        // A zero-frame flush admits only offset zero. There is no DSP frame.
        let offsets = frames.max(1);
        let endpoint = |queue: Option<HostQueue<'_>>| {
            queue
                .map(|q| q.endpoint(offsets))
                .transpose()
                .map(Option::flatten)
        };
        let trim = endpoint(queues.trim)?;
        let bypass = endpoint(queues.bypass)?;
        // Complete every foreign read before changing either control. Trim is
        // the sole fallible mapping. The Boolean slot was resolved at binding.
        let mut parameters = self.runtime.parameters_mut();
        if let Some(value) = trim {
            parameters
                .set_normalized_index(self.controls.trim, value)
                .map_err(|_| Error::InvalidPoint)?;
            self.restore_anchor = None;
        }
        if let Some(value) = bypass {
            parameters
                .set_event_value(
                    self.controls.bypass,
                    ParameterEventValue::Boolean(bypass_on(value)),
                )
                .expect("bound Boolean slot");
        }
        Ok(())
    }

    pub fn process<S>(
        &mut self,
        mode: ProcessMode,
        queues: Queues<'_>,
        [left, right]: [&mut [S]; 2],
        auxiliary: Option<[&[S]; 2]>,
    ) -> Result<(), Error>
    where
        P: Process<S>,
    {
        let frames = u32::try_from(left.len()).map_err(|_| Error::AudioShape)?;
        if frames == 0
            || frames > MAX_FRAMES
            || left.len() != right.len()
            || self.events.capacity() < 2 * left.len()
        {
            return Err(Error::AudioShape);
        }
        let events = &mut self.events;
        events.clear();
        if let Some(queue) = queues.trim {
            let anchor = self
                .runtime
                .parameters()
                .normalized_coordinate(self.controls.trim)
                .map_err(|_| Error::WrongParameter)?
                .or(self.restore_anchor);
            queue.visit(frames, |offset, value| {
                if events.is_empty() && offset != 0 {
                    // Interpolate from sample -1 in the source domain. Offset
                    // zero was absent, so synthesis stays inside the frame cap.
                    let anchor = anchor.ok_or(Error::MissingAnchor)?;
                    let zero = anchor + (value - anchor) / f64::from(offset + 1);
                    events.push(ParameterEvent::normalized_set(0, self.controls.trim, zero));
                }
                events.push(if events.is_empty() {
                    ParameterEvent::normalized_set(offset, self.controls.trim, value)
                } else {
                    ParameterEvent::normalized_linear(offset, self.controls.trim, value)
                });
                Ok(())
            })?;
        }
        let has_trim = !events.is_empty();
        if let Some(queue) = queues.bypass {
            queue.visit(frames, |offset, value| {
                events.push(ParameterEvent::set(
                    offset,
                    self.controls.bypass,
                    ParameterEventValue::Boolean(bypass_on(value)),
                ));
                Ok(())
            })?;
            // Each queue has unique offsets. The secondary key makes matching
            // offsets deterministic regardless of the host's queue order.
            if has_trim {
                events
                    .sort_unstable_by_key(|e| (e.offset(), e.parameter() == self.controls.bypass));
            }
        }
        let event_view =
            ParameterEvents::new(events, frames, MAX_EVENTS).map_err(|_| Error::InvalidPoint)?;
        let channel = |index, samples| {
            ChannelBuffer::in_place(
                InputEndpoint::new(self.input, index),
                OutputEndpoint::new(self.output, index),
                samples,
                frames,
            )
            .map_err(|_| Error::AudioShape)
        };
        let mut main = [channel(0, left)?, channel(1, right)?];
        let context = ProcessContext::new(mode, &TransportSnapshot::UNKNOWN, event_view);
        match (self.sidechain, auxiliary) {
            (None, None) => self.runtime.process(frames, context, &mut main),
            (Some(port), Some([a, b])) => {
                let input = |index, samples| {
                    ChannelBuffer::input_only(InputEndpoint::new(port, index), samples, frames)
                        .map_err(|_| Error::AudioShape)
                };
                let [left, right] = main;
                self.runtime.process(
                    frames,
                    context,
                    &mut [left, right, input(0, a)?, input(1, b)?],
                )
            }
            _ => return Err(Error::AudioShape),
        }
        .map_err(Error::Runtime)?;
        if has_trim {
            // Successful automation publishes its own exact source coordinate.
            self.restore_anchor = None;
        }
        Ok(())
    }
}
