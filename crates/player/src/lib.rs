//! Shared host for reviewed soundscapes. Systems own their devices, the
//! playback worker owns the guest, resource reader and sample timeline.
#![forbid(unsafe_code)]

pub mod catalog;
pub mod library;
mod media;
mod mixer;
pub mod output;
pub mod runtime;
pub mod session;
pub mod store;
pub mod transport;

use thiserror::Error;
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid soundscape: {0}")]
    Invalid(&'static str),
    #[error("incompatible soundscape")]
    Incompatible,
    #[error("the selected release has changed")]
    Changed,
    #[error("resource unavailable")]
    Missing,
    #[error("cancelled")]
    Cancelled,
    #[error("audio device unavailable")]
    Device,
    #[error("operation exceeded its budget")]
    Budget,
    #[error("soundscape did not terminate normally")]
    Guest,
    #[error("resource verification failed")]
    Integrity,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid metadata: {0}")]
    Format(#[from] serde_json::Error),
    #[error("terms not confirmed")]
    Consent,
    #[error("newer client or save format required")]
    Save,
    #[error("network unavailable")]
    Network,
}

pub fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[cfg(test)]
extern crate self as igmp_player;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod fixtures;

#[cfg(test)]
#[path = "../tests/common/host.rs"]
mod host;
