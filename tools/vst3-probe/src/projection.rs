//! One continuous VST3 parameter projected into a bounded stereo runtime block.

use chassis_runtime::{
    audio::{AudioPortIndex, MAIN_INPUT, MAIN_OUTPUT},
    automation::{ParameterEvent, ParameterEvents},
    buffer::{ChannelBuffer, InputEndpoint, OutputEndpoint},
    parameters::ParameterIndex,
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

use super::MAX_FRAMES;
pub const TRIM_ID: ParamID = 7002;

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

    fn project(
        &self,
        frames: u32,
        trim: ParameterIndex,
        anchor: Option<f64>,
        events: &mut [ParameterEvent; MAX_FRAMES as usize],
    ) -> Result<usize, Error> {
        // SAFETY: The host borrow promises the read method is callable here.
        if unsafe { self.0.getParameterId() } != TRIM_ID {
            return Err(Error::WrongParameter);
        }
        // SAFETY: The host borrow promises the read method is callable here.
        let count = unsafe { self.0.getPointCount() };
        if u32::try_from(count).ok().is_none_or(|count| count > frames) {
            return Err(Error::PointCount);
        }
        let mut len = 0;
        let mut previous = None;
        for index in 0..count {
            let (offset, value) = self.read(index, frames)?;
            if let Some(previous) = previous {
                if offset <= previous {
                    return Err(Error::InvalidPoint);
                }
            } else if offset != 0 {
                // The VST3 source starts this segment at -1, not at 0.
                // Insert its sample-zero value in the *source* domain.
                let anchor = anchor.ok_or(Error::MissingAnchor)?;
                let zero = anchor + (value - anchor) / f64::from(offset + 1);
                events[len] = ParameterEvent::normalized_set(0, trim, zero);
                len += 1;
            }
            // Strict offsets in 0..frames bound the total to `frames` even
            // after inserting one point: offset zero was absent in that case.
            events[len] = if len == 0 {
                ParameterEvent::normalized_set(offset, trim, value)
            } else {
                ParameterEvent::normalized_linear(offset, trim, value)
            };
            len += 1;
            previous = Some(offset);
        }
        Ok(len)
    }
}

pub struct Projection<P: Processor> {
    pub runtime: InstanceRuntime<P>,
    // A newly agreed host position after restore, not preceding DSP history.
    pub restore_anchor: Option<f64>,
    trim: ParameterIndex,
    input: AudioPortIndex,
    output: AudioPortIndex,
}

impl<P: Processor> Projection<P> {
    pub fn new(runtime: InstanceRuntime<P>) -> Self {
        // Setup for the known trim/bypass fixture and its exact stereo layout.
        let trim = runtime
            .parameters()
            .float_parameter("trim")
            .unwrap()
            .index();
        let input = runtime.schema().audio_port_index(&MAIN_INPUT).unwrap();
        let output = runtime.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
        Self {
            runtime,
            restore_anchor: None,
            trim,
            input,
            output,
        }
    }

    pub fn process<S>(
        &mut self,
        queue: Option<HostQueue<'_>>,
        [left, right]: [&mut [S]; 2],
    ) -> Result<(), Error>
    where
        P: Process<S>,
    {
        let frames = u32::try_from(left.len()).map_err(|_| Error::AudioShape)?;
        if frames == 0 || frames > MAX_FRAMES || left.len() != right.len() {
            return Err(Error::AudioShape);
        }
        let mut events = [ParameterEvent::normalized_set(0, self.trim, 0.0); MAX_FRAMES as usize];
        let len = if let Some(queue) = queue {
            let anchor = self
                .runtime
                .parameters()
                .normalized_coordinate(self.trim)
                .map_err(|_| Error::WrongParameter)?
                .or(self.restore_anchor);
            queue.project(frames, self.trim, anchor, &mut events)?
        } else {
            0
        };
        let event_view = ParameterEvents::new(&events[..len], frames, MAX_FRAMES)
            .map_err(|_| Error::InvalidPoint)?;
        let channel = |index, samples| {
            ChannelBuffer::in_place(
                InputEndpoint::new(self.input, index),
                OutputEndpoint::new(self.output, index),
                samples,
                frames,
            )
            .map_err(|_| Error::AudioShape)
        };
        let mut channels = [channel(0, left)?, channel(1, right)?];
        let context = ProcessContext::new(
            ProcessMode::Offline,
            &TransportSnapshot::UNKNOWN,
            event_view,
        );
        self.runtime
            .process(frames, context, &mut channels)
            .map_err(Error::Runtime)?;
        if len != 0 {
            // Successful automation publishes its own exact source coordinate.
            self.restore_anchor = None;
        }
        Ok(())
    }
}
