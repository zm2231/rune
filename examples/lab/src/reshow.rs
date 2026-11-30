//! Hiding the second window (`LAB_SECOND`) and showing it again a second later, to watch a
//! re-shown window come back without a flash; or closing it and opening it again
//! (`LAB_REOPEN_AT`), to watch a window made while another already draws with the GPU: the second
//! window releases its GPU when closed (`App::release_gpu_when_closed`), so the close destroys
//! the native window and the open makes a new one. The main
//! window's `poll` drives it on the UI thread, so the hide lands when it is due however slow
//! frames are, and the second's wait starts from the hide that really happened.

use std::sync::OnceLock;
use std::time::Duration;

use rune::time::Instant;
use rune::{Tx, WindowHandle};

const HIDDEN_FOR: Duration = Duration::from_secs(1);

static SECOND: OnceLock<WindowHandle> = OnceLock::new();

pub fn set_second(window: WindowHandle) {
    SECOND.set(window).ok();
}

/// How the second window goes away until it comes back.
#[derive(Clone, Copy, Debug)]
pub enum Gone {
    /// Hidden: the same native window shows again.
    Hidden,
    /// Closed and released: a new native window opens.
    Closed,
}

#[derive(Clone, Copy, Debug)]
pub enum Reshow {
    /// No second window to re-show from this one.
    Off,
    Idle,
    Hide(Instant, Gone),
    Show(Instant, Gone),
}

impl Reshow {
    /// Plans a re-show now, unless this window has none to drive or one is under way.
    pub fn ask(&mut self, tx: &mut Tx) -> bool {
        match self {
            Reshow::Off => false,
            Reshow::Idle => {
                *self = Reshow::Hide(rune::time::now(), Gone::Hidden);
                tx.request_poll();
                true
            }
            Reshow::Hide(..) | Reshow::Show(..) => true,
        }
    }

    pub fn poll(&mut self, tx: &mut Tx) {
        let Some(window) = SECOND.get() else { return };
        loop {
            let now = rune::time::now();
            match *self {
                Reshow::Hide(at, gone) if now >= at => {
                    match gone {
                        Gone::Hidden => window.hide_now(),
                        Gone::Closed => window.close(),
                    }
                    *self = Reshow::Show(rune::time::now() + HIDDEN_FOR, gone);
                }
                Reshow::Show(at, gone) if now >= at => {
                    match gone {
                        Gone::Hidden => window.show(),
                        Gone::Closed => window.open(),
                    }
                    *self = Reshow::Idle;
                }
                Reshow::Hide(at, _) | Reshow::Show(at, _) => {
                    tx.wake_after(at - now);
                    return;
                }
                Reshow::Off | Reshow::Idle => return,
            }
        }
    }
}
