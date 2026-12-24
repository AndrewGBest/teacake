"""Makes an app in several parts, as stores deliver it, from an app in one file:
bundletool splits it by processor, screen and language into an .apks file."""

import os
import platform
import subprocess
import tempfile
import zipfile
from pathlib import Path

BUNDLETOOL = "https://github.com/google/bundletool/releases/download/1.18.1/bundletool-all-1.18.1.jar"
# Google makes it for x86-64 only.
AAPT2 = "https://dl.google.com/android/maven2/com/android/tools/build/aapt2/9.5.3-16666295/aapt2-9.5.3-16666295-linux.jar"


def possible():
    return platform.machine() == "x86_64"


def place(name):
    """Where a file of an APK belongs in a bundle's module; None for its signature."""
    if name == "AndroidManifest.xml":
        return f"manifest/{name}"
    if name == "resources.pb" or name.startswith(("res/", "assets/", "lib/")):
        return name
    if name.startswith("classes") and name.endswith(".dex"):
        return f"dex/{name}"
    if name.startswith("META-INF/") and name.endswith((".SF", ".RSA", ".DSA", ".EC", ".MF")):
        return None
    return f"root/{name}"


def split(apk, download):
    """The .apks file, made once; download(url, path) gets the tools."""
    result = apk.with_suffix(".apks")
    if result.exists():
        return result
    folder = apk.parent
    jar = download(BUNDLETOOL, folder / "bundletool.jar")
    with tempfile.TemporaryDirectory(dir=folder) as work:
        work = Path(work)
        with zipfile.ZipFile(download(AAPT2, folder / "aapt2.jar")) as tools:
            aapt2 = Path(tools.extract("aapt2", work))
        aapt2.chmod(0o755)

        def run(*command):
            subprocess.run([str(part) for part in command], check=True, stdout=subprocess.DEVNULL)

        run(aapt2, "convert", "--output-format", "proto", "-o", work / "proto.apk", apk)
        with (
            zipfile.ZipFile(work / "proto.apk") as source,
            zipfile.ZipFile(work / "base.zip", "w", zipfile.ZIP_DEFLATED) as module,
        ):
            for name in source.namelist():
                if not name.endswith("/") and (target := place(name)):
                    module.writestr(target, source.read(name))
        keytool = ("keytool", "-genkeypair", "-keyalg", "RSA", "-dname", "CN=Teacake test", "-validity", "9999")
        run(*keytool, "-keystore", work / "key", "-storepass", "teacake", "-alias", "test")
        bundletool = ("java", "-jar", jar)
        run(*bundletool, "build-bundle", f"--modules={work / 'base.zip'}", f"--output={work / 'app.aab'}")
        run(
            *(*bundletool, "build-apks", f"--bundle={work / 'app.aab'}", f"--output={work / 'app.apks'}"),
            *(f"--aapt2={aapt2}", f"--ks={work / 'key'}", "--ks-pass=pass:teacake", "--ks-key-alias=test"),
        )
        os.replace(work / "app.apks", result)
    return result
