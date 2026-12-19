//! HarmonyOS host for the shared IGMP player and Slint surface.
#![cfg(any(target_env = "ohos", test))]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_env = "ohos")]
mod assets;
#[cfg(target_env = "ohos")]
mod audio;
mod host;
mod surface;
fn pcm16(value: f32) -> i16 {
    (value * 32768.) as i16
}
#[cfg(target_env = "ohos")]
mod native;
#[cfg(test)]
mod tests;
