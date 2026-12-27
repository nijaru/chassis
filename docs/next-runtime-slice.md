# Current task — address subnormal output in the stereo gain walkthrough

[Milestone](roadmap.md#active-milestone--mixed-audio-execution) · [Failing seeds](design/validation.md#walkthrough-clap-fuzz-failure) · [Shared gain](../examples/stereo-gain/gain.rs)

The CLAP walkthrough passed standard validation but failed bounded fuzzing with the same subnormal outputs before and after the held-gain change. Treat this as an example DSP policy decision, not a reason to change every kernel or the host floating-point environment.

1. Reproduce in direct f32 and f64 processing with normal operands whose product is subnormal. Decide and document output handling for both signs, signed zero, the smallest normal result, held gain and edited blocks. Keep coefficient rounding and the standalone library's numerical contracts intact.
2. Apply the policy in the shared example, not the adapters. Keep the per-frame comparison aligned and use independent expected samples for the boundary tests. Check heap behavior and remeasure ordinary inputs for regressions.
3. Rebuild the external direct and CLAP consumers. Replay all four seeds with the pinned patched validator, then rerun standard validation and bounded fuzz. Recheck the shared VST3 consumer and Rust regressions. Record which package and revision each result covers; do not launch a DAW or live device.
