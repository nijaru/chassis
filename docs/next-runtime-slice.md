# Current task — meter a completed stereo export

[Milestone](roadmap.md#active-milestone--measure-completed-exports) · [Independent source tails](design/composition.md#independent-source-tails) · [Measurement](design/measurement.md)

Show how a caller can write and measure the same stereo presentation stream with fixed scratch. Start from the [aligned source example](../crates/chassis-runtime/examples/support/source_tails.rs). Keep the sink and publication policy in the example; no codec, device or new runtime API is required.

1. Send only valid latency-trimmed frames to a caller-owned sink and per-channel sample peak, RMS and inter-sample peak meters. Include the finite drain exactly once. Use asymmetric channels and a trailing crest that requires finalization. Never meter discarded preroll, unused scratch or the estimator's own padding as output.
2. Check frame counts, audio and completed readings against a separately assembled whole-buffer reference across uneven partitions. Only the test reference may require memory proportional to duration. Verify the processing loop has no heap traffic with a bounded test sink.
3. Return completed measurements only after a successful export. Exercise cancellation in drain, tail cutoff and sink failure. Distinguish a written prefix from a committed result; do not assume rollback. Verify a fresh attempt matches the reference.
4. Record which responsibilities remained with the application, any duplicated validation or timing logic, and the checks run. Use that evidence to decide whether a shared helper is justified.
