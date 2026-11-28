use std::sync::atomic::{AtomicU32, Ordering};

static MAX_FPS: AtomicU32 = AtomicU32::new(120);

#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub fn set_max_fps(fps: u32) { MAX_FPS.store(fps.max(1), Ordering::Relaxed); }

fn period_ms() -> f64 { 1000.0 / f64::from(MAX_FPS.load(Ordering::Relaxed)) }

pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() { return f64::NAN; }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

pub fn sorted(values: &[f64]) -> Vec<f64> {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    v
}

pub fn intervals_ms(times_s: &[f64]) -> Vec<f64> {
    times_s.windows(2).map(|w| (w[1] - w[0]) * 1000.0).collect()
}

fn intervals_within_ms(times_s: &[f64], starts: &[usize]) -> Vec<f64> {
    intervals_ms(times_s).into_iter().enumerate().filter(|(i, _)| !starts.contains(&(i + 1))).map(|(_, g)| g).collect()
}

pub fn split_by_seq(frames: &[(u64, f64)], first_seqs: &[u64]) -> (Vec<f64>, Vec<usize>) {
    let mut frames = frames.to_vec();
    frames.sort_by_key(|&(seq, _)| seq);
    let starts = first_seqs.iter().map(|&first| frames.partition_point(|&(seq, _)| seq < first)).collect();
    (frames.into_iter().map(|(_, t)| t).collect(), starts)
}

pub fn scroll_line(mode: &str, source: &str, times_s: &[f64], starts: &[usize], extra: &str) -> String {
    let period = period_ms();
    let late = |g: &&f64| **g > period * 1.5;
    let gaps = intervals_within_ms(times_s, starts);
    let missed = gaps.iter().filter(late).count();
    let dropped: u64 = gaps.iter().filter(late).map(|g| ((g / period).round() as u64).saturating_sub(1).max(1)).sum();
    let s = sorted(&gaps);
    format!(
        "PERF scroll mode={mode} source={source} frames={} missed={missed} dropped={dropped} p50_ms={:.2} p99_ms={:.2} max_ms={:.2} period_ms={period:.2}{extra}",
        times_s.len(), percentile(&s, 50.0), percentile(&s, 99.0), s.last().copied().unwrap_or(f64::NAN),
    )
}

pub fn spread(name: &str, values: &[f64]) -> String {
    let s = sorted(values);
    format!(" {name}_p50={:.2} {name}_p99={:.2} {name}_max={:.2}", percentile(&s, 50.0), percentile(&s, 99.0), s.last().copied().unwrap_or(f64::NAN))
}

pub fn say(line: impl AsRef<str>) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", line.as_ref()).and_then(|()| out.flush()).ok();
}

#[cfg(test)]
#[path = "stats_tests.rs"]
mod tests;
