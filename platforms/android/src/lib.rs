#![cfg(target_os = "android")]
use jni::{
    JNIEnv, JavaVM,
    objects::{JClass, JObject, JValue},
    sys::jint,
};
use slint::ComponentHandle;
use std::sync::Mutex;
include!("../../../crates/app/src/view.rs");

static VIEW: Mutex<Option<slint::Weak<Lab>>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Main_refresh(
    _: JNIEnv,
    _: JClass,
    state: jint,
    fast: jint,
    world: jint,
) {
    if let Ok(guard) = VIEW.lock()
        && let Some(w) = guard.as_ref()
    {
        let _ = w.upgrade_in_event_loop(move |view| {
            view.set_phase(state);
            set_world(&view, world);
            if state != 0 && state != 5 {
                view.set_quick(fast != 0);
            }
        });
    }
}

#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    if let Err(e) = launch(app) {
        eprintln!("IGMP launch failed: {e}");
    }
}
fn launch(app: slint::android::AndroidApp) -> Result<(), Box<dyn std::error::Error>> {
    // AndroidApp owns the JVM and Activity. Promote the borrowed handle to our
    // own global ref for callbacks; drop it with this particular Slint window.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let (
        activity,
        remix,
        zh,
        initial,
        fast,
        rules,
        snapshot,
        nature,
        level,
        accepted,
        auto,
        online,
    ) = {
        let mut env = vm.attach_current_thread()?;
        let object = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        let global = env.new_global_ref(&object)?;
        let remix = env.call_method(&object, "remixMode", "()Z", &[])?.z()?;
        let zh = env.call_method(&object, "chinese", "()Z", &[])?.z()?;
        let initial = env.call_method(&object, "phase", "()I", &[])?.i()?;
        let fast = env.call_method(&object, "fast", "()Z", &[])?.z()?;
        let rules = env.call_method(&object, "rules", "()I", &[])?.i()?;
        let snapshot = env.call_method(&object, "snapshot", "()I", &[])?.i()?;
        let nature = env.call_method(&object, "nature", "()Z", &[])?.z()?;
        let level = env.call_method(&object, "musicPercent", "()I", &[])?.i()?;
        let auto = env.call_method(&object, "autoPlay", "()Z", &[])?.z()?;
        let accepted = env.call_method(&object, "accepted", "()Z", &[])?.z()?;
        let online = env
            .call_method(&object, "downloadsEnabled", "()Z", &[])?
            .z()?;
        (
            global, remix, zh, initial, fast, rules, snapshot, nature, level, accepted, auto,
            online,
        )
    };
    slint::android::init(app)?;
    let view = Lab::new()?;
    view.set_mobile(true);
    view.set_remix_mode(remix);
    view.set_autostart(auto);
    view.set_accepted(accepted);
    view.set_offline(!online);
    view.set_version(env!("CARGO_PKG_VERSION").into());
    view.set_license_text(include_str!("../../../LICENSE").into());
    view.set_music_percent(level);
    view.set_nature(nature);
    view.set_zh(zh);
    view.set_phase(initial);
    view.set_quick(fast);
    set_world(&view, snapshot);
    restore_rules(&view, rules);
    *VIEW.lock().map_err(|_| "view poisoned")? = Some(view.as_weak());
    let weak = view.as_weak();
    view.on_action(move |code, quick| {
        if code == 32 {
            let ok = vm
                .attach_current_thread()
                .ok()
                .and_then(|mut env| {
                    env.call_method(activity.as_obj(), "acceptNotice", "()Z", &[])
                        .ok()?
                        .z()
                        .ok()
                })
                .unwrap_or(false);
            if let Some(v) = weak.upgrade() {
                v.set_accepted(ok);
                v.set_save_error(!ok);
            }
            return;
        }
        if let Ok(mut env) = vm.attach_current_thread()
            && env
                .call_method(
                    activity.as_obj(),
                    "command",
                    "(IZ)V",
                    &[JValue::Int(code), JValue::Bool(quick.into())],
                )
                .is_err()
        {
            let _ = env.exception_clear();
        }
    });
    let result = view.run();
    if let Ok(mut guard) = VIEW.lock() {
        *guard = None;
    }
    result?;
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Main_resourceStatus(_: JNIEnv, _: JClass, value: jint) {
    if let Ok(guard) = VIEW.lock()
        && let Some(w) = guard.as_ref()
    {
        let _ = w.upgrade_in_event_loop(move |v| v.set_progress(value));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Main_track(
    mut env: JNIEnv,
    _: JClass,
    name: jni::objects::JString,
) {
    if let Ok(value) = env.get_string(&name)
        && let Ok(guard) = VIEW.lock()
        && let Some(w) = guard.as_ref()
    {
        let file = String::from(value);
        let title = if file.starts_with("S10 ") {
            file
        } else {
            display_title(std::path::Path::new(&file)).to_owned()
        };
        let _ = w.upgrade_in_event_loop(move |view| set_title(&view, title));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Main_gameStatus(_: JNIEnv, _: JClass, value: jint) {
    if let Ok(guard) = VIEW.lock()
        && let Some(w) = guard.as_ref()
    {
        let _ = w.upgrade_in_event_loop(move |v| {
            v.set_game_error(value < 0);
            if value >= 0 {
                v.set_remix_mode(value == 1);
            }
        });
    }
}
