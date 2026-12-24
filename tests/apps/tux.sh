#!/bin/bash
# An experiment: which input Tux Paint gets
flatpak override --user --env=SDL_EVENT_LOGGING=2 --env=APK_STARTER_CONFINE=0 io.github.Jimbambuli.ApkStarter
python3 - <<'P'
import sys; sys.path.insert(0,'tests/apps')
import urllib.request, json
P
python3 -B tests/apps/use.py --look --shots /tmp "Tux Paint" | cut -c1-300
A=$(find ~ /tmp . -name "org.tuxpaint*.apk" 2>/dev/null | head -1); echo "apk $A"
TEACAKE_LOG=/tmp/e.log target/debug/teacake open "$A"
shot(){ import -window root -resize 640x -quality 60 /tmp/s.jpg; echo "SCREEN $1 $(base64 -w0 /tmp/s.jpg)"; echo "== $1"; tail -n +$((N+1)) /tmp/e.log | tr -cd "\11\12\40-\176" | grep -av "^$" | cut -c1-200 | tail -${2:-60}; N=$(wc -l < /tmp/e.log); }
N=0; sleep 100; shot start 15
W=$(xdotool search --onlyvisible --name "Tux" | tail -1); eval "$(xdotool getwindowgeometry --shell $W)"; echo $X $Y $WIDTH $HEIGHT
at(){ echo $((X+WIDTH*$1/100)) $((Y+HEIGHT*$2/100)); }
xdotool mousemove $(at 30 30) mousedown 1; for i in $(seq 30 60); do xdotool mousemove $(at $i $((i+5))) sleep 0.02; done; xdotool mouseup 1; sleep 3; shot drag 80
xdotool mousemove $(at 6 27) sleep 0.2 click 1; sleep 3; shot lines
xdotool mousemove $(at 30 30) sleep 0.5 mousedown 1 sleep 0.5; for i in $(seq 30 60); do xdotool mousemove $(at $i $((i+5))) sleep 0.1; done; xdotool sleep 0.5 mouseup 1; sleep 3; shot slowdrag 80
xdotool mousemove $(at 6 20) sleep 0.2 click 1; sleep 2;  xdotool mousemove $(at 30 60) sleep 0.5 mousedown 1 sleep 0.5; for i in $(seq 30 60); do xdotool mousemove $(at $i 50) sleep 0.1; done; xdotool sleep 0.5 mouseup 1; sleep 3; shot paintagain 80
sudo apt-get install -y gdb >/dev/null 2>&1
P=$(pgrep -f "^android-translation" | head -1); cat /proc/$P/stat | cut -d' ' -f14,15; for t in /proc/$P/task/*; do echo "$(cat $t/comm) $(cut -d' ' -f3,14,15 $t/stat | tail -c 40) $(cat $t/wchan 2>/dev/null)"; done

for i in 1 2 3; do sudo gdb -p $P -batch -ex "set pagination off" -ex "set auto-solib-add off" -ex "info threads" 2>/dev/null | grep -a SDLThread
T=$(grep -l SDLThread /proc/$P/task/*/comm | cut -d/ -f5 | head -1)
sudo gdb -p $T -batch -ex "set sysroot /proc/$P/root" -ex "bt 25" -ex "info registers pc lr sp" 2>&1 | grep -a "^#\|^pc\|^lr" | cut -c1-200; sleep 1; done
grep -a "libSDL2\|libtuxpaint\|libmain" /proc/$P/maps | head -12
