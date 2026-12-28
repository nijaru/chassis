# Current task — change compressor ratio without losing release

[Milestone](roadmap.md#active-milestone--edit-compressor-ratio-during-release) · [Detector](design/dynamics.md#signal-path) · [Threshold changes](design/dynamics.md#threshold-changes)

A caller can change threshold between frames but must reconstruct the [compressor](../crates/chassis-dsp/src/dynamics.rs) to change ratio, losing reduction from earlier peaks. Simply changing the slope to zero would return unity immediately and freeze the old reduction behind the 1:1 fast path.

1. Add a checked ratio edit for the next detector frame. Share construction limits and slope calculation. Preserve reduction on edits and leave settings and history unchanged on rejection. Keep rate and time constants fixed.
2. At 1:1 target zero reduction and release any outstanding reduction normally. Preserve exact unity for a fresh or fully released 1:1 detector. Check edits back out of unity during and after release, instant time constants, threshold interactions, clones and reset.
3. Compare smoothed readings and audio against independent attack and release references. Cover mono, stereo and external keys, partitioning, invalid edits and heap behavior. Run focused release checks, processing preflights and workspace gates. Update the fixed-ratio and bypass language in the contract. No new component parameters or automation protocol.
