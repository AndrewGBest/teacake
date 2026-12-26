//! Engines run the apps. Each is a separate program; this drives it through
//! its command line.

mod apk_starter;
mod droidloom;

use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use crate::app::AppFile;
use crate::error::{Code, Error, Result};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum EngineId {
    /// Real Android in Linux namespaces. Runs the most apps.
    Droidloom,
    /// Android Translation Layer, without an Android system. Light, and needs
    /// no administrator.
    ApkStarter,
}

/// An app as an engine lists it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Installed {
    pub package: String,
    pub label: String,
}

/// Which engine it is, for programs that have to know what they get.
#[derive(Debug, Default, Serialize)]
pub struct State {
    pub version: Option<String>,
    /// The exact build, for a Flatpak: its commit.
    pub build: Option<String>,
    /// Whether it has Teacake's fixes. None for engines that need none.
    pub fixes: Option<bool>,
    /// Whether it is the build that belongs to this version of Teacake; if not,
    /// `setup` installs that. None when no build belongs to it.
    pub matches: Option<bool>,
}

/// What the desktop's menu needs to know about an installed app.
pub struct MenuEntry {
    pub icon: Option<PathBuf>,
    /// How the desktop recognises the app's windows.
    pub window_class: String,
}

pub trait Engine {
    /// Installs or updates the app.
    fn install(&self, file: &AppFile, launch: bool) -> Result<()>;
    /// Starts an installed app and returns once the engine has taken it.
    fn launch(&self, package: &str, link: Option<&str>) -> Result<()>;
    fn uninstall(&self, package: &str, keep_data: bool) -> Result<()>;
    fn installed(&self) -> Result<Vec<Installed>>;
    /// The installed app's own file, for an engine that leaves it to this
    /// program to compare the signers of an update.
    fn installed_file(&self, _package: &str) -> Option<PathBuf> {
        None
    }
    /// Whether it has Teacake's fixes. None for engines that need none.
    fn fixes(&self) -> Option<bool> {
        None
    }
    fn state(&self) -> State;
    /// The menu entry to make for an installed app; none when the engine
    /// makes it.
    fn menu_entry(&self, _package: &str) -> Option<MenuEntry> {
        None
    }
}

impl EngineId {
    /// In the order they are tried.
    pub const ALL: [EngineId; 2] = [EngineId::Droidloom, EngineId::ApkStarter];

    pub fn label(self) -> &'static str {
        match self {
            EngineId::Droidloom => "Droidloom",
            EngineId::ApkStarter => "APK Starter",
        }
    }

    /// The engine, when this computer has it.
    pub fn find(self) -> Option<Box<dyn Engine>> {
        match self {
            EngineId::Droidloom => droidloom::find().map(|e| Box::new(e) as Box<dyn Engine>),
            EngineId::ApkStarter => apk_starter::find().map(|e| Box::new(e) as Box<dyn Engine>),
        }
    }

    /// `official` takes the engine as its makers publish it.
    pub fn setup(self, official: bool) -> Result<()> {
        match self {
            EngineId::Droidloom => droidloom::setup(),
            EngineId::ApkStarter => apk_starter::setup(official),
        }
    }
}

/// The processors whose code runs here, best first. On x86 both engines bring
/// a translator for 64-bit ARM; neither runs 32-bit code.
pub fn abis() -> &'static [&'static str] {
    match env::consts::ARCH {
        "x86_64" => &["x86_64", "arm64-v8a"],
        "aarch64" => &["arm64-v8a"],
        _ => &[],
    }
}

/// Refuses an app that has native code but none for this computer.
pub fn check_abis(file: &AppFile) -> Result<()> {
    let app = &file.app;
    if app.abis.is_empty() || abis().iter().any(|abi| app.abis.contains(*abi)) {
        return Ok(());
    }
    let has: Vec<&str> = app.abis.iter().map(String::as_str).collect();
    let only_32_bit = has
        .iter()
        .all(|abi| ["armeabi", "armeabi-v7a", "x86", "mips"].contains(abi));
    let reason = if only_32_bit {
        "it only has code for 32-bit processors".to_owned()
    } else {
        format!("it only has code for {}", has.join(", "))
    };
    Err(Error::new(
        Code::Incompatible,
        format!("{} cannot run on this computer: {reason}", app.label),
    ))
}

/// A program on `PATH`.
fn program(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

fn output(command: &mut Command, code: Code) -> Result<Output> {
    let name = Path::new(command.get_program()).display().to_string();
    command
        .stdin(Stdio::null())
        .output()
        .map_err(Error::with(code, format!("cannot run {name}")))
}

/// What a failed command said, shortened to its last lines.
fn said(output: &Output) -> String {
    let text = [&output.stderr[..], &output.stdout[..]]
        .map(|bytes| String::from_utf8_lossy(bytes).trim().to_owned())
        .into_iter()
        .find(|text| !text.is_empty())
        .unwrap_or_else(|| output.status.to_string());
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(4)..].join("\n")
}
