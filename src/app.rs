//! Reads an app file: a single APK, or a bundle of a base APK and its parts
//! (`.apks`, `.xapk`, `.apkm`).

use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read, Seek},
    path::{Path, PathBuf},
};

use serde::Serialize;
use tempfile::TempDir;
use zip::ZipArchive;

use crate::bundle;
use crate::error::{Code, Error, Result};
use crate::res::{self, Text};
use crate::signature::{self, Signature};

/// Manifests and string tables far above what apps ship are refused.
const MAX_MANIFEST: u64 = 16 << 20;
const MAX_TABLE: u64 = 256 << 20;
const MAX_PARTS: usize = 500;

#[derive(Clone, Debug, Serialize)]
pub struct App {
    pub package: String,
    pub label: String,
    pub version_name: Option<String>,
    pub version_code: u64,
    /// The processors its native code is for; empty when it has none.
    pub abis: BTreeSet<String>,
    /// How many files it consists of: 1 for a single APK.
    pub parts: usize,
    /// Extra game data (OBB) in the bundle.
    pub has_game_data: bool,
    /// Whether it can be started. Add-ons for other apps cannot.
    pub has_window: bool,
}

struct Part {
    split: Option<String>,
    path: PathBuf,
    abis: BTreeSet<String>,
}

/// An app file ready to install. Bundles are unpacked into a folder that goes
/// away with this value.
pub struct AppFile {
    pub app: App,
    /// The file as it was given.
    pub source: PathBuf,
    parts: Vec<Part>,
    /// Name and unpacked file.
    pub game_data: Vec<(String, PathBuf)>,
    _unpacked: Option<TempDir>,
}

impl AppFile {
    /// `scratch` is where a bundle is unpacked: bundles run to gigabytes,
    /// which a `/tmp` in memory may not hold.
    pub fn read(path: &Path, language: Option<&str>, scratch: &Path) -> Result<Self> {
        let source = fs::canonicalize(path).map_err(Error::with(
            Code::BadFile,
            format!("cannot open {}", path.display()),
        ))?;
        let mut zip = open_zip(&source)?;
        if zip.index_for_name("AndroidManifest.xml").is_some() {
            return Self::assemble(source.clone(), vec![source], Vec::new(), None, language);
        }
        fs::create_dir_all(scratch).map_err(Error::with(
            Code::General,
            format!("cannot create {}", scratch.display()),
        ))?;
        let folder = tempfile::Builder::new()
            .prefix("bundle-")
            .tempdir_in(scratch)
            .map_err(Error::with(
                Code::General,
                format!("cannot use {}", scratch.display()),
            ))?;
        let (apks, game_data) = unpack(&mut zip, &source, folder.path())?;
        Self::assemble(source, apks, game_data, Some(folder), language)
    }

    fn assemble(
        source: PathBuf,
        files: Vec<PathBuf>,
        game_data: Vec<(String, PathBuf)>,
        unpacked: Option<TempDir>,
        language: Option<&str>,
    ) -> Result<Self> {
        let bad = |message: String| Error::new(Code::BadFile, message);
        let name = source
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut base = None;
        let mut parts = Vec::new();
        for path in files {
            let (manifest, abis) = read_manifest(&path)?;
            if manifest.split.is_none() && base.replace((manifest.clone(), path.clone())).is_some()
            {
                return Err(bad(format!("{name} holds more than one app")));
            }
            parts.push((
                manifest.package,
                Part {
                    split: manifest.split,
                    path,
                    abis,
                },
            ));
        }
        let Some((manifest, base_path)) = base else {
            return Err(bad(format!(
                "{name} is only a part of an app. Get the complete app as one file (.apks, .xapk or .apkm)"
            )));
        };
        if !valid_package(&manifest.package) {
            return Err(bad(format!("{name} has an invalid package name")));
        }
        if parts
            .iter()
            .any(|(package, _)| *package != manifest.package)
        {
            return Err(bad(format!("{name} mixes parts of different apps")));
        }
        if manifest.split_required && parts.len() == 1 {
            return Err(Error::new(
                Code::Incompatible,
                format!(
                    "{name} is only the base of an app that needs its other parts. Get the complete app as one file (.apks, .xapk or .apkm)"
                ),
            ));
        }
        let table = match (&manifest.label, &manifest.version_name) {
            (Some(Text::Resource(_)), _) | (_, Some(Text::Resource(_))) => {
                read_entry(&mut open_zip(&base_path)?, "resources.arsc", MAX_TABLE).ok()
            }
            _ => None,
        };
        let resolve = |text: Option<Text>| match text? {
            Text::Literal(text) => Some(text),
            Text::Resource(id) => res::string(table.as_deref()?, id, language),
        };
        let mut parts: Vec<Part> = parts.into_iter().map(|(_, part)| part).collect();
        parts.sort_by(|a, b| a.split.cmp(&b.split));
        let app = App {
            label: resolve(manifest.label)
                .map(|l| l.trim().to_owned())
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| manifest.package.clone()),
            version_name: resolve(manifest.version_name),
            version_code: manifest.version_code,
            abis: parts.iter().flat_map(|p| p.abis.iter().cloned()).collect(),
            parts: parts.len(),
            has_game_data: !game_data.is_empty(),
            has_window: manifest.has_start,
            package: manifest.package,
        };
        Ok(Self {
            app,
            source,
            parts,
            game_data,
            _unpacked: unpacked,
        })
    }

    /// Who signed the app. Fails when any of its files is not as it was signed,
    /// or has another signer than the rest. Reads all of them, which takes a
    /// moment for a big app.
    pub fn signature(&self) -> Result<Signature> {
        let bad = |reason: &str| {
            Error::new(
                Code::BadSignature,
                format!(
                    "{} cannot be trusted: {reason}. Get it again from its maker",
                    self.app.label
                ),
            )
        };
        let mut found: Option<Signature> = None;
        for part in &self.parts {
            let signature = signature::verify(&part.path).map_err(|reason| bad(&reason))?;
            match &found {
                Some(first) if first.signers != signature.signers => {
                    return Err(bad("its parts have different signers"));
                }
                Some(_) => {}
                None => found = Some(signature),
            }
        }
        found.ok_or_else(|| bad("it has no files"))
    }

    /// The files to install for a computer that runs `abis`, best first: the
    /// base, then every part but those with code for other processors.
    pub fn files_for(&self, abis: &[&str]) -> Vec<&Path> {
        let best = abis.iter().find(|abi| self.app.abis.contains(**abi));
        self.parts
            .iter()
            .filter(|part| {
                part.split.is_none()
                    || part.abis.is_empty()
                    || best.is_some_and(|best| part.abis.contains(*best))
            })
            .map(|part| part.path.as_path())
            .collect()
    }
}

/// Android's rule for package names. Engines get the name as an argument and
/// through a shell inside Android, so nothing else may pass.
pub fn valid_package(name: &str) -> bool {
    name.len() <= 255
        && name.contains('.')
        && name.split('.').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphabetic())
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

fn open_zip(path: &Path) -> Result<ZipArchive<File>> {
    let file = File::open(path).map_err(Error::with(
        Code::BadFile,
        format!("cannot open {}", path.display()),
    ))?;
    ZipArchive::new(file).map_err(|_| {
        Error::new(
            Code::BadFile,
            format!("{} is not an Android app", path.display()),
        )
    })
}

fn read_entry<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str, limit: u64) -> Result<Vec<u8>> {
    let doing = format!("cannot read {name}");
    let entry = zip
        .by_name(name)
        .map_err(Error::with(Code::BadFile, &doing))?;
    let mut data = Vec::new();
    // The size in the archive is only a claim: count what comes out.
    entry
        .take(limit + 1)
        .read_to_end(&mut data)
        .map_err(Error::with(Code::BadFile, &doing))?;
    if data.len() as u64 > limit {
        return Err(Error::new(Code::BadFile, format!("{name} is too large")));
    }
    Ok(data)
}

fn read_manifest(path: &Path) -> Result<(res::Manifest, BTreeSet<String>)> {
    let mut zip = open_zip(path)?;
    let manifest = read_entry(&mut zip, "AndroidManifest.xml", MAX_MANIFEST)
        .ok()
        .and_then(|data| res::manifest(&data))
        .ok_or_else(|| {
            Error::new(
                Code::BadFile,
                format!("{} has no readable app manifest", path.display()),
            )
        })?;
    let abis = zip
        .file_names()
        .filter_map(|name| {
            let (abi, file) = name.strip_prefix("lib/")?.split_once('/')?;
            file.ends_with(".so").then(|| abi.to_owned())
        })
        .collect();
    Ok((manifest, abis))
}

type Unpacked = (Vec<PathBuf>, Vec<(String, PathBuf)>);

fn unpack(zip: &mut ZipArchive<File>, source: &Path, folder: &Path) -> Result<Unpacked> {
    let doing = format!("cannot unpack {}", source.display());
    let (mut apks, mut game_data) = (Vec::new(), Vec::new());
    let toc = read_entry(zip, "toc.pb", MAX_MANIFEST).unwrap_or_default();
    let wanted = bundle::parts(&toc);
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(Error::with(Code::BadFile, &doing))?;
        if wanted.as_ref().is_some_and(|w| !w.contains(entry.name())) {
            continue;
        }
        let name = entry
            .name()
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_owned();
        let lower = name.to_ascii_lowercase();
        let apk = lower.ends_with(".apk");
        if !apk && !lower.ends_with(".obb") {
            continue;
        }
        if apks.len() + game_data.len() == MAX_PARTS {
            return Err(Error::new(
                Code::BadFile,
                format!("{doing}: too many parts"),
            ));
        }
        // The archive's own names never become paths.
        let path = folder.join(format!("{i}.{}", if apk { "apk" } else { "obb" }));
        let mut out = File::create_new(&path).map_err(Error::with(Code::General, &doing))?;
        io::copy(&mut entry, &mut out).map_err(Error::with(Code::BadFile, &doing))?;
        if apk {
            apks.push(path);
        } else if name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        {
            game_data.push((name, path));
        }
    }
    if apks.is_empty() {
        return Err(Error::new(
            Code::BadFile,
            format!("{} is not an Android app", source.display()),
        ));
    }
    Ok((apks, game_data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_follow_android() {
        for good in ["org.videolan.vlc", "a.B_1", "com.x2.y"] {
            assert!(valid_package(good), "{good}");
        }
        for bad in [
            "",
            "vlc",
            "a..b",
            ".a.b",
            "a.1b",
            "a.b;reboot",
            "a.b c",
            "--x.y",
            "a.b/c",
        ] {
            assert!(!valid_package(bad), "{bad}");
        }
    }
}
