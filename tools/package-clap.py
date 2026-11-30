"""Stage a native CLAP from an already-built shared library; do not install it."""

import argparse
import plistlib
import shutil
import sys
import tempfile
from pathlib import Path


def package(library, output, bundle_id, name, version):
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="clap-stage-", dir=output.parent) as stage:
        staged = Path(stage)
        binary = staged / library.name
        shutil.copy2(library, binary)
        if sys.platform != "darwin":
            binary.replace(output)
            return

        binary.chmod(binary.stat().st_mode | 0o111)
        plist = staged / "Info.plist"
        plist.write_bytes(
            plistlib.dumps(
                {
                    "CFBundleExecutable": output.stem,
                    "CFBundleIdentifier": bundle_id,
                    "CFBundleName": name,
                    "CFBundlePackageType": "BNDL",
                    "CFBundleShortVersionString": version,
                    "CFBundleVersion": "1",
                }
            )
        )
        contents = output / "Contents"
        executables = contents / "MacOS"
        if any(path.is_symlink() for path in (output, contents, executables)):
            raise ValueError("will not write a bundle through a symbolic link")
        executables.mkdir(parents=True, exist_ok=True)
        binary.replace(executables / output.stem)
        plist.replace(contents / "Info.plist")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("library", type=Path, help="Native Cargo cdylib file")
    parser.add_argument("output", type=Path, help="Staging path ending in .clap")
    parser.add_argument("--bundle-id", required=True)
    parser.add_argument("--name", required=True)
    parser.add_argument("--version", required=True)
    args = parser.parse_args()
    suffix = {"darwin": ".dylib", "linux": ".so", "win32": ".dll"}.get(sys.platform)
    if suffix is None:
        parser.error(f"unsupported native packaging platform: {sys.platform}")
    if args.library.suffix != suffix or not args.library.is_file():
        parser.error(f"expected an existing native {suffix} library: {args.library}")
    if args.output.suffix != ".clap" or args.output.is_symlink():
        parser.error("output must end in .clap and must not be a symbolic link")
    if args.library.resolve().is_relative_to(args.output.resolve()):
        parser.error("the input library must be outside the output package")
    try:
        package(args.library, args.output, args.bundle_id, args.name, args.version)
    except (OSError, ValueError) as error:
        parser.exit(1, f"Could not package CLAP: {error}\n")
    print(args.output)


if __name__ == "__main__":
    main()
