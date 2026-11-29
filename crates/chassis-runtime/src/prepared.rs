//! Optional live replacement of a transient, activation-compatible DSP resource.

use core::{
    fmt, mem,
    num::NonZeroU64,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{process::ProcessBlock, runtime::Processor};

// Tickets move to caller-owned workers. Identity must not be reused after an
// activation or instance has gone away, even if its address is reused.
static LAST_REQUEST: AtomicU64 = AtomicU64::new(0);

/// One completion right for a specific resource request.
///
/// Carry this token with owned preparation input/result. It neither borrows the
/// runtime nor keeps the instance or its containing module alive.
#[derive(Debug)]
#[must_use]
pub struct PreparationTicket(NonZeroU64);

impl PreparationTicket {
    pub(crate) fn issue() -> Result<Self, PreparationError> {
        LAST_REQUEST
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
                last.checked_add(1)
            })
            .map(|last| Self(NonZeroU64::new(last + 1).expect("checked nonzero request")))
            .map_err(|_| PreparationError::GenerationExhausted)
    }

    pub(crate) const fn id(&self) -> NonZeroU64 {
        self.0
    }
}

/// A prepared-resource request or completion was not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreparationError {
    /// No active processor can adopt resources.
    Inactive,
    /// The active processor is keeping its old custom resources until restart.
    ReactivationPending,
    /// The ticket targets another or a superseded request.
    Stale,
    /// Product policy rejected the replacement for this activation.
    Incompatible,
    /// The request counter cannot advance without reusing an identity.
    GenerationExhausted,
}

impl fmt::Display for PreparationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Inactive => "resource preparation requires an active processor",
            Self::ReactivationPending => "custom resources are pending reactivation",
            Self::Stale => "resource preparation ticket is stale",
            Self::Incompatible => "prepared resource is incompatible with this activation",
            Self::GenerationExhausted => "resource preparation tickets exhausted",
        })
    }
}
impl core::error::Error for PreparationError {}

/// Staging failed without changing the active resource or pending result.
#[derive(Debug)]
pub struct RejectedPreparation<R> {
    /// Why this completion was not staged.
    pub reason: PreparationError,
    /// Still owned by the caller; dispose of or recycle it off the callback.
    pub resource: Box<R>,
}

/// Processor support for one optional typed transient resource slot.
///
/// No new process trait is required. DSP calls [`PreparedSlot::for_block`] once
/// at the start of its ordinary `Process::process`. Activate with a valid initial
/// resource. Complete state must not claim to persist a resource replaced here.
pub trait PreparedProcessor: Processor {
    /// Immutable payload prepared for the active configuration.
    type Resource;

    /// Borrow the same activation-owned slot on every call, for non-RT staging
    /// and reclamation by the runtime owner.
    fn prepared_slot(&mut self) -> &mut PreparedSlot<Self::Resource>;

    /// Test compatibility off the callback. The replacement must preserve the
    /// accepted topology, latency and scratch bounds, and be valid with any
    /// admitted controls and DSP history at a future block boundary.
    fn accepts_prepared(&self, resource: &Self::Resource) -> bool;
}

/// One active resource, one staged result and one retired resource.
///
/// This is exclusive ownership, not an inter-thread mailbox. Only the exclusive
/// runtime owner may stage or reclaim; workers return owned results to it.
pub struct PreparedSlot<R> {
    active: Box<R>,
    staged: Option<(NonZeroU64, Box<R>)>,
    retired: Option<Box<R>>,
}

impl<R> PreparedSlot<R> {
    /// Start an activation with a prepared, compatible initial resource.
    #[must_use]
    pub const fn new(active: Box<R>) -> Self {
        Self {
            active,
            staged: None,
            retired: None,
        }
    }

    /// Apply at most one current result at this admitted block boundary and
    /// borrow the resource that DSP must use for the block. If the retired slot
    /// is full, keep the active object. Neither path allocates or destroys data.
    ///
    /// Call at the start of DSP, before consuming controls or changing history.
    /// Adoption is not rolled back if DSP subsequently fails. Tail and control
    /// completion still follow the runtime's ordinary success rules.
    pub fn for_block<S>(&mut self, block: &ProcessBlock<'_, S>) -> &R {
        if self.retired.is_none()
            && self
                .staged
                .as_ref()
                .is_some_and(|(ticket, _)| Some(*ticket) == block.preparation)
            && let Some((_, next)) = self.staged.take()
        {
            self.retired = Some(mem::replace(&mut self.active, next));
        }
        &self.active
    }

    pub(crate) fn stage(&mut self, ticket: NonZeroU64, resource: Box<R>) -> Option<Box<R>> {
        self.staged.replace((ticket, resource)).map(|(_, old)| old)
    }

    pub(crate) fn take_unused(&mut self, current: Option<NonZeroU64>) -> Option<Box<R>> {
        self.retired.take().or_else(|| {
            if self
                .staged
                .as_ref()
                .is_some_and(|(id, _)| Some(*id) != current)
            {
                self.staged.take().map(|(_, old)| old)
            } else {
                None
            }
        })
    }
}
