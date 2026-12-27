"""Run each core example in its own single-dependency Cargo project."""

import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def check(revision, package, example):
    path = f"crates/{package}/examples/{example}.rs"
    with tempfile.TemporaryDirectory(prefix=f"{package}-consumer-") as directory:
        consumer = Path(directory).resolve()
        if consumer.is_relative_to(ROOT):
            raise SystemExit("Set TMPDIR outside the Chassis checkout for the consumer test.")
        source = consumer / "src"
        source.mkdir()
        (source / "main.rs").write_bytes(git("show", f"{revision}:{path}"))
        (consumer / "Cargo.toml").write_text(
            f'[package]\nname = "{example}"\nversion = "0.0.0"\n'
            'edition = "2024"\npublish = false\n\n[dependencies]\n'
            f'{package} = {{ git = "{ROOT.as_uri()}", rev = "{revision}" }}\n',
            encoding="utf-8",
        )
        metadata = subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1"], cwd=consumer
        )
        packages = [(p["name"], p["source"]) for p in json.loads(metadata)["packages"]]
        dependencies = [p for p in packages if p != (example, None)]
        expected = f"git+{ROOT.as_uri()}?rev={revision}#{revision}"
        if dependencies != [(package, expected)]:
            raise SystemExit(f"expected only {package} at {revision}, got {dependencies}")
        subprocess.run(
            ["cargo", "run", "--release", "--locked", "--target-dir", consumer / "target"],
            cwd=consumer,
            check=True,
        )


if __name__ == "__main__":
    revision = git("rev-parse", "HEAD").decode().strip()
    check(revision, "chassis-dsp", "linked_compressor")
    check(revision, "chassis-runtime", "embedded_gain")
