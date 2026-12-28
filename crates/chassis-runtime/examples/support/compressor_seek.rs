//! Rebuild downstream echoes from an earlier linked compressor checkpoint.

use super::super::{GainSteps, MAX, Replay, compress, render_from, seek_with};
use super::{
    A, B_AUDIO, Clip, Completion, FRAME, Fragments, PERIOD, Scope, Summary, automated_clips,
};
use chassis_dsp::dynamics::Compressor;

fn fresh() -> Compressor {
    Compressor::new(48_000., 0., 2., 0., 10.).unwrap()
}

#[derive(Clone)]
struct Checkpoint {
    next: usize,
    state: Compressor,
}

impl Checkpoint {
    // Cold pass through A alone. The gain and both delay paths are downstream.
    fn capture(clip: &Clip, reader: &mut Fragments, next: usize) -> std::io::Result<Self> {
        let mut state = fresh();
        for start in (0..next).step_by(MAX) {
            let end = (start + MAX).min(next);
            let mut input = clip.input(reader, start..end)?;
            compress(&mut state, &mut input, end - start);
        }
        Ok(Self { next, state })
    }
}

fn resume(saved: Option<&Checkpoint>, earliest: usize) -> Replay {
    match saved.filter(|point| point.next <= earliest) {
        Some(point) => Replay {
            origin: point.next,
            compressor: Some(point.state.clone()),
        },
        None => Replay {
            origin: 0,
            compressor: Some(fresh()),
        },
    }
}

struct Project {
    first: Clip,
    second: Clip,
    audio: [[f64; 2]; PERIOD],
    saved: Option<Checkpoint>,
}

type Output = [u8; 2 * FRAME];

impl Project {
    fn readers(&self) -> (Fragments, Fragments) {
        (
            Fragments::new(&self.audio, 3, self.first.frames),
            Fragments::new(&B_AUDIO, 11, self.second.frames),
        )
    }

    fn edit(&mut self, frame: usize, value: [f64; 2]) {
        self.audio[frame - self.first.start] = value;
        // The checkpoint includes only frames strictly before next.
        self.saved.take_if(|point| frame < point.next);
    }

    fn reference(&self) -> (Output, Summary) {
        let (mut a, mut b) = self.readers();
        let mut bytes = [0; 2 * FRAME];
        let end = self.second.end();
        let summary = render_from(
            resume(None, 0),
            [(&self.first, &mut a), (&self.second, &mut b)],
            &mut bytes.as_mut_slice(),
            &[5, 0, 3],
            end + 1..end + 3,
            Scope::Project { tail_limit: 6 },
            || false,
        )
        .unwrap();
        let Completion::Project(report) = summary.completion else {
            panic!("expected full export")
        };
        assert_eq!((report.consumed, report.drained), (end, 6));
        assert_eq!((a.read_bytes, b.read_bytes), (a.end, b.end));
        (bytes, summary)
    }

    fn seek(
        &self,
        saved: Option<&Checkpoint>,
        origin: usize,
        schedule: &[u32],
    ) -> (Output, Summary) {
        let (mut a, mut b) = self.readers();
        let mut bytes = [0; 2 * FRAME];
        let end = self.second.end();
        let summary = seek_with(
            |earliest| resume(saved, earliest),
            [(&self.first, &mut a), (&self.second, &mut b)],
            &mut bytes.as_mut_slice(),
            schedule,
            end + 1..end + 3,
            || false,
        )
        .unwrap();
        assert_eq!(
            summary.completion,
            Completion::Selection {
                consumed: end - origin,
                drained: 6
            }
        );
        for (reader, clip) in [(a, &self.first), (b, &self.second)] {
            assert_eq!(
                reader.read_bytes,
                (clip.end() - origin.max(clip.start)) * FRAME
            );
        }
        (bytes, summary)
    }

    fn compare(&self, origin: usize, reference: &(Output, Summary)) {
        for schedule in [&[0, 8, 8][..], &[1; 20], &[2, 0, 3, 5]] {
            let (bytes, summary) = self.seek(self.saved.as_ref(), origin, schedule);
            assert_eq!(bytes, reference.0);
            assert_eq!(summary.channels, reference.1.channels);
            assert_eq!(summary.frames, 2);
        }
    }
}

pub(super) fn verify(extra: usize) {
    let (_, second) = automated_clips(extra);
    let mut project = Project {
        first: Clip {
            start: extra - 10,
            frames: PERIOD,
            gain: GainSteps::prepare(&[(1, 0.5), (extra + 5, 0.25)]).unwrap(),
            ..A
        },
        second,
        audio: [[0.; 2]; PERIOD],
        saved: None,
    };
    // A left transient reduces a later right sample via the linked detector.
    let transient = project.first.start;
    project.edit(transient, [10., 0.]);
    project.edit(extra + 4, [0., 1.]);
    project.edit(extra + 5, [1., 1.]);
    let reference = project.reference();
    let right = f64::from_le_bytes(reference.0[8..16].try_into().unwrap());
    // 10 dB initial reduction, 14 release steps, half gain and a half-level echo.
    let reduction = 10. * (-14.0_f64 / 480.).exp();
    assert!((right - 0.25 * 10.0_f64.powf(-reduction / 20.)).abs() < 1e-14);

    let earliest = extra + 4;
    let cold = Checkpoint {
        next: earliest,
        state: fresh(),
    };
    let (wrong, _) = project.seek(Some(&cold), earliest, &[]);
    assert_eq!(wrong[8..16], 0.25_f64.to_le_bytes());
    assert_ne!(wrong, reference.0);

    let earlier = extra - 3;
    let (mut truncated, _) = project.readers();
    truncated.end = (earlier - transient) * FRAME - 1;
    assert!(matches!(
        Checkpoint::capture(&project.first, &mut truncated, earlier),
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof
    ));
    for next in [earliest + 1, earliest, earlier] {
        let (mut a, _) = project.readers();
        project.saved = Some(Checkpoint::capture(&project.first, &mut a, next).unwrap());
        assert_eq!(a.read_bytes, (next - transient) * FRAME);
        project.compare(if next > earliest { 0 } else { next }, &reference);
    }
    // Editing the next input leaves the checkpoint valid. Editing its prefix does not.
    project.edit(earlier, [20., 0.]);
    let boundary = project.reference();
    assert_ne!(boundary.0, reference.0);
    project.compare(earlier, &boundary);
    project.edit(earlier, [0., 0.]);
    let stale = project.saved.clone();
    project.edit(transient, [1., 0.]);
    assert!(project.saved.is_none());
    let edited = project.reference();
    assert_ne!(project.seek(stale.as_ref(), earlier, &[]).0, edited.0);
    project.compare(0, &edited);
    println!(
        "Linked release: right echo {right:.6} vs 0.25 cold; one checkpoint {} bytes.",
        size_of::<Checkpoint>()
    );
}
