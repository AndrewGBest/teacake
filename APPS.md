# Apps

These apps are tested by using them: the test opens the file with Teacake, then
taps, types and reads the screen as a person would, on real x86-64 and 64-bit
ARM machines. The steps are in [tests/apps/apps.toml](tests/apps/apps.toml). An
app that fails stays in the list.

"Works" means that these steps worked, not that every part of the app does. The
machines have no graphics card, so this says nothing about graphics drivers.

Working now: 65 of 78 on x86 and 64 of 78 on ARM.

## Tools

| App | Version | x86 | ARM |
|---|---|---|---|
| Aegis | 3.4.3 | works | works |
| Amaze | 3.11.5 | works | works |
| App Manager | 4.1.1 | works | works |
| Aurora Store | 4.8.6 | **fails**: no “Next” to tap | **fails**: no “Next” to tap |
| Breezy Weather | 6.2.3_freenet | works | works |
| ConnectBot | 1.12.1-oss | works | works |
| Fossify Calculator | 1.4.0 | works | works |
| Fossify Calendar | 1.12.2 | works | works |
| Fossify Notes | 1.7.0 | works | works |
| GitNex | 15.1.0 | works | works |
| Home Assistant (with Google services) |  | not tested | not tested |
| Joplin | 3.7.14 | **fails**: “note-taking/Joplin is a free” did not appear | **fails**: “note-taking/Joplin is a free” did not appear |
| KDE Connect | 1.37.6 | works | works |
| KeePassDX | 4.6.2 | works | works |
| LocalSend | 1.19.1 | works | works |
| Loop Habits | 2.3.2 | works | works |
| Markor | 2026.10.0 | works | works |
| Material Files | 1.7.5 | works | works |
| Nextcloud | 35.1.1 | works | works |
| Obtainium | 1.7.4 | works | works |
| Tasks | 15.14.2 | **fails**: “Buy milk” did not appear | **fails**: “Buy milk” did not appear |
| Termux | 0.119.0-beta.3 | works | works |

## Communication

| App | Version | x86 | ARM |
|---|---|---|---|
| Conversations | 2.21.5+free | **fails**: no “I already have an account” to tap | **fails**: no “I already have an account” to tap |
| Element | 1.6.62 | works | works |
| FluffyChat | 2.11.6 | works | works |
| Forkgram | 13.4.7.0 | works | works |
| K-9 Mail | 26.1 | works | works |
| Mastodon | 2.13.8 | **fails**: no “Learn more” to tap | **fails**: no “Learn more” to tap |
| SimpleX | 7.1.10 | works | works |
| Telegram X | 0.28.11.1800 | works | works |
| Tusky | 33.1 | works | works |

## Reading

| App | Version | x86 | ARM |
|---|---|---|---|
| Feeder | 2.26.0 | works | **fails**: “Feeder News/Search/URL” did not appear |
| KOReader | v2026.07.1 | works | works |
| Librera | 10.3.0-fdroid | works | works |
| Wikipedia | r/50625-r-2026-12-14 | **fails**: no “Alan Turing” to tap | **fails**: no “Alan Turing” to tap |

## Learning

| App | Version | x86 | ARM |
|---|---|---|---|
| AnkiDroid | 2.25.3 | works | works |

## Media

| App | Version | x86 | ARM |
|---|---|---|---|
| AntennaPod | 3.13.0 | works | works |
| Auxio | 4.1.5 | works | works |
| Fossify Gallery | 1.14.3 | works | works |
| Jellyfin | 2.7.3 | works | works |
| LibreTube | 32.1 | **fails**: “music” did not appear | **fails**: “music” did not appear |
| NewPipe | 0.29.3 | works | works |
| Open Camera | 1.57 | works | works |
| Phonograph Plus | 1.12.1 | works | works |
| VLC | 3.7.2 | works | works |

## Drawing and notes

| App | Version | x86 | ARM |
|---|---|---|---|
| Krita | 5.1.5 | works | works |
| Saber | 1.37.1 | works | works |
| Tux Paint | 0.9.35 | works | **fails**: nothing happened after a click at drag 30 30 60 70 |

## Maps

| App | Version | x86 | ARM |
|---|---|---|---|
| Organic Maps | 2026.12.02-5-FDroid | works | works |
| OsmAnd | 5.5.4 | works | works |
| Vespucci | 22.2.1.0 | works | works |

## Browsers

| App | Version | x86 | ARM |
|---|---|---|---|
| Cromite |  | not tested | not tested |
| DuckDuckGo | 5.307.0 | works | works |
| Fennec | 162.0.0 | works | works |

## Apps that expect Google services

| App | Version | x86 | ARM |
|---|---|---|---|
| Bitwarden | 2026.12.0 | works | works |
| Home Assistant | 2026.12.3-full | works | works |
| Immich | 4.0.1 | works | works |

## Games

| App | Version | x86 | ARM |
|---|---|---|---|
| 2048 | 1.4.2 | works | works |
| Antimine | 17.6.3 F | works | works |
| Baby Dots | 1.10.0 | works | works |
| Chess | v2.7.0 | works | works |
| Dolphin | 2603a | **fails**: no “Add Games/Add” to tap | **fails**: no “No” to tap |
| DroidFish | 1.90 | works | works |
| Freedoom | 0.4.3 | works | works |
| Godot Dice Roller | 1.5.3 | works | works |
| Lexica | 3.13.1 | **fails**: no “New Game” to tap | **fails**: no “New Game” to tap |
| Lichess | 0.32.4 | **fails**: “Sign in” did not appear | **fails**: “Sign in” did not appear |
| Luanti | 5.18.1 | works | works |
| Mindustry | 8-fdroid-160.8 | works | works |
| Moonlight | 12.2 | **fails**: “IP address/Add PC” did not appear | **fails**: “IP address/Add PC” did not appear |
| Open Surge | 6.1.3.0-fdroid | works | works |
| osu! |  | not tested | not tested |
| Pixel Wheels | 1.0.1 | works | works |
| PPSSPP | v2.0 | works | works |
| Puzzles | 2025-09-12-1919-23762278-fdroid | works | works |
| PySolFC | 3.7.0 | works | works |
| RetroArch | 1.22.2 | **fails**: no “Information” to tap | works |
| Shattered Pixel Dungeon | 4.0.4 | **fails**: no window | **fails**: no window |
| SuperTuxKart | 1.4 | works | works |
| Unciv | 5.0.8 | works | works |
| Wesnoth | 1.19.29 | works | works |
