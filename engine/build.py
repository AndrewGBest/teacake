#!/usr/bin/env python3
"""Builds APK Starter from its source with Teacake's patches, as a Flatpak file.

    build.py WORK_FOLDER OUTPUT.flatpak

It keeps its name but gets the branch "teacake", so it can be installed next to
the original. Needs git, flatpak, flatpak-builder and python3-yaml. WORK_FOLDER
keeps what is built, so the next build only does what changed; the first one
takes about an hour.
"""

import json
import subprocess
import sys
from pathlib import Path

import yaml

HERE = Path(__file__).resolve().parent
SOURCE = "https://github.com/Jimbambuli/apk-starter.git"
COMMIT = "f5b3a947651d80099fd2f4d6a60170b6fc65cc5e"
ID = "io.github.Jimbambuli.ApkStarter"
BRANCH = "teacake"
# The same files (their checksums are checked) at places that answer reliably.
MIRRORS = {
    "https://libbsd.freedesktop.org/releases/libmd-1.1.0.tar.xz": "http://archive.ubuntu.com/ubuntu/pool/main/libm/libmd/libmd_1.1.0.orig.tar.xz",
    "https://libbsd.freedesktop.org/releases/libbsd-0.12.2.tar.xz": "http://archive.ubuntu.com/ubuntu/pool/main/libb/libbsd/libbsd_0.12.2.orig.tar.xz",
}


def run(*command, **options):
    subprocess.run([str(part) for part in command], check=True, **options)


def main():
    work, output = (Path(path).resolve() for path in sys.argv[1:3])
    source = work / "apk-starter"
    if not source.exists():
        run("git", "clone", "-q", SOURCE, source)
    run("git", "-C", source, "fetch", "-q", "origin")
    run("git", "-C", source, "checkout", "-q", "--force", COMMIT)
    run("git", "-C", source, "clean", "-qfd")
    # The manifest is part of this source, so its patches come first.
    run("git", "-C", source, "apply", *sorted((HERE / "patches" / "apk-starter").glob("*.patch")))

    manifest = yaml.safe_load((source / f"{ID}.yml").read_text())
    for module in manifest["modules"]:
        for part in module["sources"]:
            if mirror := MIRRORS.get(part.get("url")):
                part["mirror-urls"] = [part["url"]]
                part["url"] = mirror
            # A commit says it all, and stays valid when its branch moves on.
            if part.get("commit"):
                part.pop("branch", None)
                part.pop("tag", None)
        if module["name"] == "apk-starter":
            continue
        for patch in sorted((HERE / "patches" / module["name"]).glob("*.patch")):
            module["sources"].append({"type": "patch", "path": str(patch)})
    # Older flatpak-builders would choose lib64, where the runtime does not look.
    manifest["build-options"]["libdir"] = "/app/lib"
    changed = source / f"{ID}.teacake.json"
    changed.write_text(json.dumps(manifest, indent=1))

    run(
        *("flatpak-builder", "--user", "--force-clean", "--disable-rofiles-fuse", "--ccache"),
        *("--install-deps-from=flathub", f"--default-branch={BRANCH}", f"--repo={work / 'repo'}"),
        *(f"--state-dir={work / 'state'}", work / "app", changed),
    )
    # The bundle says where its runtime is, so that a computer without Flathub finds it.
    flathub = "--runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo"
    run("flatpak", "build-bundle", flathub, work / "repo", output, ID, BRANCH)


if __name__ == "__main__":
    main()
