# Chassis State Format

Status: bounded semantic-state prototype implemented; **not yet a stable wire-format promise**. Exact qualification belongs to [validation](validation.md). The runtime now owns complete parameter + custom semantic state transactionally. CHSS envelope v1 remains provisional pending an explicit compatibility policy and qualification of the selected supported boundaries; unselected formats are not promotion prerequisites.

## Goal

Use one deterministic, bounded, format-independent semantic representation for plugin formats, standalone/embedded deployment, and presets.

Optimize for long-lived compatibility and migration safety rather than serializing Rust implementation layout.

[Standalone semantic state](component-schema.md#semantic-controls-versus-audio-topology) and audio components share document conversion, identity checks before migration, complete parameter validation and custom policy admission. Binding authority and execution resources are never serialized.

## Semantic document

The durable contract is `StateDocument`:

```text
StateDocument
├── canonical component identity
├── component schema version
└── entries keyed by stable semantic identity
    ├── parameter/input.gain -> Float(-3.0)
    ├── parameter/mode       -> Choice("clean")
    ├── state/quality        -> Choice("high")
    └── state/custom-data    -> Bytes(...)
```

Encoding canonicalizes entries lexicographically by UTF-8 key bytes. Runtime indices, object addresses, Rust enum discriminants, and struct layout are never durable identities.

## Why not serialize Rust structs directly

A stable serializer does not make a changing Rust struct a good compatibility schema. Direct struct serialization couples product state to declaration, nesting, enum, and implementation-type changes.

Chassis instead keeps stable semantic keys and a deliberately small value set. A richer product-owned field may use bounded bytes with its own stable codec/version/migration tests.

Changing a Rust implementation type is safe when the stable semantic key and codec/migration contract remain compatible.

## Semantic value types

The current prototype supports:

- boolean;
- signed integer;
- unsigned integer;
- finite IEEE-754 `f64`;
- UTF-8 text;
- stable choice identifier;
- bounded product-owned bytes.

Parameter values persist in meaningful plain units, not host-normalized 0..1 values. Typed insertion and decoding share semantic-value validation, so NaN, infinity, and invalid choice identifiers cannot enter a `StateDocument`, including migration output. Encoding owns byte/resource bounds rather than delaying semantic validation until save. `-0.0` is canonicalized to `0.0` by the current envelope.

Runtime DSP history is never serialized merely because its Rust type can be serialized.

## Prototype envelope

The current CHSS envelope is length-delimited little-endian data:

```text
header
  magic                 "CHSS"
  envelope_version      u16
  component_id_length   u16
  schema_version        u32
  entry_count           u32
  component_id_bytes    UTF-8

entry repeated entry_count times
  key_length            u16
  value_type            u8
  reserved_flags        u8
  payload_length        u32
  key_bytes             UTF-8
  payload               type-specific bytes
```

In v1, `value_type` selects the payload below. Lengths count bytes. Strings have no length prefix or terminator inside the payload.

| Tag | Value | Payload |
| --- | --- | --- |
| 0 | Boolean | One byte: `00` for false or `01` for true |
| 1 | Signed | Eight-byte two’s-complement `i64`, little-endian |
| 2 | Unsigned | Eight-byte `u64`, little-endian |
| 3 | Float | Eight-byte finite IEEE-754 binary64, little-endian |
| 4 | Text | UTF-8, including any embedded NUL bytes |
| 5 | Choice | Nonempty UTF-8 identifier without whitespace or control characters |
| 6 | Bytes | Uninterpreted bytes |

The [wire test](../../crates/chassis-runtime/tests/state_golden.rs) checks all seven tags against hand-written bytes, independently of the writer. The checked-in binary v1 fixture preserves the historical bytes and must decode and re-encode byte-identically. The same bytes now exercise a component schema migration through direct runtime and CLAP restore. See [the migration test and bounded decoder fuzz results](validation.md#historical-chss-restore-and-bounded-fuzz--2026-11-30). These are regression checks, not an envelope stability promise.

## Canonical encoding

For one semantic document:

- component identity encoding is exact;
- entries are sorted lexicographically by canonical UTF-8 key bytes;
- duplicate and empty keys are rejected;
- integer widths and endianness are fixed;
- ordinary floats must be finite; typed entries and wire decoding canonicalize negative zero to positive zero;
- booleans have one encoding for each value;
- choice identifiers obey their stable-identity restrictions;
- UTF-8 is validated;
- reserved flags must be zero;
- unknown value tags fail safely.

## Bounds and hostile input

Host/project/preset bytes are untrusted.

`StateLimits` bounds:

- total encoded bytes;
- component-ID length (`max_component_id_bytes`);
- entry count;
- key length;
- individual payload length.

Limits are checked before associated allocation/copy. Length arithmetic uses checked operations. Parsing work is bounded by validated bytes/entries. `StateDocument::encoded_len_with_limits` performs the encoder's complete size admission without allocating an encoded buffer; successful encoding writes exactly that many bytes.

The qualified adversarial suite additionally checks:

- every proper truncation prefix of a valid rich document is rejected;
- each configured resource limit can reject an otherwise valid document;
- extreme declared component/key/payload/count lengths fail without backing bytes;
- a bounded single-byte corruption corpus never panics;
- repeated failed truncated runtime loads leave live state unchanged.

Large media/sample resources should use a future explicit resource mechanism rather than silently inflating project state.

## Envelope versus component schema

`envelope_version` describes Chassis bytes. `StateDocument::schema_version()` describes component semantics, paired with `component_id()`. `StateIdentity::schema_version()` supplies the runtime target. These names replace the earlier product vocabulary without changing field positions, widths, tags, or CHSS v1 bytes.

Component migration is adjacent:

```text
v1 -> v2 -> v3 -> current
```

`StateMigration` and `StateDocument::migrate_to()` require one unique adjacent step at a time, preserve component identity, verify the declared output schema, and keep typed component migration failures away from live runtime state. Missing, ambiguous, non-adjacent, identity-changing, and schema-mismatched steps fail before publication.

Keep a deterministic fixture for every actually released product schema. Newer unknown schemas fail by default unless a product explicitly proves a forward-compatibility rule.

## Transactional runtime ownership

`InstanceRuntime` now owns the complete accepted semantic state:

- framework-managed parameters in `ParameterStore`;
- canonical validated non-`parameter/` `StateEntry` values.

Normal complete load is:

```text
bytes
 -> validate limits + decode StateDocument
 -> migrate product schema
 -> construct complete current parameter candidate
 -> construct canonical custom-state candidate
 -> validate framework parameter domain
 -> validate component custom-state invariants
 -> publish parameter + custom state together
```

No live state is touched until all steps succeed. The framework admits parameter values against independent descriptor domains; `Component::validate_custom_state` admits the custom candidate, including relationships among its fields. Every admitted parameter combination must be meaningful with every admitted custom state; [state validity](parameters-state.md#state-validity-closure) owns that contract. Component rejection, migration failure, malformed input, and framework validation failure all leave both live domains unchanged.

`Component` owns custom defaults, custom-state validation, and adjacent migration registration; construction and loads cannot substitute per-call policy. The single `Component::activate(config, parameters, custom_state)` hook prepares accepted state off-thread. An accepted active custom-state change freezes the pre-load DSP parameter projection and requests restart. Until deactivation, incoming parameter events are checked but discarded without endpoint completion; desired parameter/custom state remains saveable. Reset and state reversion do not release the gate. Parameter-only loads remain live before this transition. Failed loads change neither desired state nor the gate. Persistence authority remains in `InstanceRuntime`, not in the active processor.

`BoundComponent` admits complete state, independently of an instance. Direct instances install it transactionally; deployments can project the admitted state without re-encoding a document. `ParameterStore` has no document export, encoding, or state-application methods. Validation reports direct `StateValidationError` variants for identity/version, unknown or missing parameters, and invalid parameter values. Byte loads add only the `StateLoadError` phase boundary; export uses `StateExportError`. Underlying codec, domain, migration, and component failures remain available through `Error::source`.

## Parameter state

Framework parameters encode automatically by canonical `parameter/<key>` identity. `StateEntry::parameter(key, value)` constructs this key and `StateEntry::parameter_key()` classifies it; core admission and deployment projections share this namespace owner. Even an empty suffix is reserved and fails parameter lookup rather than becoming custom state.

Parameter value encoding:

- float -> finite `Float`;
- integer -> `Signed`;
- bool -> `Boolean`;
- choice -> stable `Choice` ID.

Current descriptor definitions validate values after migration. Intentional semantic range/meaning changes belong in product migrations.

## Custom state

Custom product fields remain semantic entries rather than unrestricted arbitrary-Rust serialization.

The complete runtime state owner retains them in canonical order and publishes them in the same accepted generation as framework parameters. Products provide validation logic for their own semantic keys and may use bounded byte values for richer stable sub-codecs.

## Adapter behavior

CLAP/VST3 stream boundaries can carry canonical Chassis bytes directly through bounded readers/writers. AU may embed the same canonical payload in its required container while keeping format-specific metadata separate.

Adapters must not create a second persistence authority for the same component semantics.

The CLAP adapter persists complete parameter/custom state. One bound definition admits the original defaults and runs adjacent migrations and validation for each load before atomic projection.

At shared construction and after migration/validation of every load, CLAP also admits the complete candidate against its fixed save budget for **every parameter combination**, not just the selected values. It reserves each choice's longest UTF-8 stable ID alongside the candidate's custom payload, checks per-payload and aggregate wire bounds, and rejects before projection/publication or host notifications. Accepted scalar edits and automation therefore cannot outgrow that budget. A larger custom candidate may be semantically valid yet fail this deployment admission; save neither repairs nor truncates it.

Activation admits one complete projected snapshot, while active save captures one completed desired generation even during deferred resource restart. [Parameters/state](parameters-state.md#complete-clap-state-publication) owns epoch gating, in-flight block behavior, and off-callback custom ownership/reclamation. This support does not establish a stable CHSS compatibility promise or background resource adoption.

Short/partial stream reads/writes and backend errors are real boundary cases and require adapter tests rather than an assumption that state arrives in one complete call. The [native VST3 state probe](validation.md#vst3-state-stream-probe) tests the inactive-only `IComponent` load and serialized save subset. It does not infer a normalized automation anchor from the stored plain value or qualify active/concurrent VST3 loads.

## Evidence through `62b96cc`

Qualified core evidence includes:

- all semantic value round trips;
- deterministic ordering and negative-zero canonicalization;
- invalid tag/flags/bool/float/choice rejection;
- duplicate/empty key rejection;
- explicit resource bounds;
- checked-in legacy v1 binary fixture with byte-identical re-encoding;
- adjacent migration and legacy-key migration fixture;
- adversarial truncation/declared-length/corruption corpus;
- failure-atomic runtime byte loads;
- parameter + custom state transactional publication;
- product validation failure atomic across both domains;
- migrated complete byte load;
- complete-state export and activation visibility.

## Candidate reader and writer policy

This is the policy to qualify before freezing v1, not a compatibility promise for pre-release builds.

- **Envelope compatibility.** The writer emits canonical CHSS v1. Within a future stable v1 line, readers must accept files from its earlier writers that fit the supported limits. Reject unknown envelope versions, reserved flags, unknown value tags and trailing bytes; do not guess, skip fields, or partially restore. A new incompatible encoding needs a different envelope version and a separate decision about retaining the v1 reader. Older readers need not understand future envelopes.
- **Limits are part of the boundary.** The current default contract is 1 MiB total, 1,024 UTF-8 bytes for component identity, 4,096 entries, 4,096 UTF-8 bytes per key, and 1 MiB per payload. The complete envelope counts toward the total. CLAP uses those bounds for both load and save; embeddings may pass explicit `StateLimits`, so a file allowed by one embedding is not automatically allowed by another. Lowering a stable default can make previously emitted files unreadable.
- **Component compatibility is separate.** Match the semantic component ID before migration. Accept the current complete schema or run the component's adjacent migrations from the older schema. Reject a newer schema, a missing migration or an invalid result without replacing live state. A component shipping a different schema must retain migration fixtures for every schema it supports. CHSS does not infer a renamed key or promise compatibility for product-owned byte payloads.

## v1 promotion gates still open

The current evidence includes [active state publication](validation.md#active-state-save-evidence), [partial CLAP stream tests](../../crates/chassis-clap/tests/stream_descriptor.rs), and the [same historical fixture through runtime and CLAP](validation.md#historical-chss-restore-and-bounded-fuzz--2026-11-30). Keep those checks revision-scoped. If another adapter is selected, compare its round trips against the supported paths.

Before promising CHSS compatibility, decide which envelope versions readers will accept, the bounds that accompany that promise, and how released component schemas are migrated and tested. Use the [repeatable decoder targets](../../tools/chss-fuzz/README.md) for sustained campaigns beyond the recorded bounded runs. Keep deterministic fixtures for every released component schema; fuzzing supplements rather than replaces review.

## Dependency position

The current codec remains standard-library-only so its wire behavior and bounds are explicit. Any future codec dependency must be permissively licensed for commercial use, have a stable documented format, support strict bounds, and preserve semantic identities independently from Rust memory/type layout.
