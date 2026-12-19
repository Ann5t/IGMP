//! A real HTTPS server on loopback. Keys and trust are local to one test.
//! Production clients never get the test root or a plaintext fallback.
use super::*;
use crate::{fixtures::Lab, library::Target};
use std::{
    io::{BufRead, BufReader},
    net::{SocketAddr, TcpListener, TcpStream},
    thread::{self, JoinHandle},
};
use ureq::tls::{Certificate, RootCerts, TlsConfig};

struct Server {
    address: SocketAddr,
    closed: Cancel,
    task: Option<JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.closed.cancel();
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
        if let Some(task) = self.task.take() {
            let ok = task.join().is_ok();
            if !thread::panicking() {
                assert!(ok);
            }
        }
    }
}

struct Reply {
    status: &'static str,
    headers: String,
    data: Vec<u8>,
    declared: usize,
}
impl Reply {
    fn ok(data: Vec<u8>) -> Self {
        Self {
            status: "200 OK",
            headers: String::new(),
            declared: data.len(),
            data,
        }
    }
}

fn serve(
    lab: &Lab,
    mut respond: impl FnMut(&str, &str, Vec<u8>) -> Reply + Send + 'static,
) -> (Server, Store) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let mut cfg = lab.store.config().clone();
    cfg.offline = false;
    cfg.address = Address::Https(format!("https://{address}"));
    let mut store = Store::new(cfg).unwrap();
    let pair = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let cert = pair.cert.der().clone();
    let roots = RootCerts::new_with_certs(&[Certificate::from_der(&cert).to_owned()]);
    let tls = TlsConfig::builder().root_certs(roots).build();
    Arc::get_mut(&mut store.0).unwrap().http = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .proxy(None)
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(4)))
        .build()
        .new_agent();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(pair.signing_key.serialize_der());
    let provider = rustls::crypto::CryptoProvider::get_default()
        .unwrap()
        .clone();
    let server = Arc::new(
        rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key.into())
            .unwrap(),
    );
    let origin = lab.temp.path().join("origin");
    let closed = Cancel::default();
    let done = closed.clone();
    let task = thread::spawn(move || {
        for stream in listener.incoming() {
            if done.check().is_err() {
                break;
            }
            let socket = stream.unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut conn = rustls::StreamOwned::new(
                rustls::ServerConnection::new(server.clone()).unwrap(),
                socket,
            );
            let mut reader = BufReader::new(&mut conn);
            let mut request = String::new();
            while request.len() < 16384 && !request.ends_with("\r\n\r\n") {
                if !matches!(reader.read_line(&mut request),Ok(n) if n>0) {
                    break;
                }
            }
            if !request.ends_with("\r\n\r\n") {
                continue;
            }
            let path = request.split_whitespace().nth(1).unwrap();
            assert!(
                path == "/catalog.json"
                    || path
                        .strip_prefix("/blobs/")
                        .is_some_and(|v| valid_hash(v, 64))
                    || path[1..]
                        .split_once('/')
                        .is_some_and(|(prefix, id)| { valid_hash(id, 40) && prefix == &id[..2] })
            );
            let body = fs::read(origin.join(&path[1..])).unwrap();
            let reply = respond(path, &request.to_ascii_lowercase(), body);
            let response = format!(
                "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n",
                reply.status, reply.declared, reply.headers
            );
            if conn.write_all(response.as_bytes()).is_ok() {
                let _ = conn.write_all(&reply.data);
                conn.conn.send_close_notify();
                let _ = conn.flush();
            }
        }
    });
    (
        Server {
            address,
            closed,
            task: Some(task),
        },
        store,
    )
}

#[test]
fn interrupted_audio_is_not_a_disk_error_and_only_the_missing_bytes_are_retried() {
    let lab = Lab::new();
    lab.publish(1, vec![lab.release("lake", 1, 0)], vec![]);
    let mut first = true;
    let (_endpoint, store) = serve(&lab, move |_, request, body| {
        if body.len() != 48000 {
            return Reply::ok(body);
        }
        if first {
            first = false;
            let mut reply = Reply::ok(body);
            reply.data.truncate(12000);
            return reply;
        }
        assert!(request.contains("range: bytes=12000-"), "{request}");
        Reply {
            status: "206 Partial Content",
            headers: "Content-Range: bytes 12000-47999/48000\r\n".into(),
            data: body[12000..].to_vec(),
            declared: 36000,
        }
    });
    let cancel = Cancel::default();
    let index = store.refresh(&cancel).unwrap();
    let pack = store
        .offer(&index, &Default::default(), "lake", Target::Play)
        .unwrap()
        .prepare(None, &cancel)
        .unwrap();
    assert!(matches!(
        pack.resolve("song", true, &cancel),
        Err(Error::Network)
    ));
    assert!(matches!(
        pack.resolve("song", false, &cancel),
        Err(Error::Missing)
    ));
    let ready = pack.resolve("song", true, &cancel).unwrap();
    assert_eq!(
        fs::read(ready).unwrap(),
        1024_i16.to_le_bytes().repeat(24000)
    );
    assert!(pack.resolve("song", false, &cancel).is_ok());
}

// Snapshot a local installation before the remote fixture advances. Tests
// share only the signing identity, never a writable cache or origin files.
fn included(lab: &Lab) -> std::path::PathBuf {
    let src = lab.temp.path().join("origin");
    let dest = lab.temp.path().join("included");
    fs::create_dir_all(dest.join("blobs")).unwrap();
    fs::copy(src.join("catalog.json"), dest.join("catalog.json")).unwrap();
    for p in fs::read_dir(src.join("blobs")).unwrap().flatten() {
        fs::copy(p.path(), dest.join("blobs").join(p.file_name())).unwrap();
    }
    dest
}

fn paired(store: &Store, root: std::path::PathBuf, offline: bool) -> Store {
    let mut cfg = store.config().clone();
    let Address::Https(url) = cfg.address else {
        unreachable!()
    };
    cfg.address = Address::Local(root);
    cfg.updates = Some(url);
    cfg.offline = offline;
    let mut pair = Store::new(cfg).unwrap();
    Arc::get_mut(&mut pair.0).unwrap().http = store.0.http.clone();
    pair
}

#[test]
fn bundled_play_does_not_wait_for_https_and_updates_only_after_a_click() {
    use crate::transport::Command;
    use crossbeam_channel::bounded;
    use std::time::Duration;
    let lab = Lab::new();
    let one = lab.release("lake", 1, 0);
    lab.publish(1, vec![one.clone()], vec![]);
    let root = included(&lab);
    lab.publish(2, vec![lab.release("lake", 2, 0), one], vec![]);
    let (arrived, request) = bounded(1);
    let (resume, hold) = bounded(1);
    let (_server, web) = serve(&lab, move |path, _, bytes| {
        if path == "/catalog.json" {
            arrived.send(()).unwrap();
            let _ = hold.recv_timeout(Duration::from_secs(4));
        }
        Reply::ok(bytes)
    });
    let store = paired(&web, root.clone(), false);
    let mut host = crate::host::Host::start(&store);
    request.recv_timeout(Duration::from_secs(3)).unwrap();
    let first = host.until(|s| s.refreshing && !s.items.is_empty());
    assert_eq!(first.catalog_sequence, 1);
    host.select("lake");
    let mut first_device = host.device();
    assert!(crate::host::consume(&mut first_device) > 0.);
    assert!(host.until(|s| s.playing()).refreshing);
    resume.send(()).unwrap();
    let offered = host.until(|s| s.items[0].update);
    assert_eq!(offered.current.unwrap().revision, 1);
    host.controller
        .send(Command::Select("lake".into(), Target::Update));
    let mut updated = host.device();
    assert!(crate::host::consume(&mut updated) > 0.);
    host.until(|s| s.current.as_ref().is_some_and(|p| p.revision == 2));
    host.controller.close();
    let offline = paired(&web, root, true);
    assert_eq!(
        offline
            .refresh(&Cancel::default())
            .unwrap()
            .catalog()
            .sequence,
        2
    );
    let h = crate::host::Host::new(&offline);
    h.select("lake");
    let mut reopened = h.device();
    assert!(crate::host::consume(&mut reopened) > 0.);
    assert_eq!(h.until(|s| s.playing()).current.unwrap().revision, 2);
}

#[test]
fn rejected_channel_refresh_keeps_the_local_player_and_recovers_on_retry() {
    use crate::transport::{Command, Problem};
    let lab = Lab::new();
    let one = lab.release("lake", 1, 0);
    lab.publish(1, vec![one.clone()], vec![]);
    let root = included(&lab);
    lab.publish(2, vec![one, lab.release("lake", 2, 0)], vec![]);
    let mut attempt = 0;
    let (_server, web) = serve(&lab, move |path, _, bytes| {
        assert_eq!(path, "/catalog.json");
        attempt += 1;
        let mut response = Reply::ok(bytes);
        match attempt {
            1 => {
                let mut envelope: serde_json::Value =
                    serde_json::from_slice(&response.data).unwrap();
                envelope["signature"] = "00".repeat(64).into();
                return Reply::ok(serde_json::to_vec(&envelope).unwrap());
            }
            2 => response.data.truncate(30),
            _ => {}
        }
        response
    });
    let store = paired(&web, root, false);
    let mut host = crate::host::Host::start(&store);
    let check = host.until(|s| !s.refreshing && s.library_problem.is_some());
    assert_eq!(check.library_problem, Some(Problem::Integrity));
    assert!(check.cached && check.problem.is_none());
    assert_eq!(store.cached().unwrap().catalog().sequence, 1);
    host.select("lake");
    let mut audio = host.device();
    assert!(crate::host::consume(&mut audio) > 0.);
    host.until(|s| s.playing());
    host.controller.send(Command::Refresh);
    let lost = host.until(|s| s.library_problem == Some(Problem::Network));
    assert!(lost.playing() && lost.problem.is_none() && lost.cached);
    assert_eq!(lost.catalog_sequence, 1);
    host.controller.send(Command::Refresh);
    let ok = host.until(|s| s.catalog_sequence == 2);
    assert!(ok.playing() && ok.library_problem.is_none() && !ok.cached);
    assert!(ok.items[0].update);
    assert_eq!(ok.current.unwrap().revision, 1);
    assert!(crate::host::consume(&mut audio) > 0.);
    host.controller.close();
}

#[test]
fn bundled_first_play_survives_a_newer_index_then_lost_connectivity_and_revocation() {
    use crate::library::Profile;
    let lab = Lab::new();
    let one = lab.release("lake", 1, 0);
    lab.publish(1, vec![one.clone()], vec![]);
    let root = included(&lab);
    let two = lab.release("lake", 2, 1);
    lab.publish(2, vec![two.clone(), one.clone()], vec![]);
    let (_server, web) = serve(&lab, |path, _, bytes| {
        assert_eq!(path, "/catalog.json", "no asset request before update");
        Reply::ok(bytes)
    });
    let cancel = Cancel::default();
    let pair = paired(&web, root.clone(), false);
    let index = pair.refresh(&cancel).unwrap();
    let profile = Profile::default();
    let update = pair
        .offer(&index, &profile, "lake", Target::Update)
        .unwrap();
    assert!(update.needs_consent());
    assert!(matches!(update.prepare(None, &cancel), Err(Error::Consent)));
    let offline = paired(&web, root.clone(), true);
    let cached = offline.refresh(&cancel).unwrap();
    let play = offline
        .offer(&cached, &profile, "lake", Target::Play)
        .unwrap();
    assert_eq!(play.release().revision, 1);
    play.prepare(None, &cancel)
        .unwrap()
        .resolve("song", true, &cancel)
        .unwrap();
    lab.publish(3, vec![two, one.clone()], vec![one.manifest.sha256]);
    pair.refresh(&cancel).unwrap();
    let restarted = paired(&web, root, true);
    let latest = restarted.refresh(&cancel).unwrap();
    assert_eq!(latest.catalog().sequence, 3);
    assert_eq!(
        restarted
            .offer(&latest, &profile, "lake", Target::Play)
            .unwrap()
            .release()
            .revision,
        2
    );
}

#[test]
fn truncated_refresh_keeps_an_existing_offline_library_and_reports_network() {
    let lab = Lab::new();
    let release = lab.release("lake", 1, 0);
    let cancel = Cancel::default();
    let index = lab.index(1, vec![release.clone()]);
    let initial = lab
        .store
        .offer(&index, &Default::default(), "lake", Target::Play)
        .unwrap()
        .prepare(None, &cancel)
        .unwrap();
    initial.resolve("song", true, &cancel).unwrap();
    lab.publish(2, vec![release, lab.release("lake", 2, 0)], vec![]);
    let mut lost = true;
    let (_endpoint, store) = serve(&lab, move |path, _, body| {
        assert_eq!(path, "/catalog.json");
        let mut reply = Reply::ok(body);
        if lost {
            lost = false;
            reply.data.truncate(53);
        }
        reply
    });
    assert!(matches!(store.refresh(&cancel), Err(Error::Network)));
    let index = store.cached().unwrap();
    assert_eq!(index.catalog().sequence, 1);
    let pack = store
        .offer(&index, &Default::default(), "lake", Target::Play)
        .unwrap()
        .prepare(None, &cancel)
        .unwrap();
    assert!(pack.resolve("song", false, &cancel).is_ok());
    assert_eq!(store.refresh(&cancel).unwrap().catalog().sequence, 2);
}

#[test]
fn invalid_range_cannot_poison_subsequent_user_retries() {
    let lab = Lab::new();
    let file = lab.blob(&[73; 900]);
    let mut calls = 0;
    let (_endpoint, store) = serve(&lab, move |_, request, body| {
        calls += 1;
        match calls {
            1 => {
                let mut reply = Reply::ok(body);
                reply.data.truncate(325);
                reply
            }
            2 => {
                assert!(request.contains("range: bytes=325-"));
                Reply {
                    status: "206 Partial Content",
                    headers: "Content-Range: bytes 326-899/900\r\n".into(),
                    data: body[326..].to_vec(),
                    declared: 574,
                }
            }
            _ => {
                assert!(!request.contains("range:"));
                Reply::ok(body)
            }
        }
    });
    let c = Cancel::default();
    assert!(matches!(store.blob(&file, true, &c), Err(Error::Network)));
    assert!(matches!(store.blob(&file, true, &c), Err(Error::Integrity)));
    assert!(matches!(store.blob(&file, false, &c), Err(Error::Missing)));
    assert_eq!(
        fs::read(store.blob(&file, true, &c).unwrap()).unwrap(),
        vec![73; 900]
    );
}

#[test]
fn restart_works_when_a_server_ignores_or_refuses_ranges() {
    for refuse in [false, true] {
        let lab = Lab::new();
        let file = lab.blob(&[19; 1400]);
        let c = Cancel::default();
        {
            let (_endpoint, store) = serve(&lab, |_, _, body| {
                let mut reply = Reply::ok(body);
                reply.data.truncate(225);
                reply
            });
            assert!(matches!(store.blob(&file, true, &c), Err(Error::Network)));
        }
        let mut first = true;
        let (_endpoint, store) = serve(&lab, move |_, request, body| {
            if first {
                first = false;
                assert!(request.contains("range: bytes=225-"));
                if refuse {
                    let mut reply = Reply::ok(vec![]);
                    reply.status = "416 Range Not Satisfiable";
                    return reply;
                }
            } else {
                assert!(!request.contains("range:"));
            }
            Reply::ok(body)
        });
        let ready = store.blob(&file, true, &c).unwrap();
        assert_eq!(fs::read(&ready).unwrap(), vec![19; 1400]);
        assert_eq!(store.stats().bytes, 1400);
        assert_eq!(ready.parent().unwrap().read_dir().unwrap().count(), 1);
    }
}

#[test]
fn changed_bytes_on_a_resumed_transfer_fail_whole_file_verification() {
    let lab = Lab::new();
    let file = lab.blob(&[51; 3100]);
    let mut calls = 0;
    let (_endpoint, store) = serve(&lab, move |_, request, mut body| {
        calls += 1;
        match calls {
            1 => {
                body[50] ^= 1;
                let mut reply = Reply::ok(body);
                reply.data.truncate(60);
                reply
            }
            2 => {
                assert!(request.contains("range: bytes=60-"));
                Reply {
                    status: "206 Partial Content",
                    headers: "Content-Range: bytes 60-3099/3100\r\n".into(),
                    declared: 3040,
                    data: body[60..].to_vec(),
                }
            }
            _ => {
                assert!(!request.contains("range:"));
                Reply::ok(body)
            }
        }
    });
    let c = Cancel::default();
    assert!(matches!(store.blob(&file, true, &c), Err(Error::Network)));
    assert!(matches!(store.blob(&file, true, &c), Err(Error::Integrity)));
    assert!(matches!(store.blob(&file, false, &c), Err(Error::Missing)));
    assert_eq!(
        fs::read(store.blob(&file, true, &c).unwrap()).unwrap(),
        vec![51; 3100]
    );
}

#[test]
fn an_external_object_can_resume_after_restart_and_partial_audio_is_never_played() {
    let lab = Lab::new();
    let samples = 145_i16.to_le_bytes().repeat(60_000);
    let id = format!("{:x}", Sha1::digest(&samples));
    let size = samples.len() as u64;
    let relative = format!("{}/{}", &id[..2], id);
    let path = lab.temp.path().join("origin").join(&relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, &samples).unwrap();
    let mut first = true;
    let (_endpoint, store) = serve(&lab, move |uri, request, body| {
        assert_eq!(&uri[1..], relative);
        if first {
            first = false;
            let mut reply = Reply::ok(body);
            reply.data.truncate(70000);
            return reply;
        }
        assert!(request.contains("range: bytes=70000-"));
        Reply {
            status: "206 Partial Content",
            headers: "Content-Range: bytes 70000-119999/120000\r\n".into(),
            declared: 50000,
            data: body[70000..].to_vec(),
        }
    });
    let Address::Https(url) = &store.config().address else {
        unreachable!()
    };
    let reopen = |offline| {
        let mut cfg = store.config().clone();
        cfg.offline = offline;
        let mut instance = Store::new(cfg).unwrap();
        // The test server uses an ephemeral port. Keep it local to this test
        // without relaxing the production origin validation.
        let inner = Arc::get_mut(&mut instance.0).unwrap();
        inner.config.origins = vec![url.clone()];
        inner.http = store.0.http.clone();
        instance
    };
    let c = Cancel::default();
    let original = reopen(false);
    assert!(matches!(
        original.object(url, &id, size, true, &c),
        Err(Error::Network)
    ));
    assert_eq!(original.stats().bytes, 70_000);
    drop(original);
    let offline = reopen(true);
    assert!(matches!(
        offline.object(url, &id, size, true, &c),
        Err(Error::Missing)
    ));
    assert_eq!(offline.stats().external, 0);
    let restored = reopen(false);
    let verified = restored.object(url, &id, size, true, &c).unwrap();
    assert_eq!(fs::read(&verified).unwrap(), samples);
    assert!(!verified.with_extension("partial").exists());
    assert_eq!(restored.stats().bytes, 50_000);
    assert_eq!(restored.stats().external, 1);
    assert_eq!(
        reopen(true).object(url, &id, size, false, &c).unwrap(),
        verified
    );
}

#[test]
fn overlapping_requests_for_the_same_bytes_share_one_transfer() {
    let lab = Lab::new();
    let file = lab.blob(&[72; 3200]);
    let (_endpoint, store) = serve(&lab, |_, _, body| {
        thread::sleep(Duration::from_millis(85));
        Reply::ok(body)
    });
    let barrier = std::sync::Barrier::new(3);
    thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                barrier.wait();
                let path = store.blob(&file, true, &Cancel::default()).unwrap();
                assert_eq!(fs::read(path).unwrap(), vec![72; 3200]);
            });
        }
    });
    assert_eq!(store.stats().bytes, file.size);
    assert_eq!(store.stats().library, 1);
}

#[test]
fn a_cancelled_waiter_does_not_interrupt_a_shared_download_or_block_playback() {
    let lab = Lab::new();
    let file = lab.blob(&[83; 1200]);
    let (started, fetching) = std::sync::mpsc::channel();
    let (allow, release) = std::sync::mpsc::channel();
    let (_endpoint, store) = serve(&lab, move |_, _, body| {
        started.send(()).unwrap();
        release.recv_timeout(Duration::from_secs(4)).unwrap();
        Reply::ok(body)
    });
    let cancel = Cancel::default();
    let (done, result) = std::sync::mpsc::channel();
    thread::scope(|scope| {
        let first = scope.spawn(|| store.blob(&file, true, &Cancel::default()));
        fetching.recv_timeout(Duration::from_secs(3)).unwrap();
        let second = scope.spawn(|| done.send(store.blob(&file, true, &cancel)).unwrap());
        assert!(matches!(
            store.blob(&file, false, &Cancel::default()),
            Err(Error::Missing)
        ));
        assert!(matches!(
            result.recv_timeout(Duration::from_millis(85)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ));
        cancel.cancel();
        assert!(matches!(
            result.recv_timeout(Duration::from_secs(2)),
            Ok(Err(Error::Cancelled))
        ));
        second.join().unwrap();
        allow.send(()).unwrap();
        assert_eq!(
            fs::read(first.join().unwrap().unwrap()).unwrap(),
            vec![83; 1200]
        );
    });
    assert_eq!(store.stats().library, 1);
    assert_eq!(store.stats().bytes, file.size);
}

#[test]
fn an_interrupted_opening_track_reports_the_real_cause_and_can_be_reopened() {
    use crate::session::Session;
    let lab = Lab::new();
    lab.publish(1, vec![lab.release("lake", 1, 0)], vec![]);
    let mut first = true;
    let (_endpoint, store) = serve(&lab, move |_, _, body| {
        let mut reply = Reply::ok(body);
        if first && reply.data.len() == 48000 {
            first = false;
            reply.data.truncate(3800);
        }
        reply
    });
    let c = Cancel::default();
    let index = store.refresh(&c).unwrap();
    let pack = store
        .offer(&index, &Default::default(), "lake", Target::Play)
        .unwrap()
        .prepare(None, &c)
        .unwrap();
    assert!(matches!(
        Session::open(pack.clone(), 42, 48000, c.clone()),
        Err(Error::Network)
    ));
    let mut session = Session::open(pack, 42, 48000, c).unwrap();
    let mut audio = vec![];
    assert_eq!(session.render(2048, &mut audio).unwrap(), 2048);
    assert!(audio.iter().any(|v| *v > 0.));
}

// Minimal API-1 playlist, deliberately without the SDK's optional preload hint.
fn playlist(lab: &Lab, count: usize) {
    let mut release = lab.release("lake", 1, 0);
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(lab.location(&release.manifest)).unwrap()).unwrap();
    for n in 1..count {
        let track = format!("song{n}");
        let blob = lab.blob(&((n as i16 + 1) * 1024).to_le_bytes().repeat(24_000));
        manifest["program"]["tracks"]
            .as_array_mut()
            .unwrap()
            .push(track.clone().into());
        manifest["assets"][track] = serde_json::json!({
            "format":"pcm","source":{"type":"library","file":blob}
        });
    }
    release.manifest = lab.blob(&serde_json::to_vec(&manifest).unwrap());
    release.download_bytes = count as u64 * 48000;
    lab.publish(1, vec![release], vec![]);
}

#[test]
fn slow_playlist_starts_before_preload_and_counts_every_track_for_offline_use() {
    use crate::host::{Host, consume};
    let lab = Lab::new();
    playlist(&lab, 3);
    let (tx, rx) = std::sync::mpsc::channel();
    let (_endpoint, store) = serve(&lab, move |_, _, body| {
        if body.len() == 48000 && body[1] == 8 {
            rx.recv_timeout(Duration::from_secs(3))
                .expect("first block before second song");
        }
        Reply::ok(body)
    });
    let h = Host::new(&store);
    h.select("lake");
    let mut reader = h.device();
    assert!(consume(&mut reader) > 0.);
    let started = h.until(|s| s.playing());
    assert!(!started.progress.ready());
    tx.send(()).unwrap();
    let ready = h.until(|s| s.progress.ready());
    assert_eq!(ready.progress.total, 3);
    assert_eq!(store.stats().library, 5);
    h.controller.send(crate::transport::Command::Stop);
    h.until(|s| s.current.is_none());
}

#[test]
fn a_recovered_track_is_reported_while_the_next_retry_is_still_blocked() {
    use crate::host::{Host, consume};
    let lab = Lab::new();
    playlist(&lab, 3);
    let mut requests = [0; 3];
    let (unblock, blocked) = std::sync::mpsc::channel();
    let (_endpoint, store) = serve(&lab, move |_, _, body| {
        if body.len() == 48_000 {
            let index = (body[1] / 4 - 1) as usize;
            requests[index] += 1;
            if index > 0 && requests[index] == 1 {
                let mut failure = Reply::ok(vec![]);
                failure.status = "503 Service Unavailable";
                return failure;
            }
            if index == 2 {
                assert_eq!(requests, [1, 2, 2]);
                let _ = blocked.recv_timeout(Duration::from_secs(3));
            }
        }
        Reply::ok(body)
    });
    let h = Host::new(&store);
    h.select("lake");
    let mut reader = h.device();
    assert!(consume(&mut reader) > 0.);
    let first = h.until(|s| s.progress.done == 3);
    assert_eq!(first.progress.missing, 2);
    assert!(first.progress.retrying);
    let partial = h.until(|s| s.progress.missing < 2);
    assert_eq!(
        partial.progress.missing, 1,
        "do not wait for the whole retry batch"
    );
    assert!(partial.playing() && partial.progress.retrying && partial.problem.is_none());
    unblock.send(()).unwrap();
    assert!(!h.until(|s| s.progress.ready()).progress.retrying);
    assert!(h.outputs.try_recv().is_err());
}

#[test]
fn a_brief_outage_recovers_in_the_background_without_restarting_ready_tracks() {
    use crate::host::{Host, consume};
    let lab = Lab::new();
    playlist(&lab, 3);
    let mut files = [0; 3];
    let (_endpoint, store) = serve(&lab, move |_, request, body| {
        if body.len() == 48000 {
            let index = (body[1] / 4 - 1) as usize;
            files[index] += 1;
            if index == 1 {
                if files[index] == 1 {
                    let mut reply = Reply::ok(body);
                    reply.data.truncate(6000);
                    return reply;
                }
                assert_eq!(files, [1, 2, 1]);
                assert!(request.contains("range: bytes=6000-"));
                return Reply {
                    status: "206 Partial Content",
                    headers: "Content-Range: bytes 6000-47999/48000\r\n".into(),
                    declared: 42000,
                    data: body[6000..].to_vec(),
                };
            }
            assert_eq!(files[index], 1);
        }
        Reply::ok(body)
    });
    let h = Host::new(&store);
    h.select("lake");
    let mut reader = h.device();
    assert!(consume(&mut reader) > 0.);
    let partial = h.until(|s| s.progress.done == 3);
    assert_eq!(partial.progress.missing, 1);
    assert!(!partial.progress.ready());
    let ready = h.until(|s| s.progress.ready() || s.problem.is_some());
    assert!(ready.playing() && ready.progress.ready() && ready.problem.is_none());
    assert!(consume(&mut reader) > 0.);
    assert!(h.outputs.try_recv().is_err());
    assert_eq!(store.stats().library, 6);
}

/// The volume is a 384 KiB tmpfs in a private mount namespace. No part
/// of this test grows with the size of the filesystem it runs on.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires IGMP_TEST_SMALL_VOLUME with a private 384 KiB capacity"]
fn full_disk_preserves_active_revision_and_retry_works_after_space_is_freed() {
    use crate::{
        host::{Host, consume},
        library::Profile,
        transport::{Command, Problem},
    };
    let volume = std::env::var_os("IGMP_TEST_SMALL_VOLUME").expect("isolated 384 KiB volume");
    let data = tempfile::tempdir_in(volume).unwrap();
    let mut padding = tempfile::tempfile_in(data.path()).unwrap();
    padding.write_all(&vec![0; 192 * 1024]).unwrap();
    let mut lab = Lab::new();
    let mut config = lab.store.config().clone();
    config.data = data.path().to_path_buf();
    lab.store = Store::new(config).unwrap();
    let old = lab.release("lake", 1, 0);
    lab.publish(1, vec![old.clone()], vec![]);
    let (_endpoint, store) = serve(&lab, |_, _, body| Reply::ok(body));
    let h = Host::new(&store);
    h.select("lake");
    let mut first = h.device();
    assert!(consume(&mut first) > 0.);
    h.until(|s| s.playing() && s.progress.ready());
    let profile = store.root().join("profile.json");
    let original = fs::read(&profile).unwrap();

    let mut next = lab.release("lake", 2, 0);
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(lab.location(&next.manifest)).unwrap()).unwrap();
    let track = lab.blob(&2048_i16.to_le_bytes().repeat(96 * 1024));
    manifest["assets"]["song"]["source"]["file"] = serde_json::json!(track);
    next.manifest = lab.blob(&serde_json::to_vec(&manifest).unwrap());
    next.download_bytes = track.size;
    lab.publish(2, vec![old, next], vec![]);
    h.controller.send(Command::Refresh);
    h.until(|s| s.catalog_sequence == 2);
    h.controller
        .send(Command::Select("lake".into(), Target::Update));
    let failed = h.until(|s| s.problem.is_some());
    assert_eq!(failed.problem, Some(Problem::Storage));
    assert_eq!(failed.current.unwrap().revision, 1);
    assert!(consume(&mut first) > 0.);
    // Confirm this was an OS write failure, not a simulated loader error.
    assert!(matches!(store.blob(&track,true,&Cancel::default()),
        Err(Error::Io(e)) if e.kind()==io::ErrorKind::StorageFull));
    assert_eq!(fs::read(&profile).unwrap(), original);
    assert!(matches!(
        store.blob(&track, false, &Cancel::default()),
        Err(Error::Missing)
    ));
    drop(padding);

    h.controller.send(Command::Retry);
    let mut second = h.device();
    assert!(consume(&mut second) > 0.);
    h.until(|s| s.playing() && s.current.as_ref().unwrap().revision == 2 && s.progress.ready());
    let saved = Profile::load(&store).unwrap();
    assert_eq!(saved.installed["lake"].current.revision, 2);
    assert_eq!(
        saved.installed["lake"].previous.as_ref().unwrap().revision,
        1
    );
    assert!(
        fs::read_dir(store.root().join("blobs"))
            .unwrap()
            .all(|entry| entry.unwrap().path().extension().is_none())
    );
}

#[test]
fn an_unavailable_song_does_not_replace_the_offline_set_with_one_track() {
    use crate::session::Session;
    let lab = Lab::new();
    playlist(&lab, 3);
    let c = Cancel::default();
    let store = &lab.store;
    let index = store.refresh(&c).unwrap();
    let pack = store
        .offer(&index, &Default::default(), "lake", Target::Play)
        .unwrap()
        .prepare(None, &c)
        .unwrap();
    let mut s = Session::open(pack, 4, 48000, c).unwrap();
    let required = s.take_prefetch();
    assert_eq!(required.len(), 3);
    assert!(s.take_prefetch().is_empty());
    s.skip().unwrap();
    assert_eq!(s.metrics().rejected, 1);
    assert_eq!(s.take_prefetch(), required);
}

#[test]
fn an_explicitly_offline_start_uses_the_cached_index_without_false_errors_or_requests() {
    use crate::host::{Host, consume};
    let lab = Lab::new();
    let cancel = Cancel::default();
    let index = lab.index(1, vec![lab.release("lake", 1, 0)]);
    let pack = lab
        .store
        .offer(&index, &Default::default(), "lake", Target::Play)
        .unwrap()
        .prepare(None, &cancel)
        .unwrap();
    pack.resolve("song", true, &cancel).unwrap();
    let mut config = lab.store.config().clone();
    config.address = Address::Https("https://offline.invalid".into());
    config.offline = true;
    let store = Store::new(config).unwrap();
    assert_eq!(store.refresh(&cancel).unwrap().catalog().sequence, 1);
    let h = Host::new(&store);
    h.controller.send(crate::transport::Command::Language(true));
    let loaded = h.until(|s| s.zh);
    assert!(loaded.cached && loaded.problem.is_none());
    h.select("lake");
    let mut reader = h.device();
    assert!(consume(&mut reader) > 0.);
    h.until(|s| s.progress.ready() && s.playing());
    assert_eq!(store.stats().library, 0);
    assert_eq!(store.stats().bytes, 0);
}

#[test]
fn absent_remote_objects_do_not_consume_the_network_retry_budget() {
    let lab = Lab::new();
    let file = lab.blob(&[9; 4000]);
    for code in ["404 Not Found", "410 Gone"] {
        let (_endpoint, store) = serve(&lab, move |_, _, _| {
            let mut reply = Reply::ok(vec![]);
            reply.status = code;
            reply
        });
        assert!(matches!(
            store.blob(&file, true, &Cancel::default()),
            Err(Error::Missing)
        ));
    }
}

#[test]
fn a_large_offline_queue_is_bounded_and_stop_cancels_the_delayed_retry() {
    use crate::{
        host::{Host, consume},
        transport::Command,
    };
    let lab = Lab::new();
    playlist(&lab, 8);
    let (tx, rx) = std::sync::mpsc::channel();
    let (_endpoint, store) = serve(&lab, move |_, _, body| {
        if body.len() == 48_000 && body[1] != 4 {
            tx.send(()).unwrap();
            return Reply {
                status: "503 Service Unavailable",
                headers: String::new(),
                data: vec![],
                declared: 0,
            };
        }
        Reply::ok(body)
    });
    let h = Host::new(&store);
    h.select("lake");
    let mut reader = h.device();
    assert!(consume(&mut reader) > 0.);
    let partial = h.until(|s| s.progress.done == 8);
    assert!(partial.playing());
    assert_eq!(partial.progress.missing, 7);
    assert_eq!(
        rx.try_iter().count(),
        3,
        "stop requesting after three errors"
    );
    h.controller.send(Command::Stop);
    h.until(|s| s.current.is_none());
    // Wait past the first one-second retry. Keeping the server alive
    // distinguishes a cancelled worker from a dead test connection.
    assert!(matches!(
        rx.recv_timeout(Duration::from_millis(1300)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    ));
}
