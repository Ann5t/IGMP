use super::*;
use crate::{
    library::{Offer, Package},
    output::RATE,
    session::PreviewTargets,
};
use std::time::Instant;

pub(super) fn index(store: Store, mail: Mailbox, cancel: Cancel) {
    thread::spawn(move || mail.post(Message::Index(store.refresh(&cancel))));
}
pub(super) fn prepare(
    ticket: u64,
    offer: Offer,
    consent: Option<String>,
    cancel: Cancel,
    mail: Mailbox,
) {
    thread::spawn(move || {
        let ready = offer
            .prepare(consent.as_deref(), &cancel)
            .and_then(|pack| Session::open(pack, fastrand::u64(..), RATE, cancel.clone()))
            .map(Box::new);
        if cancel.check().is_ok() {
            mail.post(Message::Ready(ticket, ready));
        }
    });
}
pub(super) fn artwork(
    key: String,
    tall: bool,
    pack: Arc<Package>,
    ticket: u64,
    cancel: Cancel,
    mail: Mailbox,
) {
    thread::spawn(move || {
        let path = pack.artwork(&key, tall, true, &cancel).ok();
        if cancel.check().is_ok() {
            mail.post(Message::Image(ticket, path));
        }
    });
}
pub(super) fn assets(
    ids: Vec<String>,
    mut progress: Progress,
    pack: Arc<Package>,
    targets: PreviewTargets,
    ticket: u64,
    cancel: Cancel,
    mail: Mailbox,
) {
    thread::spawn(move || {
        // A user-initiated recheck after exhaustion only revisits network
        // failures once. It cannot start a new chain of delayed retries.
        let fresh = progress.done == 0;
        // Retry only missing remote files after a short interruption. An
        // offline session, a bad digest or a full disk cannot poll forever.
        let handoff = pack
            .release()
            .optional
            .iter()
            .any(|v| v == "preview-handoff-1");
        let mut pending = ids;
        let mut last = Instant::now();
        let mut problem = None;
        const DELAYS: [u64; 4] = [0, 1, 5, 25];
        for (attempt, delay) in DELAYS.into_iter().enumerate() {
            if delay > 0 && cancel.wait(Duration::from_secs(delay)).is_err() {
                return;
            }
            let mut failures = 0;
            let mut retry = Vec::new();
            let mut candidate = None;
            let first = fresh && attempt == 0;
            let mut items = pending.into_iter();
            while let Some(id) = items.next() {
                if cancel.check().is_err() {
                    return;
                }
                let fetch = failures < 3 && problem != Some(Problem::Storage);
                let result = pack.resolve(&id, fetch, &cancel);
                let changed = first || result.is_ok();
                if first {
                    progress.done += 1;
                    progress.missing += usize::from(result.is_err());
                } else if result.is_ok() {
                    progress.missing -= 1;
                }
                match result {
                    Ok(_) if handoff && targets.contains(&id) => candidate = Some(id),
                    Err(Error::Cancelled) => return,
                    Err(Error::Network) => {
                        failures += 1;
                        retry.push(id);
                    }
                    // After three network failures, still check the cache
                    // for the rest of the set and defer untried transfers.
                    Err(Error::Missing) if !fetch => retry.push(id),
                    Err(Error::Io(_)) => problem = Some(Problem::Storage),
                    Err(Error::Integrity) if problem.is_none() => {
                        problem = Some(Problem::Integrity)
                    }
                    _ => {}
                }
                // A matching file cannot wait behind another network read.
                // Coalesce other progress even during a retry pass.
                if items.len() > 0
                    && (candidate.is_some()
                        || changed && last.elapsed() >= Duration::from_millis(500))
                {
                    mail.post(Message::Download {
                        ticket,
                        candidate: candidate.take(),
                        progress,
                        completed_attempt: None,
                        deferred: Vec::new(),
                        problem: None,
                    });
                    last = Instant::now();
                }
            }
            if cancel.check().is_err() {
                return;
            }
            if problem == Some(Problem::Storage) {
                retry.clear();
            }
            progress.retrying = fresh && !retry.is_empty() && attempt + 1 < DELAYS.len();
            let deferred = if progress.retrying {
                Vec::new()
            } else {
                std::mem::take(&mut retry)
            };
            mail.post(Message::Download {
                ticket,
                candidate,
                progress,
                completed_attempt: Some(attempt),
                deferred,
                problem,
            });
            if !progress.retrying {
                break;
            }
            pending = retry;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_preview_gets_one_early_wakeup_and_resumes_with_real_samples() {
        let (_lab, mut session) = crate::session::handoff_tests::late_track();
        let (tx, rx) = crossbeam_channel::unbounded();
        assets(
            vec!["full".into(), "preview".into()],
            Progress {
                total: 2,
                ..Progress::default()
            },
            session.package().clone(),
            session.preview_targets(),
            7,
            Cancel::default(),
            Mailbox {
                tx,
                owner: thread::current(),
            },
        );
        let Message::Download {
            ticket: 7,
            candidate: Some(id),
            progress,
            completed_attempt: None,
            ..
        } = rx.recv_timeout(Duration::from_secs(3)).unwrap()
        else {
            panic!("a matching track must bypass progress throttling");
        };
        assert_eq!((progress.done, progress.total), (1, 2));
        session.asset_ready(&id);
        session.recover_preview().unwrap();
        assert_eq!(session.take_started(), ["full"]);
        let mut pcm = Vec::new();
        session.render(4800, &mut pcm).unwrap();
        assert!(pcm.iter().any(|&s| s > 0.));
        assert!(matches!(rx.recv_timeout(Duration::from_secs(3)).unwrap(),
            Message::Download { candidate: None, completed_attempt: Some(0), progress, .. }
            if progress.ready()));
    }
}
