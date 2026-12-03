# VST3 queue probe

From the repository root:

```sh
cargo +1.98.0 test --release --locked --manifest-path tools/vst3-probe/Cargo.toml
```

This test-only workspace sends real `IParamValueQueue` calls through the generated VST3 vtable. A Rust host fixture owns each queue; the projection borrows it for a single offline block of the existing trim DSP. The probe admits one continuous parameter, at most eight frames, strictly increasing in-block offsets, and stereo `f64` buffers already borrowed by Rust. These are fixture limits, not a proposed VST3 contract.

Both block partitions reuse the CLAP/direct trim reference's input, preset, and gain oracle. The host fixture supplies the value at the final sample when a ramp crosses a block boundary. The projection clips the implicit sample −1 segment into an explicit sample-zero point in the normalized domain, then passes compact points to the runtime. CHSS stores plain values: the fixture supplies an explicit source coordinate at setup and later blocks use the last successfully completed coordinate. The probe never calls an inverse mapping on the process path.

The tests cover bit-exact output, a non-dyadic changing-slope case with an adjacent-sample jump, an empty queue, canonical endpoint state, bounded queue admission, and returned DSP failure with no endpoint commit. The full-size anchored block also checks for heap traffic on the calling thread. See [validation](../../docs/design/validation.md#vst3-parameter-queue-probe) for executed checks.

There is no VST3 factory, `IAudioProcessor::process` entry, `IBStream` projection, package, or real host in this probe. The `Result` observed by the harness does not establish VST3 status or buffer semantics on failure. No VST3 dependency enters the SDK workspace or ships with Chassis artifacts.
