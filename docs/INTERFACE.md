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
| 10 | `bad_signature` | The file is not signed, or was changed after that |
| 11 | `other_signer` | The app is installed from another signer. Only removing it, with its data, makes room for this file |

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

Before it installs a file, it checks the signature as Android does, over all of
the file. It refuses a file without a valid one, and an update that is not
signed by the signer of the installed app. No option turns this off.

**`info FILE`** has the same fields without `engine` and `installed`, and adds
`compatible`: whether this computer can run the app's code, and `signature`:

    {"valid": true, "scheme": "v3", "signers": ["dec73429ce25..."]}
    {"valid": false, "reason": "..."}

`signers` are the SHA-256 checksums of the signers' certificates, as F-Droid's
index has them. A valid signature says that nobody changed the file since that
signer made it, not who that is: compare it with one that you know. For apps
that changed their key, it is the first one. `info` reads the whole file for
this, which takes seconds for one of gigabytes.

**`launch PACKAGE [LINK] [--engine ENGINE]`** and
**`uninstall PACKAGE [--keep-data] [--engine ENGINE]`** return `package` and
`engine`. With `--keep-data`, what the app saved stays for when it is installed
again, by the same signer only. A later `uninstall` without it removes that too.

An app that was installed in APK Starter with Teacake's fixes never starts in one
without them: `open`, `launch` and its menu entry then fail with `no_engine`.

**`list`** returns `[{"package", "label", "engine"}]`. It starts Droidloom if
that is installed and stopped.

**`engines`** returns `[{"id", "label", "installed", "chosen", "version",
"build", "fixes", "matches"}]`. The last four are null when they are not known:

- `version`: the engine's own version, such as `0.9.6`
- `build`: the exact build, for APK Starter as a Flatpak: its commit there
- `fixes`: whether it is APK Starter with Teacake's fixes. Only that one keeps
  apps apart from each other and from your files. Always null for Droidloom
- `matches`: whether it is the build that belongs to this version of Teacake.
  When it is false, run `setup`. Null for Droidloom and when Teacake was not
  taken from a release

`open` uses the engine that is there and never renews it, so look at `matches`
after an update of Teacake.

**`setup ENGINE [--official]`** installs an engine and returns `engine`. For APK
Starter that is the build with Teacake's fixes that belongs to this version, also
in place of an older one. It does nothing when that is there. When it cannot be
downloaded, setup fails with `no_engine`; it takes the official APK Starter, which
has no fixes, only with `--official`. Droidloom needs an administrator, so its
setup only works in a terminal.

**`use ENGINE|auto [--app PACKAGE]`** sets the engine for one app or all.
