# Parameters, Automation, and State

Status: typed parameter schema/store, prepared float mapping, normalized scalar edits/provenance, non-realtime text policy, dense realtime identity, borrowed sample-accurate plain/normalized float automation and global float modulation, durable `InstanceRuntime` ownership, complete semantic state replacement, CLAP float/integer/boolean/choice projection, and generation-checked complete CLAP state publication are implemented. Public API and the CHSS wire format remain pre-alpha.

Standalone callers use [semantic controls](component-schema.md#semantic-controls-versus-audio-topology) without an execution model. Audio automation applies the timing rules below; other domains do not inherit an audio block clock.

## Identity

`FloatSpec` holds static declaration metadata only. Building a descriptor validates the definition. Resolving the declaration checks key and type against a store and returns a schema-local `FloatParameter`; it neither stores current values nor verifies that two schemas agree on range, mapping or defaults. Resolve again for each new schema. Use owned descriptors directly for generated metadata.

Persistent parameter identity is a stable `ParameterKey`. Rust names, declaration order, display labels, backend IDs, and runtime indices are not persistence identity.

Realtime processing uses a schema-local dense projection:

```text
ParameterKey (persistent) -> ParameterIndex (runtime only)
```

Adapters resolve backend IDs to dense indices during setup. `ParameterIndex` is never serialized.

DSP authors resolve `FloatParameter`, `IntegerParameter`, `BooleanParameter`, and `ChoiceParameter` through the store's corresponding `*_parameter(key)` methods during setup. Unknown keys and wrong types fail there. Handles read typed base values and construct block cursors without manually coupling indices, tagged values, descriptors, and held modulation. Handles remain schema-local: using one with another schema's coincidentally matching index and type is a caller error, not something these handles detect. They are never serialized. Float handles cache the validated domain and modulation capability during setup. Constructing a cursor reads fixed-width consumed values/provenance, borrows that store's prepared mapper by dense index, and borrows events; it neither resolves stable keys nor clones/releases an owning mapper handle.

Choice option identities are stable semantic IDs for control/persistence. Setup resolves them to parameter-local `ChoiceIndex` values for events; callbacks validate/index options without scanning strings. These indices are never serialized. CLAP uses stepped plain option indices, advertises enum metadata, and requires policy-produced choice text to round-trip unambiguously. Per [CLAP's stepped contract](https://github.com/free-audio/clap/blob/main/include/clap/ext/params.h), in-range host doubles truncate toward zero consistently in process/flush/display conversion. Typed semantic stores and decoded state remain strict; host quantization does not weaken them.

## Four parameter concepts

Keep these distinct:

1. **base state** — current persistent/control value;
2. **automation trajectory** — timed host/application changes for the block;
3. **modulation** — process-time contribution that does not overwrite base state;
4. **effective DSP value** — the result after combination/product policy.

Base values, automation, and explicitly opted-in global additive float modulation are implemented. Per-note parameter modulation remains unsupported. Native note expression is a separate [event capability](events-transport.md#note-expression), not a parameter-state extension.

`ParameterEvents` and trajectory cursors borrow fixed-width event slices, not choice text or another persistent state store. The accepted event count therefore bounds shape-validation work independently of identifier length.

Explicit host ramps are reproduced without automatic extra smoothing. Smoothing remains product DSP policy unless real clients prove a common helper.

## Explicit bypass and Boolean timing

An explicitly marked bypass remains ordinary persistent Boolean base state, not a separate control stream or a DSP routing command. `BooleanParameter::cursor(block)` evaluates consumed stepped sets without allocation, preserving equal-offset source order and rejecting out-of-block or decreasing queries. Integer and choice handles provide the same stepped timing contract; choices remain dense parameter-local indices. The lower-level `ParameterEvents` cursor constructors remain available for explicitly supplied baselines. It ignores other parameters and modulation; linear Boolean points are invalid. The existing event budget, endpoint completion, and custom-resource gate apply unchanged. [Runtime services](runtime-services.md#bypass) owns role uniqueness, CLAP projection, and product DSP policy.

## Global additive float modulation

`ParameterDescriptor::with_global_modulation()` opts a float into one global plain-unit additive signal; it rejects integer, boolean, and choice domains. Resolve a `FloatParameter` during setup and use `handle.cursor(block)` for the effective trajectory. It couples that block's consumed base, held amount, events, and declared domain, combining them as `(base + amount).clamp(minimum, maximum)`, including finite addition overflowing to an endpoint. Non-modulatable floats use only their base trajectory, without scanning a second modulation cursor. `handle.base_cursor(block)` explicitly omits modulation. The lower-level `GlobalFloatModulation::cursor(base, amount)` composes already-constructed cursors; use `ParameterStore::float_cursor(events, index)` for a base that supports both plain and normalized points. Explicit low-level callers own schema/stream agreement. Control taper/text policy is not a DSP combination hook.

`ParameterEvent::modulation` replaces a finite held amount at a sample offset; it does not accumulate increments or constrain the amount to the base range. Only the effective sum is clamped. Base sets, linear endpoints, and modulation share `ParameterEvents`, source order, and one event budget. Base interpolation ignores modulation points, including during linear lookahead; amounts remain steps without invented smoothing or ramps.

`InstanceRuntime` owns this external held input separately from persistent state. New instances start at zero; successful blocks retain the final amount. Reset, deactivate/reactivate, and accepted state loads preserve it. An explicit zero clears it. Save excludes modulation, so reopening state in a fresh instance starts with zero. `set_modulation` validates dense identity, opt-in, and finiteness without changing base values. Validation failure or DSP panic commits no endpoints.

`ProcessBlock::modulation` supplies the consumed block-start amount. During a custom-resource transition, both consumed base and amount are frozen; admitted modulation still updates the desired held signal for the next activation without retargeting old resources. Do not sample a desired control view independently inside DSP.

CLAP advertises only global `IS_MODULATABLE` for opted-in floats. Targeted modulation is rejected rather than flattened. Its instance-lifetime scalar projection is independent of base/custom publication: state load/save never touch it, and an accepted modulation endpoint survives a lost base-state CAS. Matching custom epoch and a readable base generation are required before reseeding consumed modulation. Inactive/active flush changes the desired projection, not the active runtime directly. Flush validates its entire recognized batch before mutation, ignores timestamps, and retains list order; invalid batches are ignored because flush has no status return. Process and flush ignore unknown IDs/types but reject malformed recognized records and invalid known controls. The total-input bound applies to both; the combined parameter-event bound additionally applies per process block.

Preserving held modulation through state load is an explicit Chassis external-input policy, not a claimed CLAP mandate. The [pinned-source audit](../research/clack-pinned-adapter-audit.md#global-modulation-boundary--reviewed-2026-10-24) records the lifecycle evidence and boundary checks.

## Control mapping and presentation

`ParameterDescriptor` owns two distinct immutable configurations: `FloatMapping` for both float-normalization directions, and `ParameterControlPolicy` for non-realtime units, precision, formatting and parsing. Attach an already-prepared, value-comparable mapper with `with_float_mapping`; there is no separate presentation taper or normalization hook in the text policy. Configuration equality covers every behavior-affecting setting and participates in frozen-schema drift detection independently of allocation addresses. Neither configuration is persistence identity.

`FloatMapping::normalized_to_plain` has a realtime author contract: deterministic, bounded, nonblocking, allocation/deallocation-free evaluation, without mutable shared state or presentation calls, valid throughout finite `0..=1`. This is an author obligation like product DSP, not a machine-proven property of arbitrary Rust implementations. Off-thread `validate` admits the prepared configuration against the plain float domain; endpoint/default probes check basic usability, not whole-domain validity, inverses or monotonicity. Framework consumption validates each coordinate and mapped result and rejects invalid output rather than clamping it into apparent validity.

`FloatMapping::plain_to_normalized` is a **non-realtime representative conversion**, not reconstruction of prior source history. Use descriptor `value_to_normalized` / `normalized_to_value` and `format_value` / `parse_value` instead of raw hooks: they validate typed inputs/results and normalized bounds. General typed conversion remains non-realtime because choices may own text; dense normalized float mutation uses only the prepared forward method. Stores and persistent state retain typed plain-unit values. Timed normalized float points preserve source coordinates until evaluation maps them to plain base.

Floats default to robust linear mapping, including finite extreme/subnormal ranges. Discrete normalization is built in: nearest-step integer/choice mapping with ties toward the higher step, and Boolean switching at `0.5`. Default constant domains map to zero, and every valid normalized coordinate maps back to that constant. Numeric endpoints are exact, subject to finite interior `f64` resolution—not every wide integer or float can round-trip through a coordinate.

The implicit `DefaultParameterControl` supplies numeric display, `0`/`1` Booleans and choice names. Its parser trims outer whitespace and rejects ambiguous choice names.

Default numeric stepped **text** truncates toward zero after checking the unrounded domain, rather than using normalized-control rounding. Exact integer spellings preserve the whole `i64` range; fractional/scientific fallback requires magnitude below `2^53` to avoid accepting overflowing integer spellings through floating-point rounding. Custom policies own their syntax, units, precision, and supported lossy display round trips; parsers receive the original text. There is no mandatory unit registry or curve catalog.

Formatting propagates writer failure even if a policy swallows `fmt::Error`. Callers must discard partial output on failure. CLAP additionally rejects embedded NULs and insufficient buffer capacity rather than accepting Clack's silently truncated output. Choice admission checks each option's actual formatted text is nonempty, NUL-free, and parses to the original stable identity; custom policy may disambiguate or replace otherwise unusable raw labels.

CLAP retains its plain-unit ranges and stepped-double truncation in process/flush/display. Its text callbacks delegate to this same policy, but CLAP offers no hook to project an arbitrary framework normalized taper into a host's generic knob. Do not remap host automation or persisted values to imitate one. The [conformance configurations](../../examples/clap-conformance/dsp/src/trim_control.rs) separate percent text (`TrimControl`) from square-law normalization (`TrimMapping`) while DSP/state remain linear gain.

## Normalized scalar provenance

`ParameterStore` and `ParameterValuesMut` expose `set_normalized(key, coordinate)` for non-realtime stable-key edits and `set_normalized_index(index, coordinate)` for dense float edits. Dense success/rejection and `normalized_coordinate(index)` reads avoid framework allocation/deallocation, stable-identity lookup and inverse/presentation hooks. Invalid indices and non-floats return errors, not an unknown-coordinate value.

A successful normalized edit establishes the validated plain base and exact input coordinate in one replacement under exclusive borrowing. Rejection leaves both unchanged. This is failure-atomic scalar admission, not cross-thread atomic publication or timed automation completion: the edit immediately establishes the next base and does not await DSP.

The retained coordinate belongs to that canonical stored base, not an independently writable cache. `normalized_coordinate` returns `Some(n)` only for an explicitly normalized scalar origin or successfully completed normalized endpoint; `None` means no retained provenance. Every successful plain replacement clears it, even for equal values: stable/dense setters, default-value reset, plain automation endpoint completion, and every accepted complete state load, including identical or parameter-only loads. Rejected edits/loads, event-free blocks and modulation-only completion preserve it. Processor-history reset and deactivate/reactivate preserve the base/coordinate pair; default-value reset is a different operation.

`normalized_value(index)` is non-realtime presentation: prefer exact retained provenance, otherwise use the mapper's representative inverse **without filling the cache**. This preserves distinct coordinates in a non-injective mapping's flat region without pretending plain state can recover them. Serialization still writes only semantic plain base values, never transient coordinates or held modulation; fresh state reopen has unknown provenance.

During a pending custom-resource restart, the first moved frozen parameter store includes its original pair. Desired normalized/plain edits and later state loads cannot retarget that projection. Timed normalized points use the same pair and lifecycle rules, but publish only after successful DSP and tail completion as specified below.

## Base-state authority

`InstanceRuntime<P>` owns the canonical format-independent `ParameterStore` for a retained core instance. Base values survive processor deactivate/reactivate cycles.

CLAP host lifetimes split long-lived shared/main-thread objects from the active audio processor. `chassis-clap` therefore keeps one adapter-local desired parameter/custom-state projection. Activation admits a coherent complete snapshot into a fresh `InstanceRuntime`; subsequent scalar synchronization is allowed only while its custom-resource generation matches. This projection exists because of deployment lifetime, not as permission for a second semantic authority.

Outside the pending custom-state transition described below, a successful process call retains each parameter's final automation point in `InstanceRuntime`'s durable store. Untouched parameters remain unchanged; equal-offset source order determines the last value. Validation failure or a DSP panic commits no endpoints. Direct clients therefore carry values into event-free blocks, state export, and reactivation without replaying events themselves. Subsequent control edits use exclusive runtime access and override that completion.

Linear points are block-local endpoints, not future ramp targets. A ramp spanning blocks must be clipped by its source into local points; provide the next block's offset-zero value when needed to preserve the original slope. No pending ramp or hidden extrapolation is retained. [Ramp projection](composition.md#block-delivery) supplies those local points without choosing a schedule or adding smoothing. [Authored lines](composition.md#authored-linear-ramps) interpolate normalized coordinates before mapping and plain values in parameter units. Source construction does not replace schema or block admission.

Choice values in the store share schema-owned IDs, including values accepted from control edits or decoded state. Each stored choice also caches its parameter-local dense index at the sole mutation boundary. `get_event_value` and `set_event_value` project durable base values through fixed-width payloads without scanning stable identities; CLAP uses them for synchronization and completed publication, and flush keeps already-normalized dense values. Control/state lookup remains off-thread. Realtime choice replacement/drop is safe because an event never owns the last ID allocation reference. Serialization still writes stable choice IDs, never the cached index.

## Trajectory portability before stabilization

**Implemented:** one bounded `ParameterEvents` stream carries plain `Set` / `Linear`, float `NormalizedSet` / `NormalizedLinear`, and held plain-unit modulation. `ParameterEvent::normalized_set` establishes an explicit coordinate at its offset. `normalized_linear` reaches a source-coordinate endpoint from the preceding normalized point, or the canonical retained coordinate at block offset zero. Unknown provenance requires an explicit normalized set—even a normalized linear point at offset zero cannot silently reseed. Every preceding plain point clears that eligibility, including equal values; modulation neither clears nor establishes it.

The next linear endpoint selects its interpolation domain. A plain linear point after a normalized point interpolates from its mapped plain value; a normalized linear point after a plain point is rejected unless an explicit normalized set intervenes. Equal-offset source order is preserved: retain the first upcoming point for the incoming segment, then consume all points at that offset. A later overwrite cannot erase the ramp leading to that timestamp.

Typed float handles and `ParameterStore::float_cursor` borrow the consumed base/coordinate pair and mapper, never future completion scratch. The explicit-plain-baseline `ParameterEvents::float_cursor` has no mapping capability and returns an error when normalized evaluation is needed, rather than treating coordinates as plain values or skipping those points. Modulation cursors ignore all base domains. The [source-contract reference](../../crates/chassis-runtime/tests/support/trajectory_portability.rs) checks compact production cursors against independent mathematics and bounded dense expansion; [actual-runtime cases](../../crates/chassis-runtime/tests/support/normalized_trajectories.rs) protect admission, mixed domains, completion and lifecycle behavior. [Validation](validation.md) owns executed checks and their limits.

[VST3's parameter queue contract](https://steinbergmedia.github.io/vst3_doc/vstinterfaces/classSteinberg_1_1Vst_1_1IParamValueQueue.html), checked against [header revision `4f547e8`](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/4f547e8e102b47de4a8b8aaf343c73b700786372/vst/ivstparameterchanges.h) on 2026-11-12, supplies normalized linear segments and can omit the first point in favor of an implicit sample -1 baseline. Converting endpoints and interpolating plain values is not equivalent under nonlinear mapping: with `plain = normalized²`, the midpoint is `0.25`, not `0.5`. Independently, a ramp from zero at sample -1 to one at sample 3 starts at `0.25`, not zero. Empty subsequent queues hold the consumed value; they do not extrapolate. Recheck these source assumptions when adding or changing a source adapter. Current CLAP plain-value steps do not expose either mismatch.

Preserve source-coordinate interpolation and map its evaluated base value to plain units **before** adding held plain-unit modulation and clamping. The proof demonstrates compact evaluation by clipping the source segment to an explicit sample-zero coordinate before mapping, then retaining its source-coordinate endpoints. An exposed negative runtime offset is therefore not required, and globally changing the existing plain ramp's anchor would be incorrect. Independent source queues provide no causal cross-parameter tie order; deterministic merging must not invent one. The reference admits strictly increasing offsets within each queue, without claiming a source-wide duplicate-offset rule.

The prepared `FloatMapping` capability above supplies the required forward-evaluation contract; inverse and text hooks remain non-realtime. Endpoint/default probes do not prove an author's whole-domain or realtime obligations. Exact plain-step expansion is a reference and possible explicitly bounded fallback, not the general default: expanding `Q` queues over `F` frames consumes `Q × F` records plus other admitted events, independently of the source-point budget. With the current independent cursors, `P` consumers each scan the merged `E` records; dense expansion can therefore add `O(P × E)` traversal work. This is a structural bound, not measured performance.

All points share the existing event count and block-offset bounds; explicit anchors consume that same budget. Shape validation rejects non-finite/out-of-range coordinates. `ParameterStore::validate_events` mutates only reusable admission scratch: every endpoint is checked, including overwritten ones, and the last validated plain/coordinate pair per parameter is staged before DSP. Normalized batches take `O(P + E)` admission work and `O(P)` setup-allocated scratch for `P` schema parameters and `E` events; plain-only admission remains `O(E)` without a scratch sweep. Completion walks the visible event view in `O(E)` and invokes no author mapper. Independent cursor traversal costs remain separate; this is not an indexing or performance claim.

Endpoint admission cannot prove whole-segment mapping validity. Cursor evaluation validates each consumed interior and returns an error for invalid output; products propagate evaluation failure through `ProcessError`. Invalid mapped values are never clamped into apparent validity. After successful DSP **and** tail completion, publish the staged plain value and exact endpoint coordinate together. Admission/DSP/tail failure publishes neither; event-free and modulation-only blocks retain the pair. Audio and arbitrary DSP history are not rolled back, so abandon damaged processors. Resource-transition withholding also withholds base/coordinate completion: original inputs are checked against desired provenance, while DSP borrows the first frozen consumed pair. Stale deployment completion cannot overwrite a newer desired generation.

A plain-origin value has no recoverable preceding source coordinate: mappings can be non-injective and inverse floating-point conversion can lose information. Never use a realtime inverse, modulated/clamped value, pre-callback scalar edit or separately writable cache to manufacture that history. A source must explicitly reseed the runtime after a plain edit/load and clip its own boundary law. A [VST3 fixture](validation.md#vst3-native-host-restore-probe) tests one new source origin: the host and projection agree off the callback to start from the same restored presentation, and the projection inserts the explicit runtime anchor only when automation arrives. This does not recover any pre-save source history or establish a production VST3 policy.

## Complete CLAP state publication

Realtime automation endpoint publication follows:

```text
synchronize scalars and the activation's custom epoch from completed generation G
 -> process the block and retain endpoints in the runtime
 -> project its completed values into preallocated scalar scratch
 -> attempt publication from G
 -> succeed only if G is still current
```

A newer control edit or state load advances the generation and causes stale realtime completion to be discarded. The audio thread never waits for control ownership.

The desired projection combines two serialized publication sources. The control source owns per-parameter plain/coordinate/revision cells, complete-replacement cutoff and fixed-width custom epoch. A local scalar edit changes only its cell; it neither overwrites unrelated ingress nor advances the replacement cutoff. Preallocated ingress cells retain the latest untimed host set or completed DSP pair and revision. Each parameter selects the newer cell. Complete replacement updates all control cells and clears coordinates; external plain replacement clears the affected coordinate even when the plain value is equal. These are one canonical desired view, not independently editable caches or the outbound notification history. Queries, save, activation and processing read that view without another audio callback; coordinates are never serialized.

Each source has even completed sequences and an odd in-progress token. The cached generation contains both source sequences; a snapshot validates both around all scalar/epoch reads. A shared atomic revision reservation orders mutations across sources. An accepted complete replacement supersedes earlier ingress; ingress ordered after that replacement remains effective even if published while its writer is in progress. A flush list retains point order but is not one transaction: a load may fall between points. Untimed sets to one parameter may coalesce to their last effective value. Every accepted custom payload change assigns its revision as the new resource epoch, including reversion; scalar-only writes preserve it.

CLAP serializes process and flush, including the transition between active-audio and inactive-main-thread flush. Those callbacks own the ingress source; main-thread local scalar edits and complete state loads own the separate control source. Flush never competes for control-writer ownership. Its recognized batch is completely validated before mutation, and each set publishes in bounded work before fetching the next foreign input event. No publication gate spans a host callback, including an input-list callback that reenters a main-thread value query. Realtime source acquisition is single-attempt and snapshots have eight attempts; only non-realtime readers/control writers may wait.

Custom entries stay behind a control-only ownership mutex. Complete load prepares and validates a candidate before taking that lock, publishes its scalars/epoch, then swaps custom ownership without a fallible step. Save and activation hold the same lock while capturing a completed scalar/epoch snapshot and copying custom entries. Encoding, stream I/O, host calls, and retired payload destruction occur after unlocking. The callback never takes this lock or adopts/reclaims custom payloads.

The adapter caches the combined generation its whole local store represents. Equal completed generations permit skipping an unchanged snapshot. Activation and block-start synchronization install coherent plain/coordinate pairs before product activation/DSP, invoking only the prepared forward mapper when a normalized pair needs installation. The token comes from that synchronization, never a new snapshot after DSP. Completion publishes only parameters actually touched by base events; modulation and unrelated parameters do not supersede local notification history. It claims the expected ingress sequence and checks the control sequence before and after reserving its revision, before writing payload. A newer control write defeats stale completion; later replacement obtains a higher revision. Completion invalidates the cache when its whole-store invariant no longer holds. Restoration occurs at the next block start, never after DSP/tail: a concurrent normalized edit must not invoke an author mapper during completion. Payload publication is Release/Acquire; cross-source revision reservation is AcqRel. The focused Loom model owns weak-memory evidence separately from native execution. Active save reads the coherent desired projection, not partially completed local values.

An epoch mismatch is checked before mutating runtime parameters and latches a resource-transition gate until deactivation. Subsequent controls/loads change saveable desired state only; reset and custom reversion cannot reopen the gate. DSP keeps old resources and their base/modulation projection, with timed controls withheld and no base endpoint publication. Accepted modulation updates only the desired external signal. A block already in flight when a load publishes may finish its old-generation DSP and retain local endpoints; that last old block establishes the frozen DSP baseline, but its stale completion cannot overwrite desired state.

If a bounded snapshot cannot establish a matching baseline, withhold parameter trajectories and completion for that block too: a custom load may have completed immediately before another writer acquired ownership. Contention alone does not latch the gate. Original event domains, shape, and bounds are checked before withholding events. Parameter-only changes remain live before a custom transition, and processor-originated restart requests do not impose this gate.

Revision exhaustion is terminal rather than wrapping into ABA ambiguity. The allocator reserves overflow headroom for the two possible source writers; source sequences cannot exhaust before the shared revision bound. Exhaustion rejects mutations without changing the final coherent values, which remain saveable. A void flush requests restart on publication failure; start/process and reactivation reject a terminally faulted instance rather than silently resume after an unaccepted edit. Replacing the instance is required; reset/reactivation do not reset revisions. An interrupted dirty publication is likewise terminal and cannot be saved as a completed operation.

## Persistent state

Persistent state is a format-independent semantic document:

```text
State
├── Chassis envelope version
├── component schema version
├── parameter base values by stable key
└── typed custom product fields
```

Transient processor history is not persisted by convention.

`InstanceRuntime` owns complete instance persistence: `state_document` and `encode_state` save the canonical generation; `apply_state` and `apply_state_bytes` accept an ordinary complete load. Identity and version come from the component schema; `ParameterStore` exposes typed control values, not a competing parameter-only document export or patch/load path. `StateDocument::{component_id, schema_version}` names the same semantic identity/version as `StateIdentity::{component, schema_version}`.

Normal project/preset load is a complete transactional replacement:

```text
bytes
 -> bounded decode
 -> adjacent schema migrations
 -> complete current parameter/custom candidate
 -> framework validation
 -> component custom-state validation
 -> publish accepted state together
```

Invalid decode, migration, framework values, unknown parameters, incomplete snapshots, or product validation leave live state and restart status unchanged. Typed insertion and decode enforce semantic-value validity before a document can be published.

`Component` supplies custom defaults, `validate_custom_state`, and registered adjacent migrations. The framework validates descriptor domains; the component validates required/unknown custom fields and relationships among those fields. Binding admits both defaults before any instance can be created, even for identity-free components. `BoundComponent` can admit a complete document independently of the runtime; the result is not a state mutation. Complete loads borrow the original binding and cannot substitute another definition's validator or migration list. Current-schema missing fields are errors, not requests to merge defaults or live state.

An ordinary load that first changes active custom state freezes the pre-load DSP base/modulation projection and requests reactivation. While the host/environment defers it, DSP keeps old resources and frozen controls; all parameter events are validated but withheld from DSP. Base endpoints are discarded; modulation endpoints update only the desired external signal. Desired parameter/custom state remains saveable. Later loads/control edits update desired state only; reset or state reversion cannot unfreeze DSP. Parameter-only changes remain live before this gate, and processor-originated restart requests do not impose it.

An opt-in [direct prepared load](runtime-services.md#persisted-resource-and-state-at-block-admission) instead publishes complete state at the admitted resource swap. Parameter events validate and complete in that same store; a plain load does not inherit normalized provenance. Save remains on the old generation until adoption. The adopted base/custom pair survives later DSP failure, but timed base/modulation endpoints do not. Gesture Change is revoked at adoption, not when the request is issued, and End authority is retained.

Direct `parameters_mut()` edits and realtime automation validate descriptor domains. Those domains define independently valid controls, not candidates for later semantic rejection. Use complete state replacement for coupled custom-state edits. Processors must safely handle every admitted effective control with their current resources, requesting restart and retaining a defined consumed configuration when necessary.

### State validity closure

**Implemented:** accepted control edits and successful automation preserve reloadable semantic state under the same schema and component policy. For descriptor domains `D₁ … Dₙ` and admitted custom states `C`, the semantic state space is `D₁ × … × Dₙ × C`. Every parameter combination must remain meaningful with every admitted custom state.

`Component::validate_custom_state(custom)` has no parameter candidate. Its policy must depend only on the custom candidate and immutable component definition, not current controls, processor history, or external resource availability. It runs off audio at binding and complete-state admission, not again at activation; the framework independently validates parameter domains. Complete replacement still publishes neither domain until both pass. Save serializes desired state unchanged, without repair or an additional semantic rejection path. A bounded deployment must also reserve serialization capacity for every descriptor-valid parameter combination with each accepted custom payload; [state format](state-format.md#adapter-behavior) owns CLAP's admission policy.

A variable-length table with an absolute independently writable selector must support every declared address in every admitted table. Otherwise change the control's meaning to a defined mapping valid for every table, or keep the dependent reference and table together in custom state. Similarly, independent low/high controls cannot require `low <= high` unless their DSP semantics define both orders. Disabling host automation does not turn an independently writable parameter into an atomic coupled transaction.

Semantic validity is not current-resource compatibility or guaranteed resource acquisition. Preparation may fail for operational reasons, but must not impose hidden semantic parameter constraints. Specialized old resources need defined, bounded behavior until replacement, including for held external modulation; an activation error or an out-of-range fallback must not conceal invalid admitted state. Compatible adoption remains separate [resource-lifecycle work](runtime-services.md#control---realtime-publication).

Direct active/inactive edits, successful automation, and actual-entry CLAP flush/save/reopen regressions protect this boundary. Frozen-generation fixtures use two valid addressable slots and distinguish old/new outputs, rather than relying on an invalid address to detect leaked controls.

`StateExportError` distinguishes missing identity, document construction, and encoding. `StateValidationError` directly identifies identity/version, parameter completeness/domain, component-schema, defaults, and component-policy failures; parameter failures do not require nested wrapper matching. `StateLoadError` distinguishes decode, migration, and validation. Wrapped failures retain their specific evidence through `Error::source`.

Migration/decoding are non-realtime operations. Retain fixtures for every released schema.

## Active state save

The complete CLAP save contract is locally executable:

- audio processing never waits for state save;
- the non-realtime save path obtains one coherent **completed** parameter/custom generation;
- a save racing a process block may linearize immediately before or immediately after the block's final endpoint publication;
- save cannot mix parameter values or independently sampled parameter/custom generations;
- accepted desired state remains saveable while old resources await reactivation;
- a newer control edit/state load defeats stale realtime publication;
- terminal generation exhaustion still permits coherent save of the final generation.

The [validation guide](validation.md) records production-helper, Loom, and actual CLAP-entry evidence for this contract.

A dated REAPER active-save/render baseline exists in the [validation guide](validation.md). Refresh it against changed exports; it is not automatic qualification of current head or other hosts.

## Exported automation evidence

The format-independent conformance processor already exercises sample-accurate float set/linear trajectories.

The exported CLAP conformance component now makes its `trim` float parameter drive f32/f64 DSP sample by sample through the same composed base/modulation cursor, with activation-cached dense identity and domain. This turns future validator/host automation runs into audible/differential semantic evidence instead of parameter-plumbing-only evidence.

The `mode` choice remains process-inert until a stepped-DSP conformance case is useful.

## Product-originated edits and modulation

`InstanceRuntime::controls()` implements the synchronous headless control protocol over the same canonical desired parameter store. Its optional gesture ledger is instance-lifetime metadata, outside both the active processor and the store moved into frozen controls. First access provisions it off-callback; processing performs no gesture scan or implicit notification work.

- `begin` / `change` / `end` use an opaque instance-bound token, with one open gesture per parameter. `edit` applies a discrete local change and returns ordered Begin/Value/End effects. Invalid values, duplicate begins, foreign/ended tokens and exhausted gesture serials publish nothing.
- `ControlValue::Plain` and `Normalized` use existing scalar admission. Local changes return validated plain-base notifications; external input returns no outbound effect. Equal plain writes still clear normalized provenance: value equality is not evidence of an acknowledgement.
- `control_observation` reads a fixed-width latest desired base/provenance/gesture snapshot without initializing the ledger or invoking hooks. It is not an ordered change log, an edit command, or an effective/modulated value. Observation never produces notification effects.
- Every accepted complete load, including identical state, revokes outstanding tokens' **change** authority but preserves their matching **End**. Rejected loads preserve both. A stale gesture must be ended before another begins on that parameter. Reset/deactivation/reactivation preserve gestures. Local edits after a custom-resource load affect desired/saveable state, not frozen DSP.
- Token destruction does not notify a host. `close` explicitly returns End effects for all live/stale/abandoned gestures, allocated off-thread, before controller detachment. Serial identities are never reused.

Returned effects are **not delivered notifications**. The embedding must serialize each accepted operation and complete ordered effect delivery against subsequent canonical/gesture mutation, including external/backend writes, complete loads and automation completion. Deliver effects outside the runtime borrow and defer or reject reentrant mutations until delivery completes; read-only queries can observe the already-published state. Returned effects are immutable; the runtime neither refreshes nor filters them. Holding effects while accepting further writes, including a replacement during a batch's delivery, requires a deployment-owned stale-effect/delivery protocol that this synchronous API does not provide. `parameters_mut()` remains an explicitly external, unnotified backend synchronization path; it does not generate local intent.

The [headless fixture](../../crates/chassis-runtime/tests/support/control_protocol.rs) exercises this public protocol while stopped, across loads/reactivation and alongside frozen resources. `GestureProtocol` separately exposes the same value-free, instance-branded authority for deployment owners. It neither owns a store nor delivers effects; a deployment composes it with its canonical state and delivery policy, rather than creating another ledger in the audio runtime.

## Bounded CLAP product controls

For an export `E: ClapExport`, `SingleComponentEntry<E, M, D>` optionally installs a product `D: ClapController<E::Component>` once per instance. A product-defined setup error rejects initialization before requesting a main-thread callback. The default `NoController` allocates no controller, gesture ledger or outbox. An enabled controller declares notification capacity (at least three) and a positive per-process/flush delivery bound. Its scoped `ClapControls` capability is main-thread-only, cannot escape the callback, and provides observation, begin/change/end, discrete edit and explicit close. [Authoring](authoring-api.md#clap-product-controller) shows selection and the runnable public-entry fixture.

- One instance-lifetime `GestureProtocol` owns gesture authority; one canonical projection owns desired values. Neither is recreated with DSP. Local edits synchronously publish their validated plain/exact-coordinate pair before notification. Host input and observation produce no local echo; equal plain input still clears provenance.
- Capacity admission precedes value or authority changes. Begin reserves its record **and future End**; change reserves a Value; discrete edit reserves all three records. Outstanding End credits are unavailable to other edits. End/close spend their existing credit even when ordinary capacity is full, delivery is in flight, or value revisions are faulted. Failed admission preserves state, tokens and history.
- Essential Begin/Value/End history is a setup-allocated SPSC FIFO, not latest-value ingress. The main-thread owner is the sole producer; CLAP-serialized process/flush is the sole consumer. Newer local movement does not coalesce earlier accepted Values. A refused host output retains that record and its entire suffix. Each inspected record, including a discarded stale Value, consumes the declared callback budget.
- A later complete load or completed external ingress **on the same parameter** suppresses older undelivered Values. Flush applies untimed host input before output offers. In process, even a point at sample zero supersedes only after successful DSP and endpoint publication; output offered before that publication is not recalled. Unrelated input and newer local edits do not suppress Values. Begin and End are never suppressed. Every accepted load, including identical state, invalidates change authority while preserving closure debt; rejection preserves both.
- A separate atomic delivery claim spans the stale check and one host `try_push`, never a source-publication gate. Scalar edits try once and may return `Busy`. Load borrows main-thread metadata, rejects reentry into an instance whose output offer is suspended on this OS thread (including A → B → A), then prepares the candidate without blocking delivery. A per-instance offer marker uses the native thread identity, not dynamically allocated TLS. Reentrant controller/load mutation is likewise rejected before stream I/O; latest-value queries may reenter.
- A prepared load registers for the delivery claim just before state and gesture commit. It waits for the current offer while new audio attempts defer; audio never waits. Input ingress remains independent. Source ownership is brief and never spans host or author calls. Load releases its claim/metadata before rescan/restart; rejection and panic also preserve deferred main-thread service.
- Inactive and active-stopped flushes and processing all drain the same queue. Untimed local records have offset zero and precede timed DSP output. Processing requests main-thread service when output remains; only main-thread service calls `request_flush`. Missing host params rejects local mutations as `HostUnavailable`, without preventing observation.
- Reset, deactivation/reactivation and pending custom-resource replacement preserve the controller, tokens and queue. Desired local changes remain saveable while DSP consumes its frozen old pair. A controller panic disables its driver, queues all reserved Ends and then reaches Clack containment. Terminal publication faults likewise close/disable it; audio faults request main-thread service even with an empty queue but live End debt. End delivery needs no new value revision.

Success means accepted local state/history, **not host receipt**. Eventual closure depends on continued host main-thread service, flush/process calls, output acceptance and a live instance; there is no deadline or delivery after destruction. Non-realtime load progress also depends on an in-flight foreign callback returning. `close` is explicit; dropping a token is not a host callback. Native windows, timers, workers, cross-thread control endpoints and DSP-originated parameter notifications are not supplied by this capability. A future realtime-originated notification path needs its own narrow bounded capability, not arbitrary main-thread host APIs from DSP.

The [actual-entry fixture](../../crates/chassis-clap/tests/host_product_controls.rs) covers admission/refusal prefixes, stale suppression, reentry, load races, lifecycle, normalized pairs and failure closure. [Publication](../../crates/chassis-clap/tests/publication_loom.rs) and [delivery](../../crates/chassis-clap/tests/control_delivery_loom.rs) models qualify separate bounded concurrency claims; native allocation and Miri evidence remain distinct. Modulation remains separate from persistent base state.

## Integration boundaries

Prepared adoption must preserve the same state and control authority. [Runtime services](runtime-services.md) owns resource transfer; do not generalize the CLAP scalar bridge into a second resource protocol.

Keep the bounded CLAP controller’s [headless checks](validation.md#bounded-clap-product-controls-and-m2-exit--2026-11-13) current when its contract changes. Test automation and state round trips separately for each adapter. Refresh named-host evidence only for the corresponding [host claim](sdk-baseline.md#compiler-targets-and-hosts).

## Authoring direction

```text
declare typed controls + stable identities + policy
        ↓
InstanceRuntime / deployment publication owns base-state semantics
        ↓
setup resolves identities into bounded dense realtime projections
        ↓
Processor consumes explicit trajectories/views
```

Macros/derives come only after real product code proves repeated mechanical declarations.
