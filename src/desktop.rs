//! The desktop: menu entries, and messages for a start without a terminal,
//! notifications for progress and a dialog for errors and questions. Uses the desktop's own tools
//! and does without them when they are missing.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use crate::brand;
use crate::engine::MenuEntry;
use crate::error::{Code, Error, Result};

const MIME_TYPES: [&str; 2] = [
    "application/vnd.android.package-archive",
    "application/vnd.teacake.app-bundle",
];

/// Makes the installed desktop entry the user's default for app files.
pub fn register() -> Result<()> {
    // xdg-mime also accepts an entry that is not there, and nothing changes.
    let entry = format!("applications/{}.desktop", brand::COMMAND);
    if !data_folders().any(|folder| folder.join(&entry).is_file()) {
        return Err(Error::new(
            Code::General,
            "Teacake is not installed: use its package or install.sh first",
        ));
    }
    let status = Command::new("xdg-mime")
        .args(["default", &format!("{}.desktop", brand::COMMAND)])
        .args(MIME_TYPES)
        .status()
        .map_err(Error::with(
            Code::General,
            "cannot run xdg-mime (package xdg-utils)",
        ))?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::new(
            Code::General,
            format!("xdg-mime failed ({status})"),
        ))
    }
}

fn data_home() -> Option<PathBuf> {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(env::home_dir()?.join(".local/share")))
}

/// Where the desktop looks for menu entries (XDG base directories).
fn data_folders() -> impl Iterator<Item = PathBuf> {
    let system = env::var_os("XDG_DATA_DIRS")
        .filter(|list| !list.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    data_home()
        .into_iter()
        .chain(env::split_paths(&system).collect::<Vec<_>>())
}

/// Marks the entries that Teacake wrote, with the app's package.
const PACKAGE_KEY: &str = "X-Teacake-Package";

fn entry_folder() -> Option<PathBuf> {
    Some(data_home()?.join("applications"))
}

fn has_line(path: &Path, line: &str) -> bool {
    path.extension().is_some_and(|e| e == "desktop")
        && fs::read_to_string(path).is_ok_and(|text| text.lines().any(|l| l == line))
}

fn is_entry_of(path: &Path, package: &str) -> bool {
    has_line(path, &format!("{PACKAGE_KEY}={package}"))
}

/// The files in the user's menu entry folder.
fn entries() -> impl Iterator<Item = PathBuf> {
    entry_folder()
        .and_then(|folder| fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|file| file.path())
}

/// Whether the user's menu has an entry for windows with this class.
pub fn has_entry_for_window(class: &str) -> bool {
    let line = format!("StartupWMClass={class}");
    entries().any(|path| has_line(&path, &line))
}

/// Whether that entry was only just made, so that a desktop may not know it yet:
/// GNOME takes up to five seconds.
pub fn has_new_entry_for_window(class: &str) -> bool {
    let line = format!("StartupWMClass={class}");
    entries()
        .filter(|path| has_line(path, &line))
        .filter_map(|path| path.metadata().ok()?.modified().ok()?.elapsed().ok())
        .any(|age| age < Duration::from_secs(10))
}

/// Puts an app into the desktop's menu. The app also runs without an entry,
/// so a failure is no error.
///
/// The file has the name of the app's windows: GNOME gives a window from a
/// Flatpak only an entry whose name starts with the Flatpak's.
pub fn add_entry(package: &str, label: &str, entry: &MenuEntry) {
    let write = || {
        let path = entry_folder()?.join(format!("{}.desktop", entry.window_class));
        if path.symlink_metadata().is_ok() && !is_entry_of(&path, package) {
            return None; // the engine's own
        }
        fs::create_dir_all(path.parent()?).ok()?;
        fs::write(
            path,
            entry_text(package, label, entry, &env::current_exe().ok()?)?,
        )
        .ok()
    };
    write();
}

/// Removes an app's entry, if it has one from Teacake.
pub fn remove_entry(package: &str) {
    for path in entries().filter(|path| is_entry_of(path, package)) {
        let _ = fs::remove_file(path);
    }
}

fn entry_text(package: &str, label: &str, entry: &MenuEntry, program: &Path) -> Option<String> {
    let name: String = label
        .replace('\\', "\\\\")
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let program = program.to_str()?;
    // Quoted as the Desktop Entry Specification asks: once for the command
    // line, once for a string.
    let quoted: String = program
        .chars()
        .map(|c| match c {
            '"' | '`' | '$' => format!("\\\\{c}"),
            '\\' => "\\\\\\\\".to_owned(),
            '%' => "%%".to_owned(),
            _ => c.to_string(),
        })
        .collect();
    let icon = match &entry.icon {
        Some(path) => path.to_str()?,
        None => brand::COMMAND,
    };
    Some(format!(
        "[Desktop Entry]\nType=Application\nVersion=1.0\nName={name}\n\
         TryExec={program}\nExec=\"{quoted}\" --gui launch {}\nIcon={icon}\n\
         StartupWMClass={}\nCategories=Utility;\n{PACKAGE_KEY}={package}\n",
        package, entry.window_class
    ))
}

/// A notification that later messages replace.
pub struct Progress {
    id: Option<String>,
}

impl Progress {
    pub fn show(summary: &str, body: &str) -> Self {
        Self {
            id: notify(None, summary, body, 0),
        }
    }

    /// Replaces it with a message that leaves by itself.
    pub fn done(self, summary: &str) {
        if self.id.is_some() {
            notify(self.id.as_deref(), summary, "", 3000);
        }
    }

    /// Takes it off the screen, where it would cover an app that is in front now.
    pub fn close(self) {
        let Some(id) = self.id else { return };
        let bus = "org.freedesktop.Notifications";
        // if this fails, the message stays until it is clicked
        let _ = Command::new("gdbus")
            .args(["call", "--session", "--dest", bus])
            .args(["--object-path", "/org/freedesktop/Notifications"])
            .arg("--method")
            .arg(format!("{bus}.CloseNotification"))
            .arg(id)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn notify(replace: Option<&str>, summary: &str, body: &str, timeout_ms: u32) -> Option<String> {
    let mut command = Command::new("notify-send");
    command.args([
        "--app-name",
        brand::NAME,
        "--icon",
        brand::COMMAND,
        "--print-id",
    ]);
    command.arg(format!("--expire-time={timeout_ms}"));
    if let Some(id) = replace {
        command.arg(format!("--replace-id={id}"));
    }
    let output = command
        .args(["--", summary, body])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Notifications and Zenity read markup.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn error(message: &str) {
    let text = escape(message);
    if dialog(&["--error", &text], &["--error", &format!("--text={text}")]).is_none() {
        notify(None, brand::NAME, &text, 0);
    }
}

/// Whether the user agreed; no dialog program counts as no.
pub fn ask(question: &str) -> bool {
    let text = escape(question);
    dialog(
        &["--yesno", &text],
        &["--question", &format!("--text={text}")],
    ) == Some(true)
}

/// Shows a dialog with KDE's tool on KDE and GNOME's elsewhere, or whichever
/// is there. `None`: neither is.
fn dialog(kdialog: &[&str], zenity: &[&str]) -> Option<bool> {
    let kde = env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("KDE"));
    let mut tools = [("zenity", zenity), ("kdialog", kdialog)];
    if kde {
        tools.reverse();
    }
    tools.into_iter().find_map(|(tool, arguments)| {
        let status = Command::new(tool)
            .args(["--title", brand::NAME])
            .args(arguments)
            .status()
            .ok()?;
        Some(status.success())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_entry_quotes_the_name_and_the_program() {
        let entry = MenuEntry {
            icon: None,
            window_class: "class".into(),
        };
        let text = entry_text(
            "org.example.hello",
            "Hello\n\\ there",
            &entry,
            Path::new("/a b/100%/tea$cake"),
        )
        .unwrap();
        assert!(text.contains("\nName=Hello \\\\ there\n"), "{text}");
        assert!(
            text.contains(r#"Exec="/a b/100%%/tea\\$cake" --gui launch org.example.hello"#),
            "{text}"
        );
    }
}
