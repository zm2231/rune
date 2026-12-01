use super::*;
use crate::runtime::turn::Turn;

pub(super) fn shows(turn: Option<&Turn>, (inherited, in_cache): ([f32; 4], bool), clip: [f32; 4], screen_r: [f32; 4], r: [f32; 4], vp: [f32; 4], m: f32) -> bool {
    match turn {
        None => {
            let vis_clip = if in_cache { intersect(inherited, clip) } else { clip };
            // Under a clip with no area nothing draws, however near its edge.
            vis_clip[2] > vis_clip[0] && vis_clip[3] > vis_clip[1]
                && screen_r[2] >= vis_clip[0].max(vp[0]) - m
                && screen_r[0] <= vis_clip[2].min(vp[2]) + m
                && screen_r[3] >= vis_clip[1].max(vp[1]) - m
                && screen_r[1] <= vis_clip[3].min(vp[3]) + m
        }
        Some(t) => {
            let lc = intersect(inherited, clip);
            let oc = t.outer_clip;
            r[2] >= lc[0] - m && r[0] <= lc[2] + m && r[3] >= lc[1] - m && r[1] <= lc[3] + m
                && screen_r[2] >= oc[0].max(vp[0]) - m
                && screen_r[0] <= oc[2].min(vp[2]) + m
                && screen_r[3] >= oc[1].max(vp[1]) - m
                && screen_r[1] <= oc[3].min(vp[3]) + m
        }
    }
}

// A loop at its brightest under one 8-bit step can't be seen: let it sleep.
pub(super) fn loop_shows(turn: Option<&Turn>, inherited: [f32; 4], clip: [f32; 4], home: [f32; 4], vp: [f32; 4], filter_margin: f32) -> bool {
    match turn {
        None => home[2] > clip[0].max(vp[0] - filter_margin) && home[0] < clip[2].min(vp[2] + filter_margin)
            && home[3] > clip[1].max(vp[1] - filter_margin) && home[1] < clip[3].min(vp[3] + filter_margin),
        Some(t) => {
            let lc = intersect(inherited, clip);
            let sh = t.bbox(home);
            let oc = t.outer_clip;
            home[2] > lc[0] - filter_margin && home[0] < lc[2] + filter_margin
                && home[3] > lc[1] - filter_margin && home[1] < lc[3] + filter_margin
                && sh[2] > oc[0].max(vp[0] - filter_margin) && sh[0] < oc[2].min(vp[2] + filter_margin)
                && sh[3] > oc[1].max(vp[1] - filter_margin) && sh[1] < oc[3].min(vp[3] + filter_margin)
        }
    }
}

impl RuntimeCore {
    // A slide may sweep wholly outside its clip; judge visibility at its resting place.
    pub(super) fn loop_home(&self, n: &Node, r: [f32; 4], s: f32) -> [f32; 4] {
        match n.looping.as_ref().map(|l| l.kind) {
            Some(rune_motion::LoopKind::Slide { .. } | rune_motion::LoopKind::SlideEased { .. }) => {
                let o = self.scene.get(n.id, prop::OFFSET).unwrap_or(rune_motion::Vec2::ZERO);
                [r[0] - o.x * s, r[1] - o.y * s, r[2] - o.x * s, r[3] - o.y * s]
            }
            _ => r,
        }
    }
}
