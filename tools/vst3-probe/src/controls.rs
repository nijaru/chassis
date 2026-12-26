//! One control writer (serialized state calls), one serialized processing lane.
//! Only trim and bypass affect this fixed DSP. Mode stays with the control copy.

use chassis_runtime::{
    automation::ParameterEventValue,
    parameters::{ParameterIndex, ParameterStore},
    runtime::{InstanceRuntime, Processor},
};
use std::sync::atomic::{AtomicU64, Ordering};

// Nonnegative binary64 trim <= 1 leaves bits 62 and 63 free. Give -0 its
// own unused code so even a plain load with a sign bit round-trips exactly.
const NEG_ZERO: u64 = 1.0_f64.to_bits() + 1;
const BYPASS: u64 = 1 << 62;
const PENDING: u64 = 1 << 63;

#[derive(Clone, Copy)]
pub(super) struct Controls {
    pub(super) trim: ParameterIndex,
    pub(super) bypass: ParameterIndex,
}

impl Controls {
    pub(super) fn bind(store: &ParameterStore) -> Self {
        Self {
            trim: store.float_parameter("trim").expect("fixed trim").index(),
            bypass: store
                .boolean_parameter("bypass")
                .expect("fixed bypass")
                .index(),
        }
    }

    pub(super) fn read(self, store: &ParameterStore) -> Snapshot {
        let Some(ParameterEventValue::Float(trim)) = store.get_event_value(self.trim) else {
            unreachable!("bound trim")
        };
        let Some(ParameterEventValue::Boolean(bypass)) = store.get_event_value(self.bypass) else {
            unreachable!("bound bypass")
        };
        Snapshot::new(trim, bypass)
    }

    pub(super) fn apply<P: Processor>(self, runtime: &mut InstanceRuntime<P>, state: Snapshot) {
        let mut params = runtime.parameters_mut();
        params
            .set_event_value(self.trim, ParameterEventValue::Float(state.trim()))
            .expect("admitted trim");
        params
            .set_event_value(
                self.bypass,
                ParameterEventValue::Boolean(state.0 & BYPASS != 0),
            )
            .expect("admitted bypass");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Snapshot(u64);
impl Snapshot {
    fn new(trim: f64, bypass: bool) -> Self {
        assert!((0.0..=1.0).contains(&trim));
        let bits = if trim.to_bits() == (-0.0_f64).to_bits() {
            NEG_ZERO
        } else {
            trim.to_bits()
        };
        Self(bits | if bypass { BYPASS } else { 0 })
    }
    pub(super) fn trim(self) -> f64 {
        match self.0 & !(BYPASS | PENDING) {
            NEG_ZERO => -0.0,
            bits => f64::from_bits(bits),
        }
    }
}

#[derive(Default)]
pub(super) struct Publication(AtomicU64);

impl Publication {
    pub(super) fn activate(&self, state: Snapshot) {
        self.0.store(state.0, Ordering::Release);
    }
    pub(super) fn replace(&self, state: Snapshot) {
        self.0.store(state.0 | PENDING, Ordering::Release);
    }
    pub(super) fn latest(&self) -> Snapshot {
        Snapshot(self.0.load(Ordering::Acquire) & !PENDING)
    }
    // Only process (or stopped deactivation) clears PENDING. A racing load
    // always sets it, even for identical values. No other block can begin
    // before finish, so a single CAS cannot miss an intervening replacement.
    pub(super) fn begin(&self) -> (Snapshot, bool) {
        let word = self.0.fetch_and(!PENDING, Ordering::AcqRel);
        (Snapshot(word & !PENDING), word & PENDING != 0)
    }
    pub(super) fn finish(&self, start: Snapshot, end: Snapshot) {
        // A newer load wins. Never retry an obsolete block.
        let _ = self
            .0
            .compare_exchange(start.0, end.0, Ordering::Release, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_preserves_plain_bits_and_defeats_identical_value_aba() {
        let publication = Publication::default();
        for trim in [-0.0, 0.0, f64::from_bits(1), 0.3, 1.0] {
            for bypass in [false, true] {
                let old = Snapshot::new(trim, bypass);
                let edit = Snapshot::new(0.25, !bypass);
                publication.activate(old);
                let (start, pending) = publication.begin();
                assert!(!pending);
                publication.replace(edit);
                publication.replace(old);
                publication.finish(start, edit);
                assert_eq!(publication.latest().trim().to_bits(), trim.to_bits());
                assert_eq!(publication.begin(), (old, true));
                publication.finish(old, edit);
                assert_eq!(publication.latest(), edit);
            }
        }
    }
}
