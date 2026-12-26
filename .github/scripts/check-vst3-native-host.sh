#!/usr/bin/env bash
set -euo pipefail

case "$(uname -s)" in
    Darwin|Linux) ;;
    *) echo 'The native VST3 host probe supports macOS and Linux' >&2; exit 1 ;;
esac

if [[ $# != 0 && ( $# != 2 || $1 != --validator || ! -x $2 ) ]]; then
    echo "usage: $0 [--validator PATH_TO_EXECUTABLE]" >&2
    exit 2
fi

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

# The second host links no Rust code. It must find the factory in a real module.
probe="$repo/tools/vst3-probe"
export CARGO_TARGET_DIR="$work/target"
cargo build --release --locked --manifest-path "$probe/Cargo.toml" --lib --example reference
"$work/target/release/examples/reference" "$work"
bundle="$work/ChassisTrim.vst3"
if [[ $(uname -s) == Darwin ]]; then
    mkdir -p "$bundle/Contents/MacOS"
    cp "$work/target/release/libchassis_vst3_probe.dylib" "$bundle/Contents/MacOS/ChassisTrim"
    cp "$probe/Info.plist" "$bundle/Contents/Info.plist"
    module="$bundle"
    libraries=(-framework CoreFoundation)
else
    module="$bundle/Contents/$(uname -m)-linux/ChassisTrim.so"
    mkdir -p "$(dirname "$module")"
    cp "$work/target/release/libchassis_vst3_probe.so" "$module"
    libraries=(-ldl)
fi
"${CXX:-c++}" -std=c++17 -O2 -fno-exceptions -fno-rtti -ffp-contract=off \
    -pthread -Wall -Wextra -Werror -isystem "$work" "$probe/tests/package-host.cpp" \
    -o "$work/package-host" "${libraries[@]}"
"$work/package-host" "$module" "$work"
if [[ $# == 2 ]]; then
    "$2" "$bundle"
fi
