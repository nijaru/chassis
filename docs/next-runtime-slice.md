# Current task — measure gain and residual across an aligned capture

[Milestone](roadmap.md#active-milestone--measure-gain-and-residual-across-an-aligned-capture) · [Probe alignment](design/measurement.md#probe-alignment)

A normalized probe match discards level. [Sample-pair reduction](design/measurement.md#gain-reduction-from-audio) measures local magnitudes but loses polarity and is undefined for silent inputs. A caller testing a constant gain stage needs a window-level estimate and a check of how well it explains the output.

1. Fit one signed linear gain to aligned input and output slices by least squares through the origin. Measure the remaining RMS error directly rather than subtracting nearly equal energies. Define silence, invalid captures and representability limits.
2. Test exact gain, inversion, zero crossings, noise orthogonal to the input, weak residuals and extreme scales. Check a delayed probe after alignment, independent numerical references and heap behavior.
3. Run focused release and workspace checks. Document that the fit is a constant-gain model, not a time-varying detector trajectory or a frequency response.
