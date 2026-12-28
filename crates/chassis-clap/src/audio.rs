//! Setup-time CLAP audio-port projection.
//!
//! Stable Chassis port keys remain the product identity. CLAP IDs are supplied
//! explicitly by the deployment mapping, while CLAP port indices are dense
//! direction-local setup details. Mapping and validation run outside the audio
//! callback and may allocate.

use core::{cmp::Ordering, fmt};
use std::vec::Vec;

use chassis_runtime::audio::{
    AudioIoConfiguration, AudioPortDescriptor, AudioPortDirection, AudioPortIndex, AudioPortKey,
    AudioPortRole, ChannelLayout, ConfiguredAudioPort, MAIN_INPUT, MAIN_OUTPUT, SIDECHAIN_INPUT,
    audio_port_index,
};
use clack_extensions::audio_ports::{AudioPortFlags, AudioPortInfo, AudioPortType};
use clack_plugin::prelude::ClapId;

/// Stable CLAP projection metadata for one Chassis audio port.
///
/// The numeric ID is a compatibility identity within one CLAP port direction;
/// it must not be derived from declaration order. The layout is the currently
/// supported CLAP projection for this adapter slice. `in_place_pair` names the
/// opposite-direction Chassis port that may alias this port in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClapAudioPort {
    /// Stable Chassis port key being projected.
    pub key: AudioPortKey,
    /// Stable CLAP numeric ID. `u32::MAX` is invalid in CLAP.
    pub id: u32,
    /// CLAP-visible channel layout for this port.
    pub layout: ChannelLayout,
    /// Opposite-direction Chassis port that supports exact in-place pairing.
    pub in_place_pair: Option<AudioPortKey>,
}

impl ClapAudioPort {
    /// Construct explicit CLAP projection metadata for one Chassis port.
    #[must_use]
    pub const fn new(
        key: AudioPortKey,
        id: u32,
        layout: ChannelLayout,
        in_place_pair: Option<AudioPortKey>,
    ) -> Self {
        Self {
            key,
            id,
            layout,
            in_place_pair,
        }
    }
}

const MAIN_IN: ClapAudioPort =
    ClapAudioPort::new(MAIN_INPUT, 0, ChannelLayout::Stereo, Some(MAIN_OUTPUT));
const MAIN_OUT: ClapAudioPort =
    ClapAudioPort::new(MAIN_OUTPUT, 0, ChannelLayout::Stereo, Some(MAIN_INPUT));

/// Main-only mapping for [`chassis_runtime::schema::ComponentSchema::stereo_main_with_state`].
/// Each direction uses ID 0 and permits in-place processing.
pub static STEREO_MAIN_AUDIO_PORTS: [ClapAudioPort; 2] = [MAIN_IN, MAIN_OUT];

/// Stable default CLAP mapping for the conventional effect schema.
///
/// Main input/output intentionally share ID 0 because CLAP IDs are scoped by
/// direction. The optional sidechain is input ID 1 and has no in-place pair.
pub static DEFAULT_CLAP_AUDIO_PORTS: [ClapAudioPort; 3] = [
    MAIN_IN,
    MAIN_OUT,
    ClapAudioPort::new(SIDECHAIN_INPUT, 1, ChannelLayout::Stereo, None),
];

#[derive(Debug, Clone)]
struct PortBinding {
    descriptor: AudioPortDescriptor,
    index: AudioPortIndex,
    mapping: ClapAudioPort,
    in_place_pair_id: Option<u32>,
}

impl PortBinding {
    fn info(&self, supports_f64: bool) -> AudioPortInfo<'_> {
        let mut flags = if self.descriptor.role == AudioPortRole::Main {
            AudioPortFlags::IS_MAIN
        } else {
            AudioPortFlags::empty()
        };
        if supports_f64 {
            flags |= AudioPortFlags::SUPPORTS_64BITS | AudioPortFlags::REQUIRES_COMMON_SAMPLE_SIZE;
        }
        AudioPortInfo {
            id: ClapId::new(self.mapping.id),
            name: self.descriptor.name.as_bytes(),
            channel_count: self.mapping.layout.channel_count(),
            flags,
            port_type: match self.mapping.layout {
                ChannelLayout::Mono => Some(AudioPortType::MONO),
                ChannelLayout::Stereo => Some(AudioPortType::STEREO),
                _ => None,
            },
            in_place_pair: self.in_place_pair_id.map(ClapId::new),
        }
    }
}

/// One direction-specific port projected into a dense CLAP process slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClapProcessPort {
    /// Dense Chassis schema-local audio-port identity for callback use.
    pub(crate) index: AudioPortIndex,
    pub(crate) layout: ChannelLayout,
}

/// Setup-qualified semantic meaning of one dense CLAP process slot.
///
/// CLAP exposes input/output buffer arrays by dense direction-local index. A
/// slot can therefore contain two unrelated ports even when both arrays have an
/// entry at the same index. `paired` is true only when the setup mapping says
/// those exact ports are reciprocal in-place partners; otherwise the callback
/// must preserve them as independent semantic channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClapProcessSlot {
    pub(crate) input: Option<ClapProcessPort>,
    pub(crate) output: Option<ClapProcessPort>,
    pub(crate) paired: bool,
}

/// Check an export's audio ports without a CLAP host or package.
///
/// Calls [`create_component`](crate::ClapExport::create_component) and builds its
/// schema, then runs the same audio setup as plug-in initialization. Run off
/// audio on a thread suitable for the component factory. This does not bind
/// defaults, check other extensions, activate DSP or catch product panics.
///
/// # Errors
/// Returns the schema, mapping or whole-I/O policy failure for this definition.
pub fn validate_audio_ports<E: crate::ClapExport>() -> Result<(), AudioMappingError> {
    use chassis_runtime::runtime::Component;

    let schema = E::create_component()
        .schema()
        .map_err(AudioMappingError::Schema)?;
    ClapAudioConfiguration::for_schema(&schema, E::CLAP_AUDIO_PORTS).map(|_| ())
}

/// Validated setup-owned CLAP audio mapping for one component instance.
pub(crate) struct ClapAudioConfiguration {
    inputs: Vec<PortBinding>,
    outputs: Vec<PortBinding>,
    configured: Vec<ConfiguredAudioPort>,
    process_slots: Vec<ClapProcessSlot>,
    supports_f64: bool,
}

impl ClapAudioConfiguration {
    pub(crate) fn for_schema(
        schema: &chassis_runtime::schema::ComponentSchema,
        mapping: &[ClapAudioPort],
    ) -> Result<Self, AudioMappingError> {
        let audio = Self::new(schema.audio_ports(), mapping)?;
        if !schema.audio_io_policy().accepts(audio.audio_io()) {
            return Err(AudioMappingError::UnsupportedConfiguration);
        }
        Ok(audio)
    }

    fn new(
        descriptors: &[AudioPortDescriptor],
        mapping: &[ClapAudioPort],
    ) -> Result<Self, AudioMappingError> {
        validate_mapping_identity(descriptors, mapping)?;
        let configured = configured_ports(descriptors, mapping)?;
        AudioIoConfiguration::new(&configured)
            .validate(descriptors)
            .map_err(AudioMappingError::InvalidConfiguration)?;

        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        inputs
            .try_reserve_exact(mapping.len())
            .map_err(|_| AudioMappingError::AllocationFailed)?;
        outputs
            .try_reserve_exact(mapping.len())
            .map_err(|_| AudioMappingError::AllocationFailed)?;

        for mapped in mapping {
            let binding = port_binding(descriptors, mapping, mapped)?;
            match binding.descriptor.direction {
                AudioPortDirection::Input => inputs.push(binding),
                AudioPortDirection::Output => outputs.push(binding),
            }
        }

        order_direction(&mut inputs)?;
        order_direction(&mut outputs)?;
        validate_direction_ids(&inputs)?;
        validate_direction_ids(&outputs)?;
        validate_pair_alignment(&inputs, &outputs)?;
        let process_slots = process_slots(&inputs, &outputs)?;

        Ok(Self {
            inputs,
            outputs,
            configured,
            process_slots,
            supports_f64: false,
        })
    }

    pub(crate) fn with_f64_support(mut self) -> Self {
        self.supports_f64 = true;
        self
    }

    pub(crate) fn count(&self, direction: AudioPortDirection) -> u32 {
        let length = match direction {
            AudioPortDirection::Input => self.inputs.len(),
            AudioPortDirection::Output => self.outputs.len(),
        };
        u32::try_from(length).unwrap_or(u32::MAX)
    }

    pub(crate) fn info(
        &self,
        index: u32,
        direction: AudioPortDirection,
    ) -> Option<AudioPortInfo<'_>> {
        let index = usize::try_from(index).ok()?;
        let ports = match direction {
            AudioPortDirection::Input => &self.inputs,
            AudioPortDirection::Output => &self.outputs,
        };
        ports
            .get(index)
            .map(|binding| binding.info(self.supports_f64))
    }

    pub(crate) fn audio_io(&self) -> AudioIoConfiguration<'_> {
        AudioIoConfiguration::new(&self.configured)
    }

    pub(crate) fn process_slots(&self) -> &[ClapProcessSlot] {
        &self.process_slots
    }
}

fn validate_mapping_identity(
    descriptors: &[AudioPortDescriptor],
    mapping: &[ClapAudioPort],
) -> Result<(), AudioMappingError> {
    for (index, mapped) in mapping.iter().enumerate() {
        if mapped.id == u32::MAX {
            return Err(AudioMappingError::InvalidClapId(mapped.key.clone()));
        }
        if mapping[..index]
            .iter()
            .any(|previous| previous.key == mapped.key)
        {
            return Err(AudioMappingError::DuplicateMappedPort(mapped.key.clone()));
        }
        if !descriptors
            .iter()
            .any(|descriptor| descriptor.key == mapped.key)
        {
            return Err(AudioMappingError::UnknownMappedPort(mapped.key.clone()));
        }
    }
    Ok(())
}

fn configured_ports(
    descriptors: &[AudioPortDescriptor],
    mapping: &[ClapAudioPort],
) -> Result<Vec<ConfiguredAudioPort>, AudioMappingError> {
    let mut configured = Vec::new();
    configured
        .try_reserve_exact(mapping.len())
        .map_err(|_| AudioMappingError::AllocationFailed)?;
    for descriptor in descriptors {
        if let Some(mapped) = mapping
            .iter()
            .find(|candidate| candidate.key == descriptor.key)
        {
            configured.push(ConfiguredAudioPort {
                key: mapped.key.clone(),
                layout: mapped.layout,
            });
        }
    }
    Ok(configured)
}

fn port_binding(
    descriptors: &[AudioPortDescriptor],
    mapping: &[ClapAudioPort],
    mapped: &ClapAudioPort,
) -> Result<PortBinding, AudioMappingError> {
    let index = audio_port_index(descriptors, &mapped.key)
        .ok_or(AudioMappingError::UnknownMappedPort(mapped.key.clone()))?;
    let descriptor = descriptors
        .get(usize::try_from(index.get()).map_err(|_| AudioMappingError::IndexNotRepresentable)?)
        .cloned()
        .ok_or(AudioMappingError::UnknownMappedPort(mapped.key.clone()))?;
    let in_place_pair_id = in_place_pair_id(descriptors, mapping, &descriptor, mapped)?;
    Ok(PortBinding {
        descriptor,
        index,
        mapping: mapped.clone(),
        in_place_pair_id,
    })
}

fn in_place_pair_id(
    descriptors: &[AudioPortDescriptor],
    mapping: &[ClapAudioPort],
    descriptor: &AudioPortDescriptor,
    mapped: &ClapAudioPort,
) -> Result<Option<u32>, AudioMappingError> {
    let Some(pair_key) = mapped.in_place_pair.as_ref() else {
        return Ok(None);
    };
    let pair_descriptor = descriptors
        .iter()
        .find(|candidate| &candidate.key == pair_key)
        .ok_or_else(|| AudioMappingError::UnknownInPlacePair {
            port: mapped.key.clone(),
            pair: pair_key.clone(),
        })?;
    if pair_descriptor.direction == descriptor.direction {
        return Err(AudioMappingError::InPlacePairSameDirection {
            port: mapped.key.clone(),
            pair: pair_key.clone(),
        });
    }
    let pair = mapping
        .iter()
        .find(|candidate| &candidate.key == pair_key)
        .ok_or_else(|| AudioMappingError::InactiveInPlacePair {
            port: mapped.key.clone(),
            pair: pair_key.clone(),
        })?;
    if pair.layout.channel_count() != mapped.layout.channel_count() {
        return Err(AudioMappingError::InPlacePairChannelMismatch {
            port: mapped.key.clone(),
            pair: pair_key.clone(),
        });
    }
    if pair.in_place_pair.as_ref() != Some(&mapped.key) {
        return Err(AudioMappingError::NonReciprocalInPlacePair {
            port: mapped.key.clone(),
            pair: pair_key.clone(),
        });
    }
    Ok(Some(pair.id))
}

fn order_direction(ports: &mut [PortBinding]) -> Result<(), AudioMappingError> {
    let main_count = ports
        .iter()
        .filter(|binding| binding.descriptor.role == AudioPortRole::Main)
        .count();
    if main_count > 1 {
        return Err(AudioMappingError::MultipleMainPorts);
    }
    ports.sort_by(compare_process_order);
    Ok(())
}

fn compare_process_order(left: &PortBinding, right: &PortBinding) -> Ordering {
    process_rank(left)
        .cmp(&process_rank(right))
        .then_with(|| process_pair_key(left).cmp(process_pair_key(right)))
        .then_with(|| left.mapping.key.as_str().cmp(right.mapping.key.as_str()))
}

fn process_rank(binding: &PortBinding) -> u8 {
    if binding.descriptor.role == AudioPortRole::Main {
        0
    } else if binding.mapping.in_place_pair.is_some() {
        1
    } else {
        2
    }
}

fn process_pair_key(binding: &PortBinding) -> &str {
    match (
        binding.descriptor.direction,
        binding.mapping.in_place_pair.as_ref(),
    ) {
        (AudioPortDirection::Output, Some(input)) => input.as_str(),
        (AudioPortDirection::Input, Some(_)) | (_, None) => binding.mapping.key.as_str(),
    }
}

fn validate_direction_ids(ports: &[PortBinding]) -> Result<(), AudioMappingError> {
    for (index, binding) in ports.iter().enumerate() {
        if ports[..index]
            .iter()
            .any(|previous| previous.mapping.id == binding.mapping.id)
        {
            return Err(AudioMappingError::DuplicateClapId(binding.mapping.id));
        }
    }
    Ok(())
}

fn validate_pair_alignment(
    inputs: &[PortBinding],
    outputs: &[PortBinding],
) -> Result<(), AudioMappingError> {
    for (index, input) in inputs.iter().enumerate() {
        let Some(pair) = input.mapping.in_place_pair.as_ref() else {
            continue;
        };
        if outputs.get(index).map(|output| &output.mapping.key) != Some(pair) {
            return Err(AudioMappingError::InPlacePairIndexMismatch {
                port: input.mapping.key.clone(),
                pair: pair.clone(),
            });
        }
    }
    for (index, output) in outputs.iter().enumerate() {
        let Some(pair) = output.mapping.in_place_pair.as_ref() else {
            continue;
        };
        if inputs.get(index).map(|input| &input.mapping.key) != Some(pair) {
            return Err(AudioMappingError::InPlacePairIndexMismatch {
                port: output.mapping.key.clone(),
                pair: pair.clone(),
            });
        }
    }
    Ok(())
}

fn process_slots(
    inputs: &[PortBinding],
    outputs: &[PortBinding],
) -> Result<Vec<ClapProcessSlot>, AudioMappingError> {
    let slot_count = inputs.len().max(outputs.len());
    let mut slots = Vec::new();
    slots
        .try_reserve_exact(slot_count)
        .map_err(|_| AudioMappingError::AllocationFailed)?;
    for index in 0..slot_count {
        let input_binding = inputs.get(index);
        let output_binding = outputs.get(index);
        let input = input_binding.map(process_port);
        let output = output_binding.map(process_port);
        let paired = match (input_binding, output_binding) {
            (Some(input), Some(output)) => {
                input.mapping.in_place_pair.as_ref() == Some(&output.mapping.key)
                    && output.mapping.in_place_pair.as_ref() == Some(&input.mapping.key)
            }
            _ => false,
        };
        slots.push(ClapProcessSlot {
            input,
            output,
            paired,
        });
    }
    Ok(slots)
}

fn process_port(binding: &PortBinding) -> ClapProcessPort {
    ClapProcessPort {
        index: binding.index,
        layout: binding.mapping.layout,
    }
}

/// Setup failure from [`validate_audio_ports`]. No processor has been activated.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AudioMappingError {
    /// The export's component could not construct its schema.
    Schema(chassis_runtime::schema::ComponentSchemaError),
    /// The structurally valid mapping violates the component's whole-I/O policy.
    UnsupportedConfiguration,
    /// Setup storage could not be reserved.
    AllocationFailed,
    /// A port index does not fit the target platform.
    IndexNotRepresentable,
    /// The port uses the reserved invalid CLAP ID.
    InvalidClapId(AudioPortKey),
    /// The mapping lists the same port twice.
    DuplicateMappedPort(AudioPortKey),
    /// The mapping names a port outside the component schema.
    UnknownMappedPort(AudioPortKey),
    /// The mapped ports do not form a structurally valid configuration.
    InvalidConfiguration(chassis_runtime::audio::AudioIoConfigurationError),
    /// Two ports in one direction share this CLAP ID.
    DuplicateClapId(u32),
    /// A direction has more than one main port.
    MultipleMainPorts,
    /// The partner is not declared in the component schema.
    UnknownInPlacePair {
        /// Port declaring the pair.
        port: AudioPortKey,
        /// Requested partner.
        pair: AudioPortKey,
    },
    /// The partner is declared but not mapped.
    InactiveInPlacePair {
        /// Port declaring the pair.
        port: AudioPortKey,
        /// Requested partner.
        pair: AudioPortKey,
    },
    /// The paired ports have the same direction.
    InPlacePairSameDirection {
        /// Port declaring the pair.
        port: AudioPortKey,
        /// Requested partner.
        pair: AudioPortKey,
    },
    /// The paired ports have different channel counts.
    InPlacePairChannelMismatch {
        /// Port declaring the pair.
        port: AudioPortKey,
        /// Requested partner.
        pair: AudioPortKey,
    },
    /// The partner does not point back to this port.
    NonReciprocalInPlacePair {
        /// Port declaring the pair.
        port: AudioPortKey,
        /// Requested partner.
        pair: AudioPortKey,
    },
    /// The partners cannot share a direction-local process index.
    InPlacePairIndexMismatch {
        /// Port declaring the pair.
        port: AudioPortKey,
        /// Requested partner.
        pair: AudioPortKey,
    },
}

impl fmt::Display for AudioMappingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Schema(error) => write!(formatter, "invalid component schema: {error}"),
            Self::UnsupportedConfiguration => formatter
                .write_str("CLAP audio mapping is unsupported by the component audio I/O policy"),
            Self::AllocationFailed => formatter.write_str("audio mapping allocation failed"),
            Self::IndexNotRepresentable => {
                formatter.write_str("audio port index is not representable on this platform")
            }
            Self::InvalidClapId(port) => {
                write!(
                    formatter,
                    "audio port {} uses the invalid CLAP ID",
                    port.as_str()
                )
            }
            Self::DuplicateMappedPort(port) => {
                write!(
                    formatter,
                    "audio port {} is mapped more than once",
                    port.as_str()
                )
            }
            Self::UnknownMappedPort(port) if *port == SIDECHAIN_INPUT => write!(
                formatter,
                "mapped audio port {} is not declared; for a main-only stereo effect, set CLAP_AUDIO_PORTS to &chassis_clap::STEREO_MAIN_AUDIO_PORTS",
                port.as_str()
            ),
            Self::UnknownMappedPort(port) => {
                write!(
                    formatter,
                    "mapped audio port {} is not declared",
                    port.as_str()
                )
            }
            Self::InvalidConfiguration(error) => {
                write!(formatter, "invalid Chassis audio configuration: {error}")
            }
            Self::DuplicateClapId(id) => {
                write!(
                    formatter,
                    "CLAP audio port ID {id} is duplicated in one direction"
                )
            }
            Self::MultipleMainPorts => {
                formatter.write_str("CLAP allows at most one main port per direction")
            }
            Self::UnknownInPlacePair { port, pair } => write!(
                formatter,
                "audio port {} pairs with undeclared port {}",
                port.as_str(),
                pair.as_str()
            ),
            Self::InactiveInPlacePair { port, pair } => write!(
                formatter,
                "audio port {} pairs with inactive port {}",
                port.as_str(),
                pair.as_str()
            ),
            Self::InPlacePairSameDirection { port, pair } => write!(
                formatter,
                "audio port {} pairs in place with same-direction port {}",
                port.as_str(),
                pair.as_str()
            ),
            Self::InPlacePairChannelMismatch { port, pair } => write!(
                formatter,
                "audio port {} has a different channel count from in-place pair {}",
                port.as_str(),
                pair.as_str()
            ),
            Self::NonReciprocalInPlacePair { port, pair } => write!(
                formatter,
                "audio port {} and in-place pair {} do not reference each other",
                port.as_str(),
                pair.as_str()
            ),
            Self::InPlacePairIndexMismatch { port, pair } => write!(
                formatter,
                "audio port {} cannot align with in-place pair {} at one CLAP process index",
                port.as_str(),
                pair.as_str()
            ),
        }
    }
}

impl std::error::Error for AudioMappingError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Schema(error) => Some(error),
            Self::InvalidConfiguration(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chassis_runtime::audio::{
        AudioPortDescriptor, AudioPortDirection, AudioPortKey, AudioPortRole, MAIN_INPUT,
        MAIN_OUTPUT, SIDECHAIN_INPUT,
    };

    #[test]
    fn main_only_schema_checks_explicit_pairs_and_whole_io_policy() {
        use chassis_runtime::schema::{ComponentId, ComponentSchema, StateSchemaVersion};
        let schema = ComponentSchema::stereo_main_with_state(
            ComponentId::new("test.main-only").unwrap(),
            StateSchemaVersion::new(1),
            vec![],
        )
        .unwrap();
        let mut mapping = STEREO_MAIN_AUDIO_PORTS.clone();
        mapping[0].id = 17;
        mapping[1].id = 42;
        let audio = ClapAudioConfiguration::for_schema(&schema, &mapping).unwrap();
        let input = audio.info(0, AudioPortDirection::Input).unwrap();
        assert_eq!(input.id, ClapId::new(17));
        assert_eq!(input.in_place_pair, Some(ClapId::new(42)));
        let output = audio.info(0, AudioPortDirection::Output).unwrap();
        assert_eq!(output.id, ClapId::new(42));
        assert_eq!(output.in_place_pair, Some(ClapId::new(17)));

        for port in &mut mapping {
            port.layout = ChannelLayout::Mono;
        }
        assert!(matches!(
            ClapAudioConfiguration::for_schema(&schema, &mapping),
            Err(AudioMappingError::UnsupportedConfiguration)
        ));
        mapping[1].in_place_pair = None;
        assert!(matches!(
            ClapAudioConfiguration::for_schema(&schema, &mapping),
            Err(AudioMappingError::NonReciprocalInPlacePair { port, pair })
                if port == MAIN_INPUT && pair == MAIN_OUTPUT
        ));
    }

    #[test]
    fn default_mapping_projects_main_and_sidechain_without_derived_ids() {
        let configuration = ClapAudioConfiguration::new(
            &chassis_runtime::audio::DEFAULT_EFFECT_PORTS,
            &DEFAULT_CLAP_AUDIO_PORTS,
        )
        .expect("default mapping is valid");
        assert_eq!(configuration.count(AudioPortDirection::Input), 2);
        assert_eq!(configuration.count(AudioPortDirection::Output), 1);
        let main_input = configuration
            .info(0, AudioPortDirection::Input)
            .expect("main input exists");
        assert_eq!(main_input.id, ClapId::new(0));
        assert!(main_input.flags.contains(AudioPortFlags::IS_MAIN));
        assert_eq!(main_input.in_place_pair, Some(ClapId::new(0)));
        let sidechain = configuration
            .info(1, AudioPortDirection::Input)
            .expect("sidechain exists");
        assert_eq!(sidechain.id, ClapId::new(1));
        assert!(!sidechain.flags.contains(AudioPortFlags::IS_MAIN));
        assert_eq!(sidechain.in_place_pair, None);
        assert_eq!(configuration.audio_io().ports().len(), 3);
        assert_eq!(configuration.audio_io().ports()[0].key, MAIN_INPUT);
        assert_eq!(configuration.audio_io().ports()[1].key, MAIN_OUTPUT);
        assert_eq!(configuration.audio_io().ports()[2].key, SIDECHAIN_INPUT);
        assert!(configuration.process_slots()[0].paired);
        assert_eq!(
            configuration.process_slots()[0]
                .input
                .expect("main slot has an input")
                .index,
            AudioPortIndex::new(0)
        );
        assert_eq!(
            configuration.process_slots()[0]
                .output
                .expect("main slot has an output")
                .index,
            AudioPortIndex::new(1)
        );
        assert_eq!(
            configuration.process_slots()[1]
                .input
                .expect("sidechain slot has an input")
                .index,
            AudioPortIndex::new(2)
        );
        assert!(configuration.process_slots()[1].output.is_none());
    }

    #[test]
    fn port_type_preserves_layout_semantics_not_just_channel_count() {
        use chassis_runtime::audio::ChannelCount;
        for (layout, expected) in [
            (ChannelLayout::Mono, Some(AudioPortType::MONO)),
            (ChannelLayout::Stereo, Some(AudioPortType::STEREO)),
            (ChannelLayout::Discrete(ChannelCount::new(1).unwrap()), None),
            (ChannelLayout::Discrete(ChannelCount::new(2).unwrap()), None),
        ] {
            let mapping = [
                ClapAudioPort::new(MAIN_INPUT, 0, layout, Some(MAIN_OUTPUT)),
                ClapAudioPort::new(MAIN_OUTPUT, 0, layout, Some(MAIN_INPUT)),
            ];
            let configuration = ClapAudioConfiguration::new(
                &chassis_runtime::audio::DEFAULT_EFFECT_PORTS,
                &mapping,
            )
            .unwrap();
            for direction in [AudioPortDirection::Input, AudioPortDirection::Output] {
                let info = configuration.info(0, direction).unwrap();
                assert_eq!(info.port_type, expected);
                assert_eq!(info.channel_count, layout.channel_count());
            }
        }
    }

    #[test]
    fn f64_support_advertises_common_sample_size() {
        let configuration = ClapAudioConfiguration::new(
            &chassis_runtime::audio::DEFAULT_EFFECT_PORTS,
            &DEFAULT_CLAP_AUDIO_PORTS,
        )
        .expect("default mapping is valid")
        .with_f64_support();
        let main_input = configuration
            .info(0, AudioPortDirection::Input)
            .expect("main input exists");
        assert!(main_input.flags.contains(AudioPortFlags::SUPPORTS_64BITS));
        assert!(
            main_input
                .flags
                .contains(AudioPortFlags::REQUIRES_COMMON_SAMPLE_SIZE)
        );
        assert!(!main_input.flags.contains(AudioPortFlags::PREFERS_64BITS));
    }

    #[test]
    fn main_port_is_dense_index_zero_even_when_mapping_order_differs() {
        let reordered = [
            DEFAULT_CLAP_AUDIO_PORTS[2].clone(),
            DEFAULT_CLAP_AUDIO_PORTS[1].clone(),
            DEFAULT_CLAP_AUDIO_PORTS[0].clone(),
        ];
        let configuration =
            ClapAudioConfiguration::new(&chassis_runtime::audio::DEFAULT_EFFECT_PORTS, &reordered)
                .expect("reordered mapping is valid");
        let main = configuration.process_slots()[0];
        assert_eq!(
            main.input.expect("main input exists").index,
            AudioPortIndex::new(0)
        );
        assert_eq!(
            main.output.expect("main output exists").index,
            AudioPortIndex::new(1)
        );
        assert!(main.paired);
    }

    #[test]
    fn duplicate_direction_local_ids_are_rejected() {
        let duplicate = [
            DEFAULT_CLAP_AUDIO_PORTS[0].clone(),
            DEFAULT_CLAP_AUDIO_PORTS[1].clone(),
            ClapAudioPort::new(SIDECHAIN_INPUT, 0, ChannelLayout::Stereo, None),
        ];
        assert_eq!(
            ClapAudioConfiguration::new(&chassis_runtime::audio::DEFAULT_EFFECT_PORTS, &duplicate)
                .err(),
            Some(AudioMappingError::DuplicateClapId(0))
        );
    }

    #[test]
    fn missing_required_mapping_is_rejected() {
        let incomplete = [DEFAULT_CLAP_AUDIO_PORTS[0].clone()];
        assert!(matches!(
            ClapAudioConfiguration::new(&chassis_runtime::audio::DEFAULT_EFFECT_PORTS, &incomplete),
            Err(AudioMappingError::InvalidConfiguration(_))
        ));
    }

    #[test]
    fn arbitrary_declared_layouts_can_be_qualified_at_setup_time() {
        const AUX_INPUT: AudioPortKey = AudioPortKey::new("audio.aux.in");
        const PORTS: [AudioPortDescriptor; 3] = [
            AudioPortDescriptor::new(
                MAIN_INPUT,
                "Main In",
                AudioPortDirection::Input,
                AudioPortRole::Main,
                false,
            ),
            AudioPortDescriptor::new(
                AUX_INPUT,
                "Aux In",
                AudioPortDirection::Input,
                AudioPortRole::Auxiliary,
                true,
            ),
            AudioPortDescriptor::new(
                MAIN_OUTPUT,
                "Main Out",
                AudioPortDirection::Output,
                AudioPortRole::Main,
                false,
            ),
        ];
        let mapping = [
            ClapAudioPort::new(MAIN_INPUT, 10, ChannelLayout::Mono, Some(MAIN_OUTPUT)),
            ClapAudioPort::new(MAIN_OUTPUT, 20, ChannelLayout::Mono, Some(MAIN_INPUT)),
            ClapAudioPort::new(AUX_INPUT, 11, ChannelLayout::Mono, None),
        ];
        let configuration = ClapAudioConfiguration::new(&PORTS, &mapping)
            .expect("arbitrary setup mapping is valid");
        assert_eq!(configuration.count(AudioPortDirection::Input), 2);
        assert_eq!(configuration.count(AudioPortDirection::Output), 1);
        assert_eq!(
            configuration
                .info(0, AudioPortDirection::Input)
                .expect("main input exists")
                .channel_count,
            1
        );
        assert_eq!(configuration.process_slots().len(), 2);
        assert!(configuration.process_slots()[0].paired);
        assert_eq!(
            configuration.process_slots()[1]
                .input
                .expect("aux input exists")
                .index,
            AudioPortIndex::new(1)
        );
    }

    #[test]
    fn reciprocal_aux_pairs_align_even_when_mapping_order_differs() {
        const AUX_INPUT: AudioPortKey = AudioPortKey::new("audio.aux.in");
        const AUX_OUTPUT: AudioPortKey = AudioPortKey::new("audio.aux.out");
        const PORTS: [AudioPortDescriptor; 4] = [
            AudioPortDescriptor::new(
                MAIN_INPUT,
                "Main In",
                AudioPortDirection::Input,
                AudioPortRole::Main,
                false,
            ),
            AudioPortDescriptor::new(
                MAIN_OUTPUT,
                "Main Out",
                AudioPortDirection::Output,
                AudioPortRole::Main,
                false,
            ),
            AudioPortDescriptor::new(
                AUX_INPUT,
                "Aux In",
                AudioPortDirection::Input,
                AudioPortRole::Auxiliary,
                true,
            ),
            AudioPortDescriptor::new(
                AUX_OUTPUT,
                "Aux Out",
                AudioPortDirection::Output,
                AudioPortRole::Auxiliary,
                true,
            ),
        ];
        let mapping = [
            ClapAudioPort::new(AUX_OUTPUT, 21, ChannelLayout::Mono, Some(AUX_INPUT)),
            ClapAudioPort::new(MAIN_OUTPUT, 20, ChannelLayout::Stereo, Some(MAIN_INPUT)),
            ClapAudioPort::new(AUX_INPUT, 11, ChannelLayout::Mono, Some(AUX_OUTPUT)),
            ClapAudioPort::new(MAIN_INPUT, 10, ChannelLayout::Stereo, Some(MAIN_OUTPUT)),
        ];
        let configuration =
            ClapAudioConfiguration::new(&PORTS, &mapping).expect("paired aux mapping is valid");
        let slots = configuration.process_slots();
        assert_eq!(slots.len(), 2);
        assert!(slots[0].paired);
        assert!(slots[1].paired);
    }

    #[test]
    fn unrelated_dense_ports_remain_semantically_independent() {
        const AUX_INPUT: AudioPortKey = AudioPortKey::new("audio.aux.in");
        const AUX_OUTPUT: AudioPortKey = AudioPortKey::new("audio.aux.out");
        const PORTS: [AudioPortDescriptor; 4] = [
            AudioPortDescriptor::new(
                MAIN_INPUT,
                "Main In",
                AudioPortDirection::Input,
                AudioPortRole::Main,
                false,
            ),
            AudioPortDescriptor::new(
                MAIN_OUTPUT,
                "Main Out",
                AudioPortDirection::Output,
                AudioPortRole::Main,
                false,
            ),
            AudioPortDescriptor::new(
                AUX_INPUT,
                "Aux In",
                AudioPortDirection::Input,
                AudioPortRole::Auxiliary,
                true,
            ),
            AudioPortDescriptor::new(
                AUX_OUTPUT,
                "Aux Out",
                AudioPortDirection::Output,
                AudioPortRole::Auxiliary,
                true,
            ),
        ];
        let mapping = [
            ClapAudioPort::new(MAIN_INPUT, 10, ChannelLayout::Stereo, Some(MAIN_OUTPUT)),
            ClapAudioPort::new(AUX_OUTPUT, 21, ChannelLayout::Stereo, None),
            ClapAudioPort::new(MAIN_OUTPUT, 20, ChannelLayout::Stereo, Some(MAIN_INPUT)),
            ClapAudioPort::new(AUX_INPUT, 11, ChannelLayout::Mono, None),
        ];
        let configuration = ClapAudioConfiguration::new(&PORTS, &mapping)
            .expect("independent aux mapping is valid");
        let slot = configuration.process_slots()[1];
        assert!(!slot.paired);
    }
}
