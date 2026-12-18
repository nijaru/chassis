# Current execution plan

## Review the first stable core contract

Start with the [two M4 workflows](design/sdk-baseline.md#two-consumer-workflows). Decide what a developer can carry from one Git pin to the next. The deliverable is a candidate compatibility table in the [SDK baseline](design/sdk-baseline.md#three-independent-compatibility-decisions), not another library or example.

1. **Compare the candidate with M4.** Record the exact candidate SHA. Run `git diff 90dd4b6 HEAD -- crates/chassis-runtime crates/chassis-clap examples Cargo.toml Cargo.lock deny.toml vendor .github` from a clean checkout. Separate workspace-only changes from changes consumers see. Review the public surface even if the diff is empty: required trait methods, exhaustive matches, feature flags, callback obligations and failure recovery are costly to change after stabilization.
2. **Test an upgrade.** Run the [external consumer rehearsal](design/validation.md#sdk-upgrade-rehearsal) with `--baseline 90dd4b6` and the retained lockfile replay separately. Check [saved bytes and expected renders](design/validation.md#candidate-compatibility-review) through direct and CLAP paths, including rejection without mutation. A successful build does not prove state compatibility; a restored preset does not prove host-session compatibility.
3. **Record the recommendation.** For Rust source and CHSS separately, specify the proposed guarantee, supported revisions, limits, exclusions, evidence and any blocking change. Leave named-host sessions outside the initial claim unless independently qualified. For each blocker, give the smallest reproducer and the check that would close it.

Stop the review when each boundary has a recommendation or a specific blocker. Fix blockers before running final [candidate qualification](design/validation.md#pre-release-qualification-scope) against the [core gates](roadmap.md#core-stability-gates). Do not carry M4 results forward as new evidence or infer release approval from passing checks.
