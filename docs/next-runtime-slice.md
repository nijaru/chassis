# Current execution plan

**M4 is open. Pre-alpha application work can proceed.** The [runtime review at `96c9ee5`](design/validation.md#runtime-review-at-96c9ee5) found no blocker for sequential offline use. It did not qualify the current CLAP package or establish compatibility. Use an exact revision and lockfile for reproducible consumer builds.

## Next: exercise a real application path

Run one offline edit in a downstream application using `chassis-runtime` alone. Keep file I/O, the timeline and stage selection in the caller. Render the same input with two block partitions, including a control change on a boundary. Compare latency-aligned output with an independent reference and check that reopening the saved state restores the intended controls. Supply source coordinates separately where the trajectory requires them.

If the caller cannot do this correctly within its resource limits, reduce the failure to a public-API regression test before changing the core. Otherwise keep the implementation downstream. The [earlier probes](design/validation.md#offline-edit-and-stateful-chain-at-7ec480b) did not justify a shared renderer, time type or generic discovery of DSP intent. A downstream application is not a prerequisite for M4.

## Qualify and review the declared core

1. Select one candidate SHA. Run both [headless workflows](design/validation.md#automated-headless-gates) on it. Record native target results, packaged validation and fuzzing separately from Rust tests. Retain the [audited Clack revision](research/clack-pinned-adapter-audit.md).
2. Check the changed schema ownership, processing and CLAP publication paths against the [core gates](roadmap.md#core-stability-gates). Refresh callback cost comparisons, lifecycle and concurrency evidence, and affected unsafe-boundary checks. Compare matched inputs before attributing earlier denormal warnings to the runtime.
3. Rebuild unchanged consumers and replay retained state fixtures using the [upgrade rehearsal](design/validation.md#sdk-upgrade-rehearsal). Record source breaks, migration paths and exclusions against the [candidate surface](design/sdk-baseline.md). Close each gate with revision-specific evidence or name the remaining blocker.

Review [Rust source, CHSS and host sessions](design/sdk-baseline.md#three-independent-compatibility-decisions) separately. Only a named-host claim needs a DAW run. Same-build reopen does not establish upgrade compatibility. M4 does not authorize publication or a release.
