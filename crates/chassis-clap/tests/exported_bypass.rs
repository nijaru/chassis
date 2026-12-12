#![allow(unsafe_code)]
//! Actual exported gain fixture: timed bypass, state, both precisions, callback bounds.

#[path = "support/effect_ports.rs"]
mod effect_ports;
#[path = "support/inputs.rs"]
mod inputs;

use chassis_conformance_dsp::{ConformanceEffect, ConformanceProcessor};
use chassis_runtime::{
    audio::{DEFAULT_EFFECT_CONFIGURATION, MAIN_INPUT, MAIN_OUTPUT},
    automation::{ParameterEvent, ParameterEvents},
    buffer::{ChannelBuffer, InputEndpoint, OutputEndpoint},
    parameters::{ParameterIndex, ParameterValue},
    process::{ProcessConfig, ProcessContext, ProcessMode},
    runtime::{BoundComponent, InstanceRuntime},
    state::StateLimits,
    transport::TransportSnapshot,
};
use clack_extensions::{
    params::{ParamInfoBuffer, ParamInfoFlags, PluginParams},
    render::{PluginRender, RenderMode},
    state::PluginState,
};
use clack_host::{
    events::event_types::{ParamModEvent, ParamValueEvent},
    prelude::*,
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    io::Cursor,
    num::NonZeroU32,
    ops::Range,
};

#[path = "../../../examples/clap-conformance/src/lib.rs"]
mod exported;
#[path = "../../../examples/clap-conformance/dsp/qualification/trim.rs"]
mod trim_reference;

thread_local! {
    static COUNT: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
    static DEALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}
struct Allocator;
// SAFETY: allocation arguments are forwarded unchanged to System.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNT.try_with(Cell::get).unwrap_or(false) {
            ALLOCATIONS.with(|count| count.set(count.get() + 1));
        }
        // SAFETY: unchanged layout.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNT.try_with(Cell::get).unwrap_or(false) {
            DEALLOCATIONS.with(|count| count.set(count.get() + 1));
        }
        // SAFETY: unchanged allocation pair.
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static GLOBAL: Allocator = Allocator;

struct Host;
impl SharedHandler<'_> for Host {
    fn request_restart(&self) {}
    fn request_process(&self) {}
    fn request_callback(&self) {}
}
impl MainThreadHandler<'_> for Host {}
impl AudioProcessorHandler<'_> for Host {}
impl HostHandlers for Host {
    type Shared<'a> = Host;
    type MainThread<'a> = Host;
    type AudioProcessor<'a> = Host;
}

fn set(events: &mut EventBuffer, offset: u32, id: u32, value: f64) {
    events.push(&ParamValueEvent::new(
        offset,
        ClapId::new(id),
        Pckn::match_all(),
        value,
    ));
}
fn mixed_controls() -> EventBuffer {
    let mut events = EventBuffer::with_capacity(513);
    for offset in 0..8 {
        set(&mut events, offset, 7002, 0.25);
        events.push(&ParamModEvent::new(
            offset,
            ClapId::new(7002),
            Pckn::match_all(),
            0.25,
        ));
        for slot in 0..62 {
            let bypass = if slot == 61 {
                offset % 2 != 0
            } else {
                slot % 2 != 0
            };
            set(&mut events, offset, 7003, f64::from(u8::from(bypass)));
        }
    }
    events
}

// One test path specialized only at the two CLAP sample buffer constructors.
macro_rules! renderer {
    ($name:ident, $block:ident, $sample:ty, $input:ident, $output:ident) => {
        fn $name(
            processor: &mut StartedPluginAudioProcessor<Host>,
            events: &EventBuffer,
            amplitude: f64,
        ) -> Result<[f64; 8], ()> {
            // Test inputs intentionally cross the f64 -> f32 boundary.
            #[allow(clippy::cast_possible_truncation)]
            let inputs = [[amplitude as $sample; 8]; 2];
            let mut outputs = [[-99.0 as $sample; 8]; 2];
            let result = $block(
                processor,
                events,
                inputs.each_ref().map(|c| &c[..]),
                &mut outputs,
            );
            let outputs = outputs.map(|channel| channel.map(f64::from));
            assert_eq!(outputs[0].map(f64::to_bits), outputs[1].map(f64::to_bits));
            if result.is_err() {
                assert_eq!(
                    outputs[0].map(f64::to_bits),
                    [-99.0; 8].map(f64::to_bits),
                    "rejected input must not reach DSP"
                );
                return Err(());
            }
            Ok(outputs[0])
        }

        fn $block(
            processor: &mut StartedPluginAudioProcessor<Host>,
            events: &EventBuffer,
            [left, right]: [&[$sample]; 2],
            outputs: &mut [[$sample; 8]; 2],
        ) -> Result<(), ()> {
            let frames = left.len();
            assert_eq!(frames, right.len());
            let mut inputs = [[0.0 as $sample; 8]; 4];
            inputs[0][..frames].copy_from_slice(left);
            inputs[1][..frames].copy_from_slice(right);
            let mut input_ports = crate::inputs::StereoInputs::new();
            let mut output_ports = AudioPorts::with_capacity(2, 1);
            let (main, side) = inputs.split_at_mut(2);
            let input = input_ports.with_input_buffers([main, side].map(|channels| {
                AudioPortBuffer {
                    channels: AudioPortBufferType::$input(
                        channels
                            .iter_mut()
                            .map(|samples| InputChannel::variable(&mut samples[..frames])),
                    ),
                    latency: 0,
                }
            }));
            let mut output = output_ports.with_output_buffers([AudioPortBuffer {
                channels: AudioPortBufferType::$output(
                    outputs.iter_mut().map(|samples| &mut samples[..frames]),
                ),
                latency: 0,
            }]);
            COUNT.set(true);
            let result = processor.process(
                &input,
                &mut output,
                &events.as_input(),
                &mut OutputEvents::void(),
                None,
                None,
            );
            COUNT.set(false);
            result.map(|_| ()).map_err(|_| ())
        }
    };
}
renderer!(
    render_f32,
    render_f32_block,
    f32,
    f32_input_only,
    f32_output_only
);
renderer!(
    render_f64,
    render_f64_block,
    f64,
    f64_input_only,
    f64_output_only
);

fn assert_metadata(plugin: &mut PluginInstance<Host>, params: PluginParams) {
    let handle = plugin.plugin_handle();
    assert_eq!(params.count(&handle), 3);
    effect_ports::assert_effect_ports(handle);
    let mut ids = [0, 1, 2].map(|index| {
        let mut storage = ParamInfoBuffer::new();
        let info = params.get_info(&handle, index, &mut storage).unwrap();
        let id = info.id.get();
        assert!(info.flags.contains(ParamInfoFlags::IS_AUTOMATABLE));
        assert_eq!(info.flags.contains(ParamInfoFlags::IS_ENUM), id == 7001);
        assert_eq!(
            info.flags.contains(ParamInfoFlags::IS_MODULATABLE),
            id == 7002
        );
        assert_eq!(info.flags.contains(ParamInfoFlags::IS_BYPASS), id == 7003);
        assert_eq!(info.flags.contains(ParamInfoFlags::IS_STEPPED), id != 7002);
        let default = if id == 7002 { 0.5 } else { 0.0 };
        assert_eq!(
            [info.min_value, info.max_value, info.default_value].map(f64::to_bits),
            [0.0, 1.0, default].map(f64::to_bits)
        );
        id
    });
    ids.sort_unstable();
    assert_eq!(ids, [7001, 7002, 7003]);
}

#[test]
fn readonly_output_tables_preserve_host_ownership() {
    use clap_sys::{
        events::{clap_event_header, clap_output_events},
        ext::params::{CLAP_EXT_PARAMS, clap_plugin_params},
    };
    struct Sink {
        table: Cell<*const clap_output_events>,
        calls: Cell<u32>,
        identity_matches: Cell<bool>,
    }
    unsafe extern "C" fn push(
        table: *const clap_output_events,
        _: *const clap_event_header,
    ) -> bool {
        // SAFETY: the test keeps the immutable table and Cell-backed context
        // alive across every synchronous call.
        let sink = unsafe { &*((*table).ctx.cast::<Sink>()) };
        sink.identity_matches
            .set(sink.identity_matches.get() && sink.table.get() == table);
        sink.calls.set(sink.calls.get() + 1);
        sink.calls.get() % 2 == 1
    }
    let sink = Sink {
        table: Cell::new(std::ptr::null()),
        calls: Cell::new(0),
        identity_matches: Cell::new(true),
    };
    let table = clap_output_events {
        ctx: std::ptr::from_ref(&sink).cast_mut().cast(),
        try_push: Some(push),
    };
    sink.table.set(std::ptr::from_ref(&table));
    let event = ParamValueEvent::new(0, ClapId::new(7003), Pckn::match_all(), 1.0);
    // SAFETY: valid original callback/context and borrowed event throughout.
    unsafe {
        OutputEvents::with_raw(&table, |output| {
            assert!(output.try_push(event).is_ok());
            assert!(output.try_push(event).is_err());
            // Safe replacement must affect only the local descriptor.
            *output = OutputEvents::void();
        });
    }
    assert_eq!(sink.calls.get(), 2);
    assert!(sink.identity_matches.get());
    assert_eq!(table.ctx, std::ptr::from_ref(&sink).cast_mut().cast());

    let mut plugin = plugin();
    let raw = plugin.plugin_handle().as_raw_ptr();
    // SAFETY: live initialized plugin and standard params identifier/layout.
    let params = unsafe {
        &*(((*raw).get_extension.unwrap())(raw, CLAP_EXT_PARAMS.as_ptr())
            .cast::<clap_plugin_params>())
    };
    let flush = params.flush.unwrap();
    let mut input = EventBuffer::new();
    input.push(&event);
    // Unlike Clack's host convenience API, pass a genuinely shared descriptor.
    // SAFETY: legal inactive main-thread flush; tables/context outlive the call.
    unsafe { flush(raw, input.as_input().as_raw(), std::ptr::from_ref(&table)) };
    let processor = activate(&mut plugin);
    input.clear();
    set(&mut input, 0, 7003, 0.0);
    // SAFETY: legal active audio-domain flush, exclusive with processing.
    unsafe { flush(raw, input.as_input().as_raw(), std::ptr::from_ref(&table)) };
    plugin.deactivate(processor);
    assert_eq!(
        sink.calls.get(),
        2,
        "gain fixture emits no parameter events"
    );
    assert_eq!(table.ctx, std::ptr::from_ref(&sink).cast_mut().cast());
}

fn plugin() -> PluginInstance<Host> {
    // SAFETY: this is the real fixture's static entry and valid Clack vtable.
    let entry = unsafe { PluginEntry::load_from_raw(&exported::clap_entry, c"") }.unwrap();
    PluginInstance::<Host>::new(
        |()| Host,
        |_| Host,
        &entry,
        c"com.nijaru.chassis.conformance",
        &HostInfo::new("bypass", "", "", "").unwrap(),
    )
    .unwrap()
}

fn activate(plugin: &mut PluginInstance<Host>) -> StoppedPluginAudioProcessor<Host> {
    plugin
        .activate(
            |_, _| Host,
            PluginAudioConfiguration {
                sample_rate: 48_000.0,
                min_frames_count: 1,
                max_frames_count: 8,
            },
        )
        .unwrap()
}

fn trim_events(block: Range<usize>, trim: ParameterIndex) -> (Vec<ParameterEvent>, EventBuffer) {
    use trim_reference::{RAMP_END, coordinate, gain};

    let mut direct = Vec::new();
    let mut clap = EventBuffer::new();
    let start = block.start;
    if start <= RAMP_END {
        let last = (block.end - 1).min(RAMP_END);
        let offset = |frame| u32::try_from(frame - start).unwrap();
        direct.push(ParameterEvent::normalized_set(0, trim, coordinate(start)));
        if last > start {
            direct.push(ParameterEvent::normalized_linear(
                offset(last),
                trim,
                coordinate(last),
            ));
        }
        // CLAP only accepts plain steps. Dense expansion is a tiny fixture's
        // reference input, not a proposed realtime translation path.
        for frame in start..=last {
            set(&mut clap, offset(frame), 7002, gain(frame));
        }
    }
    (direct, clap)
}

fn render_direct(
    direct: &mut InstanceRuntime<ConformanceProcessor>,
    [left, right]: [&mut [f64]; 2],
    events: &[ParameterEvent],
) {
    let input = direct.schema().audio_port_index(&MAIN_INPUT).unwrap();
    let output = direct.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
    let frames = u32::try_from(left.len()).unwrap();
    let mut channels = [(0, left), (1, right)].map(|(channel, samples)| {
        ChannelBuffer::in_place(
            InputEndpoint::new(input, channel),
            OutputEndpoint::new(output, channel),
            samples,
            frames,
        )
        .unwrap()
    });
    direct
        .process(
            frames,
            ProcessContext::new(
                ProcessMode::Offline,
                &TransportSnapshot::UNKNOWN,
                ParameterEvents::new(events, frames, 2).unwrap(),
            ),
            &mut channels,
        )
        .unwrap();
}

#[test]
fn candidate_trim_preset_reopens_and_renders_before_host_automation() {
    // Written by the unmodified ddda1d7 embed --save example, not today's encoder.
    const PRESET: &[u8] =
        include_bytes!("../../../examples/clap-conformance/dsp/qualification/trim-v1.chss");
    let definition = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let mut direct = definition.instantiate();
    let limits = StateLimits::default();
    direct
        .apply_state_bytes(&definition, PRESET, limits)
        .unwrap();
    assert_eq!(direct.encode_state(limits).unwrap(), PRESET);
    let config = ProcessConfig::new(48_000.0, None, NonZeroU32::new(8).unwrap(), 2).unwrap();
    direct
        .activate(&definition, config, DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    let mut audio = [[1.0; 8]; 2];
    render_direct(&mut direct, audio.each_mut().map(|c| &mut c[..]), &[]);
    for channel in audio {
        assert_eq!(channel.map(f64::to_bits), [0.25; 8].map(f64::to_bits));
    }
    direct.deactivate().unwrap();

    let mut plugin = plugin();
    let handle = plugin.plugin_handle();
    let state = handle.get_extension::<PluginState>().unwrap();
    let params = handle.get_extension::<PluginParams>().unwrap();
    state.load(&handle, &mut Cursor::new(PRESET)).unwrap();
    let mut saved = Vec::new();
    state.save(&handle, &mut saved).unwrap();
    assert_eq!(saved, PRESET);
    for (id, value) in [(7001, 0.0_f64), (7002, 0.25), (7003, 0.0)] {
        assert_eq!(
            params
                .get_value(&handle, ClapId::new(id))
                .unwrap()
                .to_bits(),
            value.to_bits()
        );
    }
    let mut processor = activate(&mut plugin).start_processing().unwrap();
    let mut events = EventBuffer::new();
    set(&mut events, 4, 7002, 0.75);
    assert_eq!(
        render_f64(&mut processor, &events, 1.0)
            .unwrap()
            .map(f64::to_bits),
        [0.25, 0.25, 0.25, 0.25, 0.75, 0.75, 0.75, 0.75].map(f64::to_bits)
    );
    plugin.deactivate(processor.stop_processing());
}

#[test]
fn offline_and_clap_match_a_partitioned_trim_trajectory_and_state() {
    use trim_reference::{INITIAL_GAIN, PARTITIONS, RAMP_END, dry_stereo, gain};

    let dry = dry_stereo();
    let definition = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let mut preset = definition.instantiate();
    let limits = StateLimits::default();
    preset
        .parameters_mut()
        .set("trim", ParameterValue::Float(INITIAL_GAIN))
        .unwrap();
    let initial_state = preset.encode_state(limits).unwrap();
    preset
        .parameters_mut()
        .set("trim", ParameterValue::Float(gain(RAMP_END)))
        .unwrap();
    let final_state = preset.encode_state(limits).unwrap();
    let trim = preset.parameters().float_parameter("trim").unwrap().index();
    let config = ProcessConfig::new(48_000.0, None, NonZeroU32::new(8).unwrap(), 2).unwrap();
    let activate_direct = |bytes: &[u8]| {
        let mut direct = definition.instantiate();
        direct
            .apply_state_bytes(&definition, bytes, limits)
            .unwrap();
        assert_eq!(direct.encode_state(limits).unwrap(), bytes);
        direct
            .activate(&definition, config, DEFAULT_EFFECT_CONFIGURATION)
            .unwrap();
        direct
    };

    for partitions in PARTITIONS {
        let mut direct = activate_direct(&initial_state);
        let mut plugin = plugin();
        let handle = plugin.plugin_handle();
        let state = handle.get_extension::<PluginState>().unwrap();
        state.load(&handle, &mut initial_state.as_slice()).unwrap();
        let mut loaded = Vec::new();
        state.save(&handle, &mut loaded).unwrap();
        assert_eq!(loaded, initial_state);
        handle
            .get_extension::<PluginRender>()
            .unwrap()
            .set(&handle, RenderMode::Offline)
            .unwrap();
        let mut processor = activate(&mut plugin).start_processing().unwrap();
        let mut direct_audio = dry;
        let mut start = 0;
        for &frames in partitions {
            let end = start + frames;
            let block = start..end;
            let (direct_events, clap_events) = trim_events(block.clone(), trim);
            render_direct(
                &mut direct,
                direct_audio.each_mut().map(|c| &mut c[block.clone()]),
                &direct_events,
            );
            let mut clap_audio = [[f64::NAN; 8]; 2];
            render_f64_block(
                &mut processor,
                &clap_events,
                dry.each_ref().map(|c| &c[block.clone()]),
                &mut clap_audio,
            )
            .unwrap();
            for channel in 0..2 {
                for (offset, frame) in block.clone().enumerate() {
                    let expected = (dry[channel][frame] * gain(frame)).to_bits();
                    assert_eq!(
                        direct_audio[channel][frame].to_bits(),
                        expected,
                        "direct {partitions:?}, channel {channel}, sample {frame}"
                    );
                    assert_eq!(
                        clap_audio[channel][offset].to_bits(),
                        expected,
                        "CLAP {partitions:?}, channel {channel}, sample {frame}"
                    );
                }
            }
            start = end;
        }
        assert_eq!(start, dry[0].len());
        assert_eq!(direct.encode_state(limits).unwrap(), final_state);
        direct.deactivate().unwrap();
        let mut host_state = Vec::new();
        state
            .save(&plugin.plugin_handle(), &mut host_state)
            .unwrap();
        assert_eq!(host_state, final_state);
        plugin.deactivate(processor.stop_processing());

        let mut reopened = activate_direct(&host_state);
        let mut samples = [[1.0], [-1.0]];
        render_direct(&mut reopened, samples.each_mut().map(|c| &mut c[..]), &[]);
        assert_eq!(
            samples.map(|c| c.map(f64::to_bits)),
            [[gain(RAMP_END).to_bits()], [(-gain(RAMP_END)).to_bits()]]
        );
        reopened.deactivate().unwrap();
    }
}

#[test]
fn exported_bypass_is_timed_persistent_and_allocation_free_at_mixed_event_bound() {
    let mut plugin = plugin();
    let handle = plugin.plugin_handle();
    let params = handle.get_extension::<PluginParams>().unwrap();
    let state = handle.get_extension::<PluginState>().unwrap();
    assert_metadata(&mut plugin, params);
    let mut flush = EventBuffer::new();
    set(&mut flush, 0, 7003, 1.0);
    params.flush(
        &mut plugin.inactive_plugin_handle().unwrap(),
        &flush.as_input(),
        &mut OutputEvents::void(),
    );
    let mut processor = activate(&mut plugin).start_processing().unwrap();
    let empty = EventBuffer::new();
    assert_eq!(
        render_f32(&mut processor, &empty, 1.0)
            .unwrap()
            .map(f64::to_bits),
        [1.0; 8].map(f64::to_bits)
    );
    // Bypass retains the fixture's subnormal cleanup in both precisions.
    let zero = [0.0; 8].map(f64::to_bits);
    assert_eq!(
        render_f32(&mut processor, &empty, f64::from(f32::MIN_POSITIVE) / 2.0)
            .unwrap()
            .map(f64::to_bits),
        zero
    );
    assert_eq!(
        render_f64(&mut processor, &empty, f64::MIN_POSITIVE / 2.0)
            .unwrap()
            .map(f64::to_bits),
        zero
    );
    let mut mixed = mixed_controls();
    for _ in 0..1_000 {
        for render in [render_f32, render_f64] {
            assert_eq!(
                render(&mut processor, &mixed, 1.0)
                    .unwrap()
                    .map(f64::to_bits),
                [0.5, 1.0, 0.5, 1.0, 0.5, 1.0, 0.5, 1.0].map(f64::to_bits)
            );
        }
    }
    let mut saved = Vec::new();
    state.save(&plugin.plugin_handle(), &mut saved).unwrap();
    processor.reset();
    assert_eq!(
        render_f64(&mut processor, &empty, 1.0)
            .unwrap()
            .map(f64::to_bits),
        [1.0; 8].map(f64::to_bits)
    );
    flush.clear();
    set(&mut flush, 0, 7003, 0.99); // CLAP stepped conversion truncates toward zero.
    set(&mut flush, 0, 7002, 0.75);
    flush.push(&ParamModEvent::new(
        0,
        ClapId::new(7002),
        Pckn::match_all(),
        -0.25,
    ));
    params.flush_active(
        &mut processor.plugin_handle(),
        &flush.as_input(),
        &mut OutputEvents::void(),
    );
    for render in [render_f32, render_f64] {
        assert_eq!(
            render(&mut processor, &empty, 1.0)
                .unwrap()
                .map(f64::to_bits),
            [0.5; 8].map(f64::to_bits)
        );
    }
    state
        .load(&plugin.plugin_handle(), &mut Cursor::new(saved))
        .unwrap();
    assert_eq!(
        render_f64(&mut processor, &empty, 1.0)
            .unwrap()
            .map(f64::to_bits),
        [1.0; 8].map(f64::to_bits)
    );
    set(&mut mixed, 7, 7003, 0.0);
    assert!(
        render_f64(&mut processor, &mixed, 1.0).is_err(),
        "513 recognized controls exceed the shared 512-event bound"
    );
    assert_eq!(
        params
            .get_value(&plugin.plugin_handle(), ClapId::new(7003))
            .map(f64::to_bits),
        Some(1.0_f64.to_bits())
    );
    plugin.deactivate(processor.stop_processing());
    assert_eq!(ALLOCATIONS.with(Cell::get), 0);
    assert_eq!(DEALLOCATIONS.with(Cell::get), 0);
}
