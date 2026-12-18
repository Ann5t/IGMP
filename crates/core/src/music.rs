use sha1::{Digest, Sha1};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};
const DATA: &str = include_str!("pools.tsv");
struct Entry {
    id: &'static str,
    size: u64,
    weight: u32,
    gain: f32,
}
// Scalar RMS / true sample maximum measured offline from verified files.
// Preserve dynamics within tracks, reduce level jumps and leave mixing headroom.
static LEVELS: std::sync::LazyLock<HashMap<&'static str, (f32, f32)>> =
    std::sync::LazyLock::new(|| {
        include_str!("levels.tsv")
            .lines()
            .map(|line| {
                let mut fields = line.split_ascii_whitespace();
                (
                    fields.next().unwrap(),
                    (
                        fields.next().unwrap().parse().unwrap(),
                        fields.next().unwrap().parse().unwrap(),
                    ),
                )
            })
            .collect()
    });
fn playback_gain(id: &str, scene: u8, base: f32) -> f32 {
    let Some(&(rms, peak)) = LEVELS.get(id) else {
        return base;
    };
    if scene >= 12 {
        return base;
    }
    let adjust = (0.039 / (base * rms).max(0.00001)).sqrt().clamp(0.55, 1.18);
    (base * adjust).min(0.76 / peak.max(0.001)).min(1.)
}
type Index = HashMap<(u8, u8), Vec<Entry>>;
// Parse the generated, build-time verified table once, off the playback callback.
static INDEX: std::sync::LazyLock<Index> = std::sync::LazyLock::new(|| {
    let mut result = Index::new();
    for line in DATA.lines() {
        let mut cols = line.split_ascii_whitespace();
        let key = (
            cols.next().unwrap().parse().unwrap(),
            cols.next().unwrap().parse().unwrap(),
        );
        result.entry(key).or_default().push(Entry {
            id: cols.next().unwrap(),
            size: cols.next().unwrap().parse().unwrap(),
            weight: cols.next().unwrap().parse().unwrap(),
            gain: cols.next().unwrap().parse().unwrap(),
        });
    }
    result
});

#[derive(Clone, Copy, Default)]
pub struct Rules(pub u8);
impl Rules {
    // Keep the original fixed-scene preference codes for upgrades.
    pub fn auto(self) -> bool {
        (108..135).contains(&self.0) || (self.0 >= 135 && (self.0 - 135) % 15 < 3)
    }
    pub fn group(self) -> u8 {
        match self.0 {
            0..108 => self.0 / 12,
            108..135 => (self.0 - 108) / 3,
            _ => 9 + (self.0 - 135) / 15,
        }
    }
    pub fn scene(self) -> u8 {
        if self.auto() {
            0
        } else if self.0 >= 135 {
            ((self.0 - 135) % 15) / 3 - 1
        } else {
            self.0 / 3 % 4
        }
    }
    pub fn sample(self, ms: u64) -> u64 {
        self.gap(ms, fastrand::f64())
    }
    pub fn gap(self, played_ms: u64, uniform: f64) -> u64 {
        let (lo, hi) = if self.scene() == 1 {
            (20, 600)
        } else {
            (12000, 24000)
        };
        if self.0 % 3 == 2 {
            return 5000;
        }
        let draws = if matches!(self.group(), 3 | 4 | 9) {
            1 + played_ms / 50
        } else {
            1
        };
        // P(min >= lo+k) = (1-k/width)^draws. Sample once at end.
        let offset = -(-uniform).ln_1p() / draws as f64;
        let ticks = lo + ((hi - lo + 1) as f64 * -(-offset).exp_m1()).floor() as u64;
        50 * ticks.min(if self.0 % 3 == 1 { 12000 } else { hi })
    }
}
pub struct Track {
    /// First 48 bits of an official object ID only. Personal files have no tag.
    pub asset_tag: Option<i64>,
    pub file: PathBuf,
    pub gain: f32,
}
pub struct Library {
    pub(crate) decoded: crate::ambient::Decoded,
    root: PathBuf,
    objects: Vec<PathBuf>,
    imports: HashMap<String, PathBuf>,
    cache: HashMap<PathBuf, (std::time::SystemTime, u64, String)>,
}
fn hash(path: &Path) -> Option<String> {
    let mut digest = Sha1::new();
    std::io::copy(&mut fs::File::open(path).ok()?, &mut digest).ok()?;
    Some(format!("{:x}", digest.finalize()))
}
fn tag(id: &str) -> i64 {
    i64::from_str_radix(&id[..12], 16).expect("validated catalog")
}
impl Track {
    pub fn log_music(&self, log: &mut crate::journal::Journal) {
        if let Some(tag) = self.asset_tag {
            let _ = log.write("music_asset", tag);
        } else {
            let _ = log.write("music_import", 1);
        }
    }
}
impl Library {
    pub fn new(root: PathBuf, objects: Option<PathBuf>) -> Self {
        Self {
            root,
            objects: objects.into_iter().collect(),
            imports: HashMap::new(),
            decoded: Default::default(),
            cache: HashMap::new(),
        }
    }
    pub fn enable_cache(&mut self) -> Vec<PathBuf> {
        let other = self.objects.clone();
        self.objects
            .insert(0, self.root.with_file_name("assets").join("objects"));
        other
    }
    pub fn add_objects(&mut self, path: PathBuf) {
        if path.is_dir() && !self.objects.contains(&path) {
            self.objects.push(path);
        }
    }
    fn id(&mut self, path: &Path) -> Option<String> {
        let info = path.metadata().ok()?;
        if !info.is_file() || info.len() == 0 || info.len() > 256 * 1024 * 1024 {
            return None;
        }
        let modified = info.modified().ok()?;
        if let Some((m, n, h)) = self.cache.get(path)
            && *m == modified
            && *n == info.len()
        {
            return Some(h.clone());
        }
        let h = hash(path)?;
        self.cache
            .insert(path.into(), (modified, info.len(), h.clone()));
        Some(h)
    }
    pub fn pick(&mut self, rules: Rules, destination: u8) -> Option<Track> {
        // Refresh on music boundaries, never rescan the folder for every crackle.
        if destination < 12 {
            self.imports.clear();
            for item in fs::read_dir(&self.root).into_iter().flatten().flatten() {
                let p = item.path();
                if p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    matches!(
                        e.to_ascii_lowercase().as_str(),
                        "ogg" | "wav" | "flac" | "mp3"
                    )
                }) && let Some(h) = self.id(&p)
                {
                    self.imports.insert(h, p);
                }
            }
        }
        let mut pool = Vec::new();
        for &Entry {
            id,
            size,
            weight,
            gain,
        } in INDEX.get(&(rules.group(), destination))?
        {
            let imported = self.imports.get(id).cloned();
            let files = imported
                .into_iter()
                .chain(self.objects.iter().map(|root| root.join(&id[..2]).join(id)))
                .filter(|p| p.metadata().is_ok_and(|m| m.is_file() && m.len() == size))
                .collect::<Vec<_>>();
            if !files.is_empty() {
                pool.push((id, files, gain, weight));
            }
        }
        // Pick first, then verify only the chosen recording. Retry without broken entries.
        while !pool.is_empty() {
            let total: u32 = pool.iter().map(|t| t.3).sum();
            if total == 0 {
                break;
            }
            let mut draw = fastrand::u32(..total);
            let index = pool.iter().position(|t| {
                if draw < t.3 {
                    true
                } else {
                    draw -= t.3;
                    false
                }
            })?;
            let (id, files, gain, _) = pool.swap_remove(index);
            for file in files {
                if self.id(&file).as_deref() == Some(id) {
                    return Some(Track {
                        asset_tag: Some(tag(id)),
                        file,
                        gain: playback_gain(id, destination, gain),
                    });
                }
            }
        }
        if destination >= 12 {
            return None;
        }
        let mut local = self.imports.clone();
        for entry in INDEX.values().flatten() {
            local.remove(entry.id);
        }
        if local.is_empty() {
            return None;
        }
        let i = fastrand::usize(..local.len());
        Some(Track {
            asset_tag: None,
            file: local.into_values().nth(i)?,
            gain: 1.,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tags_are_unambiguous() {
        let mut seen = HashMap::new();
        for entry in INDEX.values().flatten() {
            if let Some(old) = seen.insert(tag(entry.id), entry.id) {
                assert_eq!(old, entry.id);
            }
        }
    }
    #[test]
    fn automatic_ranges() {
        for i in 0..27 {
            let auto = Rules(108 + i);
            assert!(auto.auto());
            assert_eq!(auto.group(), i / 3);
            assert_eq!(
                auto.gap(120000, 0.7),
                Rules(i / 3 * 12 + i % 3).gap(120000, 0.7)
            );
        }
    }
    #[test]
    fn extended_codes() {
        for g in 9..12 {
            for scene in 0..5 {
                for rate in 0..3 {
                    let r = Rules(135 + (g - 9) * 15 + scene * 3 + rate);
                    assert_eq!(r.group(), g);
                    assert_eq!(r.auto(), scene == 0);
                    assert_eq!(r.scene(), scene.saturating_sub(1));
                }
            }
        }
    }
    #[test]
    fn split_chicken() {
        for (r, group, gain) in [(117, 3, 0.8), (135, 9, 1.)] {
            assert!(Rules(r).auto());
            assert_eq!(Rules(r).group(), group);
            assert!(INDEX[&(group, 22)].iter().all(|e| e.gain == gain));
            assert_eq!(Rules(r).gap(180000, 0.5), 600100);
        }
        for code in 138..150 {
            let r = Rules(code);
            assert_eq!(r.group(), 9);
            assert!(!r.auto());
            assert_eq!(r.scene(), (code - 138) / 3);
        }
    }
    #[test]
    fn known_music_has_headroom() {
        for e in &INDEX[&(0, 0)] {
            let gain = playback_gain(e.id, 0, e.gain);
            assert!(gain > 0. && gain <= 1.);
            assert!(gain * LEVELS[e.id].1 <= 0.76001);
        }
        assert_eq!(playback_gain("unknown", 0, 0.4), 0.4);
    }
    #[test]
    fn intervals() {
        for i in 0..9 {
            let r = Rules(i * 12);
            assert_eq!(r.gap(180000, 0.), 600000);
            assert_eq!(
                r.gap(180000, 0.5),
                if matches!(i, 3 | 4) { 600100 } else { 900000 }
            );
            assert_eq!(Rules(i * 12 + 1).gap(200, 0.9), 600000);
            assert_eq!(Rules(i * 12 + 2).gap(0, 0.), 5000);
            assert_eq!(Rules(i * 12 + 3).gap(0, 0.), 1000);
            assert_eq!(Rules(i * 12 + 3).gap(0, 0.99999), 30000);
        }
    }
    #[test]
    fn pools() {
        for i in 0..12 {
            for s in 0..=crate::ambient::LAST {
                assert_eq!(
                    DATA.lines().any(|l| l.starts_with(&format!("{i} {s} "))),
                    crate::local::supports(i, s)
                );
            }
        }
    }

    #[test]
    fn library_refresh_and_partial_files() {
        let dir = std::env::temp_dir().join(format!("igmp-test-{}", fastrand::u64(..)));
        fs::create_dir(&dir).unwrap();
        let mut lib = Library::new(dir.clone(), None);
        fs::write(dir.join("test.part"), b"abc").unwrap();
        assert!(lib.pick(Rules(0), 0).is_none());
        let song = dir.join("first.OGG");
        fs::write(&song, b"abc").unwrap();
        assert_eq!(lib.pick(Rules(0), 0).unwrap().file, song);
        assert_eq!(
            lib.id(&song).unwrap(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        fs::write(&song, b"abcd").unwrap();
        assert_ne!(
            lib.id(&song).unwrap(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        fs::remove_file(song).unwrap();
        assert!(lib.pick(Rules(0), 0).is_none());
        fs::remove_file(dir.join("test.part")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn repeats_past_two_tracks() {
        let mut s = crate::Session::new(0);
        s.repeat(5000);
        s.play(0);
        for i in 1..=1000 {
            assert_eq!(s.generation, i);
            s.ended(i, i * 10000);
            assert_eq!(s.wait(i * 10000), Some(5000));
            s.tick(i * 10000 + 5000);
        }
    }
}
