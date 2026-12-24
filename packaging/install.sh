#!/bin/sh
# Installs Teacake from this folder for the current user, without an
# administrator. "install.sh --remove" takes it away again.
set -eu
cd "$(dirname "$0")"
data=${XDG_DATA_HOME:-$HOME/.local/share}
bin=$HOME/.local/bin

if [ "${1:-}" = --remove ]; then
    rm -f "$bin/teacake" "$data/applications/teacake.desktop" \
        "$data/mime/packages/teacake.xml" "$data/icons/hicolor/scalable/apps/teacake.svg"
else
    install -D -m 755 teacake "$bin/teacake"
    install -D -m 644 teacake.xml "$data/mime/packages/teacake.xml"
    install -D -m 644 teacake.svg "$data/icons/hicolor/scalable/apps/teacake.svg"
    mkdir -p "$data/applications"
    # The desktop's PATH may lack ~/.local/bin, so the entry names the file.
    sed "s|^Exec=teacake|Exec=\"$bin/teacake\"|; s|^TryExec=teacake|TryExec=$bin/teacake|" \
        teacake.desktop >"$data/applications/teacake.desktop"
fi
for update in "update-mime-database $data/mime" "update-desktop-database $data/applications"; do
    if command -v "${update%% *}" >/dev/null; then "${update%% *}" "${update#* }"; fi
done
if [ "${1:-}" != --remove ]; then
    "$bin/teacake" register
fi
