//! Exclusive runtime access for optional prepared resources.

use super::InstanceRuntime;
use crate::prepared::{
    PreparationError, PreparationTicket, PreparedProcessor, RejectedPreparation,
};

impl<P: PreparedProcessor> InstanceRuntime<P> {
    /// Issue a new resource request, superseding any pending request or result.
    /// Call off the callback under exclusive runtime access. The caller owns
    /// preparation inputs, scheduling and any worker lifetime.
    ///
    /// # Errors
    /// Inactive runtimes and runtimes keeping old custom resources until
    /// reactivation cannot accept requests. Ticket identity cannot wrap.
    pub fn begin_preparation(&mut self) -> Result<PreparationTicket, PreparationError> {
        let active = self.active.as_mut().ok_or(PreparationError::Inactive)?;
        if active.frozen_controls.is_some() {
            return Err(PreparationError::ReactivationPending);
        }
        let ticket = PreparationTicket::issue()?;
        active.preparation = Some(ticket.id());
        Ok(ticket)
    }

    /// Check and stage a completion on the control side, under exclusive
    /// runtime access. A displaced pending result returns to this caller.
    /// The active object changes only when DSP adopts it in an admitted block.
    ///
    /// # Errors
    /// Returns ownership for a stale or incompatible completion, or when the
    /// runtime is inactive or keeping old custom resources until reactivation.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "consuming the ticket prevents reusing a completion right"
    )]
    pub fn stage_prepared(
        &mut self,
        ticket: PreparationTicket,
        resource: Box<P::Resource>,
    ) -> Result<Option<Box<P::Resource>>, RejectedPreparation<P::Resource>> {
        let id = ticket.id();
        let reason = match &mut self.active {
            None => PreparationError::Inactive,
            Some(active) if active.frozen_controls.is_some() => {
                PreparationError::ReactivationPending
            }
            Some(active) if active.preparation != Some(id) => PreparationError::Stale,
            Some(active) if !active.processor.accepts_prepared(&resource) => {
                PreparationError::Incompatible
            }
            Some(active) => return Ok(active.processor.prepared_slot().stage(id, resource)),
        };
        Err(RejectedPreparation { reason, resource })
    }

    /// Invalidate the current request and any unadopted result. Retirement of
    /// a worker is the caller's responsibility; this does not interrupt it.
    /// The current DSP resource stays active.
    pub fn cancel_preparation(&mut self) {
        if let Some(active) = &mut self.active {
            active.preparation = None;
        }
    }

    /// Take one retired or superseded object on the control side for reuse or
    /// destruction. A current, not-yet-adopted result is not removed. Call again
    /// to drain a stale result if both slots were occupied.
    pub fn take_unused_prepared(&mut self) -> Option<Box<P::Resource>> {
        let active = self.active.as_mut()?;
        active
            .processor
            .prepared_slot()
            .take_unused(active.preparation)
    }
}
