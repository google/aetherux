// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! SMIL `<animate>` / `<animateTransform>` evaluation and `SvgElementView` -> `AE2D` compiler.

use super::*;

// -----------------------------------------------------------------------------
// SMIL `<animate>` / `<animateTransform>` Evaluation & SvgElement -> AE2D Compiler
// -----------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) enum SvgDefEntry<'a> {
    LinearGradient(SvgElementView<'a>),
    RadialGradient(SvgElementView<'a>),
    ClipPath(SvgElementView<'a>),
}

pub(crate) fn expr_uses_frame_time(expr: crate::ProtoExprView<'_>) -> bool {
    use crate::ExprKindOneof;
    match expr.expr_kind() {
        ExprKindOneof::IdentExpr(id) => {
            let name = id.name().to_str().unwrap_or_default();
            name == "t" || name == "dt"
        }
        ExprKindOneof::CallExpr(call) => {
            if call.has_target() && expr_uses_frame_time(call.target()) {
                return true;
            }
            call.args().iter().any(expr_uses_frame_time)
        }
        ExprKindOneof::SelectExpr(sel) => sel.has_operand() && expr_uses_frame_time(sel.operand()),
        ExprKindOneof::ListExpr(list) => list.elements().iter().any(expr_uses_frame_time),
        _ => false,
    }
}

/// Checks whether an `SvgElementView` subtree contains any `<animate>`,
/// `<animateTransform>`, root `animate = true` hint, root playback/scrubbing
/// controls, or CEL expressions referencing transient frame time (`t` or `dt`).
pub fn svg_subtree_is_animated(el: SvgElementView<'_>) -> bool {
    if el.animate()
        || el.has_progress()
        || el.has_playback_speed()
        || el.has_progress_start()
        || el.has_progress_end()
        || el.has_playback_state()
    {
        return true;
    }
    let ty = el.r#type();
    if ty == SvgElementType::Animate || ty == SvgElementType::AnimateTransform {
        return true;
    }
    let exprs = [
        (el.has_x(), el.x()),
        (el.has_y(), el.y()),
        (el.has_width(), el.width()),
        (el.has_height(), el.height()),
        (el.has_rx(), el.rx()),
        (el.has_ry(), el.ry()),
        (el.has_cx(), el.cx()),
        (el.has_cy(), el.cy()),
        (el.has_r(), el.r()),
        (el.has_x1(), el.x1()),
        (el.has_y1(), el.y1()),
        (el.has_x2(), el.x2()),
        (el.has_y2(), el.y2()),
        (el.has_d(), el.d()),
        (el.has_fill(), el.fill()),
        (el.has_stroke(), el.stroke()),
        (el.has_stroke_width(), el.stroke_width()),
        (el.has_points(), el.points()),
        (el.has_opacity(), el.opacity()),
        (el.has_fill_opacity(), el.fill_opacity()),
        (el.has_stroke_opacity(), el.stroke_opacity()),
        (el.has_transform(), el.transform()),
        (el.has_text_content(), el.text_content()),
        (el.has_stroke_dashoffset(), el.stroke_dashoffset()),
        (el.has_stroke_dasharray(), el.stroke_dasharray()),
    ];
    for (present, expr) in exprs {
        if present && expr_uses_frame_time(expr) {
            return true;
        }
    }
    for child in el.children() {
        if svg_subtree_is_animated(child) {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SvgPlaybackState {
    Playing,
    Paused,
    Stopped,
}

pub(crate) fn eval_opt_svg_num(
    has_expr: bool,
    expr: ProtoExprView<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
) -> Option<f32> {
    if !has_expr {
        return None;
    }
    match eval_expr_with_frame(Some(expr), state, frame) {
        EvaluatedValue::Number(d) if d.is_finite() => Some(d as f32),
        EvaluatedValue::String(s) => s
            .trim()
            .trim_end_matches("px")
            .trim_end_matches('%')
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite()),
        _ => None,
    }
}

/// Parses a playback state value: `"playing"` / `1` / `true`, `"paused"` /
/// `2` / `false`, `"stopped"` / `3`, or `0` / `"unknown"` (stopped, as
/// `PLAYBACK_STATE_UNKNOWN`). The enum spellings (`PLAYBACK_STATE_PAUSED`, ...)
/// are accepted too, since bound model enums may reach state by name.
pub(crate) fn parse_svg_playback_state(value: &EvaluatedValue) -> SvgPlaybackState {
    match value {
        EvaluatedValue::Boolean(false) => SvgPlaybackState::Paused,
        EvaluatedValue::Boolean(true) => SvgPlaybackState::Playing,
        EvaluatedValue::Number(n) => match n.round() as i64 {
            0 | 3 => SvgPlaybackState::Stopped,
            2 => SvgPlaybackState::Paused,
            _ => SvgPlaybackState::Playing,
        },
        EvaluatedValue::String(s) => {
            let lower = s.trim().to_ascii_lowercase();
            match lower.strip_prefix("playback_state_").unwrap_or(&lower) {
                "paused" | "pause" | "false" | "2" => SvgPlaybackState::Paused,
                "stopped" | "stop" | "unknown" | "0" | "3" => SvgPlaybackState::Stopped,
                _ => SvgPlaybackState::Playing,
            }
        }
        _ => SvgPlaybackState::Playing,
    }
}

pub(crate) fn eval_svg_playback_state(
    has_expr: bool,
    expr: ProtoExprView<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
) -> SvgPlaybackState {
    if !has_expr {
        return SvgPlaybackState::Playing;
    }
    parse_svg_playback_state(&eval_expr_with_frame(Some(expr), state, frame))
}

/// Returns whether a root `<svg>` element should actively tick on the wall
/// clock (`true`) or is currently scrubbed / paused / stopped (`false`).
/// Clients freeze their playback clock while this is `false` (§16).
pub fn svg_root_is_actively_playing(root: SvgElementView<'_>, state: &Arc<StateStore>) -> bool {
    if eval_opt_svg_num(root.has_progress(), root.progress(), state, None).is_some() {
        return false;
    }
    if eval_svg_playback_state(root.has_playback_state(), root.playback_state(), state, None)
        != SvgPlaybackState::Playing
    {
        return false;
    }
    let speed = eval_svg_num(root.has_playback_speed(), root.playback_speed(), state, None, 1.0);
    speed != 0.0
}

/// Decodes `(completed, playing, progress)` from the 12-byte `AE2D` header.
pub fn decode_ae2d_animation_status(bytes: &[u8]) -> Option<(bool, bool, f32)> {
    // Every chunk of an `AE2S` scene carries the same status.
    let bytes = *split_ae2d_scene(bytes).first()?;
    if bytes.len() < AE2D_HEADER_BYTES || bytes[0..4] != AE2D_MAGIC {
        return None;
    }
    let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
    let completed = (flags & AE2D_FLAG_ANIMATION_COMPLETED) != 0;
    let playing = (flags & AE2D_FLAG_ANIMATION_PLAYING) != 0;
    let progress = (((flags >> 8) & 0xFF) as f32 / 200.0).clamp(0.0, 1.0);
    Some((completed, playing, progress))
}

/// Decodes the loop counter (bits 4..7) from the 12-byte `AE2D` header.
pub fn decode_ae2d_loop_count(bytes: &[u8]) -> Option<u8> {
    let bytes = *split_ae2d_scene(bytes).first()?;
    if bytes.len() < AE2D_HEADER_BYTES || bytes[0..4] != AE2D_MAGIC {
        return None;
    }
    let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
    Some(((flags & AE2D_ANIMATION_LOOP_MASK) >> AE2D_ANIMATION_LOOP_SHIFT) as u8)
}

/// Per-`<svg>` playback the host keeps across frames (one per node; see
/// `AetherHostState::eval_svg_display_list`).
///
/// With it, playback is integrated frame by frame: the position moves by
/// `dt * playback_speed`, so changing the speed (or its sign) continues from
/// the current frame instead of rescaling all elapsed time (§16). It is the
/// shared [`crate::playback::Playback`], which native view
/// packages use too.
pub type SvgPlayback = crate::playback::Playback;

/// Walks an `<svg>` subtree to determine `(comp_dur_ms, has_indefinite_repeat)`.
pub(crate) fn svg_composition_timing(
    root: SvgElementView<'_>,
    extra_children: &[SvgElementView<'_>],
) -> (f64, bool) {
    pub(crate) fn walk(
        el: SvgElementView<'_>,
        depth: usize,
        max_cycle: &mut f64,
        max_finite: &mut f64,
        has_indef: &mut bool,
    ) {
        if depth > SECURITY_SVG_MAX_DEPTH {
            return;
        }
        if matches!(el.r#type(), SvgElementType::Animate | SvgElementType::AnimateTransform) {
            let dur = el.dur_ms() as f64;
            if dur > 0.0 {
                let begin = (el.begin_ms() as f64).max(0.0);
                *max_cycle = (*max_cycle).max(begin + dur);
                let rep = el.repeat_count() as f64;
                if rep < 0.0 {
                    *has_indef = true;
                } else {
                    let mult = if rep == 0.0 || !rep.is_finite() { 1.0 } else { rep };
                    *max_finite = (*max_finite).max(begin + dur * mult);
                }
            }
        }
        for child in el.children() {
            walk(child, depth + 1, max_cycle, max_finite, has_indef);
        }
    }
    let mut max_cycle = 0.0_f64;
    let mut max_finite = 0.0_f64;
    let mut has_indef = false;
    walk(root, 0, &mut max_cycle, &mut max_finite, &mut has_indef);
    for extra in extra_children {
        walk(*extra, 0, &mut max_cycle, &mut max_finite, &mut has_indef);
    }
    let comp_dur = if has_indef { max_cycle } else { max_finite.max(max_cycle) };
    (comp_dur, has_indef)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SvgResolvedPlayback {
    pub(crate) t_ms: f64,
    pub(crate) effective_progress: f32,
    pub(crate) is_playing: bool,
    pub(crate) completed: bool,
    pub(crate) stopped: bool,
    pub(crate) loops: u32,
    pub(crate) force_freeze: bool,
}

/// Resolves the root playback controls into the SMIL clock for this frame.
///
/// `raw_t_ms` is the client's playback clock: it advances only while
/// `svg_root_is_actively_playing` is true and resets to 0 on
/// `AE2D_FLAG_ANIMATION_STOPPED`. So `"paused"` (and speed 0) render the
/// position the clock reached, i.e. it freezes, instead of rewinding.
pub(crate) fn resolve_svg_playback(
    root: SvgElementView<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    raw_t_ms: f64,
    comp_dur_ms: f64,
    has_indefinite_repeat: bool,
    playback: Option<&mut SvgPlayback>,
) -> SvgResolvedPlayback {
    let has_controls = root.has_progress()
        || root.has_playback_speed()
        || root.has_progress_start()
        || root.has_progress_end()
        || root.has_playback_state();
    let p_start = eval_svg_num(root.has_progress_start(), root.progress_start(), state, frame, 0.0)
        .clamp(0.0, 1.0);
    let p_end = eval_svg_num(root.has_progress_end(), root.progress_end(), state, frame, 1.0)
        .clamp(p_start, 1.0);
    let speed = eval_svg_num(root.has_playback_speed(), root.playback_speed(), state, frame, 1.0);
    let pb_state =
        eval_svg_playback_state(root.has_playback_state(), root.playback_state(), state, frame);

    // Only controlled SVGs use the integrated playback; a plain timeline keeps
    // free-running SMIL time.
    let playback = if has_controls { playback } else { None };

    if pb_state == SvgPlaybackState::Stopped {
        // At rest at the start of the active range for the playback direction.
        let eff_p = if speed < 0.0 { p_end } else { p_start };
        if let Some(ph) = playback {
            *ph = SvgPlayback { last_t_ms: Some(raw_t_ms), ..SvgPlayback::default() };
        }
        return SvgResolvedPlayback {
            t_ms: (eff_p as f64) * comp_dur_ms,
            effective_progress: eff_p,
            is_playing: false,
            completed: false,
            stopped: true,
            loops: 0,
            force_freeze: true,
        };
    }

    if let Some(p) = eval_opt_svg_num(root.has_progress(), root.progress(), state, frame) {
        let eff_p = p.clamp(p_start, p_end);
        // Playing again after a scrub continues from the scrubbed frame.
        if let Some(ph) = playback {
            ph.progress = eff_p as f64;
            ph.initialized = true;
            ph.last_t_ms = Some(raw_t_ms);
            ph.last_ticking = false;
        }
        let completed = if speed < 0.0 { eff_p <= p_start + 1e-4 } else { eff_p >= p_end - 1e-4 };
        return SvgResolvedPlayback {
            t_ms: (eff_p as f64) * comp_dur_ms,
            effective_progress: eff_p,
            is_playing: false,
            completed,
            stopped: false,
            loops: 0,
            force_freeze: true,
        };
    }

    if comp_dur_ms <= 0.0 {
        return SvgResolvedPlayback {
            t_ms: raw_t_ms,
            effective_progress: 0.0,
            is_playing: false,
            completed: false,
            stopped: false,
            loops: 0,
            force_freeze: has_controls,
        };
    }

    // Paused (or speed 0) is evaluated like playing at the frozen clock, but
    // never reports `playing`.
    let ticking = pb_state == SvgPlaybackState::Playing && speed != 0.0;

    let range_span = (p_end - p_start).max(0.0) as f64;
    let active_dur_ms = range_span * comp_dur_ms;

    if active_dur_ms <= 1e-6 {
        let eff_p = if speed < 0.0 { p_start } else { p_end };
        return SvgResolvedPlayback {
            t_ms: (eff_p as f64) * comp_dur_ms,
            effective_progress: eff_p,
            is_playing: false,
            completed: true,
            stopped: false,
            loops: 0,
            force_freeze: true,
        };
    }

    if let Some(ph) = playback {
        return integrate_svg_playback(
            ph,
            raw_t_ms,
            comp_dur_ms,
            p_start as f64,
            p_end as f64,
            speed as f64,
            ticking,
            has_indefinite_repeat,
        );
    }

    // Stateless fallback (no host playback): elapsed clock times speed. A
    // speed change rescales all elapsed time here, so it can jump.
    let scaled_elapsed_ms = raw_t_ms.max(0.0) * (speed.abs() as f64);
    let plain_timeline = !has_controls && p_start == 0.0 && p_end == 1.0 && speed >= 0.0;
    if has_indefinite_repeat {
        let cycles = scaled_elapsed_ms / active_dur_ms;
        let phase = cycles.fract();
        let eff_p = if speed >= 0.0 {
            (p_start as f64) + phase * range_span
        } else {
            (p_end as f64) - phase * range_span
        };
        let t_ms = if plain_timeline { scaled_elapsed_ms } else { eff_p * comp_dur_ms };
        return SvgResolvedPlayback {
            t_ms,
            effective_progress: eff_p as f32,
            is_playing: ticking,
            completed: false,
            stopped: false,
            loops: cycles.floor().min(u32::MAX as f64) as u32,
            force_freeze: has_controls,
        };
    }

    let completed = scaled_elapsed_ms >= active_dur_ms - 1e-4;
    let frac = (scaled_elapsed_ms / active_dur_ms).clamp(0.0, 1.0);
    let eff_p = if speed >= 0.0 {
        (p_start as f64) + frac * range_span
    } else {
        (p_end as f64) - frac * range_span
    };
    let t_ms = if plain_timeline { scaled_elapsed_ms } else { eff_p * comp_dur_ms };
    SvgResolvedPlayback {
        t_ms,
        effective_progress: eff_p as f32,
        is_playing: ticking && !completed,
        completed,
        stopped: false,
        loops: 0,
        force_freeze: has_controls,
    }
}

/// Advances `ph` by `dt * speed` over the active range `[p_start, p_end]`
/// (normalized; `comp_dur_ms` long at speed 1) and resolves the frame.
#[allow(clippy::too_many_arguments)]
pub(crate) fn integrate_svg_playback(
    ph: &mut SvgPlayback,
    raw_t_ms: f64,
    comp_dur_ms: f64,
    p_start: f64,
    p_end: f64,
    speed: f64,
    ticking: bool,
    looping: bool,
) -> SvgResolvedPlayback {
    use crate::playback::{PlaybackInputs, PlaybackState};
    // `resolve_svg_playback` has already handled stopped, scrubbed, unknown
    // duration and empty ranges, so this is the integrating path only.
    let frame = ph.advance(&PlaybackInputs {
        t_ms: raw_t_ms,
        duration_ms: comp_dur_ms,
        progress: None,
        progress_start: p_start,
        progress_end: p_end,
        speed,
        state: if ticking { PlaybackState::Playing } else { PlaybackState::Paused },
        looping,
    });
    SvgResolvedPlayback {
        t_ms: frame.progress * comp_dur_ms,
        effective_progress: frame.progress as f32,
        is_playing: frame.playing,
        completed: frame.completed,
        stopped: false,
        loops: frame.loops,
        force_freeze: true,
    }
}

/// Compiles an `SvgElementView` hierarchy into a complete `AE2D` display list
/// at the given `target_width` / `target_height` and `CelFrameContext`.
pub fn compile_svg_to_ae2d(
    root: SvgElementView<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    target_width: f32,
    target_height: f32,
) -> Vec<u8> {
    compile_svg_with_extra_children_to_ae2d(root, &[], state, frame, target_width, target_height)
}

/// Per-frame inputs shared by every node of one `<svg>` compile.
pub(crate) struct SvgCompileCtx<'s, 'a> {
    pub(crate) state: &'s Arc<StateStore>,
    pub(crate) frame: Option<&'s CelFrameContext>,
    /// Frame time in milliseconds, kept in `f64` so SMIL phase stays exact
    /// over long uptimes.
    pub(crate) t_ms: f64,
    /// When `true` (root scrubbing/sub-range/playback controls active), holds
    /// the terminal keyframe at `progress = 1.0` even if `freeze_on_end` was
    /// omitted on the `<animate>` node.
    pub(crate) force_freeze: bool,
    pub(crate) defs: &'s HashMap<String, SvgDefEntry<'a>>,
    /// Remaining `<animate>` / `<animateTransform>` evaluations this frame
    /// (`SECURITY_SVG_MAX_ANIMATIONS`).
    pub(crate) anim_budget: usize,
    /// User-space viewport size (the `viewBox` size, else the target size),
    /// which `userSpaceOnUse` percentages resolve against.
    pub(crate) vp_w: f32,
    pub(crate) vp_h: f32,
    /// Resolved CSS `currentColor` ARGB value for `fill="currentColor"` / `stroke="currentColor"`.
    pub(crate) current_color: u32,
    /// Set when compiling one chunk of a retained scene (`canvas2d_scene.rs`):
    /// only the leaf shapes in its range are emitted.
    pub(crate) window: Option<LeafWindow>,
}

/// The leaf shapes (non-container elements, in document order) one chunk of
/// a retained scene emits: `start..end`. A leaf that overflows the chunk
/// ends it there (`end` shrinks to that leaf) unless it is the chunk's first,
/// which is kept truncated.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LeafWindow {
    pub(crate) next: usize,
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// Set when `end_chunk_if_full` stopped the chunk because it filled.
    pub(crate) overflowed: bool,
    /// A leaf alone overflowed a chunk and was kept truncated.
    pub(crate) truncated: bool,
    /// Leaves in range this pass reached (a pass past the last leaf reaches
    /// none).
    pub(crate) emitted: usize,
}

impl LeafWindow {
    pub(crate) fn from(start: usize) -> Self {
        Self::bounded(start, usize::MAX)
    }

    pub(crate) fn bounded(start: usize, end: usize) -> Self {
        Self { next: 0, start, end, overflowed: false, truncated: false, emitted: 0 }
    }

    /// Whether the chunk filled before reaching its requested `end`.
    pub(crate) fn filled(&self) -> bool {
        self.overflowed
    }
}

/// Like [`compile_svg_to_ae2d`], plus any `SvgElementView`s attached to child `UINode`s.
pub fn compile_svg_with_extra_children_to_ae2d<'a>(
    root: SvgElementView<'a>,
    extra_children: &[SvgElementView<'a>],
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    target_width: f32,
    target_height: f32,
) -> Vec<u8> {
    compile_svg_with_playback_to_ae2d(
        root,
        extra_children,
        state,
        frame,
        target_width,
        target_height,
        None,
    )
}

/// As `compile_svg_with_extra_children_to_ae2d`, integrating root playback
/// controls into the host-kept `playback` (see `SvgPlayback`).
#[allow(clippy::too_many_arguments)]
pub fn compile_svg_with_playback_to_ae2d<'a>(
    root: SvgElementView<'a>,
    extra_children: &[SvgElementView<'a>],
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    target_width: f32,
    target_height: f32,
    playback: Option<&mut SvgPlayback>,
) -> Vec<u8> {
    compile_svg_with_playback_and_color_to_ae2d(
        root,
        extra_children,
        state,
        frame,
        target_width,
        target_height,
        playback,
        0xFF00_0000,
    )
}

/// As [`compile_svg_with_playback_to_ae2d`], with an explicit ARGB value for `currentColor`.
#[allow(clippy::too_many_arguments)]
pub fn compile_svg_with_playback_and_color_to_ae2d<'a>(
    root: SvgElementView<'a>,
    extra_children: &[SvgElementView<'a>],
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    target_width: f32,
    target_height: f32,
    playback: Option<&mut SvgPlayback>,
    current_color: u32,
) -> Vec<u8> {
    compile_svg_scene(
        root,
        extra_children,
        state,
        frame,
        target_width,
        target_height,
        playback,
        current_color,
        SceneBudget::TRUSTED,
    )
    .into_bytes()
}

/// One compile pass over the whole tree into `enc`: the root prologue
/// (`viewBox`), then the root's children and any extra children. With
/// `ctx.window` set, only that chunk's leaves are emitted.
pub(crate) fn compile_svg_pass<'a>(
    enc: &mut Canvas2DEncoder,
    root: SvgElementView<'a>,
    extra_children: &[SvgElementView<'a>],
    ctx: &mut SvgCompileCtx<'_, 'a>,
    target_width: f32,
    target_height: f32,
) {
    let (state, frame) = (ctx.state, ctx.frame);
    enc.save();
    let vb_str = root.view_box().to_str().unwrap_or_default();
    if let Some((vb_x, vb_y, vb_w, vb_h)) = parse_view_box(vb_str) {
        if vb_w > 0.0 && vb_h > 0.0 && target_width > 0.0 && target_height > 0.0 {
            let par = root.preserve_aspect_ratio().to_str().unwrap_or_default();
            apply_view_box_transform(enc, vb_x, vb_y, vb_w, vb_h, target_width, target_height, par);
        }
    }
    // The root `<svg>`'s own presentation attributes reach every shape in it,
    // including those attached to child nodes.
    let initial = SvgInheritedPaint::default();
    let root_is_container =
        matches!(root.r#type(), SvgElementType::Svg | SvgElementType::Unspecified);
    let root_paint = if root_is_container {
        resolve_svg_inherited_paint(
            root,
            state,
            frame,
            &SmilScalars::new(),
            &HashMap::new(),
            &initial,
        )
    } else {
        initial.clone()
    };
    if !root_is_container {
        compile_svg_node(enc, root, ctx, 0, 1.0, &initial);
    } else {
        compile_svg_children(enc, root, ctx, 0, 1.0, &root_paint);
    }
    for extra in extra_children {
        compile_svg_node(enc, *extra, ctx, 0, 1.0, &root_paint);
    }
    enc.restore();
}

/// The `viewBox` size the root resolves percentages against, else the target.
pub(crate) fn svg_viewport_size(
    root: SvgElementView<'_>,
    target_width: f32,
    target_height: f32,
) -> (f32, f32) {
    let vb_str = root.view_box().to_str().unwrap_or_default();
    match parse_view_box(vb_str) {
        Some((_, _, vb_w, vb_h))
            if vb_w > 0.0 && vb_h > 0.0 && target_width > 0.0 && target_height > 0.0 =>
        {
            (vb_w, vb_h)
        }
        _ => (target_width, target_height),
    }
}

pub(crate) fn collect_svg_defs<'a>(
    el: SvgElementView<'a>,
    defs: &mut HashMap<String, SvgDefEntry<'a>>,
    depth: usize,
) {
    if depth > SECURITY_SVG_MAX_DEPTH {
        return;
    }
    let id = el.id().to_str().unwrap_or_default();
    if !id.is_empty() {
        let entry = match el.r#type() {
            SvgElementType::LinearGradient => Some(SvgDefEntry::LinearGradient(el)),
            SvgElementType::RadialGradient => Some(SvgDefEntry::RadialGradient(el)),
            SvgElementType::ClipPath => Some(SvgDefEntry::ClipPath(el)),
            _ => None,
        };
        // Like browsers, the first element with a given id wins.
        if let Some(entry) = entry {
            defs.entry(id.to_string()).or_insert(entry);
        }
    }
    for child in el.children() {
        collect_svg_defs(child, defs, depth + 1);
    }
}

/// A string presentation attribute the compilers stored in `custom_attributes`
/// (under its camelCase or kebab-case name) instead of a typed field.
pub(crate) fn svg_custom_attr(el: SvgElementView<'_>, camel: &str, kebab: &str) -> Option<String> {
    let attrs = el.custom_attributes();
    attrs
        .get(camel)
        .or_else(|| attrs.get(kebab))
        .map(|v| crate::literal_value_to_string(&v))
        .filter(|s| !s.trim().is_empty())
}

/// How far (as a fraction of the font size) to move `y` down so that text
/// anchored at `dominant-baseline` is drawn at its alphabetic baseline, which
/// is where `OP_FILL_TEXT` places it. Mirrors [`Canvas2DEncoder::fill_text`].
pub(crate) fn svg_baseline_shift_factor(baseline: &str) -> f32 {
    match baseline.trim().to_ascii_lowercase().as_str() {
        "hanging" | "text-before-edge" | "text-top" => 0.8,
        "middle" | "central" => 0.3,
        "ideographic" | "text-after-edge" | "text-bottom" => -0.2,
        _ => 0.0,
    }
}

pub(crate) fn parse_svg_font_weight(s: &str) -> u16 {
    match s.trim().to_ascii_lowercase().as_str() {
        "" | "normal" => 400,
        "bold" | "bolder" => 700,
        "lighter" => 300,
        "semibold" => 600,
        "medium" => 500,
        other => other.parse::<u16>().ok().filter(|w| (1..=1000).contains(w)).unwrap_or(400),
    }
}

pub(crate) fn apply_smil_transform(
    enc: &mut Canvas2DEncoder,
    tf_type: SvgTransformType,
    vals: &[f32; 3],
) {
    match tf_type {
        SvgTransformType::Translate => enc.translate(vals[0], vals[1]),
        // `eval_smil_animate_transform` already expanded `scale(s)` to `(s, s)`.
        SvgTransformType::Scale => enc.scale(vals[0], vals[1]),
        SvgTransformType::Rotate => {
            let rad = vals[0].to_radians();
            if vals[1] != 0.0 || vals[2] != 0.0 {
                enc.translate(vals[1], vals[2]);
                enc.rotate(rad);
                enc.translate(-vals[1], -vals[2]);
            } else {
                enc.rotate(rad);
            }
        }
        SvgTransformType::SkewX => {
            enc.transform(1.0, 0.0, vals[0].to_radians().tan(), 1.0, 0.0, 0.0);
        }
        SvgTransformType::SkewY => {
            enc.transform(1.0, vals[0].to_radians().tan(), 0.0, 1.0, 0.0, 0.0);
        }
        _ => {}
    }
}

/// The inherited SVG presentation attributes in effect at an element: what a
/// `<svg>` or `<g>` sets reaches the shapes and text inside it, as on the web
/// (SVG 2: the fill and stroke properties, `fill-rule`, and the text font
/// properties are inherited; `opacity`, `transform` and `clip-path` are not).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SvgInheritedPaint {
    /// `fill`; empty is the initial value (black).
    pub(crate) fill: String,
    /// `stroke`; empty is the initial value (none).
    pub(crate) stroke: String,
    pub(crate) stroke_width: f32,
    pub(crate) fill_opacity: f32,
    pub(crate) stroke_opacity: f32,
    pub(crate) linecap: SvgStrokeLinecap,
    pub(crate) linejoin: SvgStrokeLinejoin,
    pub(crate) miterlimit: f32,
    /// `stroke-dasharray`; empty is `none`.
    pub(crate) dasharray: String,
    pub(crate) dashoffset: f32,
    pub(crate) evenodd: bool,
    pub(crate) font_family: String,
    pub(crate) font_size: f32,
    pub(crate) font_weight: u16,
    /// `text-anchor`: 0 start, 1 middle, 2 end.
    pub(crate) text_anchor: u8,
    pub(crate) dominant_baseline: String,
}

impl Default for SvgInheritedPaint {
    fn default() -> Self {
        Self {
            fill: String::new(),
            stroke: String::new(),
            stroke_width: 1.0,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            linecap: SvgStrokeLinecap::Butt,
            linejoin: SvgStrokeLinejoin::Miter,
            miterlimit: 10.0,
            dasharray: String::new(),
            dashoffset: 0.0,
            evenodd: false,
            font_family: String::new(),
            font_size: 14.0,
            font_weight: 400,
            text_anchor: 0,
            dominant_baseline: String::new(),
        }
    }
}

/// A string presentation value that names nothing of its own (unset, empty or
/// `inherit`), so the parent's applies.
fn svg_str_is_inherited(s: &str) -> bool {
    let t = s.trim();
    t.is_empty() || t.eq_ignore_ascii_case("inherit")
}

/// `el`'s presentation attributes over `parent`'s: each one `el` (or a SMIL
/// animation on it) sets replaces the inherited value; the rest pass through.
///
/// `stroke-linecap` / `stroke-linejoin` are typed enums whose zero value is the
/// initial one (`butt` / `miter`), so an explicit `butt` / `miter` under a
/// parent that sets `round` reads as unset and inherits.
pub(crate) fn resolve_svg_inherited_paint(
    el: SvgElementView<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    smil_scalars: &SmilScalars,
    smil_strings: &HashMap<String, String>,
    parent: &SvgInheritedPaint,
) -> SvgInheritedPaint {
    let own_str = |attr: &str, has: bool, expr: ProtoExprView<'_>, inherited: &str| -> String {
        let own = smil_strings
            .get(attr)
            .cloned()
            .unwrap_or_else(|| eval_svg_str(has, expr, state, frame));
        if svg_str_is_inherited(&own) {
            inherited.to_string()
        } else {
            own
        }
    };
    let num = |attr: &str, has: bool, expr: ProtoExprView<'_>, inherited: f32| {
        resolve_svg_num(attr, has, expr, state, frame, smil_scalars, inherited)
    };
    let fill_rule = el.fill_rule().to_str().unwrap_or_default();
    let weight_str = el.font_weight().to_str().unwrap_or_default();
    let weight_str = if svg_str_is_inherited(weight_str) {
        svg_custom_attr(el, "fontWeight", "font-weight").unwrap_or_default()
    } else {
        weight_str.to_string()
    };
    let anchor = el.text_anchor().to_str().unwrap_or_default();
    let baseline = el.dominant_baseline().to_str().unwrap_or_default();
    let font_family_raw = el.font_family().to_str().unwrap_or_default();
    let font_family = if svg_str_is_inherited(font_family_raw) {
        svg_custom_attr(el, "fontFamily", "font-family")
            .unwrap_or_else(|| parent.font_family.clone())
    } else {
        font_family_raw.to_string()
    };
    let font_size_default = svg_custom_attr(el, "fontSize", "font-size")
        .and_then(|s| parse_smil_number(&s))
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(parent.font_size);
    let font_size = num("font-size", el.has_font_size(), el.font_size(), font_size_default);
    SvgInheritedPaint {
        fill: own_str("fill", el.has_fill(), el.fill(), &parent.fill),
        stroke: own_str("stroke", el.has_stroke(), el.stroke(), &parent.stroke),
        stroke_width: num(
            "stroke-width",
            el.has_stroke_width(),
            el.stroke_width(),
            parent.stroke_width,
        ),
        fill_opacity: num(
            "fill-opacity",
            el.has_fill_opacity(),
            el.fill_opacity(),
            parent.fill_opacity,
        )
        .clamp(0.0, 1.0),
        stroke_opacity: num(
            "stroke-opacity",
            el.has_stroke_opacity(),
            el.stroke_opacity(),
            parent.stroke_opacity,
        )
        .clamp(0.0, 1.0),
        linecap: match el.stroke_linecap() {
            SvgStrokeLinecap::Butt => parent.linecap,
            other => other,
        },
        linejoin: match el.stroke_linejoin() {
            SvgStrokeLinejoin::Miter => parent.linejoin,
            other => other,
        },
        miterlimit: svg_custom_attr(el, "strokeMiterlimit", "stroke-miterlimit")
            .and_then(|s| parse_smil_number(&s))
            .filter(|m| m.is_finite() && *m > 0.0)
            .unwrap_or(parent.miterlimit),
        dasharray: own_str(
            "stroke-dasharray",
            el.has_stroke_dasharray(),
            el.stroke_dasharray(),
            &parent.dasharray,
        ),
        dashoffset: num(
            "stroke-dashoffset",
            el.has_stroke_dashoffset(),
            el.stroke_dashoffset(),
            parent.dashoffset,
        ),
        evenodd: if svg_str_is_inherited(fill_rule) {
            parent.evenodd
        } else {
            fill_rule.trim().eq_ignore_ascii_case("evenodd")
        },
        font_family,
        font_size: if font_size.is_finite() && font_size > 0.0 {
            font_size
        } else {
            parent.font_size
        },
        font_weight: if svg_str_is_inherited(&weight_str) {
            parent.font_weight
        } else {
            parse_svg_font_weight(&weight_str)
        },
        text_anchor: match anchor.trim() {
            "middle" => 1,
            "end" => 2,
            "start" => 0,
            _ => parent.text_anchor,
        },
        dominant_baseline: if svg_str_is_inherited(baseline) {
            parent.dominant_baseline.clone()
        } else {
            baseline.to_string()
        },
    }
}

/// Compiles `el`, honouring the chunk window (`ctx.window`) when one is set.
pub(crate) fn compile_svg_node<'a>(
    enc: &mut Canvas2DEncoder,
    el: SvgElementView<'a>,
    ctx: &mut SvgCompileCtx<'_, 'a>,
    depth: usize,
    parent_alpha: f32,
    inherited: &SvgInheritedPaint,
) {
    let Some(window) = ctx.window else {
        compile_svg_node_inner(enc, el, ctx, depth, parent_alpha, inherited);
        return;
    };
    let ty = el.r#type();
    if depth > SECURITY_SVG_MAX_DEPTH || svg_type_is_non_rendering(ty) {
        return;
    }
    if matches!(ty, SvgElementType::G | SvgElementType::Svg) {
        // Every leaf below starts at or after `next`.
        if window.next < window.end && !enc.is_capped() {
            compile_svg_node_inner(enc, el, ctx, depth, parent_alpha, inherited);
        }
        return;
    }
    let Some(i) = take_leaf(ctx) else { return };
    let mark = enc.mark();
    compile_svg_node_inner(enc, el, ctx, depth, parent_alpha, inherited);
    end_chunk_if_full(enc, ctx, i, &mark);
}

/// Elements that draw nothing themselves.
pub(crate) fn svg_type_is_non_rendering(ty: SvgElementType) -> bool {
    matches!(
        ty,
        SvgElementType::Defs
            | SvgElementType::LinearGradient
            | SvgElementType::RadialGradient
            | SvgElementType::Stop
            | SvgElementType::ClipPath
            | SvgElementType::Animate
            | SvgElementType::AnimateTransform
    )
}

/// Counts a leaf against the window; `Some(index)` if this chunk emits it.
fn take_leaf(ctx: &mut SvgCompileCtx<'_, '_>) -> Option<usize> {
    let w = ctx.window.as_mut()?;
    let i = w.next;
    w.next += 1;
    let take = i >= w.start && i < w.end;
    if take {
        w.emitted += 1;
    }
    take.then_some(i)
}

/// After leaf `i`: if it overflowed, roll it back and end the chunk before it,
/// or, when it is the chunk's first leaf, keep it truncated and end after it.
/// Either way the reserve is released so open groups can close.
fn end_chunk_if_full(
    enc: &mut Canvas2DEncoder,
    ctx: &mut SvgCompileCtx<'_, '_>,
    i: usize,
    mark: &EncoderMark,
) {
    if !enc.is_capped() {
        return;
    }
    let Some(w) = ctx.window.as_mut() else { return };
    w.overflowed = true;
    if i > w.start {
        enc.rollback(mark);
        w.end = i;
    } else {
        w.end = i + 1;
        w.truncated = true;
    }
    enc.release_reserve();
}

/// Compiles the children of a container, merging runs of simple sibling
/// shapes that paint identically into one path (see [`svg_batch_key`]).
pub(crate) fn compile_svg_children<'a>(
    enc: &mut Canvas2DEncoder,
    parent: SvgElementView<'a>,
    ctx: &mut SvgCompileCtx<'_, 'a>,
    depth: usize,
    alpha: f32,
    paint: &SvgInheritedPaint,
) {
    let children: Vec<SvgElementView<'a>> = parent.children().into_iter().collect();
    let mut i = 0;
    while i < children.len() {
        let key = if alpha >= 1.0 && depth <= SECURITY_SVG_MAX_DEPTH {
            svg_batch_key(children[i], ctx, paint)
        } else {
            None
        };
        if let Some(key) = key {
            let mut j = i + 1;
            while j < children.len() && svg_batch_key(children[j], ctx, paint) == Some(key) {
                j += 1;
            }
            if j - i >= 2 {
                emit_svg_batch(enc, &children[i..j], key, ctx);
                i = j;
                continue;
            }
        }
        compile_svg_node(enc, children[i], ctx, depth, alpha, paint);
        i += 1;
    }
}

/// How a batchable shape paints: an opaque fill (circles, ellipses and
/// rects, which all wind the same way, so their union under nonzero equals
/// painting each) or an opaque stroke (any shape).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SvgBatchKey {
    Fill(u32),
    Stroke { argb: u32, width: f32, cap: u8, join: u8, miter: f32 },
}

/// The batch a shape can join, or `None` if it must be drawn on its own:
/// anything with its own transform, opacity, clip, mask, animation,
/// gradient, dash, translucent paint, or both a fill and a stroke (merged,
/// later fills would no longer cover earlier strokes).
pub(crate) fn svg_batch_key(
    el: SvgElementView<'_>,
    ctx: &SvgCompileCtx<'_, '_>,
    inherited: &SvgInheritedPaint,
) -> Option<SvgBatchKey> {
    let ty = el.r#type();
    if !matches!(
        ty,
        SvgElementType::Circle
            | SvgElementType::Ellipse
            | SvgElementType::Rect
            | SvgElementType::Line
            | SvgElementType::Polyline
            | SvgElementType::Polygon
            | SvgElementType::Path
    ) {
        return None;
    }
    if el.has_transform()
        || el.has_opacity()
        || !el.clip_path_ref().to_str().unwrap_or_default().is_empty()
        || !el.mask_ref().to_str().unwrap_or_default().is_empty()
        || el.children().into_iter().next().is_some()
    {
        return None;
    }
    let paint = resolve_svg_inherited_paint(
        el,
        ctx.state,
        ctx.frame,
        &SmilScalars::new(),
        &HashMap::new(),
        inherited,
    );
    let fill = paint.fill.trim();
    let stroke = paint.stroke.trim();
    let has_fill = !fill.eq_ignore_ascii_case("none") && ty != SvgElementType::Line;
    let has_stroke =
        !stroke.is_empty() && !stroke.eq_ignore_ascii_case("none") && paint.stroke_width > 0.0;
    let color = |s: &str, opacity: f32| -> Option<u32> {
        if extract_paint_url_id(s).is_some() {
            return None;
        }
        let base = if s.is_empty() {
            0xFF00_0000
        } else if s.eq_ignore_ascii_case("currentcolor") {
            ctx.current_color
        } else {
            parse_css_color_argb(s)?
        };
        let argb = scale_argb_alpha(base, opacity);
        (argb >> 24 == 0xFF).then_some(argb)
    };
    match (has_fill, has_stroke) {
        (true, false) => {
            if paint.evenodd
                || !matches!(
                    ty,
                    SvgElementType::Circle | SvgElementType::Ellipse | SvgElementType::Rect
                )
            {
                return None;
            }
            color(fill, paint.fill_opacity).map(SvgBatchKey::Fill)
        }
        (false, true) => {
            let dash = paint.dasharray.trim();
            if !dash.is_empty() && !dash.eq_ignore_ascii_case("none") {
                return None;
            }
            let cap = match paint.linecap {
                SvgStrokeLinecap::Round => 1,
                SvgStrokeLinecap::Square => 2,
                _ => 0,
            };
            let join = match paint.linejoin {
                SvgStrokeLinejoin::Round => 1,
                SvgStrokeLinejoin::Bevel => 2,
                _ => 0,
            };
            color(stroke, paint.stroke_opacity).map(|argb| SvgBatchKey::Stroke {
                argb,
                width: paint.stroke_width,
                cap,
                join,
                miter: paint.miterlimit,
            })
        }
        _ => None,
    }
}

/// Emits `run` (shapes sharing `key`) as one path and one paint.
fn emit_svg_batch<'a>(
    enc: &mut Canvas2DEncoder,
    run: &[SvgElementView<'a>],
    key: SvgBatchKey,
    ctx: &mut SvgCompileCtx<'_, 'a>,
) {
    let run_end = ctx.window.map(|w| w.next + run.len());
    // Skip the whole run when the chunk emits none of it.
    if let Some(w) = ctx.window.as_mut() {
        let (first, last) = (w.next, w.next + run.len());
        if last <= w.start || first >= w.end || enc.is_capped() {
            w.next = last;
            return;
        }
    }
    let (state, frame) = (ctx.state, ctx.frame);
    let no_smil = SmilScalars::new();
    let no_strings = HashMap::new();
    enc.save();
    enc.begin_path();
    for el in run {
        let index = if ctx.window.is_some() {
            match take_leaf(ctx) {
                Some(i) => Some(i),
                None => continue,
            }
        } else {
            None
        };
        let mark = enc.mark();
        if el.r#type() == SvgElementType::Circle {
            // Each circle starts its own subpath; `arc` alone would join it
            // to the previous one with a line.
            let num = |attr: &str, has: bool, expr: ProtoExprView<'_>| {
                resolve_svg_num(attr, has, expr, state, frame, &no_smil, 0.0)
            };
            let cx = num("cx", el.has_cx(), el.cx());
            let cy = num("cy", el.has_cy(), el.cy());
            let r = num("r", el.has_r(), el.r());
            if r > 0.0 {
                enc.move_to(cx + r, cy);
            }
        }
        emit_svg_shape_path(enc, *el, state, frame, &no_smil, &no_strings);
        if let Some(i) = index {
            end_chunk_if_full(enc, ctx, i, &mark);
        }
        if enc.is_capped() || ctx.window.is_some_and(|w| w.filled() && w.next >= w.end) {
            break;
        }
    }
    match key {
        SvgBatchKey::Fill(argb) => {
            enc.set_fill_color(argb);
            enc.fill(false);
        }
        SvgBatchKey::Stroke { argb, width, cap, join, miter } => {
            enc.set_stroke_color(argb);
            enc.set_line_style(width, cap, join, miter);
            enc.stroke();
        }
    }
    enc.restore();
    if let (Some(w), Some(end)) = (ctx.window.as_mut(), run_end) {
        w.next = end;
    }
}

fn compile_svg_node_inner<'a>(
    enc: &mut Canvas2DEncoder,
    el: SvgElementView<'a>,
    ctx: &mut SvgCompileCtx<'_, 'a>,
    depth: usize,
    parent_alpha: f32,
    inherited: &SvgInheritedPaint,
) {
    if depth > SECURITY_SVG_MAX_DEPTH || enc.is_capped() {
        return;
    }
    let ty = el.r#type();
    if matches!(
        ty,
        SvgElementType::Defs
            | SvgElementType::LinearGradient
            | SvgElementType::RadialGradient
            | SvgElementType::Stop
            | SvgElementType::ClipPath
            | SvgElementType::Animate
            | SvgElementType::AnimateTransform
    ) {
        return;
    }
    let (state, frame) = (ctx.state, ctx.frame);

    // Collect SMIL attribute overrides from direct `<animate>` / `<animateTransform>` children.
    let mut smil_scalars: SmilScalars = HashMap::new();
    let mut smil_strings: HashMap<String, String> = HashMap::new();
    // (type, value, additive="sum")
    let mut smil_transforms: Vec<(SvgTransformType, [f32; 3], bool)> = Vec::new();

    for child in el.children() {
        let child_ty = child.r#type();
        if !matches!(child_ty, SvgElementType::Animate | SvgElementType::AnimateTransform) {
            continue;
        }
        if ctx.anim_budget == 0 {
            break;
        }
        ctx.anim_budget -= 1;
        if child_ty == SvgElementType::Animate {
            let attr = child.attribute_name().to_str().unwrap_or_default();
            if attr.is_empty() {
                continue;
            }
            let base = || svg_base_attr_str(el, attr, state, frame);
            if let Some(val_str) =
                eval_smil_animate_string_with_freeze(child, ctx.t_ms, ctx.force_freeze, base)
            {
                if let Some(num) = parse_smil_number(&val_str) {
                    let entry = smil_scalars.entry(attr.to_string()).or_default();
                    if child.additive_sum() {
                        entry.add += num;
                    } else {
                        // A later replacing animation overrides everything
                        // before it, including earlier additive ones.
                        *entry = SmilScalar { replace: Some(num), add: 0.0 };
                    }
                }
                smil_strings.insert(attr.to_string(), val_str);
            }
        } else if let Some(tf) =
            eval_smil_animate_transform_with_freeze(child, ctx.t_ms, ctx.force_freeze)
        {
            smil_transforms.push((child.transform_type(), tf, child.additive_sum()));
        }
    }

    enc.save();

    // Clip path reference (`url(#id)` or `#id`). Clip children are drawn with
    // their own attributes; the referencing element's animations don't apply.
    //
    // `mask` references resolve the same way. The protocol models no `<mask>` element (no
    // luminance / alpha compositing opcode exists in AE2D), so a `mask` naming a `<clipPath>`
    // def applies its geometry as a coverage mask: what the mask covers is drawn, the rest is
    // not. A `mask` naming anything else (or nothing) is ignored, as browsers ignore an
    // unresolvable mask reference.
    let clip_ref = el.clip_path_ref().to_str().unwrap_or_default();
    let mask_ref = el.mask_ref().to_str().unwrap_or_default();
    for reference in [clip_ref, mask_ref] {
        let Some(clip_id) = extract_url_id(reference) else {
            continue;
        };
        if let Some(SvgDefEntry::ClipPath(clip_el)) = ctx.defs.get(clip_id) {
            let no_smil = SmilScalars::new();
            let no_strings = HashMap::new();
            enc.begin_path();
            for clip_child in clip_el.children() {
                emit_svg_shape_path(enc, clip_child, state, frame, &no_smil, &no_strings);
            }
            enc.clip(false);
        }
    }

    // Transform: a non-additive `<animateTransform>` replaces the `transform`
    // attribute and every animation before it; additive ones post-multiply.
    let last_replace = smil_transforms.iter().rposition(|(_, _, additive)| !additive);
    if last_replace.is_none() {
        let tf_str = smil_strings
            .get("transform")
            .cloned()
            .unwrap_or_else(|| eval_svg_str(el.has_transform(), el.transform(), state, frame));
        if !tf_str.is_empty() {
            apply_svg_transform_str(enc, &tf_str);
        }
    }
    for (tf_type, vals, _) in &smil_transforms[last_replace.unwrap_or(0)..] {
        apply_smil_transform(enc, *tf_type, vals);
    }

    // Opacity composes multiplicatively down the tree. `OP_SET_GLOBAL_ALPHA`
    // is absolute, so pass the product. (Group opacity is applied per child
    // rather than to a flattened layer; overlapping children differ slightly.)
    let opacity = resolve_svg_num(
        "opacity",
        el.has_opacity(),
        el.opacity(),
        state,
        frame,
        &smil_scalars,
        1.0,
    )
    .clamp(0.0, 1.0);
    let alpha = parent_alpha * opacity;
    if opacity < 1.0 {
        enc.set_global_alpha(alpha);
    }

    let paint =
        resolve_svg_inherited_paint(el, state, frame, &smil_scalars, &smil_strings, inherited);

    if ty == SvgElementType::G || ty == SvgElementType::Svg {
        if alpha > 0.0 {
            compile_svg_children(enc, el, ctx, depth + 1, alpha, &paint);
        }
        enc.restore();
        return;
    }
    if alpha <= 0.0 {
        enc.restore();
        return;
    }

    // Fill and stroke, own or inherited.
    let fill_str = &paint.fill;
    let stroke_str = &paint.stroke;
    let fill_opacity = paint.fill_opacity;
    let stroke_opacity = paint.stroke_opacity;
    let stroke_w = paint.stroke_width;

    let mut has_fill = !fill_str.trim().eq_ignore_ascii_case("none");
    let mut has_stroke = !stroke_str.trim().is_empty()
        && !stroke_str.trim().eq_ignore_ascii_case("none")
        && stroke_w > 0.0;

    let is_text = matches!(ty, SvgElementType::Text | SvgElementType::Tspan);

    // Build the geometry first so its bounds can resolve
    // `objectBoundingBox` gradients; paint state is applied at fill time.
    let mut text_draw: Option<(String, f32, f32, f32, u16, u8)> = None;
    let bounds = if is_text {
        let x = resolve_svg_num("x", el.has_x(), el.x(), state, frame, &smil_scalars, 0.0);
        let y = resolve_svg_num("y", el.has_y(), el.y(), state, frame, &smil_scalars, 0.0);
        let font_size = paint.font_size;
        let weight = paint.font_weight;
        let align = paint.text_anchor;
        let family = paint.font_family.trim();
        if !family.is_empty() {
            enc.set_font(&format!("{weight} {font_size}px {family}"));
        }
        let y = y + svg_baseline_shift_factor(&paint.dominant_baseline) * font_size;
        let text = eval_svg_str(el.has_text_content(), el.text_content(), state, frame);
        let advance_em = if family.eq_ignore_ascii_case("monospace")
            || family.to_ascii_lowercase().contains("mono")
        {
            0.60
        } else {
            0.55
        };
        // Approximate text box (same 0.8/0.2 ascent/descent split, ~0.55em/0.60em advance).
        let width = text.chars().count() as f32 * font_size * advance_em;
        let left = match align {
            1 => x - width * 0.5,
            2 => x - width,
            _ => x,
        };
        let b = (!text.is_empty()).then_some([
            left,
            y - 0.8 * font_size,
            left + width,
            y + 0.2 * font_size,
        ]);
        text_draw = Some((text, x, y, font_size, weight, align));
        b
    } else {
        enc.begin_path();
        emit_svg_shape_path(enc, el, state, frame, &smil_scalars, &smil_strings);
        enc.path_bounds()
    };

    if has_fill {
        if let Some(grad_id) = extract_paint_url_id(fill_str) {
            // A missing or empty paint server renders as `none`.
            has_fill = match ctx.defs.get(grad_id) {
                Some(def) => emit_svg_gradient_paint(
                    enc,
                    def,
                    state,
                    frame,
                    fill_opacity,
                    bounds,
                    (ctx.vp_w, ctx.vp_h),
                ),
                None => false,
            };
        } else {
            let base_argb = if fill_str.trim().is_empty() {
                0xFF00_0000
            } else if fill_str.trim().eq_ignore_ascii_case("currentcolor") {
                ctx.current_color
            } else {
                parse_css_color_argb(fill_str).unwrap_or(0xFF00_0000)
            };
            enc.set_fill_color(scale_argb_alpha(base_argb, fill_opacity));
        }
    }

    if has_stroke {
        let stroke_argb = match extract_paint_url_id(stroke_str) {
            // There is no gradient-stroke opcode: stroke with the gradient's
            // first stop colour.
            Some(grad_id) => match ctx.defs.get(grad_id) {
                Some(SvgDefEntry::LinearGradient(g)) | Some(SvgDefEntry::RadialGradient(g)) => {
                    collect_gradient_stops(*g, state, frame, 1.0).first().map(|&(_, argb)| argb)
                }
                _ => None,
            },
            None if stroke_str.trim().eq_ignore_ascii_case("currentcolor") => {
                Some(ctx.current_color)
            }
            None => parse_css_color_argb(stroke_str),
        };
        match stroke_argb {
            Some(argb) => enc.set_stroke_color(scale_argb_alpha(argb, stroke_opacity)),
            None => has_stroke = false,
        }
    }
    if has_stroke {
        let cap = match paint.linecap {
            SvgStrokeLinecap::Round => 1,
            SvgStrokeLinecap::Square => 2,
            _ => 0,
        };
        let join = match paint.linejoin {
            SvgStrokeLinejoin::Round => 1,
            SvgStrokeLinejoin::Bevel => 2,
            _ => 0,
        };
        enc.set_line_style(stroke_w, cap, join, paint.miterlimit);

        let dash_str = &paint.dasharray;
        if !dash_str.trim().is_empty() && !dash_str.trim().eq_ignore_ascii_case("none") {
            let path_len_scale = svg_custom_attr(el, "pathLength", "path-length")
                .and_then(|s| parse_smil_number(&s))
                .filter(|len| len.is_finite() && *len > 0.0 && enc.path_length() > 0.0)
                .map(|len| enc.path_length() / len)
                .unwrap_or(1.0);
            let intervals: Vec<f32> = dash_str
                .split(|c: char| c == ',' || c.is_ascii_whitespace())
                .filter(|p| !p.trim().is_empty())
                .map(|p| parse_smil_number(p).map(|v| v * path_len_scale).unwrap_or(-1.0))
                .collect();
            let dash_offset = paint.dashoffset * path_len_scale;
            // `set_line_dash` ignores invalid lists (negative / unparsable
            // entries), which SVG also renders as a solid stroke.
            enc.set_line_dash(dash_offset, &intervals);
        }
    }

    let evenodd = paint.evenodd;

    if let Some((text, x, y, font_size, weight, align)) = text_draw {
        if !text.is_empty() && has_fill {
            enc.fill_text_styled(&text, x, y, font_size, weight, align);
        }
    } else {
        if has_fill && ty != SvgElementType::Line {
            enc.fill(evenodd);
        }
        if has_stroke {
            enc.stroke();
        }
    }

    enc.restore();
}

pub(crate) fn emit_svg_shape_path(
    enc: &mut Canvas2DEncoder,
    el: SvgElementView<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    smil_scalars: &SmilScalars,
    smil_strings: &HashMap<String, String>,
) {
    let num = |attr: &str, has: bool, expr: ProtoExprView<'_>, default: f32| {
        resolve_svg_num(attr, has, expr, state, frame, smil_scalars, default)
    };
    match el.r#type() {
        SvgElementType::Rect => {
            let x = num("x", el.has_x(), el.x(), 0.0);
            let y = num("y", el.has_y(), el.y(), 0.0);
            let w = num("width", el.has_width(), el.width(), 0.0);
            let h = num("height", el.has_height(), el.height(), 0.0);
            // Zero or negative sizes disable rendering.
            if !(w > 0.0 && h > 0.0) {
                return;
            }
            // `rx`/`ry` default to each other ("auto"); negatives are ignored.
            let rx_set = el.has_rx() || smil_scalars.contains_key("rx");
            let ry_set = el.has_ry() || smil_scalars.contains_key("ry");
            let rx_raw = if rx_set { num("rx", el.has_rx(), el.rx(), -1.0) } else { -1.0 };
            let ry_raw = if ry_set { num("ry", el.has_ry(), el.ry(), -1.0) } else { -1.0 };
            let (rx, ry) = match (rx_raw >= 0.0, ry_raw >= 0.0) {
                (true, true) => (rx_raw, ry_raw),
                (true, false) => (rx_raw, rx_raw),
                (false, true) => (ry_raw, ry_raw),
                (false, false) => (0.0, 0.0),
            };
            let rx = rx.min(w * 0.5);
            let ry = ry.min(h * 0.5);
            if rx > 0.0 && ry > 0.0 {
                // Quarter-ellipse corners as cubic Béziers.
                let k = 1.0 - 0.552_284_8_f32;
                let (kx, ky) = (rx * k, ry * k);
                let (r, b) = (x + w, y + h);
                enc.move_to(x + rx, y);
                enc.line_to(r - rx, y);
                enc.cubic_to(r - kx, y, r, y + ky, r, y + ry);
                enc.line_to(r, b - ry);
                enc.cubic_to(r, b - ky, r - kx, b, r - rx, b);
                enc.line_to(x + rx, b);
                enc.cubic_to(x + kx, b, x, b - ky, x, b - ry);
                enc.line_to(x, y + ry);
                enc.cubic_to(x, y + ky, x + kx, y, x + rx, y);
                enc.close_path();
            } else {
                enc.move_to(x, y);
                enc.line_to(x + w, y);
                enc.line_to(x + w, y + h);
                enc.line_to(x, y + h);
                enc.close_path();
            }
        }
        SvgElementType::Circle => {
            let cx = num("cx", el.has_cx(), el.cx(), 0.0);
            let cy = num("cy", el.has_cy(), el.cy(), 0.0);
            let r = num("r", el.has_r(), el.r(), 0.0);
            if r > 0.0 {
                enc.arc(cx, cy, r, 0.0, std::f32::consts::TAU, false);
                enc.close_path();
            }
        }
        SvgElementType::Ellipse => {
            let cx = num("cx", el.has_cx(), el.cx(), 0.0);
            let cy = num("cy", el.has_cy(), el.cy(), 0.0);
            let rx_set = el.has_rx() || smil_scalars.contains_key("rx");
            let ry_set = el.has_ry() || smil_scalars.contains_key("ry");
            let rx_raw = if rx_set { num("rx", el.has_rx(), el.rx(), 0.0) } else { -1.0 };
            let ry_raw = if ry_set { num("ry", el.has_ry(), el.ry(), 0.0) } else { -1.0 };
            // SVG 2: an absent radius ("auto") takes the other one.
            let rx = if rx_raw < 0.0 { ry_raw } else { rx_raw };
            let ry = if ry_raw < 0.0 { rx_raw } else { ry_raw };
            if rx > 0.0 && ry > 0.0 {
                let k = 0.552_284_8_f32;
                let ox = rx * k;
                let oy = ry * k;
                enc.move_to(cx - rx, cy);
                enc.cubic_to(cx - rx, cy - oy, cx - ox, cy - ry, cx, cy - ry);
                enc.cubic_to(cx + ox, cy - ry, cx + rx, cy - oy, cx + rx, cy);
                enc.cubic_to(cx + rx, cy + oy, cx + ox, cy + ry, cx, cy + ry);
                enc.cubic_to(cx - ox, cy + ry, cx - rx, cy + oy, cx - rx, cy);
                enc.close_path();
            }
        }
        SvgElementType::Line => {
            let x1 = num("x1", el.has_x1(), el.x1(), 0.0);
            let y1 = num("y1", el.has_y1(), el.y1(), 0.0);
            let x2 = num("x2", el.has_x2(), el.x2(), 0.0);
            let y2 = num("y2", el.has_y2(), el.y2(), 0.0);
            enc.move_to(x1, y1);
            enc.line_to(x2, y2);
        }
        SvgElementType::Polyline | SvgElementType::Polygon => {
            let pts_str = smil_strings
                .get("points")
                .cloned()
                .unwrap_or_else(|| eval_svg_str(el.has_points(), el.points(), state, frame));
            let mut scanner = SvgPathScanner::new(&pts_str);
            let mut first = true;
            while let (Some(px), Some(py)) = (scanner.next_number(), scanner.next_number()) {
                if first {
                    enc.move_to(px, py);
                    first = false;
                } else {
                    enc.line_to(px, py);
                }
            }
            if el.r#type() == SvgElementType::Polygon && !first {
                enc.close_path();
            }
        }
        SvgElementType::Path => {
            let d_str = smil_strings
                .get("d")
                .cloned()
                .unwrap_or_else(|| eval_svg_str(el.has_d(), el.d(), state, frame));
            enc.emit_svg_path(&d_str);
        }
        _ => {}
    }
}

/// An SVG length that may be a percentage: `(value, is_percent)`.
pub(crate) fn eval_svg_len(
    has_expr: bool,
    expr: ProtoExprView<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
) -> Option<(f32, bool)> {
    if !has_expr {
        return None;
    }
    match eval_expr_with_frame(Some(expr), state, frame) {
        EvaluatedValue::Number(d) if d.is_finite() => Some((d as f32, false)),
        EvaluatedValue::String(s) => {
            let t = s.trim();
            if let Some(p) = t.strip_suffix('%') {
                p.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| (v, true))
            } else {
                parse_smil_number(t).map(|v| (v, false))
            }
        }
        _ => None,
    }
}

/// Resolves `fill="url(#id)"` to a gradient paint. Returns `false` (render as
/// `none`) when the gradient has no stops or its bounding box is degenerate.
///
/// `objectBoundingBox` (the default units) is mapped onto the shape's
/// local-space bounds by transforming the endpoints; for non-square boxes this
/// approximates the spec's skewed gradient space, and a radial `r` uses the
/// mean of the box's width and height.
pub(crate) fn emit_svg_gradient_paint(
    enc: &mut Canvas2DEncoder,
    def: &SvgDefEntry<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    fill_opacity: f32,
    bounds: Option<[f32; 4]>,
    viewport: (f32, f32),
) -> bool {
    let grad = match def {
        SvgDefEntry::LinearGradient(g) | SvgDefEntry::RadialGradient(g) => *g,
        SvgDefEntry::ClipPath(_) => return false,
    };
    let stops = collect_gradient_stops(grad, state, frame, fill_opacity);
    match stops.len() {
        0 => return false,
        1 => {
            enc.set_fill_color(stops[0].1);
            return true;
        }
        _ => {}
    }
    let user_space = grad
        .gradient_units()
        .to_str()
        .unwrap_or_default()
        .trim()
        .eq_ignore_ascii_case("userSpaceOnUse");
    let (bx, by, bw, bh) = if user_space {
        (0.0, 0.0, viewport.0, viewport.1)
    } else {
        match bounds {
            Some([x0, y0, x1, y1]) if x1 - x0 > 0.0 && y1 - y0 > 0.0 => (x0, y0, x1 - x0, y1 - y0),
            _ => return false,
        }
    };
    let len = |has: bool, expr: ProtoExprView<'_>, default: (f32, bool)| {
        eval_svg_len(has, expr, state, frame).unwrap_or(default)
    };
    // Maps a length along an axis of size `dim` into the gradient's own coordinate system: user
    // space for `userSpaceOnUse`, the unit bounding box (fractions) for `objectBoundingBox`.
    let axis = |(v, pct): (f32, bool), dim: f32| -> f32 {
        if user_space {
            if pct {
                v / 100.0 * dim
            } else {
                v
            }
        } else if pct {
            v / 100.0
        } else {
            v
        }
    };
    // `gradientTransform` applies in the gradient's coordinate system, before the bounding box
    // maps `objectBoundingBox` fractions onto the shape (SVG 1.1 §13.2.2).
    let tf = parse_svg_transform_matrix(grad.gradient_transform().to_str().unwrap_or_default());
    let place = |gx: f32, gy: f32| -> (f32, f32) {
        let (tx, ty) = apply_affine(tf, gx, gy);
        if user_space {
            (tx, ty)
        } else {
            (bx + tx * bw, by + ty * bh)
        }
    };
    match def {
        SvgDefEntry::LinearGradient(_) => {
            let (x1, y1) = place(
                axis(len(grad.has_x1(), grad.x1(), (0.0, true)), bw),
                axis(len(grad.has_y1(), grad.y1(), (0.0, true)), bh),
            );
            let (x2, y2) = place(
                axis(len(grad.has_x2(), grad.x2(), (100.0, true)), bw),
                axis(len(grad.has_y2(), grad.y2(), (0.0, true)), bh),
            );
            enc.set_fill_linear_gradient(x1, y1, x2, y2, &stops);
        }
        SvgDefEntry::RadialGradient(_) => {
            let (cx, cy) = place(
                axis(len(grad.has_cx(), grad.cx(), (50.0, true)), bw),
                axis(len(grad.has_cy(), grad.cy(), (50.0, true)), bh),
            );
            let (rv, rpct) = len(grad.has_r(), grad.r(), (50.0, true));
            let r = if user_space && !rpct {
                rv
            } else if user_space {
                // Percentages of the normalized viewport diagonal.
                rv / 100.0 * ((bw * bw + bh * bh) / 2.0).sqrt()
            } else {
                (if rpct { rv / 100.0 } else { rv }) * (bw + bh) * 0.5
            };
            // The radial opcode draws circles, so a transform that is not a similarity (non-
            // uniform scale or skew) is approximated by its area-preserving uniform scale.
            let r_scale = tf.map_or(1.0, |m| (m[0] * m[3] - m[1] * m[2]).abs().sqrt());
            enc.set_fill_radial_gradient(cx, cy, 0.0, cx, cy, (r * r_scale).max(0.0), &stops);
        }
        SvgDefEntry::ClipPath(_) => return false,
    }
    true
}

pub(crate) fn collect_gradient_stops(
    grad: SvgElementView<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    fill_opacity: f32,
) -> Vec<(f32, u32)> {
    let mut stops: Vec<(f32, u32)> = Vec::new();
    for stop in grad.children() {
        if stop.r#type() != SvgElementType::Stop {
            continue;
        }
        let offset = match eval_svg_len(stop.has_offset(), stop.offset(), state, frame) {
            Some((v, true)) => v / 100.0,
            Some((v, false)) => v,
            None => 0.0,
        };
        let color_str = eval_svg_str(stop.has_stop_color(), stop.stop_color(), state, frame);
        let stop_op = eval_svg_num(stop.has_stop_opacity(), stop.stop_opacity(), state, frame, 1.0)
            .clamp(0.0, 1.0);
        let argb = if color_str.trim().is_empty() {
            0xFF00_0000
        } else {
            parse_css_color_argb(&color_str).unwrap_or(0xFF00_0000)
        };
        // Offsets are clamped and forced monotonic, as SVG requires.
        let prev = stops.last().map(|s| s.0).unwrap_or(0.0);
        stops.push((
            offset.clamp(0.0, 1.0).max(prev),
            scale_argb_alpha(argb, stop_op * fill_opacity),
        ));
    }
    stops
}

pub(crate) fn extract_url_id(s: &str) -> Option<&str> {
    let trimmed = s.trim();
    if let Some(inner) = trimmed.strip_prefix("url(").and_then(|r| r.strip_suffix(')')) {
        let clean = inner.trim().trim_matches(|c| c == '\'' || c == '"');
        return clean.strip_prefix('#').or(Some(clean));
    }
    trimmed.strip_prefix('#')
}

/// The paint server id of a `fill` / `stroke` value: only the `url(#id)` form. Unlike
/// `clip-path`, a bare `#...` paint is a hex color (`#3b82f6`), not a reference.
pub(crate) fn extract_paint_url_id(s: &str) -> Option<&str> {
    let trimmed = s.trim();
    trimmed.strip_prefix("url(")?;
    extract_url_id(trimmed)
}

pub(crate) fn parse_view_box(vb: &str) -> Option<(f32, f32, f32, f32)> {
    let mut scanner = SvgPathScanner::new(vb);
    Some((
        scanner.next_number()?,
        scanner.next_number()?,
        scanner.next_number()?,
        scanner.next_number()?,
    ))
}

/// Maps the `viewBox` onto the target size per `preserveAspectRatio`
/// (`none`, or `x{Min,Mid,Max}Y{Min,Mid,Max}` with `meet` / `slice`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_view_box_transform(
    enc: &mut Canvas2DEncoder,
    vb_x: f32,
    vb_y: f32,
    vb_w: f32,
    vb_h: f32,
    target_w: f32,
    target_h: f32,
    preserve_aspect_ratio: &str,
) {
    let sx = target_w / vb_w;
    let sy = target_h / vb_h;
    let lower = preserve_aspect_ratio.trim().to_ascii_lowercase();
    let mut words = lower.split_whitespace().filter(|w| *w != "defer");
    let align = words.next().unwrap_or("xmidymid");
    let is_slice = words.next() == Some("slice");
    if align == "none" {
        enc.scale(sx, sy);
        enc.translate(-vb_x, -vb_y);
        return;
    }
    let ax = if align.contains("xmin") {
        0.0
    } else if align.contains("xmax") {
        1.0
    } else {
        0.5
    };
    let ay = if align.contains("ymin") {
        0.0
    } else if align.contains("ymax") {
        1.0
    } else {
        0.5
    };
    let scale = if is_slice { sx.max(sy) } else { sx.min(sy) };
    let tx = (target_w - vb_w * scale) * ax - vb_x * scale;
    let ty = (target_h - vb_h * scale) * ay - vb_y * scale;
    enc.translate(tx, ty);
    enc.scale(scale, scale);
}

/// Multiplies two 2D affine matrices `[a, b, c, d, e, f]` (canvas order): the result maps a
/// point through `rhs` first, then `lhs`.
fn affine_mul(lhs: [f32; 6], rhs: [f32; 6]) -> [f32; 6] {
    [
        lhs[0] * rhs[0] + lhs[2] * rhs[1],
        lhs[1] * rhs[0] + lhs[3] * rhs[1],
        lhs[0] * rhs[2] + lhs[2] * rhs[3],
        lhs[1] * rhs[2] + lhs[3] * rhs[3],
        lhs[0] * rhs[4] + lhs[2] * rhs[5] + lhs[4],
        lhs[1] * rhs[4] + lhs[3] * rhs[5] + lhs[5],
    ]
}

/// Maps `(x, y)` through `m`; the identity when `m` is `None`.
pub(crate) fn apply_affine(m: Option<[f32; 6]>, x: f32, y: f32) -> (f32, f32) {
    match m {
        Some(m) => (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]),
        None => (x, y),
    }
}

/// An SVG `transform` list (`translate`, `scale`, `rotate`, `skewX`, `skewY`, `matrix`) as one
/// affine matrix, the same composition [`apply_svg_transform_str`] applies to the encoder, or
/// `None` when the list is empty, unparsable, or non-finite (rendered untransformed).
pub(crate) fn parse_svg_transform_matrix(tf: &str) -> Option<[f32; 6]> {
    let mut m = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut any = false;
    let mut rest = tf.trim();
    while let Some(open_idx) = rest.find('(') {
        let name = rest[..open_idx].trim().trim_start_matches(',').trim().to_ascii_lowercase();
        let after_open = &rest[open_idx + 1..];
        let close_idx = after_open.find(')')?;
        let mut scanner = SvgPathScanner::new(&after_open[..close_idx]);
        let mut nums = Vec::with_capacity(6);
        while let Some(n) = scanner.next_number() {
            nums.push(n);
        }
        let step = match name.as_str() {
            "translate" if !nums.is_empty() => {
                Some([1.0, 0.0, 0.0, 1.0, nums[0], nums.get(1).copied().unwrap_or(0.0)])
            }
            "scale" if !nums.is_empty() => {
                let sy = nums.get(1).copied().unwrap_or(nums[0]);
                Some([nums[0], 0.0, 0.0, sy, 0.0, 0.0])
            }
            "rotate" if !nums.is_empty() => {
                let (s, c) = nums[0].to_radians().sin_cos();
                let rot = [c, s, -s, c, 0.0, 0.0];
                if nums.len() >= 3 {
                    let to = [1.0, 0.0, 0.0, 1.0, nums[1], nums[2]];
                    let back = [1.0, 0.0, 0.0, 1.0, -nums[1], -nums[2]];
                    Some(affine_mul(affine_mul(to, rot), back))
                } else {
                    Some(rot)
                }
            }
            "skewx" if !nums.is_empty() => {
                Some([1.0, 0.0, nums[0].to_radians().tan(), 1.0, 0.0, 0.0])
            }
            "skewy" if !nums.is_empty() => {
                Some([1.0, nums[0].to_radians().tan(), 0.0, 1.0, 0.0, 0.0])
            }
            "matrix" if nums.len() >= 6 => {
                Some([nums[0], nums[1], nums[2], nums[3], nums[4], nums[5]])
            }
            _ => None,
        };
        if let Some(step) = step {
            m = affine_mul(m, step);
            any = true;
        }
        rest = after_open[close_idx + 1..].trim();
    }
    (any && m.iter().all(|v| v.is_finite())).then_some(m)
}

pub(crate) fn apply_svg_transform_str(enc: &mut Canvas2DEncoder, tf: &str) {
    let mut rest = tf.trim();
    while let Some(open_idx) = rest.find('(') {
        let name = rest[..open_idx].trim().to_ascii_lowercase();
        let after_open = &rest[open_idx + 1..];
        let Some(close_idx) = after_open.find(')') else {
            break;
        };
        let args_str = &after_open[..close_idx];
        let mut scanner = SvgPathScanner::new(args_str);
        let mut nums = Vec::with_capacity(6);
        while let Some(n) = scanner.next_number() {
            nums.push(n);
        }
        match name.as_str() {
            "translate" if !nums.is_empty() => {
                enc.translate(nums[0], nums.get(1).copied().unwrap_or(0.0));
            }
            "scale" if !nums.is_empty() => {
                let sx = nums[0];
                let sy = nums.get(1).copied().unwrap_or(sx);
                enc.scale(sx, sy);
            }
            "rotate" if !nums.is_empty() => {
                let rad = nums[0].to_radians();
                if nums.len() >= 3 {
                    enc.translate(nums[1], nums[2]);
                    enc.rotate(rad);
                    enc.translate(-nums[1], -nums[2]);
                } else {
                    enc.rotate(rad);
                }
            }
            "skewx" if !nums.is_empty() => {
                enc.transform(1.0, 0.0, nums[0].to_radians().tan(), 1.0, 0.0, 0.0);
            }
            "skewy" if !nums.is_empty() => {
                enc.transform(1.0, nums[0].to_radians().tan(), 0.0, 1.0, 0.0, 0.0);
            }
            "matrix" if nums.len() >= 6 => {
                enc.transform(nums[0], nums[1], nums[2], nums[3], nums[4], nums[5]);
            }
            _ => {}
        }
        rest = after_open[close_idx + 1..].trim();
    }
}

/// The animated value of one numeric attribute this frame: an optional
/// replacement (the last non-additive `<animate>`), plus the sum of every
/// later `additive="sum"` animation, which SMIL adds to the underlying value.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SmilScalar {
    pub(crate) replace: Option<f32>,
    pub(crate) add: f32,
}

pub(crate) type SmilScalars = HashMap<String, SmilScalar>;

pub(crate) fn resolve_svg_num(
    attr: &str,
    has_expr: bool,
    expr: ProtoExprView<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    smil_scalars: &SmilScalars,
    default: f32,
) -> f32 {
    match smil_scalars.get(attr) {
        Some(SmilScalar { replace: Some(v), add }) => v + add,
        Some(SmilScalar { replace: None, add }) => {
            eval_svg_num(has_expr, expr, state, frame, default) + add
        }
        None => eval_svg_num(has_expr, expr, state, frame, default),
    }
}

pub(crate) fn eval_svg_num(
    has_expr: bool,
    expr: ProtoExprView<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    default: f32,
) -> f32 {
    if !has_expr {
        return default;
    }
    match eval_expr_with_frame(Some(expr), state, frame) {
        EvaluatedValue::Number(d) if d.is_finite() => d as f32,
        EvaluatedValue::String(s) => s
            .trim()
            .trim_end_matches("px")
            .trim_end_matches('%')
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .unwrap_or(default),
        _ => default,
    }
}

pub(crate) fn eval_svg_str(
    has_expr: bool,
    expr: ProtoExprView<'_>,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
) -> String {
    if !has_expr {
        return String::new();
    }
    match eval_expr_with_frame(Some(expr), state, frame) {
        EvaluatedValue::Null => String::new(),
        other => other.coerce_to_string(),
    }
}

// -----------------------------------------------------------------------------
// SMIL Interpolation Helpers
// -----------------------------------------------------------------------------

pub(crate) fn compute_smil_progress_with_freeze(
    anim: SvgElementView<'_>,
    t_ms: f64,
    force_freeze: bool,
) -> Option<f32> {
    let dur = anim.dur_ms() as f64;
    if dur <= 0.0 || !t_ms.is_finite() {
        return None;
    }
    let begin = anim.begin_ms() as f64;
    let elapsed = t_ms - begin;
    if elapsed < 0.0 {
        return None;
    }
    // Both compilers emit `-1` for `repeatCount="indefinite"`; an absent
    // attribute is the proto default `0`, which SMIL defines as one play.
    let raw_repeat = anim.repeat_count() as f64;
    let repeat_count = if raw_repeat < 0.0 {
        f64::INFINITY
    } else if raw_repeat == 0.0 || !raw_repeat.is_finite() {
        1.0
    } else {
        raw_repeat
    };
    let cycle = elapsed / dur;
    if cycle >= repeat_count {
        if anim.freeze_on_end() || force_freeze {
            // Frozen at the active end: a fractional count ends mid-cycle.
            let end_fract = repeat_count.fract();
            return Some(if end_fract > 0.0 { end_fract as f32 } else { 1.0 });
        }
        return None;
    }
    Some(cycle.fract() as f32)
}

/// Resolves `progress` (0..=1 within the simple duration) to a
/// `(from_index, to_index, local_t)` triple.
///
/// `paced_lengths` holds the distance between consecutive values; it is only
/// consulted for `calcMode="paced"` and, when absent (non-numeric values),
/// paced falls back to linear.
pub(crate) fn resolve_smil_segment(
    anim: SvgElementView<'_>,
    n_values: usize,
    progress: f32,
    paced_lengths: Option<&[f32]>,
) -> (usize, usize, f32) {
    if n_values <= 1 {
        return (0, 0, 0.0);
    }
    let key_times = anim.key_times();
    let has_key_times = key_times.len() == n_values;
    if anim.calc_mode() == SvgCalcMode::Discrete {
        let idx = if has_key_times {
            // The last value whose key time has been reached.
            (0..n_values)
                .rev()
                .find(|&i| key_times.get(i).is_some_and(|kt| progress >= kt))
                .unwrap_or(0)
        } else {
            ((progress * (n_values as f32)).floor() as usize).min(n_values - 1)
        };
        return (idx, idx, 0.0);
    }

    let n_segs = n_values - 1;
    let paced = if anim.calc_mode() == SvgCalcMode::Paced {
        paced_lengths.filter(|l| l.len() == n_segs && l.iter().sum::<f32>() > 1e-6)
    } else {
        None
    };
    let (seg_idx, mut local_t) = if let Some(lengths) = paced {
        // Paced ignores keyTimes: each segment's share of the duration is
        // proportional to its length.
        let total: f32 = lengths.iter().sum();
        let target = progress.clamp(0.0, 1.0) * total;
        let mut acc = 0.0_f32;
        let mut found = (n_segs - 1, 1.0_f32);
        for (i, &len) in lengths.iter().enumerate() {
            if target <= acc + len || i == n_segs - 1 {
                let lt = if len > 1e-6 { (target - acc) / len } else { 1.0 };
                found = (i, lt.clamp(0.0, 1.0));
                break;
            }
            acc += len;
        }
        found
    } else if has_key_times {
        let mut found = n_segs - 1;
        let mut lt = 1.0_f32;
        for i in 0..n_segs {
            let kt0 = key_times.get(i).unwrap_or(0.0);
            let kt1 = key_times.get(i + 1).unwrap_or(1.0);
            if progress >= kt0 && progress <= kt1 {
                found = i;
                let span = (kt1 - kt0).max(1e-6);
                lt = ((progress - kt0) / span).clamp(0.0, 1.0);
                break;
            }
        }
        (found, lt)
    } else {
        let scaled = progress * (n_segs as f32);
        let idx = (scaled.floor() as usize).min(n_segs - 1);
        let lt = (scaled - (idx as f32)).clamp(0.0, 1.0);
        (idx, lt)
    };

    if anim.calc_mode() == SvgCalcMode::Spline {
        if let Some(spline_view) = anim.key_splines().get(seg_idx) {
            if let Ok(spline_str) = spline_view.to_str() {
                local_t = eval_cubic_bezier_spline(spline_str, local_t);
            }
        }
    }

    (seg_idx, seg_idx + 1, local_t)
}

/// Parses an SMIL numeric value, accepting an optional `px` suffix.
pub(crate) fn parse_smil_number(s: &str) -> Option<f32> {
    let v = s.trim().trim_end_matches("px").trim().parse::<f32>().ok()?;
    v.is_finite().then_some(v)
}

/// The static (non-animated) value of animatable attribute `attr` on `el`, as
/// authored. A `to`-only SMIL animation lowers to `values = ["", to]`; the
/// empty entry means this underlying value.
pub(crate) fn svg_base_attr_str(
    el: SvgElementView<'_>,
    attr: &str,
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
) -> Option<String> {
    let (has, expr) = match attr {
        "x" => (el.has_x(), el.x()),
        "y" => (el.has_y(), el.y()),
        "width" => (el.has_width(), el.width()),
        "height" => (el.has_height(), el.height()),
        "x1" => (el.has_x1(), el.x1()),
        "y1" => (el.has_y1(), el.y1()),
        "x2" => (el.has_x2(), el.x2()),
        "y2" => (el.has_y2(), el.y2()),
        "cx" => (el.has_cx(), el.cx()),
        "cy" => (el.has_cy(), el.cy()),
        "r" => (el.has_r(), el.r()),
        "rx" => (el.has_rx(), el.rx()),
        "ry" => (el.has_ry(), el.ry()),
        "d" => (el.has_d(), el.d()),
        "points" => (el.has_points(), el.points()),
        "fill" => (el.has_fill(), el.fill()),
        "stroke" => (el.has_stroke(), el.stroke()),
        "stroke-width" | "strokeWidth" => (el.has_stroke_width(), el.stroke_width()),
        "stroke-dashoffset" | "strokeDashoffset" => {
            (el.has_stroke_dashoffset(), el.stroke_dashoffset())
        }
        "opacity" => (el.has_opacity(), el.opacity()),
        "fill-opacity" | "fillOpacity" => (el.has_fill_opacity(), el.fill_opacity()),
        "stroke-opacity" | "strokeOpacity" => (el.has_stroke_opacity(), el.stroke_opacity()),
        "font-size" | "fontSize" => (el.has_font_size(), el.font_size()),
        "transform" => (el.has_transform(), el.transform()),
        _ => return None,
    };
    let s = eval_svg_str(has, expr, state, frame);
    (!s.trim().is_empty()).then_some(s)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SvgMorphToken {
    Command(u8),
    ArcFlag(bool),
    Number(f32),
}

/// Tokenizes an SVG path `d` string or a numeric list (`points`, `stroke-dasharray`)
/// into a stream of commands, arc flags, and numbers for morph interpolation.
pub(crate) fn tokenize_svg_morph(s: &str) -> Option<Vec<SvgMorphToken>> {
    let mut scanner = SvgPathScanner::new(s);
    scanner.skip_ws_and_commas();
    if scanner.is_eof() {
        return None;
    }
    let mut out = Vec::with_capacity(16);
    if let Some(first_cmd) = scanner.consume_command() {
        let mut cmd = first_cmd;
        loop {
            out.push(SvgMorphToken::Command(cmd));
            if matches!(cmd, b'Z' | b'z') {
                if let Some(next_cmd) = scanner.consume_command() {
                    cmd = next_cmd;
                    continue;
                }
                break;
            }
            let mut read_any_tuple = false;
            loop {
                scanner.skip_ws_and_commas();
                if scanner.is_eof() {
                    break;
                }
                if let Some(next_cmd) = scanner.consume_command() {
                    cmd = next_cmd;
                    // Continue outer loop with `next_cmd`.
                    read_any_tuple = true;
                    break;
                }
                match cmd {
                    b'H' | b'h' | b'V' | b'v' => {
                        let n = scanner.next_number()?;
                        if !n.is_finite() {
                            return None;
                        }
                        out.push(SvgMorphToken::Number(n));
                    }
                    b'M' | b'm' | b'L' | b'l' | b'T' | b't' => {
                        for _ in 0..2 {
                            let n = scanner.next_number()?;
                            if !n.is_finite() {
                                return None;
                            }
                            out.push(SvgMorphToken::Number(n));
                        }
                    }
                    b'S' | b's' | b'Q' | b'q' => {
                        for _ in 0..4 {
                            let n = scanner.next_number()?;
                            if !n.is_finite() {
                                return None;
                            }
                            out.push(SvgMorphToken::Number(n));
                        }
                    }
                    b'C' | b'c' => {
                        for _ in 0..6 {
                            let n = scanner.next_number()?;
                            if !n.is_finite() {
                                return None;
                            }
                            out.push(SvgMorphToken::Number(n));
                        }
                    }
                    b'A' | b'a' => {
                        for _ in 0..3 {
                            let n = scanner.next_number()?;
                            if !n.is_finite() {
                                return None;
                            }
                            out.push(SvgMorphToken::Number(n));
                        }
                        out.push(SvgMorphToken::ArcFlag(scanner.next_arc_flag()?));
                        out.push(SvgMorphToken::ArcFlag(scanner.next_arc_flag()?));
                        for _ in 0..2 {
                            let n = scanner.next_number()?;
                            if !n.is_finite() {
                                return None;
                            }
                            out.push(SvgMorphToken::Number(n));
                        }
                    }
                    _ => return None,
                }
                read_any_tuple = true;
                scanner.skip_ws_and_commas();
                if scanner.is_eof() {
                    return Some(out);
                }
                if let Some(next_cmd) = scanner.consume_command() {
                    cmd = next_cmd;
                    break;
                }
            }
            if !read_any_tuple || scanner.is_eof() {
                break;
            }
        }
        scanner.skip_ws_and_commas();
        if !scanner.is_eof() {
            return None;
        }
        Some(out)
    } else {
        while let Some(n) = scanner.next_number() {
            if !n.is_finite() {
                return None;
            }
            out.push(SvgMorphToken::Number(n));
        }
        scanner.skip_ws_and_commas();
        if !scanner.is_eof() || out.len() < 2 {
            return None;
        }
        Some(out)
    }
}

pub(crate) fn push_morph_number(buf: &mut String, v: f32) {
    let rounded = v.round();
    if (v - rounded).abs() < 1e-4 {
        use std::fmt::Write;
        let _ = write!(buf, "{}", rounded as i64);
    } else {
        let s = format!("{:.4}", v);
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        buf.push_str(if trimmed.is_empty() || trimmed == "-0" { "0" } else { trimmed });
    }
}

/// Linearly interpolates two SVG path `d` strings or coordinate lists (`points`)
/// when their command sequence and argument counts match (STATE_SEMANTICS.md §16).
pub fn interpolate_svg_path_or_points(s0: &str, s1: &str, t: f32) -> Option<String> {
    let t0 = tokenize_svg_morph(s0)?;
    let t1 = tokenize_svg_morph(s1)?;
    if t0.len() != t1.len() || t0.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(s0.len().max(s1.len()) + 8);
    for (a, b) in t0.iter().zip(t1.iter()) {
        if !out.is_empty() {
            out.push(' ');
        }
        match (*a, *b) {
            (SvgMorphToken::Command(c0), SvgMorphToken::Command(c1)) if c0 == c1 => {
                out.push(c0 as char);
            }
            (SvgMorphToken::ArcFlag(f0), SvgMorphToken::ArcFlag(f1)) => {
                let f = if t < 0.5 { f0 } else { f1 };
                out.push(if f { '1' } else { '0' });
            }
            (SvgMorphToken::Number(n0), SvgMorphToken::Number(n1)) => {
                push_morph_number(&mut out, n0 + (n1 - n0) * t);
            }
            _ => return None,
        }
    }
    Some(out)
}

pub(crate) fn eval_smil_animate_string_with_freeze(
    anim: SvgElementView<'_>,
    t_ms: f64,
    force_freeze: bool,
    base: impl Fn() -> Option<String>,
) -> Option<String> {
    let progress = compute_smil_progress_with_freeze(anim, t_ms, force_freeze)?;
    let mut base_cache: Option<Option<String>> = None;
    let mut resolve_empty = |s: String| -> Option<String> {
        if !s.is_empty() {
            return Some(s);
        }
        base_cache.get_or_insert_with(&base).clone()
    };
    let vals: Vec<String> = anim
        .values()
        .iter()
        .filter_map(|v| v.to_str().ok().map(|s| s.trim().to_string()))
        .map(&mut resolve_empty)
        .collect::<Option<Vec<String>>>()?;
    if vals.is_empty() {
        return None;
    }
    let nums: Option<Vec<f32>> = vals.iter().map(|v| parse_smil_number(v)).collect();
    let paced_lengths: Option<Vec<f32>> =
        nums.as_ref().map(|n| n.windows(2).map(|w| (w[1] - w[0]).abs()).collect());
    let (i0, i1, local_t) =
        resolve_smil_segment(anim, vals.len(), progress, paced_lengths.as_deref());
    if i0 == i1 || local_t <= 0.0 {
        return Some(vals[i0].clone());
    }
    if local_t >= 1.0 {
        return Some(vals[i1].clone());
    }
    // Numeric interpolation
    if let (Some(a), Some(b)) = (parse_smil_number(&vals[i0]), parse_smil_number(&vals[i1])) {
        return Some(format!("{}", a + (b - a) * local_t));
    }
    // Color interpolation
    if let (Some(ca), Some(cb)) = (parse_css_color_argb(&vals[i0]), parse_css_color_argb(&vals[i1]))
    {
        let lerp_u8 = |shift: u32| -> u8 {
            let va = ((ca >> shift) & 0xFF) as f32;
            let vb = ((cb >> shift) & 0xFF) as f32;
            (va + (vb - va) * local_t).round().clamp(0.0, 255.0) as u8
        };
        let a = lerp_u8(24);
        let r = lerp_u8(16);
        let g = lerp_u8(8);
        let b = lerp_u8(0);
        return Some(format!("#{:02x}{:02x}{:02x}{:02x}", r, g, b, a));
    }
    // SVG path `d` and `<polyline>` / `<polygon>` `points` coordinate-stream morphing
    if let Some(morphed) = interpolate_svg_path_or_points(&vals[i0], &vals[i1], local_t) {
        return Some(morphed);
    }
    Some(vals[if local_t < 0.5 { i0 } else { i1 }].clone())
}

pub(crate) fn eval_smil_animate_transform_with_freeze(
    anim: SvgElementView<'_>,
    t_ms: f64,
    force_freeze: bool,
) -> Option<[f32; 3]> {
    let progress = compute_smil_progress_with_freeze(anim, t_ms, force_freeze)?;
    let is_scale = anim.transform_type() == SvgTransformType::Scale;
    let vals: Vec<[f32; 3]> = anim
        .values()
        .iter()
        .filter_map(|v| v.to_str().ok())
        .map(|s| {
            let (mut v, count) = parse_triple_f32(s);
            // `scale(s)` means `scale(s, s)`.
            if is_scale && count == 1 {
                v[1] = v[0];
            }
            v
        })
        .collect();
    if vals.is_empty() {
        return None;
    }
    let paced_lengths: Vec<f32> = vals
        .windows(2)
        .map(|w| {
            let (dx, dy, dz) = (w[1][0] - w[0][0], w[1][1] - w[0][1], w[1][2] - w[0][2]);
            // Rotate is paced by angle only; the center is not a distance.
            if anim.transform_type() == SvgTransformType::Rotate {
                dx.abs()
            } else {
                (dx * dx + dy * dy + dz * dz).sqrt()
            }
        })
        .collect();
    let (i0, i1, local_t) = resolve_smil_segment(anim, vals.len(), progress, Some(&paced_lengths));
    let a = vals[i0];
    let b = vals[i1];
    Some([
        a[0] + (b[0] - a[0]) * local_t,
        a[1] + (b[1] - a[1]) * local_t,
        a[2] + (b[2] - a[2]) * local_t,
    ])
}

/// Parses up to three numbers (missing ones are `0`) and returns how many were
/// present.
pub(crate) fn parse_triple_f32(s: &str) -> ([f32; 3], usize) {
    let mut scanner = SvgPathScanner::new(s);
    let mut out = [0.0_f32; 3];
    let mut count = 0;
    while count < 3 {
        match scanner.next_number() {
            Some(n) if n.is_finite() => {
                out[count] = n;
                count += 1;
            }
            _ => break,
        }
    }
    (out, count)
}

pub(crate) fn eval_cubic_bezier_spline(spline_str: &str, x: f32) -> f32 {
    let mut scanner = SvgPathScanner::new(spline_str);
    let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
        scanner.next_number(),
        scanner.next_number(),
        scanner.next_number(),
        scanner.next_number(),
    ) else {
        return x;
    };
    // Solve B_x(t) = x via Newton-Raphson (6 iterations).
    let sample_curve = |p1: f32, p2: f32, t: f32| -> f32 {
        let inv = 1.0 - t;
        3.0 * inv * inv * t * p1 + 3.0 * inv * t * t * p2 + t * t * t
    };
    let sample_deriv = |p1: f32, p2: f32, t: f32| -> f32 {
        let inv = 1.0 - t;
        3.0 * inv * inv * p1 + 6.0 * inv * t * (p2 - p1) + 3.0 * t * t * (1.0 - p2)
    };
    let mut t = x.clamp(0.0, 1.0);
    for _ in 0..6 {
        let err = sample_curve(x1, x2, t) - x;
        if err.abs() < 1e-5 {
            break;
        }
        let d = sample_deriv(x1, x2, t);
        if d.abs() < 1e-6 {
            break;
        }
        t = (t - err / d).clamp(0.0, 1.0);
    }
    sample_curve(y1, y2, t).clamp(0.0, 1.0)
}

/// Affine mapping between an `<svg>` element's `viewBox` user space and its
/// rendered viewport box `(view_w, view_h)` (STATE_SEMANTICS.md §16.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SvgViewBoxTransform {
    pub scale_x: f32,
    pub scale_y: f32,
    pub translate_x: f32,
    pub translate_y: f32,
}

impl SvgViewBoxTransform {
    /// Computes the viewport transform matching [`apply_view_box_transform`].
    /// Falls back to the 1:1 identity transform when `view_box` is empty or has
    /// non-positive dimensions.
    pub fn from_view_box(
        view_box: &str,
        preserve_aspect_ratio: &str,
        view_w: f32,
        view_h: f32,
    ) -> Self {
        if !(view_w.is_finite() && view_h.is_finite() && view_w > 0.0 && view_h > 0.0) {
            return Self { scale_x: 1.0, scale_y: 1.0, translate_x: 0.0, translate_y: 0.0 };
        }
        let Some((vb_x, vb_y, vb_w, vb_h)) = parse_view_box(view_box) else {
            return Self { scale_x: 1.0, scale_y: 1.0, translate_x: 0.0, translate_y: 0.0 };
        };
        if !(vb_w.is_finite() && vb_h.is_finite() && vb_w > 0.0 && vb_h > 0.0) {
            return Self { scale_x: 1.0, scale_y: 1.0, translate_x: 0.0, translate_y: 0.0 };
        }
        let sx = view_w / vb_w;
        let sy = view_h / vb_h;
        let lower = preserve_aspect_ratio.trim().to_ascii_lowercase();
        let mut words = lower.split_whitespace().filter(|w| *w != "defer");
        let align = words.next().unwrap_or("xmidymid");
        let is_slice = words.next() == Some("slice");
        if align == "none" {
            return Self {
                scale_x: sx,
                scale_y: sy,
                translate_x: -vb_x * sx,
                translate_y: -vb_y * sy,
            };
        }
        let ax = if align.contains("xmin") {
            0.0
        } else if align.contains("xmax") {
            1.0
        } else {
            0.5
        };
        let ay = if align.contains("ymin") {
            0.0
        } else if align.contains("ymax") {
            1.0
        } else {
            0.5
        };
        let scale = if is_slice { sx.max(sy) } else { sx.min(sy) };
        Self {
            scale_x: scale,
            scale_y: scale,
            translate_x: (view_w - vb_w * scale) * ax - vb_x * scale,
            translate_y: (view_h - vb_h * scale) * ay - vb_y * scale,
        }
    }

    /// Maps a viewport-local point `(vx, vy)` back into SVG `viewBox` space.
    pub fn to_svg_point(&self, vx: f32, vy: f32) -> Option<(f32, f32)> {
        if !(self.scale_x > 0.0 && self.scale_y > 0.0) {
            return None;
        }
        Some(((vx - self.translate_x) / self.scale_x, (vy - self.translate_y) / self.scale_y))
    }

    /// Maps an SVG `viewBox` rectangle `(x, y, w, h)` to viewport coordinates.
    pub fn to_view_rect(&self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
        (
            self.translate_x + x * self.scale_x,
            self.translate_y + y * self.scale_y,
            w * self.scale_x,
            h * self.scale_y,
        )
    }
}

/// Whether `(sx, sy)` hits a region with rectangle `(x, y, w, h)` and outline
/// `polygon` / `stroke_slop` (STATE_SEMANTICS.md §16.1), and if so its area.
#[allow(clippy::too_many_arguments)]
pub fn svg_hit_region_area_at(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    polygon: &[f32],
    stroke_slop: f32,
    sx: f32,
    sy: f32,
) -> Option<f32> {
    if !(w > 0.0 && h > 0.0 && sx >= x && sx <= x + w && sy >= y && sy <= y + h) {
        return None;
    }
    let n = polygon.len();
    let (inside, area) = if stroke_slop > 0.0 && n >= 4 && n & 1 == 0 {
        let slop2 = stroke_slop * stroke_slop;
        let mut near = false;
        let mut length = 0.0;
        for s in polygon.windows(4).step_by(2) {
            let (x1, y1, dx, dy) = (s[0], s[1], s[2] - s[0], s[3] - s[1]);
            let len2 = dx * dx + dy * dy;
            length += len2.sqrt();
            let t = if len2 > 0.0 {
                (((sx - x1) * dx + (sy - y1) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (qx, qy) = (x1 + t * dx - sx, y1 + t * dy - sy);
            near |= qx * qx + qy * qy <= slop2;
        }
        (near, length * 2.0 * stroke_slop)
    } else if (stroke_slop.is_nan() || stroke_slop <= 0.0) && n >= 6 && n & 1 == 0 {
        let (mut inside, mut twice, mut j) = (false, 0.0, n - 2);
        for i in (0..n).step_by(2) {
            let (xi, yi, xj, yj) = (polygon[i], polygon[i + 1], polygon[j], polygon[j + 1]);
            if (yi > sy) != (yj > sy) && sx < (xj - xi) * (sy - yi) / (yj - yi) + xi {
                inside = !inside;
            }
            twice += xj * yi - xi * yj;
            j = i;
        }
        (inside, (twice / 2.0).abs())
    } else {
        (true, 0.0)
    };
    inside.then_some(if area > 0.0 { area } else { w * h })
}

/// A hit region's tap rank (STATE_SEMANTICS.md §16.1): 0 for nodes and the
/// like, 1 for `"edge"`, 2 for `"subgraph"`; lower wins.
pub fn svg_hit_region_rank(kind: &str) -> u8 {
    let kind = kind.trim();
    if kind.eq_ignore_ascii_case("edge") {
        1
    } else if kind.eq_ignore_ascii_case("subgraph") {
        2
    } else {
        0
    }
}

/// Resolves the hit region index at viewport-local coordinates `(vx, vy)` on
/// `root` per STATE_SEMANTICS.md §16.1: nodes beat edges beat subgraphs,
/// smaller area (of the outline when there is one) beats larger, and ties
/// break in favor of the later region index.
pub fn hit_test_svg_element(
    root: SvgElementView<'_>,
    view_w: f32,
    view_h: f32,
    vx: f32,
    vy: f32,
) -> Option<usize> {
    let regions = root.hit_regions();
    if regions.is_empty() {
        return None;
    }
    let vb = root.view_box().to_str().unwrap_or_default();
    let par = root.preserve_aspect_ratio().to_str().unwrap_or_default();
    let xf = SvgViewBoxTransform::from_view_box(vb, par, view_w, view_h);
    let (sx, sy) = xf.to_svg_point(vx, vy)?;
    let mut best: Option<(u8, f32, usize)> = None;
    for (idx, region) in regions.iter().enumerate() {
        let polygon: Vec<f32> = region.polygon().iter().collect();
        let Some(area) = svg_hit_region_area_at(
            region.x(),
            region.y(),
            region.width(),
            region.height(),
            &polygon,
            region.stroke_slop(),
            sx,
            sy,
        ) else {
            continue;
        };
        let rank = svg_hit_region_rank(region.kind().to_str().unwrap_or(""));
        let wins = match best {
            None => true,
            Some((best_rank, best_area, _)) => {
                if rank != best_rank {
                    rank < best_rank
                } else {
                    area <= best_area
                }
            }
        };
        if wins {
            best = Some((rank, area, idx));
        }
    }
    best.map(|(_, _, idx)| idx)
}
