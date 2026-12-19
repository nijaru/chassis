# Roadmap

Build a modular Rust SDK for audio software. A developer should be able to use a kernel on samples, embed one processor, combine processors in an application, or deploy a plug-in without adopting the rest of Chassis. The [architecture](architecture.md#layers-and-packages) defines those boundaries.

## Active milestone — consumer-driven fixes

The [streaming measurement check](design/measurement.md#completed-stream-check) and [serial and parallel spectral analysis](design/spectral.md) are complete. No new feature is queued. Use the [current task](next-runtime-slice.md) to select the next change from a concrete consumer limitation or correctness defect.

## Available today

- **Standalone DSP:** [meters](design/measurement.md), [peaking EQ](design/equalization.md), [compression](design/dynamics.md), [short-gap interpolation](design/repair.md) and optional [spectral processing](design/spectral.md). These work without a component.
- **Execution:** [direct embedding](design/authoring-api.md#embedded-compressor), [serial and parallel composition](design/composition.md), [routing](design/composition.md#control-note-and-sidechain-routes) and [sequential rendering](design/composition.md#block-delivery). Applications own scheduling, independent source placement and summing. See [composition checks](design/composition.md#verification) for coverage.
- **Deployment:** the [M4 baseline](design/sdk-baseline.md) qualified component authoring, direct embedding and CLAP export at `90dd4b6`. It does not qualify later revisions, composition or named hosts.

## Supporting work and later milestones

Fix a core defect when it blocks a workflow. Extract a runtime-independent DSP operation when the implementation needs it and the semantics are reusable. Leave application-only backend selection, project policy and integration recipes with their consumers. Do not turn a list of possible capabilities into parallel implementation queues.

### DSP and analysis

Check numerical accuracy against an independent reference and document setup, allocation and callback costs. Keep batch and streaming use independent of component state. Review existing libraries and [dependency policy](dependencies.md) before adopting a numerical backend.

Use [per-bin energy](design/spectral.md#energy-and-phase) for band measurements. Keep band choices, report layout and channel aggregation in the application.

### Audio applications

Possible integrations include file decoding and encoding, third-party plug-in hosting, and device streaming with rate changes, underruns, recovery and teardown. For a DAW workload, first identify where scheduling independent sources or aligning paths requires duplicated execution logic. Do not assume a built-in graph or a particular mixer layout. Keep third-party hosting separate from plug-in export. Decide which integration to implement first from a concrete application workflow.

### Plug-in deployment

VST3 is the next format to evaluate, not a condition of CLAP support. Compare the [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) against automation, state, layout, restart, packaging and licensing requirements. Qualify each new format, editor integration and named host independently.

## Future compatibility decisions

The [SDK baseline](design/sdk-baseline.md#core-stability-gates) records what a future stability claim would require. These checks are not the next implementation milestone.
