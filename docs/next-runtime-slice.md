# Current task — spectral reconstruction

Evaluate the [active milestone](roadmap.md#active-milestone--spectral-reconstruction) for two uses: measuring band power on a finite PCM selection and transforming a stream of spectral frames back into audio. First establish whether the two need the same framing and normalization. Keep report bands, selections, edit masks, artifact formats and audition workflows in applications.

## Establish a reference

Read [DSP and analysis](architecture.md#dsp-and-analysis), [measurement](design/measurement.md), [dependencies](dependencies.md) and [licensing](licensing.md). Compare established FFT and short-time transform libraries before adding a backend. Do not write a general FFT or make existing DSP users pay for transforms. Check licensing and transitive dependencies for both distribution models.

Specify frame origin, window, hop, endpoint padding, transform scaling, real-spectrum DC and Nyquist treatment, reconstruction overlap and output length. Compare a sine window at half-window hops with an established implementation. Separate offline scratch, planning costs and any streaming delay.

## Verify the smallest useful contract

- Prove identity reconstruction including impulses at both endpoints, empty and sub-window inputs, partial hops, silence and varied tones. Verify energy independently in the time domain, including edge weights and one-sided scaling.
- Check that a simple attenuation and the removed signal recombine to the original. Keep the edit itself outside the SDK. Do not claim realtime behavior from offline checks.
- If shared semantics and a suitable backend are clear, implement the reusable portion. Otherwise record why direct use is better or what blocks adoption. Record evidence, run applicable workspace checks and advance the roadmap and this file.
