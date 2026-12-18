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
        let mut last = Instant::now();
        let mut failures = 0;
        for id in ids {
            if cancel.check().is_err() {
                return;
            }
            let result = pack.resolve(&id, failures < 3, &cancel);
            match result {
                Err(Error::Cancelled) => return,
                Err(Error::Network) => {
                    failures += 1;
                    progress.missing += 1;
                }
                Err(_) => progress.missing += 1,
                Ok(_) => {}
            }
            progress.done += 1;
            if last.elapsed() > Duration::from_millis(500) || progress.done == progress.total {
                mail.post(Message::Download(ticket, progress));
                last = Instant::now();
            }
        }
    });
}
