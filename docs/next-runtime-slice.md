# Current execution plan

**Priority: make Chassis a broadly usable audio SDK.** The qualified M4 component baseline at `90dd4b6` stays maintained, but isolated meters and speculative utilities are not the goal. Build the reusable foundations and composition needed by analyzers, instruments, effects, mixers, renderers and playback applications.

1. **Composition and rendering.** Build a setup-time serial chain and parallel merge with latency alignment, event and control routing, and state isolation. Add an offline render driver for repeatable output. Use the [consumer probes](design/validation.md#offline-edit-and-stateful-chain-at-7ec480b) as the first reference. Keep timelines, transport policy and edit histories in applications.
2. **Shared audio foundations.** Provide runtime-independent sample/time/level operations, filters, delay lines and envelopes on caller-owned buffers. Evaluate established crates for FFT, resampling and convolution where they meet the numerical, allocation and licensing boundary. Keep [measurements](design/measurement.md) usable without the runtime.
3. **Optional integrations.** Add audio file I/O, playback/device support and third-party hosting behind separate boundaries when a product type needs them. They must not be prerequisites for using DSP, composition or a single processor.

For each slice, include a runnable public API example, independent numerical/reference checks, failure and realtime/resource-bound checks, and explicit exclusions. Keep product documents and policy out of these libraries.

The [M4 checks](design/validation.md#local-checks) remain the regression floor. No publication, version or release is authorized.
