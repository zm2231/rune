use rune::TextStyle;

use super::kit::{Kit, Type};
use crate::ControlSize;
use super::metrics::{
    BySize, ButtonMetrics, DialogMetrics, FieldMetrics, IconButtonMetrics, KeybindMetrics, Metrics, PopoverMetrics,
    PopupRowMetrics, SegmentedMetrics, SelectMetrics, TextAreaMetrics,
};

/// The smallest and largest scale [`Kit::with_text_scale`] takes.
pub const TEXT_SCALES: (f32, f32) = (0.5, 3.0);

fn clamp(scale: f32) -> f32 {
    if scale.is_finite() { scale.clamp(TEXT_SCALES.0, TEXT_SCALES.1) } else { 1.0 }
}

fn style(t: TextStyle, s: f32) -> TextStyle {
    TextStyle { size: t.size * s, line_height: t.line_height * s, tracking: t.tracking * s, ..t }
}

fn by_size<T: Copy>(b: BySize<T>, f: impl Fn(T) -> T) -> BySize<T> {
    BySize { mini: f(b.mini), small: f(b.small), regular: f(b.regular), large: f(b.large), extra_large: f(b.extra_large) }
}

impl Kit {
    /// This kit with its type at `scale` times the theme's own size, whatever scale it had
    /// (clamped to [`TEXT_SCALES`]): every [`Type`] style, the metrics whose height holds a line
    /// of text (buttons, icon buttons, fields, text areas, segmented controls, disclosure and
    /// popup rows, keybinds, the dialog title, select chevrons, popover widths), and the sizes
    /// kit components keep beside their text. Padding, radii, gaps and borders stay as they are,
    /// except where a component ties one to a scaled size: a pill's radius stays half its height,
    /// and a tree's indent keeps a child under its parent's chevron.
    /// Overrides already in [`Kit::metrics`] scale with the rest; set them before calling this.
    ///
    /// To follow the system's text size, pass [`Cx::system_text_scale`](rune::Cx::system_text_scale):
    ///
    /// ```
    /// # use rune_kit::Kit;
    /// let k = Kit::neutral(true).with_text_scale(1.5);
    /// assert_eq!(k.ty.ui.size, 19.5);
    /// assert_eq!(k.with_text_scale(1.0).ty.ui.size, 13.0);
    /// ```
    pub fn with_text_scale(&self, scale: f32) -> Kit {
        let to = clamp(scale);
        let s = to / clamp(self.text_scale);
        let mut k = self.clone();
        k.text_scale = to;
        if (s - 1.0).abs() < 1e-6 {
            return k;
        }
        let t = &self.ty;
        k.ty = Type {
            ui: style(t.ui, s),
            ui_medium: style(t.ui_medium, s),
            ui_compact: style(t.ui_compact, s),
            small: style(t.small, s),
            small_medium: style(t.small_medium, s),
            body: style(t.body, s),
            body_medium: style(t.body_medium, s),
            text_small: style(t.text_small, s),
            text_small_medium: style(t.text_small_medium, s),
            text_xsmall: style(t.text_xsmall, s),
            text_xsmall_medium: style(t.text_xsmall_medium, s),
            mono: style(t.mono, s),
        };
        k.metrics = self.text_metrics(s);
        k
    }

    fn text_metrics(&self, s: f32) -> Metrics {
        let mut m = self.metrics;
        let b = m.button.unwrap_or_else(|| ButtonMetrics::kit(self));
        m.button = Some(by_size(b, |b| ButtonMetrics { height: b.height * s, icon: b.icon * s, ..b }));
        let ib = m.icon_button.unwrap_or_else(|| IconButtonMetrics::kit(self));
        m.icon_button =
            Some(by_size(ib, |b| IconButtonMetrics { size: b.size + b.icon * (s - 1.0), icon: b.icon * s, ..b }));
        let f = self.field_metrics();
        m.field = Some(FieldMetrics { height: f.height * s, large_height: f.large_height * s, ..f });
        let a = self.text_area_metrics();
        m.text_area = Some(TextAreaMetrics { style: style(a.style, s), ..a });
        m.text_area_min_height = Some(self.text_area_min_height() * s);
        let g = self.segmented_metrics();
        m.segmented = Some(SegmentedMetrics { height: g.height * s, ..g });
        m.disclosure_header_height = Some(self.disclosure_header_height() * s);
        let kb = self.keybind_metrics();
        m.keybind = Some(KeybindMetrics { height: kb.height * s, label: style(kb.label, s), ..kb });
        let d = self.dialog_metrics();
        m.dialog = Some(DialogMetrics { title: d.title.map(|t| style(t, s)), ..d });
        let r = self.popup_row_metrics();
        m.popup_row = Some(PopupRowMetrics { height: r.height * s, ..r });
        let sel = self.select_metrics();
        m.select = Some(SelectMetrics { chevron: sel.chevron * s, chevron_box: sel.chevron_box * s });
        let p = self.popover_metrics();
        m.popover = Some(PopoverMetrics { min_width: p.min_width * s, max_width: p.max_width * s });
        m
    }

    /// [`Type::caption`] on a line at this kit's [`Kit::text_scale`]: `small` on a 16 point line
    /// at the theme's size.
    pub fn caption(&self) -> TextStyle {
        self.ty.small.lh(self.text_size(16.0))
    }

    pub(crate) fn icon_slot(&self, size: ControlSize, points: f32) -> f32 {
        let s = self.text_scale.clamp(TEXT_SCALES.0, TEXT_SCALES.1);
        points + self.icon_button_metrics(size).icon * (1.0 - 1.0 / s)
    }

    /// An app's own `style` at this kit's [`Kit::text_scale`]: size, line height and tracking.
    pub fn text(&self, style: TextStyle) -> TextStyle {
        self::style(style, self.text_scale)
    }

    /// An app's own size that follows its text (a row that holds a line, a glyph beside a
    /// label) at this kit's [`Kit::text_scale`].
    pub fn text_size(&self, points: f32) -> f32 {
        points * self.text_scale
    }
}

#[cfg(test)]
#[path = "text_scale_tests.rs"]
mod tests;
