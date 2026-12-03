# VST3 process and state probe

From the repository root:

```sh
cargo +1.98.0 test --release --locked --manifest-path tools/vst3-probe/Cargo.toml
```

This test-only workspace exercises the generated VST3 `IParamValueQueue`, `IParameterChanges`, `IAudioProcessor`, `IComponent` state methods, and `IBStream` vtables with the shared trim effect. A Rust host fixture negotiates offline stereo `f64`, then supplies host-owned descriptors, queues, and channel buffers. It uses a control-side helper in place of `IComponent::setActive`. The probe admits one continuous parameter and up to eight frames, with strictly increasing in-block offsets. These are fixture limits, not a proposed VST3 contract.

Both block partitions reuse the CLAP/direct trim reference's input, preset, and gain oracle. The host fixture supplies the value at the final sample when a ramp crosses a block boundary. The projection clips the implicit sample −1 segment into an explicit sample-zero point in the normalized domain, then passes compact points to the runtime. CHSS stores plain values: the fixture supplies an explicit source coordinate at setup and later blocks use the last successfully completed coordinate. The probe never calls an inverse mapping on the process path.

Before processing, the adapter checks both stereo buses, the sample representation, buffer ranges, and writable overlap. It accepts disjoint channels and exact corresponding in-place pairs. It copies inputs to fixed stack scratch so no Rust sample reference borrows host audio. On success it copies the result out and clears the output silence flags; on failure it does neither. The accepted reference blocks check for calling-thread heap traffic. Failure tests inspect the host's `tresult`, unchanged output and CHSS, and recovery only after reactivation. See [validation](../../docs/design/validation.md#vst3-audio-processor-probe) for executed checks.

The state cases save and recall canonical CHSS through a bounded sequential `IBStream`. They accept short transfers, propagate backend failures, and refuse active loads before doing I/O. The host can retain a partially written stream on save failure; the instance's state is unchanged. A plain load retains the exact gain and clears the prior source coordinate. This fixture rejects an implicit-anchor queue until the source provides an explicit offset-zero point. See [state validation](../../docs/design/validation.md#vst3-state-stream-probe) for the evidence and pre-freeze gap.

The local fixture serializes all calls on one thread. There is no VST3 factory, full `IComponent` lifecycle, edit controller, zero-frame flush, package, C++ host, or DAW in this probe. No VST3 dependency enters the SDK workspace or ships with Chassis artifacts.
