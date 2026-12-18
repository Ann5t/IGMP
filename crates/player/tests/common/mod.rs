use igmp_player::{
    catalog::{Blob, Catalog, Notice, Release, hash, hex},
    store::{Address, Cancel, Config, Index, Store},
};
use igmp_protocol::Text;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::json;
use std::{fs, path::PathBuf};

pub struct Lab {
    pub temp: tempfile::TempDir,
    pub key: Ed25519KeyPair,
    pub store: Store,
}
impl Lab {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let key = Ed25519KeyPair::from_pkcs8(
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let mut cfg = Config::new(
            temp.path().join("data"),
            Address::Local(temp.path().join("origin")),
            &hex(key.public_key().as_ref()),
        )
        .unwrap();
        cfg.offline = true;
        fs::create_dir_all(temp.path().join("origin/blobs")).unwrap();
        let store = Store::new(cfg).unwrap();
        Self { temp, key, store }
    }
    pub fn location(&self, b: &Blob) -> PathBuf {
        self.temp.path().join("origin/blobs").join(&b.sha256)
    }
    pub fn blob(&self, bytes: &[u8]) -> Blob {
        let b = Blob {
            sha256: hash(bytes),
            size: bytes.len() as u64,
        };
        fs::write(self.location(&b), bytes).unwrap();
        b
    }
    pub fn release(&self, id: &str, revision: u32, terms: u32) -> Release {
        let audio = self.blob(&i16::to_le_bytes(1024 * revision as i16).repeat(24000));
        let m = json!({
            "id":id,"revision":revision,"save_version":0,
            "program":{"type":"playlist","tracks":["song"],"gap_ms":1200000,"background":""},
            "assets":{"song":{"format":"pcm","source":{"type":"library","file":audio}}},
            "next":{"en":"Next","zh":"下一首"}
        });
        Release {
            id: id.to_string(),
            revision,
            title: Text::new(id, id),
            api: 1,
            required: vec!["playlist-1".into()],
            optional: vec![],
            manifest: self.blob(&serde_json::to_vec(&m).unwrap()),
            notice: (terms > 0).then_some(Notice {
                version: terms,
                text: Text::new("Read and confirm", "请确认"),
                links: vec![],
            }),
            download_bytes: audio.size,
        }
    }
    pub fn publish(&self, sequence: u64, releases: Vec<Release>, revoked: Vec<String>) {
        let body = serde_json::to_string(&Catalog {
            schema: 1,
            sequence,
            releases,
            revoked,
        })
        .unwrap();
        self.publish_body(body);
    }
    pub fn publish_body(&self, body: String) {
        let signature = hex(self.key.sign(body.as_bytes()).as_ref());
        fs::write(
            self.temp.path().join("origin/catalog.json"),
            serde_json::to_vec(&json!({"body":body,"signature":signature})).unwrap(),
        )
        .unwrap();
    }
    pub fn index(&self, seq: u64, releases: Vec<Release>) -> Index {
        self.publish(seq, releases, vec![]);
        self.store.refresh(&Cancel::default()).unwrap()
    }
}
