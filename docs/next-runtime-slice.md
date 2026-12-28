# Current task — deliver automation alongside routed notes

[Milestone](roadmap.md#active-milestone--automation-alongside-routed-notes) · [Block delivery](design/composition.md#block-delivery) · [Processing](design/runtime.md#processing)

Both [RoutedInstance entry points](../crates/chassis-runtime/src/composition/routing.rs) build a context with empty parameter and MIDI streams. A caller with destination-local automation cannot use the prepared note route and deliver that automation in one block. Processing twice would advance history twice.

1. Trace [routing callers](../crates/chassis-runtime/tests/routing.rs) and compare accepting an existing process context with separate stream arguments. Keep one shared note translation path, with and without an output sink. Preserve transport, mode and destination-local controls. Make the handling of other streams explicit; do not invent MIDI remapping or a total order across streams.
2. Compare routed delivery against a single direct runtime call with manually translated notes and timed parameter sets. Check equal offsets, held endpoints, output, zero frames and one DSP invocation. Preserve existing note-only capabilities.
3. Verify frame mismatch, invalid controls, unrouted notes and capacity rejection before DSP, corrected retry, terminal processor errors and heap behavior. Run focused release and workspace gates, migrate callers and record evidence.
