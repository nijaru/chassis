# Current execution plan

**Target: M4, the component core.** Before accepting the [candidate SDK baseline](design/sdk-baseline.md), check that applications can build above the runtime and use DSP below it. The [architecture](architecture.md) sets ownership; the [roadmap](roadmap.md#core-stability-gates) sets the exit criteria. This plan does not approve compatibility, a release or new packages.

Keep the demonstrated [fixed-resource](design/validation.md#fixed-resource-execution-costs-and-m1-exit--2026-11-12), [control](design/validation.md#bounded-clap-product-controls-and-m2-exit--2026-11-13) and [resource](design/validation.md#prepared-resource-shutdown-and-m3-exit--2026-11-30) behavior. These results apply to their recorded revisions. Keep the [audited Clack pin](research/clack-pinned-adapter-audit.md).

## 1. Show a complete offline edit

Start with [embedded gain](../crates/chassis-runtime/examples/embedded_gain.rs). Keep the single-block introduction small. Add a runnable multi-block example using public Rust APIs and caller-owned slices. Reuse the [trim reference](design/validation.md#cross-format-differential-gate) for the oracle rather than creating another automation model. No device, file format or CLAP dependency is needed.

- Resolve a stable parameter key in the bound schema. Inspect the typed domain and use the component's text policy. Distinguish displayed percent, plain gain and normalized coordinate. Restore the starting CHSS preset before activation; do not infer lost source coordinates from formatted text.
- Clip each source segment to the actual block. For the reference ramp, set the coordinate at local frame zero, then supply the endpoint at the last covered frame if later. Check the sample at every boundary, not just the final value. A missing anchor can change the audio while preserving final state.
- Compare fresh renders under the reference partitions and a one-frame final block. Require exact stereo samples and final control/state for this fixture. Include a negative check that detects misplaced automation. Run the example in CI or cover its execution path in a test.
- Separately use a delayed impulse to show activation latency, finite tail, silence after EOF and caller-selected trimming. Contrast uninterrupted draining with a fresh preset restore. Document the need for a cutoff on infinite tails. Reuse existing latency and tail coverage where sufficient.

**Decision:** if the edit works through public APIs, ship the example without adding a renderer API. Record any operation that proved impossible, not just verbose.

## 2. Test a kernel outside the runtime

Use a small channel measurement on borrowed samples, first as a batch analysis and then incrementally during the offline edit. No component, dummy output, schema or activation for the analyzer. Check known channel peaks, uneven partitions, reset and end-of-input. Define behavior for empty and non-finite input. Keep measurement separate from a product's gain decision.

Compare ordinary Rust slices with available public buffer operations. Identify any dependency on runtime-only types, avoidable copies or duplicated numerical policy. A local function is a valid result. Extract a foundation only if the two callers need the same semantics and the extraction improves on the local version.

## 3. Assemble a heterogeneous chain

Build a consumer outside the runtime using the public surface. Start from the [linked workload](../crates/chassis-runtime/tests/support/linked_composition.rs) and [live merge](design/validation.md#live-parallel-merge-in-a-direct-embedding). Those fixtures do not establish a general chain API.

1. Select gain and delay stages at setup from a caller-owned list. Repeat one type with different state. Use a closed enum or typed routing first. Resolve controls by instance and stable key; reject an unsupported connection before starting. Check state isolation and event offsets against independently calculated samples.
2. Feed the same configuration to fresh offline and callback-style runs with different block partitions. Exercise a short final block and a dry/wet merge. Compare aligned impulses, automation, drain and output length. Keep transport positions distinct from buffer indices. Test failed latency reconfiguration without displacing the valid plan.
3. Count allocations and frees in the callback path; inspect work bounds and reclamation separately. Compare with typed direct calls before proposing type erasure. A simulated callback does not qualify a device. Do not introduce a graph compiler or second processor trait to run the probe.

**Decision:** distinguish a missing runtime operation from routing that belongs in optional composition. If a closed enum is the only obstacle, show a caller that genuinely needs an open set of types before changing dispatch.

## 4. Resolve findings at their owner

For each issue retain a minimal failing caller, the simplest application-side alternative, a second use and a regression check. Classify it as a core blocker, an optional SDK capability, a documentation problem or application policy. Include findings that need no change.

- Compare a generic control client with a component-aware one. Can both obtain the required meaning without parsing display strings? Test two controls with the same numerical range but different meanings before proposing machine-readable units.
- Trace absolute source positions through block offsets and latency compensation. Introduce shared time types only for demonstrated conversion or domain mistakes. Do not encode project timelines in the runtime.
- Fix correctness or ownership failures before freezing the affected API. Migrate callers and update the owning contract together. Keep later work in the [roadmap](roadmap.md#phase-2--foundations-and-composition), not in the M4 support claim.

## 5. Qualify and review the declared core

Consolidate the consumer results with the [candidate review](design/validation.md#candidate-compatibility-review). Preserve the [matched cost checks](design/validation.md#constant-span-cursor-evaluation--2026-11-30), including changing controls, topology, alias and trajectory cases. Refresh the [headless gates](design/validation.md#automated-headless-gates), relevant concurrency, unload and unsafe checks, packaged CLAP validator/fuzz and supported [host scenarios](design/validation.md#reaper-786-candidate-refresh) on the chosen candidate. Record revision, platform, toolchain, exclusions and failures in validation.

Use the existing [cross-format evidence](design/validation.md#cross-format-differential-gate) to challenge changed contracts. The wrapper screen, native VST3 processing and recall probes, and macOS output probe do not establish production support. Repeat affected comparisons against the same preset, signal and source trajectory. Require exact results for identical arithmetic and justified tolerances for conversion. Keep host automation on recall, device recovery and backend selection separate.

Decide [Rust source, CHSS and host sessions](design/sdk-baseline.md#three-independent-compatibility-decisions) independently. Keep exact pins until approval. Retain unchanged consumer sources and dependency resolution, independent historical bytes and the writer's project and media for any cross-build host claim. Same-build reopen is not an upgrade test.

After the review, use the two strongest consumer cases to choose the first reusable foundation and composition work. No production higher layer is required for M4.
