# Native VST3 package and ABI tests

This isolated workspace builds two temporary native effects for a C++ host. It is not a supported SDK export or an installable product.

## In-process fixtures

From the repository root:

```sh
cargo +1.98.0 test --release --locked --manifest-path tools/vst3-probe/Cargo.toml
```

The `queue` integration test exercises the generated VST3 `IParamValueQueue`, `IParameterChanges`, `IAudioProcessor`, `IComponent` state methods, and `IBStream` vtables with the shared trim effect. A Rust host fixture negotiates offline stereo `f64`, then supplies host-owned descriptors, queues, and channel buffers. It uses a control-side helper in place of `IComponent::setActive`. The Rust projection admits continuous trim and stepped bypass over up to eight frames, with strictly increasing offsets per queue. These are fixture limits, not a proposed VST3 contract.

Both block partitions reuse the CLAP/direct trim reference's input, preset, and gain oracle. The host fixture supplies the value at the final sample when a ramp crosses a block boundary. The projection clips the implicit sample −1 segment into an explicit sample-zero point in the normalized domain, then passes compact points to the runtime. CHSS stores plain values: the fixture supplies an explicit source coordinate at setup and later blocks use the last successfully completed coordinate. The probe never calls an inverse mapping on the process path.

Before processing, the adapter checks both stereo buses, the sample representation, buffer ranges, and writable overlap. It accepts disjoint channels and exact corresponding in-place pairs. It copies inputs to fixed stack scratch so no Rust sample reference borrows host audio. On success it copies the result out and reports which lanes are silent; on failure it does neither. The accepted reference blocks check for calling-thread heap traffic. Failure tests inspect the host's `tresult`, unchanged output and CHSS, and recovery only after reactivation. See [validation](../../docs/design/validation.md#vst3-audio-processor-probe) for executed checks.

The state cases save and recall canonical CHSS through a bounded sequential `IBStream`. They accept short transfers, propagate backend failures, and refuse active loads before doing I/O. The host can retain a partially written stream on save failure; the instance's state is unchanged. A plain load retains the exact gain and clears the prior source coordinate. Without an agreed restore anchor, the fixture rejects an implicit ramp until the source provides an explicit offset-zero point. See [state validation](../../docs/design/validation.md#vst3-state-stream-probe).

To test a host that omits that point, run the separate C++ host fixture on macOS or Linux. It requires Git, a C++17 compiler, and `ar`; the script fetches the pinned Steinberg interface headers into a temporary directory.

```sh
RUSTUP_TOOLCHAIN=1.98.0 bash .github/scripts/check-vst3-native-host.sh
```

The host sends the same CHSS to the component and a separate edit controller and reads the controller's normalized presentation. At activation the processor independently computes the same representative from the recalled plain value. Neither rewrites CHSS or inserts an edit. The first implicit ramp uses that newly agreed position at sample −1; subsequent ramps use the last completed coordinate. See [restore validation](../../docs/design/validation.md#vst3-native-host-restore-probe).

The Rust and linked C++ fixtures serialize calls on one thread and use a control-side activation helper. They do not qualify a factory, full VST3 lifecycle, active restore, zero-frame flush, packaged plug-in, or DAW. No VST3 dependency enters the SDK workspace or ships with Chassis artifacts.

## Loaded modules

The same script then builds the [shared adapter](src/lib.rs) and both exports, a [direct Rust reference](examples/reference.rs) and a [standalone host](tests/package-host.cpp) that links no Rust objects. It stages `ChassisTrim.vst3` and `StereoGain.vst3` in a temporary directory, loads each via CoreFoundation on macOS or `dlopen` on Linux, and removes the build and fixtures on exit. No DAW or installation is needed.

[Gain](examples/gain.rs) imports the [walkthrough DSP](../../examples/stereo-gain/gain.rs) unchanged. Its only control is linear gain (77). The host compares a ramp and step against direct Rust samples, replaces active state, checks canonical bytes and recalls a fresh instance. No auxiliary input or bypass is declared.

Both exports use separate controller and processor objects. The packed state supports one unit-interval float and optional bypass. Other parameters must be explicitly listed as inert and must not affect DSP. These reviewed declarations assume stereo main I/O, at most one stereo sidechain, no custom payload, no latency and no tail. The probe does not validate arbitrary component schemas.

### Trim and bypass

[Trim](examples/trim.rs) retains the original class and parameter IDs. It accepts f32 or f64 stereo blocks of 1–8,192 frames with continuous trim and stepped bypass. Keep both main buses active. The host may [omit the trailing auxiliary input](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/31d6eeba6daaa3e2a8bfbe3e7a90ca0b7fbfbc1c/vst/ivstcomponent.h) while it is disabled. When enabled it requires two readable lanes disjoint from outputs. The runtime receives both as input-only channels; the trim algorithm deliberately ignores them. Terminate and initialize on the same COM object restore defaults and require fresh setup.

The [VST3 processing modes](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/31d6eeba6daaa3e2a8bfbe3e7a90ca0b7fbfbc1c/vst/ivstaudioprocessor.h) map to Chassis `Realtime`, `BufferedRealtime` (prefetch) and `Offline`. The host can alternate realtime and prefetch per block. To enter or leave offline mode, stop, deactivate and call `setupProcessing` again before reactivation. Unknown or incompatible modes reject audio and parameter-only calls before reading queues.

During processing, a parameter-only call can omit both bus tables or supply the full topology with zero channels on every bus. At zero frames each queue may contain only one point at offset zero; for positive counts, validate all in-range points and apply the last value per control. Neither path renders audio. With audio present, equal offsets across queues are valid. Trim ramps continue while bypass is on; bypass switches at the point's offset (normalized values ≥ 0.5 mean on). Duplicate queues, invalid values and malformed offsets reject the batch before either control changes.

The [precision cases](tests/precision-cases.hpp) replay the [shared trim fixture](../../examples/clap-conformance/dsp/qualification/trim.rs) using both block schedules. The direct program renders plain steps in all three modes and requires identical audio and state within each precision before sharing a reference. The module receives normalized segments and must match those samples and the saved endpoint exactly. The host also submits the other sample format with correctly typed slots and checks rejection before retrying.

### Active state ordering

A successful load becomes visible to saves immediately. Audio adopts the newest accepted preset at the next process entry, before applying that call's automation or flush. Rejected host input does not undo the preset. A block already in progress finishes with its original controls, but cannot overwrite a newer load. Stop and deactivation preserve a load even if no further block runs.

The [fixed publication](src/controls.rs) packs exact plain trim, bypass and a pending-load flag in one atomic word. Trim is restricted to [0, 1]; negative zero has its own code. Only the processing lane or stopped handback clears the flag. A successful block publishes once by comparing against its starting word with the flag clear. Even an identical preset sets the flag and defeats a stale write. This encoding is private to the fixture, not part of CHSS.

The control thread owns stream I/O, state admission and the unexposed mode, which this DSP never reads. An active save combines that mode with one atomic snapshot. Deactivation returns mode to the inactive runtime. Nested state calls fail.

### Processor ownership

Processing, start/stop and lifecycle transitions take the [processor lane](src/lane.rs) with one atomic compare-and-exchange. A competing or nested call fails before accessing the instance. No caller waits for a handoff. Control operations still serialize separately. The host must stop before deactivation, retain an owner throughout every call and release the final reference off audio. The adapter cannot redirect the host's final COM release.

Setup reserves two event slots per frame (including any synthesized trim anchor) and four samples per frame for main and auxiliary scratch in the negotiated precision. At the limit this is 16,384 events and 32,768 samples. Mixed queues use an in-place unstable sort (worst case O(n log n)). These bounds do not limit time spent inside foreign queue methods.

DSP failure or panic ends the activation. Stop retains the processor and any caught DSP panic payload for deactivation. An unexpected unwind outside that recovery path closes the lane until destruction. The ABI guard forgets unexpected payloads rather than risk another unwind. Panic handling is not deadline-safe. See [overlap and teardown checks](../../docs/design/validation.md#vst3-callback-ownership).

The host must keep objects and pointer extents valid, make synchronous non-throwing callbacks, and release all references before module exit. See [results and limits](../../docs/design/validation.md#vst3-processing-modes).

## Steinberg validator

On macOS with CMake 3.25+, Ninja, Git and a C++ toolchain:

```sh
RUSTUP_TOOLCHAIN=1.98.0 bash .github/scripts/check-vst3-validator.sh
```

The script builds the pinned validator in a temporary directory, runs its self-tests, then passes each bundle through the standalone host and the complete default validation suite. It checks diagnostics as well as the summary. See the [qualification record](../../docs/design/validation.md#two-vst3-exports).
