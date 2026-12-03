#!/usr/bin/env bash
set -euo pipefail

case "$(uname -s)" in
    Darwin|Linux) ;;
    *) echo 'The native VST3 host probe supports macOS and Linux' >&2; exit 1 ;;
esac

repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
# Match the published vst3-rs bindings' interface revision. Use headers only.
revision=31d6eeba6daaa3e2a8bfbe3e7a90ca0b7fbfbc1c
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
headers="$work/pluginterfaces"
git init -q "$headers"
git -C "$headers" fetch -q --depth=1 https://github.com/steinbergmedia/vst3_pluginterfaces.git "$revision"
git -C "$headers" checkout -q --detach "$revision"
"${CXX:-c++}" -std=c++17 -O2 -fno-exceptions -fno-rtti -ffp-contract=off \
    -Wall -Wextra -Werror -isystem "$work" -c "$repo/tools/vst3-probe/tests/native-host.cpp" \
    -o "$work/native-host.o"
"${AR:-ar}" crs "$work/libchassis_vst3_host.a" "$work/native-host.o"

# -L points at a disposable archive, not an SDK/runtime installation. The
# bindings are exercised by the narrow native case; other Rust tests run in CI.
CARGO_ENCODED_RUSTFLAGS="-Lnative=$work" CARGO_TARGET_DIR="$work/target" \
    cargo test --release --locked --manifest-path "$repo/tools/vst3-probe/Cargo.toml" \
    --features native-host --test queue -- native_host::
