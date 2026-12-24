# Using Teacake from another program

Run `teacake --json COMMAND ...`. It prints one JSON object on one line to
standard output, never asks anything, and shows nothing on the desktop.

    {"ok": true, "data": ...}
    {"ok": false, "error": {"code": "incompatible", "message": "..."}}

`message` is for people and can change. `code` and the exit status are fixed:

| Exit status | `code` | Meaning |
|---|---|---|
| 0 | | Done |
| 1 | `general` | Anything not below, such as a folder that cannot be written |
| 2 | | Wrong usage; plain text on standard error, no JSON |
| 3 | `bad_file` | The file is missing or not an Android app |
| 4 | `no_engine` | No engine is installed, or not the chosen one |
| 5 | `engine_start` | The engine did not start |
| 6 | `install` | The engine did not install the app |
| 7 | `incompatible` | The app cannot run on this computer, or parts are missing |
| 8 | `launch` | The app did not start |
| 9 | `not_installed` | No engine has the app |

New fields can appear in `data`. Existing ones stay.

## Commands

Engines are named `droidloom` and `apk-starter`.

**`open FILE [--engine ENGINE] [--no-launch]`** installs the app if this file
was not installed before, and starts it. It returns when the app has started,
not when it ends. The first start of an engine can take minutes.

    {"package": "org.videolan.vlc", "label": "VLC", "version_name": "3.7.2",
     "version_code": 13070200, "abis": ["x86_64"], "parts": 1,
     "has_game_data": false, "has_window": true, "engine": "droidloom", "installed": true}

`installed` is false when the app was there and only started. An app without a
window of its own (`has_window`), such as an add-on for another app, is only
installed.

**`info FILE`** has the same fields without `engine` and `installed`, and adds
`compatible`: whether this computer can run the app's code.

**`launch PACKAGE [LINK] [--engine ENGINE]`** and
**`uninstall PACKAGE [--engine ENGINE]`** return `package` and `engine`.

**`list`** returns `[{"package", "label", "engine"}]`. It starts Droidloom if
that is installed and stopped.

**`engines`** returns `[{"id", "label", "installed", "chosen"}]`.

**`setup ENGINE`** installs an engine and returns `engine`. Droidloom needs an
administrator, so its setup only works in a terminal.

**`use ENGINE|auto [--app PACKAGE]`** sets the engine for one app or all.
