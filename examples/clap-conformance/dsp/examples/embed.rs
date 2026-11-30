//! Use the CLAP fixture's DSP in a Rust application without CLAP or a host.

use std::{error::Error, num::NonZeroU32};

use chassis_conformance_dsp::{ConformanceEffect, ConformanceProcessor};
use chassis_runtime::{
    audio::{AudioPortIndex, DEFAULT_EFFECT_CONFIGURATION, MAIN_INPUT, MAIN_OUTPUT},
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents},
    buffer::{ChannelBuffer, InputEndpoint, OutputEndpoint},
    process::{ProcessConfig, ProcessContext, ProcessMode},
    runtime::{BoundComponent, InstanceRuntime},
    state::StateLimits,
    transport::TransportSnapshot,
};

const FRAMES: u32 = 4;

fn render(
    runtime: &mut InstanceRuntime<ConformanceProcessor>,
    (input, output): (AudioPortIndex, AudioPortIndex),
    [left, right]: &mut [[f32; FRAMES as usize]; 2],
    events: &[ParameterEvent],
) -> Result<(), Box<dyn Error>> {
    let channel = |index, samples| {
        ChannelBuffer::in_place(
            InputEndpoint::new(input, index),
            OutputEndpoint::new(output, index),
            samples,
            FRAMES,
        )
    };
    let mut buffers = [channel(0, left)?, channel(1, right)?];
    let events = ParameterEvents::new(events, FRAMES, 1)?;
    let transport = TransportSnapshot::UNKNOWN;
    let context = ProcessContext::new(ProcessMode::Offline, &transport, events);
    runtime.process(FRAMES, context, &mut buffers)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let bound = BoundComponent::new(ConformanceEffect::new(1))?;
    let mut direct = bound.instantiate();
    let config = ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 1)?;
    direct.activate(&bound, config, DEFAULT_EFFECT_CONFIGURATION)?;
    let trim = direct.parameters().float_parameter("trim")?.index();
    let ports = (
        bound.schema().audio_port_index(&MAIN_INPUT).unwrap(),
        bound.schema().audio_port_index(&MAIN_OUTPUT).unwrap(),
    );
    let dry = [[1.0; FRAMES as usize], [-1.0; FRAMES as usize]];
    let mut samples = dry;
    render(
        &mut direct,
        ports,
        &mut samples,
        &[ParameterEvent::set(
            2,
            trim,
            ParameterEventValue::Float(0.25),
        )],
    )?;
    let bits = |samples: [[f32; 4]; 2]| samples.map(|channel| channel.map(f32::to_bits));
    assert_eq!(
        bits(samples),
        bits([[0.5, 0.5, 0.25, 0.25], [-0.5, -0.5, -0.25, -0.25]])
    );

    let limits = StateLimits::default();
    let saved = direct.encode_state(limits)?;
    direct.deactivate()?;
    let mut reopened = bound.instantiate();
    reopened.apply_state_bytes(&bound, &saved, limits)?;
    assert_eq!(reopened.encode_state(limits)?, saved);
    reopened.activate(&bound, config, DEFAULT_EFFECT_CONFIGURATION)?;
    let mut samples = dry;
    render(&mut reopened, ports, &mut samples, &[])?;
    assert_eq!(bits(samples), bits([[0.25; 4], [-0.25; 4]]));
    reopened.deactivate()?;
    println!("Shared DSP rendered and restored through the runtime-only API.");
    Ok(())
}
