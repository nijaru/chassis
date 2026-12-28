"""Run core examples outside the workspace with only their declared SDK packages."""

import json
import subprocess
import tempfile
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def check(revision, package, example, *, extra_packages=(), support=()):
    examples = f"crates/{package}/examples"
    packages = (package, *extra_packages)
    with tempfile.TemporaryDirectory(prefix=f"{example}-consumer-") as directory:
        consumer = Path(directory).resolve()
        if consumer.is_relative_to(ROOT):
            raise SystemExit("Set TMPDIR outside the Chassis checkout.")
        source = consumer / "src"
        # Copy only the runnable sources, never workspace test fixtures.
        for path in (f"{example}.rs", *support):
            target = source / ("main.rs" if path == f"{example}.rs" else path)
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(git("show", f"{revision}:{examples}/{path}"))
        dependencies = "".join(
            f'{name} = {{ git = "{ROOT.as_uri()}", rev = "{revision}" }}\n'
            for name in packages
        )
        (consumer / "Cargo.toml").write_text(
            f'[package]\nname = "{example}"\nversion = "0.0.0"\n'
            'edition = "2024"\npublish = false\n\n[dependencies]\n'
            f"{dependencies}",
            encoding="utf-8",
        )
        metadata = subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1"], cwd=consumer
        )
        resolved = Counter(
            (p["name"], p["source"]) for p in json.loads(metadata)["packages"]
        )
        pinned = f"git+{ROOT.as_uri()}?rev={revision}#{revision}"
        expected = Counter((name, pinned) for name in packages)
        expected[example, None] = 1
        if resolved != expected:
            raise SystemExit(f"{example}: expected {expected}, got {resolved}")
        target_dir = consumer / "target"
        subprocess.run(
            ["cargo", "run", "--release", "--locked", "--target-dir", target_dir],
            cwd=consumer,
            check=True,
        )


if __name__ == "__main__":
    revision = git("rev-parse", "HEAD").decode().strip()
    check(revision, "chassis-dsp", "linked_compressor")
    check(revision, "chassis-runtime", "embedded_gain")
    check(
        revision,
        "chassis-runtime",
        "aligned_inputs",
        extra_packages=("chassis-dsp",),
        support=("support/source_tails.rs", "support/stereo.rs"),
    )
