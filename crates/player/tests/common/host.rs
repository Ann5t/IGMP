use crossbeam_channel::{Receiver, unbounded};
use igmp_player::{
    Result,
    library::Target,
    output::{OpenDevice, Reader, Stream},
    store::Store,
    transport::{Command, Controller, Snapshot},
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

pub struct Host {
    pub controller: Controller,
    snapshots: Receiver<Snapshot>,
    pub outputs: Receiver<Reader>,
}
impl Host {
    pub fn new(store: &Store) -> Self {
        let host = Self::start(store);
        host.until(|s| !s.refreshing && !s.items.is_empty());
        host
    }
    pub fn start(store: &Store) -> Self {
        let (tx, outputs) = unbounded();
        let open: OpenDevice = Box::new(move |r| {
            tx.send(r).unwrap();
            Ok(Box::new(Handle))
        });
        let (events, snapshots) = unbounded();
        let controller = Controller::start(store.clone(), open, false, move |s| {
            let _ = events.send(s);
        })
        .unwrap();
        Self {
            controller,
            snapshots,
            outputs,
        }
    }
    #[track_caller]
    pub fn until(&self, check: impl Fn(&Snapshot) -> bool) -> Snapshot {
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
    pub fn select(&self, id: &str) {
        self.controller
            .send(Command::Select(id.into(), Target::Play));
    }
    pub fn device(&self) -> Reader {
        self.outputs.recv_timeout(Duration::from_secs(5)).unwrap()
    }
}
pub fn consume(r: &mut Reader) -> f32 {
    let mut samples = [0.; 4800];
    r.fill(&mut samples, 48000, 2, |v| v);
    samples[0]
}
