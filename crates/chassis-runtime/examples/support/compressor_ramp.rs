//! The same insert under a sequential renderer and an independent callback schedule.

use super::{
    LENGTH, MAX_FRAMES, ParameterEvent, ParameterEventValue, ParameterEvents, ProcessContext,
    ProcessMode, RATE, TransportSnapshot, fixed, heap::HeapProbe, prepared,
};
use chassis_runtime::{
    composition::StereoCompensation,
    render::{Ramp, RenderBlock, RenderPlan, RenderStatus},
    runtime::{InstanceRuntime, LatencySamples, TailLength},
};
use std::num::NonZeroU32;

const START: usize = 11;
const END: usize = 75;
const PARTITIONS: &[u32] = &[19, 1, 27, 13, 31, 9, 64];

fn level(frame: usize) -> f64 {
    f64::from(u32::try_from(frame - START).unwrap()) / 64.
}

fn input() -> [[f64; LENGTH]; 2] {
    let mut audio = [[0.05; LENGTH], [-0.025; LENGTH]];
    audio[1][START - 1] = -1.;
    audio
}

fn run(offline: bool, omit_anchor: bool) -> [[f64; LENGTH]; 2] {
    let mut runtime = prepared();
    let mix = super::MIX.resolve(runtime.parameters()).unwrap().index();
    let max_frames = NonZeroU32::new(MAX_FRAMES).unwrap();
    let latency = runtime.active_latency().unwrap();
    let mut audio = input();
    let ramp = Ramp::Plain(mix);
    let mut process = |start: usize, frames: u32, render: Option<&RenderBlock>| {
        let probe = HeapProbe::start();
        let end = start + frames as usize;
        let mut points = [ParameterEvent::set(0, mix, ParameterEventValue::Float(0.)); 2];
        let mut count = 0;
        let mut record = |event| {
            points[count] = event;
            count += 1;
        };
        let mode = if let Some(block) = render {
            block.ramp(START..=END, ramp, level).for_each(&mut record);
            ProcessMode::Offline
        } else {
            ramp.project(start, 0..frames, START..=END, level)
                .for_each(&mut record);
            ProcessMode::Realtime
        };
        // Keep the endpoint but interpolate from the previous block's held value.
        let skip = usize::from(omit_anchor && start == 20 && count == 2);
        let events = ParameterEvents::new(&points[skip..count], frames, 2).unwrap();
        let ctx = ProcessContext::new(mode, &TransportSnapshot::UNKNOWN, events);
        let [left, right] = &mut audio;
        runtime
            .process_stereo_in_place(ctx, &mut [&mut left[start..end], &mut right[start..end]])
            .unwrap();
        probe.assert_empty();
        let completed = level((end - 1).clamp(START, END));
        assert_eq!(
            runtime.parameters().get_event_value(mix),
            Some(ParameterEventValue::Float(completed))
        );
        runtime.active_tail().unwrap()
    };
    if offline {
        let plan = RenderPlan {
            source: 0..LENGTH,
            max_frames,
            latency,
            trim_latency: true,
            tail_limit: 0,
        };
        let report = plan
            .run(
                &[7, 12, 1, 40, 21, 64],
                || false,
                |block| Ok::<_, ()>(process(block.input.start, block.frames, Some(block))),
            )
            .unwrap();
        assert_eq!(report.status, RenderStatus::Complete);
        assert_eq!(report.written, LENGTH);
    } else {
        let mut start = 0;
        for &requested in PARTITIONS {
            let frames = requested.min(u32::try_from(LENGTH - start).unwrap());
            process(start, frames, None);
            start += frames as usize;
        }
        assert_eq!(start, LENGTH);
    }
    runtime.deactivate().unwrap();
    audio
}

#[test]
fn original_ramp_survives_both_schedulers() {
    let mut expected = input();
    let mut compressor = fixed(RATE).unwrap();
    for i in 0..LENGTH {
        let wet = compressor.process_stereo([expected[0][i], expected[1][i]]);
        let amount = ((f64::from(u32::try_from(i).unwrap()) - 11.) / 64.).clamp(0., 1.);
        for (channel, y) in expected.iter_mut().zip(wet) {
            channel[i] = channel[i] * (1. - amount) + y * amount;
        }
    }
    for offline in [false, true] {
        assert_eq!(run(offline, false), expected);
        let wrong = run(offline, true);
        assert_ne!(wrong[0][20].to_bits(), expected[0][20].to_bits());
    }
}

// Start with caller-format PCM, not the higher-precision source that generated it.
fn check_separate<S: Copy + Into<f64>>(sample: fn(f64) -> S) -> bool
where
    super::Active: chassis_runtime::runtime::Process<S>,
{
    use chassis_runtime::{
        audio::{MAIN_INPUT, MAIN_OUTPUT},
        buffer::{ChannelBuffer, InputEndpoint, OutputEndpoint},
    };

    let mut runtime = prepared();
    let mix = super::MIX.resolve(runtime.parameters()).unwrap().index();
    let input_port = runtime.schema().audio_port_index(&MAIN_INPUT).unwrap();
    let output_port = runtime.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
    let mut dry = input().map(|lane| lane.map(sample));
    // Drive the detector with a peak that also rounds at the f32 input.
    dry[1][START - 1] = sample(-0.937_123);
    let mut rendered = [[sample(f64::NAN); LENGTH]; 2];
    let mut start = 0;
    for &requested in PARTITIONS {
        let frames = requested.min(u32::try_from(LENGTH - start).unwrap());
        let end = start + frames as usize;
        let probe = HeapProbe::start();
        let mut events = [ParameterEvent::set(0, mix, ParameterEventValue::Float(0.)); 2];
        let mut count = 0;
        for event in Ramp::Plain(mix).project(start, 0..frames, START..=END, level) {
            events[count] = event;
            count += 1;
        }
        let [left, right] = &mut rendered;
        let mut views = [(0, left), (1, right)].map(|(channel, lane)| {
            ChannelBuffer::separate(
                InputEndpoint::new(input_port, channel),
                &dry[channel as usize][start..end],
                OutputEndpoint::new(output_port, channel),
                &mut lane[start..end],
                frames,
            )
            .unwrap()
        });
        runtime
            .process(frames, super::context(frames, &events[..count]), &mut views)
            .unwrap();
        probe.assert_empty();
        start = end;
    }
    assert_eq!(start, LENGTH);
    runtime.deactivate().unwrap();

    let mut detector = fixed(RATE).unwrap();
    let mut distinguishable = false;
    for i in 0..LENGTH {
        let frame = [dry[0][i].into(), dry[1][i].into()];
        let wet = detector.process_stereo(frame);
        let amount = level(i.clamp(START, END));
        for c in 0..2 {
            let blend = |y: f64| {
                sample(frame[c] * (1. - amount) + y * amount)
                    .into()
                    .to_bits()
            };
            let expected = blend(wet[c]);
            assert_eq!(
                rendered[c][i].into().to_bits(),
                expected,
                "frame {i}, lane {c}"
            );
            distinguishable |= expected != blend(sample(wet[c]).into());
        }
    }
    distinguishable
}

#[test]
fn separate_ramp_rounds_only_after_mixing() {
    assert!(!check_separate(std::convert::identity::<f64>));
    assert!(check_separate(super::single));
}

#[path = "ramp_precision.rs"]
mod ramp_precision;

#[path = "warm_switch.rs"]
mod warm_switch;

const SEEK: usize = 37;
const DELAY: usize = 5;

// The insert has no tail, but its caller aligns it to a slower path.
// Keep raw output positions so both the startup gap and drain are observable.
fn playback(
    runtime: &mut InstanceRuntime<super::Active>,
    delay: &mut StereoCompensation<f64>,
    from: usize,
    schedule: &[usize],
) -> [[f64; LENGTH + DELAY]; 2] {
    let mix = super::MIX.resolve(runtime.parameters()).unwrap().index();
    let [mut left, mut right] = input();
    let mut output = [[0.; LENGTH + DELAY]; 2];
    let mut start = from;
    for &size in schedule.iter().cycle() {
        let end = (start + size).min(LENGTH);
        let frames = u32::try_from(end - start).unwrap();
        let probe = HeapProbe::start();
        let mut points = [ParameterEvent::set(0, mix, ParameterEventValue::Float(0.)); 2];
        let mut count = 0;
        for point in Ramp::Plain(mix).project(start, 0..frames, START..=END, level) {
            points[count] = point;
            count += 1;
        }
        let events = ParameterEvents::new(&points[..count], frames, 2).unwrap();
        let context =
            ProcessContext::new(ProcessMode::Realtime, &TransportSnapshot::UNKNOWN, events);
        runtime
            .process_stereo_in_place(
                context,
                &mut [&mut left[start..end], &mut right[start..end]],
            )
            .unwrap();
        for i in start..end {
            [output[0][i], output[1][i]] = delay.process_frame([left[i], right[i]]);
        }
        probe.assert_empty();
        start = end;
        if start == LENGTH {
            break;
        }
    }
    assert_eq!(runtime.active_tail(), Some(TailLength::ZERO));
    let probe = HeapProbe::start();
    let [left, right] = &mut output;
    for (l, r) in left[LENGTH..].iter_mut().zip(&mut right[LENGTH..]) {
        [*l, *r] = delay.process_frame([0.; 2]);
    }
    probe.assert_empty();
    output
}

#[test]
fn replay_rebuilds_detector_and_delayed_output_after_seek() {
    let offline = run(true, false);
    let mut runtime = prepared();
    let target = LatencySamples::new(u32::try_from(DELAY).unwrap());
    let mut delay = StereoCompensation::new(runtime.active_latency().unwrap(), target).unwrap();
    let continuous = playback(&mut runtime, &mut delay, 0, &[64, 39]);
    for (raw, reference) in continuous.iter().zip(offline) {
        assert_eq!(&raw[..DELAY], &[0.; DELAY]);
        assert_eq!(&raw[DELAY..], &reference);
    }

    let mix = super::MIX.resolve(runtime.parameters()).unwrap().index();
    for (from, schedule) in [(SEEK, &[1, 17, 29][..]), (0, &[1]), (0, &[13, 31, 2, 47])] {
        // Abandon a louder pass with a detector peak that the test input
        // cannot overwrite, and leave its output pending in the delay.
        let mut loud = [[9.], [-9.]];
        runtime
            .process_stereo_in_place(super::context(1, &[]), &mut loud)
            .unwrap();
        delay.process_frame(loud.map(|channel| channel[0]));
        let probe = HeapProbe::start();
        runtime.reset().unwrap();
        delay.reset();
        probe.assert_empty();
        assert_eq!(
            runtime.parameters().get_event_value(mix),
            Some(ParameterEventValue::Float(1.))
        );
        // Reset clears DSP history, not the completed control. Restore the
        // caller's initial mix before replay; a cold start gets the correct
        // automation anchor but not the earlier stereo transient.
        runtime
            .parameters_mut()
            .set_event_value(mix, ParameterEventValue::Float(0.))
            .unwrap();
        let raw = playback(&mut runtime, &mut delay, from, schedule);
        let first = SEEK + DELAY;
        if from == SEEK {
            assert_ne!(raw[0][first].to_bits(), continuous[0][first].to_bits());
        } else {
            for ((actual, reference), rendered) in raw.iter().zip(&continuous).zip(&offline) {
                assert_eq!(&actual[..first], &reference[..first]);
                assert_eq!(&actual[first..], &rendered[SEEK..]);
            }
        }
    }
    runtime.deactivate().unwrap();
}
