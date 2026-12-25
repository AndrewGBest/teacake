#!/usr/bin/env python3
"""Writes APPS.md, the list of apps that work, from what use.py printed.

    report.py LOG... > APPS.md

A log may be a whole job log of the Apps workflow; later results replace
earlier ones of the same app and processor.
"""

import json
import sys
import tomllib
from pathlib import Path

MACHINES = {"x86_64": "x86", "aarch64": "ARM"}
KINDS = {
    "tool": "Tools",
    "communication": "Communication",
    "reading": "Reading",
    "learning": "Learning",
    "media": "Media",
    "drawing": "Drawing and notes",
    "maps": "Maps",
    "browser": "Browsers",
    "Google services": "Apps that expect Google services",
    "game": "Games",
    "network": "Network",
}
HEAD = """# Apps

These apps are tested by using them: the test opens the file with Teacake, then
taps, types and reads the screen as a person would, on real x86-64 and 64-bit
ARM machines. The steps are in [tests/apps/apps.toml](tests/apps/apps.toml). An
app that fails stays in the list.

"Works" means that these steps worked, not that every part of the app does. The
machines have no graphics card, so this says nothing about graphics drivers.

"""


def main():
    apps = tomllib.loads((Path(__file__).parent / "apps.toml").read_text())["app"]
    results = {}
    for log in sys.argv[1:]:
        for line in Path(log).read_text(errors="replace").splitlines():
            _, found, text = line.partition("RESULT {")
            if found:
                result = json.loads("{" + text)
                results[result["name"], result["machine"]] = result

    def cell(app, machine):
        result = results.get((app["name"], machine))
        if not result or result["result"] in ("not tested", "skipped"):
            return "not tested"
        if result["result"] == "works":
            return "works"
        note = f" ({app['note']})" if "note" in app else ""
        return "**fails**: " + result["reason"].replace("|", "/") + note

    print(HEAD, end="")
    counts = []
    for machine, name in MACHINES.items():
        cells = [cell(app, machine) for app in apps]
        tested = [text for text in cells if text != "not tested"]
        counts.append(f"{tested.count('works')} of {len(tested)} on {name}")
    print(f"Working now: {' and '.join(counts)}.")
    if missing := {app["kind"] for app in apps} - KINDS.keys():
        sys.exit(f"no title for {missing}")
    for kind, title in KINDS.items():
        print(f"\n## {title}\n\n| App | Version | {' | '.join(MACHINES.values())} |\n|---|---|{'---|' * len(MACHINES)}")
        for app in sorted((app for app in apps if app["kind"] == kind), key=lambda app: app["name"].lower()):
            versions = [results.get((app["name"], machine), {}).get("version_name") for machine in MACHINES]
            version = next(filter(None, versions), "")
            print(f"| {app['name']} | {version} | {' | '.join(cell(app, machine) for machine in MACHINES)} |")


if __name__ == "__main__":
    main()
