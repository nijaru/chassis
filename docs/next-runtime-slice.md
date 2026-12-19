# Current task — identify the next consumer blocker

[Serial multichannel analysis](design/spectral.md#independent-streams-versus-serial-workspace-reuse) is complete. Portable and SIMD release tests, both workspace configurations, formatting, Clippy, rustdoc, cargo-deny and cargo-machete passed. The consumer comparison covered numerical parity and peak heap usage.

For the [next change](roadmap.md#active-milestone--consumer-driven-fixes), trace a reported problem to a caller and reproduce it with public APIs and synthetic inputs. Establish what fails: numerical behavior, execution or lifecycle guarantees, or a deployment contract. Keep project decisions, file handling and application workflows with the consumer.

If the existing SDK suffices, do not add a wrapper or invent a follow-up milestone. If there is no concrete blocker, ask which workload to prioritize. Otherwise record the failing case and acceptance check here before implementation.
