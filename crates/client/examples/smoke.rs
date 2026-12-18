//! Run a muted, timed platform smoke check in an isolated test profile.
//! Arguments are a paired checkout's output, private data dir, then pack ids.
use igmp_client::device;
use igmp_player::{
    library::Target,
    store::{Address, Config, Store},
    transport::{Command, Controller, Phase, Snapshot},
};
use std::{
    env,
    error::Error,
    fs,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

fn wait(rx: &mpsc::Receiver<Snapshot>, condition: impl Fn(&Snapshot) -> bool) -> Snapshot {
    let end = Instant::now() + Duration::from_secs(12);
    loop {
        let s = rx
            .recv_timeout(end.saturating_duration_since(Instant::now()))
            .expect("snapshot timeout");
        if s.problem.is_some() {
            panic!("playback check: {:?}", s.problem)
        }
        if condition(&s) {
            return s;
        }
    }
}
fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let out = PathBuf::from(args.next().expect("library build output"));
    let data = PathBuf::from(args.next().expect("private test profile"));
    if !data
        .components()
        .any(|v| v.as_os_str() == "lab" || v.as_os_str() == "target" || v.as_os_str() == "tmp")
    {
        return Err("use a dedicated lab directory".into());
    }
    let mut cfg = Config::new(
        data,
        Address::Local(out.join("library")),
        &fs::read_to_string(out.join("public.hex"))?,
    )?;
    cfg.offline = true;
    cfg.origins = env::var("IGMP_LAB_ORIGIN").into_iter().collect();
    cfg.object_roots = env::var_os("IGMP_LAB_OBJECTS")
        .into_iter()
        .map(PathBuf::from)
        .collect();
    let store = Store::new(cfg)?;
    let t = Instant::now();
    let (tx, rx) = mpsc::channel();
    let open = if env::var_os("IGMP_LAB_REOPEN").is_some() {
        device::output_with_policy(true, true)
    } else {
        device::output(true)
    };
    let mut host = Controller::start(store, open, false, move |s| {
        println!(
            "{}ms {:?} current={:?} preparing={:?} downloads={:?} problem={:?}",
            t.elapsed().as_millis(),
            s.phase,
            s.current.as_ref().map(|p| (&p.id, p.revision)),
            s.loading,
            s.progress,
            s.problem
        );
        let _ = tx.send(s);
    })?;
    wait(&rx, |s| !s.refreshing && !s.items.is_empty());
    let period = env::var("IGMP_LAB_SECONDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);
    for id in args.map(|s| s.to_string_lossy().into_owned()) {
        host.send(Command::Select(id.clone(), Target::Play));
        let chosen = |s: &Snapshot| s.playing() && s.current.as_ref().is_some_and(|v| v.id == id);
        let first = wait(&rx, |s| s.consent.is_some() || chosen(s));
        if let Some(n) = first.consent {
            // Local fixture only. Consent cannot carry over to a real user.
            host.send(Command::Confirm(n.ticket));
            wait(&rx, chosen);
        }
        std::thread::sleep(Duration::from_secs(period));
        host.send(Command::Interrupt);
        wait(&rx, |s| s.phase == Phase::Paused);
        host.send(Command::Next);
        wait(&rx, |s| s.phase == Phase::Paused);
        host.send(Command::Play);
        wait(&rx, chosen);
        std::thread::sleep(Duration::from_millis(900));
    }
    host.send(Command::Stop);
    wait(&rx, |s| s.phase == Phase::Idle);
    host.close();
    println!("ok muted device smoke");
    Ok(())
}
