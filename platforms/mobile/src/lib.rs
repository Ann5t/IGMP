//! The Android process keeps one playback owner across Activity lifetimes.
//! Only the application object and controller survive a closed window.
#![cfg(target_os = "android")]
use igmp_client::{
    binding::{Bridge, SystemAction},
    device, source,
    view::Player,
};
use igmp_player::{
    Error,
    output::Stream,
    transport::{Command, Controller, Phase, Snapshot},
};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JClass, JObject, JString, JValue},
    sys::jint,
};
use slint::ComponentHandle;
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
};

/// Application-scoped, so background preparation survives Activity recreation.
/// Read only requested blobs instead of extracting the whole APK on launch.
#[derive(Debug)]
struct LibraryAssets(ndk::asset::AssetManager);
impl igmp_player::store::Bundle for LibraryAssets {
    fn open(&self, relative: &str) -> std::io::Result<Box<dyn std::io::Read>> {
        let path = std::ffi::CString::new(format!("library/{relative}"))?;
        let file = self.0.open(&path).ok_or(std::io::ErrorKind::NotFound)?;
        Ok(Box::new(file))
    }
}

struct Host {
    owner: Controller,
    ui: Bridge,
    app: Java,
}
static HOST: OnceLock<Host> = OnceLock::new();

#[derive(Clone)]
struct Java {
    vm: Arc<JavaVM>,
    handle: GlobalRef,
}
impl Java {
    fn with<T>(
        &self,
        run: impl FnOnce(&mut JNIEnv<'_>, &JObject<'static>) -> jni::errors::Result<T>,
    ) -> Option<T> {
        let mut env = self.vm.attach_current_thread().ok()?;
        let result = env.with_local_frame(10, |e| run(e, self.handle.as_obj()));
        if result.is_err() {
            let _ = env.exception_clear();
        }
        result.ok()
    }
    fn flag(&self, name: &str) -> bool {
        self.with(|env, target| env.call_method(target, name, "()Z", &[])?.z())
            .unwrap_or(false)
    }
    fn release_focus(&self) {
        self.with(|env, target| {
            env.call_method(target, "releaseFocus", "()V", &[])?;
            Ok(())
        });
    }
    fn system(&self, command: SystemAction) {
        let (code, value) = match command {
            SystemAction::Open(link) => (1, link),
            SystemAction::Import(path) => (2, path.to_string_lossy().into_owned()),
            SystemAction::Dim(flag) => (if flag { 3 } else { 4 }, String::new()),
        };
        self.with(|env, target| {
            let arg = env.new_string(value)?;
            env.call_method(
                target,
                "system",
                "(ILjava/lang/String;)V",
                &[JValue::Int(code), JValue::Object(&arg)],
            )?;
            Ok(())
        });
    }
    fn publish(&self, info: &Media) {
        self.with(|env, target| {
            let title = env.new_string(&info.title)?;
            let label = env.new_string(&info.label)?;
            env.call_method(
                target,
                "update",
                "(ILjava/lang/String;Ljava/lang/String;Z)V",
                &[
                    JValue::Int(info.phase),
                    JValue::Object(&title),
                    JValue::Object(&label),
                    JValue::Bool(info.zh.into()),
                ],
            )?;
            Ok(())
        });
    }
}

#[derive(PartialEq)]
struct Media {
    phase: i32,
    title: String,
    label: String,
    zh: bool,
}

impl Media {
    fn update(
        last: &mut Option<Self>,
        snapshot: &Snapshot,
        release_focus: impl FnOnce(),
        publish: impl FnOnce(&Self),
    ) {
        // A failed resume can claim focus and end in the same paused state.
        // Keep this ordered with claim(), independent of notification changes.
        if !snapshot.playing() && snapshot.loading.is_none() {
            release_focus();
        }
        let info = Self::from(snapshot);
        if last.as_ref() != Some(&info) {
            publish(&info);
            *last = Some(info);
        }
    }
}

impl From<&Snapshot> for Media {
    fn from(s: &Snapshot) -> Self {
        let zh = s.zh;
        let (title, label) = if let Some(p) = &s.current {
            let title = if s.phase == Phase::Gap {
                p.display.detail.get(zh)
            } else {
                p.display.title.get(zh)
            };
            let artist = p.artist.get(zh);
            let label = if artist.is_empty() || s.phase == Phase::Gap {
                p.title.get(zh)
            } else {
                artist
            };
            (title.to_string(), label.to_string())
        } else {
            (String::new(), String::new())
        };
        let phase = match s.phase {
            Phase::Idle | Phase::Paused if s.loading.is_some() => 1,
            Phase::Idle => 0,
            Phase::Playing => 2,
            Phase::Paused => 3,
            Phase::Gap => 4,
        };
        Self {
            phase,
            title,
            label,
            zh,
        }
    }
}

// Acquire focus before submitting samples to AAudio, including after a gap.
// The owner has no lock on the UI and no JNI call runs on an audio callback.
struct Focused {
    device: Box<dyn Stream>,
    app: Java,
}
impl Stream for Focused {
    fn pause(&self) -> igmp_player::Result<()> {
        self.device.pause()
    }
    fn resume(&self) -> igmp_player::Result<()> {
        if !self.app.flag("claim") {
            return Err(Error::Device);
        }
        self.device.resume()
    }
}
impl Host {
    fn start(app: Java, assets: LibraryAssets) -> Result<Self, Box<dyn std::error::Error>> {
        let path = app
            .with(|env, a| {
                let obj = env
                    .call_method(a, "directory", "()Ljava/lang/String;", &[])?
                    .l()?;
                let path = JString::from(obj);
                let value = env.get_string(&path)?;
                Ok(String::from(value))
            })
            .ok_or("no private directory")?;
        let data = PathBuf::from(path);
        let lab = option_env!("IGMP_ANDROID_LAB") == Some("1");
        let data = if lab { data.join("lab") } else { data };
        let store = if let Some(pin) = option_env!("IGMP_APK_KEY") {
            source::bundled(&data, Arc::new(assets), pin, lab)?
        } else {
            source::configure(&data, None, lab, Vec::new())?
        };
        let ui = Bridge::default();
        let updates = ui.clone();
        let mut device = device::output(lab);
        let focus = app.clone();
        let open = Box::new(move |reader| -> igmp_player::Result<Box<dyn Stream>> {
            if !focus.flag("claim") {
                return Err(Error::Device);
            }
            Ok(Box::new(Focused {
                device: device(reader)?,
                app: focus.clone(),
            }))
        });
        let status = app.clone();
        let mut last = None;
        let owner = Controller::start(store, open, app.flag("chinese"), move |s| {
            Media::update(
                &mut last,
                &s,
                || status.release_focus(),
                |info| status.publish(info),
            );
            updates.publish(s);
        })?;
        Ok(Self { owner, ui, app })
    }
}

#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    if let Err(e) = launch(app) {
        eprintln!("IGMP startup: {e}");
    }
}
fn launch(app: slint::android::AndroidApp) -> Result<(), Box<dyn std::error::Error>> {
    // The framework owns both raw pointers. Keep strong references only for
    // the application (process) and the active window's callbacks (Activity).
    let vm = Arc::new(unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?);
    let (activity, application) = {
        let mut env = vm.attach_current_thread()?;
        let object = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        let application = env
            .call_method(
                &object,
                "getApplication",
                "()Landroid/app/Application;",
                &[],
            )?
            .l()?;
        (
            env.new_global_ref(&object)?,
            env.new_global_ref(&application)?,
        )
    };
    if HOST.get().is_none() {
        let h = Host::start(
            Java {
                vm: vm.clone(),
                handle: application,
            },
            LibraryAssets(app.asset_manager()),
        )?;
        HOST.set(h).map_err(|_| "concurrent activity")?;
    }
    let host = HOST.get().ok_or("unavailable player")?;
    slint::android::init(app)?;
    let view = Player::new()?;
    view.set_mobile(true);
    // Some Android font tables do not resolve the Han script fallback when
    // the system language is English. Select the installed SC face directly.
    if std::path::Path::new("/system/fonts/NotoSansCJK-Regular.ttc").is_file() {
        view.set_system_family("Noto Sans CJK SC".into());
    }
    let window = Java {
        vm,
        handle: activity,
    };
    host.ui
        .attach(&view, host.owner.controls(), move |a| window.system(a));
    let result = view.run();
    host.ui.detach();
    result?;
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_preview_Host_action(_: JNIEnv, _: JClass, code: jint) {
    let Some(h) = HOST.get() else { return };
    match code {
        1 => h.owner.send(Command::Play),
        2 => h.owner.send(Command::Pause),
        3 => h.owner.send(Command::Next),
        4 => h.owner.send(Command::Stop),
        5 => h.owner.send(Command::Interrupt),
        6 => h.ui.suspend(true),
        7 => h.ui.suspend(false),
        8 => h.ui.back(|| {
            h.app.with(|env, a| {
                env.call_method(a, "leave", "()V", &[])?;
                Ok(())
            });
        }),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unchanged_pause_still_releases_focus_but_preparing_keeps_it() {
        let mut last = None;
        let mut releases = 0;
        let mut phases = Vec::new();
        let mut snapshot = Snapshot {
            phase: Phase::Paused,
            ..Snapshot::default()
        };
        for loading in [None, None, Some("next".into())] {
            snapshot.loading = loading;
            Media::update(
                &mut last,
                &snapshot,
                || releases += 1,
                |m| phases.push(m.phase),
            );
        }
        assert_eq!(releases, 2);
        assert_eq!(phases, [3, 1]);
    }

    #[test]
    fn a_paused_switch_reports_preparing_until_interrupted() {
        let mut snapshot = Snapshot {
            phase: Phase::Paused,
            loading: Some("next".into()),
            ..Snapshot::default()
        };
        assert_eq!(Media::from(&snapshot).phase, 1);
        snapshot.loading = None;
        assert_eq!(Media::from(&snapshot).phase, 3);
    }
}
