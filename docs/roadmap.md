# Roadmap

Build a modular Rust SDK for audio, visual and control processing. Audio is the first execution domain. A developer should be able to use a kernel on samples, embed one processor, combine processors in an application, or deploy a plug-in without adopting the rest of Chassis. The [architecture](architecture.md#layers-and-packages) defines those boundaries.

## Active milestone — independent audio and visual progress

The [headless proof](design/media-execution.md) established exact timing on a shared origin. Next, [test independent producer and presentation schedules](next-runtime-slice.md). Completion means a stalled display cannot delay audio or make a pre-seek measurement appear after a seek. Prove this without a graphics backend before choosing a queue or public graph interface.

Keep real audio workflows as the main source of DSP and deployment requirements. This milestone tests an architectural risk early, not a prerequisite for fixing audio defects.

## Available today

- **Media foundations:** [rational time conversion](../crates/chassis-time), [standalone controls and state](design/component-schema.md#semantic-controls-versus-audio-topology) and [time-stamped spectral windows](design/spectral.md#window-positions). No live AV synchronization or GPU support is implied.
- **Standalone DSP:** [meters](design/measurement.md), [gain envelopes](design/gain.md), [peaking EQ](design/equalization.md), [compression](design/dynamics.md), [short-gap interpolation](design/repair.md) and optional [spectral processing](design/spectral.md). These work without a component.
- **Execution:** [direct embedding](design/authoring-api.md#embedded-compressor), [serial and parallel composition](design/composition.md), [routing](design/composition.md#control-note-and-sidechain-routes) and [sequential rendering](design/composition.md#block-delivery). Applications own scheduling, independent source placement and summing. See [composition checks](design/composition.md#verification) for coverage.
- **Deployment:** the [M4 baseline](design/sdk-baseline.md) qualified component authoring, direct embedding and CLAP export at `90dd4b6`. It does not qualify later revisions, composition or named hosts.

## Supporting work and later milestones

Fix a core defect when it blocks a workflow. Extract a runtime-independent DSP operation when the implementation needs it and the semantics are reusable. Leave application-only backend selection, project policy and integration recipes with their consumers. Do not turn a list of possible capabilities into parallel implementation queues.

### DSP and analysis

Check numerical accuracy against an independent reference and document setup, allocation and callback costs. Keep batch and streaming use independent of component state. Review existing libraries and [dependency policy](dependencies.md) before adopting a numerical backend.

Use [per-bin energy](design/spectral.md#energy-and-phase) for band measurements. Keep band choices, report layout and channel aggregation in the application.

### Audio applications

Possible integrations include file decoding and encoding, third-party plug-in hosting, and device streaming with rate changes, underruns, recovery and teardown. For a DAW workload, first identify where scheduling independent sources or aligning paths requires duplicated execution logic. Do not assume a built-in graph or a particular mixer layout. Keep third-party hosting separate from plug-in export. Decide which integration to implement first from a concrete application workflow.

### Visual processing and synchronization

After independent progress is proven, compare a stateful, two-input CPU compositing reference with a small optional GPU implementation. Test image format and color interpretation, alpha, history, variable timestamps, resize, device loss and in-flight retirement before standardizing texture ownership. Make a visual-only caller work without audio. Add media decoding or capture at an integration boundary, not inside kernels. Defer a node editor, universal graph and codec catalog; the application owns creative workflow.

### Plug-in deployment

VST3 is the next format to evaluate, not a condition of CLAP support. Compare the [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) against automation, state, layout, restart, packaging and licensing requirements. Qualify each new format, editor integration and named host independently.

## Future compatibility decisions

The [SDK baseline](design/sdk-baseline.md#core-stability-gates) records what a future stability claim would require. These checks are not the next implementation milestone.
