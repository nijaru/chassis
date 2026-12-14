//! External component-schema authority tests through public Chassis APIs.

use std::{convert::Infallible, num::NonZeroU32};

use chassis_runtime::{
    audio::{
        AudioIoConfiguration, AudioPortDescriptor, AudioPortDirection, AudioPortIndex,
        AudioPortKey, AudioPortRole, DEFAULT_EFFECT_CONFIGURATION, DEFAULT_EFFECT_PORTS,
        MAIN_INPUT,
    },
    process::{ActivationConfig, ProcessConfig},
    runtime::{ActivateError, BoundComponent, Component, Processor},
    schema::{ComponentId, ComponentSchema, StateSchemaVersion},
};

const OTHER_INPUT: AudioPortKey = AudioPortKey::new("audio.other.in");
const OTHER_OUTPUT: AudioPortKey = AudioPortKey::new("audio.other.out");
const OTHER_PORTS: &[AudioPortDescriptor] = &[
    AudioPortDescriptor::new(
        OTHER_INPUT,
        "Other Input",
        AudioPortDirection::Input,
        AudioPortRole::Main,
        false,
    ),
    AudioPortDescriptor::new(
        OTHER_OUTPUT,
        "Other Output",
        AudioPortDirection::Output,
        AudioPortRole::Main,
        false,
    ),
];

struct Probe {
    audio_ports: &'static [AudioPortDescriptor],
    identity: &'static str,
}

impl Probe {
    fn schema_value(&self) -> ComponentSchema {
        ComponentSchema::new(
            ComponentId::new(self.identity).expect("test identity is valid"),
            StateSchemaVersion::new(1),
            self.audio_ports.to_vec(),
            chassis_runtime::audio::AudioIoPolicy::any_structurally_valid(),
            vec![],
            vec![],
        )
        .expect("test schema is valid")
    }
}

impl Component for Probe {
    type Processor = ProbeProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, chassis_runtime::schema::ComponentSchemaError> {
        Ok(self.schema_value())
    }

    fn activate(
        &self,
        _config: &ActivationConfig<'_>,
        _parameters: &chassis_runtime::parameters::ParameterStore,
        _custom_state: &[chassis_runtime::state::StateEntry],
    ) -> Result<Self::Processor, Self::ActivationError> {
        Ok(ProbeProcessor)
    }
}

struct ProbeProcessor;
impl Processor for ProbeProcessor {}

fn process_config() -> ProcessConfig {
    ProcessConfig::new(
        48_000.0,
        NonZeroU32::new(1),
        NonZeroU32::new(64).expect("maximum is non-zero"),
        0,
    )
    .expect("test process config is valid")
}

#[test]
fn runtime_owns_complete_schema_and_dense_audio_lookup() {
    let component = BoundComponent::new(Probe {
        audio_ports: &DEFAULT_EFFECT_PORTS,
        identity: "org.nijaru.schema-runtime",
    })
    .unwrap();
    let runtime = component.instantiate();

    let identity = runtime
        .schema()
        .state_identity()
        .expect("identified schema is retained");
    assert_eq!(identity.component().as_str(), "org.nijaru.schema-runtime");
    assert_eq!(identity.schema_version(), StateSchemaVersion::new(1));
    assert_eq!(
        runtime.schema().audio_port_index(&MAIN_INPUT),
        Some(AudioPortIndex::new(0))
    );
    assert_eq!(runtime.schema().audio_ports(), DEFAULT_EFFECT_PORTS);
}

struct PolicyProbe {
    reverse: bool,
}

impl Component for PolicyProbe {
    type Processor = ProbeProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, chassis_runtime::schema::ComponentSchemaError> {
        let policy = chassis_runtime::audio::AudioIoPolicy::stereo_effect();
        let mut configurations: Vec<_> = policy
            .configurations()
            .unwrap()
            .iter()
            .map(|configuration| {
                let mut ports = configuration.ports().to_vec();
                if self.reverse {
                    ports.reverse();
                }
                chassis_runtime::audio::AudioIoConfigurationSpec::new(ports)
            })
            .collect();
        if self.reverse {
            configurations.reverse();
        }
        ComponentSchema::unidentified(
            DEFAULT_EFFECT_PORTS.to_vec(),
            chassis_runtime::audio::AudioIoPolicy::enumerated(configurations),
            vec![],
            vec![],
        )
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        _: &chassis_runtime::parameters::ParameterStore,
        _: &[chassis_runtime::state::StateEntry],
    ) -> Result<ProbeProcessor, Infallible> {
        Ok(ProbeProcessor)
    }
}

#[test]
fn policy_enumeration_order_is_not_semantic_schema_drift() {
    let component = BoundComponent::new(PolicyProbe { reverse: false }).unwrap();
    let reversed = BoundComponent::new(PolicyProbe { reverse: true }).unwrap();
    assert_eq!(component.schema(), reversed.schema());
    let mut runtime = component.instantiate();
    runtime
        .activate(&component, process_config(), DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    assert_eq!(
        runtime.schema().audio_port_index(&MAIN_INPUT),
        Some(AudioPortIndex::new(0))
    );
}

#[test]
fn activation_rejects_a_different_audio_definition() {
    let original = BoundComponent::new(Probe {
        audio_ports: &DEFAULT_EFFECT_PORTS,
        identity: "org.nijaru.schema-runtime",
    })
    .unwrap();
    let changed = BoundComponent::new(Probe {
        audio_ports: OTHER_PORTS,
        identity: "org.nijaru.schema-runtime",
    })
    .unwrap();
    let mut runtime = original.instantiate();

    assert!(matches!(
        runtime.activate(&changed, process_config(), AudioIoConfiguration::new(&[])),
        Err(ActivateError::ComponentBindingMismatch)
    ));
}

#[test]
fn activation_rejects_a_different_state_definition() {
    let original = BoundComponent::new(Probe {
        audio_ports: &DEFAULT_EFFECT_PORTS,
        identity: "org.nijaru.schema-runtime",
    })
    .unwrap();
    let changed = BoundComponent::new(Probe {
        audio_ports: &DEFAULT_EFFECT_PORTS,
        identity: "org.nijaru.other-runtime",
    })
    .unwrap();
    let mut runtime = original.instantiate();

    assert!(matches!(
        runtime.activate(&changed, process_config(), DEFAULT_EFFECT_CONFIGURATION),
        Err(ActivateError::ComponentBindingMismatch)
    ));
}

#[test]
fn component_schema_resolves_stable_parameter_keys_and_descriptors() {
    use chassis_runtime::parameters::{ParameterDescriptor, ParameterIndex, ParameterKey};

    let schema = ComponentSchema::stereo_effect(vec![
        ParameterDescriptor::boolean("bypass", "Bypass", false).unwrap(),
        ParameterDescriptor::float("trim", "Trim", 0.0, 1.0, 0.5).unwrap(),
    ])
    .unwrap();

    let trim_key = ParameterKey::new("trim").unwrap();
    let trim_index = schema.parameter_index(&trim_key).unwrap();
    assert_eq!(trim_index, ParameterIndex::new(1));
    assert_eq!(schema.parameter_index("trim"), Some(trim_index));
    assert_eq!(schema.parameter_index("missing"), None);

    let descriptor = schema.parameter(trim_index).unwrap();
    assert_eq!(descriptor.key(), &trim_key);
    assert_eq!(descriptor.name(), "Trim");
    assert_eq!(schema.parameter(ParameterIndex::new(2)), None);
}
