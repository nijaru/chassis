//! Fixed-hop playback: exactly one successful publication per 128 samples.
//! A fresh, control-owned channel per playback keeps late writers isolated.
#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::meter::sample_peak;
use chassis_runtime::telemetry::{F32Telemetry, TelemetryReadError};
use heap::HeapProbe;
use std::{sync::mpsc::sync_channel, thread};

const BLOCK: usize = 128;
const DEPTH: usize = 4;

struct Producer<'a> {
    channel: Option<&'a F32Telemetry>,
    peaks: [f32; DEPTH],
}

impl<'a> Producer<'a> {
    fn new(channel: &'a F32Telemetry) -> Self {
        Self {
            channel: Some(channel),
            peaks: [0.; DEPTH],
        }
    }

    fn process(&mut self, audio: &mut [f32; BLOCK]) {
        for sample in &mut *audio {
            *sample *= 0.5;
        }
        if let Some(channel) = self.channel {
            self.peaks.rotate_right(1);
            // Peak selects an input magnitude, exactly representable here.
            #[allow(clippy::cast_possible_truncation)]
            {
                self.peaks[0] = sample_peak(audio) as f32;
            }
            if channel.try_publish(&self.peaks).is_err() {
                // Never assign the next block a missing block's timestamp.
                self.channel = None;
            }
        }
    }
}

fn snapshot(channel: &F32Telemetry) -> Option<(u64, [f32; DEPTH])> {
    let mut scratch = [0.; DEPTH];
    match channel.try_snapshot_into(&mut scratch) {
        Ok(version) => Some((version.get(), scratch)),
        Err(TelemetryReadError::Contended) => None,
        Err(TelemetryReadError::InvalidValueCount) => unreachable!(),
    }
}

fn present(active: Option<&F32Telemetry>, position: u64) -> Option<(u64, f32)> {
    let (latest, peaks) = snapshot(active?)?;
    let block = latest.min(position / BLOCK as u64);
    if block == 0 {
        return None;
    }
    let age = usize::try_from(latest - block).ok()?;
    Some((block.checked_mul(BLOCK as u64)?, *peaks.get(age)?))
}

#[test]
fn stalled_reader_then_disconnect_does_not_stop_audio() {
    let channel = F32Telemetry::new(&[0.; DEPTH]);
    thread::scope(|scope| {
        let (ready, start) = sync_channel(0);
        let (done, resume) = sync_channel(0);
        let source = &channel;
        let reader = scope.spawn(move || {
            let mut history = Vec::new();
            for i in 1_u16..=400 {
                history.push((u64::from(i) * 128, f32::from(i)));
                if (3..=380).contains(&i) {
                    continue;
                }
                start.recv().unwrap();
                let end = u64::from(i) * 128;
                for position in [
                    0,
                    129,
                    end.saturating_sub(512),
                    end.saturating_sub(384),
                    end - 1,
                    end,
                    end,
                    end + 317,
                ] {
                    let expected = history
                        .iter()
                        .rev()
                        .take(DEPTH)
                        .find(|(t, _)| *t <= position)
                        .copied();
                    assert_eq!(present(Some(source), position), expected);
                }
                done.send(()).unwrap();
            }
        });
        let mut producer = Producer::new(&channel);
        for i in 1_u16..=400 {
            let mut audio = [-2. * f32::from(i); BLOCK];
            let probe = HeapProbe::start();
            producer.process(&mut audio);
            probe.assert_empty();
            assert_eq!(audio.map(f32::to_bits), [(-f32::from(i)).to_bits(); BLOCK]);
            if !(3..=380).contains(&i) {
                // Harness synchronization only, outside the audio call.
                ready.send(()).unwrap();
                resume.recv().unwrap();
            }
        }
        reader.join().unwrap();
        producer.process(&mut [1.; BLOCK]);
        assert_eq!(present(Some(&channel), 401 * 128), Some((401 * 128, 0.5)));
    });
}

#[test]
fn racing_reads_match_one_complete_publication_or_show_nothing() {
    let channel = F32Telemetry::new(&[0.; DEPTH]);
    let start = std::sync::Barrier::new(2);
    thread::scope(|scope| {
        scope.spawn(|| {
            let mut producer = Producer::new(&channel);
            start.wait();
            for i in 1_u16..=8192 {
                producer.process(&mut [2. * f32::from(i); BLOCK]);
            }
        });
        start.wait();
        for _ in 0..16384 {
            if let Some((version, peaks)) = snapshot(&channel) {
                let latest = u16::try_from(version).unwrap();
                for (age, peak) in (0_u16..).zip(peaks) {
                    assert_eq!(
                        peak.to_bits(),
                        f32::from(latest.saturating_sub(age)).to_bits()
                    );
                }
            }
        }
    });
    assert_eq!(
        present(Some(&channel), 8192 * 128),
        Some((8192 * 128, 8192.))
    );
}

#[test]
fn seek_and_shutdown_detach_in_flight_publishers() {
    let old = F32Telemetry::new(&[0.; DEPTH]);
    let new = F32Telemetry::new(&[0.; DEPTH]);
    let mut active = Some(&old);
    let mut previous = Producer::new(&old);
    previous.process(&mut [1.; BLOCK]);
    assert_eq!(present(active, 128), Some((128, 0.5)));
    active = Some(&new);
    assert_eq!(present(active, 128), None);
    let mut current = Producer::new(&new);
    current.process(&mut [0.5; BLOCK]);
    thread::scope(|s| {
        s.spawn(move || previous.process(&mut [2.; BLOCK]));
    });
    assert_eq!(present(active, 256), Some((128, 0.25)));
    active = None;
    thread::scope(|s| {
        s.spawn(move || current.process(&mut [4.; BLOCK]));
    });
    assert_eq!(present(active, 256), None);
}
