# Current task — parallel merge and latency compensation

Implement [step 2 of composition and rendering](roadmap.md#active-milestone--composition-and-rendering). The [serial path](design/composition.md) now handles ordered stages. Callers still implement parallel dry/wet routing, latency alignment and prepared replacement in the [live latency fixture](../crates/chassis-runtime/tests/support/linked_composition/live_latency.rs).

## Start from the working caller

Read the [composition contract](design/composition.md), [architecture composition](architecture.md#composition-and-execution), and [runtime services](design/runtime-services.md). The fixture prepares a `MergePlan` off the callback, publishes a complete plan, compensates the dry path for the wet latency, and retires displaced plans off audio. Its delayed branch is reset on replacement; this is alignment and publication, not a seamless graph edit.

## Implement and verify

- Add an optional public path for one stereo dry branch and one stereo processed branch of ordinary runtime instances. The prepared merge owns the wet branch's instance, dry latency compensation and any scratch. Validate unequal branch latency and stereo main I/O before publication. Keep serial-only and single-instance callers unaffected.
- Prepare a complete replacement with fresh branch histories, matching compensation and an explicit revision off the callback. Publish it over a bounded single-producer/single-consumer handoff. The callback adopts at most one whole plan. A failed or stale preparation cannot replace the live plan or mix latency and compensation from different revisions. The callback hands displaced storage to the caller for off-audio destruction; it must not drop the last owner.
- Keep the independent timed dry/wet oracle. Drive the same public merge offline and in callback mode with unequal latency and short final blocks. Exercise a failed replacement, an edit while preparation is blocked, a superseded worker result, sample-aligned impulses and two consecutive blocks after a switch. Document that histories reset and that this does not prove concurrent live reconciliation or continuous history.
- Measure callback allocation/deallocation, stack/work bounds and off-audio destruction. Record the public contract and exact checks in [composition](design/composition.md).

Reproduce the reference before changing it:

```sh
cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition
```

**Done when** the fixture uses the public merge for its wet branch, dry compensation and plan handoff; its old/new latency oracle and destruction checks pass through that path; and callback work is bounded without allocation or last-owner reclamation. Record the checks and advance this file to event and control routing. Keep general graphs, scheduling, editing timelines, render drivers and plug-in hosting out of this slice.
