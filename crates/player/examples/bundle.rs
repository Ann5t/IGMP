//! Stage only files referenced by signed, supported releases. Never walk a
//! development directory: it may contain a private key, user data or old audio.
use igmp_player::catalog::{
    Blob, CATALOG_LIMIT, Catalog, Format, Manifest, Program, Source, hash, unhex,
};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn read(path: &Path, max: u64) -> Result<Vec<u8>> {
    if !path.symlink_metadata()?.is_file() {
        return Err("expected a regular file".into());
    }
    let mut buf = Vec::new();
    fs::File::open(path)?.take(max + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > max {
        return Err("oversized input".into());
    }
    Ok(buf)
}

fn fetch(src: &Path, file: &Blob) -> Result<Vec<u8>> {
    if !file.valid(64 * 1024 * 1024) {
        return Err("invalid file reference".into());
    }
    let data = read(&src.join("blobs").join(&file.sha256), file.size)?;
    if data.len() as u64 != file.size || hash(&data) != file.sha256 {
        return Err("library file failed verification".into());
    }
    Ok(data)
}

fn stage(src: &Path, dest: &Path, pin: &str) -> Result<()> {
    let envelope = read(&src.join("catalog.json"), CATALOG_LIMIT as u64)?;
    let catalog = Catalog::verify(&envelope, &unhex(pin.trim())?)?;
    let origins: Vec<_> = include_str!("../../client/origins.txt")
        .lines()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if dest.try_exists()? || catalog.items().is_empty() {
        return Err("use a fresh destination and a nonempty library".into());
    }
    let temp = tempfile::tempdir_in(dest.parent().ok_or("no staging directory")?)?;
    let blobs = temp.path().join("blobs");
    fs::create_dir(&blobs)?;
    let mut staged = BTreeMap::new();
    for release in catalog.releases.iter().filter(|r| catalog.allows(r)) {
        let bytes = fetch(src, &release.manifest)?;
        let manifest: Manifest = serde_json::from_slice(&bytes)?;
        manifest.validate(release, &origins)?;
        fs::write(blobs.join(&release.manifest.sha256), &bytes)?;
        let mut copy = |b: &Blob| -> Result<()> {
            if let Some(size) = staged.insert(b.sha256.clone(), b.size) {
                if b.size != size {
                    return Err("conflicting blob sizes".into());
                }
                return Ok(());
            }
            fs::write(blobs.join(&b.sha256), fetch(src, b)?)?;
            Ok(())
        };
        if let Program::Wasm { file } = &manifest.program {
            copy(file)?;
        }
        for art in manifest.artwork.values() {
            for image in [&art.wide, &art.tall] {
                copy(image)?;
                igmp_player::library::check_artwork(
                    &blobs.join(&image.sha256),
                    release.required.iter().any(|v| v == "webp-art-1"),
                )?;
            }
        }
        for asset in manifest.assets.values() {
            if let Source::Library { file } = &asset.source {
                copy(file)?;
                if asset.format == Format::Score {
                    let data = read(&blobs.join(&file.sha256), file.size)?;
                    igmp_protocol::score::Score::decode(&data).ok_or("invalid score")?;
                }
            }
        }
    }
    fs::write(temp.path().join("catalog.json"), envelope)?;
    fs::rename(temp.path(), dest)?;
    println!(
        "Verified library {} with {} soundscapes",
        catalog.sequence,
        catalog.items().len()
    );
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let root = args.next().ok_or("missing catalog directory")?;
    let dest = args.next().ok_or("missing destination")?;
    let pin = fs::read_to_string(root.join("public.hex"))?;
    stage(&root.join("library"), &dest, &pin)
}
