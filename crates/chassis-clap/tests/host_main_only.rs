//! Same main-only stereo gain through the runtime and the public CLAP entry.
#[path = "support/host.rs"]
mod host;

// Compile the walkthrough's source files against the current workspace.
#[path = "../../../examples/stereo-gain/gain.rs"]
mod stereo_gain;
mod direct {
    use super::stereo_gain;
    include!("../../../examples/stereo-gain/render.rs");

    #[test]
    fn walkthrough_renders_and_reopens() {
        main().unwrap();
    }
}
mod plugin {
    use super::stereo_gain;
    include!("../../../examples/stereo-gain/plugin.rs");
}
use chassis_clap::{
    AudioMappingError, ClapExport, F32AndF64, SingleComponentEntry, validate_audio_ports,
};
use clack_extensions::{
    audio_ports::{AudioPortFlags, AudioPortInfoBuffer, AudioPortType, PluginAudioPorts},
    state::PluginState,
};
use clack_host::{events::event_types::ParamValueEvent, prelude::*};
use host::Host;
use std::{error::Error, num::NonZeroU32};
use stereo_gain::{GAIN, Gain, GainProcessor};

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents, ParameterEventsError},
    process::{ProcessConfig, ProcessContext, ProcessMode},
    runtime::{BoundComponent, Process},
    state::StateLimits,
    transport::TransportSnapshot,
};

#[test]
fn missing_main_only_override_reports_the_fix_before_host_initialization() {
    struct MissingOverride;
    impl ClapExport for MissingOverride {
        type Component = Gain;
        fn create_component() -> Gain {
            Gain
        }
        const CLAP_DESCRIPTOR: chassis_clap::ClapDescriptor = plugin::Export::CLAP_DESCRIPTOR;
        const CLAP_PARAMETER_IDS: &'static [(&'static str, u32)] =
            plugin::Export::CLAP_PARAMETER_IDS;
        const CLAP_MAX_PARAMETER_EVENTS: u32 = plugin::Export::CLAP_MAX_PARAMETER_EVENTS;
    }

    let error = validate_audio_ports::<MissingOverride>().unwrap_err();
    assert_eq!(
        error,
        AudioMappingError::UnknownMappedPort(chassis_runtime::audio::SIDECHAIN_INPUT)
    );
    assert!(error.to_string().contains("audio.sidechain"));
    assert!(error.to_string().contains("STEREO_MAIN_AUDIO_PORTS"));

    let entry = PluginEntry::load_from_clack::<SingleComponentEntry<MissingOverride>>(c"").unwrap();
    let info = HostInfo::new("main-only", "", "", "").unwrap();
    assert!(
        PluginInstance::<Host>::new(
            |()| Host,
            |_| Host,
            &entry,
            c"org.example.stereo-gain",
            &info,
        )
        .is_err()
    );
}

const FRAMES: u32 = 4;
const MAX_EVENTS: u32 = 1;

fn offline(events: &[ParameterEvent]) -> Result<ProcessContext<'_>, ParameterEventsError> {
    Ok(ProcessContext::new(
        ProcessMode::Offline,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::new(events, FRAMES, MAX_EVENTS)?,
    ))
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
    let entry =
        PluginEntry::load_from_clack::<SingleComponentEntry<plugin::Export, F32AndF64>>(c"")?;
    let info = HostInfo::new("main-only", "", "", "")?;
    let open = || {
        PluginInstance::<Host>::new(
            |()| Host,
            |_| Host,
            &entry,
            c"org.example.stereo-gain",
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
    let gain = GAIN.resolve(direct.parameters())?.index();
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
