//! Changes the volume and the output, on a thread of its own: a device can take long to answer.
use std::sync::mpsc::{channel, Sender};

use super::loader::{Msg, Outbox};
use crate::sys::{audio, shell};

pub enum Ask {
    /// Percent up or down.
    Change(f64),
    /// 0 to 1.
    Set(f64),
    Mute,
    Use(String),
    /// Everything the sound menu shows.
    Menu,
}

pub fn spawn(out: Outbox) -> Sender<Ask> {
    let (tx, rx) = channel();
    let run = move || {
        shell::init_com();
        while let Ok(first) = rx.recv() {
            let mut asks = vec![first];
            asks.extend(rx.try_iter());
            for ask in latest(asks) {
                out.send(answer(ask));
            }
        }
    };
    std::thread::Builder::new().name("sound".into()).spawn(run).expect("spawn sound");
    tx
}

/// Dragging the slider asks faster than a device may answer. Only the last position counts.
fn latest(asks: Vec<Ask>) -> Vec<Ask> {
    let mut out: Vec<Ask> = vec![];
    for a in asks {
        match (out.last_mut(), a) {
            (Some(Ask::Set(was)), Ask::Set(v)) => *was = v,
            (Some(Ask::Change(was)), Ask::Change(by)) => *was += by,
            (_, a) => out.push(a),
        }
    }
    out
}

fn answer(ask: Ask) -> Msg {
    let failed = |e: windows::core::Error| format!("Windows did not change the sound: {}", e.message());
    let done = match ask {
        Ask::Menu => {
            let all = audio::state().and_then(|s| Ok((s, audio::outputs()?)));
            return match all {
                Ok((sound, outputs)) => Msg::SoundMenu(sound, outputs),
                Err(_) => Msg::Sound(Err("There is nothing to play sound on".into())),
            };
        }
        Ask::Change(by) => audio::change(by as f32 / 100.0),
        Ask::Set(v) => audio::set(v as f32),
        Ask::Mute => audio::toggle_mute(),
        Ask::Use(id) => audio::use_output(&id),
    };
    Msg::Sound(done.and_then(|_| audio::state()).map_err(failed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_slider_only_sets_where_it_is_now() {
        let left = latest(vec![Ask::Set(0.1), Ask::Set(0.2), Ask::Mute, Ask::Change(2.0), Ask::Change(-4.0), Ask::Set(0.5)]);
        assert!(matches!(left[..], [Ask::Set(a), Ask::Mute, Ask::Change(b), Ask::Set(c)] if (a, b, c) == (0.2, -2.0, 0.5)));
    }
}
