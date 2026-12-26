//! Errors with a stable code: other programs read `code` and the exit status.

use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Code {
    /// Something not covered below, such as an unwritable folder.
    General,
    /// The file is missing or is not an Android app.
    BadFile,
    /// No engine is installed, or the one asked for is not.
    NoEngine,
    /// The engine did not start.
    EngineStart,
    /// The engine refused or failed the installation.
    Install,
    /// The app has no code for this computer, or parts of it are missing.
    Incompatible,
    /// The app is installed but did not start.
    Launch,
    /// The app is not installed.
    NotInstalled,
    /// The file is not signed, or was changed after that.
    BadSignature,
    /// The installed app is signed by someone else.
    OtherSigner,
}

impl Code {
    /// The exit status. 2 is left to usage errors, which clap reports.
    pub fn exit(self) -> u8 {
        match self {
            Code::General => 1,
            Code::BadFile => 3,
            Code::NoEngine => 4,
            Code::EngineStart => 5,
            Code::Install => 6,
            Code::Incompatible => 7,
            Code::Launch => 8,
            Code::NotInstalled => 9,
            Code::BadSignature => 10,
            Code::OtherSigner => 11,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Code::General => "general",
            Code::BadFile => "bad_file",
            Code::NoEngine => "no_engine",
            Code::EngineStart => "engine_start",
            Code::Install => "install",
            Code::Incompatible => "incompatible",
            Code::Launch => "launch",
            Code::NotInstalled => "not_installed",
            Code::BadSignature => "bad_signature",
            Code::OtherSigner => "other_signer",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Error {
    pub code: Code,
    pub message: String,
}

impl Error {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// For `map_err`: puts what was being done before the reason.
    pub fn with<E: fmt::Display>(code: Code, doing: impl fmt::Display) -> impl FnOnce(E) -> Self {
        move |reason| Self::new(code, format!("{doing}: {reason}"))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
