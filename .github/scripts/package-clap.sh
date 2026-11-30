#!/usr/bin/env bash
# Package every exported qualification fixture from a native release build.
set -euo pipefail

root=$(cd -- "$(dirname -- "$0")/../.." && pwd)
case "$(uname -s)" in
  Darwin) prefix=lib; suffix=dylib; python=python3 ;;
  Linux) prefix=lib; suffix=so; python=python3 ;;
  MINGW*|MSYS*|CYGWIN*) prefix=; suffix=dll; python=python ;;
  *) printf 'Unsupported packaging platform\n' >&2; exit 1 ;;
esac

package() {
  local library=$1 name=$2 identifier=$3 display_name=$4
  "$python" "$root/tools/package-clap.py" \
    "target/release/$prefix$library.$suffix" "target/release/$name.clap" \
    --bundle-id "$identifier" --name "$display_name" --version 0.0.0
}

package chassis_clap_conformance chassis-clap-conformance org.nijaru.chassis.conformance 'Chassis CLAP Conformance'
package chassis_clap_delayed_probe chassis-delayed-probe com.nijaru.chassis.delayed-probe 'Chassis Delayed Probe'
package chassis_clap_note_probe chassis-note-probe com.nijaru.chassis.note-probe 'Chassis Note Probe'
package chassis_clap_midi_probe chassis-midi-probe com.nijaru.chassis.midi-probe 'Chassis MIDI Probe'
