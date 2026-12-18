use super::Player;
use jni::{
    JNIEnv,
    objects::{JClass, JString},
    sys::{jint, jshortArray, jstring},
};
use std::{path::Path, sync::Mutex};
static AUDIO: Mutex<Option<Player>> = Mutex::new(None);
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_game(
    mut env: JNIEnv,
    _: JClass,
    path: JString,
    code: jint,
) -> jint {
    let Ok(mut audio) = AUDIO.lock() else {
        return -1;
    };
    match code {
        0 => *audio = None,
        1 => {
            let Ok(dir) = env.get_string(&path) else {
                return -1;
            };
            let dir = String::from(dir);
            let Ok(p) = Player::open(Path::new(&dir), fastrand::u64(..)) else {
                return -1;
            };
            *audio = Some(p);
        }
        2 => {
            if let Some(p) = audio.as_mut() {
                p.next_game()
            }
        }
        _ => return -1,
    }
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_gameBlock(env: JNIEnv, _: JClass) -> jshortArray {
    let Some(data) = AUDIO.lock().ok().and_then(|mut a| a.as_mut()?.block().ok()) else {
        return std::ptr::null_mut();
    };
    let Ok(out) = env.new_short_array(data.len() as i32) else {
        return std::ptr::null_mut();
    };
    if env
        .set_short_array_region(&out, 0, &data.map(|s| (s * 32767.) as i16))
        .is_err()
    {
        return std::ptr::null_mut();
    }
    out.into_raw()
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_igmp_Playback_gameName(env: JNIEnv, _: JClass) -> jstring {
    AUDIO
        .lock()
        .ok()
        .and_then(|a| env.new_string(a.as_ref()?.label()).ok())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}
