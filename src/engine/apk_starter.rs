//! APK Starter: <https://github.com/Jimbambuli/apk-starter>, a Flatpak around
//! Android Translation Layer. Also used when `apk-starter` is a native build
//! or an AppImage on `PATH`.

use std::{
    env,
    ffi::OsStr,
    fs::File,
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
/// Without Teacake's own build, the official one.
const FLATPAK_REF: &str =
    "https://jimbambuli.github.io/apk-starter/io.github.Jimbambuli.ApkStarter.flatpakref";
/// The branch of the build with Teacake's fixes (`engine/`), preferred when it
/// is installed. The other one can stay next to it.
const BRANCH: &str = "teacake";
/// An app that ends with an error this soon after its start did not start.
const EARLY: Duration = Duration::from_secs(3);

pub struct ApkStarter {
    flatpak: bool,
    /// Whether the Flatpak is Teacake's own build.
    own: bool,
}

pub fn find() -> Option<ApkStarter> {
    if program("apk-starter").is_some() {
        return Some(ApkStarter {
            flatpak: false,
            own: false,
        });
    }
    program("flatpak")?;
    // Not `flatpak info`: it refuses to answer when two branches are installed.
    let list = output(
        Command::new("flatpak").args(["list", "--app", "--columns=application,branch"]),
        Code::NoEngine,
    )
    .ok()?;
    find_flatpak(&String::from_utf8_lossy(&list.stdout))
}

/// The engine in Flatpak's list of applications and branches.
fn find_flatpak(list: &str) -> Option<ApkStarter> {
    let branches: Vec<&str> = list
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(id, _)| id.trim() == FLATPAK)
        .map(|(_, branch)| branch.trim())
        .collect();
    (!branches.is_empty()).then(|| ApkStarter {
        flatpak: true,
        own: branches.contains(&BRANCH),
    })
}

impl ApkStarter {
    fn command(&self, options: &[&str]) -> Command {
        if self.flatpak {
            let mut command = Command::new("flatpak");
            command
                .args(["run", "--file-forwarding"])
                .args(self.own.then(|| format!("--branch={BRANCH}")))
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
        let log = match env::var_os("TEACAKE_LOG") {
            Some(path) => Some(
                File::create(path)
                    .map_err(Error::with(Code::Launch, "cannot write TEACAKE_LOG"))?,
            ),
            None => None,
        };
        let mut app = command
            .arg(package)
            .stdin(Stdio::null())
            .stdout(words(log.as_ref())?)
            .stderr(words(log.as_ref())?)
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

/// Installs the build with Teacake's fixes that belongs to this version, or the
/// official one when there is none.
pub fn setup() -> Result<()> {
    if program("flatpak").is_none() {
        return Err(Error::new(
            Code::NoEngine,
            "APK Starter needs Flatpak. Install the package flatpak first",
        ));
    }
    let folder =
        tempfile::tempdir().map_err(Error::with(Code::NoEngine, "cannot make a folder"))?;
    let bundle = folder.path().join("engine.flatpak");
    if download(&own_build(), &bundle) {
        install(&["--bundle".as_ref(), bundle.as_os_str()])
    } else {
        install(&[FLATPAK_REF.as_ref()])
    }
}

fn own_build() -> String {
    format!(
        "{}/releases/download/v{}/teacake-engine-{}.flatpak",
        env!("CARGO_PKG_REPOSITORY"),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH
    )
}

/// Whether the file could be downloaded.
fn download(url: &str, path: &Path) -> bool {
    let mut command = if program("curl").is_some() {
        let mut curl = Command::new("curl");
        curl.args(["-fsSL", "--retry", "3", "-o"]);
        curl
    } else {
        let mut wget = Command::new("wget");
        wget.args(["-q", "-O"]);
        wget
    };
    output(command.arg(path).arg(url), Code::NoEngine).is_ok_and(|output| output.status.success())
}

fn install(what: &[&OsStr]) -> Result<()> {
    let output = output(
        Command::new("flatpak")
            .args(["install", "--user", "--noninteractive", "--or-update"])
            .args(what),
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

/// Where the words of the engine and the app go: into the log, if one is wanted.
fn words(log: Option<&File>) -> Result<Stdio> {
    log.map_or_else(
        || Ok(Stdio::null()),
        |log| {
            log.try_clone()
                .map(Stdio::from)
                .map_err(Error::with(Code::Launch, "cannot write TEACAKE_LOG"))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_the_own_build() {
        let official = "org.gimp.GIMP\tstable\nio.github.Jimbambuli.ApkStarter\tstable\n";
        assert!(find_flatpak("org.gimp.GIMP\tteacake\n").is_none());
        assert!(!find_flatpak(official).unwrap().own);
        let both = format!("{official}io.github.Jimbambuli.ApkStarter\tteacake\n");
        assert!(find_flatpak(&both).unwrap().own);
    }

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
