//! Matched headless comparison. Run the release example with `--measure`.
use super::{
    Gain, MAX, compressor, prepare,
    steps::{CAPACITY, Step, take_before},
};
use chassis_dsp::dynamics::Compressor;
use chassis_runtime::{automation::ParameterEventValue, process::ProcessMode::Realtime};
use std::{hint::black_box, time::Instant};

const FRAMES: usize = 65_536;
const ROUNDS: usize = 12;
type Audio = [Vec<f64>; 2];
type Point = (usize, Step);

#[derive(Clone, Copy, Debug)]
enum Load {
    Empty,
    Sparse,
    Full,
}

struct Case {
    block: usize,
    load: Load,
    edits: Vec<Point>,
    dry: Audio,
    expected: Audio,
}

// Direct caller: stage the scalar state and both output lanes before publishing.
struct Direct {
    detector: Compressor,
    gain: f64,
    scratch: [[f64; MAX]; 2],
}

impl Direct {
    fn new() -> Self {
        Self {
            detector: compressor(),
            gain: 1.,
            scratch: [[0.; MAX]; 2],
        }
    }

    fn process(&mut self, start: usize, mut edits: &[Point], left: &mut [f64], right: &mut [f64]) {
        let n = left.len();
        assert!(n > 0 && n <= MAX && n == right.len() && edits.len() <= CAPACITY);
        let mut detector = self.detector.clone();
        let mut gain = self.gain;
        let [l, r] = &mut self.scratch;
        for i in 0..n {
            while let Some(&(frame, step)) = edits.first() {
                if frame != start + i {
                    break;
                }
                match step {
                    Step::Threshold(db) => detector.set_threshold_db(db).unwrap(),
                    Step::Gain(value) => {
                        assert!((0.0..=1.0).contains(&value));
                        gain = value;
                    }
                }
                edits = &edits[1..];
            }
            [l[i], r[i]] = detector
                .process_stereo([left[i], right[i]])
                .map(|v| v * gain);
        }
        assert!(edits.is_empty());
        self.detector = detector;
        self.gain = gain;
        left.copy_from_slice(&l[..n]);
        right.copy_from_slice(&r[..n]);
    }
}

impl Case {
    fn new(block: usize, load: Load) -> Self {
        let mut edits = Vec::new();
        for start in (0..FRAMES).step_by(block) {
            let count = match load {
                Load::Empty => 0,
                Load::Sparse => usize::from(start % 256 == 0),
                Load::Full => CAPACITY,
            };
            for j in 0..count {
                let step = match edits.len() % 4 {
                    0 => Step::Threshold(-32.),
                    1 => Step::Gain(0.375),
                    2 => Step::Threshold(-14.),
                    _ => Step::Gain(0.875),
                };
                let offset = if count == 1 {
                    4
                } else {
                    j * (block - 1) / (count - 1)
                };
                edits.push((start + offset, step));
            }
        }
        let mut seed = 7_u32;
        let dry = std::array::from_fn(|_| {
            (0..FRAMES)
                .map(|i| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let scale = if i % 512 < 384 { 1. } else { 0.01 };
                    (f64::from(seed) / f64::from(u32::MAX) * 2. - 1.) * scale
                })
                .collect()
        });
        Self {
            block,
            load,
            edits,
            dry,
            expected: [vec![], vec![]],
        }
    }

    fn preflight(&mut self) {
        let mut direct = Direct::new();
        let mut path = prepare(Gain);
        let mut pending = self.edits.as_slice();
        let [mut left, mut right] = self.dry.clone();
        for start in (0..FRAMES).step_by(self.block) {
            let end = start + self.block;
            let edits = take_before(&mut pending, end);
            let l = &mut left[start..end];
            let r = &mut right[start..end];
            let mut a = [0.; MAX];
            let mut b = [0.; MAX];
            a[..self.block].copy_from_slice(l);
            b[..self.block].copy_from_slice(r);
            direct.process(start, edits, &mut a[..self.block], &mut b[..self.block]);
            path.routed(Realtime, start, edits, l, r).unwrap();
            for i in 0..self.block {
                assert_eq!(
                    [l[i], r[i]].map(f64::to_bits),
                    [a[i], b[i]].map(f64::to_bits)
                );
            }
            assert_eq!(
                path.stage.parameters().get_event_value(path.gain_index),
                Some(ParameterEventValue::Float(direct.gain))
            );
            let mut actual = path.compressor.clone();
            let mut expected = direct.detector.clone();
            // Quiet continuation exposes history. A fresh peak after reset
            // distinguishes held thresholds even when release masks a change.
            assert_eq!(
                actual.process_sample(0.001).to_bits(),
                expected.process_sample(0.001).to_bits()
            );
            actual.reset();
            expected.reset();
            assert_eq!(
                actual.process_sample(1.).to_bits(),
                expected.process_sample(1.).to_bits()
            );
        }
        assert!(pending.is_empty());
        path.stage.deactivate().unwrap();
        self.expected = [left, right];
    }

    fn pass<const CLOCK: bool>(
        &self,
        stats: &mut Stats,
        mut process: impl FnMut(usize, &[Point], &mut [f64], &mut [f64]),
    ) {
        let [mut left, mut right] = self.dry.clone();
        let mut pending = black_box(self.edits.as_slice());
        let begin = Instant::now();
        for (i, (l, r)) in left
            .chunks_exact_mut(self.block)
            .zip(right.chunks_exact_mut(self.block))
            .enumerate()
        {
            let start = i * self.block;
            let edits = take_before(&mut pending, start + self.block);
            let clock = CLOCK.then(Instant::now);
            process(start, black_box(edits), black_box(l), black_box(r));
            if let Some(t) = clock {
                stats.calls.push(t.elapsed().as_nanos());
            }
        }
        if !CLOCK {
            stats.batches.push(begin.elapsed().as_nanos());
        }
        for (actual, expected) in [left, right].iter().zip(&self.expected) {
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
        }
    }

    fn measure<const CLOCK: bool>(&self, routed: bool, stats: &mut Stats) {
        if routed {
            let mut path = prepare(Gain);
            self.pass::<CLOCK>(stats, |start, edits, l, r| {
                path.routed(Realtime, start, edits, l, r).unwrap();
            });
            black_box(&path);
            path.stage.deactivate().unwrap();
        } else {
            let mut direct = Direct::new();
            self.pass::<CLOCK>(stats, |start, edits, l, r| {
                direct.process(start, edits, l, r);
            });
            black_box(&direct);
        }
    }
}

#[derive(Default)]
struct Stats {
    batches: Vec<u128>,
    calls: Vec<u128>,
}

fn summary(ns: &mut [u128]) -> [u128; 4] {
    ns.sort_unstable();
    [
        ns[0],
        ns[ns.len() / 2 - 1].midpoint(ns[ns.len() / 2]),
        ns[(99 * ns.len()).div_ceil(100) - 1],
        ns[ns.len() - 1],
    ]
}

fn verified() -> Vec<Case> {
    let mut cases = Vec::new();
    for block in [8, 32, MAX] {
        for load in [Load::Empty, Load::Sparse, Load::Full] {
            let mut case = Case::new(block, load);
            case.preflight();
            cases.push(case);
        }
    }
    cases
}

#[test]
fn mixed_preflights() {
    assert_eq!(verified().len(), 9);
}

pub(super) fn run() {
    let cases = verified();
    println!(
        "{} preflights passed; frames={FRAMES} rounds={ROUNDS}",
        cases.len()
    );
    let mut clock: Vec<_> = (0..10_000)
        .map(|_| Instant::now().elapsed().as_nanos())
        .collect();
    println!("clock min/median/p99/max ns {:?}", summary(&mut clock));
    println!(
        "block load routed batch_min_ns batch_median_ns batch_max_ns call_median_ns call_p99_ns call_max_ns"
    );
    for case in cases {
        let mut stats = [Stats::default(), Stats::default()];
        for s in &mut stats {
            s.calls.reserve(ROUNDS * FRAMES / case.block);
        }
        for round in 0..ROUNDS {
            for i in [round % 2, 1 - round % 2] {
                case.measure::<false>(i == 1, &mut stats[i]);
            }
            for i in [1 - round % 2, round % 2] {
                case.measure::<true>(i == 1, &mut stats[i]);
            }
        }
        for (i, mut s) in stats.into_iter().enumerate() {
            let [min, median, _, max] = summary(&mut s.batches);
            let [_, call, p99, worst] = summary(&mut s.calls);
            println!(
                "{} {:?} {i} {min} {median} {max} {call} {p99} {worst}",
                case.block, case.load
            );
        }
    }
}
