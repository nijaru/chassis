# Current task — compressor settings and detector history

[Milestone](roadmap.md#active-milestone--standalone-dsp-interfaces) · [Current compressor contract](design/dynamics.md) · [Qualification policy](design/validation.md#standalone-dsp-qualification)

The [embedded insert](design/validation.md#dual-precision-embedded-compressor) can automate wet mix without interrupting the detector. A standalone caller changing threshold during release can currently only construct a fresh compressor or implement the detector itself. Make that edit possible without losing the accumulated reduction.

1. Reproduce the difference between cold replacement and continued release with a linked peak followed by quiet nonzero audio. Choose the smallest checked interface that preserves reduction in dB and makes the edit effective on the requested frame. Keep expensive setup outside processing. Do not generalize to arbitrary sample-rate changes, coefficient interpolation or a universal settings trait.
2. Preserve fixed-setting behavior, reset, cloning, mono and linked processing. Define invalid-edit behavior, interaction with unity ratio and whether a change can cause a step. Test an independent analytical trajectory, block splits around the edit, no mutation on rejection and heap activity. Keep a simple fixed-setting construction path.
3. Follow the architecture and dynamics contracts, update affected callers and docs, and run release DSP and embedded compressor tests plus existing compressor and layout preflights. Record checks and any compatibility implications. No adapter or host work required.
