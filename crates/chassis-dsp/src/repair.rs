//! Local interpolation of caller-identified gaps in mono PCM.

use core::{fmt, ops::Range};

/// Longest missing span accepted by [`interpolate_cubic`], in samples.
pub const MAX_CUBIC_GAP: usize = 4;

/// Why a gap was left untouched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapError {
    /// Empty, reversed, out of bounds, or longer than [`MAX_CUBIC_GAP`].
    InvalidRange,
    /// Fewer than two known samples on either side.
    MissingContext,
    /// A required neighbor is not finite.
    NonFiniteContext,
    /// Interpolation exceeded the finite arithmetic range.
    Overflow,
}

impl fmt::Display for GapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidRange => "expected an in-bounds gap of one to four samples",
            Self::MissingContext => "cubic interpolation requires two samples on each side",
            Self::NonFiniteContext => "gap neighbors must be finite",
            Self::Overflow => "cubic interpolation overflowed",
        })
    }
}

impl core::error::Error for GapError {}

/// Replace a short mono gap with the cubic through the two nearest samples on
/// each side. The half-open gap is never read. No other samples are changed.
///
/// Use on locally smooth signals with headroom. The result can overshoot and
/// is not clipped. This cannot infer a transient hidden entirely in the gap.
///
/// # Errors
/// Returns [`GapError`] without modifying any samples if the gap or its
/// neighbors are invalid or a computed sample is not finite.
///
/// ```
/// use chassis_dsp::repair::interpolate_cubic;
/// let mut pcm = [0., 0.25, f64::NAN, 0.75, 1.];
/// interpolate_cubic(&mut pcm, 2..3)?;
/// assert_eq!(pcm[2], 0.5);
/// # Ok::<(), chassis_dsp::repair::GapError>(())
/// ```
pub fn interpolate_cubic(pcm: &mut [f64], gap: Range<usize>) -> Result<(), GapError> {
    if gap.end > pcm.len() || !(1..=MAX_CUBIC_GAP).contains(&gap.len()) {
        return Err(GapError::InvalidRange);
    }
    if gap.start < 2 || pcm.len() - gap.end < 2 {
        return Err(GapError::MissingContext);
    }
    let neighbors = [
        pcm[gap.start - 2],
        pcm[gap.start - 1],
        pcm[gap.end],
        pcm[gap.end + 1],
    ];
    if !neighbors.into_iter().all(f64::is_finite) {
        return Err(GapError::NonFiniteContext);
    }

    let [outer_left, left, right, outer_right] = neighbors;
    let mut scratch = [0.; MAX_CUBIC_GAP];
    let patch = &mut scratch[..gap.len()];
    let h = f64::from(u8::try_from(patch.len()).map_err(|_| GapError::InvalidRange)?) + 1.;
    for (out, i) in patch.iter_mut().zip(1..) {
        // Knots at -1, 0, h, h+1. The correction vanishes at the inner
        // knots and replaces the inner line with the outer one at -1 and h+1.
        let x = f64::from(i);
        let inner = left + (right - left) * (x / h);
        let outer = outer_left + (outer_right - outer_left) * ((x + 1.) / (h + 2.));
        *out = inner + (inner - outer) * (x * (h - x) / (h + 1.));
        if !out.is_finite() {
            return Err(GapError::Overflow);
        }
    }
    pcm[gap].copy_from_slice(patch);
    Ok(())
}
