//! What a double-click does: read the file, pick the engine, install the app
//! if this file is new, start it.

use std::{collections::BTreeSet, path::Path};

use serde::Serialize;

use crate::app::{App, AppFile};
use crate::desktop;
use crate::engine::{self, Engine, EngineId};
use crate::error::{Code, Error, Result};
use crate::signature;
use crate::store::{Config, Record, Records, Store};

#[derive(Debug, Serialize)]
pub struct Opened {
    #[serde(flatten)]
    pub app: App,
    pub engine: EngineId,
    /// False when this file was installed before and the app only started.
    pub installed: bool,
}

pub type Found = (EngineId, Box<dyn Engine>);

/// The engines to try for a package, in order. A choice stands alone, and so
/// does the engine that already has the app, because the app's data is there.
pub fn candidates(
    package: &str,
    asked: Option<EngineId>,
    config: &Config,
    records: &Records,
    find: impl Fn(EngineId) -> Option<Box<dyn Engine>>,
) -> Result<Vec<Found>> {
    let chosen = asked.or_else(|| config.apps.get(package).copied());
    let has_app = records.get(package).map(|record| record.engine);
    if let Some(id) = chosen {
        return find(id)
            .map(|engine| vec![(id, engine)])
            .ok_or_else(|| Error::new(Code::NoEngine, format!("{} is not installed", id.label())));
    }
    if let Some((id, engine)) = has_app.and_then(|id| Some((id, find(id)?))) {
        return Ok(vec![(id, engine)]);
    }
    if let Some(id) = config.engine {
        return find(id)
            .map(|engine| vec![(id, engine)])
            .ok_or_else(|| Error::new(Code::NoEngine, format!("{} is not installed", id.label())));
    }
    let found: Vec<Found> = EngineId::ALL
        .into_iter()
        .filter_map(|id| Some((id, find(id)?)))
        .collect();
    if found.is_empty() {
        return Err(Error::new(
            Code::NoEngine,
            format!(
                "no engine to run Android apps is installed. Run: {} setup",
                crate::brand::COMMAND
            ),
        ));
    }
    Ok(found)
}

pub fn read(path: &Path, store: &Store) -> Result<AppFile> {
    AppFile::read(path, language().as_deref(), &store.scratch)
}

/// `installing` is called before an installation, which can take a while.
pub fn open(
    file: &AppFile,
    asked: Option<EngineId>,
    launch: bool,
    store: &Store,
    find: impl Fn(EngineId) -> Option<Box<dyn Engine>>,
    installing: impl Fn(&App),
) -> Result<Opened> {
    engine::check_abis(file)?;
    let launch = launch && file.app.has_window;
    let package = file.app.package.as_str();
    let _lock = store.lock()?;
    let records = store.records()?;
    let engines = candidates(package, asked, &store.config()?, &records, find)?;
    let opened = |engine, installed| Opened {
        app: file.app.clone(),
        engine,
        installed,
    };

    for (id, engine) in &engines {
        check_fixes(*id, engine.as_ref(), package, &records)?;
    }

    // The same file again. If the app was removed inside Android meanwhile,
    // its start fails and it is installed like a new one.
    if launch
        && let [(id, engine)] = &engines[..]
        && records.get(package) == Some(&Record::new(*id, engine.fixes(), file)?)
        && engine.launch(package, None).is_ok()
    {
        // it may have been deleted
        if let Some(entry) = engine.menu_entry(package) {
            desktop::add_entry(package, &file.app.label, &entry);
        }
        return Ok(opened(*id, false));
    }

    installing(&file.app);
    let signature = file.signature()?;
    let kept = store.kept()?;
    let mut failures: Vec<(EngineId, Error)> = Vec::new();
    for (index, (id, engine)) in engines.iter().enumerate() {
        let last = index + 1 == engines.len();
        // Asked before the installation: an app that was there has data.
        let was_there = !last && has(engine.as_ref(), package);
        // Android does this itself in Droidloom.
        let theirs = match engine.installed_file(package) {
            Some(there) => Some(signers(&there)),
            None => kept.get(package).cloned(),
        };
        if theirs.is_some_and(|theirs| theirs != signature.signers) {
            return Err(other_signer(&file.app));
        }
        match engine.install(file, launch) {
            Ok(()) => {
                let record = Record::new(*id, engine.fixes(), file)?;
                store.update_kept(|kept| {
                    kept.remove(package);
                })?;
                store.update(|records| {
                    records.insert(package.to_owned(), record);
                })?;
                if let Some(entry) = engine.menu_entry(package) {
                    desktop::add_entry(package, &file.app.label, &entry);
                }
                let started = if launch {
                    engine.launch(package, None)
                } else {
                    Ok(())
                };
                match started {
                    Ok(()) => {}
                    // The app closes as it starts here; try the next engine.
                    Err(error) if !last && error.code == Code::Launch => {
                        if !was_there {
                            let _ = engine.uninstall(package, false);
                        }
                        desktop::remove_entry(package);
                        store.update(|records| {
                            records.remove(package);
                        })?;
                        failures.push((*id, error));
                        continue;
                    }
                    Err(error) => {
                        // It never started, so nothing ties it to this engine.
                        if !records.contains_key(package) {
                            store.update(|records| {
                                records.remove(package);
                            })?;
                        }
                        if failures.is_empty() {
                            return Err(error);
                        }
                        failures.push((*id, error));
                        break;
                    }
                }
                return Ok(opened(*id, true));
            }
            Err(error) if error.code == Code::OtherSigner => return Err(other_signer(&file.app)),
            // Another engine can do better at these; the rest is about the
            // file or the computer.
            Err(error) if matches!(error.code, Code::Incompatible | Code::EngineStart) => {
                failures.push((*id, error));
            }
            Err(error) => return Err(error),
        }
    }
    // An engine that could install the app tells more than one that could not.
    let code = if failures.iter().any(|(_, error)| error.code == Code::Launch) {
        Code::Launch
    } else {
        failures[0].1.code
    };
    let reasons: Vec<String> = failures
        .iter()
        .map(|(id, error)| format!("{}: {error}", id.label()))
        .collect();
    Err(Error::new(
        code,
        format!(
            "{} did not {}. {}",
            file.app.label,
            if code == Code::Launch {
                "start"
            } else {
                "install"
            },
            reasons.join("\n")
        ),
    ))
}

/// An app that was installed where apps are kept apart does not start where they
/// are not, only because the right engine is gone.
pub fn check_fixes(
    id: EngineId,
    engine: &dyn Engine,
    package: &str,
    records: &Records,
) -> Result<()> {
    let needs = records
        .get(package)
        .is_some_and(|record| record.engine == id && record.fixes);
    if needs && engine.fixes() == Some(false) {
        return Err(Error::new(
            Code::NoEngine,
            format!(
                "{package} needs {} with {}'s fixes, which is not installed any more. The one \
                 that is here does not keep apps apart as well. To get it back, run: {} setup",
                id.label(),
                crate::brand::NAME,
                crate::brand::COMMAND
            ),
        ));
    }
    Ok(())
}

/// The signers of an installed app; none, which no file matches, when they
/// cannot be read.
pub fn signers(installed: &Path) -> BTreeSet<String> {
    signature::signer(installed).map_or_else(|_| BTreeSet::new(), |found| found.signers)
}

/// Whoever signed the update did not sign the app that is there, and would get
/// its data.
fn other_signer(app: &App) -> Error {
    Error::new(
        Code::OtherSigner,
        format!(
            "{} is or was installed from another signer, so this file cannot have its data. It \
             can be a copy that someone changed, or come from another store. If you trust it, \
             remove the app and its data first: {} uninstall {}",
            app.label,
            crate::brand::COMMAND,
            app.package
        ),
    )
}

fn has(engine: &dyn Engine, package: &str) -> bool {
    engine
        .installed()
        .is_ok_and(|apps| apps.iter().any(|app| app.package == package))
}

/// The desktop's language, as "de"; none for the C locale.
fn language() -> Option<String> {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))?;
    let language = locale.split(['_', '.', '@']).next()?;
    (language.len() == 2).then(|| language.to_owned())
}
