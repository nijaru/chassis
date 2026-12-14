use std::{
    fmt,
    string::String,
    sync::{Arc, Mutex},
    vec::Vec,
};

use chassis_runtime::{
    automation::{ParameterEvent, ParameterEventChange, ParameterEventValue},
    controls::{ControlError, ControlValue},
    parameters::{
        ChoiceIndex, ChoiceOption, ParameterControlError, ParameterDescriptor, ParameterIndex,
        ParameterKind, ParameterStore, ParameterValue, ParameterValuesMut,
    },
    runtime::{BoundComponent, Component, StateExportError, ValidatedCustomState},
    schema::ComponentSchema,
    state::StateValue,
};
use clack_plugin::{
    events::{
        Event, UnknownEvent,
        event_types::{ParamModEvent, ParamValueEvent},
        io::InputEvents,
    },
    utils::ClapId,
};

mod control;
mod modulation;
mod publication;
mod state;

use publication::StatePublication;
pub(crate) use publication::{ControlSnapshot, ParameterGeneration, PublicationError};
pub(crate) use state::StateProjectionError;

const EXACT_INTEGER_LIMIT: f64 = 9_007_199_254_740_992.0;

#[derive(Debug)]
pub(crate) enum ParameterMappingError {
    Budget(StateExportError),
    MissingId(String),
    ExtraId(String),
    InvalidId(String),
    DuplicateId(u32),
    DuplicateKey(String),
    IntegerRangeNotRepresentable(String),
    ChoiceLabelsNotRepresentable(String),
}

impl fmt::Display for ParameterMappingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingId(parameter) => {
                write!(formatter, "parameter {parameter} has no CLAP ID mapping")
            }
            Self::ExtraId(parameter) => {
                write!(
                    formatter,
                    "CLAP ID mapping targets unknown parameter {parameter}"
                )
            }
            Self::InvalidId(parameter) => {
                write!(formatter, "parameter {parameter} has an invalid CLAP ID")
            }
            Self::DuplicateId(id) => write!(formatter, "CLAP parameter ID {id} is duplicated"),
            Self::DuplicateKey(key) => {
                write!(formatter, "parameter {key} has multiple CLAP ID mappings")
            }
            Self::IntegerRangeNotRepresentable(parameter) => write!(
                formatter,
                "integer parameter {parameter} exceeds the exactly representable CLAP range"
            ),
            Self::Budget(error) => error.fmt(formatter),
            Self::ChoiceLabelsNotRepresentable(parameter) => write!(
                formatter,
                "choice parameter {parameter} control text cannot round-trip through CLAP"
            ),
        }
    }
}

impl std::error::Error for ParameterMappingError {}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ClapParameterBinding<'a> {
    index: ParameterIndex,
    id: ClapId,
    descriptor: &'a ParameterDescriptor,
}

impl<'a> ClapParameterBinding<'a> {
    fn new(position: usize, id: ClapId, descriptor: &'a ParameterDescriptor) -> Self {
        let index = ParameterIndex::new(u32::try_from(position).expect("validated schema index"));
        Self {
            index,
            id,
            descriptor,
        }
    }

    pub(crate) fn id(&self) -> ClapId {
        self.id
    }

    pub(crate) fn descriptor(&self) -> &ParameterDescriptor {
        self.descriptor
    }

    pub(crate) fn store_plain(&self, store: &ParameterStore) -> Option<f64> {
        self.plain_value(store.get_event_value(self.index)?)
    }

    pub(crate) fn plain_range(&self) -> (f64, f64) {
        match self.descriptor.kind() {
            ParameterKind::Float {
                minimum, maximum, ..
            } => (*minimum, *maximum),
            ParameterKind::Integer {
                minimum, maximum, ..
            } => (integer_to_plain(*minimum), integer_to_plain(*maximum)),
            ParameterKind::Boolean { .. } => (0.0, 1.0),
            ParameterKind::Choice { options, .. } => (0.0, choice_plain_max(options)),
        }
    }

    /// Validate host plain values before CLAP's cast-equivalent stepped conversion.
    /// Semantic values and decoded state do not pass through this normalization.
    pub(crate) fn normalize_host_plain(&self, value: f64) -> Option<f64> {
        let (minimum, maximum) = self.plain_range();
        if !value.is_finite() || !(minimum..=maximum).contains(&value) {
            return None;
        }
        Some(match self.descriptor.kind() {
            ParameterKind::Float { .. } => value,
            _ => value.trunc(),
        })
    }

    pub(crate) fn flags(&self) -> clack_extensions::params::ParamInfoFlags {
        use clack_extensions::params::ParamInfoFlags;

        let mut flags = ParamInfoFlags::IS_AUTOMATABLE | ParamInfoFlags::REQUIRES_PROCESS;
        if matches!(
            self.descriptor.kind(),
            ParameterKind::Integer { .. }
                | ParameterKind::Boolean { .. }
                | ParameterKind::Choice { .. }
        ) {
            flags |= ParamInfoFlags::IS_STEPPED;
        }
        if self.descriptor.is_bypass() {
            flags |= ParamInfoFlags::IS_BYPASS;
        }
        if self.descriptor.global_modulation().is_some() {
            flags |= ParamInfoFlags::IS_MODULATABLE;
        }
        if matches!(self.descriptor.kind(), ParameterKind::Choice { .. }) {
            flags |= ParamInfoFlags::IS_ENUM;
        }
        flags
    }

    pub(crate) fn event_value(&self, value: f64) -> Option<ParameterEventValue> {
        self.process_value(self.normalize_host_plain(value)?)
    }

    /// Strict conversion of an already-normalized publication value.
    pub(crate) fn process_value(&self, value: f64) -> Option<ParameterEventValue> {
        let (minimum, maximum) = self.plain_range();
        if !value.is_finite() || !(minimum..=maximum).contains(&value) {
            return None;
        }
        match self.descriptor.kind() {
            ParameterKind::Float { .. } => Some(ParameterEventValue::Float(value)),
            ParameterKind::Integer { .. } => {
                integer_from_plain(value).map(ParameterEventValue::Integer)
            }
            ParameterKind::Boolean { .. } => match value {
                0.0 => Some(ParameterEventValue::Boolean(false)),
                1.0 => Some(ParameterEventValue::Boolean(true)),
                _ => None,
            },
            ParameterKind::Choice { options, .. } => {
                choice_option(options, value)?;
                // Preserve the validated plain stepped projection without
                // carrying schema text into the realtime event stream.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let index = value as usize;
                let index = u32::try_from(index).ok()?;
                Some(ParameterEventValue::Choice(ChoiceIndex::new(index)))
            }
        }
    }

    fn state_value(&self, value: f64) -> Option<StateValue> {
        match self.descriptor.kind() {
            ParameterKind::Float { .. } => Some(StateValue::Float(value)),
            ParameterKind::Integer { .. } => integer_from_plain(value).map(StateValue::Signed),
            ParameterKind::Boolean { .. } => match value {
                0.0 => Some(StateValue::Boolean(false)),
                1.0 => Some(StateValue::Boolean(true)),
                _ => None,
            },
            ParameterKind::Choice { options, .. } => choice_option(options, value)
                .map(|option| StateValue::Choice(option.id().as_str().to_owned())),
        }
    }

    fn plain_value(&self, value: ParameterEventValue) -> Option<f64> {
        self.descriptor.validate_event_value(&value).ok()?;
        Some(match value {
            ParameterEventValue::Float(value) => value,
            ParameterEventValue::Integer(value) => integer_to_plain(value),
            ParameterEventValue::Boolean(value) => f64::from(u8::from(value)),
            ParameterEventValue::Choice(value) => f64::from(value.get()),
        })
    }
}

#[allow(clippy::cast_precision_loss)]
fn integer_to_plain(value: i64) -> f64 {
    value as f64
}

fn integer_from_plain(value: f64) -> Option<i64> {
    if !value.is_finite()
        || value.fract() != 0.0
        || !(-EXACT_INTEGER_LIMIT..=EXACT_INTEGER_LIMIT).contains(&value)
    {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)]
    Some(value as i64)
}

/// Highest dense option index of a schema's choice set.
fn choice_plain_max(options: &[ChoiceOption]) -> f64 {
    options
        .len()
        .checked_sub(1)
        .and_then(|last| u32::try_from(last).ok())
        .map(f64::from)
        .expect("validated choice domain is nonempty and bounded by u32")
}

/// The option at one dense plain index, rejecting negative, fractional, or
/// out-of-range plain values.
fn choice_option(options: &[ChoiceOption], plain: f64) -> Option<&ChoiceOption> {
    if !plain.is_finite() || plain < 0.0 || plain.fract() != 0.0 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let index = plain as usize;
    options.get(index)
}

pub(crate) struct ClapStateProjection {
    schema: Arc<ComponentSchema>,
    ids: Vec<ClapId>,
    id_lookup: Vec<usize>,
    publication: StatePublication,
    pub(crate) modulation: modulation::ModulationProjection,
    // The initial state is installed before the adapter is exposed to the host.
    // Only setup/state callers acquire this lock; callbacks see an atomic epoch.
    custom: Mutex<ValidatedCustomState>,
    maximum_input_events: u32,
}

impl ClapStateProjection {
    pub(crate) fn new<C: Component>(
        component: &BoundComponent<C>,
        mappings: &[(&str, u32)],
    ) -> Result<Self, ParameterMappingError> {
        let defaults = component.defaults();
        defaults
            .check_wire_budget(chassis_runtime::state::StateLimits::default())
            .map_err(ParameterMappingError::Budget)?;
        let schema = component.shared_schema();
        let descriptors = schema.parameters();
        let mut mapped = vec![None; descriptors.len()];
        for &(key, raw) in mappings {
            let index = schema
                .parameter_index(key)
                .ok_or_else(|| ParameterMappingError::ExtraId(key.to_owned()))?;
            let position = usize::try_from(index.get()).expect("schema index fits usize");
            let id = ClapId::from_raw(raw)
                .ok_or_else(|| ParameterMappingError::InvalidId(key.to_owned()))?;
            if mapped[position].replace(id).is_some() {
                return Err(ParameterMappingError::DuplicateKey(key.to_owned()));
            }
        }
        let mut ids = Vec::with_capacity(descriptors.len());
        let mut initial_values = Vec::with_capacity(descriptors.len());
        for (descriptor, id) in descriptors.iter().zip(mapped) {
            let id = id.ok_or_else(|| {
                ParameterMappingError::MissingId(descriptor.key().as_str().to_owned())
            })?;
            if let ParameterKind::Integer {
                minimum, maximum, ..
            } = descriptor.kind()
                && (*minimum < -(1_i64 << 53) || *maximum > (1_i64 << 53))
            {
                return Err(ParameterMappingError::IntegerRangeNotRepresentable(
                    descriptor.key().as_str().to_owned(),
                ));
            }
            let binding = ClapParameterBinding::new(ids.len(), id, descriptor);
            if !binding.choice_text_representable() {
                return Err(ParameterMappingError::ChoiceLabelsNotRepresentable(
                    descriptor.key().as_str().to_owned(),
                ));
            }
            ids.push(id);
            initial_values.push(
                binding
                    .store_plain(defaults.parameters())
                    .expect("representable bound default"),
            );
        }

        let mut id_lookup: Vec<_> = (0..ids.len()).collect();
        id_lookup.sort_unstable_by_key(|index| ids[*index]);
        for pair in id_lookup.windows(2) {
            if ids[pair[0]] == ids[pair[1]] {
                return Err(ParameterMappingError::DuplicateId(ids[pair[0]].get()));
            }
        }

        Ok(Self {
            modulation: modulation::ModulationProjection::new(descriptors),
            schema,
            ids,
            id_lookup,
            publication: StatePublication::new(&initial_values),
            custom: Mutex::new(defaults.custom_state().clone()),
            maximum_input_events: 1024,
        })
    }

    pub(crate) fn with_input_event_bound(mut self, maximum: u32) -> Self {
        self.maximum_input_events = maximum;
        self
    }

    pub(crate) fn len(&self) -> usize {
        self.ids.len()
    }

    pub(crate) fn binding(&self, index: usize) -> ClapParameterBinding<'_> {
        ClapParameterBinding::new(index, self.ids[index], &self.schema.parameters()[index])
    }

    fn bindings(&self) -> impl Iterator<Item = ClapParameterBinding<'_>> {
        (0..self.len()).map(|index| self.binding(index))
    }

    pub(crate) fn index_for_id(&self, id: ClapId) -> Option<usize> {
        self.id_lookup
            .binary_search_by_key(&id, |index| self.ids[*index])
            .ok()
            .map(|position| self.id_lookup[position])
    }

    pub(crate) fn binding_for_id(&self, id: ClapId) -> Option<ClapParameterBinding<'_>> {
        Some(self.binding(self.index_for_id(id)?))
    }

    pub(crate) fn parameter_index(&self, key: &str) -> Option<ParameterIndex> {
        self.schema.parameter_index(key)
    }

    pub(crate) fn value_control(&self, index: usize) -> Result<f64, ParameterSyncError> {
        self.publication
            .value_control(index)
            .map_err(ParameterSyncError::Publication)
    }

    pub(crate) fn control_snapshot(
        &self,
        index: usize,
    ) -> Result<ControlSnapshot, ParameterSyncError> {
        self.publication
            .control_snapshot(index)
            .map_err(ParameterSyncError::Publication)
    }

    /// Prepare admission off-thread, before acquiring any publication writer.
    pub(crate) fn prepare_control(
        &self,
        parameter: ParameterIndex,
        value: ControlValue,
    ) -> Result<ControlSnapshot, ControlError> {
        let binding = usize::try_from(parameter.get())
            .ok()
            .filter(|&index| index < self.len())
            .map(|index| self.binding(index))
            .ok_or(ControlError::UnknownParameter(parameter))?;
        match value {
            ControlValue::Plain(value) => {
                binding
                    .descriptor
                    .validate_event_value(&value)
                    .map_err(ControlError::InvalidValue)?;
                let plain = binding
                    .plain_value(value)
                    .expect("descriptor-validated payload has a CLAP plain projection");
                Ok(ControlSnapshot::plain(plain))
            }
            ControlValue::Normalized(coordinate) => {
                if !matches!(binding.descriptor.kind(), ParameterKind::Float { .. }) {
                    return Err(ControlError::Mapping(ParameterControlError::InvalidPolicy(
                        "normalized source coordinates require a float parameter",
                    )));
                }
                let ParameterValue::Float(plain) = binding
                    .descriptor
                    .normalized_to_value(coordinate)
                    .map_err(ControlError::Mapping)?
                else {
                    unreachable!("a float descriptor maps to a float value")
                };
                Ok(ControlSnapshot {
                    plain,
                    coordinate: Some(coordinate),
                })
            }
        }
    }

    pub(crate) fn publish_control(
        &self,
        parameter: ParameterIndex,
        value: ControlSnapshot,
    ) -> Result<u64, ParameterSyncError> {
        let index = usize::try_from(parameter.get())
            .ok()
            .filter(|index| *index < self.len())
            .ok_or(ParameterSyncError::InvalidPublishedValue)?;
        self.publication
            .publish_control_value(index, value)
            .map_err(ParameterSyncError::Publication)
    }

    // The caller holds the delivery claim against local edits/full loads;
    // ingress is serialized in the same callback consumer domain.
    pub(crate) fn notification_superseded(&self, parameter: ParameterIndex, revision: u64) -> bool {
        let index = usize::try_from(parameter.get()).expect("validated index fits usize");
        self.publication.notification_superseded(index, revision)
    }

    pub(crate) fn apply_input(&self, input: &InputEvents<'_>) -> Result<(), ParameterSyncError> {
        self.check_healthy()?;
        // A void flush rejects a malformed recognized batch before any mutation.
        // The host's borrowed event list is immutable for this callback. Timing
        // is intentionally ignored; accepted changes retain list order.
        if input.len() > self.maximum_input_events
            || input
                .into_iter()
                .any(|event| normalize_input_event(self, event).is_err())
        {
            return Ok(());
        }
        for event in input {
            let Some(event) = normalize_input_event(self, event)
                .expect("the immutable flush batch was validated")
            else {
                continue;
            };
            match event.change() {
                ParameterEventChange::Set(value) => {
                    let index = usize::try_from(event.parameter().get())
                        .expect("validated dense index fits usize");
                    let plain = self
                        .binding(index)
                        .plain_value(value)
                        .expect("normalized value belongs to this binding");
                    // No writer gate spans the next foreign input.get callback.
                    self.publication
                        .try_publish_value(index, plain)
                        .map_err(ParameterSyncError::Publication)?;
                }
                ParameterEventChange::Modulate { amount } => {
                    self.modulation.set(event.parameter(), amount);
                }
                ParameterEventChange::Linear { .. }
                | ParameterEventChange::NormalizedSet { .. }
                | ParameterEventChange::NormalizedLinear { .. } => {
                    unreachable!("CLAP input events encode only plain sets and modulation")
                }
            }
        }
        Ok(())
    }

    pub(crate) fn check_healthy(&self) -> Result<(), ParameterSyncError> {
        self.publication
            .check_healthy()
            .map_err(ParameterSyncError::Publication)
    }

    #[cfg(test)]
    pub(crate) fn apply_plain_value(&self, id: ClapId, value: f64) -> bool {
        let Some(binding) = self.binding_for_id(id) else {
            return false;
        };
        let Some(plain) = binding
            .event_value(value)
            .and_then(|event| binding.plain_value(event))
        else {
            return false;
        };
        self.publish_control(binding.index, ControlSnapshot::plain(plain))
            .is_ok()
    }

    /// Synchronize one coherent generation, or keep the last values on contention.
    /// The cache certifies the whole store; callers invalidate it after any local
    /// mutation that was not successfully published. The cached token also
    /// certifies this activation's custom epoch. An epoch mismatch is checked
    /// before store mutation; contention returns no token, so callers must
    /// withhold both automation and endpoint publication for that block.
    pub(crate) fn sync_into(
        &self,
        mut store: ParameterValuesMut<'_>,
        scratch: &mut [ControlSnapshot],
        synchronized_generation: Option<ParameterGeneration>,
        activation_custom_generation: u64,
    ) -> Result<Option<ParameterGeneration>, ParameterSyncError> {
        self.check_healthy()?;
        if scratch.len() != self.publication.len() {
            return Err(ParameterSyncError::InvalidPublishedValue);
        }
        let current = self.publication.completed_generation();
        if current.is_some() && current == synchronized_generation {
            return Ok(current);
        }
        let Some(snapshot) = self.publication.try_snapshot_controls_into(scratch) else {
            return Ok(None);
        };
        if snapshot.custom_generation != activation_custom_generation {
            return Err(ParameterSyncError::CustomStateChanged);
        }
        if self
            .bindings()
            .zip(scratch.iter().copied())
            .any(|(binding, value)| {
                binding.process_value(value.plain).is_none()
                    || value.coordinate.is_some_and(|coordinate| {
                        !matches!(binding.descriptor.kind(), ParameterKind::Float { .. })
                            || !coordinate.is_finite()
                            || !(0.0..=1.0).contains(&coordinate)
                    })
            })
        {
            return Err(ParameterSyncError::InvalidPublishedValue);
        }
        for (binding, value) in self.bindings().zip(scratch.iter().copied()) {
            if let Some(coordinate) = value.coordinate {
                // Forward mapping is bounded realtime work by FloatMapping's
                // author contract. Divergence is fatal, never a partial-store
                // recovery promise; no inverse/presentation hook is invoked.
                store
                    .set_normalized_index(binding.index, coordinate)
                    .map_err(|_| ParameterSyncError::StoreRejected)?;
                let Some(ParameterEventValue::Float(mapped)) = store.get_event_value(binding.index)
                else {
                    return Err(ParameterSyncError::StoreRejected);
                };
                if mapped.to_bits() != value.plain.to_bits() {
                    return Err(ParameterSyncError::StoreRejected);
                }
            } else {
                let parameter = binding
                    .process_value(value.plain)
                    .ok_or(ParameterSyncError::InvalidPublishedValue)?;
                store
                    .set_event_value(binding.index, parameter)
                    .map_err(|_| ParameterSyncError::StoreRejected)?;
            }
        }
        Ok(Some(snapshot.generation))
    }

    /// Project completed runtime values without replaying automation. The token
    /// must be the baseline actually synchronized before this block's DSP.
    pub(crate) fn publish_parameters(
        &self,
        store: &ParameterStore,
        expected_generation: Option<ParameterGeneration>,
        scratch: &mut [ControlSnapshot],
        changed: &[bool],
    ) -> Result<Option<ParameterGeneration>, ParameterSyncError> {
        self.check_healthy()?;
        if scratch.len() != self.publication.len() || changed.len() != self.publication.len() {
            return Err(ParameterSyncError::InvalidPublishedValue);
        }
        let Some(generation) = expected_generation else {
            return Ok(None);
        };
        for ((binding, target), changed) in self.bindings().zip(scratch.iter_mut()).zip(changed) {
            if !changed {
                continue;
            }
            let plain = binding
                .store_plain(store)
                .ok_or(ParameterSyncError::StoreRejected)?;
            let coordinate = if matches!(binding.descriptor.kind(), ParameterKind::Float { .. }) {
                store
                    .normalized_coordinate(binding.index)
                    .map_err(|_| ParameterSyncError::StoreRejected)?
            } else {
                None
            };
            *target = ControlSnapshot { plain, coordinate };
        }
        self.publication
            .try_publish_values_from(generation, scratch, changed)
            .map_err(ParameterSyncError::Publication)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParameterSyncError {
    Publication(PublicationError),
    CustomStateChanged,
    InvalidPublishedValue,
    StoreRejected,
}

impl fmt::Display for ParameterSyncError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Publication(error) => error.fmt(formatter),
            Self::CustomStateChanged => {
                formatter.write_str("custom-state resources require reactivation")
            }
            Self::InvalidPublishedValue => {
                formatter.write_str("parameter projection contained an invalid value")
            }
            Self::StoreRejected => {
                formatter.write_str("parameter projection was rejected by the active schema")
            }
        }
    }
}

impl std::error::Error for ParameterSyncError {}

pub(crate) fn normalize_input_event(
    state: &ClapStateProjection,
    event: &UnknownEvent,
) -> Result<Option<ParameterEvent>, &'static str> {
    let header = event.header().as_raw();
    if header.space_id != 0 {
        return Ok(None);
    }
    let (id, time, value, is_modulation, global) = match header.type_ {
        ParamValueEvent::TYPE_ID => {
            let event = event
                .as_event::<ParamValueEvent>()
                .ok_or("Malformed CLAP parameter value event")?;
            let raw = event.as_raw();
            let global =
                raw.note_id == -1 && raw.port_index == -1 && raw.channel == -1 && raw.key == -1;
            (event.param_id(), event.time(), event.value(), false, global)
        }
        ParamModEvent::TYPE_ID => {
            let event = event
                .as_event::<ParamModEvent>()
                .ok_or("Malformed CLAP parameter modulation event")?;
            let raw = event.as_raw();
            let global =
                raw.note_id == -1 && raw.port_index == -1 && raw.channel == -1 && raw.key == -1;
            (event.param_id(), event.time(), event.amount(), true, global)
        }
        _ => return Ok(None),
    };
    let Some(binding) = id.and_then(|id| state.binding_for_id(id)) else {
        return Ok(None);
    };
    if !global {
        return Err("CLAP targeted parameter events are unsupported");
    }
    if is_modulation {
        binding
            .descriptor
            .validate_modulation_amount(value)
            .map_err(|_| "Invalid CLAP global modulation amount")?;
        Ok(Some(ParameterEvent::modulation(time, binding.index, value)))
    } else {
        let value = binding
            .event_value(value)
            .ok_or("Invalid CLAP parameter value")?;
        Ok(Some(ParameterEvent::set(time, binding.index, value)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chassis_runtime::{
        automation::{ParameterEventChange, ParameterEvents},
        parameters::{ChoiceId, ChoiceOption, ParameterDescriptor, ParameterStore, ParameterValue},
        state::{StateDocument, StateEntry, StateLimits},
    };
    use clack_plugin::events::Pckn;

    #[derive(Debug, PartialEq)]
    struct Plateau;

    impl chassis_runtime::parameters::FloatMapping for Plateau {
        fn validate(&self, _: f64, _: f64) -> Result<(), ParameterControlError> {
            Ok(())
        }
        fn normalized_to_plain(&self, coordinate: f64) -> f64 {
            if (0.25..=0.75).contains(&coordinate) {
                0.5
            } else {
                coordinate
            }
        }
        fn plain_to_normalized(&self, plain: f64) -> Result<f64, ParameterControlError> {
            Ok(plain)
        }
    }

    #[test]
    fn prepared_controls_validate_schema_and_preserve_noninjective_coordinates() {
        let descriptors = [
            ParameterDescriptor::float("gain", "Gain", 0.0, 1.0, 0.5)
                .unwrap()
                .with_float_mapping(Plateau)
                .unwrap(),
            ParameterDescriptor::boolean("bypass", "Bypass", false).unwrap(),
        ];
        let state =
            ClapStateProjection::for_test(&descriptors, &[("gain", 1), ("bypass", 2)]).unwrap();
        let a = ParameterIndex::new(0);
        let b = ParameterIndex::new(1);
        assert!(matches!(
            state.prepare_control(ParameterIndex::new(2), ControlValue::Normalized(0.5)),
            Err(ControlError::UnknownParameter(_))
        ));
        assert!(matches!(
            state.prepare_control(b, ControlValue::Normalized(0.5)),
            Err(ControlError::Mapping(ParameterControlError::InvalidPolicy(
                _
            )))
        ));
        for bad in [f64::NAN, f64::INFINITY, -0.1, 1.1] {
            assert!(matches!(
                state.prepare_control(a, ControlValue::Normalized(bad)),
                Err(ControlError::Mapping(
                    ParameterControlError::InvalidNormalized
                ))
            ));
            assert!(matches!(
                state.prepare_control(a, ControlValue::Plain(ParameterEventValue::Float(bad))),
                Err(ControlError::InvalidValue(_))
            ));
        }
        assert!(matches!(
            state.prepare_control(a, ControlValue::Plain(ParameterEventValue::Boolean(true))),
            Err(ControlError::InvalidValue(_))
        ));
        let mut store = ParameterStore::new(&descriptors).unwrap();
        let mut scratch = [ControlSnapshot::plain(0.0); 2];
        for coordinate in [0.25, 0.75, -0.0] {
            let prepared = state
                .prepare_control(a, ControlValue::Normalized(coordinate))
                .unwrap();
            let revision = state.publish_control(a, prepared).unwrap();
            assert!(!state.notification_superseded(a, revision));
            let observed = state.control_snapshot(0).unwrap();
            assert_eq!(observed.plain.to_bits(), prepared.plain.to_bits());
            assert_eq!(observed.coordinate.unwrap().to_bits(), coordinate.to_bits());
            state
                .sync_into(store.values_mut(), &mut scratch, None, 0)
                .unwrap()
                .unwrap();
            assert_eq!(
                store.normalized_coordinate(a).unwrap().unwrap().to_bits(),
                coordinate.to_bits()
            );
            assert_eq!(
                store.get_event_value(a),
                Some(ParameterEventValue::Float(prepared.plain))
            );
        }
        // A same-value plain edit still clears provenance through the real UI publisher.
        let plain = state
            .prepare_control(a, ControlValue::Plain(ParameterEventValue::Float(0.0)))
            .unwrap();
        state.publish_control(a, plain).unwrap();
        state
            .sync_into(store.values_mut(), &mut scratch, None, 0)
            .unwrap()
            .unwrap();
        assert_eq!(store.normalized_coordinate(a), Ok(None));
    }

    #[test]
    fn completed_pairs_publish_only_base_touched_parameters() {
        let descriptors = [
            ParameterDescriptor::float("gain", "Gain", 0.0, 1.0, 0.5)
                .unwrap()
                .with_float_mapping(Plateau)
                .unwrap(),
            ParameterDescriptor::boolean("bypass", "Bypass", false).unwrap(),
        ];
        let state =
            ClapStateProjection::for_test(&descriptors, &[("gain", 1), ("bypass", 2)]).unwrap();
        let a = ParameterIndex::new(0);
        let local = state
            .prepare_control(a, ControlValue::Normalized(0.25))
            .unwrap();
        let revision = state.publish_control(a, local).unwrap();
        let mut store = ParameterStore::new(&descriptors).unwrap();
        let mut scratch = [ControlSnapshot::plain(0.0); 2];
        let baseline = state
            .sync_into(store.values_mut(), &mut scratch, None, 0)
            .unwrap();
        store.set("bypass", ParameterValue::Boolean(true)).unwrap();
        let completed = state
            .publish_parameters(&store, baseline, &mut scratch, &[false, true])
            .unwrap();
        assert!(completed.is_some());
        assert_eq!(state.control_snapshot(0).unwrap(), local);
        assert!(!state.notification_superseded(a, revision));
        store.set_normalized_index(a, 0.75).unwrap();
        let completed = state
            .publish_parameters(&store, completed, &mut scratch, &[true, false])
            .unwrap();
        assert!(completed.is_some());
        assert!(state.notification_superseded(a, revision));
        assert_eq!(
            state.control_snapshot(0).unwrap(),
            ControlSnapshot {
                plain: 0.5,
                coordinate: Some(0.75)
            }
        );
        store.reset();
        state
            .sync_into(store.values_mut(), &mut scratch, None, 0)
            .unwrap()
            .unwrap();
        assert_eq!(store.normalized_coordinate(a), Ok(Some(0.75)));
        assert_eq!(store.get("bypass"), Some(&ParameterValue::Boolean(true)));
    }

    #[test]
    fn pair_sync_prevalidates_all_inputs_and_rejects_mapper_disagreement() {
        let descriptors = descriptors();
        let state = ClapStateProjection::for_test(
            &descriptors,
            &[("gain", 1), ("steps", 2), ("bypass", 3)],
        )
        .unwrap();
        let mut store = ParameterStore::new(&descriptors).unwrap();
        let mut scratch = [ControlSnapshot::plain(0.0); 3];
        // Deliberately corrupt private publication to model an internal bug.
        state
            .publication
            .publish_control_value(0, ControlSnapshot::plain(0.75))
            .unwrap();
        for bad in [
            ControlSnapshot {
                plain: 2.0,
                coordinate: Some(0.5),
            }, // non-float
            ControlSnapshot {
                plain: 2.0,
                coordinate: Some(f64::INFINITY),
            },
            ControlSnapshot::plain(99.0),
        ] {
            state.publication.publish_control_value(1, bad).unwrap();
            assert_eq!(
                state.sync_into(store.values_mut(), &mut scratch, None, 0),
                Err(ParameterSyncError::InvalidPublishedValue)
            );
            assert_eq!(store.get("gain"), Some(&ParameterValue::Float(0.5)));
        }
        state
            .publication
            .publish_control_value(1, ControlSnapshot::plain(0.0))
            .unwrap();
        for coordinate in [f64::NEG_INFINITY, -0.1, 1.1] {
            state
                .publication
                .publish_control_value(
                    0,
                    ControlSnapshot {
                        plain: 0.75,
                        coordinate: Some(coordinate),
                    },
                )
                .unwrap();
            assert_eq!(
                state.sync_into(store.values_mut(), &mut scratch, None, 0),
                Err(ParameterSyncError::InvalidPublishedValue)
            );
        }
        state
            .publication
            .publish_control_value(
                0,
                ControlSnapshot {
                    plain: 0.75,
                    coordinate: Some(0.5),
                },
            )
            .unwrap();
        assert_eq!(
            state.sync_into(store.values_mut(), &mut scratch, None, 0),
            Err(ParameterSyncError::StoreRejected)
        );
        // Mapper disagreement is a fatal run error, not a partial-DSP rollback promise.
    }

    fn normalized_events(
        state: &ClapStateProjection,
        input: &InputEvents<'_>,
        output: &mut Vec<ParameterEvent>,
    ) -> Result<(), &'static str> {
        let bound = u32::try_from(output.capacity()).expect("small fixture event bound");
        let mut scratch = crate::input_events::InputScratch::new(
            bound,
            0,
            state.maximum_input_events,
            chassis_runtime::midi::MidiEventLimits::default(),
        )
        .expect("small fixture scratch allocation");
        let notes = crate::event_ports::ClapEventPorts::new(&[], &[]).expect("empty note schema");
        let result = scratch.normalize(state, &notes, input, 4);
        *output = scratch.parameters;
        result
    }

    fn descriptors() -> Vec<ParameterDescriptor> {
        vec![
            ParameterDescriptor::float("gain", "Gain", 0.0, 1.0, 0.5)
                .expect("float parameter is valid"),
            ParameterDescriptor::integer("steps", "Steps", -4, 4, 0)
                .expect("integer parameter is valid"),
            ParameterDescriptor::boolean("bypass", "Bypass", false)
                .expect("boolean parameter is valid"),
        ]
    }

    #[test]
    fn stepped_host_values_truncate_but_semantic_projection_stays_strict() {
        let state = ClapStateProjection::for_test(
            &descriptors(),
            &[("gain", 1), ("steps", 2), ("bypass", 3)],
        )
        .unwrap();
        let integer = state.binding(1);
        let boolean = state.binding(2);
        for (plain, expected) in [
            (0.0, 0.0),
            (0.0101, 0.0),
            (0.49, 0.0),
            (0.5, 0.0),
            (0.99, 0.0),
            (1.0, 1.0),
        ] {
            // CLAP params.h: stepped doubles convert using a cast (trunc).
            assert_eq!(boolean.normalize_host_plain(plain), Some(expected));
            assert_eq!(
                boolean.event_value(plain),
                Some(ParameterEventValue::Boolean(expected > 0.0))
            );
            assert!(state.apply_plain_value(ClapId::new(3), plain));
            assert_eq!(
                state.value_control(2).unwrap().to_bits(),
                expected.to_bits()
            );
        }
        for (plain, expected) in [(-2.7, -2), (2.7, 2)] {
            assert_eq!(
                integer.normalize_host_plain(plain),
                Some(integer_to_plain(expected))
            );
            assert_eq!(
                integer.event_value(plain),
                Some(ParameterEventValue::Integer(expected))
            );
            assert!(state.apply_plain_value(ClapId::new(2), plain));
            assert_eq!(
                state.value_control(1).unwrap().to_bits(),
                integer_to_plain(expected).to_bits()
            );
        }
        for invalid in [f64::NAN, f64::INFINITY, -0.1, 1.1] {
            assert_eq!(boolean.normalize_host_plain(invalid), None);
            assert_eq!(boolean.event_value(invalid), None);
            assert!(!state.apply_plain_value(ClapId::new(3), invalid));
        }
        for binding in [integer, boolean] {
            assert!(binding.process_value(0.25).is_none());
            assert!(binding.state_value(0.25).is_none());
        }
    }

    #[test]
    fn choice_metadata_and_host_values_use_dense_option_indices() {
        let choice = ParameterDescriptor::choice(
            "mode",
            "Mode",
            vec![
                ChoiceOption::new("clean", "Clean").expect("choice is valid"),
                ChoiceOption::new("warm", "Warm").expect("choice is valid"),
            ],
            "warm",
        )
        .expect("choice parameter is valid");
        let state = ClapStateProjection::for_test(&[choice], &[("mode", 1)])
            .expect("choice parameters map");
        let binding = state.binding(0);
        assert_eq!(binding.plain_range(), (0.0, 1.0));
        assert!((state.value_control(0).unwrap() - 1.0).abs() <= f64::EPSILON);
        assert!(
            binding
                .flags()
                .contains(clack_extensions::params::ParamInfoFlags::IS_ENUM)
        );
        assert_eq!(binding.normalize_host_plain(0.99), Some(0.0));
        assert_eq!(
            binding.event_value(0.99),
            Some(ParameterEventValue::Choice(ChoiceIndex::new(0)))
        );
        assert!(state.apply_plain_value(ClapId::new(1), 0.99));
        assert_eq!(state.value_control(0).unwrap().to_bits(), 0.0_f64.to_bits());
    }

    #[test]
    fn host_ids_must_map_one_to_one_onto_the_schema() {
        use ParameterMappingError::{DuplicateId, DuplicateKey, ExtraId, InvalidId, MissingId};
        let descriptors = descriptors();
        let project =
            |mappings: &[(&str, u32)]| ClapStateProjection::for_test(&descriptors, mappings);
        assert!(matches!(project(&[("gain", u32::MAX)]), Err(InvalidId(_))));
        assert!(matches!(project(&[("other", 1)]), Err(ExtraId(_))));
        assert!(
            matches!(project(&[("gain", 1), ("steps", 2)]), Err(MissingId(key)) if key == "bypass")
        );
        assert!(
            matches!(project(&[("gain", 1), ("gain", 2)]), Err(DuplicateKey(key)) if key == "gain")
        );
        assert!(matches!(
            project(&[("bypass", 7), ("steps", 3), ("gain", 7)]),
            Err(DuplicateId(7))
        ));
    }

    #[test]
    fn choice_mapping_rejects_labels_that_cannot_text_round_trip() {
        for labels in [
            ["Same", "Same"],
            [" Clean", "Warm"],
            ["Clean", "Warm "],
            ["Clean", "Warm\0"],
        ] {
            let descriptor = ParameterDescriptor::choice(
                "mode",
                "Mode",
                vec![
                    ChoiceOption::new("clean", labels[0]).unwrap(),
                    ChoiceOption::new("warm", labels[1]).unwrap(),
                ],
                "clean",
            )
            .unwrap();
            assert!(ClapStateProjection::for_test(&[descriptor], &[("mode", 1)]).is_err());
        }
    }

    #[test]
    fn integer_mapping_rejects_values_rounded_into_the_exact_boundary() {
        for value in [-(1_i64 << 53) - 1, (1_i64 << 53) + 1] {
            let descriptor = ParameterDescriptor::integer("large", "Large", value, value, value)
                .expect("integer schema is valid");
            assert!(matches!(
                ClapStateProjection::for_test(&[descriptor], &[("large", 1)]),
                Err(ParameterMappingError::IntegerRangeNotRepresentable(_))
            ));
        }
    }

    #[test]
    fn total_input_bound_rejects_unknown_events_and_entire_flush_batch() {
        let descriptor =
            ParameterDescriptor::float("gain", "Gain", 0.0, 1.0, 0.0).expect("schema is valid");
        let state = ClapStateProjection::for_test(&[descriptor], &[("gain", 1)])
            .expect("mapping is valid")
            .with_input_event_bound(1);
        let raw = [
            ParamValueEvent::new(0, ClapId::new(1), Pckn::match_all(), 0.25),
            ParamValueEvent::new(0, ClapId::new(999), Pckn::match_all(), 0.75),
        ];
        let input = InputEvents::from_buffer(&raw);
        let mut normalized = Vec::with_capacity(2);
        assert_eq!(
            normalized_events(&state, &input, &mut normalized),
            Err("CLAP input event count exceeds the activation bound")
        );
        assert_eq!(normalized, []);
        state.apply_input(&input).unwrap();
        assert_eq!(state.value_control(0).unwrap().to_bits(), 0.0_f64.to_bits());
    }

    #[test]
    fn targeted_parameter_events_never_become_global_updates() {
        use clack_plugin::events::Match;
        let descriptor =
            ParameterDescriptor::float("gain", "Gain", 0.0, 1.0, 0.0).expect("schema is valid");
        let state =
            ClapStateProjection::for_test(&[descriptor], &[("gain", 1)]).expect("mapping is valid");
        for target in [
            Pckn::new(0_u16, Match::All, Match::All, Match::All),
            Pckn::new(Match::All, 0_u16, Match::All, Match::All),
            Pckn::new(Match::All, Match::All, 60_u16, Match::All),
            Pckn::new(Match::All, Match::All, Match::All, 1_u32),
        ] {
            let raw = [ParamValueEvent::new(0, ClapId::new(1), target, 0.75)];
            let input = InputEvents::from_buffer(&raw);
            let mut normalized = Vec::with_capacity(1);
            assert_eq!(
                normalized_events(&state, &input, &mut normalized),
                Err("CLAP targeted parameter events are unsupported")
            );
            state.apply_input(&input).unwrap();
            assert_eq!(state.value_control(0).unwrap().to_bits(), 0.0_f64.to_bits());
        }
    }

    #[test]
    fn input_events_normalize_to_dense_parameter_indices() {
        let descriptors = descriptors();
        let state = ClapStateProjection::for_test(
            &descriptors,
            &[("steps", 0), ("bypass", 13), ("gain", 71)],
        )
        .expect("parameter mapping is valid");
        assert_eq!(state.binding(0).index, ParameterIndex::new(0));
        assert_eq!(state.binding(1).index, ParameterIndex::new(1));
        let raw = [
            ParamValueEvent::new(0, ClapId::new(71), Pckn::match_all(), 0.25),
            ParamValueEvent::new(2, ClapId::new(0), Pckn::match_all(), 3.0),
        ];
        let input = InputEvents::from_buffer(&raw);
        let mut normalized = Vec::with_capacity(2);
        normalized_events(&state, &input, &mut normalized).expect("events normalize");
        let events = ParameterEvents::new(&normalized, 4, 2).expect("events are valid");

        assert_eq!(events.len(), 2);
        assert_eq!(
            events.iter().next().expect("first event").parameter(),
            ParameterIndex::new(0)
        );
        assert_eq!(
            events.iter().nth(1).expect("second event").parameter(),
            ParameterIndex::new(1)
        );
        assert_eq!(
            events.iter().nth(1).expect("second event").change(),
            ParameterEventChange::Set(ParameterEventValue::Integer(3))
        );

        let mut bounded = Vec::with_capacity(1);
        assert_eq!(
            normalized_events(&state, &input, &mut bounded),
            Err("CLAP parameter event count exceeds the activation bound")
        );
    }

    #[test]
    fn control_projection_syncs_transactionally_into_active_store() {
        let descriptors = descriptors();
        let state = ClapStateProjection::for_test(
            &descriptors,
            &[("gain", 1), ("steps", 2), ("bypass", 3)],
        )
        .expect("parameter mapping is valid");
        assert!(state.apply_plain_value(ClapId::new(1), 0.75));
        assert!(state.apply_plain_value(ClapId::new(2), -2.0));
        let mut store = ParameterStore::new(&descriptors).expect("schema is valid");
        let mut scratch = vec![ControlSnapshot::plain(0.0); 3];
        state
            .sync_into(store.values_mut(), &mut scratch, None, 0)
            .expect("projection syncs");
        assert_eq!(store.get("gain"), Some(&ParameterValue::Float(0.75)));
        assert_eq!(store.get("steps"), Some(&ParameterValue::Integer(-2)));

        store.reset();
        state
            .sync_into(store.values_mut(), &mut scratch, None, 0)
            .expect("new runtime with no cached generation syncs");
        assert_eq!(store.get("gain"), Some(&ParameterValue::Float(0.75)));
        assert_eq!(store.get("steps"), Some(&ParameterValue::Integer(-2)));
    }

    #[test]
    fn completed_runtime_projection_preserves_untouched_values_and_restores_newer_control() {
        let descriptors = descriptors();
        let state = ClapStateProjection::for_test(
            &descriptors,
            &[("gain", 1), ("steps", 2), ("bypass", 3)],
        )
        .expect("parameter mapping is valid");
        let mut store = ParameterStore::new(&descriptors).expect("schema is valid");
        let mut scratch = vec![ControlSnapshot::plain(0.0); 3];
        assert!(state.apply_plain_value(ClapId::new(2), -2.0));
        let baseline = state
            .sync_into(store.values_mut(), &mut scratch, None, 0)
            .unwrap();
        store.set("gain", ParameterValue::Float(0.75)).unwrap();
        let published = state
            .publish_parameters(&store, baseline, &mut scratch, &[true, false, false])
            .unwrap();
        assert!(published.is_some());
        assert!((state.value_control(0).unwrap() - 0.75).abs() <= f64::EPSILON);
        assert!((state.value_control(1).unwrap() + 2.0).abs() <= f64::EPSILON);

        // A control edit after the block baseline wins over the whole completed
        // store, including the untouched integer and local automated float.
        store.set("gain", ParameterValue::Float(0.25)).unwrap();
        assert!(state.apply_plain_value(ClapId::new(2), 4.0));
        let rejected = state
            .publish_parameters(&store, published, &mut scratch, &[true, false, false])
            .unwrap();
        assert!(rejected.is_none());
        let synchronized = state
            .sync_into(store.values_mut(), &mut scratch, rejected, 0)
            .unwrap();
        assert!(synchronized.is_some());
        assert_eq!(store.get("gain"), Some(&ParameterValue::Float(0.75)));
        assert_eq!(store.get("steps"), Some(&ParameterValue::Integer(4)));

        // A missing start token cannot be reacquired after DSP.
        store.set("gain", ParameterValue::Float(0.0)).unwrap();
        assert!(
            state
                .publish_parameters(&store, None, &mut scratch, &[true, false, false])
                .unwrap()
                .is_none()
        );
        state
            .sync_into(store.values_mut(), &mut scratch, None, 0)
            .unwrap();
        assert_eq!(store.get("gain"), Some(&ParameterValue::Float(0.75)));
    }

    #[test]
    fn equal_descriptors_do_not_authorize_a_foreign_state_generation() {
        let descriptors = descriptors();
        let mappings = &[("steps", 2), ("bypass", 3), ("gain", 1)];
        let (state, owner) = ClapStateProjection::test_fixture(&descriptors, mappings).unwrap();
        let (_, foreign) = ClapStateProjection::test_fixture(&descriptors, mappings).unwrap();
        assert!(std::ptr::eq(
            state.binding(0).descriptor(),
            owner.schema().parameters().first().unwrap()
        ));
        assert!(state.prepare_state(owner.defaults()).is_ok());
        assert!(matches!(
            state.prepare_state(foreign.defaults()),
            Err(StateProjectionError::BindingMismatch)
        ));
    }

    #[test]
    fn state_projection_rejects_invalid_values_transactionally() {
        let descriptors = descriptors();
        let (state, component) = ClapStateProjection::test_fixture(
            &descriptors,
            &[("gain", 1), ("steps", 2), ("bypass", 3)],
        )
        .expect("parameter mapping is valid");
        assert!(state.apply_plain_value(ClapId::new(1), 0.75));
        let mut document = StateDocument::new("com.example.test", 1).expect("document is valid");
        document
            .insert(StateEntry::new("parameter/gain", StateValue::Float(2.0)))
            .expect("entry is structurally valid");

        assert!(state.load_test_state(&document, &component).is_err());
        assert!((state.value_control(0).unwrap() - 0.75).abs() <= f64::EPSILON);
    }

    #[test]
    fn state_projection_requires_a_complete_parameter_snapshot() {
        let descriptors = descriptors();
        let (state, component) = ClapStateProjection::test_fixture(
            &descriptors,
            &[("gain", 1), ("steps", 2), ("bypass", 3)],
        )
        .expect("parameter mapping is valid");
        let mut document = StateDocument::new("com.example.test", 1).expect("document is valid");
        document
            .insert(StateEntry::new("parameter/gain", StateValue::Float(0.75)))
            .expect("entry is structurally valid");

        assert!(state.load_test_state(&document, &component).is_err());
        assert!((state.value_control(0).unwrap() - 0.5).abs() <= f64::EPSILON);
    }

    #[test]
    fn complete_projection_preserves_custom_and_gates_old_resource_parameters() {
        let descriptors = descriptors();
        let (state, component) = ClapStateProjection::test_fixture(
            &descriptors,
            &[("gain", 1), ("steps", 2), ("bypass", 3)],
        )
        .unwrap();
        let mut store = ParameterStore::new(&descriptors).unwrap();
        let mut scratch = [ControlSnapshot::plain(0.0); 3];
        let baseline = state
            .sync_into(store.values_mut(), &mut scratch, None, 0)
            .unwrap();
        let (initial, initial_epoch) = state.state_document().unwrap();
        assert_eq!(initial_epoch, 0);
        let mut document = initial.clone();
        document
            .insert(StateEntry::new(
                "custom/calibration",
                StateValue::Signed(123),
            ))
            .unwrap();
        state.load_test_state(&document, &component).unwrap();
        let (saved, custom_epoch) = state.state_document().unwrap();
        assert_eq!(saved, document);
        assert!(custom_epoch > initial_epoch);
        assert_eq!(
            state.sync_into(store.values_mut(), &mut scratch, baseline, 0),
            Err(ParameterSyncError::CustomStateChanged)
        );
        assert_eq!(store.get("gain"), Some(&ParameterValue::Float(0.5)));
        assert!(
            state
                .publish_parameters(&store, baseline, &mut scratch, &[false; 3])
                .unwrap()
                .is_none()
        );
        assert!(state.apply_plain_value(ClapId::new(1), 0.75));
        assert_eq!(state.state_document().unwrap().1, custom_epoch);
        state.load_test_state(&initial, &component).unwrap();
        assert!(state.state_document().unwrap().1 > custom_epoch);
    }

    #[test]
    fn state_projection_checks_integer_domain_before_conversion() {
        const LIMIT: i64 = 9_007_199_254_740_992;
        let descriptor = ParameterDescriptor::integer("count", "Count", -LIMIT, LIMIT, 0)
            .expect("integer domain is valid");
        let (state, component) = ClapStateProjection::test_fixture(&[descriptor], &[("count", 1)])
            .expect("integer domain is representable");
        for invalid in [LIMIT + 1, -LIMIT - 1] {
            let mut document =
                StateDocument::new("com.example.test", 1).expect("document is valid");
            document
                .insert(StateEntry::new(
                    "parameter/count",
                    StateValue::Signed(invalid),
                ))
                .expect("entry is structurally valid");
            assert!(state.load_test_state(&document, &component).is_err());
            assert_eq!(state.value_control(0).unwrap().to_bits(), 0.0_f64.to_bits());
        }
    }

    #[test]
    fn state_projection_round_trips_scalar_values() {
        let descriptors = descriptors();
        let state = ClapStateProjection::for_test(
            &descriptors,
            &[("gain", 1), ("steps", 2), ("bypass", 3)],
        )
        .expect("parameter mapping is valid");
        assert!(state.apply_plain_value(ClapId::new(1), 0.75));
        assert!(state.apply_plain_value(ClapId::new(3), 1.0));
        let encoded = state
            .encode_state(StateLimits::default())
            .expect("state encodes");
        let document = StateDocument::decode(&encoded).expect("state decodes");

        assert_eq!(document.component_id(), "com.example.test");
        let (restored, component) = ClapStateProjection::test_fixture(
            &descriptors,
            &[("gain", 1), ("steps", 2), ("bypass", 3)],
        )
        .expect("parameter mapping is valid");
        restored
            .load_test_state(&document, &component)
            .expect("state applies");
        assert!((restored.value_control(0).unwrap() - 0.75).abs() <= f64::EPSILON);
        assert!((restored.value_control(2).unwrap() - 1.0).abs() <= f64::EPSILON);
    }

    fn choice_descriptors() -> Vec<ParameterDescriptor> {
        vec![
            ParameterDescriptor::float("gain", "Gain", 0.0, 1.0, 0.5)
                .expect("float parameter is valid"),
            ParameterDescriptor::choice(
                "mode",
                "Mode",
                vec![
                    ChoiceOption::new("clean", "Clean").expect("choice is valid"),
                    ChoiceOption::new("warm", "Warm").expect("choice is valid"),
                    ChoiceOption::new("driven", "Driven").expect("choice is valid"),
                ],
                "warm",
            )
            .expect("choice parameter is valid"),
        ]
    }

    #[test]
    fn choice_events_normalize_to_dense_option_indices() {
        let descriptors = choice_descriptors();
        let state = ClapStateProjection::for_test(&descriptors, &[("gain", 1), ("mode", 2)])
            .expect("parameter mapping is valid");
        let raw = [ParamValueEvent::new(
            0,
            ClapId::new(2),
            Pckn::match_all(),
            0.0,
        )];
        let input = InputEvents::from_buffer(&raw);
        let mut normalized = Vec::with_capacity(1);
        normalized_events(&state, &input, &mut normalized).expect("events normalize");
        let events = ParameterEvents::new(&normalized, 4, 2).expect("events are valid");

        assert_eq!(events.len(), 1);
        assert_eq!(
            events.iter().next().expect("first event").change(),
            ParameterEventChange::Set(ParameterEventValue::Choice(ChoiceIndex::new(0)))
        );

        // Known invalid controls reject the batch rather than disappearing.
        let bad = [ParamValueEvent::new(
            0,
            ClapId::new(2),
            Pckn::match_all(),
            7.0,
        )];
        let bad_input = InputEvents::from_buffer(&bad);
        let mut bad_normalized = Vec::with_capacity(1);
        assert_eq!(
            normalized_events(&state, &bad_input, &mut bad_normalized),
            Err("Invalid CLAP parameter value")
        );
        assert_eq!(bad_normalized, []);
    }

    #[test]
    fn choice_control_and_completed_runtime_values_project_without_changing_identity() {
        let descriptors = choice_descriptors();
        let state = ClapStateProjection::for_test(&descriptors, &[("gain", 1), ("mode", 2)])
            .expect("parameter mapping is valid");
        assert!(state.apply_plain_value(ClapId::new(2), 2.0));
        let mut store = ParameterStore::new(&descriptors).expect("schema is valid");
        let mut scratch = vec![ControlSnapshot::plain(0.0); 2];
        let baseline = state
            .sync_into(store.values_mut(), &mut scratch, None, 0)
            .expect("control choice syncs");
        assert_eq!(
            store.get("mode"),
            Some(&ParameterValue::Choice(
                ChoiceId::new("driven").expect("choice id is valid")
            ))
        );

        store
            .set(
                "mode",
                ParameterValue::Choice(ChoiceId::new("warm").unwrap()),
            )
            .unwrap();
        state
            .publish_parameters(&store, baseline, &mut scratch, &[false, true])
            .expect("completed choice publication succeeds");
        store.reset();
        state
            .sync_into(store.values_mut(), &mut scratch, None, 0)
            .expect("completed choice syncs into a fresh store");
        assert_eq!(
            store.get("mode"),
            Some(&ParameterValue::Choice(
                ChoiceId::new("warm").expect("choice id is valid")
            ))
        );
        assert!((state.value_control(1).unwrap() - 1.0).abs() <= f64::EPSILON);
    }

    #[test]
    fn choice_state_round_trips_through_stable_identities() {
        let descriptors = choice_descriptors();
        let state = ClapStateProjection::for_test(&descriptors, &[("gain", 1), ("mode", 2)])
            .expect("parameter mapping is valid");
        assert!(state.apply_plain_value(ClapId::new(2), 2.0));
        let encoded = state
            .encode_state(StateLimits::default())
            .expect("state encodes");
        let document = StateDocument::decode(&encoded).expect("state decodes");

        assert_eq!(
            document
                .entries()
                .iter()
                .find(|entry| entry.key() == "parameter/mode")
                .map(StateEntry::value),
            Some(&StateValue::Choice("driven".to_owned()))
        );

        let (restored, component) =
            ClapStateProjection::test_fixture(&descriptors, &[("gain", 1), ("mode", 2)])
                .expect("parameter mapping is valid");
        restored
            .load_test_state(&document, &component)
            .expect("state applies");
        assert!((restored.value_control(1).unwrap() - 2.0).abs() <= f64::EPSILON);

        // Unknown choice identities are rejected transactionally.
        let mut corrupt = StateDocument::new("com.example.test", 1).expect("document is valid");
        corrupt
            .insert(StateEntry::new("parameter/gain", StateValue::Float(0.5)))
            .expect("entry is structurally valid");
        corrupt
            .insert(StateEntry::new(
                "parameter/mode",
                StateValue::Choice("mystery".to_owned()),
            ))
            .expect("entry is structurally valid");
        assert!(restored.load_test_state(&corrupt, &component).is_err());
        assert!((restored.value_control(1).unwrap() - 2.0).abs() <= f64::EPSILON);
    }
}
