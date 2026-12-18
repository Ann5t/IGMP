//! Cross-platform audio adapter and shared application shell.
// Slint's generated FFI allows unsafe code internally. Handwritten code denies it.
#![deny(unsafe_code)]
#[cfg(feature = "ui")]
pub mod binding;
pub mod device;
#[cfg(all(test, feature = "ui", not(target_os = "android")))]
mod screens;
pub mod source;
#[cfg(feature = "ui")]
pub mod view;
