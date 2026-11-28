use super::*;

fn run(start: f64, frames: usize, period_s: f64) -> Vec<f64> { (0..frames).map(|i| start + i as f64 * period_s).collect() }

fn field<'a>(line: &'a str, key: &str) -> &'a str {
    line.split(' ').find_map(|kv| kv.strip_prefix(key).and_then(|v| v.strip_prefix('='))).unwrap_or_else(|| panic!("{key} missing from {line}"))
}

#[test]
fn idle_time_between_glides_is_not_dropped_frames() {
    let period = 1.0 / 120.0;
    let mut times = run(0.0, 100, period);
    let second = times.len();
    times.extend(run(3.5, 50, period));
    times.extend(run(3.5 + 51.0 * period, 50, period));
    let line = scroll_line("rune", "presented", &times, &[0, second], "");
    assert_eq!(field(&line, "frames"), "200");
    assert_eq!(field(&line, "missed"), "1");
    assert_eq!(field(&line, "dropped"), "1");
    assert_eq!(field(&line, "max_ms"), "16.67");
}

#[test]
fn a_continuous_drive_counts_every_interval() {
    let period = 1.0 / 120.0;
    let mut times = run(0.0, 100, period);
    times.extend(run(times[99] + 3.0 * period, 100, period));
    let line = scroll_line("rune", "presented", &times, &[], "");
    assert_eq!(field(&line, "missed"), "1");
    assert_eq!(field(&line, "dropped"), "2");
    assert_eq!(field(&line, "max_ms"), "25.00");
}

#[test]
fn a_presentation_reported_after_the_next_glide_starts_stays_with_its_own_glide() {
    let period = 1.0 / 120.0;
    let first: Vec<(u64, f64)> = run(0.0, 100, period).into_iter().zip(0..).map(|(t, seq)| (seq, t)).collect();
    let second: Vec<(u64, f64)> = run(3.5, 100, period).into_iter().zip(200..).map(|(t, seq)| (seq, t)).collect();
    let mut delivered = first[..99].to_vec();
    delivered.extend(second[..3].iter().copied());
    delivered.push(first[99]);
    delivered.extend(second[3..].iter().copied());
    let (times, starts) = split_by_seq(&delivered, &[0, 150]);
    let line = scroll_line("rune", "presented", &times, &starts, "");
    assert_eq!(field(&line, "frames"), "200");
    assert_eq!(field(&line, "missed"), "0");
    assert_eq!(field(&line, "max_ms"), "8.33");
}
