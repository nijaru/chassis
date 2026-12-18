//! Reusable serial execution for active stereo runtime instances.
//!
//! Composition borrows caller-owned instances. It does not own component state,
//! create instances, or impose a graph or render timeline.

#[cfg(feature = "shared-preparation")]
pub mod parallel;

use core::{fmt, num::NonZeroU32};

use crate::{
    audio::{
        AudioEndpointError, AudioPortDirection, AudioPortRole, ChannelLayout,
        ResolvedAudioIoConfiguration,
    },
    buffer::ChannelBuffer,
    process::{ProcessBlockError, ProcessContext},
    runtime::{InstanceLifecycleError, InstanceProcessError, InstanceRuntime, Process},
};

mod sealed {
    pub trait Sealed<S> {}
}

/// One active stereo processor that can run as a serial-chain stage.
///
/// Implemented only by [`InstanceRuntime`] for processors that accept the
/// chain's sample type. The stage must have exactly one active main stereo
/// input and one active main stereo output. Stage DSP receives disjoint input
/// and output slices; callers provide the final in-place buffers.
pub trait StereoStage<S>: sealed::Sealed<S> {
    /// Return the active sample rate and maximum frame count after checking
    /// that this stage can participate in a stereo serial chain.
    ///
    /// # Errors
    /// Returns an inactive or failed lifecycle error. A stereo mismatch is
    /// reported as [`InstanceProcessError::InvalidAudioEndpoint`].
    fn serial_stereo_bounds(&self) -> Result<(f64, NonZeroU32), InstanceProcessError>;

    /// Process one block from disjoint input slices into output slices.
    ///
    /// # Errors
    /// Returns the same validation and product errors as [`InstanceRuntime::process`].
    fn process_serial_stereo(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        input: [&[S]; 2],
        output: [&mut [S]; 2],
    ) -> Result<(), InstanceProcessError>;
}

impl<S, P> sealed::Sealed<S> for InstanceRuntime<P> where P: Process<S> {}

impl<S, P> StereoStage<S> for InstanceRuntime<P>
where
    P: Process<S>,
{
    fn serial_stereo_bounds(&self) -> Result<(f64, NonZeroU32), InstanceProcessError> {
        self.check_processing().map_err(|error| match error {
            InstanceLifecycleError::NotActive => InstanceProcessError::NotActive,
            InstanceLifecycleError::ActivationFailed => InstanceProcessError::ActivationFailed,
        })?;
        let active = self.active_audio().ok_or(InstanceProcessError::NotActive)?;
        stereo_endpoints(active).ok_or(InstanceProcessError::InvalidAudioEndpoint(
            AudioEndpointError::IncompleteTopology {
                expected: 2,
                actual: active.active_ports().count(),
            },
        ))?;
        let config = self
            .active_config()
            .ok_or(InstanceProcessError::NotActive)?
            .process();
        Ok((config.sample_rate(), config.max_frames()))
    }

    fn process_serial_stereo(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        input: [&[S]; 2],
        output: [&mut [S]; 2],
    ) -> Result<(), InstanceProcessError> {
        let active = self.active_audio().ok_or(InstanceProcessError::NotActive)?;
        let (input_port, output_port) = stereo_endpoints(active).ok_or(
            InstanceProcessError::InvalidAudioEndpoint(AudioEndpointError::IncompleteTopology {
                expected: 2,
                actual: active.active_ports().count(),
            }),
        )?;
        let [left_input, right_input] = input;
        let [left_output, right_output] = output;
        let frames = usize::try_from(frame_count).map_err(|_| {
            InstanceProcessError::InvalidBlock(ProcessBlockError::FrameCountNotRepresentable)
        })?;
        let mut channels = [
            separate_channel(
                input_port,
                output_port,
                0,
                left_input,
                left_output,
                frames,
                frame_count,
            )?,
            separate_channel(
                input_port,
                output_port,
                1,
                right_input,
                right_output,
                frames,
                frame_count,
            )?,
        ];
        self.process(frame_count, context, &mut channels)
    }
}

#[allow(clippy::too_many_arguments)]
fn separate_channel<'s, S>(
    input_port: crate::audio::AudioPortIndex,
    output_port: crate::audio::AudioPortIndex,
    channel: u32,
    input: &'s [S],
    output: &'s mut [S],
    frames: usize,
    frame_count: u32,
) -> Result<ChannelBuffer<'s, S>, InstanceProcessError> {
    let available = input.len().min(output.len());
    if input.len() < frames || output.len() < frames {
        return Err(InstanceProcessError::InvalidBlock(
            ProcessBlockError::BufferFrameCountMismatch {
                expected: frames,
                actual: available,
            },
        ));
    }
    ChannelBuffer::separate(
        crate::buffer::InputEndpoint::new(input_port, channel),
        &input[..frames],
        crate::buffer::OutputEndpoint::new(output_port, channel),
        &mut output[..frames],
        frame_count,
    )
    .map_err(|_| {
        InstanceProcessError::InvalidBlock(ProcessBlockError::BufferFrameCountMismatch {
            expected: frames,
            actual: available,
        })
    })
}

fn stereo_endpoints(
    resolved: &ResolvedAudioIoConfiguration,
) -> Option<(crate::audio::AudioPortIndex, crate::audio::AudioPortIndex)> {
    let mut ports = resolved.active_ports();
    let first = ports.next()?;
    let second = ports.next()?;
    if ports.next().is_some()
        || first.role() != AudioPortRole::Main
        || second.role() != AudioPortRole::Main
        || first.layout() != ChannelLayout::Stereo
        || second.layout() != ChannelLayout::Stereo
    {
        return None;
    }
    match (first.direction(), second.direction()) {
        (AudioPortDirection::Input, AudioPortDirection::Output) => {
            Some((first.index(), second.index()))
        }
        (AudioPortDirection::Output, AudioPortDirection::Input) => {
            Some((second.index(), first.index()))
        }
        _ => None,
    }
}

/// Failure constructing or processing a serial stereo chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SerialChainError {
    /// No stages were supplied.
    EmptyStages,
    /// One stage is inactive.
    StageInactive {
        /// Zero-based stage position.
        stage: usize,
    },
    /// One stage ended after a processing failure.
    StageFailed {
        /// Zero-based stage position.
        stage: usize,
    },
    /// One stage is not exactly an active main stereo effect.
    StageNotStereo {
        /// Zero-based stage position.
        stage: usize,
    },
    /// One stage's sample rate differs from the first stage's.
    SampleRateMismatch {
        /// Zero-based stage position.
        stage: usize,
    },
    /// Fixed scratch could not be allocated at setup.
    ScratchAllocation,
    /// A prior stage failure may have advanced earlier histories.
    Poisoned,
    /// The block exceeds the minimum active frame capacity of all stages.
    FrameCountExceedsCapacity {
        /// Requested frame count.
        actual: u32,
        /// Prepared maximum frame count.
        maximum: u32,
    },
    /// The number of contexts does not match the number of stages.
    StageCountMismatch {
        /// Number of prepared stages.
        expected: usize,
        /// Number of supplied contexts.
        actual: usize,
    },
    /// One context describes a different frame count than the block.
    ContextFrameCountMismatch {
        /// Zero-based stage position.
        stage: usize,
    },
    /// One context uses a different scheduling mode than the first stage.
    SchedulingModeMismatch {
        /// Zero-based stage position.
        stage: usize,
    },
    /// A caller channel length differs from the block frame count.
    AudioLengthMismatch {
        /// Zero-based stereo channel.
        channel: usize,
        /// Requested frame count.
        expected: usize,
        /// Supplied sample length.
        actual: usize,
    },
    /// A stage rejected the block or its DSP failed.
    Stage {
        /// Zero-based stage position.
        stage: usize,
        /// Runtime failure reported by that stage.
        error: InstanceProcessError,
    },
}

impl fmt::Display for SerialChainError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyStages => formatter.write_str("a serial chain needs at least one stage"),
            Self::StageInactive { stage } => {
                write!(formatter, "serial stage {stage} is inactive")
            }
            Self::StageFailed { stage } => {
                write!(formatter, "serial stage {stage} activation ended")
            }
            Self::StageNotStereo { stage } => {
                write!(
                    formatter,
                    "serial stage {stage} is not a main stereo effect"
                )
            }
            Self::SampleRateMismatch { stage } => {
                write!(
                    formatter,
                    "serial stage {stage} uses a different sample rate"
                )
            }
            Self::ScratchAllocation => formatter.write_str("serial scratch allocation failed"),
            Self::Poisoned => formatter.write_str(
                "serial chain stopped after a stage failure; earlier histories may have advanced",
            ),
            Self::FrameCountExceedsCapacity { actual, maximum } => write!(
                formatter,
                "serial block has {actual} frames but scratch holds {maximum}"
            ),
            Self::StageCountMismatch { expected, actual } => write!(
                formatter,
                "serial chain has {expected} stages but received {actual} contexts"
            ),
            Self::ContextFrameCountMismatch { stage } => {
                write!(
                    formatter,
                    "serial context {stage} describes another block size"
                )
            }
            Self::SchedulingModeMismatch { stage } => {
                write!(
                    formatter,
                    "serial context {stage} uses another scheduling mode"
                )
            }
            Self::AudioLengthMismatch {
                channel,
                expected,
                actual,
            } => write!(
                formatter,
                "serial channel {channel} has {actual} samples but the block expects {expected}"
            ),
            Self::Stage { stage, error } => {
                write!(formatter, "serial stage {stage} failed: {error}")
            }
        }
    }
}

impl std::error::Error for SerialChainError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Stage { error, .. } => Some(error),
            _ => None,
        }
    }
}

/// Setup-prepared serial execution over borrowed active stereo instances.
///
/// The chain allocates two fixed scratch buffers for its construction lifetime.
/// Stage DSP reads and writes disjoint slices inside those buffers. Caller audio
/// is copied in at admission and copied back only after every stage succeeds.
/// A stage admission rejection or DSP failure poisons the chain because earlier
/// stages may already have advanced; drop it before retrying with fresh
/// processing histories. Chain-level validation errors before stage execution
/// do not poison it.
pub struct SerialChain<'a, S> {
    stages: Vec<&'a mut dyn StereoStage<S>>,
    scratch: [Vec<S>; 2],
    capacity: NonZeroU32,
    failed: bool,
}

impl<'a, S> SerialChain<'a, S>
where
    S: Copy + Default,
{
    /// Validate active stages and prepare fixed scratch for the shared capacity.
    ///
    /// Every stage must be active, use the same sample rate, and expose exactly
    /// one main stereo input and one main stereo output with no other active
    /// audio ports. Capacity is the minimum maximum frame count across stages.
    /// A stage with an unavailable required sidechain cannot join this chain.
    ///
    /// # Errors
    /// Returns a [`SerialChainError`] for an empty list, an unusable stage, a
    /// sample-rate mismatch, or scratch allocation failure.
    pub fn new<I>(input: I) -> Result<Self, SerialChainError>
    where
        I: IntoIterator<Item = &'a mut dyn StereoStage<S>>,
    {
        let mut stages = Vec::new();
        let mut expected_rate = None;
        let mut capacity: Option<NonZeroU32> = None;
        for (index, stage) in input.into_iter().enumerate() {
            let (rate, maximum) = stage
                .serial_stereo_bounds()
                .map_err(|error| stage_error(index, error))?;
            match expected_rate {
                None => expected_rate = Some(rate.to_bits()),
                Some(expected) if expected != rate.to_bits() => {
                    return Err(SerialChainError::SampleRateMismatch { stage: index });
                }
                Some(_) => {}
            }
            capacity = Some(capacity.map_or(maximum, |current| current.min(maximum)));
            stages.push(stage);
        }
        let capacity = capacity.ok_or(SerialChainError::EmptyStages)?;
        let elements = usize::try_from(capacity.get())
            .ok()
            .and_then(|frames| frames.checked_mul(2))
            .ok_or(SerialChainError::ScratchAllocation)?;
        let mut first = Vec::new();
        let mut second = Vec::new();
        first
            .try_reserve_exact(elements)
            .map_err(|_| SerialChainError::ScratchAllocation)?;
        second
            .try_reserve_exact(elements)
            .map_err(|_| SerialChainError::ScratchAllocation)?;
        first.resize(elements, S::default());
        second.resize(elements, S::default());
        Ok(Self {
            stages,
            scratch: [first, second],
            capacity,
            failed: false,
        })
    }

    /// Process one stereo block through every stage in order.
    ///
    /// `contexts` supplies one context per stage, so callers route timed edits
    /// explicitly rather than replaying every stage's events everywhere. Every
    /// context must describe `frame_count` and the same scheduling mode. Each
    /// stage may request reactivation; this method does not replace or reset
    /// stages. Caller samples are unchanged when validation or a stage fails.
    /// Stage admission failures and DSP errors poison the chain; shape and
    /// scheduling validation before execution do not.
    ///
    /// # Errors
    /// Returns a [`SerialChainError`] for a poisoned chain, invalid block shape,
    /// or a stage failure. No block is retried and rollback is not attempted.
    ///
    /// # Panics
    /// Stage DSP and metadata panics propagate after the runtime marks that
    /// stage's activation failed. The chain is poisoned and should be dropped.
    pub fn process(
        &mut self,
        frame_count: u32,
        contexts: &[ProcessContext<'_>],
        audio: &mut [impl AsMut<[S]>; 2],
    ) -> Result<(), SerialChainError> {
        if self.failed {
            return Err(SerialChainError::Poisoned);
        }
        if frame_count > self.capacity.get() {
            return Err(SerialChainError::FrameCountExceedsCapacity {
                actual: frame_count,
                maximum: self.capacity.get(),
            });
        }
        if contexts.len() != self.stages.len() {
            return Err(SerialChainError::StageCountMismatch {
                expected: self.stages.len(),
                actual: contexts.len(),
            });
        }
        let mode = contexts[0].mode();
        for (stage, context) in contexts.iter().enumerate() {
            if context.parameter_events().frame_count() != frame_count
                || context.note_events().frame_count() != frame_count
                || context.midi_events().frame_count() != frame_count
            {
                return Err(SerialChainError::ContextFrameCountMismatch { stage });
            }
            if context.mode() != mode {
                return Err(SerialChainError::SchedulingModeMismatch { stage });
            }
        }
        let [left, right] = audio;
        let left = left.as_mut();
        let right = right.as_mut();
        let frames = usize::try_from(frame_count).map_err(|_| {
            SerialChainError::FrameCountExceedsCapacity {
                actual: frame_count,
                maximum: self.capacity.get(),
            }
        })?;
        for (channel, samples) in [&*left, &*right].into_iter().enumerate() {
            if samples.len() != frames {
                return Err(SerialChainError::AudioLengthMismatch {
                    channel,
                    expected: frames,
                    actual: samples.len(),
                });
            }
        }
        let capacity = usize::try_from(self.capacity.get())
            .map_err(|_| SerialChainError::ScratchAllocation)?;
        let Self {
            stages,
            scratch,
            capacity: _,
            failed,
        } = self;
        scratch[0][..frames].copy_from_slice(left);
        scratch[0][capacity..capacity + frames].copy_from_slice(right);
        let mut input = 0;
        for (index, stage) in stages.iter_mut().enumerate() {
            let output = 1 - input;
            let (first, second) = scratch.split_at_mut(1);
            let (input_buffer, output_buffer) = if input == 0 {
                (&first[0], &mut second[0])
            } else {
                (&second[0], &mut first[0])
            };
            let (input_head, input_tail) = input_buffer.split_at(capacity);
            let inputs = [&input_head[..frames], &input_tail[..frames]];
            let (output_head, output_tail) = output_buffer.split_at_mut(capacity);
            let outputs = [&mut output_head[..frames], &mut output_tail[..frames]];
            let result = {
                let mut poison = PoisonGuard {
                    failed,
                    armed: true,
                };
                let result =
                    stage.process_serial_stereo(frame_count, contexts[index], inputs, outputs);
                if result.is_ok() {
                    poison.armed = false;
                }
                result
            };
            if let Err(error) = result {
                return Err(SerialChainError::Stage {
                    stage: index,
                    error,
                });
            }
            input = output;
        }
        let result = &scratch[input];
        left.copy_from_slice(&result[..frames]);
        right.copy_from_slice(&result[capacity..capacity + frames]);
        Ok(())
    }
}

struct PoisonGuard<'a> {
    failed: &'a mut bool,
    armed: bool,
}

impl Drop for PoisonGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            *self.failed = true;
        }
    }
}

fn stage_error(stage: usize, error: InstanceProcessError) -> SerialChainError {
    match error {
        InstanceProcessError::NotActive => SerialChainError::StageInactive { stage },
        InstanceProcessError::ActivationFailed => SerialChainError::StageFailed { stage },
        InstanceProcessError::InvalidAudioEndpoint(_) => SerialChainError::StageNotStereo { stage },
        error => SerialChainError::Stage { stage, error },
    }
}
