//! Droidloom: <https://github.com/denialwm/droidloom>.
//!
//! `droidloomctl` installs single APKs only. Apps in several parts, game data
//! and removal go through the ADB connection Droidloom keeps for its user.

use std::{
    io::{self, BufRead, IsTerminal, Write},
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{Engine, Installed, State, abis, output, program, said};
use crate::app::AppFile;
use crate::desktop;
use crate::error::{Code, Error, Result};

/// The name `adb devices -l` shows, which outlives address changes.
const DEVICE: &str = "device:droidloom";
const INSTALLER: &str = "https://denialwm.github.io/droidloom/install.sh";

pub struct Droidloom {
    ctl: PathBuf,
}

pub fn find() -> Option<Droidloom> {
    program("droidloomctl").map(|ctl| Droidloom { ctl })
}

impl Droidloom {
    /// Runs `droidloomctl --json` and returns its answer, or its message as
    /// an error with `code`.
    fn ctl(&self, code: Code, configure: impl FnOnce(&mut Command)) -> Result<Value> {
        let mut command = Command::new(&self.ctl);
        command.arg("--json");
        configure(&mut command);
        let output = output(&mut command, code)?;
        let answer: Option<Value> = serde_json::from_slice(&output.stdout).ok();
        match answer {
            Some(answer) if output.status.success() && answer["ok"] == true => Ok(answer),
            Some(answer) if answer["message"].is_string() => Err(Error::new(
                code,
                answer["message"].as_str().unwrap_or_default(),
            )),
            _ => Err(Error::new(code, said(&output))),
        }
    }

    /// Starts Android unless it runs. Droidloom starts itself for `install`
    /// and `launch`, but not for ADB.
    fn start(&self) -> Result<()> {
        self.ctl(Code::EngineStart, |c| {
            c.arg("start");
        })
        .map(drop)
    }

    fn adb(&self) -> Result<Adb> {
        let adb = program("adb").map(Adb).ok_or_else(|| {
            Error::new(
                Code::Install,
                "this needs adb (package android-tools or adb)",
            )
        })?;
        self.start()?;
        // ADB connects a moment after Android is ready.
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let state = adb.run(Code::EngineStart, |c| {
                c.arg("get-state");
            });
            match state {
                Ok(_) => return Ok(adb),
                Err(error) if Instant::now() >= deadline => return Err(error),
                Err(_) => thread::sleep(Duration::from_millis(250)),
            }
        }
    }
}

struct Adb(PathBuf);

impl Adb {
    fn run(&self, code: Code, configure: impl FnOnce(&mut Command)) -> Result<String> {
        let mut command = Command::new(&self.0);
        command.args(["-s", DEVICE]);
        configure(&mut command);
        let output = output(&mut command, code)?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        // `pm` failures can come with exit status 0.
        if output.status.success() && !stdout.contains("Failure [") {
            Ok(stdout)
        } else {
            Err(Error::new(code, said(&output)))
        }
    }
}

/// Android's own reasons, as `INSTALL_FAILED_NO_MATCHING_ABIS`.
fn sort_install_error(error: Error) -> Error {
    if error.message.contains("UPDATE_INCOMPATIBLE") {
        return Error {
            code: Code::OtherSigner,
            ..error
        };
    }
    let incompatible = [
        "NO_MATCHING_ABIS",
        "OLDER_SDK",
        "MISSING_SPLIT",
        "MISSING_SHARED_LIBRARY",
    ];
    if incompatible
        .iter()
        .any(|reason| error.message.contains(reason))
    {
        Error {
            code: Code::Incompatible,
            ..error
        }
    } else {
        error
    }
}

/// Droidloom reports a failure when the app's first screen closes itself at
/// once, as splash screens that hand over to another screen do.
fn first_screen_closed(error: &Error) -> bool {
    ["Task publication failed", "no attached application task"]
        .iter()
        .any(|reason| error.message.contains(reason))
}

impl Engine for Droidloom {
    fn install(&self, file: &AppFile, _launch: bool) -> Result<()> {
        let files = file.files_for(abis());
        let installed = if let [single] = files[..] {
            self.ctl(Code::Install, |c| {
                c.arg("install").arg("--").arg(single);
            })
            .map(drop)
        } else {
            self.adb()?
                .run(Code::Install, |c| {
                    c.args(["install-multiple", "-r"]).args(&files);
                })
                .map(drop)
        };
        match installed.map_err(sort_install_error) {
            // A newer version is there, from an app store or a newer file.
            Err(error) if error.message.contains("VERSION_DOWNGRADE") => {}
            other => other?,
        }
        if !file.game_data.is_empty() {
            let adb = self.adb()?;
            let folder = format!("/sdcard/Android/obb/{}", file.app.package);
            adb.run(Code::Install, |c| {
                c.args(["shell", "mkdir", "-p", &folder]);
            })?;
            for (name, path) in &file.game_data {
                adb.run(Code::Install, |c| {
                    c.arg("push").arg(path).arg(format!("{folder}/{name}"));
                })?;
            }
        }
        wait_for_menu_entry(&file.app.package);
        Ok(())
    }

    fn launch(&self, package: &str, link: Option<&str>) -> Result<()> {
        let launch = || {
            self.ctl(Code::Launch, |c| {
                c.args(["launch", "--", package]).args(link);
            })
            .map(drop)
        };
        match launch() {
            // Launching again brings the app's second screen to the front, as
            // a tap on its icon does; it fails again if the app has closed.
            Err(error) if first_screen_closed(&error) => {
                thread::sleep(Duration::from_secs(1));
                launch().map_err(|error| {
                    if first_screen_closed(&error) {
                        Error::new(Code::Launch, "the app closed right after its start")
                    } else {
                        error
                    }
                })
            }
            other => other,
        }
    }

    fn uninstall(&self, package: &str, keep_data: bool) -> Result<()> {
        let removed = self.adb()?.run(Code::General, |c| {
            c.arg("uninstall")
                .args(keep_data.then_some("-k"))
                .arg(package);
        });
        match removed {
            // Android calls an app that is not there an internal error.
            Err(error) if error.message.contains("DELETE_FAILED_INTERNAL_ERROR") => {
                Err(match self.installed() {
                    Ok(apps) if apps.iter().all(|app| app.package != package) => Error::new(
                        Code::NotInstalled,
                        format!("{package} is not installed in Droidloom"),
                    ),
                    _ => error,
                })
            }
            other => other.map(drop),
        }
    }

    fn installed(&self) -> Result<Vec<Installed>> {
        self.start()?;
        let answer = self.ctl(Code::General, |c| {
            c.arg("applications");
        })?;
        Ok(applications(&answer))
    }

    /// Droidloom updates itself with the system's packages.
    fn state(&self) -> State {
        let answer = output(Command::new(&self.ctl).arg("--version"), Code::General).ok();
        State {
            // "droidloomctl 0.3.1"
            version: answer
                .filter(|answer| answer.status.success())
                .and_then(|answer| {
                    let text = String::from_utf8_lossy(&answer.stdout).into_owned();
                    text.split_whitespace().nth(1).map(str::to_owned)
                }),
            ..State::default()
        }
    }
}

/// Droidloom writes the app's menu entry a moment after the installation. A
/// window that opens before gets another app's name and icon in GNOME, since
/// all windows come from one program, so give it that moment.
fn wait_for_menu_entry(package: &str) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !desktop::has_entry_for_window(package) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
}

/// One entry for each package; an app can have several launcher activities.
fn applications(answer: &Value) -> Vec<Installed> {
    let mut apps: Vec<Installed> = answer["applications"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|app| {
            Some(Installed {
                package: app["package"].as_str()?.to_owned(),
                label: app["name"].as_str()?.to_owned(),
            })
        })
        .collect();
    apps.sort_by(|a, b| a.package.cmp(&b.package));
    apps.dedup_by(|a, b| a.package == b.package);
    apps
}

/// Runs Droidloom's own installer, which adds its signed package repository
/// and needs an administrator, so it asks first and only in a terminal.
pub fn setup() -> Result<()> {
    let fail = |message: String| Error::new(Code::NoEngine, message);
    if !io::stdin().is_terminal() {
        return Err(fail(format!(
            "installing Droidloom needs an administrator. Run this in a terminal: {} setup droidloom",
            crate::brand::COMMAND
        )));
    }
    let folder = tempfile::tempdir().map_err(Error::with(
        Code::General,
        "cannot create a temporary folder",
    ))?;
    let script = folder.path().join("install.sh");
    let mut download = Command::new("curl");
    download
        .args(["-fsSL", "--proto", "=https", "-o"])
        .arg(&script)
        .arg(INSTALLER);
    let output = output(&mut download, Code::NoEngine)?;
    if !output.status.success() {
        return Err(fail(format!(
            "cannot download {INSTALLER}: {}",
            said(&output)
        )));
    }
    println!(
        "Droidloom installs real Android: about 1 GB to download.\n\
         Its installer adds Droidloom's package repository and asks for your password.\n\
         To read it first: less {}",
        script.display()
    );
    print!("Run it now? [y/N] ");
    let mut answer = String::new();
    io::stdout()
        .flush()
        .and_then(|()| io::stdin().lock().read_line(&mut answer))
        .map_err(Error::with(Code::General, "cannot read your answer"))?;
    if !matches!(answer.trim(), "y" | "Y" | "yes") {
        return Err(fail("Droidloom was not installed".to_owned()));
    }
    let status = Command::new("sh")
        .arg(&script)
        .status()
        .map_err(Error::with(Code::NoEngine, "cannot run the installer"))?;
    if status.success() {
        Ok(())
    } else {
        Err(fail(format!("Droidloom's installer failed ({status})")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_each_package_once() {
        let answer = serde_json::json!({"applications": [
            {"name": "B", "package": "b.b", "component": "b.b/.Two"},
            {"name": "A", "package": "a.a", "component": "a.a/.Main"},
            {"name": "B", "package": "b.b", "component": "b.b/.One"},
        ]});
        let packages: Vec<_> = applications(&answer)
            .into_iter()
            .map(|a| a.package)
            .collect();
        assert_eq!(packages, ["a.a", "b.b"]);
    }
}
