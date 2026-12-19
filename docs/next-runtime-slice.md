# Current task — reuse note routes across resets

The [active milestone](roadmap.md#active-milestone--reuse-note-routes-across-resets) concerns independent passes over a routed instrument. `RoutedInstance` borrows the runtime exclusively and exposes read-only inspection. Today resetting a voice between passes requires dropping the route and reconstructing its mapping and scratch.

Read [architecture](architecture.md#realtime-and-failure-boundaries), [runtime](design/runtime.md), [composition](design/composition.md) and [events](design/events-transport.md). Trace `crates/chassis-runtime/src/composition/routing.rs`, `tests/routing.rs` and `tests/instrument_runtime.rs` under that crate.

- Exercise a held voice across a pass boundary. Compare explicit reset and reuse with a fresh activation using the same completed controls. Retain note destinations, event limits and setup storage without exposing unrestricted mutable access to the borrowed runtime.
- Verify silence after reset, new routed events, output order, tail updates, capacity rejection and failed activation behavior. Distinguish runtime reset from synthesizing note-off events or seeking a transport. Check heap behavior separately.
- Keep the operation independent of shared publication. Do not introduce a sequencer or musical policy.

Record the decision and evidence in the owning design document, run applicable workspace checks and advance the roadmap and this task file.
