"""Render and restore the gain example from a pinned, runtime-only Cargo root."""

import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EXAMPLE = "crates/chassis-runtime/examples/embedded_gain.rs"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def main():
    revision = git("rev-parse", "HEAD").decode().strip()
    with tempfile.TemporaryDirectory(prefix="chassis-external-runtime-") as directory:
        consumer = Path(directory).resolve()
        if consumer.is_relative_to(ROOT):
            raise SystemExit("Set TMPDIR outside the Chassis checkout for the consumer test.")
        source = consumer / "src"
        source.mkdir()
        (source / "main.rs").write_bytes(git("show", f"{revision}:{EXAMPLE}"))
        (consumer / "Cargo.toml").write_text(
            '[package]\nname = "chassis-external-gain"\nversion = "0.0.0"\n'
            'edition = "2024"\npublish = false\n\n[dependencies]\n'
            f'chassis-runtime = {{ git = "{ROOT.as_uri()}", rev = "{revision}" }}\n',
            encoding="utf-8",
        )
        metadata = subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1"], cwd=consumer
        )
        packages = [(p["name"], p["source"]) for p in json.loads(metadata)["packages"]]
        dependencies = [p for p in packages if p != ("chassis-external-gain", None)]
        if len(dependencies) != 1:
            raise SystemExit(f"expected only chassis-runtime, got {dependencies}")
        [(name, resolved)] = dependencies
        if name != "chassis-runtime" or not (resolved or "").endswith(f"#{revision}"):
            raise SystemExit(f"expected chassis-runtime at {revision}, got {dependencies}")
        subprocess.run(
            ["cargo", "run", "--release", "--locked", "--target-dir", consumer / "target"],
            cwd=consumer,
            check=True,
        )


if __name__ == "__main__":
    main()
