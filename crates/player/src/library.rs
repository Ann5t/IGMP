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
fn read_manifest(store: &Store, release: &Release, cancel: &Cancel) -> Result<Manifest> {
    let path = store.blob(&release.manifest, true, cancel)?;
    let data = read_file(&path, 1024 * 1024)?;
    if crate::catalog::hash(&data) != release.manifest.sha256 {
        return Err(Error::Integrity);
    }
    let manifest: Manifest = serde_json::from_slice(&data)?;
    manifest.validate(release, &store.config().origins)?;
    Ok(manifest)
}

struct Preview {
    manifest: Manifest,
    webp: bool,
}

impl Offer {
    // An app replacement can remove files the prior version had not yet
    // copied. The newer local bundle must explicitly name this exact manifest.
    // Never fetch an update, load its code, change consent or switch the slot.
    fn preview(&self, cancel: &Cancel) -> Option<Preview> {
        if !self.pinned || self.store.channel().is_some() {
            return None;
        }
        let current = self.store.cached().ok()?;
        let newer = current.catalog().latest(&self.release.id)?;
        if newer.revision <= self.release.revision
            || !newer.declares("preview-fallback-1")
            || newer.terms() != self.release.terms()
        {
            return None;
        }
        let manifest = read_manifest(&self.store, newer, cancel).ok()?;
        manifest
            .preview_for
            .contains(&self.release.manifest.sha256)
            .then(|| Preview {
                manifest,
                webp: newer.declares("webp-art-1"),
            })
    }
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
        let manifest = read_manifest(&self.store, &self.release, cancel)?;
        let preview = self.preview(cancel);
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
            preview,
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
    preview: Option<Preview>,
}

fn missing(error: &Error) -> bool {
    matches!(error, Error::Missing)
        || matches!(error, Error::Io(e) if e.kind() == std::io::ErrorKind::NotFound)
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
        let (path, webp) = match self.store.blob(blob, fetch, cancel) {
            Ok(path) => (path, self.release.declares("webp-art-1")),
            Err(e) if missing(&e) => {
                let Some((pair, webp)) = self
                    .preview
                    .as_ref()
                    .and_then(|p| p.manifest.artwork.get(key).map(|art| (art, p.webp)))
                else {
                    return Err(e);
                };
                let file = if tall { &pair.tall } else { &pair.wide };
                (self.store.blob(file, fetch, cancel)?, webp)
            }
            Err(e) => return Err(e),
        };
        check_artwork(&path, webp)?;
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
        self.resolve_media(key, fetch, cancel).map(|(path, _)| path)
    }
    pub(crate) fn resolve_media(
        &self,
        key: &str,
        fetch: bool,
        cancel: &Cancel,
    ) -> Result<(PathBuf, Format)> {
        cancel.check()?;
        let a = self.asset(key)?;
        let path = match &a.source {
            Source::Library { file } => match self.store.blob(file, fetch, cancel) {
                Err(e) if missing(&e) && matches!(a.format, Format::Wave | Format::Pcm) => {
                    let Some(Asset {
                        source: Source::Library { file },
                        format: Format::Score,
                        ..
                    }) = self
                        .preview
                        .as_ref()
                        .and_then(|p| p.manifest.assets.get(key))
                    else {
                        return Err(e);
                    };
                    return Ok((self.store.blob(file, fetch, cancel)?, Format::Score));
                }
                result => result,
            },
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
        }?;
        Ok((path, a.format))
    }
}

/// Reject oversized input before UI decoding. WebP is restricted to a single
/// opaque VP8 key frame, with no animation, metadata, or secondary chunks.
pub fn check_artwork(path: &Path, webp: bool) -> Result<()> {
    use std::io::Read;
    let mut file = fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut header = [0; 30];
    file.read_exact(&mut header)?;
    check_dimensions(&header, size, webp)
}

fn check_dimensions(b: &[u8; 30], size: u64, webp: bool) -> Result<()> {
    let (w, h) = if &b[..8] == b"\x89PNG\r\n\x1a\n" && &b[12..16] == b"IHDR" {
        (
            u32::from_be_bytes(b[16..20].try_into().unwrap()),
            u32::from_be_bytes(b[20..24].try_into().unwrap()),
        )
    } else if webp
        && &b[..4] == b"RIFF"
        && &b[8..16] == b"WEBPVP8 "
        && b[20] & 1 == 0
        && b[23..26] == [0x9d, 1, 0x2a]
    {
        let le32 = |start| u32::from_le_bytes(b[start..start + 4].try_into().unwrap()) as u64;
        if le32(4) + 8 != size || le32(16) < 10 || le32(16).next_multiple_of(2) + 20 != size {
            return Err(Error::Invalid("WebP container"));
        }
        (
            u16::from_le_bytes([b[26], b[27]]) as u32,
            u16::from_le_bytes([b[28], b[29]]) as u32,
        )
    } else {
        return Err(Error::Invalid("artwork format"));
    };
    if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 8_000_000 {
        return Err(Error::Invalid("artwork size"));
    }
    Ok(())
}

#[test]
fn only_an_explicit_local_successor_can_fill_missing_preview_media() {
    use crate::fixtures::Lab;
    use serde_json::json;
    let lab = Lab::new();
    let c = Cancel::default();
    let mut profile = Profile::default();
    let mut first = lab.release("demo", 1, 1);
    let mut old: Manifest =
        serde_json::from_slice(&fs::read(lab.location(&first.manifest)).unwrap()).unwrap();
    let mut png = [0; 30];
    png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    png[12..16].copy_from_slice(b"IHDR");
    png[19] = 64;
    png[23] = 64;
    let previous_art = lab.blob(&png);
    old.artwork.insert(
        "room".into(),
        crate::catalog::Artwork {
            glyph: Default::default(),
            wide: previous_art.clone(),
            tall: previous_art.clone(),
        },
    );
    first.manifest = lab.blob(&serde_json::to_vec(&old).unwrap());
    let index = lab.index(1, vec![first.clone()]);
    let pack = lab
        .store
        .offer(&index, &profile, "demo", Target::Play)
        .unwrap()
        .prepare(first.terms().as_deref(), &c)
        .unwrap();
    profile.commit(&pack, pack.settings(), None).unwrap();
    let Source::Library { file: audio } = &old.assets["song"].source else {
        unreachable!()
    };
    let old_file = lab.location(audio);
    let old_bytes = fs::read(&old_file).unwrap();
    fs::remove_file(lab.location(&previous_art)).unwrap();
    fs::remove_file(&old_file).unwrap();
    png[19] = 96;
    let new_art = lab.blob(&png);
    let score = lab.blob(
        &serde_json::to_vec(&json!({"frames":48000,"gain":0.5,"events":[
            {"at":0,"length":48000,"voice":{"tone":{"step":0.1,"volume":0.5,"bright":0.2}}}
        ]}))
        .unwrap(),
    );
    let successor = |revision, terms, digest: String| {
        let mut release = lab.release("demo", revision, terms);
        release
            .required
            .extend(["score-1".into(), "preview-fallback-1".into()]);
        let mut next = old.clone();
        next.revision = revision;
        next.preview_for = vec![digest];
        let asset = next.assets.get_mut("song").unwrap();
        asset.format = Format::Score;
        asset.source = Source::Library {
            file: score.clone(),
        };
        next.artwork.get_mut("room").unwrap().tall = new_art.clone();
        release.manifest = lab.blob(&serde_json::to_vec(&next).unwrap());
        lab.publish(revision as u64, vec![release], vec![]);
        let index = lab.store.startup_index().unwrap();
        lab.store
            .offer(&index, &profile, "demo", Target::Play)
            .unwrap()
            .prepare(None, &c)
            .unwrap()
    };
    let prior = first.manifest.sha256;
    for rejected in [
        successor(2, 1, "a".repeat(64)),
        successor(3, 2, prior.clone()),
    ] {
        assert!(rejected.artwork("room", true, true, &c).is_err());
        assert!(rejected.resolve("song", true, &c).is_err());
    }
    let pinned = successor(4, 1, prior);
    assert_eq!(pinned.release().revision, 1);
    assert!(pinned.artwork("room", false, true, &c).is_err());
    assert!(
        pinned
            .artwork("room", true, true, &c)
            .unwrap()
            .ends_with(&new_art.sha256)
    );
    assert!(matches!(
        pinned.resolve("song", false, &c),
        Err(Error::Missing)
    ));
    fs::write(&old_file, b"bad").unwrap();
    assert!(matches!(
        pinned.resolve("song", true, &c),
        Err(Error::Integrity)
    ));
    fs::remove_file(&old_file).unwrap();
    let (f, fmt) = pinned.resolve_media("song", true, &c).unwrap();
    assert!(f.ends_with(&score.sha256));
    assert_eq!(fmt, Format::Score);
    assert_eq!(
        pinned.resolve_media("song", false, &c).unwrap().1,
        Format::Score
    );
    fs::write(&old_file, old_bytes).unwrap();
    assert_eq!(
        pinned.resolve_media("song", true, &c).unwrap().1,
        Format::Pcm
    );
    assert_eq!(lab.store.stats().external, 0);
}

#[test]
fn artwork_is_bounded_for_old_png_and_opted_in_static_webp() {
    let mut b = [0; 30];
    b[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    b[12..16].copy_from_slice(b"IHDR");
    b[19] = 64;
    b[23] = 64;
    check_dimensions(&b, 128, false).unwrap();
    b[16] = 255;
    assert!(check_dimensions(&b, 128, true).is_err());
    let mut b = [0; 30];
    b[..4].copy_from_slice(b"RIFF");
    b[4] = 120;
    b[8..16].copy_from_slice(b"WEBPVP8 ");
    b[16] = 107;
    b[23..26].copy_from_slice(&[0x9d, 1, 0x2a]);
    for (w, h, ok) in [
        (1672u16, 941u16, true),
        (0, 35, false),
        (4097, 10, false),
        (4096, 2048, false),
    ] {
        b[26..28].copy_from_slice(&w.to_le_bytes());
        b[28..30].copy_from_slice(&h.to_le_bytes());
        assert_eq!(check_dimensions(&b, 128, true).is_ok(), ok);
    }
    b[26..30].copy_from_slice(&[64, 0, 64, 0]);
    assert!(check_dimensions(&b, 128, false).is_err());
    assert!(check_dimensions(&b, 127, true).is_err());
    b[15] = b'X';
    assert!(check_dimensions(&b, 128, true).is_err());
}
