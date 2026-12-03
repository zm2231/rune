//! A text run as a reader hears it: without the bytes a text marks `El::uncopied` (Markdown's
//! inline-code padding and bidi isolates), as names and values already leave them out.

use super::runs::Line;
use crate::el::TextSpec;

/// `lines` of `spec`'s drawn `content` as a reader hears them (`drop_uncopied`); untouched when
/// `spec` has no `El::uncopied` bytes.
pub(super) fn spoken_lines(lines: &mut [Line], content: &str, spec: &TextSpec) {
    if spec.cold.uncopied.is_empty() { return; }
    let labels: Vec<(usize, usize)> = spec.labelled_images().map(|(a, b, _)| (a as usize, b as usize)).collect();
    for l in lines {
        drop_uncopied(l, content, &spec.cold.uncopied, &labels);
    }
}

/// Drops `uncopied`'s bytes (sorted or not, overlapping or not) from `line`'s characters as a
/// reader gets them. A character left with no bytes goes, with its place and width; one left
/// with some keeps its place, shortened. The run then reads as `text` with `raw_offsets` mapping
/// each kept character to its first kept drawn byte, so carets and selections still land in the
/// drawn text, and its `lengths` still sum to its value's length. A character standing for a
/// labelled image (one drawn from inside `labels`) is its label's and stays as it is.
pub(super) fn drop_uncopied(line: &mut Line, content: &str, uncopied: &[(u32, u32)], labels: &[(usize, usize)]) {
    let (lo, hi) = (line.range.start, line.range.end);
    let mut cuts: Vec<(usize, usize)> = uncopied
        .iter()
        .map(|&(a, b)| (a as usize, b as usize))
        .filter(|&(a, b)| a < b && b > lo && a < hi)
        .collect();
    if cuts.is_empty() { return; }
    cuts.sort_unstable();
    let cut = |at: usize| {
        let k = cuts.partition_point(|&(a, _)| a <= at);
        cuts[..k].iter().any(|&(_, b)| at < b)
    };
    let n = line.lengths.len();
    let mut spoken = String::new();
    let (mut lengths, mut positions, mut widths, mut map) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut renumber = Vec::with_capacity(n + 1);
    let (mut raw, mut said) = (line.range.start, 0usize);
    for c in 0..n {
        renumber.push(lengths.len());
        let len = usize::from(line.lengths[c]);
        let (a, b) = match &line.raw_offsets {
            Some(m) => (m[c], m.get(c + 1).copied().unwrap_or(hi)),
            None => (raw, raw + len),
        };
        let piece = match &line.text {
            Some(t) => t.get(said..said + len).unwrap_or_default(),
            None => content.get(a..b).unwrap_or_default(),
        };
        raw = b;
        said += len;
        let drawn = line.text.is_none() || !labels.iter().any(|&(s, e)| s <= a && a < e);
        let (start, kept) = if drawn && (a..b).any(cut) {
            let mut chars = piece.char_indices().map(|(x, ch)| (a + x, ch)).filter(|&(x, _)| !cut(x)).peekable();
            let start = chars.peek().map_or(a, |&(x, _)| x);
            (start, chars.map(|(_, ch)| ch).collect::<String>())
        } else {
            (a, piece.to_owned())
        };
        if kept.is_empty() { continue; }
        spoken.push_str(&kept);
        lengths.push(kept.len() as u8);
        positions.push(line.positions[c]);
        widths.push(line.widths[c]);
        map.push(start);
    }
    renumber.push(lengths.len());
    map.push(match &line.raw_offsets {
        Some(m) => m.last().copied().unwrap_or(hi),
        None => hi,
    });
    let mut word_starts: Vec<u8> = line.word_starts.iter().map(|&w| renumber[usize::from(w).min(n)]).filter(|&w| w < lengths.len()).map(|w| w as u8).collect();
    word_starts.dedup();
    line.text = Some(spoken);
    line.raw_offsets = Some(map);
    line.lengths = lengths;
    line.positions = positions;
    line.widths = widths;
    line.word_starts = word_starts;
}
