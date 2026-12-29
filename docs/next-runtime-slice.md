# Current task — edit compressor timing without resetting history

[Milestone](roadmap.md#active-milestone--edit-compressor-timing-without-resetting-history) · [Dynamics](design/dynamics.md)

A caller can edit threshold or ratio on the [compressor](../crates/chassis-dsp/src/dynamics.rs), but changing attack or release currently requires replacing it and losing the active envelope.

1. Allow a caller to change attack and release for the next detector step at the prepared sample rate. Share constructor validation and coefficient calculation. Preserve current reduction, static curve and input rate. Reject invalid edits before changing settings. Keep coefficient preparation out of the per-frame path.
2. Check edits partway through attack and release against independent analytical steps. Cover zero times, rate and duration bounds, fractional rates, reset, clones and failed edits. Confirm block partition equivalence and no heap activity.
3. Run focused release and workspace checks, compressor and layout benchmark correctness preflights and isolated consumers. Document the edit cost separately from ordinary processing and avoid deadline claims.
