"""Embed the same DSP directly and package its plug-in in independent Cargo roots."""

import argparse
import json
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path("examples/clap-conformance")


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def copy_committed(revision, directory, destination):
    paths = git("ls-tree", "-r", "--name-only", "-z", revision, "--", directory.as_posix())
    for path in filter(None, paths.split(b"\0")):
        source = path.decode()
        output = destination / Path(source).relative_to(directory)
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_bytes(git("show", f"{revision}:{source}"))


def check_sources(metadata, revision):
    packages = metadata["packages"]
    (adapter,) = [p for p in packages if p["name"] == "chassis-clap"]
    source = adapter["source"] or ""
    if not source.startswith("git+") or not source.endswith(f"#{revision}"):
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


def run_embedding(dsp, dependency, revision):
    manifest = dsp / "Cargo.toml"
    manifest.write_text(
        '[package]\nname = "chassis-conformance-dsp"\nversion = "0.0.0"\n'
        'edition = "2024"\npublish = false\n\n[dependencies]\n'
        f"chassis-runtime = {dependency}\n",
        encoding="utf-8",
    )
    metadata = subprocess.check_output(["cargo", "metadata", "--format-version", "1"], cwd=dsp)
    dependencies = [(p["name"], p["source"]) for p in json.loads(metadata)["packages"]
                    if (p["name"], p["source"]) != ("chassis-conformance-dsp", None)]
    if (len(dependencies) != 1 or dependencies[0][0] != "chassis-runtime"
            or not (dependencies[0][1] or "").endswith(f"#{revision}")):
        raise SystemExit(f"expected runtime-only embedding at {revision}, got {dependencies}")
    subprocess.run(["cargo", "run", "--release", "--locked", "--example", "embed",
                    "--target-dir", dsp / "target"], cwd=dsp, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--validator", type=Path, help="Run this clap-validator on the package"
    )
    args = parser.parse_args()
    revision = git("rev-parse", "HEAD").decode().strip()
    dependency = f'{{ git = "{ROOT.as_uri()}", rev = "{revision}" }}'
    with tempfile.TemporaryDirectory(prefix="chassis-external-clap-") as directory:
        consumer = Path(directory).resolve()
        if consumer.is_relative_to(ROOT):
            raise SystemExit(
                "Set TMPDIR outside the Chassis checkout for the consumer test."
            )
        (consumer / "Cargo.toml").write_text(
            '[package]\nname = "chassis-external-conformance"\nversion = "0.0.0"\n'
            'edition = "2024"\npublish = false\n\n[lib]\ncrate-type = ["cdylib"]\n\n'
            f"[dependencies]\nchassis-clap = {dependency}\n"
            'chassis-conformance-dsp = { path = "dsp" }\n',
            encoding="utf-8",
        )
        # Use exactly the fixture from the commit Cargo will fetch, not unstaged files.
        dsp = consumer / "dsp"
        copy_committed(revision, FIXTURE / "src", consumer / "src")
        copy_committed(revision, FIXTURE / "dsp/src", dsp / "src")
        copy_committed(revision, FIXTURE / "dsp/examples", dsp / "examples")
        run_embedding(dsp, dependency, revision)

        # Use the consumer's own root manifest and lockfile, with no Chassis overrides.
        metadata = subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1"], cwd=consumer
        )
        check_sources(json.loads(metadata), revision)
        build = [
            "cargo",
            "build",
            "--release",
            "--locked",
            "--message-format=json-render-diagnostics",
        ]
        messages = subprocess.check_output(
            [*build, "--target-dir", consumer / "target"], cwd=consumer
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
        print(f"External CLAP consumer packaged from {revision} with vendored Clack.")


if __name__ == "__main__":
    main()
