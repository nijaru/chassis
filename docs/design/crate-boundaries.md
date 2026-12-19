# Package Boundaries

## Current packages

| Package | Responsibility | Boundary reason |
| --- | --- | --- |
| `chassis-time` | Signed rational media time conversion | Independently usable by audio, visual and scheduling code without a DSP, backend, runtime or external dependency |
| `chassis-dsp` | Component-independent DSP kernels and measurements | Usable on caller-owned samples without the runtime, a plugin ABI, or platform dependencies |
| `chassis-runtime` | Format-independent component schema, instance lifecycle, processing, parameters, state, audio/events, and bounded telemetry | Usable without a plugin ABI or platform dependency; safe Rust, std-only by default |
| `chassis-clap` | CLAP metadata, host lifecycle, buffer/event translation, and cross-thread state projection | Clack/CLAP dependency and deployment-specific lifetimes, failure handling, and qualification |
| `chassis-conformance-dsp` | Shared trim/bypass DSP for a runtime-only embedding and a CLAP export | Unpublished test fixture that exercises a component in a separate crate from its deployment |
| `chassis-clap-conformance` | Exported automation/state qualification fixture | Unpublished plug-in built on the runtime-only fixture; no duplicate component |
| `chassis-clap-delayed-probe` | Exported latency/PDC qualification fixture | Test artifact, not an authoring library |
| `chassis-clap-note-probe` | Exported native-note, expression, and voice-feedback instrument | Test artifact, not an authoring library |
| `chassis-clap-midi-probe` | Exported MIDI 1/SysEx and MIDI 2/UMP event processor | Test artifact, not an authoring library |

Within `chassis-runtime`, `schema::SemanticSchema` and `semantics` serve standalone callers without a processor. The audio binding adds ports, policy and generation checks. A separate state package would not remove any mandatory external dependency today. Revisit when independent distribution or dependencies warrant it. Keeping these together avoids splitting tightly coupled schema, state, and lifecycle guarantees across packages. Domain modules remain explicit; root exports should be curated only when an actual authoring workflow benefits.

## Rules for new boundaries

Create a package when it isolates an actual concern:

- unsafe/FFI code or deployment-specific lifetimes;
- a substantial optional dependency or platform backend;
- independently usable functionality with a coherent release contract;
- tooling or test machinery that should not enter production runtime dependencies.

A domain noun, long source file, roadmap item, or possible future feature is not by itself a package boundary. Refactor cohesive modules before adding crates. Do not make normal authors understand the implementation graph, but do not hide useful boundaries behind an empty umbrella package either.

Current production edges:

```text
media scheduler    -> chassis-time
export/application -> chassis-runtime -> rtrb (opt-in shared preparation)
analysis/application -> chassis-dsp
CLAP export        -> chassis-clap -> chassis-runtime
                                  -> Clack
```

The DSP audiovisual example uses `chassis-time` as a development dependency only. No production audio package requires a scheduler or graphics backend.

## Extension boundaries

The [architecture](../architecture.md#layers-and-packages) describes capabilities, not a future manifest. Apply the following dependency tests before extracting one:

- Can an analyzer use a kernel without constructing a component? Keep measurements and kernels in `chassis-dsp`, with no dependency on runtime schema or lifecycle types; add a module or utility there only for a concrete workload.
- Can an application drive one processor without a graph? Composition can use the runtime; the runtime must not depend on composition. Keep any heterogeneous dispatch at the point where a caller actually chooses different processor types.
- Can offline work run on caller buffers without a device, codec or clock? Keep media, device, editor, hosting and heavy numerical dependencies optional. Neither a standalone bootstrap nor a multi-pass job needs a second component runtime.
- Does a new format need its own implementation and qualification boundary? A wrapper build target alone does not justify a Rust package.

Test helpers and build/validation/packaging tools should be shared only once repeated clients demonstrate a maintained interface. No test-support crate or Cargo subcommand is required by the current workspace.

## Author-facing packaging

There is no umbrella package today. Its need, exports, package name, and feature model are unresolved, not an accepted future architecture. Choose them from executable authoring examples before publication, checking registry availability at that time. Do not publish placeholders or lock in dependency aliases to work around a hypothetical name conflict.

Features should select optional integrations, not change persistence identity or silently alter semantic guarantees. Validate supported combinations explicitly. Closely coupled packages may release together without requiring every future tool or integration to share a version.
