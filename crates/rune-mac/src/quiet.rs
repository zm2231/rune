//! Relaunching behind the app in front. An installer or a rebuild relaunches the app with
//! `MAC_APP_QUIET` set (`open -g --env MAC_APP_QUIET=1`) when it shouldn't take focus.

#![allow(unsafe_code)]

const VAR: &str = "MAC_APP_QUIET";

/// Call first thing in `main`, before any thread starts. Whether this launch is a quiet one;
/// the variable is cleared so nothing the app starts inherits it. Pass the answer to
/// `App::open_inactive`, which keeps the app from activating as it launches and opens its first
/// window behind the app in front.
pub fn launch() -> bool {
    if std::env::var_os(VAR).is_none() {
        return false;
    }
    // SAFETY: called first in `main`, before the app starts any thread.
    unsafe { std::env::remove_var(VAR) };
    true
}
