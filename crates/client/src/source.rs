//! A paired developer catalog has an explicit local trust root.
//! A public build must supply its pin independently at compile time.
use igmp_player::{
    Error, Result,
    store::{Address, Config, Store},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const DEFAULT_LIBRARY: &str =
    "https://raw.githubusercontent.com/Ann5t/IGMP-Soundscapes/library-v1";
pub fn configure(
    data: &Path,
    paired: Option<&Path>,
    offline: bool,
    objects: Vec<PathBuf>,
) -> Result<Store> {
    let (address, key) = if let Some(out) = paired {
        let key = fs::read_to_string(out.join("public.hex"))?;
        (Address::Local(out.join("library")), key)
    } else if let Some(out) = option_env!("IGMP_PREVIEW_LIBRARY") {
        // Local desktop builds can point at a companion checkout without
        // exposing its private key or shipping any media with the player.
        let key = option_env!("IGMP_PREVIEW_KEY").ok_or(Error::Invalid("missing preview pin"))?;
        (Address::Local(data.join(out).join("library")), key.into())
    } else {
        let key = option_env!("IGMP_LIBRARY_KEY").ok_or(Error::Invalid(
            "unconfigured source checkout; supply --library DIR or build a pinned preview",
        ))?;
        (
            Address::Https(
                option_env!("IGMP_LIBRARY_URL")
                    .unwrap_or(DEFAULT_LIBRARY)
                    .into(),
            ),
            key.into(),
        )
    };
    let mut config = Config::new(data.into(), address, &key)?;
    config.offline = offline;
    config.object_roots = objects;
    if paired.is_none()
        && option_env!("IGMP_PREVIEW_LIBRARY").is_some()
        && let Some(paths) = option_env!("IGMP_PREVIEW_OBJECTS")
    {
        config
            .object_roots
            .extend(std::env::split_paths(paths).filter(|p| p.is_absolute()));
    }
    config.origins = include_str!("../origins.txt")
        .lines()
        .filter(|v| !v.is_empty())
        .map(String::from)
        .collect();
    Store::new(config)
}
