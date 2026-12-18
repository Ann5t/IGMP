use super::*;
use crate::{
    library::{Offer, Package},
    output::RATE,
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
    pack: Arc<Package>,
    ticket: u64,
    cancel: Cancel,
    mail: Mailbox,
) {
    thread::spawn(move || {
        let mut progress = Progress {
            total: ids.len(),
            ..Progress::default()
        };
        // Retry only missing remote files after a short interruption. An
        // offline session, a bad digest or a full disk cannot poll forever.
        let handoff = pack
            .release()
            .optional
            .iter()
            .any(|v| v == "preview-handoff-1");
        let mut available = Vec::new();
        let mut pending = ids;
        let mut last = Instant::now();
        let mut problem = None;
        for (attempt, delay) in [0, 1, 5, 25].into_iter().enumerate() {
            if delay > 0 && cancel.wait(Duration::from_secs(delay)).is_err() {
                return;
            }
            let mut failures = 0;
            let mut retry = Vec::new();
            for id in pending {
                if cancel.check().is_err() {
                    return;
                }
                let fetch = failures < 3 && problem != Some(Problem::Storage);
                let result = pack.resolve(&id, fetch, &cancel);
                if attempt == 0 {
                    progress.done += 1;
                    progress.missing += usize::from(result.is_err());
                } else if result.is_ok() {
                    progress.missing -= 1;
                }
                match result {
                    Ok(_) if handoff => available.push(id),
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
                if attempt == 0
                    && progress.done < progress.total
                    && last.elapsed() > Duration::from_millis(500)
                {
                    mail.post(Message::Download {
                        ticket,
                        available: std::mem::take(&mut available),
                        progress,
                        attempt,
                        problem: None,
                    });
                    last = Instant::now();
                }
            }
            if cancel.check().is_err() {
                return;
            }
            mail.post(Message::Download {
                ticket,
                available: std::mem::take(&mut available),
                progress,
                attempt,
                problem,
            });
            if retry.is_empty() || problem == Some(Problem::Storage) {
                break;
            }
            pending = retry;
        }
    });
}
