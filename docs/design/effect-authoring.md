# Effect authoring redesign

Use the [authoring guide](authoring-api.md) for working code. Main-only stereo, static float declarations and linked frame traversal are implemented. Other sketches below describe caller responsibilities, not additional shipped APIs.

## What an author should decide

Start with the smallest useful program. A measurement needs samples. A managed effect adds controls, history and state. An export adds host identity and resource limits. An application that embeds the same effect should not need a plug-in dependency or a second version of its DSP.

The [external trial](validation.md#external-effect-authoring-trial) and [main-only test](validation.md#main-only-stereo-effect) exposed three distinct costs:

- A main-only effect previously declared ports, an explicit layout policy and a matching CLAP table. It now selects one schema constructor and one adapter mapping. The export must still choose the mapping: direct activation cannot decide which ports a host sees.
- Gain and wet mix now use one float declaration each for descriptors, typed activation and event addressing. Setup still resolves each handle against its own store; no derive or implicit injection is necessary.
- The [linked compressor](../../crates/chassis-runtime/examples/embedded_compressor.rs) previously reconstructed endpoints by hand. It now uses the [stereo transform](process-buffers.md#linked-stereo-frames).

Solve these independently. Do not require a new processor trait, package, global registry or procedural macro to get any one improvement.

## Five caller sketches

### 1. Gain: declare the meaning once

```rust,ignore
const LEVEL: FloatSpec = FloatSpec::new("level", "Level", 0., 1., 1.);
// Schema:
ComponentSchema::stereo_main_with_state(identity, version, vec![LEVEL.descriptor()?])
// Activation:
GainProcessor(LEVEL.resolve(parameters)?)
```

The spec is not live state. The store checks the key and type during setup. Explicit handles keep indices local and allow runtime-generated descriptors alongside static declarations. Keep the existing `Component` factory rather than adding a builder that must also model custom state and activation errors. Revisit generated binding only if larger schemas show significant repeated work.

The CLAP export still chooses descriptor identity, numeric parameter IDs and event bounds. Existing sidechain-capable exports retain their ports. Keep [one processing loop](authoring-api.md#sample-representation) across precisions where appropriate. Rounding, smoothing and subnormal policy remain DSP choices.

### 2. Linked compressor: work in frames

```rust,ignore
let mut mix = self.mix.cursor(block)?;
block.try_map_stereo(|offset, dry| {
    let wet = self.compressor.process_stereo(dry);
    Ok(blend(dry, wet, mix.value_at(offset)?))
})
```

The product prepares the detector at the accepted sample rate, advances it once per frame even when dry, and owns reset, latency and tail. The runtime resolves the main pair at activation. A frame operation reads both input samples before either output write, including reordered, split and mixed in-place views. It must not collect a block, allocate, silently skip an endpoint or transform an auxiliary input as main audio. Preserve the [buffer borrowing rules](process-buffers.md) and existing failure semantics. Keep the independent-channel transform for unlinked effects.

### 3. Sidechain compressor: require an explicit routing choice

```rust,ignore
let layout = StereoMain.with_optional_stereo_key(KEY_INPUT);
let detector = match active.input(KEY_INPUT) {
    Some(key) => DetectorSource::External(key),
    None => DetectorSource::Main,
};
```

A port being inactive is different from an active port carrying silence. The product chooses the fallback; the adapter supplies every advertised buffer. A main-only helper must reject unsupported topologies rather than guessing. Start with explicit endpoint views for keyed processing. Add a specialized frame traversal only if another real effect needs the same routing semantics.

### 4. Analyzer: no component tax

```rust,ignore
meter.observe(samples);
let report = meter.finish();
```

Keep the kernel usable on caller-owned slices without a schema, clock, format adapter or UI. An optional component can publish bounded observations. The application chooses display rate and history. Reject any authoring design that makes independent analysis depend on an active runtime.

### 5. Embedded application: retain control of the lifecycle

```rust,ignore
let bound = BoundComponent::new(effect)?;
let mut instance = bound.instantiate();
instance.apply_state_bytes(&bound, preset, limits)?;
instance.activate(&bound, config, layout)?;
instance.process_stereo_in_place(context, &mut planes)?;
instance.deactivate()?;
```

Keep this existing sequence available. The caller owns scheduling, limits, buffers, transport, publication and error recovery. Reuse the same component in CLAP. Exports must not smuggle a host or worker into an embedded client. Optional setup helpers must preserve distinct admission, activation and processing failures.

## Implementation choices to test

| Choice | Decision |
| --- | --- |
| Ordinary Rust helpers over current contracts | Start here. Compare a named main-only layout and typed declaration with today's explicit implementation. Reject helpers that merely rename calls. |
| Derive on a typed control struct | Consider only if unrelated products repeat binding code that plain Rust cannot remove cleanly. Compare compile errors, renaming, nested controls and dynamic schemas. A derive must not own state or generate the only usable API. |
| Separate `StereoEffect` lifecycle | Reject. It would need its own answers for activation, reset, state migration, latency, tails and failure. A borrowed frame transform is a smaller boundary. |
| Universal builder for every processor | Reject. A fixed stereo insert should not force an instrument, multi-output processor or runtime-generated schema through its assumptions. |

Prefer replacing weak pre-alpha interfaces over maintaining two ways to express the same operation. Before removal, demonstrate an equivalent path for external callers, including allocation bounds and diagnostics. Keep explicit construction where it enables additional behavior.

## Acceptance

Compare current and proposed consumers side by side. Count repeated declarations and unchecked lookups, not just lines. Record which errors the compiler catches, which setup rejects and whether a failure can first appear in processing. Test a renamed display label, reordered controls, an invalid mapping and an unsupported layout. Confirm independent instances do not share mutable values.

A successful design lets a new caller build gain and linked compression without reconstructing channel routing, while the sidechain, analyzer and existing dynamic fixtures retain their capabilities. Verify direct and exported automation and recall, test realtime bounds separately, then repeat the external build from public instructions. Do not infer format, host or release qualification from those Rust tests.
