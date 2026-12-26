# Current task — VST3 realtime mode

[Milestone](roadmap.md) · [Ownership checks](design/validation.md#vst3-callback-ownership) · [Host contracts](research/vst3-deployment.md#remaining-host-contracts)

The isolated package still negotiates offline only. Enable realtime processing for the fixed effect through the same component, queues and state bridge. Review the pinned processing header's setup and per-block mode rules, including prefetch, before deciding which transitions to admit. Pass the actual execution mode to the runtime. Do not add a public export API or change the SDK dependency boundary.

Use the independent host to compare both precisions against direct renders, including split blocks, flush, bypass, active replacement and stop/reconfiguration between modes. Rejected calls must leave outputs and automation intact. Exercise maximum callback budgets and failure recovery through the component tests in realtime mode. Keep the offline and external M4 checks passing.

Separate mode support and bounded work from timing, format validation and DAW qualification. Do not launch a DAW or live device.
