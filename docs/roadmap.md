# Roadmap

Chassis should let a Rust developer use a numerical kernel directly, embed it in a larger application or deploy it as a plug-in. A caller should pay for the layers it uses. The [architecture](architecture.md) defines those boundaries; the [SDK baseline](design/sdk-baseline.md) and [validation record](design/validation.md) distinguish implemented behavior from compatibility and support commitments.

## Active milestone — observable dynamics

A developer building a compressor meter needs to know how much reduction the detector applied, including when the input is silent or the output is mixed fully dry. The [standalone compressor](../crates/chassis-dsp/src/dynamics.rs) already maintains that value. The [independent consumer](../crates/chassis-dsp/examples/linked_compressor.rs) instead divides a known nonzero output by its input and takes a logarithm. This cannot recover the value from silence. The [embedded insert](../crates/chassis-runtime/examples/embedded_compressor.rs) deliberately continues detection even when the wet contribution is zero.

[Next task](next-runtime-slice.md): expose the current gain reduction in dB from the existing detector. Finish when an independent DSP-only caller can follow attack and release through silence without advancing the detector, adding storage or changing rendered samples. Keep display smoothing, peak hold and cross-thread delivery out of the kernel.

## Why the priority changed

The [foundation review](design/validation.md#sdk-foundation-review) found that the last 23 commits through `5704ae1` improved consumer evidence without changing the library sources. That work answered a substantial question: a caller can [combine DSP and runtime outside the workspace](design/validation.md#independent-offline-application), reconstruct [stateful selections](design/validation.md#compressor-before-automated-echoes) and [stage output](design/validation.md#staged-file-export) without a Chassis project model. Keep those checks as regressions. Further variations need a new failure or a missing capability.

The [mixed-rate checks](design/validation.md#mixed-rate-clip-boundaries) establish frame ownership, not audio conversion. A converter comparison would answer a different question. Reopen it when a caller needs mixed-rate PCM and can specify quality, delay, memory and seek requirements. Compare existing libraries before owning an algorithm or adding a dependency.

## Architecture assessment

| Boundary | Evidence and decision |
| --- | --- |
| Standalone DSP and analysis | [EQ](design/equalization.md), [dynamics](design/dynamics.md), [meters](design/measurement.md) and optional [spectral processing](design/spectral.md) have distinct state and delivery rules. Keep direct slice and frame calls. A mandatory processor trait would make whole-program measurement and variable-output transforms imitate an insert. Improve the actual missing operations below. |
| Runtime and composition | [Admission and failure](design/runtime.md#processing) distinguish retryable input from damaged DSP. [Prepared resources](design/runtime-services.md) have separate publication and reclamation rules. Keep one owner of active history. An export checkpoint of a known kernel does not justify serializing live components or moving timeline and file policy into the runtime. |
| Authoring | [Typed controls and stereo traversal](design/validation.md#linked-stereo-transform) reduce repeated validation and lane handling. Absolute event windows still require caller code in the [embedded compressor](../crates/chassis-runtime/examples/embedded_compressor.rs) and [export](../crates/chassis-runtime/examples/support/source_tails.rs). The latter coalesces plain sets; the [mixed router](design/composition.md#ordered-mixed-steps) preserves destination order. Share offset calculation only where ordering, overflow and retry semantics agree. |
| Realtime and performance | Heap probes and [useful-DSP benchmarks](design/validation.md#realtime-allocation-and-performance) cover specific workloads. They do not establish worst-case deadlines. The [layout trial](design/validation.md#planar-stereo-chain) and [routing measurements](design/validation.md#mixed-execution-cost-isolation) do not justify a new buffer model or scheduler. Profile a failing workload before changing either. |
| Media and devices | [Independent schedules](design/media-execution.md#independent-schedules) demonstrate why skipping a display update must not skip audio. Keep time conversion independent of transport and device clocks. These simulations do not qualify a live device, graphics backend or host. |

## After the active milestone

Work on one outcome at a time. A reproduced correctness defect takes precedence. The priorities below are ordered by consequence and reuse; the implementation choices remain open.

1. **Make terminal plug-in failure actionable.** The [runtime](../crates/chassis-runtime/src/runtime.rs) refuses further DSP after a processor failure. The [CLAP adapter](../crates/chassis-clap/src/lib.rs) maps a returned processing error to the same status as rejected input, and reset has no return status. The [panic tests](../crates/chassis-clap/tests/host_panic_containment.rs) show recovery after explicit reactivation, not how the host learns it is needed. Decide when the adapter should request a restart and when to stay failed. Test returned errors, contained panics, deferred or ignored requests and repeated calls against a counting host. Preserve off-audio destruction and avoid restart loops. A host request is not evidence of recovery.
2. **Let spectral consumers stop on failure.** [Transform](../crates/chassis-dsp/src/spectral.rs) can emit multiple hops per call. Its output callback cannot propagate an encoder or sink error. A captured error flag can suppress writes but cannot stop the remaining work. Define a fallible path for normal input and final overlap, with explicit discard or recovery, no callback after the first error, bounded storage and identical successful output. Do not add file types to DSP.
3. **Extend reusable dynamics beyond self-detection.** The runtime can [route a sidechain](../crates/chassis-runtime/tests/support/linked_composition.rs), but the standalone compressor derives its detector from the samples it changes. Assess a keyed compressor with independent program and detector signals. Require one detector update per frame, agreement with self-detection when inputs match, preserved stereo balance and a direct caller that needs no component. Keep routing outside DSP.
4. **Reduce export setup mistakes without silently breaking consumers.** A [main-only declaration](design/authoring-api.md) can compile with the default sidechain mapping and fail at initialization. Compare explicit mapping against earlier validation. The [unchanged M4 consumer](design/validation.md#sdk-upgrade-rehearsal) relies on the default. Preserve it or make a deliberate compatibility decision; never change stable host IDs to infer a topology. Check main-only, sidechain, instrument and event-only exports.

At each milestone, record what a caller can now do, what it costs and which failure cases remain. Re-rank the next outcome against actual callers. Do not turn every uncovered edge case into another example project.

## Shared core stability

Keep the [isolated consumers](design/validation.md#isolated-core-consumers), default and optional feature checks, numerical references, partition equivalence and failure-path heap probes. Preserve [historical state fixtures](design/state-format.md) independently of Rust source compatibility. Before a stability claim, review the [core gates](design/sdk-baseline.md#core-stability-gates): supported platforms and features, resource budgets and overload behavior, state migrations, source compatibility and documented exclusions. A green workspace does not settle any release decision.

## Plug-in deployment

Maintain the [external CLAP walkthrough](design/validation.md#external-walkthrough-gate) and [two isolated native VST3 exports](design/validation.md#two-vst3-exports) as regression consumers. Keep the reviewed Clack revision. Resume VST3 expansion only with a distribution need and [declaration admission](research/vst3-deployment.md). Qualify format conformance, editor integration and named hosts separately. The [REAPER smoke](design/validation.md#reaper-786-candidate-refresh) applies to its CLAP candidate only.
