//! Fixed stereo latency compensation for paths on a common sample clock.

use core::fmt;

use crate::runtime::{LatencySamples, TailLength};

/// Failure preparing compensation or validating a block before any writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompensationError {
    /// The requested alignment would require advancing the path.
    TargetTooEarly,
    /// The delay length is unrepresentable or storage could not be reserved.
    Allocation,
    /// All input and output planes must have the same length.
    LengthMismatch,
}

impl fmt::Display for CompensationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TargetTooEarly => "target latency is shorter than the path latency",
            Self::Allocation => "could not allocate stereo compensation storage",
            Self::LengthMismatch => "stereo compensation plane lengths differ",
        })
    }
}

impl std::error::Error for CompensationError {}

/// Delay an already processed stereo path to match a slower one. Placement and
/// control timing are unchanged. Prepare and destroy outside the audio callback.
///
/// Processing takes constant work per frame with no allocation. The caller
/// bounds block length. Feed silence through the path and compensation to drain;
/// [`Self::reset`] discards pending audio instead. Use samples whose default is silence.
pub struct StereoCompensation<S> {
    delay: LatencySamples,
    history: Vec<[S; 2]>,
    position: usize,
    silence: S,
}

impl<S> StereoCompensation<S> {
    /// Additional delay only, not the target latency.
    #[must_use]
    pub const fn delay(&self) -> LatencySamples {
        self.delay
    }

    /// Extend a path's complete tail snapshot by this delay once, conservatively
    /// returning infinity if the sum cannot be represented.
    #[must_use]
    pub fn compensated_tail(&self, path: TailLength) -> TailLength {
        match path {
            TailLength::Infinite => TailLength::Infinite,
            TailLength::FiniteSamples(n) => n
                .checked_add(u64::from(self.delay.get()))
                .map_or(TailLength::Infinite, TailLength::FiniteSamples),
        }
    }
}

impl<S: Copy + Default> StereoCompensation<S> {
    /// Reserve exactly the difference in stereo frames, initially silent.
    /// Matching latencies require no history storage.
    ///
    /// # Errors
    /// Rejects a target below the path latency or failure to reserve storage.
    pub fn new(path: LatencySamples, target: LatencySamples) -> Result<Self, CompensationError> {
        let delay = target
            .get()
            .checked_sub(path.get())
            .ok_or(CompensationError::TargetTooEarly)?;
        let length = usize::try_from(delay).map_err(|_| CompensationError::Allocation)?;
        let mut history = Vec::new();
        history
            .try_reserve_exact(length)
            .map_err(|_| CompensationError::Allocation)?;
        let silence = S::default();
        history.resize(length, [silence; 2]);
        Ok(Self {
            delay: LatencySamples::new(delay),
            history,
            position: 0,
            silence,
        })
    }

    /// Clear the prepared history in place. Work is proportional to the delay.
    pub fn reset(&mut self) {
        self.history.fill([self.silence; 2]);
        self.position = 0;
    }

    /// Advance one frame and return its aligned output.
    #[inline]
    pub fn process_frame(&mut self, frame: [S; 2]) -> [S; 2] {
        if self.history.is_empty() {
            return frame;
        }
        let output = core::mem::replace(&mut self.history[self.position], frame);
        self.position += 1;
        if self.position == self.history.len() {
            self.position = 0;
        }
        output
    }

    /// Delay two equal-length planes in place. Empty input preserves history.
    ///
    /// # Errors
    /// Unequal lengths leave samples and history unchanged.
    pub fn process_in_place(
        &mut self,
        [left, right]: [&mut [S]; 2],
    ) -> Result<(), CompensationError> {
        if left.len() != right.len() {
            return Err(CompensationError::LengthMismatch);
        }
        if !self.history.is_empty() {
            for (l, r) in left.iter_mut().zip(right) {
                [*l, *r] = self.process_frame([*l, *r]);
            }
        }
        Ok(())
    }

    /// Delay disjoint input planes into caller-owned output planes.
    ///
    /// # Errors
    /// Unequal lengths leave output and history unchanged.
    pub fn process(
        &mut self,
        [left, right]: [&[S]; 2],
        [out_left, out_right]: [&mut [S]; 2],
    ) -> Result<(), CompensationError> {
        if [right.len(), out_left.len(), out_right.len()] != [left.len(); 3] {
            return Err(CompensationError::LengthMismatch);
        }
        for i in 0..left.len() {
            [out_left[i], out_right[i]] = self.process_frame([left[i], right[i]]);
        }
        Ok(())
    }
}
