# Pinned Clack Adapter Audit

Status: current dependency/trust-boundary audit for the native CLAP adapter; not a DAW production-qualification record.

## Selected source

Chassis currently pins Clack at:

```text
repository: https://github.com/prokopyl/clack
revision:   c5975f9f89f0953b00768680357985d46178078a
```

The pinned source includes plugin/host main-thread reentrancy and adjacent safety/lifetime work. Its relevant crates use Edition 2024, declare Rust 1.85 MSRV, and are `MIT OR Apache-2.0`.

Release metadata refreshed 2026-10-11: registry `clack-plugin` 0.2.0 was published 2026-09-12, and GitHub `v0.2` now resolves to `27ca28391b57a61bad4bb5099288a7bf9247350d`. The old assertion that this tag identifies Chassis's pin is not current. See [dependency policy](../dependencies.md) for primary release metadata. Review the source delta and rerun adapter conformance before changing source/revision. Downgrading to the affected registry 0.1.1 line remains unacceptable.

The adapter resolves `vendor/clack/{common,plugin,extensions}` through repository-relative dependencies, including the edges between those crates. Each source is based on the pin above with the reviewed deltas below. A consumer pinning Chassis from Git gets the same tree without copying `[patch]` entries. The [external consumer gate](../../.github/scripts/check-external-clap.py) checks this from a separate Cargo root: it builds the pinned conformance export and verifies that each Clack crate comes from the same Chassis checkout.

The development-only `clack-host` retains the exact upstream Git revision. The Chassis workspace patches its common/plugin edges so the host and adapter use the same Rust types. `deny.toml` still allowlists only the Clack repository as the git-source exception. Vendored crates are excluded from workspace membership, not from the dependency graph.

## Why Chassis does not use published 0.1.1

Clack issue #89, "UB when hosts call CLAP API re-entrantly," documented that the plugin-side API incorrectly assumed CLAP callbacks could not be re-entered. Affected handlers received exclusive `&mut self`; synchronous host re-entry could therefore create overlapping mutable references and undefined behavior. Bitwig and `clap-wrapper` were cited as real-world reentrant callers.

PR #90 / commit `e8c956ae5c2ebabfee4abf28200fc66b484c47b3` corrected the plugin-side model by changing affected handler access from exclusive `&mut` to shared `&self` and requiring explicit interior mutability where mutation is genuinely needed. The `v0.2` release also includes the corresponding host-side re-entrancy work.

This matters directly to Chassis because:

- real hosts can synchronously re-enter CLAP callbacks;
- `clap-wrapper` remains the preferred first VST3/AU projection path;
- Chassis state load can synchronously call host parameter-rescan hooks;
- Chassis activation can synchronously call the host latency-change hook;
- a known aliasing/UB defect in that trust boundary is unacceptable for the framework's safety criteria.

The git dependency is therefore a safety/reproducibility exception, not a request to track Clack development head.

## Additional safety work included by the pin

The selected revision includes:

- plugin-side main-thread re-entrancy support;
- host-side main-thread re-entrancy support;
- cookie setter/SysEx APIs marked unsafe where required;
- GUI/window-handle lifetime tightening;
- the development 0.2.0 API/version changes.

Inclusion by revision is not proof by itself. Chassis tests the adapter paths it relies on and still treats a Clack revision/release change as an audit + conformance event.

## Thread and re-entrancy model fit

The pinned Clack API models:

- audio processor as `Send`, processed exclusively through `&mut`;
- main-thread state as neither `Send` nor `Sync`, with reentrant callbacks exposed through shared `&self`;
- shared state as `Send + Sync`.

This maps to Chassis as follows:

- `chassis_runtime::runtime::Processor` is not globally `Send`, because same-thread embedded runtimes remain valid;
- `chassis-clap` requires concrete processors to be `Send`, because CLAP may transfer the processor between host audio threads;
- processing remains exclusive and does not require `Sync` DSP state;
- `ChassisMainThread<C, D>` uses shared references for CLAP extension callbacks; mutable cross-domain projections use atomics/interior synchronization rather than exclusive main-thread borrows;
- state load and activation may call host extensions synchronously, so those code paths must remain safe if the host immediately re-enters plugin extension discovery.

The entry uses `PluginInstance::new_with_initializer`, not Clack's separate default-factory constructors. In the pinned `plugin/src/plugin/instance.rs`, `create_plugin` stores the initializer and `init` runs it with the main-thread handle. Clack pins the returned shared projection before calling the second-stage initializer and keeps it with the main-thread state in the wrapper. The closure that carries the bound product definition exists only during init; neither the factory nor the `Send + Sync` projection contains that definition. No vendored code changed.

The in-process host suite exercises this path with a non-`Send` definition and checks single schema construction through load and reactivation. It also covers plugin -> host -> plugin re-entry through parameter-rescan and latency-change callbacks in addition to the pinned dependency's own tests.

## Buffer boundary — reviewed 2026-10-13

Pinned Clack's `plugin/src/process/audio/pair.rs` constructs shared/mutable sample references before comparing their pointers. Exact-in-place behavior failed a default Miri probe while Tree Borrows passed; this is model-dependent evidence, not a demonstrated native crash. That API also does not establish whole callback partial/cross-channel/cross-port alias legality. The earlier attribution of complete pointer/alias validation to Clack was too strong.

Chassis now bypasses that sample-pair constructor. Clack's `Audio::raw_buffers()` supplies descriptor borrows; `chassis-clap/src/raw_audio.rs` reads pointer tables without constructing table/sample slices, validates complete mapped aliases, then constructs:


- `ChannelPair::InputOnly`;
- `ChannelPair::OutputOnly`;
- `ChannelPair::InputOutput` for disjoint input/output;
- `ChannelPair::InPlace` for exact aliasing represented by one mutable slice.

The adapter permits shared inputs and exact declared reciprocal in-place pairs; all other overlap involving writable samples is rejected before sample references. Chassis-owned sample-pointer unsafe code is isolated in `raw_audio`, with activation-owned scratch, O(C) storage, O(C²) alias validation, and lazy views borrowing the live source. Its scratch `Send` transfers no sample ownership. `chassis-runtime` still forbids unsafe code.

The host must supply valid live descriptor arrays and readable pointer tables, correctly initialized sample allocations of sufficient extent, metadata separate from samples, and exclusive writable access. Null/alignment/address/alias checks cannot prove pointer provenance, allocation length, initialization, or concurrency. Miri and native tests support the modeled paths, not arbitrary invalid C pointers.

Current in-process tests cover mapped main + sidechain topology, f32/f64 paths, minimum/maximum frame bounds, configured maximum parameter-event load, and allocation/deallocation across the complete adapter callback path.

### Multi-port test host

At `f42feb8`, strict-provenance Miri (Stacked Borrows, `4d56d8a174`) rejected the first table read in `offline_and_clap_match_a_partitioned_trim_trajectory_and_state`. The pinned **host** helper `AudioPorts::with_input_buffers` takes a fresh mutable slice of its pointer vector for each port. Building the sidechain table invalidated the earlier main table pointer before the plug-in ran. Reserving all four slots avoided reallocation but not the second borrow.

The [test host](../../crates/chassis-clap/tests/support/inputs.rs) now builds one table per `AudioPorts` and copies only the descriptors into a contiguous pair. Both owners and the sample loans outlive the call. Use this helper for main + sidechain tests; do not infer multi-port safety from a single-port pass. This changes neither the pinned dependency nor the shipping plug-in boundary.

## Current semantic mapping

Current native CLAP projection is:

```text
CLAP factory/init              -> construct/validate Chassis component + projections
CLAP activate                  -> InstanceRuntime activation + activation-scoped latency
CLAP start/process/stop        -> Clack lifecycle + Chassis process callback
CLAP reset                     -> InstanceRuntime::reset
CLAP deactivate                -> InstanceRuntime::deactivate
CLAP audio ports               -> setup-built stable mapped ports/process slots
CLAP process f32/f64           -> raw alias qualification -> safe views -> InstanceRuntime
CLAP params                    -> typed metadata + bounded mixed base/modulation controls
CLAP note ports                -> explicit stable IDs + direction-local host indices
CLAP native note/expression    -> checked ordered input + bounded caller-owned output
CLAP NOTE_END                  -> original input-port/voice lifetime feedback
CLAP MIDI 1/SysEx              -> opaque borrowed input + bounded shared output
CLAP MIDI 2/UMP                -> opaque four-word input + same shared output
CLAP state                     -> bounded CHSS save/load + coherent parameter/custom publication
CLAP render                    -> ProcessMode::Realtime / ProcessMode::Offline
CLAP latency                   -> activation snapshot + host change notification
CLAP transport                 -> bounded borrowed transport snapshot
```

The deterministic conformance export has audible sample-accurate `trim` automation, typed float/choice state, f32/f64 processing, and zero declared latency. A separate in-process delayed probe proves nonzero reported latency matches actual delayed audio sample-for-sample.

The output-only note probe exports two native input ports and both precisions, preserving actual mixed input order and reporting voice completion. The zero-audio MIDI probe routes opaque MIDI 1/SysEx and MIDI 2/UMP with timed controls and independent per-port dialects. GUI/editor APIs and broad application/host infrastructure remain deferred.

## Global modulation boundary — reviewed 2026-10-24

The existing pin's `common/src/events/event_types/param_value.rs` supplies `ParamModEvent`, its repr-C wrapper, and the existing unsafe `Event` implementation. `UnknownEvent::as_event_for_space` in `common/src/events.rs` checks space, type, and exact struct size before borrowing a typed event. Chassis recognizes value/modulation headers explicitly, rejecting wrong known sizes rather than treating a failed typed borrow as an unknown event. Host event pointers still require valid aligned storage covering the declared extent; these checks cannot establish provenance or host concurrency.

`common/src/events/pckn.rs::Match::from_raw` treats every negative integer as wildcard. The adapter instead checks each raw note/port/channel/key field equals exactly `-1`; `-2` must not become a global update. Correctly sized unknown parameter IDs are ignored before targeting/value validation. Known unsupported targeting or invalid values reject process before DSP.

`extensions/src/params/plugin.rs::flush` borrows the input list and dispatches to the active audio processor or inactive main-thread handler. Because it returns void, Chassis validates the bounded immutable recognized batch before applying any changes; malformed batches are ignored without logging. Timing is lost in flush, but list order is preserved. The later read-only output-descriptor correction below applies to this same flush entry point; modulation admission and publication are unchanged. Base-value publication now uses the [composed desired-state protocol](../design/parameters-state.md#complete-clap-state-publication): the process/flush domain has independent versioned ingress, so a valid flush set is not dropped merely because a complete-state writer is active. Neither its short publication gate nor the control writer's gate spans foreign calls. The inactive-flush regression reenters raw `get_value` from input-list callbacks and observes each preceding accepted point. This changes adapter synchronization, not the pinned ABI or event ownership.

The reviewed [CLAP event contract](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/events.h#L100-L109) defines modulation as a held amount set and effective base-plus-amount, not incremental accumulation. [Flush/threading](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/ext/params.h#L295-L306) serializes process and flush; activation is outside processing. Independent fixed-size scalar atomics therefore retain external amounts across adapter runtime lifetimes without coupling them to base/custom state publication. Relaxed operations carry no associated payload; save/load never access these scalars. Accepted modulation survives rejected base-state completion.

[Reset](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/plugin.h#L84-L90), activation, and state contracts do not specify a modulation-clear/resend protocol. Chassis preserves held input across these boundaries explicitly. This is not a universal state-load rule: [NIH-plug](https://github.com/robbert-vdh/nih-plug/blob/de421011f41a6d10fc8c7a6084e4f4dee0143683/src/wrapper/state.rs#L174-L238) preserves modulation while restoring base state, whereas [CLAP example parameter deserialization](https://github.com/free-audio/clap-plugins/blob/9fdaf3d667c25bb49ff7a04cd877491c48b56524/plugins/parameters.hh#L46-L60) invokes a reset that clears it. A custom-resource mismatch freezes consumed base and modulation before synchronization; desired amounts remain available for reactivation without retargeting old resources.

## Product controls and host service — reviewed 2026-11-13

At the same pin, `PluginMainThread::on_main_thread(&self)` permits reentry, not overlapping mutable product-controller borrows. Chassis owns one optional main-thread `RefCell` controller/gesture protocol and releases it before host wake/flush, rescan or restart calls. Deferred reentry is serviced again even when load stream I/O or component validation fails/panics. The Clack source and ABI wrappers are unchanged.

The pinned [params contract](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/ext/params.h) serializes process/flush, permits inactive-main/active-audio flush and forbids audio-thread `request_flush`. [Host extension lookup and request_callback](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/host.h) permit lookup during initialization, not before it, and schedule future main-thread service without a fixed deadline. Chassis looks up host params and requests initial service during main-thread initialization. Audio only requests main-thread service; that owner calls `request_flush`. Hosts without params support cannot accept local edits through this capability.

Typed `ParamGestureBeginEvent`, `ParamValueEvent` and `ParamGestureEndEvent` are offered through the existing scoped output wrapper, with offset zero before timed DSP output. Setup-allocated atomic SPSC storage preserves all accepted local history and reserves future End capacity. A refused output retains the front and suffix. A separate claim spans each stale check/host offer. Full loads prepare before registering a non-realtime handoff for commit; audio attempts remain single-try. The adapter records the live native thread identity in each instance while offering output, clears it before releasing the claim, and rejects load on that same instance and thread before stream access. The owner survives A → B → A reentry because B has a separate marker. Native identity calls have no input pointers or ownership transfer. Setup primes the platform call; the consumer does not touch Rust/dylib TLS. Read-only latest queries remain available. Input ingress never takes this delivery claim.

[Parameters/state](../design/parameters-state.md#bounded-clap-product-controls) owns admission, supersession, lifecycle and failure policies. The actual-entry fixture includes fresh/migrated audio-thread allocation checks, f32/f64 audio, concurrent main loading, nested host reentry, failed-load deferred service and reserved closure. A normalized edit accepted while DSP is in flight is synchronized next block, never by remapping after the completed tail hook. Bounded publication/delivery models, native heap probes and strict-provenance Miri establish different claims; packaged qualification of the default exports is not a real-DAW or enabled-controller dynamic-plugin claim. The [native controller-loading check](../design/validation.md#clap-control-delivery-after-dynamic-loading--2026-11-29) measures first-offer allocation separately.

## Tail and bypass boundary — reviewed 2026-10-30

The pinned [CLAP tail contract](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/ext/tail.h) permits plugin `get` on main or audio, while host `changed` is audio-only. Pinned `extensions/src/tail.rs` instead calls `PluginWrapper::audio_processor()?.as_ref().get()`. Presence checks do not establish borrow exclusion: a legal main-thread query can alias active mutable DSP, and synchronous notification re-entry can do the same. DSP requires `Send`, not `Sync`; inactive lookup also enters a reporting path.

Chassis registers its own standard tail vtable in `tail.rs`. The getter accesses only the shared atomic completed snapshot. Activation publishes before reentrant latency notification; notification itself is deferred to audio, with instance-owned debt surviving an unstarted activation. Finite lengths at or above `INT32_MAX` project to infinity rather than under-reporting. The retained `HostTail` wrapper only invokes the host callback through the audio handle. [Runtime services](../design/runtime-services.md) owns the semantic contract.

The [CLAP parameter contract](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/ext/params.h) defines `IS_BYPASS` as one stepped `0..1` parameter. The adapter sets it only for explicit Boolean role metadata. It does not authorize processing suppression or define latency/tail/crossfade policy.

## Output descriptors and typed-event provenance — reviewed 2026-10-30

CLAP `process.out_events` and `params.flush` supply a const descriptor. Queue mutation goes through its callback; this does not grant exclusive mutable ownership of the descriptor. Pinned process and flush cast it into `&mut OutputEvents`, whose safe replacement could overwrite host-owned read-only fields. The host process helper supplies a shared descriptor; its flush helper uses `as_raw_mut()`, so convenience-host flush tests alone miss this exposure.

The local common constructor `OutputEvents::with_raw` owns a stack-local descriptor/forwarder and scopes its mutable view through a higher-ranked callback. Pushes call the original function with the original table pointer and context. Plugin process and parameter flush use this constructor; public `Events` and extension handler signatures remain unchanged. This is bounded forwarding orchestration, not a measured zero-cost claim.

A second default-Miri failure exposed `Event::as_unknown` widening a header-only shared reference back to the full typed event. It now derives the raw header pointer directly from the whole event, preserving its extent/provenance. The unsafe `Event` contract and runtime event admission are unchanged.

The readonly-descriptor regression checks original pointer/context identity, callback success/failure, safe replacement, and actual inactive/active raw flush. Default Stacked Borrows now passes it and the full concurrent/reentrant tail test. The tail and active-save tests own stable raw audio tables: pinned host multiport construction reborrows its entire pointer table while deriving later port pointers, invalidating earlier pointers under Stacked Borrows. Host is a development fixture dependency, not shipped plugin code; that host helper is not qualified by these runs. Earlier Tree-Borrows success did not justify retaining the output ownership defect. These focused checks are not a whole-Clack or whole-workspace Miri qualification.

## State-stream ownership — reviewed 2026-11-12

The pinned [stream ABI](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/stream.h) and [state extension](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/ext/state.h) loan const stream descriptors on the main thread. Mutable I/O goes through the callback/context; it does not grant exclusive ownership of the descriptor. Default-Stacked-Borrows Miri with strict provenance reproduced an invalid unique retag in pinned `state/plugin.rs::save` before the activation-failure test reached activation. Both load and save used this cast.

`common/src/stream.rs` now supplies scoped `InputStream::with_raw` and `OutputStream::with_raw` constructors. Each owns a stack-local forwarding descriptor; calls retain the original descriptor address, context and exact return value. Higher-ranked callbacks prevent the borrowed view escaping through safe Rust, and safe replacement cannot overwrite the foreign table. Mutable raw descriptor access now requires unsafe code because replacing fields can invalidate subsequent safe I/O. Existing host callers already perform that access inside their unsafe ABI invocation; host source is unchanged.

The state plugin wrappers and the extension-authoring example in `plugin/src/extensions.rs` use these constructors. The two analogous `state_context.rs` callers are migrated and compile-checked with `cargo check -p chassis-clap --features clack-extensions/state-context --locked`; Chassis does not register that extension, and this is not runtime qualification of it. State bytes, handler signatures, partial-transfer behavior and error propagation are unchanged. Forwarding allocates nothing, but state I/O is control-thread work, not a realtime or measured zero-cost claim.

`tests/stream_descriptor.rs` checks immutable original tables, original pointer/context identity, partial transfers, EOF/error, absent callbacks, safe replacement and working original callbacks after the scope. Default-Stacked-Borrows strict-provenance Miri passes these three tests plus actual-entry activation/save and migration/load regressions. Four compile-fail examples reject borrowed-stream escape and safe raw-field mutation on both checked compilers. These vendor doctests are checked separately from workspace tests: build `chassis-clap` with Cargo JSON artifact output, then run `rustdoc --test vendor/clack/common/src/lib.rs --crate-name clack_common --edition 2024 -L dependency=target/debug/deps`, supplying `--extern` paths for the matching `clack_common`, `clap_sys` and `bitflags` artifacts and `--test-args=stream`. Do not select artifacts from a different compiler. Revision-scoped results belong to [validation](../design/validation.md); this is not whole-Clack Miri qualification.

## Native-note boundary — reviewed 2026-10-30

The pinned [CLAP events contract](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/events.h) defines exact `-1` wildcard addressing, zero-velocity note-on, held expression sets, and input-port `NOTE_END` feedback. Chassis checks raw fields before Clack's permissive negative-to-wildcard conversion. Native event downcasts check exact space/type/size; payloads of unclaimed dialects are never dereferenced. The complete raw list is bounded and time-validated before DSP; preallocated family/index scratch preserves stronger mixed-list order.

`extensions/src/note_ports/plugin.rs` reads immutable main-thread configuration through shared access. Unlike the pinned tail getter, this callback does not borrow live DSP. Setup rejects name truncation, invalid IDs, incomplete mappings, and unsupported dialects; native indices fit nonnegative `i16`.

Two additional same-pin corrections are confined to `common/src/events/event_types/note_expression.rs`: `NoteExpressionEvent` gains explicit `#[repr(C)]` required by its event/raw cast contract, and `NoteExpressionType::from_raw` decodes the omitted expression dimension (ID 4). Egress tests round-trip all seven typed expressions, note operations, and original input-port end feedback through the real event sink. Focused default-Stacked-Borrows Miri exercises these casts and the actual exported instrument ABI; revision-scoped results live in [validation](../design/validation.md).

The fixture retains deferred end feedback across blocks when its wildcard tuple would terminate a live retrigger. A regression fails the earlier per-block clearing implementation. Coalescing covered ended tuples leaves at most one deferred target for its single live voice, so activation capacity and output-attempt bounds remain sufficient without callback growth.

A separate unused host-side defect remains at this pin: `extensions/src/note_ports/host.rs` constructs `HostNotePorts` with `&&clap_host_note_ports`, a pointer to a reference rather than the vtable. Chassis does not register that host implementation; native metadata tests use the independent plugin-extension query wrappers. These tests do not qualify the unused host vtable or all Clack extension implementations.

## MIDI 1/SysEx boundary — reviewed 2026-10-30

The same pinned [CLAP events contract](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/events.h#L304-L333) defines a concrete unsigned `u16` MIDI port, exactly three MIDI bytes, and a separately borrowed SysEx payload. It specifies neither unused-byte normalization nor additional byte grammar/framing. Chassis preserves opaque contents and boundaries, including empty SysEx and zero-velocity note-on. The [note-port contract](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/ext/note-ports.h) supplies independent supported bits and one supported preference per port; no MPE/MIDI 2 capability is inferred.

`common/src/events/event_types/midi.rs::MidiEvent` gains `#[repr(C)]` required by its unsafe event/raw cast contract. `MidiSysExEvent` already has that layout. The subsequent MIDI 2 review below covers its separate wrapper correction. The adapter uses checked exact-size downcasts, not the raw helper constructors or unchecked core-space dispatcher. The pin's generated `from_raw`/reference helpers check type/space but not size; they are not validation for an untrusted record. `InputEvents::get` already assumes accessible storage covering the declared header extent.

Clack's unsafe `MidiSysExEvent::data<'a>()` permits an unconstrained return lifetime. The private adapter helper instead anchors its result to the checked callback event borrow, after byte/representability and positive-null checks. Empty data returns an empty slice without touching a null pointer. Activation scratch contains only copied metadata and host indices/sizes; a callback-local source reacquires records. Hosts must still provide initialized, immutable payload allocations of sufficient extent for process. Scalar checks cannot prove arbitrary pointer provenance, extent, or concurrency.

Output construction loans a core slice only through the immediate `try_push`. A retaining host must copy both descriptor and payload before returning. Clack `EventBuffer` and wrapper copies do not deep-copy payloads; the exported fixture's test host uses a preallocated owned payload arena. MIDI wrapper equality also omits time/flags, while SysEx equality compares pointers, so tests inspect explicit fields and copied bytes. Known live/do-not-record flags map explicitly; unknown MIDI header bits reject rather than disappear through Clack's truncating `flags()` accessor.

The event-only ABI fixture exposed a pre-existing empty-topology rejection in sample-precision discovery. With no audio ports there is no wire sample representation: after exact descriptor-count checks, Chassis dispatches the required f32 process capability while preserving the supplied callback frame count. A regression fails before this correction; unexpected audio descriptors remain invalid. Neither dummy audio buffers nor a second event-processing lifecycle are introduced.

## MIDI 2/UMP boundary — reviewed 2026-10-30

The pinned [CLAP MIDI 2 record](https://github.com/free-audio/clap/blob/a47f6badb49d948fd009998f28309cdab78979c9/include/clap/events.h#L336-L344) contains a concrete unsigned `u16` port and `uint32_t data[4]`, with no separate word-count field. Chassis copies all four numeric words without byte swapping, message-type validation, or unused-word normalization. MIDI 2's note-port bit and preferred dialect are independent of MIDI 1 and MPE; per-message input/output capability checks never infer one from another.

`common/src/events/event_types/midi.rs::Midi2Event` also lacked the C layout required by its unsafe event/raw cast contract and now gains `#[repr(C)]` at the same pin. Checked exact-size downcasts precede typed input access. Egress constructs the same typed wrapper and pushes it immediately. Fixed words need no additional unsafe adapter boundary, pointer loans, SysEx-byte allowance, or separate ordering/sink lifecycle. Known flags map explicitly; unknown MIDI 2 flags reject under the same policy as MIDI 1.

The [MIDI Association overview](https://midi.org/details-about-midi-2-0-midi-ci-profiles-and-property-exchange-updated-june-2023) distinguishes UMP, which can carry MIDI 1 or MIDI 2, from protocol/device compatibility requirements. This slice implements opaque four-word transport, not a variable-length UMP stream parser, discovery, reassembly, or MIDI 2 device compliance. File/container byte-order rules do not define the numeric CLAP in-memory word projection.

The pinned validator's `src/tests/rng.rs` generates native notes, MIDI 1, and parameter traffic, but no UMP or SysEx. Its success cannot establish UMP fidelity. Packaged validation exposed a panic when that legacy generator selected a MIDI 2-only port with no applicable event. An isolated tool patch selects only ports whose note dialect it can generate, preserving original indices; it adds no UMP generation and does not weaken plugin capabilities or test assertions. Actual-entry tests inspect four-word contents, header fields, mixed ordering, independent port routes, malformed admission, backpressure, and shared count limits; focused Miri exercises the new casts. [Validation](../design/validation.md) owns executed revision-scoped results.

## Parameter text boundary — reviewed 2026-10-24

At the same pin, `extensions/src/params/plugin.rs::ParamDisplayWriter` exposes remaining capacity excluding the terminator, but `write_str` copies only the available byte prefix and returns success. This can truncate within a UTF-8 code point; embedded NULs are not rejected.

The adapter's `parameters/control.rs::HostTextWriter` rejects either condition before forwarding a chunk. The core semantic formatter tracks writer failures even if author policy ignores `fmt::Error`, so the callback cannot report a successful truncated conversion. Actual-entry tests cover multibyte boundary cuts, NULs, and ignored writer errors. No Clack source patch is needed for this control-thread wrapper.

Parameter text delegates to descriptor policy without trimming custom syntax. Finite choice admission validates actual policy text against stable identity rather than banning raw labels independently. CLAP's stepped plain conversion still truncates before presentation; normalized framework controls do not redefine host plain automation. [Parameters/state](../design/parameters-state.md#control-mapping-and-presentation) owns these semantics.

## Failure containment and realtime evidence

The adapter rejects or contains invalid inputs before product DSP for the validated boundaries currently represented by core/Clack, including invalid activation bounds, unsupported audio mappings/sample representations, malformed callback dimensions, and invalid/beyond-budget parameter event streams.

Current mechanical evidence includes:

- failed product activation leaves the CLAP instance reusable;
- create/init/destroy without activation is repeatable;
- reactivation recomputes activation-scoped latency and can change sample-rate/block bounds;
- processor ownership can transfer to another audio thread without concurrent mutation;
- current main + sidechain f32/f64 callback paths allocate/deallocate zero times at the configured event bound in the test harness;
- frame-bound extremes are accepted and over-bound process blocks rejected;
- active state save linearizes to one completed parameter/custom generation;
- nonzero latency metadata matches an actual delayed impulse;
- state-rescan and latency host callbacks tolerate immediate plugin extension re-entry.

Clack remains the ABI/lifecycle/panic-containment owner, not the sample alias-validation owner. The reviewed Chassis adapter supplies that sample boundary.

### Realtime process rejection — local source delta reviewed 2026-10-23

Upstream `plugin/src/plugin/logging.rs` formats/allocates for host logging or writes stderr on error. The safe `ProcessStatus` API has no nonreporting error variant. Comparing the audited pin with release commit `27ca28391b57a61bad4bb5099288a7bf9247350d` confirmed that plugin process/error handling is unchanged; upgrading alone cannot close this gap. The release's other changes (event gesture decoding, descriptor/features, GUI/extension wrappers, and host wrapper bounds) are not adopted by this fix.

Common, plugin, and extensions are vendored from `c5975f9` with original source/tests and MIT/Apache license texts. Their manifests declare standalone metadata, local production dependencies and upstream lint settings; package versions do not change. The original nonlogging process correction is:

- `extensions/wrapper.rs`: a crate-private `handle_process` uses the existing pointer/lifecycle lookup and panic containment, returning `None` without calling `plugin_log`;
- `plugin/instance.rs`: the process ABI callback uses that helper. Its existing `None -> CLAP_PROCESS_ERROR` mapping is unchanged.

The later ownership corrections are `common/src/events.rs` (whole-event provenance), `common/src/events/io/output.rs` (scoped read-only table constructor), `plugin/src/process.rs` and `plugin/instance.rs` (scoped process events), and `extensions/src/params/plugin.rs` (scoped flush output). The common constructor is a new API; existing handler signatures remain unchanged. The native-expression layout/decoding, MIDI wrapper layout, and state-stream ownership corrections above complete the current Rust delta. The latter changes `common/src/stream.rs`, `extensions/src/state/plugin.rs`, `extensions/src/state_context.rs` and the documentation example in `plugin/src/extensions.rs`; other source is retained apart from trailing-whitespace normalization. Cargo resolves one copy of each patched crate for Chassis, extensions, and the test host. The [start rejection review](#processing-start-rejection) extends the nonlogging path to one more callback.

Chassis deterministic process errors carry static messages, so dropping them does not allocate/deallocate. Boxed/custom errors and arbitrary DSP panics are not covered: catch-unwind remains, but panic hooks, payloads, and arbitrary destructors need not be realtime-safe. Process failure terminates the run; this patch promises no post-panic reuse.

The actual-entry partial-alias rejection regression failed before this patch with one allocation. It now measures acceptance and rejection with zero allocations/deallocations and no host-log calls. No-host-log rejection was also measured locally; the source path cannot fall back to stderr. Packaged validator/fuzz and lifecycle/panic checks are recorded in [validation](../design/validation.md).

### Processing start rejection

At `f900325`, the vendored `plugin/instance.rs` also calls `handle_process` for `start_processing`. The two wrappers perform the same `from_raw` lookup and `handle_panic` call. The audio processor borrow, callback, error conversion and `.is_some()` mapping to the CLAP boolean are unchanged. On failure the helper drops the error instead of calling `plugin_log`, which formats a string for the host or writes stderr. This suppresses synchronous diagnostics for all start errors, including contained panics. The helper’s documentation is the only other vendor change. No host code, pin, ABI or lifetime changes.

The [failure checks](../design/validation.md#clap-terminal-failure) exercise both precision wrappers. This does not make panic hooks, payloads or arbitrary destructors realtime-safe. Reset still uses the ordinary wrapper and may log a contained panic.

Keep this delta narrow. Replace the vendored sources only when a reviewed upstream replacement preserves nonlogging process and start rejection, read-only event/stream descriptor ownership and scoped lifetimes, unsafe mutable stream-field access, event provenance, native-expression layout/decoding, and MIDI wrapper layout, and passes adapter qualification.

## Current qualification boundary

The configured Linux/macOS/Windows workflows package all four CLAP fixtures and run pinned `clap-validator` 0.4.1 plus bounded fuzz. The [validation guide](../design/validation.md) owns exact revision-scoped results; configured gates are not proof that an arbitrary later revision passed.

The REAPER baseline (2026-09-06) records macOS-arm64 coverage of scan/instantiate, deterministic automation render, state round-trip, active save, and PDC alignment; see `docs/design/validation.md` for the recorded matrix.

A manual adapter-overhead benchmark harness exists for representative local hardware; CI may compile it, but hosted-runner timing is not promoted as performance evidence.

## Refresh triggers

Re-audit when Clack changes revision/source form, the vendored patch changes, or a new extension path relies on previously unreviewed lifetime/unsafe behavior. Registry 0.2.0 is not a drop-in replacement for the local process-error fix.

Keep Rust, portable-host, validator, and fuzz gates green for the revision under review. Refresh the dated real-host/performance evidence when making corresponding current claims; neither the old REAPER run nor its benchmark automatically qualifies later changes. Additional real-host reentrancy evidence remains useful when available. Headless f64 semantics and host wire-precision preference are separate questions.
