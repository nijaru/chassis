//! Stereo execution, routing and latency compensation.
//!
//! Composition borrows caller-owned instances. It does not own component state,
//! create instances, or impose a graph or render timeline.

mod compensation;
pub use compensation::{CompensationError, StereoCompensation};

pub mod parallel;
pub mod routing;

use core::{fmt, num::NonZeroU32};

use crate::{
    audio::{
        AudioEndpointError, AudioPortDirection, AudioPortIndex, AudioPortRole, ChannelLayout,
        ResolvedAudioIoConfiguration,
    },
    automation::ParameterEvents,
    buffer::{ChannelBuffer, InputEndpoint},
    parameters::ParameterIndex,
    process::{ProcessBlockError, ProcessContext, ProcessMode},
    runtime::{
        InstanceLifecycleError, InstanceProcessError, InstanceRuntime, LatencySamples, Process,
        TailLength,
    },
    transport::TransportSnapshot,
};

use routing::{ParameterRoutes, RouteError};

mod sealed {
    pub trait Sealed<S> {
        fn stage_latency(&self) -> Option<super::LatencySamples>;
        fn stage_tail(&self) -> Option<super::TailLength>;
        fn stage_restart_requested(&self) -> bool;
        fn reset_stage(&mut self) -> Result<(), super::InstanceLifecycleError>;
    }
}

/// One active stereo processor that can run as a serial-chain stage.
///
/// Implemented only by [`InstanceRuntime`] for processors that accept the
/// chain's sample type. The stage must expose one active main stereo input and
/// output, optionally with one active stereo sidechain input when explicitly
/// routed by [`SerialChain::with_sidechain`] or [`SerialChain::with_routes`].
/// Stage DSP receives disjoint input and output slices; callers provide the
/// final in-place buffers.
pub trait StereoStage<S>: sealed::Sealed<S> {
    /// Return the active sample rate and maximum frame count when main-only.
    ///
    /// # Errors
    /// Returns an inactive or failed lifecycle error, or an endpoint error for
    /// any topology other than one main stereo input and output.
    fn serial_stereo_bounds(&self) -> Result<(f64, NonZeroU32), InstanceProcessError>;

    /// Return sample rate, maximum frame count and whether a sidechain input
    /// is active for a valid main stereo stage.
    ///
    /// # Errors
    /// Returns an inactive/failed lifecycle error or invalid endpoint topology.
    fn serial_stereo_layout(&self) -> Result<(f64, NonZeroU32, bool), InstanceProcessError>;

    /// Return whether this stage schema contains a parameter index.
    fn serial_has_parameter(&self, parameter: ParameterIndex) -> bool;

    /// Process one main stereo block from disjoint input into output slices.
    ///
    /// # Errors
    /// Returns the same validation and product errors as [`InstanceRuntime::process`].
    fn process_serial_stereo(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        input: [&[S]; 2],
        output: [&mut [S]; 2],
    ) -> Result<(), InstanceProcessError> {
        self.process_serial_stereo_with_sidechain(frame_count, context, input, output, None)
    }

    /// Process one main stereo block with an optional active stereo sidechain.
    ///
    /// # Errors
    /// Returns the same validation and product errors as [`InstanceRuntime::process`].
    fn process_serial_stereo_with_sidechain(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        input: [&[S]; 2],
        output: [&mut [S]; 2],
        sidechain: Option<[&[S]; 2]>,
    ) -> Result<(), InstanceProcessError>;
}

impl<S, P> sealed::Sealed<S> for InstanceRuntime<P>
where
    P: Process<S>,
{
    fn stage_latency(&self) -> Option<LatencySamples> {
        self.active_latency()
    }

    fn stage_restart_requested(&self) -> bool {
        self.restart_requested()
    }

    fn reset_stage(&mut self) -> Result<(), InstanceLifecycleError> {
        self.reset()
    }

    fn stage_tail(&self) -> Option<TailLength> {
        self.active_tail()
    }
}

impl<S, P> StereoStage<S> for InstanceRuntime<P>
where
    P: Process<S>,
{
    fn serial_stereo_bounds(&self) -> Result<(f64, NonZeroU32), InstanceProcessError> {
        let (rate, maximum, has_sidechain) = self.serial_stereo_layout()?;
        if has_sidechain {
            let active = self.active_audio().ok_or(InstanceProcessError::NotActive)?;
            return Err(InstanceProcessError::InvalidAudioEndpoint(
                AudioEndpointError::IncompleteTopology {
                    expected: 2,
                    actual: active.active_ports().count(),
                },
            ));
        }
        Ok((rate, maximum))
    }

    fn serial_stereo_layout(&self) -> Result<(f64, NonZeroU32, bool), InstanceProcessError> {
        self.check_processing().map_err(|error| match error {
            InstanceLifecycleError::NotActive => InstanceProcessError::NotActive,
            InstanceLifecycleError::ActivationFailed => InstanceProcessError::ActivationFailed,
        })?;
        let active = self.active_audio().ok_or(InstanceProcessError::NotActive)?;
        let layout = stereo_layout(active).ok_or(InstanceProcessError::InvalidAudioEndpoint(
            AudioEndpointError::IncompleteTopology {
                expected: 2,
                actual: active.active_ports().count(),
            },
        ))?;
        let config = self
            .active_config()
            .ok_or(InstanceProcessError::NotActive)?
            .process();
        Ok((
            config.sample_rate(),
            config.max_frames(),
            layout.sidechain.is_some(),
        ))
    }

    fn serial_has_parameter(&self, parameter: ParameterIndex) -> bool {
        usize::try_from(parameter.get()).is_ok_and(|index| index < self.schema().parameters().len())
    }

    fn process_serial_stereo_with_sidechain(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        input: [&[S]; 2],
        output: [&mut [S]; 2],
        sidechain: Option<[&[S]; 2]>,
    ) -> Result<(), InstanceProcessError> {
        let active = self.active_audio().ok_or(InstanceProcessError::NotActive)?;
        let layout = stereo_layout(active).ok_or(InstanceProcessError::InvalidAudioEndpoint(
            AudioEndpointError::IncompleteTopology {
                expected: 2,
                actual: active.active_ports().count(),
            },
        ))?;
        let [left_input, right_input] = input;
        let [left_output, right_output] = output;
        let frames = usize::try_from(frame_count).map_err(|_| {
            InstanceProcessError::InvalidBlock(ProcessBlockError::FrameCountNotRepresentable)
        })?;
        let main_left = separate_channel(
            layout.input,
            layout.output,
            0,
            left_input,
            left_output,
            frames,
            frame_count,
        )?;
        let main_right = separate_channel(
            layout.input,
            layout.output,
            1,
            right_input,
            right_output,
            frames,
            frame_count,
        )?;
        match (layout.sidechain, sidechain) {
            (None, None) => {
                let mut channels = [main_left, main_right];
                self.process(frame_count, context, &mut channels)
            }
            (Some(port), Some([left, right])) => {
                let side_left = input_channel(port, 0, left, frames, frame_count)?;
                let side_right = input_channel(port, 1, right, frames, frame_count)?;
                let mut channels = [main_left, main_right, side_left, side_right];
                self.process(frame_count, context, &mut channels)
            }
            (Some(_), None) => Err(InstanceProcessError::InvalidAudioEndpoint(
                AudioEndpointError::IncompleteTopology {
                    expected: 4,
                    actual: 2,
                },
            )),
            (None, Some(_)) => Err(InstanceProcessError::InvalidAudioEndpoint(
                AudioEndpointError::IncompleteTopology {
                    expected: 2,
                    actual: 4,
                },
            )),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn separate_channel<'s, S>(
    input_port: AudioPortIndex,
    output_port: AudioPortIndex,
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
        InputEndpoint::new(input_port, channel),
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

fn input_channel<S>(
    port: AudioPortIndex,
    channel: u32,
    samples: &[S],
    frames: usize,
    frame_count: u32,
) -> Result<ChannelBuffer<'_, S>, InstanceProcessError> {
    if samples.len() < frames {
        return Err(InstanceProcessError::InvalidBlock(
            ProcessBlockError::BufferFrameCountMismatch {
                expected: frames,
                actual: samples.len(),
            },
        ));
    }
    ChannelBuffer::input_only(
        InputEndpoint::new(port, channel),
        &samples[..frames],
        frame_count,
    )
    .map_err(|_| {
        InstanceProcessError::InvalidBlock(ProcessBlockError::BufferFrameCountMismatch {
            expected: frames,
            actual: samples.len(),
        })
    })
}

struct StereoLayout {
    input: AudioPortIndex,
    output: AudioPortIndex,
    sidechain: Option<AudioPortIndex>,
}

fn stereo_layout(resolved: &ResolvedAudioIoConfiguration) -> Option<StereoLayout> {
    let mut input = None;
    let mut output = None;
    let mut sidechain = None;
    for port in resolved.active_ports() {
        match (
            port.role(),
            port.direction(),
            port.layout(),
            input,
            output,
            sidechain,
        ) {
            (AudioPortRole::Main, AudioPortDirection::Input, ChannelLayout::Stereo, None, _, _) => {
                input = Some(port.index());
            }
            (
                AudioPortRole::Main,
                AudioPortDirection::Output,
                ChannelLayout::Stereo,
                _,
                None,
                _,
            ) => {
                output = Some(port.index());
            }
            (
                AudioPortRole::Sidechain,
                AudioPortDirection::Input,
                ChannelLayout::Stereo,
                _,
                _,
                None,
            ) => {
                sidechain = Some(port.index());
            }
            _ => return None,
        }
    }
    Some(StereoLayout {
        input: input?,
        output: output?,
        sidechain,
    })
}

fn stereo_endpoints(
    resolved: &ResolvedAudioIoConfiguration,
) -> Option<(AudioPortIndex, AudioPortIndex)> {
    let layout = stereo_layout(resolved)?;
    layout
        .sidechain
        .is_none()
        .then_some((layout.input, layout.output))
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
    /// The summed latency cannot be represented by a runtime processor.
    LatencyOverflow,
    /// Fixed scratch could not be allocated at setup.
    ScratchAllocation,
    /// A prior process or reset failure may have changed earlier histories.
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
    /// Parameter, sidechain or note-route setup or admission failure.
    Route(RouteError),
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
            Self::LatencyOverflow => {
                formatter.write_str("serial latency exceeds the runtime sample range")
            }
            Self::SampleRateMismatch { stage } => {
                write!(
                    formatter,
                    "serial stage {stage} uses a different sample rate"
                )
            }
            Self::ScratchAllocation => formatter.write_str("serial scratch allocation failed"),
            Self::Poisoned => formatter.write_str(
                "serial chain stopped after a stage failure; earlier histories may have changed",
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
            Self::Route(error) => write!(formatter, "serial route failed: {error}"),
        }
    }
}

impl std::error::Error for SerialChainError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Stage { error, .. } => Some(error),
            Self::Route(error) => Some(error),
            _ => None,
        }
    }
}

/// Setup-prepared serial execution over borrowed active stereo instances.
///
/// The chain allocates two fixed sample scratch buffers and any configured
/// route storage for its construction lifetime. Stage DSP reads and writes
/// disjoint slices inside scratch; caller audio changes only after every stage
/// succeeds. A stage admission rejection or DSP failure poisons the chain
/// because earlier stages may already have advanced. Chain-level validation and
/// route admission errors before stage execution leave it usable.
pub struct SerialChain<'a, S> {
    stages: Vec<&'a mut dyn StereoStage<S>>,
    scratch: [Vec<S>; 2],
    sample_rate: f64,
    latency: Option<LatencySamples>,
    capacity: NonZeroU32,
    failed: bool,
    routes: Option<ParameterRoutes>,
    sidechain_stage: Option<usize>,
}

impl<'a, S> SerialChain<'a, S>
where
    S: Copy + Default,
{
    /// Validate active main-only stages and prepare fixed scratch.
    ///
    /// # Errors
    /// Returns a [`SerialChainError`] for invalid stages, conflicting sample
    /// rates or scratch allocation failure.
    pub fn new<I>(input: I) -> Result<Self, SerialChainError>
    where
        I: IntoIterator<Item = &'a mut dyn StereoStage<S>>,
    {
        Self::build(input, None, None)
    }

    /// Validate stages and route one caller stereo sidechain to one stage.
    ///
    /// # Errors
    /// Returns a [`SerialChainError`] when the selected stage lacks an active
    /// stereo sidechain, another stage has one, or ordinary validation fails.
    pub fn with_sidechain<I>(input: I, stage: usize) -> Result<Self, SerialChainError>
    where
        I: IntoIterator<Item = &'a mut dyn StereoStage<S>>,
    {
        Self::build(input, None, Some(stage))
    }

    /// Validate stages, parameter routes and optional sidechain route.
    ///
    /// # Errors
    /// Rejects invalid route stages or target parameters, duplicate routes,
    /// missing or unexpected sidechain routes, sample-rate conflicts and
    /// scratch allocation failure.
    pub fn with_routes<I>(
        input: I,
        routes: ParameterRoutes,
        sidechain_stage: Option<usize>,
    ) -> Result<Self, SerialChainError>
    where
        I: IntoIterator<Item = &'a mut dyn StereoStage<S>>,
    {
        Self::build(input, Some(routes), sidechain_stage)
    }

    fn build<I>(
        input: I,
        mut routes: Option<ParameterRoutes>,
        sidechain_stage: Option<usize>,
    ) -> Result<Self, SerialChainError>
    where
        I: IntoIterator<Item = &'a mut dyn StereoStage<S>>,
    {
        let mut stages = Vec::new();
        let mut has_sidechain = Vec::new();
        let mut latency = Some(0_u32);
        let mut expected_rate = None;
        let mut capacity: Option<NonZeroU32> = None;
        for (index, stage) in input.into_iter().enumerate() {
            let (rate, maximum, sidechain) = stage
                .serial_stereo_layout()
                .map_err(|error| stage_error(index, error))?;
            match expected_rate {
                None => expected_rate = Some(rate.to_bits()),
                Some(expected) if expected != rate.to_bits() => {
                    return Err(SerialChainError::SampleRateMismatch { stage: index });
                }
                Some(_) => {}
            }
            let delay = stage
                .stage_latency()
                .ok_or(SerialChainError::StageInactive { stage: index })?;
            latency = latency.and_then(|sum| sum.checked_add(delay.get()));
            has_sidechain.push(sidechain);
            capacity = Some(capacity.map_or(maximum, |current| current.min(maximum)));
            stages.push(stage);
        }
        let capacity = capacity.ok_or(SerialChainError::EmptyStages)?;
        if let Some(stage) = sidechain_stage {
            if stage >= stages.len() {
                return Err(SerialChainError::Route(
                    RouteError::SidechainStageOutOfRange { stage },
                ));
            }
            if !has_sidechain[stage] {
                return Err(SerialChainError::Route(RouteError::MissingSidechain {
                    stage,
                }));
            }
        }
        if let Some(index) = has_sidechain
            .iter()
            .enumerate()
            .position(|(index, has)| *has && Some(index) != sidechain_stage)
        {
            return Err(SerialChainError::StageNotStereo { stage: index });
        }
        if let Some(routes) = &mut routes {
            for (route_index, route) in routes.entries.iter().enumerate() {
                let Some(stage) = stages.get(route.stage) else {
                    return Err(SerialChainError::Route(RouteError::StageOutOfRange {
                        route: route_index,
                        stage: route.stage,
                    }));
                };
                if !stage.serial_has_parameter(route.target) {
                    return Err(SerialChainError::Route(RouteError::UnknownParameter {
                        route: route_index,
                        stage: route.stage,
                        parameter: route.target,
                    }));
                }
            }
            let maximum = usize::try_from(routes.max_events_per_stage)
                .map_err(|_| SerialChainError::Route(RouteError::ScratchAllocation))?;
            let mut scratch = Vec::new();
            scratch
                .try_reserve_exact(stages.len())
                .map_err(|_| SerialChainError::Route(RouteError::ScratchAllocation))?;
            for _ in 0..stages.len() {
                let mut events = Vec::new();
                events
                    .try_reserve_exact(maximum)
                    .map_err(|_| SerialChainError::Route(RouteError::ScratchAllocation))?;
                scratch.push(events);
            }
            routes.scratch = scratch;
        }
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
            sample_rate: f64::from_bits(expected_rate.ok_or(SerialChainError::EmptyStages)?),
            latency: latency.map(LatencySamples::new),
            scratch: [first, second],
            capacity,
            failed: false,
            routes,
            sidechain_stage,
        })
    }

    /// Common activation sample rate in Hz.
    #[must_use]
    pub const fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// Smallest accepted frame ceiling across the stages.
    #[must_use]
    pub const fn max_frames(&self) -> NonZeroU32 {
        self.capacity
    }

    /// Sum of the fixed stage activation latencies.
    ///
    /// # Errors
    /// Returns `Poisoned` after failure or `LatencyOverflow` when an outer
    /// processor cannot represent the total. This does not prevent processing.
    pub fn latency(&self) -> Result<LatencySamples, SerialChainError> {
        if self.failed {
            return Err(SerialChainError::Poisoned);
        }
        self.latency.ok_or(SerialChainError::LatencyOverflow)
    }

    /// Sum completed tail snapshots, including delayed output, without calling DSP.
    /// Scans at most once per stage. An unrepresentable bound is treated as infinite.
    /// Recheck after processing controls; this is not a remaining-frame counter.
    ///
    /// # Errors
    /// Returns `Poisoned` after failure or `StageInactive` for an unavailable snapshot.
    pub fn tail(&self) -> Result<TailLength, SerialChainError> {
        if self.failed {
            return Err(SerialChainError::Poisoned);
        }
        let mut total = 0_u64;
        for (stage, processor) in self.stages.iter().enumerate() {
            let bound = processor
                .stage_tail()
                .ok_or(SerialChainError::StageInactive { stage })?;
            let TailLength::FiniteSamples(samples) = bound else {
                return Ok(TailLength::Infinite);
            };
            let Some(sum) = total.checked_add(samples) else {
                return Ok(TailLength::Infinite);
            };
            total = sum;
        }
        Ok(TailLength::FiniteSamples(total))
    }

    /// Whether any stage in this usable chain requests reactivation.
    ///
    /// Reads at most one cached flag per stage without calling DSP. Reset does
    /// not clear requests. A poisoned chain reports no normal restart request.
    #[must_use]
    pub fn restart_requested(&self) -> bool {
        !self.failed
            && self
                .stages
                .iter()
                .any(|stage| stage.stage_restart_requested())
    }

    /// Reset all stages in order, retaining completed controls, routing and scratch.
    /// Each [runtime reset](InstanceRuntime::reset) discards history, invalidates
    /// pending preparation and refreshes the stage tail. Work is one pass over
    /// the stages plus their reset costs. This does not replay input or seek.
    ///
    /// # Errors
    /// Rejects a poisoned chain before touching any stage. A stage lifecycle
    /// error or unwinding hook leaves the chain poisoned without rolling back
    /// earlier resets. Hook panics propagate.
    pub fn reset(&mut self) -> Result<(), SerialChainError> {
        if self.failed {
            return Err(SerialChainError::Poisoned);
        }
        // Exclusive borrows preserve the lifecycle checked at construction.
        // Only a fully completed pass restores usability, including on unwind.
        self.failed = true;
        for (stage, processor) in self.stages.iter_mut().enumerate() {
            processor.reset_stage().map_err(|error| match error {
                InstanceLifecycleError::NotActive => SerialChainError::StageInactive { stage },
                InstanceLifecycleError::ActivationFailed => SerialChainError::StageFailed { stage },
            })?;
        }
        self.failed = false;
        Ok(())
    }

    /// Process one stereo block through every stage with explicit contexts.
    ///
    /// # Errors
    /// Returns a [`SerialChainError`] for a poisoned chain, invalid block shape,
    /// a required sidechain route or a stage failure. No block is retried and
    /// rollback is not attempted.
    ///
    /// # Panics
    /// Stage DSP and metadata panics propagate and poison the chain.
    pub fn process(
        &mut self,
        frame_count: u32,
        contexts: &[ProcessContext<'_>],
        audio: &mut [impl AsMut<[S]>; 2],
    ) -> Result<(), SerialChainError> {
        if self.failed {
            return Err(SerialChainError::Poisoned);
        }
        if self.sidechain_stage.is_some() {
            return Err(SerialChainError::Route(RouteError::SidechainRequired));
        }
        self.process_contexts(frame_count, contexts, audio, None)
    }

    /// Process one stereo block with explicit contexts and a configured sidechain.
    ///
    /// # Errors
    /// Returns a [`SerialChainError`] for a poisoned chain, invalid shape, an
    /// unconfigured sidechain or a stage failure.
    ///
    /// # Panics
    /// Stage DSP and metadata panics propagate and poison the chain.
    pub fn process_with_sidechain(
        &mut self,
        frame_count: u32,
        contexts: &[ProcessContext<'_>],
        audio: &mut [impl AsMut<[S]>; 2],
        sidechain: &mut [impl AsMut<[S]>; 2],
    ) -> Result<(), SerialChainError> {
        if self.failed {
            return Err(SerialChainError::Poisoned);
        }
        if self.sidechain_stage.is_none() {
            return Err(SerialChainError::Route(RouteError::UnexpectedSidechain));
        }
        let [side_left, side_right] = sidechain;
        self.process_contexts(
            frame_count,
            contexts,
            audio,
            Some([side_left.as_mut(), side_right.as_mut()]),
        )
    }

    /// Route source parameter events through setup mappings and process a block.
    ///
    /// Source order and offsets are preserved. Unrouted events and over-capacity
    /// targets reject the block before any stage advances.
    ///
    /// # Errors
    /// Returns a [`SerialChainError`] for missing routes, invalid routed input,
    /// required sidechain input or stage failure. Parameter routes cannot receive
    /// sidechain audio directly; call [`Self::process_routed_with_sidechain`].
    ///
    /// # Panics
    /// Stage DSP and metadata panics propagate and poison the chain.
    pub fn process_routed(
        &mut self,
        frame_count: u32,
        mode: ProcessMode,
        transport: &TransportSnapshot,
        parameters: ParameterEvents<'_>,
        audio: &mut [impl AsMut<[S]>; 2],
    ) -> Result<(), SerialChainError> {
        if self.failed {
            return Err(SerialChainError::Poisoned);
        }
        if self.sidechain_stage.is_some() {
            return Err(SerialChainError::Route(RouteError::SidechainRequired));
        }
        self.process_routed_inner(frame_count, mode, transport, parameters, audio, None)
    }

    /// Route parameter events and process a block with a configured sidechain.
    ///
    /// # Errors
    /// Returns a [`SerialChainError`] for missing routes, invalid routed input,
    /// unconfigured sidechain input or stage failure.
    ///
    /// # Panics
    /// Stage DSP and metadata panics propagate and poison the chain.
    pub fn process_routed_with_sidechain(
        &mut self,
        frame_count: u32,
        mode: ProcessMode,
        transport: &TransportSnapshot,
        parameters: ParameterEvents<'_>,
        audio: &mut [impl AsMut<[S]>; 2],
        sidechain: &mut [impl AsMut<[S]>; 2],
    ) -> Result<(), SerialChainError> {
        if self.failed {
            return Err(SerialChainError::Poisoned);
        }
        if self.sidechain_stage.is_none() {
            return Err(SerialChainError::Route(RouteError::UnexpectedSidechain));
        }
        let [side_left, side_right] = sidechain;
        self.process_routed_inner(
            frame_count,
            mode,
            transport,
            parameters,
            audio,
            Some([side_left.as_mut(), side_right.as_mut()]),
        )
    }

    fn process_contexts(
        &mut self,
        frame_count: u32,
        contexts: &[ProcessContext<'_>],
        audio: &mut [impl AsMut<[S]>; 2],
        sidechain: Option<[&mut [S]; 2]>,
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
        let frames = usize::try_from(frame_count).map_err(|_| {
            SerialChainError::FrameCountExceedsCapacity {
                actual: frame_count,
                maximum: self.capacity.get(),
            }
        })?;
        let [left, right] = main_buffers(audio, frames)?;
        let sidechain_slices = match sidechain {
            Some(sidechain) => Some(sidechain_buffers(sidechain, frames)?),
            None => None,
        };
        let capacity = usize::try_from(self.capacity.get())
            .map_err(|_| SerialChainError::ScratchAllocation)?;
        let Self {
            stages,
            scratch,
            failed,
            sidechain_stage,
            ..
        } = self;
        scratch[0][..frames].copy_from_slice(left);
        scratch[0][capacity..capacity + frames].copy_from_slice(right);
        let mut input = 0;
        for (index, stage) in stages.iter_mut().enumerate() {
            let stage_sidechain = (Some(index) == *sidechain_stage)
                .then_some(sidechain_slices)
                .flatten();
            process_one_stage(
                index,
                &mut **stage,
                scratch,
                capacity,
                &mut input,
                frame_count,
                contexts[index],
                failed,
                stage_sidechain,
            )?;
        }
        let result = &scratch[input];
        left.copy_from_slice(&result[..frames]);
        right.copy_from_slice(&result[capacity..capacity + frames]);
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn process_routed_inner(
        &mut self,
        frame_count: u32,
        mode: ProcessMode,
        transport: &TransportSnapshot,
        parameters: ParameterEvents<'_>,
        audio: &mut [impl AsMut<[S]>; 2],
        sidechain: Option<[&mut [S]; 2]>,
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
        if parameters.frame_count() != frame_count {
            return Err(SerialChainError::Route(RouteError::FrameCountMismatch {
                expected: frame_count,
                actual: parameters.frame_count(),
            }));
        }
        let frames = usize::try_from(frame_count).map_err(|_| {
            SerialChainError::FrameCountExceedsCapacity {
                actual: frame_count,
                maximum: self.capacity.get(),
            }
        })?;
        {
            let Some(routes) = self.routes.as_mut() else {
                return Err(SerialChainError::Route(RouteError::ParameterRoutesMissing));
            };
            let maximum = usize::try_from(routes.max_events_per_stage)
                .map_err(|_| SerialChainError::Route(RouteError::ScratchAllocation))?;
            for scratch in &mut routes.scratch {
                scratch.clear();
            }
            for event in parameters.iter() {
                let mut matched = false;
                for route in &routes.entries {
                    if route.source != event.parameter() {
                        continue;
                    }
                    matched = true;
                    let target = &mut routes.scratch[route.stage];
                    if target.len() >= maximum {
                        return Err(SerialChainError::Route(
                            RouteError::ParameterCapacityExceeded {
                                stage: route.stage,
                                actual: target.len() + 1,
                                maximum,
                            },
                        ));
                    }
                    target.push(event.with_parameter(route.target));
                }
                if !matched {
                    return Err(SerialChainError::Route(RouteError::UnroutedParameter {
                        offset: event.offset(),
                        parameter: event.parameter(),
                    }));
                }
            }
        }
        let [left, right] = main_buffers(audio, frames)?;
        let sidechain_slices = match sidechain {
            Some(sidechain) => Some(sidechain_buffers(sidechain, frames)?),
            None => None,
        };
        let capacity = usize::try_from(self.capacity.get())
            .map_err(|_| SerialChainError::ScratchAllocation)?;
        let Self {
            stages,
            scratch,
            failed,
            routes,
            sidechain_stage,
            ..
        } = self;
        let routes = routes
            .as_ref()
            .ok_or(SerialChainError::Route(RouteError::ParameterRoutesMissing))?;
        let maximum = routes.max_events_per_stage;
        scratch[0][..frames].copy_from_slice(left);
        scratch[0][capacity..capacity + frames].copy_from_slice(right);
        let mut input = 0;
        for (index, stage) in stages.iter_mut().enumerate() {
            let stage_events = ParameterEvents::new(&routes.scratch[index], frame_count, maximum)
                .expect("routed events were prepared within capacity");
            let context = ProcessContext::new(mode, transport, stage_events);
            let stage_sidechain = (Some(index) == *sidechain_stage)
                .then_some(sidechain_slices)
                .flatten();
            process_one_stage(
                index,
                &mut **stage,
                scratch,
                capacity,
                &mut input,
                frame_count,
                context,
                failed,
                stage_sidechain,
            )?;
        }
        let result = &scratch[input];
        left.copy_from_slice(&result[..frames]);
        right.copy_from_slice(&result[capacity..capacity + frames]);
        Ok(())
    }
}

fn main_buffers<S, A: AsMut<[S]>>(
    audio: &mut [A; 2],
    frames: usize,
) -> Result<[&mut [S]; 2], SerialChainError> {
    let [left, right] = audio;
    let left = left.as_mut();
    let right = right.as_mut();
    for (channel, samples) in [&*left, &*right].into_iter().enumerate() {
        if samples.len() != frames {
            return Err(SerialChainError::AudioLengthMismatch {
                channel,
                expected: frames,
                actual: samples.len(),
            });
        }
    }
    Ok([left, right])
}

fn sidechain_buffers<S>(
    sidechain: [&mut [S]; 2],
    frames: usize,
) -> Result<[&[S]; 2], SerialChainError> {
    let [left, right] = sidechain;
    for (channel, samples) in [&*left, &*right].into_iter().enumerate() {
        if samples.len() != frames {
            return Err(SerialChainError::Route(
                RouteError::SidechainLengthMismatch {
                    channel,
                    expected: frames,
                    actual: samples.len(),
                },
            ));
        }
    }
    Ok([left, right])
}

#[allow(clippy::too_many_arguments)]
fn process_one_stage<S>(
    index: usize,
    stage: &mut dyn StereoStage<S>,
    sample_scratch: &mut [Vec<S>; 2],
    capacity: usize,
    input: &mut usize,
    frame_count: u32,
    context: ProcessContext<'_>,
    failed: &mut bool,
    sidechain: Option<[&[S]; 2]>,
) -> Result<(), SerialChainError> {
    let output = 1 - *input;
    let (first, second) = sample_scratch.split_at_mut(1);
    let (input_buffer, output_buffer) = if *input == 0 {
        (&first[0], &mut second[0])
    } else {
        (&second[0], &mut first[0])
    };
    let (input_head, input_tail) = input_buffer.split_at(capacity);
    let inputs = [input_head, input_tail];
    let (output_head, output_tail) = output_buffer.split_at_mut(capacity);
    let outputs = [&mut output_head[..], &mut output_tail[..]];
    *failed = true;
    stage
        .process_serial_stereo_with_sidechain(frame_count, context, inputs, outputs, sidechain)
        .map_err(|error| SerialChainError::Stage {
            stage: index,
            error,
        })?;
    *failed = false;
    *input = output;
    Ok(())
}

fn stage_error(stage: usize, error: InstanceProcessError) -> SerialChainError {
    match error {
        InstanceProcessError::NotActive => SerialChainError::StageInactive { stage },
        InstanceProcessError::ActivationFailed => SerialChainError::StageFailed { stage },
        InstanceProcessError::InvalidAudioEndpoint(_) => SerialChainError::StageNotStereo { stage },
        error => SerialChainError::Stage { stage, error },
    }
}
