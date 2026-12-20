# Current task — stateful playback after a seek

[Milestone](roadmap.md) · [Execution boundaries](architecture.md#composition-and-execution) · [Kernel checkpoint example](../crates/chassis-dsp/examples/checkpoint_preview.rs)

Exercise a prepared runtime path, not just a cloned kernel. Use a continuous render as the reference for a range beginning inside a stateful response. Compare reset plus replay with different callback partitions and an independently driven offline range.

- Seek back to a previously visited position. Show that a cold start at the numeric position can give the wrong output. Include a control change before the selection and automation crossing its start.
- Account for parameter state, DSP history and any delay or compensation history separately. Identify what reset actually restores. Compare the first selected sample, the rest of the range and any bounded drain.
- Keep source replay and checkpoint validity with the caller. Verify bounded callback behavior separately. Reuse existing examples and test support before adding interfaces.

Record results and advance this task. No project timeline, public checkpoint format or live replacement API is required.
