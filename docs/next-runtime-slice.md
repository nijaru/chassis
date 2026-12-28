# Current task — bound preroll for known finite echo paths

[Milestone](roadmap.md#active-milestone--finite-history-selection-starts) · [Selection contract](design/composition.md#bounded-presentation-selections) · [Prior checks](design/validation.md#bounded-presentation-selections)

For a short selection late in the generated stream, avoid replaying the entire prefix when the caller can prove an exact history bound. Keep the existing sequential-reader and full-project paths.

1. Use the fixed delays, compensation and echo taps in the aligned example to identify the earliest contributing source frame. Do not infer a general history bound from reported latency or tail. Retain origin replay for unknown histories.
2. Start fresh processors and position seekable PCM sources at the necessary clip-relative offsets. Keep presentation positions absolute across preroll, trim and silent drain. Reuse the existing early stop, metering and publication rules.
3. Compare selected audio and readings with origin replay, including the first possible echo, late overlap and tail-only crops. Verify actual read and processing counts on a long input. Demonstrate a case where one frame less history changes the output. Reject failed seeks and incomplete reads without publishing measurements.
4. Record the evidence and any duplicated timing logic before proposing a shared helper. No codec, general checkpoint protocol, new SDK interface or live device is needed.
