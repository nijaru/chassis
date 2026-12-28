# Your first stereo CLAP effect

Start with [embedded gain](../../crates/chassis-runtime/examples/embedded_gain.rs). This walkthrough separates the same effect into [a component](gain.rs), [a direct program](render.rs) and [a CLAP export](plugin.rs). The component keeps its state identity and adds f32 processing alongside f64. Only the export knows about CLAP.

Use stable Rust, Git and Python 3.10+. Run the shell blocks in order in one POSIX shell, starting at the root of a Chassis checkout. Use a published Git commit, not an unpushed local revision. Choose a **new** destination outside any Cargo workspace. The commands assume Cargo's default target directory.

## 1. Run the component without CLAP

```sh
sdk=$PWD
rev=$(git rev-parse HEAD)
source_dir=$sdk/examples/stereo-gain
mkdir "$HOME/stereo-gain-demo" || exit 1
cd "$HOME/stereo-gain-demo" || exit 1
mkdir -p dsp/src
cp "$source_dir/gain.rs" dsp/src/lib.rs
cp "$source_dir/render.rs" dsp/src/main.rs
cat > dsp/Cargo.toml <<EOF
[package]
name = "stereo-gain"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
chassis-runtime = { git = "https://github.com/nijaru/chassis", rev = "$rev" }
EOF
cargo generate-lockfile --manifest-path dsp/Cargo.toml
cargo run --release --locked --manifest-path dsp/Cargo.toml
cargo tree --locked --manifest-path dsp/Cargo.toml
```

Expect `Stereo gain rendered and restored successfully.` The program checks a change from 1 to 0.5 on frame 2 of four stereo frames, saves state and verifies all four frames after reopening without new events. The dependency tree should show only the application and `chassis-runtime`.

`GAIN` declares metadata once. `GAIN.resolve` returns a handle for this schema, not a global index. For a nonempty block without parameter events, the processor reads the effective gain once for both channels. With events, it follows the cursor frame by frame. Matching endpoint values alone cannot rule out an intervening ramp. Its f32 implementation rounds the coefficient before multiplication; f64 retains the original value.

This example replaces a subnormal product with zero of the same sign. It preserves signed zero and normal results, including the smallest normal value. It does not flush the input or the coefficient: a very small gain can still produce a normal output. This is a choice for this effect, not a change to the host floating-point environment or a requirement for standalone DSP.

## 2. Export the same component

```sh
mkdir src
cp "$source_dir/plugin.rs" src/lib.rs
cat > Cargo.toml <<EOF
[package]
name = "stereo-gain-clap"
version = "0.0.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
stereo-gain = { path = "dsp" }
chassis-clap = { git = "https://github.com/nijaru/chassis", rev = "$rev" }
EOF
cargo generate-lockfile
cargo test --release --locked --lib
cargo build --release --locked
```

Keep both lockfiles. The two Cargo roots can build independently. Pin both SDK dependencies to the same revision. If the processor appears not to implement a trait it implements in source, check `cargo tree -d` for two copies of the runtime.

The test runs `chassis_clap::validate_audio_ports::<Export>()` without a host. The export maps one stereo input to one stereo output with `STEREO_MAIN_AUDIO_PORTS`. If you omit that override, the test reports the undeclared `audio.sidechain` and names the main-only mapping. This checks the audio declaration, not the packaged binary.

`77` is the stable host ID for gain, not its dense index. The export budgets 512 parameter events per block; the direct demo needs only one. Choose limits for your workload.

## 3. Package and validate

On macOS:

```sh
python3 "$sdk/tools/package-clap.py" \
  target/release/libstereo_gain_clap.dylib target/release/StereoGain.clap \
  --bundle-id org.example.stereo-gain --name StereoGain --version 0.0.0
```

On Linux substitute `target/release/libstereo_gain_clap.so`. On Windows use `target/release/stereo_gain_clap.dll` with the equivalent shell and Python commands. The packager stages a bundle on macOS and a single file elsewhere. It does not install, sign or notarize.

With [clap-validator](https://github.com/free-audio/clap-validator) on `PATH`:

```sh
clap-validator validate target/release/StereoGain.clap
```

For the SDK's exact validator revision and patches, see [the conformance workflow](../../.github/workflows/clap-conformance.yml). The [in-process tests](../../crates/chassis-clap/tests/host_main_only.rs) check port enumeration, automation and recall in both precisions. The [automated walkthrough check](../../docs/design/validation.md#external-walkthrough-gate) includes deterministic replay and bounded fuzzing because standard validation alone missed subnormal output. Validation of your package is separate from testing session recall in your target DAW.

## Replace the gain

Before distributing a different product, replace the component ID, CLAP ID, vendor, display name and bundle metadata. Keep released identities and parameter IDs stable. Review [licensing](../../docs/licensing.md).

For a [linked compressor](../../crates/chassis-runtime/examples/embedded_compressor.rs), add `chassis-dsp` to the DSP manifest at the same Git pin. Construct the detector at activation using the accepted sample rate. Advance it once per stereo frame even when dry, then apply the wet mix. Preserve reset and distinguish saved mix from transient detector history. The [detector](../../docs/design/dynamics.md) accepts 1–768 kHz, including fractional rates. Propagate activation errors outside that range rather than clamping the host rate. The kernel processes f64: explicitly widen f32 input and narrow output if advertising both precisions. Update the direct oracle, export type and parameter mapping; the package boundary and stereo mapping stay the same.
