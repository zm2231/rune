use std::borrow::Cow;

use super::{has_replaced_labels, spoken_slice, spoken_text};
use crate::el::TextSpec;
use crate::{InlineImage, Pixels, text};

fn spec_of(el: crate::El) -> TextSpec { el.text.as_deref().expect("a text").clone() }

/// dev's `spoken_slice`, transcribed: labels in, uncopied bytes kept.
fn dev_spoken_slice(spec: &TextSpec, start: u32, end: u32) -> String {
    let end = end.min(spec.content.len() as u32);
    let start = start.min(end);
    if !has_replaced_labels(spec) {
        return spec.source_slice(start, end).unwrap_or("").to_owned();
    }
    let mut out = String::new();
    let mut cur = start;
    for p in &spec.cold.pills {
        let Some(label) = p.bare.as_deref().filter(|b| b.replace.is_some()).and_then(|b| b.label.as_deref()) else { continue };
        if p.end <= cur || p.start >= end { continue; }
        let stop = p.start.max(cur).min(end);
        if cur < stop && let Some(chunk) = spec.source_slice(cur, stop) { out.push_str(chunk); }
        out.push_str(label);
        cur = p.end.min(end);
    }
    if cur < end && let Some(tail) = spec.source_slice(cur, end) { out.push_str(tail); }
    out
}

#[test]
fn a_reader_never_hears_uncopied_padding_or_bidi_isolates() {
    let s = "run \u{202f}\u{202f}\u{2066}ls\u{2069}\u{202f}\u{202f} now";
    let (open, close, pad) = ("run ".len(), s.len() - " now".len(), "\u{202f}\u{202f}\u{2066}".len());
    let spec = spec_of(text(s).uncopied(open..open + pad).uncopied(close - pad..close));
    assert_eq!(spoken_text(&spec), "run ls now");
    assert!(dev_spoken_slice(&spec, 0, s.len() as u32).contains('\u{2066}'), "dev said the isolates");
    assert_eq!(spoken_slice(&spec, 0, (open + pad + 2) as u32), "run ls");
}

#[test]
fn texts_without_uncopied_bytes_read_as_on_dev() {
    let plain = spec_of(text("plain words"));
    assert!(matches!(spoken_text(&plain), Cow::Borrowed(s) if std::ptr::eq(s, plain.source_text())));
    let formula = spec_of(text("so $e^x$ grows, $y$ too").inline_image(3..8, InlineImage::new(Pixels::new(), 14.0, 9.0, 0.5).label("e to the x"))
        .inline_image(16..19, InlineImage::new(Pixels::new(), 6.0, 9.0, 0.5).label("y")));
    assert_eq!(spoken_text(&formula), "so e to the x grows, y too");
    let len = formula.content.len() as u32;
    for start in 0..=len {
        for end in start..=len + 2 {
            assert_eq!(spoken_slice(&formula, start, end), dev_spoken_slice(&formula, start, end), "{start}..{end}");
        }
    }
}

struct Read {
    value: Option<String>,
    runs: Vec<(String, Vec<u8>)>,
    lines: Vec<super::Line>,
    content: String,
}

fn runs_of(el: fn() -> crate::El) -> Read {
    fn view(make: &fn() -> crate::El, _: &mut crate::Cx<fn() -> crate::El>) -> crate::El {
        crate::col().child(make().selectable(true).key("t").w(300.0))
    }
    let mut rt = crate::Runtime::new(el, view, (400.0, 200.0), crate::Env::new(true, 1.0));
    rt.frame(0.0);
    let tree = rt.accessibility_tree();
    let (_, node) = tree.nodes.iter().find(|(_, n)| n.author_id() == Some("t")).expect("the text's node");
    let value = node.value().map(str::to_owned);
    let runs = node.children().iter().filter_map(|id| tree.nodes.iter().find(|(k, _)| k == id))
        .filter(|(_, n)| n.role() == accesskit::Role::TextRun)
        .map(|(_, n)| (n.value().unwrap_or_default().to_owned(), n.character_lengths().to_vec()))
        .collect();
    let i = rt.tree.nodes.iter().position(|n| n.key.as_deref() == Some("t")).unwrap();
    let (content, lines) = rt.core().a11y_lines(i).expect("runs");
    Read { value, runs, lines, content: content.into_owned() }
}

fn assert_reads_clean(runs: &[(String, Vec<u8>)], lines: &[super::Line], content: &str) {
    for (value, lengths) in runs {
        assert!(!value.contains(['\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}', '\u{202f}']), "{value:?}");
        assert_eq!(lengths.iter().map(|&n| usize::from(n)).sum::<usize>(), value.len(), "{value:?} {lengths:?}");
    }
    for (k, l) in lines.iter().enumerate() {
        for c in 0..=l.lengths.len() {
            let byte = super::byte_at(lines, k, c).unwrap();
            assert!(content.is_char_boundary(byte), "line {k} char {c} at {byte}");
            let shared = c > 0 && super::byte_at(lines, k, c - 1) == Some(byte);
            if c < l.lengths.len() && !shared {
                assert_eq!(super::runs::position(lines, byte), Some((k, c)), "line {k} char {c} at {byte}");
            }
        }
    }
}

const CODE: &str = "run \u{202f}\u{202f}\u{2066}ls\u{2069}\u{202f}\u{202f} now";

fn code_pad() -> (usize, usize, usize) {
    ("run ".len(), CODE.len() - " now".len(), "\u{202f}\u{202f}\u{2066}".len())
}

#[test]
fn a_selectable_texts_runs_leave_out_uncopied_padding_and_isolates() {
    let Read { value, runs, lines, content } = runs_of(|| {
        let (open, close, pad) = code_pad();
        text(CODE).uncopied(open..open + pad).uncopied(close - pad..close)
    });
    assert_eq!(value.as_deref(), Some("run ls now"));
    let said: String = runs.iter().map(|(v, _)| v.as_str()).collect();
    assert_eq!(said, "run ls now", "runs read as the value");
    assert_reads_clean(&runs, &lines, &content);
    let l = content.find("ls").unwrap();
    assert_eq!(super::runs::position(&lines, l), Some((0, 4)), "the caret before 'l' is the fifth character");
    assert_eq!(super::byte_at(&lines, 0, 4), Some(l));
}

#[test]
fn overlapping_and_leading_uncopied_ranges_count_once() {
    let Read { runs, lines, content, .. } = runs_of(|| {
        let (open, close, pad) = code_pad();
        text(CODE).uncopied(open..open + pad).uncopied(open + 3..open + pad).uncopied(close - pad..close).uncopied(0..1)
    });
    let said: String = runs.iter().map(|(v, _)| v.as_str()).collect();
    assert_eq!(said, "un ls now");
    assert_reads_clean(&runs, &lines, &content);
}

#[test]
fn a_long_uncopied_stretch_and_a_labelled_image_read_beside_each_other() {
    let Read { runs, lines, content, .. } = runs_of(|| {
        let s: &'static str = Box::leak(format!("so $x$ {} ok", "\u{202f}".repeat(120)).into_boxed_str());
        let pad = "so $x$ ".len();
        text(s).inline_image(3..6, InlineImage::new(Pixels::new(), 8.0, 9.0, 0.5).label("ex"))
            .uncopied(pad..pad + "\u{202f}".len() * 120)
    });
    let said: String = runs.iter().map(|(v, _)| v.as_str()).collect();
    assert_eq!(said, "so ex  ok");
    assert_reads_clean(&runs, &lines, &content);
}

#[test]
fn texts_without_uncopied_bytes_keep_their_drawn_runs() {
    let Read { runs, lines, .. } = runs_of(|| text("plain words here"));
    assert_eq!(runs.iter().map(|(v, _)| v.as_str()).collect::<String>(), "plain words here");
    assert!(lines.iter().all(|l| l.text.is_none() && l.raw_offsets.is_none()));
}

#[test]
fn a_labelled_image_keeps_its_label_where_its_bytes_are_uncopied() {
    let Read { value, runs, lines, content } = runs_of(|| {
        text("x ok y").inline_image(0..1, InlineImage::new(Pixels::new(), 8.0, 9.0, 0.5).label("x"))
            .inline_image(5..6, InlineImage::new(Pixels::new(), 8.0, 9.0, 0.5).label("ay"))
            .uncopied(0..1).uncopied(5..6)
    });
    let said: String = runs.iter().map(|(v, _)| v.as_str()).collect();
    assert_eq!(said, "x ok ay");
    assert_eq!(value.as_deref(), Some("x ok ay"), "runs read as the value");
    assert_reads_clean(&runs, &lines, &content);
}

#[test]
fn a_positioned_texts_runs_leave_out_uncopied_bytes() {
    let Read { value, runs, lines, content } = runs_of(|| {
        let rects: Vec<[f32; 4]> = CODE.chars().enumerate().map(|(k, _)| [k as f32 * 7.0, 0.0, 7.0, 14.0]).collect();
        let (open, close, pad) = code_pad();
        crate::positioned_text(&crate::PositionedText::new(CODE.to_owned(), rects).view_box(300.0, 20.0))
            .uncopied(open..open + pad).uncopied(close - pad..close)
    });
    assert_eq!(value.as_deref(), Some("run ls now"));
    assert_eq!(runs.iter().map(|(v, _)| v.as_str()).collect::<String>(), "run ls now");
    assert_reads_clean(&runs, &lines, &content);
}
