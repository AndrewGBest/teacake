#!/bin/bash
# Installs Teacake for the current user, double-clicks the test app in the file
# managers of Xfce, GNOME and KDE and waits for the app's window. Needs an X
# display, a D-Bus session and an engine. Leaves screenshots in screens/.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
mkdir -p screens "$work/apps" "$work/package"
cp target/debug/teacake data/teacake.* packaging/install.sh "$work/package"
cp tests/fixtures/hello.apk "$work/apps/Hello.apk"
"$work/package/install.sh"
openbox &
sleep 1
failed=0

# The ids of windows the size of an app
windows() {
    xwininfo -root -tree | grep -E '^ +0x[0-9a-f]+ ".* [0-9]{3,4}x[0-9]{3,4}\+' | awk '{print $1}' | sort
}

for manager in thunar nautilus dolphin; do
    "$manager" "$work/apps" >"$work/$manager.log" 2>&1 &
    id=
    for _ in $(seq 120); do
        id=$(xdotool search --onlyvisible --name '^apps' | tail -n 1 || true)
        [ -z "$id" ] || break
        sleep 0.5
    done
    if [ -z "$id" ]; then
        echo "RESULT $manager: DID NOT START"
        tail -n 5 "$work/$manager.log"
        failed=1
        continue
    fi
    xdotool windowsize "$id" 900 600 windowmove "$id" 10 30
    sleep 5
    # The file is all there is to the right of the sidebar.
    case $manager in dolphin) left=290 ;; *) left=200 ;; esac
    import -window root "$work/screen.png"
    read -r x y < <(convert "$work/screen.png" -crop "560x380+$left+140" +repage \
        -fuzz 5% -format '%@' info: | sed 's/[x+]/ /g' | awk -v left=$left '{print left + $3 + int($1 / 2), 140 + $4 + int($2 / 2)}')
    before=$(windows)
    start=$EPOCHREALTIME
    xdotool mousemove "$x" "$y" click --repeat 2 --delay 100 1
    shown="NO WINDOW"
    for _ in $(seq 240); do
        if [ -n "$(comm -13 <(echo "$before") <(windows))" ]; then
            shown="window after $(echo "$EPOCHREALTIME - $start" | bc) s"
            break
        fi
        sleep 0.25
    done
    sleep 4
    [ "$shown" != "NO WINDOW" ] || failed=1
    echo "RESULT double-click in $manager at $x,$y: $shown"
    import -window root "screens/$manager.png"
    echo "SCREEN $manager $(convert "screens/$manager.png" -resize 640x -quality 60 jpg:- | base64 -w 0)"
    flatpak kill io.github.Jimbambuli.ApkStarter 2>/dev/null || true
    pkill -x "$manager" || true
    sleep 2
done
exit $failed
