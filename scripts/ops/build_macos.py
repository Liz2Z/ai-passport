#!/usr/bin/env python3
"""Build the distributable Mac app with its own Python and native libraries."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[2]
PROJECT = ROOT / "host/macos"
DIST = ROOT / "dist"


def include_licenses(package):
    subprocess.run([str(PROJECT / ".venv/bin/python"), "-c", '''
from importlib.metadata import distributions
from pathlib import Path
import shutil, sys, sysconfig
root = Path(sys.argv[1]) / "ThirdPartyNotices"
root.mkdir(parents=True, exist_ok=True)
for dist in distributions():
    target = root / dist.metadata['Name']
    target.mkdir(exist_ok=True)
    metadata = dist.read_text('METADATA')
    if metadata:
        (target / 'METADATA').write_text(metadata)
    for file in dist.files or []:
        path = Path(str(file))
        if '..' in path.parts or path.is_absolute():
            continue
        if any(word in path.name.lower() for word in ('license', 'copying', 'notice')):
            source = Path(dist.locate_file(file))
            if source.is_file():
                destination = target / path
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(source, destination)
shutil.copy2(Path(sysconfig.get_path('stdlib')) / 'LICENSE.txt', root / 'Python-LICENSE.txt')
''', str(package)], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--python", default="3.14", help="build interpreter; runtime is bundled")
    args = parser.parse_args()
    if sys.platform != "darwin":
        raise SystemExit("The macOS companion must be built on macOS")
    subprocess.run(["uv", "sync", "--project", str(PROJECT), "--locked", "--group", "build",
                    "--python", args.python], check=True)
    output = ROOT / ".local/macos-build"
    subprocess.run([str(PROJECT / ".venv/bin/python"), "-m", "PyInstaller", "--noconfirm", "--clean",
                    "--distpath", str(output / "dist"), "--workpath", str(output / "work"),
                    str(PROJECT / "passport.spec")], cwd=PROJECT, check=True)
    version = tomllib.loads((PROJECT / "pyproject.toml").read_text())["project"]["version"]
    name = f"ai-passport-macos-{platform.machine()}-{version}"
    package = DIST / name
    package.mkdir(parents=True, exist_ok=True)
    app = package / "AI Passport.app"
    if app.exists():
        shutil.rmtree(app)
    subprocess.run(["ditto", str(output / "dist/AI Passport.app"), str(app)], check=True)
    executable = app / "Contents/MacOS/AI Passport"
    subprocess.run([str(executable), "--version"], check=True)
    subprocess.run([str(executable), "--help"], check=True, stdout=subprocess.DEVNULL)
    (package / "Install.command").write_text(
        '#!/bin/zsh\nset -e\ncd -- "${0:A:h}"\n"./AI Passport.app/Contents/MacOS/AI Passport" service install\n'
        'echo "Installed. Approve Bluetooth access if macOS asks. Press Return to close."\nread\n'
    )
    (package / "Install.command").chmod(0o755)
    shutil.copy2(PROJECT / "README.md", package / "README.md")
    include_licenses(package)
    archive = DIST / f"{name}.zip"
    subprocess.run(["ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", str(package), str(archive)], check=True)
    with archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    report = {"version": version, "architecture": platform.machine(), "file": archive.name,
              "sha256": digest}
    archive.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
