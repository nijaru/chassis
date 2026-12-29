# Current task — measure gain reduction from paired samples

[Milestone](roadmap.md#active-milestone--measure-gain-reduction-from-paired-samples) · [Observed settling](design/measurement.md#observed-settling)

The [linked example](../crates/chassis-dsp/examples/linked_compressor.rs) calculates reduction from one output/input ratio. Its crossing and settling measurements still use internal detector readings. A caller testing a gain stage without access to that state needs a trajectory derived from audio.

1. Provide an independent operation for signed dB reduction from aligned sample magnitudes. Define attenuation, boost, silence and invalid inputs. Avoid intermediate ratio overflow or underflow and preserve small changes near unity. State when a sample ratio measures applied gain rather than an arbitrary waveform change.
2. Use a nonzero probe in the linked example to compare audio-derived crossings and settling with the detector. Check extreme scales, signs, exact unity, near-unity changes and heap behavior against independent references.
3. Run focused release and workspace checks and isolated consumers. Document alignment, gain-only assumptions and why silent program samples cannot reveal detector history.
