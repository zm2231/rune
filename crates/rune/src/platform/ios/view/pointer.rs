//! What hears a mouse or a trackpad on an iPad: a hover recognizer, a pan that takes scrolls and
//! no touches (so a finger's pan stays the view's own), and a touch whose event carries the
//! secondary button.

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Sel};
use objc2::{msg_send, sel};
use objc2_core_foundation::CGPoint;

use crate::platform::ios::machine::Event;
use crate::platform::ios::pointer::{self, BUTTON_SECONDARY, Pointer, SCROLL_ALL};

use super::{retain_live_view, step_view_retained};

/// Adds the hover and scroll recognizers to `view`.
///
/// # Safety
/// Main thread, with `view` a live `RuneView` that has `runeHover:` and `runeScroll:`.
pub(super) unsafe fn install(view: &AnyObject) {
    unsafe {
        recognize(view, c"UIHoverGestureRecognizer", sel!(runeHover:));
        if let Some(scroll) = recognize(view, c"UIPanGestureRecognizer", sel!(runeScroll:)) {
            let _: () = msg_send![&*scroll, setAllowedScrollTypesMask: SCROLL_ALL];
            let none: Retained<AnyObject> = msg_send![objc2::class!(NSArray), array];
            let _: () = msg_send![&*scroll, setAllowedTouchTypes: &*none];
        }
    }
}

/// Adds a recognizer of `class` that sends `action` to `view`. A recognizer keeps neither its
/// target nor its view; the view keeps the recognizer.
unsafe fn recognize(view: &AnyObject, class: &std::ffi::CStr, action: Sel) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(class)?;
    // SAFETY: `initWithTarget:action:` is a gesture recognizer's designated initializer, and
    // `action` is a method of the view that takes the recognizer.
    unsafe {
        let allocated: *mut AnyObject = msg_send![class, alloc];
        let raw: *mut AnyObject = msg_send![allocated, initWithTarget: view, action: action];
        let recognizer = Retained::from_raw(raw)?;
        let _: () = msg_send![view, addGestureRecognizer: &*recognizer];
        Some(recognizer)
    }
}

/// The recognizer's phase and where it is in `view`, or `None` in a state with no gesture.
unsafe fn located(view: &AnyObject, recognizer: *mut AnyObject) -> Option<(crate::GesturePhase, CGPoint)> {
    if recognizer.is_null() {
        return None;
    }
    // SAFETY: a recognizer's `state` is an `NSInteger` and its location in a view a `CGPoint`.
    unsafe {
        let state: isize = msg_send![recognizer, state];
        let phase = pointer::phase_from_state(state)?;
        Some((phase, msg_send![recognizer, locationInView: view]))
    }
}

pub(super) extern "C" fn rune_hover(this: *mut AnyObject, _cmd: Sel, recognizer: *mut AnyObject) {
    // SAFETY: UIKit sends `runeHover:` on the main thread with a live recognizer.
    unsafe {
        let Some(view) = retain_live_view(this) else { return };
        let Some((phase, at)) = located(&view, recognizer) else { return };
        let at = (phase != crate::GesturePhase::Ended).then_some((at.x as f32, at.y as f32));
        step_view_retained(&view, Event::Pointer(Pointer::Hover(at)));
    }
}

pub(super) extern "C" fn rune_scroll(this: *mut AnyObject, _cmd: Sel, recognizer: *mut AnyObject) {
    // SAFETY: UIKit sends `runeScroll:` on the main thread with a live pan recognizer, whose
    // translation and velocity in a view are `CGPoint`s. Setting the translation back to zero
    // makes the next one the move since this one.
    unsafe {
        let Some(view) = retain_live_view(this) else { return };
        let Some((phase, at)) = located(&view, recognizer) else { return };
        let moved: CGPoint = msg_send![recognizer, translationInView: &*view];
        let _: () = msg_send![recognizer, setTranslation: CGPoint::new(0.0, 0.0), inView: &*view];
        let velocity: CGPoint = msg_send![recognizer, velocityInView: &*view];
        step_view_retained(
            &view,
            Event::Pointer(Pointer::Scroll {
                phase,
                at: (at.x as f32, at.y as f32),
                moved: (moved.x as f32, moved.y as f32),
                velocity: (velocity.x as f32, velocity.y as f32),
            }),
        );
    }
}

/// Whether `touches` are a secondary click, which opens what a long press opens. The runtime
/// hears nothing else of them.
///
/// # Safety
/// Main thread, with `this` a `RuneView` and `touches`/`event` what UIKit passed `touchesBegan:`.
pub(super) unsafe fn secondary_click(this: *mut AnyObject, touches: *mut AnyObject, event: *mut AnyObject) -> bool {
    if event.is_null() || touches.is_null() {
        return false;
    }
    // SAFETY: an event's `buttonMask` is an option set; a set of touches has any one of them,
    // whose location in a view is a `CGPoint`.
    unsafe {
        let mask: isize = msg_send![event, buttonMask];
        if mask & BUTTON_SECONDARY == 0 {
            return false;
        }
        let Some(view) = retain_live_view(this) else { return false };
        let touch: *mut AnyObject = msg_send![touches, anyObject];
        if touch.is_null() {
            return false;
        }
        let at: CGPoint = msg_send![touch, locationInView: &*view];
        step_view_retained(&view, Event::Pointer(Pointer::Secondary(at.x as f32, at.y as f32)));
        true
    }
}
