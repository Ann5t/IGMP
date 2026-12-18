//! A slow desktop media service must never stall the audio producer. Coalesce
//! changed media fields into one wake-up, independently of the visible window.
use igmp_player::transport::{Controls, Phase, Snapshot};
use std::{
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
};

#[cfg(target_os = "linux")]
mod mpris;
#[cfg(windows)]
mod smtc;

#[derive(Default, Clone, Debug, PartialEq, Eq)]
struct Now {
    active: bool,
    playing: bool,
    resumable: bool,
    title: String,
    soundscape: String,
    artist: String,
    volume: u8,
    track: u64,
}

impl Now {
    fn from_snapshot(s: &Snapshot) -> Self {
        let mut now = Self {
            volume: s.volume,
            resumable: s.last.is_some(),
            ..Self::default()
        };
        if let Some(item) = &s.current {
            now.active = true;
            now.resumable = true;
            now.playing = s.playing();
            now.soundscape = item.title.get(s.zh).to_owned();
            if s.phase != Phase::Gap {
                now.artist = item.artist.get(s.zh).to_owned();
            }
            let label = if s.phase == Phase::Gap {
                item.display.detail.get(s.zh)
            } else {
                item.display.title.get(s.zh)
            };
            now.title = if label.is_empty() {
                &now.soundscape
            } else {
                label
            }
            .to_owned();
        }
        now
    }
}

type Shared = Arc<Mutex<Now>>;
pub struct Publisher(Shared, SyncSender<()>);
pub struct Listener(Shared, Receiver<()>);

pub fn channel() -> (Publisher, Listener) {
    let (send, recv) = sync_channel(1);
    let state = Shared::default();
    (Publisher(state.clone(), send), Listener(state, recv))
}

impl Publisher {
    pub fn update(&self, snapshot: &Snapshot) {
        let mut next = Now::from_snapshot(snapshot);
        let mut state = self.0.lock().unwrap();
        next.track = state.track;
        if *state == next {
            return;
        }
        if next.active
            && (!state.active
                || state.title != next.title
                || state.artist != next.artist
                || state.soundscape != next.soundscape)
        {
            next.track = state.track.wrapping_add(1);
        }
        *state = next;
        let _ = self.1.try_send(());
    }
}

impl Listener {
    fn next(&self) -> Option<Now> {
        self.1.recv().ok()?;
        Some(self.0.lock().unwrap().clone())
    }

    pub fn start(
        self,
        controls: Controls,
        #[cfg(windows)] hwnd: usize,
    ) -> std::io::Result<JoinHandle<()>> {
        thread::Builder::new()
            .name("igmp-media".into())
            .spawn(move || {
                #[cfg(windows)]
                let result = smtc::run(self, controls, hwnd);
                #[cfg(target_os = "linux")]
                let result = mpris::run(self, controls);
                if let Err(e) = result {
                    eprintln!("IGMP media session unavailable: {e}");
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_observer_sleeps_during_download_progress_and_conflates_bursts() {
        let (publish, listen) = channel();
        let mut s = Snapshot {
            volume: 50,
            ..Snapshot::default()
        };
        publish.update(&s);
        assert_eq!(listen.next().unwrap().volume, 50);
        s.progress.done = 8;
        publish.update(&s);
        assert!(listen.1.try_recv().is_err());
        for level in 1..=100 {
            s.volume = level;
            publish.update(&s);
        }
        assert_eq!(listen.next().unwrap().volume, 100);
        drop(publish);
        assert!(listen.next().is_none());
    }
}
