//! Event-driven session. Only the owner advances this clock. Pausing means
//! no frames or elapsed silence are supplied, and therefore no guest calls.
use crate::{
    Error, Result,
    catalog::{Program, STATE_LIMIT, label},
    library::{Package, Profile},
    mixer::Mixer,
    runtime::Guest,
    store::Cancel,
};
use igmp_protocol::*;
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::Instant,
};

/// Reserved hints exist only on Open and cannot collide with a signed setting.
/// Local time additionally requires an explicit selection. Never send a zone.
fn opening_settings(
    mut settings: Settings,
    declares: impl Fn(&str) -> bool,
    minute: impl FnOnce() -> u32,
) -> Settings {
    if declares("low-pass-1") {
        settings.insert("@low-pass-1".into(), "1".into());
    }
    if declares("local-time-1") && settings.values().any(|value| value == "local-time-1") {
        settings.insert("@local-minute".into(), minute().to_string());
    }
    settings
}

// An opt-in asset caption stays readable as a single line on API 1 hosts.
// Only parse the chosen audio's own caption, never guest-authored status.
fn split_credit(title: &mut String) -> String {
    let Some((name, artist)) = title.rsplit_once(" · ") else {
        return String::new();
    };
    if name.trim().is_empty() || artist.trim().is_empty() {
        return String::new();
    }
    let artist = artist.to_owned();
    title.truncate(name.len());
    artist
}

enum Logic {
    Guest(Box<Guest>),
    Playlist { cursor: usize, waiting: bool },
}
impl Logic {
    fn run(&mut self, pack: &Package, input: &Input) -> Result<Plan> {
        let Self::Playlist { cursor, waiting } = self else {
            let Self::Guest(vm) = self else {
                unreachable!()
            };
            return vm.send(input);
        };
        let Program::Playlist {
            tracks,
            gap_ms,
            background,
        } = &pack.manifest.program
        else {
            return Err(Error::Incompatible);
        };
        match input.event {
            Event::Checkpoint => return Ok(Plan::default()),
            Event::Ended { .. } if *gap_ms > 0 => {
                *waiting = true;
                return Ok(Plan {
                    wake_ms: Some(*gap_ms),
                    ..Plan::default()
                });
            }
            Event::Unavailable { .. } => {
                *waiting = true;
                return Ok(Plan {
                    wake_ms: Some(3000),
                    ..Plan::default()
                });
            }
            Event::Wake if !*waiting => return Ok(Plan::default()),
            _ => {}
        }
        *waiting = false;
        let key = &tracks[*cursor];
        *cursor = (*cursor + 1) % tracks.len();
        Ok(Plan {
            batches: vec![Batch {
                at_frame: input.frame,
                actions: vec![Action::Play {
                    lane: "music".into(),
                    choices: vec![Choice::new(key, 1.)],
                    mode: Mode::Track,
                    bus: Bus::Music,
                    offset_frames: 0,
                    fade_frames: 0,
                    speed: 1.,
                    balance: [1.; 2],
                    motion: vec![],
                    bed: None,
                }],
            }],
            // A playlist describes the entire offline set, even when a
            // contributor supplies no preload hints. Fetch in playback order.
            prepare: if matches!(input.event, Event::Open { .. }) {
                tracks[*cursor..]
                    .iter()
                    .chain(&tracks[..*cursor])
                    .cloned()
                    .collect()
            } else {
                vec![]
            },
            display: Some(Display {
                title: Text::default(),
                detail: Text::default(),
                background: background.clone(),
            }),
            ..Plan::default()
        })
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Metrics {
    pub events: u64,
    pub wakeups: u64,
    pub logic_us: u64,
    pub logic_max_us: u64,
    pub peak_fuel: u64,
    pub memory: usize,
    pub rejected: u64,
    pub rendered: u64,
    pub silent: u64,
    pub clipped: u64,
}

struct Budget {
    credits: u64,
    last: u64,
}
impl Budget {
    const CAPACITY: u64 = 3200;

    fn full() -> Self {
        Self {
            credits: Self::CAPACITY,
            last: 0,
        }
    }
    fn spend(&mut self, now: u64) -> Result<()> {
        // 20 events per second sustained with up to 64 burst credits. Short
        // legitimate weather deadlines can coincide with a cue or a user action.
        self.credits = (self.credits + now.saturating_sub(self.last)).min(Self::CAPACITY);
        self.last = now;
        self.credits = self.credits.checked_sub(50).ok_or(Error::Budget)?;
        Ok(())
    }
}
/// The download worker can see which files merit an immediate notification,
/// but only the owner can arm or dismiss a preview. Never used by audio I/O.
#[derive(Clone, Default)]
pub(crate) struct PreviewTargets(Arc<Mutex<BTreeSet<String>>>);

impl PreviewTargets {
    pub(crate) fn contains(&self, id: &str) -> bool {
        self.0.lock().is_ok_and(|ids| ids.contains(id))
    }

    fn replace(&self, ids: BTreeSet<String>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = ids;
    }
}

#[derive(Default)]
struct PreviewRest {
    candidates: PreviewTargets,
    ready: bool,
}

impl PreviewRest {
    fn clear(&mut self) {
        self.candidates.replace(BTreeSet::new());
        self.ready = false;
    }
}

pub struct Session {
    package: Arc<Package>,
    cancel: Cancel,
    logic: Logic,
    mixer: Mixer,
    due: Option<u64>,
    budget: Budget,
    controls: Budget,
    opened: Instant,
    state: Option<String>,
    display: Display,
    settings: Settings,
    // Keep the current set across Unavailable events. A single missing
    // voice must not discard unrelated files from the offline status.
    prefetch: Vec<String>,
    prefetch_pending: bool,
    preview_rest: PreviewRest,
    committed: bool,
    metrics: Metrics,
}
impl Session {
    pub fn open(package: Arc<Package>, seed: u64, rate: u32, cancel: Cancel) -> Result<Self> {
        if !matches!(rate, 24000 | 48000) {
            return Err(Error::Invalid("clock rate"));
        }
        cancel.check()?;
        let logic = if let Some(wasm) = &package.module {
            Logic::Guest(Box::new(Guest::new(wasm)?))
        } else {
            Logic::Playlist {
                cursor: 0,
                waiting: false,
            }
        };
        let settings = package.settings.clone();
        let state = package.state.clone();
        let mut session = Self {
            cancel,
            logic,
            mixer: Mixer::new(rate),
            due: None,
            budget: Budget::full(),
            controls: Budget::full(),
            opened: Instant::now(),
            state: state.clone(),
            display: Display {
                title: Text::default(),
                detail: Text::default(),
                background: String::new(),
            },
            settings: settings.clone(),
            prefetch: vec![],
            prefetch_pending: false,
            preview_rest: PreviewRest::default(),
            committed: false,
            metrics: Metrics::default(),
            package,
        };
        let settings = opening_settings(
            settings,
            |name| session.package.release().declares(name),
            || {
                use chrono::Timelike;
                chrono::Local::now().num_seconds_from_midnight() / 60
            },
        );
        session.event(Event::Open {
            seed,
            settings,
            state,
        })?;
        if !session.mixer.audible() && session.next_due().is_none() {
            return Err(Error::Invalid("empty opening"));
        }
        Ok(session)
    }
    pub fn package(&self) -> &Arc<Package> {
        &self.package
    }
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    pub fn state(&self) -> Option<&str> {
        self.state.as_deref()
    }
    pub fn rate(&self) -> u32 {
        self.mixer.rate
    }
    pub fn frame(&self) -> u64 {
        self.mixer.frame
    }
    pub fn elapsed_ms(&self) -> u64 {
        self.frame() / (u64::from(self.rate()) / 1000)
    }
    pub fn metrics(&self) -> Metrics {
        Metrics {
            clipped: self.mixer.clipped,
            ..self.metrics
        }
    }
    pub fn audible(&self) -> bool {
        self.mixer.audible()
    }
    pub(crate) fn music_active(&self) -> bool {
        self.mixer.music_active()
    }
    pub fn voices(&self) -> usize {
        self.mixer.active()
    }
    pub fn take_started(&mut self) -> Vec<String> {
        std::mem::take(&mut self.mixer.started)
    }
    pub fn take_prefetch(&mut self) -> Vec<String> {
        if std::mem::take(&mut self.prefetch_pending) {
            self.prefetch.clone()
        } else {
            vec![]
        }
    }
    pub fn display(&self) -> Display {
        self.display_with_credit().0
    }
    pub(crate) fn display_with_credit(&self) -> (Display, Text) {
        let mut display = self.display.clone();
        let mut artist = Text::default();
        if display.title.en.is_empty() {
            if let Some(track) = self.mixer.track.as_ref().filter(|v| !v.en.is_empty()) {
                display.title = track.clone();
                if self
                    .package
                    .release
                    .optional
                    .iter()
                    .any(|v| v == "track-credit-1")
                {
                    artist.en = split_credit(&mut display.title.en);
                    artist.zh = split_credit(&mut display.title.zh);
                }
            } else {
                display.title = self.package.release.title.clone();
            }
        }
        (display, artist)
    }
    pub fn set_effects(&mut self, value: u8) {
        self.mixer.set_effects(f32::from(value.min(100)) / 100.);
    }
    pub(crate) fn preview_targets(&self) -> PreviewTargets {
        self.preview_rest.candidates.clone()
    }
    pub(crate) fn asset_ready(&mut self, id: &str) {
        let rest = &mut self.preview_rest;
        // The cue may have changed while the message was in flight.
        if rest.candidates.contains(id) {
            rest.candidates.replace(BTreeSet::new());
            rest.ready = true;
        }
    }
    /// Only the active, unpaused deck calls this, after advancing the clock.
    /// Ended was already delivered, so let the pack select the current cue.
    /// Replaying a stale plan would leave the original alarm armed.
    pub(crate) fn recover_preview(&mut self) -> Result<()> {
        if std::mem::take(&mut self.preview_rest.ready) && !self.mixer.music_active() {
            self.skip()?;
        }
        Ok(())
    }
    pub fn skip(&mut self) -> Result<()> {
        self.event(Event::Next)
    }
    pub fn change(&mut self, key: &str, value: &str) -> Result<()> {
        let mut settings = self.settings.clone();
        settings.insert(key.into(), value.into());
        if self.package.manifest.normalize(&settings) != settings {
            return Err(Error::Invalid("unknown setting"));
        }
        self.event(Event::Change {
            settings: settings.clone(),
        })?;
        self.settings = settings;
        Ok(())
    }
    pub fn checkpoint(&mut self) -> Result<()> {
        self.event(Event::Checkpoint)
    }
    /// Called by the output owner after the first block was actually consumed.
    /// For an intentional opening gap, a scheduled alarm is sufficient.
    pub fn confirm_output(&mut self, profile: &mut Profile) -> Result<()> {
        self.cancel.check()?;
        if self.committed {
            return Ok(());
        }
        if self.metrics.rendered == 0 && (self.audible() || self.next_due().is_none()) {
            return Err(Error::Invalid("no output acknowledged"));
        }
        profile.commit(&self.package, &self.settings, self.state.as_deref())?;
        self.committed = true;
        Ok(())
    }
    pub fn save(&mut self, profile: &mut Profile) -> Result<()> {
        if !self.committed {
            return Err(Error::Invalid("unconfirmed output"));
        }
        self.checkpoint()?;
        profile.checkpoint(&self.package, &self.settings, self.state.as_deref())
    }

    fn event(&mut self, event: Event) -> Result<()> {
        self.cancel.check()?;
        let now_ms = self.elapsed_ms();
        // Playback time freezes on pause. Host actions still earn credits in
        // real time and must never consume the pack's next scheduled wake.
        match &event {
            Event::Next | Event::Change { .. } => {
                self.controls
                    .spend(self.opened.elapsed().as_millis() as u64)?;
            }
            // Checkpoints cannot schedule work. A missing file has at most
            // one retry, charged to the event that requested the file.
            Event::Checkpoint | Event::Unavailable { .. } => {}
            _ => self.budget.spend(now_ms)?,
        }
        let initial = matches!(event, Event::Open { .. });
        let checkpoint = matches!(event, Event::Checkpoint);
        let retry = matches!(event, Event::Unavailable { .. });
        let input = Input {
            frame: self.frame(),
            rate: self.rate(),
            now_ms,
            event,
        };
        let before = Instant::now();
        let plan = self.logic.run(&self.package, &input)?;
        let us = before.elapsed().as_micros() as u64;
        self.metrics.events += 1;
        self.metrics.logic_us += us;
        self.metrics.logic_max_us = self.metrics.logic_max_us.max(us);
        if let Logic::Guest(vm) = &self.logic {
            self.metrics.peak_fuel = self.metrics.peak_fuel.max(vm.fuel_used());
            self.metrics.memory = vm.memory_bytes();
        }
        if plan.state.as_ref().is_some_and(|s| s.len() > STATE_LIMIT) {
            return Err(Error::Budget);
        }
        if checkpoint {
            if !plan.batches.is_empty()
                || plan.wake_ms.is_some()
                || !plan.prepare.is_empty()
                || plan.display.is_some()
            {
                return Err(Error::Invalid("checkpoint side effect"));
            }
            if plan.state.is_some() {
                self.state = plan.state
            }
            return Ok(());
        }
        if plan.wake_ms.is_some_and(|ms| !(1..=86400000).contains(&ms))
            || plan.prepare.len() > 4096
            || plan
                .prepare
                .iter()
                .any(|id| !self.package.manifest.assets.contains_key(id))
        {
            return Err(Error::Invalid("prefetch or alarm"));
        }
        if let Some(d) = &plan.display
            && (!label(&d.title, 512)
                || !label(&d.detail, 512)
                || (!d.background.is_empty()
                    && !self.package.manifest.artwork.contains_key(&d.background)))
        {
            return Err(Error::Invalid("display"));
        }
        match self
            .mixer
            .prepare(&plan, &self.package, initial, &self.cancel)
        {
            Ok(()) => {}
            Err(Error::Missing) if !initial && !retry => {
                self.metrics.rejected += 1;
                let mut lanes = vec![];
                for a in plan.batches.iter().flat_map(|b| &b.actions) {
                    if let Action::Play { lane, choices, .. } = a {
                        self.prefetch_pending = true;
                        lanes.push(lane.clone());
                        for c in choices.iter().take(1).chain(choices.last()) {
                            if !self.prefetch.contains(&c.asset) {
                                self.prefetch.push(c.asset.clone());
                            }
                        }
                    }
                }
                return self.event(Event::Unavailable { lanes });
            }
            Err(e) => return Err(e),
        }
        if matches!(input.event, Event::Next)
            || plan
                .batches
                .iter()
                .flat_map(|batch| &batch.actions)
                .any(|action| {
                    matches!(
                        action,
                        Action::Play {
                            bus: Bus::Music,
                            ..
                        }
                    )
                })
        {
            self.preview_rest.clear();
        }
        self.due = plan
            .wake_ms
            .map(|ms| self.frame() + ms * u64::from(self.rate()) / 1000);
        if plan.state.is_some() {
            self.state = plan.state;
        }
        if let Some(d) = plan.display {
            self.display = d;
        }
        if initial || !plan.prepare.is_empty() {
            let mut ids = BTreeSet::new();
            self.prefetch_pending = true;
            self.prefetch = plan
                .prepare
                .into_iter()
                .chain(self.package.manifest.preload.iter().cloned())
                .filter(|v| ids.insert(v.clone()))
                .collect();
        }
        Ok(())
    }
    fn next_due(&self) -> Option<u64> {
        self.due.into_iter().chain(self.mixer.next()).min()
    }
    fn dispatch(&mut self) -> Result<()> {
        for finished in std::mem::take(&mut self.mixer.ended) {
            if let Some(action) = finished.follow {
                // Subscribe before the final cache check. A concurrent arrival
                // must either be found there or wake the owner afterwards.
                if let Action::Play { choices, .. } = &*action {
                    self.preview_rest
                        .candidates
                        .replace(choices.iter().map(|c| c.asset.clone()).collect());
                }
                let handoff = Plan {
                    batches: vec![Batch {
                        at_frame: self.frame(),
                        actions: vec![*action],
                    }],
                    ..Plan::default()
                };
                // If already cached, this is still one track. Otherwise keep
                // the normal rest unless the worker confirms a candidate.
                match self
                    .mixer
                    .prepare(&handoff, &self.package, false, &self.cancel)
                {
                    Ok(()) => {
                        self.preview_rest.clear();
                        continue;
                    }
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    Err(_) => {}
                }
            }
            self.event(Event::Ended {
                lane: finished.lane,
            })?;
        }
        if self.due.is_some_and(|d| d <= self.frame()) {
            self.metrics.wakeups += 1;
            self.event(Event::Wake)?;
        }
        Ok(())
    }
    /// Render one bounded block. A deadline may split it. A zero result
    /// means consult idle_frames; never request an empty device write.
    pub fn render(&mut self, limit: usize, block: &mut Vec<f32>) -> Result<usize> {
        if limit == 0 || limit > self.rate() as usize {
            return Err(Error::Invalid("block length"));
        }
        self.cancel.check()?;
        self.dispatch()?;
        let n = self
            .due
            .map_or(limit, |d| limit.min((d - self.frame()) as usize));
        let used = self.mixer.render(n, block);
        self.metrics.rendered += used as u64;
        if used == 0 {
            self.dispatch()?;
        }
        Ok(used)
    }
    /// Returns zero if audio or an event is ready, None if only user input
    /// can resume the session. The platform may wait without running a callback.
    pub fn idle_frames(&self) -> Option<u64> {
        if self.audible() || !self.mixer.ended.is_empty() {
            Some(0)
        } else {
            self.next_due().map(|d| d.saturating_sub(self.frame()))
        }
    }
    pub fn advance_silence(&mut self, frames: u64) -> Result<()> {
        if frames > self.idle_frames().unwrap_or(u64::MAX) {
            return Err(Error::Invalid("skipped deadline"));
        }
        self.frame().checked_add(frames).ok_or(Error::Budget)?;
        self.mixer.advance(frames);
        self.metrics.silent += frames;
        self.dispatch()
    }
}

#[cfg(test)]
pub(crate) mod handoff_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credit_keeps_punctuation_and_ignores_incomplete_captions() {
        let mut title = "Suite · II · A. Doe".to_owned();
        assert_eq!(split_credit(&mut title), "A. Doe");
        assert_eq!(title, "Suite · II");
        for plain in ["Title", " · Author", "Song · ", ""] {
            let mut line = plain.to_string();
            assert!(split_credit(&mut line).is_empty());
            assert_eq!(line, plain);
        }
    }

    #[test]
    fn paused_user_actions_and_checkpoints_leave_alarm_capacity_intact() {
        let (_lab, mut s) = super::handoff_tests::late_track();
        let frame = s.frame();
        let credits = s.budget.credits;
        for _ in 0..40 {
            s.event(Event::Change {
                settings: s.settings.clone(),
            })
            .unwrap();
            s.checkpoint().unwrap();
        }
        assert_eq!(s.frame(), frame);
        assert_eq!(s.budget.credits, credits);
        s.controls.credits = 0;
        s.opened -= std::time::Duration::from_millis(100);
        s.event(Event::Change {
            settings: s.settings.clone(),
        })
        .unwrap();
        s.checkpoint().unwrap();
        assert_eq!(s.frame(), frame);
    }

    #[test]
    fn burst_budget_cannot_be_reset_by_more_events() {
        let mut b = Budget {
            credits: 3200,
            last: 0,
        };
        for _ in 0..64 {
            b.spend(0).unwrap()
        }
        assert!(b.spend(0).is_err());
        assert!(b.spend(49).is_err());
        b.spend(50).unwrap();
        assert!(b.spend(51).is_err());
        for i in 1..200 {
            b.spend(65 + i * 50).unwrap()
        }
    }
}

#[cfg(test)]
mod opening_tests {
    use super::*;

    #[test]
    fn only_an_opted_in_pack_learns_it_can_request_filtering() {
        let empty = Settings::new();
        assert_eq!(
            opening_settings(empty.clone(), |_| false, || panic!()),
            empty
        );
        let hints = opening_settings(empty, |cap| cap == "low-pass-1", || panic!());
        assert_eq!(hints["@low-pass-1"], "1");
        assert!(!crate::identifier("@low-pass-1"));
        let plain = Choice::new("a", 0.2);
        let wire = serde_json::to_string(&plain).unwrap();
        assert!(!wire.contains("low_pass_hz"));
        assert_eq!(serde_json::from_str::<Choice>(&wire).unwrap(), plain);
    }

    #[test]
    fn local_time_is_explicit_open_only_and_does_not_touch_persistent_settings() {
        let cap = |name: &str| name == "local-time-1";
        let plain = Settings::from([("start".into(), "resume".into())]);
        assert_eq!(
            opening_settings(plain.clone(), cap, || panic!("no clock")),
            plain
        );
        let request = Settings::from([("start".into(), "local-time-1".into())]);
        assert_eq!(
            opening_settings(request.clone(), |_| false, || panic!("no clock")),
            request
        );
        let open = opening_settings(request.clone(), cap, || 783);
        assert_eq!(open["@local-minute"], "783");
        assert!(!request.contains_key("@local-minute"));
        assert!(!crate::identifier("@local-minute"));
        assert_eq!(open.len(), request.len() + 1);
    }
}
