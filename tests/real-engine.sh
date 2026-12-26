#!/bin/bash
# Installs APK Starter through Teacake and opens the test app and a few real
# ones from F-Droid with it, on the X display it is started on. Leaves
# screenshots in screens/.
set -euo pipefail
cd "$(dirname "$0")/.."
teacake=target/debug/teacake
engine=io.github.Jimbambuli.ApkStarter
work=$(mktemp -d)
mkdir -p screens
failed=0

# A window the size of an app; the desktop's helpers only have tiny ones.
has_window() {
    xwininfo -root -tree | grep -qE '^ +0x[0-9a-f]+ ".* [0-9]{3,4}x[0-9]{3,4}\+'
}

# try NAME FILE: opens the file, and waits for the app's window
try() {
    local name=$1 file=$2 start=$EPOCHREALTIME shown="NO WINDOW" opener
    $teacake --json open "$file" >"$work/answer" 2>/dev/null &
    opener=$!
    for _ in $(seq 240); do
        if has_window; then
            shown="window after $(echo "$EPOCHREALTIME - $start" | bc) s"
            break
        fi
        sleep 0.25
    done
    wait "$opener" || shown="FAILED, $shown"
    # Time to draw more than a splash screen.
    sleep 4
    has_window || shown="NO WINDOW at the end, $shown"
    case $shown in window*) ;; *) failed=1 ;; esac
    echo "RESULT $name: $shown: $(jq -c '.error // (.data | {label, version_name, abis, installed})' "$work/answer")"
    # Small enough for the log, where it can be read without a download.
    import -window root "screens/$name.png"
    echo "SCREEN $name $(convert "screens/$name.png" -resize 480x -quality 50 jpg:- | base64 -w 0)"
    flatpak kill "$engine" || true
    sleep 1
}

# fdroid PACKAGE ABI [only]: downloads the newest version with code for the
# ABI, or with code for nothing else
fdroid() {
    local code file
    for code in $(curl -fsS "https://f-droid.org/api/v1/packages/$1" | jq '.packages[].versionCode' | head -n 8); do
        file=$work/$1_$code.apk
        curl -fsSL -o "$file" "https://f-droid.org/repo/$1_$code.apk" || continue
        if $teacake --json info "$file" | jq -e --arg abi "$2" --arg only "${3:-}" \
            '.data.abis | if $only == "" then length == 0 or index($abi) else . == [$abi] end' >/dev/null; then
            echo "$file"
            return
        fi
        rm "$file"
    done
    echo "no $1 for $2" >&2
    return 1
}

$teacake setup apk-starter --official
$teacake --json engines | tee /dev/stderr |
    jq -e '.data[] | select(.id == "apk-starter") | .installed and (.fixes | not) and .version and .build'
try hello tests/fixtures/hello.apk
try hello-bundle tests/fixtures/hello.apks
try hello-again tests/fixtures/hello.apks
$teacake --json list | jq -e '.data[] | select(.package == "org.example.hello")'
# An update from someone else gets no access to the app's data.
{ $teacake --json open tests/fixtures/other-signer.apk || true; } | tee /dev/stderr | jq -e '.error.code == "other_signer"'
$teacake --json uninstall org.example.hello
if $teacake --json list | grep org.example.hello; then exit 1; fi

case $(uname -m) in x86_64) own=x86_64 ;; aarch64) own=arm64-v8a ;; esac
for app in org.billthefarmer.editor org.wikipedia org.videolan.vlc is.xyz.mpv \
    com.shatteredpixel.shatteredpixeldungeon; do
    if file=$(fdroid "$app" "$own"); then try "$app" "$file"; else failed=1; fi
done
# Code for 64-bit ARM only: on x86-64 this runs through the translator.
if [ "$own" = x86_64 ]; then
    $teacake --json uninstall org.videolan.vlc
    if file=$(fdroid org.videolan.vlc arm64-v8a only); then try vlc-arm-only "$file"; else failed=1; fi
fi
exit $failed
