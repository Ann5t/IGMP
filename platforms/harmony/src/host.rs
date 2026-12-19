//! The application owns the audio session, including while no window is visible.
use crate::surface::Surface;
use igmp_client::binding::{Bridge, SystemAction};
use igmp_player::{
    output::OpenDevice,
    store::Store,
    transport::{Command, Controller, Phase, Snapshot},
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

pub fn notify() {
    #[cfg(target_env = "ohos")]
    {
        unsafe extern "C" {
            fn igmp_wake();
        }
        // SAFETY: non-blocking thread-safe function, no borrowed JS handles.
        unsafe { igmp_wake() };
    }
}

fn media(s: &Snapshot) -> Value {
    let phase = match s.phase {
        Phase::Idle => {
            if s.loading.is_some() {
                "loading"
            } else {
                "idle"
            }
        }
        Phase::Playing => "playing",
        Phase::Paused => "paused",
        Phase::Gap => "gap",
    };
    let mut artist = "";
    let mut title = "IGMP";
    if let Some(p) = &s.current {
        artist = p.title.get(s.zh);
        let now = p.display.title.get(s.zh);
        if !now.is_empty() && s.phase != Phase::Gap {
            title = now;
        }
    }
    json!({"phase":phase,"title":title,"artist":artist,"zh":s.zh})
}

pub struct Host {
    pub surface: Surface,
    pub owner: Controller,
    pub ui: Bridge,
    pending: Rc<RefCell<Vec<Value>>>,
    previous: Value,
}

impl Host {
    pub fn open(
        store: Store,
        output: OpenDevice,
        zh: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let surface = Surface::new()?;
        // Display the provenance of this preview's bundled revisions at
        // the point of selection. Unrelated releases keep the default label.
        let notes: Vec<Value> = serde_json::from_str(include_str!("../preview-media.json"))?;
        surface.view.on_source_note(move |id, revision, zh| {
            notes
                .iter()
                .find(|n| n["id"] == id.as_str() && n["revision"] == revision)
                .and_then(|n| n[if zh { "zh" } else { "en" }].as_str())
                .unwrap_or_default()
                .into()
        });
        let ui = Bridge::default();
        let sink = ui.clone();
        let owner = Controller::start(store, output, zh, move |snapshot| {
            sink.publish(snapshot);
            // System controls must still receive media changes when hidden.
            notify();
        })?;
        let pending: Rc<RefCell<Vec<Value>>> = Rc::default();
        let actions = pending.clone();
        ui.attach(&surface.view, owner.controls(), move |action| {
            actions.borrow_mut().push(match action {
                SystemAction::Open(url) => json!({"kind":"open","value":url}),
                SystemAction::Import(path) => json!({"kind":"import","value":path}),
                SystemAction::Dim(flag) => json!({"kind":"dim","value":if flag {"1"} else {"0"}}),
            });
            notify();
        });
        Ok(Self {
            surface,
            owner,
            ui,
            pending,
            previous: Value::Null,
        })
    }
    pub fn dispatch(&mut self, code: i32) -> bool {
        match code {
            1 => self.owner.send(Command::Play),
            2 => self.owner.send(Command::Pause),
            3 => self.owner.send(Command::Next),
            4 => self.owner.send(Command::Stop),
            5 => self.owner.send(Command::Interrupt),
            6 => self.ui.suspend(true),
            7 => {
                self.ui.suspend(false);
                self.previous = Value::Null;
            }
            8 => return self.surface.view.invoke_back(),
            _ => return false,
        }
        true
    }
    pub fn take_events(&mut self) -> String {
        self.surface.drain();
        let mut actions = self.pending.take();
        if let Some(s) = self.ui.snapshot() {
            let next = media(&s);
            if self.previous != next {
                actions.push(json!({"kind":"media","value":next.to_string()}));
                self.previous = next;
            }
        }
        serde_json::to_string(&actions).unwrap_or_else(|_| "[]".into())
    }
}
