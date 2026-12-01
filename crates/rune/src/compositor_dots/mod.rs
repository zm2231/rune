#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(test)]
mod tests;

use crate::Color;
#[cfg(any(test, target_os = "macos"))]
use rune_motion::Cycle;
use rune_motion::{CycleDot, NodeId};

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame<'a> {
    pub(crate) draws: &'a [DotsDraw],
    pub(crate) clock: f64,
    pub(crate) ambient: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub(crate) struct DotsDraw {
    pub(crate) id: NodeId,
    pub(crate) dots: &'static [CycleDot],
    pub(crate) rect: [f32; 4],
    pub(crate) clip: [f32; 4],
    pub(crate) color: Color,
    pub(crate) opacity: f32,
}

#[cfg(any(test, target_os = "macos"))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    pub(crate) clip: [f64; 4],
    pub(crate) body: [f64; 4],
}

#[cfg(any(test, target_os = "macos"))]
impl Placement {
    pub(crate) fn of(draw: &DotsDraw, scale: f32) -> Self {
        let s = f64::from(scale.max(1e-3));
        let pt = |r: [f32; 4]| r.map(|v| f64::from(v) / s);
        let (rect, clip) = (pt(draw.rect), pt(draw.clip));
        Placement { clip, body: [rect[0] - clip[0], rect[1] - clip[1], rect[2], rect[3]] }
    }

    pub(crate) fn dot(&self, dot: &CycleDot) -> ([f64; 4], f64) {
        let [_, _, w, h] = self.body;
        let [fx, fy, fw, fh] = dot.rect.map(f64::from);
        let frame = [fx * w, fy * h, fw * w, fh * h];
        (frame, f64::from(dot.radius) * frame[2].min(frame[3]))
    }
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn keyframes(cycle: &Cycle) -> (Vec<f64>, Vec<f64>) {
    let mut times = Vec::with_capacity(cycle.stops.len() + 2);
    let mut values = Vec::with_capacity(cycle.stops.len() + 2);
    let mut push = |at: f64, v: f32| {
        times.push(at.clamp(times.last().copied().unwrap_or(0.0), 1.0));
        values.push(f64::from(v));
    };
    let Some((&first, &last)) = cycle.stops.first().zip(cycle.stops.last()) else { return (vec![0.0, 1.0], vec![1.0, 1.0]) };
    if first.0 > 0.0 { push(0.0, first.1); }
    for &(at, v) in cycle.stops { push(f64::from(at), v); }
    if last.0 < 1.0 { push(1.0, last.1); }
    (times, values)
}

#[cfg(target_os = "macos")]
pub(crate) fn still(cycle: &Cycle) -> Option<f32> {
    match cycle.stops {
        [] => Some(1.0),
        [(_, v)] => Some(*v),
        stops if stops.iter().all(|s| s.1 == stops[0].1) => Some(stops[0].1),
        _ => None,
    }
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn begin_time(epoch: f64, cycle: &Cycle) -> f64 {
    epoch + (f64::from(cycle.phase).rem_euclid(1.0) - 1.0) * f64::from(cycle.period)
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn frame_rate(dots: &[CycleDot], ambient: Option<f32>) -> f32 {
    let own = dots.iter().map(|d| d.cycle.fps).fold(0.0f32, f32::max);
    match (own > 0.0, ambient.filter(|a| *a > 0.0)) {
        (true, Some(a)) => own.min(a),
        (true, None) => own,
        (false, a) => a.unwrap_or(0.0),
    }
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) trait SpinnerLayers: Sized {
    type Root: ?Sized;
    fn make(root: &Self::Root, dots: &'static [CycleDot], epoch: f64, fps: f32) -> Option<Self>;
    fn place(&self, dots: &'static [CycleDot], at: &Placement);
    fn paint(&self, color: Color, opacity: f32);
    fn remove(&self);
}

#[cfg(any(test, target_os = "macos"))]
struct Entry<L> {
    id: NodeId,
    dots: &'static [CycleDot],
    fps: f32,
    layers: L,
    placed: Placement,
    painted: (Color, f32),
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) struct Spinners<L> {
    entries: Vec<Entry<L>>,
    epoch: Option<f64>,
}

#[cfg(any(test, target_os = "macos"))]
impl<L> Default for Spinners<L> {
    fn default() -> Self { Spinners { entries: Vec::new(), epoch: None } }
}

#[cfg(any(test, target_os = "macos"))]
impl<L: SpinnerLayers> Spinners<L> {
    pub(crate) fn idle(&self) -> bool { self.entries.is_empty() }

    pub(crate) fn sync(&mut self, root: &L::Root, draws: &[DotsDraw], scale: f32, epoch: impl FnOnce() -> f64, ambient: Option<f32>) {
        self.entries.retain(|e| {
            let keep = draws.iter().any(|d| d.id == e.id && std::ptr::eq(d.dots, e.dots) && frame_rate(d.dots, ambient) == e.fps);
            if !keep { e.layers.remove(); }
            keep
        });
        if self.entries.is_empty() { self.epoch = None; }
        let mut epoch = Some(epoch);
        for draw in draws {
            let at = Placement::of(draw, scale);
            let painted = (draw.color, draw.opacity);
            if let Some(e) = self.entries.iter_mut().find(|e| e.id == draw.id) {
                if e.placed != at { e.layers.place(e.dots, &at); e.placed = at; }
                if e.painted != painted { e.layers.paint(draw.color, draw.opacity); e.painted = painted; }
                continue;
            }
            let base = match self.epoch {
                Some(b) => b,
                None => { let b = epoch.take().map_or(0.0, |f| f()); self.epoch = Some(b); b }
            };
            let fps = frame_rate(draw.dots, ambient);
            let Some(layers) = L::make(root, draw.dots, base, fps) else { continue };
            layers.place(draw.dots, &at);
            layers.paint(draw.color, draw.opacity);
            self.entries.push(Entry { id: draw.id, dots: draw.dots, fps, layers, placed: at, painted });
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn clear(&mut self) {
        for e in self.entries.drain(..) { e.layers.remove(); }
        self.epoch = None;
    }
}
