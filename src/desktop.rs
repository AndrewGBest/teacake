//! Messages on the desktop for a start without a terminal: notifications for
//! progress, a dialog for errors and questions. Uses the desktop's own tools
//! and does without them when they are missing.

use std::process::{Command, Stdio};

use crate::brand;
use crate::error::{Code, Error, Result};

const MIME_TYPES: [&str; 2] = [
    "application/vnd.android.package-archive",
    "application/vnd.teacake.app-bundle",
];

/// Makes the installed desktop entry the user's default for app files.
pub fn register() -> Result<()> {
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
    let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("KDE"));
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
