# Current task — fixed compressor

Implement the [active milestone](roadmap.md#active-milestone--fixed-compressor) in `chassis-dsp`. A render processes independent sources before summing; a stereo insert must preserve the image when a transient hits only one side. Both need continuous gain history across arbitrary blocks.

## Define the signal path

Read [DSP and analysis](architecture.md#dsp-and-analysis), [fixed EQ](design/equalization.md), [dependencies](dependencies.md) and [licensing](licensing.md). Compare established compressor designs before choosing a simple fixed feed-forward peak detector and gain law. Specify threshold units, ratio, knee, attack and release convention, channel linking, initialization, supported settings, latency and finite-input assumptions. Keep channel history independent except for an explicitly shared stereo gain.

## Verify the smallest useful path

- Compare steady levels and time-dependent gain against independently calculated expectations. Include silence, unity ratio, threshold crossings, an asymmetric stereo transient, reset, arbitrary partitions and allocation checks.
- Put a loud transient immediately before a preview. Verify that replaying history reproduces the full render crop and cold processing does not. Applications own selection, replay scheduling, gain targets and reports.
- Keep automation, lookahead limiting, automatic makeup, presets, sidechain routing and component wrappers out of this slice. Do not promise peak containment from a compressor.

Document the signal contract and evidence, run applicable workspace checks and advance the roadmap and this file.
