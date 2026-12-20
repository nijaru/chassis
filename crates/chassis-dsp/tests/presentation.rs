//! Deterministic interleavings, not a concurrent transport. Positions count
//! completed samples from the start of the current playback generation.
#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::meter::sample_peak;
use heap::HeapProbe;

const BLOCK: usize = 128;
const DEPTH: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Reading {
    generation: u64,
    end: usize,
    peak: f64,
}

// One ordered producer per generation. Only the consumer searches history.
#[derive(Default)]
struct Display {
    generation: Option<u64>,
    slots: [Option<Reading>; DEPTH],
    next: usize,
}

impl Display {
    fn start(generation: u64) -> Self {
        Self {
            generation: Some(generation),
            ..Self::default()
        }
    }

    fn publish(&mut self, reading: Reading) {
        if self.generation == Some(reading.generation) {
            self.slots[self.next] = Some(reading);
            self.next = (self.next + 1) % DEPTH;
        }
    }

    fn present(&self, position: usize) -> Option<Reading> {
        self.slots
            .iter()
            .flatten()
            .filter(|r| r.end <= position)
            .max_by_key(|r| r.end)
            .copied()
    }
}

fn process(block: &mut [f64; BLOCK], generation: u64, end: usize, display: Option<&mut Display>) {
    for sample in &mut *block {
        *sample *= 0.5;
    }
    if let Some(display) = display {
        display.publish(Reading {
            generation,
            end,
            peak: sample_peak(block),
        });
    }
}

#[test]
fn latest_only_loses_the_only_eligible_window() {
    let mut display = Display::start(1);
    let mut latest = None;
    for i in 1..=2 {
        let reading = Reading {
            generation: 1,
            end: i * BLOCK,
            peak: 1.0,
        };
        latest = Some(reading);
        display.publish(reading);
    }
    let request = BLOCK + 1;
    assert_eq!(latest.filter(|r| r.end <= request), None);
    assert_eq!(display.present(request).unwrap().end, BLOCK);
}

#[test]
fn stalled_display_never_changes_audio_or_reads_ahead() {
    let mut display = Display::start(1);
    let mut history = Vec::new();
    for i in 1..=400 {
        let end = i * BLOCK;
        let mut audio = std::array::from_fn(|j| f64::from(u32::try_from(end + j).unwrap()).sin());
        let mut disabled = audio;
        let probe = HeapProbe::start();
        process(&mut disabled, 1, end, None);
        process(&mut audio, 1, end, Some(&mut display));
        probe.assert_empty();
        assert_eq!(audio.map(f64::to_bits), disabled.map(f64::to_bits));
        history.push(Reading {
            generation: 1,
            end,
            peak: disabled.into_iter().map(f64::abs).fold(0.0, f64::max),
        });

        // No display calls for over a second. Then vary both lead and lag,
        // including repeated requests and both sides of eviction boundaries.
        if (3..=380).contains(&i) {
            continue;
        }
        for position in [
            0,
            end.saturating_sub(DEPTH * BLOCK),
            end.saturating_sub((DEPTH - 1) * BLOCK),
            end - 1,
            end,
            end,
            end + 317,
        ] {
            let eligible = history.iter().rposition(|r| r.end <= position);
            let expected = eligible
                .filter(|&index| history.len() - index <= DEPTH)
                .map(|index| history[index]);
            assert_eq!(display.present(position), expected);
        }
    }
}

#[test]
fn seek_and_shutdown_reject_late_work() {
    let mut display = Display::start(1);
    process(&mut [1.; BLOCK], 1, BLOCK, Some(&mut display));
    let stale = display.present(BLOCK).unwrap();
    display = Display::start(2);
    assert_eq!(display.present(BLOCK), None);
    display.publish(stale);
    assert_eq!(display.present(BLOCK), None);
    process(&mut [0.5; BLOCK], 2, BLOCK, Some(&mut display));
    let current = display.present(BLOCK).unwrap();
    assert_ne!(current.peak.to_bits(), stale.peak.to_bits());
    for _ in 0..DEPTH {
        display.publish(stale);
    }
    assert_eq!(display.present(BLOCK), Some(current));

    display = Display::default();
    display.publish(current);
    assert_eq!(display.present(BLOCK), None);
}
