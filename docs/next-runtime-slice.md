# Current task — sequential buffer rendering

Implement [step 4b](roadmap.md#active-milestone--composition-and-rendering). Read [prepared timing and block delivery](design/composition.md#prepared-timing), [runtime processing](design/runtime.md) and the [offline edit example](../examples/clap-conformance/dsp/examples/offline_edit.rs). Start by reproducing the references:

```sh
cargo run --locked -p chassis-conformance-dsp --example offline_edit
cargo test --locked -p chassis-conformance-dsp --example offline_edit
cargo test --locked -p chassis-runtime --test serial_chain --test routing
cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition
```

## Deliver one optional driver

- Replace a working caller's block loop. Drive one active instance and a prepared serial chain using caller-owned buffers, range, history, transport and policies. Use the accepted frame ceiling, latency and completed tail rather than reconstructing stages. Keep direct callback processing independent.
- Translate point events and crossing ramps into block-local input, preserving source order, interpolation anchors and final state. Retain the missing-anchor negative control. Exercise routed controls and boundary notes without processing a block twice.
- Report consumed input, output positions and valid frames. Separate latency trimming from bounded drain. Stop explicitly on cancellation, cutoff or refusal of an unbounded tail. No invented seek history.

**Done when** equivalent legal partitions, including zero and short blocks, produce reference audio, lengths and final state. With matching history, compare a preview against a crop of compensated full output. Check the existing chain and merge references and verify callback and reclamation bounds separately. No files, devices, editable timeline, graph scheduler or plug-in host are required.

Record behavior and checks in [composition](design/composition.md). Review the roadmap milestone exit against public callers before choosing the next task.
