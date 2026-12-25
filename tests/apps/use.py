#!/usr/bin/env python3
"""Uses real apps the way a person does and says which ones work.

    use.py [--shots DIR] [--look] [NAME...]

Opens each app of apps.toml with Teacake, follows its steps on the X display
(taps, typing, reading the screen with Tesseract) and prints a line of JSON.
--look only opens the apps and takes screenshots, to write the steps from.

Steps:
    tap TEXT        waits for the text and clicks it
    tap X Y         clicks at a place, in percent of the window
    hold X Y        presses there for a second
    drag X Y X Y    drags from the first place to the second
    last TEXT       like tap, where the text is more than once: the last one
    try TEXT        like tap, but goes on when the text does not come
    type TEXT       types with the keyboard
    key KEY         presses a key, by its X name
    see TEXT        waits until the text is on the screen; a|b takes either
    gone TEXT       waits until it is not
    moves           the picture changes by itself, as in a game or a video
    changes X Y     clicks there, and the picture changes; also
                    "changes hold X Y" and "changes drag X Y X Y"
    wait SECONDS
"""

import argparse
import base64
import difflib
import itertools
import http.client
import io
import json
import os
import platform
import re
import subprocess
import sys
import time
import tomllib
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import bundle

HERE = Path(__file__).resolve().parent
TEACAKE = os.environ.get("TEACAKE", str(HERE / "../../target/debug/teacake"))
ENGINE = "io.github.Jimbambuli.ApkStarter"
ABI = {"x86_64": "x86_64", "aarch64": "arm64-v8a"}[platform.machine()]
FIRST_WINDOW = 120
PATIENCE = 45


class Failed(Exception):
    pass


def run(*command, **options):
    return subprocess.run(command, capture_output=True, text=True, **options)


def teacake(*arguments):
    answer = run(TEACAKE, "--json", *arguments)
    try:
        return json.loads(answer.stdout)
    except ValueError:
        return {"ok": False, "error": {"code": "none", "message": answer.stderr[-300:]}}


# Files


def fetch(url, target):
    """Writes what is at the address to an open file. F-Droid is often busy, so more than once."""
    for pause in 5, 15, 45, 0:
        try:
            request = urllib.request.Request(url, headers={"User-Agent": "teacake-tests"})
            with urllib.request.urlopen(request, timeout=60) as source:
                target.seek(0)
                target.truncate()
                while block := source.read(1 << 20):
                    target.write(block)
            return
        except (OSError, http.client.HTTPException) as problem:
            if not pause or getattr(problem, "code", 500) < 500:
                raise
            time.sleep(pause)


def download(url, path):
    if not path.exists():
        part = path.with_suffix(".part")
        with open(part, "wb") as target:
            fetch(url, target)
        part.rename(path)
    return path


def app_file(app, folder):
    """The app's file; the newest one on F-Droid with code for this computer, or
    with code for `abi` only. When none fits, the newest one for 64-bit ARM, which
    needs a translator here, or the newest one, which cannot run."""
    if url := app.get("url", {}):
        url = url if isinstance(url, str) else url.get(ABI)
        if url is None:
            return None
        return download(url, folder / f"{app['package']}-{url.rsplit('/', 1)[1]}")
    package, only = app["package"], app.get("abi")
    answer = io.BytesIO()
    fetch(f"https://f-droid.org/api/v1/packages/{package}", answer)
    versions = json.loads(answer.getvalue())["packages"]
    arm = None
    for version in versions[:8]:
        name = f"{package}_{version['versionCode']}.apk"
        path = download(f"https://f-droid.org/repo/{name}", folder / name)
        abis = teacake("info", str(path)).get("data", {}).get("abis", [])
        if abis == [only] if only else not abis or ABI in abis:
            return path
        if arm is None and "arm64-v8a" in abis:
            arm = path
    if only:
        raise Failed(f"F-Droid has no version for {only} alone")
    return arm or folder / f"{package}_{versions[0]['versionCode']}.apk"


def allow_files(package):
    """Answers the engine's question about the user's files beforehand, for the apps whose steps do not."""
    settings = Path.home() / ".var/app" / ENGINE / "data/settings.json"
    known = json.loads(settings.read_text()) if settings.exists() else {}
    known.setdefault("apps", {}).setdefault(package, {})["allowed"] = ["storage"]
    settings.parent.mkdir(parents=True, exist_ok=True)
    settings.write_text(json.dumps(known))


# The screen


def windows():
    """The windows the size of an app: id, x, y, width, height; topmost first."""
    found = []
    for line in run("xwininfo", "-root", "-tree").stdout.splitlines():
        match = re.match(r" +(0x[0-9a-f]+) (?:\"|\(has no name).*?(\d+)x(\d+)\+-?\d+\+-?\d+ +\+(-?\d+)\+(-?\d+)$", line)
        if match and int(match[2]) >= 200 and int(match[3]) >= 100:
            found.append((match[1], int(match[4]), int(match[5]), int(match[2]), int(match[3])))
    return found


def picture(path):
    run("import", "-window", "root", str(path), check=True)
    return path


READINGS = [
    ("11", []),
    ("11", ["-lat", "40x40+8%"]),
    ("11", ["-negate", "-lat", "40x40+8%"]),
    ("6", []),
]


def words(path):
    """The words on the screen with their centres, in several readings: each way
    misses words that another one finds."""

    def read(way):
        mode, change = way
        big = path.with_suffix(f".{READINGS.index(way)}.png")
        run("convert", str(path), "-colorspace", "Gray", "-resize", "200%", *change, str(big), check=True)
        found = []
        # One thread for each: Tesseract's own threads mostly wait for each other.
        one = os.environ | {"OMP_THREAD_LIMIT": "1"}
        for line in run("tesseract", str(big), "-", "--psm", mode, "tsv", env=one).stdout.splitlines()[1:]:
            cells = line.split("\t")
            if len(cells) == 12 and cells[11].strip() and float(cells[10]) > 20:
                x, y, width, height = map(int, cells[6:10])
                found.append((cells[11].strip(), (x + width // 2) // 2, (y + height // 2) // 2))
        big.unlink()
        return found

    with ThreadPoolExecutor() as pool:
        return list(pool.map(read, READINGS))


def plain(text):
    return re.sub(r"[^\w]", "", text).lower()


def find(text, readings, last=False):
    """Where the text is, the first time or the last, forgiving small reading mistakes."""
    for choice, found in itertools.product(text.split("|"), readings):
        wanted = [plain(word) for word in choice.split() if plain(word)]
        places = range(len(found) - len(wanted) + 1)
        for i in reversed(places) if last else places:
            part = found[i : i + len(wanted)]
            if all(
                difflib.SequenceMatcher(None, want, plain(have)).ratio() >= (0.8 if len(want) > 3 else 1)
                for want, (have, _, _) in zip(wanted, part)
            ):
                return sum(x for _, x, _ in part) // len(part), sum(y for _, _, y in part) // len(part)
    return None


class Screen:
    def __init__(self, scratch):
        self.scratch = scratch

    def window(self):
        found = windows()
        # The engine's message about a crash is all there is then.
        if len(found) == 1 and found[0][3] < 700:
            if find("ended unexpectedly", words(picture(self.scratch / "dialog.png"))):
                raise Failed("crashed")
        if not found:
            raise Failed("the window is gone")
        return found[0]

    def place(self, x, y):
        _, left, top, width, height = self.window()
        return left + round(float(x) * width / 100), top + round(float(y) * height / 100)

    def click(self, x, y):
        run("xdotool", "mousemove", str(x), str(y), "sleep", "0.1", "click", "1")

    def wait_for(self, text, patience, there=True, last=False):
        end = time.monotonic() + patience
        while True:
            place = find(text, words(picture(self.scratch / "screen.png")), last)
            if bool(place) == there:
                return place
            if time.monotonic() > end:
                return None if there else False
            self.window()
            time.sleep(0.5)

    def photo(self, name):
        """A picture of the window alone."""
        window = self.window()
        area = f"{window[3]}x{window[4]}+{max(window[1], 0)}+{max(window[2], 0)}"
        path = self.scratch / f"{name}.png"
        run("import", "-window", "root", "-crop", area, "+repage", str(path), check=True)
        return path, window[3] * window[4]

    def difference(self, before):
        """How much of the window is different from an earlier photo, in percent."""
        path, size = self.photo("after")
        answer = run("compare", "-metric", "AE", "-fuzz", "4%", str(before[0]), str(path), "null:")
        return 100 * float(answer.stderr.split()[0]) / size

    def do(self, step):
        verb, _, rest = step.partition(" ")
        places = rest.split()
        numbers = bool(places) and all(re.fullmatch(r"[\d.]+", place) for place in places)
        if verb == "tap" and numbers:
            self.click(*self.place(*places))
        elif verb in ("tap", "last", "try"):
            place = self.wait_for(rest, 6 if verb == "try" else PATIENCE, last=verb == "last")
            if place:
                self.click(*place)
            elif verb != "try":
                raise Failed(f"no “{rest}” to tap")
        elif verb == "hold":
            x, y = self.place(*places)
            run("xdotool", "mousemove", str(x), str(y), "mousedown", "1", "sleep", "1", "mouseup", "1")
        elif verb == "drag":
            (x, y), (to_x, to_y) = self.place(*places[:2]), self.place(*places[2:])
            run("xdotool", "mousemove", str(x), str(y), "mousedown", "1")
            for i in range(1, 21):
                run("xdotool", "mousemove", str(x + (to_x - x) * i // 20), str(y + (to_y - y) * i // 20), "sleep", "0.02")
            run("xdotool", "mouseup", "1")
        elif verb == "type":
            run("xdotool", "type", "--delay", "60", rest)
        elif verb == "key":
            run("xdotool", "key", rest)
        elif verb == "see":
            if not self.wait_for(rest, PATIENCE):
                raise Failed(f"“{rest}” did not appear")
        elif verb == "gone":
            if self.wait_for(rest, PATIENCE, there=False) is False:
                raise Failed(f"“{rest}” stayed")
        elif verb == "moves":
            for _ in range(5):
                before = self.photo("before")
                time.sleep(2)
                if self.difference(before) > 0.2:
                    break
            else:
                raise Failed("the picture stands still")
        elif verb == "changes":
            before = self.photo("before")
            if places[0] in ("hold", "drag"):
                self.do(rest)
            else:
                self.click(*self.place(*places))
            for _ in range(6):
                time.sleep(2)
                if self.difference(before) > 0.005:
                    break
            else:
                raise Failed(f"nothing happened after a click at {rest}")
        elif verb == "wait":
            time.sleep(float(rest))
        else:
            sys.exit(f"unknown step: {step}")
        time.sleep(1)


def use(app, shots, downloads, look):
    name = app.get("name", app["package"])
    result = {"name": name, "package": app["package"], "kind": app.get("kind", ""), "machine": platform.machine()}
    screen, done = Screen(shots), []

    def shoot(label):
        picture(shots / f"{name.replace(' ', '-')}-{label}.png")

    try:
        path = app_file(app, downloads)
        if path is None:
            return result | {"result": "skipped", "reason": f"no version for {ABI}"}
        if app.get("parts"):
            if not bundle.possible():
                return result | {"result": "skipped", "reason": "the tools to split it are for x86-64 only"}
            path = bundle.split(path, download)
            # the same app in one file may be there from an earlier test
            teacake("uninstall", app["package"])
        if not app.get("asks"):
            allow_files(app["package"])
        start = time.monotonic()
        answer = teacake("open", str(path))
        if not answer["ok"]:
            raise Failed(answer["error"]["message"])
        result |= {key: answer["data"].get(key) for key in ("version_name", "abis", "engine")}
        while not windows():
            if time.monotonic() - start > FIRST_WINDOW:
                raise Failed("no window")
            time.sleep(0.25)
        result["window_after"] = round(time.monotonic() - start, 1)
        if look:
            for seconds in 5, 12:
                time.sleep(seconds)
                shoot(f"look{seconds}")
            screen.window()
            return result | {"result": "looked"}
        time.sleep(3)
        for step in app.get("steps", []):
            screen.do(step)
            done.append(step)
        screen.window()
        shoot("end")
        return result | {"result": "works"}
    except Failed as problem:
        shoot("failed")
        if run("pkill", "-QUIT", "-f", "^android-translation-layer").returncode == 0:
            time.sleep(4)
        return result | {"result": "fails", "reason": str(problem), "steps_done": len(done)}
    except (OSError, http.client.HTTPException, subprocess.CalledProcessError) as problem:
        return result | {"result": "not tested", "reason": str(problem)}
    finally:
        run("flatpak", "kill", ENGINE)
        for _ in range(20):
            if not windows():
                break
            time.sleep(0.25)


def engine_log(path):
    """What the engine and the app said about problems, their last words, and what the main thread and
    those that draw did if the app was still running (use() asks for that)."""
    text = path.read_text(errors="replace") if path.exists() else ""
    text, _, threads = text.partition("reacting to signal 3")
    lines = [line for line in text.splitlines() if "packed reloc" not in line]
    problem = r"bionic_linker|Exception|Error|FATAL|[Ff]atal|SIG[A-Z]|Caused|^\s+at |#\d\d pc "
    stacks = re.split(r'^.*?(?="[^"]+" (?:daemon )?prio=)', threads, flags=re.MULTILINE)
    wanted = [stack for name in ("main", "SDL", "GL", "Thread-") for stack in stacks if stack.startswith(f'"{name}')]
    problems = [line for line in lines if re.search(problem, line)]
    if len(problems) > 100:                             # the first one is often the cause of all the others
        problems = problems[:50] + ["…"] + problems[-50:]
    chosen = problems + ["…"] + lines[-15:] + [line for stack in wanted[:6] for line in stack.splitlines()[:40]]
    return [f"LOG {line[:600]}" for line in chosen]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--shots", type=Path, default=Path("screens"))
    parser.add_argument("--downloads", type=Path, default=Path("downloads"))
    parser.add_argument("--look", action="store_true")
    parser.add_argument("--log", action="store_true", help="print small pictures as base64, and why an app failed")
    parser.add_argument("--fresh", action="store_true", help="remove each app and its data first")
    parser.add_argument("--part", default="1/1", help="2/5: the second fifth of the apps")
    parser.add_argument("names", nargs="*")
    options = parser.parse_args()
    options.shots.mkdir(parents=True, exist_ok=True)
    options.downloads.mkdir(parents=True, exist_ok=True)
    log = options.shots.resolve() / "engine.log"
    os.environ["TEACAKE_LOG"] = str(log)
    apps = tomllib.loads((HERE / "apps.toml").read_text())["app"]
    part, parts = map(int, options.part.split("/"))
    apps = apps[part - 1 :: parts]
    if options.names:
        apps = [app for app in apps if {app["package"], app.get("name")} & set(options.names)]
    bad = 0
    for app in apps:
        if options.fresh:
            teacake("uninstall", app["package"])
        result = use(app, options.shots, options.downloads, options.look)
        bad += result["result"] in ("fails", "not tested")
        print("RESULT", json.dumps(result, ensure_ascii=False), flush=True)
        if options.log:
            for path in sorted(options.shots.glob(f"{result['name'].replace(' ', '-')}-*.png")):
                small = subprocess.run(
                    ["convert", str(path), "-resize", "640x", "-quality", "55", "jpg:-"], capture_output=True
                ).stdout
                print("SCREEN", path.stem, base64.b64encode(small).decode(), flush=True)
            if result["result"] == "fails":
                print(*engine_log(log), sep="\n", flush=True)
    sys.exit(bool(bad))


if __name__ == "__main__":
    main()
