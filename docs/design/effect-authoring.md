# Effect authoring redesign

**Design direction, not a shipped API.** Use the [authoring guide](authoring-api.md) for working code. The sketches below specify what the caller should own. Names, types and the mechanism for binding declarations are open until tested in Rust.

## What an author should decide

Start with the smallest useful program. A measurement needs samples. A managed effect adds controls, history and state. An export adds host identity and resource limits. An application that embeds the same effect should not need a plug-in dependency or a second version of its DSP.

The [external trial](validation.md#external-effect-authoring-trial) and [main-only test](validation.md#main-only-stereo-effect) exposed three distinct costs:

- A main-only effect declares descriptors, a legal configuration and the same stereo relationship again in CLAP. Activating only the main pair does not hide a declared sidechain from the host.
- Gain, wet mix and trim are declared as floats, then looked up as floats again during activation. A wrong key or type surfaces late. The stable key is necessary; repeating the lookup by hand is not.
- The [linked compressor](../../crates/chassis-runtime/examples/embedded_compressor.rs) reconstructs left and right from several legal buffer representations before it can call its existing DSP. Changing how parameters are declared would do nothing for that problem.

Solve these independently. Do not require a new processor trait, package, global registry or procedural macro to get any one improvement.

## Five caller sketches

### 1. Gain: declare the meaning once

```rust,ignore
const LEVEL: FloatSpec = FloatSpec::linear("level", "Level", 0.0..=1.0, 1.0);

let effect = Effect::stereo_main(identity, version)
    .controls(LEVEL)
    .activate(|_, level| Gain { level });
```

`LEVEL` describes a control, not its current value or index. Binding validates the schema and defaults. Activation supplies a typed, schema-local handle; the processor obtains a block cursor from it. No string lookup in processing, second parameter store or global handle. The direct caller should be able to address the same declaration for events. Reject an absent or mismatched declaration during setup with the offending key. Dynamic, owned metadata must remain expressible through the explicit API.

`stereo_main` means exactly two ports. A CLAP export chooses a matching main-only mapping, descriptor ID, persistent numeric parameter IDs and event limits. It should not reconstruct the audio topology. Validate the projection against the bound schema before activation. Never derive stable IDs from declaration order, Rust names or dense indices. Do not change the existing sidechain-capable convention or silently remove ports from existing exports.

Keep [one processing loop](authoring-api.md#sample-representation) across precisions where appropriate. A float-only effect need not implement double precision. Rounding, smoothing and subnormal policy remain DSP choices.

### 2. Linked compressor: work in frames

```rust,ignore
let mut mix = self.mix.cursor(block)?;
block.try_map_stereo(|offset, dry| {
    let wet = self.compressor.process_stereo(dry);
    Ok(blend(dry, wet, mix.value_at(offset)?))
})
```

The product prepares the detector at the accepted sample rate, advances it once per frame even when dry, and owns reset, latency and tail. The runtime should resolve the main pair at activation. A frame operation reads both input samples before either output write, including reordered, split and mixed in-place views. It must not collect a block, allocate, silently skip an endpoint or transform an auxiliary input as main audio. Preserve the [buffer borrowing rules](process-buffers.md) and existing failure semantics. Keep the independent-channel transform for unlinked effects.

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
