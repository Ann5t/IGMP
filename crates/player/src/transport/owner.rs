use super::deck::Deck;
use super::*;
use crate::{catalog::Release, library::Offer};
use std::time::Instant;

const FADE: Duration = Duration::from_secs(10);

// Fade the device mix only. Both music and effects follow it, and no
// transient level is persisted in the profile or sent to a soundscape.
fn sleep_level(volume: u8, remaining: Duration, fade: Duration) -> u8 {
    if remaining >= fade || fade.is_zero() {
        return volume;
    }
    (u128::from(volume) * remaining.as_nanos() / fade.as_nanos()) as u8
}

#[derive(Default)]
struct Task {
    ticket: u64,
    cancel: Cancel,
}
impl Task {
    fn restart(&mut self) -> (u64, Cancel) {
        self.cancel.cancel();
        self.cancel = Cancel::default();
        self.ticket += 1;
        (self.ticket, self.cancel.clone())
    }
}

struct Selection {
    mode: Target,
    release: Release,
    pinned: bool,
}

pub(super) struct Owner {
    store: Store,
    profile: Profile,
    journal: Journal,
    open: OpenDevice,
    mail: Mailbox,
    index: Option<Index>,
    view: Snapshot,
    dirty: bool,
    paused: bool,
    chosen: Option<Offer>,
    // A failed start can only retry the very same reviewed revision. New
    // selections, cancellation, pause and successful playback discard it.
    selection: Option<Selection>,
    active: Option<Deck>,
    previous: Option<Deck>,
    trial: bool,
    select: Task,
    fetch: Task,
    image: Task,
    refresh: Cancel,
    portrait: bool,
    assets: Vec<String>,
    deferred: Vec<String>,
    asset_problem: Option<Problem>,
    seen_events: u64,
    chosen_at: Instant,
    last_save: Instant,
    fade: Duration,
}
impl Owner {
    pub fn new(
        store: Store,
        profile: Profile,
        journal: Journal,
        open: OpenDevice,
        mail: Mailbox,
        zh: bool,
    ) -> Self {
        let index = store.startup_index().or_else(|_| store.cached()).ok();
        let view = Snapshot {
            last: profile.active.clone(),
            volume: profile.volume.unwrap_or(70).min(100),
            effects: profile.effects.unwrap_or(100).min(100),
            zh: profile.zh.unwrap_or(zh),
            keep_open: profile.keep_open.unwrap_or(true),
            auto_open: profile.auto_open,
            cached: index.is_some(),
            offline: store.config().offline,
            local_library: store.channel().is_none(),
            ..Snapshot::default()
        };
        Self {
            store,
            profile,
            journal,
            open,
            mail,
            index,
            view,
            dirty: true,
            paused: false,
            chosen: None,
            selection: None,
            active: None,
            previous: None,
            trial: false,
            select: Task::default(),
            fetch: Task::default(),
            image: Task::default(),
            refresh: Cancel::default(),
            portrait: false,
            assets: vec![],
            deferred: vec![],
            asset_problem: None,
            seen_events: 0,
            chosen_at: Instant::now(),
            last_save: Instant::now(),
            fade: FADE,
        }
    }
    fn log(&mut self, event: &'static str, value: serde_json::Value) {
        if self.journal.record(event, value).is_err() {
            self.view.problem = Some(Problem::Storage);
            self.dirty = true;
        }
    }
    fn problem(&mut self, e: &Error) {
        let code = Problem::from(e);
        self.view.problem = Some(code);
        let mut detail = json!({"kind":format!("{code:?}"),"ticket":self.select.ticket});
        // Never include the path or OS error text in portable diagnostics.
        if let Error::Io(io) = e {
            detail["io"] = json!(format!("{:?}", io.kind()));
            detail["os"] = json!(io.raw_os_error());
        }
        self.log("failure", detail);
        self.dirty = true;
    }
    fn entries(&mut self) {
        let Some(i) = &self.index else { return };
        self.view.catalog_sequence = i.catalog().sequence;
        let entry = |id: &str, listed: Option<&Release>| {
            let offer = |mode| self.store.offer(i, &self.profile, id, mode).ok();
            let installed = self.profile.installed.get(id);
            let included = self.store.included(i, id);
            let play = offer(Target::Play);
            let available = installed
                .map(|p| p.current.revision)
                .or_else(|| included.map(|r| r.revision));
            let update = available.and_then(|revision| {
                offer(Target::Update).filter(|o| o.release().revision > revision)
            });
            // A listing can be newer but incompatible. Show the actual update
            // or playable slot first, keeping unsupported rows for discovery.
            let r = update
                .as_ref()
                .or(play.as_ref())
                .map(Offer::release)
                .or(listed)?;
            Some(Entry {
                id: id.to_owned(),
                play_manifest: play.as_ref().map(|o| o.release().manifest.sha256.clone()),
                title: r.title.clone(),
                revision: r.revision,
                bytes: r.download_bytes,
                installed: installed.is_some(),
                included: listed.is_some() && (self.view.local_library || included.is_some()),
                supported: play.is_some(),
                update: update.is_some(),
                rollback: offer(Target::Rollback).is_some(),
            })
        };
        let mut items: Vec<_> = i
            .catalog()
            .items()
            .into_iter()
            .filter_map(|r| entry(&r.id, Some(r)))
            .collect();
        // Removal from discovery is separate from revocation. Only signed
        // receipts for this profile can contribute an extra playable row.
        for id in self.profile.installed.keys() {
            if !items.iter().any(|row| &row.id == id)
                && let Some(saved) = entry(id, None)
            {
                items.push(saved);
            }
        }
        self.view.items = items;
        self.dirty = true;
    }
    fn refresh(&mut self) {
        if self.view.refreshing {
            return;
        }
        self.view.refreshing = true;
        if self.index.is_none() || self.store.channel().is_none() {
            self.view.problem = None;
        }
        self.view.library_problem = None;
        self.dirty = true;
        self.log("library_request", json!(0));
        jobs::index(self.store.clone(), self.mail.clone(), self.refresh.clone());
    }
    fn report_shortfall(&mut self) {
        let Some(d) = &mut self.active else { return };
        if let Some(frames) = d.take_first_shortfall() {
            let sample = json!({
                "pack": d.session.package().release().id, "revision": d.session.package().release().revision,
                "missing_frames": frames, "consumed": d.frames(), "device_opens": d.opens,
                "max_callback_frames": d.max_callback_frames(),
                "active_ms": d.session.elapsed_ms(),
            });
            self.log("output_shortfall", sample);
        }
    }
    fn snapshot_metrics(&mut self, event: &'static str) {
        self.report_shortfall();
        let Some(d) = &self.active else { return };
        let m = d.session.metrics();
        let underruns = d.underruns();
        let priority_denied = d.priority_denied();
        self.log(event,json!({"pack":d.session.package().release().id,"revision":d.session.package().release().revision,
            "active_ms":d.session.elapsed_ms(),"consumed":d.frames(),"missing_frames":d.missed(),"device_warnings":underruns+priority_denied,
            "device_underruns":underruns,"priority_denied":priority_denied,"max_callback_frames":d.max_callback_frames(),
            "device_opens":d.opens,"device_resumes":d.resumes,"open_us":d.open_time.as_micros(),"resume_us":d.resume_time.as_micros(),
            "silent":m.silent,"rendered":m.rendered,"clipped":m.clipped,"events":m.events,
            "wakes":m.wakeups,"logic_us":m.logic_us,"longest_us":m.logic_max_us,"rejected":m.rejected}));
    }
    fn save(&mut self) {
        if self.trial {
            return;
        }
        if let Some(d) = &mut self.active
            && let Err(e) = d.save(&mut self.profile)
        {
            self.problem(&e);
        }
        self.last_save = Instant::now();
    }
    fn abort(&mut self) {
        if self.view.loading.is_some() || self.view.consent.is_some() {
            self.log("selection_cancel", json!(self.select.ticket));
        }
        self.select.restart();
        self.chosen = None;
        self.selection = None;
        self.view.loading = None;
        self.view.consent = None;
        if self.trial {
            self.active = self.previous.take();
            self.paused = self.active.as_ref().is_some_and(Deck::paused);
            self.trial = false;
            self.seen_events = 0;
        }
        self.dirty = true;
    }
    fn failed_start(&mut self, e: &Error) {
        self.problem(e);
        self.view.loading = None;
        let selection = self.selection.take();
        self.abort();
        self.selection = selection;
    }
    fn choose(&mut self, id: String, mode: Target) -> Result<()> {
        self.select_release(id, mode, None)
    }
    fn select_release(&mut self, id: String, mode: Target, retry: Option<&Release>) -> Result<()> {
        self.abort();
        self.view.problem = None;
        if mode == Target::Play && self.view.current.as_ref().is_some_and(|v| v.id == id) {
            return self.resume();
        }
        if self.view.current.as_ref().is_some_and(|v| v.id == id) {
            self.save();
        }
        let index = self.index.as_ref().ok_or(Error::Network)?;
        let offer = self.store.offer(index, &self.profile, &id, mode)?;
        let release = offer.release();
        let retry = match retry {
            Some(expected) if expected != release => {
                // A new first-install notice always requires a fresh click.
                // Never silently substitute a different update or rollback.
                if mode == Target::Play && offer.needs_consent() {
                    None
                } else {
                    return Err(Error::Changed);
                }
            }
            same => same,
        };
        self.selection = Some(Selection {
            mode,
            release: release.clone(),
            pinned: offer.pinned,
        });
        let ticket = self.select.ticket;
        self.chosen_at = Instant::now();
        self.log("selection",json!({"ticket":ticket,"id":release.id,"revision":release.revision,"confirmation":offer.needs_consent()}));
        if offer.needs_consent() && retry.is_none() {
            self.view.consent = Some(Consent {
                ticket,
                title: release.title.clone(),
                notice: release.notice.clone().ok_or(Error::Consent)?,
            });
            self.chosen = Some(offer);
        } else {
            self.view.loading = Some(id);
            jobs::prepare(
                ticket,
                offer,
                retry.and_then(Release::terms),
                self.select.cancel.clone(),
                self.mail.clone(),
            );
        }
        Ok(())
    }
    fn confirm(&mut self, ticket: u64) {
        if ticket != self.select.ticket {
            return;
        }
        if let Some(offer) = self.chosen.take() {
            let terms = offer.release().terms();
            self.view.loading = Some(offer.release().id.clone());
            self.view.consent = None;
            self.chosen_at = Instant::now();
            self.log("consent", json!(ticket));
            jobs::prepare(
                ticket,
                offer,
                terms,
                self.select.cancel.clone(),
                self.mail.clone(),
            );
            self.dirty = true;
        }
    }
    fn prepared(&mut self, ticket: u64, ready: Result<Box<Session>>) {
        if ticket != self.select.ticket {
            return;
        }
        match ready {
            Ok(mut s) => {
                if self
                    .index
                    .as_ref()
                    .is_none_or(|i| !i.catalog().allows(s.package().release()))
                {
                    self.abort();
                    self.problem(&Error::Incompatible);
                    return;
                }
                s.set_effects(self.view.effects);
                // Muting an effects-only opening can leave no output or
                // wakeup to confirm a trial. Keep the current deck running.
                if s.idle_frames().is_none() {
                    self.failed_start(&Error::Invalid("empty opening"));
                    return;
                }
                self.log(
                    "prepared",
                    json!({"ticket":ticket,"elapsed_ms":self.chosen_at.elapsed().as_millis()}),
                );
                self.save();
                self.snapshot_metrics("suspended");
                self.previous = self.active.take();
                if let Some(old) = &mut self.previous {
                    old.flush();
                }
                self.active = Some(Deck::new(*s));
                self.trial = true;
                self.paused = false;
            }
            Err(e) => self.failed_start(&e),
        }
    }
    fn commit(&mut self) -> Result<()> {
        let d = self.active.as_mut().ok_or(Error::Cancelled)?;
        d.session.confirm_output(&mut self.profile)?;
        let opened_ms = d
            .first_open
            .map(|t| t.saturating_duration_since(self.chosen_at).as_millis());
        self.trial = false;
        self.previous = None;
        self.selection = None;
        // The committed session owns its cancellation flag. Future selections
        // must not cancel that session while their resources are being prepared.
        self.select.cancel = Cancel::default();
        self.view.last = self.profile.active.clone();
        self.view.loading = None;
        self.view.problem = None;
        self.view.current = None;
        self.view.progress = Progress::default();
        self.asset_problem = None;
        self.assets.clear();
        self.deferred.clear();
        self.fetch.restart();
        self.image.restart();
        self.seen_events = 0;
        self.last_save = Instant::now();
        self.log("output_confirmed",json!({"ticket":self.select.ticket,"id":self.view.last,"opened_ms":opened_ms,"elapsed_ms":self.chosen_at.elapsed().as_millis()}));
        self.entries();
        Ok(())
    }
    fn background(&mut self) {
        let Some(v) = &mut self.view.current else {
            return;
        };
        let Some(deck) = &self.active else { return };
        let (id, token) = self.image.restart();
        let key = v.display.background.clone();
        if key.is_empty() {
            v.artwork = None;
            return;
        }
        jobs::artwork(
            key,
            self.portrait,
            deck.session.package().clone(),
            id,
            token,
            self.mail.clone(),
        );
    }
    fn prefetch(&mut self) {
        if self.active.is_none() || self.assets.is_empty() {
            return;
        }
        self.deferred.clear();
        self.asset_problem = None;
        self.view.progress = Progress {
            total: self.assets.len(),
            ..Progress::default()
        };
        self.fetch_assets(self.assets.clone());
    }
    fn recheck_deferred(&mut self) {
        if self.trial || self.deferred.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.deferred);
        self.view.progress.retrying = true;
        self.fetch_assets(pending);
    }
    fn fetch_assets(&mut self, ids: Vec<String>) {
        let Some(deck) = &self.active else { return };
        let (id, token) = self.fetch.restart();
        jobs::assets(
            ids,
            self.view.progress,
            deck.session.package().clone(),
            deck.session.preview_targets(),
            id,
            token,
            self.mail.clone(),
        );
        self.dirty = true;
    }
    fn sync_view(&mut self) {
        self.report_shortfall();
        let phase = if self.active.is_none() {
            Phase::Idle
        } else if self.paused {
            Phase::Paused
        } else if self.active.as_ref().is_some_and(Deck::waiting) {
            Phase::Gap
        } else {
            Phase::Playing
        };
        if phase != self.view.phase {
            self.view.phase = phase;
            self.log("phase", json!(format!("{phase:?}")));
            self.dirty = true;
        }
        let Some(d) = &mut self.active else { return };
        let started = d.session.take_started();
        let events = d.session.metrics().events;
        if events == self.seen_events && started.is_empty() {
            return;
        }
        self.seen_events = events;
        let pending = d.session.take_prefetch();
        let (display, artist) = d.session.display_with_credit();
        let pack = d.session.package();
        let glyph = pack
            .manifest()
            .artwork
            .get(&display.background)
            .map(|a| a.glyph)
            .unwrap_or_default();
        let mut change_image = false;
        if let Some(v) = &mut self.view.current {
            if v.display != display || v.artist != artist || &v.settings != d.session.settings() {
                change_image = v.display.background != display.background;
                v.display = display;
                v.artist = artist;
                v.glyph = glyph;
                v.settings = d.session.settings().clone();
                self.dirty = true;
            }
        } else {
            self.view.current = Some(Playing {
                glyph,
                id: pack.release().id.clone(),
                revision: pack.release().revision,
                title: pack.release().title.clone(),
                next: pack.manifest().next.clone(),
                attribution: pack.manifest().attribution.clone(),
                options: pack.manifest().settings.clone(),
                settings: d.session.settings().clone(),
                artwork: None,
                display,
                show_detail: pack.release().declares("now-playing-detail-1"),
                artist,
                imports: pack.imports().is_dir().then(|| pack.imports().into()),
            });
            change_image = true;
            self.dirty = true;
        }
        if !started.is_empty() {
            self.log("voices", json!(started));
        }
        if change_image {
            self.background();
        }
        if !pending.is_empty() && (pending != self.assets || self.view.progress.ready()) {
            self.assets = pending;
            self.prefetch();
        }
    }
    fn pause(&mut self, system: bool) {
        self.abort();
        let was_playing = !self.paused && self.active.is_some();
        self.paused = true;
        if let Some(d) = &mut self.active {
            if let Err(e) = d.update_clock() {
                self.problem(&e);
            }
            if let Some(d) = &mut self.active
                && d.pause().is_err()
            {
                d.flush();
            }
        }
        self.save();
        // Capture the final partial interval even when the OS suspends us
        // immediately after a pause. Repeated pause commands add no sample.
        if was_playing {
            self.snapshot_metrics("health");
        }
        self.log(if system { "interrupt" } else { "pause" }, json!(0));
    }
    fn resume(&mut self) -> Result<()> {
        self.view.problem = None;
        if let Some(d) = &mut self.active {
            if self.paused && d.resume().is_err() {
                d.flush();
                d.resume()?;
            }
            self.paused = false;
            self.log("resume", json!(0));
            self.recheck_deferred();
        } else if self.view.loading.is_none() && self.view.consent.is_none() {
            if let Some(id) = self.profile.active.clone() {
                self.choose(id, Target::Play)?;
            } else {
                return Err(Error::Missing);
            }
        }
        Ok(())
    }
    fn set_sleep(&mut self, duration: Duration) -> Result<()> {
        self.view.sleep_until = if !duration.is_zero() && self.view.current.is_some() {
            self.fade = duration.min(FADE);
            Some(
                Instant::now()
                    .checked_add(duration)
                    .ok_or(Error::Invalid("sleep duration"))?,
            )
        } else {
            None
        };
        if let Some(d) = &self.active {
            d.volume(self.view.volume);
        }
        self.log("sleep_timer", json!(duration.as_secs()));
        Ok(())
    }
    fn stop(&mut self) {
        self.view.sleep_until = None;
        self.abort();
        self.fetch.restart();
        self.image.restart();
        self.save();
        self.snapshot_metrics("stopped");
        self.active = None;
        self.view.current = None;
        self.view.progress = Progress::default();
        self.asset_problem = None;
        self.deferred.clear();
        self.paused = false;
        self.seen_events = 0;
    }
    fn command(&mut self, c: Command) -> Result<()> {
        match c {
            Command::Refresh => self.refresh(),
            Command::Select(id, mode) => self.choose(id, mode)?,
            Command::FromCatalog(sequence, id, mode) => {
                // A refresh can land after the UI submitted its last visible row.
                if sequence == self.view.catalog_sequence {
                    self.choose(id, mode)?;
                }
            }
            Command::Confirm(ticket) => self.confirm(ticket),
            Command::Cancel => self.abort(),
            Command::Pause => self.pause(false),
            Command::Interrupt => self.pause(true),
            Command::Play => self.resume()?,
            Command::Stop | Command::Exit => self.stop(),
            Command::Sleep(duration) => self.set_sleep(duration)?,
            Command::Next => {
                self.abort();
                if let Some(d) = &mut self.active {
                    d.update_clock()?;
                    d.flush();
                    d.session.skip()?;
                    self.log("next", json!(0));
                    self.recheck_deferred();
                }
            }
            Command::Setting(k, v) => {
                self.abort();
                if let Some(d) = &mut self.active {
                    d.update_clock()?;
                    d.session.change(&k, &v)?;
                    self.log("setting", json!({"key":k,"value":v}));
                    self.save();
                }
            }
            Command::Volume(value) => {
                self.view.volume = value.min(100);
                if self.view.sleep_until.is_none()
                    && let Some(d) = &self.active
                {
                    d.volume(self.view.volume);
                }
                self.profile.volume = Some(self.view.volume);
                self.profile.save(&self.store)?;
            }
            Command::Effects(value) => {
                self.view.effects = value.min(100);
                if let Some(d) = &mut self.active {
                    d.update_clock()?;
                    d.session.set_effects(self.view.effects);
                }
                self.profile.effects = Some(self.view.effects);
                self.profile.save(&self.store)?;
            }
            Command::AutoOpen(enabled) => {
                self.view.auto_open = enabled;
                self.profile.auto_open = enabled;
                self.profile.save(&self.store)?;
            }
            Command::KeepOpen(enabled) => {
                self.view.keep_open = enabled;
                self.profile.keep_open = Some(enabled);
                self.profile.save(&self.store)?;
            }
            Command::Language(zh) => {
                self.view.zh = zh;
                self.profile.zh = Some(zh);
                self.profile.save(&self.store)?;
            }
            Command::Portrait(tall) => {
                if self.portrait != tall {
                    self.portrait = tall;
                    self.background();
                }
            }
            Command::RetryAssets(id, revision) => {
                if !self.trial
                    && self.active.as_ref().is_some_and(|deck| {
                        let r = deck.session.package().release();
                        r.id == id && r.revision == revision
                    })
                {
                    self.prefetch();
                }
            }
            Command::Retry => {
                if self.view.loading.is_some() || self.view.consent.is_some() {
                    return Ok(());
                }
                if let Some(Selection { mode, release, .. }) = self.selection.take() {
                    return self.select_release(release.id.clone(), mode, Some(&release));
                }
                if self.paused
                    && self.active.is_some()
                    && self.view.problem == Some(Problem::Device)
                {
                    return self.resume();
                }
                self.view.problem = None;
                if self.index.is_none() || self.view.cached {
                    self.refresh();
                }
                if !self.trial {
                    self.prefetch();
                    self.background();
                }
            }
        }
        self.dirty = true;
        Ok(())
    }

    fn message(&mut self, msg: Message) -> bool {
        match msg {
            Message::Command(c) => {
                let exit = matches!(c, Command::Exit);
                if let Err(e) = self.command(c) {
                    self.problem(&e);
                }
                if exit {
                    return false;
                }
            }
            Message::Index(result) => {
                self.view.refreshing = false;
                self.dirty = true;
                match result {
                    Ok(i) => {
                        self.log("library",json!({"sequence":i.catalog().sequence,"releases":i.catalog().releases.len()}));
                        // During a trial, only the previous deck has been
                        // committed. Rejecting its replacement must let that
                        // deck continue unless it was itself revoked.
                        let committed = if self.trial {
                            &self.previous
                        } else {
                            &self.active
                        };
                        if committed
                            .as_ref()
                            .is_some_and(|d| !i.catalog().allows(d.session.package().release()))
                        {
                            self.stop();
                            self.problem(&Error::Incompatible);
                        } else if (self.view.loading.is_some() || self.view.consent.is_some())
                            && let Some(choice) = &self.selection
                            && let Err(e) =
                                i.catalog().check_activation(&choice.release, choice.pinned)
                        {
                            self.abort();
                            self.problem(&e);
                        }
                        self.index = Some(i);
                        self.view.cached =
                            self.store.config().offline && self.store.channel().is_some();
                        self.entries();
                    }
                    Err(e) if self.index.is_some() && self.store.channel().is_some() => {
                        let kind = Problem::from(&e);
                        self.view.cached = true;
                        self.view.library_problem = Some(kind);
                        self.log("library_fallback", json!({"kind":format!("{kind:?}")}));
                    }
                    Err(e) => {
                        self.view.cached = self.index.is_some();
                        self.problem(&e);
                    }
                }
            }
            Message::Ready(ticket, r) => self.prepared(ticket, r),
            Message::Download {
                ticket,
                candidate,
                progress: p,
                completed_attempt,
                deferred,
                problem,
            } if ticket == self.fetch.ticket => {
                self.view.progress = p;
                self.deferred = deferred;
                if let Some(id) = candidate
                    && let Some(deck) = &mut self.active
                {
                    deck.session.asset_ready(&id);
                }
                if let Some(attempt) = completed_attempt {
                    // A deferred pass checks network failures only. It cannot
                    // clear a separate integrity failure while files are missing.
                    if problem.is_some() || p.ready() {
                        self.asset_problem = problem;
                    }
                    let stats = self.store.stats();
                    self.log(
                        "prepared_resources",
                        json!({"missing":p.missing,"total":p.total,"library":stats.library,
                        "objects":stats.external,"bytes":stats.bytes,"attempt":attempt,"problem":problem.map(|p|format!("{p:?}"))}),
                    );
                }
                self.dirty = true;
            }
            Message::Image(ticket, path) if ticket == self.image.ticket => {
                if let Some(p) = &mut self.view.current {
                    p.artwork = path;
                    self.dirty = true;
                }
            }
            _ => {}
        }
        true
    }
    pub fn run(&mut self, rx: Receiver<Message>, mut notify: impl FnMut(Snapshot)) {
        self.entries();
        self.refresh();
        if self.view.auto_open
            && self.view.last.is_some()
            && self.index.is_some()
            && let Err(e) = self.resume()
        {
            self.problem(&e);
        }
        'running: loop {
            for msg in rx.try_iter().take(32) {
                if !self.message(msg) {
                    break 'running;
                }
            }
            let mut gain = self.view.volume;
            if let Some(deadline) = self.view.sleep_until {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    self.log("sleep_expired", json!(0));
                    self.stop();
                } else if let Some(d) = &self.active {
                    gain = sleep_level(gain, left, self.fade);
                    d.volume(gain);
                }
            }
            let wait = match self
                .active
                .as_mut()
                .map(|d| d.pump(&mut self.open, gain))
                .transpose()
            {
                Ok(result) => result.flatten(),
                Err(e) => {
                    if self.trial {
                        self.failed_start(&e);
                    } else {
                        if let Some(d) = &mut self.active {
                            d.flush();
                        }
                        if matches!(e, Error::Device) {
                            self.pause(true);
                        } else {
                            self.stop();
                        }
                        self.problem(&e);
                    }
                    Some(Duration::ZERO)
                }
            };
            if self.trial
                && self.active.as_ref().is_some_and(Deck::pumped)
                && let Err(e) = self.commit()
            {
                self.failed_start(&e);
                continue;
            }
            if !self.trial {
                self.sync_view();
                if self.active.is_some()
                    && !self.paused
                    && self.last_save.elapsed() >= Duration::from_secs(60)
                {
                    self.save();
                    self.snapshot_metrics("health");
                }
            }
            if self.dirty {
                // Selection and device errors take priority, even when a
                // failed selection and a resource have the same error code.
                let mut snapshot = self.view.clone();
                if snapshot.loading.is_none() && snapshot.consent.is_none() {
                    snapshot.problem = snapshot.problem.or(self.asset_problem);
                }
                notify(snapshot);
                self.dirty = false;
            }
            if rx.is_empty() {
                // During long gaps or a pause there is no callback to wake us.
                // Schedule exactly one additional wake, at the stop deadline.
                let timer = self
                    .view
                    .sleep_until
                    .map(|t| t.saturating_duration_since(Instant::now()));
                match wait.into_iter().chain(timer).min() {
                    None => thread::park(),
                    Some(t) if !t.is_zero() => thread::park_timeout(t),
                    _ => {}
                }
            }
        }
        self.refresh.cancel();
        self.log("exit", json!(0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_and_interruption_capture_the_last_interval_once() {
        let (lab, session) = crate::session::handoff_tests::late_track();
        let logs = lab.temp.path().join("log");
        let (tx, _rx) = crossbeam_channel::unbounded();
        let mut owner = Owner::new(
            lab.store.clone(),
            Profile::default(),
            Journal::open(&logs).unwrap(),
            Box::new(|_| panic!("no device needed")),
            Mailbox {
                tx,
                owner: thread::current(),
            },
            true,
        );
        owner.active = Some(Deck::new(session));
        owner.commit().unwrap();
        owner.command(Command::Play).unwrap();
        owner.command(Command::Pause).unwrap();
        owner.command(Command::Pause).unwrap();
        owner.command(Command::Play).unwrap();
        owner.command(Command::Interrupt).unwrap();
        let journal = std::fs::read_dir(logs)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
            .unwrap();
        let entries: Vec<serde_json::Value> = std::fs::read_to_string(journal)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let events: Vec<_> = entries
            .iter()
            .map(|row| row["event"].as_str().unwrap())
            .collect();
        assert!(
            events.ends_with(&["health", "pause", "pause", "resume", "health", "interrupt"]),
            "{events:?}"
        );
        for row in entries.iter().filter(|row| row["event"] == "health") {
            for key in [
                "consumed",
                "missing_frames",
                "device_underruns",
                "max_callback_frames",
            ] {
                assert!(row["value"][key].is_u64(), "{key}");
            }
        }
    }

    #[test]
    fn retrying_missing_files_never_resumes_audio_or_retries_a_selection() {
        let (lab, session) = crate::session::handoff_tests::late_track();
        let current = session.package().release().clone();
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut owner = Owner::new(
            lab.store.clone(),
            Profile::default(),
            Journal::open(&lab.temp.path().join("log")).unwrap(),
            Box::new(|_| panic!("asset retry opened a device")),
            Mailbox {
                tx,
                owner: thread::current(),
            },
            true,
        );
        owner.active = Some(Deck::new(session));
        owner.paused = true;
        owner.assets = vec!["full".into()];
        owner.view.problem = Some(Problem::Device);
        let retry = Command::RetryAssets(current.id.clone(), current.revision);
        owner
            .command(Command::RetryAssets(
                current.id.clone(),
                current.revision + 1,
            ))
            .unwrap();
        owner
            .command(Command::RetryAssets("other".into(), current.revision))
            .unwrap();
        owner.trial = true;
        owner.command(retry.clone()).unwrap();
        assert_eq!(owner.fetch.ticket, 0);
        owner.trial = false;
        owner.command(retry.clone()).unwrap();
        assert!(owner.paused && owner.view.problem == Some(Problem::Device));
        assert_eq!(owner.fetch.ticket, 1);
        owner.message(rx.recv_timeout(Duration::from_secs(3)).unwrap());
        assert!(owner.view.progress.ready());
        owner.selection = Some(Selection {
            mode: Target::Update,
            release: current,
            pinned: false,
        });
        owner.command(retry).unwrap();
        assert!(owner.selection.is_some() && owner.paused && owner.view.loading.is_none());
        assert_eq!(owner.fetch.ticket, 2);
        owner.message(rx.recv_timeout(Duration::from_secs(3)).unwrap());
    }

    #[test]
    fn explicit_play_and_next_recheck_only_network_failures_once() {
        for command in [Command::Play, Command::Next] {
            let (lab, session) = crate::session::handoff_tests::late_track();
            let (tx, rx) = crossbeam_channel::unbounded();
            let mut owner = Owner::new(
                lab.store.clone(),
                Profile::default(),
                Journal::open(&lab.temp.path().join("log")).unwrap(),
                Box::new(|_| panic!("no device on the download worker")),
                Mailbox {
                    tx,
                    owner: thread::current(),
                },
                true,
            );
            owner.active = Some(Deck::new(session));
            owner.assets = vec!["full".into(), "preview".into()];
            owner.paused = true;
            let progress = Progress {
                total: 2,
                done: 2,
                missing: 1,
                retrying: false,
            };
            for ticket in [1, 0] {
                owner.message(Message::Download {
                    ticket,
                    candidate: None,
                    progress,
                    completed_attempt: Some(3),
                    deferred: vec!["full".into()],
                    problem: None,
                });
                if ticket == 1 {
                    owner.command(Command::Play).unwrap();
                    assert_eq!(owner.fetch.ticket, 0, "stale job");
                }
            }
            owner.command(command.clone()).unwrap();
            owner.command(Command::Play).unwrap();
            assert_eq!(owner.fetch.ticket, 1);
            assert!(owner.view.progress.retrying);
            let msg = rx.recv_timeout(Duration::from_secs(3)).unwrap();
            assert!(matches!(
                &msg,
                Message::Download {
                    completed_attempt: Some(0),
                    ..
                }
            ));
            owner.message(msg);
            assert!(owner.view.progress.ready());
            assert_eq!(owner.view.progress.total, 2);
            owner.command(Command::Play).unwrap();
            assert_eq!(owner.fetch.ticket, 1);
        }
    }

    #[test]
    fn countdown_changes_only_the_last_ten_seconds_and_never_increases_gain() {
        for volume in [0, 1, 17, 70, 100] {
            assert_eq!(sleep_level(volume, Duration::from_secs(1200), FADE), volume);
            let mut last = volume;
            for ticks in (0..=200).rev() {
                let level = sleep_level(volume, Duration::from_millis(ticks * 50), FADE);
                assert!(level <= last);
                last = level;
            }
            assert_eq!(last, 0);
        }
        assert_eq!(sleep_level(70, Duration::from_secs(5), FADE), 35);
    }
}
