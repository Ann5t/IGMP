use super::{Phase, Session, journal::Journal, phrase};
use jni::{
    JNIEnv,
    objects::{JClass, JString},
    sys::{jboolean, jint, jlong, jshortArray},
};
use std::{path::Path, sync::Mutex};

use super::music::{Library, Rules};
struct Engine {
    planner: super::ambient::Planner,
    frame: Option<super::ambient::Frame>,
    world: super::world::World,
    view: i32,
    library: Library,
    rules: Option<Rules>,
    gain: i64,
    state: Session,
    log: Journal,
}
static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_init(
    mut env: JNIEnv,
    _: JClass,
    path: JString,
    gap: jlong,
) -> jint {
    let Ok(p) = env.get_string(&path) else {
        return -1;
    };
    let dir: String = p.into();
    let Ok(mut log) = Journal::open(Path::new(&dir)) else {
        return -1;
    };
    if log.write("configured_gap_ms", gap).is_err() {
        return -1;
    }
    let Ok(mut e) = ENGINE.lock() else { return -1 };
    let mut library = Library::new(Path::new(&dir).with_file_name("music"), None);
    library.enable_cache();
    *e = Some(Engine {
        planner: super::ambient::Planner::default(),
        frame: None,
        world: super::world::World::open(Path::new(&dir).with_file_name("world-v1.json")),
        view: 0,
        library,
        rules: None,
        gain: 1000,
        state: Session::new(gap as u64),
        log,
    });
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_dispatch(
    _: JNIEnv,
    _: JClass,
    cmd: jint,
    now: jlong,
    value: jlong,
) -> jlong {
    let Ok(mut guard) = ENGINE.lock() else {
        return -100;
    };
    let Some(e) = guard.as_mut() else { return -100 };
    let s = &mut e.state;
    let time = now as u64;
    let name = match cmd {
        1 => {
            s.play(time);
            "play"
        }
        2 => {
            s.pause(time);
            "pause"
        }
        3 => {
            s.next();
            "skip"
        }
        4 => {
            if let Some(gap) = s.complete(value as u64, time, e.rules) {
                let _ = e.log.write("scheduled_ms", gap as i64);
            }
            "drained"
        }
        5 => {
            s.tick(time);
            "timer"
        }
        6 => "first_head",
        7 => "audio_error",
        8 => "gap_deadline",
        9 => "exit",
        10 => "focus",
        11 => "request",
        12 => "late_ms",
        13 => "screen",
        14 => "route_loss",
        15 => "upgrade_from",
        16 => "created",
        17 => "interruption",
        18 => "boot_gap",
        19 => "underruns",
        20 => return s.generation as i64,
        21 => "alarm_unavailable",
        22 => "android_api",
        23 if (0..180).contains(&value) => {
            e.rules = Some(Rules(value as u8));
            s.repeat(0);
            "rules"
        }
        24 => return e.gain,
        26 => return e.view.into(),
        46 => {
            let Some(r) = e.rules else { return 0 };
            if s.paused || r.scene() == 1 {
                return 0;
            }
            let until = e.world.environment(time, r).until;
            e.view = e.world.snapshot(r);
            return until as i64;
        }
        27 => {
            let Some(r) = e.rules else { return 0 };
            if s.paused || r.scene() == 1 {
                return 0;
            }
            let frame = e.planner.poll(e.world.environment(time, r));
            e.view = e.world.snapshot(r);
            let plan = (frame.wait as i64) << 20 | (frame.shots as i64) << 4 | frame.rain as i64;
            e.frame = Some(frame);
            return plan;
        }
        28 => "ambient_enabled",
        29 => "ambient_failed",
        30 => "rain_stop",
        31 => "rain_release_ms",
        32 => "rain_released",
        33 => "s10_mix",
        34 => {
            s.repeat(0);
            "s10_start"
        }
        25 => {
            s.output_started(time, value == 0 && super::assets::pending());
            "source"
        }

        _ => return -100,
    };
    if let Some(r) = e.rules
        && matches!(cmd, 1 | 2 | 4 | 9 | 11)
    {
        e.view = e.world.update(time, !s.paused && cmd != 9, r, &mut e.log);
    }
    if e.log.write(name, value).is_err() {
        return -100;
    }
    if s.paused {
        return -4;
    }
    match s.phase {
        Phase::Playing(n) => -(n as i64),
        Phase::Gap => s.wait(time).unwrap_or(0) as i64,
        Phase::Done => -3,
        _ => -5,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_samples(
    env: JNIEnv,
    _: JClass,
    n: jint,
) -> jshortArray {
    let pcm = if (12..=i32::from(super::ambient::LAST)).contains(&n) {
        let Ok(mut guard) = ENGINE.lock() else {
            return std::ptr::null_mut();
        };
        let Some(e) = guard.as_mut() else {
            return std::ptr::null_mut();
        };
        let Some(r) = e.rules else {
            return std::ptr::null_mut();
        };
        let data = super::ambient::render(&mut e.library, r, n as u8, &mut e.log);
        if n >= 14 {
            let Some(frame) = &e.frame else {
                return std::ptr::null_mut();
            };
            frame.logged_stereo(data, n as u8, &mut e.log)
        } else {
            data
        }
    } else {
        phrase(n as u8, 48000)
    };
    let data: Vec<i16> = pcm.into_iter().map(|x| (x * 32767.) as i16).collect();
    let Ok(array) = env.new_short_array(data.len() as i32) else {
        return std::ptr::null_mut();
    };
    if env.set_short_array_region(&array, 0, &data).is_err() {
        return std::ptr::null_mut();
    }
    array.into_raw()
}

// Kept separate from playback: creation of a window must not reset a playing service.
static ACTIVITY: Mutex<Option<Journal>> = Mutex::new(None);
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_lifecycle(
    mut env: JNIEnv,
    _: JClass,
    root: JString,
    kind: jint,
    value: jlong,
) {
    let Ok(mut slot) = ACTIVITY.lock() else {
        return;
    };
    if slot.is_none() {
        let Ok(path) = env.get_string(&root) else {
            return;
        };
        let dir: String = path.into();
        *slot = Journal::open(Path::new(&dir)).ok();
    }
    let Some(log) = slot.as_mut() else { return };
    let name = match kind {
        1 => "first_install_utc_ms",
        2 => "last_update_utc_ms",
        3 => "app_version_code",
        4 => "ui_foreground",
        5 => "ui_background",
        6 => "ui_action",
        7 => "exit",
        _ => return,
    };
    let _ = log.write(name, value);
    if kind == 7 {
        *slot = None;
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_choose(env: JNIEnv, _: JClass) -> jni::sys::jstring {
    let Some(mut guard) = ENGINE.lock().ok() else {
        return std::ptr::null_mut();
    };
    if let Some(e) = guard.as_mut()
        && let Some(r) = e.rules
        && let Some(t) = e.library.pick(r, e.world.scene(r))
    {
        t.log_music(&mut e.log);
        e.gain = (t.gain * 1000.) as i64;
        if let Ok(path) = env.new_string(t.file.to_string_lossy()) {
            return path.into_raw();
        }
    }
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_downloadsEnabled(_: JNIEnv, _: JClass) -> jboolean {
    super::assets::DOWNLOADS_ENABLED.into()
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_prepare(
    mut env: JNIEnv,
    _: JClass,
    path: JString,
    code: jint,
) {
    if !super::assets::DOWNLOADS_ENABLED || !(0..180).contains(&code) {
        return;
    }
    if let Ok(p) = env.get_string(&path) {
        let root = std::path::PathBuf::from(String::from(p));
        let rules = Rules(code as u8);
        let scene = super::world::World::initial_scene(&root, rules);
        super::assets::prepare(root, vec![], rules, scene);
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_progress(_: JNIEnv, _: JClass) -> jint {
    super::assets::display_status()
}

// Duration followed by normalized gain knots. Only called at a rain transition.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_rainRelease(
    env: JNIEnv,
    _: JClass,
    kind: jint,
    switching: jint,
) -> jni::sys::jfloatArray {
    use crate::ambient::rain;
    let mut points = [0f32; rain::RELEASE.len() + 1];
    points[0] = rain::duration_ms(kind as u8, switching != 0) as f32;
    points[1..].copy_from_slice(&rain::RELEASE);
    let Ok(array) = env.new_float_array(points.len() as i32) else {
        return std::ptr::null_mut();
    };
    if env.set_float_array_region(&array, 0, &points).is_err() {
        return std::ptr::null_mut();
    }
    array.into_raw()
}
