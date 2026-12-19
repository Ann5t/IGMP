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
    } else if let Some(pin) = option_env!("IGMP_PORTABLE_KEY") {
        let exe = std::env::current_exe()?;
        let root = exe
            .parent()
            .ok_or(Error::Invalid("missing executable directory"))?;
        (Address::Local(root.join("library")), pin.into())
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
    let mut objects = objects;
    if paired.is_none()
        && option_env!("IGMP_PORTABLE_KEY").is_none()
        && option_env!("IGMP_PREVIEW_LIBRARY").is_some()
        && let Some(paths) = option_env!("IGMP_PREVIEW_OBJECTS")
    {
        objects.extend(std::env::split_paths(paths).filter(|p| p.is_absolute()));
    }
    let portable = paired.is_none() && option_env!("IGMP_PORTABLE_KEY").is_some();
    configured(data, address, &key, offline, objects, portable)
}

pub fn bundled(
    data: &Path,
    files: std::sync::Arc<dyn igmp_player::store::Bundle>,
    pin: &str,
    offline: bool,
) -> Result<Store> {
    configured(
        data,
        Address::Bundled(files),
        pin,
        offline,
        Vec::new(),
        true,
    )
}

fn configured(
    data: &Path,
    address: Address,
    pin: &str,
    offline: bool,
    objects: Vec<PathBuf>,
    packaged: bool,
) -> Result<Store> {
    let mut config = Config::new(data.into(), address, pin)?;
    if packaged {
        config.updates = option_env!("IGMP_BUNDLE_UPDATES_URL").map(String::from);
    }
    config.offline = offline;
    config.object_roots = objects;
    config.origins = include_str!("../origins.txt")
        .lines()
        .filter(|v| !v.is_empty())
        .map(String::from)
        .collect();
    Store::new(config)
}
