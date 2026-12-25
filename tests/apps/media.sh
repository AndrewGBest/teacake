#!/bin/sh
# Puts a clip, a song and a picture where apps look for them.
set -eu
mkdir -p ~/Videos ~/Music ~/Pictures ~/Downloads ~/Documents
if command -v xdg-user-dirs-update >/dev/null; then xdg-user-dirs-update; fi
ffmpeg -v error -y -f lavfi -i testsrc=size=640x360:rate=25 -f lavfi -i sine=440 -t 90 \
    -c:v libx264 -pix_fmt yuv420p -c:a aac ~/Videos/testclip.mp4
ffmpeg -v error -y -f lavfi -i sine=440 -t 60 -metadata title=testsong ~/Music/testsong.mp3
ffmpeg -v error -y -f lavfi -i testsrc=size=1280x720 -frames:v 1 ~/Pictures/testpicture.png
# a gallery puts the folder with the newest file first: always the picture's
touch -d "1 minute ago" ~/Videos/testclip.mp4
