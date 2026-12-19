//! Reopen arbitrary mix selections from caller-owned, in-memory DSP history.
//! Run with `cargo run -p chassis-dsp --example checkpoint_preview`.

use chassis_dsp::{dynamics::Compressor, eq::PeakingEq};
use std::ops::Range;

const INTERVAL: usize = 1024;
const RATE: f64 = 48_000.;

struct Source {
    start: usize,
    pcm: Vec<f64>,
}

#[derive(Clone)]
struct Path {
    eq: PeakingEq,
    compressor: Compressor,
}

impl Path {
    fn new(center: f64, gain: f64, release: f64) -> Self {
        Self {
            eq: PeakingEq::new(RATE, center, 1., gain).unwrap(),
            compressor: Compressor::new(RATE, -18., 4., 0., release).unwrap(),
        }
    }
}

#[derive(Clone)]
struct Checkpoint {
    // History includes frames strictly before `next`. At a common rate and
    // fixed placement the source cursor is derived, never stored separately.
    next: usize,
    paths: [Path; 2],
}

impl Checkpoint {
    fn initial() -> Self {
        Self {
            next: 0,
            paths: [Path::new(350., 4., 90.), Path::new(3500., -3., 230.)],
        }
    }

    fn render(&mut self, sources: &[Source; 2], output: &mut [f64]) {
        for sample in output {
            *sample = 0.;
            for (source, path) in sources.iter().zip(&mut self.paths) {
                // This caller trims each insert at the clip end.
                if let Some(&x) = self
                    .next
                    .checked_sub(source.start)
                    .and_then(|i| source.pcm.get(i))
                {
                    *sample += path.compressor.process_sample(path.eq.process_sample(x));
                }
            }
            self.next += 1;
        }
    }
}

fn export(sources: &[Source; 2]) -> (Vec<f64>, Vec<Checkpoint>) {
    let length = sources.iter().map(|s| s.start + s.pcm.len()).max().unwrap();
    let mut mix = vec![0.; length];
    let mut history = Vec::new();
    let mut state = Checkpoint::initial();
    for block in mix.chunks_mut(INTERVAL) {
        history.push(state.clone());
        state.render(sources, block);
    }
    (mix, history)
}

// `valid` is a sorted prefix from the same render, after caller invalidation.
fn preview(
    sources: &[Source; 2],
    valid: &[Checkpoint],
    range: Range<usize>,
    block: usize,
) -> (Vec<f64>, usize) {
    if range.is_empty() {
        return (Vec::new(), 0);
    }
    let count = valid.partition_point(|c| c.next <= range.start);
    let mut state = valid[..count]
        .last()
        .cloned()
        .unwrap_or_else(Checkpoint::initial);
    let replay = range.start - state.next;
    let mut scratch = [0.; 128];
    while state.next < range.start {
        let take = scratch.len().min(range.start - state.next);
        state.render(sources, &mut scratch[..take]);
    }
    let mut output = vec![0.; range.len()];
    for chunk in output.chunks_mut(block) {
        state.render(sources, chunk);
    }
    (output, replay)
}

fn verify() {
    let mut sources = [
        Source {
            start: 37,
            pcm: vec![0.03; 96_000],
        },
        Source {
            start: 1207,
            pcm: vec![-0.01; 90_000],
        },
    ];
    let boundary = 80 * INTERVAL;
    for (source, offset) in sources.iter_mut().zip([1, 41]) {
        source.pcm[boundary - offset - source.start] = 1.;
    }
    let (full, history) = export(&sources);

    // Independent reference: process entire clips in isolation, then place them.
    let mut reference = vec![0.; full.len()];
    for (source, mut path) in sources.iter().zip(Checkpoint::initial().paths) {
        let mut clip = source.pcm.clone();
        path.eq.process(&mut clip);
        path.compressor.process(&mut clip);
        for (out, x) in reference[source.start..].iter_mut().zip(clip) {
            *out += x;
        }
    }
    assert_eq!(full, reference);

    let late = boundary + 17..boundary + 717;
    for range in [
        late.clone(),
        0..0,
        0..38,
        1206..1209,
        boundary..boundary + 1,
        91_206..91_209,
        full.len() - 1..full.len(),
        late.clone(),
    ] {
        for block in [1, 97, 512] {
            let (audio, replay) = preview(&sources, &history, range.clone(), block);
            assert_eq!(audio, full[range.clone()]);
            assert_eq!(
                replay,
                if range.is_empty() {
                    0
                } else {
                    range.start % INTERVAL
                }
            );
        }
    }

    // An edit affects history *after* the changed input, not before it.
    let changed = boundary - 1;
    let first = &mut sources[0];
    first.pcm[changed - first.start] = 0.03;
    let (edited, _) = export(&sources);
    let (stale, _) = preview(&sources, &history, late.clone(), 97);
    assert_ne!(stale, edited[late.clone()]);
    let keep = history.partition_point(|c| c.next <= changed);
    let (repaired, work) = preview(&sources, &history[..keep], late.clone(), 97);
    assert_eq!(work, INTERVAL + 17);
    assert_eq!(repaired, edited[late.clone()]);
    let (fallback, work) = preview(&sources, &[], late.clone(), 97);
    assert_eq!(work, late.start);
    assert_eq!(fallback, repaired);
}

fn main() {
    verify();
    println!("Checkpoint previews and replay after an edit match the full mix.");
}

#[test]
fn previews_restore_independent_history_and_reject_stale_results() {
    verify();
}
