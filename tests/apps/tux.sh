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

T=$(grep -l SDLThread /proc/$P/task/*/comm | cut -d/ -f5 | head -1)
cat > /tmp/fp.py <<'G'
import gdb
gdb.execute("set pagination off")
t=[t for t in gdb.selected_inferior().threads() if t.name and "SDLThread" in t.name][0]; t.switch()
f=gdb.newest_frame()
v=lambda r: int(gdb.parse_and_eval("$"+r)) & (2**64-1)
mask=(1<<48)-1
print("CHAIN", hex(v("pc")), hex(v("x30")&mask), end=" ")
x=v("x29")
for i in range(40):
    try:
        m=bytes(gdb.selected_inferior().read_memory(x,16))
    except Exception: break
    x=int.from_bytes(m[:8],"little"); r=int.from_bytes(m[8:],"little")&mask
    print(hex(r), end=" ")
    if not x: break
print()
G

B=0x$(grep -a "libtuxpaint.so" /proc/$P/maps | head -1 | cut -d- -f1); S=0x$(grep -a "libSDL2.so" /proc/$P/maps | head -1 | cut -d- -f1)
tool(){ sudo gdb -p $P -batch -ex "printf \"TOOL %d\n\", *(int*)($B+0x95a00)" 2>/dev/null | grep -a TOOL; }
echo "before"; tool
xdotool mousemove $(at 6 27) sleep 0.2 click 1; sleep 2; echo "after a click at Lines"; tool; shot lines2 5
xdotool mousemove $(at 6 41) sleep 0.2 click 1; sleep 2; echo "after a click at Fill"; tool; shot fill 5
cat > /tmp/bp.gdb <<G
set pagination off
set breakpoint pending off
handle all nostop noprint pass
break *($S+0xd7590)
commands
silent
echo HIT-PRESENT\n
continue
end
break *($S+0xd15f4)
commands
silent
echo HIT-UPDATE\n
continue
end
continue
G
(sleep 5; xdotool mousemove $(at 6 20) sleep 0.2 click 1 sleep 1 mousemove $(at 30 30) mousedown 1; for i in $(seq 30 60); do xdotool mousemove $(at $i $((i+5))) sleep 0.05; done; xdotool mouseup 1) &
sudo timeout -s INT 15 gdb -p $P -batch -x /tmp/bp.gdb 2>&1 | tail -400 | sort | uniq -c | sort -rn | cut -c1-150 | head -20
W2=$(xdotool search --onlyvisible --name "Tux" | tail -1); xdotool windowsize $W2 1000 700; sleep 4; shot resized 10
grep -a "r-xp" /proc/$P/maps | cut -c1-240 | sed 's/ .* / /'
echo ENDMAPS
