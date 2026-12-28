//! What plays right now in any app that tells Windows about it.

use rutova_core::{Error, Result};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Playing {
    pub title: String,
    pub artist: String,
    pub on: bool,
}

fn session() -> Option<Session> {
    Manager::RequestAsync().ok()?.join().ok()?.GetCurrentSession().ok()
}

fn state(session: &Session) -> Option<Playing> {
    let what = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = what.Title().ok()?.to_string_lossy();
    let status = session.GetPlaybackInfo().and_then(|info| info.PlaybackStatus()).ok();
    (!title.is_empty()).then(|| Playing {
        title,
        artist: what.Artist().map(|artist| artist.to_string_lossy()).unwrap_or_default(),
        on: status == Some(Status::Playing),
    })
}

/// Waits for Windows, so never call it on the thread of a window.
pub fn playing() -> Option<Playing> {
    state(&session()?)
}

/// Plays or pauses, and gives what plays after it.
pub fn toggle() -> Result<Option<Playing>> {
    let nothing = || Error::new("Nothing to play");
    let session = session().ok_or_else(nothing)?;
    let was = state(&session).is_some_and(|playing| playing.on);
    session.TryTogglePlayPauseAsync().and_then(|wait| wait.join()).map_err(|_| nothing())?;
    Ok(state(&session).map(|playing| Playing { on: !was, ..playing }))
}
