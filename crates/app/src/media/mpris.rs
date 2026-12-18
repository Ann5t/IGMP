//! MPRIS on the user's session bus. No session bus is a supported headless
//! configuration: failure exits only this optional worker.
use super::{Listener, Now, Shared};
use igmp_player::transport::{Command, Controls};
use std::collections::HashMap;
use zbus::{
    blocking::connection::Builder,
    fdo, interface,
    zvariant::{ObjectPath, Value},
};

const ROOT: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
type Fields = HashMap<&'static str, Value<'static>>;

struct Application;
#[interface(name = "org.mpris.MediaPlayer2")]
impl Application {
    fn raise(&self) {}
    fn quit(&self) {}
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        "IGMP"
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

fn status(now: &Now) -> &'static str {
    if now.playing {
        "Playing"
    } else if now.active {
        "Paused"
    } else {
        "Stopped"
    }
}

fn metadata(now: &Now) -> Fields {
    let mut fields = Fields::new();
    if now.active {
        let path = format!("/dev/igmp/track/{}", now.track);
        fields.insert("mpris:trackid", ObjectPath::try_from(path).unwrap().into());
        fields.insert("xesam:title", now.title.clone().into());
        fields.insert("xesam:album", now.soundscape.clone().into());
        if !now.artist.is_empty() {
            fields.insert("xesam:artist", vec![now.artist.clone()].into());
        }
    }
    fields
}

fn changes(last: &Now, now: &Now) -> Fields {
    let mut fields = Fields::new();
    if status(last) != status(now) {
        fields.insert("PlaybackStatus", status(now).into());
    }
    if last.active != now.active {
        fields.insert("CanPause", now.active.into());
        fields.insert("CanGoNext", now.active.into());
    }
    if last.resumable != now.resumable {
        fields.insert("CanPlay", now.resumable.into());
    }
    if last.volume != now.volume {
        fields.insert("Volume", (now.volume as f64 * 0.01).into());
    }
    if last.track != now.track || last.active != now.active {
        fields.insert("Metadata", metadata(now).into());
    }
    fields
}

struct Player {
    state: Shared,
    tx: Controls,
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn play(&self) {
        if self.can_play() && !self.state.lock().unwrap().playing {
            self.tx.send(Command::Play);
        }
    }
    fn pause(&self) {
        if self.can_pause() {
            self.tx.send(Command::Pause);
        }
    }
    fn play_pause(&self) {
        let playing = self.state.lock().unwrap().playing;
        if playing { self.pause() } else { self.play() }
    }
    fn next(&self) {
        if self.can_go_next() {
            self.tx.send(Command::Next);
        }
    }
    fn stop(&self) {
        self.tx.send(Command::Stop);
    }
    fn previous(&self) {}
    fn seek(&self, _offset: i64) {}
    fn set_position(&self, _track_id: ObjectPath<'_>, _position: i64) {}
    fn open_uri(&self, _uri: &str) -> fdo::Result<()> {
        Err(fdo::Error::NotSupported(
            "Only catalog soundscapes are supported".into(),
        ))
    }
    #[zbus(property)]
    fn playback_status(&self) -> &str {
        status(&self.state.lock().unwrap())
    }
    #[zbus(property)]
    fn metadata(&self) -> Fields {
        metadata(&self.state.lock().unwrap())
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.state.lock().unwrap().volume as f64 * 0.01
    }
    #[zbus(property)]
    fn set_volume(&mut self, value: f64) -> fdo::Result<()> {
        if !value.is_finite() {
            return Err(fdo::Error::InvalidArgs("Expected a finite volume".into()));
        }
        self.tx
            .send(Command::Volume((value.clamp(0., 1.) * 100.).round() as u8));
        Ok(())
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn set_rate(&mut self, rate: f64) -> fdo::Result<()> {
        if rate == 1. {
            Ok(())
        } else if rate == 0. {
            self.pause();
            Ok(())
        } else {
            Err(fdo::Error::NotSupported(
                "The soundscape controls time".into(),
            ))
        }
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        0
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.state.lock().unwrap().active
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.state.lock().unwrap().resumable
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.state.lock().unwrap().active
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

pub(super) fn run(listener: Listener, tx: Controls) -> zbus::Result<()> {
    let connection = Builder::session()?
        .serve_at(ROOT, Application)?
        .serve_at(
            ROOT,
            Player {
                state: listener.0.clone(),
                tx,
            },
        )?
        .name("org.mpris.MediaPlayer2.igmp")?
        .build()?;
    let mut last = Now::default();
    while let Some(now) = listener.next() {
        let fields = changes(&last, &now);
        if !fields.is_empty() {
            connection.emit_signal(
                None::<&str>,
                ROOT,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(PLAYER, fields, Vec::<String>::new()),
            )?;
        }
        last = now;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_stale_metadata_while_stopped_or_extra_track_events_on_pause() {
        let mut a = Now {
            active: true,
            resumable: true,
            playing: true,
            track: 3,
            soundscape: "Forest".into(),
            title: "Sunset".into(),
            artist: "A. Doe".into(),
            ..Now::default()
        };
        assert!(metadata(&a).contains_key("mpris:trackid"));
        let mut b = a.clone();
        b.playing = false;
        let changed = changes(&a, &b);
        assert_eq!(changed.len(), 1);
        assert!(changed.contains_key("PlaybackStatus"));
        a.playing = false;
        a.active = false;
        assert!(changes(&b, &a).contains_key("Metadata"));
        assert!(metadata(&a).is_empty());
    }
}
