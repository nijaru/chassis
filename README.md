# Chassis

Chassis is a modular Rust SDK for signal processing, starting with audio. Write an effect, instrument or event processor once, run it on caller-owned buffers, and export it as a CLAP plug-in. The same component handles timed controls, state and resources in realtime and sequential offline processing.

Use [sample measurements](docs/design/measurement.md), [fixed peaking EQ](docs/design/equalization.md) and [compression](docs/design/dynamics.md) without the component runtime. The pre-alpha [composition paths](docs/design/composition.md) run stereo runtime instances serially, provide a feature-gated parallel dry/wet merge with matched replacement, and route controls, notes and one explicit stereo sidechain. The [sequential render driver](docs/design/composition.md#block-delivery) schedules caller-owned buffers, clips automation and accounts for latency and bounded tails. The [architecture](docs/architecture.md) also describes future capabilities; Chassis does not yet supply a graph engine, rendering service, media or device backend, or third-party plug-in host.

**Pre-alpha / work in progress.** The crates are unpublished, and the public APIs and CHSS state format are not stable. Pre-alpha APIs may be replaced aggressively when doing so produces a simpler, safer, more general design.

For audiovisual work, [convert media timestamps](crates/chassis-time), [load controls without an audio processor](crates/chassis-runtime/tests/visual_state.rs), or run the [headless audio-reactive example](crates/chassis-dsp/examples/audio_visual.rs). This is a timing and state foundation, not a GPU or video backend.

```sh
cargo run -p chassis-dsp --features spectral --example audio_visual
```

## Build and test

Install [Rust through rustup](https://rustup.rs/), then run from the repository root:

```sh
cargo test --workspace --locked
cargo build --release --workspace --locked
```

The repository selects the stable Rust toolchain and Edition 2024. CLAP dependencies use an [audited, pinned Clack revision](docs/research/clack-pinned-adapter-audit.md).

### Use Chassis from another Cargo project

Pin a Chassis commit in your `Cargo.toml`. Use `chassis-runtime` for direct embedding; add `chassis-clap` at the same revision for CLAP deployment.

```toml
[dependencies]
chassis-runtime = { git = "https://github.com/nijaru/chassis", rev = "<commit SHA>" }
# For CLAP deployment, also add:
# chassis-clap = { git = "https://github.com/nijaru/chassis", rev = "<same commit SHA>" }
```

For a first direct embedding, use [the stereo gain example](crates/chassis-runtime/examples/embedded_gain.rs) from your pinned revision as your `src/main.rs`. It renders caller-owned buffers with a sample-timed gain change, then saves and restores that gain in a fresh instance. To try it from this checkout:

```sh
cargo run --locked -p chassis-runtime --example embedded_gain
```

For a stateful stereo insert, run `cargo run --locked -p chassis-runtime --example embedded_compressor`. The [example](crates/chassis-runtime/examples/embedded_compressor.rs) keeps the detector running while dry and compares timed wet/dry changes against standalone processing.

For two independently placed sources, run `cargo run --locked -p chassis-runtime --example aligned_inputs`. The [example](crates/chassis-runtime/examples/aligned_inputs.rs) compares an offline mix, a streaming loop and a preview against the same expected samples.

For a [multi-block offline edit](examples/clap-conformance/dsp/examples/offline_edit.rs), restore a preset and render the same trim ramp with four different block schedules. The example checks every stereo sample and the final state without loading a plug-in:

```sh
cargo run --locked -p chassis-conformance-dsp --example offline_edit
```

To reuse the same DSP in an application and a plug-in, see the [conformance example](examples/clap-conformance): the CLAP export supplies deployment metadata and constructs the [runtime-only component](examples/clap-conformance/dsp/src/lib.rs). Follow [the build and packaging steps](docs/design/authoring-api.md#build-and-package-a-clap-plug-in) to produce a loadable `.clap`. The adapter uses the audited Clack sources from the pinned checkout; you do not need Cargo `[patch]` entries. Keep your `Cargo.lock` for the rest of the dependency graph. A pin does not promise API or state compatibility across Chassis revisions.

The [authoring guide](docs/design/authoring-api.md) explains which work belongs in setup, processing, and state handling.

## Workspace

| Crate | Purpose |
| --- | --- |
| [chassis-time](crates/chassis-time) | Exact rational media time conversion with explicit rounding |
| [chassis-dsp](crates/chassis-dsp) | Component-independent measurement and DSP foundations, including sample peak, RMS, [inter-sample peak estimation](docs/design/measurement.md#inter-sample-peak-estimate), fixed peaking EQ, compression and [short-gap interpolation](docs/design/repair.md). Optional [spectral analysis and reconstruction](docs/design/spectral.md) |
| [chassis-runtime](crates/chassis-runtime) | Format-independent lifecycle, audio/event ports, process buffers, parameters, automation, state, and realtime communication contracts |
| [chassis-clap](crates/chassis-clap) | CLAP deployment through Clack; mapped audio and coherent parameter/custom-state projection |
| [clap-conformance](examples/clap-conformance) | One DSP library used in direct embedding and a CLAP export for parameter, automation, and state checks |
| [clap-delayed-probe](examples/clap-delayed-probe) | Fixed-delay component for latency/PDC qualification |
| [clap-note-probe](examples/clap-note-probe) | Output-only native-note instrument for ordering, expression, and voice-feedback qualification |
| [clap-midi-probe](examples/clap-midi-probe) | Zero-audio MIDI 1/SysEx and MIDI 2/UMP processor for routing, ownership, and backpressure qualification |

For supported events, state, controls and host limitations, see the [qualified SDK baseline](docs/design/sdk-baseline.md) and [qualification evidence](docs/design/validation.md#pre-release-qualification-scope). The [roadmap](docs/roadmap.md) distinguishes the initial component core from future SDK capabilities.

## Design

`Component` defines the schema, state policy, and processor factory. `BoundComponent<C>` keeps that definition and one immutable schema on the control side. `InstanceRuntime<P>` owns durable parameter and semantic state and coordinates activation. `Processor` owns active DSP history. The same processor model is usable through CLAP, directly inside another Rust application, and for sequential offline processing. A graph or standalone application can later compose that model without becoming a required Chassis subsystem.

DSP implements `Process<S>` with a borrowed `ProcessBlock<'_, S>`. Safe channel enum views support in-place, separate input/output, and cross-channel algorithms without callback-owned collections. Setup-resolved typed parameter handles provide base/effective trajectories from the block's consumed controls. Complete persistence belongs to the instance runtime. A `ClapExport` supplies a component factory and one `ClapDescriptor` without adding CLAP to the DSP library.

- [Architecture](docs/architecture.md)
- [Implementation roadmap](docs/roadmap.md)
- [Current execution plan](docs/next-runtime-slice.md)
- [Parameters, automation, and state](docs/design/parameters-state.md)
- [Events, notes, MIDI, and transport](docs/design/events-transport.md)
- [Process buffers](docs/design/process-buffers.md)
- [Measurement foundations](docs/design/measurement.md)
- [Open questions](docs/design/open-questions.md)
- [Dependency policy](docs/dependencies.md)

## License

[AGPL-3.0-or-later](LICENSE), with an intended separate commercial license. Commercial terms are not yet available. Substantive outside code contributions are not accepted until contribution and relicensing terms are established; see [licensing](docs/licensing.md).
