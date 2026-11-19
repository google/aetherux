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

//! Retained scenes: an `<svg>` lowered to one or more `AE2D` lists.
//!
//! An immediate surface (`<canvas draw>`) produces a list up to 120 times a
//! second, so its list keeps the per-list caps ([`ListLimits::DEFAULT`]). A
//! retained scene is produced once per input change and replayed, so it may
//! split into several lists ("chunks"), each within the per-list caps, under
//! a whole-scene budget ([`SceneBudget`]).
//!
//! Each chunk is self-contained: it replays the root `viewBox` and every
//! enclosing group's transform, opacity and clip, then the leaf shapes in its
//! range. A leaf that does not fit ends the chunk before it; a leaf that does
//! not fit even alone is kept truncated. Decoders need no new bounds.
//!
//! One chunk is a plain `AE2D` list, byte-compatible with every decoder.
//! Several are wrapped as `AE2S`: `"AE2S"`, `u16` version, `u16` chunk count,
//! then per chunk a `u32` length and its `AE2D` bytes (little-endian).

use super::*;

/// `AE2S` magic: several `AE2D` lists that draw in order.
pub const AE2S_MAGIC: [u8; 4] = *b"AE2S";
pub const AE2S_VERSION: u16 = 1;
pub const AE2S_HEADER_BYTES: usize = 8;

/// Commands and bytes a chunk keeps free to close its open groups after
/// its last leaf (two per group level, plus a batch's paint and fill).
pub(crate) const CHUNK_RESERVE_COMMANDS: u32 = 2 * SECURITY_SVG_MAX_DEPTH as u32 + 16;
pub(crate) const CHUNK_RESERVE_BYTES: usize = 64 * SECURITY_SVG_MAX_DEPTH + 256;

/// Per-chunk encoder limits leaving room to close open groups cleanly.
pub(crate) const CHUNK_LIST_LIMITS: ListLimits = ListLimits {
    commands: SECURITY_CANVAS_MAX_COMMANDS - CHUNK_RESERVE_COMMANDS,
    bytes: SECURITY_CANVAS_MAX_BYTES - CHUNK_RESERVE_BYTES,
    cost: SECURITY_CANVAS_MAX_COST - CHUNK_RESERVE_COMMANDS as u64,
};

/// What a retained scene may total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneBudget {
    pub max_chunks: usize,
    pub max_cost: u64,
}

impl SceneBudget {
    pub const TRUSTED: SceneBudget = SceneBudget {
        max_chunks: SECURITY_SVG_MAX_SCENE_CHUNKS,
        max_cost: SECURITY_SVG_MAX_SCENE_COST,
    };
    pub const UNTRUSTED: SceneBudget = SceneBudget {
        max_chunks: SECURITY_SVG_MAX_SCENE_CHUNKS_UNTRUSTED,
        max_cost: SECURITY_SVG_MAX_SCENE_COST / 4,
    };
    /// One list, as an immediate surface.
    pub const SINGLE: SceneBudget =
        SceneBudget { max_chunks: 1, max_cost: SECURITY_CANVAS_MAX_COST };

    pub fn for_route(trusted: bool) -> Self {
        if trusted {
            Self::TRUSTED
        } else {
            Self::UNTRUSTED
        }
    }
}

/// A compiled retained scene.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SceneOutput {
    /// Finished `AE2D` lists, drawn in order.
    pub chunks: Vec<Vec<u8>>,
    /// `[start, end)` leaf range covered by each chunk in `chunks`.
    pub chunk_ranges: Vec<(usize, usize)>,
    /// Raster cost of each chunk in `chunks`.
    pub chunk_costs: Vec<u64>,
    /// Some of the scene was dropped (a chunk flags it too).
    pub truncated: bool,
    /// Total raster cost.
    pub cost: u64,
}

impl SceneOutput {
    /// One chunk as plain `AE2D`; several as `AE2S`.
    pub fn into_bytes(mut self) -> Vec<u8> {
        match self.chunks.len() {
            0 => Canvas2DEncoder::new().into_bytes(),
            1 => self.chunks.pop().unwrap_or_default(),
            _ => encode_ae2s(&self.chunks),
        }
    }
}

/// Wraps `AE2D` lists as one `AE2S` scene.
pub fn encode_ae2s(chunks: &[Vec<u8>]) -> Vec<u8> {
    let count = chunks.len().min(u16::MAX as usize);
    let total: usize = chunks.iter().take(count).map(|c| 4 + c.len()).sum();
    let mut out = Vec::with_capacity(AE2S_HEADER_BYTES + total);
    out.extend_from_slice(&AE2S_MAGIC);
    out.extend_from_slice(&AE2S_VERSION.to_le_bytes());
    out.extend_from_slice(&(count as u16).to_le_bytes());
    for chunk in chunks.iter().take(count) {
        out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

/// The `AE2D` lists in `bytes`: itself for a plain list, the chunks of an
/// `AE2S` scene (at most `SECURITY_SVG_MAX_SCENE_CHUNKS`, each at most
/// `SECURITY_CANVAS_MAX_BYTES`), or none if malformed.
pub fn split_ae2d_scene(bytes: &[u8]) -> Vec<&[u8]> {
    if bytes.len() >= 4 && bytes[0..4] == AE2D_MAGIC {
        return vec![bytes];
    }
    if bytes.len() < AE2S_HEADER_BYTES || bytes[0..4] != AE2S_MAGIC {
        return Vec::new();
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != AE2S_VERSION {
        return Vec::new();
    }
    let count = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
    if count == 0 || count > SECURITY_SVG_MAX_SCENE_CHUNKS {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(count);
    let mut at = AE2S_HEADER_BYTES;
    for _ in 0..count {
        let Some(len_bytes) = bytes.get(at..at + 4) else { return Vec::new() };
        let len =
            u32::from_le_bytes([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]]) as usize;
        at += 4;
        let Some(chunk) = bytes.get(at..at.saturating_add(len)) else { return Vec::new() };
        if len > SECURITY_CANVAS_MAX_BYTES || len < AE2D_HEADER_BYTES || chunk[0..4] != AE2D_MAGIC {
            return Vec::new();
        }
        out.push(chunk);
        at += len;
    }
    out
}

/// Whether `bytes` (either a single `AE2D` list or a multi-list `AE2S` scene)
/// carries `AE2D_FLAG_FRAME_TRUNCATED` on any list.
pub fn ae2d_scene_is_truncated(bytes: &[u8]) -> bool {
    split_ae2d_scene(bytes).into_iter().any(|list| {
        list.len() >= AE2D_HEADER_BYTES
            && (u16::from_le_bytes([list[6], list[7]]) & AE2D_FLAG_FRAME_TRUNCATED) != 0
    })
}

static TRUNCATION_WARNINGS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn warn_truncated(chunks: usize, budget: SceneBudget, cost: u64) {
    // A truncated animated scene recompiles every frame; warn a few times.
    if TRUNCATION_WARNINGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 8 {
        aether_warn!(
            "[Aether SVG] scene truncated at {chunks} lists / cost {cost} (budget {} lists, cost {})",
            budget.max_chunks,
            budget.max_cost
        );
    }
}

/// Compiles an `<svg>` (plus any `SvgElementView`s attached to child nodes)
/// into a retained scene within `budget`. Root playback controls integrate
/// into the host-kept `playback` once, then every chunk shares the frame.
#[allow(clippy::too_many_arguments)]
pub fn compile_svg_scene<'a>(
    root: SvgElementView<'a>,
    extra_children: &[SvgElementView<'a>],
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    target_width: f32,
    target_height: f32,
    playback: Option<&mut SvgPlayback>,
    current_color: u32,
    budget: SceneBudget,
) -> SceneOutput {
    compile_svg_scene_from_leaf(
        root,
        extra_children,
        state,
        frame,
        target_width,
        target_height,
        playback,
        current_color,
        budget,
        0,
        0,
        0,
    )
}

/// Compiles retained chunks starting at leaf `start_leaf`,given `prior_chunks`
/// and `prior_cost` already accounted against `budget`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compile_svg_scene_from_leaf<'a>(
    root: SvgElementView<'a>,
    extra_children: &[SvgElementView<'a>],
    state: &Arc<StateStore>,
    frame: Option<&CelFrameContext>,
    target_width: f32,
    target_height: f32,
    playback: Option<&mut SvgPlayback>,
    current_color: u32,
    budget: SceneBudget,
    start_leaf: usize,
    prior_chunks: usize,
    prior_cost: u64,
) -> SceneOutput {
    let mut defs: HashMap<String, SvgDefEntry<'a>> = HashMap::new();
    collect_svg_defs(root, &mut defs, 0);
    for extra in extra_children {
        collect_svg_defs(*extra, &mut defs, 0);
    }
    let (vp_w, vp_h) = svg_viewport_size(root, target_width, target_height);
    let raw_t_ms = frame.map(|f| f.t * 1000.0).unwrap_or(0.0);
    let (comp_dur_ms, has_indefinite_repeat) = svg_composition_timing(root, extra_children);
    let playback = resolve_svg_playback(
        root,
        state,
        frame,
        raw_t_ms,
        comp_dur_ms,
        has_indefinite_repeat,
        playback,
    );
    let animated = comp_dur_ms > 0.0 || playback.force_freeze;

    let max_chunks = budget.max_chunks.max(1);
    let mut out = SceneOutput { cost: prior_cost, ..Default::default() };
    let mut start = start_leaf;
    loop {
        let mut enc = Canvas2DEncoder::with_limits(CHUNK_LIST_LIMITS);
        if animated {
            enc.set_animation_status(
                playback.completed,
                playback.is_playing,
                playback.stopped,
                playback.loops,
                playback.effective_progress,
            );
        }
        let mut ctx = SvgCompileCtx {
            state,
            frame,
            t_ms: playback.t_ms,
            force_freeze: playback.force_freeze,
            defs: &defs,
            anim_budget: SECURITY_SVG_MAX_ANIMATIONS,
            vp_w,
            vp_h,
            current_color,
            window: Some(LeafWindow::from(start)),
        };
        compile_svg_pass(&mut enc, root, extra_children, &mut ctx, target_width, target_height);
        let w = ctx.window.unwrap_or_else(|| LeafWindow::from(start));
        if start > 0 && w.emitted == 0 {
            // The previous chunk ended right at the last leaf.
            break;
        }
        let more = w.filled();
        if w.truncated {
            out.truncated = true;
        }
        let chunk_cost = enc.cost();
        let over_cost = out.cost.saturating_add(chunk_cost) > budget.max_cost;
        let last_allowed = prior_chunks + out.chunks.len() + 1 >= max_chunks;
        if over_cost {
            out.truncated = true;
            if let Some(last) = out.chunks.last_mut() {
                set_truncated_flag(last);
            } else {
                // Even the first chunk exceeded max_cost; emit an empty truncated header.
                let mut empty = Canvas2DEncoder::new();
                empty.capped = true;
                out.chunks.push(empty.into_bytes());
                out.chunk_ranges.push((start, start));
                out.chunk_costs.push(0);
            }
            break;
        }
        out.cost += chunk_cost;
        if w.truncated {
            enc.capped = true;
        }
        if more && last_allowed {
            out.truncated = true;
            enc.capped = true;
        }
        let leaf_end = if more { w.end } else { start + w.emitted };
        out.chunks.push(enc.into_bytes());
        out.chunk_ranges.push((start, leaf_end));
        out.chunk_costs.push(chunk_cost);
        if more && !last_allowed {
            start = w.end;
        } else {
            break;
        }
    }
    if out.truncated {
        warn_truncated(prior_chunks + out.chunks.len(), budget, out.cost);
    }
    out
}

pub(crate) fn set_truncated_flag(list: &mut [u8]) {
    if list.len() >= AE2D_HEADER_BYTES {
        let flags = u16::from_le_bytes([list[6], list[7]]) | AE2D_FLAG_FRAME_TRUNCATED;
        list[6..8].copy_from_slice(&flags.to_le_bytes());
    }
}
