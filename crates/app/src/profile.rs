use std::{env, io, path::PathBuf};

pub fn root() -> io::Result<PathBuf> {
    let path = if cfg!(windows) {
        env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"))
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
    }
    .ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "missing application data directory",
        )
    })?
    .join("IGMP/dev");
    std::fs::create_dir_all(&path)?;
    Ok(path)
}
pub fn read(name: &str) -> Option<u8> {
    std::fs::read_to_string(root().ok()?.join(name))
        .ok()?
        .trim()
        .parse()
        .ok()
}
pub fn store(name: &str, value: u8) -> io::Result<()> {
    std::fs::write(root()?.join(name), value.to_string())
}
pub fn rules() -> u8 {
    read("rules").filter(|n| *n < 180).unwrap_or(108)
}
pub fn lab() -> bool {
    env::args().any(|a| {
        matches!(
            a.as_str(),
            "--remix-lab" | "--lab" | "--ui-lab" | "--nature-lab" | "--music-lab" | "--scene-lab"
        )
    })
}
pub fn offline() -> bool {
    !igmp_core::assets::DOWNLOADS_ENABLED || lab() || env::args().any(|a| a == "--offline")
}
// Acknowledging the local-only notice must never authorize a later network build.
pub fn notice() -> &'static str {
    if offline() {
        "notice-local-v1"
    } else {
        "notice-v1"
    }
}
pub fn online() -> bool {
    !offline() && read(notice()) == Some(1)
}
