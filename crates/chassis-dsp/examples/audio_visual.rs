//! Audio-driven, headless 30000/1001 fps raster. No audio runtime or GPU.
//! Run: `cargo run -p chassis-dsp --features spectral --example audio_visual`
use chassis_dsp::spectral::{Analyzer, Spectrum};
use chassis_time::{Rounding, TimeBase};

const SIZE: usize = 1024;
const HOP: u64 = 512;

// A borrowed spectrum never crosses the boundary. Only a small, owned
// measurement survives the visitor. Superseded measurements can be dropped.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
struct Feature {
    center: u64,
    energy: f64,
}

fn measure(s: &Spectrum<'_>) -> Feature {
    Feature {
        center: s.timing().center(),
        energy: s.energies().skip(6).take(12).sum(),
    }
}

fn frontier(pts: i64) -> usize {
    let video = TimeBase::new(1001, 30_000).unwrap();
    let audio = TimeBase::new(1, 48_000).unwrap();
    usize::try_from(video.rescale(pts, audio, Rounding::Floor).unwrap()).unwrap()
}

// One column of a monochrome level display. No outstanding image references.
fn raster(feature: Option<Feature>) -> [bool; 16] {
    let height = feature.map_or(0., |f| f.energy.sqrt());
    std::array::from_fn(|i| height > f64::from(u32::try_from(i).unwrap()))
}

fn present(input: &[f64], requests: &[i64], chunk: usize) -> Vec<Option<Feature>> {
    let mut analysis = Analyzer::new(SIZE).unwrap();
    let mut latest = None;
    let mut consumed = 0;
    let mut output = Vec::new();
    for &pts in requests {
        let end = frontier(pts).min(input.len());
        // Advance all intervening audio, even if presentation skipped frames.
        for block in input[consumed..end].chunks(chunk) {
            analysis.push(block, |s| {
                assert!(s.timing().input().end <= end as u64);
                latest = Some(measure(&s));
            });
        }
        consumed = end;
        output.push(latest);
    }
    // Live policy: no speculative end padding. An offline renderer may instead
    // finish and use lookahead, but that is a different selection rule.
    output
}

fn verify() -> Vec<[bool; 16]> {
    let samples: Vec<_> = (0..48_000)
        .map(|i| {
            let t = f64::from(i) / 48_000.;
            t * (std::f64::consts::TAU * 468.75 * t).sin()
        })
        .collect();
    let requests: Vec<_> = (0..30).collect();
    let full = present(&samples, &requests, 97);
    assert!(full[0].is_none());
    // Independent offline selection by sample support, not callback count.
    let mut history = Vec::new();
    let mut plan = Analyzer::new(SIZE).unwrap();
    plan.push(&samples, |s| history.push(measure(&s)));
    for (&pts, &actual) in requests.iter().zip(&full) {
        let available = frontier(pts) as u64;
        let expected = history.iter().rev().find(|f| f.center + HOP <= available);
        assert_eq!(actual.as_ref(), expected);
    }
    // Selecting by center alone illegally uses future audio.
    assert_ne!(
        full[1].unwrap(),
        *history
            .iter()
            .rev()
            .find(|f| f.center <= frontier(1) as u64)
            .unwrap()
    );
    let sparse = [0, 2, 2, 9, 23, 29];
    for chunk in [1, 257, 8192] {
        let shown = present(&samples, &sparse, chunk);
        for (&pts, frame) in sparse.iter().zip(shown) {
            assert_eq!(frame, full[usize::try_from(pts).unwrap()]);
        }
    }
    let pixels: Vec<_> = full.into_iter().map(raster).collect();
    assert_ne!(pixels.first(), pixels.last());
    pixels
}

fn main() {
    let columns = verify();
    for row in (0..16).rev() {
        println!(
            "{}",
            columns
                .iter()
                .map(|c| if c[row] { '#' } else { ' ' })
                .collect::<String>()
        );
    }
}

#[test]
fn skipped_presentations_do_not_skip_audio_or_read_ahead() {
    verify();
}
