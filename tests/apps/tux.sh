#!/bin/bash
# An experiment: which input Tux Paint gets
flatpak override --user --env=MESA_DEBUG=1 --env=EGL_LOG_LEVEL=debug --env=APK_STARTER_CONFINE=0 io.github.Jimbambuli.ApkStarter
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

cat > /tmp/fr.py <<'G'
import gdb
gdb.execute("set pagination off"); gdb.execute("set breakpoint pending off"); gdb.execute("handle all nostop noprint pass")
W,H=1100,740
F="((%s)%s)"
class B(gdb.Breakpoint):
    n=0
    def stop(self):
        B.n+=1; print("SWAP",B.n,gdb.selected_thread().name); return B.n in (3,8)
b=B("bionic_eglSwapBuffers")
class C(gdb.Breakpoint):
    n=0
    def stop(self):
        C.n+=1; print(self.location, C.n, gdb.selected_thread().name); return False
for f in ("glEGLImageTargetTexture2DOES","gdk_gl_texture_builder_build","surface_view_widget_set_texture","glTexSubImage2D","glDrawArrays"):
    try: C(f)
    except Exception as e: print("no",f,e)
def ev(x):
    try: r=gdb.parse_and_eval(x); print(x[:90],"=",r); return r
    except Exception as e: print(x[:90],"!!",e)
for shot in (1,2):
    gdb.execute("continue")
    b.enabled=False
    ev("((unsigned(*)(void))glGetError)()")
    p=int(ev("((unsigned long(*)(unsigned long))malloc)(%d)"%(W*H*4)))
    ev("((void(*)(int,int,int,int,unsigned,unsigned,unsigned long))glReadPixels)(0,0,%d,%d,0x1908,0x1401,%d)"%(W,H,p))
    ev("((unsigned(*)(void))glGetError)()")
    open("/tmp/fr%d.rgba"%shot,"wb").write(bytes(gdb.selected_inferior().read_memory(p,W*H*4)))
    b.enabled=True
gdb.execute("detach")
G
(sleep 20; for k in 1 2 3; do xdotool mousemove $(at 6 $((13+k*14))) sleep 0.3 click 1; sleep 3; done; xdotool mousemove $(at 6 20) sleep 0.2 click 1 sleep 1 mousemove $(at 30 30) mousedown 1; for i in $(seq 30 60); do xdotool mousemove $(at $i $((i+5))) sleep 0.05; done; xdotool mouseup 1) &
sudo timeout -s INT 80 gdb -p $P -iex "set auto-load off" -ex "set sysroot /proc/$P/root" -batch -x /tmp/fr.py 2>&1 | grep -av "^\[New\|warning\|^Reading" | cut -c1-200 | tail -90
for n in 1 2; do test -s /tmp/fr$n.rgba && { convert -size 1100x740 -depth 8 rgba:/tmp/fr$n.rgba -alpha off -flip -resize 640x -quality 60 /tmp/s.jpg; echo "SCREEN frame$n $(base64 -w0 /tmp/s.jpg)"; }; done
sleep 3; shot after 30
grep -a "Mesa\|MESA\|libEGL" /tmp/e.log | sort | uniq -c | sort -rn | head -20
grep -a "r-xp" /proc/$P/maps | cut -c1-240 | sed 's/ .* / /'
echo ENDMAPS
