use rune::{Color, Cursor, DragImage, DragItem, DragOutcome, El, col, oklch, row, text};
use rune_kit::Kit;

use crate::G;

const SIZE_PT: f32 = 96.0;
const SCALE: u32 = 2;
const CARD_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="96" height="96">
<rect x="6" y="6" width="84" height="84" rx="22" fill="#2f7cf6" fill-opacity="0.5"/>
<rect x="6.75" y="6.75" width="82.5" height="82.5" rx="21.25" fill="none" stroke="#2f7cf6" stroke-opacity="0.85" stroke-width="1.5"/>
<circle cx="48" cy="48" r="20" fill="#ffffff" fill-opacity="0.7"/>
</svg>"##;

pub(crate) fn drag_image() -> Option<DragImage> {
    let px = SIZE_PT as u32 * SCALE;
    let rgba = rune::image::svg_rgba_cover(CARD_SVG.as_bytes(), px).ok()?;
    DragImage::rgba(px, px, &rgba).map(|image| image.size(SIZE_PT, SIZE_PT).hotspot(SIZE_PT / 2.0, SIZE_PT / 2.0))
}

pub(crate) fn drag_item() -> DragItem {
    let item = DragItem::new().text("Dragged out of the rune-kit gallery");
    match drag_image() {
        Some(image) => item.image(image),
        None => item,
    }
}

fn outcome_label(outcome: DragOutcome) -> &'static str {
    match outcome {
        DragOutcome::Copied => "Copied",
        DragOutcome::Moved => "Moved",
        DragOutcome::Linked => "Linked",
        _ => "Cancelled",
    }
}

fn stripes(k: &Kit) -> El {
    let c = &k.c;
    let colors = [Color::BLACK, Color::WHITE, oklch(0.63, 0.2, 25.0), oklch(0.65, 0.15, 150.0)];
    colors.into_iter().fold(
        row().key("drag-out-backdrop").h(SIZE_PT + 24.0).w(240.0).clip_rounded(12.0).border(1.0, c.border_base),
        |stripes, color| stripes.child(col().h_full().w(60.0).fill(color)),
    )
}

pub(super) fn translucent_image(s: &G, k: &Kit, _: &mut Vec<El>) -> El {
    let c = &k.c;
    let dragging = s.is("drag-out-dragging");
    let status = match s.pick.get("drag-out-last") {
        _ if dragging => "Dragging".to_owned(),
        Some(last) => format!("Last drag: {last}"),
        None => "No drag yet".to_owned(),
    };
    let tile = col()
        .key("drag-out-source")
        .role("button")
        .label("Drag me out")
        .size(SIZE_PT, SIZE_PT)
        .radius(22.0)
        .fill(c.surface_raised_base)
        .border(1.0, c.border_base)
        .center()
        .cursor(Cursor::Grab)
        .opacity(if dragging { 0.35 } else { 1.0 })
        .child(text("Drag me").font(k.ty.small).color(c.text_base))
        .drag_out(|_: &G| Some(drag_item()))
        .on_drag_start(|s: &mut G, _| {
            s.on.insert("drag-out-dragging".into());
            s.pick.remove("drag-out-last");
        })
        .on_drag_end(|s: &mut G, outcome, _| {
            s.on.remove("drag-out-dragging");
            s.pick.insert("drag-out-last".into(), outcome_label(outcome).into());
        });
    col()
        .gap(16.0)
        .child(
            text("Drag the tile across the stripes and out of the window. The drag image is a half-transparent blue card with a soft white disc: the stripes and the desktop should show through it, and its rounded corners and disc should look smooth, not a hard-edged opaque square.")
                .font(k.ty.small)
                .color(c.text_muted)
                .wrap(),
        )
        .child(row().gap(24.0).center_y().child(tile).child(stripes(k)))
        .child(text(status).key("drag-out-status").font(k.ty.small).color(c.text_base))
}

#[cfg(test)]
#[path = "drag_out_tests.rs"]
mod tests;
