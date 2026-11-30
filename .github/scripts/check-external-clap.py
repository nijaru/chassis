"""Embed the same DSP directly and package its plug-in in independent Cargo roots."""

import argparse
import json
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


def pin(git_url, revision):
    return f'{{ git = "{git_url}", rev = "{revision}" }}'


def copy_dsp(revision, destination):
    copy_committed(revision, FIXTURE / "dsp/src", destination / "src")
    copy_committed(revision, FIXTURE / "dsp/examples", destination / "examples")


def run_embedding(dsp, git_url, revision, *example_args):
    manifest = dsp / "Cargo.toml"
    manifest.write_text(
        '[package]\nname = "chassis-conformance-dsp"\nversion = "0.0.0"\n'
        'edition = "2024"\npublish = false\n\n[dependencies]\n'
        f"chassis-runtime = {pin(git_url, revision)}\n",
        encoding="utf-8",
    )
    metadata = subprocess.check_output(["cargo", "metadata", "--format-version", "1"], cwd=dsp)
    dependencies = [(p["name"], p["source"]) for p in json.loads(metadata)["packages"]
                    if (p["name"], p["source"]) != ("chassis-conformance-dsp", None)]
    if (len(dependencies) != 1 or dependencies[0][0] != "chassis-runtime"
            or not pinned(dependencies[0][1], git_url, revision)):
        raise SystemExit(f"expected runtime-only embedding at {revision}, got {dependencies}")
    subprocess.run(["cargo", "run", "--release", "--locked", "--example", "embed",
                    "--target-dir", dsp / "target", "--", *example_args], cwd=dsp, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--validator", type=Path, help="Run this clap-validator on the package"
    )
    parser.add_argument(
        "--baseline",
        help="Replay an earlier commit's unchanged DSP and plug-in sources against HEAD, "
             "restoring state saved by the baseline SDK. Requires the baseline's embed "
             "example to support --save and --restore.",
    )
    parser.add_argument(
        "--github", action="store_true",
        help="Fetch SDK dependencies from the public GitHub URL instead of the local clone",
    )
    args = parser.parse_args()
    git_url = PUBLIC_GIT if args.github else ROOT.as_uri()
    revision = git("rev-parse", "HEAD").decode().strip()
    baseline = None if args.baseline is None else git(
        "rev-parse", "--verify", "--end-of-options", f"{args.baseline}^{{commit}}"
    ).decode().strip()
    if baseline == revision:
        parser.error("--baseline must differ from HEAD; omit it for a same-revision check")
    fixture_revision = baseline or revision
    with tempfile.TemporaryDirectory(prefix="chassis-external-clap-") as directory:
        consumer = Path(directory).resolve()
        if consumer.is_relative_to(ROOT):
            raise SystemExit(
                "Set TMPDIR outside the Chassis checkout for the consumer test."
            )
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

        # Use the consumer's own root manifest and lockfile, with no Chassis overrides.
        metadata = subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1"], cwd=plugin_root
        )
        check_sources(json.loads(metadata), git_url, revision)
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
        plugin = consumer / "chassis-external-conformance.clap"
        subprocess.run(
            [
                sys.executable,
                ROOT / "tools/package-clap.py",
                library,
                plugin,
                "--bundle-id",
                "org.nijaru.chassis.conformance",
                "--name",
                "Chassis Conformance",
                "--version",
                "0.0.0",
            ],
            check=True,
        )
        if args.validator is not None:
            validator = args.validator.resolve()
            if sys.platform == "win32" and not validator.suffix:
                validator = validator.with_suffix(".exe")
            subprocess.run([validator, "validate", plugin], check=True)
        print(f"External CLAP consumer {fixture_revision} packaged against {revision} with vendored Clack.")


if __name__ == "__main__":
    main()
