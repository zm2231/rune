//! Text a reader isn't given: the bytes of a line that copying leaves out (`El::uncopied`: an
//! isolate's marks, inline code's padding). Each character made only of them joins a neighbour,
//! so a run's characters and their indices stay those its selection and actions use, and a run's
//! published value and lengths leave the bytes out.

use super::runs::Line;

fn hidden(skipped: &[(u32, u32)], start: usize, end: usize) -> usize {
    skipped.iter().map(|&(a, b)| (b as usize).min(end).saturating_sub((a as usize).max(start))).sum()
}

fn union(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let start = a.0.min(b.0);
    (start, (a.0 + a.1).max(b.0 + b.1) - start)
}

/// Joins each character of `line` whose bytes are all in `skipped` to the one before it, or to
/// the one after it at the line's start.
pub(crate) fn fold(line: &mut Line, skipped: &[(u32, u32)]) {
    let n = line.lengths.len();
    if skipped.is_empty() || n < 2 {
        return;
    }
    let (mut lengths, mut positions, mut widths) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
    let mut new_index = Vec::with_capacity(n);
    let mut carry: Option<(usize, (f32, f32), Vec<usize>)> = None;
    let mut at = line.range.start;
    for c in 0..n {
        let len = usize::from(line.lengths[c]);
        let place = (line.positions.get(c).copied().unwrap_or(0.0), line.widths.get(c).copied().unwrap_or(0.0));
        let all_hidden = hidden(skipped, at, at + len) == len;
        at += len;
        if all_hidden {
            if carry.is_none() && let Some(last) = lengths.last_mut().filter(|l: &&mut usize| **l + len <= 255) {
                *last += len;
                let k = lengths.len() - 1;
                (positions[k], widths[k]) = union((positions[k], widths[k]), place);
                new_index.push(k);
                continue;
            }
            let (l, p, mut olds) = carry.take().unwrap_or((0, place, Vec::new()));
            if l + len <= 255 {
                olds.push(c);
                carry = Some((l + len, union(p, place), olds));
                continue;
            }
            carry = Some((l, p, olds));
        }
        let (mut len, mut place) = (len, place);
        if let Some((l, p, olds)) = carry.take() {
            if l + len <= 255 {
                len += l;
                place = union(p, place);
                new_index.extend(olds.iter().map(|_| lengths.len()));
            } else {
                new_index.extend(olds.iter().map(|_| lengths.len()));
                lengths.push(l);
                positions.push(p.0);
                widths.push(p.1);
            }
        }
        new_index.push(lengths.len());
        lengths.push(len);
        positions.push(place.0);
        widths.push(place.1);
    }
    if let Some((l, p, olds)) = carry {
        new_index.extend(olds.iter().map(|_| lengths.len()));
        lengths.push(l);
        positions.push(p.0);
        widths.push(p.1);
    }
    let mut starts: Vec<u8> = line.word_starts.iter().filter_map(|&w| new_index.get(usize::from(w))).filter_map(|&k| u8::try_from(k).ok()).collect();
    starts.dedup();
    line.word_starts = starts;
    line.lengths = lengths.into_iter().map(|l| l as u8).collect();
    line.positions = positions;
    line.widths = widths;
}

/// `line`'s value and character lengths for a reader: `content` without the bytes in `skipped`,
/// except in a character that has nothing else.
pub(crate) fn read(line: &Line, content: &str, skipped: &[(u32, u32)]) -> (String, Vec<u8>) {
    let whole = content.get(line.range.clone()).unwrap_or_default();
    if skipped.is_empty() || hidden(skipped, line.range.start, line.range.end) == 0 {
        return (whole.to_owned(), line.lengths.clone());
    }
    let mut value = String::with_capacity(whole.len());
    let mut lengths = Vec::with_capacity(line.lengths.len());
    let mut at = line.range.start;
    for &len in &line.lengths {
        let end = at + usize::from(len);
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
        if value.len() == before {
            value.push_str(content.get(at..end).unwrap_or_default());
        }
        lengths.push((value.len() - before) as u8);
        at = end;
    }
    (value, lengths)
}
