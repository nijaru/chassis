# VST3 process, state, and restore probes

From the repository root:

```sh
cargo +1.98.0 test --release --locked --manifest-path tools/vst3-probe/Cargo.toml
```

This test-only workspace exercises the generated VST3 `IParamValueQueue`, `IParameterChanges`, `IAudioProcessor`, `IComponent` state methods, and `IBStream` vtables with the shared trim effect. A Rust host fixture negotiates offline stereo `f64`, then supplies host-owned descriptors, queues, and channel buffers. It uses a control-side helper in place of `IComponent::setActive`. The probe admits one continuous parameter and up to eight frames, with strictly increasing in-block offsets. These are fixture limits, not a proposed VST3 contract.

Both block partitions reuse the CLAP/direct trim reference's input, preset, and gain oracle. The host fixture supplies the value at the final sample when a ramp crosses a block boundary. The projection clips the implicit sample −1 segment into an explicit sample-zero point in the normalized domain, then passes compact points to the runtime. CHSS stores plain values: the fixture supplies an explicit source coordinate at setup and later blocks use the last successfully completed coordinate. The probe never calls an inverse mapping on the process path.

Before processing, the adapter checks both stereo buses, the sample representation, buffer ranges, and writable overlap. It accepts disjoint channels and exact corresponding in-place pairs. It copies inputs to fixed stack scratch so no Rust sample reference borrows host audio. On success it copies the result out and clears the output silence flags; on failure it does neither. The accepted reference blocks check for calling-thread heap traffic. Failure tests inspect the host's `tresult`, unchanged output and CHSS, and recovery only after reactivation. See [validation](../../docs/design/validation.md#vst3-audio-processor-probe) for executed checks.

The state cases save and recall canonical CHSS through a bounded sequential `IBStream`. They accept short transfers, propagate backend failures, and refuse active loads before doing I/O. The host can retain a partially written stream on save failure; the instance's state is unchanged. A plain load retains the exact gain and clears the prior source coordinate. Without an agreed restore anchor, the fixture rejects an implicit ramp until the source provides an explicit offset-zero point. See [state validation](../../docs/design/validation.md#vst3-state-stream-probe).

To test a host that omits that point, run the separate C++ host fixture on macOS or Linux. It requires Git, a C++17 compiler, and `ar`; the script fetches the pinned Steinberg interface headers into a temporary directory.

```sh
RUSTUP_TOOLCHAIN=1.98.0 bash .github/scripts/check-vst3-native-host.sh
```

The host sends the same CHSS to the component and a separate edit controller and reads the controller's normalized presentation. At activation the processor independently computes the same representative from the recalled plain value. Neither rewrites CHSS or inserts an edit. The first implicit ramp uses that newly agreed position at sample −1; subsequent ramps use the last completed coordinate. See [restore validation](../../docs/design/validation.md#vst3-native-host-restore-probe).

Both fixtures serialize calls on one thread and use a control-side activation helper. They do not qualify a factory, full VST3 lifecycle, active restore, zero-frame flush, packaged plug-in, or DAW. No VST3 dependency enters the SDK workspace or ships with Chassis artifacts.
