//! Win+D: Windows minimises everything at once. The tiles keep their places until they come back.
use super::*;
use crate::sys::windows::{self, Sort};

/// Explorer minimises one window after the other. With some still up after this, the user did it, and to single ones.
const ALL_BY: Duration = Duration::from_millis(150);
/// A program that hangs does not hold up the others for longer.
const BACK_BY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) enum Desk {
    #[default]
    No,
    /// Some are minimised, and the rest may follow.
    Falling(Instant),
    Shown,
    /// One came back, and we have sent for the others.
    Rising(Instant),
}

fn minimisable(w: Win) -> bool {
    unsafe { GetWindowLongPtrW(windows::h(w), GWL_STYLE) as u32 & WS_MINIMIZEBOX != 0 }
}

/// Back to where it was, without the focus. Does not wait for its program.
fn unminimise(w: Win) {
    unsafe { ShowWindowAsync(windows::h(w), SW_SHOWNOACTIVATE) };
}

impl App {
    /// Whether the desktop is shown instead of the tiles `on` this workspace, or will be in a moment.
    pub(super) fn desk_shown(&mut self, on: &[Win]) -> bool {
        // a game that is minimised is over for us, and what cannot be minimised says nothing
        let game = on.iter().any(|&w| self.model.whole(w));
        let on: Vec<Win> = on.iter().copied().filter(|&w| !game && windows::exists(w) && windows::shown(w) && minimisable(w)).collect();
        let down = on.iter().filter(|&&w| windows::minimised(w)).count();
        let all = down == on.len();
        let next = match self.desk {
            _ if on.is_empty() => Desk::No,
            Desk::Rising(t) if down > 0 && t.elapsed() < BACK_BY => Desk::Rising(t),
            Desk::Rising(_) => {
                on.iter().for_each(|w| _ = self.sent.remove(w)); // to where they should be by now
                Desk::No
            }
            Desk::Shown if !all => self.raise_all(&on),
            // a program opened on the desktop joins the tiles, but a window that was minimised by itself stays so
            Desk::Shown if self.someone_new() => if on.len() > 1 { self.raise_all(&on) } else { Desk::No },
            _ if down == 0 => Desk::No,
            _ if all => Desk::Shown,
            Desk::Falling(t) if t.elapsed() >= ALL_BY => Desk::No,
            Desk::Falling(t) => Desk::Falling(t),
            _ => Desk::Falling(Instant::now()),
        };
        self.desk = next;
        if matches!(next, Desk::Falling(_) | Desk::Rising(_)) {
            self.look_soon();
        }
        next != Desk::No
    }

    fn someone_new(&self) -> bool {
        windows::all().into_iter().any(|w| !self.model.knows(w) && self.sort(w) != Sort::No)
    }

    fn raise_all(&self, on: &[Win]) -> Desk {
        on.iter().copied().filter(|&w| windows::minimised(w) && windows::shown(w)).for_each(unminimise);
        Desk::Rising(Instant::now())
    }

    /// A shortcut for windows or workspaces was pressed: that needs them back.
    pub(super) fn leave_desk(&mut self) {
        if self.desk == Desk::No {
            return;
        }
        let on: Vec<Win> = self.model.known().into_iter().filter(|w| !self.hidden.contains(w)).collect();
        self.desk = self.raise_all(&on);
        self.away = false;
        self.look_soon();
    }
}
