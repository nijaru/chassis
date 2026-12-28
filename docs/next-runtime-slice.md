# Current task — match wildcard note targets to voices

[Milestone](roadmap.md#active-milestone--wildcard-note-targeting) · [Semantic notes](design/events-transport.md#semantic-note-events) · [Expression](design/events-transport.md#note-expression)

The [instrument probe](../examples/clap-note-probe/src/lib.rs) uses a local four-field predicate for both voice targeting and deciding whether one pending completion covers another. A missing ID on a target covers an identified voice; the reverse does not hold. Equality and symmetric overlap cannot replace this operation.

1. Trace each comparison, including deferred completions across retriggers. Define a directional operation on [NoteAddress](../crates/chassis-runtime/src/events.rs) if the same semantics apply. Keep source legality, voice selection, expression timing and completion policy outside the operation.
2. Check concrete, wildcard and conflicting port, channel, key and ID combinations in both directions. Migrate the probe without changing its bounded storage or feedback policy. Verify the [exported note checks](../crates/chassis-clap/tests/exported_notes.rs), including expressions preceding onset, no-ID completions and retriggers.
3. Run focused release and workspace gates. If the probe changes, rebuild and qualify its package with the pinned validator and bounded fuzz per the CLAP workflow. Record runtime and format evidence separately.
