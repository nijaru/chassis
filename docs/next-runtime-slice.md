# Current task — event and control routing

Implement [step 3 of composition and rendering](roadmap.md#active-milestone--composition-and-rendering). The [serial path](design/composition.md) requires callers to build one process context per stage, and it accepts only main stereo ports. The caller still decides which repeated instance receives a control and how a sidechain or other input reaches a processor.

## Start from the working callers

Read [architecture: parameters, events and state](architecture.md#parameters-events-and-state), the [event contract](design/events-transport.md), the [serial composition contract](design/composition.md), and the per-stage contexts in the [stereo chain fixture](../crates/chassis-runtime/tests/support/linked_composition/chain.rs). Identify repeated component instances with independent parameter state, note/midi sources and sidechain inputs already supported by the runtime.

## Implement and verify

- Add an optional setup-prepared route description that maps source parameter streams to explicit instance targets and maps event sources to explicit destination capabilities. The caller keeps instance ownership and can use the route without adopting a project model, clock or scheduler. Route limits are explicit and prepared before processing.
- Route timed controls to two instances of the same component independently. Preserve source offsets and ordering; do not broadcast by matching parameter indices or merge independent streams into a fabricated total order. Exercise an event source to an instrument input and preserve note identity, offsets and bounded output ordering through the caller's sink.
- Support an explicit caller sidechain route into an active stage that requires it before generalizing arbitrary port connections. Reject a missing, duplicate, inactive, unsupported or over-capacity route at setup or before any stage advances. Keep main serial routing and existing single-instance use unchanged.
- Exercise successful and rejected routes offline and in callback mode. Measure allocation/deallocation and bounded work for routing, event collection and sink delivery. Reuse the independent audio oracle and test repetition counts and event-capacity limits.

Reproduce the current references before changing them:

```sh
cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition
cargo test --locked -p chassis-runtime --test serial_chain
```

**Done when** a working caller uses the public routes instead of manually indexing every stage context or wiring the sidechain port, destination isolation and event ordering are covered by regression tests, rejected routes do not partially advance processing, and callback bounds are verified. Record the public contract and exact checks in [composition](design/composition.md), then advance this file to sequential rendering. Keep arbitrary graph topology, device transport, editable timeline routing and plug-in hosting out of this slice.
