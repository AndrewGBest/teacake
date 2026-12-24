#!/bin/sh
# Installs APK Starter through Teacake and opens the test apps with it, on the
# X display it is started on. Leaves screenshots in screens/.
set -eu
cd "$(dirname "$0")/.."
teacake=target/debug/teacake
mkdir -p screens

now() { date +%s.%N; }
timed() {
    start=$(now)
    "$@"
    echo "took $(echo "$(now) - $start" | bc) s: $*"
}

timed $teacake setup apk-starter
$teacake --json engines
for file in hello.apk hello.apks; do
    timed $teacake --json open "tests/fixtures/$file"
    sleep 5
    import -window root "screens/$file.png"
    xwininfo -root -tree >"screens/$file.txt"
    flatpak kill io.github.Jimbambuli.ApkStarter || true
done
timed $teacake --json open tests/fixtures/hello.apks
$teacake --json list | tee screens/list.json
grep -q org.example.hello screens/list.json
$teacake --json uninstall org.example.hello
if $teacake --json list | grep org.example.hello; then exit 1; fi
