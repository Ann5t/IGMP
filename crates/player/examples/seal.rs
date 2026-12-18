//! Maintainer tool. Never accept keys from the library served to the client.
use igmp_player::catalog::{Catalog, Envelope, hex};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{fs, io::Write, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let k = PathBuf::from(args.next().expect("key path"));
    let src = PathBuf::from(args.next().expect("catalog body"));
    let out = PathBuf::from(args.next().expect("destination"));
    let public = PathBuf::from(args.next().expect("public key path"));
    let generate = args.next().is_some_and(|a| a == "--create-dev-key");
    let body = fs::read_to_string(src)?;
    let cat: Catalog = serde_json::from_str(&body)?;
    cat.check()?;
    if !k.exists() && generate {
        let bytes =
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| "key generation")?;
        let mut opts = fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        opts.write(true)
            .create_new(true)
            .open(&k)?
            .write_all(bytes.as_ref())?;
    }
    let pair = Ed25519KeyPair::from_pkcs8(&fs::read(k)?).map_err(|_| "invalid signing key")?;
    let signature = hex(pair.sign(body.as_bytes()).as_ref());
    let envelope = serde_json::to_vec(&Envelope { body, signature })?;
    let pin = pair.public_key().as_ref().try_into()?;
    Catalog::verify(&envelope, &pin)?;
    fs::write(public, hex(&pin))?;
    fs::write(out, envelope)?;
    Ok(())
}
