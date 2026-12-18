mod common;
use common::Lab;
use crossbeam_channel::{Receiver, unbounded};
use igmp_player::{
    Result,
    library::{Profile, Target},
    output::{OpenDevice, Reader, Stream},
    transport::{Command, Controller, Phase, Problem, Snapshot},
};
use std::time::{Duration, Instant};

struct Handle;
impl Stream for Handle {
    fn pause(&self) -> Result<()> {
        Ok(())
    }
    fn resume(&self) -> Result<()> {
        Ok(())
    }
}

struct Host {
    controller: Controller,
    snapshots: Receiver<Snapshot>,
    outputs: Receiver<Reader>,
}
impl Host {
    fn new(lab: &Lab) -> Self {
        let (tx, outputs) = unbounded();
        let open: OpenDevice = Box::new(move |r| {
            tx.send(r).unwrap();
            Ok(Box::new(Handle))
        });
        let (events, snapshots) = unbounded();
        let controller = Controller::start(lab.store.clone(), open, false, move |s| {
            let _ = events.send(s);
        })
        .unwrap();
        let host = Self {
            controller,
            snapshots,
            outputs,
        };
        host.until(|s| !s.refreshing && !s.items.is_empty());
        host
    }
    fn until(&self, check: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let end = Instant::now() + Duration::from_secs(6);
        loop {
            let s = self
                .snapshots
                .recv_deadline(end)
                .expect("expected snapshot within six seconds");
            if check(&s) {
                return s;
            }
        }
    }
    fn select(&self, id: &str) {
        self.controller
            .send(Command::Select(id.into(), Target::Play));
    }
    fn device(&self) -> Reader {
        self.outputs.recv_timeout(Duration::from_secs(5)).unwrap()
    }
}
fn consume(r: &mut Reader) -> f32 {
    let mut samples = [0.; 4800];
    r.fill(&mut samples, 48000, 2, |v| v);
    samples[0]
}

#[test]
fn pause_cancels_a_handoff_before_output_and_old_callbacks_cannot_resume() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("a", 1, 0), lab.release("b", 2, 0)]);
    let h = Host::new(&lab);
    h.select("a");
    let mut a = h.device();
    assert!(Profile::load(&lab.store).unwrap().active.is_none());
    let first = consume(&mut a);
    assert!(first > 0.);
    h.until(|s| s.playing() && s.current.as_ref().unwrap().id == "a");
    h.select("b");
    let mut trial = h.device();
    assert_eq!(consume(&mut a), 0.);
    h.controller.send(Command::Pause);
    let saved = h.until(|s| s.phase == Phase::Paused);
    assert_eq!(saved.current.unwrap().id, "a");
    assert_eq!(consume(&mut trial), 0.);
    assert_eq!(
        Profile::load(&lab.store).unwrap().active.as_deref(),
        Some("a")
    );
    h.controller.send(Command::Next);
    h.until(|s| s.phase == Phase::Paused);
    assert!(h.outputs.try_recv().is_err());
    h.controller.send(Command::Play);
    let mut resumed = h.device();
    assert_eq!(consume(&mut resumed), first);
    h.until(|s| s.playing());
    h.controller.send(Command::Interrupt);
    h.until(|s| s.phase == Phase::Paused);
    assert_eq!(consume(&mut resumed), 0.);
    h.controller.send(Command::Play);
    h.until(|s| s.playing());
    assert_eq!(consume(&mut resumed), first);
    h.select("b");
    let mut next = h.device();
    assert_eq!(consume(&mut next), first * 2.);
    h.until(|s| s.current.as_ref().is_some_and(|v| v.id == "b"));
    assert_eq!(
        Profile::load(&lab.store).unwrap().active.as_deref(),
        Some("b")
    );
}

#[test]
fn a_stale_confirmation_never_authorizes_the_next_selection() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("a", 1, 1), lab.release("b", 2, 2)]);
    let h = Host::new(&lab);
    let initial = lab.store.stats().library;
    h.select("a");
    let a = h.until(|s| s.consent.is_some()).consent.unwrap();
    h.select("b");
    let b = h
        .until(|s| s.consent.as_ref().is_some_and(|n| n.title.en == "b"))
        .consent
        .unwrap();
    h.controller.send(Command::Confirm(a.ticket));
    h.controller.send(Command::Cancel);
    h.until(|s| s.consent.is_none());
    assert_eq!(initial, lab.store.stats().library);
    assert!(h.outputs.try_recv().is_err());
    h.select("b");
    let new = h.until(|s| s.consent.is_some()).consent.unwrap();
    assert_ne!(new.ticket, b.ticket);
    h.controller.send(Command::Confirm(new.ticket));
    let mut reader = h.device();
    consume(&mut reader);
    h.until(|s| s.playing());
    assert!(
        !Profile::load(&lab.store)
            .unwrap()
            .installed
            .contains_key("a")
    );
}

#[test]
fn refresh_rejects_stale_ui_actions_and_dismisses_withdrawn_consent() {
    let lab = Lab::new();
    let first = lab.release("a", 1, 1);
    lab.index(1, vec![first.clone()]);
    let h = Host::new(&lab);
    h.select("a");
    let ticket = h.until(|s| s.consent.is_some()).consent.unwrap().ticket;
    let second = lab.release("a", 2, 0);
    lab.publish(2, vec![second], vec![first.manifest.sha256]);
    h.controller.send(Command::Refresh);
    let refreshed = h.until(|s| s.catalog_sequence == 2);
    assert!(refreshed.consent.is_none());
    assert_eq!(refreshed.problem, Some(Problem::Incompatible));
    h.controller.send(Command::Confirm(ticket));
    h.controller
        .send(Command::FromCatalog(1, "a".into(), Target::Play));
    h.controller.send(Command::Language(true));
    let stale = h.until(|s| s.zh);
    assert!(stale.loading.is_none() && stale.current.is_none());
    assert!(h.outputs.try_recv().is_err());
    h.controller
        .send(Command::FromCatalog(2, "a".into(), Target::Play));
    let mut a = h.device();
    assert!(consume(&mut a) > 0.);
    assert_eq!(h.until(|s| s.playing()).current.unwrap().revision, 2);
}

#[test]
fn failed_device_before_confirmation_recovers_the_old_deck() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("a", 1, 0), lab.release("b", 2, 0)]);
    let h = Host::new(&lab);
    h.select("a");
    let mut a = h.device();
    let level = consume(&mut a);
    h.until(|s| s.playing());
    h.select("b");
    let mut b = h.device();
    b.fault().signal();
    let failed = h.until(|s| s.problem == Some(Problem::Device));
    assert_eq!(failed.current.unwrap().id, "a");
    assert_eq!(consume(&mut b), 0.);
    assert_eq!(consume(&mut h.device()), level);
}

#[test]
fn losing_a_device_during_playback_requires_an_explicit_resume() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("a", 1, 0)]);
    let h = Host::new(&lab);
    h.select("a");
    let mut a = h.device();
    consume(&mut a);
    h.until(|s| s.playing());
    a.fault().signal();
    h.until(|s| s.problem == Some(Problem::Device) && s.phase == Phase::Paused);
    assert_eq!(consume(&mut a), 0.);
    assert!(h.outputs.try_recv().is_err());
    h.controller.send(Command::Play);
    assert!(consume(&mut h.device()) > 0.);
}

/// Real wall time, no virtual clock. The first short track is consumed from a
/// simulated callback. Then neither the host nor the test polls for completion.
#[test]
#[ignore = "wall-clock acceptance check: one silent twenty-minute interval"]
fn twenty_minute_rest_reopens_the_device_on_its_own() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("rest", 1, 0)]);
    let host = Host::new(&lab);
    host.select("rest");
    let mut reader = host.device();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(50));
        assert!(consume(&mut reader) > 0.);
    }
    let then = Instant::now();
    host.until(|s| s.phase == Phase::Gap);
    let mut next = host
        .outputs
        .recv_timeout(Duration::from_secs(1215))
        .expect("automatic wake");
    let delay = then.elapsed();
    assert!((1199.5..=1215.).contains(&delay.as_secs_f64()), "{delay:?}");
    assert_eq!(consume(&mut reader), 0.);
    assert!(consume(&mut next) > 0.);
    host.until(|s| s.phase == Phase::Playing);
    host.controller.send(Command::Stop);
    host.until(|s| s.phase == Phase::Idle);
    println!("silence then automatic reopen: {delay:?}");
}
