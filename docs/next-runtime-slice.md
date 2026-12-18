# Current task — sequential rendering

Implement [step 4 of composition and rendering](roadmap.md#active-milestone--composition-and-rendering). Serial chains and parallel merges now process caller-owned blocks with setup-prepared routes. Callers still translate source positions into block-local offsets, choose latency trimming and tail limits, and decide how many silent blocks drain a tail.

## Start from the working callers

Read the [composition contract](design/composition.md), [runtime processing](design/runtime.md), and the [offline edit example](../examples/clap-conformance/dsp/examples/offline_edit.rs). Trace how callers currently partition a source range, supply block-relative events, preserve final state, and handle delayed output.

## Implement and verify

- Add an optional sequential render driver over one active instance and a prepared serial chain without requiring a device, wall clock or host. The caller owns the source and output buffers, render range, latency-trimming policy, cancellation and tail cutoff. Keep callback streaming and composition API behavior unchanged.
- Translate source positions into block-local offsets for routed controls/notes, preserve final base and routed state, and accept arbitrary legal block partitions including a short final block. Do not invent history on seek or random access; keep that caller policy explicit.
- Handle output latency distinctly from tail: allow latency trimming or reporting without adding latency again to already delayed output. Drain only within caller bounds and return a non-success status for cancellation or an unbounded tail rather than looping forever. Release prepared resources without allocating or destroying them on a simulated callback path.
- Exercise offline and callback-mode equivalence on the existing bit-exact chain/merge fixtures and routing tests. Include cancellation, zero/short blocks, bounded infinite-tail refusal, exact final state and representative callback bounds.

Reproduce the current references:

```sh
cargo run --locked -p chassis-conformance-dsp --example offline_edit
cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition
cargo test --locked -p chassis-runtime --test routing
```

**Done when** a working caller uses the public render driver instead of writing its own block loop, partition, position, latency and tail bookkeeping; equivalent schedules and final state are checked; bounded cancellation and infinite-tail behavior are explicit; and callback/reclamation bounds are verified. Record the public contract and exact checks in [composition](design/composition.md), then advance this file to the next roadmap milestone. Keep media decoding, devices, editable timelines, transport policy and plug-in hosting out of this slice.
