//! Use the CLAP fixture's DSP in a Rust application without CLAP or a host.

use std::{env, error::Error, fs, io::Read, num::NonZeroU32, path::PathBuf};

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

enum StateFile {
    Save(PathBuf),
    Restore(PathBuf),
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let state_file = match args.as_slice() {
        [] => None,
        [mode, path] if mode == "--save" => Some(StateFile::Save(path.into())),
        [mode, path] if mode == "--restore" => Some(StateFile::Restore(path.into())),
        _ => return Err("usage: embed [--save PATH | --restore PATH]".into()),
    };
    let bound = BoundComponent::new(ConformanceEffect::new(1))?;
    let config = ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 1)?;
    let ports = (
        bound.schema().audio_port_index(&MAIN_INPUT).unwrap(),
        bound.schema().audio_port_index(&MAIN_OUTPUT).unwrap(),
    );
    let dry = [[1.0; FRAMES as usize], [-1.0; FRAMES as usize]];
    let bits = |samples: [[f32; 4]; 2]| samples.map(|channel| channel.map(f32::to_bits));
    let limits = StateLimits::default();
    let mut reopened = bound.instantiate();
    if let Some(StateFile::Restore(path)) = state_file {
        // Read at most one excess byte so the decoder can reject oversized files.
        let mut saved = Vec::new();
        fs::File::open(path)?
            .take(u64::try_from(limits.max_total_bytes)? + 1)
            .read_to_end(&mut saved)?;
        reopened.apply_state_bytes(&bound, &saved, limits)?;
    } else {
        let mut direct = bound.instantiate();
        direct.activate(&bound, config, DEFAULT_EFFECT_CONFIGURATION)?;
        let trim = direct.parameters().float_parameter("trim")?.index();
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
        assert_eq!(
            bits(samples),
            bits([[0.5, 0.5, 0.25, 0.25], [-0.5, -0.5, -0.25, -0.25]])
        );
        let saved = direct.encode_state(limits)?;
        direct.deactivate()?;
        reopened.apply_state_bytes(&bound, &saved, limits)?;
        assert_eq!(reopened.encode_state(limits)?, saved);
        if let Some(StateFile::Save(path)) = state_file {
            fs::write(path, saved)?;
        }
    }
    reopened.activate(&bound, config, DEFAULT_EFFECT_CONFIGURATION)?;
    let mut samples = dry;
    render(&mut reopened, ports, &mut samples, &[])?;
    assert_eq!(bits(samples), bits([[0.25; 4], [-0.25; 4]]));
    reopened.deactivate()?;
    println!("Shared DSP rendered and restored through the runtime-only API.");
    Ok(())
}
