"""Embed the same DSP directly and package its plug-in in independent Cargo roots."""

import argparse
import difflib
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path("examples/clap-conformance")
PUBLIC_GIT = "https://github.com/nijaru/chassis"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def copy_committed(revision, directory, destination):
    paths = git("ls-tree", "-r", "--name-only", "-z", revision, "--", directory.as_posix())
    for path in filter(None, paths.split(b"\0")):
        source = path.decode()
        output = destination / Path(source).relative_to(directory)
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_bytes(git("show", f"{revision}:{source}"))


def pinned(source, git_url, revision):
    prefix = f"git+{PUBLIC_GIT}?" if git_url == PUBLIC_GIT else "git+file:"
    return bool(source and source.startswith(prefix) and source.endswith(f"#{revision}"))


def check_sources(metadata, git_url, revision):
    packages = metadata["packages"]
    (adapter,) = [p for p in packages if p["name"] == "chassis-clap"]
    source = adapter["source"] or ""
    if not pinned(source, git_url, revision):
        raise SystemExit(f"chassis-clap is not from the pinned Git revision: {source}")
    (runtime,) = [p for p in packages if p["name"] == "chassis-runtime"]
    if runtime["source"] != source:
        raise SystemExit(f"chassis-runtime and chassis-clap have different sources: {runtime['source']}, {source}")
    checkout = Path(adapter["manifest_path"]).resolve().parents[2]
    for name in ("common", "plugin", "extensions"):
        expected = checkout / "vendor" / "clack" / name / "Cargo.toml"
        matches = [p for p in packages if p["name"] == f"clack-{name}"]
        resolved = [(Path(p["manifest_path"]).resolve(), p["source"]) for p in matches]
        if resolved != [(expected, source)]:
            raise SystemExit(
                f"expected clack-{name} only from {expected}, got {resolved}"
            )


def read_consumer_lock(path, git_url):
    # Only the opt-in lock replay requires Python 3.11+.
    import tomllib

    lock = tomllib.loads(path.read_text(encoding="utf-8"))
    (adapter,) = [p for p in lock["package"] if p["name"] == "chassis-clap"]
    source = adapter["source"]
    revision = source.rsplit("#", 1)[-1]
    if not re.fullmatch(r"[0-9a-f]{40}", revision) or not pinned(source, git_url, revision):
        raise SystemExit(f"unexpected chassis-clap source in {path}: {source}")
    # Compare parsed data only. Cargo owns the actual lockfiles and checksums.
    for package in lock["package"]:
        if package.get("source") == source:
            package["source"] = "<sdk>"
    return revision, lock


def pin(git_url, revision):
    return f'{{ git = "{git_url}", rev = "{revision}" }}'


def copy_dsp(revision, destination):
    copy_committed(revision, FIXTURE / "dsp/src", destination / "src")
    copy_committed(revision, FIXTURE / "dsp/examples", destination / "examples")
    copy_committed(revision, FIXTURE / "dsp/qualification", destination / "qualification")


def run_embed_example(dsp, *args):
    subprocess.run(["cargo", "run", "--release", "--locked", "--example", "embed",
                    "--target-dir", dsp / "target", "--", *args], cwd=dsp, check=True)


def runtime_project(dsp, name, git_url, revision):
    manifest = dsp / "Cargo.toml"
    manifest.write_text(
        f'[package]\nname = "{name}"\nversion = "0.0.0"\n'
        'edition = "2024"\npublish = false\n\n[dependencies]\n'
        f"chassis-runtime = {pin(git_url, revision)}\n",
        encoding="utf-8",
    )
    metadata = subprocess.check_output(["cargo", "metadata", "--format-version", "1"], cwd=dsp)
    dependencies = [(p["name"], p["source"]) for p in json.loads(metadata)["packages"]
                    if (p["name"], p["source"]) != (name, None)]
    if (len(dependencies) != 1 or dependencies[0][0] != "chassis-runtime"
            or not pinned(dependencies[0][1], git_url, revision)):
        raise SystemExit(f"expected runtime-only embedding at {revision}, got {dependencies}")


def run_embedding(dsp, git_url, revision, *example_args):
    runtime_project(dsp, "chassis-conformance-dsp", git_url, revision)
    run_embed_example(dsp, *example_args)
    if (dsp / "examples/offline_edit.rs").is_file():  # Older pinned consumers lack this example.
        subprocess.run(["cargo", "run", "--release", "--locked", "--example", "offline_edit",
                        "--target-dir", dsp / "target"], cwd=dsp, check=True)


def build_package(plugin_root, plugin, bundle_id, name):
    build = [
        "cargo",
        "build",
        "--release",
        "--locked",
        "--message-format=json-render-diagnostics",
    ]
    messages = subprocess.check_output(
        [*build, "--target-dir", plugin_root / "target"], cwd=plugin_root
    )
    (library,) = [
        Path(filename)
        for line in messages.splitlines()
        if (message := json.loads(line))["reason"] == "compiler-artifact"
        and "cdylib" in message["target"]["crate_types"]
        for filename in message["filenames"]
        if Path(filename).suffix in {".dylib", ".so", ".dll"}
    ]
    subprocess.run(
        [
            sys.executable,
            ROOT / "tools/package-clap.py",
            library,
            plugin,
            "--bundle-id",
            bundle_id,
            "--name",
            name,
            "--version",
            "0.0.0",
        ],
        check=True,
    )


def check_walkthrough(consumer, git_url, revision, validator):
    """Build the copyable example, not the workspace or conformance gain."""
    plugin_root = consumer / "plugin"
    dsp = plugin_root / "dsp"
    for source, output in (
        ("gain.rs", dsp / "src/lib.rs"),
        ("render.rs", dsp / "src/main.rs"),
        ("plugin.rs", plugin_root / "src/lib.rs"),
    ):
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_bytes(git("show", f"{revision}:examples/stereo-gain/{source}"))

    runtime_project(dsp, "stereo-gain", git_url, revision)
    subprocess.run(
        ["cargo", "run", "--release", "--locked", "--target-dir", dsp / "target"],
        cwd=dsp, check=True,
    )
    (plugin_root / "Cargo.toml").write_text(
        '[package]\nname = "stereo-gain-clap"\nversion = "0.0.0"\n'
        'edition = "2024"\npublish = false\n\n[lib]\ncrate-type = ["cdylib"]\n\n'
        f"[dependencies]\nchassis-clap = {pin(git_url, revision)}\n"
        'stereo-gain = { path = "dsp" }\n',
        encoding="utf-8",
    )
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1"], cwd=plugin_root
    )
    check_sources(json.loads(metadata), git_url, revision)
    subprocess.run(
        ["cargo", "test", "--release", "--locked", "--lib", "--target-dir", plugin_root / "target"],
        cwd=plugin_root, check=True,
    )
    plugin = consumer / "StereoGain.clap"
    build_package(plugin_root, plugin, "org.example.stereo-gain", "StereoGain")

    # Standard validation missed these subnormal outputs. Replay each seed
    # before the fresh bounded run, using exactly the same staged package.
    for seed in (
        "3605058162657264529", "11855058083889491094",
        "14778363609108883645", "9990369913521807750",
    ):
        print(f"Replaying stereo gain seed {seed}", flush=True)
        subprocess.run([validator, "fuzz", "--reproduce", seed, plugin], check=True)
    subprocess.run([validator, "validate", plugin], check=True)
    subprocess.run([validator, "fuzz", "-j2", "-d5s", plugin], check=True)
    print(f"Stereo gain walkthrough passed at {revision}.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--validator", type=Path, help="Run this clap-validator on the package"
    )
    replay = parser.add_mutually_exclusive_group()
    replay.add_argument(
        "--walkthrough", action="store_true",
        help="Check the local HEAD stereo gain walkthrough, including seed replay and fuzzing.",
    )
    replay.add_argument(
        "--save-lock", type=Path,
        help="Save this same-revision public consumer's Cargo.lock after success (requires --github).",
    )
    replay.add_argument(
        "--replay-lock", type=Path,
        help="Use a saved public Git consumer Cargo.lock as the baseline. Require the "
             "same resolution apart from the SDK source (Python 3.11+).",
    )
    replay.add_argument(
        "--baseline",
        help="Replay an earlier commit's unchanged DSP and plug-in sources against HEAD, "
             "restoring state saved by the baseline SDK. Requires the baseline's embed "
             "example to support --save and --restore.",
    )
    parser.add_argument(
        "--compare-state", action="store_true",
        help="Require both SDK writers to emit identical bytes for the same timed edit. "
             "Use with --baseline or --replay-lock when the canonical format is unchanged.",
    )
    parser.add_argument(
        "--github", action="store_true",
        help="Fetch SDK dependencies from the public GitHub URL instead of the local clone",
    )
    args = parser.parse_args()
    if args.walkthrough and (args.github or not args.validator):
        parser.error("--walkthrough requires --validator and a local Git pin")
    validator = args.validator.resolve() if args.validator else None
    if validator and sys.platform == "win32" and not validator.suffix:
        validator = validator.with_suffix(".exe")
    if args.save_lock and not args.github:
        parser.error("--save-lock requires --github to retain a portable SDK source")
    git_url = PUBLIC_GIT if args.github else ROOT.as_uri()
    revision = git("rev-parse", "HEAD").decode().strip()
    baseline = None
    if args.replay_lock:
        baseline, expected_lock = read_consumer_lock(args.replay_lock, PUBLIC_GIT)
    elif args.baseline is not None:
        baseline = git(
            "rev-parse", "--verify", "--end-of-options", f"{args.baseline}^{{commit}}"
        ).decode().strip()
    if args.compare_state and baseline is None:
        parser.error("--compare-state requires --baseline or --replay-lock")
    if baseline == revision:
        parser.error("baseline must differ from HEAD; omit it for a same-revision check")
    fixture_revision = baseline or revision
    with tempfile.TemporaryDirectory(prefix="chassis-external-clap-") as directory:
        consumer = Path(directory).resolve()
        if consumer.is_relative_to(ROOT):
            raise SystemExit(
                "Set TMPDIR outside the Chassis checkout for the consumer test."
            )
        if args.walkthrough:
            check_walkthrough(consumer, git_url, revision, validator)
            return
        plugin_root = consumer / "plugin"
        plugin_root.mkdir()
        (plugin_root / "Cargo.toml").write_text(
            '[package]\nname = "chassis-external-conformance"\nversion = "0.0.0"\n'
            'edition = "2024"\npublish = false\n\n[lib]\ncrate-type = ["cdylib"]\n\n'
            f"[dependencies]\nchassis-clap = {pin(git_url, revision)}\n"
            'chassis-conformance-dsp = { path = "dsp" }\n',
            encoding="utf-8",
        )
        # In an upgrade, only the SDK pin moves; the downstream source stays put.
        dsp = plugin_root / "dsp"
        copy_committed(fixture_revision, FIXTURE / "src", plugin_root / "src")
        copy_dsp(fixture_revision, dsp)
        if baseline is None:
            run_embedding(dsp, git_url, revision)
        else:
            previous = consumer / "previous"
            saved = consumer / "baseline.chss"
            copy_dsp(baseline, previous)
            run_embedding(previous, git_url, baseline, "--save", saved)
            if not saved.is_file() or saved.stat().st_size == 0:
                raise SystemExit("baseline embed did not write state; --save support is required")
            run_embedding(dsp, git_url, revision, "--restore", saved)
            print(f"Unchanged Rust consumer restored state from {baseline} on {revision}.", flush=True)
            if args.compare_state:
                # Run the same edit on a fresh instance, not a resave of the old bytes.
                current = consumer / "current.chss"
                run_embed_example(dsp, "--save", current)
                if current.read_bytes() != saved.read_bytes():
                    raise SystemExit("canonical CHSS bytes changed for the unchanged consumer")
                print("Both SDK writers produced identical CHSS bytes.", flush=True)

        # Use the consumer's own root manifest and lockfile, with no Chassis overrides.
        lockfile = plugin_root / "Cargo.lock"
        if args.replay_lock:
            lockfile.write_bytes(args.replay_lock.read_bytes())
        metadata = subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1"], cwd=plugin_root
        )
        check_sources(json.loads(metadata), git_url, revision)
        if args.replay_lock:
            resolved, actual_lock = read_consumer_lock(lockfile, git_url)
            if resolved != revision:
                raise SystemExit(f"consumer lock resolved {resolved}, expected {revision}")
            if actual_lock != expected_lock:
                diff = difflib.unified_diff(
                    json.dumps(expected_lock, indent=2, sort_keys=True).splitlines(),
                    json.dumps(actual_lock, indent=2, sort_keys=True).splitlines(),
                    fromfile=baseline, tofile=revision, lineterm="",
                )
                print("\n".join(diff), file=sys.stderr)
                raise SystemExit("consumer resolution changed beyond the SDK source")
            print("Consumer lock matched apart from the SDK source.", flush=True)
        plugin = consumer / "chassis-external-conformance.clap"
        build_package(plugin_root, plugin, "org.nijaru.chassis.conformance", "Chassis Conformance")
        if validator:
            subprocess.run([validator, "validate", plugin], check=True)
        if args.save_lock:
            with args.save_lock.open("xb") as output:
                output.write(lockfile.read_bytes())
        print(f"External CLAP consumer {fixture_revision} packaged against {revision} with vendored Clack.")


if __name__ == "__main__":
    main()
