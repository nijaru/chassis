//! Same main-only stereo gain through the runtime and the public CLAP entry.
#[path = "support/host.rs"]
mod host;

use chassis_clap::{ClapAudioPort, ClapDescriptor, ClapExport, SingleComponentEntry};
use clack_extensions::{
    audio_ports::{AudioPortFlags, AudioPortInfoBuffer, AudioPortType, PluginAudioPorts},
    state::PluginState,
};
use clack_host::{events::event_types::ParamValueEvent, prelude::*};
use host::Host;
use std::{error::Error, num::NonZeroU32};

use chassis_runtime::{
    audio::{
        AudioIoConfigurationSpec, AudioIoPolicy, AudioPortRole, ChannelLayout,
        DEFAULT_EFFECT_CONFIGURATION, DEFAULT_EFFECT_PORTS, MAIN_INPUT, MAIN_OUTPUT,
    },
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents, ParameterEventsError},
    parameters::{FloatParameter, ParameterDescriptor, ParameterStore, ParameterStoreError},
    process::{ActivationConfig, ProcessBlock, ProcessConfig, ProcessContext, ProcessMode},
    runtime::{BoundComponent, Component, Process, ProcessError, Processor},
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::{StateEntry, StateLimits},
    transport::TransportSnapshot,
};

const GAIN: &str = "gain";
const FRAMES: u32 = 4;
const MAX_EVENTS: u32 = 1;

struct Gain;

impl Component for Gain {
    type Processor = GainProcessor;
    type ActivationError = ParameterStoreError;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::new(
            ComponentId::new("org.nijaru.chassis.test.main-only").unwrap(),
            StateSchemaVersion::new(1),
            DEFAULT_EFFECT_PORTS
                .iter()
                .filter(|port| port.role == AudioPortRole::Main)
                .cloned()
                .collect(),
            AudioIoPolicy::enumerated(vec![AudioIoConfigurationSpec::new(
                DEFAULT_EFFECT_CONFIGURATION.ports().to_vec(),
            )]),
            vec![],
            vec![ParameterDescriptor::float(GAIN, "Gain", 0.0, 1.0, 1.0).unwrap()],
        )
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<GainProcessor, ParameterStoreError> {
        Ok(GainProcessor(parameters.float_parameter(GAIN)?))
    }
}

struct GainProcessor(FloatParameter);

impl Processor for GainProcessor {}

impl Process<f32> for GainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f32>) -> Result<(), ProcessError> {
        let gain = self.0.cursor(block)?;
        block.try_for_each_channel(|mut channel| {
            // Each independent channel starts at the beginning of the same curve.
            let mut gain = gain.clone();
            // Gain is bounded to [0, 1]; round it to the host's sample precision.
            #[allow(clippy::cast_possible_truncation)]
            channel.try_map_samples(|frame, input| Ok(input * gain.value_at(frame)? as f32))
        })
    }
}

fn offline(events: &[ParameterEvent]) -> Result<ProcessContext<'_>, ParameterEventsError> {
    Ok(ProcessContext::new(
        ProcessMode::Offline,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::new(events, FRAMES, MAX_EVENTS)?,
    ))
}

impl ClapExport for Gain {
    type Component = Self;

    fn create_component() -> Self {
        Self
    }

    const CLAP_DESCRIPTOR: ClapDescriptor =
        ClapDescriptor::new("org.nijaru.chassis.test.main-only", "Main only");
    const CLAP_AUDIO_PORTS: &'static [ClapAudioPort] = &[
        ClapAudioPort::new(MAIN_INPUT, 0, ChannelLayout::Stereo, Some(MAIN_OUTPUT)),
        ClapAudioPort::new(MAIN_OUTPUT, 0, ChannelLayout::Stereo, Some(MAIN_INPUT)),
    ];
    const CLAP_PARAMETER_IDS: &'static [(&'static str, u32)] = &[(GAIN, 77)];
    const CLAP_MAX_PARAMETER_EVENTS: u32 = MAX_EVENTS;
}

const INPUT: [[f32; 4]; 2] = [[1.; 4], [-1.; 4]];

fn render(plugin: &mut PluginInstance<Host>, events: &EventBuffer) -> [[f32; 4]; 2] {
    let mut processor = plugin
        .activate(
            |_, _| Host,
            PluginAudioConfiguration {
                sample_rate: 48_000.,
                min_frames_count: 1,
                max_frames_count: FRAMES,
            },
        )
        .unwrap()
        .start_processing()
        .unwrap();
    let mut input = INPUT;
    let mut output = [[0.; 4]; 2];
    let mut inputs = AudioPorts::with_capacity(2, 1);
    let mut outputs = AudioPorts::with_capacity(2, 1);
    let src = inputs.with_input_buffers([AudioPortBuffer {
        channels: AudioPortBufferType::f32_input_only(input.iter_mut().map(InputChannel::variable)),
        latency: 0,
    }]);
    let mut dst = outputs.with_output_buffers([AudioPortBuffer {
        channels: AudioPortBufferType::f32_output_only(
            output.iter_mut().map(<[f32; 4]>::as_mut_slice),
        ),
        latency: 0,
    }]);
    processor
        .process(
            &src,
            &mut dst,
            &events.as_input(),
            &mut EventBuffer::with_capacity(0).as_output(),
            None,
            None,
        )
        .unwrap();
    plugin.deactivate(processor.stop_processing());
    output
}

#[test]
fn main_only_automation_and_reopen() -> Result<(), Box<dyn Error>> {
    let entry = PluginEntry::load_from_clack::<SingleComponentEntry<Gain>>(c"")?;
    let info = HostInfo::new("main-only", "", "", "")?;
    let open = || {
        PluginInstance::<Host>::new(
            |()| Host,
            |_| Host,
            &entry,
            c"org.nijaru.chassis.test.main-only",
            &info,
        )
        .unwrap()
    };
    let mut plugin = open();
    let handle = plugin.plugin_handle();
    let ports = handle.get_extension::<PluginAudioPorts>().unwrap();
    let mut buffer = AudioPortInfoBuffer::new();
    for input in [true, false] {
        assert_eq!(ports.count(&handle, input), 1);
        let port = ports.get(&handle, 0, input, &mut buffer).unwrap();
        assert_eq!(port.id, ClapId::new(0));
        assert_eq!(port.channel_count, 2);
        assert_eq!(port.port_type, Some(AudioPortType::STEREO));
        assert!(port.flags.contains(AudioPortFlags::IS_MAIN));
        assert_eq!(port.in_place_pair, Some(ClapId::new(0)));
    }
    let component = BoundComponent::new(Gain)?;
    let config = ProcessConfig::new(48_000., None, NonZeroU32::new(FRAMES).unwrap(), MAX_EVENTS)?;
    let mut direct = component.instantiate();
    let gain = direct.parameters().float_parameter(GAIN)?.index();
    direct.activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)?;
    let mut samples = INPUT;
    let events = [ParameterEvent::set(
        2,
        gain,
        ParameterEventValue::Float(0.5),
    )];
    direct.process_stereo_in_place(offline(&events)?, &mut samples)?;
    assert_eq!(samples, [[1., 1., 0.5, 0.5], [-1., -1., -0.5, -0.5]]);
    let mut host_events = EventBuffer::with_capacity(1);
    host_events.push(&ParamValueEvent::new(
        2,
        ClapId::new(77),
        Pckn::match_all(),
        0.5,
    ));
    assert_eq!(render(&mut plugin, &host_events), samples);
    direct.deactivate()?;
    let limits = StateLimits::default();
    let saved = direct.encode_state(limits)?;
    let mut bytes = Vec::new();
    let handle = plugin.plugin_handle();
    handle
        .get_extension::<PluginState>()
        .unwrap()
        .save(&handle, &mut bytes)?;
    drop(plugin);

    let mut reopened = component.instantiate();
    reopened.apply_state_bytes(&component, &saved, limits)?;
    reopened.activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)?;
    let mut samples = INPUT;
    reopened.process_stereo_in_place(offline(&[])?, &mut samples)?;
    reopened.deactivate()?;
    assert_eq!(samples, [[0.5; 4], [-0.5; 4]]);
    let mut plugin = open();
    let handle = plugin.plugin_handle();
    handle
        .get_extension::<PluginState>()
        .unwrap()
        .load(&handle, &mut bytes.as_slice())?;
    assert_eq!(render(&mut plugin, &EventBuffer::with_capacity(0)), samples);
    Ok(())
}
