//! Replaceable stereo dry/wet merges over a bounded publication slot.

use core::{fmt, mem, num::NonZeroU32};

use super::{StereoStage, stereo_endpoints};
use crate::{
    prepared::{
        PreparationError, PreparationTicket, PreparedPublisher, PreparedReturn,
        RejectedPreparation, shared::AudioPreparation,
    },
    process::{ProcessConfig, ProcessContext},
    runtime::{
        InstanceLifecycleError, InstanceProcessError, InstanceRuntime, LatencySamples, Process,
        Processor,
    },
};

/// Identity and revision for one replacement preparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StereoMergeTicket {
    ticket: PreparationTicket,
    revision: u64,
}

impl StereoMergeTicket {
    /// Return the explicit plan revision carried by this preparation.
    #[must_use]
    pub const fn revision(self) -> u64 {
        self.revision
    }
}

/// Failure constructing, preparing, publishing or processing a stereo merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StereoMergeError {
    /// The wet branch has no active processor.
    Inactive,
    /// The wet branch's activation ended after a processing failure.
    ActivationFailed,
    /// The wet branch is not exactly an active main stereo effect.
    NotStereo,
    /// Fixed scratch or dry-delay storage could not be allocated.
    ScratchAllocation,
    /// Publication is closed.
    Closed,
    /// The ticket was superseded, claimed or belongs to another request.
    Stale,
    /// Collect the previous return before publishing another plan.
    Busy,
    /// The replacement does not preserve the wet activation's process profile.
    Incompatible,
    /// Ticket or revision identity cannot advance without reuse.
    GenerationExhausted,
    /// The block exceeds the plan's active maximum frame count.
    FrameCountExceedsCapacity {
        /// Requested frame count.
        actual: u32,
        /// Active maximum frame count.
        maximum: u32,
    },
    /// The wet context describes another block size.
    ContextFrameCountMismatch,
    /// A caller channel length differs from the block frame count.
    AudioLengthMismatch {
        /// Zero-based stereo channel.
        channel: usize,
        /// Requested frame count.
        expected: usize,
        /// Supplied sample length.
        actual: usize,
    },
    /// The wet branch rejected the block or its DSP failed.
    Wet(InstanceProcessError),
}

impl fmt::Display for StereoMergeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inactive => f.write_str("wet branch is inactive"),
            Self::ActivationFailed => f.write_str("wet branch activation failed"),
            Self::NotStereo => f.write_str("wet branch is not a main stereo effect"),
            Self::ScratchAllocation => f.write_str("merge storage allocation failed"),
            Self::Closed => f.write_str("stereo merge publication is closed"),
            Self::Stale => f.write_str("stereo merge ticket is stale"),
            Self::Busy => f.write_str("collect the previous stereo merge return first"),
            Self::Incompatible => f.write_str("replacement changes the wet process profile"),
            Self::GenerationExhausted => f.write_str("stereo merge ticket or revision exhausted"),
            Self::FrameCountExceedsCapacity { actual, maximum } => {
                write!(
                    f,
                    "merge block has {actual} frames but the plan holds {maximum}"
                )
            }
            Self::ContextFrameCountMismatch => {
                f.write_str("wet context describes another block size")
            }
            Self::AudioLengthMismatch {
                channel,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "merge channel {channel} has {actual} samples instead of {expected}"
                )
            }
            Self::Wet(error) => write!(f, "wet branch failed: {error}"),
        }
    }
}

impl std::error::Error for StereoMergeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Wet(error) => Some(error),
            _ => None,
        }
    }
}

fn map_preparation(error: PreparationError) -> StereoMergeError {
    match error {
        PreparationError::Inactive => StereoMergeError::Inactive,
        PreparationError::ActivationFailed => StereoMergeError::ActivationFailed,
        PreparationError::ReactivationPending
        | PreparationError::Incompatible
        | PreparationError::SharedAttached => StereoMergeError::Incompatible,
        PreparationError::Stale => StereoMergeError::Stale,
        PreparationError::Busy => StereoMergeError::Busy,
        PreparationError::GenerationExhausted => StereoMergeError::GenerationExhausted,
        PreparationError::Closed => StereoMergeError::Closed,
    }
}

/// One complete stereo dry/wet merge revision prepared off the audio callback.
/// The plan owns the active wet instance, matched dry delay and scratch.
pub struct StereoMergePlan<P: Processor, S> {
    revision: u64,
    wet: InstanceRuntime<P>,
    config: ProcessConfig,
    latency: LatencySamples,
    scratch: [Vec<S>; 2],
    dry_lines: [Vec<S>; 2],
    dry_position: usize,
}

impl<P: Processor, S> StereoMergePlan<P, S> {
    /// Return this plan's explicit replacement revision.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Return the wet latency, which is also the dry compensation.
    #[must_use]
    pub const fn latency(&self) -> LatencySamples {
        self.latency
    }

    /// Return the maximum block size accepted by this plan.
    #[must_use]
    pub const fn max_frames(&self) -> NonZeroU32 {
        self.config.max_frames()
    }
}

impl<P: Processor, S> StereoMergePlan<P, S>
where
    P: Process<S>,
    S: Copy + Default + core::ops::Add<Output = S>,
{
    /// Validate an active stereo wet instance and allocate fixed plan storage.
    ///
    /// # Errors
    /// Rejects an inactive, failed or non-main-stereo wet instance, or storage
    /// whose size is not representable or cannot be allocated.
    pub fn new(revision: u64, wet: InstanceRuntime<P>) -> Result<Box<Self>, StereoMergeError> {
        wet.check_processing().map_err(|error| match error {
            InstanceLifecycleError::NotActive => StereoMergeError::Inactive,
            InstanceLifecycleError::ActivationFailed => StereoMergeError::ActivationFailed,
        })?;
        let active = wet.active_audio().ok_or(StereoMergeError::Inactive)?;
        if stereo_endpoints(active).is_none() {
            return Err(StereoMergeError::NotStereo);
        }
        let config = wet
            .active_config()
            .ok_or(StereoMergeError::Inactive)?
            .process();
        let latency = wet.active_latency().ok_or(StereoMergeError::Inactive)?;
        let capacity = usize::try_from(config.max_frames().get())
            .map_err(|_| StereoMergeError::ScratchAllocation)?;
        let scratch_len = capacity
            .checked_mul(2)
            .ok_or(StereoMergeError::ScratchAllocation)?;
        let dry_len =
            usize::try_from(latency.get()).map_err(|_| StereoMergeError::ScratchAllocation)?;
        let wet_scratch = allocate(scratch_len)?;
        let dry_scratch = allocate(scratch_len)?;
        let dry_left = allocate(dry_len)?;
        let dry_right = allocate(dry_len)?;
        Ok(Box::new(Self {
            revision,
            wet,
            config,
            latency,
            scratch: [wet_scratch, dry_scratch],
            dry_lines: [dry_left, dry_right],
            dry_position: 0,
        }))
    }

    /// Reset wet history and matched dry compensation without replacing the plan.
    /// Keeps completed controls, revision, latency and storage. In addition to the
    /// wet reset, clears two delay lines of `latency()` samples each.
    ///
    /// # Errors
    /// A failed wet activation cannot be reset. Dry history changes only after
    /// the wet reset succeeds. A wet hook panic propagates and ends the activation.
    pub fn reset(&mut self) -> Result<(), InstanceLifecycleError> {
        let silence = S::default();
        self.wet.reset()?;
        for line in &mut self.dry_lines {
            line.fill(silence);
        }
        self.dry_position = 0;
        Ok(())
    }

    /// Process and mix one block through the plan without replacement handling.
    ///
    /// # Errors
    /// Returns [`StereoMergeError`] for invalid block shape or a wet runtime failure.
    pub fn process(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        audio: &mut [impl AsMut<[S]>; 2],
    ) -> Result<(), StereoMergeError> {
        if frame_count > self.config.max_frames().get() {
            return Err(StereoMergeError::FrameCountExceedsCapacity {
                actual: frame_count,
                maximum: self.config.max_frames().get(),
            });
        }
        if context.parameter_events().frame_count() != frame_count
            || context.note_events().frame_count() != frame_count
            || context.midi_events().frame_count() != frame_count
        {
            return Err(StereoMergeError::ContextFrameCountMismatch);
        }
        let [left, right] = audio;
        let left = left.as_mut();
        let right = right.as_mut();
        let frames = usize::try_from(frame_count).map_err(|_| {
            StereoMergeError::FrameCountExceedsCapacity {
                actual: frame_count,
                maximum: self.config.max_frames().get(),
            }
        })?;
        for (channel, samples) in [&*left, &*right].into_iter().enumerate() {
            if samples.len() != frames {
                return Err(StereoMergeError::AudioLengthMismatch {
                    channel,
                    expected: frames,
                    actual: samples.len(),
                });
            }
        }
        let capacity = usize::try_from(self.config.max_frames().get())
            .map_err(|_| StereoMergeError::ScratchAllocation)?;
        let (wet_buffers, dry_buffers) = self.scratch.split_at_mut(1);
        let (wet_left, wet_right) = wet_buffers[0].split_at_mut(capacity);
        self.wet
            .process_serial_stereo(
                frame_count,
                context,
                [left, right],
                [&mut wet_left[..frames], &mut wet_right[..frames]],
            )
            .map_err(StereoMergeError::Wet)?;
        let (dry_left, dry_right) = dry_buffers[0].split_at_mut(capacity);
        let dry_left = &mut dry_left[..frames];
        let dry_right = &mut dry_right[..frames];
        dry_left.copy_from_slice(left);
        dry_right.copy_from_slice(right);
        Self::delay_dry(
            &mut self.dry_lines,
            &mut self.dry_position,
            [dry_left, dry_right],
        );
        for (dry, wet) in dry_left.iter_mut().zip(&wet_left[..frames]) {
            *dry = *dry + *wet;
        }
        for (dry, wet) in dry_right.iter_mut().zip(&wet_right[..frames]) {
            *dry = *dry + *wet;
        }
        left.copy_from_slice(dry_left);
        right.copy_from_slice(dry_right);
        Ok(())
    }

    fn delay_dry(dry_lines: &mut [Vec<S>; 2], position: &mut usize, channels: [&mut [S]; 2]) {
        let length = dry_lines[0].len();
        if length == 0 {
            return;
        }
        let frames = channels[0].len();
        for (index, samples) in channels.into_iter().enumerate() {
            let line = &mut dry_lines[index];
            for (offset, sample) in samples.iter_mut().enumerate() {
                let slot = (*position + offset) % length;
                mem::swap(sample, &mut line[slot]);
            }
        }
        *position = (*position + frames) % length;
    }
}

fn allocate<S: Copy + Default>(length: usize) -> Result<Vec<S>, StereoMergeError> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(length)
        .map_err(|_| StereoMergeError::ScratchAllocation)?;
    values.resize(length, S::default());
    Ok(values)
}

/// A rejected publication with its complete replacement still owned by control.
pub struct RejectedStereoMerge<P: Processor, S> {
    /// Why the plan was not queued.
    pub reason: StereoMergeError,
    /// The ticket presented for publication.
    pub ticket: StereoMergeTicket,
    /// Still owned by the caller for recycling or destruction off audio.
    pub plan: Box<StereoMergePlan<P, S>>,
}

impl<P: Processor, S> fmt::Debug for RejectedStereoMerge<P, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RejectedStereoMerge")
            .field("reason", &self.reason)
            .field("ticket", &self.ticket)
            .field("revision", &self.plan.revision())
            .finish()
    }
}

/// Audio-side stereo merge that adopts at most one complete plan per block.
///
/// Move it back off audio before dropping so plan storage is reclaimed there.
pub struct StereoMergeAudio<P: Processor, S> {
    live: Box<StereoMergePlan<P, S>>,
    delivery: AudioPreparation<StereoMergePlan<P, S>>,
}

impl<P: Processor, S> StereoMergeAudio<P, S> {
    /// Connect one prepared live plan to a control-side publisher.
    ///
    /// # Errors
    /// Rejects a revision that cannot have a successor.
    pub fn connect(
        initial: Box<StereoMergePlan<P, S>>,
    ) -> Result<(Self, StereoMergePublisher<P, S>), StereoMergeError> {
        let expected_config = initial.config;
        let next_revision = initial
            .revision
            .checked_add(1)
            .ok_or(StereoMergeError::GenerationExhausted)?;
        let (delivery, inner, _gate) =
            AudioPreparation::connect(move |plan: &StereoMergePlan<P, S>| {
                plan.config == expected_config
            });
        let audio = Self {
            live: initial,
            delivery,
        };
        let publisher = StereoMergePublisher {
            inner,
            next_revision: Some(next_revision),
        };
        Ok((audio, publisher))
    }

    /// Return the currently active plan's revision.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.live.revision
    }

    /// Return the currently active plan's wet latency and dry compensation.
    #[must_use]
    pub const fn latency(&self) -> LatencySamples {
        self.live.latency
    }

    /// Adopt at most one whole pending plan, then process and mix one block.
    ///
    /// Adoption occurs before block validation and is not rolled back if wet
    /// processing fails. A stale queued plan is returned unadopted.
    ///
    /// # Errors
    /// Returns the same errors as [`StereoMergePlan::process`].
    pub fn process(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        audio: &mut [impl AsMut<[S]>; 2],
    ) -> Result<(), StereoMergeError>
    where
        P: Process<S>,
        S: Copy + Default + core::ops::Add<Output = S>,
    {
        self.delivery.adopt(&mut self.live);
        self.live.process(frame_count, context, audio)
    }
}

/// Control-side publisher for complete stereo merge replacements.
/// All methods and plan destruction belong off the audio callback.
pub struct StereoMergePublisher<P: Processor, S> {
    inner: PreparedPublisher<StereoMergePlan<P, S>>,
    next_revision: Option<u64>,
}

impl<P: Processor, S> StereoMergePublisher<P, S> {
    /// Issue the next explicit revision and supersede any unclaimed request.
    ///
    /// # Errors
    /// Publication is closed or revision/ticket identity is exhausted.
    pub fn begin_preparation(&mut self) -> Result<StereoMergeTicket, StereoMergeError> {
        let revision = self
            .next_revision
            .ok_or(StereoMergeError::GenerationExhausted)?;
        let ticket = self.inner.begin_preparation().map_err(map_preparation)?;
        self.next_revision = revision.checked_add(1);
        Ok(StereoMergeTicket { ticket, revision })
    }

    /// Validate and enqueue one complete compatible plan.
    ///
    /// # Errors
    /// Returns the untouched plan when publication is closed, stale, busy or
    /// incompatible with the active wet process profile.
    pub fn try_publish(
        &mut self,
        ticket: StereoMergeTicket,
        plan: Box<StereoMergePlan<P, S>>,
    ) -> Result<(), RejectedStereoMerge<P, S>> {
        if plan.revision != ticket.revision {
            return Err(RejectedStereoMerge {
                reason: StereoMergeError::Stale,
                ticket,
                plan,
            });
        }
        match self.inner.try_stage(ticket.ticket, plan) {
            Ok(()) => Ok(()),
            Err(RejectedPreparation {
                reason, resource, ..
            }) => Err(RejectedStereoMerge {
                reason: map_preparation(reason),
                ticket,
                plan: resource,
            }),
        }
    }

    /// Collect at most one returned plan and restore publication credit.
    pub fn take_return(&mut self) -> Option<PreparedReturn<StereoMergePlan<P, S>>> {
        self.inner.take_return()
    }
}
