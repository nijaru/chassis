# Current task — validate independent rendering and streaming callers

Check the [composition and rendering milestone exit](roadmap.md#active-milestone--composition-and-rendering). The [sequential driver](design/composition.md#block-delivery) now schedules ordinary processing calls. The existing dry/wet merge shares one input. Test whether callers with independently prepared inputs can use these primitives without adopting a Chassis scheduler for realtime work.

## Start from public callers

Read the [offline edit](../examples/clap-conformance/dsp/examples/offline_edit.rs) and [linked chain](../crates/chassis-runtime/tests/support/linked_composition/chain.rs). The latter checks a delayed preview and an outer processor's timing, but its timing wrapper does not process an actual outer block.

- Build a small headless example with two independent PCM inputs on one sample clock, different start positions, different processing latencies and a timed gain change. Keep placement and summing in the caller. Use an impulse and a hand-computed reference independent of the render driver.
- Run the same processing description with fresh instances through `RenderPlan` and a caller-scheduled streaming loop. Share routing and alignment logic. Compare the compensated overlap, a preview with matching history, valid length and final controls across different partitions. Verify callback allocation and retirement separately.
- Exercise an outer processor forwarding a real block through prepared processing without depending on the offline driver. Check its reported timing against the samples. If ownership prevents this, document the exact blocked lifecycle rather than introducing self-references or a general graph.

**Stop** when the caller paths are demonstrated or the smallest concrete missing capability is identified. Record checks in [composition](design/composition.md), review the milestone exit and advance the roadmap and this file. Do not add a timeline, file format, device, resampler, plug-in host or mixer API merely for this test.
