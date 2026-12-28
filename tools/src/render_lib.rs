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
    decode_ops, BORDER_DASHED, BORDER_DOTTED, GRADIENT_RADIAL, ICON_FLAG_MIRROR_IN_RTL,
    ICON_FLAG_RTL, OP_DRAW_BORDER, OP_DRAW_BOX_SHADOW, OP_DRAW_GLYPH_RUN, OP_DRAW_GRADIENT,
    OP_DRAW_ICON_SLOT, OP_DRAW_IMAGE_SLOT, OP_DRAW_RECT, OP_DRAW_RRECT, OP_DRAW_SVG_PATH,
    OP_POP_ALPHA, OP_POP_CLIP, OP_POP_TRANSLATE, OP_PUSH_ALPHA, OP_PUSH_CLIP_RRECT,
    OP_PUSH_TRANSLATE, SCALE_CONTAIN, SCALE_COVER, SCALE_FILL, SCALE_NONE, SCALE_SCALE_DOWN,
};
use aether_client_core_shared::flat_scene::{
    build_viewport_headless_flat_scene, FlatSceneSnapshot,
};
use aether_client_core_shared::upb_node_tree::{NodeHandle, UpbNodeTree, INVALID_NODE_HANDLE};
use aether_client_core_shared::{upb_parser, AetherHostState, AotEngine, StateStore};
use aether_layout_solver::Size;
use layout_rust_proto::{CommandView, LiteralValueView, NodeType, UINodeView};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder};
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint,
    PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, SpreadMode, Stroke, StrokeDash,
    Transform,
};

mod render_icons;
pub use aether_common::icons::IconSet;

/// Quarter-circle cubic Bézier handle factor (`4 * (sqrt(2) - 1) / 3`).
const KAPPA: f32 = 0.552_284_8;

/// Target platform style for hybrid form controls and system environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderPlatform {
    #[default]
    Android,
    Ios,
    Web,
}

impl RenderPlatform {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Android => "android",
            Self::Ios => "ios",
            Self::Web => "web",
        }
    }

    /// Returns the natural `(RenderPlatform, IconSet)` for a source dialect or file extension:
    /// - `.swift` / `swiftui` -> `(Ios, SfSymbols)`
    /// - `.tsx` / `.jsx` / `.ts` / `.js` / `.md` / `web` -> `(Web, Material)`
    /// - `.kt` / `.dart` / `.a2ui` / `.pb` / other -> `(Android, Material)`
    pub fn default_for_dialect(dialect_or_ext: &str) -> (Self, IconSet) {
        match dialect_or_ext.trim().trim_start_matches('.').to_ascii_lowercase().as_str() {
            "swift" | "swiftui" | "ios" | "macos" | "apple" | "cupertino" => {
                (Self::Ios, IconSet::SfSymbols)
            }
            "tsx" | "jsx" | "ts" | "js" | "web" | "html" | "md" | "markdown" => {
                (Self::Web, IconSet::Material)
            }
            _ => (Self::Android, IconSet::Material),
        }
    }

    /// Parses a `--platform` or MCP `"platform"` spec (`"auto"`, `"ios"`, `"web"`, `"android"`),
    /// resolving `"auto"` against `dialect_hint` when present.
    pub fn parse_spec(spec: &str, dialect_hint: Option<&str>) -> Result<(Self, IconSet), String> {
        match spec.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Ok(Self::default_for_dialect(dialect_hint.unwrap_or("android"))),
            "ios" | "macos" | "apple" | "swift" | "swiftui" | "cupertino" => {
                Ok((Self::Ios, IconSet::SfSymbols))
            }
            "web" | "jsx" | "tsx" | "html" => Ok((Self::Web, IconSet::Material)),
            "android" | "compose" | "kt" | "flutter" | "dart" | "material" => {
                Ok((Self::Android, IconSet::Material))
            }
            other => {
                Err(format!("Unknown platform `{other}` (expected auto | android | ios | web)"))
            }
        }
    }
}

/// Parses an `--icon-set` or MCP `"iconSet"` argument (`"material"` or `"sfsymbols"`).
pub fn parse_icon_set_spec(spec: &str) -> Result<IconSet, String> {
    match spec.trim().to_ascii_lowercase().as_str() {
        "sf" | "sfsymbols" | "sf_symbols" | "sf-symbols" => Ok(IconSet::SfSymbols),
        "material" => Ok(IconSet::Material),
        other => Err(format!("Unknown icon set `{other}` (expected material | sfsymbols)")),
    }
}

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
    pub icon_set: aether_common::icons::IconSet,
    pub platform: RenderPlatform,
    /// Draw a neutral placeholder glyph, at the icon's box, for an icon name the bundled icon
    /// sets do not have (standalone mode: a native SF Symbol or Material Symbol the platform
    /// draws but Aether does not bundle), instead of leaving the box empty.
    pub placeholder_unknown_icons: bool,
    /// The web's motion family (`--platform-style`, STATE_SEMANTICS.md §30.4) for gesture
    /// physics (§31) on [`RenderPlatform::Web`]; `None` is Material, the page's no-script
    /// fallback. Android is always Material and iOS always Apple.
    pub platform_style: Option<aether_common::spring::PlatformFamily>,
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
            icon_set: aether_common::icons::IconSet::Material,
            platform: RenderPlatform::Android,
            placeholder_unknown_icons: false,
            platform_style: None,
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
    /// [`Self::mean_similarity`] after aligning horizontal bands of the render to the golden,
    /// tolerating a vertical shift that accumulates gradually down a long page (see
    /// [`aligned_mean_similarity`]). Reported only; never gates a pass.
    pub aligned_mean_similarity: f64,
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
/// and `AetherHostState`. Supports single-shot PNG rendering as well as
/// multi-step interactive gestures (`tap`, `drag`, `resize`, `set_state`).
pub struct RenderSession {
    pub store: Arc<StateStore>,
    pub engine: AotEngine,
    pub viewport: Arc<AetherHostState>,
    pub options: RenderOptions,
    image_cache: RefCell<HashMap<String, Option<Arc<DecodedAssetImage>>>>,
    js_bundle_loaded: bool,
    script_errors: RefCell<Vec<ScriptError>>,
    known_state_keys: RefCell<std::collections::BTreeSet<String>>,
    /// The release velocity (dp/s) of the drag being replayed: zero for `drag`, the authored one
    /// for `fling` (STATE_SEMANTICS.md §31.3).
    release_velocity: std::cell::Cell<(f32, f32)>,
    /// Each collapsing header's last `(offset, height)` (STATE_SEMANTICS.md §13), by its scroll
    /// view's handle, so an enter-always header follows the scroll delta across `scroll` steps.
    header_state: RefCell<HashMap<NodeHandle, (f32, f32)>>,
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

const DEFAULT_SYSTEM_TOKENS_JSON: &str = include_str!("../../core/styles/tokens.json");

fn deep_merge_token_json(base: &mut serde_json::Value, overrides: &serde_json::Value) {
    match (base, overrides) {
        (serde_json::Value::Object(b_map), serde_json::Value::Object(o_map)) => {
            for (k, o_val) in o_map {
                if let Some(b_val) = b_map.get_mut(k) {
                    deep_merge_token_json(b_val, o_val);
                } else {
                    b_map.insert(k.clone(), o_val.clone());
                }
            }
        }
        (b, o) => {
            *b = o.clone();
        }
    }
}

fn collect_dtcg_tokens(
    val: &serde_json::Value,
    path: &mut Vec<String>,
    out: &mut Vec<layout_rust_proto::DesignToken>,
) {
    let Some(obj) = val.as_object() else {
        return;
    };
    if obj.contains_key("$value") || obj.contains_key("value") {
        let Some(v) = obj.get("$value").or_else(|| obj.get("value")) else {
            return;
        };
        let t = obj
            .get("$type")
            .or_else(|| obj.get("type"))
            .and_then(|t| t.as_str())
            .unwrap_or("string");
        let key_str = path.join("-");
        let push_token = |key: String,
                          raw: &serde_json::Value,
                          out: &mut Vec<layout_rust_proto::DesignToken>| {
            let mut dt = layout_rust_proto::DesignToken::new();
            dt.set_key(key);
            dt.set_type(t.to_string());
            match raw {
                serde_json::Value::String(s) => {
                    dt.set_string_val(s.clone());
                    if t == "dimension" || t == "number" {
                        if let Some(num_str) = s.strip_suffix("rem") {
                            if let Ok(f) = num_str.trim().parse::<f32>() {
                                dt.set_float_val(f * 16.0);
                            }
                        } else if let Some(num_str) = s.strip_suffix("px") {
                            if let Ok(f) = num_str.trim().parse::<f32>() {
                                dt.set_float_val(f);
                            }
                        } else if let Ok(f) = s.trim().parse::<f32>() {
                            dt.set_float_val(f);
                        }
                    }
                }
                serde_json::Value::Number(n) => {
                    if let Some(f) = n.as_f64() {
                        dt.set_float_val(f as f32);
                        dt.set_string_val(f.to_string());
                    }
                }
                _ => dt.set_string_val(raw.to_string()),
            }
            out.push(dt);
        };
        push_token(key_str.clone(), v, out);
        if let Some(modes) = obj.get("modes").and_then(|m| m.as_object()) {
            for (mode, suffix) in
                [("dark", ".dark"), ("highContrast", ".hc"), ("highContrastDark", ".hc.dark")]
            {
                if let Some(mv) = modes.get(mode) {
                    push_token(format!("{key_str}{suffix}"), mv, out);
                }
            }
        }
        return;
    }
    for (k, sub) in obj {
        if k.starts_with('$') {
            continue;
        }
        path.push(k.clone());
        collect_dtcg_tokens(sub, path, out);
        path.pop();
    }
}

fn load_tokens_json_or_pb(bytes: &[u8]) {
    use protobuf::Serialize as _;
    let trimmed =
        bytes.iter().position(|b| !b.is_ascii_whitespace()).map_or(&[][..], |idx| &bytes[idx..]);
    if trimmed.first() == Some(&b'{') {
        let mut merged = serde_json::from_str::<serde_json::Value>(DEFAULT_SYSTEM_TOKENS_JSON)
            .unwrap_or_else(|_| serde_json::json!({}));
        if let Ok(overlay) = serde_json::from_slice::<serde_json::Value>(trimmed) {
            deep_merge_token_json(&mut merged, &overlay);
        }
        let mut tokens = Vec::new();
        let mut path = Vec::new();
        collect_dtcg_tokens(&merged, &mut path, &mut tokens);
        let mut bundle = layout_rust_proto::DesignTokens::new();
        for tok in tokens {
            bundle.tokens_mut().push(tok);
        }
        if let Ok(pb_bytes) = bundle.serialize() {
            let _ = aether_client_core_shared::token_resolver::aether_load_tokens_bytes(
                pb_bytes.to_vec(),
            );
        }
    } else if !bytes.is_empty() {
        let _ = aether_client_core_shared::token_resolver::aether_load_tokens_bytes(bytes.to_vec());
    }
}

/// Seeds the headless style linker and global design-token resolver with the
/// application's compiled `StyleSheet` rules and `DesignTokens` wire bytes (or
/// W3C DTCG `tokens.json` bytes) so that `RenderSession::from_pb_bytes` and
/// `audit_pb_bytes_into_sink` evaluate unlinked route `.pb` payloads with full
/// CSS class rules and light/dark tokens.
pub fn configure_headless_style_context(
    stylesheet: Option<layout_rust_proto::StyleSheetView<'_>>,
    tokens_pb_bytes: Option<&[u8]>,
) {
    if let Some(tokens) = tokens_pb_bytes {
        if !tokens.is_empty() {
            load_tokens_json_or_pb(tokens);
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

fn maybe_seed_style_context_from_dir(assets_dir: Option<&Path>, pb_bytes: &[u8]) {
    use protobuf::Parse as _;
    let mut dirs = Vec::new();
    let mut cur = assets_dir;
    for _ in 0..3 {
        if let Some(d) = cur {
            if !d.as_os_str().is_empty() {
                dirs.push(d);
            }
            cur = d.parent();
        }
    }

    // 1. Seed design tokens if not yet loaded.
    let tokens_empty = aether_client_core_shared::token_resolver::GLOBAL_TOKEN_RESOLVER
        .read()
        .map_or(false, |r| r.generation() == 0);
    if tokens_empty {
        for d in &dirs {
            for rel in [
                "styles/tokens.pb",
                "_aether/styles/tokens.android.latest.pb",
                "_aether/styles/tokens.ios.latest.pb",
                "tokens.pb",
                "styles/tokens.json",
                "tokens.json",
            ] {
                if let Ok(bytes) = std::fs::read(d.join(rel)) {
                    if !bytes.is_empty() {
                        load_tokens_json_or_pb(&bytes);
                        break;
                    }
                }
            }
            if aether_client_core_shared::token_resolver::GLOBAL_TOKEN_RESOLVER
                .read()
                .map_or(false, |r| r.generation() > 0)
            {
                break;
            }
        }
        let still_empty = aether_client_core_shared::token_resolver::GLOBAL_TOKEN_RESOLVER
            .read()
            .map_or(false, |r| r.generation() == 0);
        if still_empty {
            load_tokens_json_or_pb(DEFAULT_SYSTEM_TOKENS_JSON.as_bytes());
        }
    }

    // 2. Seed headless style rules (for unlinked screens) if not yet configured.
    let linker_empty = HEADLESS_LINKER.lock().map_or(false, |g| g.is_none());
    if linker_empty {
        for d in &dirs {
            for rel in ["_aether/styles/style_rules.latest.pb", "style_rules.latest.pb"] {
                if let Ok(bytes) = std::fs::read(d.join(rel)) {
                    if let Ok(sheet) = layout_rust_proto::StyleSheet::parse(&bytes) {
                        let mut index = aether_styles::RuleIndex::new();
                        index.add_sheet(sheet.as_view(), "app");
                        if let Ok(mut guard) = HEADLESS_LINKER.lock() {
                            *guard = Some(aether_styles::InlineLinker::with_rules(index));
                        }
                        break;
                    }
                }
            }
            if HEADLESS_LINKER.lock().map_or(false, |g| g.is_some()) {
                break;
            }
        }
    }

    // 3. If the payload is already linked against an app StyleTable (`styles.<hash>.pb`), ensure
    //    that StyleTable is loaded into `GLOBAL_STYLE_TABLE`.
    let needed_hash = if let Some(env) = upb_parser::parse_layout_envelope(pb_bytes) {
        let h = env.styles_hash().to_str().unwrap_or_default().to_string();
        if !h.is_empty() {
            Some(h)
        } else {
            let (sb, _) =
                aether_client_core_shared::upb_node_tree::split_dev_marker(env.visual_tree());
            layout_rust_proto::UIScreen::parse(sb)
                .ok()
                .map(|s| s.style_table_hash().to_str().unwrap_or_default().to_string())
                .filter(|s| !s.is_empty())
        }
    } else {
        let (sb, _) = aether_client_core_shared::upb_node_tree::split_dev_marker(pb_bytes);
        layout_rust_proto::UIScreen::parse(sb)
            .ok()
            .map(|s| s.style_table_hash().to_str().unwrap_or_default().to_string())
            .filter(|s| !s.is_empty())
    };
    if let Some(hash) = needed_hash {
        let already = aether_client_core_shared::token_resolver::GLOBAL_STYLE_TABLE
            .read()
            .map_or(false, |t| t.is_hash_loaded(&hash));
        if !already {
            let hashed_rel = format!("_aether/styles/styles.{hash}.pb");
            for d in &dirs {
                for rel in
                    [hashed_rel.as_str(), "_aether/styles/styles.latest.pb", "styles.latest.pb"]
                {
                    if let Ok(bytes) = std::fs::read(d.join(rel)) {
                        if !bytes.is_empty() {
                            let _ = aether_client_core_shared::token_resolver::aether_load_style_table_bytes(bytes);
                            break;
                        }
                    }
                }
            }
        }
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
            } else if screen.has_root() && screen.has_route_styles() {
                env.set_visual_tree(aether_styles::native_wire_bytes(screen_bytes));
                if let Ok(serialized) = env.serialize() {
                    return std::borrow::Cow::Owned(serialized);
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
        } else if screen.has_root() && screen.has_route_styles() {
            return std::borrow::Cow::Owned(aether_styles::native_wire_bytes(stripped));
        }
    }
    std::borrow::Cow::Borrowed(pb_bytes)
}

impl RenderSession {
    /// Creates and initializes a headless render session from serialized `.pb`
    /// bytes (`UIScreen` or `LayoutResponse`).
    pub fn from_pb_bytes(pb_bytes: &[u8], options: RenderOptions) -> Result<Self, String> {
        fast_text::ensure_headless_fonts();
        maybe_seed_style_context_from_dir(options.assets_dir.as_deref(), pb_bytes);
        let linked_bytes = ensure_linked_payload(pb_bytes);
        let store = Arc::new(StateStore::new());
        let engine = AotEngine::new(store.clone(), None);
        let viewport = Arc::new(AetherHostState::new());
        viewport.set_state_store(store.clone());

        let scheme = if options.dark { "dark" } else { "light" };
        let platform_str = options.platform.as_str();
        let env_h = if options.height_dp > 0.0 { options.height_dp } else { 844.0 };
        aether_client_core_shared::token_resolver::set_color_scheme_dark(options.dark);
        store.set_state("props.sys.theme".to_string(), scheme.to_string());
        store.set_state("props.sys.platform".to_string(), platform_str.to_string());
        store.set_state("sys.theme".to_string(), scheme.to_string());
        store.set_state("sys.platform".to_string(), platform_str.to_string());
        if store.get_state("sys.locale".to_string()).is_none() {
            store.set_state("sys.locale".to_string(), "en".to_string());
        }
        engine.update_environment(
            scheme.to_string(),
            options.font_scale as f64,
            options.width_dp as f64,
            env_h as f64,
            platform_str.to_string(),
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
        store.set_state("props.sys.platform".to_string(), platform_str.to_string());
        store.set_state("sys.theme".to_string(), scheme.to_string());
        store.set_state("sys.platform".to_string(), platform_str.to_string());
        if store.get_state("sys.locale".to_string()).is_none() {
            store.set_state("sys.locale".to_string(), "en".to_string());
        }
        engine.update_environment(
            scheme.to_string(),
            options.font_scale as f64,
            options.width_dp as f64,
            env_h as f64,
            platform_str.to_string(),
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
            release_velocity: std::cell::Cell::new((0.0, 0.0)),
            header_state: RefCell::new(HashMap::new()),
        };
        let mount_res_ids = session.store.registered_resource_ids_to_fetch_on_mount();
        if !mount_res_ids.is_empty() {
            let mut hydrated_any = false;
            for res_id in mount_res_ids {
                if let Some(fetch_url) =
                    session.store.resolve_registered_resource_url(res_id.clone())
                {
                    if !fetch_url.is_empty() {
                        if let Some(bytes) = session.read_asset_bytes(&fetch_url) {
                            if session
                                .store
                                .apply_resource_response(
                                    res_id,
                                    Some("application/json".to_string()),
                                    bytes,
                                    true,
                                )
                                .is_ok()
                            {
                                hydrated_any = true;
                            }
                        }
                    }
                }
            }
            if hydrated_any {
                session.engine.run_state_derivation(session.viewport.clone());
                flush_state_changes(&session.store, &session.viewport, &session.engine);
            }
        }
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
            spare_masks: Vec::new(),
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
        let platform_str = self.options.platform.as_str();
        let env_h = if self.options.height_dp > 0.0 { self.options.height_dp } else { 844.0 };
        self.store.set_state("props.sys.theme".to_string(), scheme.to_string());
        self.store.set_state("props.sys.platform".to_string(), platform_str.to_string());
        self.store.set_state("sys.theme".to_string(), scheme.to_string());
        self.store.set_state("sys.platform".to_string(), platform_str.to_string());
        if self.store.get_state("sys.locale".to_string()).is_none() {
            self.store.set_state("sys.locale".to_string(), "en".to_string());
        }
        self.engine.update_environment(
            scheme.to_string(),
            self.options.font_scale as f64,
            self.options.width_dp as f64,
            env_h as f64,
            platform_str.to_string(),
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
                    node.input_placeholder().to_str().unwrap_or(""),
                    node.text_value().to_str().unwrap_or(""),
                    node.label().to_str().unwrap_or(""),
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
            let mut stack = vec![h];
            let mut visited = 0usize;
            while let Some(cur) = stack.pop() {
                if visited >= 16 {
                    break;
                }
                visited += 1;
                if cur != h {
                    if let Some(cnode) = tree.node(cur) {
                        for raw in [
                            cnode.text_value().to_str().unwrap_or(""),
                            cnode.label().to_str().unwrap_or(""),
                        ] {
                            let s = raw.trim();
                            if !s.is_empty() {
                                out.push(s.to_string());
                            }
                        }
                    }
                    if let Some(coal) = tree.coalesced_text(cur) {
                        let s = coal.trim();
                        if !s.is_empty() {
                            out.push(s.to_string());
                        }
                    }
                }
                let cc = tree.child_count(cur);
                for idx in (0..cc).rev() {
                    let child = tree.child(cur, idx);
                    if child != INVALID_NODE_HANDLE {
                        stack.push(child);
                    }
                }
            }
            out
        };

        for m in scene.hybrid_mounts.iter().rev() {
            if let Some(node) = tree.node(m.node_handle) {
                if node.r#type() == NodeType::SegmentedControl {
                    let opts = segmented_or_picker_options(node, &tree, m.node_handle);
                    let count = opts.len().max(1) as f32;
                    let seg_w = m.w / count;
                    for (idx, (val, lbl)) in opts.into_iter().enumerate() {
                        let sx0 = m.x + (idx as f32) * seg_w;
                        let sx1 = sx0 + seg_w;
                        candidates.push((
                            m.node_handle,
                            [sx0, m.y, sx1, m.y + m.h],
                            vec![lbl, val],
                        ));
                    }
                }
            }
            candidates.push((
                m.node_handle,
                [m.x, m.y, m.x + m.w, m.y + m.h],
                collect_node_strings(m.node_handle),
            ));
        }
        for hr in scene.hit_regions.iter().rev() {
            candidates.push((hr.node_handle, hr.rect, collect_node_strings(hr.node_handle)));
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

    /// Simulates typing `text` into an input node matched by `id`, `placeholder`, `a11yLabel`, or
    /// text.
    pub fn type_target(&mut self, query: &str, text: &str) -> Result<bool, String> {
        let query = query.trim().trim_matches('"').trim_matches('\'');
        if query.is_empty() {
            return Err("Empty type target".to_string());
        }
        let scene = self.render_scene()?;
        let Some(tree) = self.viewport.current_render_tree() else {
            return Err("No active render tree in viewport".to_string());
        };
        let mut candidates: Vec<(NodeHandle, Vec<String>)> = Vec::new();
        let store = &self.store;
        let collect_node_strings = |h: NodeHandle| -> Vec<String> {
            let mut out = Vec::new();
            if let Some(node) = tree.node(h) {
                for raw in [
                    node.id().to_str().unwrap_or(""),
                    node.a11y_label().to_str().unwrap_or(""),
                    node.input_placeholder().to_str().unwrap_or(""),
                    node.text_value().to_str().unwrap_or(""),
                ] {
                    let s = raw.trim();
                    if !s.is_empty() {
                        out.push(s.to_string());
                    }
                }
                // An input's current value, when it is bound to state, matches too (what the
                // user sees in the field; Playwright's `getByDisplayValue`).
                if node.r#type() == NodeType::Input {
                    for key in input_value_state_keys(node) {
                        if let Some(v) = store.get_state(key) {
                            let s = v.trim();
                            if !s.is_empty() {
                                out.push(s.to_string());
                            }
                        }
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
            candidates.push((m.node_handle, collect_node_strings(m.node_handle)));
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
            candidates.push((an.node_handle, strs));
        }
        for hr in scene.hit_regions.iter().rev() {
            candidates.push((hr.node_handle, collect_node_strings(hr.node_handle)));
        }
        if let Some(ref meta) = scene.paint_meta {
            for slot in meta.nodes.iter().rev() {
                candidates.push((slot.handle, collect_node_strings(slot.handle)));
            }
        }
        let q_lower = query.to_ascii_lowercase();
        let matched_handle = candidates
            .iter()
            .find(|(_, strs)| strs.iter().any(|s| s == query))
            .or_else(|| {
                candidates
                    .iter()
                    .find(|(_, strs)| strs.iter().any(|s| s.to_ascii_lowercase() == q_lower))
            })
            .or_else(|| {
                candidates.iter().find(|(_, strs)| {
                    strs.iter().any(|s| s.to_ascii_lowercase().contains(&q_lower))
                })
            })
            .map(|(h, _)| *h);
        let Some(start_handle) = matched_handle else {
            return Err(format!(
                "No input node matched target `{query}` by id, placeholder, a11yLabel, or text"
            ));
        };
        let mut h = start_handle;
        let mut updated = false;
        let val_ev = EvaluatedValue::String(text.to_string());
        while h != INVALID_NODE_HANDLE {
            if let Some(node) = tree.node(h) {
                for clean in input_value_state_keys(node) {
                    self.known_state_keys.borrow_mut().insert(clean.clone());
                    self.store.set_state(clean, text.to_string());
                    updated = true;
                }
                if self.activate_node_actions(node, Some(val_ev.clone()), None)? {
                    updated = true;
                }
                if updated {
                    flush_state_changes(&self.store, &self.viewport, &self.engine);
                    self.run_lifecycle_passes();
                    return Ok(true);
                }
            }
            h = tree.parent(h);
        }
        Ok(false)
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
    /// - `fling <x0_dp> <y0_dp> <x1_dp> <y1_dp> <vx_dp_s> <vy_dp_s>` (a drag released with that
    ///   velocity: bounded, projected and snapped with the platform's physics, §31)
    /// - `pinch <x_dp> <y_dp> <scale>` / `rotate <x_dp> <y_dp> <degrees>`
    /// - `scroll <id|*> <offset_dp> [<extent_dp>]` (writes the scroll view's scroll-linked state,
    ///   §13; the capture does not move its content)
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
                "fling" => {
                    let nums: Vec<f32> = parts[1..].iter().filter_map(|p| p.parse().ok()).collect();
                    if nums.len() < 6 {
                        return Err(format!(
                            "Line {}: `fling` requires <x0> <y0> <x1> <y1> <vx> <vy>",
                            line_idx + 1
                        ));
                    }
                    let _ = self.fling(nums[0], nums[1], nums[2], nums[3], nums[4], nums[5])?;
                }
                "pinch" | "rotate" => {
                    let nums: Vec<f64> = parts[1..].iter().filter_map(|p| p.parse().ok()).collect();
                    if nums.len() < 3 {
                        return Err(format!(
                            "Line {}: `{cmd}` requires <x> <y> <{}>",
                            line_idx + 1,
                            if cmd == "pinch" { "scale" } else { "degrees" }
                        ));
                    }
                    let (scale, degrees) =
                        if cmd == "pinch" { (Some(nums[2]), None) } else { (None, Some(nums[2])) };
                    let _ = self.pinch_or_rotate(nums[0] as f32, nums[1] as f32, scale, degrees)?;
                }
                "scroll" => {
                    let nums: Vec<f32> = parts[2..].iter().filter_map(|p| p.parse().ok()).collect();
                    if parts.len() < 3 || nums.is_empty() {
                        return Err(format!(
                            "Line {}: `scroll` requires <id|*> <offset_dp> [<extent_dp>]",
                            line_idx + 1
                        ));
                    }
                    let _ = self.scroll_to(parts[1], nums[0], nums.get(1).copied())?;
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
                "type" | "input" => {
                    let rest = line[parts[0].len()..].trim();
                    let (target, text) = if let Some(stripped) = rest.strip_prefix('"') {
                        if let Some(end_q) = stripped.find('"') {
                            let tgt = &stripped[..end_q];
                            let rem =
                                stripped[end_q + 1..].trim().trim_matches('"').trim_matches('\'');
                            (tgt, rem)
                        } else {
                            return Err(format!(
                                "Line {}: unterminated quote in `{line}`",
                                line_idx + 1
                            ));
                        }
                    } else if let Some((tgt, rem)) = rest.split_once(char::is_whitespace) {
                        (
                            tgt.trim().trim_matches('"').trim_matches('\''),
                            rem.trim().trim_matches('"').trim_matches('\''),
                        )
                    } else {
                        return Err(format!(
                            "Line {}: `{cmd}` requires <target> <text>",
                            line_idx + 1
                        ));
                    };
                    let _ = self.type_target(target, text)?;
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
                    NodeType::SegmentedControl => {
                        if self.update_segmented_control_value(
                            tree,
                            h,
                            node,
                            x_px,
                            node_left_px,
                            node_width_px,
                            coords,
                        )? {
                            return Ok(true);
                        }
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
        // HTML label activation: a click inside a `<label>` that nothing else handled
        // activates the label's control (the node named by `for`/`htmlFor`, else the
        // label's first labelable descendant). Only `<label>` does this; a plain row
        // next to a checkbox does not, in any framework.
        if let Some(control) = label_control_for(tree, start_handle) {
            if let Some(node) = tree.node(control) {
                if node.disabled() || node.a11y_disabled() {
                    return Ok(false);
                }
                return match node.r#type() {
                    NodeType::Checkbox | NodeType::Switch => {
                        self.toggle_control_state(tree, control, node)
                    }
                    NodeType::RadioButton => self.activate_node_actions(node, None, Some(coords)),
                    // Other labelable controls (text inputs, sliders, pickers) only take
                    // focus from a label click, which changes no state here.
                    _ => Ok(false),
                };
            }
        }
        Ok(false)
    }

    /// The platform family gesture physics resolves with (STATE_SEMANTICS.md §31).
    pub fn gesture_family(&self) -> aether_common::spring::PlatformFamily {
        use aether_common::spring::PlatformFamily;
        match self.options.platform {
            RenderPlatform::Ios => PlatformFamily::Apple,
            RenderPlatform::Android => PlatformFamily::Material,
            RenderPlatform::Web => self.options.platform_style.unwrap_or(PlatformFamily::Material),
        }
    }

    fn state_number(&self, key: &str, fallback: f64) -> f64 {
        self.store
            .get_state(key.to_string())
            .and_then(|v| v.trim().trim_matches('"').parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(fallback)
    }

    /// A whole drag on a node with bounds or snap points (§31): each keyed axis moves from its
    /// value at gesture start by the drag, within its bounds, then settles where the release
    /// comes to rest. Headless replay shows the settled value. Returns whether it applied.
    fn settle_physics_drag(
        &self,
        node: UINodeView<'_>,
        handle: NodeHandle,
        coords: GestureCoords,
    ) -> bool {
        use aether_common::gestures;
        let g = node.gesture();
        let b = g.bounds();
        let opt = |has: bool, v: f32| has.then_some(f64::from(v));
        let (min_x, max_x) = (opt(b.has_min_x(), b.min_x()), opt(b.has_max_x(), b.max_x()));
        let (min_y, max_y) = (opt(b.has_min_y(), b.min_y()), opt(b.has_max_y(), b.max_y()));
        let frac_x: Vec<f64> = g.snap_fractions_x().iter().map(f64::from).collect();
        let frac_y: Vec<f64> = g.snap_fractions_y().iter().map(f64::from).collect();
        // Fraction snap points resolve against the node's laid-out size (§31.3).
        let (w_dp, h_dp) = if frac_x.is_empty() && frac_y.is_empty() {
            (0.0, 0.0)
        } else {
            self.node_size_dp(handle).unwrap_or((0.0, 0.0))
        };
        let snap_x = gestures::resolve_snap_points(
            &g.snap_points_x().iter().map(f64::from).collect::<Vec<_>>(),
            &frac_x,
            w_dp,
        );
        let snap_y = gestures::resolve_snap_points(
            &g.snap_points_y().iter().map(f64::from).collect::<Vec<_>>(),
            &frac_y,
            h_dp,
        );
        let has_bounds = min_x.is_some() || max_x.is_some() || min_y.is_some() || max_y.is_some();
        if !has_bounds && snap_x.is_empty() && snap_y.is_empty() {
            return false;
        }
        let family = self.gesture_family();
        let behavior = i32::from(b.behavior());
        let coefficient = opt(b.has_rubber_band_coefficient(), b.rubber_band_coefficient());
        let (vx, vy) = self.release_velocity.get();
        let mut snap_index = None;
        let mut applied = false;
        let axes = [
            (g.drag_x_key().to_str().unwrap_or(""), coords.dx_dp, vx, &snap_x, min_x, max_x, true),
            (g.drag_y_key().to_str().unwrap_or(""), coords.dy_dp, vy, &snap_y, min_y, max_y, false),
        ];
        for (key, delta, v, snaps, lo, hi, is_x) in axes {
            if key.is_empty() {
                continue;
            }
            let start = self.state_number(key, 0.0);
            let released = gestures::apply_bounds(
                start + f64::from(delta),
                lo,
                hi,
                behavior,
                coefficient,
                // Headless: the band uses the bounds' span (fraction snap points use the frame).
                None,
                family,
            );
            let mut value = released;
            if let Some((target, index)) =
                gestures::release_target(released, f64::from(v), snaps, lo, hi, family)
            {
                value = target;
                if let Some(i) = index {
                    if snap_index.is_none() || is_x || snap_x.is_empty() {
                        snap_index = Some(i);
                    }
                }
            }
            let _ = self
                .viewport
                .apply_state_float_handles(key.to_string(), (value * 10.0).round() / 10.0);
            applied = true;
        }
        let index_key = g.snap_index_key().to_str().unwrap_or("");
        if let (Some(i), false) = (snap_index, index_key.is_empty()) {
            let _ = self.viewport.apply_state_float_handles(index_key.to_string(), i as f64);
        }
        applied
    }

    /// The laid-out size of the node `handle` in dp: its border box from the scene's paint
    /// metadata (every laid-out node), else its hit region or accessibility node.
    fn node_size_dp(&self, handle: NodeHandle) -> Option<(f64, f64)> {
        let scene = self.render_scene().ok()?;
        let density = f64::from(self.options.density.max(0.1));
        let painted = scene
            .paint_meta
            .as_deref()
            .and_then(|m| m.nodes.iter().find(|n| n.handle == handle).map(|n| n.border_box));
        let rect = painted
            .or_else(|| scene.hit_regions.iter().find(|r| r.node_handle == handle).map(|r| r.rect))
            .or_else(|| scene.a11y_nodes.iter().find(|a| a.node_handle == handle).map(|a| a.rect))?;
        let [l, t, r, b] = rect;
        Some((f64::from(r - l) / density, f64::from(b - t) / density))
    }

    /// A whole drag released at `(vx, vy)` dp/s (§31.3): `fling x0 y0 x1 y1 vx vy`.
    pub fn fling(
        &mut self,
        x0_dp: f32,
        y0_dp: f32,
        x1_dp: f32,
        y1_dp: f32,
        vx: f32,
        vy: f32,
    ) -> Result<bool, String> {
        self.release_velocity.set((vx, vy));
        let res = self.drag(x0_dp, y0_dp, x1_dp, y1_dp);
        self.release_velocity.set((0.0, 0.0));
        res
    }

    /// A pinch (`scale`) or rotation (`degrees`) at `(x, y)` on the innermost node with a scale
    /// or rotation key (§31.4): `pinch x y scale`, `rotate x y degrees`.
    pub fn pinch_or_rotate(
        &mut self,
        x_dp: f32,
        y_dp: f32,
        scale: Option<f64>,
        degrees: Option<f64>,
    ) -> Result<bool, String> {
        let scene = self.render_scene()?;
        let density = self.options.density.max(0.1);
        let (x, y) = (x_dp * density, y_dp * density);
        let Some(tree) = self.viewport.current_render_tree() else {
            return Ok(false);
        };
        for hr in scene.hit_regions.iter().rev() {
            let [l, t, r, b] = hr.rect;
            if x < l || x > r || y < t || y > b {
                continue;
            }
            let mut h = hr.node_handle;
            while h != INVALID_NODE_HANDLE {
                if let Some(node) = tree.node(h) {
                    if node.has_gesture() {
                        let g = node.gesture();
                        use aether_common::gestures;
                        let sk = g.scale_key().to_str().unwrap_or("").to_string();
                        let rk = g.rotation_key().to_str().unwrap_or("").to_string();
                        let family = self.gesture_family();
                        let behavior = i32::from(g.transform_behavior());
                        let mut fired = false;
                        // Headless replay shows where the gesture comes to rest: past a limit,
                        // the limit it springs back to (§31.4).
                        let mut end_scale = self.state_number(&sk, 1.0);
                        let mut end_rotation = self.state_number(&rk, 0.0);
                        if let (Some(s), false) = (scale, sk.is_empty()) {
                            let min = g.has_min_scale().then(|| f64::from(g.min_scale()));
                            let max = g.has_max_scale().then(|| f64::from(g.max_scale()));
                            let v =
                                gestures::bounded_scale(end_scale, s, min, max, behavior, family);
                            end_scale = gestures::transform_settle_target(v, min, max).unwrap_or(v);
                            let _ = self.viewport.apply_state_float_handles(
                                sk,
                                (end_scale * 1000.0).round() / 1000.0,
                            );
                            fired = true;
                        }
                        if let (Some(d), false) = (degrees, rk.is_empty()) {
                            let min = g.has_min_rotation().then(|| f64::from(g.min_rotation()));
                            let max = g.has_max_rotation().then(|| f64::from(g.max_rotation()));
                            let v = gestures::bounded_rotation(
                                end_rotation,
                                d,
                                min,
                                max,
                                behavior,
                                family,
                            );
                            end_rotation =
                                gestures::transform_settle_target(v, min, max).unwrap_or(v);
                            let _ = self.viewport.apply_state_float_handles(
                                rk,
                                (end_rotation * 10.0).round() / 10.0,
                            );
                            fired = true;
                        }
                        // §31.4: the step lifts every finger, so both ends run once,
                        // `onPinchEnd` before `onRotateEnd`, whichever value moved.
                        let fields = [
                            ("scale", end_scale),
                            ("rotation", end_rotation),
                            ("focalX", f64::from(((x - l) / density).round())),
                            ("focalY", f64::from(((y - t) / density).round())),
                        ];
                        for ended in ["onpinchend", "onrotateend"] {
                            for action in node.actions() {
                                let trig =
                                    action.trigger().to_str().unwrap_or("").to_ascii_lowercase();
                                if trig == ended {
                                    fired |= self.run_event_action(action, &fields);
                                }
                            }
                        }
                        if fired {
                            flush_state_changes(&self.store, &self.viewport, &self.engine);
                            self.run_lifecycle_passes();
                            return Ok(true);
                        }
                    }
                }
                h = tree.parent(h);
            }
        }
        Ok(false)
    }

    /// Scrolls the scroll view with id `target` (`*`: the first scroll-linked one) to
    /// `offset_dp` and writes its scroll-linked state the way a renderer does once per frame
    /// (STATE_SEMANTICS.md §13): the offset clamped to `[0, extent_dp]`, and progress
    /// `offset / extent_dp`. Without an extent only the lower clamp applies and progress is not
    /// written. Returns whether a scroll-linked view was found.
    pub fn scroll_to(
        &mut self,
        target: &str,
        offset_dp: f32,
        extent_dp: Option<f32>,
    ) -> Result<bool, String> {
        let _ = self.render_scene()?;
        let Some(tree) = self.viewport.current_render_tree() else {
            return Ok(false);
        };
        // The collapsing header container whose scroll view `h` is (its second child).
        let header_of = |h: NodeHandle| {
            let parent = tree.parent(h);
            tree.node(parent)
                .filter(|p| {
                    p.has_collapsing_header()
                        && tree.child_count(parent) >= 2
                        && tree.child(parent, 1) == h
                })
                .map(|p| p.collapsing_header())
        };
        let linked = |h: NodeHandle| {
            tree.node(h).is_some_and(|n| {
                !n.scroll_offset_key().is_empty() || !n.scroll_progress_key().is_empty()
            }) || header_of(h).is_some()
        };
        let handle = if target == "*" {
            let mut stack = vec![tree.root()];
            let mut found = None;
            while let Some(h) = stack.pop() {
                if h == INVALID_NODE_HANDLE {
                    continue;
                }
                if linked(h) {
                    found = Some(h);
                    break;
                }
                stack.extend((0..tree.child_count(h)).rev().map(|i| tree.child(h, i)));
            }
            found
        } else {
            find_node_by_id(&tree, target).filter(|h| linked(*h))
        };
        let Some(node) = handle.and_then(|h| tree.node(h)) else {
            return Ok(false);
        };
        let offset_key = node.scroll_offset_key().to_str().unwrap_or("").to_string();
        let progress_key = node.scroll_progress_key().to_str().unwrap_or("").to_string();
        let (offset, progress) = aether_client_core_shared::scroll_primitives::scroll_link(
            offset_dp,
            0.0,
            extent_dp.unwrap_or(f32::MAX),
        );
        if !offset_key.is_empty() {
            let _ = self.viewport.apply_state_float_handles(offset_key, f64::from(offset));
        }
        if let (false, Some(_)) = (progress_key.is_empty(), extent_dp) {
            let _ = self.viewport.apply_state_float_handles(progress_key, f64::from(progress));
        }
        // A collapsing header (§13): its height follows the offset (and, for enter-always, the
        // delta from the last step); the collapsed fraction is written like a scroll-linked key.
        if let (Some(cfg), Some(h)) = (handle.and_then(header_of), handle) {
            use aether_common::collapsing_header as ch;
            let apple = self.gesture_family() == aether_common::spring::PlatformFamily::Apple;
            let behavior = match i32::from(cfg.behavior()) {
                0 => ch::BEHAVIOR_EXIT_UNTIL_COLLAPSED,
                b => b,
            };
            let (expanded, collapsed) = ch::header_metrics(i32::from(cfg.variant()), apple);
            let (last_offset, last_height) =
                self.header_state.borrow().get(&h).copied().unwrap_or((0.0, expanded));
            let height = ch::header_height(
                behavior,
                expanded,
                collapsed,
                offset,
                last_height,
                offset - last_offset,
            );
            self.header_state.borrow_mut().insert(h, (offset, height));
            let key = cfg.collapsed_fraction_key().to_str().unwrap_or("").to_string();
            if !key.is_empty() {
                let f = ch::collapsed_fraction(behavior, expanded, collapsed, height);
                let _ = self.viewport.apply_state_float_handles(key, f64::from(f));
            }
        }
        flush_state_changes(&self.store, &self.viewport, &self.engine);
        self.run_lifecycle_passes();
        Ok(true)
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
                if node.has_gesture() && self.settle_physics_drag(node, h, coords) {
                    fired = true;
                } else if node.has_gesture() {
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
        let input_key = node.input_state_key().to_str().unwrap_or("");
        if !input_key.is_empty() {
            let clean = input_key.strip_prefix("state.").unwrap_or(input_key).to_string();
            self.known_state_keys.borrow_mut().insert(clean.clone());
            let _ = self.viewport.apply_state_boolean_handles(clean, next);
            flush_state_changes(&self.store, &self.viewport, &self.engine);
            return Ok(true);
        }
        for b in node.state_bindings() {
            let attr = aether_style_kv::effective_binding_key(b);
            if matches!(attr, "checked" | "value" | "selected" | "") && b.has_ast() {
                if let Some(state_key) = extract_ident_state_key(b.ast()) {
                    let clean = state_key.strip_prefix("state.").unwrap_or(&state_key).to_string();
                    self.known_state_keys.borrow_mut().insert(clean.clone());
                    let _ = self.viewport.apply_state_boolean_handles(clean, next);
                    flush_state_changes(&self.store, &self.viewport, &self.engine);
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn update_segmented_control_value(
        &mut self,
        tree: &UpbNodeTree,
        handle: NodeHandle,
        node: UINodeView<'_>,
        x_px: f32,
        left_px: f32,
        width_px: f32,
        coords: GestureCoords,
    ) -> Result<bool, String> {
        let options = segmented_or_picker_options(node, tree, handle);
        if options.is_empty() {
            return Ok(false);
        }
        let seg_w = (width_px / (options.len() as f32)).max(1.0);
        let idx = (((x_px - left_px) / seg_w).floor().max(0.0) as usize).min(options.len() - 1);
        let val = options[idx].0.clone();
        let val_ev = EvaluatedValue::String(val.clone());
        let mut updated = false;
        let input_key = node.input_state_key().to_str().unwrap_or("");
        if !input_key.is_empty() {
            let clean = input_key.strip_prefix("state.").unwrap_or(input_key).to_string();
            self.known_state_keys.borrow_mut().insert(clean.clone());
            self.store.set_state(clean, val.clone());
            updated = true;
        }
        for b in node.state_bindings() {
            let attr = aether_style_kv::effective_binding_key(b);
            if matches!(attr, "value" | "selected" | "") && b.has_ast() {
                if let Some(state_key) = extract_ident_state_key(b.ast()) {
                    let clean = state_key.strip_prefix("state.").unwrap_or(&state_key).to_string();
                    self.known_state_keys.borrow_mut().insert(clean.clone());
                    self.store.set_state(clean, val.clone());
                    updated = true;
                }
            }
        }
        if self.activate_node_actions(node, Some(val_ev), Some(coords))? {
            updated = true;
        }
        if updated {
            flush_state_changes(&self.store, &self.viewport, &self.engine);
            self.run_lifecycle_passes();
        }
        Ok(updated)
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
        if !fired {
            for action in actions {
                let trig = action.trigger().to_str().unwrap_or("").to_ascii_lowercase();
                if matches!(
                    trig.as_str(),
                    "doubletap" | "ondoubletap" | "doubleclick" | "ondoubleclick"
                ) {
                    fired |= self.run_action(action, event_value.as_ref(), coords);
                }
            }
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
    /// Runs `action`'s commands with `$event` holding the numeric `fields` (an end event such as
    /// `onPinchEnd`, §31.4).
    fn run_event_action(
        &mut self,
        action: layout_rust_proto::ActionView<'_>,
        fields: &[(&str, f64)],
    ) -> bool {
        let obj: HashMap<String, EvaluatedValue> =
            fields.iter().map(|(k, v)| ((*k).to_string(), EvaluatedValue::Number(*v))).collect();
        let mut locals = HashMap::new();
        for (k, v) in fields {
            locals.insert(format!("$event.{k}"), EvaluatedValue::Number(*v));
        }
        locals.insert("$event".to_string(), EvaluatedValue::Object(obj.clone()));
        locals.insert("event".to_string(), EvaluatedValue::Object(obj));
        let mut fired = false;
        for cmd in action.commands() {
            self.execute_command(cmd, None, &locals);
            fired = true;
        }
        fired
    }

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
            eval.set_local_variable("checked".to_string(), ev.clone());
            eval.set_local_variable("it".to_string(), ev.clone());
            eval.set_local_variable("event.value".to_string(), ev.clone());
            eval.set_local_variable("$event.value".to_string(), ev.clone());
            eval.set_local_variable("event.checked".to_string(), ev.clone());
            eval.set_local_variable("$event.checked".to_string(), ev.clone());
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
        } else if cmd.has_navigate_params() {
            let p = cmd.navigate_params();
            if p.history_delta() < 0 {
                self.known_state_keys.borrow_mut().insert("sys.active_route".to_string());
                self.store.set_state("sys.active_route".to_string(), String::new());
            } else {
                let target = if p.has_screen_id_expr() {
                    let mut eval = self.build_ast_evaluator(event_value, row_locals);
                    eval.evaluate_view(p.screen_id_expr())
                        .map(|v| v.coerce_to_string())
                        .unwrap_or_default()
                } else {
                    p.screen_id().to_str().unwrap_or("").to_string()
                };
                if target.starts_with('/')
                    && !target.starts_with("/jsx/")
                    && !target.starts_with("/compose/")
                    && !target.starts_with("/flutter/")
                    && !target.starts_with("/swiftui/")
                {
                    self.known_state_keys.borrow_mut().insert("sys.active_route".to_string());
                    self.store.set_state("sys.active_route".to_string(), target);
                }
            }
        } else if cmd.has_set_locale_params() {
            let p = cmd.set_locale_params();
            let loc = if p.has_locale_expr() {
                let mut eval = self.build_ast_evaluator(event_value, row_locals);
                eval.evaluate_view(p.locale_expr())
                    .map(|v| v.coerce_to_string())
                    .unwrap_or_default()
            } else {
                p.locale().to_str().unwrap_or("").to_string()
            };
            let eff_loc = if loc.trim().is_empty() { "en".to_string() } else { loc };
            let dir = if eff_loc.starts_with("ar")
                || eff_loc.starts_with("he")
                || eff_loc.starts_with("fa")
                || eff_loc.starts_with("ur")
            {
                "rtl"
            } else {
                "ltr"
            };
            self.known_state_keys.borrow_mut().insert("sys.locale".to_string());
            self.known_state_keys.borrow_mut().insert("sys.dir".to_string());
            self.store.set_state("sys.locale".to_string(), eff_loc);
            self.store.set_state("sys.dir".to_string(), dir.to_string());
        } else if cmd.has_patch_entities_params() {
            use protobuf::Serialize as _;
            if let Ok(bytes) = cmd.patch_entities_params().to_owned().serialize() {
                let _ = self.store.apply_entity_patches(bytes, true);
            }
        } else if cmd.has_server_action_params() {
            let p = cmd.server_action_params();
            let url = if p.has_url_expr() {
                let mut eval = self.build_ast_evaluator(event_value, row_locals);
                eval.evaluate_view(p.url_expr()).map(|v| v.coerce_to_string()).unwrap_or_default()
            } else {
                p.url().to_str().unwrap_or("").to_string()
            };
            let error_key = p
                .error_state_key()
                .to_str()
                .unwrap_or("")
                .strip_prefix("state.")
                .unwrap_or(p.error_state_key().to_str().unwrap_or(""))
                .to_string();
            let rollback_id = p.rollback_id().to_str().unwrap_or("").to_string();
            let target_key =
                p.target_state_key().to_str().ok().filter(|s| !s.is_empty()).map(str::to_string);
            if let Some(bytes) = self.read_asset_bytes(&url) {
                if !error_key.is_empty() {
                    self.store.set_state(error_key, String::new());
                }
                let _ = self.store.apply_server_action_response(
                    Some("application/json".to_string()),
                    bytes,
                    target_key,
                    None,
                    true,
                );
                if !rollback_id.is_empty() {
                    let _ = self.store.commit_entity_mutation(rollback_id);
                }
                for sub in p.on_success() {
                    self.execute_command(sub, event_value, row_locals);
                }
            } else {
                if !error_key.is_empty() {
                    self.store.set_state(error_key, "HTTP 404".to_string());
                }
                if p.rollback_on_error() && !rollback_id.is_empty() {
                    let _ = self.store.rollback_entity_mutation(rollback_id);
                }
                for sub in p.on_error() {
                    self.execute_command(sub, event_value, row_locals);
                }
            }
        } else if cmd.has_dialog_params() {
            let p = cmd.dialog_params();
            for sub in p.on_confirm() {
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
            if let Some(parent_dir) = assets_dir.parent() {
                let parent_direct = parent_dir.join(rel);
                if parent_direct.is_file() {
                    return std::fs::read(parent_direct).ok();
                }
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

fn flush_state_changes(store: &StateStore, viewport: &Arc<AetherHostState>, engine: &AotEngine) {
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
    viewport: &Arc<AetherHostState>,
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

/// HTML labelable elements: `input` (every type), `button`, `select`, `meter`,
/// `progress` and their Aether node types.
fn is_labelable(t: NodeType) -> bool {
    matches!(
        t,
        NodeType::Input
            | NodeType::Checkbox
            | NodeType::RadioButton
            | NodeType::Switch
            | NodeType::Slider
            | NodeType::Picker
            | NodeType::DatePicker
            | NodeType::Button
            | NodeType::Progress
            | NodeType::SegmentedControl
    )
}

/// First labelable node in `root`'s subtree (pre-order), excluding `root` itself.
fn first_labelable_descendant(tree: &UpbNodeTree, root: NodeHandle) -> Option<NodeHandle> {
    let mut stack: Vec<NodeHandle> =
        (0..tree.child_count(root)).rev().map(|i| tree.child(root, i)).collect();
    while let Some(h) = stack.pop() {
        if h == INVALID_NODE_HANDLE {
            continue;
        }
        if tree.node(h).is_some_and(|n| is_labelable(n.r#type())) {
            return Some(h);
        }
        stack.extend((0..tree.child_count(h)).rev().map(|i| tree.child(h, i)));
    }
    None
}

fn find_node_by_id(tree: &UpbNodeTree, id: &str) -> Option<NodeHandle> {
    let mut stack = vec![tree.root()];
    while let Some(h) = stack.pop() {
        if h == INVALID_NODE_HANDLE {
            continue;
        }
        if tree.node(h).is_some_and(|n| n.id().to_str().unwrap_or("") == id) {
            return Some(h);
        }
        stack.extend((0..tree.child_count(h)).map(|i| tree.child(h, i)));
    }
    None
}

/// The control a click at `start` activates through an enclosing `<label>`, per the
/// HTML spec: the nearest ancestor-or-self `<label>`'s `for` target, else its first
/// labelable descendant. `None` when `start` is not inside a label, or when `start`
/// is itself inside a labelable control (that control handles its own clicks).
fn label_control_for(tree: &UpbNodeTree, start: NodeHandle) -> Option<NodeHandle> {
    let mut h = start;
    while h != INVALID_NODE_HANDLE {
        let node = tree.node(h)?;
        if is_labelable(node.r#type()) {
            return None;
        }
        if node.semantic_tag() == layout_rust_proto::SemanticTag::Label {
            let target_id = node.labels_node_id().to_str().unwrap_or("").trim();
            if !target_id.is_empty() {
                return find_node_by_id(tree, target_id);
            }
            return first_labelable_descendant(tree, h);
        }
        h = tree.parent(h);
    }
    None
}

/// The state keys holding a node's input value: its `input_state_key` and any
/// `value` / `text` binding to a plain state identifier, without the `state.` prefix.
fn input_value_state_keys(node: UINodeView<'_>) -> Vec<String> {
    let mut keys = Vec::new();
    let input_key = node.input_state_key().to_str().unwrap_or("");
    if !input_key.is_empty() {
        keys.push(input_key.strip_prefix("state.").unwrap_or(input_key).to_string());
    }
    for b in node.state_bindings() {
        let attr = aether_style_kv::effective_binding_key(b);
        if matches!(attr, "value" | "text" | "") && b.has_ast() {
            if let Some(state_key) = extract_ident_state_key(b.ast()) {
                let clean = state_key.strip_prefix("state.").unwrap_or(&state_key).to_string();
                if !keys.contains(&clean) {
                    keys.push(clean);
                }
            }
        }
    }
    keys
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
    let input_key = node.input_state_key().to_str().unwrap_or("");
    if !input_key.is_empty() {
        let clean = input_key.strip_prefix("state.").unwrap_or(input_key);
        if let Some(val) = store.get_state(clean.to_string()) {
            return matches!(val.trim(), "true" | "1");
        }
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
    if node.checked() {
        return true;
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

fn node_string_value(node: UINodeView<'_>, store: &StateStore) -> String {
    let input_key = node.input_state_key().to_str().unwrap_or("").trim();
    if !input_key.is_empty() {
        let clean = input_key.strip_prefix("state.").unwrap_or(input_key);
        if let Some(val) = store.get_state(clean.to_string()) {
            if !val.is_empty() {
                return val;
            }
        }
    }
    for b in node.state_bindings() {
        let attr = aether_style_kv::effective_binding_key(b);
        if matches!(attr, "value" | "selected" | "stateKey" | "state_key" | "") && b.has_ast() {
            if let Some(key) = extract_ident_state_key(b.ast()) {
                if let Some(val) = store.get_state(key) {
                    if !val.is_empty() {
                        return val;
                    }
                }
            }
        }
    }
    let tv = node.text_value().to_str().unwrap_or("").trim();
    if !tv.is_empty() {
        return tv.to_string();
    }
    for prop_key in ["value", "selected"] {
        if let Some(v) = node.component_props().get(prop_key) {
            if v.has_string_value() {
                let s = v.string_value().to_str().unwrap_or("").trim();
                if !s.is_empty() {
                    return s.to_string();
                }
            } else if v.has_int_value() {
                return v.int_value().to_string();
            } else if v.has_double_value() {
                return v.double_value().to_string();
            }
        }
    }
    for opt in node.select_options() {
        if opt.is_selected() {
            let v = opt.value().to_str().unwrap_or("").trim();
            let l = opt.label().to_str().unwrap_or("").trim();
            return if !v.is_empty() { v.to_string() } else { l.to_string() };
        }
    }
    String::new()
}

fn segmented_or_picker_options(
    node: UINodeView<'_>,
    tree: &UpbNodeTree,
    handle: NodeHandle,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for opt in node.select_options() {
        let label = opt.label().to_str().unwrap_or("").trim().to_string();
        let val = opt.value().to_str().unwrap_or("").trim();
        let value = if val.is_empty() { label.clone() } else { val.to_string() };
        if !label.is_empty() || !value.is_empty() {
            out.push((value, if label.is_empty() { val.to_string() } else { label }));
        }
    }
    if !out.is_empty() {
        return out;
    }
    let cc = tree.child_count(handle);
    for idx in 0..cc {
        let ch = tree.child(handle, idx);
        if ch == INVALID_NODE_HANDLE {
            continue;
        }
        if let Some(cn) = tree.node(ch) {
            if cn.r#type() == NodeType::Fallback {
                continue;
            }
            let lbl = tree
                .coalesced_text(ch)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    let s = cn.text_value().to_str().unwrap_or("").trim();
                    (!s.is_empty()).then(|| s.to_string())
                });
            if let Some(l) = lbl {
                out.push((l.clone(), l));
            }
        }
    }
    if !out.is_empty() {
        return out;
    }
    if let Some(opts_lv) = node.component_props().get("options") {
        if opts_lv.has_list_value() {
            for item in opts_lv.list_value().items() {
                if item.has_string_value() {
                    let s = item.string_value().to_str().unwrap_or("").trim().to_string();
                    if !s.is_empty() {
                        out.push((s.clone(), s));
                    }
                }
            }
        } else if opts_lv.has_string_value() {
            for part in opts_lv.string_value().to_str().unwrap_or("").split(',') {
                let s = part.trim().to_string();
                if !s.is_empty() {
                    out.push((s.clone(), s));
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Display-list replay onto tiny_skia::Pixmap
// ---------------------------------------------------------------------------

/// Band height, in pixels, for [`aligned_mean_similarity`].
const ALIGN_BAND_PX: u32 = 32;
/// How far, in pixels, one band may shift relative to the band above it.
const ALIGN_MAX_STEP_PX: i32 = 8;

/// Mean normalized RGBA similarity after aligning the render to the golden band by band.
///
/// The golden is cut into `ALIGN_BAND_PX`-tall horizontal bands. Each band is compared at
/// the vertical offset (within `±ALIGN_MAX_STEP_PX` of the previous band's offset, starting
/// from 0) that matches it best, so a height difference in an early card shifts the bands
/// below it without penalizing them, while content that is out of place by more than a
/// gradual drift still is. A render taller or shorter than the golden is penalized by the
/// height ratio, as the unaligned metric penalizes the uncovered rows. Pixels are
/// compared as in [`compare_pixmap_to_golden_with_diff`] (premultiplied alpha undone).
pub fn aligned_mean_similarity(rendered: &Pixmap, golden: &image::RgbaImage) -> f64 {
    let (rw, rh) = (rendered.width(), rendered.height());
    let (gw, gh) = (golden.width(), golden.height());
    if gw == 0 || gh == 0 || rw == 0 || rh == 0 {
        return 0.0;
    }
    let w = rw.max(gw);
    let r_data = rendered.data();
    let rendered_px = |x: u32, y: i64| -> [u8; 4] {
        if x >= rw || y < 0 || y >= i64::from(rh) {
            return [0, 0, 0, 0];
        }
        let idx = ((y as u32 * rw + x) * 4) as usize;
        let a = r_data[idx + 3];
        if a == 0 {
            return [0, 0, 0, 0];
        }
        let af = f32::from(a) / 255.0;
        let un = |c: u8| ((f32::from(c) / af).round().clamp(0.0, 255.0)) as u8;
        [un(r_data[idx]), un(r_data[idx + 1]), un(r_data[idx + 2]), a]
    };
    let golden_px = |x: u32, y: u32| -> [u8; 4] {
        if x < gw {
            golden.get_pixel(x, y).0
        } else {
            [0, 0, 0, 0]
        }
    };
    // Sum of normalized channel differences of golden rows `y0..y1` against the render
    // shifted down by `dy`.
    let band_diff = |y0: u32, y1: u32, dy: i32| -> f64 {
        let mut sum = 0.0;
        for y in y0..y1 {
            let ry = i64::from(y) + i64::from(dy);
            for x in 0..w {
                let r = rendered_px(x, ry);
                let g = golden_px(x, y);
                let d: u32 =
                    (0..4).map(|c| (i32::from(r[c]) - i32::from(g[c])).unsigned_abs()).sum();
                sum += f64::from(d) / (4.0 * 255.0);
            }
        }
        sum
    };
    let mut offset = 0_i32;
    let mut diff_sum = 0.0;
    let mut y0 = 0;
    while y0 < gh {
        let y1 = (y0 + ALIGN_BAND_PX).min(gh);
        let (best_dy, best) = (offset - ALIGN_MAX_STEP_PX..=offset + ALIGN_MAX_STEP_PX)
            .map(|dy| (dy, band_diff(y0, y1, dy)))
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.abs().cmp(&b.0.abs())))
            .unwrap_or((offset, 0.0));
        offset = best_dy;
        diff_sum += best;
        y0 = y1;
    }
    let band_sim = (1.0 - diff_sum / (f64::from(w) * f64::from(gh))).clamp(0.0, 1.0);
    let height_ratio = f64::from(rh.min(gh)) / f64::from(rh.max(gh));
    band_sim * height_ratio
}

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
            aligned_mean_similarity: aligned_mean_similarity(rendered, &golden_img),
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
/// The bundled fonts' directory, the optional font packs, and the packs whose scripts drew as
/// missing glyphs (see `aether fonts`).
pub use aether_client_core_shared::fast_text::{
    bundled_fonts_dir, installed_font_packs, take_missing_font_packs, FONTS_DIR_ENV, FONT_PACKS,
};

/// Set to `1` to render with system fonts when the bundled fonts are missing, like
/// `--allow-system-fonts` (text then measures differently from every client).
pub const ALLOW_SYSTEM_FONTS_ENV: &str = "AETHER_ALLOW_SYSTEM_FONTS";

/// Whether [`ALLOW_SYSTEM_FONTS_ENV`] is set to a true value.
pub fn system_fonts_allowed_by_env() -> bool {
    std::env::var(ALLOW_SYSTEM_FONTS_ENV)
        .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "yes" | "on"))
}

/// The error a font-backed tool (`tool`: render, fit, validate, ...) gives without the bundled
/// fonts: text would measure with one system face, so sizes, audits and pixels would be wrong.
pub fn fonts_missing_message(tool: &str) -> String {
    format!(
        "Bundled fonts not found, so {tool} would measure text with the wrong font. Reinstall \
         Aether (the release keeps them in lib/fonts next to bin/), point {FONTS_DIR_ENV} at a \
         directory holding them, or run the binary from its Bazel build output (it reads \
         <binary>.runfiles). To render with system fonts anyway, pass --allow-system-fonts or \
         set {ALLOW_SYSTEM_FONTS_ENV}=1."
    )
}

/// The note a tool appends when text in `packs`' scripts drew as missing glyphs.
pub fn missing_font_packs_note(packs: &[&str]) -> Option<String> {
    (!packs.is_empty()).then(|| {
        format!(
            "Note: some text needs fonts this install does not have ({}), so it drew as missing \
             glyphs and its measured sizes are wrong. Install them with `aether fonts install {}`.",
            packs.join(", "),
            packs.join(" ")
        )
    })
}
pub use render_audit::*;
pub use render_primitives::scene_primitives_json;
use render_scene::*;
pub use render_svg::generate_app_icon_assets;
use render_svg::*;

#[cfg(test)]
mod aligned_similarity_tests {
    use super::*;

    /// A 40px-wide page of `n` 24px-tall cards (each a distinct gray) separated by 16px white
    /// gaps, with `extra_px` added above every card after the first `after` cards.
    fn page(n: u32, extra_px: u32, after: u32) -> (Pixmap, image::RgbaImage) {
        let mut rows: Vec<[u8; 4]> = Vec::new();
        for i in 0..n {
            if i >= after {
                rows.extend(std::iter::repeat_n([255, 255, 255, 255], extra_px as usize));
            }
            let g = (40 + i * 25) as u8;
            rows.extend(std::iter::repeat_n([g, g, g, 255], 24));
            rows.extend(std::iter::repeat_n([255, 255, 255, 255], 16));
        }
        let h = rows.len() as u32;
        let mut pm = Pixmap::new(40, h).expect("pixmap");
        let mut img = image::RgbaImage::new(40, h);
        for (y, px) in rows.iter().enumerate() {
            for x in 0..40 {
                let idx = ((y as u32 * 40 + x) * 4) as usize;
                pm.data_mut()[idx..idx + 4].copy_from_slice(px);
                img.put_pixel(x, y as u32, image::Rgba(*px));
            }
        }
        (pm, img)
    }

    #[test]
    fn identical_pages_score_one() {
        let (pm, img) = page(8, 0, 0);
        assert!((aligned_mean_similarity(&pm, &img) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn gradual_drift_is_forgiven_but_height_change_still_costs() {
        let (_, golden) = page(8, 0, 0);
        // Every card from the third on sits 6px lower: a small accumulated shift.
        let (shifted, _) = page(8, 6, 2);
        let aligned = aligned_mean_similarity(&shifted, &golden);
        let height_ratio = f64::from(golden.height()) / f64::from(shifted.height());
        assert!(aligned > height_ratio - 0.01, "aligned {aligned} vs ratio {height_ratio}");
        assert!(aligned < 1.0, "a taller render is not a perfect match");
    }

    #[test]
    fn different_content_stays_low() {
        let (_, golden) = page(8, 0, 0);
        let mut other = Pixmap::new(golden.width(), golden.height()).expect("pixmap");
        other.fill(tiny_skia::Color::BLACK);
        assert!(aligned_mean_similarity(&other, &golden) < 0.5);
    }
}

#[cfg(test)]
mod scroll_step_tests {
    use super::*;

    const SRC: &str = r#"
export default function Feed() {
  const offset = useScrollOffset('feed');
  const progress = useScrollProgress('feed');
  return (
    <VStack>
      <Text style={{ opacity: 1 - offset / 200 }}>Header</Text>
      <Box style={{ opacity: progress }} />
      <ScrollView id="feed">
        <Text>Row</Text>
      </ScrollView>
    </VStack>
  );
}
"#;

    /// `scroll <id> <offset> [<extent>]` writes the clamped offset and progress (§13).
    #[test]
    fn scroll_step_writes_clamped_scroll_linked_state() {
        let pb = aether_compiler::compile_str(SRC).expect("compiles");
        let mut session =
            RenderSession::from_pb_bytes(&pb, RenderOptions::default()).expect("session");
        assert!(session.scroll_to("feed", 450.0, Some(300.0)).expect("scrolls"));
        assert_eq!(session.state_number("offset", -1.0), 300.0);
        assert_eq!(session.state_number("progress", -1.0), 1.0);
        assert!(session.scroll_to("*", -20.0, None).expect("scrolls"));
        assert_eq!(session.state_number("offset", -1.0), 0.0);
        assert!(!session.scroll_to("missing", 10.0, None).expect("no view"));
    }

    /// A collapsing header's scroll view (§13) is scrollable by id, and each step writes the
    /// collapsed fraction from the platform family's metrics; an enter-always header follows the
    /// delta between steps.
    #[test]
    fn scroll_step_writes_the_collapsed_fraction() {
        let src = |behavior: &str| {
            format!(
                r#"
export default function Inbox() {{
  const collapsed = useCollapsedFraction('inbox');
  return (
    <CollapsingHeader id="inbox" behavior="{behavior}">
      <AppBar><Text style={{{{ opacity: 1 - collapsed }}}}>Inbox</Text></AppBar>
      <ScrollView id="list"><Text>Row</Text></ScrollView>
    </CollapsingHeader>
  );
}}
"#
            )
        };
        let pb = aether_compiler::compile_str(&src("exitUntilCollapsed")).expect("compiles");
        let mut session =
            RenderSession::from_pb_bytes(&pb, RenderOptions::default()).expect("session");
        // Android metrics (152 / 64 dp): 44 dp of scroll is half the collapse.
        assert!(session.scroll_to("list", 44.0, None).expect("scrolls"));
        assert_eq!(session.state_number("collapsed", -1.0), 0.5);
        assert!(session.scroll_to("list", 500.0, None).expect("scrolls"));
        assert_eq!(session.state_number("collapsed", -1.0), 1.0);
        let apple = RenderOptions { platform: RenderPlatform::Ios, ..RenderOptions::default() };
        let mut session = RenderSession::from_pb_bytes(&pb, apple).expect("session");
        // iOS metrics (96 / 44 dp): 26 dp is half.
        assert!(session.scroll_to("list", 26.0, None).expect("scrolls"));
        assert_eq!(session.state_number("collapsed", -1.0), 0.5);

        let pb = aether_compiler::compile_str(&src("enterAlways")).expect("compiles");
        let mut session =
            RenderSession::from_pb_bytes(&pb, RenderOptions::default()).expect("session");
        assert!(session.scroll_to("list", 400.0, None).expect("scrolls"));
        assert_eq!(session.state_number("collapsed", -1.0), 1.0);
        // Back by 44 dp: a two-row bar comes back from its toolbar row by half.
        assert!(session.scroll_to("list", 356.0, None).expect("scrolls"));
        assert_eq!(session.state_number("collapsed", -1.0), 0.5);
    }
}
