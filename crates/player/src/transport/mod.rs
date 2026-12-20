//! One playback owner for Slint, system media buttons and background services.
//! Only completed preparation jobs with the current generation may take over.
mod deck;
mod jobs;
mod owner;

use crate::{
    Error, Result,
    catalog::{Notice, OptionSpec},
    library::{Profile, Target},
    output::OpenDevice,
    session::Session,
    store::{Cancel, Index, Store},
};
use crossbeam_channel::{Receiver, Sender};
use igmp_journal::Journal;
use igmp_protocol::{Display, Settings, Text};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::Arc,
    thread::{self, JoinHandle, Thread},
    time::Duration,
};

#[derive(Debug, Clone)]
pub enum Command {
    Refresh,
    Select(String, Target),
    /// Tie a visible selection to the precise library shown on screen.
    FromCatalog(u64, String, Target),
    Confirm(u64),
    Cancel,
    Play,
    Pause,
    Interrupt,
    Stop,
    Next,
    /// Stop after wall-clock time, including pauses and intentional gaps. Zero cancels.
    Sleep(Duration),
    Setting(String, String),
    Volume(u8),
    Effects(u8),
    Language(bool),
    AutoOpen(bool),
    KeepOpen(bool),
    Portrait(bool),
    /// Retry only the visible revision's files, without changing transport state.
    RetryAssets(String, u32),
    Retry,
    Exit,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    /// The manifest selected by Play can be older than the offered update.
    pub play_manifest: Option<String>,
    pub title: Text,
    pub revision: u32,
    pub bytes: u64,
    pub installed: bool,
    pub included: bool,
    pub update: bool,
    pub supported: bool,
    pub rollback: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consent {
    pub ticket: u64,
    pub title: Text,
    pub notice: Notice,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Playing,
    Gap,
    Paused,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Network,
    Integrity,
    Missing,
    Incompatible,
    Changed,
    Device,
    Storage,
    Program,
}
impl From<&Error> for Problem {
    fn from(e: &Error) -> Self {
        match e {
            Error::Network => Self::Network,
            Error::Changed => Self::Changed,
            Error::Integrity | Error::Format(_) => Self::Integrity,
            Error::Missing => Self::Missing,
            Error::Incompatible | Error::Save => Self::Incompatible,
            Error::Device => Self::Device,
            Error::Io(_) => Self::Storage,
            _ => Self::Program,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub total: usize,
    pub done: usize,
    pub missing: usize,
    /// Automatic retries are scheduled or in progress after the initial pass.
    pub retrying: bool,
}
impl Progress {
    pub fn ready(&self) -> bool {
        self.total > 0 && self.total == self.done && self.missing == 0
    }
}
#[derive(Clone, Debug)]
pub struct Playing {
    pub glyph: crate::catalog::Glyph,
    pub id: String,
    pub revision: u32,
    pub title: Text,
    pub next: Text,
    pub attribution: Option<Text>,
    pub display: Display,
    /// The pack opts into a second line for a changing activity or phase.
    pub show_detail: bool,
    pub artist: Text,
    pub options: Vec<OptionSpec>,
    pub settings: Settings,
    pub artwork: Option<PathBuf>,
    pub imports: Option<PathBuf>,
}
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub phase: Phase,
    pub items: Vec<Entry>,
    pub catalog_sequence: u64,
    pub current: Option<Playing>,
    pub last: Option<String>,
    pub loading: Option<String>,
    pub consent: Option<Consent>,
    pub refreshing: bool,
    pub progress: Progress,
    pub problem: Option<Problem>,
    /// A rejected refresh never replaces playback status while a verified index remains usable.
    pub library_problem: Option<Problem>,
    pub cached: bool,
    pub offline: bool,
    pub local_library: bool,
    pub volume: u8,
    pub effects: u8,
    pub zh: bool,
    pub auto_open: bool,
    pub keep_open: bool,
    /// An ephemeral deadline, independent of the soundscape and saved volume.
    pub sleep_until: Option<std::time::Instant>,
}
impl Snapshot {
    pub fn playing(&self) -> bool {
        matches!(self.phase, Phase::Playing | Phase::Gap)
    }
}

enum Message {
    Command(Command),
    Index(Result<Index>),
    Ready(u64, Result<Box<Session>>),
    Download {
        ticket: u64,
        candidate: Option<String>,
        progress: Progress,
        completed_attempt: Option<usize>,
        deferred: Vec<String>,
        problem: Option<Problem>,
    },
    Image(u64, Option<PathBuf>),
}
#[derive(Clone)]
struct Mailbox {
    tx: Sender<Message>,
    owner: Thread,
}
impl Mailbox {
    fn post(&self, msg: Message) {
        if self.tx.send(msg).is_ok() {
            self.owner.unpark();
        }
    }
}
#[derive(Clone)]
pub struct Controls(Mailbox);
impl Controls {
    pub fn send(&self, command: Command) {
        self.0.post(Message::Command(command));
    }
}
/// Dropping the owner always stops the stream and saves the committed session.
pub struct Controller {
    controls: Controls,
    job: Option<JoinHandle<()>>,
}
impl Controller {
    pub fn start(
        store: Store,
        open: OpenDevice,
        zh: bool,
        notify: impl FnMut(Snapshot) + Send + 'static,
    ) -> Result<Self> {
        let profile = Profile::load(&store)?;
        let journal = Journal::open(&store.config().data.join("diagnostics"))?;
        let (tx, rx) = crossbeam_channel::unbounded();
        let sender = tx.clone();
        let job = thread::Builder::new()
            .name("igmp-render".into())
            .spawn(move || {
                let mailbox = Mailbox {
                    tx: sender,
                    owner: thread::current(),
                };
                let mut worker = owner::Owner::new(store, profile, journal, open, mailbox, zh);
                worker.run(rx, notify);
            })?;
        Ok(Self {
            controls: Controls(Mailbox {
                tx,
                owner: job.thread().clone(),
            }),
            job: Some(job),
        })
    }
    pub fn controls(&self) -> Controls {
        self.controls.clone()
    }
    pub fn send(&self, c: Command) {
        self.controls.send(c);
    }
    pub fn close(&mut self) {
        if let Some(job) = self.job.take() {
            self.send(Command::Exit);
            if job.thread().id() != thread::current().id() {
                let _ = job.join();
            }
        }
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.close();
    }
}
