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

//! Pure-Rust headless 2D rasterizer and interactive step runner for Aether UX.
//!
//! Loads a compiled `.pb` (`UIScreen` or `LayoutResponse`), evaluates initial
//! state and state-derivation scripts via `AotEngine`, solves layout and paint
//! via `build_viewport_headless_flat_scene`, and replays the 14-opcode
//! `FlatSceneSnapshot` display list onto a `tiny_skia::Pixmap` with real
//! TrueType/OpenType glyph outlines from `fast_text`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aether_client_core_shared::ast_evaluator::{AstEvaluator, EvaluatedValue};
use aether_client_core_shared::fast_text::{self, INTS_PER_POSITIONED_RUN};
use aether_client_core_shared::flat_ops::{
    decode_ops, BORDER_DASHED, BORDER_DOTTED, GRADIENT_RADIAL, OP_DRAW_BORDER, OP_DRAW_BOX_SHADOW,
    OP_DRAW_GLYPH_RUN, OP_DRAW_GRADIENT, OP_DRAW_IMAGE_SLOT, OP_DRAW_RECT, OP_DRAW_RRECT,
    OP_DRAW_SVG_PATH, OP_POP_ALPHA, OP_POP_CLIP, OP_POP_TRANSLATE, OP_PUSH_ALPHA,
    OP_PUSH_CLIP_RRECT, OP_PUSH_TRANSLATE, SCALE_CONTAIN, SCALE_COVER, SCALE_FILL, SCALE_NONE,
    SCALE_SCALE_DOWN,
};
use aether_client_core_shared::flat_scene::{
    build_viewport_headless_flat_scene, FlatSceneSnapshot,
};
use aether_client_core_shared::upb_node_tree::{NodeHandle, UpbNodeTree, INVALID_NODE_HANDLE};
use aether_client_core_shared::{upb_parser, AotEngine, StateStore, UIViewportState};
use aether_layout_solver::Size;
use layout_rust_proto::{CommandView, LiteralValueView, NodeType, UINodeView};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder};
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint,
    PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, SpreadMode, Stroke, StrokeDash,
    Transform,
};

/// Quarter-circle cubic Bézier handle factor (`4 * (sqrt(2) - 1) / 3`).
const KAPPA: f32 = 0.552_284_8;

/// Configuration for a headless render session.
#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub width_dp: f32,
    pub height_dp: f32,
    pub density: f32,
    pub font_scale: f32,
    pub is_rtl: bool,
    pub dark: bool,
    pub background_argb: Option<u32>,
    pub assets_dir: Option<PathBuf>,
    pub initial_state_json: Option<String>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            width_dp: 390.0,
            height_dp: 844.0,
            density: 1.0,
            font_scale: 1.0,
            is_rtl: false,
            dark: false,
            background_argb: None,
            assets_dir: None,
            initial_state_json: None,
        }
    }
}

/// Comparison metrics against a golden PNG image.
#[derive(Debug, Clone)]
pub struct GoldenComparison {
    pub width: u32,
    pub height: u32,
    pub mismatched_pixels: u64,
    pub total_pixels: u64,
    /// Pixel-exact match ratio (`0.0..=1.0`, within per-channel tolerance `<= 2`).
    pub pixel_accuracy: f64,
    /// Mean normalized RGBA similarity (`0.0..=1.0`).
    pub mean_similarity: f64,
}

/// Result of one capture step in a multi-step interactive script.
#[derive(Debug, Clone)]
pub struct StepCaptureReport {
    pub name: String,
    pub output_path: PathBuf,
    pub width_px: u32,
    pub height_px: u32,
    pub comparison: Option<GoldenComparison>,
}

/// Cached decoded RGBA image asset.
#[derive(Debug, Clone)]
struct DecodedAssetImage {
    pixmap: Pixmap,
    width_px: u32,
    height_px: u32,
}

/// Rasterizes SVG bytes (path-based icons) to straight-alpha RGBA at `scale` px per SVG
/// user unit, using the renderer's built-in SVG path decoder. Used to inject SVG asset
/// support into the format-neutral `aether_mock_inspect` crate.
pub fn rasterize_svg_asset(bytes: &[u8], scale: f32) -> Option<image::RgbaImage> {
    let decoded = decode_svg_asset(bytes)?;
    let (pw, ph) = (decoded.pixmap.width(), decoded.pixmap.height());
    let mut rgba = image::RgbaImage::new(pw, ph);
    for (i, px) in decoded.pixmap.pixels().iter().enumerate() {
        let c = px.demultiply();
        rgba.put_pixel(
            i as u32 % pw,
            i as u32 / pw,
            image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]),
        );
    }
    let tw = ((decoded.width_px as f32) * scale).round().max(1.0) as u32;
    let th = ((decoded.height_px as f32) * scale).round().max(1.0) as u32;
    Some(image::imageops::resize(&rgba, tw, th, image::imageops::FilterType::Triangle))
}

/// Stateful headless render session holding a live `StateStore`, `AotEngine`,
/// and `UIViewportState`. Supports single-shot PNG rendering as well as
/// multi-step interactive gestures (`tap`, `drag`, `resize`, `set_state`).
pub struct RenderSession {
    pub store: Arc<StateStore>,
    pub engine: AotEngine,
    pub viewport: Arc<UIViewportState>,
    pub options: RenderOptions,
    image_cache: RefCell<HashMap<String, Option<Arc<DecodedAssetImage>>>>,
    js_bundle_loaded: bool,
    script_errors: RefCell<Vec<ScriptError>>,
    known_state_keys: RefCell<std::collections::BTreeSet<String>>,
}

/// A script action that threw (an event handler or a lifecycle action).
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptError {
    /// The action's trigger (`onClick`, `onMount`, ...), or `lifecycle`.
    pub trigger: String,
    /// The script payload that ran.
    pub script: String,
    /// The engine's error message.
    pub error: String,
}

/// The error a script execution response reports, if the script threw.
fn script_error_from_response(response: &[u8]) -> Option<String> {
    use protobuf::Parse as _;
    let resp = layout_rust_proto::ScriptExecutionResponse::parse(response).ok()?;
    let result = resp.result().to_str().unwrap_or_default().trim().to_string();
    let is_error = result.starts_with("Boa Exception")
        || ["Error:", "TypeError", "ReferenceError", "RangeError", "SyntaxError"]
            .iter()
            .any(|p| result.starts_with(p));
    is_error.then_some(result)
}

static HEADLESS_LINKER: std::sync::Mutex<Option<aether_styles::InlineLinker>> =
    std::sync::Mutex::new(None);

/// Seeds the headless style linker and global design-token resolver with the
/// application's compiled `StyleSheet` rules and `DesignTokens` wire bytes so
/// that `RenderSession::from_pb_bytes` and `audit_pb_bytes_into_sink` evaluate
/// unlinked route `.pb` payloads with full CSS class rules and light/dark tokens.
pub fn configure_headless_style_context(
    stylesheet: Option<layout_rust_proto::StyleSheetView<'_>>,
    tokens_pb_bytes: Option<&[u8]>,
) {
    if let Some(tokens) = tokens_pb_bytes {
        if !tokens.is_empty() {
            aether_client_core_shared::token_resolver::aether_load_tokens_bytes(tokens.to_vec());
        }
    }
    let mut guard = HEADLESS_LINKER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(sheet) = stylesheet {
        let mut index = aether_styles::RuleIndex::new();
        index.add_sheet(sheet, "app");
        *guard = Some(aether_styles::InlineLinker::with_rules(index));
    } else if guard.is_none() {
        *guard = Some(aether_styles::InlineLinker::new());
    }
}

fn ensure_linked_payload(pb_bytes: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    use protobuf::{Parse as _, Serialize as _};
    if let Some(mut env) = upb_parser::parse_layout_envelope(pb_bytes) {
        let (screen_bytes, _) =
            aether_client_core_shared::upb_node_tree::split_dev_marker(env.visual_tree());
        if let Ok(screen) = layout_rust_proto::UIScreen::parse(screen_bytes) {
            if screen.has_root() && screen.style_table_hash().is_empty() {
                let mut guard = HEADLESS_LINKER.lock().unwrap_or_else(|e| e.into_inner());
                let linker = guard.get_or_insert_with(aether_styles::InlineLinker::new);
                if let Some((linked_screen, _)) = linker.link(screen_bytes) {
                    let table_bytes = linker.table_bytes();
                    if !table_bytes.is_empty() {
                        let _ =
                            aether_client_core_shared::token_resolver::aether_load_style_table_bytes(
                                table_bytes,
                            );
                    }
                    env.set_visual_tree(linked_screen);
                    if let Ok(serialized) = env.serialize() {
                        return std::borrow::Cow::Owned(serialized);
                    }
                }
            }
        }
        return std::borrow::Cow::Borrowed(pb_bytes);
    }
    let (stripped, _) = aether_client_core_shared::upb_node_tree::split_dev_marker(pb_bytes);
    if let Ok(screen) = layout_rust_proto::UIScreen::parse(stripped) {
        if screen.has_root() && screen.style_table_hash().is_empty() {
            let mut guard = HEADLESS_LINKER.lock().unwrap_or_else(|e| e.into_inner());
            let linker = guard.get_or_insert_with(aether_styles::InlineLinker::new);
            if let Some((linked_screen, _)) = linker.link(stripped) {
                let table_bytes = linker.table_bytes();
                if !table_bytes.is_empty() {
                    let _ =
                        aether_client_core_shared::token_resolver::aether_load_style_table_bytes(
                            table_bytes,
                        );
                }
                return std::borrow::Cow::Owned(linked_screen);
            }
        }
    }
    std::borrow::Cow::Borrowed(pb_bytes)
}

impl RenderSession {
    /// Creates and initializes a headless render session from serialized `.pb`
    /// bytes (`UIScreen` or `LayoutResponse`).
    pub fn from_pb_bytes(pb_bytes: &[u8], options: RenderOptions) -> Result<Self, String> {
        fast_text::ensure_headless_fonts();
        let linked_bytes = ensure_linked_payload(pb_bytes);
        let store = Arc::new(StateStore::new());
        let engine = AotEngine::new(store.clone(), None);
        let viewport = Arc::new(UIViewportState::new());
        viewport.set_state_store(store.clone());

        let scheme = if options.dark { "dark" } else { "light" };
        let env_h = if options.height_dp > 0.0 { options.height_dp } else { 844.0 };
        aether_client_core_shared::token_resolver::set_color_scheme_dark(options.dark);
        store.set_state("props.sys.theme".to_string(), scheme.to_string());
        engine.update_environment(
            scheme.to_string(),
            options.font_scale as f64,
            options.width_dp as f64,
            env_h as f64,
            "android".to_string(),
        );

        upb_parser::apply_serialized_layout(&linked_bytes, &viewport, store.clone(), None)
            .map_err(|e| format!("Failed to parse serialized layout proto: {e}"))?;

        let mut js_bundle_loaded = false;
        if !viewport.get_script_module().is_empty() {
            let _ =
                engine.load_js_bundle(include_str!("../../core/src/shared_bundle.js").to_owned());
            js_bundle_loaded = true;
        }

        if let Some(raw_state) = &options.initial_state_json {
            apply_json_state_overrides(raw_state, &store, &viewport)?;
        }

        // Re-apply environment so stashed media queries evaluate against the
        // viewport dimensions, then run top-level state derivation.
        store.set_state("props.sys.theme".to_string(), scheme.to_string());
        engine.update_environment(
            scheme.to_string(),
            options.font_scale as f64,
            options.width_dp as f64,
            env_h as f64,
            "android".to_string(),
        );
        let _ = viewport.apply_color_scheme(options.dark);
        engine.run_state_derivation(viewport.clone());
        flush_state_changes(&store, &viewport, &engine);

        let mut known_state_keys = std::collections::BTreeSet::new();
        collect_proto_state_keys(&linked_bytes, &mut known_state_keys);
        if let Some(raw_state) = &options.initial_state_json {
            if let Ok(serde_json::Value::Object(map)) =
                serde_json::from_str::<serde_json::Value>(raw_state.trim())
            {
                for k in map.keys() {
                    let clean = k.strip_prefix("state.").unwrap_or(k).to_string();
                    if !clean.is_empty() {
                        known_state_keys.insert(clean);
                    }
                }
            }
        }

        let mut session = Self {
            store,
            engine,
            viewport,
            options,
            image_cache: RefCell::new(HashMap::new()),
            js_bundle_loaded,
            script_errors: RefCell::new(Vec::new()),
            known_state_keys: RefCell::new(known_state_keys),
        };
        // Mount the screen's lifecycle scopes before the first render, as
        // native clients do: this runs dynamic `useState` initializers.
        session.run_lifecycle_passes();
        Ok(session)
    }

    /// Builds the current [`FlatSceneSnapshot`] for the viewport.
    pub fn render_scene(&self) -> Result<Arc<FlatSceneSnapshot>, String> {
        let density = self.options.density.max(0.1);
        let width_px = if self.options.width_dp > 0.0 {
            (self.options.width_dp * density).round() as i32
        } else {
            0
        };
        let height_px = if self.options.height_dp > 0.0 {
            (self.options.height_dp * density).round() as i32
        } else {
            0
        };
        let lookup_image = |url: &str| -> Option<Size<f32>> {
            let img = self.load_asset_image(url)?;
            Some(Size::new(img.width_px as f32 / density, img.height_px as f32 / density))
        };
        build_viewport_headless_flat_scene(
            &self.viewport,
            width_px,
            height_px,
            density,
            self.options.font_scale.max(0.1),
            self.options.is_rtl,
            self.options.dark,
            INVALID_NODE_HANDLE,
            Some(&lookup_image),
        )
        .map_err(|f| {
            format!("Headless scene build failed (reasons={:#x}, detail={})", f.reasons, f.detail)
        })
    }

    /// Rasterizes the current viewport state into a [`tiny_skia::Pixmap`].
    pub fn render_pixmap(&self) -> Result<Pixmap, String> {
        let scene = self.render_scene()?;
        self.rasterize_scene(&scene)
    }

    /// Rasterizes a [`FlatSceneSnapshot`] into a [`tiny_skia::Pixmap`].
    pub fn rasterize_scene(&self, scene: &FlatSceneSnapshot) -> Result<Pixmap, String> {
        let w = scene.width_px.max(1) as u32;
        let h = scene.height_px.max(1) as u32;
        let mut pixmap =
            Pixmap::new(w, h).ok_or_else(|| format!("Failed to allocate {w}x{h} Pixmap"))?;

        let default_bg = if self.options.dark { 0xFF12_1212 } else { 0xFFFF_FFFF };
        let bg_argb = self.options.background_argb.unwrap_or(default_bg);
        pixmap.fill(argb_to_color(bg_argb, 1.0));

        let mut replayer = SceneReplayer {
            session: self,
            scene,
            pixmap: &mut pixmap,
            clip_stack: Vec::new(),
            alpha_stack: vec![1.0],
            translate_stack: vec![(0.0, 0.0)],
        };
        replayer.replay()?;
        if let Some(tree) = self.viewport.current_render_tree() {
            replayer.paint_hybrid_mounts(&tree);
        }
        Ok(pixmap)
    }

    /// Renders the current viewport state and encodes it as PNG bytes.
    pub fn render_png_bytes(&self) -> Result<Vec<u8>, String> {
        let pixmap = self.render_pixmap()?;
        pixmap.encode_png().map_err(|e| format!("Failed to encode PNG: {e}"))
    }

    /// Renders the current viewport state and writes the PNG to `output_path`.
    pub fn render_to_file(&self, output_path: &Path) -> Result<Arc<FlatSceneSnapshot>, String> {
        let scene = self.render_scene()?;
        let pixmap = self.rasterize_scene(&scene)?;
        if let Some(parent) = output_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
            }
        }
        pixmap
            .save_png(output_path)
            .map_err(|e| format!("Failed to write PNG to {}: {e}", output_path.display()))?;
        Ok(scene)
    }

    /// Resizes the viewport in dp, re-evaluating media queries and state derivations.
    pub fn resize(&mut self, width_dp: f32, height_dp: f32) {
        self.configure_viewport(
            width_dp,
            height_dp,
            self.options.density,
            self.options.font_scale,
            self.options.is_rtl,
            self.options.dark,
        );
    }

    /// Reconfigures viewport dimensions, density, font scale, layout direction, and
    /// color scheme in-place, re-evaluating media queries and state derivations.
    pub fn configure_viewport(
        &mut self,
        width_dp: f32,
        height_dp: f32,
        density: f32,
        font_scale: f32,
        is_rtl: bool,
        dark: bool,
    ) {
        let prev_dark = self.options.dark;
        self.options.width_dp = width_dp.max(1.0);
        self.options.height_dp = height_dp.max(0.0);
        self.options.density = density.max(0.1);
        self.options.font_scale = font_scale.max(0.1);
        self.options.is_rtl = is_rtl;
        self.options.dark = dark;
        let scheme = if dark { "dark" } else { "light" };
        let env_h = if self.options.height_dp > 0.0 { self.options.height_dp } else { 844.0 };
        self.store.set_state("props.sys.theme".to_string(), scheme.to_string());
        self.engine.update_environment(
            scheme.to_string(),
            self.options.font_scale as f64,
            self.options.width_dp as f64,
            env_h as f64,
            "android".to_string(),
        );
        let _ = prev_dark;
        let _ = self.viewport.apply_color_scheme(dark);
        self.engine.run_state_derivation(self.viewport.clone());
        flush_state_changes(&self.store, &self.viewport, &self.engine);
        self.run_lifecycle_passes();
    }

    /// Sets a state key directly and reconciles the viewport tree.
    pub fn set_state(&mut self, key: &str, value: &str) {
        let clean = key.strip_prefix("state.").unwrap_or(key).trim();
        if !clean.is_empty() {
            self.known_state_keys.borrow_mut().insert(clean.to_string());
        }
        self.store.set_state(clean.to_string(), value.to_string());
        flush_state_changes(&self.store, &self.viewport, &self.engine);
        self.run_lifecycle_passes();
    }

    /// Returns a JSON object snapshot of all route-scoped state keys known to this session.
    pub fn state_snapshot_json(&self) -> serde_json::Value {
        let mut keys = self.known_state_keys.borrow().clone();
        if let Some(tree) = self.viewport.current_render_tree() {
            let mut stack = vec![tree.root()];
            while let Some(h) = stack.pop() {
                if h == INVALID_NODE_HANDLE {
                    continue;
                }
                if let Some(node) = tree.node(h) {
                    let ik = node.input_state_key().to_str().unwrap_or("").trim();
                    if !ik.is_empty() {
                        keys.insert(ik.strip_prefix("state.").unwrap_or(ik).to_string());
                    }
                    for b in node.state_bindings() {
                        if b.has_ast() {
                            if let Some(sk) = extract_ident_state_key(b.ast()) {
                                keys.insert(sk);
                            }
                        }
                    }
                    for act in node.actions() {
                        for cmd in act.commands() {
                            collect_command_state_keys(cmd, &mut keys);
                        }
                    }
                }
                let cc = tree.child_count(h);
                for idx in 0..cc {
                    let child = tree.child(h, idx);
                    if child != INVALID_NODE_HANDLE {
                        stack.push(child);
                    }
                }
            }
        }
        let mut map = serde_json::Map::new();
        for key in keys {
            if key.starts_with("props.sys.") || key.starts_with("sys.") || key.starts_with("__") {
                continue;
            }
            if let Some(val_str) = self.store.get_state(key.clone()) {
                let json_val = serde_json::from_str::<serde_json::Value>(&val_str)
                    .unwrap_or(serde_json::Value::String(val_str));
                map.insert(key, json_val);
            }
        }
        serde_json::Value::Object(map)
    }

    /// Resolves an interactive or labeled node by `node_id`, `test_id`, `a11y_label`, or
    /// visible text content, taps its center in dp coordinates, and returns
    /// `(center_x_dp, center_y_dp, hit)`.
    pub fn tap_target(&mut self, target: &str) -> Result<(f32, f32, bool), String> {
        let query = target.trim();
        if query.is_empty() {
            return Err("tap_target query cannot be empty".to_string());
        }
        if query.contains('|') {
            for cand in query.split('|') {
                let c = cand.trim();
                if !c.is_empty() {
                    if let Ok((cx, cy, hit)) = self.tap_target(c) {
                        if hit {
                            return Ok((cx, cy, true));
                        }
                    }
                }
            }
            return Err(format!("No node matched any candidate in `{query}`"));
        }
        let scene = self.render_scene()?;
        let density = self.options.density.max(0.1);
        let Some(tree) = self.viewport.current_render_tree() else {
            return Err("No active render tree in viewport".to_string());
        };

        let mut candidates: Vec<(NodeHandle, [f32; 4], Vec<String>)> = Vec::new();
        let collect_node_strings = |h: NodeHandle| -> Vec<String> {
            let mut out = Vec::new();
            if let Some(node) = tree.node(h) {
                for raw in [
                    node.id().to_str().unwrap_or(""),
                    node.a11y_label().to_str().unwrap_or(""),
                    node.text_value().to_str().unwrap_or(""),
                ] {
                    let s = raw.trim();
                    if !s.is_empty() {
                        out.push(s.to_string());
                    }
                }
            }
            if let Some(coal) = tree.coalesced_text(h) {
                let s = coal.trim();
                if !s.is_empty() {
                    out.push(s.to_string());
                }
            }
            out
        };

        for m in scene.hybrid_mounts.iter().rev() {
            candidates.push((
                m.node_handle,
                [m.x, m.y, m.x + m.w, m.y + m.h],
                collect_node_strings(m.node_handle),
            ));
        }
        for an in scene.a11y_nodes.iter().rev() {
            let mut strs = collect_node_strings(an.node_handle);
            for idx in [an.label, an.test_tag, an.description] {
                if idx >= 0 {
                    if let Some(s) = scene.strings.get(idx as usize) {
                        let trimmed = s.trim();
                        if !trimmed.is_empty() {
                            strs.push(trimmed.to_string());
                        }
                    }
                }
            }
            candidates.push((an.node_handle, an.rect, strs));
        }
        for hr in scene.hit_regions.iter().rev() {
            candidates.push((hr.node_handle, hr.rect, collect_node_strings(hr.node_handle)));
        }
        if let Some(ref meta) = scene.paint_meta {
            for slot in meta.nodes.iter().rev() {
                candidates.push((slot.handle, slot.border_box, collect_node_strings(slot.handle)));
            }
        }

        let q_lower = query.to_ascii_lowercase();
        let matched_rect = candidates
            .iter()
            .find(|(_, _, strs)| strs.iter().any(|s| s == query))
            .or_else(|| {
                candidates
                    .iter()
                    .find(|(_, _, strs)| strs.iter().any(|s| s.to_ascii_lowercase() == q_lower))
            })
            .or_else(|| {
                candidates.iter().find(|(_, _, strs)| {
                    strs.iter().any(|s| s.to_ascii_lowercase().contains(&q_lower))
                })
            })
            .map(|(_, rect, _)| *rect);

        let Some([l, t, r, b]) = matched_rect else {
            return Err(format!("No node matched target `{query}` by id, a11yLabel, or text"));
        };
        let cx_dp = ((l + r) * 0.5) / density;
        let cy_dp = ((t + b) * 0.5) / density;
        let hit = self.tap(cx_dp, cy_dp)?;
        Ok((cx_dp, cy_dp, hit))
    }

    /// Simulates a tap at `(x_dp, y_dp)` in viewport dp coordinates.
    /// Returns `Ok(true)` if an interactive node or control was hit and activated.
    pub fn tap(&mut self, x_dp: f32, y_dp: f32) -> Result<bool, String> {
        let scene = self.render_scene()?;
        let density = self.options.density.max(0.1);
        let x_px = x_dp * density;
        let y_px = y_dp * density;

        let Some(tree) = self.viewport.current_render_tree() else {
            return Ok(false);
        };

        // 1. Check hybrid mounts back-to-front (Checkboxes, Switches, Radios, Sliders).
        for m in scene.hybrid_mounts.iter().rev() {
            if x_px >= m.x && x_px <= m.x + m.w && y_px >= m.y && y_px <= m.y + m.h {
                let coords = GestureCoords {
                    x_dp,
                    y_dp,
                    local_x_dp: x_dp - (m.x / density),
                    local_y_dp: y_dp - (m.y / density),
                    dx_dp: 0.0,
                    dy_dp: 0.0,
                };
                if self.activate_node_tap(&tree, m.node_handle, x_px, m.x, m.w, coords)? {
                    return Ok(true);
                }
            }
        }

        // 2. Check hit regions back-to-front (paint order).
        for hr in scene.hit_regions.iter().rev() {
            let [l, t, r, b] = hr.rect;
            if x_px >= l && x_px <= r && y_px >= t && y_px <= b {
                let coords = GestureCoords {
                    x_dp,
                    y_dp,
                    local_x_dp: x_dp - (l / density),
                    local_y_dp: y_dp - (t / density),
                    dx_dp: 0.0,
                    dy_dp: 0.0,
                };
                if self.activate_node_tap(
                    &tree,
                    hr.node_handle,
                    x_px,
                    l,
                    (r - l).max(1.0),
                    coords,
                )? {
                    return Ok(true);
                }
            }
        }

        // 3. Check a11y nodes back-to-front as a fallback if a clickable ancestor was merged.
        for an in scene.a11y_nodes.iter().rev() {
            let [l, t, r, b] = an.rect;
            if x_px >= l && x_px <= r && y_px >= t && y_px <= b {
                let coords = GestureCoords {
                    x_dp,
                    y_dp,
                    local_x_dp: x_dp - (l / density),
                    local_y_dp: y_dp - (t / density),
                    dx_dp: 0.0,
                    dy_dp: 0.0,
                };
                if self.activate_node_tap(
                    &tree,
                    an.node_handle,
                    x_px,
                    l,
                    (r - l).max(1.0),
                    coords,
                )? {
                    return Ok(true);
                }
            }
        }

        Ok(false)
    }

    /// Simulates a drag gesture from `(x0_dp, y0_dp)` to `(x1_dp, y1_dp)` in dp.
    pub fn drag(&mut self, x0_dp: f32, y0_dp: f32, x1_dp: f32, y1_dp: f32) -> Result<bool, String> {
        let scene = self.render_scene()?;
        let density = self.options.density.max(0.1);
        let x0_px = x0_dp * density;
        let y0_px = y0_dp * density;
        let x1_px = x1_dp * density;

        let Some(tree) = self.viewport.current_render_tree() else {
            return Ok(false);
        };

        // 1. Check hybrid mounts (e.g., Slider) near `(x0_px, y0_px)`.
        let tolerance_px = 16.0 * density;
        for m in scene.hybrid_mounts.iter().rev() {
            let in_x = x0_px >= m.x - tolerance_px && x0_px <= m.x + m.w + tolerance_px;
            let in_y = y0_px >= m.y - tolerance_px && y0_px <= m.y + m.h + tolerance_px;
            if in_x && in_y {
                if let Some(node) = tree.node(m.node_handle) {
                    if node.r#type() == NodeType::Slider {
                        self.update_slider_value(&tree, m.node_handle, node, x1_px, m.x, m.w)?;
                        return Ok(true);
                    }
                }
            }
        }

        // 2. Check hit regions & a11y nodes (exact hit first, then 12dp tolerance) for drag
        //    handlers.
        for pad_px in [0.0, 12.0 * density] {
            for hr in scene.hit_regions.iter().rev() {
                let [l, t, r, b] = hr.rect;
                if x0_px >= l - pad_px
                    && x0_px <= r + pad_px
                    && y0_px >= t - pad_px
                    && y0_px <= b + pad_px
                {
                    let coords = GestureCoords {
                        x_dp: x1_dp,
                        y_dp: y1_dp,
                        local_x_dp: x1_dp - (l / density),
                        local_y_dp: y1_dp - (t / density),
                        dx_dp: x1_dp - x0_dp,
                        dy_dp: y1_dp - y0_dp,
                    };
                    if self.activate_node_drag(&tree, hr.node_handle, coords)? {
                        return Ok(true);
                    }
                }
            }
            for an in scene.a11y_nodes.iter().rev() {
                let [l, t, r, b] = an.rect;
                if x0_px >= l - pad_px
                    && x0_px <= r + pad_px
                    && y0_px >= t - pad_px
                    && y0_px <= b + pad_px
                {
                    let coords = GestureCoords {
                        x_dp: x1_dp,
                        y_dp: y1_dp,
                        local_x_dp: x1_dp - (l / density),
                        local_y_dp: y1_dp - (t / density),
                        dx_dp: x1_dp - x0_dp,
                        dy_dp: y1_dp - y0_dp,
                    };
                    if self.activate_node_drag(&tree, an.node_handle, coords)? {
                        return Ok(true);
                    }
                }
            }
        }

        // Otherwise treat drag as a tap at start if it hits a control.
        self.tap(x0_dp, y0_dp)
    }

    /// Executes a multi-step interaction script (compatible with benchmark `steps.txt`).
    ///
    /// Supported step lines:
    /// - `capture <name>`
    /// - `tap <x_dp> <y_dp>`
    /// - `drag <x0_dp> <y0_dp> <x1_dp> <y1_dp>`
    /// - `resize <width_dp> <height_dp>`
    /// - `state <key>=<value>`
    /// - `wait <ms>` (no-op in synchronous headless replay)
    pub fn run_steps_script(
        &mut self,
        script_text: &str,
        output_dir: &Path,
        golden_dir: Option<&Path>,
        diff_dir: Option<&Path>,
    ) -> Result<Vec<StepCaptureReport>, String> {
        std::fs::create_dir_all(output_dir)
            .map_err(|e| format!("Failed to create output dir {}: {e}", output_dir.display()))?;
        let mut reports = Vec::new();

        for (line_idx, raw_line) in script_text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            let cmd = parts[0].to_ascii_lowercase();
            match cmd.as_str() {
                "capture" => {
                    let name = parts.get(1).copied().unwrap_or("capture").trim_end_matches(".png");
                    let file_name = format!("{name}.png");
                    let out_path = output_dir.join(&file_name);
                    let pixmap = self.render_pixmap()?;
                    pixmap.save_png(&out_path).map_err(|e| {
                        format!("Failed to save capture {}: {e}", out_path.display())
                    })?;

                    let comparison = if let Some(gdir) = golden_dir {
                        let golden_path = gdir.join(&file_name);
                        if golden_path.exists() {
                            let diff_out = diff_dir.map(|d| d.join(format!("{name}_diff.png")));
                            Some(compare_pixmap_to_golden(
                                &pixmap,
                                &golden_path,
                                diff_out.as_deref(),
                            )?)
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    reports.push(StepCaptureReport {
                        name: name.to_string(),
                        output_path: out_path,
                        width_px: pixmap.width(),
                        height_px: pixmap.height(),
                        comparison,
                    });
                }
                "tap" | "click" => {
                    if parts.len() < 2 {
                        return Err(format!(
                            "Line {}: `{cmd}` requires <x> <y> or <target>",
                            line_idx + 1
                        ));
                    }
                    if parts.len() >= 3 {
                        if let (Ok(x), Ok(y)) = (parts[1].parse::<f32>(), parts[2].parse::<f32>()) {
                            let hit = self.tap(x, y)?;
                            if !hit && parts.len() >= 4 {
                                let fallback = parts[3..].join(" ");
                                let fallback = fallback.trim().trim_matches('"').trim_matches('\'');
                                if !fallback.is_empty() {
                                    let _ = self.tap_target(fallback);
                                }
                            }
                            continue;
                        }
                    }
                    let target = line[parts[0].len()..].trim().trim_matches('"').trim_matches('\'');
                    let _ = self.tap_target(target)?;
                }
                "tap_target" => {
                    let target = line[parts[0].len()..].trim().trim_matches('"').trim_matches('\'');
                    if target.is_empty() {
                        return Err(format!(
                            "Line {}: `tap_target` requires <target>",
                            line_idx + 1
                        ));
                    }
                    let _ = self.tap_target(target)?;
                }
                "drag" | "swipe" => {
                    if parts.len() < 5 {
                        return Err(format!(
                            "Line {}: `{cmd}` requires <x0> <y0> <x1> <y1>",
                            line_idx + 1
                        ));
                    }
                    let x0: f32 = parts[1]
                        .parse()
                        .map_err(|_| format!("Line {}: invalid x0 `{}`", line_idx + 1, parts[1]))?;
                    let y0: f32 = parts[2]
                        .parse()
                        .map_err(|_| format!("Line {}: invalid y0 `{}`", line_idx + 1, parts[2]))?;
                    let x1: f32 = parts[3]
                        .parse()
                        .map_err(|_| format!("Line {}: invalid x1 `{}`", line_idx + 1, parts[3]))?;
                    let y1: f32 = parts[4]
                        .parse()
                        .map_err(|_| format!("Line {}: invalid y1 `{}`", line_idx + 1, parts[4]))?;
                    let _ = self.drag(x0, y0, x1, y1)?;
                }
                "resize" | "viewport" => {
                    if parts.len() < 3 {
                        return Err(format!(
                            "Line {}: `{cmd}` requires <width> <height>",
                            line_idx + 1
                        ));
                    }
                    let w: f32 = parts[1].parse().map_err(|_| {
                        format!("Line {}: invalid width `{}`", line_idx + 1, parts[1])
                    })?;
                    let h: f32 = parts[2].parse().map_err(|_| {
                        format!("Line {}: invalid height `{}`", line_idx + 1, parts[2])
                    })?;
                    self.resize(w, h);
                }
                "state" | "set" => {
                    let rest = line[parts[0].len()..].trim();
                    if let Some((k, v)) = rest.split_once('=') {
                        self.set_state(k.trim(), v.trim());
                    }
                }
                "wait" | "sleep" => {}
                _ => {
                    return Err(format!(
                        "Line {}: unknown step command `{}`",
                        line_idx + 1,
                        parts[0]
                    ));
                }
            }
        }

        Ok(reports)
    }

    fn activate_node_tap(
        &mut self,
        tree: &UpbNodeTree,
        start_handle: NodeHandle,
        x_px: f32,
        node_left_px: f32,
        node_width_px: f32,
        coords: GestureCoords,
    ) -> Result<bool, String> {
        let mut h = start_handle;
        while h != INVALID_NODE_HANDLE {
            if let Some(node) = tree.node(h) {
                if node.disabled() || node.a11y_disabled() {
                    return Ok(false);
                }
                match node.r#type() {
                    NodeType::Slider => {
                        self.update_slider_value(tree, h, node, x_px, node_left_px, node_width_px)?;
                        return Ok(true);
                    }
                    NodeType::Checkbox | NodeType::Switch => {
                        if self.toggle_control_state(tree, h, node)? {
                            return Ok(true);
                        }
                    }
                    NodeType::RadioButton => {
                        if self.activate_node_actions(node, None, Some(coords))? {
                            return Ok(true);
                        }
                    }
                    _ => {}
                }
                if self.activate_node_actions(node, None, Some(coords))? {
                    return Ok(true);
                }
            }
            h = tree.parent(h);
        }
        Ok(false)
    }

    fn activate_node_drag(
        &mut self,
        tree: &UpbNodeTree,
        start_handle: NodeHandle,
        coords: GestureCoords,
    ) -> Result<bool, String> {
        let mut h = start_handle;
        while h != INVALID_NODE_HANDLE {
            if let Some(node) = tree.node(h) {
                if node.disabled() || node.a11y_disabled() {
                    return Ok(false);
                }
                let mut fired = false;
                if node.has_gesture() {
                    let g = node.gesture();
                    let xk = g.drag_x_key().to_str().unwrap_or("");
                    let yk = g.drag_y_key().to_str().unwrap_or("");
                    if !xk.is_empty() {
                        let _ = self
                            .viewport
                            .apply_state_float_handles(xk.to_string(), coords.dx_dp as f64);
                        fired = true;
                    }
                    if !yk.is_empty() {
                        let _ = self
                            .viewport
                            .apply_state_float_handles(yk.to_string(), coords.dy_dp as f64);
                        fired = true;
                    }
                }
                for action in node.actions() {
                    let trig = action.trigger().to_str().unwrap_or("").to_ascii_lowercase();
                    if matches!(
                        trig.as_str(),
                        "drag" | "ondrag" | "dragstart" | "ondragstart" | "dragend" | "ondragend"
                    ) {
                        fired |= self.run_action(action, None, Some(coords));
                    }
                }
                if fired {
                    flush_state_changes(&self.store, &self.viewport, &self.engine);
                    self.run_lifecycle_passes();
                    return Ok(true);
                }
            }
            h = tree.parent(h);
        }
        Ok(false)
    }

    fn toggle_control_state(
        &mut self,
        _tree: &UpbNodeTree,
        _handle: NodeHandle,
        node: UINodeView<'_>,
    ) -> Result<bool, String> {
        let current = is_node_checked(node, &self.store);
        let next = !current;
        if self.activate_node_actions(node, Some(EvaluatedValue::Boolean(next)), None)? {
            return Ok(true);
        }
        for b in node.state_bindings() {
            let attr = aether_style_kv::effective_binding_key(b);
            if matches!(attr, "checked" | "value" | "selected" | "") && b.has_ast() {
                if let Some(state_key) = extract_ident_state_key(b.ast()) {
                    let _ = self.viewport.apply_state_boolean_handles(state_key, next);
                    flush_state_changes(&self.store, &self.viewport, &self.engine);
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn update_slider_value(
        &mut self,
        _tree: &UpbNodeTree,
        _handle: NodeHandle,
        node: UINodeView<'_>,
        x_px: f32,
        left_px: f32,
        width_px: f32,
    ) -> Result<(), String> {
        let (min, max, step) = slider_range(node);
        let frac = ((x_px - left_px) / width_px.max(1.0)).clamp(0.0, 1.0) as f64;
        let mut val = min + frac * (max - min);
        if step > 0.0 {
            val = (min + ((val - min) / step).round() * step).clamp(min, max);
        }
        let val_ev = EvaluatedValue::Number(val);
        let mut updated = false;
        let input_key = node.input_state_key().to_str().unwrap_or("");
        if !input_key.is_empty() {
            let _ = self.viewport.apply_state_float_handles(input_key.to_string(), val);
            updated = true;
        }
        for b in node.state_bindings() {
            let attr = aether_style_kv::effective_binding_key(b);
            if matches!(attr, "value" | "") && b.has_ast() {
                if let Some(state_key) = extract_ident_state_key(b.ast()) {
                    let _ = self.viewport.apply_state_float_handles(state_key, val);
                    updated = true;
                }
            }
        }
        let acted = self.activate_node_actions(node, Some(val_ev), None)?;
        if updated || acted {
            flush_state_changes(&self.store, &self.viewport, &self.engine);
        }
        Ok(())
    }

    fn activate_node_actions(
        &mut self,
        node: UINodeView<'_>,
        event_value: Option<EvaluatedValue>,
        coords: Option<GestureCoords>,
    ) -> Result<bool, String> {
        let actions = node.actions();
        if actions.is_empty() {
            return Ok(false);
        }
        let mut fired = false;
        for action in actions {
            let trig = action.trigger().to_str().unwrap_or("").to_ascii_lowercase();
            let matches_trigger = matches!(
                trig.as_str(),
                "" | "click"
                    | "onclick"
                    | "press"
                    | "onpress"
                    | "tap"
                    | "ontap"
                    | "change"
                    | "onchange"
                    | "valuechange"
                    | "onvaluechange"
                    | "changetext"
                    | "onchangetext"
                    | "input"
                    | "oninput"
            );
            if !matches_trigger {
                continue;
            }
            fired |= self.run_action(action, event_value.as_ref(), coords);
        }
        if fired {
            flush_state_changes(&self.store, &self.viewport, &self.engine);
            self.run_lifecycle_passes();
        }
        Ok(fired)
    }

    /// Runs one action's script (if any) and typed commands, whatever its
    /// trigger. Returns whether it did anything. A script that throws is
    /// recorded in [`Self::take_script_errors`] rather than dropped.
    fn run_action(
        &mut self,
        action: layout_rust_proto::ActionView<'_>,
        event_value: Option<&EvaluatedValue>,
        coords: Option<GestureCoords>,
    ) -> bool {
        let mut fired = false;
        let mut row_locals = HashMap::new();
        if action.has_row_scope() {
            for (k, v) in action.row_scope().fields() {
                if let Ok(key_str) = k.to_str() {
                    row_locals.insert(key_str.to_string(), literal_to_evaluated(v));
                }
            }
        }
        let c = coords.unwrap_or_default();
        let primary_delta = if c.dx_dp.abs() >= c.dy_dp.abs() { c.dx_dp } else { c.dy_dp };
        let script = action.script_payload().to_str().unwrap_or("").trim();
        if !script.is_empty() {
            let mut row_decls = String::new();
            for (k, v) in &row_locals {
                let is_valid_ident = !k.is_empty()
                    && k.chars().enumerate().all(|(idx, ch)| {
                        ch == '_'
                            || ch == '$'
                            || ch.is_ascii_alphabetic()
                            || (idx > 0 && ch.is_ascii_digit())
                    });
                if is_valid_ident {
                    row_decls.push_str(&format!("var {k} = {}; ", v.to_json_value()));
                }
            }
            let coord_js = format!(
                "x: {}, y: {}, localX: {}, localY: {}, dx: {}, dy: {}, primaryDelta: {}, delta: {{ dx: {}, dy: {} }}, localPosition: {{ dx: {}, dy: {} }}, globalPosition: {{ dx: {}, dy: {} }}",
                c.x_dp,
                c.y_dp,
                c.local_x_dp,
                c.local_y_dp,
                c.dx_dp,
                c.dy_dp,
                primary_delta,
                c.dx_dp,
                c.dy_dp,
                c.local_x_dp,
                c.local_y_dp,
                c.x_dp,
                c.y_dp
            );
            let full_script = if let Some(ev) = event_value {
                let lit = match ev {
                    EvaluatedValue::Number(n) => format!("{n}"),
                    EvaluatedValue::Boolean(b) => format!("{b}"),
                    _ => format!("{:?}", ev.coerce_to_string()),
                };
                format!(
                    "{row_decls}var event = {{ type: 'change', value: {lit}, checked: {lit}, target: {{ value: {lit}, checked: {lit} }}, currentTarget: {{ value: {lit}, checked: {lit} }}, {coord_js}, preventDefault: function() {{}}, stopPropagation: function() {{}} }}; {script}"
                )
            } else {
                format!(
                    "{row_decls}var event = {{ type: 'click', value: '', target: {{ value: '' }}, currentTarget: {{ value: '' }}, {coord_js}, preventDefault: function() {{}}, stopPropagation: function() {{}} }}; {script}"
                )
            };
            if !self.js_bundle_loaded {
                let _ = self
                    .engine
                    .load_js_bundle(include_str!("../../core/src/shared_bundle.js").to_owned());
                self.js_bundle_loaded = true;
            }
            let response = self.engine.evaluate_script(full_script, "route".to_string());
            if let Some(error) = script_error_from_response(&response) {
                let trigger = action.trigger().to_str().unwrap_or("").to_string();
                self.script_errors.borrow_mut().push(ScriptError {
                    trigger,
                    script: script.to_string(),
                    error,
                });
            }
            fired = true;
        }
        if let Some(ev_map) = build_event_evaluated_object(event_value, coords) {
            row_locals.insert("$event".to_string(), ev_map.clone());
            row_locals.insert("event".to_string(), ev_map);
        }
        if let Some(c) = coords {
            let pd = if c.dx_dp.abs() >= c.dy_dp.abs() { c.dx_dp } else { c.dy_dp } as f64;
            for (k, v) in [
                ("$event.x", c.x_dp as f64),
                ("$event.y", c.y_dp as f64),
                ("$event.localX", c.local_x_dp as f64),
                ("$event.localY", c.local_y_dp as f64),
                ("$event.dx", c.dx_dp as f64),
                ("$event.dy", c.dy_dp as f64),
                ("$event.primaryDelta", pd),
                ("$event.delta.dx", c.dx_dp as f64),
                ("$event.delta.dy", c.dy_dp as f64),
                ("$event.localPosition.dx", c.local_x_dp as f64),
                ("$event.localPosition.dy", c.local_y_dp as f64),
                ("$event.globalPosition.dx", c.x_dp as f64),
                ("$event.globalPosition.dy", c.y_dp as f64),
            ] {
                row_locals.insert(k.to_string(), EvaluatedValue::Number(v));
            }
        }
        if let Some(ev) = event_value {
            row_locals.insert("$event.value".to_string(), ev.clone());
            row_locals.insert("$event.checked".to_string(), ev.clone());
        }
        for cmd in action.commands() {
            self.execute_command(cmd, event_value, &row_locals);
            fired = true;
        }
        fired
    }

    /// Runs the screen's lifecycle passes (STATE_SEMANTICS.md §11.1) the way
    /// a native client does after a transaction: each pass's mount, unmount,
    /// and effect actions synchronously, then derivation, until the scopes
    /// settle (at most `MAX_PASSES` passes). This is what runs a dynamic
    /// `useState` initializer computed on mount, and `useEffect` watchers.
    pub fn run_lifecycle_passes(&mut self) {
        use aether_client_core_shared::lifecycle::MAX_PASSES;
        if !self.viewport.lifecycle_has_scopes() {
            return;
        }
        for _ in 0..MAX_PASSES {
            let steps = self.viewport.lifecycle_pass_actions(self.store.clone());
            if steps.is_empty() {
                return;
            }
            for step in &steps {
                for action in &step.actions {
                    self.run_action(action.as_view(), None, None);
                }
            }
            self.engine.run_state_derivation(self.viewport.clone());
            flush_state_changes(&self.store, &self.viewport, &self.engine);
        }
        self.script_errors.borrow_mut().push(ScriptError {
            trigger: "lifecycle".to_string(),
            script: String::new(),
            error: format!("lifecycle scopes did not settle after {MAX_PASSES} passes"),
        });
    }

    /// Script errors raised by event handlers and lifecycle actions since the
    /// last call, oldest first.
    pub fn take_script_errors(&mut self) -> Vec<ScriptError> {
        std::mem::take(&mut *self.script_errors.borrow_mut())
    }

    fn build_ast_evaluator(
        &self,
        event_value: Option<&EvaluatedValue>,
        row_locals: &HashMap<String, EvaluatedValue>,
    ) -> AstEvaluator {
        let mut eval = AstEvaluator::new(self.store.clone());
        for (k, v) in row_locals {
            eval.set_local_variable(k.clone(), v.clone());
        }
        if let Some(ev) = event_value {
            eval.set_local_variable("value".to_string(), ev.clone());
            eval.set_local_variable("event.value".to_string(), ev.clone());
            eval.set_local_variable("$event.value".to_string(), ev.clone());
        }
        eval
    }

    fn execute_command(
        &self,
        cmd: CommandView<'_>,
        event_value: Option<&EvaluatedValue>,
        row_locals: &HashMap<String, EvaluatedValue>,
    ) {
        if cmd.has_set_state_params() {
            let p = cmd.set_state_params();
            let raw_key = p.key().to_str().unwrap_or("");
            let key = raw_key.strip_prefix("state.").unwrap_or(raw_key).to_string();
            if key.is_empty() {
                return;
            }
            self.known_state_keys.borrow_mut().insert(key.clone());
            if p.has_value_expr() {
                let mut eval = self.build_ast_evaluator(event_value, row_locals);
                match eval.evaluate_view(p.value_expr()) {
                    Ok(val) => self.store.set_evaluated_state(key, val),
                    Err(e) => self.script_errors.borrow_mut().push(ScriptError {
                        trigger: "setState".to_string(),
                        script: format!("set `{key}`"),
                        error: format!("expression error: {e}"),
                    }),
                }
            } else if p.has_value() {
                let val = literal_to_evaluated(p.value());
                self.store.set_evaluated_state(key, val);
            }
        } else if cmd.has_toggle_state_params() {
            let raw_key = cmd.toggle_state_params().key().to_str().unwrap_or("");
            let key = raw_key.strip_prefix("state.").unwrap_or(raw_key).to_string();
            if !key.is_empty() {
                self.known_state_keys.borrow_mut().insert(key.clone());
                let cur = self
                    .store
                    .get_state(key.clone())
                    .map(|s| matches!(s.trim(), "true" | "1"))
                    .unwrap_or(false);
                self.store.set_evaluated_state(key, EvaluatedValue::Boolean(!cur));
            }
        } else if cmd.has_batch_params() {
            for sub in cmd.batch_params().commands() {
                self.execute_command(sub, event_value, row_locals);
            }
        } else if cmd.has_parallel_command_params() {
            for sub in cmd.parallel_command_params().commands() {
                self.execute_command(sub, event_value, row_locals);
            }
        } else if cmd.has_delayed_command_params() {
            let p = cmd.delayed_command_params();
            if p.has_command() {
                self.execute_command(p.command(), event_value, row_locals);
            }
        } else if cmd.has_let_params() {
            let p = cmd.let_params();
            let mut inner_locals = row_locals.clone();
            for b in p.bindings() {
                let name = b.name().to_str().unwrap_or("");
                if !name.is_empty() && b.has_value_expr() {
                    let mut eval = self.build_ast_evaluator(event_value, &inner_locals);
                    if let Ok(val) = eval.evaluate_view(b.value_expr()) {
                        inner_locals.insert(name.to_string(), val);
                    }
                }
            }
            for sub in p.commands() {
                self.execute_command(sub, event_value, &inner_locals);
            }
        } else if cmd.has_for_each_params() {
            let p = cmd.for_each_params();
            if p.has_list_expr() {
                let mut eval = self.build_ast_evaluator(event_value, row_locals);
                if let Ok(EvaluatedValue::Array(items)) = eval.evaluate_view(p.list_expr()) {
                    let item_var = p.item_binding().to_str().unwrap_or("");
                    let idx_var = p.index_binding().to_str().unwrap_or("");
                    for (idx, item) in items.into_iter().take(256).enumerate() {
                        let mut iter_locals = row_locals.clone();
                        if !item_var.is_empty() {
                            iter_locals.insert(item_var.to_string(), item);
                        }
                        if !idx_var.is_empty() {
                            iter_locals
                                .insert(idx_var.to_string(), EvaluatedValue::Number(idx as f64));
                        }
                        for sub in p.commands() {
                            self.execute_command(sub, event_value, &iter_locals);
                        }
                    }
                }
            }
        } else if cmd.has_conditional_params() {
            // Evaluated once, before either list; anything but `true` (an
            // error included) takes the else list (STATE_SEMANTICS.md §18).
            let p = cmd.conditional_params();
            let mut eval = self.build_ast_evaluator(event_value, row_locals);
            let taken = p.has_condition()
                && match eval.evaluate_view(p.condition()) {
                    Ok(EvaluatedValue::Boolean(b)) => b,
                    Ok(EvaluatedValue::String(s)) => s == "true",
                    _ => false,
                };
            let list = if taken { p.then_commands() } else { p.else_commands() };
            for sub in list {
                self.execute_command(sub, event_value, row_locals);
            }
        }
    }

    fn load_asset_image(&self, url: &str) -> Option<Arc<DecodedAssetImage>> {
        if url.is_empty() {
            return None;
        }
        if let Some(cached) = self.image_cache.borrow().get(url) {
            return cached.clone();
        }
        let loaded = self.resolve_and_decode_image(url).map(Arc::new);
        self.image_cache.borrow_mut().insert(url.to_string(), loaded.clone());
        loaded
    }

    fn resolve_and_decode_image(&self, url: &str) -> Option<DecodedAssetImage> {
        let bytes = self.read_asset_bytes(url)?;
        if let Ok(dyn_img) = image::load_from_memory(&bytes) {
            let rgba = dyn_img.to_rgba8();
            let (w, h) = (rgba.width(), rgba.height());
            if w == 0 || h == 0 {
                return None;
            }
            let mut pixmap = Pixmap::new(w, h)?;
            let dst = pixmap.data_mut();
            for (i, px) in rgba.pixels().enumerate() {
                let [r, g, b, a] = px.0;
                // Premultiply RGBA for tiny_skia.
                let af = a as f32 / 255.0;
                dst[i * 4] = (r as f32 * af).round() as u8;
                dst[i * 4 + 1] = (g as f32 * af).round() as u8;
                dst[i * 4 + 2] = (b as f32 * af).round() as u8;
                dst[i * 4 + 3] = a;
            }
            return Some(DecodedAssetImage { pixmap, width_px: w, height_px: h });
        }
        decode_svg_asset(&bytes)
    }

    fn read_asset_bytes(&self, url: &str) -> Option<Vec<u8>> {
        let clean = url.split('?').next().unwrap_or(url).trim();
        let p = Path::new(clean);
        if p.is_absolute() && p.is_file() {
            return std::fs::read(p).ok();
        }
        let rel = clean
            .trim_start_matches("file://")
            .trim_start_matches("asset://")
            .trim_start_matches("client_resource://")
            .trim_start_matches("./")
            .trim_start_matches('/');
        if let Some(assets_dir) = &self.options.assets_dir {
            let direct = assets_dir.join(rel);
            if direct.is_file() {
                return std::fs::read(direct).ok();
            }
            if let Some(stripped) = rel.strip_prefix("assets/") {
                let candidate = assets_dir.join(stripped);
                if candidate.is_file() {
                    return std::fs::read(candidate).ok();
                }
            }
            if let Some(file_name) = Path::new(rel).file_name() {
                let by_name = assets_dir.join(file_name);
                if by_name.is_file() {
                    return std::fs::read(by_name).ok();
                }
                for ext in ["svg", "png"] {
                    let with_ext = by_name.with_extension(ext);
                    if with_ext.is_file() {
                        return std::fs::read(with_ext).ok();
                    }
                }
                let in_assets_sub = assets_dir.join("assets").join(file_name);
                if in_assets_sub.is_file() {
                    return std::fs::read(in_assets_sub).ok();
                }
                for ext in ["svg", "png"] {
                    let with_ext = in_assets_sub.with_extension(ext);
                    if with_ext.is_file() {
                        return std::fs::read(with_ext).ok();
                    }
                }
            }
        }
        if Path::new(rel).is_file() {
            return std::fs::read(rel).ok();
        }
        None
    }
}

fn flush_state_changes(store: &StateStore, viewport: &Arc<UIViewportState>, engine: &AotEngine) {
    for _ in 0..4 {
        let changes = store.poll_state_changes();
        if changes.is_empty() {
            break;
        }
        let mut keys: Vec<String> = changes.into_iter().map(|c| c.key).collect();
        keys.sort();
        keys.dedup();
        let _ = viewport.apply_changed_keys_handles(keys);
        engine.run_state_derivation(viewport.clone());
    }
}

fn apply_json_state_overrides(
    raw_state: &str,
    store: &StateStore,
    viewport: &Arc<UIViewportState>,
) -> Result<(), String> {
    let trimmed = raw_state.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let json_text = if trimmed.starts_with('{') {
        trimmed.to_string()
    } else {
        std::fs::read_to_string(trimmed)
            .map_err(|e| format!("Failed to read state JSON file `{trimmed}`: {e}"))?
    };
    let parsed: serde_json::Value =
        serde_json::from_str(&json_text).map_err(|e| format!("Invalid state JSON: {e}"))?;
    let Some(obj) = parsed.as_object() else {
        return Err("State JSON must be a JSON object".to_string());
    };
    let mut keys = Vec::with_capacity(obj.len());
    for (k, v) in obj {
        let clean_key = k.strip_prefix("state.").unwrap_or(k).to_string();
        let ev = EvaluatedValue::from_json(v);
        store.set_evaluated_state(clean_key.clone(), ev);
        keys.push(clean_key);
    }
    if !keys.is_empty() {
        let _ = viewport.apply_changed_keys_handles(keys);
    }
    Ok(())
}

fn literal_to_evaluated(lit: LiteralValueView<'_>) -> EvaluatedValue {
    if lit.has_list_value() {
        let items =
            lit.list_value().items().iter().map(|item| literal_to_evaluated(item)).collect();
        EvaluatedValue::Array(items)
    } else if lit.has_struct_value() {
        let mut obj = HashMap::new();
        for (k, val) in lit.struct_value().fields() {
            if let Ok(key_str) = k.to_str() {
                obj.insert(key_str.to_string(), literal_to_evaluated(val));
            }
        }
        EvaluatedValue::Object(obj)
    } else if lit.has_bool_value() {
        EvaluatedValue::Boolean(lit.bool_value())
    } else if lit.has_double_value() {
        EvaluatedValue::Number(lit.double_value())
    } else if lit.has_int_value() {
        EvaluatedValue::Number(lit.int_value() as f64)
    } else if lit.has_string_value() {
        EvaluatedValue::String(lit.string_value().to_str().unwrap_or("").to_string())
    } else {
        EvaluatedValue::Null
    }
}

fn extract_ident_state_key(expr: expr_rust_proto::ExprView<'_>) -> Option<String> {
    if expr.has_ident_expr() {
        let name = expr.ident_expr().name().to_str().ok()?;
        let clean = name.strip_prefix("state.").unwrap_or(name);
        if !clean.is_empty() {
            return Some(clean.to_string());
        }
    }
    None
}

fn is_node_checked(node: UINodeView<'_>, store: &StateStore) -> bool {
    if node.a11y_checked() || node.a11y_selected() {
        return true;
    }
    for b in node.state_bindings() {
        let attr = aether_style_kv::effective_binding_key(b);
        if matches!(attr, "checked" | "value" | "selected" | "") && b.has_ast() {
            if let Some(key) = extract_ident_state_key(b.ast()) {
                if let Some(val) = store.get_state(key) {
                    return matches!(val.trim(), "true" | "1");
                }
            }
        }
    }
    if let Some(v) = node.component_props().get("checked") {
        if v.has_bool_value() {
            return v.bool_value();
        }
    }
    matches!(node.text_value().to_str().unwrap_or("").trim(), "true" | "1")
}

fn slider_range(node: UINodeView<'_>) -> (f64, f64, f64) {
    let min = if node.has_min_value() && node.min_value().has_number() {
        node.min_value().number()
    } else {
        0.0
    };
    let max = if node.has_max_value() && node.max_value().has_number() {
        node.max_value().number()
    } else {
        100.0
    };
    let step = if node.has_value_step() { node.value_step() } else { 0.0 };
    (min, if max > min { max } else { min + 100.0 }, step)
}

fn slider_value(node: UINodeView<'_>, store: &StateStore) -> f64 {
    let (min, max, _) = slider_range(node);
    for b in node.state_bindings() {
        let attr = aether_style_kv::effective_binding_key(b);
        if matches!(attr, "value" | "") && b.has_ast() {
            if let Some(key) = extract_ident_state_key(b.ast()) {
                if let Some(val) = store.get_state(key).and_then(|s| s.trim().parse::<f64>().ok()) {
                    return val.clamp(min, max);
                }
            }
        }
    }
    if node.has_progress_value() {
        return node.progress_value().clamp(min, max);
    }
    if let Ok(v) = node.text_value().to_str().unwrap_or("").trim().parse::<f64>() {
        return v.clamp(min, max);
    }
    if let Some(v) = node.component_props().get("value") {
        if v.has_double_value() {
            return v.double_value().clamp(min, max);
        }
        if v.has_int_value() {
            return (v.int_value() as f64).clamp(min, max);
        }
    }
    min
}

// ---------------------------------------------------------------------------
// Display-list replay onto tiny_skia::Pixmap
// ---------------------------------------------------------------------------

/// Compares a rendered [`Pixmap`] against a golden PNG on disk and optionally
/// writes a visual diff PNG highlighting mismatched pixels in magenta.
pub fn compare_pixmap_to_golden(
    rendered: &Pixmap,
    golden_path: &Path,
    diff_out_path: Option<&Path>,
) -> Result<GoldenComparison, String> {
    compare_pixmap_to_golden_with_diff(rendered, golden_path, diff_out_path, false)
        .map(|(cmp, _)| cmp)
}

/// Compares a rendered [`Pixmap`] against a golden PNG on disk, optionally writes
/// a diff PNG to `diff_out_path`, and when `capture_diff_png` is true, returns the
/// encoded visual diff PNG bytes in memory if any pixels mismatched.
pub fn compare_pixmap_to_golden_with_diff(
    rendered: &Pixmap,
    golden_path: &Path,
    diff_out_path: Option<&Path>,
    capture_diff_png: bool,
) -> Result<(GoldenComparison, Option<Vec<u8>>), String> {
    let golden_bytes = std::fs::read(golden_path)
        .map_err(|e| format!("Failed to read golden PNG {}: {e}", golden_path.display()))?;
    let golden_img = image::load_from_memory(&golden_bytes)
        .map_err(|e| format!("Failed to decode golden PNG {}: {e}", golden_path.display()))?
        .to_rgba8();

    let w = rendered.width().max(golden_img.width());
    let h = rendered.height().max(golden_img.height());
    let total_pixels = (w as u64) * (h as u64);
    let mut mismatched = 0_u64;
    let mut channel_diff_sum = 0_f64;

    let mut diff_pixmap =
        if diff_out_path.is_some() || capture_diff_png { Pixmap::new(w, h) } else { None };

    let r_data = rendered.data();
    let rw = rendered.width();
    let rh = rendered.height();
    let gw = golden_img.width();
    let gh = golden_img.height();

    for y in 0..h {
        for x in 0..w {
            let (rr, rg, rb, ra) = if x < rw && y < rh {
                let idx = ((y * rw + x) * 4) as usize;
                let a = r_data[idx + 3];
                if a == 0 {
                    (0, 0, 0, 0)
                } else {
                    let af = a as f32 / 255.0;
                    (
                        ((r_data[idx] as f32 / af).round().clamp(0.0, 255.0)) as u8,
                        ((r_data[idx + 1] as f32 / af).round().clamp(0.0, 255.0)) as u8,
                        ((r_data[idx + 2] as f32 / af).round().clamp(0.0, 255.0)) as u8,
                        a,
                    )
                }
            } else {
                (0, 0, 0, 0)
            };

            let (gr, gg, gb, ga) = if x < gw && y < gh {
                let p = golden_img.get_pixel(x, y).0;
                (p[0], p[1], p[2], p[3])
            } else {
                (0, 0, 0, 0)
            };

            let dr = (rr as i32 - gr as i32).unsigned_abs();
            let dg = (rg as i32 - gg as i32).unsigned_abs();
            let db = (rb as i32 - gb as i32).unsigned_abs();
            let da = (ra as i32 - ga as i32).unsigned_abs();
            let max_d = dr.max(dg).max(db).max(da);

            if max_d > 2 {
                mismatched += 1;
            }
            channel_diff_sum += (dr + dg + db + da) as f64 / (4.0 * 255.0);

            if let Some(dp) = &mut diff_pixmap {
                let out_idx = ((y * w + x) * 4) as usize;
                let d_slice = dp.data_mut();
                if max_d > 2 {
                    d_slice[out_idx] = 255;
                    d_slice[out_idx + 1] = 0;
                    d_slice[out_idx + 2] = 180;
                    d_slice[out_idx + 3] = 255;
                } else {
                    d_slice[out_idx] = (rr / 3).saturating_add(170);
                    d_slice[out_idx + 1] = (rg / 3).saturating_add(170);
                    d_slice[out_idx + 2] = (rb / 3).saturating_add(170);
                    d_slice[out_idx + 3] = 255;
                }
            }
        }
    }

    let mut diff_png_bytes = None;
    if let Some(dp) = diff_pixmap {
        if let Some(path) = diff_out_path {
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            dp.save_png(path)
                .map_err(|e| format!("Failed to save diff PNG {}: {e}", path.display()))?;
        }
        if capture_diff_png && mismatched > 0 {
            diff_png_bytes = Some(
                dp.encode_png().map_err(|e| format!("Failed to encode diff PNG in memory: {e}"))?,
            );
        }
    }

    let total_f = total_pixels.max(1) as f64;
    Ok((
        GoldenComparison {
            width: w,
            height: h,
            mismatched_pixels: mismatched,
            total_pixels,
            pixel_accuracy: 1.0 - (mismatched as f64 / total_f),
            mean_similarity: (1.0 - (channel_diff_sum / total_f)).clamp(0.0, 1.0),
        },
        diff_png_bytes,
    ))
}

fn collect_proto_state_keys(pb_bytes: &[u8], out: &mut std::collections::BTreeSet<String>) {
    use protobuf::Parse as _;
    let screen_bytes = if let Some(env) = upb_parser::parse_layout_envelope(pb_bytes) {
        if env.has_state_delta() {
            for op in env.state_delta().operations() {
                let raw_sp = op.state_path().to_str().unwrap_or("");
                let raw = if raw_sp.is_empty() { op.path().to_str().unwrap_or("") } else { raw_sp };
                let clean = raw.strip_prefix("state.").unwrap_or(raw).trim();
                if !clean.is_empty() {
                    out.insert(clean.to_string());
                }
            }
        }
        let (sb, _) = aether_client_core_shared::upb_node_tree::split_dev_marker(env.visual_tree());
        sb.to_vec()
    } else {
        let (sb, _) = aether_client_core_shared::upb_node_tree::split_dev_marker(pb_bytes);
        sb.to_vec()
    };
    if let Ok(screen) = layout_rust_proto::UIScreen::parse(&screen_bytes) {
        for (k, _) in screen.initial_state() {
            if let Ok(ks) = k.to_str() {
                let clean = ks.strip_prefix("state.").unwrap_or(ks).trim();
                if !clean.is_empty() {
                    out.insert(clean.to_string());
                }
            }
        }
    }
}

fn collect_command_state_keys(cmd: CommandView<'_>, out: &mut std::collections::BTreeSet<String>) {
    if cmd.has_set_state_params() {
        let raw = cmd.set_state_params().key().to_str().unwrap_or("");
        let clean = raw.strip_prefix("state.").unwrap_or(raw).trim();
        if !clean.is_empty() {
            out.insert(clean.to_string());
        }
    } else if cmd.has_toggle_state_params() {
        let raw = cmd.toggle_state_params().key().to_str().unwrap_or("");
        let clean = raw.strip_prefix("state.").unwrap_or(raw).trim();
        if !clean.is_empty() {
            out.insert(clean.to_string());
        }
    } else if cmd.has_batch_params() {
        for sub in cmd.batch_params().commands() {
            collect_command_state_keys(sub, out);
        }
    } else if cmd.has_parallel_command_params() {
        for sub in cmd.parallel_command_params().commands() {
            collect_command_state_keys(sub, out);
        }
    } else if cmd.has_delayed_command_params() && cmd.delayed_command_params().has_command() {
        collect_command_state_keys(cmd.delayed_command_params().command(), out);
    } else if cmd.has_let_params() {
        for sub in cmd.let_params().commands() {
            collect_command_state_keys(sub, out);
        }
    } else if cmd.has_for_each_params() {
        for sub in cmd.for_each_params().commands() {
            collect_command_state_keys(sub, out);
        }
    } else if cmd.has_conditional_params() {
        for sub in cmd.conditional_params().then_commands() {
            collect_command_state_keys(sub, out);
        }
        for sub in cmd.conditional_params().else_commands() {
            collect_command_state_keys(sub, out);
        }
    }
}

fn bitmap_glyph_5x7(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x11, 0x1F, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x11, 0x0A, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '_' => [0, 0, 0, 0, 0, 0, 0x1F],
        '-' => [0, 0, 0, 0x1F, 0, 0, 0],
        ':' => [0, 0x0C, 0x0C, 0, 0x0C, 0x0C, 0],
        '.' => [0, 0, 0, 0, 0, 0x0C, 0x0C],
        ',' => [0, 0, 0, 0, 0x0C, 0x04, 0x08],
        '+' => [0, 0x04, 0x04, 0x1F, 0x04, 0x04, 0],
        '=' => [0, 0, 0x1F, 0, 0x1F, 0, 0],
        '/' => [0, 0x01, 0x02, 0x04, 0x08, 0x10, 0],
        '@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        _ => [0; 7],
    }
}

fn draw_bitmap_label(pixmap: &mut Pixmap, x0: u32, y0: u32, text: &str, scale: u32, rgb: [u8; 3]) {
    let w = pixmap.width();
    let h = pixmap.height();
    let data = pixmap.data_mut();
    let mut cx = x0;
    let scale = scale.max(1);
    for ch in text.chars() {
        let rows = bitmap_glyph_5x7(ch);
        for (ry, row_bits) in rows.iter().enumerate() {
            for rx in 0..5u32 {
                if (row_bits >> (4 - rx)) & 1 != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = cx + rx * scale + sx;
                            let py = y0 + (ry as u32) * scale + sy;
                            if px < w && py < h {
                                let idx = ((py * w + px) * 4) as usize;
                                data[idx] = rgb[0];
                                data[idx + 1] = rgb[1];
                                data[idx + 2] = rgb[2];
                                data[idx + 3] = 255;
                            }
                        }
                    }
                }
            }
        }
        cx += 6 * scale;
    }
}

fn fill_pixmap_rect(pixmap: &mut Pixmap, x0: u32, y0: u32, w: u32, h: u32, rgb: [u8; 3]) {
    let pw = pixmap.width();
    let ph = pixmap.height();
    let data = pixmap.data_mut();
    for y in y0..(y0 + h).min(ph) {
        for x in x0..(x0 + w).min(pw) {
            let idx = ((y * pw + x) * 4) as usize;
            data[idx] = rgb[0];
            data[idx + 1] = rgb[1];
            data[idx + 2] = rgb[2];
            data[idx + 3] = 255;
        }
    }
}

/// Renders a 2×2 multi-viewport contact sheet (`phone_light`, `phone_dark`,
/// `phone_a11y_2x`, `tablet_rtl`) into a single labeled PNG image.
pub fn render_quad_contact_sheet_png(
    pb_bytes: &[u8],
    base_options: &RenderOptions,
    profiles: &[AuditViewportProfile],
) -> Result<(Vec<u8>, u32, u32), String> {
    let active_profiles: Vec<AuditViewportProfile> = if profiles.is_empty() {
        AuditOptions::standard_matrix().viewports
    } else {
        profiles.to_vec()
    };

    let mut tiles: Vec<(String, Pixmap)> = Vec::with_capacity(active_profiles.len());
    for prof in &active_profiles {
        let mut opts = base_options.clone();
        opts.width_dp = prof.width_dp;
        opts.height_dp = prof.height_dp;
        opts.density = prof.density;
        opts.font_scale = prof.font_scale;
        opts.is_rtl = prof.is_rtl;
        opts.dark = prof.dark;
        let session = RenderSession::from_pb_bytes(pb_bytes, opts)?;
        let pm = session.render_pixmap()?;
        let label = format!(
            "{} ({}x{}{}{}{})",
            prof.name,
            prof.width_dp.round() as i32,
            prof.height_dp.round() as i32,
            if (prof.font_scale - 1.0).abs() > 0.05 {
                format!(" @{:.1}x", prof.font_scale)
            } else {
                String::new()
            },
            if prof.dark { " DARK" } else { "" },
            if prof.is_rtl { " RTL" } else { "" },
        );
        tiles.push((label, pm));
    }

    let cols = 2u32;
    let rows = ((tiles.len() as u32) + cols - 1) / cols;
    let header_h = 28u32;
    let pad = 12u32;
    let cell_w = tiles.iter().map(|(_, p)| p.width()).max().unwrap_or(390).min(640);
    let cell_h = tiles.iter().map(|(_, p)| p.height()).max().unwrap_or(844).min(844);

    let total_w = pad + cols * (cell_w + pad);
    let total_h = pad + rows * (cell_h + header_h + pad);
    let mut sheet = Pixmap::new(total_w, total_h)
        .ok_or_else(|| format!("Failed to allocate {total_w}x{total_h} contact sheet"))?;
    sheet.fill(Color::from_rgba8(18, 20, 26, 255));

    for (idx, (label, pm)) in tiles.iter().enumerate() {
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let x0 = pad + col * (cell_w + pad);
        let y0 = pad + row * (cell_h + header_h + pad);

        fill_pixmap_rect(&mut sheet, x0, y0, cell_w, header_h, [32, 36, 46]);
        draw_bitmap_label(&mut sheet, x0 + 8, y0 + 7, label, 2, [230, 236, 245]);
        fill_pixmap_rect(&mut sheet, x0, y0 + header_h, cell_w, cell_h, [28, 30, 38]);

        let scale_x = (cell_w as f32) / (pm.width().max(1) as f32);
        let scale_y = (cell_h as f32) / (pm.height().max(1) as f32);
        let scale = scale_x.min(scale_y).min(1.0);
        let draw_w = ((pm.width() as f32) * scale).round() as u32;
        let draw_h = ((pm.height() as f32) * scale).round() as u32;
        let dx = x0 + (cell_w.saturating_sub(draw_w)) / 2;
        let dy = y0 + header_h + (cell_h.saturating_sub(draw_h)) / 2;

        let mut paint = PixmapPaint::default();
        paint.quality = FilterQuality::Bilinear;
        let transform = Transform::from_scale(scale, scale).post_translate(dx as f32, dy as f32);
        sheet.draw_pixmap(0, 0, pm.as_ref(), &paint, transform, None);
    }

    let png_bytes =
        sheet.encode_png().map_err(|e| format!("Failed to encode contact sheet PNG: {e}"))?;
    Ok((png_bytes, total_w, total_h))
}

/// Stitches named interaction step keyframes horizontally into a single labeled
/// filmstrip PNG image.
pub fn stitch_filmstrip_png(frames: &[(String, Pixmap)]) -> Result<(Vec<u8>, u32, u32), String> {
    if frames.is_empty() {
        return Err("Cannot stitch empty filmstrip".to_string());
    }
    let header_h = 28u32;
    let pad = 10u32;
    let max_h = frames.iter().map(|(_, p)| p.height()).max().unwrap_or(1);
    let sum_w: u32 = frames.iter().map(|(_, p)| p.width()).sum();
    let total_w = pad + sum_w + (frames.len() as u32) * pad;
    let total_h = pad + header_h + max_h + pad;

    let mut strip = Pixmap::new(total_w, total_h)
        .ok_or_else(|| format!("Failed to allocate {total_w}x{total_h} filmstrip"))?;
    strip.fill(Color::from_rgba8(18, 20, 26, 255));

    let mut cur_x = pad;
    for (idx, (name, pm)) in frames.iter().enumerate() {
        let fw = pm.width();
        fill_pixmap_rect(&mut strip, cur_x, pad, fw, header_h, [32, 36, 46]);
        let title = format!("#{} {}", idx + 1, name);
        draw_bitmap_label(&mut strip, cur_x + 8, pad + 7, &title, 2, [230, 236, 245]);
        let paint = PixmapPaint::default();
        let transform = Transform::from_translate(cur_x as f32, (pad + header_h) as f32);
        strip.draw_pixmap(0, 0, pm.as_ref(), &paint, transform, None);
        cur_x += fw + pad;
    }

    let png_bytes =
        strip.encode_png().map_err(|e| format!("Failed to encode filmstrip PNG: {e}"))?;
    Ok((png_bytes, total_w, total_h))
}

#[derive(Clone, Copy, Debug, Default)]
struct GestureCoords {
    x_dp: f32,
    y_dp: f32,
    local_x_dp: f32,
    local_y_dp: f32,
    dx_dp: f32,
    dy_dp: f32,
}

fn build_event_evaluated_object(
    event_value: Option<&EvaluatedValue>,
    coords: Option<GestureCoords>,
) -> Option<EvaluatedValue> {
    if event_value.is_none() && coords.is_none() {
        return None;
    }
    let c = coords.unwrap_or_default();
    let pd = if c.dx_dp.abs() >= c.dy_dp.abs() { c.dx_dp } else { c.dy_dp } as f64;
    let mut root = HashMap::new();
    root.insert("x".to_string(), EvaluatedValue::Number(c.x_dp as f64));
    root.insert("y".to_string(), EvaluatedValue::Number(c.y_dp as f64));
    root.insert("localX".to_string(), EvaluatedValue::Number(c.local_x_dp as f64));
    root.insert("localY".to_string(), EvaluatedValue::Number(c.local_y_dp as f64));
    root.insert("dx".to_string(), EvaluatedValue::Number(c.dx_dp as f64));
    root.insert("dy".to_string(), EvaluatedValue::Number(c.dy_dp as f64));
    root.insert("primaryDelta".to_string(), EvaluatedValue::Number(pd));

    let mut delta = HashMap::new();
    delta.insert("dx".to_string(), EvaluatedValue::Number(c.dx_dp as f64));
    delta.insert("dy".to_string(), EvaluatedValue::Number(c.dy_dp as f64));
    root.insert("delta".to_string(), EvaluatedValue::Object(delta));

    let mut local_pos = HashMap::new();
    local_pos.insert("dx".to_string(), EvaluatedValue::Number(c.local_x_dp as f64));
    local_pos.insert("dy".to_string(), EvaluatedValue::Number(c.local_y_dp as f64));
    root.insert("localPosition".to_string(), EvaluatedValue::Object(local_pos));

    let mut global_pos = HashMap::new();
    global_pos.insert("dx".to_string(), EvaluatedValue::Number(c.x_dp as f64));
    global_pos.insert("dy".to_string(), EvaluatedValue::Number(c.y_dp as f64));
    root.insert("globalPosition".to_string(), EvaluatedValue::Object(global_pos));

    if let Some(ev) = event_value {
        root.insert("value".to_string(), ev.clone());
        root.insert("checked".to_string(), ev.clone());
        let mut target = HashMap::new();
        target.insert("value".to_string(), ev.clone());
        target.insert("checked".to_string(), ev.clone());
        root.insert("target".to_string(), EvaluatedValue::Object(target));
    }

    Some(EvaluatedValue::Object(root))
}

/// Parses a `WxH` viewport string (e.g. `390x844` or `1280x800`).
pub fn parse_viewport_arg(raw: &str) -> Result<(f32, f32), String> {
    let lower = raw.trim().to_ascii_lowercase();
    let Some((w_str, h_str)) = lower.split_once('x') else {
        return Err(format!("Invalid viewport `{raw}` (expected <width>x<height>, e.g. 390x844)"));
    };
    let w: f32 = w_str.trim().parse().map_err(|_| format!("Invalid viewport width in `{raw}`"))?;
    let h: f32 = h_str.trim().parse().map_err(|_| format!("Invalid viewport height in `{raw}`"))?;
    if !(w > 0.0 && w.is_finite() && h >= 0.0 && h.is_finite()) {
        return Err(format!("Viewport dimensions must be positive in `{raw}`"));
    }
    Ok((w, h))
}

pub mod render_audit;
mod render_golden;
mod render_primitives;
mod render_scene;
mod render_svg;

/// Whether the bundled font set is next to the binary (see `aether_render
/// --allow-system-fonts`).
pub use aether_client_core_shared::fast_text::hermetic_fonts_available;
pub use render_audit::*;
pub use render_primitives::scene_primitives_json;
use render_scene::*;
use render_svg::*;
