//! Content-addressed library transport. All calls are blocking by design and
//! belong on a preparation worker. There is no networking in the guest ABI.
use crate::{
    Error, Result,
    catalog::{Blob, CATALOG_LIMIT, Catalog, Release, hash, unhex, valid_hash},
};
use sha1::{Digest, Sha1};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

mod download;

#[derive(Default)]
struct Signal {
    cancelled: AtomicBool,
    gate: Mutex<()>,
    wake: Condvar,
}
#[derive(Clone, Default)]
pub struct Cancel(Arc<Signal>);
impl Cancel {
    pub fn cancel(&self) {
        let _guard = self.0.gate.lock().unwrap_or_else(|e| e.into_inner());
        self.0.cancelled.store(true, Ordering::Release);
        self.0.wake.notify_all();
    }
    /// Only preparation workers sleep here. Switching or stopping wakes
    /// them immediately, including during a long delay between retries.
    pub(crate) fn wait(&self, delay: Duration) -> Result<()> {
        let guard = self.0.gate.lock().map_err(|_| Error::Cancelled)?;
        let _wait = self
            .0
            .wake
            .wait_timeout_while(guard, delay, |_| self.check().is_ok())
            .map_err(|_| Error::Cancelled)?;
        self.check()
    }
    pub fn check(&self) -> Result<()> {
        if self.0.cancelled.load(Ordering::Acquire) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Platform-owned, read-only files (for example the contents of an APK).
/// Only the store supplies paths. Signatures, lengths, hashes, consent and
/// cancellation still go through the ordinary catalog and blob checks.
pub trait Bundle: std::fmt::Debug + Send + Sync {
    fn open(&self, relative: &str) -> io::Result<Box<dyn Read>>;
}

#[derive(Clone, Debug)]
pub enum Address {
    /// Explicit test checkout. The public key must be pinned separately.
    Local(PathBuf),
    Bundled(Arc<dyn Bundle>),
    Https(String),
}
#[derive(Clone, Debug)]
pub struct Config {
    pub data: PathBuf,
    pub address: Address,
    /// Optional HTTPS channel paired with a desktop directory or APK.
    /// Both catalogs must validate against the same pinned key.
    pub updates: Option<String>,
    pub key: [u8; 32],
    pub offline: bool,
    /// Roots with the standard <prefix>/<digest> object layout. Read only.
    pub object_roots: Vec<PathBuf>,
    pub origins: Vec<String>,
}
impl Config {
    pub fn new(data: PathBuf, address: Address, key: &str) -> Result<Self> {
        Ok(Self {
            data,
            address,
            updates: None,
            key: unhex(key.trim())?,
            offline: false,
            object_roots: vec![],
            origins: vec![],
        })
    }
}

#[derive(Clone)]
pub struct Store(Arc<Inner>);
struct Inner {
    config: Config,
    root: PathBuf,
    http: ureq::Agent,
    verified: Mutex<BTreeMap<PathBuf, (SystemTime, u64, String)>>,
    included: OnceLock<Index>,
    refresh: Mutex<()>,
    active: download::Transfers,
    transfers: AtomicU64,
    external: AtomicU64,
    downloaded: AtomicU64,
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Stats {
    pub library: u64,
    pub external: u64,
    pub bytes: u64,
}
#[derive(Clone)]
pub struct Index {
    pub(crate) catalog: Arc<Catalog>,
    pub(crate) receipt: String,
}
impl Index {
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }
}

fn read_limited(reader: impl Read, limit: usize, cancel: &Cancel) -> Result<Vec<u8>> {
    let mut buf = vec![0; 64 * 1024];
    let mut data = Vec::with_capacity(limit.min(256 * 1024));
    let mut reader = reader.take(limit as u64 + 1);
    loop {
        cancel.check()?;
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if data.len() + n > limit {
            return Err(Error::Budget);
        }
        data.extend_from_slice(&buf[..n]);
    }
    Ok(data)
}

pub(crate) fn read_file(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > limit as u64 {
        return Err(Error::Budget);
    }
    read_limited(file, limit, &Cancel::default())
}

/// A complete file replaces the previous file in the same directory. Never
/// truncate the current pointer or expose an unverified partial download.
pub(crate) fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic(path, |f| Ok(f.write_all(bytes)?))
}

fn write_atomic(path: &Path, write: impl FnOnce(&mut fs::File) -> Result<()>) -> Result<()> {
    stage(path, |file| {
        write(file)?;
        Ok(path)
    })
}

// Write to a unique sibling first. Even racing requests cannot publish
// another writer's interrupted transfer under the final, verified name.
fn stage<'a>(path: &'a Path, write: impl FnOnce(&mut fs::File) -> Result<&'a Path>) -> Result<()> {
    static ID: AtomicU64 = AtomicU64::new(0);
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("target directory"))?;
    fs::create_dir_all(dir)?;
    let (temp, mut f) = loop {
        let p = dir.join(format!(
            ".igmp-{}-{}.part",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(f) => break (p, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    };
    let result = (|| {
        let destination = write(&mut f)?;
        f.sync_all()?;
        drop(f);
        Ok(fs::rename(&temp, destination)?)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
/// Bound transfer memory even on a phone preparing long sound files.
/// The old cache entry remains visible until the final byte has been checked.
fn copy_checked(
    input: impl Read,
    mut output: impl Write,
    digest: &str,
    size: u64,
    cancel: &Cancel,
) -> Result<bool> {
    let mut reader = input.take(size.saturating_add(1));
    let mut sha1 = Sha1::new();
    let mut sha256 = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        cancel.check()?;
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > size {
            return Ok(false);
        }
        let chunk = &buf[..n];
        if digest.len() == 40 {
            sha1.update(chunk)
        } else {
            sha256.update(chunk)
        }
        output.write_all(chunk)?;
    }
    cancel.check()?;
    if total != size {
        return Ok(false);
    }
    Ok(if digest.len() == 40 {
        format!("{:x}", sha1.finalize()) == digest
    } else {
        crate::catalog::hex(sha256.finish().as_ref()) == digest
    })
}
fn validate_base(base: &str) -> Result<()> {
    let invalid = Error::Invalid("library address");
    let Ok(uri) = base.parse::<ureq::http::Uri>() else {
        return Err(invalid);
    };
    if !base.starts_with("https://")
        || base.ends_with('/')
        || base.contains(['#', '?', '\\'])
        || uri.host().is_none_or(str::is_empty)
        || uri.authority().is_none_or(|a| a.as_str().contains('@'))
        || uri.path().split('/').any(|p| matches!(p, "." | ".."))
    {
        return Err(invalid);
    }
    Ok(())
}

fn valid_origin(url: &str) -> bool {
    url.strip_prefix("https://").is_some_and(|host| {
        !host.is_empty()
            && host.len() <= 253
            && host.contains('.')
            && host
                .split('.')
                .all(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'))
    })
}

impl Store {
    pub fn new(config: Config) -> Result<Self> {
        if config.origins.iter().any(|v| !valid_origin(v)) {
            return Err(Error::Invalid("origin"));
        }
        if let Address::Https(base) = &config.address {
            if config.updates.is_some() {
                return Err(Error::Invalid("multiple update channels"));
            }
            validate_base(base)?;
        }
        if let Some(base) = &config.updates {
            validate_base(base)?;
        }
        let root = config.data.join("libraries").join(hash(&config.key));
        fs::create_dir_all(&root)?;
        #[expect(
            deprecated,
            reason = "Use the ring provider shared by the Windows, Linux and Android targets"
        )]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_per_read(Some(Duration::from_secs(8)))
            .timeout_global(Some(Duration::from_secs(25)))
            .build()
            .new_agent();
        Ok(Self(Arc::new(Inner {
            config,
            root,
            http,
            verified: Mutex::default(),
            included: OnceLock::new(),
            refresh: Mutex::new(()),
            active: download::Transfers::default(),
            transfers: 0.into(),
            external: 0.into(),
            downloaded: 0.into(),
        })))
    }
    pub fn stats(&self) -> Stats {
        Stats {
            library: self.0.transfers.load(Ordering::Relaxed),
            external: self.0.external.load(Ordering::Relaxed),
            bytes: self.0.downloaded.load(Ordering::Relaxed),
        }
    }
    pub fn root(&self) -> &Path {
        &self.0.root
    }
    pub(crate) fn config(&self) -> &Config {
        &self.0.config
    }

    fn get(&self, url: &str, cancel: &Cancel) -> Result<ureq::Body> {
        if self.config().offline {
            return Err(Error::Missing);
        }
        cancel.check()?;
        let response = self.0.http.get(url).call().map_err(|_| Error::Network)?;
        if response.status().as_u16() != 200 {
            return Err(Error::Network);
        }
        Ok(response.into_body())
    }
    fn library_bytes(&self, remote: Option<&str>, cancel: &Cancel) -> Result<Vec<u8>> {
        cancel.check()?;
        self.0.transfers.fetch_add(1, Ordering::Relaxed);
        let data = if let Some(base) = remote {
            read_limited(
                self.get(&format!("{base}/catalog.json"), cancel)?
                    .as_reader(),
                CATALOG_LIMIT,
                cancel,
            )
            .map_err(|e| match e {
                Error::Io(_) => Error::Network,
                other => other,
            })?
        } else {
            read_limited(self.open_included("catalog.json")?, CATALOG_LIMIT, cancel)?
        };
        self.0
            .downloaded
            .fetch_add(data.len() as u64, Ordering::Relaxed);
        Ok(data)
    }
    fn open_included(&self, relative: &str) -> io::Result<Box<dyn Read>> {
        match &self.config().address {
            Address::Local(root) => Ok(Box::new(fs::File::open(root.join(relative))?)),
            Address::Bundled(files) => files.open(relative),
            Address::Https(_) => Err(io::ErrorKind::NotFound.into()),
        }
    }
    pub(crate) fn channel(&self) -> Option<&str> {
        match &self.config().address {
            Address::Https(url) => Some(url),
            _ => self.config().updates.as_deref(),
        }
    }
    fn parse(&self, bytes: &[u8]) -> Result<Index> {
        let catalog = Catalog::verify(bytes, &self.config().key)?;
        Ok(Index {
            catalog: Arc::new(catalog),
            receipt: hash(bytes),
        })
    }
    pub fn cached(&self) -> Result<Index> {
        self.parse(&read_file(
            &self.root().join("catalog.json"),
            CATALOG_LIMIT,
        )?)
    }
    pub(crate) fn cached_only(&self) -> bool {
        self.config().offline && matches!(self.config().address, Address::Https(_))
    }
    /// The first view can select a verified included release even when the
    /// server is slow. This path never opens a socket or reads audio.
    pub(crate) fn startup_index(&self) -> Result<Index> {
        // Read a replacement app bundle before autoplay can reopen a pinned
        // slot. Its old, partially cached previews may need the new catalog.
        if self.channel().is_none() {
            return self.refresh(&Cancel::default());
        }
        if self.config().updates.is_some() && self.0.included.get().is_none() {
            let cancel = Cancel::default();
            let bytes = self.library_bytes(None, &cancel)?;
            let seed = self.parse(&bytes)?;
            let selected = self.adopt(&bytes, seed.clone(), true, &cancel)?;
            let _ = self.0.included.set(seed);
            return Ok(selected);
        }
        self.cached()
    }
    /// Authorize new installations only if the release is still listed,
    /// compatible and unrevoked in the current signed catalog.
    pub(crate) fn included<'a>(&self, index: &'a Index, id: &str) -> Option<&'a Release> {
        let catalog = index.catalog();
        let seed = self.0.included.get()?.catalog().latest(id)?;
        catalog
            .releases
            .iter()
            .find(|r| *r == seed && catalog.allows(r))
    }
    pub fn refresh(&self, cancel: &Cancel) -> Result<Index> {
        cancel.check()?;
        if self.config().updates.is_some() {
            let local = self.startup_index().or_else(|_| self.cached());
            if self.config().offline {
                return local;
            }
        }
        if self.cached_only() {
            return self.cached().map_err(|e| match e {
                Error::Io(ref e) if e.kind() == io::ErrorKind::NotFound => Error::Missing,
                other => other,
            });
        }
        let bytes = self.library_bytes(self.channel(), cancel)?;
        let index = self.parse(&bytes)?;
        self.adopt(&bytes, index, false, cancel)
    }
    fn adopt(&self, bytes: &[u8], index: Index, included: bool, cancel: &Cancel) -> Result<Index> {
        let _lock = self.0.refresh.lock().map_err(|_| Error::Cancelled)?;
        cancel.check()?;
        let cached = self.cached();
        if let Ok(current) = &cached {
            if included && current.catalog.sequence > index.catalog.sequence {
                return cached;
            }
            if current.catalog.sequence > index.catalog.sequence
                || (current.catalog.sequence == index.catalog.sequence
                    && current.receipt != index.receipt)
            {
                return Err(Error::Integrity);
            }
            if current
                .catalog
                .revoked
                .iter()
                .any(|id| !index.catalog.revoked.contains(id))
            {
                return Err(Error::Integrity);
            }
            if current.receipt == index.receipt {
                return cached;
            }
        }
        self.check_revisions(cached.as_ref().ok(), &index, cancel)?;
        cancel.check()?;
        atomic(&self.root().join("catalog.json"), bytes)?;
        Ok(index)
    }
    /// A published pair stays immutable across gaps in discovery. This local
    /// digest ledger can only reject changes. Only signed catalogs grant access.
    fn check_revisions(
        &self,
        current: Option<&Index>,
        next: &Index,
        cancel: &Cancel,
    ) -> Result<()> {
        const LIMIT: usize = 4 * 1024 * 1024;
        // Never matches a digest. Neither version of an ambiguous pre-ledger
        // pair may be relisted, even after all its receipts disappear.
        const CONFLICT: &str = "conflict";
        let path = self.root().join("revisions.json");
        let mut history: BTreeMap<String, String> = if path.try_exists()? {
            serde_json::from_slice(&read_file(&path, LIMIT)?)?
        } else {
            BTreeMap::new()
        };
        let before = history.len();
        let mut remember = |index: &Index, historical: bool| -> Result<()> {
            for r in &index.catalog.releases {
                let key = format!("{}:{}", r.id, r.revision);
                let digest = hash(&serde_json::to_vec(r)?);
                let known = history.entry(key).or_insert_with(|| digest.clone());
                if *known != digest {
                    // A failed catalog write can leave a committed conflict
                    // marker alongside the old cache. Allow a clean retry.
                    if !historical || (before != 0 && known != CONFLICT) {
                        return Err(Error::Integrity);
                    }
                    *known = CONFLICT.to_owned();
                }
            }
            Ok(())
        };
        // On upgrade, signed receipts can predate the cached catalog.
        let receipts = self.root().join("receipts");
        if before == 0 && receipts.try_exists()? {
            for entry in fs::read_dir(receipts)? {
                cancel.check()?;
                let id = entry?.file_name();
                if let Some(id) = id.to_str().filter(|id| valid_hash(id, 64)) {
                    match self.receipt(id) {
                        Ok(saved) => remember(&saved, true)?,
                        // Incomplete scans must not commit a partial ledger.
                        Err(e @ Error::Io(_)) => return Err(e),
                        Err(_) => continue, // Invalid receipts are not history.
                    }
                }
            }
        }
        if let Some(current) = current {
            remember(current, true)?;
        }
        remember(next, false)?;
        if history.len() != before {
            let data = serde_json::to_vec(&history)?;
            if data.len() > LIMIT {
                return Err(Error::Budget);
            }
            cancel.check()?;
            atomic(&path, &data)?;
        }
        Ok(())
    }
    pub(crate) fn remember(
        &self,
        reviewed: &Index,
        release: &Release,
        pinned: bool,
    ) -> Result<Index> {
        // Read one signed snapshot. An unrelated refresh may finish while the
        // user is reading a notice. Keep an existing installation receipt, or
        // bind a new one only when it still contains the exact same release.
        let data = read_file(&self.root().join("catalog.json"), CATALOG_LIMIT)?;
        let current = self.parse(&data)?;
        current.catalog.check_activation(release, pinned)?;
        if self.receipt(&reviewed.receipt).is_ok() {
            return Ok(reviewed.clone());
        }
        if !current.catalog.releases.contains(release) {
            return Err(Error::Changed);
        }
        atomic(&self.root().join("receipts").join(&current.receipt), &data)?;
        Ok(current)
    }
    pub(crate) fn receipt(&self, id: &str) -> Result<Index> {
        if !valid_hash(id, 64) {
            return Err(Error::Integrity);
        }
        let value = self.parse(&read_file(
            &self.root().join("receipts").join(id),
            CATALOG_LIMIT,
        )?)?;
        if value.receipt != id {
            return Err(Error::Integrity);
        }
        Ok(value)
    }
    fn verified(&self, path: &Path, digest: &str, size: u64, cancel: &Cancel) -> Result<bool> {
        cancel.check()?;
        let Ok(meta) = fs::metadata(path) else {
            return Ok(false);
        };
        if !meta.is_file() || meta.len() != size {
            return Ok(false);
        }
        if let Ok(time) = meta.modified()
            && self
                .0
                .verified
                .lock()
                .unwrap()
                .get(path)
                .is_some_and(|(t, n, d)| *t == time && *n == size && d == digest)
        {
            return Ok(true);
        }
        if !copy_checked(fs::File::open(path)?, io::sink(), digest, size, cancel)? {
            return Ok(false);
        }
        if let Ok(time) = meta.modified() {
            self.0
                .verified
                .lock()
                .unwrap()
                .insert(path.into(), (time, size, digest.to_owned()));
        }
        Ok(true)
    }
    fn receive(
        &self,
        path: &Path,
        input: impl Read,
        digest: &str,
        size: u64,
        cancel: &Cancel,
    ) -> Result<()> {
        write_atomic(path, |out| {
            if !copy_checked(input, out, digest, size, cancel)? {
                return Err(Error::Integrity);
            }
            Ok(())
        })?;
        self.0.downloaded.fetch_add(size, Ordering::Relaxed);
        self.remember_verified(path, digest, size);
        Ok(())
    }
    fn remember_verified(&self, path: &Path, digest: &str, size: u64) {
        if let Ok(updated) = path.metadata().and_then(|m| m.modified()) {
            self.0
                .verified
                .lock()
                .unwrap()
                .insert(path.to_owned(), (updated, size, digest.to_owned()));
        }
    }
    pub(crate) fn blob(&self, b: &Blob, fetch: bool, cancel: &Cancel) -> Result<PathBuf> {
        if !b.valid(64 * 1024 * 1024) {
            return Err(Error::Invalid("blob reference"));
        }
        let target = self.root().join("blobs").join(&b.sha256);
        if self.verified(&target, &b.sha256, b.size, cancel)? {
            return Ok(target);
        }
        if !fetch {
            return Err(Error::Missing);
        }
        if self.cached_only() {
            return Err(Error::Missing);
        }
        let _lease = self.0.active.acquire(&b.sha256, cancel)?;
        if self.verified(&target, &b.sha256, b.size, cancel)? {
            return Ok(target);
        }
        self.0.transfers.fetch_add(1, Ordering::Relaxed);
        let relative = format!("blobs/{}", b.sha256);
        if !matches!(self.config().address, Address::Https(_)) {
            let local = self
                .open_included(&relative)
                .map_err(Error::from)
                .and_then(|file| self.receive(&target, file, &b.sha256, b.size, cancel));
            match local {
                Ok(()) => return Ok(target),
                Err(err) if self.config().updates.is_none() => return Err(err),
                Err(Error::Io(e)) if e.kind() == io::ErrorKind::NotFound => {}
                Err(Error::Integrity) if !self.config().offline => {}
                Err(err) => return Err(err),
            }
        }
        let base = self.channel().ok_or(Error::Missing)?;
        self.download(
            &target,
            &format!("{base}/{relative}"),
            &b.sha256,
            b.size,
            cancel,
        )?;
        Ok(target)
    }
    pub(crate) fn object(
        &self,
        origin: &str,
        id: &str,
        size: u64,
        fetch: bool,
        cancel: &Cancel,
    ) -> Result<PathBuf> {
        if !valid_hash(id, 40)
            || !self.config().origins.iter().any(|s| s == origin)
            || size > 64 * 1024 * 1024
        {
            return Err(Error::Invalid("external object"));
        }
        let part = &id[..2];
        let path = self.root().join("objects").join(part).join(id);
        if self.verified(&path, id, size, cancel)? {
            return Ok(path);
        }
        for root in &self.config().object_roots {
            let candidate = root.join(part).join(id);
            if self.verified(&candidate, id, size, cancel)? {
                return Ok(candidate);
            }
        }
        if !fetch || self.config().offline {
            return Err(Error::Missing);
        }
        let _lease = self.0.active.acquire(id, cancel)?;
        if self.verified(&path, id, size, cancel)? {
            return Ok(path);
        }
        self.0.external.fetch_add(1, Ordering::Relaxed);
        self.download(&path, &format!("{origin}/{part}/{id}"), id, size, cancel)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streaming_is_bounded_and_a_failure_cannot_replace_existing_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("active");
        atomic(&path, b"old version").unwrap();
        let err = write_atomic(&path, |f| {
            f.write_all(b"partial")?;
            Err(Error::Io(io::ErrorKind::StorageFull.into()))
        });
        assert!(matches!(err, Err(Error::Io(_))));
        assert_eq!(fs::read(&path).unwrap(), b"old version");
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
        let media = vec![42; 3 * 1024 * 1024 + 7];
        let mut copy = Vec::new();
        let cancel = Cancel::default();
        let length = media.len() as u64;
        let digest = hash(&media);
        assert!(copy_checked(&media[..], &mut copy, &digest, length, &cancel).unwrap());
        assert!(copy == media);
        for size in [length - 1, length + 1] {
            assert!(!copy_checked(&media[..], io::sink(), &digest, size, &cancel).unwrap());
        }
        let legacy = format!("{:x}", Sha1::digest(&media));
        assert!(copy_checked(&media[..], io::sink(), &legacy, length, &cancel).unwrap());
    }
    #[test]
    fn unknown_sources_are_never_contacted() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = Config::new(
            tmp.path().into(),
            Address::Local(tmp.path().into()),
            &"0".repeat(64),
        )
        .unwrap();
        let store = Store::new(cfg).unwrap();
        assert!(
            store
                .object(
                    "https://example.com",
                    &"a".repeat(40),
                    40,
                    true,
                    &Cancel::default()
                )
                .is_err()
        );
        assert_eq!(store.stats().external, 0);
    }
    #[test]
    fn failed_or_cancelled_download_does_not_replace_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        let cfg = Config::new(base.into(), Address::Local(base.into()), &"0".repeat(64)).unwrap();
        let store = Store::new(cfg).unwrap();
        let b = Blob {
            sha256: hash(b"valid"),
            size: 5,
        };
        let file = base.join("blobs").join(&b.sha256);
        atomic(&file, b"bad!!").unwrap();
        let cancel = Cancel::default();
        assert!(matches!(
            store.blob(&b, true, &cancel),
            Err(Error::Integrity)
        ));
        atomic(&file, b"valid").unwrap();
        let ready = store.blob(&b, true, &cancel).unwrap();
        cancel.cancel();
        assert!(matches!(
            store.blob(&b, true, &cancel),
            Err(Error::Cancelled)
        ));
        assert_eq!(fs::read(ready).unwrap(), b"valid");
    }
}

#[cfg(test)]
mod network_tests;
