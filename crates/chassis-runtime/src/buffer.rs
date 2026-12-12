//! Safe, format-independent process-buffer views.
//!
//! Adapters are responsible for proving raw host-pointer aliasing before they
//! construct these types. Once ordinary Rust references exist, this module
//! preserves those proven relationships without additional unsafe code.

use core::fmt;

use crate::audio::AudioPortIndex;

/// Dense process-time address of one input channel within an active audio port.
///
/// Stable [`AudioPortKey`](crate::audio::AudioPortKey) identity is resolved before
/// processing. Callback data carries only this schema-local dense index and the
/// zero-based channel index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InputEndpoint {
    port: AudioPortIndex,
    channel: u32,
}

impl InputEndpoint {
    /// Construct an input endpoint from a setup-resolved dense port index.
    #[must_use]
    pub const fn new(port: AudioPortIndex, channel: u32) -> Self {
        Self { port, channel }
    }

    /// Return the setup-resolved dense port index.
    #[must_use]
    pub const fn port_index(self) -> AudioPortIndex {
        self.port
    }

    /// Return the zero-based channel index.
    #[must_use]
    pub const fn channel(self) -> u32 {
        self.channel
    }
}

/// Dense process-time address of one output channel within an active audio port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OutputEndpoint {
    port: AudioPortIndex,
    channel: u32,
}

impl OutputEndpoint {
    /// Construct an output endpoint from a setup-resolved dense port index.
    #[must_use]
    pub const fn new(port: AudioPortIndex, channel: u32) -> Self {
        Self { port, channel }
    }

    /// Return the setup-resolved dense port index.
    #[must_use]
    pub const fn port_index(self) -> AudioPortIndex {
        self.port
    }

    /// Return the zero-based channel index.
    #[must_use]
    pub const fn channel(self) -> u32 {
        self.channel
    }
}

/// Proven relationship between the host buffers represented by one channel view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BufferRelationship {
    /// Input and output are the same exact memory range and are represented by one mutable slice.
    InPlace,
    /// Input and output are disjoint memory ranges.
    Separate,
    /// The channel has only an input endpoint.
    InputOnly,
    /// The channel has only an output endpoint.
    OutputOnly,
}

/// Safe process-time view of one channel or one paired input/output channel.
///
/// `InPlace` contains exactly one mutable reference, so product code can never
/// observe simultaneous shared and mutable Rust references to aliased host
/// memory. `Separate` can only be constructed from already-disjoint safe Rust
/// references; any raw-pointer proof needed to create those references belongs
/// in the adapter.
pub enum ChannelBuffer<'a, S> {
    /// Exact in-place input/output alias.
    InPlace {
        /// Semantic input endpoint.
        input: InputEndpoint,
        /// Semantic output endpoint.
        output: OutputEndpoint,
        /// The sole mutable view of the aliased sample range.
        samples: &'a mut [S],
    },
    /// Disjoint input/output sample ranges.
    Separate {
        /// Semantic input endpoint.
        input: InputEndpoint,
        /// Read-only input samples.
        input_samples: &'a [S],
        /// Semantic output endpoint.
        output: OutputEndpoint,
        /// Mutable output samples.
        output_samples: &'a mut [S],
    },
    /// Input channel with no paired output.
    InputOnly {
        /// Semantic input endpoint.
        input: InputEndpoint,
        /// Read-only input samples.
        samples: &'a [S],
    },
    /// Output channel with no paired input.
    OutputOnly {
        /// Semantic output endpoint.
        output: OutputEndpoint,
        /// Mutable output samples.
        samples: &'a mut [S],
    },
}

impl<'a, S> ChannelBuffer<'a, S> {
    /// Construct an exact in-place channel view trimmed to `frame_count` samples.
    ///
    /// # Errors
    ///
    /// Returns [`ChannelBufferError::FrameCountNotRepresentable`] if the frame
    /// count cannot be represented by the current platform's `usize`, or
    /// [`ChannelBufferError::InPlaceBufferTooShort`] if `samples` is shorter
    /// than the requested frame count.
    pub fn in_place(
        input: InputEndpoint,
        output: OutputEndpoint,
        samples: &'a mut [S],
        frame_count: u32,
    ) -> Result<Self, ChannelBufferError> {
        let frames = frame_count_to_usize(frame_count)?;
        if samples.len() < frames {
            return Err(ChannelBufferError::InPlaceBufferTooShort {
                available: samples.len(),
                required: frames,
            });
        }

        Ok(Self::InPlace {
            input,
            output,
            samples: &mut samples[..frames],
        })
    }

    /// Construct a disjoint input/output channel view trimmed to `frame_count` samples.
    ///
    /// Safe Rust borrowing guarantees that the supplied shared input reference
    /// and mutable output reference do not overlap. Adapters creating those
    /// references from host pointers must prove that fact before this call.
    ///
    /// # Errors
    ///
    /// Returns a [`ChannelBufferError`] when the frame count is not representable
    /// or either sample slice is shorter than requested.
    pub fn separate(
        input: InputEndpoint,
        input_samples: &'a [S],
        output: OutputEndpoint,
        output_samples: &'a mut [S],
        frame_count: u32,
    ) -> Result<Self, ChannelBufferError> {
        let frames = frame_count_to_usize(frame_count)?;
        if input_samples.len() < frames {
            return Err(ChannelBufferError::InputBufferTooShort {
                available: input_samples.len(),
                required: frames,
            });
        }
        if output_samples.len() < frames {
            return Err(ChannelBufferError::OutputBufferTooShort {
                available: output_samples.len(),
                required: frames,
            });
        }

        Ok(Self::Separate {
            input,
            input_samples: &input_samples[..frames],
            output,
            output_samples: &mut output_samples[..frames],
        })
    }

    /// Construct an input-only channel view trimmed to `frame_count` samples.
    ///
    /// # Errors
    ///
    /// Returns a [`ChannelBufferError`] when the frame count is not representable
    /// or the sample slice is shorter than requested.
    pub fn input_only(
        input: InputEndpoint,
        samples: &'a [S],
        frame_count: u32,
    ) -> Result<Self, ChannelBufferError> {
        let frames = frame_count_to_usize(frame_count)?;
        if samples.len() < frames {
            return Err(ChannelBufferError::InputBufferTooShort {
                available: samples.len(),
                required: frames,
            });
        }

        Ok(Self::InputOnly {
            input,
            samples: &samples[..frames],
        })
    }

    /// Construct an output-only channel view trimmed to `frame_count` samples.
    ///
    /// # Errors
    ///
    /// Returns a [`ChannelBufferError`] when the frame count is not representable
    /// or the sample slice is shorter than requested.
    pub fn output_only(
        output: OutputEndpoint,
        samples: &'a mut [S],
        frame_count: u32,
    ) -> Result<Self, ChannelBufferError> {
        let frames = frame_count_to_usize(frame_count)?;
        if samples.len() < frames {
            return Err(ChannelBufferError::OutputBufferTooShort {
                available: samples.len(),
                required: frames,
            });
        }

        Ok(Self::OutputOnly {
            output,
            samples: &mut samples[..frames],
        })
    }

    /// Reborrow this view without copying samples or retaining references.
    #[must_use]
    pub fn reborrow(&mut self) -> ChannelBuffer<'_, S> {
        match self {
            Self::InPlace {
                input,
                output,
                samples,
            } => ChannelBuffer::InPlace {
                input: *input,
                output: *output,
                samples,
            },
            Self::Separate {
                input,
                input_samples,
                output,
                output_samples,
            } => ChannelBuffer::Separate {
                input: *input,
                input_samples,
                output: *output,
                output_samples,
            },
            Self::InputOnly { input, samples } => ChannelBuffer::InputOnly {
                input: *input,
                samples,
            },
            Self::OutputOnly { output, samples } => ChannelBuffer::OutputOnly {
                output: *output,
                samples,
            },
        }
    }

    /// Return the proven buffer relationship.
    #[must_use]
    pub const fn relationship(&self) -> BufferRelationship {
        match self {
            Self::InPlace { .. } => BufferRelationship::InPlace,
            Self::Separate { .. } => BufferRelationship::Separate,
            Self::InputOnly { .. } => BufferRelationship::InputOnly,
            Self::OutputOnly { .. } => BufferRelationship::OutputOnly,
        }
    }

    /// Return the input endpoint when one exists.
    #[must_use]
    pub const fn input_endpoint(&self) -> Option<InputEndpoint> {
        match self {
            Self::InPlace { input, .. }
            | Self::Separate { input, .. }
            | Self::InputOnly { input, .. } => Some(*input),
            Self::OutputOnly { .. } => None,
        }
    }

    /// Return the output endpoint when one exists.
    #[must_use]
    pub const fn output_endpoint(&self) -> Option<OutputEndpoint> {
        match self {
            Self::InPlace { output, .. }
            | Self::Separate { output, .. }
            | Self::OutputOnly { output, .. } => Some(*output),
            Self::InputOnly { .. } => None,
        }
    }

    /// Return the number of samples exposed by this channel view.
    #[must_use]
    pub fn frame_count(&self) -> usize {
        match self {
            Self::Separate { input_samples, .. } => input_samples.len(),
            Self::InputOnly { samples, .. } => samples.len(),
            Self::InPlace { samples, .. } | Self::OutputOnly { samples, .. } => samples.len(),
        }
    }

    /// Borrow readable input samples when an input endpoint exists.
    #[must_use]
    pub fn input(&self) -> Option<&[S]> {
        match self {
            Self::InPlace { samples, .. } => Some(&**samples),
            Self::Separate { input_samples, .. } => Some(*input_samples),
            Self::InputOnly { samples, .. } => Some(*samples),
            Self::OutputOnly { .. } => None,
        }
    }

    /// Borrow writable output samples when an output endpoint exists.
    #[must_use]
    pub fn output_mut(&mut self) -> Option<&mut [S]> {
        match self {
            Self::InPlace { samples, .. } | Self::OutputOnly { samples, .. } => {
                Some(&mut **samples)
            }
            Self::Separate { output_samples, .. } => Some(&mut **output_samples),
            Self::InputOnly { .. } => None,
        }
    }

    /// Transform a paired channel in frame order, without a preliminary buffer copy.
    ///
    /// The closure receives the zero-based frame offset and the input sample.
    /// In place, each sample is read before being overwritten. With separate
    /// buffers, input is unchanged and previous output values are never read.
    ///
    /// # Errors
    /// Returns a [`BufferAccessError`] converted to `E` before calling `map` for
    /// an unpaired channel, unequal lengths or a frame count exceeding `u32`.
    /// On a closure error, earlier writes remain; the failing and later output
    /// samples are untouched. Closure side effects are not rolled back.
    pub fn try_map_samples<E>(
        &mut self,
        mut map: impl FnMut(u32, S) -> Result<S, E>,
    ) -> Result<(), E>
    where
        S: Copy,
        E: From<BufferAccessError>,
    {
        let frames =
            u32::try_from(self.frame_count()).map_err(|_| BufferAccessError::FrameCountTooLarge)?;
        match self {
            Self::InPlace { samples, .. } => {
                for (frame, sample) in (0..frames).zip(samples.iter_mut()) {
                    *sample = map(frame, *sample)?;
                }
            }
            Self::Separate {
                input_samples,
                output_samples,
                ..
            } => {
                if input_samples.len() != output_samples.len() {
                    return Err(BufferAccessError::FrameCountMismatch {
                        input: input_samples.len(),
                        output: output_samples.len(),
                    }
                    .into());
                }
                for (frame, (input, output)) in
                    (0..frames).zip(input_samples.iter().zip(output_samples.iter_mut()))
                {
                    *output = map(frame, *input)?;
                }
            }
            Self::InputOnly { .. } => return Err(BufferAccessError::MissingOutput.into()),
            Self::OutputOnly { .. } => return Err(BufferAccessError::MissingInput.into()),
        }
        Ok(())
    }

    /// Copy the current input to output and return the writable output view.
    ///
    /// Exact in-place buffers need no copy. For separate buffers, every call
    /// overwrites output with input using one bounded `copy_from_slice`. Call
    /// once to initialize an in-place algorithm, then use [`Self::output_mut`]
    /// for later processing stages so previous output is preserved. Input-only
    /// and output-only channels have no paired transform and are rejected.
    ///
    /// # Errors
    ///
    /// Returns [`BufferAccessError::MissingOutput`] for input-only channels or
    /// [`BufferAccessError::MissingInput`] for output-only channels, or
    /// [`BufferAccessError::FrameCountMismatch`] for directly constructed separate
    /// buffers with unequal lengths.
    pub fn copy_input_to_output(&mut self) -> Result<&mut [S], BufferAccessError>
    where
        S: Copy,
    {
        match self {
            Self::InPlace { samples, .. } => Ok(&mut **samples),
            Self::Separate {
                input_samples,
                output_samples,
                ..
            } => {
                if input_samples.len() != output_samples.len() {
                    return Err(BufferAccessError::FrameCountMismatch {
                        input: input_samples.len(),
                        output: output_samples.len(),
                    });
                }
                output_samples.copy_from_slice(input_samples);
                Ok(&mut **output_samples)
            }
            Self::InputOnly { .. } => Err(BufferAccessError::MissingOutput),
            Self::OutputOnly { .. } => Err(BufferAccessError::MissingInput),
        }
    }
}

/// Invalid safe channel-buffer construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelBufferError {
    /// The requested `u32` frame count cannot be represented by platform `usize`.
    FrameCountNotRepresentable,
    /// Exact in-place storage was shorter than requested.
    InPlaceBufferTooShort {
        /// Available sample count.
        available: usize,
        /// Required sample count.
        required: usize,
    },
    /// Input storage was shorter than requested.
    InputBufferTooShort {
        /// Available sample count.
        available: usize,
        /// Required sample count.
        required: usize,
    },
    /// Output storage was shorter than requested.
    OutputBufferTooShort {
        /// Available sample count.
        available: usize,
        /// Required sample count.
        required: usize,
    },
}

impl fmt::Display for ChannelBufferError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameCountNotRepresentable => {
                formatter.write_str("frame count is not representable on this platform")
            }
            Self::InPlaceBufferTooShort {
                available,
                required,
            } => write!(
                formatter,
                "in-place buffer has {available} samples but {required} are required"
            ),
            Self::InputBufferTooShort {
                available,
                required,
            } => write!(
                formatter,
                "input buffer has {available} samples but {required} are required"
            ),
            Self::OutputBufferTooShort {
                available,
                required,
            } => write!(
                formatter,
                "output buffer has {available} samples but {required} are required"
            ),
        }
    }
}

impl std::error::Error for ChannelBufferError {}

/// Invalid convenience access for a channel relationship.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BufferAccessError {
    /// A manually constructed slice exceeds the process frame domain.
    FrameCountTooLarge,
    /// Separate input and output slices have different lengths.
    FrameCountMismatch {
        /// Input sample count.
        input: usize,
        /// Output sample count.
        output: usize,
    },
    /// An input-only channel has no writable output.
    MissingOutput,
    /// An output-only channel has no readable input to copy/process in place.
    MissingInput,
}

impl fmt::Display for BufferAccessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameCountTooLarge => formatter.write_str("channel frame count exceeds u32"),
            Self::FrameCountMismatch { input, output } => write!(
                formatter,
                "input buffer has {input} samples but output buffer has {output}"
            ),
            Self::MissingOutput => formatter.write_str("channel has no output buffer"),
            Self::MissingInput => formatter.write_str("channel has no input buffer"),
        }
    }
}

impl std::error::Error for BufferAccessError {}

fn frame_count_to_usize(frame_count: u32) -> Result<usize, ChannelBufferError> {
    usize::try_from(frame_count).map_err(|_| ChannelBufferError::FrameCountNotRepresentable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_alias_uses_one_mutable_slice() {
        let mut samples = [1.0_f32, 2.0, 3.0];
        {
            let mut buffer = ChannelBuffer::in_place(
                InputEndpoint::new(AudioPortIndex::new(0), 0),
                OutputEndpoint::new(AudioPortIndex::new(1), 0),
                &mut samples,
                3,
            )
            .expect("test buffer is long enough");

            assert_eq!(buffer.relationship(), BufferRelationship::InPlace);
            buffer
                .copy_input_to_output()
                .expect("paired buffer has input and output")[1] = 4.0;
        }

        assert!((samples[1] - 4.0).abs() <= f32::EPSILON);
    }

    #[test]
    fn separate_copy_initializes_and_explicitly_reinitializes_output() {
        let input = [1_u32, 2, 3];
        let mut output = [0_u32; 3];
        let mut buffer = ChannelBuffer::separate(
            InputEndpoint::new(AudioPortIndex::new(0), 0),
            &input,
            OutputEndpoint::new(AudioPortIndex::new(1), 0),
            &mut output,
            3,
        )
        .expect("test buffers are long enough");

        let output_view = buffer
            .copy_input_to_output()
            .expect("paired buffer has input and output");
        assert_eq!(output_view, input);
        for sample in output_view {
            *sample *= 2;
        }
        for sample in buffer.output_mut().unwrap() {
            *sample *= 3;
        }
        assert_eq!(buffer.output_mut().unwrap(), &[6, 12, 18]);
        assert_eq!(
            buffer.copy_input_to_output().unwrap(),
            input,
            "explicit copying reinitializes separate output; mutable access does not"
        );
    }

    #[test]
    fn sample_map_stops_before_writing_the_failing_frame() {
        use crate::runtime::ProcessError;

        let input = InputEndpoint::new(AudioPortIndex::new(0), 0);
        let output = OutputEndpoint::new(AudioPortIndex::new(1), 0);
        let source = [2_u32, 4, 6, 8];
        let mut in_place = source;
        let mut separate = [99; 4];
        for mut channel in [
            ChannelBuffer::in_place(input, output, &mut in_place, 4).unwrap(),
            ChannelBuffer::separate(input, &source, output, &mut separate, 4).unwrap(),
        ] {
            let mut visits = 0;
            let result = channel.try_map_samples(|frame, sample| {
                assert_eq!(frame, visits);
                visits += 1;
                if frame == 2 {
                    return Err(ProcessError::Message("stop"));
                }
                Ok(sample * 2 + frame)
            });
            assert_eq!(result, Err(ProcessError::Message("stop")));
            assert_eq!(visits, 3);
        }
        assert_eq!(in_place, [4, 9, 6, 8]);
        assert_eq!(separate, [4, 9, 99, 99]);
    }

    #[test]
    fn sample_map_requires_a_pair_even_for_empty_channels() {
        let input = InputEndpoint::new(AudioPortIndex::new(0), 0);
        let output = OutputEndpoint::new(AudioPortIndex::new(1), 0);
        let never =
            |_: u32, _: u32| -> Result<u32, BufferAccessError> { panic!("unexpected sample") };
        assert_eq!(
            ChannelBuffer::input_only(input, &[], 0)
                .unwrap()
                .try_map_samples(never),
            Err(BufferAccessError::MissingOutput)
        );
        assert_eq!(
            ChannelBuffer::output_only(output, &mut [], 0)
                .unwrap()
                .try_map_samples(never),
            Err(BufferAccessError::MissingInput)
        );
        ChannelBuffer::in_place(input, output, &mut [], 0)
            .unwrap()
            .try_map_samples(never)
            .unwrap();
    }

    #[test]
    fn direct_separate_rejects_unequal_lengths_without_copying() {
        let input = [1_u32, 2];
        let mut output = [9_u32];
        let mut buffer = ChannelBuffer::Separate {
            input: InputEndpoint::new(AudioPortIndex::new(0), 0),
            input_samples: &input,
            output: OutputEndpoint::new(AudioPortIndex::new(1), 0),
            output_samples: &mut output,
        };
        assert_eq!(
            buffer.try_map_samples(|_, _| panic!("invalid pair must not reach the transform")),
            Err(BufferAccessError::FrameCountMismatch {
                input: 2,
                output: 1
            })
        );
        assert!(buffer.copy_input_to_output().is_err());
        assert_eq!(output, [9]);
    }

    #[test]
    fn constructors_reject_short_storage() {
        let input = [1_u32; 2];
        let mut output = [0_u32; 1];

        assert!(matches!(
            ChannelBuffer::separate(
                InputEndpoint::new(AudioPortIndex::new(0), 0),
                &input,
                OutputEndpoint::new(AudioPortIndex::new(1), 0),
                &mut output,
                2,
            ),
            Err(ChannelBufferError::OutputBufferTooShort { .. })
        ));
    }

    #[test]
    fn resolved_endpoints_retain_dense_schema_indices() {
        let input = InputEndpoint::new(AudioPortIndex::new(0), 1);
        let output = OutputEndpoint::new(AudioPortIndex::new(1), 1);
        assert_eq!(input.port_index(), AudioPortIndex::new(0));
        assert_eq!(output.port_index(), AudioPortIndex::new(1));
        assert_eq!(input.channel(), 1);
        assert_eq!(output.channel(), 1);
    }
}
