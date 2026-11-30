#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."

case "$(uname -s)" in
    Darwin) extension=dylib ;;
    Linux) extension=so ;;
    *) echo 'prepared-unload requires a native Linux or macOS host' >&2; exit 1 ;;
esac

scratch=$(mktemp -d "${TMPDIR:-/tmp}/chassis-prepared-unload.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
native=$(rustc -vV | awk '/^host:/ { print $2 }')
build_probe() {
    cargo build --locked --release --target "$native" --target-dir "$scratch" \
        -p chassis-runtime --features shared-preparation --example prepared-unload
}

build_probe
probe="$scratch/$native/release/examples/libprepared_unload.$extension"
host=crates/chassis-runtime/examples/prepared-unload/host.c
if [[ "$extension" == so ]]; then
    "${CC:-cc}" -std=c11 -D_GNU_SOURCE -Wall -Wextra -Werror -pthread "$host" -o "$scratch/host" -ldl
    "$scratch/host" "$probe"
else
    "${CC:-cc}" -std=c11 -D_DARWIN_C_SOURCE -Wall -Wextra -Werror -pthread "$host" -o "$scratch/host"
    # dyld can retain the default image because statically linked std supplies
    # Mach-O thread-local descriptors. Still require the full shutdown fence.
    "$scratch/host" "$probe" --allow-resident

    # Isolate std's TLS in its own image to also exercise physical unloading.
    # This is qualification-only linkage, not how CLAP artifacts are built.
    RUSTFLAGS='-C prefer-dynamic' CARGO_PROFILE_RELEASE_LTO=off build_probe
    DYLD_LIBRARY_PATH="$(rustc --print target-libdir)" "$scratch/host" "$probe"
fi
