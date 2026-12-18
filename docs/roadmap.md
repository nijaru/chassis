# Roadmap

Build a modular Rust SDK for audio software. A developer should be able to use a kernel on samples, embed one processor, combine processors in an application, or deploy a plug-in without adopting the rest of Chassis. The [architecture](architecture.md#layers-and-packages) defines those boundaries.

## Where implementation stands

The [M4 baseline](design/sdk-baseline.md) qualified component authoring, direct embedding and CLAP export at `90dd4b6`. Keep those workflows working as the pre-alpha APIs evolve. [Sample measurements](design/measurement.md) also work independently. Neither a stability declaration nor a broader DSP catalog is needed to continue development.

The [chain and offline examples](design/validation.md#offline-edit-and-stateful-chain-at-7ec480b) already produce correct audio. **The caller still implements the routing, block scheduling and latency alignment.** Moving that repeated work into optional SDK code is the next milestone.

## Active milestone — composition and rendering

Implement in order, starting with the [current task](next-runtime-slice.md). Each step should leave a usable public path and a reference check for the next step.

| Step | What the SDK should do | How to tell it works |
| --- | --- | --- |
| 1. Serial processing | Prepare a chain at setup and run it on caller-owned blocks. Keep each instance’s state and history separate. | Offline and callback callers share the same routing code. Compare timed edits and short blocks against an independent sample reference. |
| 2. Parallel paths | Split and merge audio, compensate unequal latency and prepare replacements off the callback. | Impulses align. Failed preparation preserves the old path; successful replacement switches compensation with the plan and retires resources off audio. |
| 3. Event and control routing | Route timed controls to repeated instances and events from a source to an instrument. Exercise a sidechain before generalizing port routing. | Preserve sample offsets, ordering and identity. Test unsupported routes and explicit capacity failures. |
| 4. Sequential rendering | Drive one instance or a prepared chain from buffers. Translate positions, handle the last block and drain according to caller limits. | Equivalent block partitions produce the expected audio, length and final state. Cover latency trimming, cancellation and bounded handling of infinite tails without a device or wall clock. |

**Milestone exit:** an application can render and stream the same processing description with independent instances, without duplicating routing or compensation. Demonstrate this through public APIs. Verify callback work and reclamation separately from offline correctness. Keep timeline, edit history, transport policy and render choices with the caller.

## Supporting work and later milestones

Fix a core defect when it blocks a workflow. Extract a runtime-independent DSP operation when the implementation needs it and the semantics are reusable. Otherwise continue the sequence above. Do not turn a list of possible capabilities into parallel implementation queues.

### DSP and analysis

Check numerical accuracy against an independent reference and document setup, allocation and callback costs. Keep batch and streaming use independent of component state. Review existing libraries and [dependency policy](dependencies.md) before adopting a numerical backend.

### Audio applications

Build on buffer rendering for optional file decoding and encoding. Exercise streaming on a real device with rate changes, underruns, recovery and teardown. Keep third-party hosting separate from plug-in export. Decide which integration to implement first from a concrete application workflow; none is required for the active milestone.

### Plug-in deployment

VST3 is the next format to evaluate, not a condition of CLAP support. Compare the [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) against automation, state, layout, restart, packaging and licensing requirements. Qualify each new format, editor integration and named host independently.

## Core stability gates

These criteria apply when evaluating a future stability claim. They do not schedule a release review or freeze the API during implementation. See the [separate source, state and host-session decisions](design/sdk-baseline.md#three-independent-compatibility-decisions).

1. **Consistent semantics.** Resolve known admission/state/resource contradictions. Successful framework-generated state must reload under the same schema and component policy. Define how admitted automation, coupled state, desired controls, and applied resources preserve that property; do not repair invalid state silently at save time.
2. **Portable processing contracts.** Specify trajectory domains and boundary anchors, supported event targeting, layout semantics, offline behavior, and failure transitions. Qualify typed gestures/control origins, observation and echo suppression without a window-system dependency. Use primary format contracts and bounded source-level probes to challenge CLAP-centric assumptions without requiring another production adapter.
3. **Closed resource lifecycles.** Qualify preparation, publication, adoption, supersession, cancellation, deactivation and unload. No last-owner destruction or waiting on the callback; no background result may revive retired instance state. Preparation required for repeatable offline output must not depend on wall-clock races.
4. **Usable, bounded authoring.** Exercise linked-channel/sidechain DSP, typed controls, direct embedding, and a resource-backed processor. Measure realistic parameter/event/channel workloads; document supported budgets and overload behavior rather than equating bounded work with negligible cost. Add helpers only where they remove demonstrated repeated work.
5. **Matching evidence.** Tie each result to its revision and scope. Runtime readiness requires the Rust, dependency, lifecycle, realtime and performance checks. CLAP readiness also requires adapter and package conformance. Only a named-host support claim requires automation, save/reopen, restart and delay compensation in that host. If a host exposes a runtime or adapter defect, reproduce it headlessly where possible and block the affected layer until fixed.
6. **Explicit compatibility decision.** Review the supported API/feature/platform matrix, error and resource limits, state/identity policy, versioned compatibility fixtures, compiler policy, and known exclusions. State the API and wire-format commitments separately. Stability, version milestones, publication, and commercial terms still require explicit decisions.
