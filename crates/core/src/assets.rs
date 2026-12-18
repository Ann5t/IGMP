//! Download only the current release's known sound objects. No user-supplied URL,
//! game install writes, or network access from an audio thread.
use crate::{journal::Journal, music::Rules};
use sha1::{Digest, Sha1};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicI32, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::Duration,
};
/// A default build never starts a network task, including through the Android service.
pub const DOWNLOADS_ENABLED: bool = cfg!(feature = "experimental-downloads");

#[derive(Clone, Copy)]
struct Object {
    id: &'static str,
    size: u64,
}
fn plan(group: u8, scene: u8) -> Vec<Object> {
    let mut priority = Vec::new();
    let mut songs = Vec::new();
    let mut effects = Vec::new();
    for row in include_str!("pools.tsv").lines() {
        let mut f = row.split_ascii_whitespace();
        if f.next().unwrap().parse::<u8>().unwrap() != group {
            continue;
        }
        let event = f.next().unwrap().parse::<u8>().unwrap();
        let item = Object {
            id: f.next().unwrap(),
            size: f.next().unwrap().parse().unwrap(),
        };
        if event == scene {
            priority.push(item);
        }
        if event >= 12 {
            effects.push(item);
        } else {
            songs.push(item);
        }
    }
    priority.sort_by_key(|a| a.size);
    songs.sort_by_key(|a| a.size);
    let mut seen = HashSet::new();
    priority
        .into_iter()
        .take(1)
        .chain(effects)
        .chain(songs)
        .filter(|o| seen.insert(o.id))
        .collect()
}
fn object_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(&id[..2]).join(id)
}
fn valid(path: &Path, o: Object) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() == o.size)
    {
        return false;
    }
    let mut hash = Sha1::new();
    io::copy(&mut file, &mut hash).is_ok() && format!("{:x}", hash.finalize()) == o.id
}
fn publish(path: &Path, o: Object, body: impl Read) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let part = path.with_extension(format!("{}.part", std::process::id()));
    let result = (|| {
        let mut file = File::create(&part)?;
        let mut input = body.take(o.size + 1);
        let mut hash = Sha1::new();
        let mut buf = [0; 32768];
        let mut total = 0;
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            file.write_all(&buf[..n])?;
            total += n as u64;
        }
        if total != o.size || format!("{:x}", hash.finalize()) != o.id {
            return Err(io::ErrorKind::InvalidData.into());
        }
        file.flush()?;
        drop(file);
        fs::rename(&part, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(part);
    }
    result
}
fn get(agent: &ureq::Agent, dir: &Path, o: Object) -> io::Result<()> {
    let url = format!(
        "https://resources.download.minecraft.net/{}/{}",
        &o.id[..2],
        o.id
    );
    let mut res = agent.get(&url).call().map_err(io::Error::other)?;
    if res.status() != 200 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    publish(&object_path(dir, o.id), o, res.body_mut().as_reader())
}
// Release checks are informational. Never trust a remote sound index or execute an update.
static UPDATES: AtomicI32 = AtomicI32::new(0);
pub fn display_status() -> i32 {
    match status() {
        101 => 101 + UPDATES.load(Relaxed),
        s => s,
    }
}
fn newer(value: &str, current: &str) -> bool {
    fn parse(v: &str) -> Option<[u32; 3]> {
        let mut numbers = [0; 3];
        let mut parts = v.trim_start_matches('v').split('.');
        numbers[0] = parts.next()?.parse().ok()?;
        numbers[1] = parts.next()?.parse().ok()?;
        if let Some(p) = parts.next() {
            numbers[2] = p.parse().ok()?;
        }
        parts.next().is_none().then_some(numbers)
    }
    matches!((parse(value),parse(current)),(Some(a),Some(b)) if a>b)
}
fn check_updates(root: &Path) {
    let file = root.join("release-check-v2");
    if file
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|a| a.as_secs() < 86400)
        && let Ok(data) = fs::read_to_string(&file)
        && let Some((build, bits)) = data.split_once(' ')
        && build == env!("CARGO_PKG_VERSION")
        && let Ok(n @ 0..=3) = bits.parse::<i32>()
    {
        UPDATES.store(n, Relaxed);
        return;
    }
    let read = |url: &str| -> Option<serde_json::Value> {
        if !url.starts_with("https://") {
            return None;
        }
        let mut res = ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(3)))
            .build()
            .new_agent()
            .get(url)
            .call()
            .ok()?;
        let data = res
            .body_mut()
            .with_config()
            .limit(4 * 1024 * 1024)
            .read_to_vec()
            .ok()?;
        serde_json::from_slice(&data).ok()
    };
    let mut bits = 0;
    let release = read("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json");
    if release
        .as_ref()
        .and_then(|r| r["latest"]["release"].as_str())
        .is_some_and(|v| newer(v, "26.4.1"))
    {
        bits |= 1;
    }
    if let Some(url) = option_env!("IGMP_RELEASE_URL")
        && let Some(data) = read(url)
        && data["tag_name"]
            .as_str()
            .is_some_and(|v| newer(v, env!("CARGO_PKG_VERSION")))
    {
        bits |= 2;
    }
    UPDATES.store(bits, Relaxed);
    if release.is_some() {
        let _ = fs::write(file, format!("{} {bits}", env!("CARGO_PKG_VERSION")));
    }
}
#[test]
fn releases_are_numeric_and_ignore_snapshots() {
    assert!(newer("1.21.10", "1.21.9"));
    assert!(newer("v0.1.17", "0.1.16"));
    assert!(!newer("26.4.0", "26.4"));
    assert!(!newer("26.5-snapshot", "26.4"));
}
static PROGRESS: AtomicI32 = AtomicI32::new(0);
static REQUEST: Mutex<Option<(u8, u8)>> = Mutex::new(None);
pub fn status() -> i32 {
    PROGRESS.load(Relaxed)
}
pub fn pending() -> bool {
    (1..=100).contains(&status())
}
fn current(group: u8) -> bool {
    REQUEST.lock().unwrap().is_some_and(|(g, _)| g == group)
}
pub fn prepare(root: PathBuf, other: Vec<PathBuf>, rules: Rules, scene: u8) {
    if !DOWNLOADS_ENABLED {
        return;
    }
    let mut request = REQUEST.lock().unwrap();
    let key = (rules.group(), scene);
    if request.is_some_and(|(g, _)| g == key.0) && status() != -1 {
        return;
    }
    let running = pending();
    *request = Some(key);
    PROGRESS.store(1, Relaxed);
    if running {
        return;
    }
    thread::spawn(move || {
        // ring supports our Windows and Android (NDK) targets without a host CMake toolchain.
        #[expect(
            deprecated,
            reason = "rustls 0.23 deprecates the non-PQ ring provider; keep the cross-platform NDK backend for this prototype"
        )]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(6)))
            .timeout_global(Some(Duration::from_secs(35)))
            .build()
            .new_agent();
        loop {
            let (group, scene) = REQUEST.lock().unwrap().unwrap();
            let ready = sync(&root, &other, &agent, group, scene);
            if ready {
                check_updates(&root);
            }
            let guard = REQUEST.lock().unwrap();
            if guard.is_some_and(|(g, _)| g == group) {
                PROGRESS.store(if ready { 101 } else { -1 }, Relaxed);
                break;
            }
        }
    });
}
fn stamp(p: &Path, o: Object) -> Option<u128> {
    let m = p.metadata().ok()?;
    if !m.is_file() || m.len() != o.size {
        return None;
    }
    Some(
        m.modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos(),
    )
}
fn sync(root: &Path, other: &[PathBuf], agent: &ureq::Agent, group: u8, scene: u8) -> bool {
    let mut journal = Journal::open(&root.join("diagnostics")).ok();
    let mut log = |k, v| {
        if let Some(j) = &mut journal {
            let _ = j.write(k, v);
        }
    };
    let dir = root.join("assets/objects");
    let receipt = root.join("assets/checked.json");
    let items = plan(group, scene);
    log("asset_group", group as i64);
    let mut checked: HashMap<String, u128> = fs::read(&receipt)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let mut missing = Vec::new();
    // Clean only old partial objects owned by this cache (never launcher directories).
    if let Ok(shards) = fs::read_dir(&dir) {
        for shard in shards
            .flatten()
            .filter(|p| p.file_type().is_ok_and(|m| m.is_dir()))
        {
            if let Ok(files) = fs::read_dir(shard.path()) {
                for file in files.flatten() {
                    let name = file.file_name();
                    let parts: Vec<_> = name.to_str().unwrap_or_default().split('.').collect();
                    if let [id, pid, "part"] = parts.as_slice()
                        && id.len() == 40
                        && id.bytes().all(|b| b.is_ascii_hexdigit())
                        && pid.parse::<u32>().is_ok()
                        && file
                            .metadata()
                            .and_then(|m| m.modified())
                            .ok()
                            .and_then(|t| t.elapsed().ok())
                            .is_some_and(|d| d.as_secs() > 86400)
                    {
                        let _ = fs::remove_file(file.path());
                    }
                }
            }
        }
    }
    for &o in &items {
        let path = object_path(&dir, o.id);
        if let Some(t) = stamp(&path, o)
            && (checked.get(o.id) == Some(&t) || valid(&path, o))
        {
            checked.insert(o.id.into(), t);
            continue;
        }
        if other.iter().any(|r| valid(&object_path(r, o.id), o)) {
            continue;
        }
        missing.push(o);
    }
    log("asset_missing", missing.len() as i64);
    let complete = AtomicUsize::new(items.len() - missing.len());
    let failures = AtomicUsize::new(0);
    let index = AtomicUsize::new(0);
    let run = || {
        while current(group) && failures.load(Relaxed) < 6 {
            let Some(&o) = missing.get(index.fetch_add(1, Relaxed)) else {
                break;
            };
            let mut result = get(agent, &dir, o);
            if result.is_err() && current(group) {
                thread::sleep(Duration::from_millis(450));
                result = get(agent, &dir, o);
            }
            if result.is_ok() {
                let count = complete.fetch_add(1, Relaxed) + 1;
                let guard = REQUEST.lock().unwrap();
                if guard.is_some_and(|(g, _)| g == group) {
                    PROGRESS.fetch_max((1 + 99 * count / items.len()) as i32, Relaxed);
                }
            } else {
                #[cfg(debug_assertions)]
                eprintln!("asset fetch failed: {result:?}");
                failures.fetch_add(1, Relaxed);
            }
        }
    };
    if !missing.is_empty() {
        thread::scope(|s| {
            s.spawn(run);
            s.spawn(run);
            run();
        });
        for &o in &missing {
            let path = object_path(&dir, o.id);
            if let Some(t) = stamp(&path, o)
                && valid(&path, o)
            {
                checked.insert(o.id.into(), t);
            }
        }
    }
    if !checked.is_empty()
        && let Ok(data) = serde_json::to_vec(&checked)
    {
        let tmp = receipt.with_extension(format!("{}.tmp", std::process::id()));
        if fs::write(&tmp, data).is_ok() {
            let _ = fs::rename(tmp, receipt);
        }
    }
    let ok = complete.load(Relaxed) == items.len();
    log("asset_ready", complete.load(Relaxed) as i64);
    log("asset_failed", failures.load(Relaxed) as i64);
    log("exit", 0);
    ok
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(feature = "experimental-downloads"))]
    #[test]
    fn default_build_cannot_queue_a_download() {
        prepare(PathBuf::new(), Vec::new(), Rules(108), 2);
        assert_eq!(status(), 0);
        assert!(REQUEST.lock().unwrap().is_none());
    }

    #[test]
    fn ordering() {
        for scene in 0..12 {
            let items = plan(0, scene);
            assert_eq!(items.len(), 150);
            assert_eq!(items.iter().map(|o| o.size).sum::<u64>(), 166307630);
            assert!(include_str!("pools.tsv").contains(&format!("0 {scene} {}", items[0].id)));
        }
    }
    #[test]
    fn verified_publish() {
        let dir = std::env::temp_dir().join(format!("igmp-sync-{}", fastrand::u64(..)));
        let o = Object {
            id: "a9993e364706816aba3e25717850c26c9cd0d89d",
            size: 3,
        };
        let path = dir.join("clip");
        publish(&path, o, &b"abc"[..]).unwrap();
        for bad in [&b"ab"[..], b"abd", b"abcd"] {
            assert!(publish(&path, o, bad).is_err());
            assert!(valid(&path, o));
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
