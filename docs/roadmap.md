# Roadmap

Chassis aims to serve audio software from a single effect to a full application. The first stable deliverable is smaller: **write a processor once, run it directly on caller-owned buffers, and export it as CLAP without changing its control or state semantics.** An application can supply its own engine. A plug-in need not adopt one.

## Current milestone — core release readiness

The [M4 baseline](design/sdk-baseline.md) qualified these workflows at `90dd4b6`. It covers fixed-resource processors (M1), controls and automation (M2), and prepared resources (M3). [Qualification](design/validation.md#m4-baseline--90dd4b6) shows what worked at that revision. It does not decide what future versions must preserve.

The [current plan](next-runtime-slice.md) starts with the compatibility review. Resolve breaking changes while the crates are pre-alpha. A change blocks the milestone if it prevents a supported workflow, makes a proposed guarantee untenable, or leaves that guarantee untested. Fix the gap or narrow the claim. Do not expand the feature set to demonstrate progress.

**Exit:** identify one candidate commit, document the supported configurations and exclusions, and record a decision for each [compatibility boundary](design/sdk-baseline.md#three-independent-compatibility-decisions) backed by the checks below. No unresolved blocker may remain for an included workflow. A readiness review can recommend staying pre-alpha. Declaring stability, choosing a version, publishing and setting commercial terms are separate decisions.

## Core stability gates

Apply these to the candidate. Reuse existing fixtures; add a probe only to answer an unresolved question.

1. **Consistent semantics.** Resolve known admission/state/resource contradictions. Successful framework-generated state must reload under the same schema and component policy. Define how admitted automation, coupled state, desired controls, and applied resources preserve that property; do not repair invalid state silently at save time.
2. **Portable processing contracts.** Specify trajectory domains and boundary anchors, supported event targeting, layout semantics, offline behavior, and failure transitions. Qualify typed gestures/control origins, observation and echo suppression without a window-system dependency. Use primary format contracts and bounded source-level probes to challenge CLAP-centric assumptions without requiring another production adapter.
3. **Closed resource lifecycles.** Qualify preparation, publication, adoption, supersession, cancellation, deactivation and unload. No last-owner destruction or waiting on the callback; no background result may revive retired instance state. Preparation required for repeatable offline output must not depend on wall-clock races.
4. **Usable, bounded authoring.** Exercise linked-channel/sidechain DSP, typed controls, direct embedding, and a resource-backed processor. Measure realistic parameter/event/channel workloads; document supported budgets and overload behavior rather than equating bounded work with negligible cost. Add helpers only where they remove demonstrated repeated work.
5. **Matching evidence.** Tie each result to its revision and scope. Runtime readiness requires the Rust, dependency, lifecycle, realtime and performance checks. CLAP readiness also requires adapter and package conformance. Only a named-host support claim requires automation, save/reopen, restart and delay compensation in that host. If a host exposes a runtime or adapter defect, reproduce it headlessly where possible and block the affected layer until fixed.
6. **Explicit compatibility decision.** Review the supported API/feature/platform matrix, error and resource limits, state/identity policy, versioned compatibility fixtures, compiler policy, and known exclusions. State the API and wire-format commitments separately. Stability, version milestones, publication, and commercial terms still require explicit decisions.

## Beyond the first stable core

The [architecture](architecture.md#layers-and-packages) keeps these capabilities optional. None is a prerequisite for core stability. Use a concrete workload to decide whether an addition removes work that unrelated callers would otherwise repeat.

### Composition and rendering

The first expansion to evaluate is sharing a setup-time serial chain between sequential offline rendering and streaming. Compare against the [caller-owned examples](design/validation.md#offline-edit-and-stateful-chain-at-7ec480b). Check timed edits, independent instance state, short final blocks and failure recovery. Verify callback bounds separately from offline throughput.

If both callers benefit, test a parallel merge with unequal latency, aligned impulses, sidechains, draining and off-thread retirement. Exercise an event source before generalizing audio routing. Keep third-party hosting, editable graphs and scheduling out of the simple path.

### DSP and analysis

Keep kernels usable without components. Add a shared operation when callers agree on its semantics and a reference can check numerical accuracy and resource use. Review existing libraries and [dependency policy](dependencies.md) before adopting a numerical backend.

### Plug-in deployment

VST3 is the next format to evaluate, not a condition of CLAP support. Compare the [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) against automation, state, layout, restart, packaging and licensing requirements. Qualify each new format, editor integration and named host independently.

### Audio applications

Buffer rendering needs no device or media stack. Add file I/O, device playback or third-party hosting independently, with explicit failure, recovery and teardown behavior. Exporting a plug-in does not qualify hosting one. Applications own timelines, documents, undo, creative policy and UX.
