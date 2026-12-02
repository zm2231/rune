//! Text a reader isn't given: the bytes of a line that copying leaves out (`El::uncopied`: an
//! isolate's marks, inline code's padding). A line keeps every drawn character; a reader gets
//! only those with something left, and character indices it sends or is sent count only those.

use super::runs::Line;

fn hidden(skipped: &[(u32, u32)], start: usize, end: usize) -> usize {
    let (mut n, mut reach) = (0, start);
    for &(a, b) in skipped {
        let (a, b) = ((a as usize).max(reach), (b as usize).min(end));
        if b > a {
            n += b - a;
            reach = b;
        }
    }
    n
}

pub(crate) fn mark(line: &mut Line, skipped: &[(u32, u32)]) {
    if skipped.is_empty() || hidden(skipped, line.range.start, line.range.end) == 0 {
        return;
    }
    let mut at = line.range.start;
    line.hidden = line.lengths.iter().map(|&len| {
        let end = at + usize::from(len);
        let n = hidden(skipped, at, end).min(usize::from(len)) as u8;
        at = end;
        n
    }).collect();
}

fn shown(line: &Line, c: usize) -> bool {
    line.hidden.get(c).is_none_or(|&h| h < line.lengths[c])
}

/// The reader's index of drawn character `c`: a character it isn't given reads as the next one.
pub(crate) fn reader_index(line: &Line, c: usize) -> usize {
    if line.hidden.is_empty() {
        return c;
    }
    (0..c.min(line.lengths.len())).filter(|&k| shown(line, k)).count()
}

pub(crate) fn drawn_index(line: &Line, r: usize) -> usize {
    if line.hidden.is_empty() {
        return r;
    }
    (0..line.lengths.len()).filter(|&k| shown(line, k)).nth(r).unwrap_or(line.lengths.len())
}

pub(crate) fn read(line: &Line, content: &str, skipped: &[(u32, u32)]) -> (String, Vec<u8>, Vec<f32>, Vec<f32>, Vec<u8>) {
    let whole = content.get(line.range.clone()).unwrap_or_default();
    if line.hidden.is_empty() {
        return (whole.to_owned(), line.lengths.clone(), line.positions.clone(), line.widths.clone(), line.word_starts.clone());
    }
    let (mut value, mut lengths, mut positions, mut widths) = (String::with_capacity(whole.len()), Vec::new(), Vec::new(), Vec::new());
    let mut at = line.range.start;
    for (c, &len) in line.lengths.iter().enumerate() {
        let end = at + usize::from(len);
        if shown(line, c) {
            let before = value.len();
            let mut from = at;
            for &(a, b) in skipped.iter().filter(|&&(a, b)| (b as usize) > at && (a as usize) < end) {
                let a = (a as usize).max(at);
                if a > from {
                    value.push_str(content.get(from..a).unwrap_or_default());
                }
                from = from.max((b as usize).min(end));
            }
            if from < end {
                value.push_str(content.get(from..end).unwrap_or_default());
            }
            lengths.push((value.len() - before) as u8);
            positions.extend(line.positions.get(c));
            widths.extend(line.widths.get(c));
        }
        at = end;
    }
    let mut starts: Vec<u8> = line.word_starts.iter().map(|&w| reader_index(line, usize::from(w))).filter(|&r| r < lengths.len()).filter_map(|r| u8::try_from(r).ok()).collect();
    starts.dedup();
    (value, lengths, positions, widths, starts)
}
