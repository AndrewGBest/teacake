//! Runs the program against stand-in engines: shell scripts on `PATH` that
//! answer like the real ones and write down how they were called.

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde_json::Value;
use tempfile::TempDir;

/// Answers as `droidloomctl --json` does. `$HOME/no-app` makes a launch fail
/// once; `$HOME/crash` makes a new app close at every start; `$HOME/refuse`
/// makes an installation fail with its text.
const DROIDLOOMCTL: &str = r#"#!/bin/sh
echo "droidloomctl $*" >>"$HOME/calls"
fail() { printf '{"ok":false,"state":"running","message":"%s"}\n' "$1"; echo "droidloomctl: $1" >&2; exit 1; }
case "$2" in
install) [ ! -f "$HOME/refuse" ] || fail "$(cat "$HOME/refuse")" ;;
launch)
    [ ! -f "$HOME/crash" ] || fail "IllegalStateException: Launch has no attached application task"
    if [ -f "$HOME/no-app" ]; then rm "$HOME/no-app"; fail "no such package"; fi ;;
applications)
    [ ! -f "$HOME/crash" ] || { echo '{"ok":true,"state":"running","message":"","applications":[]}'; exit; }
    echo '{"ok":true,"state":"running","message":"","applications":[{"name":"Hello","package":"org.example.hello","component":"org.example.hello/.Hello","icon_key":""}]}'
    exit ;;
esac
echo '{"ok":true,"state":"running","message":"done"}'
"#;

const ADB: &str = r#"#!/bin/sh
echo "adb $*" >>"$HOME/calls"
case "$*" in
*absent*) echo "Failure [DELETE_FAILED_INTERNAL_ERROR]"; exit 1 ;;
esac
echo Success
"#;

const APK_STARTER: &str = r#"#!/bin/sh
echo "apk-starter $*" >>"$HOME/calls"
[ "$1" != --list ] || printf 'org.example.hello\tHello\t1.2\n'
if [ "$1" = --install ] && [ -f "$HOME/no-menu" ]; then
    echo "apk-starter: Hello is installed without a menu entry: no portal" >&2; exit 1
fi
"#;

/// Flatpak with the engine branches named in `$HOME/branches`.
const FLATPAK: &str = r#"#!/bin/sh
echo "flatpak $*" >>"$HOME/calls"
case "$*" in
list*) [ ! -f "$HOME/branches" ] || while read -r branch; do
    printf 'io.github.Jimbambuli.ApkStarter\t%s\t0.9.6\n' "$branch"; done <"$HOME/branches" ;;
info*) echo 0123abcd ;;
*" --remove "*)
    app=$HOME/.var/app/io.github.Jimbambuli.ApkStarter/data/apps/org.example.hello.apk
    [ -f "$app" ] || { echo "not installed" >&2; exit 2; }
    rm "$app" ;;
esac
"#;

/// Downloads nothing.
const CURL: &str = r#"#!/bin/sh
echo "curl $*" >>"$HOME/calls"
echo "curl: (22) The requested URL returned error: 404" >&2
exit 22
"#;

struct Computer {
    folder: TempDir,
}

impl Computer {
    fn new(engines: &[(&str, &str)]) -> Self {
        let computer = Self {
            folder: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(computer.path("bin")).unwrap();
        for (name, script) in engines {
            let file = computer.path("bin").join(name);
            fs::write(&file, script).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // The scripts need a few tools, but no real engine may be found.
        for tool in ["sh", "cat", "rm"] {
            let real = ["/bin", "/usr/bin"].map(|dir| Path::new(dir).join(tool));
            let real = real.iter().find(|path| path.exists()).unwrap();
            std::os::unix::fs::symlink(real, computer.path("bin").join(tool)).unwrap();
        }
        computer
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_teacake"))
            .args(arguments)
            .env_clear()
            .env("HOME", self.folder.path())
            .env("PATH", self.path("bin"))
            .env("LANG", "de_DE.UTF-8")
            .output()
            .unwrap()
    }

    /// Runs with `--json`; the exit status and the answer.
    fn json(&self, arguments: &[&str]) -> (i32, Value) {
        let output = self.run(&[&["--json"], arguments].concat());
        let answer = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("not JSON: {output:?}"));
        (output.status.code().unwrap(), answer)
    }

    /// The engine calls since the last look.
    fn calls(&self) -> Vec<String> {
        let calls = fs::read_to_string(self.path("calls")).unwrap_or_default();
        let _ = fs::remove_file(self.path("calls"));
        calls.lines().map(str::to_owned).collect()
    }
}

fn droidloom() -> Computer {
    Computer::new(&[("droidloomctl", DROIDLOOMCTL), ("adb", ADB)])
}

fn fixture(name: &str) -> String {
    format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn reads_names_in_the_users_language() {
    let computer = Computer::new(&[]);
    for file in ["hello.apk", "compact.apk", "hello.apks", "hello.xapk"] {
        let (status, answer) = computer.json(&["info", &fixture(file)]);
        assert_eq!(status, 0, "{answer}");
        assert_eq!(answer["data"]["label"], "Grüß dich", "{file}");
        assert_eq!(answer["data"]["package"], "org.example.hello");
        assert_eq!(answer["data"]["version_name"], "1.2");
        assert_eq!(answer["data"]["version_code"], 7);
    }
}

#[test]
fn installs_once_then_only_starts() {
    let computer = droidloom();
    let file = fixture("hello.apk");
    let (status, answer) = computer.json(&["open", &file]);
    assert_eq!(
        (status, &answer["data"]["installed"]),
        (0, &Value::Bool(true)),
        "{answer}"
    );
    assert_eq!(answer["data"]["engine"], "droidloom");
    let launch = "droidloomctl --json launch -- org.example.hello";
    assert_eq!(
        computer.calls(),
        [
            format!("droidloomctl --json install -- {file}"),
            launch.into()
        ]
    );

    let (status, answer) = computer.json(&["open", &file]);
    assert_eq!(
        (status, &answer["data"]["installed"]),
        (0, &Value::Bool(false)),
        "{answer}"
    );
    assert_eq!(computer.calls(), [launch]);

    // Removed inside Android: opening the file brings it back.
    fs::write(computer.path("no-app"), "").unwrap();
    let (status, answer) = computer.json(&["open", &file]);
    assert_eq!(
        (status, &answer["data"]["installed"]),
        (0, &Value::Bool(true)),
        "{answer}"
    );
}

#[test]
fn a_changed_file_is_an_update() {
    let computer = droidloom();
    let file = computer.path("app.apk");
    let file = file.to_str().unwrap();
    fs::copy(fixture("hello.apk"), file).unwrap();
    computer.json(&["open", file]);
    computer.calls();
    fs::copy(fixture("compact.apk"), file).unwrap();
    let (_, answer) = computer.json(&["open", file]);
    assert_eq!(answer["data"]["installed"], true);
}

#[test]
fn installs_the_parts_for_this_processor() {
    let computer = droidloom();
    let (status, answer) = computer.json(&["open", &fixture("hello.apks")]);
    assert_eq!(status, 0, "{answer}");
    let calls = computer.calls();
    let install = calls
        .iter()
        .find(|call| call.contains("install-multiple -r"))
        .unwrap();
    // Base, this processor's code and French, but not the other processor's.
    assert_eq!(install.matches(".apk").count(), 3, "{install}");
    // The unpacked parts are gone.
    assert_eq!(
        fs::read_dir(computer.path(".cache/teacake"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn copies_game_data() {
    let computer = droidloom();
    let (status, answer) = computer.json(&["open", &fixture("hello.xapk")]);
    assert_eq!(status, 0, "{answer}");
    let target = "/sdcard/Android/obb/org.example.hello/main.7.org.example.hello.obb";
    let calls = computer.calls();
    assert!(
        calls
            .iter()
            .any(|c| c.contains(" push ") && c.ends_with(target)),
        "{calls:?}"
    );
}

#[test]
fn a_newer_installed_version_is_started() {
    let computer = droidloom();
    fs::write(computer.path("refuse"), "INSTALL_FAILED_VERSION_DOWNGRADE").unwrap();
    assert_eq!(computer.json(&["open", &fixture("hello.apk")]).0, 0);
    assert!(computer.calls().last().unwrap().contains("launch"));
}

#[test]
fn failures_have_their_own_codes() {
    let computer = droidloom();
    let check = |computer: &Computer, arguments: &[&str], status: i32, code: &str| {
        let answer = computer.json(arguments);
        assert_eq!(
            (answer.0, answer.1["error"]["code"].as_str()),
            (status, Some(code)),
            "{arguments:?}"
        );
    };
    check(&computer, &["open", "/nowhere.apk"], 3, "bad_file");
    check(&computer, &["open", &fixture("README.md")], 3, "bad_file");
    check(
        &computer,
        &["open", &fixture("config.fr.apk")],
        3,
        "bad_file",
    );
    check(
        &computer,
        &["open", &fixture("arm32.apk")],
        7,
        "incompatible",
    );
    check(&computer, &["launch", "not a package"], 1, "general");
    check(
        &computer,
        &["launch", "org.example.hello", "--", "-link:"],
        1,
        "general",
    );
    assert!(computer.calls().is_empty());
    fs::write(
        computer.path("refuse"),
        "INSTALL_FAILED_UPDATE_INCOMPATIBLE",
    )
    .unwrap();
    let update = ["open", &fixture("hello.apk")];
    check(&computer, &update, 11, "other_signer");
    fs::write(computer.path("refuse"), "INSTALL_FAILED_INTERNAL_ERROR").unwrap();
    check(&computer, &update, 6, "install");
    check(
        &Computer::new(&[]),
        &["open", &fixture("hello.apk")],
        4,
        "no_engine",
    );
}

#[test]
fn falls_back_to_the_other_engine_and_stays_there() {
    let computer = Computer::new(&[("droidloomctl", DROIDLOOMCTL), ("apk-starter", APK_STARTER)]);
    fs::write(computer.path("refuse"), "INSTALL_FAILED_OLDER_SDK").unwrap();
    let file = fixture("hello.apk");
    let (status, answer) = computer.json(&["open", &file]);
    assert_eq!(
        (status, &answer["data"]["engine"]),
        (0, &"apk-starter".into()),
        "{answer}"
    );
    computer.calls();
    fs::remove_file(computer.path("refuse")).unwrap();
    // The app's data is with APK Starter now.
    let (_, answer) = computer.json(&["launch", "org.example.hello"]);
    assert_eq!(answer["data"]["engine"], "apk-starter");
    // A choice moves it.
    assert_eq!(
        computer
            .json(&["use", "droidloom", "--app", "org.example.hello"])
            .0,
        0
    );
    let (_, answer) = computer.json(&["open", &file]);
    assert_eq!(answer["data"]["engine"], "droidloom");
}

#[test]
fn an_app_that_closes_at_once_moves_to_the_other_engine() {
    let both = Computer::new(&[
        ("droidloomctl", DROIDLOOMCTL),
        ("adb", ADB),
        ("apk-starter", APK_STARTER),
    ]);
    fs::write(both.path("crash"), "").unwrap();
    let file = fixture("hello.apk");
    let (status, answer) = both.json(&["open", &file]);
    assert_eq!(
        (status, &answer["data"]["engine"]),
        (0, &"apk-starter".into()),
        "{answer}"
    );
    let calls = both.calls();
    let removed = "adb -s device:droidloom uninstall org.example.hello".to_owned();
    assert!(calls.contains(&removed), "{calls:?}");

    let alone = droidloom();
    fs::write(alone.path("crash"), "").unwrap();
    let (status, answer) = alone.json(&["open", &file]);
    assert_eq!(status, 8, "{answer}");
    assert_eq!(
        answer["error"]["message"],
        "the app closed right after its start"
    );
}

#[test]
fn an_add_on_is_only_installed() {
    let computer = droidloom();
    let (status, answer) = computer.json(&["open", &fixture("add-on.apk")]);
    assert_eq!(
        (status, &answer["data"]["has_window"]),
        (0, &false.into()),
        "{answer}"
    );
    let calls = computer.calls();
    assert!(calls.iter().any(|call| call.contains("install")));
    assert!(!calls.iter().any(|call| call.contains("launch")));
}

#[test]
fn a_missing_menu_entry_is_no_failure() {
    let computer = Computer::new(&[("apk-starter", APK_STARTER)]);
    fs::write(computer.path("no-menu"), "").unwrap();
    let (status, answer) = computer.json(&["open", &fixture("hello.apk")]);
    assert_eq!(status, 0, "{answer}");
}

#[test]
fn open_can_be_left_out() {
    let computer = droidloom();
    assert!(computer.run(&[&fixture("hello.apk")]).status.success());
    assert!(!computer.run(&["no-such.apk"]).status.success());
}

#[test]
fn an_absent_app_cannot_be_removed() {
    let computer = droidloom();
    let (status, answer) =
        computer.json(&["uninstall", "org.example.absent", "--engine", "droidloom"]);
    assert_eq!(status, 9, "{answer}");
    assert_eq!(answer["error"]["code"], "not_installed");
}

#[test]
fn uninstall_forgets_the_app() {
    let computer = droidloom();
    let file = fixture("hello.apk");
    computer.json(&["open", &file]);
    assert_eq!(computer.json(&["uninstall", "org.example.hello"]).0, 0);
    let calls = computer.calls();
    assert_eq!(
        calls.last().unwrap(),
        "adb -s device:droidloom uninstall org.example.hello"
    );
    let (_, answer) = computer.json(&["open", &file]);
    assert_eq!(answer["data"]["installed"], true);
}

#[test]
fn info_names_the_signer() {
    let computer = Computer::new(&[]);
    let signature = |file: &str| computer.json(&["info", file]).1["data"]["signature"].clone();
    // As `apksigner verify --print-certs` gives it.
    let hello = "d09db7571ac80d43cb40f3b2afaa2efac2121319a7c5e0ea0c3327890f0703fd";
    for file in ["hello.apk", "hello.apks", "hello.xapk"] {
        let expected = serde_json::json!({"valid": true, "scheme": "v3", "signers": [hello]});
        assert_eq!(signature(&fixture(file)), expected, "{file}");
    }
    let jar = signature(&fixture("jar-signed.apk"));
    assert_eq!(
        (&jar["valid"], &jar["scheme"]),
        (&true.into(), &"v1".into())
    );
    assert_ne!(signature(&fixture("other-signer.apk"))["signers"][0], hello);
}

#[test]
fn a_changed_file_is_refused() {
    let computer = droidloom();
    for name in ["hello.apk", "jar-signed.apk"] {
        let mut data = fs::read(fixture(name)).unwrap();
        // In the program code, which nothing here reads.
        let name_at = data.windows(11).position(|w| w == b"classes.dex");
        let at = name_at.unwrap() + 100;
        data[at] ^= 1;
        let file = computer.path(name);
        fs::write(&file, data).unwrap();
        let file = file.to_str().unwrap();
        let (_, answer) = computer.json(&["info", file]);
        assert_eq!(answer["data"]["signature"]["valid"], false, "{answer}");
        let (status, answer) = computer.json(&["open", file]);
        assert_eq!(
            (status, &answer["error"]["code"]),
            (10, &"bad_signature".into()),
            "{answer}"
        );
    }
    assert!(computer.calls().is_empty());
}

#[test]
fn an_update_from_another_signer_is_refused() {
    let computer = Computer::new(&[("flatpak", FLATPAK)]);
    fs::write(computer.path("branches"), "teacake\n").unwrap();
    let apps = computer.path(".var/app/io.github.Jimbambuli.ApkStarter/data/apps");
    fs::create_dir_all(&apps).unwrap();
    let there = apps.join("org.example.hello.apk");
    fs::copy(fixture("hello.apk"), &there).unwrap();
    let open = |file: &str| computer.json(&["open", "--no-launch", &fixture(file)]);
    let (status, answer) = open("other-signer.apk");
    assert_eq!(
        (status, &answer["error"]["code"]),
        (11, &"other_signer".into()),
        "{answer}"
    );
    assert!(!computer.calls().iter().any(|c| c.contains("--install")));
    assert_eq!(open("compact.apk").0, 0);
    // Nobody can tell whose app it is, so nobody gets its data.
    fs::write(&there, "damaged").unwrap();
    assert_eq!(open("hello.apk").0, 11);
}

#[test]
fn setup_never_takes_the_official_engine_unasked() {
    let computer = Computer::new(&[("flatpak", FLATPAK), ("curl", CURL)]);
    let (status, answer) = computer.json(&["setup"]);
    assert_eq!(
        (status, &answer["error"]["code"]),
        (4, &"no_engine".into()),
        "{answer}"
    );
    let message = answer["error"]["message"].as_str().unwrap();
    assert!(message.contains("404"), "{message}");
    assert!(!computer.calls().iter().any(|c| c.contains("install")));
    assert_eq!(computer.json(&["setup", "apk-starter", "--official"]).0, 0);
    assert!(computer.calls()[0].ends_with(".flatpakref"));
}

#[test]
fn engines_tell_which_build_they_are() {
    let computer = Computer::new(&[("flatpak", FLATPAK)]);
    let engine = || computer.json(&["engines"]).1["data"][1].clone();
    assert_eq!(engine()["installed"], false);
    assert_eq!(engine()["version"], Value::Null);
    for (branches, fixes) in [("stable\n", false), ("stable\nteacake\n", true)] {
        fs::write(computer.path("branches"), branches).unwrap();
        let engine = engine();
        assert_eq!(engine["installed"], true);
        assert_eq!(engine["version"], "0.9.6");
        assert_eq!(engine["build"], "0123abcd");
        assert_eq!(engine["fixes"], fixes);
        // This is no release, so no build belongs to it.
        assert_eq!(engine["matches"], Value::Null);
    }
}

/// A computer with Teacake's engine and the test app in it.
fn with_app_in_flatpak() -> (Computer, PathBuf) {
    let computer = Computer::new(&[("flatpak", FLATPAK)]);
    fs::write(computer.path("branches"), "teacake\n").unwrap();
    let data = computer.path(".var/app/io.github.Jimbambuli.ApkStarter/data");
    fs::create_dir_all(data.join("apps")).unwrap();
    let (status, answer) = computer.json(&["open", "--no-launch", &fixture("hello.apk")]);
    assert_eq!(status, 0, "{answer}");
    // What the engine does.
    let there = data.join("apps/org.example.hello.apk");
    fs::copy(fixture("hello.apk"), there).unwrap();
    fs::create_dir_all(data.join("data/org.example.hello")).unwrap();
    (computer, data)
}

#[test]
fn an_app_from_the_engine_with_fixes_does_not_start_in_the_other() {
    let (computer, _) = with_app_in_flatpak();
    assert_eq!(computer.json(&["launch", "org.example.hello"]).0, 0);
    fs::write(computer.path("branches"), "stable\n").unwrap();
    computer.calls();
    let file = fixture("hello.apk");
    for arguments in [["launch", "org.example.hello"], ["open", &file]] {
        let (status, answer) = computer.json(&arguments);
        assert_eq!(status, 4, "{answer}");
    }
    assert!(!computer.calls().iter().any(|c| c.contains("flatpak run")));
}

#[test]
fn kept_data_is_only_for_the_same_signer() {
    let (computer, data) = with_app_in_flatpak();
    let app = "org.example.hello";
    assert_eq!(computer.json(&["uninstall", app, "--keep-data"]).0, 0);
    assert!(!computer.calls().iter().any(|c| c.contains("--purge")));
    let open = |file: &str| computer.json(&["open", "--no-launch", &fixture(file)]).0;
    assert_eq!(open("other-signer.apk"), 11);
    // Then without the data, which removes what was kept.
    assert_eq!(computer.json(&["uninstall", app]).0, 0);
    assert!(!data.join("data").join(app).exists());
    assert_eq!(open("other-signer.apk"), 0);
    let (status, answer) = computer.json(&["uninstall", app]);
    assert_eq!(
        (status, &answer["error"]["code"]),
        (9, &"not_installed".into())
    );
}
