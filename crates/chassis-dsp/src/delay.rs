//! Fixed integer delay on samples or whole frames.

use std::collections::TryReserveError;

/// A ring of past inputs. Use one line per independent stream, or store
/// frames such as `[f32; 2]` to advance linked channels together.
///
/// Prepare, clone and drop outside processing. A clone copies all history.
/// Each tap and sample costs constant work for a fixed sample type. Feeding
/// `delay()` silent inputs drains the line; [`reset`](Self::reset) discards
/// pending output instead. The caller owns mixing and feedback.
///
/// ```
/// use chassis_dsp::delay::DelayLine;
/// let mut line = DelayLine::<f64>::new(3)?;
/// let mut audio = [1., 0., 0., 0., 0.];
/// for sample in &mut audio {
///     // Read the one-sample tap before advancing the three-sample line.
///     let early = line.tap(1).unwrap();
///     *sample = early + 0.5 * line.process_sample(*sample);
/// }
/// assert_eq!(audio, [0., 1., 0., 0.5, 0.]);
/// # Ok::<(), std::collections::TryReserveError>(())
/// ```
#[derive(Clone, Debug)]
pub struct DelayLine<S> {
    history: Vec<S>,
    next: usize,
    silence: S,
}

impl<S: Copy + Default> DelayLine<S> {
    /// Prepare `delay` samples of history, using `S::default()` as silence.
    /// Zero delay requires no history storage and passes inputs through.
    ///
    /// # Errors
    /// Returns the reservation error if the storage cannot be represented
    /// or allocated.
    pub fn new(delay: usize) -> Result<Self, TryReserveError> {
        let mut history = Vec::new();
        history.try_reserve_exact(delay)?;
        let silence = S::default();
        history.resize(delay, silence);
        Ok(Self {
            history,
            next: 0,
            silence,
        })
    }
}

impl<S: Copy> DelayLine<S> {
    /// Number of inputs retained, in samples or whole frames of `S`.
    #[must_use]
    pub fn delay(&self) -> usize {
        self.history.len()
    }

    /// Read a past input without advancing. Before processing input `n`,
    /// `tap(age)` returns input `n - age`, or silence before the start.
    /// `tap(1)` is newest and `tap(delay())` is next to leave the line.
    /// Returns `None` for zero or an age beyond the retained history.
    #[must_use]
    pub fn tap(&self, age: usize) -> Option<S> {
        if age == 0 || age > self.delay() {
            return None;
        }
        let index = if age <= self.next {
            self.next - age
        } else {
            self.delay() - (age - self.next)
        };
        Some(self.history[index])
    }

    // Traverse both contiguous parts of the ring without per-tap indexing.
    pub(crate) fn newest_first(&self) -> impl Iterator<Item = S> + '_ {
        let (recent, older) = self.history.split_at(self.next);
        recent.iter().rev().chain(older.iter().rev()).copied()
    }

    /// Advance once, returning the input from `delay()` samples ago.
    #[inline]
    #[must_use]
    pub fn process_sample(&mut self, input: S) -> S {
        if self.history.is_empty() {
            return input;
        }
        let output = core::mem::replace(&mut self.history[self.next], input);
        self.next += 1;
        if self.next == self.delay() {
            self.next = 0;
        }
        output
    }

    /// Delay a block in place. An empty block leaves history unchanged.
    pub fn process(&mut self, samples: &mut [S]) {
        for sample in samples {
            *sample = self.process_sample(*sample);
        }
    }

    /// Replace history with inputs immediately preceding the next sample,
    /// oldest first. Only the last `delay()` values are read. Missing older
    /// inputs are silence. This takes linear work in the delay, without
    /// allocation or output. Zero delay ignores the slice.
    ///
    /// ```
    /// use chassis_dsp::delay::DelayLine;
    /// let mut line = DelayLine::new(2)?;
    /// let source = [1, 2, 3, 4];
    /// line.prime(&source[..3]);
    /// assert_eq!(line.tap(1), Some(3));
    /// assert_eq!(line.process_sample(source[3]), 2);
    /// # Ok::<(), std::collections::TryReserveError>(())
    /// ```
    pub fn prime(&mut self, preceding: &[S]) {
        self.prime_with_trailing_silence(preceding, 0);
    }

    /// Replace history as if `preceding` had been followed by `silent` silent
    /// inputs. No output is emitted. Work is bounded by the prepared delay,
    /// even when `silent` exceeds it, in which case the line is reset.
    ///
    /// ```
    /// use chassis_dsp::delay::DelayLine;
    /// let mut line = DelayLine::new(3)?;
    /// line.prime_with_trailing_silence(&[1, 2, 3, 4], 1);
    /// let mut tail = [0; 3];
    /// line.process(&mut tail);
    /// assert_eq!(tail, [3, 4, 0]);
    /// # Ok::<(), std::collections::TryReserveError>(())
    /// ```
    pub fn prime_with_trailing_silence(&mut self, preceding: &[S], silent: usize) {
        let keep = self.delay().saturating_sub(silent);
        let recent = &preceding[preceding.len().saturating_sub(keep)..];
        let (earlier, trailing) = self.history.split_at_mut(keep);
        let (padding, inputs) = earlier.split_at_mut(keep - recent.len());
        padding.fill(self.silence);
        inputs.copy_from_slice(recent);
        trailing.fill(self.silence);
        self.next = 0;
    }

    /// Restore silence in place. Work is proportional to the delay.
    pub fn reset(&mut self) {
        self.prime(&[]);
    }
}
