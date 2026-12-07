# Chassis — temporary Rex migration checkpoint

## Replacement action

The user's active implementation request is complete and the final response has already been delivered. Read the current global and repository instructions, reconcile this checkpoint with Git, then **wait for the user**. Do not start another runtime slice, infer unfinished work from historical plans, or rerun qualification without a concrete reason.

This file was explicitly requested for the coordinated Rex migration. Leave it temporary and uncommitted. The dotfiles migration coordinator is session `01a18c04-728b-7116`; it owns launching the replacement and retiring the old tab.

## Protected unrelated work

**Never read, edit, delete, overwrite, or stage `./handoff.md`.** It is preexisting, unrelated, untracked, and explicitly protected by the prior task context. Its contents have not been inspected. The coordinator authorized this distinct `./rex-migration-handoff.md` to avoid that file. Do not treat the protected file as the replacement's resume document.

## Completed user request

The user said “Continue” after MIDI 1/SysEx delivery, authorizing the next bounded MIDI 2/UMP slice. That slice is implemented, qualified, documented, committed, pushed, and delivered. No next-slice work is authorized by this checkpoint.

- `MidiMessage::Ump([u32; 4])` preserves all four numeric storage words, including unused words, through the existing MIDI family and shared sink. This is opaque transport, not a UMP stream parser or MIDI 2 protocol/device-compliance implementation. No byte swapping, normalization, parsing, reassembly, or down-conversion.
- Per-message port capabilities distinguish MIDI 1 short/SysEx from MIDI 2 UMP. Event/attempt capacity is shared; UMP consumes no SysEx bytes. MIDI 2-only input requires positive event capacity but no SysEx capacity.
- CLAP preserves concrete ports, timing, flags, mixed ordering, bounded admission/output, and existing essential-output failure/publication semantics. The existing MIDI probe now has mixed, MIDI 1-only, and MIDI 2-only route pairs; no fifth package was added.
- Same-pin Clack `Midi2Event` gains required C layout. Packaged qualification also exposed a legacy validator panic on MIDI 2-only port selection; a separate isolated patch retains supported original port indices without adding UMP generation or weakening product admission.

Maintained owners: `docs/design/events-transport.md`, `docs/design/validation.md`, `docs/research/clack-pinned-adapter-audit.md`, and `docs/next-runtime-slice.md`. Implementation: `crates/chassis-runtime/src/midi.rs`, `process.rs`, CLAP `midi.rs`/`event_ports.rs`, and `examples/clap-midi-probe/src/lib.rs`. Actual ABI coverage: `crates/chassis-clap/tests/exported_midi.rs`.

## Exact checkpoint and ownership

Repository `/Users/nick/github/nijaru/chassis`, branch `main`.

At handoff creation, `HEAD` and `origin/main` both equal **`4748e03a08d17405aea8ab78f04ccc1f359348f2`**.

Task commits, all pushed:

- `25df4f0` — isolated validator MIDI 2-only port-selection correction and failing-before/passing-after regression.
- `3476908` — bounded MIDI 2/UMP core/CLAP transport, probe, tests, contracts, and same-pin wrapper layout fix.
- `88c884b8e6974de7db433a8759fcc65e3f4b0ff7` — rustdoc backtick correction; **exact qualified source revision**.
- `4748e03` — evidence-only documentation follow-up naming that qualified source revision.

There are no task-owned dirty tracked files. Before creating this file, the only untracked item was protected `handoff.md`; this migration file is the only newly added uncommitted file. Do not stage either handoff.

## Verification and limitations

At qualified source `88c884b`, macOS 26.6.2 arm64:

- 258 workspace tests passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0; strict all-feature/all-target Clippy passed on both. Formatting, warning-denied rustdoc, release builds, shell syntax, local Markdown target files, and diff checks passed.
- Local cargo-deny 0.19.0 passed with unused-license-allowance warnings; cargo-machete 0.9.1 found no unused dependencies. CI uses its configured newer pins.
- Default Stacked-Borrows Miri `0.1.0 (16d1ffac17 2026-10-26)` passed seven actual MIDI ABI cases, two private MIDI projection cases, MIDI 2-only zero-SysEx setup, and the zero-audio regression. Maximum-size stress ran natively on both compilers, not under Miri; focused invalid-nonnull over-budget payload rejection still ran under Miri.
- All four packaged artifacts passed the pinned corrected validator and separate five-second/two-worker fuzz runs: conformance 35 passed/0 failed/9 skipped; delay 21/0/23; note 37/0/7; MIDI 34/0/10.
- Exact-source hosted Rust CI **41023972175**: all seven jobs individually verified completed/success. CLAP Conformance **41023972106**: all three Linux/macOS/Windows jobs individually verified completed/success, each qualifying all four exports.
- The earlier source run caught a missing rustdoc backtick; it was corrected in `88c884b` and all final checks passed. The validator panic was corrected at its generator, not tolerated in production.
- At migration coordination time, the evidence-only HEAD `4748e03` also had both automatic workflows completed/success: Rust **41024534910**, CLAP **41024534876**. The maintained evidence intentionally names the qualified source revision, not an inherited qualification claim for a later docs commit.

Validator generation does **not** cover UMP or SysEx; actual ABI/Miri tests supply that fidelity evidence. No production DAW or representative performance run was repeated. No version bump, dependency change, publication, or release occurred. Optional independent-model reviews could not start due unavailable child credentials; they produced no review evidence or edits. Parent source review and the listed checks were completed.

## Constraints for any later user-authorized work

- Pause immediately if requested.
- Packages remain unpublished pre-alpha `0.0.0`; no stability/version milestone is implied.
- Preserve exact Clack revision `c5975f9f89f0953b00768680357985d46178078a` and reviewed local fixes unless a separately qualified source review authorizes replacement.
- `chassis-runtime` forbids unsafe code. Deterministic callbacks remain bounded, nonblocking, and allocation/deallocation-free. Process failure terminates the run; no arbitrary DSP recovery or partial-output rollback is promised.
- Per-note parameter modulation, span scheduling, prepared resource/background lifecycle, and new product ports were not implemented in this slice. Do not begin them automatically.
- Task-local edits/tests/coherent commits/pushes were authorized. PRs, issues, comments, releases, deployments, purchases, registrations, and other external writes require their own user authorization.

## Running work and pending decisions

No in-flight edits, checks, commits, locally supervised jobs, or active children remain. No pending user question or implementation blocker remains. The old session is quiescent and must not exit itself, replace tabs, launch a replacement, or resume task work. Migration coordinator handles replacement. Current model was `gpt-6.1-sol`.
