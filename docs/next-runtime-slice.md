# Current task — restart visibility through composition

The [active milestone](roadmap.md#active-milestone--restart-visibility-through-composition) concerns restart requests from nested processors. Today a caller must drop a serial chain to inspect borrowed stages. A merge owns its wet runtime privately, so the enclosing processor cannot forward its restart request at all.

Read [architecture](architecture.md#realtime-and-failure-boundaries), [runtime](design/runtime.md) and [composition](design/composition.md). Trace `Processor::restart_requested`, `InstanceRuntime::restart_requested`, completed process hooks, frozen controls and reset before choosing the API.

- Demonstrate a child requesting restart after successful DSP. Expose enough information for a serial caller and a fixed embedded merge to forward that request without destroying the path or re-entering DSP. Keep reactivation decisions and resource reclamation outside the callback.
- Check sticky requests across later blocks and reset, failed paths, and pending, stale and adopted live replacements. Distinguish a live plan’s snapshot from an already latched outer runtime request. Do not change active latency or automatically adopt a plan on inspection.
- Verify bounded work and heap behavior separately. Use the embedded fixture in `crates/chassis-runtime/tests/support/linked_composition/live_latency.rs` and public serial and merge tests. Preserve the default runtime’s feature independence.

Record evidence in the owning design document, run applicable workspace checks and advance the roadmap and this task file.
