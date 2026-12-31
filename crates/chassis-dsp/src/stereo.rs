//! Stereo transforms on caller-owned f64 frames or planar blocks.
//!
//! ```
//! use chassis_dsp::{meter::sample_peak, stereo};
//! let mut left = [1., 0.5];
//! let mut right = [-1., 0.25];
//! stereo::encode_mid_side_planar(&mut left, &mut right)?;
//! assert_eq!(sample_peak(&left), 0.375); // mono average
//! right.fill(0.); // mute side
//! stereo::decode_mid_side_planar(&mut left, &mut right)?;
//! assert_eq!(left, [0., 0.375]);
//! assert_eq!(right, left);
//! # Ok::<(), stereo::LengthMismatch>(())
//! ```

use core::fmt;

/// Unequal sample counts in a planar stereo block, in argument order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LengthMismatch {
    /// Samples in the first slice (left or mid).
    pub first: usize,
    /// Samples in the second slice (right or side).
    pub second: usize,
}

impl fmt::Display for LengthMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "stereo channel lengths differ: {} and {}",
            self.first, self.second
        )
    }
}

impl core::error::Error for LengthMismatch {}

/// Apply two rows of linear gains to the same `[left, right]` input.
///
/// `[[a, b], [c, d]]` returns `[a * L + b * R, c * L + d * R]`.
/// Supply finite inputs and gains with headroom for both products and
/// their sum in each row. No clipping, normalization or validation.
/// For mid/side encoding use [`encode_mid_side`] for its midpoint arithmetic.
///
/// ```
/// use chassis_dsp::stereo::apply_matrix;
/// let swap = [[0., 1.], [1., 0.]];
/// assert_eq!(apply_matrix([0.5, -1.], swap), [-1., 0.5]);
/// ```
#[must_use]
pub fn apply_matrix([left, right]: [f64; 2], rows: [[f64; 2]; 2]) -> [f64; 2] {
    rows.map(|[a, b]| a * left + b * right)
}

/// Apply a fixed [`apply_matrix`] transform in place to aligned channels.
///
/// Both outputs use the original frame. One pass, no allocation or history.
///
/// # Errors
/// Unequal lengths leave both slices untouched. Empty pairs are valid.
///
/// ```
/// use chassis_dsp::stereo::apply_matrix_planar;
/// let mut left = [1., 0.];
/// let mut right = [0., 1.];
/// // Keep mid and halve side.
/// apply_matrix_planar(&mut left, &mut right, [[0.75, 0.25], [0.25, 0.75]])?;
/// assert_eq!(left, [0.75, 0.25]);
/// assert_eq!(right, [0.25, 0.75]);
/// # Ok::<(), chassis_dsp::stereo::LengthMismatch>(())
/// ```
pub fn apply_matrix_planar(
    left: &mut [f64],
    right: &mut [f64],
    rows: [[f64; 2]; 2],
) -> Result<(), LengthMismatch> {
    map_planar(left, right, |frame| apply_matrix(frame, rows))
}

/// Convert `[left, right]` to `[mid, side]` using (L + R)/2 and (L − R)/2.
///
/// Mid is the mono average. Identical channels retain their level, not their
/// combined power. Midpoints avoid intermediate overflow for finite inputs.
#[must_use]
pub fn encode_mid_side([left, right]: [f64; 2]) -> [f64; 2] {
    [left.midpoint(right), left.midpoint(-right)]
}

/// Convert `[mid, side]` to `[left, right]` using M + S and M − S.
///
/// No clipping or normalization. Leave headroom for both sums. Rounding in
/// [`encode_mid_side`] can lose a quiet channel beside a much louder one.
#[must_use]
pub fn decode_mid_side([mid, side]: [f64; 2]) -> [f64; 2] {
    [mid + side, mid - side]
}

/// Replace left and right in place with mid and side. See [`encode_mid_side`].
///
/// # Errors
/// Unequal lengths leave both slices untouched.
pub fn encode_mid_side_planar(left: &mut [f64], right: &mut [f64]) -> Result<(), LengthMismatch> {
    map_planar(left, right, encode_mid_side)
}

/// Replace mid and side in place with left and right. See [`decode_mid_side`].
///
/// # Errors
/// Unequal lengths leave both slices untouched.
pub fn decode_mid_side_planar(mid: &mut [f64], side: &mut [f64]) -> Result<(), LengthMismatch> {
    map_planar(mid, side, decode_mid_side)
}

pub(crate) fn map_planar(
    first: &mut [f64],
    second: &mut [f64],
    mut map: impl FnMut([f64; 2]) -> [f64; 2],
) -> Result<(), LengthMismatch> {
    if first.len() != second.len() {
        return Err(LengthMismatch {
            first: first.len(),
            second: second.len(),
        });
    }
    for (a, b) in first.iter_mut().zip(second) {
        [*a, *b] = map([*a, *b]);
    }
    Ok(())
}
