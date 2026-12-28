# Dependency and License Policy

Chassis is intended to remain available under AGPL-3.0-or-later and under a separate proprietary commercial license. Dependencies therefore have two independent legal requirements:

1. compatibility with AGPL distribution; and
2. terms that also permit proprietary commercial Chassis builds.

Permissive dependencies normally satisfy both. They retain their own licenses/notices; the Chassis commercial license applies only to code for which Chassis has sufficient rights.

## Current workspace

`chassis-time` has no dependencies. Its use by the DSP audiovisual example is development-only.

`chassis-runtime` is std-only by default. The optional `shared-preparation` feature privately pins registry `rtrb =0.4.1` with default features disabled. It adds no runtime transitives or OS dependency and does not introduce unsafe code into Chassis. CLAP does not enable it. The crate is MIT OR Apache-2.0; distributions using the feature retain the applicable upstream notices.

The audit covers only capacity-one construction, single-element `push`/`pop`, and endpoint destruction. In 0.4.1, successful operations move one initialized value and publish head/tail with Release; when a cached cursor is insufficient the peer cursor is refreshed once with Acquire. Cursors and slot payload then order return-slot reuse across the two queues. There are no retries, allocations, wakeups or peer checks in these operations. The final endpoint uses the abandonment flag (Release update and Acquire before final teardown) to drop unread values and free storage. Chassis never drops that endpoint on a callback. The unused chunk APIs are not part of this contract. This registry release includes the forgotten-chunk-iterator lifetime correction; review the same operations and rerun ownership/heap checks before changing versions. Safe std channel and try-lock APIs do not give this queue's no-lock/no-wake contract.

The first CLAP adapter pins Clack to one exact git revision:

```text
repository: https://github.com/prokopyl/clack
revision:   c5975f9f89f0953b00768680357985d46178078a
```

The revision identifies Clack's development 0.2.0 workspace after the plugin-side reentrancy fix and the immediately following safety/lifetime work. The test host retains this exact Git source. The adapter reaches common, plugin, and extensions through repository-relative dependencies under `vendor/clack`, copied from that revision with narrowly reviewed nonlogging process and start rejection, read-only event/stream descriptor ownership and stream-field safety, typed-event provenance, native-expression layout/decoding, and MIDI 1/MIDI 2 wrapper layout corrections. Cargo ignores a dependency workspace's `[patch]` entries: the production path does not rely on them. The Chassis workspace patches common and plugin only to make the pinned test host share the adapter's Rust types. The [Clack audit](research/clack-pinned-adapter-audit.md) owns its provenance and complete source delta. Original MIT/Apache license texts are retained; Clack dependency versions are unchanged. `audio-ports`, `latency`, `note-ports`, `params`, `render`, `state`, and `tail` extensions are enabled for the plugin; tests additionally enable host-side support and logging observation.

The CLAP controller uses `libc` (Unix) or `windows-sys` (Windows) only for the native thread identity needed to reject same-thread load reentry while a host output offer is suspended. Both were already in the lockfile and use permissive MIT/Apache terms. The adapter primes the identity call during setup; an existing audio thread must not initialize Rust/dylib TLS just to deliver a record. Neither binding enters the format-independent runtime. The target linkage and first-offer heap check belong to [validation](design/validation.md).

### Why this git exception exists

The original audit selected the pin when registry 0.1.1 was the available release. On 2026-10-11, the crates.io API reports `clack-plugin` 0.2.0, published 2026-09-12, and the GitHub `v0.2` tag resolves to `27ca28391b57a61bad4bb5099288a7bf9247350d`, not the current Chassis pin. Registry availability has changed; source equivalence has not yet been audited. Clack issue #89 documents undefined behavior in the 0.1.1 release line when hosts call plugin APIs re-entrantly because plugin handlers were handed exclusive `&mut` access that real hosts can re-enter. The issue specifically cites Bitwig and `clap-wrapper`, which makes this material to Chassis's intended CLAP and later VST3/AU path.

The reentrancy fix changes affected plugin-side handlers to shared access where reentrancy requires it. Chassis must not downgrade to the affected 0.1.1 line. Adoption of registry 0.2.0 requires reviewing the source delta from the audited pin and rerunning adapter conformance; it is not an automatic dependency refresh.

This is a narrow safety exception to the normal crates.io preference, not a general acceptance of floating git dependencies:

- the git repository is explicitly allowlisted in `deny.toml`;
- the manifest pins a full commit SHA;
- upgrades require deliberate source/audit/conformance review;
- when a suitable safety-fixed Clack release is published, prefer returning to crates.io after validating that release.

Clack's workspace is Edition 2024, declares Rust 1.85 as its MSRV for the relevant crates, and is `MIT OR Apache-2.0`. Its underlying CLAP bindings and other current transitive dependencies use permissive terms compatible with both AGPL distribution and the intended separate proprietary Chassis license. The exact resolved dependency tree must still be reviewed after Cargo updates `Cargo.lock` locally.

The repository lockfile must be regenerated and reviewed by Cargo on the next local validation pass after dependency changes. Do not hand-edit git source entries or registry checksums into `Cargo.lock`.

## Optional spectral backend

The optional `chassis-dsp/spectral` feature requests registry [RustFFT 6.4.1](https://docs.rs/rustfft/6.4.1/rustfft/), pinned with default features disabled. Default DSP builds have no dependencies. The locked closure adds num-complex 0.4.6, num-integer 0.1.47, num-traits 0.2.19, primal-check 0.3.4, strength_reduce 0.2.4, transpose 0.2.3 and build dependency autocfg 1.5.2. All eight declare MIT OR Apache-2.0. Retain applicable notices under either distribution model. All-feature cargo-deny passed at adoption.

RustFFT supplies portable Rust planning and in-place transforms with caller scratch, without a native FFT installation. [RealFFT](https://docs.rs/realfft/3.5.1/realfft/) could save work on real input but would add a wrapper over RustFFT. A single complex buffer keeps forward and inverse storage shared. SciPy is an external reference only. The public `Complex64` re-export exposes num-complex type identity; review it on upgrades.

[Upstream](https://github.com/ejmahler/RustFFT) is active, including planner and architecture-specific performance work. The optional `spectral-simd` feature includes `spectral` and enables RustFFT’s AVX, SSE and NEON planners, not WebAssembly SIMD. It adds no packages. The safe planner chooses an available implementation; do not assume identical rounding between backends. Cargo feature unification can also enable these optimizations. On macOS arm64, a release probe reading 30 seconds of stereo PCM and accumulating bands at N = 4,096 took 59.5–60.5 ms with the portable backend versus 48.0–49.2 ms with native planning (five warm runs each). This motivates the opt-in, not a general speed guarantee. RustFFT contains unsafe internals even though Chassis calls safe APIs. This is an offline dependency decision, not an unsafe-code audit or realtime approval. Recheck the graph, advisories and [numerical fixtures](design/spectral.md#evidence) on upgrades.

## Normally acceptable license classes

Subject to source/security/attribution review:

- MIT / MIT-0
- Apache-2.0
- BSD-2-Clause / BSD-3-Clause / 0BSD
- ISC
- Zlib
- BSL-1.0
- CC0-1.0 / public-domain-equivalent grants
- Unicode-3.0 where required by ecosystem dependencies

A license outside this set requires an explicit review before adoption. Third-party strong-copyleft code is not incorporated into distributed Chassis artifacts by default because it can prevent the separate proprietary licensing path even when AGPL distribution itself would be compatible.

## Engineering review is separate from license review

A permissive license does not automatically make a dependency suitable.

For every dependency, review:

- ownership/lifecycle impact;
- maintenance activity and issue quality;
- unsafe/FFI surface;
- platform support;
- build/toolchain impact;
- transitive dependencies and source provenance;
- security/advisory posture;
- whether Chassis actually needs the abstraction.

For anything reachable from `Processor::process` or another deterministic realtime path, additionally audit:

- heap allocation after activation;
- blocking/locks/syscalls;
- destructor/reclamation behavior;
- boundedness of loops/queues/work;
- atomic memory ordering and unsafe invariants;
- measurable overhead versus an owned/simple implementation.

Dependencies are acceptable at non-realtime edges much more readily than on the critical audio path. Do not reimplement a mature peripheral crate merely for purity; do own or tightly audit code that becomes part of Chassis's realtime correctness contract.

## Current candidates / adopted dependencies

| Component | Role | License | Position |
| --- | --- | --- | --- |
| Chassis workspace | framework | AGPL-3.0-or-later + intended separate commercial license | current |
| `rtrb` 0.4.1 | one bounded typed exchange in direct embedding | MIT OR Apache-2.0 | private optional dependency; no CLAP integration |
| Clack `c5975f9` + local patches | low-level CLAP boundary | MIT OR Apache-2.0 | common/plugin/extensions corrections at the same pin; host unchanged; audit and validation own evidence |
| `clack-extensions` from same revision | CLAP extension wrappers | MIT OR Apache-2.0 | audio/note ports, latency, parameters, render mode, state, and host tail notification; local snapshot getter replaces unsafe live-DSP tail access |
| `clap-sys` 0.5.0 | raw CLAP ABI | MIT OR Apache-2.0 | direct adapter dependency for the shared-snapshot tail vtable; already used transitively by Clack |
| CLAP SDK | CLAP ABI specification | MIT | compatible |
| `clap-wrapper` | project CLAP into VST3/AU/AAX/standalone | MIT | not adopted; [v0.18.0 fails the timed VST3 source screen](research/vst3-wrapper-screen.md) |
| Steinberg VST3 SDK | VST3 SDK | MIT | compatible |
| Apple AudioUnitSDK | AUv2 SDK | Apache-2.0 | compatible |
| Iced | GUI adapter candidate | MIT | compatible; keep out of headless/core dependency graph |
| egui | alternate/debug GUI candidate | MIT OR Apache-2.0 | compatible |
| CPAL | standalone audio device I/O candidate | Apache-2.0 | compatible; standalone/device layer only |
| midir | standalone MIDI I/O candidate | MIT | compatible; standalone/device layer only |

Clack still owns CLAP ABI lifecycle, descriptor borrowing, and panic containment. Chassis owns the shared-snapshot tail ABI shim and a narrow unsafe sample-pointer boundary in `chassis-clap/src/raw_audio.rs`: it classifies the entire mapped alias topology before creating sample references rather than using pinned Clack's reference-first channel pairing. The pin is unchanged. Host pointer provenance/extent, initialization, metadata separation, and concurrency remain obligations; see the [audit](research/clack-pinned-adapter-audit.md). The local plugin patch bypasses synchronous reporting only for process callbacks, returning actual processing failure; arbitrary boxed errors and panics remain outside realtime qualification.

## Qualification tool source

CLAP qualification uses the exact validator revision in `.github/workflows/clap-conformance.yml`, with MIT-licensed global-modulation, native-expression range, and MIDI 2-only port-selection generator corrections under `vendor/clap-validator`. Their source deltas, regressions, isolated build, and refresh trigger are owned by [validation](design/validation.md#validator-source-and-local-fix). This is a development tool, not a new runtime dependency or part of distributed plugin artifacts; the Chassis lockfile and Clack pin are unchanged.

[CHSS decoder fuzzing](../tools/chss-fuzz/README.md) uses an isolated tooling workspace and lockfile. It pins `libfuzzer-sys` 0.4.12 (`(MIT OR Apache-2.0) AND NCSA`); its transitive dependencies offer permissive licenses. None links into the runtime or distributed artifacts.

The [VST3 process and state probe](../tools/vst3-probe/README.md) is another isolated test workspace. Its lockfile pins `vst3` 0.3.0 (published source revision [`2d86c81`](https://github.com/coupler-rs/vst3-rs/tree/2d86c810be3e22367f92438800cd96a3e9cd3a37)) and its only external transitive dependency, `com-scrape-types` 0.1.1. Both are MIT OR Apache-2.0. The generated queue bindings trace to [MIT Steinberg interface headers at `31d6eeb`](https://github.com/steinbergmedia/vst3_pluginterfaces/tree/31d6eeba6daaa3e2a8bfbe3e7a90ca0b7fbfbc1c). The default probe calls VST3 queue, audio, and state vtables through Rust COM fixtures. The standalone host checks fetch only those pinned MIT headers. They build a linked C++ restore fixture and a separate C++ host that loads two disposable Rust modules. Neither requires an installed SDK or SDK library. The conformance DSP is a development dependency for tests and examples only. The adapter and modules remain confined to this qualification workspace. Review production ABI, lifecycle, platform, and distribution obligations separately before adopting any VST3 runtime dependency.

The [format check](../.github/scripts/check-vst3-validator.sh) separately builds Steinberg's unmodified [validator from SDK 3.8.1 build 84](https://github.com/steinbergmedia/vst3sdk/tree/3cdf9ca5d1f5b1b21e0a86832aa4abe55607bd96). The parent and selected gitlinks (`base`, `cmake`, `pluginterfaces`, `public.sdk`) carry Steinberg's MIT license. The C++17 executable links the SDK hosting library, not Chassis. GUI support and plug-in examples are disabled. This is a disposable test tool, not a change to the Rust binding pin or an SDK artifact.

The [standalone output probe](../tools/device-probe) is an isolated, unpublished workspace with only local Rust dependencies. Its macOS driver uses the installed Apple SDK and system frameworks for local qualification. It vendors no SDK files and adds no device linkage to the runtime or plug-ins. This does not approve a production backend or distribution of SDK material.

## AAX exception

`clap-wrapper` is MIT, but AAX has separate Avid SDK/PACE requirements. The AAX SDK is available under GPLv3 or Avid's commercial SDK agreement. Proprietary AAX products therefore need appropriate Avid commercial terms independently of the Chassis commercial license.

Keep AAX-specific dependencies/code/tooling isolated from format-independent crates.

## Source policy

Prefer crates.io releases for normal Rust dependencies. Git dependencies require an explicit reason and full pinned revision because they weaken ordinary registry reproducibility/supply-chain review.

The current Clack pin is the only approved git-source exception. `deny.toml` allowlists that repository to retain the audited trust boundary until a replacement source passes review and qualification. The historical reason was the registry 0.1.1 reentrancy defect; registry 0.2.0 is now available, but retains the process-error reporter that required the local plugin patch. Replace the vendored sources only when a reviewed upstream replacement preserves the realtime failure and descriptor/provenance contracts recorded in the audit.

Release availability sources (checked 2026-10-11): [crates.io 0.2.0 metadata](https://crates.io/api/v1/crates/clack-plugin/0.2.0), [GitHub release](https://github.com/prokopyl/clack/releases/tag/v0.2), and [tag reference](https://api.github.com/repos/prokopyl/clack/git/ref/tags/v0.2).

`Cargo.lock` is committed. Chassis artifacts are plugin dylibs and, later, standalone executables where reproducible builds matter, and `cargo deny` audits the dependency graph from the lockfile. Keep it current with dependency changes.

Do not add wildcard dependency versions. Avoid duplicate major/version trees when practical, but do not contort correctness or platform support merely to eliminate harmless duplication.

## Checks

`deny.toml` is the machine-readable license/advisory/source policy. CI defines the following checks. Run them locally when changing the corresponding code and report actual results; the [validation guide](design/validation.md) records evidence boundaries:

```text
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-features --all-targets --locked -- -D warnings
cargo deny check
cargo machete
```

Now that third-party dependencies exist, `cargo machete` applies. Do not widen `deny.toml` merely to make a check pass. Review/document a new license/source class first.
