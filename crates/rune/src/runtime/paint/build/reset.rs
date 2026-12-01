use super::*;

impl RuntimeCore {
    pub(super) fn reset_paint_frame(&mut self, n_nodes: usize) {
        self.marks.clear();
        self.paint.icon_aprons.clear();
        self.surfaces.clear();
        self.paint.clear_materials();
        self.hit.hits.clear();
        self.hit.wheel_hits.clear();
        self.clear_help_hits();
        self.clear_drop_hits();
        self.motion.reset_loops_active();
        self.paint.scale_frame = None;
        self.paint.videos_active = false;
        self.paint.animated_icons = false;
        self.paint.animated_icons_shown = false;
        self.paint.node_animated_icon = false;
        self.paint.icon_anim_wake = None;
        self.motion.clear_loop_wake();
        self.hit.overlay_hits.clear();
        self.paint.inh_scratch.clear();
        self.paint.inh_cold.clear();
        self.paint.turn_scratch.clear();
        self.paint.unturned_drawn.clear();
        self.paint.inh_scratch.resize(n_nodes, Inh::default());
        self.paint.drawn.clear();
        self.paint.drawn.resize(n_nodes, [0.0; 4]);
        self.paint.drawn_scale.clear();
        self.paint.drawn_scale.resize(n_nodes, 1.0);
        self.paint.seen.clear();
        self.paint.seen.resize(n_nodes, false);
        self.scroll.stuck.clear();
        self.scroll.sticky_bands.clear();
        self.scroll.sticky_frame.clear();
        if self.tree.has_sticky {
            self.scroll.stuck.resize(n_nodes, 0.0);
            self.scroll.sticky_frame.resize(n_nodes, sticky::UNBOUNDED);
        }
    }
}
