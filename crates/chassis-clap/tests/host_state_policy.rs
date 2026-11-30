//! Actual-entry admission of component-owned state policy and migration.

use chassis_clap::{ClapExport, SingleComponentEntry};
use chassis_runtime::{
    parameters::{ChoiceOption, ParameterDescriptor, ParameterStore},
    process::{ActivationConfig, ProcessBlock},
    runtime::{
        BoundComponent, Component, ComponentStateError, Process, Processor, StateLoadError,
        StateValidationError,
    },
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::{
        StateDecodeError, StateDocument, StateEntry, StateLimits, StateMigration,
        StateMigrationError, StateValue,
    },
};
use clack_extensions::{params::PluginParams, state::PluginState};
use clack_host::{
    events::event_types::ParamValueEvent, factory::plugin::PluginFactory, prelude::*,
};
use std::{
    io::Cursor,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
};

const POLICY_COMPONENT_ID: &str = "com.example.effect";
const HISTORICAL_STATE: &[u8] =
    include_bytes!("../../chassis-runtime/tests/fixtures/state-v1.chss");

static DEFAULT_COUNT: AtomicUsize = AtomicUsize::new(0);
static SCHEMA_COUNT: AtomicUsize = AtomicUsize::new(0);
static CUSTOM_DEFAULTS_COUNT: AtomicUsize = AtomicUsize::new(0);
static VALIDATION_COUNT: AtomicUsize = AtomicUsize::new(0);

struct PolicyProbe<const KIND: u8> {
    custom: Rc<bool>, // Deliberately main-thread-only; the DSP is still Send.
}
impl<const KIND: u8> Default for PolicyProbe<KIND> {
    fn default() -> Self {
        Self {
            custom: Rc::new(
                matches!(KIND, 1 | 4)
                    || (KIND == 2 && DEFAULT_COUNT.fetch_add(1, Ordering::Relaxed) == 0),
            ),
        }
    }
}

struct RenameGate;
impl StateMigration for RenameGate {
    type Error = ComponentStateError;
    fn source_schema(&self) -> u32 {
        1
    }
    fn to_schema(&self) -> u32 {
        2
    }
    fn migrate(&self, doc: StateDocument) -> Result<StateDocument, Self::Error> {
        let mut result =
            StateDocument::new(doc.component_id(), 2).map_err(ComponentStateError::new)?;
        for entry in doc.entries() {
            let key = if entry.key() == "parameter/old_gain" {
                "parameter/gate"
            } else {
                entry.key()
            };
            result
                .insert(StateEntry::new(key, entry.value().clone()))
                .map_err(ComponentStateError::new)?;
        }
        Ok(result)
    }
}
impl<const KIND: u8> Component for PolicyProbe<KIND> {
    type Processor = PolicyProcessor;
    type ActivationError = std::convert::Infallible;
    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        if KIND == 2 {
            SCHEMA_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        ComponentSchema::stereo_effect_with_state(
            ComponentId::new(POLICY_COMPONENT_ID).unwrap(),
            StateSchemaVersion::new(2),
            vec![ParameterDescriptor::float("gate", "Gate", 0.0, 1.0, 0.0).unwrap()],
        )
    }
    fn default_custom_state(&self) -> Vec<StateEntry> {
        if KIND == 2 {
            CUSTOM_DEFAULTS_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        if KIND == 4 {
            vec![StateEntry::new(
                format!(
                    "oversized/{}",
                    "x".repeat(StateLimits::default().max_key_bytes)
                ),
                StateValue::Boolean(true),
            )]
        } else if *self.custom {
            vec![StateEntry::new("state/flag", StateValue::Boolean(true))]
        } else {
            vec![]
        }
    }
    fn validate_custom_state(&self, custom: &[StateEntry]) -> Result<(), ComponentStateError> {
        if KIND == 2 {
            VALIDATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        let valid_custom = if KIND == 4 {
            matches!(custom, [entry] if entry.key().starts_with("oversized/") && entry.value() == &StateValue::Boolean(true))
        } else if *self.custom {
            matches!(custom, [entry] if entry.key() == "state/flag" && entry.value() == &StateValue::Boolean(true))
        } else {
            custom.is_empty()
        };
        if !valid_custom {
            return Err(ComponentStateError::new(std::io::Error::other(
                "policy rejected candidate",
            )));
        }
        Ok(())
    }
    fn state_migrations(&self) -> &[&dyn StateMigration<Error = ComponentStateError>] {
        &[&RenameGate]
    }
    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        _: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<PolicyProcessor, Self::ActivationError> {
        Ok(PolicyProcessor)
    }
}
struct PolicyProcessor;
impl Processor for PolicyProcessor {}
impl Process<f32> for PolicyProcessor {
    fn process(
        &mut self,
        _: &mut ProcessBlock<'_, f32>,
    ) -> Result<(), chassis_runtime::runtime::ProcessError> {
        Ok(())
    }
}
impl<const KIND: u8> ClapExport for PolicyProbe<KIND> {
    type Component = Self;

    fn create_component() -> Self {
        Self::default()
    }

    const CLAP_DESCRIPTOR: chassis_clap::ClapDescriptor = chassis_clap::ClapDescriptor {
        features: &[c"audio-effect", c"stereo"],
        version: env!("CARGO_PKG_VERSION"),
        ..chassis_clap::ClapDescriptor::new("test.policy-export", "State Policy")
    };
    const CLAP_PARAMETER_IDS: &'static [(&'static str, u32)] = &[("gate", 11)];
    const CLAP_MAX_PARAMETER_EVENTS: u32 = 8;
}

struct BudgetProbe<const PAIR: bool, const ID_BYTES: usize>;
impl<const PAIR: bool, const ID_BYTES: usize> Default for BudgetProbe<PAIR, ID_BYTES> {
    fn default() -> Self {
        Self
    }
}
impl<const PAIR: bool, const ID_BYTES: usize> Component for BudgetProbe<PAIR, ID_BYTES> {
    type Processor = PolicyProcessor;
    type ActivationError = std::convert::Infallible;
    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect_with_state(
            ComponentId::new("test.budget").unwrap(),
            StateSchemaVersion::new(2),
            ["left", "right"]
                .into_iter()
                .take(usize::from(PAIR) + 1)
                .map(|key| {
                    ParameterDescriptor::choice(
                        key,
                        key,
                        vec![
                            ChoiceOption::new("short", "Short").unwrap(),
                            ChoiceOption::new(format!("é{}", "x".repeat(ID_BYTES - 2)), "Long")
                                .unwrap(),
                        ],
                        "short",
                    )
                    .unwrap()
                })
                .collect(),
        )
    }
    fn default_custom_state(&self) -> Vec<StateEntry> {
        vec![StateEntry::new("state/blob", StateValue::Bytes(vec![]))]
    }
    fn validate_custom_state(&self, custom: &[StateEntry]) -> Result<(), ComponentStateError> {
        if matches!(custom, [entry] if entry.key() == "state/blob" && matches!(entry.value(), StateValue::Bytes(_)))
        {
            Ok(())
        } else {
            Err(ComponentStateError::UnsupportedCustomState)
        }
    }
    fn state_migrations(&self) -> &[&dyn StateMigration<Error = ComponentStateError>] {
        &[&InflateBlob]
    }
    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        _: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<PolicyProcessor, Self::ActivationError> {
        Ok(PolicyProcessor)
    }
}
impl<const PAIR: bool, const ID_BYTES: usize> ClapExport for BudgetProbe<PAIR, ID_BYTES> {
    type Component = Self;

    fn create_component() -> Self {
        Self
    }

    const CLAP_DESCRIPTOR: chassis_clap::ClapDescriptor = chassis_clap::ClapDescriptor {
        features: &[c"audio-effect", c"stereo"],
        ..chassis_clap::ClapDescriptor::new("test.budget-export", "State Budget")
    };
    const CLAP_PARAMETER_IDS: &'static [(&'static str, u32)] = if PAIR {
        &[("left", 11), ("right", 12)]
    } else {
        &[("left", 11)]
    };
    const CLAP_MAX_PARAMETER_EVENTS: u32 = 8;
}
struct InflateBlob;
impl StateMigration for InflateBlob {
    type Error = ComponentStateError;
    fn source_schema(&self) -> u32 {
        1
    }
    fn to_schema(&self) -> u32 {
        2
    }
    fn migrate(&self, doc: StateDocument) -> Result<StateDocument, Self::Error> {
        let mut result = StateDocument::new(doc.component_id(), 2).unwrap();
        for entry in doc.entries() {
            let value = if entry.key() == "state/blob" {
                StateValue::Bytes(vec![0; StateLimits::default().max_total_bytes])
            } else {
                entry.value().clone()
            };
            result.insert(StateEntry::new(entry.key(), value)).unwrap();
        }
        Ok(result)
    }
}
fn budget_entry<const PAIR: bool, const ID_BYTES: usize>() -> PluginEntry {
    PluginEntry::load_from_clack::<SingleComponentEntry<BudgetProbe<PAIR, ID_BYTES>>>(c"").unwrap()
}
fn budget_document(
    schema: u32,
    left: &str,
    right: Option<&str>,
    payload_bytes: usize,
) -> StateDocument {
    let mut doc = StateDocument::new("test.budget", schema).unwrap();
    doc.insert(StateEntry::parameter(
        "left",
        StateValue::Choice(left.into()),
    ))
    .unwrap();
    if let Some(right) = right {
        doc.insert(StateEntry::parameter(
            "right",
            StateValue::Choice(right.into()),
        ))
        .unwrap();
    }
    doc.insert(StateEntry::new(
        "state/blob",
        StateValue::Bytes(vec![0; payload_bytes]),
    ))
    .unwrap();
    doc
}

#[test]
fn unselected_choice_ids_must_fit_the_complete_save_budget() {
    const LIMIT: usize = 1024 * 1024;
    assert_eq!(StateLimits::default().max_total_bytes, LIMIT);
    assert_eq!(StateLimits::default().max_payload_bytes, LIMIT);
    let component = BoundComponent::new(BudgetProbe::<false, { LIMIT + 1 }>).unwrap();
    let core = component.instantiate();
    assert!(
        core.encode_state(StateLimits::default()).is_ok(),
        "the short default fits"
    );
    assert!(
        instance(&budget_entry::<false, { LIMIT + 1 }>()).is_err(),
        "a non-default payload exceeds its bound"
    );
    assert!(
        instance(&budget_entry::<false, LIMIT>()).is_err(),
        "payload fits but the envelope does not"
    );
    assert!(
        instance(&budget_entry::<true, { LIMIT / 2 }>()).is_err(),
        "independent choices must fit simultaneously"
    );
}

#[test]
fn custom_load_reserves_room_for_all_parameter_choices() {
    let entry = budget_entry::<true, 32>();
    let mut plugin = instance(&entry).unwrap();
    let state = plugin
        .plugin_handle()
        .get_extension::<PluginState>()
        .unwrap();
    let before = save(&mut plugin, state);
    let long = format!("é{}", "x".repeat(30));
    let parameter_bytes = budget_document(2, &long, Some(&long), 0)
        .encode()
        .unwrap()
        .len();
    let payload_bytes = StateLimits::default().max_total_bytes - parameter_bytes;
    let rejected = budget_document(2, "short", Some("short"), payload_bytes + 1)
        .encode()
        .unwrap();
    assert!(
        state
            .load(&plugin.plugin_handle(), &mut Cursor::new(rejected))
            .is_err(),
        "a fitting candidate must also leave room for future choices"
    );
    assert_eq!(save(&mut plugin, state), before);
    let accepted = budget_document(2, "short", Some("short"), payload_bytes)
        .encode()
        .unwrap();
    state
        .load(&plugin.plugin_handle(), &mut Cursor::new(&accepted))
        .unwrap();
    assert_eq!(save(&mut plugin, state), accepted);
    let params = plugin
        .plugin_handle()
        .get_extension::<PluginParams>()
        .unwrap();
    let events =
        [11, 12].map(|id| ParamValueEvent::new(0, ClapId::new(id), Pckn::match_all(), 1.0));
    params.flush(
        &mut plugin.inactive_plugin_handle().unwrap(),
        &InputEvents::from_buffer(&events),
        &mut OutputEvents::void(),
    );
    let saved = save(&mut plugin, state);
    assert_eq!(saved.len(), StateLimits::default().max_total_bytes);
    assert_eq!(
        saved,
        budget_document(2, &long, Some(&long), payload_bytes)
            .encode()
            .unwrap()
    );
    let mut reopened = instance(&entry).unwrap();
    let reopened_state = reopened
        .plugin_handle()
        .get_extension::<PluginState>()
        .unwrap();
    reopened_state
        .load(&reopened.plugin_handle(), &mut Cursor::new(&saved))
        .unwrap();
    assert_eq!(save(&mut reopened, reopened_state), saved);
}

#[test]
fn migrated_custom_state_must_fit_the_save_budget() {
    let mut plugin = instance(&budget_entry::<false, 32>()).unwrap();
    let state = plugin
        .plugin_handle()
        .get_extension::<PluginState>()
        .unwrap();
    let before = save(&mut plugin, state);
    let legacy = budget_document(1, "short", None, 0).encode().unwrap();
    // Decode, migration, and custom policy admit the semantic candidate; only
    // its deployment save capacity is invalid.
    let component = BoundComponent::new(BudgetProbe::<false, 32>).unwrap();
    let mut core = component.instantiate();
    core.apply_state_bytes(&component, &legacy, StateLimits::default())
        .unwrap();
    assert!(matches!(
        core.state_document()
            .unwrap()
            .encoded_len_with_limits(StateLimits::default()),
        Err(chassis_runtime::state::StateEncodeError::TotalSizeTooLarge { .. })
    ));
    assert!(
        state
            .load(&plugin.plugin_handle(), &mut Cursor::new(legacy))
            .is_err()
    );
    assert_eq!(save(&mut plugin, state), before);
}

struct Handlers;
struct Shared;
struct Main;
struct Audio;
impl SharedHandler<'_> for Shared {
    fn request_restart(&self) {}
    fn request_process(&self) {}
    fn request_callback(&self) {}
}
impl MainThreadHandler<'_> for Main {}
impl AudioProcessorHandler<'_> for Audio {}
impl HostHandlers for Handlers {
    type Shared<'a> = Shared;
    type MainThread<'a> = Main;
    type AudioProcessor<'a> = Audio;
}
fn entry<const KIND: u8>() -> PluginEntry {
    PluginEntry::load_from_clack::<SingleComponentEntry<PolicyProbe<KIND>>>(c"").unwrap()
}
fn instance(entry: &PluginEntry) -> Result<PluginInstance<Handlers>, PluginInstanceError> {
    let descriptor = entry
        .get_factory::<PluginFactory>()
        .unwrap()
        .plugin_descriptor(0)
        .unwrap();
    PluginInstance::new(
        |()| Shared,
        |_| Main,
        entry,
        descriptor.id().unwrap(),
        &HostInfo::new("state-policy-test", "", "", "").unwrap(),
    )
}
fn document(schema: u32, key: &str, value: f64) -> Vec<u8> {
    let mut doc = StateDocument::new(POLICY_COMPONENT_ID, schema).unwrap();
    doc.insert(StateEntry::new(key, StateValue::Float(value)))
        .unwrap();
    doc.encode().unwrap()
}
fn save(plugin: &mut PluginInstance<Handlers>, extension: PluginState) -> Vec<u8> {
    let mut bytes = Vec::new();
    extension.save(&plugin.plugin_handle(), &mut bytes).unwrap();
    bytes
}

#[test]
fn accepted_flush_values_save_reopen_and_activate() {
    let entry = entry::<0>();
    let mut plugin = instance(&entry).unwrap();
    let params = plugin
        .plugin_handle()
        .get_extension::<PluginParams>()
        .unwrap();
    let state = plugin
        .plugin_handle()
        .get_extension::<PluginState>()
        .unwrap();
    let events = [ParamValueEvent::new(
        0,
        ClapId::new(11),
        Pckn::match_all(),
        0.75,
    )];
    params.flush(
        &mut plugin.inactive_plugin_handle().unwrap(),
        &InputEvents::from_buffer(&events),
        &mut OutputEvents::void(),
    );
    assert_eq!(
        params.get_value(&plugin.plugin_handle(), ClapId::new(11)),
        Some(0.75)
    );
    let saved = save(&mut plugin, state);
    assert_eq!(saved, document(2, "parameter/gate", 0.75));
    let mut reopened = instance(&entry).unwrap();
    let reopened_state = reopened
        .plugin_handle()
        .get_extension::<PluginState>()
        .unwrap();
    reopened_state
        .load(&reopened.plugin_handle(), &mut Cursor::new(&saved))
        .expect("a host-accepted parameter value must remain reloadable");
    assert_eq!(save(&mut reopened, reopened_state), saved);
    let processor = reopened
        .activate(
            |_, _| Audio,
            PluginAudioConfiguration {
                sample_rate: 48_000.0,
                min_frames_count: 1,
                max_frames_count: 64,
            },
        )
        .expect("a valid saved control must not invalidate activation");
    reopened.deactivate(processor);
}

enum RejectedState {
    Envelope,
    Identity,
    FutureSchema,
    Value,
}

impl RejectedState {
    fn cases() -> [(Self, Vec<u8>); 4] {
        let mut envelope = HISTORICAL_STATE.to_vec();
        envelope[4..6].copy_from_slice(&u16::MAX.to_le_bytes());
        let mut identity = HISTORICAL_STATE.to_vec();
        identity[16] = b'x'; // First byte of the v1 component identity; keep its length.
        [
            (Self::Envelope, envelope),
            (Self::Identity, identity),
            (Self::FutureSchema, document(3, "parameter/gate", 0.75)),
            (Self::Value, document(2, "parameter/gate", 1.25)),
        ]
    }

    fn check(self, error: &StateLoadError) {
        assert!(
            matches!(
                (self, error),
                (
                    Self::Envelope,
                    StateLoadError::Decode(StateDecodeError::UnsupportedEnvelopeVersion(u16::MAX))
                ) | (
                    Self::Identity,
                    StateLoadError::Validation(
                        StateValidationError::ComponentIdentityMismatch { .. }
                    )
                ) | (
                    Self::FutureSchema,
                    StateLoadError::Migration(StateMigrationError::SchemaTooNew {
                        actual: 3,
                        target: 2
                    })
                ) | (
                    Self::Value,
                    StateLoadError::Validation(StateValidationError::InvalidParameterValue { .. })
                )
            ),
            "state rejected in the wrong phase: {error:?}"
        );
    }
}

#[test]
fn historical_state_migrates_identically_through_runtime_and_clap() {
    let limits = StateLimits::default();
    let component = BoundComponent::new(PolicyProbe::<0>::default()).unwrap();
    let mut runtime = component.instantiate();
    runtime
        .apply_state_bytes(&component, HISTORICAL_STATE, limits)
        .unwrap();
    let expected = document(2, "parameter/gate", 0.25);
    assert_eq!(runtime.encode_state(limits).unwrap(), expected);

    let entry = entry::<0>();
    let mut plugin = instance(&entry).unwrap();
    let state = plugin
        .plugin_handle()
        .get_extension::<PluginState>()
        .unwrap();
    let processor = plugin
        .activate(
            |_, _| Audio,
            PluginAudioConfiguration {
                sample_rate: 48_000.0,
                min_frames_count: 1,
                max_frames_count: 64,
            },
        )
        .unwrap();
    state
        .load(&plugin.plugin_handle(), &mut Cursor::new(HISTORICAL_STATE))
        .unwrap();
    let params = plugin
        .plugin_handle()
        .get_extension::<PluginParams>()
        .unwrap();
    assert_eq!(
        params.get_value(&plugin.plugin_handle(), ClapId::new(11)),
        Some(0.25)
    );
    assert_eq!(save(&mut plugin, state), expected);

    for (case, bytes) in RejectedState::cases() {
        case.check(
            &runtime
                .apply_state_bytes(&component, &bytes, limits)
                .unwrap_err(),
        );
        assert!(
            state
                .load(&plugin.plugin_handle(), &mut Cursor::new(&bytes))
                .is_err()
        );
        assert_eq!(runtime.encode_state(limits).unwrap(), expected);
        assert_eq!(save(&mut plugin, state), expected);
        assert_eq!(
            params.get_value(&plugin.plugin_handle(), ClapId::new(11)),
            Some(0.25)
        );
    }
    plugin.deactivate(processor);
}

#[test]
fn custom_policy_rejection_leaves_both_state_domains_unchanged() {
    let mut plugin = instance(&entry::<1>()).unwrap();
    let state = plugin
        .plugin_handle()
        .get_extension::<PluginState>()
        .unwrap();
    let before = save(&mut plugin, state);
    for custom in [
        None,
        Some(("state/flag", false)),
        Some(("state/unknown", true)),
    ] {
        let mut candidate = StateDocument::decode(&document(2, "parameter/gate", 0.75)).unwrap();
        if let Some((key, value)) = custom {
            if key != "state/flag" {
                candidate
                    .insert(StateEntry::new("state/flag", StateValue::Boolean(true)))
                    .unwrap();
            }
            candidate
                .insert(StateEntry::new(key, StateValue::Boolean(value)))
                .unwrap();
        }
        assert!(
            state
                .load(
                    &plugin.plugin_handle(),
                    &mut Cursor::new(candidate.encode().unwrap())
                )
                .is_err()
        );
        assert_eq!(save(&mut plugin, state), before);
    }
}

#[test]
fn one_main_thread_definition_owns_defaults_load_and_reactivation() {
    DEFAULT_COUNT.store(0, Ordering::Relaxed);
    SCHEMA_COUNT.store(0, Ordering::Relaxed);
    CUSTOM_DEFAULTS_COUNT.store(0, Ordering::Relaxed);
    VALIDATION_COUNT.store(0, Ordering::Relaxed);
    let entry = entry::<2>();
    assert_eq!(DEFAULT_COUNT.load(Ordering::Relaxed), 0);
    let mut plugin = instance(&entry).unwrap();
    let state = plugin
        .plugin_handle()
        .get_extension::<PluginState>()
        .unwrap();
    let saved = StateDocument::decode(&save(&mut plugin, state)).unwrap();
    assert!(saved.entries().iter().any(|entry| entry.key() == "state/flag" && entry.value() == &StateValue::Boolean(true)));
    let mut replacement = StateDocument::decode(&document(2, "parameter/gate", 0.5)).unwrap();
    replacement
        .insert(StateEntry::new("state/flag", StateValue::Boolean(true)))
        .unwrap();
    let expected = replacement.encode().unwrap();
    let config = PluginAudioConfiguration {
        sample_rate: 48_000.0,
        min_frames_count: 1,
        max_frames_count: 64,
    };
    let processor = plugin.activate(|_, _| Audio, config).unwrap();
    state
        .load(&plugin.plugin_handle(), &mut Cursor::new(&expected))
        .unwrap();
    plugin.deactivate(processor);
    let processor = plugin.activate(|_, _| Audio, config).unwrap();
    assert_eq!(save(&mut plugin, state), expected);
    plugin.deactivate(processor);
    assert_eq!(DEFAULT_COUNT.load(Ordering::Relaxed), 1);
    assert_eq!(SCHEMA_COUNT.load(Ordering::Relaxed), 1);
    assert_eq!(CUSTOM_DEFAULTS_COUNT.load(Ordering::Relaxed), 1);
    assert_eq!(VALIDATION_COUNT.load(Ordering::Relaxed), 2); // Init and explicit load; not activation.
}

#[test]
fn defaults_outside_the_deployment_wire_budget_are_rejected() {
    // Core policy accepts this definition; CLAP must not instantiate a state it
    // cannot save/reopen through its bounded stream.
    assert!(BoundComponent::new(PolicyProbe::<4>::default()).is_ok());
    assert!(instance(&entry::<4>()).is_err());
}
