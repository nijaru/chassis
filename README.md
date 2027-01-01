# Chassis

Chassis is a modular Rust SDK for signal processing, starting with audio. Use standalone DSP on caller-owned samples, run components in your own audio engine, or export a component as a CLAP plug-in.

Use [meters](docs/design/measurement.md), [gain envelopes](docs/design/gain.md), [EQ](docs/design/equalization.md) and [compression](docs/design/dynamics.md) without a component or backend. The runtime adds timed controls, state and resource management for realtime and offline processing. It supports [serial chains and parallel dry/wet processing](docs/design/composition.md) by default. Enable `shared-preparation` for live replacement of a prepared merge. The [sequential render driver](docs/design/composition.md#block-delivery) accounts for latency and tails on caller-owned buffers.

**Pre-alpha.** The crates are unpublished. Public APIs and the CHSS state format can change.

The [headless example](crates/chassis-dsp/examples/audio_visual.rs) uses [rational time conversion](crates/chassis-time) to draw a text level display from synthetic audio. It simulates presentation requests on one thread. Chassis does not provide a live synchronization service, graphics backend or video decoder.

```sh
cargo run --locked -p chassis-dsp --features spectral --example audio_visual
```

## Build and test

Install [Rust through rustup](https://rustup.rs/), then run from the repository root:

```sh
cargo test --workspace --locked
cargo build --release --workspace --locked
```

The repository selects the stable Rust toolchain and Edition 2024. CLAP dependencies use an [audited, pinned Clack revision](docs/research/clack-pinned-adapter-audit.md).

### Use Chassis from another Cargo project

Pin a Chassis commit in your `Cargo.toml` and keep your lockfile. For standalone processing, depend on `chassis-dsp` alone:

```toml
[dependencies]
chassis-dsp = { git = "https://github.com/nijaru/chassis", rev = "<commit SHA>" }
```

Copy the [linked compressor](crates/chassis-dsp/examples/linked_compressor.rs) from that revision into `src/main.rs` and run `cargo run --release`. It changes threshold inside an uneven block, checks both channels against frame-by-frame processing and reads gain reduction through silence. It also uses a [separate stereo key](docs/design/dynamics.md#external-detection) to duck another signal. [CI checks this example](docs/design/validation.md#isolated-core-consumers) outside the workspace.

The [EQ preview](crates/chassis-dsp/examples/eq_preview.rs) processes two paths in blocks, mixes them and replays their history to reproduce a selection. Run it with `cargo run --locked -p chassis-dsp --example eq_preview`.

The [FIR preview](crates/chassis-dsp/examples/fir_preview.rs) splits a selection into source-aligned bands using only the surrounding filter context. Run it with `cargo run --locked -p chassis-dsp --example fir_preview`.

For managed components, use `chassis-runtime`. Add `chassis-clap` at the same revision only for CLAP deployment.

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

To build [your first stereo CLAP effect](examples/stereo-gain/README.md), copy the dual-precision gain component, direct driver and export into a fresh project. Run the direct state and automation checks before adding CLAP, then package and validate the same component.

For a stateful stereo insert, run `cargo run --locked -p chassis-runtime --example embedded_compressor`. The [example](crates/chassis-runtime/examples/embedded_compressor.rs) accepts `f32` and `f64` buffers, keeps the linked detector running while dry and compares timed wet/dry changes against standalone processing. Its [range render](crates/chassis-runtime/examples/support/range_render.rs) replays earlier audio in 64-frame scratch, then saves only the selection. Starting cold misses the earlier peak even with the correct wet mix.

To run standalone DSP before a managed component, try `cargo run --locked -p chassis-runtime --example mixed_path`. The [example](crates/chassis-runtime/examples/mixed_path.rs) changes the compressor threshold during release and schedules a gain edit without giving the compressor a component schema. A [single ordered stream](crates/chassis-runtime/examples/support/mixed_steps.rs) can drive both processors inside one block. Its [parallel mix](crates/chassis-runtime/examples/support/delayed_mix.rs) aligns dry audio with a delayed wet branch and drains the final echo.

For a two-source mix, run `cargo run --locked -p chassis-runtime --example aligned_inputs`. The [walkthrough](crates/chassis-runtime/examples/aligned_inputs.rs) exports 13 stereo frames to memory, prints per-channel peak, RMS and estimated true peak, then checks the last two frames against a replay from [saved compressor state](docs/design/composition.md#checkpoint-capture-during-export). The [renderer](crates/chassis-runtime/examples/support/source_tails.rs) handles placement, gain steps, delay compensation and finite echoes.

To run the [offline application outside this workspace](docs/design/validation.md#independent-offline-application), create an Edition 2024 binary with both `chassis-dsp` and `chassis-runtime` pinned to the same commit as above. Copy three files from that revision’s `crates/chassis-runtime/examples/`:

| Source | Destination |
| --- | --- |
| [aligned_inputs.rs](crates/chassis-runtime/examples/aligned_inputs.rs) | `src/main.rs` |
| [support/source_tails.rs](crates/chassis-runtime/examples/support/source_tails.rs) | `src/support/source_tails.rs` |
| [support/stereo.rs](crates/chassis-runtime/examples/support/stereo.rs) | `src/support/stereo.rs` |

Run `cargo generate-lockfile` and `cargo run --release --locked`. This copies only the runnable path. The test modules stay in Chassis.

From the Chassis checkout, run `cargo test --release --locked -p chassis-runtime --example aligned_inputs` for the [regression checks](docs/design/validation.md#offline-export-walkthrough), including streaming, fragmented reads, heap bounds and [staged file replacement](docs/design/composition.md#staged-file-export).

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
| [chassis-dsp](crates/chassis-dsp) | Component-independent measurement and DSP foundations, including [coherent test tones](docs/design/measurement.md#coherent-test-tones), [single-bin measurement](docs/design/measurement.md#single-bin-measurement), [harmonic folding](docs/design/measurement.md#folded-harmonics), [paired gain and phase](docs/design/measurement.md#paired-captures), [THD](docs/design/measurement.md#harmonic-distortion), [THD+N](docs/design/measurement.md#full-band-residual) and [two-tone IM3 peaks](docs/design/measurement.md#two-tone-products), [frequency response](docs/design/measurement.md#frequency-response) and [group delay](docs/design/measurement.md#group-delay) from an impulse, sample peak, RMS, [inter-sample peak estimation](docs/design/measurement.md#inter-sample-peak-estimate), [gain envelopes](docs/design/gain.md), [control smoothing](docs/design/gain.md#live-control-smoothing), [periodic phase](docs/design/phase.md) with [sine and cosine](docs/design/phase.md#quadrature-readout) and [triangle sweeps](docs/design/phase.md#triangle-sweeps), [crossfade gains](docs/design/gain.md#crossfade-gains), [audio block mixing](docs/design/gain.md#audio-block-mixing), [mid/side stereo](docs/design/stereo.md), [stereo matrices](docs/design/stereo.md#fixed-stereo-matrices), [mono sends](docs/design/stereo.md#mono-sends), [delay lines with fractional taps](docs/design/delay.md#linear-fractional-taps), [direct FIR filtering](docs/design/fir.md), [fixed FIR cascades](docs/design/fir.md#fixed-fir-cascades), [parallel FIR mixes](docs/design/fir.md#fixed-parallel-mixes), [Lagrange fractional delay](docs/design/fir.md#four-tap-lagrange-delay), [linear-phase low-pass design](docs/design/fir.md#blackman-low-pass) and [complementary splitting](docs/design/fir.md#complementary-bands), [first-order high-pass filtering](docs/design/equalization.md#first-order-high-pass), fixed peaking EQ, compression and [short-gap interpolation](docs/design/repair.md). Optional [spectral analysis and reconstruction](docs/design/spectral.md) |
| [chassis-runtime](crates/chassis-runtime) | [Standalone controls and state](docs/design/component-schema.md#semantic-controls-versus-audio-topology), audio component lifecycle, ports, buffers, automation and realtime communication |
| [chassis-clap](crates/chassis-clap) | CLAP deployment through Clack; mapped audio and coherent parameter/custom-state projection |
| [clap-conformance](examples/clap-conformance) | One DSP library used in direct embedding and a CLAP export for parameter, automation, and state checks |
| [clap-delayed-probe](examples/clap-delayed-probe) | Fixed-delay component for latency/PDC qualification |
| [clap-note-probe](examples/clap-note-probe) | Output-only native-note instrument for ordering, expression, and voice-feedback qualification |
| [clap-midi-probe](examples/clap-midi-probe) | Zero-audio MIDI 1/SysEx and MIDI 2/UMP processor for routing, ownership, and backpressure qualification |

For supported events, state, controls and host limitations, see the [qualified SDK baseline](docs/design/sdk-baseline.md) and [qualification evidence](docs/design/validation.md#pre-release-qualification-scope). The M4 qualification applies to `90dd4b6`, not later revisions.

## Design

`Component` defines the schema, state policy, and processor factory. `BoundComponent<C>` keeps that definition and one immutable schema on the control side. `InstanceRuntime<P>` owns durable parameter and semantic state and coordinates activation. `Processor` owns active DSP history. The same processor model is usable through CLAP, directly inside another Rust application, and for sequential offline processing.

DSP implements `Process<S>` with a borrowed `ProcessBlock<'_, S>`. Safe channel enum views support in-place, separate input/output, and cross-channel algorithms without callback-owned collections. Setup-resolved typed parameter handles provide base/effective trajectories from the block's consumed controls. For presets without an audio processor, see the [standalone state test](crates/chassis-runtime/tests/visual_state.rs). A `ClapExport` supplies a component factory and one `ClapDescriptor` without adding CLAP to the DSP library.

- [Architecture](docs/architecture.md)
- [Media time and window availability](docs/design/media-execution.md)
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
