//! APK Starter: <https://github.com/Jimbambuli/apk-starter>, a Flatpak around
//! Android Translation Layer. Also used when `apk-starter` is a native build
//! or an AppImage on `PATH`.

use std::{
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use super::{Engine, Installed, MenuEntry, abis, output, program, said};
use crate::app::AppFile;
use crate::error::{Code, Error, Result};

const FLATPAK: &str = "io.github.Jimbambuli.ApkStarter";
const FLATPAK_REF: &str =
    "https://jimbambuli.github.io/apk-starter/io.github.Jimbambuli.ApkStarter.flatpakref";
/// An app that ends with an error this soon after its start did not start.
const EARLY: Duration = Duration::from_secs(3);

pub struct ApkStarter {
    flatpak: bool,
}

pub fn find() -> Option<ApkStarter> {
    if program("apk-starter").is_some() {
        return Some(ApkStarter { flatpak: false });
    }
    program("flatpak")?;
    // Not `flatpak info`: it refuses to answer when two branches are installed.
    let list = output(
        Command::new("flatpak").args(["list", "--app", "--columns=application"]),
        Code::NoEngine,
    )
    .ok()?;
    String::from_utf8_lossy(&list.stdout)
        .lines()
        .any(|line| line.trim() == FLATPAK)
        .then_some(ApkStarter { flatpak: true })
}

impl ApkStarter {
    fn command(&self, options: &[&str]) -> Command {
        if self.flatpak {
            let mut command = Command::new("flatpak");
            command
                .args(["run", "--file-forwarding"])
                .args(options)
                .arg(FLATPAK);
            command
        } else {
            Command::new("apk-starter")
        }
    }

    /// Adds a file; the markers let Flatpak pass it into the sandbox.
    fn file(&self, command: &mut Command, path: &Path) {
        if self.flatpak {
            command.arg("@@").arg(path).arg("@@");
        } else {
            command.arg(path);
        }
    }

    fn run(
        &self,
        options: &[&str],
        code: Code,
        configure: impl FnOnce(&mut Command),
    ) -> Result<String> {
        let mut command = self.command(options);
        configure(&mut command);
        let output = output(&mut command, code)?;
        match output.status.code() {
            Some(0) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
            Some(7) => Err(Error::new(Code::Incompatible, said(&output))),
            _ => Err(Error::new(code, said(&output))),
        }
    }
}

impl Engine for ApkStarter {
    fn install(&self, file: &AppFile) -> Result<()> {
        if !file.game_data.is_empty() {
            return Err(Error::new(
                Code::Incompatible,
                format!(
                    "{} comes with extra game data, which APK Starter does not support",
                    file.app.label
                ),
            ));
        }
        // Without the session bus: with it, the installation would wait until
        // the user has confirmed a menu entry in a dialog. `menu_entry`
        // stands in for that one.
        let installed = self.run(&["--no-session-bus"], Code::Install, |c| {
            c.arg("--install");
            for path in file.files_for(abis()) {
                self.file(c, path);
            }
        });
        // It fails when only the menu entry could not be made.
        match installed {
            Err(error) if error.code == Code::Install => {
                let version = file.app.version_name.as_deref().unwrap_or_default();
                let there = self
                    .run(&[], Code::Install, |c| {
                        c.arg("--list");
                    })?
                    .lines()
                    .any(|line| {
                        let mut fields = line.split('\t');
                        fields.next() == Some(&file.app.package) && fields.nth(1) == Some(version)
                    });
                if there && error.message.contains("without a menu entry") {
                    Ok(())
                } else {
                    Err(error)
                }
            }
            other => other.map(drop),
        }
    }

    /// The command runs as long as the app does, so it is left running.
    fn launch(&self, package: &str, link: Option<&str>) -> Result<()> {
        let mut command = self.command(&[]);
        if let Some(link) = link {
            command.args(["--uri", link]);
        }
        let mut app = command
            .arg(package)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(Error::with(Code::Launch, "cannot run APK Starter"))?;
        let started = Instant::now();
        while started.elapsed() < EARLY {
            match app.try_wait() {
                Ok(Some(status)) if !status.success() => {
                    return Err(Error::new(
                        Code::Launch,
                        format!("the app closed right after its start ({status})"),
                    ));
                }
                // A second start hands over to the running app and ends.
                Ok(Some(_)) => return Ok(()),
                _ => thread::sleep(Duration::from_millis(50)),
            }
        }
        Ok(())
    }

    fn uninstall(&self, package: &str) -> Result<()> {
        self.run(&[], Code::General, |c| {
            c.args(["--remove", package, "--purge"]);
        })
        .map(drop)
    }

    /// A native build writes its own entry, as does an installation in APK
    /// Starter's window.
    fn menu_entry(&self, package: &str) -> Option<MenuEntry> {
        let id = format!("{FLATPAK}.{package}");
        let home = std::env::home_dir()?;
        let exported = home.join(".local/share/applications");
        if !self.flatpak || exported.join(format!("{id}.desktop")).exists() {
            return None;
        }
        let icon = home.join(format!(".var/app/{FLATPAK}/data/apps/{package}.png"));
        Some(MenuEntry {
            icon: icon.is_file().then_some(icon),
            window_class: id,
        })
    }

    fn installed(&self) -> Result<Vec<Installed>> {
        let list = self.run(&[], Code::General, |c| {
            c.arg("--list");
        })?;
        Ok(parse_list(&list))
    }
}

/// Lines of package, label and version, separated by tabs.
fn parse_list(list: &str) -> Vec<Installed> {
    list.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            Some(Installed {
                package: fields.next().filter(|p| !p.is_empty())?.to_owned(),
                label: fields.next()?.to_owned(),
            })
        })
        .collect()
}

pub fn setup() -> Result<()> {
    if program("flatpak").is_none() {
        return Err(Error::new(
            Code::NoEngine,
            "APK Starter needs Flatpak. Install the package flatpak first",
        ));
    }
    let output = output(
        Command::new("flatpak").args([
            "install",
            "--user",
            "--noninteractive",
            "--or-update",
            FLATPAK_REF,
        ]),
        Code::NoEngine,
    )?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::new(
            Code::NoEngine,
            format!("APK Starter was not installed: {}", said(&output)),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let list = "org.videolan.vlc\tVLC\t3.7.2\nbroken\n";
        assert_eq!(
            parse_list(list),
            [Installed {
                package: "org.videolan.vlc".into(),
                label: "VLC".into()
            }]
        );
    }
}
