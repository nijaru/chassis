//! Bounded offline I/O fixtures. Each 16-frame period leaves room for both echoes.

use super::{A, A_AUDIO, B, B_AUDIO, Clip, Completion, EXPECTED, Failure, Scope, Summary, export};
use chassis_dsp::meter::{estimated_true_peak, sample_peak};
use std::{
    io::{self, Read, Write},
    ops::Range,
};

const PERIOD: usize = 16;
const FRAME: usize = 16; // Two little-endian f64 samples.

struct Fragments {
    period: [[[u8; 8]; 2]; PERIOD],
    position: usize,
    chunk: usize,
    end: usize,
    error: Option<io::ErrorKind>,
}

impl Fragments {
    fn new(samples: &[[f64; 2]], chunk: usize, frames: usize) -> Self {
        let mut period = [[[0; 8]; 2]; PERIOD];
        for (dst, frame) in period.iter_mut().zip(samples) {
            *dst = frame.map(f64::to_le_bytes);
        }
        Self {
            period,
            position: 0,
            chunk,
            end: frames * FRAME,
            error: None,
        }
    }
}

impl Read for Fragments {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if self.position == self.end {
            return self.error.map_or(Ok(0), |kind| Err(kind.into()));
        }
        let bytes = self.period.as_flattened().as_flattened();
        let src = &bytes[self.position % bytes.len()..];
        let n = dst
            .len()
            .min(self.chunk)
            .min(self.end - self.position)
            .min(src.len());
        dst[..n].copy_from_slice(&src[..n]);
        self.position += n;
        Ok(n)
    }
}

pub(super) fn fixture(
    sink: &mut impl Write,
    partitions: &[u32],
    selection: Range<usize>,
    scope: Scope,
    cancel: impl FnMut() -> bool,
) -> Result<Summary, Failure> {
    let mut a = Fragments::new(&A_AUDIO, 3, A.frames);
    let mut b = Fragments::new(&B_AUDIO, 11, B.frames);
    let result = export(
        [(&A, &mut a), (&B, &mut b)],
        sink,
        partitions,
        selection,
        scope,
        cancel,
    );
    if let Ok(summary) = &result {
        let consumed = match summary.completion {
            Completion::Project(report) => report.consumed,
            Completion::Selection { consumed, .. } => consumed,
        };
        for (clip, input) in [(&A, a), (&B, b)] {
            let count = (clip.start..clip.end())
                .take_while(|&i| i < consumed)
                .count();
            assert_eq!(input.position, count * FRAME);
        }
    }
    result
}

fn reject_incomplete_input(expected: &[u8]) {
    for error in [None, Some(io::ErrorKind::InvalidData)] {
        let mut a = Fragments::new(&A_AUDIO, 1, A.frames);
        let mut b = Fragments::new(&B_AUDIO, 7, B.frames);
        b.end -= 3;
        b.error = error;
        let mut bytes = [0xff; 13 * FRAME];
        let mut sink = bytes.as_mut_slice();
        let Err(Failure::Input(reason)) = export(
            [(&A, &mut a), (&B, &mut b)],
            &mut sink,
            &[5, 5],
            0..13,
            Scope::Project { tail_limit: 32 },
            || false,
        ) else {
            panic!("expected input failure")
        };
        assert_eq!(reason.kind(), error.unwrap_or(io::ErrorKind::UnexpectedEof));
        // A has advanced through the failed block. Only the first block reached the sink.
        assert_eq!((a.position, b.position), (a.end, b.end));
        assert_eq!(sink.len(), 11 * FRAME);
        assert_eq!(&bytes[..2 * FRAME], &expected[..2 * FRAME]);
    }
}

fn check_read_boundary(expected: &[u8]) {
    // A requested end of 2 needs five input frames, including two from B.
    // An eight-frame request must not pull even one byte from B's third frame.
    for (scope, end) in [
        (Scope::Selection, 2),
        (Scope::Selection, 3),
        (Scope::Project { tail_limit: 6 }, 2),
    ] {
        let mut a = Fragments::new(&A_AUDIO, 3, A.frames);
        let mut b = Fragments::new(&B_AUDIO, 11, 2);
        b.error = Some(io::ErrorKind::InvalidData);
        let mut bytes = [0xff; FRAME];
        let result = export(
            [(&A, &mut a), (&B, &mut b)],
            &mut bytes.as_mut_slice(),
            &[8],
            1..end,
            scope,
            || false,
        );
        assert_eq!(b.position, 2 * FRAME);
        if matches!(scope, Scope::Selection) && end == 2 {
            assert_eq!(
                result.unwrap().completion,
                Completion::Selection {
                    consumed: 5,
                    drained: 0
                }
            );
            assert_eq!(a.position, 4 * FRAME);
            assert_eq!(bytes, expected[FRAME..2 * FRAME]);
        } else {
            let Err(Failure::Input(error)) = result else {
                panic!("expected a read failure")
            };
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(bytes, [0xff; FRAME]);
        }
    }
}

fn cancel_before_second_clip() {
    let mut a = Fragments::new(&A_AUDIO, 3, A.frames);
    let mut b = Fragments::new(&B_AUDIO, 11, B.frames);
    let mut calls = 0;
    let result = export(
        [(&A, &mut a), (&B, &mut b)],
        &mut io::sink(),
        &[0, 1, 2],
        0..13,
        Scope::Project { tail_limit: 32 },
        || {
            calls += 1;
            calls == 4
        },
    );
    let Err(Failure::Incomplete(report)) = result else {
        panic!("expected input cancellation");
    };
    assert_eq!(report.status, super::RenderStatus::Cancelled);
    assert_eq!((report.consumed, report.written), (3, 0));
    assert_eq!((a.position, b.position), (2 * FRAME, 0));
}

struct CheckBytes<'a> {
    expected: &'a [u8],
    position: usize,
}

impl Write for CheckBytes<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        for &byte in bytes {
            let offset = self.position % (PERIOD * FRAME);
            assert_eq!(byte, self.expected.get(offset).copied().unwrap_or(0));
            self.position += 1;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn verify(expected: &[u8]) {
    const REPEATS: usize = 4096;
    reject_incomplete_input(expected);
    cancel_before_second_clip();
    check_read_boundary(expected);
    let extra = (REPEATS - 1) * PERIOD;
    let first = Clip {
        frames: A.frames + extra,
        ..A
    };
    let second = Clip {
        frames: B.frames + extra,
        ..B
    };
    let mut a = Fragments::new(&A_AUDIO, 17, first.frames);
    let mut b = Fragments::new(&B_AUDIO, 29, second.frames);
    let mut sink = CheckBytes {
        expected,
        position: 0,
    };
    let summary = export(
        [(&first, &mut a), (&second, &mut b)],
        &mut sink,
        &[0, 5, 3, 7],
        0..usize::MAX,
        Scope::Project { tail_limit: 6 },
        || false,
    )
    .unwrap();
    assert_eq!((a.position, b.position), (a.end, b.end));
    let Completion::Project(report) = summary.completion else {
        panic!("expected full export")
    };
    assert_eq!(report.consumed, extra + 10);
    assert_eq!(report.drained, 6);
    assert_eq!(report.written, extra + 13);
    assert_eq!(summary.frames, extra + 13);
    assert_eq!(sink.position, summary.frames * FRAME);

    for (channel, period) in summary.channels.iter().zip(EXPECTED) {
        let energy: f64 = period.iter().map(|x| x * x).sum();
        let mean = energy * f64::from(u32::try_from(REPEATS).unwrap())
            / f64::from(u32::try_from(summary.frames).unwrap());
        assert!((channel.rms - mean.sqrt()).abs() < 1e-12);
        assert_eq!(channel.peak.to_bits(), sample_peak(&period).to_bits());
        // Six periods cover both zero-extended edges and every interior 64-tap window.
        let mut short = [0.; 5 * PERIOD + 13];
        for part in short.chunks_mut(PERIOD) {
            part[..period.len()].copy_from_slice(&period);
        }
        assert_eq!(
            channel.true_peak.to_bits(),
            estimated_true_peak(&short).to_bits()
        );
    }
    println!(
        "Checked {} stereo frames with fixed input and output storage.",
        summary.frames
    );
}
