//! Optional live replacement of a stereo dry/wet merge and its compensation.
//!
//! A plan owns the processed branch, dry-branch delay and scratch. Control
//! prepares a whole replacement off callback and publishes it through a
//! bounded handoff. Audio adopts at most one current plan at a block boundary
//! and returns displaced storage to the control side.

use core::{
    fmt, mem,
    num::{NonZeroU32, NonZeroU64},
    sync::atomic::{AtomicU64, Ordering},
};
use std::sync::Arc;

use rtrb::{Consumer, Producer, RingBuffer};

use super::{StereoStage, stereo_endpoints};
use crate::{
    process::{ProcessConfig, ProcessContext},
    runtime::{
        InstanceLifecycleError, InstanceProcessError, InstanceRuntime, LatencySamples, Process,
        Processor,
    },
};

const CLOSED_BIT: u64 = 1 << 63;
static LAST_MERGE_TICKET: AtomicU64 = AtomicU64::new(0);

/// Identity and revision for one replacement preparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StereoMergeTicket {
    id: NonZeroU64,
    revision: u64,
}

impl StereoMergeTicket {
    /// Return the explicit plan revision carried by this preparation.
    #[must_use]
    pub const fn revision(self) -> u64 {
        self.revision
    }
}

#[derive(Default)]
struct MergeGate(AtomicU64);

impl MergeGate {
    fn check(&self, id: NonZeroU64) -> Result<(), StereoMergeError> {
        let state = self.0.load(Ordering::Acquire);
        if state & CLOSED_BIT != 0 {
            Err(StereoMergeError::Closed)
        } else if state != id.get() {
            Err(StereoMergeError::Stale)
        } else {
            Ok(())
        }
    }

    fn set(&self, id: NonZeroU64) -> Result<(), StereoMergeError> {
        self.0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                (state & CLOSED_BIT == 0).then_some(id.get())
            })
            .map(|_| ())
            .map_err(|_| StereoMergeError::Closed)
    }

    fn cancel(&self) {
        let _ = self
            .0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                (state & CLOSED_BIT == 0).then_some(0)
            });
    }

    fn claim(&self, id: NonZeroU64) -> bool {
        self.0
            .compare_exchange(id.get(), 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    fn close(&self) {
        self.0.fetch_or(CLOSED_BIT, Ordering::AcqRel);
    }
}

fn issue_id() -> Result<NonZeroU64, StereoMergeError> {
    LAST_MERGE_TICKET
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
            (last + 1 < CLOSED_BIT).then_some(last + 1)
        })
        .map(|last| NonZeroU64::new(last + 1).expect("checked nonzero merge ticket"))
        .map_err(|_| StereoMergeError::GenerationExhausted)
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
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inactive => formatter.write_str("wet branch is inactive"),
            Self::ActivationFailed => {
                formatter.write_str("wet branch activation failed; replace or deactivate it")
            }
            Self::NotStereo => formatter.write_str("wet branch is not a main stereo effect"),
            Self::ScratchAllocation => formatter.write_str("merge storage allocation failed"),
            Self::Closed => formatter.write_str("stereo merge publication is closed"),
            Self::Stale => formatter.write_str("stereo merge ticket is stale"),
            Self::Busy => formatter.write_str("collect the previous stereo merge return first"),
            Self::Incompatible => formatter
                .write_str("stereo merge replacement does not preserve the active process profile"),
            Self::GenerationExhausted => {
                formatter.write_str("stereo merge ticket or revision exhausted")
            }
            Self::FrameCountExceedsCapacity { actual, maximum } => write!(
                formatter,
                "merge block has {actual} frames but the active plan holds {maximum}"
            ),
            Self::ContextFrameCountMismatch => {
                formatter.write_str("wet context describes another block size")
            }
            Self::AudioLengthMismatch {
                channel,
                expected,
                actual,
            } => write!(
                formatter,
                "merge channel {channel} has {actual} samples but the block expects {expected}"
            ),
            Self::Wet(error) => write!(formatter, "wet branch failed: {error}"),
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

/// A complete stereo dry/wet merge revision prepared off the audio callback.
///
/// The plan owns one active stereo wet instance and delays the dry branch to
/// match that activation's latency. Both branches use the same fresh block
/// input. Replacement creates another plan with fresh histories; no history is
/// transferred. The caller supplies only process and destruction off callback.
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

    /// Return the wet activation latency, which is also the dry compensation.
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
    /// The wet instance's dry compensation is set to its activation latency.
    /// Zero latency is accepted and leaves the dry branch undelayed. Allocation
    /// and activation checks happen here, off callback.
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

    /// Adopt at most one current replacement, then process and mix one block.
    ///
    /// Caller sample buffers hold the shared input on entry and the mixed
    /// output on success. Wet processing reads the caller input and writes
    /// plan scratch; only after it succeeds does the dry branch advance and the
    /// result copy back. Caller samples are unchanged when shape validation or
    /// wet processing fails. A failed or stale publication is never adopted.
    /// Adoption happens before wet DSP and is not rolled back if DSP fails;
    /// the displaced plan is returned to the control side.
    ///
    /// # Errors
    /// Returns [`StereoMergeError`] for invalid block shape, a wet runtime
    /// failure, or a closed/failed plan. Shape rejection before adoption does
    /// not change branches. A wet rejection leaves caller audio unchanged and
    /// does not advance dry compensation.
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
        let wet_output = [&mut wet_left[..frames], &mut wet_right[..frames]];
        self.wet
            .process_serial_stereo(frame_count, context, [left, right], wet_output)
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
        for (dry, wet) in dry_left.iter_mut().zip(wet_left[..frames].iter()) {
            *dry = *dry + *wet;
        }
        for (dry, wet) in dry_right.iter_mut().zip(wet_right[..frames].iter()) {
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

struct Submission<P: Processor, S> {
    id: NonZeroU64,
    plan: Box<StereoMergePlan<P, S>>,
}

/// Ownership returned from audio to control after a publication is handled.
pub enum StereoMergeReturn<P: Processor, S> {
    /// This plan was adopted; the contained displaced plan must be reclaimed off audio.
    Retired(Box<StereoMergePlan<P, S>>),
    /// This publication was no longer current; the contained plan was not adopted.
    Unadopted(Box<StereoMergePlan<P, S>>),
}

impl<P: Processor, S> fmt::Debug for StereoMergeReturn<P, S> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Retired(plan) => formatter
                .debug_tuple("Retired")
                .field(&plan.revision())
                .finish(),
            Self::Unadopted(plan) => formatter
                .debug_tuple("Unadopted")
                .field(&plan.revision())
                .finish(),
        }
    }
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
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RejectedStereoMerge")
            .field("reason", &self.reason)
            .field("ticket", &self.ticket)
            .field("revision", &self.plan.revision())
            .finish()
    }
}

/// Audio-side stereo merge that adopts at most one complete plan per block.
///
/// Construct with `Self::connect`. Move it back off audio before dropping:
/// its current and any unreturned plan storage is destroyed by the owner of
/// this object. The callback itself only moves plans between bounded slots.
pub struct StereoMergeAudio<P: Processor, S> {
    live: Box<StereoMergePlan<P, S>>,
    incoming: Consumer<Submission<P, S>>,
    returns: Producer<StereoMergeReturn<P, S>>,
    unreturned: Option<StereoMergeReturn<P, S>>,
    gate: Arc<MergeGate>,
}

impl<P: Processor, S> StereoMergeAudio<P, S> {
    /// Connect one prepared live plan to a control-side publisher.
    ///
    /// Allocates the two bounded handoff slots off audio. Publication can
    /// propose one replacement at a time; audio adopts at most one whole plan
    /// before processing a block and hands the displaced or stale plan back.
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
        let gate = Arc::new(MergeGate::default());
        let (submission, incoming) = RingBuffer::new(1);
        let (returns, return_receiver) = RingBuffer::new(1);
        let audio = Self {
            live: initial,
            incoming,
            returns,
            unreturned: None,
            gate: Arc::clone(&gate),
        };
        let publisher = StereoMergePublisher {
            submission,
            returns: return_receiver,
            gate,
            expected_config,
            outstanding: false,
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
    /// Adoption occurs before block validation and is not rolled back if the
    /// wet branch rejects or fails the block. A stale publication is returned
    /// unadopted; a failed or incompatible publication never enters the audio
    /// handoff. Caller audio is unchanged when wet processing fails.
    ///
    /// # Errors
    /// Returns the same shape and wet-branch errors as `StereoMergePlan::process`.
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
        self.adopt();
        self.live.process(frame_count, context, audio)
    }

    fn adopt(&mut self) {
        let Ok(submission) = self.incoming.pop() else {
            return;
        };
        let receipt = if self.gate.claim(submission.id) {
            StereoMergeReturn::Retired(mem::replace(&mut self.live, submission.plan))
        } else {
            StereoMergeReturn::Unadopted(submission.plan)
        };
        if let Err(rtrb::PushError::Full(receipt)) = self.returns.push(receipt) {
            debug_assert!(self.unreturned.is_none());
            self.unreturned = Some(receipt);
        }
    }
}

impl<P: Processor, S> Drop for StereoMergeAudio<P, S> {
    fn drop(&mut self) {
        self.gate.close();
    }
}

/// Control-side publisher for complete stereo merge replacements.
///
/// All methods and plan destruction belong off the audio callback. Begin a
/// preparation, build a complete fresh plan off audio, then publish it. Keep at
/// most one plan submitted until its return is collected. Dropping this endpoint
/// closes publication; any in-flight submission becomes stale.
pub struct StereoMergePublisher<P: Processor, S> {
    submission: Producer<Submission<P, S>>,
    returns: Consumer<StereoMergeReturn<P, S>>,
    gate: Arc<MergeGate>,
    expected_config: ProcessConfig,
    outstanding: bool,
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
        let id = issue_id()?;
        self.gate.set(id)?;
        self.next_revision = revision.checked_add(1);
        Ok(StereoMergeTicket { id, revision })
    }

    /// Cancel the current unclaimed request without waiting on a worker or
    /// reclaiming its result. A late result still belongs to its owner.
    pub fn cancel_preparation(&mut self) {
        self.gate.cancel();
    }

    /// Validate and enqueue one complete compatible plan.
    ///
    /// Success means only that the plan was queued; audio claims it at a later
    /// block boundary. A replacement must preserve the wet activation's complete
    /// process profile, including sample rate and frame/event capacities.
    /// Latency, tail and histories may differ because compensation is part of
    /// the same plan.
    ///
    /// # Errors
    /// Returns the untouched plan when publication is closed, the request is
    /// stale, the previous return has not been collected, or the process profile
    /// differs. The same current ticket can be retried after Busy or
    /// Incompatible.
    pub fn try_publish(
        &mut self,
        ticket: StereoMergeTicket,
        plan: Box<StereoMergePlan<P, S>>,
    ) -> Result<(), RejectedStereoMerge<P, S>> {
        let reason = self.gate.check(ticket.id).and_then(|()| {
            if self.outstanding {
                return Err(StereoMergeError::Busy);
            }
            if plan.revision != ticket.revision {
                return Err(StereoMergeError::Stale);
            }
            if plan.config != self.expected_config {
                return Err(StereoMergeError::Incompatible);
            }
            self.gate.check(ticket.id)
        });
        if let Err(reason) = reason {
            return Err(RejectedStereoMerge {
                reason,
                ticket,
                plan,
            });
        }
        let submission = Submission {
            id: ticket.id,
            plan,
        };
        if let Err(rtrb::PushError::Full(submission)) = self.submission.push(submission) {
            return Err(RejectedStereoMerge {
                reason: StereoMergeError::Busy,
                ticket,
                plan: submission.plan,
            });
        }
        self.outstanding = true;
        Ok(())
    }

    /// Collect at most one returned plan and restore publication credit.
    ///
    /// Reclaim, recycle or destroy the returned plan off audio. Only consuming
    /// a return allows another submission.
    pub fn take_return(&mut self) -> Option<StereoMergeReturn<P, S>> {
        let receipt = self.returns.pop().ok()?;
        self.outstanding = false;
        Some(receipt)
    }
}

impl<P: Processor, S> Drop for StereoMergePublisher<P, S> {
    fn drop(&mut self) {
        self.gate.close();
    }
}
