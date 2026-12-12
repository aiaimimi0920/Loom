"""Bootstrap the reviewed UI in a fresh checkout; never clean or switch a developer's tree."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

REVISION = "02420e8d129cf952c6bee3cda96ab7ebc95c2d67"
REMOTE = "https://github.com/aiaimimi0920/NeuroDesign.git"
PACKAGE = Path("packages/react/neuro-ui")
SOURCE = "file:../../../../nas_home/NeuroDesign/packages/react/neuro-ui"
FILES = ("index.js", "index.d.ts", "styles.css")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def output(cwd, *command):
    return subprocess.check_output(command, cwd=cwd, encoding="utf-8").strip()


def verify_tree(design):
    require(Path(output(design, "git", "rev-parse", "--show-toplevel")).resolve() == design,
            "NeuroDesign must be a separate checkout")
    require(output(design, "git", "rev-parse", "HEAD") == REVISION,
            f"Expected NeuroDesign {REVISION}; will not switch an existing checkout")
    require(not output(design, "git", "--no-optional-locks", "status", "--porcelain", "-uall"),
            "NeuroDesign has local changes; use an isolated layout")


def verify_package(package, version, built):
    require(package.resolve() == package, "Unexpected redirected UI package")
    manifest = read(package / "package.json")
    require((manifest["name"], manifest["version"]) == ("@neuro/ui", version),
            "UI package name or version does not match the lockfile")
    if built:
        for name in FILES:
            artifact = package / "dist" / name
            require(artifact.resolve() == artifact and artifact.is_file() and artifact.stat().st_size,
                    f"Missing or redirected UI artifact: {name}")


def prepare(root, check):
    desktop = root / "apps/desktop"
    design = root.parent.parent / "nas_home/NeuroDesign"
    require(design.resolve() == design and desktop.resolve() == desktop,
            "Unexpected redirected workspace path")
    lock = read(desktop / "package-lock.json")["packages"]
    pinned = lock["node_modules/@neuro/ui"]
    require(read(desktop / "package.json")["dependencies"]["@neuro/ui"] ==
            lock[""]["dependencies"]["@neuro/ui"] == pinned["resolved"] == SOURCE,
            "Expected the pinned local UI dependency in both manifests")
    require((desktop / SOURCE[5:]).resolve() == design / PACKAGE, "Unexpected file: layout")
    if design.exists():
        verify_tree(design)
    elif check:
        raise ValueError("NeuroDesign is not prepared")
    npm = shutil.which("npm.cmd" if os.name == "nt" else "npm")
    require(npm and output(root, "node", "--version") == "v22.22.2" and
            output(root, npm, "--version") == "11.21.1", "Use Node 22.22.2 and npm 11.21.1")
    installed = desktop / "node_modules/@neuro/ui"
    if not check:
        # npm ci removes node_modules. Only run it in a clean, empty layout.
        for path in [desktop / "node_modules", design / "node_modules", design / PACKAGE / "dist"]:
            require(not os.path.lexists(path), f"Refusing to replace {path}; use --check or ui:sync")
        if not design.exists():
            design.mkdir(parents=True, exist_ok=False)
            subprocess.run(["git", "init", "--quiet"], cwd=design, check=True)
            subprocess.run(["git", "-c", "credential.helper=", "-c", "http.extraHeader=",
                            "fetch", "--depth=1", "--no-tags", REMOTE, REVISION],
                           cwd=design, check=True, env={**os.environ, "GIT_TERMINAL_PROMPT": "0"})
            subprocess.run(["git", "checkout", "--detach", REVISION], cwd=design, check=True)
            verify_tree(design)
        verify_package(design / PACKAGE, pinned["version"], False)
        subprocess.run([npm, "ci", "--no-audit", "--no-fund"], cwd=design, check=True)
        subprocess.run(["node", "scripts/build.mjs", "--library", "--theme", "neuro"],
                       cwd=design, check=True)
    verify_package(design / PACKAGE, pinned["version"], True)
    if not check:
        subprocess.run([npm, "ci", "--no-audit", "--no-fund"], cwd=desktop, check=True)
    verify_package(installed, pinned["version"], True)
    for name in FILES:
        require((design / PACKAGE / "dist" / name).read_bytes() == (installed / "dist" / name).read_bytes(),
                f"Installed UI artifact differs from the reviewed build: {name}")
    print(f"NeuroDesign checkout {REVISION}; @neuro/ui {pinned['version']} JS, declarations and CSS match the local build")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Validate without installing")
    try:
        prepare(Path(__file__).resolve().parents[1], parser.parse_args().check)
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        sys.exit(f"UI preparation failed: {error}")
