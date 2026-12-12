"""Build and qualify the exported CLAP fixtures in an isolated macOS REAPER profile."""

import argparse
import base64
import contextlib
import io
import os
import platform
import re
import shutil
import signal
import struct
import subprocess
import tempfile
import wave
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FRAME = struct.Struct("<ff")
PROJECTS = ("dry", "automation", "active", "preset", "pdc48", "pdc96")
RESTARTS = ("restart-dsp", "restart-state")
CASES = (*PROJECTS, *RESTARTS)


def run_reaper(command, *args, timeout=30):
    with subprocess.Popen(
        [*command, *args, "-ApplePersistence", "NO"],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, start_new_session=True,
    ) as proc:
        try:
            output, _ = proc.communicate(timeout=timeout)
        except BaseException:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(proc.pid, signal.SIGKILL)
            proc.wait()
            raise
        if proc.returncode:
            raise RuntimeError(f"REAPER exited {proc.returncode}: {output.strip()}")


def write_input(path, rate):
    # Distinct deterministic channels, quiet enough to play during the active-save checks.
    frames = [((n * 57 % 79) - 39, (n * 37 % 67) - 33) for n in range(rate)]
    with wave.open(str(path), "wb") as audio:
        audio.setparams((2, 2, rate, 0, "NONE", "not compressed"))
        audio.writeframes(b"".join(struct.pack("<hh", *frame) for frame in frames))
    return [(left / 32768, right / 32768) for left, right in frames]


def check_render(path, source):
    rate = len(source)
    wav = io.BytesIO(path.read_bytes())
    if wav.read(4) != b"RIFF" or len(wav.read(4)) != 4 or wav.read(4) != b"WAVE":
        raise ValueError(f"{path.name}: not a RIFF WAV")
    chunks = {}
    while header := wav.read(8):
        name, size = struct.unpack("<4sI", header)
        chunks[name] = wav.read(size)
        wav.read(size % 2)
    fmt = chunks[b"fmt "]
    tag, channels, sample_rate, _, stride, bits = struct.unpack_from("<HHIIHH", fmt)
    is_float = tag == 3 or (
        tag == 0xFFFE and fmt[24:40] == bytes.fromhex("0300000000001000800000aa00389b71")
    )
    actual = chunks[b"data"]
    if not is_float or (channels, sample_rate, stride, bits) != (2, rate, 8, 32) or len(actual) != rate * 8:
        raise ValueError(f"{path.name}: expected {rate} frames of stereo float32 at {rate} Hz")

    case = path.stem
    for n, (left, right) in enumerate(source):
        if case in ("automation", "active"):
            gain = 0.25 if n < 24000 else 0.75 if n < 36000 else 0.5
            left, right = left * gain, right * gain
        elif case == "preset":
            left, right = left * 0.25, right * 0.25
        elif case.endswith("-uncompensated"):
            delay = 64 if rate == 48000 else 128
            if n >= delay:
                wet_left, wet_right = source[n - delay]
                left, right = left + wet_left, right + wet_right
        elif case.startswith("pdc"):
            left, right = left * 2, right * 2
        if actual[n * 8 : n * 8 + 8] != FRAME.pack(left, right):
            got = FRAME.unpack_from(actual, n * 8)
            raise ValueError(f"{path.name}: frame {n}: expected {(left, right)}, got {got}")
    print(f"{case}: {rate} frames bit-exact", flush=True)


def verify(args, work):
    subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, check=True)
    subprocess.run(["rustc", "-V"], cwd=ROOT, check=True)
    target = work / "target"
    subprocess.run(
        ["cargo", "build", "--workspace", "--release", "--locked", "--target-dir", target],
        cwd=ROOT, check=True,
    )
    subprocess.run(["bash", ROOT / ".github/scripts/package-clap.sh"], cwd=work, check=True)
    release = target / "release"
    state_checker = work / "check_state"
    subprocess.run(
        ["rustc", "--edition=2024", HERE / "check_state.rs", "-L", f"dependency={release / 'deps'}",
         "--extern", f"chassis_runtime={release / 'libchassis_runtime.rlib'}", "-o", state_checker],
        cwd=ROOT, check=True,
    )

    profile = work / "profile"
    profile.mkdir()
    empty_vst_path = work / "empty-vst-path"
    empty_vst_path.mkdir()
    ini = profile / "reaper.ini"
    ini.write_text(
        "[reaper]\naudiocfgopen=0\nvst_scan=2\nrenderclosewhendone=4\n"
        # Without coreaudiobs, REAPER considers CoreAudio unconfigured and opens a dialog.
        "coreaudiobs=512\ncoreaudiobsuse=0\ncoreaudioindevnew=<none>\ncoreaudioignprojsr=1\n"
        f"coreaudiooutdevnew={args.output_device}\nclap_path_macos-aarch64={release}\n"
        f"vstpath_arm64={empty_vst_path}\n",
        encoding="utf-8",
    )
    reaper = [args.reaper, "-newinst", "-noactivate", "-nosplash", "-ignoreerrors", "-cfgfile", ini]
    script = work / "build.lua"
    shutil.copyfile(HERE / script.name, script)
    sources = {rate: write_input(work / f"input{rate}.wav", rate) for rate in (48000, 96000)}
    blobs = []
    cases = args.cases or CASES
    if "restart-state" in cases:
        delay_states = [work / f"delay-{n}.chss" for n in range(2)]
        subprocess.run([state_checker, "--write-delay-states", *delay_states], check=True)
        (work / "delay-states.txt").write_bytes(
            b"\n".join(base64.b64encode(path.read_bytes()) for path in delay_states) + b"\n"
        )

    def batch(phase, jobs):
        # The first launch also scans the bundles. A blocked dialog must not
        # turn a partial batch into a pass.
        (work / "jobs.txt").write_text("\n".join([phase, *jobs]) + "\n", encoding="utf-8")
        result = work / "result.txt"
        result.unlink(missing_ok=True)
        print(f"REAPER {phase}: {', '.join(jobs)}", flush=True)
        try:
            run_reaper(reaper, "-new", script, timeout=30 * len(jobs) + (60 if phase == "build" else 0))
        except (subprocess.TimeoutExpired, RuntimeError) as error:
            report = result.read_text(encoding="utf-8") if result.exists() else "Script did not report"
            raise RuntimeError(f"{phase}: {report.strip()}") from error
        report = result.read_text(encoding="utf-8") if result.exists() else "Script did not run"
        reported = [line for line in report.splitlines() if line in jobs]
        if not report.endswith("\nOK\n") or reported != list(jobs):
            raise RuntimeError(f"{phase}: {report}")
        print(report.removesuffix("\nOK\n"), flush=True)

    batch("build", cases)
    renders = []
    for case in cases:
        if case in RESTARTS:
            continue
        if case in ("active", "preset"):
            project = (work / f"{case}.rpp").read_text(encoding="utf-8")
            (saved,) = re.findall(r"<STATE\s+([A-Za-z0-9+/=\s]+)>", project)
            blob = work / f"{case}.chss"
            blob.write_bytes(base64.b64decode("".join(saved.split()), validate=True))
            blobs.append(blob)
        renders.append(case)
        if case.startswith("pdc"):
            renders.append(case + "-uncompensated")
    if blobs:
        subprocess.run([state_checker, *blobs], check=True)
        print(f"Canonical CHSS verified for: {', '.join(path.stem for path in blobs)}.", flush=True)
    if renders:
        # Reopen from disk after every instance in the writer process is gone.
        batch("render", renders)
        for render in renders:
            rate = 96000 if render.startswith("pdc96") else 48000
            check_render(work / f"{render}.wav", sources[rate])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reaper", type=Path, default=Path("/Applications/REAPER.app/Contents/MacOS/REAPER"))
    parser.add_argument("--output-device", required=True, help="Name of a CoreAudio output device")
    parser.add_argument("--case", dest="cases", action="append", choices=CASES,
                        help="Run only this case (repeatable; default: run all cases)")
    args = parser.parse_args()
    if args.cases and len(set(args.cases)) != len(args.cases):
        parser.error("each --case can be selected only once")
    if platform.system() != "Darwin" or platform.machine() != "arm64":
        parser.error("this smoke test targets macOS arm64")
    args.reaper = args.reaper.resolve()
    if not os.access(args.reaper, os.X_OK) or not args.reaper.is_file():
        parser.error(f"not a REAPER executable: {args.reaper}")
    if not args.output_device.strip() or any(c in args.output_device for c in "\r\n"):
        parser.error("a concrete CoreAudio device name is required")
    with tempfile.TemporaryDirectory(prefix="chassis-reaper-") as tmp:
        verify(args, Path(tmp))


if __name__ == "__main__":
    main()
