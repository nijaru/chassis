# Current execution plan

**Next: qualify a small, usable M4 baseline.** Focus on two [consumer workflows](design/sdk-baseline.md#two-consumer-workflows): embed a processor directly or export it as CLAP. The [runtime review at `96c9ee5`](design/validation.md#runtime-review-at-96c9ee5) found no blocker for sequential offline use. It did not qualify the current CLAP package or establish compatibility.

Start by checking that a new user can follow the [README](../README.md#use-chassis-from-another-cargo-project) from outside the workspace. Reuse the external consumer checks. Fix gaps in the examples or instructions before adding APIs. No downstream application is required.

## Qualify and review the declared core

1. Select one candidate SHA. Run both [headless workflows](design/validation.md#automated-headless-gates) on it. Record native target results, packaged validation and fuzzing separately from Rust tests. Retain the [audited Clack revision](research/clack-pinned-adapter-audit.md).
2. Check the changed schema ownership, processing and CLAP publication paths against the [core gates](roadmap.md#core-stability-gates). Refresh callback cost comparisons, lifecycle and concurrency evidence, and affected unsafe-boundary checks. Compare matched inputs before attributing earlier denormal warnings to the runtime.
3. Rebuild unchanged consumers and replay retained state fixtures using the [upgrade rehearsal](design/validation.md#sdk-upgrade-rehearsal). Record source breaks, migration paths and exclusions against the [candidate surface](design/sdk-baseline.md). Close each gate with revision-specific evidence or name the remaining blocker.

Review [Rust source, CHSS and host sessions](design/sdk-baseline.md#three-independent-compatibility-decisions) separately. Only a named-host claim needs a DAW run. Same-build reopen does not establish upgrade compatibility. M4 does not authorize publication or a release.
