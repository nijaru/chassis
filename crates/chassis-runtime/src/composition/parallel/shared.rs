//! Bounded publication and off-audio retirement of complete merge plans.

use super::{StereoMergeError, StereoMergePlan};
use crate::{
    prepared::{
        PreparationError, PreparationTicket, PreparedPublisher, PreparedReturn,
        RejectedPreparation, shared::AudioPreparation,
    },
    process::ProcessContext,
    runtime::{InstanceLifecycleError, LatencySamples, Process, Processor, TailLength},
};
use core::fmt;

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
        self.live.latency()
    }

    /// Read only the live plan's restart request, without adopting a replacement.
    /// Adoption switches to the new plan's flag; an enclosing runtime may have
    /// independently latched the old request.
    #[must_use]
    pub fn restart_requested(&self) -> bool {
        self.live.restart_requested()
    }

    /// Read the live plan's completed tail without adopting a pending plan.
    ///
    /// # Errors
    /// Returns the live wet activation's lifecycle error as in [`StereoMergePlan::tail`].
    pub fn tail(&self) -> Result<TailLength, InstanceLifecycleError> {
        self.live.tail()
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
