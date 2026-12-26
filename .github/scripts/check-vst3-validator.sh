#!/usr/bin/env bash
# Build Steinberg's unmodified 3.8.1 build 84 validator, not its plug-in examples.
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
sdk="$work/sdk"
revision=3cdf9ca5d1f5b1b21e0a86832aa4abe55607bd96
git init -q "$sdk"
git -C "$sdk" remote add origin https://github.com/steinbergmedia/vst3sdk.git
git -C "$sdk" fetch -q --depth=1 origin "$revision"
git -C "$sdk" checkout -q --detach "$revision"
# The parent gitlinks pin exactly these four build inputs.
git -C "$sdk" submodule update --init --depth=1 --jobs 4 base cmake pluginterfaces public.sdk
# Scope the deployment target to the tool, not the bundle under test.
MACOSX_DEPLOYMENT_TARGET=13.0 cmake -S "$sdk" -B "$work/build" -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DSMTG_ENABLE_VSTGUI_SUPPORT=OFF -DSMTG_ENABLE_VST3_PLUGIN_EXAMPLES=OFF \
    -DSMTG_ENABLE_VST3_HOSTING_EXAMPLES=OFF -DSMTG_RUN_VST_VALIDATOR=OFF
cmake --build "$work/build" --target validator --parallel 4
validator="$work/build/bin/Release/validator"
"$validator" -selftest
bash "$root/.github/scripts/check-vst3-native-host.sh" --validator "$validator" 2>&1 | tee "$work/run.log"
# The tool does not count failed setup/teardown as failed tests. Keep the
# complete transcript visible and require the pinned suite to actually run.
if [[ $(grep -Fxc 'Result: 47 tests passed, 0 tests failed' "$work/run.log") != 2 ]]; then
    echo 'Expected a complete validator result for each of the two bundles' >&2
    exit 1
fi
if grep -Eq 'Failed to (setup|teardown) test|wrong silent flag|^ERROR:' "$work/run.log"; then
    echo 'Validator reported a diagnostic outside its failure count' >&2
    exit 1
fi
