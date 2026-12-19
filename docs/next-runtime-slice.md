# Current task — prepared execution timing

Implement [step 4a](roadmap.md#active-milestone--composition-and-rendering) before writing the render driver. A scheduler or outer processor borrowing a `SerialChain` cannot inspect the stages to learn their current tails. Do not require it to drop and rebuild the chain, retain a second copy of the topology or run a silent probe block.

## Deliver one observable contract

Read [prepared timing](design/composition.md#prepared-timing), [runtime processing](design/runtime.md) and the existing `InstanceRuntime` configuration, `active_latency()` and `active_tail()` accessors. Trace one direct caller and one chain with two independently activated stages.

- Expose the chain's accepted rate, frame ceiling, fixed latency and current conservative tail through the public API. Reuse completed runtime snapshots. Keep fixed facts separate from changing bounds; define overflow and poisoned-chain behavior. Do not add a second processor trait or require a renderer.
- Exercise the API from a scheduler that chooses its own block sizes and an outer processor that needs to report timing. Check unequal maxima, two delayed stages, zero, finite and infinite tails, a control that changes a tail after processing, preflight rejection and stage failure. Verify queries neither advance history nor allocate or reclaim on the callback.
- Keep existing manual contexts, prepared routes and direct single-instance processing usable. Leave the replaceable merge's publication and reclamation protocol alone.

Run the workspace checks and these focused references:

```sh
cargo test --locked -p chassis-runtime --test serial_chain
cargo test --locked -p chassis-runtime --test routing
cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition
```

**Stop** when callers can inspect timing without reaching into stages and the checks pass. Record the public behavior and evidence in [composition](design/composition.md), mark 4a complete and advance this file to 4b.

## Next — sequential buffer rendering (4b)

Use one instance and a prepared chain with caller-owned buffers, range, history, transport and policies. Replace a caller's block loop. Start with `cargo run --locked -p chassis-conformance-dsp --example offline_edit` and its tests, including the missing-anchor negative control. Follow [block delivery](design/composition.md#block-delivery).

Compare audio, output positions, valid frame counts and final state across legal partitions, zero and short blocks, boundary notes, crossing ramps and routed controls. With equivalent history, compare a preview against a crop of compensated full output. Test cancellation, finite cutoff and infinite-tail refusal. Retain separate realtime and reclamation checks. No file, device, editable timeline, random seek, graph scheduler or host is needed.
