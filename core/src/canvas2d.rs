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

//! `AE2D` 28-opcode binary 2D display list encoder, W3C SVG path parser,
//! SMIL `<animate>` / `<animateTransform>` interpolator, and unified
//! `SvgElementView` -> `AE2D` compiler.
//!
//! Both enhanced `<svg>` and immediate-mode `<canvas>` produce the same
//! compact `AE2D` binary command stream so iOS (`CGContext`) and Android
//! (`android.graphics.Canvas`) share a single zero-allocation native renderer.

use crate::ast_evaluator::{eval_expr_with_frame, CelFrameContext, EvaluatedValue};
use crate::constants::{
    CANVAS_MAX_DASH_ENTRIES, CANVAS_MAX_GRADIENT_STOPS, SECURITY_CANVAS_MAX_BYTES,
    SECURITY_CANVAS_MAX_COMMANDS, SECURITY_CANVAS_MAX_COST, SECURITY_CANVAS_MAX_GRADIENTS,
    SECURITY_CANVAS_MAX_SAVE_DEPTH, SECURITY_SVG_MAX_ANIMATIONS, SECURITY_SVG_MAX_DEPTH,
    SECURITY_SVG_MAX_SCENE_CHUNKS, SECURITY_SVG_MAX_SCENE_CHUNKS_UNTRUSTED,
    SECURITY_SVG_MAX_SCENE_COST,
};
use crate::layout_rust_proto::{
    SvgCalcMode, SvgElementType, SvgElementView, SvgStrokeLinecap, SvgStrokeLinejoin,
    SvgTransformType,
};
use crate::{ProtoExprView, StateStore};
use std::collections::HashMap;
use std::sync::Arc;

/// Magic header bytes for the `AE2D` display list format.
pub const AE2D_MAGIC: [u8; 4] = *b"AE2D";
/// Format version `1`.
pub const AE2D_VERSION: u16 = 1;
/// Header length in bytes (`magic: 4`, `version: 2`, `flags: 2`, `command_count: 4`).
pub const AE2D_HEADER_BYTES: usize = 12;
/// Header `flags` bit set when the frame hit `SECURITY_CANVAS_MAX_COMMANDS` or
/// `SECURITY_CANVAS_MAX_BYTES` and later commands were dropped. The commands
/// that were recorded are still well-formed and renderable.
pub const AE2D_FLAG_FRAME_TRUNCATED: u16 = 0x0001;
/// Header `flags` bit set when a finite `<svg>` animation has reached the end
/// of its active range (`progress_end` for forward playback, `progress_start`
/// for reverse playback) or when scrubbed `progress` reaches the end of the
/// active range (STATE_SEMANTICS.md §16).
pub const AE2D_FLAG_ANIMATION_COMPLETED: u16 = 0x0002;
/// Header `flags` bit set when an `<svg>` animation is actively playing on the
/// wall-clock timeline. The upper byte `(flags >> 8) as u8` encodes the
/// effective normalized progress in `0..=200` (`progress * 200.0`).
pub const AE2D_FLAG_ANIMATION_PLAYING: u16 = 0x0004;
/// Header `flags` bit set when an `<svg>`'s `playback_state` is `"stopped"`.
/// Clients reset their playback clock to 0 on this bit, so a later `"playing"`
/// restarts from the start of the active range instead of resuming
/// (STATE_SEMANTICS.md §16).
pub const AE2D_FLAG_ANIMATION_STOPPED: u16 = 0x0008;
/// Header `flags` bits 4..7: how many times a looping `<svg>`'s active range
/// has finished, modulo 16. Clients fire `onAnimationComplete` whenever it
/// changes (a looping animation completes at the end of every loop).
pub const AE2D_ANIMATION_LOOP_SHIFT: u16 = 4;
pub const AE2D_ANIMATION_LOOP_MASK: u16 = 0x00F0;

// -----------------------------------------------------------------------------
// Opcode Constants (28 total)
// -----------------------------------------------------------------------------

pub const OP_SAVE: u8 = 0x01;
pub const OP_RESTORE: u8 = 0x02;
pub const OP_TRANSFORM: u8 = 0x03;
pub const OP_TRANSLATE: u8 = 0x04;
pub const OP_ROTATE: u8 = 0x05;
pub const OP_SCALE: u8 = 0x06;
pub const OP_SET_GLOBAL_ALPHA: u8 = 0x07;
pub const OP_SET_BLEND_MODE: u8 = 0x08;

pub const OP_SET_FILL_COLOR: u8 = 0x10;
pub const OP_SET_STROKE_COLOR: u8 = 0x11;
pub const OP_SET_FILL_LINEAR_GRADIENT: u8 = 0x12;
pub const OP_SET_FILL_RADIAL_GRADIENT: u8 = 0x13;
pub const OP_SET_LINE_STYLE: u8 = 0x14;
pub const OP_SET_LINE_DASH: u8 = 0x15;
pub const OP_SET_SHADOW: u8 = 0x16;

pub const OP_BEGIN_PATH: u8 = 0x20;
pub const OP_MOVE_TO: u8 = 0x21;
pub const OP_LINE_TO: u8 = 0x22;
pub const OP_QUAD_TO: u8 = 0x23;
pub const OP_CUBIC_TO: u8 = 0x24;
pub const OP_ARC: u8 = 0x25;
pub const OP_CLOSE_PATH: u8 = 0x26;
pub const OP_FILL: u8 = 0x27;
pub const OP_STROKE: u8 = 0x28;
pub const OP_CLIP: u8 = 0x29;

pub const OP_CLEAR_RECT: u8 = 0x30;
pub const OP_FILL_RECT: u8 = 0x31;
pub const OP_STROKE_RECT: u8 = 0x32;
pub const OP_FILL_ROUND_RECT: u8 = 0x33;
pub const OP_FILL_TEXT: u8 = 0x34;

/// Gradient definition stored on `Canvas2DEncoder` when `ctx.createLinearGradient`
/// or `ctx.createRadialGradient` is called.
#[derive(Debug, Clone)]
pub enum CanvasGradientDef {
    Linear { x0: f32, y0: f32, x1: f32, y1: f32, stops: Vec<(f32, u32)> },
    Radial { x0: f32, y0: f32, r0: f32, x1: f32, y1: f32, r1: f32, stops: Vec<(f32, u32)> },
}

#[derive(Debug, Clone)]
pub(crate) struct SavedCanvasState {
    pub(crate) font: String,
    pub(crate) text_align: u8,
    pub(crate) text_baseline: u8,
    pub(crate) line_width: f32,
    pub(crate) line_cap: u8,
    pub(crate) line_join: u8,
    pub(crate) miter_limit: f32,
    pub(crate) shadow_blur: f32,
    pub(crate) shadow_dx: f32,
    pub(crate) shadow_dy: f32,
    pub(crate) shadow_color: u32,
    pub(crate) line_dash_offset: f32,
    pub(crate) line_dash: Vec<f32>,
    /// Current transform relative to the canvas's initial user space, as
    /// `[a, b, c, d, e, f]` (`x' = a*x + c*y + e`, `y' = b*x + d*y + f`).
    /// Decoders only support concatenation (`OP_TRANSFORM` concats), so the
    /// encoder needs this to express `setTransform` / `resetTransform`.
    pub(crate) ctm: [f64; 6],
}

impl Default for SavedCanvasState {
    fn default() -> Self {
        Self {
            font: "10px sans-serif".to_string(),
            text_align: 0,    // start / left
            text_baseline: 0, // alphabetic
            line_width: 1.0,
            line_cap: 0,  // butt
            line_join: 0, // miter
            miter_limit: 10.0,
            shadow_blur: 0.0,
            shadow_dx: 0.0,
            shadow_dy: 0.0,
            shadow_color: 0,
            line_dash_offset: 0.0,
            line_dash: Vec::new(),
            ctm: IDENTITY_MATRIX,
        }
    }
}

pub(crate) const IDENTITY_MATRIX: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m × n`: the transform that applies `n` first, then `m`.
#[inline]
pub(crate) fn mat_mul(m: &[f64; 6], n: &[f64; 6]) -> [f64; 6] {
    [
        m[0] * n[0] + m[2] * n[1],
        m[1] * n[0] + m[3] * n[1],
        m[0] * n[2] + m[2] * n[3],
        m[1] * n[2] + m[3] * n[3],
        m[0] * n[4] + m[2] * n[5] + m[4],
        m[1] * n[4] + m[3] * n[5] + m[5],
    ]
}

#[inline]
pub(crate) fn mat_invert(m: &[f64; 6]) -> Option<[f64; 6]> {
    let det = m[0] * m[3] - m[1] * m[2];
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let inv_det = 1.0 / det;
    let a = m[3] * inv_det;
    let b = -m[1] * inv_det;
    let c = -m[2] * inv_det;
    let d = m[0] * inv_det;
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

/// Canvas methods ignore calls with any non-finite numeric argument.
#[inline]
pub(crate) fn all_finite(vals: &[f32]) -> bool {
    vals.iter().all(|v| v.is_finite())
}

#[inline]
pub(crate) fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

/// Immediate-mode encoder for the `AE2D` binary display list format.
#[derive(Debug, Clone)]
pub struct Canvas2DEncoder {
    pub(crate) buf: Vec<u8>,
    pub(crate) command_count: u32,
    pub(crate) capped: bool,
    pub(crate) state: SavedCanvasState,
    pub(crate) state_stack: Vec<SavedCanvasState>,
    /// `save()` calls past `SECURITY_CANVAS_MAX_SAVE_DEPTH` that were dropped;
    /// the matching `restore()` calls are dropped too.
    pub(crate) dropped_saves: u32,
    pub(crate) gradients: Vec<CanvasGradientDef>,
    /// Local-space `[min_x, min_y, max_x, max_y]` of the points (including
    /// control points) added since the last `begin_path`; used to resolve
    /// SVG `objectBoundingBox` gradient units.
    pub(crate) path_bounds: Option<[f32; 4]>,
    pub(crate) path_length: f32,
    pub(crate) path_start: Option<[f32; 2]>,
    pub(crate) path_curr: Option<[f32; 2]>,
    pub(crate) animation_flags: u16,
    pub frame_measure_misses: u32,
    /// Raster cost of the list so far (see [`ListLimits`]).
    pub(crate) cost: u64,
    pub(crate) limits: ListLimits,
    /// Current path in canvas backing-store coordinates (post-CTM), backing
    /// `ctx.isPointInPath`.
    pub(crate) path_segs: Vec<crate::kernels_2d::PathSeg>,
}

/// Per-list caps. A command costs 1, plus 3 for an arc (flattened to
/// curves), 1 per glyph of text and 1 per gradient stop, so a list's cost is
/// never more than its byte size: the cost cap bounds raster work without
/// tightening what the byte cap already allows. `canvas2d_codec.ts` counts the
/// same way (`conformance/testdata/canvas_budget_corpus.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListLimits {
    pub commands: u32,
    pub bytes: usize,
    pub cost: u64,
}

impl ListLimits {
    /// Today's per-list caps, for immediate surfaces and each retained chunk.
    pub const DEFAULT: ListLimits = ListLimits {
        commands: SECURITY_CANVAS_MAX_COMMANDS,
        bytes: SECURITY_CANVAS_MAX_BYTES,
        cost: SECURITY_CANVAS_MAX_COST,
    };
}

/// A point to roll an encoder back to ([`Canvas2DEncoder::mark`]).
#[derive(Debug, Clone)]
pub(crate) struct EncoderMark {
    buf_len: usize,
    command_count: u32,
    cost: u64,
    state: SavedCanvasState,
    stack_len: usize,
    dropped_saves: u32,
    gradients_len: usize,
    path_segs_len: usize,
}

impl Default for Canvas2DEncoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Canvas2DEncoder {
    pub fn new() -> Self {
        let mut buf = Vec::with_capacity(1024);
        buf.extend_from_slice(&AE2D_MAGIC);
        buf.extend_from_slice(&AE2D_VERSION.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        Self {
            buf,
            command_count: 0,
            capped: false,
            state: SavedCanvasState::default(),
            state_stack: Vec::with_capacity(8),
            dropped_saves: 0,
            gradients: Vec::new(),
            path_bounds: None,
            path_length: 0.0,
            path_start: None,
            path_curr: None,
            animation_flags: 0,
            frame_measure_misses: 0,
            cost: 0,
            limits: ListLimits::DEFAULT,
            path_segs: Vec::new(),
        }
    }

    /// An encoder with caps other than [`ListLimits::DEFAULT`] (each clamped
    /// to the default; a retained chunk reserves room to close its groups).
    pub fn with_limits(limits: ListLimits) -> Self {
        let mut enc = Self::new();
        enc.limits = ListLimits {
            commands: limits.commands.min(SECURITY_CANVAS_MAX_COMMANDS),
            bytes: limits.bytes.min(SECURITY_CANVAS_MAX_BYTES),
            cost: limits.cost.min(SECURITY_CANVAS_MAX_COST),
        };
        enc
    }

    /// Raster cost so far.
    #[inline]
    pub fn cost(&self) -> u64 {
        self.cost
    }

    pub(crate) fn mark(&self) -> EncoderMark {
        EncoderMark {
            buf_len: self.buf.len(),
            command_count: self.command_count,
            cost: self.cost,
            state: self.state.clone(),
            stack_len: self.state_stack.len(),
            dropped_saves: self.dropped_saves,
            gradients_len: self.gradients.len(),
            path_segs_len: self.path_segs.len(),
        }
    }

    /// Drops everything emitted since `mark` and clears the cap. Only valid
    /// when no `restore` since `mark` popped below `mark`'s save depth.
    pub(crate) fn rollback(&mut self, mark: &EncoderMark) {
        self.buf.truncate(mark.buf_len);
        self.command_count = mark.command_count;
        self.cost = mark.cost;
        self.state = mark.state.clone();
        self.state_stack.truncate(mark.stack_len);
        self.dropped_saves = mark.dropped_saves;
        self.gradients.truncate(mark.gradients_len);
        self.path_segs.truncate(mark.path_segs_len);
        self.capped = false;
    }

    /// Raises the caps back to the defaults, so a chunk that reserved room can
    /// close its open groups after it filled.
    pub(crate) fn release_reserve(&mut self) {
        self.limits = ListLimits::DEFAULT;
        self.capped = false;
    }

    /// Resets the encoder in-place while reusing the underlying `Vec<u8>` capacity.
    pub fn clear_and_reset(&mut self) {
        self.buf.clear();
        self.buf.extend_from_slice(&AE2D_MAGIC);
        self.buf.extend_from_slice(&AE2D_VERSION.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes());
        self.buf.extend_from_slice(&0u32.to_le_bytes());
        self.command_count = 0;
        self.capped = false;
        self.state = SavedCanvasState::default();
        self.state_stack.clear();
        self.dropped_saves = 0;
        self.gradients.clear();
        self.path_bounds = None;
        self.path_length = 0.0;
        self.path_start = None;
        self.path_curr = None;
        self.animation_flags = 0;
        self.frame_measure_misses = 0;
        self.cost = 0;
        self.path_segs.clear();
    }

    /// Records the `<svg>` playback status into the `AE2D` header `flags` field.
    pub fn set_animation_status(
        &mut self,
        completed: bool,
        playing: bool,
        stopped: bool,
        loops: u32,
        progress: f32,
    ) {
        let mut flags = ((loops as u16) << AE2D_ANIMATION_LOOP_SHIFT) & AE2D_ANIMATION_LOOP_MASK;
        if completed {
            flags |= AE2D_FLAG_ANIMATION_COMPLETED;
        }
        if playing {
            flags |= AE2D_FLAG_ANIMATION_PLAYING;
        }
        if stopped {
            flags |= AE2D_FLAG_ANIMATION_STOPPED;
        }
        let q = (progress.clamp(0.0, 1.0) * 200.0).round().clamp(0.0, 200.0) as u16;
        flags |= q << 8;
        self.animation_flags = flags;
    }

    #[inline]
    pub fn command_count(&self) -> u32 {
        self.command_count
    }

    #[inline]
    pub fn is_capped(&self) -> bool {
        self.capped
    }

    #[inline]
    pub fn current_font(&self) -> &str {
        &self.state.font
    }

    pub fn set_font(&mut self, font: &str) {
        if !font.trim().is_empty() {
            self.state.font = font.trim().to_string();
        }
    }

    pub fn set_text_align_str(&mut self, align: &str) {
        self.state.text_align = match align.trim().to_ascii_lowercase().as_str() {
            "center" | "middle" => 1,
            "right" | "end" => 2,
            _ => 0,
        };
    }

    pub fn set_text_baseline_str(&mut self, baseline: &str) {
        self.state.text_baseline = match baseline.trim().to_ascii_lowercase().as_str() {
            "top" | "hanging" => 1,
            "middle" | "central" => 2,
            "bottom" | "ideographic" => 3,
            _ => 0,
        };
    }

    /// Patches the 4-byte `command_count` (and `flags`) in the header and
    /// returns the finished bytes.
    pub fn finish(&mut self) -> &[u8] {
        if self.buf.len() >= AE2D_HEADER_BYTES {
            let mut flags = self.animation_flags;
            if self.capped {
                flags |= AE2D_FLAG_FRAME_TRUNCATED;
            }
            self.buf[6..8].copy_from_slice(&flags.to_le_bytes());
            let count_bytes = self.command_count.to_le_bytes();
            self.buf[8..12].copy_from_slice(&count_bytes);
        }
        &self.buf
    }

    /// Consumes the encoder and returns the finished `AE2D` byte vector.
    pub fn into_bytes(mut self) -> Vec<u8> {
        let _ = self.finish();
        self.buf
    }

    #[inline]
    pub(crate) fn can_append(&mut self, payload_bytes: usize) -> bool {
        self.can_append_cost(payload_bytes, 0)
    }

    /// [`Self::can_append`] for a command that costs `extra_cost` more than 1
    /// (see [`ListLimits`]); charges the cost when it fits.
    #[inline]
    pub(crate) fn can_append_cost(&mut self, payload_bytes: usize, extra_cost: u64) -> bool {
        if self.capped {
            return false;
        }
        let cost = self.cost.saturating_add(1 + extra_cost);
        if self.command_count >= self.limits.commands
            || self.buf.len().saturating_add(1 + payload_bytes) > self.limits.bytes
            || cost > self.limits.cost
        {
            self.capped = true;
            return false;
        }
        self.cost = cost;
        true
    }

    #[inline]
    pub(crate) fn push_op(&mut self, op: u8) {
        self.buf.push(op);
        self.command_count += 1;
    }

    #[inline]
    pub(crate) fn push_f32(&mut self, v: f32) {
        let clean = if v.is_finite() { v } else { 0.0 };
        self.buf.extend_from_slice(&clean.to_le_bytes());
    }

    #[inline]
    pub(crate) fn push_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub(crate) fn push_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    // --- State & Transform Opcodes ---

    /// Current save-stack depth (saves actually emitted and not yet restored).
    #[inline]
    pub fn save_depth(&self) -> usize {
        self.state_stack.len()
    }

    pub fn save(&mut self) {
        if self.state_stack.len() >= SECURITY_CANVAS_MAX_SAVE_DEPTH {
            self.dropped_saves = self.dropped_saves.saturating_add(1);
            return;
        }
        if !self.can_append(0) {
            return;
        }
        self.state_stack.push(self.state.clone());
        self.push_op(OP_SAVE);
    }

    pub fn restore(&mut self) {
        if self.dropped_saves > 0 {
            self.dropped_saves -= 1;
            return;
        }
        // An unmatched restore is a no-op in the canvas spec; emitting it would
        // make Android's `Canvas.restore()` throw on stack underflow.
        if self.state_stack.is_empty() || !self.can_append(0) {
            return;
        }
        if let Some(prev) = self.state_stack.pop() {
            self.state = prev;
        }
        self.push_op(OP_RESTORE);
    }

    /// Concatenates `[a b c d e f]` onto the current transform (`ctx.transform`).
    pub fn transform(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) {
        if ![a, b, c, d, e, f].iter().all(|v| v.is_finite()) || !self.can_append(24) {
            return;
        }
        self.push_op(OP_TRANSFORM);
        self.push_f32(a);
        self.push_f32(b);
        self.push_f32(c);
        self.push_f32(d);
        self.push_f32(e);
        self.push_f32(f);
        let m = [a as f64, b as f64, c as f64, d as f64, e as f64, f as f64];
        self.state.ctm = mat_mul(&self.state.ctm, &m);
    }

    /// Replaces the current transform with `[a b c d e f]` (`ctx.setTransform`).
    ///
    /// Decoders can only concatenate, so this emits `CTM⁻¹ · M`. If the
    /// current transform is singular (e.g. after `scale(0, 0)`) it cannot be
    /// undone by concatenation and the call is dropped.
    pub fn set_transform(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) {
        if ![a, b, c, d, e, f].iter().all(|v| v.is_finite()) {
            return;
        }
        let target = [a as f64, b as f64, c as f64, d as f64, e as f64, f as f64];
        let Some(inv) = mat_invert(&self.state.ctm) else {
            return;
        };
        let delta = mat_mul(&inv, &target);
        if !self.can_append(24) {
            return;
        }
        self.push_op(OP_TRANSFORM);
        for v in delta {
            self.push_f32(v as f32);
        }
        self.state.ctm = target;
    }

    /// Resets the current transform to identity (`ctx.resetTransform`).
    pub fn reset_transform(&mut self) {
        if self.state.ctm != IDENTITY_MATRIX {
            self.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        }
    }

    pub fn translate(&mut self, tx: f32, ty: f32) {
        if !tx.is_finite() || !ty.is_finite() || !self.can_append(8) {
            return;
        }
        self.push_op(OP_TRANSLATE);
        self.push_f32(tx);
        self.push_f32(ty);
        self.state.ctm = mat_mul(&self.state.ctm, &[1.0, 0.0, 0.0, 1.0, tx as f64, ty as f64]);
    }

    pub fn rotate(&mut self, radians: f32) {
        if !radians.is_finite() || !self.can_append(4) {
            return;
        }
        self.push_op(OP_ROTATE);
        self.push_f32(radians);
        let (s, c) = (radians as f64).sin_cos();
        self.state.ctm = mat_mul(&self.state.ctm, &[c, s, -s, c, 0.0, 0.0]);
    }

    pub fn scale(&mut self, sx: f32, sy: f32) {
        if !sx.is_finite() || !sy.is_finite() || !self.can_append(8) {
            return;
        }
        self.push_op(OP_SCALE);
        self.push_f32(sx);
        self.push_f32(sy);
        self.state.ctm = mat_mul(&self.state.ctm, &[sx as f64, 0.0, 0.0, sy as f64, 0.0, 0.0]);
    }

    pub fn set_global_alpha(&mut self, alpha: f32) {
        if !alpha.is_finite() || !self.can_append(4) {
            return;
        }
        self.push_op(OP_SET_GLOBAL_ALPHA);
        self.push_f32(alpha.clamp(0.0, 1.0));
    }

    pub fn set_blend_mode(&mut self, mode: u8) {
        if !self.can_append(1) {
            return;
        }
        self.push_op(OP_SET_BLEND_MODE);
        self.buf.push(mode);
    }

    pub fn set_blend_mode_str(&mut self, mode_str: &str) {
        let mode = match mode_str.trim().to_ascii_lowercase().as_str() {
            "multiply" => 1,
            "screen" => 2,
            "overlay" => 3,
            "darken" => 4,
            "lighten" => 5,
            "color-dodge" => 6,
            "color-burn" => 7,
            "hard-light" => 8,
            "soft-light" => 9,
            "difference" => 10,
            "exclusion" => 11,
            "lighter" | "plus-lighter" | "add" => 12,
            "destination-out" => 13,
            "source-atop" => 14,
            _ => 0, // source-over
        };
        self.set_blend_mode(mode);
    }

    // --- Paint & Style Opcodes ---

    pub fn set_fill_color(&mut self, argb: u32) {
        if !self.can_append(4) {
            return;
        }
        self.push_op(OP_SET_FILL_COLOR);
        self.push_u32(argb);
    }

    pub fn set_stroke_color(&mut self, argb: u32) {
        if !self.can_append(4) {
            return;
        }
        self.push_op(OP_SET_STROKE_COLOR);
        self.push_u32(argb);
    }

    pub fn create_linear_gradient(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) -> usize {
        if self.gradients.len() >= SECURITY_CANVAS_MAX_GRADIENTS {
            return usize::MAX;
        }
        let id = self.gradients.len();
        self.gradients.push(CanvasGradientDef::Linear {
            x0,
            y0,
            x1,
            y1,
            stops: Vec::with_capacity(4),
        });
        id
    }

    pub fn create_radial_gradient(
        &mut self,
        x0: f32,
        y0: f32,
        r0: f32,
        x1: f32,
        y1: f32,
        r1: f32,
    ) -> usize {
        if self.gradients.len() >= SECURITY_CANVAS_MAX_GRADIENTS {
            return usize::MAX;
        }
        let id = self.gradients.len();
        self.gradients.push(CanvasGradientDef::Radial {
            x0,
            y0,
            r0,
            x1,
            y1,
            r1,
            stops: Vec::with_capacity(4),
        });
        id
    }

    pub fn add_gradient_color_stop(&mut self, grad_id: usize, offset: f32, color_str: &str) {
        if let Some(grad) = self.gradients.get_mut(grad_id) {
            let argb = parse_css_color_argb(color_str).unwrap_or(0xFF00_0000);
            let clamped = if offset.is_finite() { offset.clamp(0.0, 1.0) } else { 0.0 };
            let stops = match grad {
                CanvasGradientDef::Linear { stops, .. } => stops,
                CanvasGradientDef::Radial { stops, .. } => stops,
            };
            if stops.len() < CANVAS_MAX_GRADIENT_STOPS {
                stops.push((clamped, argb));
            }
        }
    }

    pub fn set_fill_gradient_id(&mut self, grad_id: usize) {
        let Some(grad) = self.gradients.get(grad_id).cloned() else {
            return;
        };
        match grad {
            CanvasGradientDef::Linear { x0, y0, x1, y1, stops } => {
                self.set_fill_linear_gradient(x0, y0, x1, y1, &stops)
            }
            CanvasGradientDef::Radial { x0, y0, r0, x1, y1, r1, stops } => {
                self.set_fill_radial_gradient(x0, y0, r0, x1, y1, r1, &stops)
            }
        }
    }

    pub fn set_fill_linear_gradient(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        stops: &[(f32, u32)],
    ) {
        let count = stops.len().min(CANVAS_MAX_GRADIENT_STOPS);
        if !self.can_append_cost(17 + count * 8, count as u64) {
            return;
        }
        self.push_op(OP_SET_FILL_LINEAR_GRADIENT);
        self.push_f32(x0);
        self.push_f32(y0);
        self.push_f32(x1);
        self.push_f32(y1);
        self.buf.push(count as u8);
        for &(offset, argb) in stops.iter().take(count) {
            self.push_f32(offset.clamp(0.0, 1.0));
            self.push_u32(argb);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_fill_radial_gradient(
        &mut self,
        x0: f32,
        y0: f32,
        r0: f32,
        x1: f32,
        y1: f32,
        r1: f32,
        stops: &[(f32, u32)],
    ) {
        let count = stops.len().min(CANVAS_MAX_GRADIENT_STOPS);
        if !self.can_append_cost(25 + count * 8, count as u64) {
            return;
        }
        self.push_op(OP_SET_FILL_RADIAL_GRADIENT);
        self.push_f32(x0);
        self.push_f32(y0);
        self.push_f32(r0.max(0.0));
        self.push_f32(x1);
        self.push_f32(y1);
        self.push_f32(r1.max(0.0));
        self.buf.push(count as u8);
        for &(offset, argb) in stops.iter().take(count) {
            self.push_f32(offset.clamp(0.0, 1.0));
            self.push_u32(argb);
        }
    }

    pub fn set_line_style(&mut self, width: f32, cap: u8, join: u8, miter_limit: f32) {
        self.state.line_width = if width.is_finite() && width >= 0.0 { width } else { 1.0 };
        self.state.line_cap = cap.min(2);
        self.state.line_join = join.min(2);
        self.state.miter_limit =
            if miter_limit.is_finite() && miter_limit > 0.0 { miter_limit } else { 10.0 };
        if !self.can_append(10) {
            return;
        }
        self.push_op(OP_SET_LINE_STYLE);
        self.push_f32(self.state.line_width);
        self.buf.push(self.state.line_cap);
        self.buf.push(self.state.line_join);
        self.push_f32(self.state.miter_limit);
    }

    pub fn set_line_width(&mut self, width: f32) {
        self.set_line_style(
            width,
            self.state.line_cap,
            self.state.line_join,
            self.state.miter_limit,
        );
    }

    pub fn set_line_cap_str(&mut self, cap_str: &str) {
        let cap = match cap_str.trim().to_ascii_lowercase().as_str() {
            "round" => 1,
            "square" => 2,
            _ => 0,
        };
        self.set_line_style(
            self.state.line_width,
            cap,
            self.state.line_join,
            self.state.miter_limit,
        );
    }

    pub fn set_line_join_str(&mut self, join_str: &str) {
        let join = match join_str.trim().to_ascii_lowercase().as_str() {
            "round" => 1,
            "bevel" => 2,
            _ => 0,
        };
        self.set_line_style(
            self.state.line_width,
            self.state.line_cap,
            join,
            self.state.miter_limit,
        );
    }

    pub fn set_miter_limit(&mut self, miter: f32) {
        self.set_line_style(
            self.state.line_width,
            self.state.line_cap,
            self.state.line_join,
            miter,
        );
    }

    pub fn set_fill_color_str(&mut self, color_str: &str) {
        if let Some(argb) = parse_css_color_argb(color_str) {
            self.set_fill_color(argb);
        }
    }

    pub fn set_stroke_color_str(&mut self, color_str: &str) {
        if let Some(argb) = parse_css_color_argb(color_str) {
            self.set_stroke_color(argb);
        }
    }

    /// `setLineDash` + `lineDashOffset`. Per the canvas spec a list with any
    /// negative or non-finite entry is ignored, and an odd-length list is
    /// repeated to make it even (native dash effects require even lengths).
    /// An all-zero list means a solid line.
    pub fn set_line_dash(&mut self, phase: f32, intervals: &[f32]) {
        if intervals.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return;
        }
        let mut dash: Vec<f32> = intervals.iter().copied().take(CANVAS_MAX_DASH_ENTRIES).collect();
        if dash.len() % 2 == 1 {
            dash.extend_from_within(..);
            dash.truncate(CANVAS_MAX_DASH_ENTRIES);
        }
        if dash.iter().all(|v| *v == 0.0) {
            dash.clear();
        }
        self.state.line_dash_offset = if phase.is_finite() { phase } else { 0.0 };
        self.state.line_dash = dash.clone();
        let count = dash.len();
        if !self.can_append(5 + count * 4) {
            return;
        }
        self.push_op(OP_SET_LINE_DASH);
        self.push_f32(self.state.line_dash_offset);
        self.buf.push(count as u8);
        for iv in dash {
            self.push_f32(iv);
        }
    }

    pub fn set_line_dash_segments(&mut self, intervals: &[f32]) {
        let phase = self.state.line_dash_offset;
        self.set_line_dash(phase, intervals);
    }

    pub fn set_line_dash_offset(&mut self, phase: f32) {
        let intervals = self.state.line_dash.clone();
        self.set_line_dash(phase, &intervals);
    }

    pub fn set_shadow(&mut self, blur: f32, dx: f32, dy: f32, argb: u32) {
        self.state.shadow_blur = if blur.is_finite() { blur.max(0.0) } else { 0.0 };
        self.state.shadow_dx = if dx.is_finite() { dx } else { 0.0 };
        self.state.shadow_dy = if dy.is_finite() { dy } else { 0.0 };
        self.state.shadow_color = argb;
        if !self.can_append(16) {
            return;
        }
        self.push_op(OP_SET_SHADOW);
        self.push_f32(self.state.shadow_blur);
        self.push_f32(self.state.shadow_dx);
        self.push_f32(self.state.shadow_dy);
        self.push_u32(self.state.shadow_color);
    }

    pub fn set_shadow_blur(&mut self, blur: f32) {
        self.set_shadow(blur, self.state.shadow_dx, self.state.shadow_dy, self.state.shadow_color);
    }

    pub fn set_shadow_offset_x(&mut self, dx: f32) {
        self.set_shadow(self.state.shadow_blur, dx, self.state.shadow_dy, self.state.shadow_color);
    }

    pub fn set_shadow_offset_y(&mut self, dy: f32) {
        self.set_shadow(self.state.shadow_blur, self.state.shadow_dx, dy, self.state.shadow_color);
    }

    pub fn set_shadow_color_str(&mut self, color_str: &str) {
        let argb = parse_css_color_argb(color_str).unwrap_or(0);
        self.set_shadow(self.state.shadow_blur, self.state.shadow_dx, self.state.shadow_dy, argb);
    }

    // --- Path Construction & Drawing Opcodes ---

    /// Local-space bounds of the current path, or `None` if it is empty.
    #[inline]
    pub fn path_bounds(&self) -> Option<[f32; 4]> {
        self.path_bounds
    }

    /// Approximate total arc length of the current path in local user units.
    #[inline]
    pub fn path_length(&self) -> f32 {
        self.path_length
    }

    #[inline]
    pub(crate) fn note_point(&mut self, x: f32, y: f32) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        self.path_bounds = Some(match self.path_bounds {
            Some([x0, y0, x1, y1]) => [x0.min(x), y0.min(y), x1.max(x), y1.max(y)],
            None => [x, y, x, y],
        });
    }

    #[inline]
    fn ctm_pt(&self, x: f32, y: f32) -> (f64, f64) {
        let m = &self.state.ctm;
        let (xf, yf) = (f64::from(x), f64::from(y));
        (m[0] * xf + m[2] * yf + m[4], m[1] * xf + m[3] * yf + m[5])
    }

    #[inline]
    fn push_seg(&mut self, seg: crate::kernels_2d::PathSeg) {
        if self.path_segs.len() < (SECURITY_CANVAS_MAX_COMMANDS as usize) * 4 {
            self.path_segs.push(seg);
        }
    }

    /// Tests `(x, y)` (in untransformed canvas coordinates) against the
    /// current path, matching HTML Canvas `ctx.isPointInPath`.
    pub fn is_point_in_path(&self, x: f64, y: f64, evenodd: bool) -> bool {
        crate::kernels_2d::point_in_path(&self.path_segs, x, y, evenodd)
    }

    pub fn begin_path(&mut self) {
        self.path_bounds = None;
        self.path_length = 0.0;
        self.path_start = None;
        self.path_curr = None;
        self.path_segs.clear();
        if !self.can_append(0) {
            return;
        }
        self.push_op(OP_BEGIN_PATH);
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        if !all_finite(&[x, y]) {
            return;
        }
        self.note_point(x, y);
        self.path_start = Some([x, y]);
        self.path_curr = Some([x, y]);
        let (tx, ty) = self.ctm_pt(x, y);
        self.push_seg(crate::kernels_2d::PathSeg::MoveTo(tx, ty));
        if !self.can_append(8) {
            return;
        }
        self.push_op(OP_MOVE_TO);
        self.push_f32(x);
        self.push_f32(y);
    }

    pub fn line_to(&mut self, x: f32, y: f32) {
        if !all_finite(&[x, y]) {
            return;
        }
        self.note_point(x, y);
        let had_curr = self.path_curr.is_some();
        if let Some([cx, cy]) = self.path_curr {
            self.path_length += (x - cx).hypot(y - cy);
        } else {
            self.path_start = Some([x, y]);
        }
        self.path_curr = Some([x, y]);
        let (tx, ty) = self.ctm_pt(x, y);
        if had_curr {
            self.push_seg(crate::kernels_2d::PathSeg::LineTo(tx, ty));
        } else {
            self.push_seg(crate::kernels_2d::PathSeg::MoveTo(tx, ty));
        }
        if !self.can_append(8) {
            return;
        }
        self.push_op(OP_LINE_TO);
        self.push_f32(x);
        self.push_f32(y);
    }

    pub fn quad_to(&mut self, cpx: f32, cpy: f32, x: f32, y: f32) {
        if !all_finite(&[cpx, cpy, x, y]) {
            return;
        }
        self.note_point(cpx, cpy);
        self.note_point(x, y);
        if let Some([cx, cy]) = self.path_curr {
            let chord = (x - cx).hypot(y - cy);
            let net = (cpx - cx).hypot(cpy - cy) + (x - cpx).hypot(y - cpy);
            self.path_length += 0.5 * (chord + net);
        } else {
            self.path_start = Some([cpx, cpy]);
            let (sx, sy) = self.ctm_pt(cpx, cpy);
            self.push_seg(crate::kernels_2d::PathSeg::MoveTo(sx, sy));
        }
        self.path_curr = Some([x, y]);
        let (tcx, tcy) = self.ctm_pt(cpx, cpy);
        let (tx, ty) = self.ctm_pt(x, y);
        self.push_seg(crate::kernels_2d::PathSeg::QuadTo(tcx, tcy, tx, ty));
        if !self.can_append_cost(16, 1) {
            return;
        }
        self.push_op(OP_QUAD_TO);
        self.push_f32(cpx);
        self.push_f32(cpy);
        self.push_f32(x);
        self.push_f32(y);
    }

    pub fn cubic_to(&mut self, cp1x: f32, cp1y: f32, cp2x: f32, cp2y: f32, x: f32, y: f32) {
        if !all_finite(&[cp1x, cp1y, cp2x, cp2y, x, y]) {
            return;
        }
        self.note_point(cp1x, cp1y);
        self.note_point(cp2x, cp2y);
        self.note_point(x, y);
        if let Some([cx, cy]) = self.path_curr {
            // Gravesen's cubic Bézier arc-length approximation: average of chord and control net.
            let chord = (x - cx).hypot(y - cy);
            let net = (cp1x - cx).hypot(cp1y - cy)
                + (cp2x - cp1x).hypot(cp2y - cp1y)
                + (x - cp2x).hypot(y - cp2y);
            self.path_length += 0.5 * (chord + net);
        } else {
            self.path_start = Some([cp1x, cp1y]);
            let (sx, sy) = self.ctm_pt(cp1x, cp1y);
            self.push_seg(crate::kernels_2d::PathSeg::MoveTo(sx, sy));
        }
        self.path_curr = Some([x, y]);
        let (tc1x, tc1y) = self.ctm_pt(cp1x, cp1y);
        let (tc2x, tc2y) = self.ctm_pt(cp2x, cp2y);
        let (tx, ty) = self.ctm_pt(x, y);
        self.push_seg(crate::kernels_2d::PathSeg::CubicTo(tc1x, tc1y, tc2x, tc2y, tx, ty));
        if !self.can_append_cost(24, 2) {
            return;
        }
        self.push_op(OP_CUBIC_TO);
        self.push_f32(cp1x);
        self.push_f32(cp1y);
        self.push_f32(cp2x);
        self.push_f32(cp2y);
        self.push_f32(x);
        self.push_f32(y);
    }

    pub fn arc(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        start_angle: f32,
        end_angle: f32,
        ccw: bool,
    ) {
        if !all_finite(&[cx, cy, radius, start_angle, end_angle]) {
            return;
        }
        let r = if radius.is_finite() { radius.max(0.0) } else { 0.0 };
        // Conservative: the full circle's box.
        self.note_point(cx - r, cy - r);
        self.note_point(cx + r, cy + r);
        self.path_length += r * (end_angle - start_angle).abs();
        let ex = cx + r * end_angle.cos();
        let ey = cy + r * end_angle.sin();
        let had_curr = self.path_curr.is_some();
        let sx = cx + r * start_angle.cos();
        let sy = cy + r * start_angle.sin();
        if self.path_start.is_none() {
            self.path_start = Some([sx, sy]);
        }
        self.path_curr = Some([ex, ey]);
        self.record_arc_segs(cx, cy, r, start_angle, end_angle, ccw, had_curr);
        if !self.can_append_cost(21, 3) {
            return;
        }
        self.push_op(OP_ARC);
        self.push_f32(cx);
        self.push_f32(cy);
        self.push_f32(r);
        self.push_f32(start_angle);
        self.push_f32(end_angle);
        self.buf.push(u8::from(ccw));
    }

    fn record_arc_segs(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        start_angle: f32,
        end_angle: f32,
        ccw: bool,
        had_curr: bool,
    ) {
        let tau = std::f64::consts::TAU;
        let a0 = f64::from(start_angle);
        let a1 = f64::from(end_angle);
        let mut d = a1 - a0;
        let sweep = if !ccw {
            if d >= tau {
                tau
            } else {
                d %= tau;
                if d < 0.0 {
                    d + tau
                } else {
                    d
                }
            }
        } else if -d >= tau {
            -tau
        } else {
            d %= tau;
            if d > 0.0 {
                d - tau
            } else {
                d
            }
        };
        let (cxf, cyf, rf) = (f64::from(cx), f64::from(cy), f64::from(r));
        let p0 = self.ctm_pt((cxf + rf * a0.cos()) as f32, (cyf + rf * a0.sin()) as f32);
        if had_curr {
            self.push_seg(crate::kernels_2d::PathSeg::LineTo(p0.0, p0.1));
        } else {
            self.push_seg(crate::kernels_2d::PathSeg::MoveTo(p0.0, p0.1));
        }
        if rf == 0.0 || sweep == 0.0 {
            return;
        }
        let n = ((sweep.abs() / std::f64::consts::FRAC_PI_2 - 1e-9).ceil() as usize).max(1);
        let step = sweep / (n as f64);
        let k = (4.0 / 3.0) * (step * 0.25).tan();
        for i in 0..n {
            let s_ang = a0 + step * (i as f64);
            let e_ang = s_ang + step;
            let psx = cxf + rf * s_ang.cos();
            let psy = cyf + rf * s_ang.sin();
            let pex = cxf + rf * e_ang.cos();
            let pey = cyf + rf * e_ang.sin();
            let tsx = -rf * s_ang.sin() * k;
            let tsy = rf * s_ang.cos() * k;
            let tex = -rf * e_ang.sin() * k;
            let tey = rf * e_ang.cos() * k;
            let c1 = self.ctm_pt((psx + tsx) as f32, (psy + tsy) as f32);
            let c2 = self.ctm_pt((pex - tex) as f32, (pey - tey) as f32);
            let pe = self.ctm_pt(pex as f32, pey as f32);
            self.push_seg(crate::kernels_2d::PathSeg::CubicTo(c1.0, c1.1, c2.0, c2.1, pe.0, pe.1));
        }
    }

    pub fn close_path(&mut self) {
        if let (Some([sx, sy]), Some([cx, cy])) = (self.path_start, self.path_curr) {
            self.path_length += (sx - cx).hypot(sy - cy);
            self.path_curr = Some([sx, sy]);
            self.push_seg(crate::kernels_2d::PathSeg::ClosePath);
        }
        if !self.can_append(0) {
            return;
        }
        self.push_op(OP_CLOSE_PATH);
    }

    pub fn fill(&mut self, fill_rule_evenodd: bool) {
        if !self.can_append(1) {
            return;
        }
        self.push_op(OP_FILL);
        self.buf.push(u8::from(fill_rule_evenodd));
    }

    pub fn stroke(&mut self) {
        if !self.can_append(0) {
            return;
        }
        self.push_op(OP_STROKE);
    }

    pub fn clip(&mut self, fill_rule_evenodd: bool) {
        if !self.can_append(1) {
            return;
        }
        self.push_op(OP_CLIP);
        self.buf.push(u8::from(fill_rule_evenodd));
    }

    // --- Fast-Path Shape & Text Opcodes ---

    pub fn clear_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if !all_finite(&[x, y, w, h]) {
            return;
        }
        if !self.can_append(16) {
            return;
        }
        self.push_op(OP_CLEAR_RECT);
        self.push_f32(x);
        self.push_f32(y);
        self.push_f32(w);
        self.push_f32(h);
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if !all_finite(&[x, y, w, h]) {
            return;
        }
        if !self.can_append(16) {
            return;
        }
        self.push_op(OP_FILL_RECT);
        self.push_f32(x);
        self.push_f32(y);
        self.push_f32(w);
        self.push_f32(h);
    }

    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if !all_finite(&[x, y, w, h]) {
            return;
        }
        if !self.can_append(16) {
            return;
        }
        self.push_op(OP_STROKE_RECT);
        self.push_f32(x);
        self.push_f32(y);
        self.push_f32(w);
        self.push_f32(h);
    }

    pub fn fill_round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32) {
        if !all_finite(&[x, y, w, h, rx, ry]) {
            return;
        }
        if !self.can_append(24) {
            return;
        }
        self.push_op(OP_FILL_ROUND_RECT);
        self.push_f32(x);
        self.push_f32(y);
        self.push_f32(w);
        self.push_f32(h);
        self.push_f32(rx.max(0.0));
        self.push_f32(ry.max(0.0));
    }

    pub fn fill_text(&mut self, text: &str, x: f32, y: f32) {
        let font_spec = crate::text_metrics::FontSpec::parse(&self.state.font);
        let size = font_spec.size_px();
        // `OP_FILL_TEXT` positions text at its alphabetic baseline; fold the
        // other `textBaseline` modes into `y` using the same 0.8/0.2
        // ascent/descent split as `text_metrics::approximate_text_metrics`.
        let baseline_y = match self.state.text_baseline {
            1 => y + size * 0.8, // top / hanging
            2 => y + size * 0.3, // middle: (ascent - descent) / 2
            3 => y - size * 0.2, // bottom / ideographic
            _ => y,              // alphabetic
        };
        self.fill_text_styled(text, x, baseline_y, size, font_spec.weight, self.state.text_align);
    }

    pub fn fill_text_styled(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        font_size: f32,
        weight: u16,
        align: u8,
    ) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        let mut byte_len = text.len().min(u16::MAX as usize);
        while !text.is_char_boundary(byte_len) {
            byte_len -= 1;
        }
        let text_bytes = &text.as_bytes()[..byte_len];
        let glyphs = text[..byte_len].chars().count() as u64;
        if !self.can_append_cost(17 + byte_len, glyphs) {
            return;
        }
        self.push_op(OP_FILL_TEXT);
        self.push_f32(x);
        self.push_f32(y);
        self.push_f32(finite_or(font_size, 10.0).max(1.0));
        self.push_u16(weight);
        self.buf.push(align);
        self.push_u16(byte_len as u16);
        self.buf.extend_from_slice(text_bytes);
    }

    // --- W3C SVG Path Data (`d="..."`) Parser ---

    /// Parses an SVG path data string (`M`, `L`, `H`, `V`, `C`, `S`, `Q`, `T`,
    /// `A`, `Z` and relative variants) and emits the corresponding path opcodes.
    pub fn emit_svg_path(&mut self, d: &str) {
        let mut scanner = SvgPathScanner::new(d);
        let mut cur_x: f32 = 0.0;
        let mut cur_y: f32 = 0.0;
        let mut start_x: f32 = 0.0;
        let mut start_y: f32 = 0.0;
        let mut last_cubic_cp2: Option<(f32, f32)> = None;
        let mut last_quad_cp: Option<(f32, f32)> = None;
        let mut current_cmd: u8 = 0;

        while !self.capped {
            scanner.skip_ws_and_commas();
            if scanner.is_eof() {
                break;
            }
            if let Some(cmd) = scanner.consume_command() {
                current_cmd = cmd;
            } else if current_cmd == 0 {
                break;
            }

            match current_cmd {
                b'M' | b'm' => {
                    let Some(mut x) = scanner.next_number() else {
                        break;
                    };
                    let Some(mut y) = scanner.next_number() else {
                        break;
                    };
                    if current_cmd == b'm' {
                        x += cur_x;
                        y += cur_y;
                    }
                    self.move_to(x, y);
                    cur_x = x;
                    cur_y = y;
                    start_x = x;
                    start_y = y;
                    last_cubic_cp2 = None;
                    last_quad_cp = None;
                    // Subsequent coordinate pairs after M/m are treated as L/l per SVG spec.
                    current_cmd = if current_cmd == b'M' { b'L' } else { b'l' };
                }
                b'L' | b'l' => {
                    let Some(mut x) = scanner.next_number() else {
                        break;
                    };
                    let Some(mut y) = scanner.next_number() else {
                        break;
                    };
                    if current_cmd == b'l' {
                        x += cur_x;
                        y += cur_y;
                    }
                    self.line_to(x, y);
                    cur_x = x;
                    cur_y = y;
                    last_cubic_cp2 = None;
                    last_quad_cp = None;
                }
                b'H' | b'h' => {
                    let Some(mut x) = scanner.next_number() else {
                        break;
                    };
                    if current_cmd == b'h' {
                        x += cur_x;
                    }
                    self.line_to(x, cur_y);
                    cur_x = x;
                    last_cubic_cp2 = None;
                    last_quad_cp = None;
                }
                b'V' | b'v' => {
                    let Some(mut y) = scanner.next_number() else {
                        break;
                    };
                    if current_cmd == b'v' {
                        y += cur_y;
                    }
                    self.line_to(cur_x, y);
                    cur_y = y;
                    last_cubic_cp2 = None;
                    last_quad_cp = None;
                }
                b'C' | b'c' => {
                    let (
                        Some(mut x1),
                        Some(mut y1),
                        Some(mut x2),
                        Some(mut y2),
                        Some(mut x),
                        Some(mut y),
                    ) = (
                        scanner.next_number(),
                        scanner.next_number(),
                        scanner.next_number(),
                        scanner.next_number(),
                        scanner.next_number(),
                        scanner.next_number(),
                    )
                    else {
                        break;
                    };
                    if current_cmd == b'c' {
                        x1 += cur_x;
                        y1 += cur_y;
                        x2 += cur_x;
                        y2 += cur_y;
                        x += cur_x;
                        y += cur_y;
                    }
                    self.cubic_to(x1, y1, x2, y2, x, y);
                    last_cubic_cp2 = Some((x2, y2));
                    last_quad_cp = None;
                    cur_x = x;
                    cur_y = y;
                }
                b'S' | b's' => {
                    let (Some(mut x2), Some(mut y2), Some(mut x), Some(mut y)) = (
                        scanner.next_number(),
                        scanner.next_number(),
                        scanner.next_number(),
                        scanner.next_number(),
                    ) else {
                        break;
                    };
                    if current_cmd == b's' {
                        x2 += cur_x;
                        y2 += cur_y;
                        x += cur_x;
                        y += cur_y;
                    }
                    let (x1, y1) = match last_cubic_cp2 {
                        Some((px2, py2)) => (2.0 * cur_x - px2, 2.0 * cur_y - py2),
                        None => (cur_x, cur_y),
                    };
                    self.cubic_to(x1, y1, x2, y2, x, y);
                    last_cubic_cp2 = Some((x2, y2));
                    last_quad_cp = None;
                    cur_x = x;
                    cur_y = y;
                }
                b'Q' | b'q' => {
                    let (Some(mut x1), Some(mut y1), Some(mut x), Some(mut y)) = (
                        scanner.next_number(),
                        scanner.next_number(),
                        scanner.next_number(),
                        scanner.next_number(),
                    ) else {
                        break;
                    };
                    if current_cmd == b'q' {
                        x1 += cur_x;
                        y1 += cur_y;
                        x += cur_x;
                        y += cur_y;
                    }
                    self.quad_to(x1, y1, x, y);
                    last_quad_cp = Some((x1, y1));
                    last_cubic_cp2 = None;
                    cur_x = x;
                    cur_y = y;
                }
                b'T' | b't' => {
                    let (Some(mut x), Some(mut y)) = (scanner.next_number(), scanner.next_number())
                    else {
                        break;
                    };
                    if current_cmd == b't' {
                        x += cur_x;
                        y += cur_y;
                    }
                    let (x1, y1) = match last_quad_cp {
                        Some((px1, py1)) => (2.0 * cur_x - px1, 2.0 * cur_y - py1),
                        None => (cur_x, cur_y),
                    };
                    self.quad_to(x1, y1, x, y);
                    last_quad_cp = Some((x1, y1));
                    last_cubic_cp2 = None;
                    cur_x = x;
                    cur_y = y;
                }
                b'A' | b'a' => {
                    let (
                        Some(rx),
                        Some(ry),
                        Some(x_axis_rotation_deg),
                        Some(large_arc_flag),
                        Some(sweep_flag),
                        Some(mut x),
                        Some(mut y),
                    ) = (
                        scanner.next_number(),
                        scanner.next_number(),
                        scanner.next_number(),
                        scanner.next_arc_flag(),
                        scanner.next_arc_flag(),
                        scanner.next_number(),
                        scanner.next_number(),
                    )
                    else {
                        break;
                    };
                    if current_cmd == b'a' {
                        x += cur_x;
                        y += cur_y;
                    }
                    self.emit_svg_arc_as_cubics(
                        cur_x,
                        cur_y,
                        rx,
                        ry,
                        x_axis_rotation_deg,
                        large_arc_flag,
                        sweep_flag,
                        x,
                        y,
                    );
                    cur_x = x;
                    cur_y = y;
                    last_cubic_cp2 = None;
                    last_quad_cp = None;
                }
                b'Z' | b'z' => {
                    self.close_path();
                    cur_x = start_x;
                    cur_y = start_y;
                    last_cubic_cp2 = None;
                    last_quad_cp = None;
                    current_cmd = 0;
                }
                _ => break,
            }
        }
    }

    /// Converts an SVG elliptical arc `(x1, y1) -> (x2, y2)` into 1..=4 cubic
    /// Bézier segments following W3C SVG 1.1 Appendix F.6.5 / F.6.6.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn emit_svg_arc_as_cubics(
        &mut self,
        x1: f32,
        y1: f32,
        rx_in: f32,
        ry_in: f32,
        x_axis_rotation_deg: f32,
        large_arc_flag: bool,
        sweep_flag: bool,
        x2: f32,
        y2: f32,
    ) {
        if (x1 - x2).abs() < 1e-6 && (y1 - y2).abs() < 1e-6 {
            return;
        }
        let mut rx = rx_in.abs() as f64;
        let mut ry = ry_in.abs() as f64;
        if rx < 1e-6 || ry < 1e-6 {
            self.line_to(x2, y2);
            return;
        }

        let phi = (x_axis_rotation_deg as f64).to_radians();
        let (sin_phi, cos_phi) = phi.sin_cos();

        let dx2 = ((x1 - x2) as f64) * 0.5;
        let dy2 = ((y1 - y2) as f64) * 0.5;
        let x1p = cos_phi * dx2 + sin_phi * dy2;
        let y1p = -sin_phi * dx2 + cos_phi * dy2;

        let x1p_sq = x1p * x1p;
        let y1p_sq = y1p * y1p;
        let mut rx_sq = rx * rx;
        let mut ry_sq = ry * ry;

        // F.6.6 step 3: Ensure radii are large enough.
        let lambda = x1p_sq / rx_sq + y1p_sq / ry_sq;
        if lambda > 1.0 {
            let root = lambda.sqrt();
            rx *= root;
            ry *= root;
            rx_sq = rx * rx;
            ry_sq = ry * ry;
        }

        // F.6.5.2: Compute (cx', cy').
        let num = (rx_sq * ry_sq - rx_sq * y1p_sq - ry_sq * x1p_sq).max(0.0);
        let den = rx_sq * y1p_sq + ry_sq * x1p_sq;
        let factor = if den > 1e-12 { (num / den).sqrt() } else { 0.0 };
        let sign = if large_arc_flag == sweep_flag { -1.0 } else { 1.0 };
        let cxp = sign * factor * (rx * y1p / ry);
        let cyp = sign * factor * (-ry * x1p / rx);

        // F.6.5.3: Compute (cx, cy) from (cx', cy').
        let cx = cos_phi * cxp - sin_phi * cyp + ((x1 + x2) as f64) * 0.5;
        let cy = sin_phi * cxp + cos_phi * cyp + ((y1 + y2) as f64) * 0.5;

        // F.6.5.5: Compute theta1 and dtheta.
        let ux = (x1p - cxp) / rx;
        let uy = (y1p - cyp) / ry;
        let vx = (-x1p - cxp) / rx;
        let vy = (-y1p - cyp) / ry;

        let theta1 = vec_angle(1.0, 0.0, ux, uy);
        let mut dtheta = vec_angle(ux, uy, vx, vy);
        if !sweep_flag && dtheta > 0.0 {
            dtheta -= std::f64::consts::TAU;
        } else if sweep_flag && dtheta < 0.0 {
            dtheta += std::f64::consts::TAU;
        }

        let segments =
            ((dtheta.abs() / (std::f64::consts::FRAC_PI_2 + 1e-4)).ceil() as usize).clamp(1, 8);
        let delta = dtheta / (segments as f64);
        let alpha = (4.0 / 3.0) * (delta * 0.25).tan();

        let mut t1 = theta1;
        for _ in 0..segments {
            let t2 = t1 + delta;
            let (sin_t1, cos_t1) = t1.sin_cos();
            let (sin_t2, cos_t2) = t2.sin_cos();

            let e1x = cos_t1 - alpha * sin_t1;
            let e1y = sin_t1 + alpha * cos_t1;
            let e2x = cos_t2 + alpha * sin_t2;
            let e2y = sin_t2 - alpha * cos_t2;

            let map_pt = |ex: f64, ey: f64| -> (f32, f32) {
                let sx = rx * ex;
                let sy = ry * ey;
                let px = cos_phi * sx - sin_phi * sy + cx;
                let py = sin_phi * sx + cos_phi * sy + cy;
                (px as f32, py as f32)
            };

            let (cp1x, cp1y) = map_pt(e1x, e1y);
            let (cp2x, cp2y) = map_pt(e2x, e2y);
            let (end_x, end_y) = map_pt(cos_t2, sin_t2);
            self.cubic_to(cp1x, cp1y, cp2x, cp2y, end_x, end_y);
            t1 = t2;
        }
    }
}

#[inline]
pub(crate) fn vec_angle(ux: f64, uy: f64, vx: f64, vy: f64) -> f64 {
    let dot = ux * vx + uy * vy;
    let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt();
    if len < 1e-12 {
        return 0.0;
    }
    let cos_val = (dot / len).clamp(-1.0, 1.0);
    let angle = cos_val.acos();
    if ux * vy - uy * vx < 0.0 {
        -angle
    } else {
        angle
    }
}

pub(crate) struct SvgPathScanner<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) pos: usize,
}

impl<'a> SvgPathScanner<'a> {
    pub(crate) fn new(s: &'a str) -> Self {
        Self { bytes: s.as_bytes(), pos: 0 }
    }

    #[inline]
    pub(crate) fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    #[inline]
    pub(crate) fn skip_ws_and_commas(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_whitespace() || b == b',' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    pub(crate) fn consume_command(&mut self) -> Option<u8> {
        self.skip_ws_and_commas();
        if self.pos >= self.bytes.len() {
            return None;
        }
        let b = self.bytes[self.pos];
        if matches!(
            b,
            b'M' | b'm'
                | b'L'
                | b'l'
                | b'H'
                | b'h'
                | b'V'
                | b'v'
                | b'C'
                | b'c'
                | b'S'
                | b's'
                | b'Q'
                | b'q'
                | b'T'
                | b't'
                | b'A'
                | b'a'
                | b'Z'
                | b'z'
        ) {
            self.pos += 1;
            Some(b)
        } else {
            None
        }
    }

    pub(crate) fn next_arc_flag(&mut self) -> Option<bool> {
        self.skip_ws_and_commas();
        if self.pos >= self.bytes.len() {
            return None;
        }
        let b = self.bytes[self.pos];
        if b == b'0' {
            self.pos += 1;
            Some(false)
        } else if b == b'1' {
            self.pos += 1;
            Some(true)
        } else {
            self.next_number().map(|n| n != 0.0)
        }
    }

    pub(crate) fn next_number(&mut self) -> Option<f32> {
        self.skip_ws_and_commas();
        if self.pos >= self.bytes.len() {
            return None;
        }
        let start = self.pos;
        if matches!(self.bytes[self.pos], b'+' | b'-') {
            self.pos += 1;
        }
        let mut has_digits = false;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
            has_digits = true;
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
                has_digits = true;
            }
        }
        if !has_digits {
            self.pos = start;
            return None;
        }
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E') {
            let exp_start = self.pos;
            self.pos += 1;
            if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            let mut has_exp_digits = false;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
                has_exp_digits = true;
            }
            if !has_exp_digits {
                self.pos = exp_start;
            }
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        slice.parse::<f32>().ok()
    }
}

// -----------------------------------------------------------------------------
// CSS Color Parsing (Hex, rgb/rgba, hsl/hsla, Named Colors) -> Packed 0xAARRGGBB
// -----------------------------------------------------------------------------

/// Parses a CSS color string into a packed `0xAARRGGBB` `u32`.
/// Returns `None` for `"none"`, `"transparent"` returns `Some(0x00000000)`.
pub fn parse_css_color_argb(s: &str) -> Option<u32> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("transparent") {
        return Some(0x0000_0000);
    }

    if let Some(hex) = trimmed.strip_prefix('#') {
        // Validate first: the byte-range slicing below panics on a multi-byte
        // char, and colors come straight from untrusted draw functions.
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                Some(pack_argb(255, r, g, b))
            }
            4 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                let a = u8::from_str_radix(&hex[3..4], 16).ok()? * 17;
                Some(pack_argb(a, r, g, b))
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(pack_argb(255, r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
                Some(pack_argb(a, r, g, b))
            }
            _ => None,
        };
    }

    let lower = trimmed.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner
            .split(|c: char| c == ',' || c == '/' || c.is_ascii_whitespace())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() >= 3 {
            let r = parse_rgb_channel(parts[0])?;
            let g = parse_rgb_channel(parts[1])?;
            let b = parse_rgb_channel(parts[2])?;
            let a = if parts.len() >= 4 { parse_alpha_channel(parts[3])? } else { 255 };
            return Some(pack_argb(a, r, g, b));
        }
    }

    if let Some(inner) = lower
        .strip_prefix("hsla(")
        .or_else(|| lower.strip_prefix("hsl("))
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner
            .split(|c: char| c == ',' || c == '/' || c.is_ascii_whitespace())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() >= 3 {
            let h = parts[0].strip_suffix("deg").unwrap_or(parts[0]).parse::<f32>().ok()?;
            let s_pct = parts[1].strip_suffix('%')?.parse::<f32>().ok()? / 100.0;
            let l_pct = parts[2].strip_suffix('%')?.parse::<f32>().ok()? / 100.0;
            let a = if parts.len() >= 4 { parse_alpha_channel(parts[3])? } else { 255 };
            let (r, g, b) = hsl_to_rgb(h, s_pct.clamp(0.0, 1.0), l_pct.clamp(0.0, 1.0));
            return Some(pack_argb(a, r, g, b));
        }
    }

    match lower.as_str() {
        "black" => Some(0xFF00_0000),
        "white" => Some(0xFFFF_FFFF),
        "red" => Some(0xFFFF_0000),
        "green" => Some(0xFF00_8000),
        "lime" => Some(0xFF00_FF00),
        "blue" => Some(0xFF00_00FF),
        "yellow" => Some(0xFFFF_FF00),
        "cyan" | "aqua" => Some(0xFF00_FFFF),
        "magenta" | "fuchsia" => Some(0xFFFF_00FF),
        "gray" | "grey" => Some(0xFF80_8080),
        "lightgray" | "lightgrey" => Some(0xFFD3_D3D3),
        "darkgray" | "darkgrey" => Some(0xFFA9_A9A9),
        "silver" => Some(0xFFC0_C0C0),
        "orange" => Some(0xFFFF_A500),
        "purple" => Some(0xFF80_0080),
        "pink" => Some(0xFFFF_C0CB),
        "brown" => Some(0xFFA5_2A2A),
        "navy" => Some(0xFF00_0080),
        "teal" => Some(0xFF00_8080),
        "olive" => Some(0xFF80_8000),
        "maroon" => Some(0xFF80_0000),
        "indigo" => Some(0xFF4B_0082),
        "violet" => Some(0xFFEE_82EE),
        "gold" => Some(0xFFFF_D700),
        "coral" => Some(0xFFFF_7F50),
        "crimson" => Some(0xFFDC_143C),
        "dodgerblue" => Some(0xFF1E_90FF),
        "skyblue" => Some(0xFF87_CEEB),
        "limegreen" => Some(0xFF32_CD32),
        "currentcolor" => Some(0xFF00_0000),
        _ => None,
    }
}

#[inline]
pub fn pack_argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
pub fn scale_argb_alpha(argb: u32, opacity: f32) -> u32 {
    let a = ((argb >> 24) & 0xFF) as f32;
    let new_a = (a * opacity.clamp(0.0, 1.0)).round().clamp(0.0, 255.0) as u32;
    (argb & 0x00FF_FFFF) | (new_a << 24)
}

pub(crate) fn parse_rgb_channel(s: &str) -> Option<u8> {
    if let Some(pct) = s.strip_suffix('%') {
        let v = pct.parse::<f32>().ok()?;
        Some((v * 2.55).round().clamp(0.0, 255.0) as u8)
    } else {
        let v = s.parse::<f32>().ok()?;
        Some(v.round().clamp(0.0, 255.0) as u8)
    }
}

pub(crate) fn parse_alpha_channel(s: &str) -> Option<u8> {
    if let Some(pct) = s.strip_suffix('%') {
        let v = pct.parse::<f32>().ok()?;
        Some((v * 2.55).round().clamp(0.0, 255.0) as u8)
    } else {
        let v = s.parse::<f32>().ok()?;
        Some((v * 255.0).round().clamp(0.0, 255.0) as u8)
    }
}

pub(crate) fn hsl_to_rgb(h_deg: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let h = ((h_deg % 360.0) + 360.0) % 360.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (((h / 60.0) % 2.0) - 1.0).abs());
    let m = l - c * 0.5;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

#[path = "canvas2d_retained.rs"]
mod canvas2d_retained;
#[path = "canvas2d_scene.rs"]
mod canvas2d_scene;
#[path = "canvas2d_svg.rs"]
mod canvas2d_svg;
#[cfg(test)]
#[path = "canvas2d_tests.rs"]
mod canvas2d_tests;

pub use canvas2d_retained::*;
pub use canvas2d_scene::*;
pub use canvas2d_svg::*;
