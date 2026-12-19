//! Selection, consent and persistence. An offer has no executable content.
//! A receipt points to the exact verified catalog, even after a refresh.
use crate::{
    Error, Result,
    catalog::{Asset, Format, Manifest, Program, Release, STATE_LIMIT, Source, safe_id},
    store::{Cancel, Index, Store, atomic, read_file},
};
use igmp_protocol::Settings;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Slot {
    pub revision: u32,
    receipt: String,
    consent: Option<String>,
    pub save_version: u32,
    pub state: Option<String>,
    pub settings: Settings,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Installation {
    pub current: Slot,
    pub previous: Option<Slot>,
}
/// A local import carries preferences or state, never an installation receipt
/// or consent. The first successful activation consumes only that pack's import.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialState {
    pub save_version: u32,
    pub settings: Settings,
    pub state: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Profile {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pending: BTreeMap<String, InitialState>,
    pub active: Option<String>,
    pub installed: BTreeMap<String, Installation>,
    pub volume: Option<u8>,
    pub effects: Option<u8>,
    pub zh: Option<bool>,
    #[serde(default)]
    pub auto_open: bool,
    pub keep_open: Option<bool>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Prefer an installed or included version, then the latest compatible.
    Play,
    Update,
    Rollback,
}

impl Profile {
    pub fn load(store: &Store) -> Result<Self> {
        let path = store.root().join("profile.json");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let profile: Self = serde_json::from_slice(&read_file(&path, 4 * 1024 * 1024)?)?;
        if profile.installed.keys().any(|v| !safe_id(v))
            || profile.pending.iter().any(|(id, seed)| {
                !safe_id(id)
                    || profile.installed.contains_key(id)
                    || seed.state.as_ref().is_some_and(|v| v.len() > STATE_LIMIT)
            })
            || profile.active.as_ref().is_some_and(|id| {
                !profile.installed.contains_key(id) && !profile.pending.contains_key(id)
            })
        {
            return Err(Error::Invalid("profile"));
        }
        Ok(profile)
    }
    pub fn save(&self, store: &Store) -> Result<()> {
        let data = serde_json::to_vec(self)?;
        if data.len() > 4 * 1024 * 1024 {
            return Err(Error::Budget);
        }
        atomic(&store.root().join("profile.json"), &data)?;
        Ok(())
    }
    /// Commit after output confirmation. Validation, migration, decoding and
    /// trial playback happen against a copy, never against the saved slot.
    pub(crate) fn commit(
        &mut self,
        package: &Package,
        settings: &Settings,
        state: Option<&str>,
    ) -> Result<()> {
        let latest = package.store.cached()?;
        latest
            .catalog
            .check_activation(&package.release, package.pinned)?;
        if state.is_some_and(|s| s.len() > STATE_LIMIT) {
            return Err(Error::Budget);
        }
        let mut next = self.clone();
        let id = &package.release.id;
        let slot = Slot {
            revision: package.release.revision,
            receipt: package.index.receipt.clone(),
            consent: package.release.terms(),
            save_version: package.manifest.save_version,
            state: if package.manifest.save_version == 0 {
                None
            } else {
                state.map(String::from)
            },
            settings: settings.clone(),
        };
        let previous = next.installed.remove(id).and_then(|old| {
            if old.current.revision == slot.revision {
                old.previous
            } else {
                Some(old.current)
            }
        });
        next.installed.insert(
            id.clone(),
            Installation {
                current: slot,
                previous,
            },
        );
        next.pending.remove(id);
        next.active = Some(id.clone());
        next.save(&package.store)?;
        *self = next;
        Ok(())
    }
    pub(crate) fn checkpoint(
        &mut self,
        package: &Package,
        settings: &Settings,
        state: Option<&str>,
    ) -> Result<()> {
        let Some(pair) = self.installed.get_mut(&package.release.id) else {
            return Err(Error::Cancelled);
        };
        let slot = &mut pair.current;
        if slot.revision != package.release.revision || slot.receipt != package.index.receipt {
            return Err(Error::Cancelled);
        }
        if state.is_some_and(|s| s.len() > STATE_LIMIT) {
            return Err(Error::Budget);
        }
        let state = if package.manifest.save_version == 0 {
            None
        } else {
            state
        };
        if slot.state.as_deref() == state && &slot.settings == settings {
            return Ok(());
        }
        let before = slot.clone();
        slot.state = state.map(String::from);
        slot.settings = settings.clone();
        if let Err(e) = self.save(&package.store) {
            self.installed.get_mut(&package.release.id).unwrap().current = before;
            return Err(e);
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct Offer {
    store: Store,
    index: Index,
    release: Release,
    pub(crate) pinned: bool,
    from: Option<Slot>,
    imported: Option<InitialState>,
}
impl Store {
    pub fn offer(&self, index: &Index, profile: &Profile, id: &str, mode: Target) -> Result<Offer> {
        if !safe_id(id) {
            return Err(Error::Invalid("soundscape id"));
        }
        let installed = profile.installed.get(id);
        let prior = installed.map(|i| &i.current);
        let pinned = match mode {
            Target::Rollback => Some(
                installed
                    .and_then(|i| i.previous.as_ref())
                    .ok_or(Error::Missing)?,
            ),
            Target::Play => prior,
            Target::Update => None,
        };
        let (signed, release) = if let Some(slot) = pinned {
            let saved = self.receipt(&slot.receipt)?;
            let release = saved
                .catalog
                .releases
                .iter()
                .find(|r| r.id == id && r.revision == slot.revision)
                .cloned()
                .ok_or(Error::Integrity)?;
            if !index.catalog.allows(&release) {
                return Err(Error::Incompatible);
            }
            (saved, release)
        } else {
            let r = (mode == Target::Play)
                .then(|| self.included(index, id))
                .flatten()
                .or_else(|| index.catalog.latest(id))
                .ok_or(Error::Incompatible)?;
            if prior.is_some_and(|p| p.revision >= r.revision) {
                return Err(Error::Incompatible);
            }
            (index.clone(), r.clone())
        };
        Ok(Offer {
            store: self.clone(),
            index: signed,
            release,
            pinned: pinned.is_some(),
            from: pinned.or(prior).cloned(),
            imported: profile.pending.get(id).cloned(),
        })
    }
}
impl Offer {
    pub fn release(&self) -> &Release {
        &self.release
    }
    pub fn needs_consent(&self) -> bool {
        self.release.notice.is_some()
            && self.from.as_ref().and_then(|s| s.consent.as_ref()) != self.release.terms().as_ref()
    }
    /// The UI returns the fingerprint it actually presented, not a global bool.
    pub fn prepare(self, confirmed: Option<&str>, cancel: &Cancel) -> Result<Arc<Package>> {
        cancel.check()?;
        if self.needs_consent() && confirmed != self.release.terms().as_deref() {
            return Err(Error::Consent);
        }
        let index = self
            .store
            .remember(&self.index, &self.release, self.pinned)?;
        let path = self.store.blob(&self.release.manifest, true, cancel)?;
        let data = read_file(&path, 1024 * 1024)?;
        if crate::catalog::hash(&data) != self.release.manifest.sha256 {
            return Err(Error::Integrity);
        }
        let manifest: Manifest = serde_json::from_slice(&data)?;
        manifest.validate(&self.release, &self.store.config().origins)?;
        let old = self
            .from
            .map(|s| InitialState {
                state: s.state,
                settings: s.settings,
                save_version: s.save_version,
            })
            .or(self.imported)
            .unwrap_or_default();
        if old.state.is_some()
            && (old.state.as_ref().is_some_and(|s| s.len() > STATE_LIMIT)
                || (old.save_version != manifest.save_version
                    && !manifest.reads.contains(&old.save_version)))
        {
            return Err(Error::Save);
        }
        let settings = manifest.normalize(&old.settings);
        let dir = self.store.root().join("imports").join(&self.release.id);
        if manifest
            .assets
            .values()
            .any(|a| matches!(a.source, Source::Folder | Source::Import { .. }))
        {
            fs::create_dir_all(&dir)?;
        }
        let module = if let Program::Wasm { file } = &manifest.program {
            let bytes = read_file(
                &self.store.blob(file, true, cancel)?,
                crate::runtime::MAX_MODULE,
            )?;
            if crate::catalog::hash(&bytes) != file.sha256 {
                return Err(Error::Integrity);
            }
            Some(bytes)
        } else {
            None
        };
        cancel.check()?;
        Ok(Arc::new(Package {
            store: self.store,
            index,
            release: self.release,
            pinned: self.pinned,
            manifest,
            module,
            settings,
            state: old.state,
            imports: dir,
        }))
    }
}

pub struct Package {
    pub(crate) store: Store,
    pub(crate) index: Index,
    pub(crate) release: Release,
    pub(crate) pinned: bool,
    pub(crate) manifest: Manifest,
    pub(crate) module: Option<Vec<u8>>,
    pub(crate) state: Option<String>,
    pub(crate) settings: Settings,
    imports: PathBuf,
}
impl Package {
    pub fn release(&self) -> &Release {
        &self.release
    }
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
    pub fn imports(&self) -> &Path {
        &self.imports
    }
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    pub fn artwork(&self, key: &str, tall: bool, fetch: bool, cancel: &Cancel) -> Result<PathBuf> {
        let pair = self.manifest.artwork.get(key).ok_or(Error::Missing)?;
        let blob = if tall { &pair.tall } else { &pair.wide };
        let path = self.store.blob(blob, fetch, cancel)?;
        // Reject images with unreasonable decode sizes before handing to the UI.
        use std::io::Read;
        let mut header = [0; 24];
        fs::File::open(&path)?.read_exact(&mut header)?;
        let w = u32::from_be_bytes(header[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(header[20..24].try_into().unwrap());
        if &header[..8] != b"\x89PNG\r\n\x1a\n"
            || &header[12..16] != b"IHDR"
            || w == 0
            || h == 0
            || w > 4096
            || h > 4096
            || w * h > 8_000_000
        {
            return Err(Error::Invalid("artwork size"));
        }
        Ok(path)
    }
    pub fn asset(&self, key: &str) -> Result<&Asset> {
        self.manifest
            .assets
            .get(key)
            .ok_or(Error::Invalid("asset reference"))
    }
    /// An explicit package directory is the only local import boundary.
    /// Never follow a symlink supplied inside it.
    fn imported(&self, path: PathBuf, fmt: Format) -> Result<PathBuf> {
        let meta = path.symlink_metadata().map_err(|_| Error::Missing)?;
        if !meta.is_file()
            || meta.len() == 0
            || meta.len() > 256 * 1024 * 1024
            || (matches!(fmt, Format::Pcm | Format::Prepared)
                && (meta.len() > 24 * 1024 * 1024 || meta.len() % 2 != 0))
        {
            return Err(Error::Missing);
        }
        Ok(path)
    }
    pub fn resolve(&self, key: &str, fetch: bool, cancel: &Cancel) -> Result<PathBuf> {
        cancel.check()?;
        let a = self.asset(key)?;
        match &a.source {
            Source::Library { file } => self.store.blob(file, fetch, cancel),
            Source::Object { origin, sha1, size } => {
                self.store.object(origin, sha1, *size, fetch, cancel)
            }
            Source::Import { name } => self.imported(self.imports.join(name), a.format),
            Source::Folder => {
                let candidates = fs::read_dir(&self.imports)?
                    .take(1024)
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.extension().and_then(|s| s.to_str()).is_some_and(|s| {
                            matches!(
                                s.to_ascii_lowercase().as_str(),
                                "ogg" | "mp3" | "wav" | "flac"
                            )
                        })
                    })
                    .filter_map(|p| self.imported(p, a.format).ok())
                    .collect::<Vec<_>>();
                if candidates.is_empty() {
                    Err(Error::Missing)
                } else {
                    Ok(candidates[fastrand::usize(..candidates.len())].clone())
                }
            }
        }
    }
}
