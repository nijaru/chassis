# Current task — fixed merge without shared publication

The [active milestone](roadmap.md#active-milestone--fixed-merge-without-shared-publication) concerns a dependency boundary. `StereoMergePlan` supports embedded processing, reset and offline drain without exchanging any resources, but `composition::parallel` currently requires `shared-preparation` even for those callers.

Read [architecture](architecture.md#realtime-and-failure-boundaries), [composition](design/composition.md), [runtime](design/runtime.md) and [runtime services](design/runtime-services.md). Trace the fixture in `crates/chassis-runtime/tests/support/linked_composition/live_latency.rs` and the fixed and publication tests in `tests/parallel_merge.rs` under that crate.

- Expose fixed stereo plan execution in the default runtime. Keep shared delivery, tickets, replacement and retirement behind the existing feature. Preserve the allocation and ownership boundary for replacement; avoid duplicating the execution path.
- Run fixed-plan coverage by default, including finite echo drain, failed activation and reset. Keep live adoption, stale return, failure and off-audio destruction tests under the feature. Check the default production dependency tree and both rustdoc configurations.
- Record verification in the owning design document and advance the roadmap and this task file. Do not add a graph or general mixer API.
