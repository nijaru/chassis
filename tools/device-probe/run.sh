#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
[[ $(uname -s) == Darwin ]] || { echo "requires macOS" >&2; exit 1; }
cargo build --release --locked --target-dir target
xcrun clang -std=c11 -O2 -Wall -Wextra -Werror output.c target/release/libchassis_device_probe.a \
    -framework AudioToolbox -framework CoreFoundation -o target/output
case ${1:-} in
    --build-only) ;;
    "") target/output ;;
    *) echo "usage: bash run.sh [--build-only]" >&2; exit 2 ;;
esac
