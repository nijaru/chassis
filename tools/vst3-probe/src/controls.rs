//! One control writer (serialized state calls), one serialized processing lane.
//! Exact publication for a unit-interval level and an optional Boolean bypass.

use chassis_runtime::{
    automation::ParameterEventValue,
    parameters::{ParameterIndex, ParameterStore},
    runtime::{InstanceRuntime, Processor},
};
use std::sync::atomic::{AtomicU64, Ordering};

// Nonnegative binary64 level <= 1 leaves bits 62 and 63 free. Give -0 its
// own unused code so even a plain load with a sign bit round-trips exactly.
const NEG_ZERO: u64 = 1.0_f64.to_bits() + 1;
const BYPASS: u64 = 1 << 62;
const PENDING: u64 = 1 << 63;

/// Stable parameter keys and their independent VST3 IDs.
#[derive(Clone, Copy)]
pub struct Bindings {
    pub level: (&'static str, u32),
    pub bypass: Option<(&'static str, u32)>,
    /// Unexposed preset fields which the active DSP never consumes.
    pub inert: &'static [&'static str],
}

impl Bindings {
    pub(super) fn is_bypass(self, id: u32) -> bool {
        self.bypass.is_some_and(|(_, bypass)| bypass == id)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Controls {
    pub(super) ids: Bindings,
    pub(super) level: ParameterIndex,
    pub(super) bypass: Option<ParameterIndex>,
}

impl Controls {
    pub(super) fn bind(store: &ParameterStore, ids: Bindings) -> Self {
        use chassis_runtime::parameters::ParameterKind;
        use vst3::Steinberg::Vst::kMaxParamId;
        assert!(ids.level.1 <= kMaxParamId);
        let level = store
            .float_parameter(ids.level.0)
            .expect("level key")
            .index();
        // The publication encoding is only valid for this precise domain.
        assert!(matches!(
            store.descriptor(level).unwrap().kind(),
            ParameterKind::Float {
                minimum: 0.0,
                maximum: 1.0,
                ..
            }
        ));
        let bypass = ids.bypass.map(|(key, id)| {
            assert!(id <= kMaxParamId);
            assert_ne!(id, ids.level.1);
            let index = store.boolean_parameter(key).expect("bypass key").index();
            assert!(store.descriptor(index).unwrap().is_bypass());
            index
        });
        // No control may silently disappear from a new export. Counting
        // plus coverage also rejects duplicate and unknown inert keys.
        assert_eq!(
            store.iter().count(),
            1 + usize::from(bypass.is_some()) + ids.inert.len()
        );
        assert!(store.iter().all(|(descriptor, _)| {
            let key = descriptor.key().as_str();
            key == ids.level.0
                || ids.bypass.is_some_and(|(k, _)| k == key)
                || ids.inert.contains(&key)
        }));
        Self { ids, level, bypass }
    }

    pub(super) fn read(self, store: &ParameterStore) -> Snapshot {
        let Some(ParameterEventValue::Float(level)) = store.get_event_value(self.level) else {
            unreachable!("bound level")
        };
        let bypass = self.bypass.is_some_and(|index| {
            let Some(ParameterEventValue::Boolean(value)) = store.get_event_value(index) else {
                unreachable!("bound bypass")
            };
            value
        });
        Snapshot::new(level, bypass)
    }

    pub(super) fn apply<P: Processor>(self, runtime: &mut InstanceRuntime<P>, state: Snapshot) {
        let mut params = runtime.parameters_mut();
        params
            .set_event_value(self.level, ParameterEventValue::Float(state.level()))
            .expect("admitted level");
        if let Some(index) = self.bypass {
            params
                .set_event_value(index, ParameterEventValue::Boolean(state.0 & BYPASS != 0))
                .expect("admitted bypass");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Snapshot(u64);
impl Snapshot {
    fn new(level: f64, bypass: bool) -> Self {
        assert!((0.0..=1.0).contains(&level));
        let bits = if level.to_bits() == (-0.0_f64).to_bits() {
            NEG_ZERO
        } else {
            level.to_bits()
        };
        Self(bits | if bypass { BYPASS } else { 0 })
    }
    pub(super) fn level(self) -> f64 {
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
                assert_eq!(publication.latest().level().to_bits(), trim.to_bits());
                assert_eq!(publication.begin(), (old, true));
                publication.finish(old, edit);
                assert_eq!(publication.latest(), edit);
            }
        }
    }
}
