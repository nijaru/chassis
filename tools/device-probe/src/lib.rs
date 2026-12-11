//! Output-only device qualification. The C driver owns stream lifetime and buffers.
use std::{num::NonZeroU32, slice};

use chassis_conformance_dsp::{ConformanceEffect, ConformanceProcessor};
use chassis_runtime::{
    audio::{AudioPortIndex, DEFAULT_EFFECT_CONFIGURATION, MAIN_INPUT, MAIN_OUTPUT},
    automation::{ParameterEvent, ParameterEvents},
    buffer::{ChannelBuffer, InputEndpoint, OutputEndpoint},
    parameters::{ParameterIndex, ParameterValue},
    process::{ProcessConfig, ProcessContext, ProcessMode},
    runtime::{BoundComponent, InstanceRuntime},
    state::StateLimits,
    transport::TransportSnapshot,
};

#[path = "../../../examples/clap-conformance/dsp/qualification/trim.rs"]
mod trim;

// In the standalone binary the only Rust code between new and finish is
// probe_render. Do not count unrelated allocations by the Rust test harness.
#[cfg(not(test))]
mod heap {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[global_allocator]
    static ALLOCATOR: Counted = Counted;
    static OPERATIONS: AtomicUsize = AtomicUsize::new(0);

    struct Counted;

    // SAFETY: delegate unchanged to System; the counter cannot unwind or allocate.
    unsafe impl GlobalAlloc for Counted {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            OPERATIONS.fetch_add(1, Ordering::Relaxed);
            // SAFETY: caller supplied a valid nonzero layout.
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
            OPERATIONS.fetch_add(1, Ordering::Relaxed);
            // SAFETY: the matching allocation was delegated to System.
            unsafe { System.dealloc(p, layout) }
        }
    }

    pub fn count() -> usize {
        OPERATIONS.load(Ordering::Relaxed)
    }
}

type Stereo = [[f32; 16]; 2];

struct Run {
    runtime: InstanceRuntime<ConformanceProcessor>,
    ports: (AudioPortIndex, AudioPortIndex),
    parameter: ParameterIndex,
    dry: Stereo,
    captured: Stereo,
    position: usize,
}

fn preset(bound: &BoundComponent<ConformanceEffect>, gain: f64) -> Vec<u8> {
    let mut instance = bound.instantiate();
    instance
        .parameters_mut()
        .set("trim", ParameterValue::Float(gain))
        .unwrap();
    instance.encode_state(StateLimits::default()).unwrap()
}

impl Run {
    fn new(rate: f64, maximum: u32) -> Self {
        let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
        let mut runtime = bound.instantiate();
        let initial = preset(&bound, trim::INITIAL_GAIN);
        runtime
            .apply_state_bytes(&bound, &initial, StateLimits::default())
            .unwrap();
        assert_eq!(
            runtime.encode_state(StateLimits::default()).unwrap(),
            initial
        );
        let ports = (
            runtime.schema().audio_port_index(&MAIN_INPUT).unwrap(),
            runtime.schema().audio_port_index(&MAIN_OUTPUT).unwrap(),
        );
        let parameter = runtime
            .parameters()
            .float_parameter("trim")
            .unwrap()
            .index();
        let config = ProcessConfig::new(rate, None, NonZeroU32::new(maximum).unwrap(), 2).unwrap();
        runtime
            .activate(&bound, config, DEFAULT_EFFECT_CONFIGURATION)
            .unwrap();
        Self {
            runtime,
            ports,
            parameter,
            dry: trim::dry_stereo().map(|c| c.map(|v| v as f32)),
            captured: [[f32::NAN; 16]; 2],
            position: 0,
        }
    }

    // Place the first three signal frames at the end of the first device block.
    // Clip the ramp in source coordinates, not in the nonlinear gain domain.
    fn render(
        &mut self,
        mode: ProcessMode,
        mut audio: [&mut [f32]; 2],
        offset: usize,
    ) -> Result<(), ()> {
        let frames = audio[0].len();
        let start = self.position;
        let count = (frames - offset).min(16 - start);
        let end = start + count;
        for (channel, dry) in audio.iter_mut().zip(&self.dry) {
            channel.fill(0.0);
            channel[offset..offset + count].copy_from_slice(&dry[start..end]);
        }
        let mut events = [ParameterEvent::normalized_set(
            offset as u32,
            self.parameter,
            trim::coordinate(start),
        ); 2];
        let len = if start > trim::RAMP_END {
            0
        } else {
            let last = (end - 1).min(trim::RAMP_END);
            if last == start {
                1
            } else {
                events[1] = ParameterEvent::normalized_linear(
                    (offset + last - start) as u32,
                    self.parameter,
                    trim::coordinate(last),
                );
                2
            }
        };
        let frames = frames as u32;
        let events = ParameterEvents::new(&events[..len], frames, 2).map_err(|_| ())?;
        let context = ProcessContext::new(mode, &TransportSnapshot::UNKNOWN, events);
        let (input, output) = self.ports;
        let view = |channel, data| {
            ChannelBuffer::in_place(
                InputEndpoint::new(input, channel),
                OutputEndpoint::new(output, channel),
                data,
                frames,
            )
            .map_err(|_| ())
        };
        let [left, right] = &mut audio;
        self.runtime
            .process(frames, context, &mut [view(0, left)?, view(1, right)?])
            .map_err(|_| ())?;
        for (channel, captured) in audio.iter().zip(&mut self.captured) {
            captured[start..end].copy_from_slice(&channel[offset..offset + count]);
        }
        self.position = end;
        Ok(())
    }

    fn finish(mut self) -> (Stereo, Vec<u8>) {
        assert_eq!(self.position, 16);
        let state = self.runtime.encode_state(StateLimits::default()).unwrap();
        self.runtime.deactivate().unwrap();
        (self.captured, state)
    }
}

fn verify(result: (Stereo, Vec<u8>)) {
    let expected = trim::dry_stereo()
        .map(|channel| std::array::from_fn(|i| (channel[i] * trim::gain(i)) as f32));
    assert_eq!(
        result.0.map(|c| c.map(f32::to_bits)),
        expected.map(|c| c.map(f32::to_bits))
    );
    let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    assert_eq!(result.1, preset(&bound, trim::gain(trim::RAMP_END)));
    for partition in trim::PARTITIONS {
        let mut offline = Run::new(48_000.0, 8);
        for &frames in partition {
            let mut samples = [[0.0; 8]; 2];
            offline
                .render(
                    ProcessMode::Offline,
                    samples.each_mut().map(|c| &mut c[..frames]),
                    0,
                )
                .unwrap();
        }
        assert_eq!(offline.finish(), result);
    }
}

// Private, non-unwinding C entry points. A fixture assertion aborts the probe,
// never the host of a distributed component.
#[unsafe(no_mangle)]
extern "C" fn probe_new(rate: f64, maximum: u32) -> *mut Run {
    // Ownership crosses from control to the serialized render callbacks and back.
    fn require_send<T: Send>() {}
    require_send::<Run>();
    Box::into_raw(Box::new(Run::new(rate, maximum)))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn probe_render(
    run: *mut Run,
    frames: u32,
    left: *mut f32,
    right: *mut f32,
) -> bool {
    // SAFETY: the driver serializes callbacks until stop, with a live, exclusive
    // run and two initialized, aligned, disjoint writable client-format planes.
    let run = unsafe { &mut *run };
    let frames = frames as usize;
    // SAFETY: each client plane covers exactly frames initialized samples.
    let audio = [left, right].map(|p| unsafe { slice::from_raw_parts_mut(p, frames) });
    let offset = if run.position == 0 {
        frames.saturating_sub(3)
    } else {
        0
    };
    #[cfg(not(test))]
    let before = heap::count();
    let rendered = run.render(ProcessMode::Realtime, audio, offset).is_ok();
    #[cfg(not(test))]
    if before != heap::count() {
        return false;
    }
    rendered
}

#[unsafe(no_mangle)]
unsafe extern "C" fn probe_finish(run: *mut Run) {
    // SAFETY: exactly one return of probe_new's pointer after stream disposal.
    let run = unsafe { Box::from_raw(run) };
    verify(run.finish());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_partitions_preserve_trim_and_state() {
        for sizes in [&[1usize; 18][..], &[128, 64, 256], &[3, 4, 1, 8]] {
            let run = probe_new(48_000.0, 256);
            for &n in sizes {
                let [mut left, mut right] = [[f32::NAN; 256]; 2];
                // SAFETY: one owned run, disjoint arrays and bounded sizes.
                assert!(unsafe {
                    probe_render(run, n as u32, left.as_mut_ptr(), right.as_mut_ptr())
                });
            }
            // SAFETY: all callbacks returned and ownership is transferred once.
            unsafe { probe_finish(run) };
        }
    }
}
