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

# try NAME FILE: opens the file, and looks whether the app has a window
try() {
    local name=$1 file=$2 answer start=$EPOCHREALTIME
    if ! answer=$($teacake --json open "$file" 2>/dev/null); then
        echo "RESULT $name: FAILED $answer"
        failed=1
        return
    fi
    local seconds
    seconds=$(echo "$EPOCHREALTIME - $start" | bc)
    sleep 8
    import -window root "screens/$name.png"
    xwininfo -root -tree | grep -E '^ +0x[0-9a-f]+ "' >"screens/$name.txt" || true
    local shown=window
    if ! grep -qE ' [3-9][0-9]{2}x[0-9]{3}' "screens/$name.txt"; then
        shown="NO WINDOW"
        failed=1
    fi
    echo "RESULT $name: $shown, open took $seconds s: $(jq -c '.data | {label, version_name, abis, installed}' <<<"$answer")"
    # Small enough for the log, where it can be read without a download.
    echo "SCREEN $name $(convert "screens/$name.png" -resize 480x -quality 50 jpg:- | base64 -w 0)"
    flatpak kill "$engine" || true
    sleep 1
}

# fdroid PACKAGE ABI: downloads the newest version with code for the ABI
fdroid() {
    local code file
    for code in $(curl -fsS "https://f-droid.org/api/v1/packages/$1" | jq '.packages[].versionCode' | head -n 8); do
        file=$work/$1_$code.apk
        curl -fsSL -o "$file" "https://f-droid.org/repo/$1_$code.apk" || continue
        if $teacake --json info "$file" | jq -e --arg abi "$2" '.data.abis | length == 0 or index($abi)' >/dev/null; then
            echo "$file"
            return
        fi
        rm "$file"
    done
    echo "no $1 for $2" >&2
    return 1
}

$teacake setup apk-starter
try hello tests/fixtures/hello.apk
try hello-bundle tests/fixtures/hello.apks
try hello-again tests/fixtures/hello.apks
$teacake --json list | jq -e '.data[] | select(.package == "org.example.hello")'
$teacake --json uninstall org.example.hello
if $teacake --json list | grep org.example.hello; then exit 1; fi

case $(uname -m) in x86_64) own=x86_64 ;; aarch64) own=arm64-v8a ;; esac
for app in org.billthefarmer.editor org.wikipedia org.videolan.vlc; do
    if file=$(fdroid "$app" "$own"); then try "$app" "$file"; else failed=1; fi
done
# On x86-64 this one runs through the translator.
if file=$(fdroid is.xyz.mpv arm64-v8a); then try is.xyz.mpv "$file"; else failed=1; fi
exit $failed
