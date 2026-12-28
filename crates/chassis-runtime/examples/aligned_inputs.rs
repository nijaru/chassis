//! Mix two placed stereo clips, then replay the final two frames from saved state.
//! Run the regression cases separately with `cargo test -p chassis-runtime --example aligned_inputs`.
#[cfg(test)]
#[path = "../../test-support/heap.rs"]
mod heap;
#[path = "support/source_tails.rs"]
mod source_tails;
#[path = "support/stereo.rs"]
mod stereo;
#[cfg(test)]
#[path = "support/aligned_stream.rs"]
mod streaming;

use chassis_dsp::dynamics::Compressor;
use source_tails::{
    A, A_AUDIO, B, B_AUDIO, Checkpoint, Completion, Failure, GainSteps, Replay, Scope, render_from,
    seek_with,
};
use std::io::Cursor;

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Failure> {
    // Raw stereo f64 PCM, little endian. A starts at frame 1 and B at 3.
    let pcm_a = A_AUDIO.map(|frame| frame.map(f64::to_le_bytes));
    let pcm_b = B_AUDIO.map(|frame| frame.map(f64::to_le_bytes));
    let mut a = Cursor::new(pcm_a.as_flattened().as_flattened());
    let mut b = Cursor::new(pcm_b.as_flattened().as_flattened());
    let mut first = A;
    first.gain = GainSteps::prepare(&[(1, 0.5), (5, 0.25)])?;

    // Capture the linked compressor immediately before frame 4. Downstream
    // gain, delay and compensation still receive the original blocks.
    let frame_bytes = size_of::<[f64; 2]>();
    let mut mix = Vec::with_capacity(13 * frame_bytes);
    let full = render_from(
        Replay::Capture {
            initial: fresh(),
            next: 4,
        },
        [(&first, &mut a), (&B, &mut b)],
        &mut mix,
        &[8, 2],
        0..13,
        Scope::Project { tail_limit: 6 },
        || false,
    )?;
    println!("Export: {} stereo frames, {} bytes", full.frames, mix.len());
    for (side, reading) in ["Left", "Right"].into_iter().zip(full.channels) {
        println!(
            "{side}: peak {:.6}, RMS {:.6}, estimated true peak {:.6}",
            reading.peak, reading.rms, reading.true_peak
        );
    }

    // The seven-frame echo at 11 needs input 4. Reposition the same readers
    // and rebuild the delays from that point, not from the selection start.
    let range = 11..13;
    let mut preview = Vec::with_capacity(range.len() * frame_bytes);
    let selection = seek_with(
        |earliest| resume(full.checkpoint.as_ref(), earliest),
        [(&first, &mut a), (&B, &mut b)],
        &mut preview,
        &[3, 3],
        range.clone(),
        || false,
    )?;
    assert_eq!(
        preview,
        mix[range.start * frame_bytes..range.end * frame_bytes]
    );
    let Completion::Selection { consumed, drained } = selection.completion else {
        unreachable!("requested a selection")
    };
    assert_eq!((consumed, drained), (6, 6));
    println!("Frames {range:?} match the export: {consumed} input frames, {drained} drain frames.");
    Ok(())
}

fn fresh() -> Compressor {
    Compressor::new(48_000., 0., 2., 0., 10.).unwrap()
}

// A later checkpoint would skip required echo input. Fall back to frame zero.
fn resume(saved: Option<&Checkpoint>, earliest: usize) -> Replay {
    Replay::Compressed(
        saved
            .filter(|point| point.next <= earliest)
            .cloned()
            .unwrap_or_else(|| Checkpoint {
                next: 0,
                state: fresh(),
            }),
    )
}

#[test]
fn walkthrough_matches_full_export() {
    run().unwrap();
}
