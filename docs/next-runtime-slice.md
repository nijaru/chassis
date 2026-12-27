# Current task — planar stereo processing experiment

[Milestone](roadmap.md#active-milestone--standalone-dsp-interfaces) · [EQ](design/equalization.md) · [Linked compressor](design/dynamics.md) · [Measurement policy](design/validation.md#standalone-dsp-qualification)

The [EQ preview](../crates/chassis-dsp/examples/eq_preview.rs) works on separate mono slices. [Alternate renders](../crates/chassis-dsp/examples/alternate_renders.rs) uses packed stereo frames. The [embedded compressor](../crates/chassis-runtime/examples/embedded_compressor.rs) maps linked frames directly and mixes dry and wet per sample. None proves that a new buffer type is necessary.

Test one standalone f64 caller: independent EQ histories on planar stereo followed by linked compression. Keep caller input and output planar. Compare a direct slice loop using `process_stereo` with packing into reusable scratch, `process_stereo_block` and unpacking. Include all conversions in timing. Try a private checked planar helper only if it removes concrete caller work. No public API or dependency change in the experiment.

Check both channels and detector history against the same continuous reference, including empty and split blocks, asymmetric peaks and release. Reject unequal lengths before either channel advances. Check heap traffic and report scratch bytes. Compare repeated interleaved measurements at 32, 128, 512 and 2,048 frames. Keep DSP arithmetic and input identical.

Record the decision and limitations in [validation](design/validation.md). If ordinary slices suffice, keep them. Do not replace the packed path or assume that a fully wet helper serves timed dry/wet mixing. Advance the task to the next demonstrated caller need.
