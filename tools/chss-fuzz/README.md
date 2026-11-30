# CHSS decoder fuzzing

Run from the repository root with nightly Rust, a C++ compiler, and `cargo-fuzz` 0.13.2 (`cargo install cargo-fuzz --version 0.13.2 --locked`). This is a separate tooling workspace; normal Chassis builds do not use libFuzzer.

```sh
cargo +nightly metadata --manifest-path tools/chss-fuzz/Cargo.toml --locked --format-version 1 >/dev/null
mkdir -p tools/chss-fuzz/corpus/decode
cp crates/chassis-runtime/tests/fixtures/state-v1.chss tools/chss-fuzz/corpus/decode/
cargo +nightly fuzz run --fuzz-dir tools/chss-fuzz --sanitizer address decode -- \
  -max_total_time=180 -max_len=8192 -timeout=5 -rss_limit_mb=1024 -print_final_stats=1
cargo +nightly fuzz run --fuzz-dir tools/chss-fuzz --sanitizer address near_limit -- \
  -max_total_time=180 -max_len=128 -timeout=5 -rss_limit_mb=1024 -print_final_stats=1
```

- `decode` mutates raw bytes under default and tighter limits. Successful decodes must re-encode under the same limits, agree with the encoder's size calculation, and survive a canonical round trip.
- `near_limit` uses each short input as a recipe to mutate a document at the default total limit. It exercises full-size payloads and the over-limit rejection, not just malformed small headers. A repro artifact for this target is a recipe, not a CHSS document.

Corpus and artifacts are ignored. Replay a failure by passing its artifact path after the target name. The run limits bound the campaign; they are not a state resource or compatibility promise.
