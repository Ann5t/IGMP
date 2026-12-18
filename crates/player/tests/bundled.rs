mod common;
use common::Lab;
use igmp_player::{
    Error,
    catalog::hex,
    library::{Profile, Target},
    store::{Address, Bundle, Cancel, Config, Store},
};
use ring::signature::KeyPair;
use std::{
    fs, io,
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Debug)]
struct Archive {
    root: PathBuf,
    opened: Mutex<Vec<String>>,
}
impl Bundle for Archive {
    fn open(&self, name: &str) -> io::Result<Box<dyn io::Read>> {
        self.opened.lock().unwrap().push(name.into());
        Ok(Box::new(fs::File::open(self.root.join(name))?))
    }
}

#[test]
fn embedded_files_are_lazy_pinned_and_checked_like_any_other_library() {
    let lab = Lab::new();
    let first = lab.release("first", 1, 1);
    let other = lab.release("other", 2, 0);
    lab.index(1, vec![first.clone(), other.clone()]);
    let assets = Arc::new(Archive {
        root: lab.temp.path().join("origin"),
        opened: Default::default(),
    });
    let build = |key: &str| {
        let mut cfg = Config::new(
            lab.temp.path().join("fresh"),
            Address::Bundled(assets.clone()),
            key,
        )
        .unwrap();
        cfg.offline = true;
        Store::new(cfg).unwrap()
    };
    let cancel = Cancel::default();
    assert!(matches!(
        build(&"0".repeat(64)).refresh(&cancel),
        Err(Error::Integrity)
    ));
    assets.opened.lock().unwrap().clear();
    let store = build(&hex(lab.key.public_key().as_ref()));
    let index = store.refresh(&cancel).unwrap();
    let offer = store
        .offer(&index, &Profile::default(), "first", Target::Play)
        .unwrap();
    assert!(matches!(
        offer.clone().prepare(None, &cancel),
        Err(Error::Consent)
    ));
    assert_eq!(*assets.opened.lock().unwrap(), ["catalog.json"]);
    let original = fs::read(lab.location(&first.manifest)).unwrap();
    let mut broken = original.clone();
    broken[0] ^= 1;
    fs::write(lab.location(&first.manifest), broken).unwrap();
    let terms = first.terms();
    assert!(matches!(
        offer.clone().prepare(terms.as_deref(), &cancel),
        Err(Error::Integrity)
    ));
    fs::write(lab.location(&first.manifest), original).unwrap();
    let pack = offer.prepare(terms.as_deref(), &cancel).unwrap();
    assert!(matches!(
        pack.resolve("song", false, &cancel),
        Err(Error::Missing)
    ));
    assert!(pack.resolve("song", true, &cancel).unwrap().is_file());
    let count = assets.opened.lock().unwrap().len();
    assert_eq!(count, 4);
    pack.resolve("song", true, &cancel).unwrap();
    let files = assets.opened.lock().unwrap();
    assert_eq!(count, files.len());
    assert!(!files.iter().any(|s| s.contains(&other.manifest.sha256)));
    assert_eq!(store.stats().external, 0);
}
