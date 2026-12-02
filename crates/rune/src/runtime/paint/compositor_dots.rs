use super::*;
use crate::compositor_dots::DotsDraw;
use crate::runtime::paint_keep::cycle;
use crate::runtime::rect::intersect;

#[derive(Clone, Copy, Debug)]
struct Handed {
    node: usize,
    draw: Option<(DotsDraw, usize)>,
}

#[derive(Clone, Copy, Debug)]
struct Fallback {
    id: NodeId,
    at: usize,
    region: [f32; 4],
}

#[derive(Default)]
pub(crate) struct CompositorDots {
    on: bool,
    covered: Vec<NodeId>,
    handed: Vec<Handed>,
    prev: Vec<Handed>,
    fallbacks: Vec<Fallback>,
    draws: Vec<DotsDraw>,
    clock: f64,
}

impl CompositorDots {
    pub(crate) fn set_on(&mut self, on: bool) { self.on = on; }

    #[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
    pub(crate) fn draws(&self) -> &[DotsDraw] { &self.draws }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn clock(&self) -> f64 { self.clock }

    pub(in crate::runtime) fn begin(&mut self, clock: f64) {
        std::mem::swap(&mut self.handed, &mut self.prev);
        self.handed.clear();
        self.fallbacks.clear();
        self.draws.clear();
        self.clock = clock;
    }

    pub(in crate::runtime) fn keyed(&self, n: &Node) -> bool {
        self.on && cycle::dots(n).is_some() && !self.covered.contains(&n.id)
    }

    pub(in crate::runtime) fn covered(&self, id: NodeId) -> bool { self.covered.contains(&id) }

    pub(in crate::runtime) fn hand(&mut self, i: usize, draw: Option<DotsDraw>, at: usize) {
        self.handed.push(Handed { node: i, draw: draw.map(|d| (d, at)) });
    }

    pub(in crate::runtime) fn fall_back(&mut self, id: NodeId, at: usize, rect: [f32; 4], clip: [f32; 4]) {
        let region = intersect(clip, [rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]]);
        self.fallbacks.push(Fallback { id, at, region });
    }

    pub(in crate::runtime) fn holds_in(&self, o: usize, len: usize) -> bool {
        self.prev.iter().any(|h| (o..o + len).contains(&h.node))
    }

    pub(in crate::runtime) fn carry(&mut self, o: usize, len: usize, i: usize, from: usize, to: usize) {
        for h in self.prev.iter().filter(|h| (o..o + len).contains(&h.node)) {
            let draw = h.draw.map(|(d, at)| (d, at - from + to));
            self.handed.push(Handed { node: h.node - o + i, draw });
        }
    }

    pub(in crate::runtime) fn handed_seen(&self, seen: &[bool]) -> usize {
        self.handed.iter().filter(|h| seen.get(h.node).copied().unwrap_or(false)).count()
    }

    pub(in crate::runtime) fn handed_node(&self, i: usize) -> bool { self.handed.iter().any(|h| h.node == i) }

    pub(in crate::runtime) fn settle(&mut self, instances: &[Instance], alive: impl Fn(NodeId) -> bool, uncover: bool) -> Settled {
        let mut out = Settled::default();
        self.covered.retain(|id| alive(*id));
        for h in &self.handed {
            let Some((draw, at)) = h.draw else { continue };
            if covers(instances, at, region(&draw)) {
                self.covered.push(draw.id);
                out.covered = true;
            } else {
                self.draws.push(draw);
            }
        }
        if !uncover { return out; }
        for f in &self.fallbacks {
            if !covers(instances, f.at, f.region) && let Some(k) = self.covered.iter().position(|id| *id == f.id) {
                self.covered.swap_remove(k);
                out.uncovered = true;
            }
        }
        out
    }
}

#[derive(Clone, Copy, Default)]
pub(in crate::runtime) struct Settled {
    pub(in crate::runtime) covered: bool,
    pub(in crate::runtime) uncovered: bool,
}

fn region(draw: &DotsDraw) -> [f32; 4] {
    let c = draw.clip;
    [c[0], c[1], c[0] + c[2], c[1] + c[3]]
}

fn covers(instances: &[Instance], at: usize, region: [f32; 4]) -> bool {
    instances.get(at..).unwrap_or(&[]).iter().any(|q| {
        let r = intersect(q.clip, [q.rect[0], q.rect[1], q.rect[0] + q.rect[2], q.rect[1] + q.rect[3]]);
        let o = intersect(r, region);
        o[2] > o[0] && o[3] > o[1]
    })
}

impl RuntimeCore {
    pub(in crate::runtime) fn dots_handed_off(&self, i: usize) -> bool {
        let n = &self.tree.nodes[i];
        self.paint.dots_keyed(n) && !self.reduced_motion && self.time_scale > 0.0
            && self.motion.loop_active(n.id, self.scene.store().node_time(n.id))
    }

    pub(super) fn dots_hand_off(&self, i: usize, rect: [f32; 4], clip: [f32; 4], (fill, opacity): (Color, f32), shows: bool, flat: bool) -> Option<Option<DotsDraw>> {
        if !flat || !self.dots_handed_off(i) { return None; }
        let n = &self.tree.nodes[i];
        let dots = cycle::dots(n)?;
        let s = self.env.scale;
        let window = [0.0, 0.0, self.viewport.0 * s, self.viewport.1 * s];
        let c = intersect(intersect(clip, window), [rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]]);
        let visible = shows && rect[2] > 0.0 && rect[3] > 0.0 && fill.a * opacity > 0.0005 && c[2] > c[0] && c[3] > c[1];
        Some(visible.then_some(DotsDraw { id: n.id, dots, rect, clip: [c[0], c[1], c[2] - c[0], c[3] - c[1]], color: fill, opacity }))
    }

    pub(in crate::runtime) fn settle_compositor_dots(&mut self) -> bool {
        let mut settled = self.settle_dots(true);
        let mut animating = settled.covered || settled.uncovered;
        while settled.covered {
            animating |= self.build();
            settled = self.settle_dots(false);
        }
        animating
    }

    fn settle_dots(&mut self, uncover: bool) -> Settled {
        let index = &self.tree.node_index;
        self.paint.dots.settle(&self.instances, |id| index.contains_key(&id), uncover)
    }
}

#[cfg(test)]
#[path = "compositor_dots_tests.rs"]
mod tests;
