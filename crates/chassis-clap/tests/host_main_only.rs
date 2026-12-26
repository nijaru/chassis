//! Same main-only stereo gain through the runtime and the public CLAP entry.
#[path = "support/host.rs"]
mod host;

use chassis_clap::{ClapAudioPort, ClapDescriptor, ClapExport, F32AndF64, SingleComponentEntry};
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

impl GainProcessor {
    fn apply<S: Copy + std::ops::Mul<Output = S>>(
        &self,
        block: &mut ProcessBlock<'_, S>,
        coefficient: impl Fn(f64) -> S,
    ) -> Result<(), ProcessError> {
        let gain = self.0.cursor(block)?;
        block.try_for_each_channel(|mut channel| {
            let mut gain = gain.clone();
            channel.try_map_samples(|frame, input| Ok(input * coefficient(gain.value_at(frame)?)))
        })
    }
}

impl Process<f32> for GainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f32>) -> Result<(), ProcessError> {
        // Gain is bounded to [0, 1]; round before multiplying.
        #[allow(clippy::cast_possible_truncation)]
        self.apply(block, |value| value as f32)
    }
}

impl Process<f64> for GainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        self.apply(block, std::convert::identity)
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

type Stereo<S> = [[S; 4]; 2];

// Clack has distinct input/output constructors for each host buffer type.
macro_rules! host_render {
    ($name:ident, $sample:ty, $src:ident, $dst:ident) => {
        fn $name(
            plugin: &mut PluginInstance<Host>,
            events: &EventBuffer,
            mut input: Stereo<$sample>,
        ) -> Stereo<$sample> {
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
            let mut output = [[0.0; 4]; 2];
            let mut inputs = AudioPorts::with_capacity(2, 1);
            let mut outputs = AudioPorts::with_capacity(2, 1);
            let src = inputs.with_input_buffers([AudioPortBuffer {
                channels: AudioPortBufferType::$src(input.iter_mut().map(InputChannel::variable)),
                latency: 0,
            }]);
            let mut dst = outputs.with_output_buffers([AudioPortBuffer {
                channels: AudioPortBufferType::$dst(
                    output.iter_mut().map(<[$sample; 4]>::as_mut_slice),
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
    };
}

host_render!(render_f32, f32, f32_input_only, f32_output_only);
host_render!(render_f64, f64, f64_input_only, f64_output_only);

// Below half an f32 ulp at both the input and the automated coefficient.
const STEP: f64 = 3.0 / 134_217_728.0; // 3 * 2^-27
const TARGET: f64 = 0.5 + STEP;

#[test]
fn main_only_f32_automation_and_reopen() -> Result<(), Box<dyn Error>> {
    // Rounding TARGET before multiplying gives 0.4375. Multiplying in f64
    // and rounding the product instead would give the next higher f32.
    check(0.875, 0.5, render_f32)
}

#[test]
fn main_only_f64_automation_and_reopen() -> Result<(), Box<dyn Error>> {
    check(0.875 + STEP, TARGET, render_f64)
}

fn check<S>(
    dry: S,
    coefficient: S,
    render: fn(&mut PluginInstance<Host>, &EventBuffer, Stereo<S>) -> Stereo<S>,
) -> Result<(), Box<dyn Error>>
where
    S: Copy + std::fmt::Debug + PartialEq + std::ops::Neg<Output = S> + std::ops::Mul<Output = S>,
    GainProcessor: Process<S>,
{
    let input = [[dry; 4], [-dry; 4]];
    let wet = dry * coefficient;
    let entry = PluginEntry::load_from_clack::<SingleComponentEntry<Gain, F32AndF64>>(c"")?;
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
        assert!(
            port.flags
                .contains(AudioPortFlags::IS_MAIN | AudioPortFlags::SUPPORTS_64BITS)
        );
        assert_eq!(port.in_place_pair, Some(ClapId::new(0)));
    }
    let component = BoundComponent::new(Gain)?;
    let config = ProcessConfig::new(48_000., None, NonZeroU32::new(FRAMES).unwrap(), MAX_EVENTS)?;
    let mut direct = component.instantiate();
    let gain = direct.parameters().float_parameter(GAIN)?.index();
    direct.activate(&component, config, DEFAULT_EFFECT_CONFIGURATION)?;
    let mut samples = input;
    let events = [ParameterEvent::set(
        2,
        gain,
        ParameterEventValue::Float(TARGET),
    )];
    direct.process_stereo_in_place(offline(&events)?, &mut samples)?;
    assert_eq!(samples, [[dry, dry, wet, wet], [-dry, -dry, -wet, -wet]]);
    let mut host_events = EventBuffer::with_capacity(1);
    host_events.push(&ParamValueEvent::new(
        2,
        ClapId::new(77),
        Pckn::match_all(),
        TARGET,
    ));
    assert_eq!(render(&mut plugin, &host_events, input), samples);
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
    let mut samples = input;
    reopened.process_stereo_in_place(offline(&[])?, &mut samples)?;
    reopened.deactivate()?;
    assert_eq!(samples, [[wet; 4], [-wet; 4]]);
    let mut plugin = open();
    let handle = plugin.plugin_handle();
    handle
        .get_extension::<PluginState>()
        .unwrap()
        .load(&handle, &mut bytes.as_slice())?;
    assert_eq!(
        render(&mut plugin, &EventBuffer::with_capacity(0), input),
        samples
    );
    Ok(())
}
