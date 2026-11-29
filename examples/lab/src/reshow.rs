//! Hiding the second window (`LAB_SECOND`) and showing it again a second later, to watch a
//! re-shown window come back without a flash. The main window's `poll` drives it on the UI
//! thread, so the hide lands when it is due however slow frames are, and the second's wait
//! starts from the hide that really happened.

use std::sync::OnceLock;
use std::time::Duration;

use rune::time::Instant;
use rune::{Tx, WindowHandle};

const HIDDEN_FOR: Duration = Duration::from_secs(1);

static SECOND: OnceLock<WindowHandle> = OnceLock::new();

pub fn set_second(window: WindowHandle) {
    SECOND.set(window).ok();
}

#[derive(Clone, Copy, Debug)]
pub enum Reshow {
    /// No second window to re-show from this one.
    Off,
    Idle,
    Hide(Instant),
    Show(Instant),
}

impl Reshow {
    /// Plans a re-show now, unless this window has none to drive or one is under way.
    pub fn ask(&mut self, tx: &mut Tx) -> bool {
        match self {
            Reshow::Off => false,
            Reshow::Idle => {
                *self = Reshow::Hide(rune::time::now());
                tx.request_poll();
                true
            }
            Reshow::Hide(_) | Reshow::Show(_) => true,
        }
    }

    pub fn poll(&mut self, tx: &mut Tx) {
        let Some(window) = SECOND.get() else { return };
        loop {
            let now = rune::time::now();
            match *self {
                Reshow::Hide(at) if now >= at => {
                    eprintln!("lab-probe hide_now start");
                    window.hide_now();
                    eprintln!("lab-probe hide_now done");
                    *self = Reshow::Show(rune::time::now() + HIDDEN_FOR);
                }
                Reshow::Show(at) if now >= at => {
                    eprintln!("lab-probe show");
                    window.show();
                    *self = Reshow::Idle;
                }
                Reshow::Hide(at) | Reshow::Show(at) => {
                    tx.wake_after(at - now);
                    return;
                }
                Reshow::Off | Reshow::Idle => return,
            }
        }
    }
}
