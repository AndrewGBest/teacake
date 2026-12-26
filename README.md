# Teacake

Double-click an Android app on Linux and use it, the way Proton does it for
Windows programs. No Android home screen to go through, no setup for each app.

Teacake is a small launcher. The apps run in an *engine*, a separate project
that Teacake finds, drives and can install:

| Engine | What it is | Good for |
|---|---|---|
| [Droidloom](https://github.com/denialwm/droidloom) | Real Android in Linux namespaces, no virtual machine | Most apps and games. Needs an administrator once, and Wayland |
| [APK Starter](https://github.com/Jimbambuli/apk-starter) | A Flatpak around Android Translation Layer, no Android system | A light start without an administrator |

Teacake uses Droidloom when it is installed and APK Starter otherwise. If an
app cannot be installed in one engine, or closes as it starts there, Teacake
moves it to the other. You can also choose for each app.

> **Status: early, not ready for everyday use.** See
> [what works and what does not](#what-works-and-what-does-not).

## What it does

- Opens `.apk` files, and the bundles `.apks`, `.xapk` and `.apkm`: it picks
  the parts for your processor and puts extra game data in place.
- Installs a file the first time you open it. After that a double-click only
  starts the app, and a newer file updates it.
- Starts Droidloom when an app needs it.
- Puts each app into the desktop's menu, without asking.
- Checks each app's signature before it installs it, as Android does. It refuses
  apps that were changed after their maker signed them, and updates that come
  from someone else than the installed app.
- Says in plain words why an app cannot run, such as code for 32-bit
  processors only.

## Install

Teacake is an early version. Take the file for your system from the
[releases](https://github.com/AndrewGBest/teacake/releases), or make them
yourself with `packaging/build.sh`:

- Debian, Ubuntu, Mint: `sudo apt install ./teacake_*_amd64.deb`
- Fedora, openSUSE: `sudo dnf install ./teacake-*.x86_64.rpm`
- Arch: `sudo pacman -U teacake-*-x86_64.pkg.tar.zst`
- Anything else, also without an administrator: unpack the `.tar.gz` and run
  `./install.sh`

ARM computers take the `arm64` or `aarch64` files. Then run this once, so that
a double-click on an app opens it with Teacake (`install.sh` does it for you):

    teacake register

On the first double-click without an engine, Teacake offers to install APK
Starter. It takes the build with [Teacake's fixes](engine/README.md) that belongs
to your version, and checks it. After an update of Teacake, run `teacake setup` to
get the new one; `teacake engines` tells whether you have it. For Droidloom, run
`teacake setup droidloom` in a terminal.

Each release has the checksums of its files in `SHA256SUMS`. To check what you
downloaded: `sha256sum --check --ignore-missing SHA256SUMS`

## Commands

    teacake app.apk                           install if needed, then start
    teacake launch org.videolan.vlc           start an installed app
    teacake list                              apps in every engine
    teacake info app.apk                      what is in a file
    teacake uninstall org.videolan.vlc        remove an app and its data
    teacake engines                           which engines are here
    teacake use droidloom                     one engine for all apps
    teacake use apk-starter --app org.videolan.vlc

Other programs can use all of these with `--json`; see
[docs/INTERFACE.md](docs/INTERFACE.md).

## What works and what does not

Tested on GitHub's x86-64 and 64-bit ARM machines, with software graphics and
an X11 display, as of December 2026:

| | |
|---|---|
| 142 apps in APK Starter with Teacake's fixes | Each is installed, opened and used by a script that taps, types and looks at the screen. 141 pass on x86-64 and 138 of 139 on ARM. [APPS.md](APPS.md) has the list and why the other one fails |
| Apps with code for 64-bit ARM only, on x86-64 | Work through APK Starter's translator, for example the game osu! |
| A double-click in Thunar (Xfce), Nautilus (GNOME) and Dolphin (KDE) | Opens the test app |
| Speed on a machine with 4 processor cores and no graphics card: Fossify Calendar, AntennaPod and Tasks | A new app shows its first picture after 2 to 3 seconds (the published APK Starter 0.9.6: 12 to 15), later starts take 0.8 to 0.9 seconds (1.3 to 1.7). Games with large files of their own take longer |
| The same with only 1 core: Fossify Calendar and Tasks | 7 to 8 seconds the first time (30 to 36), later 1.3 to 1.5 (2 to 5) |
| Memory of these apps | 256 to 294 MB (351 to 390) |
| NVIDIA graphics (an RTX 2080 Ti on Ubuntu 26.04, GNOME and Wayland), with NVIDIA's own driver 595 | A race in SuperTuxKart, osu!, RetroArch, VLC and the browser Cromite work. Teacake fetches the driver's Flatpak part by itself |
| Webcam and location in APK Starter with Teacake's fixes, on GNOME 50 | The desktop asks for permission the first time. Two QR code scanners and a camera app work with a (simulated) webcam, which is both the back and the front camera; two location apps show the desktop's position |
| Droidloom on the same NVIDIA computer | A script opened the 81 apps of a list much like the one in APPS.md: 80 show their first screen, each in its own window. The last one, the emulator Dolphin, needs USB support that Droidloom lacks; Teacake opens it in APK Starter instead. A new app opens after 2 to 19 seconds, or 10 seconds for a small one when Android is not running yet |
| Well-known apps from their makers' sites, in Droidloom there | Telegram, Signal, WhatsApp, Brave, Proton Pass, Proton VPN, Kodi (ARM only), Steam Link, Delta Chat, the Unity game Daggerfall (ARM only) and the Godot editor open. None was signed in to an account |
| Installing the engines through Teacake | Works for both |

Not tested with the real thing yet:

- **Droidloom on ARM**, and long use of apps in it.
- **AMD graphics**, with either engine.
- **Demanding 3D games.**

Known not to work:

- Apps with 32-bit code only, in either engine.

## Limits

- Neither engine has Google's services at first, and apps that insist on them
  may not work. Droidloom has them as an extra package, `droidloom-gapps`, which
  is not tested with Teacake yet.
- Droidloom needs a Wayland session, and its ARM packages are for Arch Linux
  ARM only.
- After its first start, Droidloom starts Android at every login. To have it
  start only when an app needs it: `systemctl --user disable droidloom.service`
- GNOME takes a few seconds to notice a new app, so the first window of an app
  in Droidloom can show another app's icon until you open it again.
- In APK Starter, apps that lock themselves ask for one PIN, which you choose the
  first time. It keeps others at your computer out of the app; it does not
  encrypt the app's files.
- In APK Starter, alarms and reminders of an app also come when its window is
  closed: a small process (about 9 MB) waits for them. While an alarm is set,
  your desktop also starts that process when you log in (seen in its settings,
  where you can turn it off). Desktops without that service, such as plain
  window managers, start it once you have opened the app again.
- In APK Starter, apps find printers, players and other devices in your network by
  themselves. A firewall that blocks multicast DNS (UDP port 5353) hides them.
- Teacake checks who signed an app, but not whether it has bad intentions. The next section says what
  they can and cannot reach.

## Security and privacy

Teacake itself sends nothing and collects nothing. It goes online only to
install an engine, and for the NVIDIA driver's Flatpak part when that is missing.

In APK Starter with Teacake's fixes, on Linux 5.19 or newer, every app has an
area of its own that the Linux kernel guards (Landlock and seccomp):

- It cannot read the data of other apps, or your home folder.
- Your files are closed to it until you allow them. An app that wants them asks,
  as on Android, and APK Starter shows the question, so the app cannot answer it
  itself. After a yes it can read Pictures, Videos, Music and Documents and use
  Downloads. Without it, it has a folder of its own in Downloads. What an app
  saves in Music, Pictures, Movies or Documents goes to that folder too, so apps
  never change your files there.
- An app that asks for the calendar or the contacts gets a calendar and a contact
  list of its own, empty at first. It sees neither those of your desktop nor
  those of other apps, and other apps do not see what it saves there. When it
  adds an event or a contact through Android's own form, your desktop's calendar
  or address book opens with it and asks you whether to take it in.
- It is offline unless its manifest asks for the internet.
- It cannot start programs outside of its area. The desktop offers that to
  Flatpak apps; APK Starter keeps it from the Android apps by looking at every
  connection that they make (from Linux 7.1 on, the kernel does that itself).
- It cannot record sound until you allow it. An app that wants the microphone
  asks, and APK Starter shows the question, as for your files. Apps reach the
  desktop's sound server only through APK Starter, which refuses to record
  without your yes. What other programs play, and their names, stay hidden.
- For the webcam and the location the desktop asks you first.

What this does not do yet:

- Bluetooth, notifications and, on computers with a modem, text messages are
  granted when the manifest names them. You can switch them off for each app in
  APK Starter's window.
- On X11, any program can watch the keyboard. Wayland does not have this fault.

Droidloom runs a real Android system with Android's own rules for apps.

## When an app does not work

Start it from a terminal with `TEACAKE_LOG=log.txt teacake open app.apk`; the
file then holds what the engine and the app said. Please add it to the
[issue](https://github.com/AndrewGBest/teacake/issues).

## Build

    cargo build --release
    cargo test

`packaging/build.sh` makes the packages for x86-64 and 64-bit ARM.

## Licence

GPL-3.0-or-later. Android is a trademark of Google LLC. Teacake is not
affiliated with Google or with the engines' authors.
