//! The wire contract. Soundscapes never receive paths, URLs, host objects or audio buffers.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// Native tools write scores. The game module never renders audio or reads files.
#[cfg(all(feature = "score", not(target_arch = "wasm32")))]
pub mod score;

pub const API: u32 = 1;
pub const MAX_MESSAGE: usize = 256 * 1024;
pub type Settings = BTreeMap<String, String>;

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Text {
    pub en: String,
    pub zh: String,
}

impl Text {
    pub fn new(en: impl Into<String>, zh: impl Into<String>) -> Self {
        Self {
            en: en.into(),
            zh: zh.into(),
        }
    }
    pub fn get(&self, zh: bool) -> &str {
        if zh && !self.zh.is_empty() {
            &self.zh
        } else {
            &self.en
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// Active time, excluding user pauses. It still advances in intentional silence.
    pub now_ms: u64,
    /// Earliest frame not yet rendered. A cue cannot edit buffered audio.
    pub frame: u64,
    pub rate: u32,
    pub event: Event,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Open {
        seed: u64,
        settings: Settings,
        state: Option<String>,
    },
    #[serde(deserialize_with = "empty_payload")]
    Wake,
    /// A synchronized transaction could not be staged. Previous voices remain
    /// active. The guest can prefetch and schedule another attempt later.
    Unavailable {
        lanes: Vec<String>,
    },
    #[serde(deserialize_with = "empty_payload")]
    Next,
    Ended {
        lane: String,
    },
    Change {
        settings: Settings,
    },
    #[serde(deserialize_with = "empty_payload")]
    Checkpoint,
}

// Internally tagged unit variants otherwise discard extra map entries,
// even when their enum is marked deny_unknown_fields.
#[doc(hidden)]
pub fn empty_payload<'de, D: serde::Deserializer<'de>>(d: D) -> Result<(), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    Empty::deserialize(d).map(|_| ())
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// None cancels the previous alarm. A checkpoint never alters it.
    pub wake_ms: Option<u64>,
    #[serde(default)]
    pub batches: Vec<Batch>,
    #[serde(default)]
    pub prepare: Vec<String>,
    pub display: Option<Display>,
    pub state: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Display {
    pub title: Text,
    pub detail: Text,
    pub background: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    pub at_frame: u64,
    pub actions: Vec<Action>,
}

/// Actions in one batch are prepared together before any lane is changed.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Play {
        lane: String,
        /// Ordered by the soundscape. The host takes the first available resource.
        choices: Vec<Choice>,
        mode: Mode,
        bus: Bus,
        offset_frames: u64,
        fade_frames: u32,
        speed: f32,
        balance: [f32; 2],
        #[serde(default)]
        motion: Vec<[f32; 2]>,
        /// Optional off-thread assembly of a looping bed from short clips.
        #[serde(default)]
        bed: Option<Bed>,
    },
    Stop {
        lane: String,
        fade_frames: u32,
        #[serde(default)]
        curve: Vec<f32>,
    },
    Cancel {
        lane: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Bed {
    pub length: u32,
    pub starts: Vec<u32>,
    pub target_rms: f32,
    pub ceiling: f32,
    pub join: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub asset: String,
    pub gain: f32,
    /// Optional constant peak trim and short edge ramps on decoded shots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim: Option<Trim>,
    /// For a plain loop, only after the host advertised `@low-pass-1` on Open.
    #[cfg(feature = "low-pass")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_pass_hz: Option<u16>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Trim {
    pub ceiling: f32,
    pub attack_ms: u32,
    pub release_ms: u32,
}

impl Choice {
    pub fn new(asset: impl Into<String>, gain: f32) -> Self {
        Self {
            asset: asset.into(),
            gain,
            trim: None,
            #[cfg(feature = "low-pass")]
            low_pass_hz: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Signal Ended when playback completes.
    Track,
    Loop,
    /// A transient may overlap other transients with the same lane.
    Shot,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Bus {
    Music,
    Effects,
}

pub trait Soundscape: Default {
    fn handle(&mut self, input: Input) -> Plan;
}

/// The guest exports just two operations and memory. Host and guest each own
/// their buffers. No Rust pointer or reference is ever dereferenced by the other.
#[macro_export]
macro_rules! export_soundscape {
    ($scene:ty) => {
        #[cfg(target_arch = "wasm32")]
        mod exports {
            use super::*;
            use std::cell::RefCell;
            use $crate::Soundscape;
            thread_local! {
                static SCENE: RefCell<$scene> = RefCell::new(<$scene>::default());
                static DATA: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
            }
            #[unsafe(no_mangle)]
            pub extern "C" fn igmp_input(len: u32) -> u32 {
                if len as usize > $crate::MAX_MESSAGE {
                    return 0;
                }
                DATA.with_borrow_mut(|b| {
                    b.resize(len as usize, 0);
                    b.as_mut_ptr() as u32
                })
            }
            #[unsafe(no_mangle)]
            pub extern "C" fn igmp_step() -> u64 {
                DATA.with_borrow_mut(|b| {
                    let Ok(input) = $crate::json::from_slice(b) else {
                        return 0;
                    };
                    let reply = SCENE.with_borrow_mut(|s| s.handle(input));
                    b.clear();
                    if $crate::json::to_writer(&mut *b, &reply).is_err()
                        || b.len() > $crate::MAX_MESSAGE
                    {
                        return 0;
                    }
                    ((b.as_ptr() as u64) << 32) | b.len() as u64
                })
            }
        }
    };
}

#[doc(hidden)]
pub use serde_json as json;
