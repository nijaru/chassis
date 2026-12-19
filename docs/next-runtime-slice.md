# Current task — identify the next consumer blocker

[Independent spectral analysis streams](design/spectral.md) now share FFT planning and window storage. Release spectral and preview tests, both workspace test configurations, formatting, all-feature Clippy and DSP rustdoc passed. No application migration or throughput claim is implied.

For the [next change](roadmap.md#active-milestone--consumer-driven-fixes), trace a reported problem to a caller and reproduce it with public APIs and synthetic inputs. Establish what fails: numerical behavior, execution or lifecycle guarantees, or a deployment contract. Keep project decisions, file handling and application workflows with the consumer.

If the existing SDK suffices, do not add a wrapper or invent a follow-up milestone. If there is no concrete blocker, ask which workload to prioritize. Otherwise record the failing case and acceptance check here before implementation.
