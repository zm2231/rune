//! A reader's three-finger scroll, a page at a time: nine tenths of the scroll view, as the
//! runtime's page scroll moves. A scroll with nothing left toward its edge is refused, so
//! VoiceOver plays its boundary sound, and one that lands says "Page n of m".

use accesskit::{Action, Node};

/// How close to an end, in points, counts as at it.
const EDGE: f64 = 0.5;
/// What one page scroll moves, as a share of the scroll view.
const PAGE: f64 = 0.9;

/// Whether `action` scrolls the vertical axis.
pub(crate) fn vertical(action: Action) -> bool {
    matches!(action, Action::ScrollUp | Action::ScrollDown)
}

fn offsets(view: &Node, vertical: bool) -> (f64, f64) {
    if vertical {
        (view.scroll_y().unwrap_or(0.0), view.scroll_y_max().unwrap_or(0.0))
    } else {
        (view.scroll_x().unwrap_or(0.0), view.scroll_x_max().unwrap_or(0.0))
    }
}

/// Whether scroll view `view` has content left in the direction `action` scrolls.
pub(crate) fn ahead(view: &Node, action: Action) -> bool {
    let (offset, max) = offsets(view, vertical(action));
    match action {
        Action::ScrollUp | Action::ScrollLeft => offset > EDGE,
        _ => offset < max - EDGE,
    }
}

/// The page `view` shows on an axis, as VoiceOver says it after a scroll.
pub(crate) fn page(view: &Node, vertical: bool) -> Option<String> {
    let bounds = view.bounds()?;
    let (offset, max) = offsets(view, vertical);
    let step = PAGE * if vertical { bounds.height() } else { bounds.width() };
    if step <= 0.0 || !step.is_finite() {
        return None;
    }
    let total = (max / step).ceil().max(0.0) as u32 + 1;
    let at = if offset >= max - EDGE { total } else { ((offset / step).round().max(0.0) as u32 + 1).min(total) };
    Some(format!("Page {at} of {total}"))
}
