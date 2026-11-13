//! A zoomed view's two kinds of points. A view that zooms (`Cx::zoom`) lays out in points the
//! zoom scales, as a desktop window's does: at zoom 2 the app's point is two of the `UIView`'s.
//! UIKit speaks the `UIView`'s points, the window's, so what it reports is divided by the zoom
//! on its way in and what it is told is multiplied by it on its way out. Plain arithmetic,
//! testable on every platform.

use crate::popup_menu::Show;
use crate::runtime::selection::touch_ui::{HandleAnchor, TouchSelectionSnapshot};

use super::text::session::SessionSnapshot;

/// A point the `UIView` reports, the window's points, in the app's own.
pub(crate) fn from_window(zoom: f32, x: f32, y: f32) -> (f32, f32) {
    (x / zoom, y / zoom)
}

/// A rect of the app's (`[x, y, width, height]`, or `[left, top, right, bottom]`) in the
/// `UIView`'s points.
pub(crate) fn to_window(zoom: f32, rect: [f32; 4]) -> [f32; 4] {
    rect.map(|v| v * zoom)
}

/// The keyboard's caret and line geometry in the `UIView`'s points.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) fn session_to_window(zoom: f32, session: &mut SessionSnapshot) {
    session.caret_rect = to_window(zoom, session.caret_rect);
    for line in &mut session.lines {
        line.rect = to_window(zoom, line.rect);
        line.positions.iter_mut().chain(&mut line.widths).for_each(|v| *v *= zoom);
    }
}

/// The selection's handles and bounds in the `UIView`'s points.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) fn selection_to_window(zoom: f32, snapshot: &mut TouchSelectionSnapshot) {
    let anchor = |a: &mut HandleAnchor| {
        a.x *= zoom;
        a.top *= zoom;
        a.bottom *= zoom;
    };
    anchor(&mut snapshot.start);
    if let Some(end) = &mut snapshot.end {
        anchor(end);
    }
    snapshot.content_rect = to_window(zoom, snapshot.content_rect);
}

/// A menu's point and element in the `UIView`'s points.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) fn menu_to_window(zoom: f32, show: &mut Show) {
    show.at = (show.at.0 * zoom, show.at.1 * zoom);
    show.element = show.element.map(|r| to_window(zoom, r));
}

#[cfg(test)]
#[path = "zoom_tests.rs"]
mod tests;
