# Current task — stateful DSP in a component

Implement the [active milestone](roadmap.md#active-milestone--stateful-dsp-in-a-component) as a directly hosted example. A caller needs the same [linked stereo compressor](design/dynamics.md) on raw samples and inside a component with sample-timed wet/dry control. Prove the existing layers compose without adding a processor catalog or making standalone DSP depend on the runtime.

Read [architecture](architecture.md#realtime-and-failure-boundaries), [runtime](design/runtime.md), [authoring](design/authoring-api.md), [parameter state](design/parameters-state.md) and [dependency policy](dependencies.md). Inspect the embedded gain example. Prefer an example-only or development dependency on the existing workspace kernel; preserve the production dependency boundaries.

- Prepare the fixed compressor at activation. Use one stable wet/dry parameter and existing event semantics. Keep compression history advancing at zero wet gain. Specify the sample where a control takes effect and the component's latency and tail behavior.
- Compare output and completed control state with a standalone reference across varied partitions, asymmetrical transients, timed changes, short final blocks and reactivation. Include a negative control for freezing the wet path while dry. Verify reset clears history while retaining the intended control value.
- Check callback heap activity separately from numerical correctness and document the work bound. Do not add coefficient automation, a plug-in export, general snapshot support or new runtime APIs without a demonstrated gap.

Record evidence in the owning design document, run applicable workspace checks and advance the roadmap and this file. This is not format qualification.
