# Current task — separate DC offset from varying signal level

[Milestone](roadmap.md#active-milestone--separate-dc-offset-from-varying-signal-level) · [RMS](design/measurement.md#rms) · [Mid/side stereo](design/stereo.md)

For left = 1 + x and right = 1 − x, the mono average is constant even when the channels have substantial varying energy. A caller inspecting a stream needs both the signed mean and the RMS of deviations from that mean. Subtracting the squared mean from total mean square can erase a small signal on a large offset.

1. Provide a standalone one-shot and streaming measurement on caller-selected samples. Use population normalization, bounded storage and no allocation. Specify empty and invalid inputs, retry, reset, count limits and numerical range. Leave DC removal and window selection to callers.
2. Compare with independent centered references including constants, alternating signs, a weak signal on a large offset, extreme scales and the stereo example above. Test partition invariance, rejection and heap behavior. Preserve existing RMS and correlation semantics.
3. Run focused release and workspace checks. Document when the mean describes only the selected interval and why centered RMS is not a high-pass filter or a loudness reading.
