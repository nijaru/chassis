//! Compare planar-to-planar chains. All layout conversion belongs inside timing.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{dynamics::Compressor, eq::PeakingEq};
use std::{hint::black_box, time::Instant};

const FRAMES: usize = 65_536;
const BLOCKS: [usize; 4] = [32, 128, 512, 2048];
type Frame = [f64; 2];

#[derive(Clone)]
struct Chain {
    left: PeakingEq,
    right: PeakingEq,
    link: Compressor,
}

impl Chain {
    fn new() -> Self {
        Self {
            left: PeakingEq::new(48_000., 1000., 0.7, 6.).unwrap(),
            right: PeakingEq::new(48_000., 1000., 0.7, 6.).unwrap(),
            link: Compressor::new(48_000., -18., 4., 5., 100.).unwrap(),
        }
    }

    fn frame(&mut self, [l, r]: Frame) -> Frame {
        self.link
            .process_stereo([self.left.process_sample(l), self.right.process_sample(r)])
    }

    // Probe detector gain separately from the two filter histories.
    fn probe(&self) -> [u64; 6] {
        let mut copy = self.clone();
        let [a, b] = copy.link.process_stereo([0.03125, -0.0625]);
        [
            a,
            b,
            copy.left.process_sample(0.),
            copy.right.process_sample(0.),
            copy.left.process_sample(0.),
            copy.right.process_sample(0.),
        ]
        .map(f64::to_bits)
    }
}

enum Path {
    Direct,
    Packed(Vec<Frame>),
    Fused,
}

impl Path {
    fn process(
        &mut self,
        chain: &mut Chain,
        left: &mut [f64],
        right: &mut [f64],
    ) -> Result<(), ()> {
        if left.len() != right.len() {
            return Err(());
        }
        let packed = match self {
            Self::Fused => {
                for (l, r) in left.iter_mut().zip(right) {
                    [*l, *r] = chain.frame([*l, *r]);
                }
                return Ok(());
            }
            Self::Packed(storage) => Some(storage.get_mut(..left.len()).ok_or(())?),
            Self::Direct => None,
        };
        chain.left.process(left);
        chain.right.process(right);
        if let Some(frames) = packed {
            for (frame, (&l, &r)) in frames.iter_mut().zip(left.iter().zip(right.iter())) {
                *frame = [l, r];
            }
            chain.link.process_stereo_block(frames);
            for (&frame, (l, r)) in frames.iter().zip(left.iter_mut().zip(right)) {
                [*l, *r] = frame;
            }
        } else {
            for (l, r) in left.iter_mut().zip(right) {
                [*l, *r] = chain.link.process_stereo([*l, *r]);
            }
        }
        Ok(())
    }
}

fn verify(path: &mut Path, block: usize, dry: &[Vec<f64>; 2]) {
    let [mut left, mut right] = dry.clone();
    let mut actual = Chain::new();
    let mut reference = actual.clone();
    let guard = heap::HeapProbe::start();
    // Misalign transients and block edges, and leave a short last call.
    let mut start = 0;
    while start < FRAMES {
        let end = if start == 0 {
            13
        } else {
            (start + block).min(FRAMES)
        };
        path.process(&mut actual, &mut left[start..end], &mut right[start..end])
            .unwrap();
        for i in start..end {
            let expected = reference.frame([dry[0][i], dry[1][i]]);
            assert!(expected.iter().all(|x| x.is_finite()));
            assert_eq!(
                [left[i], right[i]].map(f64::to_bits),
                expected.map(f64::to_bits)
            );
        }
        path.process(&mut actual, &mut [], &mut []).unwrap();
        let mut a = [0.75, 0.25];
        let mut b = [-0.5];
        assert!(path.process(&mut actual, &mut a, &mut b).is_err());
        assert!(path.process(&mut actual, &mut b, &mut a).is_err());
        assert_eq!(a.map(f64::to_bits), [0.75_f64, 0.25].map(f64::to_bits));
        assert_eq!(b[0].to_bits(), (-0.5_f64).to_bits());
        assert_eq!(actual.probe(), reference.probe());
        start = end;
    }
    guard.assert_empty();
}

fn main() {
    let verify_only = std::env::args().any(|arg| arg == "--verify-only");
    let mut seed = 0x1234_5678_u32;
    let mut noise = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        f64::from(seed) / f64::from(u32::MAX) - 0.5
    };
    let mut dry = [vec![0.; FRAMES], vec![0.; FRAMES]];
    let mut reference = Chain::new();
    let mut expected = Vec::with_capacity(FRAMES);
    for i in 0..FRAMES {
        // Alternating dominant channels, low bed and a final release into silence.
        if i < FRAMES - 8192 {
            for (lane, samples) in dry.iter_mut().enumerate() {
                let burst = i % 997 < 96 && i / 997 % 2 == lane;
                samples[i] = noise() * if burst { 2. } else { 0.0625 };
            }
        }
        expected.push(reference.frame([dry[0][i], dry[1][i]]).map(f64::to_bits));
    }
    let mut work = dry.clone();
    for block in BLOCKS {
        let mut paths = [
            Path::Direct,
            Path::Packed(vec![[0.; 2]; block]),
            Path::Fused,
        ];
        for path in &mut paths {
            verify(path, block, &dry);
        }
        println!(
            "block={block} packed_bytes={} three preflights passed",
            block * size_of::<Frame>()
        );
        if verify_only {
            continue;
        }
        // Each path runs first, second and last equally often.
        let mut times = [[0_u128; 12]; 3];
        for round in 0..12 {
            for index in [
                [0, 1, 2],
                [2, 1, 0],
                [1, 2, 0],
                [0, 2, 1],
                [2, 0, 1],
                [1, 0, 2],
            ][round % 6]
            {
                let path = &mut paths[index];
                let mut chain = black_box(Chain::new());
                let [left, right] = &mut work;
                left.copy_from_slice(&dry[0]);
                right.copy_from_slice(&dry[1]);
                let start = Instant::now();
                for (l, r) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
                    path.process(&mut chain, black_box(l), black_box(r))
                        .unwrap();
                }
                times[index][round] = start.elapsed().as_nanos();
                assert_eq!(chain.probe(), reference.probe());
                for (i, &frame) in expected.iter().enumerate() {
                    assert_eq!([left[i], right[i]].map(f64::to_bits), frame);
                }
            }
        }
        for (name, samples) in ["direct", "packed", "fused"].into_iter().zip(times) {
            println!("{block} {name} batch_ns {samples:?}");
        }
    }
}
