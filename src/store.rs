//! What is remembered between runs: the engine choices (configuration) and
//! which engine has which app (state). Both are small JSON files.

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::app::AppFile;
use crate::brand;
use crate::engine::EngineId;
use crate::error::{Code, Error, Result};

/// What the user chose.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    /// The engine for every app without a choice of its own.
    pub engine: Option<EngineId>,
    pub apps: BTreeMap<String, EngineId>,
}

/// The app file last installed for a package.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Record {
    pub engine: EngineId,
    version_code: u64,
    size: u64,
    modified_ns: u128,
    /// Whether the engine had Teacake's fixes, which keep apps apart. The app
    /// then never starts in one without them.
    #[serde(default)]
    pub fixes: bool,
}

impl Record {
    pub fn new(engine: EngineId, fixes: Option<bool>, file: &AppFile) -> Result<Self> {
        let metadata = fs::metadata(&file.source).map_err(Error::with(
            Code::BadFile,
            format!("cannot open {}", file.source.display()),
        ))?;
        let modified = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        Ok(Self {
            engine,
            version_code: file.app.version_code,
            size: metadata.len(),
            modified_ns: modified.map_or(0, |t| t.as_nanos()),
            fixes: fixes == Some(true),
        })
    }
}

pub type Records = BTreeMap<String, Record>;
/// The signers of apps that were removed while their data was kept.
pub type Kept = BTreeMap<String, BTreeSet<String>>;

pub struct Store {
    config: PathBuf,
    state: PathBuf,
    kept: PathBuf,
    /// Where bundles are unpacked.
    pub scratch: PathBuf,
}

impl Store {
    pub fn from_env() -> Result<Self> {
        let folder = |variable: &str, fallback: &str| {
            let absolute = |name| {
                env::var_os(name)
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
            };
            absolute(variable)
                .or_else(|| absolute("HOME").map(|home| home.join(fallback)))
                .map(|folder| folder.join(brand::COMMAND))
                .ok_or_else(|| Error::new(Code::General, "HOME is not set"))
        };
        Ok(Self {
            config: folder("XDG_CONFIG_HOME", ".config")?.join("config.json"),
            state: folder("XDG_STATE_HOME", ".local/state")?.join("apps.json"),
            kept: folder("XDG_STATE_HOME", ".local/state")?.join("kept-data.json"),
            scratch: folder("XDG_CACHE_HOME", ".cache")?,
        })
    }

    pub fn config(&self) -> Result<Config> {
        load(&self.config)
    }

    pub fn save_config(&self, config: &Config) -> Result<()> {
        save(&self.config, config)
    }

    pub fn records(&self) -> Result<Records> {
        load(&self.state)
    }

    /// Held while an app is installed or removed, so that two double-clicks
    /// do not install twice or lose each other's record.
    pub fn lock(&self) -> Result<File> {
        let path = self.state.with_extension("lock");
        let failed = || Error::with(Code::General, format!("cannot lock {}", path.display()));
        create_folder(&path)?;
        let file = File::create(&path).map_err(failed())?;
        file.lock().map_err(failed())?;
        Ok(file)
    }

    /// Changes the records; call it with the lock held.
    pub fn update(&self, change: impl FnOnce(&mut Records)) -> Result<()> {
        let mut records = self.records()?;
        change(&mut records);
        save(&self.state, &records)
    }

    pub fn kept(&self) -> Result<Kept> {
        load(&self.kept)
    }

    /// Changes whose data is kept; call it with the lock held.
    pub fn update_kept(&self, change: impl FnOnce(&mut Kept)) -> Result<()> {
        let mut kept = self.kept()?;
        let before = kept.clone();
        change(&mut kept);
        if kept == before {
            return Ok(());
        }
        save(&self.kept, &kept)
    }
}

fn load<T: Default + DeserializeOwned>(path: &Path) -> Result<T> {
    match fs::read(path) {
        Ok(data) => serde_json::from_slice(&data).map_err(Error::with(
            Code::General,
            format!("{} is damaged; fix or remove it", path.display()),
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(Error::new(
            Code::General,
            format!("cannot read {}: {error}", path.display()),
        )),
    }
}

fn save(path: &Path, value: &impl Serialize) -> Result<()> {
    create_folder(path)?;
    let data =
        serde_json::to_vec_pretty(value).map_err(Error::with(Code::General, "cannot save"))?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, data)
        .and_then(|()| fs::rename(&temporary, path))
        .map_err(Error::with(
            Code::General,
            format!("cannot save {}", path.display()),
        ))
}

fn create_folder(file: &Path) -> Result<()> {
    let folder = file.parent().unwrap_or(file);
    fs::create_dir_all(folder).map_err(Error::with(
        Code::General,
        format!("cannot create {}", folder.display()),
    ))
}
