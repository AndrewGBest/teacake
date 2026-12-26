//! APK Starter: <https://github.com/Jimbambuli/apk-starter>, a Flatpak around
//! Android Translation Layer. Also used when `apk-starter` is a native build
//! or an AppImage on `PATH`.

use std::{
    env,
    ffi::OsStr,
    fs::{self, File},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use super::{Engine, Installed, MenuEntry, State, abis, output, program, said};
use crate::app::AppFile;
use crate::brand;
use crate::desktop::{Progress, has_new_entry_for_window};
use crate::error::{Code, Error, Result};

const FLATPAK: &str = "io.github.Jimbambuli.ApkStarter";
/// The official build, for those who ask for it.
const FLATPAK_REF: &str =
    "https://jimbambuli.github.io/apk-starter/io.github.Jimbambuli.ApkStarter.flatpakref";
/// The branch of the build with Teacake's fixes (`engine/`), preferred when it
/// is installed. The other one can stay next to it.
const BRANCH: &str = "teacake";
/// The commit in Flatpak of the build that belongs to this version, and the
/// checksum of its file. Only a release knows them (`packaging/build.sh`).
const COMMIT: Option<&str> = known(option_env!("TEACAKE_ENGINE_COMMIT"));
const SHA256: Option<&str> = known(option_env!("TEACAKE_ENGINE_SHA256"));
/// An app that ends with an error this soon after its start did not start.
const EARLY: Duration = Duration::from_secs(3);

pub struct ApkStarter {
    flatpak: bool,
    /// Whether the Flatpak is Teacake's own build.
    own: bool,
    /// Of a Flatpak, as its list has it: to ask the engine would start it.
    version: Option<String>,
}

const fn known(value: Option<&'static str>) -> Option<&'static str> {
    match value {
        Some(value) if !value.is_empty() => Some(value),
        _ => None,
    }
}

/// Teacake's own build comes first, then one that the user put on `PATH`.
pub fn find() -> Option<ApkStarter> {
    let flatpak = flatpak();
    let native = program("apk-starter").map(|_| ApkStarter {
        flatpak: false,
        own: false,
        version: None,
    });
    match flatpak {
        Some(flatpak) if flatpak.own => Some(flatpak),
        flatpak => native.or(flatpak),
    }
}

fn flatpak() -> Option<ApkStarter> {
    program("flatpak")?;
    // Not `flatpak info`: it refuses to answer when two branches are installed.
    let list = output(
        Command::new("flatpak").args(["list", "--app", "--columns=application,branch,version"]),
        Code::NoEngine,
    )
    .ok()?;
    find_flatpak(&String::from_utf8_lossy(&list.stdout))
}

/// The engine in Flatpak's list of applications, branches and versions.
fn find_flatpak(list: &str) -> Option<ApkStarter> {
    let builds: Vec<(&str, &str)> = list
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(id, _)| id.trim() == FLATPAK)
        .map(|(_, build)| build.split_once('\t').unwrap_or((build, "")))
        .map(|(branch, version)| (branch.trim(), version.trim()))
        .collect();
    let own = builds.iter().find(|(branch, _)| *branch == BRANCH);
    let (_, version) = own.or(builds.first())?;
    Some(ApkStarter {
        flatpak: true,
        own: own.is_some(),
        version: (!version.is_empty()).then(|| (*version).to_owned()),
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
    fn install(&self, file: &AppFile, launch: bool) -> Result<()> {
        if !file.game_data.is_empty() && !self.flatpak {
            return Err(Error::new(
                Code::Incompatible,
                format!(
                    "{} comes with extra game data, which needs APK Starter as a Flatpak",
                    file.app.label
                ),
            ));
        }
        // `menu_entry` stands in for the portal's entry, which the user would
        // have to confirm in a dialog first. The official build can only be
        // kept from that by having no session bus, and draws no icons then.
        let quiet = if self.own {
            "--env=APK_STARTER_MENU_ENTRIES=0"
        } else {
            "--no-session-bus"
        };
        // An app that is started next needs not wait until it is compiled for
        // this computer: that is done while it runs.
        let mut options = vec![quiet];
        options.extend(launch.then_some("--env=APK_STARTER_START_FOLLOWS=1"));
        let installed = self.run(&options, Code::Install, |c| {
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
                if !(there && error.message.contains("without a menu entry")) {
                    return Err(error);
                }
            }
            other => other.map(drop)?,
        }
        add_game_data(file)
    }

    /// The command runs as long as the app does, so it is left running.
    fn launch(&self, package: &str, link: Option<&str>) -> Result<()> {
        if self.flatpak {
            graphics_driver();
        }
        // The engine then makes the desktop look for the entry again.
        let new = self.flatpak && has_new_entry_for_window(&format!("{FLATPAK}.{package}"));
        let options: &[&str] = if new {
            &["--env=ATL_NEW_MENU_ENTRY=1"]
        } else {
            &[]
        };
        let mut command = self.command(options);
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

    fn uninstall(&self, package: &str, keep_data: bool) -> Result<()> {
        let removed = self.run(&[], Code::General, |c| {
            c.args(["--remove", package])
                .args((!keep_data).then_some("--purge"));
        });
        // It gives no status of its own for an app that is not there.
        let Err(error) = removed else { return Ok(()) };
        let apps = self.installed();
        if !apps.is_ok_and(|apps| apps.iter().all(|app| app.package != package)) {
            return Err(error);
        }
        if !keep_data && self.flatpak && remove_kept_data(package)? {
            return Ok(());
        }
        Err(Error::new(
            Code::NotInstalled,
            format!("{package} is not installed in APK Starter"),
        ))
    }

    fn fixes(&self) -> Option<bool> {
        Some(self.own)
    }

    /// A native build writes its own entry.
    fn menu_entry(&self, package: &str) -> Option<MenuEntry> {
        if !self.flatpak {
            return None;
        }
        let icon = data()?.join(format!("apps/{package}.png"));
        Some(MenuEntry {
            icon: icon.is_file().then_some(icon),
            window_class: format!("{FLATPAK}.{package}"),
        })
    }

    fn installed(&self) -> Result<Vec<Installed>> {
        let list = self.run(&[], Code::General, |c| {
            c.arg("--list");
        })?;
        Ok(parse_list(&list))
    }

    /// The engine compares the signers itself, but does not notice when a file
    /// only claims to be from one. A native build keeps its apps elsewhere.
    fn installed_file(&self, package: &str) -> Option<PathBuf> {
        if !self.flatpak {
            return None;
        }
        Some(data()?.join(format!("apps/{package}.apk"))).filter(|file| file.is_file())
    }

    fn state(&self) -> State {
        let build = self.flatpak.then(|| self.commit()).flatten();
        State {
            version: self.version.clone().or_else(|| self.ask_version()),
            fixes: self.fixes(),
            matches: COMMIT.map(|commit| self.own && build.as_deref() == Some(commit)),
            build,
        }
    }
}

impl ApkStarter {
    fn ask_version(&self) -> Option<String> {
        if self.flatpak {
            return None;
        }
        let text = self
            .run(&[], Code::General, |c| {
                c.arg("--version");
            })
            .ok()?;
        // "apk-starter 0.9.6 (ATL ..., ART ...)"
        text.split_whitespace().nth(1).map(str::to_owned)
    }

    fn commit(&self) -> Option<String> {
        let branch = if self.own { BRANCH } else { "" };
        let mut command = Command::new("flatpak");
        command.args(["info", "--show-commit", &format!("{FLATPAK}//{branch}")]);
        let output = output(&mut command, Code::General).ok()?;
        let commit = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (output.status.success() && !commit.is_empty()).then_some(commit)
    }
}

/// Where the Flatpak keeps the apps and their data.
fn data() -> Option<PathBuf> {
    Some(env::home_dir()?.join(format!(".var/app/{FLATPAK}/data")))
}

/// Removes what an app saved that is gone itself; whether there was any.
fn remove_kept_data(package: &str) -> Result<bool> {
    let mut found = false;
    for folder in ["data", "sandbox"] {
        let Some(folder) = data().map(|data| data.join(folder).join(package)) else {
            continue;
        };
        if folder.is_dir() {
            fs::remove_dir_all(&folder)
                .map_err(Error::with(Code::General, "cannot remove the app's data"))?;
            found = true;
        }
    }
    Ok(found)
}

/// Puts the game data where the app finds it as `Android/obb/PACKAGE` in its
/// shared storage, which APK Starter keeps in the app's own data folder.
fn add_game_data(file: &AppFile) -> Result<()> {
    if file.game_data.is_empty() {
        return Ok(());
    }
    let package = &file.app.package;
    let fail = || Error::with(Code::Install, "cannot store the game data");
    let folder = data()
        .ok_or_else(|| Error::new(Code::Install, "there is no home folder"))?
        .join(format!(
            "data/{package}/{package}.apk_/Android/obb/{package}"
        ));
    fs::create_dir_all(&folder).map_err(fail())?;
    for (name, path) in &file.game_data {
        let target = folder.join(name);
        let _ = fs::remove_file(&target);
        // Gigabytes at times, and usually on the same disk.
        if fs::hard_link(path, &target).is_err() {
            fs::copy(path, &target).map_err(fail())?;
        }
    }
    Ok(())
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

/// Installs the build with Teacake's fixes that belongs to this version, also
/// over an older or newer one. Never the official one unless asked: that lacks
/// the fixes and does not keep the apps apart.
pub fn setup(official: bool) -> Result<()> {
    if program("flatpak").is_none() {
        return Err(Error::new(
            Code::NoEngine,
            "APK Starter needs Flatpak. Install the package flatpak first",
        ));
    }
    if official {
        return install(&[FLATPAK_REF.as_ref()]);
    }
    if COMMIT.is_some()
        && flatpak().is_some_and(|engine| engine.own && engine.commit().as_deref() == COMMIT)
    {
        return Ok(());
    }
    let folder =
        tempfile::tempdir().map_err(Error::with(Code::NoEngine, "cannot make a folder"))?;
    let bundle = folder.path().join("engine.flatpak");
    download(&own_build(), &bundle)?;
    check(&bundle)?;
    install(&["--bundle".as_ref(), bundle.as_os_str()])
}

fn own_build() -> String {
    format!(
        "{}/releases/download/v{}/teacake-engine-{}.flatpak",
        env!("CARGO_PKG_REPOSITORY"),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH
    )
}

/// Flatpak does not check a bundle's origin, so a release knows the checksum of
/// the one that belongs to it.
fn check(bundle: &Path) -> Result<()> {
    let Some(expected) = SHA256 else {
        return Ok(()); // not a release
    };
    let sum = output(Command::new("sha256sum").arg(bundle), Code::NoEngine)?;
    if String::from_utf8_lossy(&sum.stdout)
        .split_whitespace()
        .next()
        == Some(expected)
    {
        return Ok(());
    }
    Err(Error::new(
        Code::NoEngine,
        "the downloaded engine is not the one that belongs to this version of Teacake. \
         Please try again, and report it if it happens twice",
    ))
}

fn download(url: &str, path: &Path) -> Result<()> {
    let mut command = if program("curl").is_some() {
        let mut curl = Command::new("curl");
        curl.args(["-fsSL", "--retry", "3", "-o"]);
        curl
    } else {
        let mut wget = Command::new("wget");
        wget.args(["-q", "-O"]);
        wget
    };
    let output = output(command.arg(path).arg(url), Code::NoEngine)?;
    if output.status.success() {
        return Ok(());
    }
    Err(Error::new(
        Code::NoEngine,
        format!(
            "APK Starter with {}'s fixes could not be downloaded from {url}: {}",
            brand::NAME,
            said(&output)
        ),
    ))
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

/// NVIDIA's own driver needs its counterpart of the same version inside
/// Flatpak. Flatpak gets it with an installation, but not after the driver was
/// installed or updated; games would then be drawn by the processor.
fn graphics_driver() {
    let Ok(version) = fs::read_to_string("/sys/module/nvidia/version") else {
        return; // another driver: Flatpak's runtime has it
    };
    let name = driver_extension(&version);
    let user = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".local/share")))
        .map(|data| data.join("flatpak"));
    if [user, Some("/var/lib/flatpak".into())]
        .into_iter()
        .flatten()
        .any(|folder| folder.join("runtime").join(&name).is_dir())
    {
        return;
    }
    let progress = Progress::show(
        "Getting the NVIDIA driver for Android apps",
        "Once for each version of the driver.",
    );
    // Without it, for example offline, the app still starts.
    let _ = Command::new("flatpak")
        .args(["remote-add", "--user", "--if-not-exists", "flathub"])
        .arg("https://dl.flathub.org/repo/flathub.flatpakrepo")
        .stderr(Stdio::null())
        .status();
    let _ = install(&["flathub".as_ref(), name.as_ref()]);
    progress.close();
}

fn driver_extension(version: &str) -> String {
    format!(
        "org.freedesktop.Platform.GL.nvidia-{}",
        version.trim().replace('.', "-")
    )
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
        let both = format!("{official}io.github.Jimbambuli.ApkStarter\tteacake\t0.9.6\n");
        let engine = find_flatpak(&both).unwrap();
        assert!(engine.own);
        assert_eq!(engine.version.as_deref(), Some("0.9.6"));
    }

    #[test]
    fn names_the_driver_as_flathub_does() {
        assert_eq!(
            driver_extension("595.112.07\n"),
            "org.freedesktop.Platform.GL.nvidia-595-112-07"
        );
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
