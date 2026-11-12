//! A mouse or trackpad on an iPad: the pointer hovering, a wheel or two fingers scrolling, and a
//! secondary click, in the view's points. Compiled on every target so the lifecycle machine's
//! handling of them is tested off-device.

use crate::GesturePhase;

use super::touch;

/// `UIGestureRecognizerStateBegan`.
const STATE_BEGAN: isize = 1;
/// `UIGestureRecognizerStateChanged`.
const STATE_CHANGED: isize = 2;
/// `UIGestureRecognizerStateEnded`.
const STATE_ENDED: isize = 3;
/// `UIGestureRecognizerStateCancelled`.
const STATE_CANCELLED: isize = 4;
/// `UIEventButtonMaskSecondary`: a mouse's right button, a trackpad's two-finger click.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) const BUTTON_SECONDARY: isize = 1 << 1;
/// `UIScrollTypeMaskAll`: a mouse's wheel and a trackpad's two fingers.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) const SCROLL_ALL: isize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pointer {
    /// The pointer is at this point of the view, or left it.
    Hover(Option<(f32, f32)>),
    /// A wheel or a trackpad scrolled the content under `at` by `moved`; `velocity` is its speed
    /// in points a second, which glides the content on when the fingers lift moving.
    Scroll { phase: GesturePhase, at: (f32, f32), moved: (f32, f32), velocity: (f32, f32) },
    /// A secondary click, which opens what a long press opens.
    Secondary(f32, f32),
}

impl Pointer {
    /// `None` for a point UIKit gave as NaN or infinite; a non-finite move or speed is none.
    pub(crate) fn sanitized(self) -> Option<Self> {
        let finite = |(x, y): (f32, f32)| touch::sanitize_point(x, y).unwrap_or((0.0, 0.0));
        Some(match self {
            Pointer::Hover(Some((x, y))) => Pointer::Hover(Some(touch::sanitize_point(x, y)?)),
            Pointer::Hover(None) => self,
            Pointer::Scroll { phase, at, moved, velocity } => Pointer::Scroll {
                phase,
                at: touch::sanitize_point(at.0, at.1)?,
                moved: finite(moved),
                velocity: finite(velocity),
            },
            Pointer::Secondary(x, y) => {
                let (x, y) = touch::sanitize_point(x, y)?;
                Pointer::Secondary(x, y)
            }
        })
    }
}

/// A recognizer's `UIGestureRecognizerState` as a phase, or `None` in a state that carries no
/// gesture (possible, failed). A cancelled gesture ends.
pub(crate) fn phase_from_state(state: isize) -> Option<GesturePhase> {
    match state {
        STATE_BEGAN => Some(GesturePhase::Began),
        STATE_CHANGED => Some(GesturePhase::Moved),
        STATE_ENDED | STATE_CANCELLED => Some(GesturePhase::Ended),
        _ => None,
    }
}
