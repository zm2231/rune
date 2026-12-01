//! What paint keep asks of each node: its own key, what its fields say, and what the runtime
//! holds for it besides them.

use super::*;

/// Still image placed by the current node's `El::pixels`, consumed by `keep_painted`.
#[derive(Clone, Copy, Default)]
pub(in crate::runtime::paint) enum NodeImage {
    #[default]
    None,
    Held(crate::pixels::Held),
    Unkeepable,
}

/// Single-entry memo key for `inh_keys` across sibling rows sharing `pinh.cold` and non-scroll `Inh` fields.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) struct InhBaseKey {
    cold: u32,
    opacity: u32,
    paint_opacity: u32,
    hit_opacity: u32,
    scale: u32,
    group: u32,
    clip: [u32; 4],
    paint_clip: [u32; 4],
    mark: u32,
    turn: u32,
    scale_motion: u8,
    flags: u8,
}

impl InhBaseKey {
    #[inline(always)]
    fn of(p: &Inh, cold: u32) -> Self {
        Self {
            cold,
            opacity: p.opacity.to_bits(),
            paint_opacity: p.paint_opacity.to_bits(),
            hit_opacity: p.hit_opacity.to_bits(),
            scale: p.scale.to_bits(),
            group: p.group.to_bits(),
            clip: p.clip.map(f32::to_bits),
            paint_clip: p.paint_clip.map(f32::to_bits),
            mark: p.mark,
            turn: p.turn,
            scale_motion: p.scale_motion as u8,
            flags: p.flags,
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[inline]
pub(super) fn cached_inh_keys(
    cache: &mut Option<(InhBaseKey, u64)>,
    inh_cold: &[InhCold],
    nodes: &[Node],
    has_sticky: bool,
    sticky_frame: &[[f32; 8]],
    i: usize,
    p: &Inh,
    pcold_buf: Option<&InhCold>,
) -> (u64, u64) {
    let (pcold, from_table, is_default) = match pcold_buf {
        Some(c) => (c, false, *c == InhCold::DEFAULT),
        None => match p.cold.checked_sub(1).and_then(|k| inh_cold.get(k as usize)) {
            Some(c) => (c, true, false),
            None => (&InhCold::DEFAULT, true, true),
        },
    };
    let raw_base = if from_table {
        let key = InhBaseKey::of(p, if is_default { 0 } else { p.cold });
        match *cache {
            Some((k, base)) if k == key => base,
            _ => {
                let (_, base) = inh_keys(p, pcold, is_default);
                *cache = Some((key, base));
                base
            }
        }
    } else {
        inh_keys(p, pcold, is_default).1
    };
    let inh_base = if has_sticky {
        let band = nodes[i].parent.map_or(
            [f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY],
            |pr| {
                let sf = sticky_frame[pr];
                [sf[0], sf[1], sf[4], sf[5]]
            },
        );
        let mut h = rune_motion::Fx::default();
        h.write_u64(raw_base);
        bits(&mut h, &band);
        h.finish()
    } else {
        raw_base
    };
    let full = shift::inh_key_from_base(inh_base, [p.dx, p.dy, p.rigid[0], p.rigid[1]], pcold.group_rect);
    #[cfg(test)]
    debug_assert_eq!((full, inh_base), inh_keys_for(nodes, has_sticky, sticky_frame, i, p, pcold, is_default));
    (full, inh_base)
}

/// Frame-wide flags hoisted once before `keep_begin`'s `0..n` walk so per-node checks avoid
/// touching empty maps, inactive modal scopes or cold `Node` fields.
pub(super) struct ScanCtx {
    has_dissolve: bool,
    has_modal: bool,
    has_reveals: bool,
    has_loops: bool,
    has_static_scales: bool,
    has_keeps: bool,
    has_exits: bool,
    collapsed_caret: Option<usize>,
}

impl ScanCtx {
    #[inline]
    pub(super) fn new(rt: &RuntimeCore) -> Self {
        let collapsed_caret = rt
            .edit
            .selectable
            .phase
            .selection()
            .filter(|sel| sel.far.is_none() && sel.anchor == sel.focus)
            .and_then(|_| rt.caret_browse_focus_in(&rt.tree.nodes))
            .map(|(fi, _, _)| fi);
        Self {
            has_dissolve: rt.tree.has_dissolve,
            has_modal: rt.active_modal().is_some(),
            has_reveals: !rt.motion.reveals_is_empty(),
            has_loops: !rt.motion.loops_is_empty(),
            has_static_scales: !rt.paint.static_scales.is_empty(),
            has_keeps: rt.scroll.requests.has_keeps(),
            has_exits: !rt.scene.exiting().is_empty(),
            collapsed_caret,
        }
    }
}

/// Fills `k.fits` (`static_ok` per node), reusing the whole slice across non-committing frames
/// when neither `nodes_gen` nor `EPOCH` moved.
pub(super) fn fill_fits(rt: &mut RuntimeCore) {
    let n = rt.tree.nodes.len();
    let stamp = (rt.tree.nodes_gen(), current_epoch(), n);
    let k = &mut rt.paint.keep;
    if k.fits_stamp == Some(stamp) && k.fits.len() == n {
        return;
    }
    k.fits.clear();
    k.fits.reserve(n);
    for i in 0..n {
        let o = k.old[i];
        let fits = match k.prev.get(o as usize).filter(|r| o != NONE && r.epoch == rt.tree.nodes[i].epoch) {
            Some(r) => r.fits,
            None => static_ok(&rt.tree.nodes[i]),
        };
        k.fits.push(fits);
    }
    k.fits_stamp = Some(stamp);
}

#[inline]
fn own_key_with(rt: &RuntimeCore, has_dissolve: bool, has_modal: bool, i: usize) -> u64 {
    let mut h = rune_motion::Fx::default();
    bits(&mut h, &[rt.paint.row_dy[i], rt.paint.row_h[i], rt.paint.row_mask[i]]);
    let dissolve = has_dissolve && rt.paint.dissolve_scratch.get(i).copied().unwrap_or(false);
    let additive_parent = has_dissolve
        && rt.tree.nodes[i]
            .parent
            .is_some_and(|p| rt.paint.dissolve_scratch.get(p).copied().unwrap_or(false));
    let modal = !has_modal || rt.modal_member(i);
    h.write_u8((dissolve as u8) | ((modal as u8) << 1) | ((additive_parent as u8) << 2));
    h.write_u8(rt.paint.dots_keyed(&rt.tree.nodes[i]) as u8);
    h.finish()
}

#[inline]
pub(super) fn own_and_dynamic(rt: &RuntimeCore, ctx: &ScanCtx, i: usize) -> (u64, bool) {
    let own = own_key_with(rt, ctx.has_dissolve, ctx.has_modal, i);
    let k = &rt.paint.keep;
    let fit = k.fits[i] && dynamic_ok_with(rt, ctx, i, &k.ranged);
    (own, fit)
}

#[inline]
fn dynamic_ok_with(rt: &RuntimeCore, ctx: &ScanCtx, i: usize, ranged: &[bool]) -> bool {
    if ranged[i] || rt.paint.row_mask[i] >= 0.0 || ctx.collapsed_caret == Some(i) {
        return false;
    }
    if ctx.has_reveals || ctx.has_loops || ctx.has_static_scales {
        let id = rt.tree.nodes[i].id;
        if (ctx.has_reveals && rt.motion.reveal_fading(id))
            || (ctx.has_loops && rt.motion.has_loop(id) && super::cycle::dots(&rt.tree.nodes[i]).is_none())
            || (ctx.has_static_scales && rt.paint.static_scales.contains_key(&id))
        {
            return false;
        }
    }
    if rt.paint.dots.covered(rt.tree.nodes[i].id) {
        return false;
    }
    if ctx.has_keeps && rt.scroll.hold_of(&rt.tree.nodes[i].path).is_some() {
        return false;
    }
    if ctx.has_exits && rt.subtree_exiting(i) {
        return false;
    }
    true
}

/// Node `i`'s own key and whether it may be copied, as `keep_begin` found them while copying is
/// on (nothing between it and the node's open changes what they read), else asked now.
pub(super) fn own_and_keep(rt: &RuntimeCore, i: usize) -> (u64, bool) {
    let k = &rt.paint.keep;
    if !k.on {
        return (own_key(rt, i), k.fits[i] && dynamic_ok(rt, i, &k.ranged));
    }
    let found = (k.own_at[i], k.keep_at[i]);
    #[cfg(test)]
    assert_eq!(found, (own_key(rt, i), k.fits[i] && dynamic_ok(rt, i, &k.ranged)), "paint keep: node {i} changed between keep_begin and its open");
    found
}

/// A layer opened by node `owner` at instance `start` folded into its one primitive and took its
/// marker out: what its subtree recorded after the marker moves down one. Only nodes recorded
/// after `owner` this paint can have, all below `hi`.
///
/// Any descendant whose recorded range contains that folded primitive now points at an instance
/// mutated by `owner`'s clip, fade or opacity, so it cannot be copied independently of `owner`
/// on a later paint (including scroll-shifted reuse when `owner` itself cannot shift).
pub(super) fn unmark_after(k: &mut PaintKeep, owner: usize, start: usize) {
    let hi = k.hi.max(owner + 1);
    for rec in &mut k.recs[owner + 1..hi] {
        for v in rec.inst.iter_mut() {
            if *v as usize > start { *v -= 1; }
        }
        if rec.inst[0] as usize <= start && start < rec.inst[1] as usize {
            rec.keep = false;
        }
    }
    #[cfg(test)]
    { k.unmarked += 1; }
    #[cfg(test)]
    assert!(k.recs[hi..].iter().all(|r| r.inst.iter().all(|&v| v as usize <= start)), "paint keep: a record past {hi} follows layer {owner}'s marker");
}

/// The per-node rows, dissolve flags and modal membership paint reads besides the node.
pub(super) fn own_key(rt: &RuntimeCore, i: usize) -> u64 {
    own_key_with(rt, rt.tree.has_dissolve, rt.active_modal().is_some(), i)
}

/// What a node's own fields say: paint reads nothing for it that changes without a new epoch
/// or a scene value.
pub(super) fn static_ok(n: &Node) -> bool {
    static_unfit(n).is_none()
}

pub(super) fn static_unfit(n: &Node) -> Option<&'static str> {
    let why = if n.input.is_some() { "input" }
        else if n.ime_cursor { "ime cursor" }
        else if !n.live.is_empty() { "live value" }
        else if n.vis.surface.is_some() { "surface" }
        else if n.vis_flags.cache() { "cache" }
        else if n.vis_flags.raise() { "raise" }
        else if n.static_scale != 1.0 { "scale" }
        else if n.scale_track { "tracked scale" }
        else if n.vis.mark != 0 { "mark" }
        else if let Some(c) = n.cold.get() && let Some(why) = cold_unfit(c, n) { why }
        else if let Some(vc) = n.vis.cold.get() && let Some(why) = vis_cold_unfit(vc) { why }
        else if let Some(t) = n.text.as_ref() && let Some(why) = text_cold_unfit(t) { why }
        else { return None };
    Some(why)
}

fn cold_unfit(c: &NodeCold, n: &Node) -> Option<&'static str> {
    Some(if c.scroll.is_some() { "scroll" }
        else if c.looping.is_some() && super::cycle::dots(n).is_none() { "looping" }
        else if c.material.is_some() { "material" }
        else if c.sticky.is_some() { "sticky" }
        else if c.matched.is_some() { "matched" }
        else if c.help_open { "help" }
        else { return None })
}

fn vis_cold_unfit(vc: &crate::el::VisualCold) -> Option<&'static str> {
    Some(if vc.backdrop_blur > 0.0 { "backdrop blur" }
        else if vc.effect.is_some() { "effect" }
        else if vc.shader.is_some() { "shader" }
        else if vc.web_image.is_some() { "web image" }
        else { return None })
}

fn text_cold_unfit(t: &crate::el::TextSpec) -> Option<&'static str> {
    let tc = t.cold.get()?;
    Some(if !tc.links.is_empty() { "text links" }
        else if tc.advance_in.is_some() { "text advance" }
        else if tc.pills.iter().any(crate::text::PillChip::has_image) { "pill image" }
        else { return None })
}

/// What the runtime holds for a node besides it: selection and marks (`ranged`, per node),
/// reveals, loops, scales settling, sticky holds, exiting subtrees and folds.
pub(super) fn dynamic_ok(rt: &RuntimeCore, i: usize, ranged: &[bool]) -> bool {
    dynamic_unfit(rt, i, ranged).is_none()
}

pub(super) fn dynamic_unfit(rt: &RuntimeCore, i: usize, ranged: &[bool]) -> Option<&'static str> {
    let id = rt.tree.nodes[i].id;
    let why = if ranged[i] { "selection or marks" }
        else if rt.paint.row_mask[i] >= 0.0 { "row mask" }
        else if rt.caret_browse_collapsed_on(i).is_some() { "caret" }
        else if rt.motion.reveal_fading(id) { "reveal" }
        else if !rt.motion.loops_is_empty() && rt.motion.has_loop(id) && super::cycle::dots(&rt.tree.nodes[i]).is_none() { "loop" }
        else if rt.paint.dots.covered(id) { "covered spinner" }
        else if !rt.paint.static_scales.is_empty() && rt.paint.static_scales.contains_key(&id) { "settling scale" }
        else if rt.scroll.requests.has_keeps() && rt.scroll.hold_of(&rt.tree.nodes[i].path).is_some() { "sticky hold" }
        else if !rt.scene.exiting().is_empty() && rt.subtree_exiting(i) { "exiting" }
        else { return None };
    Some(why)
}

#[cfg(test)]
#[path = "keep_scan_tests.rs"]
mod tests;
