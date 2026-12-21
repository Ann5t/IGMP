//! Trust starts with a public key distributed independently of the catalog.
//! All remote filenames are derived from digests, never from guest input.
use crate::{Error, Result, identifier, runtime::MAX_MODULE};
use igmp_protocol::{API, Settings, Text};
use ring::{digest, signature};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

pub const CATALOG_LIMIT: usize = 512 * 1024;
pub const STATE_LIMIT: usize = 64 * 1024;
pub const CAPABILITIES: &[&str] = &[
    "wasm-1",
    "playlist-1",
    "motion-1",
    "bed-1",
    "loops-1",
    "wave-loops-1",
    "score-1",
    "low-pass-1",
    "now-playing-detail-1",
    "frames-1",
    "art-1",
    "webp-art-1",
    "preview-fallback-1",
    "attribution-1",
    "imports-1",
    "local-time-1",
    "preview-handoff-1",
    "track-credit-1",
    "objects-1",
];

pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(2 * bytes.len());
    for b in bytes {
        write!(&mut s, "{b:02x}").unwrap();
    }
    s
}
pub fn hash(data: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, data).as_ref())
}
pub fn valid_hash(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub fn unhex<const N: usize>(s: &str) -> Result<[u8; N]> {
    if !valid_hash(s, 2 * N) {
        return Err(Error::Integrity);
    }
    let mut out = [0; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| Error::Integrity)?;
    }
    Ok(out)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Blob {
    pub sha256: String,
    pub size: u64,
}
impl Blob {
    pub fn valid(&self, limit: u64) -> bool {
        valid_hash(&self.sha256, 64) && (1..=limit).contains(&self.size)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    pub version: u32,
    pub text: Text,
    #[serde(default)]
    pub links: Vec<String>,
}
impl Notice {
    pub fn fingerprint(&self) -> String {
        hash(&serde_json::to_vec(self).unwrap())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub id: String,
    pub revision: u32,
    pub title: Text,
    pub api: u32,
    pub required: Vec<String>,
    #[serde(default)]
    pub optional: Vec<String>,
    pub manifest: Blob,
    pub notice: Option<Notice>,
    pub download_bytes: u64,
}
pub fn label(s: &Text, n: usize) -> bool {
    [&s.en, &s.zh]
        .iter()
        .all(|v| v.len() <= n && !v.chars().any(|c| c.is_control() && c != '\n'))
}
pub fn safe_id(s: &str) -> bool {
    identifier(s)
        && !s.bytes().any(|c| c.is_ascii_uppercase())
        && !matches!(
            s,
            "con"
                | "prn"
                | "aux"
                | "nul"
                | "com1"
                | "com2"
                | "com3"
                | "com4"
                | "com5"
                | "com6"
                | "com7"
                | "com8"
                | "com9"
                | "lpt1"
                | "lpt2"
                | "lpt3"
                | "lpt4"
                | "lpt5"
                | "lpt6"
                | "lpt7"
                | "lpt8"
                | "lpt9"
        )
}
fn https_link(url: &str) -> bool {
    url.starts_with("https://")
        && url.len() <= 512
        && url.is_ascii()
        && !url
            .bytes()
            .any(|c| c.is_ascii_whitespace() || c.is_ascii_control() || matches!(c, b'@' | b'\\'))
}
impl Release {
    pub(crate) fn declares(&self, name: &str) -> bool {
        self.required
            .iter()
            .chain(&self.optional)
            .any(|cap| cap == name)
    }

    pub fn supported(&self) -> bool {
        self.api == API
            && self
                .required
                .iter()
                .all(|v| CAPABILITIES.contains(&v.as_str()))
    }
    fn valid(&self) -> bool {
        safe_id(&self.id)
            && self.revision > 0
            && !self.title.en.is_empty()
            && label(&self.title, 128)
            && self.manifest.valid(1024 * 1024)
            && self
                .required
                .iter()
                .chain(&self.optional)
                .all(|c| identifier(c))
            && self.notice.as_ref().is_none_or(|n| {
                n.version > 0
                    && !n.text.en.is_empty()
                    && label(&n.text, 4096)
                    && n.links.len() <= 5
                    && n.links.iter().all(|l| https_link(l))
            })
    }
    pub fn terms(&self) -> Option<String> {
        self.notice.as_ref().map(Notice::fingerprint)
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub body: String,
    pub signature: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub schema: u32,
    pub sequence: u64,
    pub releases: Vec<Release>,
    /// Manifest digests that must never be activated, even via rollback.
    #[serde(default)]
    pub revoked: Vec<String>,
}
impl Catalog {
    pub fn verify(bytes: &[u8], key: &[u8; 32]) -> Result<Self> {
        if bytes.len() > CATALOG_LIMIT {
            return Err(Error::Budget);
        }
        let signed: Envelope = serde_json::from_slice(bytes)?;
        signature::UnparsedPublicKey::new(&signature::ED25519, key)
            .verify(signed.body.as_bytes(), &unhex::<64>(&signed.signature)?)
            .map_err(|_| Error::Integrity)?;
        let cat: Self = serde_json::from_str(&signed.body)?;
        cat.check()?;
        Ok(cat)
    }
    pub fn check(&self) -> Result<()> {
        if self.schema != 1 || self.sequence == 0 {
            return Err(Error::Incompatible);
        }
        let mut pairs = BTreeSet::new();
        if self.releases.len() > 1024
            || self.revoked.iter().any(|s| !valid_hash(s, 64))
            || self
                .releases
                .iter()
                .any(|r| !r.valid() || !pairs.insert((&r.id, r.revision)))
        {
            return Err(Error::Invalid("catalog entry"));
        }
        Ok(())
    }
    pub fn allows(&self, r: &Release) -> bool {
        r.supported() && !self.revoked.contains(&r.manifest.sha256)
    }
    /// An installed slot may outlive discovery. A receipt authenticates the
    /// entire catalog, so possessing one cannot authorize new installs of
    /// other releases that have since disappeared from the catalog.
    pub(crate) fn check_activation(&self, release: &Release, pinned: bool) -> Result<()> {
        if !self.allows(release) {
            return Err(Error::Incompatible);
        }
        if !pinned && !self.releases.contains(release) {
            return Err(Error::Changed);
        }
        Ok(())
    }
    pub fn latest(&self, id: &str) -> Option<&Release> {
        self.releases
            .iter()
            .filter(|r| r.id == id && self.allows(r))
            .max_by_key(|r| r.revision)
    }
    pub fn items(&self) -> Vec<&Release> {
        let mut ids = BTreeSet::new();
        self.releases
            .iter()
            .filter(|r| ids.insert(&r.id))
            .map(|r| self.latest(&r.id).unwrap_or(r))
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Source {
    /// Original or redistributable media in the content library.
    Library { file: Blob },
    /// Content-addressed external object. The approved CDN must also be
    /// present in the host's trusted source list. No arbitrary URL templates.
    Object {
        origin: String,
        sha1: String,
        size: u64,
    },
    /// User-selected local raw loop or encoded clip. No relative paths.
    Import { name: String },
    /// Local, user-supplied music in this pack's private directory.
    #[serde(deserialize_with = "igmp_protocol::empty_payload")]
    Folder,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Encoded,
    /// Frame-addressable integer PCM WAVE. The source clock is in the header.
    Wave,
    /// Signed, finite instrumental score rendered locally in playback order.
    Score,
    /// Signed 16-bit mono little-endian at 24 kHz.
    Pcm,
    /// Already arranged and normalized loop. Skip short-clip assembly.
    Prepared,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub source: Source,
    pub format: Format,
    #[serde(default)]
    pub title: Text,
}
#[derive(Debug, Copy, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Glyph {
    Sun,
    Moon,
    Sunrise,
    Sunset,
    Rain,
    Lightning,
    #[default]
    #[serde(other)]
    Wave,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artwork {
    #[serde(default)]
    pub glyph: Glyph,
    pub wide: Blob,
    pub tall: Blob,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Program {
    Wasm {
        file: Blob,
    },
    Playlist {
        tracks: Vec<String>,
        gap_ms: u64,
        background: String,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionValue {
    pub value: String,
    pub label: Text,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionSpec {
    pub key: String,
    pub label: Text,
    pub values: Vec<OptionValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub revision: u32,
    pub save_version: u32,
    #[serde(default)]
    pub reads: Vec<u32>,
    pub program: Program,
    pub assets: BTreeMap<String, Asset>,
    #[serde(default)]
    pub artwork: BTreeMap<String, Artwork>,
    /// Signed, exact prior manifests whose missing local preview media we can supply.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preview_for: Vec<String>,
    #[serde(default)]
    pub settings: Vec<OptionSpec>,
    pub next: Text,
    /// Informational credit for About. It never grants or requests consent.
    #[serde(default)]
    pub attribution: Option<Text>,
    /// Declared resources for low priority fetching after the first block.
    #[serde(default)]
    pub preload: Vec<String>,
}

impl Manifest {
    pub fn validate(&self, r: &Release, origins: &[String]) -> Result<()> {
        if r.id != self.id || r.revision != self.revision || !r.valid() || !r.supported() {
            return Err(Error::Incompatible);
        }
        if self.assets.len() > 4096
            || self.assets.is_empty()
            || self.artwork.len() > 64
            || self.settings.len() > 12
            || self.preload.len() > 4096
            || self.preload.iter().any(|id| !self.assets.contains_key(id))
            || !label(&self.next, 96)
            || self.attribution.as_ref().is_some_and(|credit| {
                !label(credit, 2048) || !r.required.iter().any(|name| name == "attribution-1")
            })
        {
            return Err(Error::Invalid("manifest limits"));
        }
        if !self.preview_for.is_empty()
            && (!r.required.iter().any(|v| v == "preview-fallback-1")
                || self.preview_for.len() > 16
                || self.preview_for.iter().enumerate().any(|(i, h)| {
                    !valid_hash(h, 64)
                        || *h == r.manifest.sha256
                        || self.preview_for[..i].contains(h)
                }))
        {
            return Err(Error::Invalid("preview fallback"));
        }
        let mut bytes = 0u64;
        for (id, a) in &self.assets {
            if !identifier(id) || !label(&a.title, 256) {
                return Err(Error::Invalid("asset id"));
            }
            let size = match &a.source {
                Source::Library { file } if file.valid(64 * 1024 * 1024) => file.size,
                Source::Object { origin, sha1, size }
                    if origins.contains(origin)
                        && valid_hash(sha1, 40)
                        && (1..=64 * 1024 * 1024).contains(size)
                        && r.notice.is_some() =>
                {
                    *size
                }
                Source::Import { name } if valid_import(name) => 0,
                Source::Folder if a.format == Format::Encoded => 0,
                _ => return Err(Error::Invalid("unapproved media source")),
            };
            if a.format == Format::Score
                && (!r.required.iter().any(|v| v == "score-1")
                    || !matches!(a.source, Source::Library { .. })
                    || size > igmp_protocol::score::MAX_BYTES as u64)
            {
                return Err(Error::Invalid("score source or capability"));
            }
            if a.format == Format::Wave
                && (!r.required.iter().any(|name| name == "wave-loops-1")
                    || !matches!(a.source, Source::Library { .. } | Source::Import { .. }))
            {
                return Err(Error::Invalid("wave source or capability"));
            }
            if matches!(a.format, Format::Pcm | Format::Prepared)
                && (size % 2 != 0 || size > 24 * 1024 * 1024)
            {
                return Err(Error::Invalid("PCM length"));
            }
            bytes += size;
        }
        if bytes > 2 * 1024 * 1024 * 1024 {
            return Err(Error::Budget);
        }
        if self.artwork.iter().any(|(id, art)| {
            !identifier(id) || !art.wide.valid(8 * 1024 * 1024) || !art.tall.valid(8 * 1024 * 1024)
        }) {
            return Err(Error::Invalid("artwork"));
        }
        let mut keys = BTreeSet::new();
        for s in &self.settings {
            let mut opts = BTreeSet::new();
            if !identifier(&s.key)
                || !keys.insert(&s.key)
                || !label(&s.label, 96)
                || s.values.is_empty()
                || s.values.len() > 128
                || s.values.iter().any(|v| {
                    !identifier(&v.value) || !opts.insert(&v.value) || !label(&v.label, 128)
                })
            {
                return Err(Error::Invalid("settings"));
            }
        }
        match &self.program {
            Program::Wasm { file } if file.valid(MAX_MODULE as u64) => Ok(()),
            Program::Playlist {
                tracks,
                gap_ms,
                background,
            } if !tracks.is_empty()
                && tracks.len() <= 2048
                && tracks.iter().all(|k| self.assets.contains_key(k))
                && *gap_ms <= 86400000
                && (background.is_empty() || self.artwork.contains_key(background)) =>
            {
                Ok(())
            }
            _ => Err(Error::Invalid("program")),
        }
    }
    pub fn normalize(&self, stored: &Settings) -> Settings {
        self.settings
            .iter()
            .map(|s| {
                let v = stored
                    .get(&s.key)
                    .filter(|v| s.values.iter().any(|opt| opt.value == **v))
                    .unwrap_or(&s.values[0].value);
                (s.key.clone(), v.clone())
            })
            .collect()
    }
}

fn valid_import(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(base, ext)| {
        identifier(base)
            && safe_id(&base.to_ascii_lowercase())
            && matches!(ext, "pcm" | "ogg" | "mp3" | "wav" | "flac")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release(n: u32) -> Release {
        Release {
            id: "sample".into(),
            title: Text::new("Sample", ""),
            revision: n,
            api: 1,
            required: vec![],
            optional: vec![],
            manifest: Blob {
                size: 100,
                sha256: hash(&n.to_le_bytes()),
            },
            notice: None,
            download_bytes: 120,
        }
    }
    #[test]
    fn loop_filter_can_be_optional_or_required() {
        let mut r = release(1);
        assert!(!r.declares("low-pass-1"));
        r.optional.push("low-pass-1".into());
        assert!(r.declares("low-pass-1") && r.supported());
        r.required = std::mem::take(&mut r.optional);
        assert!(r.declares("low-pass-1") && r.supported());
    }

    #[test]
    fn only_compatible_revisions_are_candidates() {
        let mut items = (1..=4).map(release).collect::<Vec<_>>();
        items[3].api = 2;
        items[2].required.push("new".into());
        items[1].optional.push("new".into());
        let mut c = Catalog {
            schema: 1,
            sequence: 1,
            releases: items,
            revoked: vec![],
        };
        c.check().unwrap();
        assert_eq!(c.latest("sample").unwrap().revision, 2);
        c.revoked.push(c.releases[1].manifest.sha256.clone());
        assert_eq!(c.latest("sample").unwrap().revision, 1);
        c.revoked.push(c.releases[0].manifest.sha256.clone());
        assert!(c.latest("sample").is_none());
        c.releases.push(release(1));
        assert!(c.check().is_err());
    }
    #[test]
    fn filenames_cannot_be_paths_or_devices() {
        for bad in [
            "../x.pcm",
            "D:/x.ogg",
            "nul.pcm",
            "c:foo.wav",
            "CON.pcm",
            "foo.mp4",
            "x.pcm.exe",
            "hello",
            "LPT8.wav",
        ] {
            assert!(!valid_import(bad));
        }
        assert!(valid_import("early-U-2.pcm"));
    }
    #[test]
    fn signature_is_checked_before_parsing_or_running_a_pack() {
        use ring::{
            rand::SystemRandom,
            signature::{Ed25519KeyPair, KeyPair},
        };
        let key = Ed25519KeyPair::from_pkcs8(
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let public = key.public_key().as_ref().try_into().unwrap();
        let c = Catalog {
            schema: 1,
            sequence: 1,
            releases: vec![release(1)],
            revoked: vec![],
        };
        let mut e = Envelope {
            body: serde_json::to_string(&c).unwrap(),
            signature: String::new(),
        };
        e.signature = hex(key.sign(e.body.as_bytes()).as_ref());
        assert_eq!(
            Catalog::verify(&serde_json::to_vec(&e).unwrap(), &public).unwrap(),
            c
        );
        e.body.push(' ');
        assert!(matches!(
            Catalog::verify(&serde_json::to_vec(&e).unwrap(), &public),
            Err(Error::Integrity)
        ));
    }
}
