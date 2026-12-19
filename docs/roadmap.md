# Roadmap

Build a modular Rust SDK for audio software. A developer should be able to use a kernel on samples, embed one processor, combine processors in an application, or deploy a plug-in without adopting the rest of Chassis. The [architecture](architecture.md#layers-and-packages) defines those boundaries.

## Where implementation stands

The [M4 baseline](design/sdk-baseline.md) qualified component authoring, direct embedding and CLAP export at `90dd4b6`. Keep those workflows working as the pre-alpha APIs evolve. [Sample measurements](design/measurement.md) also work independently. Neither a stability declaration nor a broader DSP catalog is needed to continue development.

The pre-alpha [composition paths](design/composition.md) provide reusable serial stage routing, setup-prepared scratch, a parallel dry/wet merge with matched replacement compensation, explicit control/native-note routes and one caller stereo sidechain route. They are outside the M4 baseline. The [sequential driver](design/composition.md#block-delivery) handles block positions, last-block sizing, latency trimming and bounded tail draining. Applications supply buffers and processing calls.

## Active milestone — reuse note routes across resets

The [current task](next-runtime-slice.md) is to reset an instrument between independent passes while keeping its prepared note routing and event storage. Keep transport and musical policy outside the runtime.

## Completed milestone — restart visibility through composition

[Serial and parallel paths](design/composition.md) expose child restart requests without releasing stage borrows, entering DSP or adopting pending replacements.

## Completed milestone — serial chain reuse across resets

[Serial chains](design/composition.md#serial-chain) now reset borrowed stages in place while retaining routes and scratch. A partial reset poisons the chain.

## Completed milestone — fixed merge without shared publication

[Fixed stereo merges](design/composition.md#parallel-stereo-merge) run in the default runtime. Only live replacement requires shared preparation.

## Completed milestone — parallel merge tail reporting

[Fixed and live merges](design/composition.md#parallel-stereo-merge) expose completed tail bounds. Embedded callers no longer need to infer the wet tail from latency.

## Completed milestone — prepared delay compensation

[Fixed stereo compensation](design/composition.md#fixed-stereo-compensation) aligns independent sources and the dry branch of a merge. Neither a compensation component nor a second stereo merge scratch buffer is required.

## Completed milestone — independent source tails

[Unequal finite tails](design/composition.md#independent-source-tails) match separately rendered branches and hand-placed impulses. The earlier source can determine the last audible frame even after accounting for silence already processed.

## Completed milestone — alternate renders through shared processing

[Alternate renders](design/composition.md#alternate-renders) reuse only unchanged prefix history. Local repair and source exclusion match fresh renders through linked compression. Subtracting the isolated stem after the bus does not.

## Completed milestone — short PCM gap repair

[Four-point cubic interpolation](design/repair.md) reconstructs one to four caller-selected samples from finite neighbors. It can overshoot and cannot recover hidden transients. Detection, audition and approval stay outside the SDK.

## Completed milestone — automation across render and streaming blocks

[Shared ramp projection](design/composition.md#block-delivery) clips source segments for sequential rendering and independently scheduled blocks, including padded callbacks. The embedded compressor matches a sample reference under both schedules.

## Completed milestone — stateful DSP in a component

The [embedded compressor](design/authoring-api.md#embedded-compressor) matches standalone stereo processing with timed wet/dry changes. Reset and reactivation retain the completed control while clearing gain history.

## Completed milestone — stateful preview checkpoints

[Caller-owned checkpoints](design/composition.md#stateful-preview-checkpoints) shorten replay for independent EQ and compressor paths. Earlier edits invalidate affected history. No runtime snapshot or persistence API is implied.

## Completed evaluation — mixed-rate source alignment

[Fixed-ratio conversion](design/rate-conversion.md) can remain in the application. An impulse sweep identified a block-size-dependent timing discrepancy and verified an aligned 44.1 → 48 kHz configuration.

## Completed milestone — spectral preview equivalence

The [bounded preview example](design/spectral.md#bounded-previews) matches full-render crops for frame-local edits. It uses the existing transform without moving source selection or mask policy into the SDK.

## Completed milestone — spectral reconstruction

[Optional short-time processing](design/spectral.md) shares framing between analysis and overlap-add reconstruction. Tests cover calibrated energy, phase, both edges and complementary edits.

## Completed milestone — fixed compressor

The [standalone compressor](design/dynamics.md) processes mono and linked stereo streams. Replaying a transient before a selection reproduces the gain history of the full render.

## Completed evaluation — integrated loudness

[Direct use of an established meter](design/measurement.md#integrated-loudness) covers completed mono and stereo programs. No SDK dependency or wrapper is required.

## Completed milestone — inter-sample peak measurement

The [8× estimate](design/measurement.md#inter-sample-peak-estimate) supports completed streams and running per-channel measurements. It is distinct from sample peak and does not claim meter certification.

## Completed milestone — fixed peaking EQ

The [standalone peaking filter](design/equalization.md) processes independent sample streams with fixed settings. The application chooses bands and owns [placement, alignment policy and summing](architecture.md#composition-and-execution).

## Completed milestone — composition and rendering

The [independent callers](design/composition.md#independent-callers) exercise both application scheduling and processing embedded inside another processor.

| Step | What the SDK should do | How to tell it works |
| --- | --- | --- |
| 1. Serial processing — done | Prepare a chain at setup and run it on caller-owned blocks. Keep each instance’s state and history separate. | [`SerialChain`](design/composition.md) is used by the chain fixture and example. Offline and callback callers share routing code; timed edits, short blocks and no callback allocation are checked. |
| 2. Parallel paths — done | Split and merge audio, compensate unequal latency and prepare replacements off the callback. | [`StereoMergePlan`](design/composition.md#parallel-stereo-merge) swaps matched branches and compensation atomically. Impulses, stale and failed publications, two post-switch blocks, callback allocation and off-audio retirement are checked. |
| 3. Native note and control routing — done | Route timed controls to repeated instances and native note events from a source to an instrument. Exercise a sidechain before generalizing port routing. | [`ParameterRoutes`](design/composition.md#control-note-and-sidechain-routes) isolate repeated instances; [`RoutedInstance`](design/composition.md#control-note-and-sidechain-routes) preserves note identity, offsets, ordering and sink bounds; explicit sidechain routing is validated. MIDI remains native runtime input. |
| 4a. Prepared timing — done | Let a scheduler inspect an active instance or borrowed chain without owning its stages. | Verify rate, frame ceiling, summed latency and changing tail bounds without processing or releasing the chain. |
| 4b. Sequential rendering — done | Drive one instance or a prepared chain from buffers. Translate positions, handle the last block and drain according to caller limits. | Equivalent block partitions produce the expected audio, length and final state. Cover latency trimming, cancellation and bounded handling of infinite tails without a device or wall clock. |

**Milestone exit:** the [independent-input example](../crates/chassis-runtime/examples/aligned_inputs.rs) shares processing and alignment between schedulers while the caller owns placement and summing. A fixed embedded merge processes and resets both branches without callback allocation, replacement or destruction. These checks do not qualify a plug-in format or host.

## Supporting work and later milestones

Fix a core defect when it blocks a workflow. Extract a runtime-independent DSP operation when the implementation needs it and the semantics are reusable. Otherwise continue the sequence above. Do not turn a list of possible capabilities into parallel implementation queues.

### DSP and analysis

Check numerical accuracy against an independent reference and document setup, allocation and callback costs. Keep batch and streaming use independent of component state. Review existing libraries and [dependency policy](dependencies.md) before adopting a numerical backend.

Use [per-bin energy](design/spectral.md#energy-and-phase) for band measurements. Keep band choices, report layout and channel aggregation in the application.

### Audio applications

Possible integrations include file decoding and encoding, third-party plug-in hosting, and device streaming with rate changes, underruns, recovery and teardown. For a DAW workload, first identify where scheduling independent sources or aligning paths requires duplicated execution logic. Do not assume a built-in graph or a particular mixer layout. Keep third-party hosting separate from plug-in export. Decide which integration to implement first from a concrete application workflow; none is required for the active milestone.

### Plug-in deployment

VST3 is the next format to evaluate, not a condition of CLAP support. Compare the [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) against automation, state, layout, restart, packaging and licensing requirements. Qualify each new format, editor integration and named host independently.

## Future compatibility decisions

The [SDK baseline](design/sdk-baseline.md#core-stability-gates) records what a future stability claim would require. These checks are not the next implementation milestone.
