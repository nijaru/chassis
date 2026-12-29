# Current task — delay samples without a component

[Milestone](roadmap.md#active-milestone--delay-samples-without-a-component) · [DSP and analysis](architecture.md#dsp-and-analysis)

The [stereo delay example](../crates/chassis-runtime/examples/support/stereo.rs) and [delayed chain fixture](../crates/chassis-runtime/tests/support/linked_composition/chain.rs) maintain separate ring histories. A caller implementing a delay or a second tap should not need a component, bus layout or latency declaration.

1. Provide a standalone integer-sample delay line in `chassis-dsp`. Define storage preparation, zero delay, tap origin, bounds, reset and how to drain by feeding silence. Keep work per sample bounded and avoid allocation while processing. Leave mixing, feedback and reported latency or tail with the caller.
2. Use it in the stereo example without changing its pure delay or optional echo. Retain independent references for impulse placement, tap order, wraparound, channel isolation, reset, arbitrary block sizes, end-of-input drain and heap behavior. Keep the runtime free of a new production dependency.
3. Run focused release and workspace checks and isolated consumers. Document costs and distinguish a delayed signal from the runtime’s compensation and scheduling policy.
