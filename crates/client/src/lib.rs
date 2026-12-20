//! Cross-platform audio adapter and shared application shell.
// Slint's generated FFI allows unsafe code internally. Handwritten code denies it.
#![deny(unsafe_code)]
#[cfg(feature = "ui")]
pub mod binding;
#[cfg(not(target_env = "ohos"))]
pub mod device;
#[cfg(feature = "ui")]
mod preview_media;
#[cfg(all(test, feature = "ui", not(target_os = "android")))]
mod screens;
pub mod source;
#[cfg(feature = "ui")]
pub mod view;
