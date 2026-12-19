# Roadmap

Build a modular Rust SDK for audio software. A developer should be able to use a kernel on samples, embed one processor, combine processors in an application, or deploy a plug-in without adopting the rest of Chassis. The [architecture](architecture.md#layers-and-packages) defines those boundaries.

## Where implementation stands

The [M4 baseline](design/sdk-baseline.md) qualified component authoring, direct embedding and CLAP export at `90dd4b6`. Keep those workflows working as the pre-alpha APIs evolve. [Sample measurements](design/measurement.md) also work independently. Neither a stability declaration nor a broader DSP catalog is needed to continue development.

The pre-alpha [composition paths](design/composition.md) provide reusable serial stage routing, setup-prepared scratch, a parallel dry/wet merge with matched replacement compensation, explicit control/native-note routes and one caller stereo sidechain route. They are outside the M4 baseline. The [sequential driver](design/composition.md#block-delivery) handles block positions, last-block sizing, latency trimming and bounded tail draining. Applications supply buffers and processing calls.

## Active milestone — composition and rendering

Steps 1–4 are implemented. Independent inputs now agree across offline and caller-scheduled processing. The [current task](next-runtime-slice.md) is to close the reset gap found when embedding a prepared merge.

| Step | What the SDK should do | How to tell it works |
| --- | --- | --- |
| 1. Serial processing — done | Prepare a chain at setup and run it on caller-owned blocks. Keep each instance’s state and history separate. | [`SerialChain`](design/composition.md) is used by the chain fixture and example. Offline and callback callers share routing code; timed edits, short blocks and no callback allocation are checked. |
| 2. Parallel paths — done | Split and merge audio, compensate unequal latency and prepare replacements off the callback. | [`StereoMergePlan`](design/composition.md#parallel-stereo-merge) swaps matched branches and compensation atomically. Impulses, stale and failed publications, two post-switch blocks, callback allocation and off-audio retirement are checked. |
| 3. Native note and control routing — done | Route timed controls to repeated instances and native note events from a source to an instrument. Exercise a sidechain before generalizing port routing. | [`ParameterRoutes`](design/composition.md#control-note-and-sidechain-routes) isolate repeated instances; [`RoutedInstance`](design/composition.md#control-note-and-sidechain-routes) preserves note identity, offsets, ordering and sink bounds; explicit sidechain routing is validated. MIDI remains native runtime input. |
| 4a. Prepared timing — done | Let a scheduler inspect an active instance or borrowed chain without owning its stages. | Verify rate, frame ceiling, summed latency and changing tail bounds without processing or releasing the chain. |
| 4b. Sequential rendering — done | Drive one instance or a prepared chain from buffers. Translate positions, handle the last block and drain according to caller limits. | Equivalent block partitions produce the expected audio, length and final state. Cover latency trimming, cancellation and bounded handling of infinite tails without a device or wall clock. |

**Milestone exit:** the [independent-input example](../crates/chassis-runtime/examples/aligned_inputs.rs) shares processing and alignment between schedulers while the caller owns placement and summing. An outer processor can run a fixed prepared merge without the renderer. Before closing this milestone, demonstrate that resetting the outer activation discards both branches' history without replacement, allocation or destruction. Keep callback and reclamation evidence distinct from offline correctness and plug-in format support.

## Supporting work and later milestones

Fix a core defect when it blocks a workflow. Extract a runtime-independent DSP operation when the implementation needs it and the semantics are reusable. Otherwise continue the sequence above. Do not turn a list of possible capabilities into parallel implementation queues.

### DSP and analysis

A fixed peaking EQ is a concrete consumer need, not an available API or a prerequisite for the reset work. Evaluate it as a standalone filter on caller-owned samples, with independent history per channel. Verify the response against a numerical reference and compare whole-buffer processing with partitioned blocks. The application chooses settings and owns [source placement, alignment policy and summing](architecture.md#composition-and-execution).

Check numerical accuracy against an independent reference and document setup, allocation and callback costs. Keep batch and streaming use independent of component state. Review existing libraries and [dependency policy](dependencies.md) before adopting a numerical backend.

### Audio applications

Possible integrations include file decoding and encoding, third-party plug-in hosting, and device streaming with rate changes, underruns, recovery and teardown. For a DAW workload, first identify where scheduling independent sources or aligning paths requires duplicated execution logic. Do not assume a built-in graph or a particular mixer layout. Keep third-party hosting separate from plug-in export. Decide which integration to implement first from a concrete application workflow; none is required for the active milestone.

### Plug-in deployment

VST3 is the next format to evaluate, not a condition of CLAP support. Compare the [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) against automation, state, layout, restart, packaging and licensing requirements. Qualify each new format, editor integration and named host independently.

## Future compatibility decisions

The [SDK baseline](design/sdk-baseline.md#core-stability-gates) records what a future stability claim would require. These checks are not the next implementation milestone.
