# Current execution plan

Qualify the [M4 core](design/sdk-baseline.md) for direct embedding and CLAP export. The [last local review](design/validation.md#runtime-review-at-96c9ee5) covered runtime use, not the updated CLAP package.

1. **Check the candidate commit.** Inspect both [headless workflows](design/validation.md#automated-headless-gates) for that SHA and run missing checks. Rust CI and CLAP conformance already build isolated Cargo consumers from the checkout. The first renders and restores state; the second packages and validates a plug-in. Investigate failures before adding more tests or APIs.
2. **Check what changed.** Review shared schema ownership, processing, parameter snapshots and flush handling against the [core gates](roadmap.md#core-stability-gates). Refresh affected lifecycle, concurrency, unsafe and callback-cost checks. Compare matched inputs when investigating denormal timing warnings.
3. **Decide what is supported.** Run the [upgrade rehearsal](design/validation.md#sdk-upgrade-rehearsal) with unchanged consumer code and retained state. Record results by revision and target, distinguishing Rust source, CHSS and [host sessions](design/sdk-baseline.md#three-independent-compatibility-decisions). Run a DAW only for a named-host claim.

Fix blockers for the declared workflows and recheck the affected paths. Once the [M4 exit criteria](roadmap.md#m4--qualified-core-baseline) are met, maintain that scope. Qualification does not authorize a release.
