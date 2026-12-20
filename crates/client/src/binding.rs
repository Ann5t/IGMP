//! Share the same control bindings and labels across all native platforms.
//! The presentation keeps only the last snapshot while a window is hidden.
use crate::view::{OptionRow, PackRow, Player};
use igmp_player::{
    catalog::Glyph,
    library::Target,
    transport::{Command, Controls, Phase, Problem, Snapshot},
};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel, Weak};
use std::{
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub enum SystemAction {
    Open(String),
    Import(PathBuf),
    Dim(bool),
}

#[derive(Default)]
struct State {
    view: Option<Weak<Player>>,
    latest: Option<Snapshot>,
    shown: Option<Snapshot>,
    suspended: bool,
    generation: u64,
}
#[derive(Clone, Default)]
pub struct Bridge(Arc<Mutex<State>>);
impl Bridge {
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.0.lock().unwrap().latest.clone()
    }
    pub fn publish(&self, value: Snapshot) {
        let (view, generation, suspended) = {
            let mut state = self.0.lock().unwrap();
            let changed = state.latest.as_ref().is_none_or(|old| {
                old.playing() != value.playing() || old.current.is_some() != value.current.is_some()
            });
            state.latest = Some(value);
            if state.suspended && (!cfg!(windows) || !changed) {
                return;
            }
            (state.view.clone(), state.generation, state.suspended)
        };
        if let Some(weak) = view {
            let bridge = self.clone();
            let _ = weak.upgrade_in_event_loop(move |v| {
                if bridge.0.lock().unwrap().generation != generation {
                    return;
                }
                if suspended {
                    // The hidden Windows tray needs only these menu flags.
                    if let Some(s) = bridge.snapshot() {
                        v.set_active(s.playing());
                        v.set_accepted(s.current.is_some());
                    }
                } else {
                    bridge.paint(&v);
                }
            });
        }
    }
    pub fn detach(&self) {
        let mut state = self.0.lock().unwrap();
        state.generation += 1;
        state.view = None;
        state.shown = None;
    }
    pub fn suspend(&self, hidden: bool) {
        let view = {
            let mut state = self.0.lock().unwrap();
            state.suspended = hidden;
            state.view.clone()
        };
        if let Some(w) = view {
            let bridge = self.clone();
            let _ = w.upgrade_in_event_loop(move |v| {
                // Release the display override before returning to a normal window.
                if hidden && v.get_dim() {
                    v.invoke_end_dim();
                }
                v.set_hidden(hidden);
                if !hidden {
                    bridge.paint(&v);
                }
            });
        }
    }
    pub fn back(&self, otherwise: impl FnOnce() + Send + 'static) {
        let view = self.0.lock().unwrap().view.clone();
        if let Some(w) = view {
            let _ = w.upgrade_in_event_loop(move |v| {
                if !v.invoke_back() {
                    otherwise();
                }
            });
        }
    }
    fn paint(&self, v: &Player) {
        let (mut old, next) = {
            let mut state = self.0.lock().unwrap();
            if state.suspended {
                return;
            }
            let Some(next) = state.latest.clone() else {
                return;
            };
            (state.shown.replace(next.clone()), next)
        };
        if old.as_ref().is_some_and(|o| o.current.is_none()) && next.current.is_some() {
            old = None;
        }
        apply(v, old.as_ref(), &next);
    }
    fn shown(&self) -> Snapshot {
        self.0.lock().unwrap().shown.clone().unwrap_or_default()
    }
    pub fn attach(&self, v: &Player, control: Controls, system: impl Fn(SystemAction) + 'static) {
        {
            let mut state = self.0.lock().unwrap();
            state.view = Some(v.as_weak());
            state.shown = None;
            state.suspended = false;
            state.generation += 1;
        }
        v.set_build(env!("CARGO_PKG_VERSION").into());
        v.set_license(include_str!("../../../LICENSE").into());
        let sys = Rc::new(system);
        let weak = v.as_weak();
        let bridge = self.clone();
        let tx = control.clone();
        let open = sys.clone();
        v.on_action(move |code, flag| {
            let Some(view) = weak.upgrade() else { return };
            let cmd = match code {
                1 => Command::Play,
                2 => Command::Pause,
                3 => Command::Next,
                4 => Command::Cancel,
                5 => Command::Refresh,
                6 => Command::Retry,
                7 => Command::Language(flag),
                8 => {
                    if let Some(path) = bridge.shown().current.and_then(|v| v.imports) {
                        open(SystemAction::Import(path));
                    }
                    return;
                }
                9 => {
                    open(SystemAction::Dim(flag));
                    return;
                }
                10 => Command::KeepOpen(flag),
                11 => Command::AutoOpen(flag),
                12 => Command::Stop,
                13 => {
                    open(SystemAction::Open(
                        "https://ann5t.github.io/igmp-site/".into(),
                    ));
                    return;
                }
                14 => {
                    bridge.suspend(false);
                    return;
                }
                15 => {
                    let Some(current) = bridge.shown().current else {
                        return;
                    };
                    Command::RetryAssets(current.id, current.revision)
                }
                _ => return,
            };
            if code == 1 && !view.get_accepted() && !view.get_has_last() {
                view.set_panel(1);
                return;
            }
            tx.send(cmd)
        });
        let bridge = self.clone();
        let tx = control.clone();
        let weak = v.as_weak();
        v.on_choose(move |row, kind| {
            let s = bridge.shown();
            if let Some(item) = s.items.get(row as usize) {
                if kind != 0
                    && weak
                        .upgrade()
                        .is_none_or(|w| w.get_confirm_name() != item.title.get(s.zh))
                {
                    tx.send(Command::Refresh);
                    return;
                }
                let target = match kind {
                    0 => Target::Play,
                    1 => Target::Update,
                    2 => Target::Rollback,
                    _ => return,
                };
                tx.send(Command::FromCatalog(
                    s.catalog_sequence,
                    item.id.clone(),
                    target,
                ));
            }
        });
        let bridge = self.clone();
        let tx = control.clone();
        v.on_change(move |i| {
            if let Some(current) = bridge.shown().current
                && let Some(o) = current.options.get(i as usize)
            {
                let n = o
                    .values
                    .iter()
                    .position(|v| current.settings.get(&o.key) == Some(&v.value))
                    .unwrap_or(0);
                let next = &o.values[(n + 1) % o.values.len()].value;
                tx.send(Command::Setting(o.key.clone(), next.clone()));
            }
        });
        let bridge = self.clone();
        let tx = control.clone();
        v.on_pick(move |row, index| {
            if let Some(current) = bridge.shown().current
                && let Some(option) = current.options.get(row as usize)
                && let Some(value) = option.values.get(index as usize)
                && current.settings.get(&option.key) != Some(&value.value)
            {
                tx.send(Command::Setting(option.key.clone(), value.value.clone()));
            }
        });
        let tx = control.clone();
        v.on_sleep(move |minutes| {
            if (0..=120).contains(&minutes) {
                tx.send(Command::Sleep(Duration::from_secs(minutes as u64 * 60)));
            }
        });
        let bridge = self.clone();
        v.on_time_left(move || {
            minutes_left(
                bridge
                    .0
                    .lock()
                    .unwrap()
                    .latest
                    .as_ref()
                    .and_then(|s| s.sleep_until),
            )
        });
        let bridge = self.clone();
        let tx = control.clone();
        v.on_confirm(move || {
            if let Some(n) = bridge.shown().consent {
                tx.send(Command::Confirm(n.ticket));
            }
        });
        let bridge = self.clone();
        v.on_link(move |row| {
            if let Some(n) = bridge.shown().consent
                && let Some(url) = n.notice.links.get(row as usize)
            {
                sys(SystemAction::Open(url.clone()));
            }
        });
        let tx = control.clone();
        v.on_levels(move |effects, n| {
            let n = n.clamp(0, 100) as u8;
            tx.send(if effects {
                Command::Effects(n)
            } else {
                Command::Volume(n)
            });
        });
        control.send(Command::Portrait(v.get_portrait()));
        v.on_layout(move |p| control.send(Command::Portrait(p)));
        self.paint(v);
    }
}

fn rows<T: Clone + 'static>(items: impl Iterator<Item = T>) -> ModelRc<T> {
    Rc::new(VecModel::from(items.collect::<Vec<_>>())).into()
}

fn message(problem: Problem, zh: bool, cached: bool) -> &'static str {
    use Problem::*;
    let (en, cn) = match problem {
        Network if cached => (
            "Refresh failed. You can still play local soundscapes.",
            "刷新失败，本机已有的声景仍可播放。",
        ),
        Network => (
            "Cannot reach the library. Check your connection.",
            "无法连接声景库，请检查网络。",
        ),
        Missing => (
            "Audio unavailable. Check local files or retry.",
            "暂时没有可用音频，请检查本地文件或重试。",
        ),
        Integrity => (
            "Verification failed. Previous files are preserved.",
            "校验失败，已保留原文件。",
        ),
        Incompatible => ("An update to IGMP is required.", "此声景需要更新 IGMP。"),
        Changed => (
            "This version changed. Select it again in the library.",
            "声景版本有变化，请在声景库重新选择。",
        ),
        Device => (
            "Check the audio output, then retry.",
            "请检查音频输出后重试。",
        ),
        Storage => (
            "Check storage and file access.",
            "请检查剩余空间和文件权限。",
        ),
        Program => (
            "The soundscape stopped. Try another version.",
            "声景运行中断，请尝试其他版本。",
        ),
    };
    if zh { cn } else { en }
}

fn minutes_left(until: Option<Instant>) -> i32 {
    until.map_or(0, |t| {
        let ms = t.saturating_duration_since(Instant::now()).as_millis();
        ms.div_ceil(60_000).min(i32::MAX as u128) as i32
    })
}

pub(crate) fn apply(v: &Player, old: Option<&Snapshot>, s: &Snapshot) {
    let zh = s.zh;
    let tr = |en: &'static str, cn: &'static str| if zh { cn } else { en };
    v.set_zh(zh);
    v.set_attribution(
        s.current
            .as_ref()
            .and_then(|p| p.attribution.as_ref())
            .map_or("", |note| note.get(zh))
            .into(),
    );
    v.set_active(s.playing());
    v.set_gap(s.phase == Phase::Gap);
    if !s.playing() && v.get_dim() {
        v.invoke_end_dim();
    }
    if old.is_none_or(|o| o.sleep_until != s.sleep_until) {
        v.set_minutes(minutes_left(s.sleep_until));
    }
    v.set_accepted(s.current.is_some());
    v.set_cached(s.cached);
    v.set_library_problem(
        s.library_problem
            .map_or("", |p| message(p, zh, true))
            .into(),
    );
    v.set_local_library(s.local_library);
    v.set_offline(s.offline);
    v.set_keep_open(s.keep_open);
    v.set_auto_open(s.auto_open);
    v.set_has_last(s.last.is_some());
    v.set_refreshing(s.refreshing);
    v.set_mix(s.volume.into());
    v.set_ambient(s.effects.into());
    v.set_problem(s.problem.map_or("", |p| message(p, zh, false)).into());
    let pending = s
        .loading
        .as_deref()
        .and_then(|id| s.items.iter().find(|r| r.id == id))
        .map(|r| format!("{} {}…", tr("Preparing", "正在准备"), r.title.get(zh)))
        .unwrap_or_default();
    v.set_pending(pending.into());
    v.set_terms(
        s.consent
            .as_ref()
            .map_or("", |n| n.notice.text.get(zh))
            .into(),
    );
    v.set_terms_title(s.consent.as_ref().map_or("", |n| n.title.get(zh)).into());
    let language_changed = old.is_none_or(|p| p.zh != s.zh);
    if language_changed || old.is_none_or(|p| p.consent != s.consent) {
        v.set_links(rows(
            s.consent
                .iter()
                .flat_map(|n| n.notice.links.iter())
                .map(|url| SharedString::from(url.strip_prefix("https://").unwrap_or(url))),
        ));
    }
    let selected = s.current.as_ref().map(|v| &v.id);
    let list_changed =
        old.is_none_or(|p| p.catalog_sequence != s.catalog_sequence || p.items != s.items);
    if list_changed {
        // A confirmation must never refer to the same row of a different catalog.
        v.set_confirm_kind(0);
    }
    if list_changed
        || language_changed
        || old.is_some_and(|p| p.offline != s.offline)
        || old.and_then(|p| p.current.as_ref()).map(|p| &p.id) != selected
    {
        v.set_packs(rows(s.items.iter().map(|row| {
            let name = row.title.get(zh);
            let mut status = if !row.supported {
                tr("Update IGMP to use", "需更新 IGMP").to_string()
            } else if row.update {
                tr("Update available", "有可用更新").to_string()
            } else if row.installed {
                tr("Installed", "已安装").to_string()
            } else if row.included {
                String::new()
            } else {
                let size = row.bytes as f64 / 1048576.;
                format!("{} {size:.1} MiB", tr("Soundscape", "声景包约"))
            };
            if row.supported
                && let Some((en, cn)) = crate::preview_media::labels(row, s.offline)
            {
                if !status.is_empty() {
                    status.push('\n');
                }
                status.push_str(tr(en, cn));
            } else if status.is_empty() {
                status.push_str(tr("Local soundscape", "本机声景包"));
            }
            PackRow {
                name: name.into(),
                status: status.into(),
                ready: row.supported,
                upgrade: row.update,
                rollback: row.rollback,
                selected: selected == Some(&row.id),
            }
        })));
    }
    let p = s.progress;
    let info = if p.total == 0 {
        String::new()
    } else if p.ready() {
        tr("Available offline", "可离线播放").to_owned()
    } else if p.retrying {
        if zh {
            format!("自动重试中 · 尚缺 {} 个文件", p.missing)
        } else {
            format!("Retrying · {} remaining", p.missing)
        }
    } else if p.done == p.total {
        if zh {
            format!("可播放，还有 {} 个文件未就绪", p.missing)
        } else {
            format!("Playable · {} files unavailable", p.missing)
        }
    } else {
        format!("{}  {}/{}", tr("Preparing", "正在准备"), p.done, p.total)
    };
    v.set_progress(info.into());
    // Keep manual recovery reachable during the longer automatic backoff.
    v.set_incomplete(p.total > 0 && p.done == p.total && !p.ready());
    let previous = old.and_then(|x| x.current.as_ref());
    if let Some(current) = &s.current {
        let changed = previous.is_none_or(|p| p.id != current.id || p.revision != current.revision);
        if changed || previous.and_then(|p| p.artwork.as_ref()) != current.artwork.as_ref() {
            let art = current
                .artwork
                .as_deref()
                .and_then(|p| Image::load_from_path(p).ok())
                .unwrap_or_default();
            v.set_still(art);
        }
        if changed {
            v.set_panel(0);
            v.set_controls(true);
        }
        v.set_symbol(match current.glyph {
            Glyph::Sun => 0,
            Glyph::Sunset => 1,
            Glyph::Moon => 2,
            Glyph::Sunrise => 3,
            Glyph::Rain => 4,
            Glyph::Lightning => 5,
            Glyph::Wave => 6,
        });
        v.set_title_text(current.title.get(zh).into());
        let caption = if s.phase == Phase::Gap {
            current.display.detail.get(zh)
        } else {
            current.display.title.get(zh)
        };
        let text = if caption.is_empty() {
            current.title.get(zh)
        } else {
            caption
        };
        v.set_long_track(text.chars().count() > 24);
        v.set_track(text.into());
        let artist = current.artist.get(zh);
        v.set_credit(if artist.is_empty() || s.phase == Phase::Gap {
            SharedString::default()
        } else {
            format!("{text} · {artist}").into()
        });
        let detail = current.display.detail.get(zh);
        v.set_detail(detail.into());
        v.set_status_line(
            if current.show_detail && s.phase != Phase::Gap && text != detail {
                detail.into()
            } else {
                SharedString::default()
            },
        );
        v.set_next_text(current.next.get(zh).into());
        v.set_imports(current.imports.is_some());
        if changed || language_changed || previous.is_none_or(|p| p.settings != current.settings) {
            v.set_options(rows(current.options.iter().map(|opt| {
                let index = opt
                    .values
                    .iter()
                    .position(|o| current.settings.get(&opt.key) == Some(&o.value))
                    .unwrap_or(0);
                OptionRow {
                    name: opt.label.get(zh).into(),
                    value: opt.values[index].label.get(zh).into(),
                    choices: rows(opt.values.iter().map(|item| item.label.get(zh).into())),
                    selected: index as i32,
                }
            })));
        }
    } else if previous.is_some() {
        v.set_panel(1);
        v.set_still(Image::default());
        v.set_track(SharedString::default());
        v.set_status_line(SharedString::default());
        v.set_detail(SharedString::default());
        v.set_credit(SharedString::default());
    }
}
