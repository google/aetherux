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

//! Paint-style resolution for the flat-canvas path: turns one node's visual
//! style (background, gradient, border, corner radii, shadow, opacity,
//! clipping, image / SVG / progress content) into [`crate::flat_ops`] ops, in
//! Rust, matching what the Compose renderer draws for the same node.
//!
//! The scene builder (`flat_scene.rs`) walks an item subtree after layout and,
//! for every visible node, calls [`resolve_node_paint`] and then
//! [`NodePaint::emit_before_children`], recurses, and calls
//! [`NodePaint::emit_after_children`]. Leaf content (image slots, SVG paths,
//! progress bars) is emitted by [`NodePaint::emit_content`]; text is drawn by
//! the scene builder from FastText glyph runs.
//!
//! A style this module cannot reproduce returns [`Unsupported`]; the scene
//! builder then downgrades the item to Compose.
//!
//! The reference is the Android merged-modifier path
//! (`PerfFlags.mergedModifiers`). Kotlin references below are relative
//! to `client/android/compose/sdk/src/com/google/aetherux/render/`.
//!
//! Paint order for one node (AetherHost.kt:2716-3077,
//! AetherModifiers.kt:856 `drawAetherBeforeContent`, AetherModifiers.kt:961
//! `drawAetherAfterContent`):
//!
//! 1. opacity layer (`graphicsLayer`, outermost, bounds include the margin)
//! 2. box shadows, in list order
//! 3. overflow clip, when the node clips
//! 4. background color, then background gradient
//! 5. content (image, SVG, progress, button surface), then children
//! 6. border, then border sides
//! 7. end of the overflow clip
//! 8. outline
//! 9. end of the opacity layer
//!
//! Rounded shapes are emitted with radii already clamped the way Compose
//! (`CornerBasedShape.createOutline`) and then Skia (`SkRRect` CSS scaling)
//! clamp them, so a replayer can pass them to any rounded-rect primitive.

use std::cell::OnceCell;
use std::collections::HashMap;

use crate::expr_rust_proto::{constant::ConstantKindOneof, expr::ExprKindOneof, ExprView};
use crate::flat_ops::{
    FlatOpWriter, RadiiPx, RectPx, BORDER_DASHED, BORDER_DOTTED, BORDER_SOLID, GRADIENT_LINEAR,
    GRADIENT_RADIAL, ICON_FLAG_DEFAULT_TINT, ICON_FLAG_FILL_FILLED, ICON_FLAG_FILL_OUTLINE,
    ICON_FLAG_MIRROR_IN_RTL, ICON_FLAG_RTL, NO_RADII, SCALE_CONTAIN, SCALE_COVER, SCALE_FILL,
    SCALE_NONE, SCALE_SCALE_DOWN,
};
use crate::layout_rust_proto as lp;
use crate::token_resolver::CoreTokenResolver;
use crate::upb_node_tree::{
    NodeHandle, UpbNodeTree, INVALID_NODE_HANDLE, RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE,
    STYLE_MASK_BORDER, STYLE_MASK_RADIUS,
};

/// Resolves color tokens (`var(--...)` / token keys) to ARGB for the current
/// theme.
///
/// Only [`Self::color`] is required. The other methods let an implementation
/// reproduce the Android lookup order exactly (UpbTree.kt:1432
/// `resolveTokenKeyToColor`): viewport theme variables first, then the token
/// bundle, then the Aether color scheme (which this module applies itself).
pub trait ColorTokens {
    /// Resolves `key` for the light theme: theme variables, then tokens.
    fn color(&self, key: &str) -> Option<u32>;

    /// The viewport theme variable for `key`, parsed as a color. `Some` stops
    /// the lookup even when the value does not parse (it is then
    /// transparent), as on Android (UpbTree.kt:1440-1447).
    fn theme_color(&self, _key: &str) -> Option<u32> {
        None
    }

    /// The token bundle's color for `key`, trying the `.dark` variants first
    /// when `dark` (TokenResolver.kt:52 `resolveColor`).
    fn resolver_color(&self, key: &str, _dark: bool) -> Option<u32> {
        self.color(key)
    }

    /// A dimension token in dp: theme variables, then the token bundle
    /// (UpbTree.kt `resolveTokenKeyToDp`). The `space-N` and `sys-spacing-*`
    /// fallbacks are applied by this module for implementations that stop
    /// at the bundle ([`CoreColorTokens`] already includes them).
    fn dimension(&self, _key: &str) -> Option<f32> {
        None
    }
}

/// A [`ColorTokens`] with no tokens.
pub struct NoColorTokens;

impl ColorTokens for NoColorTokens {
    fn color(&self, _key: &str) -> Option<u32> {
        None
    }
}

/// [`ColorTokens`] backed by the core token bundle and the viewport's theme
/// variables, with the same candidate spellings as the Android client.
///
/// Typical use: hold `GLOBAL_TOKEN_RESOLVER.read()` and the viewport's
/// `active_theme` lock for the duration of one scene build and pass
/// references to both.
pub struct CoreColorTokens<'a> {
    resolver: &'a CoreTokenResolver,
    theme: Option<&'a HashMap<String, String>>,
}

impl<'a> CoreColorTokens<'a> {
    pub fn new(
        resolver: &'a CoreTokenResolver,
        theme: Option<&'a HashMap<String, String>>,
    ) -> Self {
        Self { resolver, theme }
    }

    /// Theme variable lookup under `key`, `--clean` and `clean`
    /// (UpbTree.kt:1440-1444).
    fn theme_var(&self, key: &str) -> Option<&'a str> {
        let theme = self.theme?;
        let clean = key.strip_prefix("--").unwrap_or(key);
        theme
            .get(key)
            .or_else(|| theme.get(&format!("--{clean}")))
            .or_else(|| theme.get(clean))
            .map(|s| s.as_str())
    }
}

impl ColorTokens for CoreColorTokens<'_> {
    fn color(&self, key: &str) -> Option<u32> {
        self.theme_color(key).or_else(|| self.resolver_color(key, false))
    }

    fn theme_color(&self, key: &str) -> Option<u32> {
        let value = self.theme_var(key)?;
        // PlatformAdapters.kt:274 `parseColor`: a `var()` inside a theme value
        // resolves through the light token bundle.
        Some(parse_platform_color(value, &|name| self.resolver_color(name, false)))
    }

    fn resolver_color(&self, key: &str, dark: bool) -> Option<u32> {
        if key.is_empty() {
            return None;
        }
        let theme = crate::token_resolver::TokenTheme {
            dark,
            high_contrast: crate::token_resolver::high_contrast_is_on(),
        };
        self.resolver.resolve_color_for(key, theme)
    }

    fn dimension(&self, key: &str) -> Option<f32> {
        // UpbTree.kt `resolveTokenKeyToDp`: theme variable, token bundle,
        // then the built-in spacing scale.
        crate::token_resolver::resolve_dimension_token_key(key, Some(self.resolver), self.theme)
    }
}

/// What paint resolution depends on besides the node.
pub struct PaintEnv<'a> {
    /// Device pixels per dp.
    pub density: f32,
    /// Whether the dark color scheme is active.
    pub dark: bool,
    pub colors: &'a dyn ColorTokens,
}

/// Why a node cannot be painted flat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported(pub &'static str);

/// Inline direction of a node, for logical corners, sides and margins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintDirection {
    Ltr,
    Rtl,
}

/// A `Theme.colorScheme` slot the flat painter reads: its token key and the SDK's default
/// light and dark colors when the token is absent (TokenResolver.kt `resolveColorScheme`,
/// Theme.kt `ColorScheme`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SchemeSlot {
    Primary,
    OnPrimary,
    Error,
    OnError,
    OnSurface,
    SurfaceContainer,
    Text,
    Border,
}

impl SchemeSlot {
    pub(super) fn spec(self) -> (&'static str, u32, u32) {
        match self {
            Self::Primary => ("color-primary", 0xFF0F172A, 0xFFF8FAFC),
            Self::OnPrimary => ("color-on-primary", 0xFFFFFFFF, 0xFF0F172A),
            Self::Error => ("color-error", 0xFFDC2626, 0xFFF87171),
            Self::OnError => ("color-on-error", 0xFFFFFFFF, 0xFF7F1D1D),
            Self::OnSurface => ("color-on-surface", 0xFF0F172A, 0xFFF8FAFC),
            Self::SurfaceContainer => ("color-surface-container", 0xFFF8FAFC, 0xFF1E293B),
            Self::Text => ("color-text", 0xFF0F172A, 0xFFF8FAFC),
            Self::Border => ("color-border", 0xFFE2E8F0, 0xFF1E293B),
        }
    }
}

/// The content color a button gives its label when the label has no color of its own (see
/// `Resolver::button_content_color`), or `None` when it gives none.
pub fn button_label_color(
    tree: &UpbNodeTree,
    button: NodeHandle,
    env: &PaintEnv<'_>,
) -> Option<u32> {
    let node = tree.node(button)?;
    if node.r#type() != layout_rust_proto::NodeType::Button {
        return None;
    }
    Resolver::new(env, tree, button, false).button_content_color(node)
}

/// `Color.LightGray`, the loading placeholder of an image
/// (ComponentRegistry.kt:1148).
pub(super) const IMAGE_PLACEHOLDER: u32 = 0xFFCCCCCC;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) enum AlphaMode {
    /// No opacity layer.
    #[default]
    None,
    /// `push_alpha` over the border box grown by these outsets (left, top,
    /// right, bottom; the margin), in pixels.
    Layer([f32; 4]),
}

/// A static 2D `transform` as Compose's `graphicsLayer` applies it (NodeStyleModifiers.kt): scale,
/// then rotation (clockwise degrees), about the border box's centre, then the translation (px,
/// plus `fx` / `fy` of the border box's width / height for a percentage `translate`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Transform2d {
    pub(super) tx: f32,
    pub(super) ty: f32,
    pub(super) fx: f32,
    pub(super) fy: f32,
    pub(super) sx: f32,
    pub(super) sy: f32,
    pub(super) rotate_deg: f32,
}

impl Transform2d {
    /// The `OP_PUSH_TRANSFORM_2D` matrix for border box `bb`.
    pub(crate) fn matrix(&self, bb: RectPx) -> [f32; 6] {
        let (cx, cy) = ((bb[0] + bb[2]) / 2.0, (bb[1] + bb[3]) / 2.0);
        let (sin, cos) = self.rotate_deg.to_radians().sin_cos();
        let (a, b, c, d) = (cos * self.sx, sin * self.sx, -sin * self.sy, cos * self.sy);
        let tx = self.tx + self.fx * (bb[2] - bb[0]);
        let ty = self.ty + self.fy * (bb[3] - bb[1]);
        [a, b, c, d, tx + cx - (a * cx + c * cy), ty + cy - (b * cx + d * cy)]
    }
}

/// Whether a `transform-origin` value is the default box centre (empty, `center`, `50% 50%`, ...).
pub(crate) fn transform_origin_is_center(origin: &str) -> bool {
    origin.split_whitespace().all(|w| w.eq_ignore_ascii_case("center") || w == "50%")
}

/// Maps `r` through matrix `m` and returns the bounding box of the result.
pub(crate) fn transform_rect_bounds(m: [f32; 6], r: RectPx) -> RectPx {
    let pt = |x: f32, y: f32| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
    let corners = [pt(r[0], r[1]), pt(r[2], r[1]), pt(r[2], r[3]), pt(r[0], r[3])];
    let mut out = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    for (x, y) in corners {
        out[0] = out[0].min(x);
        out[1] = out[1].min(y);
        out[2] = out[2].max(x);
        out[3] = out[3].max(y);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Shadow {
    pub(super) dx: f32,
    pub(super) dy: f32,
    pub(super) blur: f32,
    pub(super) spread: f32,
    pub(super) argb: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Gradient {
    pub(super) radial: bool,
    pub(super) angle_deg: f32,
    pub(super) stops: Vec<(f32, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Stroke {
    pub(super) width: f32,
    pub(super) argb: u32,
    /// A `flat_ops` `BORDER_*` style.
    pub(super) style: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Outline {
    pub(super) width: f32,
    pub(super) offset: f32,
    pub(super) argb: u32,
    pub(super) style: i32,
}

/// One SVG primitive in pixels relative to the content box origin.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum SvgOp {
    Fill { r: RectPx, radius: f32, argb: u32 },
    Stroke { r: RectPx, radius: f32, width: f32, argb: u32 },
    Path { d: String, fill: u32, stroke: u32, width: f32 },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) enum Content {
    #[default]
    None,
    Image {
        url: String,
        scale: i32,
    },
    Svg(Vec<SvgOp>),
    Progress {
        fraction: f32,
        rtl: bool,
        /// The value bar's color.
        indicator: u32,
        track: u32,
    },
    Button {
        /// Uniform corner radius in pixels, or `None` for the pill shape.
        radius: Option<f32>,
        container: u32,
        border: Option<(f32, u32)>,
    },
    /// An `ICON` the host draws (`OP_DRAW_ICON_SLOT`, `flat_icon.rs`).
    Icon {
        name: String,
        tint: u32,
        /// `ICON_FLAG_*`.
        flags: i32,
        /// CSS font weight, 0 when unset.
        weight: i32,
        point_size_px: f32,
    },
}

/// The resolved visual style of one node.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodePaint {
    /// Opacity of the node's layer, `1.0` when it has none.
    pub(super) alpha: f32,
    pub(super) alpha_mode: AlphaMode,
    pub(super) shadows: Vec<Shadow>,
    /// A static `transform` (not headless, no skew, origin at the box centre).
    pub(super) transform: Option<Transform2d>,
    /// `text-shadow` layers of a TEXT node's glyphs (`spread` unused), first on top.
    pub(super) text_shadows: Vec<Shadow>,
    /// Unclamped corner radii in pixels (tl, tr, br, bl), `None` for a
    /// rectangle. A percentage radius adds `radii_frac` on top.
    pub(super) radii: Option<RadiiPx>,
    /// Percentage corner radii (tl, tr, br, bl) as fractions of the border box's shorter side,
    /// added to `radii` once the box is known. Compose `CornerSize(percent)` resolves the same
    /// way, so `50%` on a square is a circle (CSS would draw elliptical corners on a
    /// non-square box; the flat ops draw circular arcs).
    pub(super) radii_frac: [f32; 4],
    pub(super) background: u32,
    pub(super) gradient: Option<Gradient>,
    pub(super) border: Option<Stroke>,
    /// Top, right, bottom, left.
    pub(super) sides: [Option<Stroke>; 4],
    pub(super) outline: Option<Outline>,
    pub(super) clip: bool,
    pub(super) content: Content,
    pub(super) density: f32,
    /// Translation offset `[dx_px, dy_px]` emitted in headless mode.
    pub(super) translate: [f32; 2],
    /// Percentage part of the headless translation, as fractions of the border box's width and
    /// height (CSS `translate(-50%, -50%)`), added to `translate` once the box is known.
    pub(super) translate_frac: [f32; 2],
    /// Whether this paint was resolved in headless full-screen mode.
    pub(super) headless: bool,
}

/// State carried from [`NodePaint::emit_before_children`] to
/// [`NodePaint::emit_after_children`] (which pushes are open).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PaintScope {
    pub pushed_transform: bool,
    pub pushed_translate: bool,
    pub pushed_alpha: bool,
    pub pushed_clip: bool,
}

/// Resolves `handle`'s paint style. The inline direction is read from the
/// tree (`LayoutStyle.layout_direction` on the node or an ancestor, else
/// `UIScreen.layout_direction`, else LTR); see
/// [`resolve_node_paint_with_direction`] to pass it explicitly.
pub fn resolve_node_paint(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    env: &PaintEnv<'_>,
) -> Result<NodePaint, Unsupported> {
    resolve_node_paint_with_direction(tree, handle, env, None)
}

/// [`resolve_node_paint`] with the item's inline direction supplied by the
/// caller (for example the server's resolved root direction, which is not in
/// the tree). `None` reads it from the tree.
pub fn resolve_node_paint_with_direction(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    env: &PaintEnv<'_>,
    direction: Option<PaintDirection>,
) -> Result<NodePaint, Unsupported> {
    resolve_node_paint_pressed(tree, handle, env, direction, false)
}

/// [`resolve_node_paint_with_direction`] for a node that is drawn pressed
/// when `pressed` is true: its `active_style` overrides the background,
/// opacity, border and uniform corner radius (AetherHost.kt:4076-4127).
/// A node without an active style paints as usual. The active text color is
/// not part of the node's paint; see [`active_text_color`].
pub fn resolve_node_paint_pressed(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    env: &PaintEnv<'_>,
    direction: Option<PaintDirection>,
    pressed: bool,
) -> Result<NodePaint, Unsupported> {
    let node = tree.node(handle).ok_or(Unsupported("invalid node handle"))?;
    let r = Resolver::new(env, tree, handle, pressed);
    if let Some(d) = direction {
        let _ = r.direction.set(Some(d));
    }
    r.resolve(node)
}

/// [`resolve_node_paint_pressed`] for headless full-screen scene builds:
/// accepts container node types (`SCROLL_VIEW`, `SCREEN`, `ROUTER`, `ROUTE`,
/// `LAZY_VIEW`, `SUSPENSE`, `ERROR_BOUNDARY`, `FALLBACK`) and emits
/// `OP_PUSH_TRANSLATE` / `OP_POP_TRANSLATE` for pure `translate_x` /
/// `translate_y` transforms.
pub fn resolve_node_paint_headless(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    env: &PaintEnv<'_>,
    direction: Option<PaintDirection>,
    pressed: bool,
) -> Result<NodePaint, Unsupported> {
    let node = tree.node(handle).ok_or(Unsupported("invalid node handle"))?;
    let mut r = Resolver::new(env, tree, handle, pressed);
    r.headless = true;
    if let Some(d) = direction {
        let _ = r.direction.set(Some(d));
    }
    r.resolve(node)
}

/// Handle of `handle`'s active style when the node has one, else
/// [`INVALID_NODE_HANDLE`]. Kotlin reads the active style only when
/// `RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE` is set (AetherHost.kt:4042).
pub fn active_style_of(tree: &UpbNodeTree, handle: NodeHandle) -> NodeHandle {
    if tree.render_flags(handle) & RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE == 0 {
        return INVALID_NODE_HANDLE;
    }
    tree.active_style(handle)
}

/// The text color `handle`'s active style provides to its subtree while it is
/// pressed (UpbTree.kt:2368 `textColorVal` on the active style, provided as
/// `LocalInteractionTextColor`), or `None`.
pub fn active_text_color(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    env: &PaintEnv<'_>,
) -> Option<u32> {
    let active = active_style_of(tree, handle);
    if active == INVALID_NODE_HANDLE {
        return None;
    }
    Resolver::new(env, tree, active, false).text_color()
}

/// A text node's own resolved text color (UpbTree.kt:2368 `textColorVal`),
/// or `None` when it has none and therefore inherits an interaction color
/// (ComponentRegistry.kt:5849-5863).
pub fn own_text_color(tree: &UpbNodeTree, handle: NodeHandle, env: &PaintEnv<'_>) -> Option<u32> {
    Resolver::new(env, tree, handle, false).text_color()
}

impl NodePaint {
    /// The TEXT node's `text-shadow` layers (`OP_PUSH_TEXT_SHADOW`), first on top.
    pub(crate) fn text_shadows(&self) -> &[Shadow] {
        &self.text_shadows
    }

    /// Whether the node is drawn at opacity 0, so nothing it or its subtree
    /// paints is visible.
    pub fn is_invisible(&self) -> bool {
        matches!(self.alpha_mode, AlphaMode::Layer(_)) && self.alpha <= 0.0
    }

    /// Opacity of the node's layer (`1.0` when there is none or it was folded
    /// into the node's colors).
    pub fn alpha(&self) -> f32 {
        match self.alpha_mode {
            AlphaMode::Layer(_) => self.alpha,
            AlphaMode::None => 1.0,
        }
    }

    /// Tints an `ICON`'s glyph with `argb` (an interaction color it takes from a pressed
    /// ancestor or its button, `LocalInteractionTextColor`). No-op for other content.
    pub fn set_icon_tint(&mut self, argb: u32) {
        if let Content::Icon { tint, flags, .. } = &mut self.content {
            *tint = argb;
            *flags &= !ICON_FLAG_DEFAULT_TINT;
        }
    }

    /// Whether the node clips its content and children.
    pub fn clips(&self) -> bool {
        self.clip
    }

    /// Corner radii for a box of `r`, clamped as Compose and Skia do.
    pub fn radii_for(&self, r: RectPx) -> RadiiPx {
        let (w, h) = (r[2] - r[0], r[3] - r[1]);
        match self.unclamped_radii(w, h) {
            Some(radii) => clamp_radii(radii, w, h),
            None => NO_RADII,
        }
    }

    /// `radii` with the percentage corners resolved against a `w` x `h` border box, unclamped.
    fn unclamped_radii(&self, w: f32, h: f32) -> Option<RadiiPx> {
        let side = w.min(h).max(0.0);
        self.radii.map(|r| std::array::from_fn(|i| r[i] + self.radii_frac[i] * side))
    }

    /// Emits what is drawn under the children: shadow, opacity layer,
    /// background or gradient, and the overflow clip. `border_box` is the
    /// node's border box in item pixels.
    pub fn emit_before_children(&self, w: &mut FlatOpWriter, border_box: RectPx) -> PaintScope {
        let mut scope = PaintScope::default();
        // The graphicsLayer transform wraps everything the node draws, children included.
        if let Some(t) = self.transform {
            w.push_transform_2d(t.matrix(border_box));
            scope.pushed_transform = true;
        }
        let (bw, bh) = (border_box[2] - border_box[0], border_box[3] - border_box[1]);
        let translate = [
            self.translate[0] + self.translate_frac[0] * bw,
            self.translate[1] + self.translate_frac[1] * bh,
        ];
        if translate != [0.0, 0.0] {
            w.push_translate(translate[0], translate[1]);
            scope.pushed_translate = true;
        }
        // AetherHost.kt:2744: the graphicsLayer is outside the margin.
        if let AlphaMode::Layer(o) = self.alpha_mode {
            let bb = border_box;
            w.push_alpha([bb[0] - o[0], bb[1] - o[1], bb[2] + o[2], bb[3] + o[3]], self.alpha);
            scope.pushed_alpha = true;
        }
        let radii = self.radii_for(border_box);
        for s in &self.shadows {
            self.emit_shadow(w, border_box, s);
        }
        // AetherHost.kt:3036-3057: clip(shape) or clipToBounds, inside
        // the shadows and outline.
        if self.clip {
            w.push_clip_rrect(border_box, radii);
            scope.pushed_clip = true;
        }
        if bw > 0.0 && bh > 0.0 {
            // AetherModifiers.kt:906-958.
            if alpha_of(self.background) != 0 {
                w.draw_rrect(border_box, radii, self.background);
            }
            if let Some(g) = &self.gradient {
                w.draw_gradient(
                    border_box,
                    radii,
                    if g.radial { GRADIENT_RADIAL } else { GRADIENT_LINEAR },
                    gradient_geometry(g, border_box),
                    &g.stops,
                );
            }
        }
        scope
    }

    /// Emits the node's own content between background and children: image
    /// slot, SVG path, progress track and indicator. No-op for containers and
    /// text.
    pub fn emit_content(
        &self,
        w: &mut FlatOpWriter,
        _tree: &UpbNodeTree,
        handle: NodeHandle,
        content_box: RectPx,
    ) {
        let cb = content_box;
        let (cw, ch) = (cb[2] - cb[0], cb[3] - cb[1]);
        match &self.content {
            Content::None => {}
            Content::Image { url, scale } => {
                // ComponentRegistry.kt:1115-1163. A rounded image is clipped by
                // the node clip (AetherHost.kt:2920), so the slot is square.
                w.draw_image_slot(cb, NO_RADII, url, *scale, IMAGE_PLACEHOLDER, handle);
            }
            Content::Svg(ops) => {
                // ComponentRegistry.kt:2738: the Canvas draws SVG units as raw
                // pixels at the content-box origin, without viewBox scaling or
                // clipping. The path op therefore gets an identity mapping.
                let (vw, vh) = (cw.max(1.0), ch.max(1.0));
                let path_rect = [cb[0], cb[1], cb[0] + vw, cb[1] + vh];
                let vb = if self.headless {
                    _tree
                        .node(handle)
                        .and_then(|n| n.has_svg_element().then(|| n.svg_element()))
                        .and_then(|el| el.view_box().to_str().ok())
                        .and_then(|s| {
                            let nums: Vec<f32> = s
                                .split(|c: char| c == ',' || c.is_ascii_whitespace())
                                .filter(|p| !p.is_empty())
                                .filter_map(|p| p.parse::<f32>().ok())
                                .collect();
                            if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
                                Some([nums[0], nums[1], nums[2], nums[3]])
                            } else {
                                None
                            }
                        })
                        .unwrap_or([0.0, 0.0, vw, vh])
                } else {
                    [0.0, 0.0, vw, vh]
                };
                let sx = if vb[2] > 0.0 { vw / vb[2] } else { 1.0 };
                let sy = if vb[3] > 0.0 { vh / vb[3] } else { 1.0 };
                let map_rect = |r: RectPx| -> RectPx {
                    if self.headless {
                        [
                            cb[0] + (r[0] - vb[0]) * sx,
                            cb[1] + (r[1] - vb[1]) * sy,
                            cb[0] + (r[2] - vb[0]) * sx,
                            cb[1] + (r[3] - vb[1]) * sy,
                        ]
                    } else {
                        offset_rect(r, cb)
                    }
                };
                let scale_s = if self.headless { sx.min(sy) } else { 1.0 };
                for op in ops {
                    match op {
                        SvgOp::Fill { r, radius, argb } => {
                            w.draw_rrect(map_rect(*r), [*radius * scale_s; 4], *argb)
                        }
                        SvgOp::Stroke { r, radius, width, argb } => w.draw_border(
                            map_rect(*r),
                            [*radius * scale_s; 4],
                            *width * scale_s,
                            *argb,
                            BORDER_SOLID,
                        ),
                        SvgOp::Path { d, fill, stroke, width } => {
                            w.draw_svg_path(path_rect, vb, d, *fill, *stroke, *width * scale_s)
                        }
                    }
                }
            }
            Content::Progress { fraction, rtl, indicator, track } => {
                for (r, radius, argb) in
                    progress_ops(*fraction, cw, ch, self.density, *indicator, *track)
                {
                    let r = if *rtl { [cw - r[2], r[1], cw - r[0], r[3]] } else { r };
                    w.draw_rrect(offset_rect(r, cb), [radius; 4], argb);
                }
            }
            Content::Icon { name, tint, flags, weight, point_size_px } => {
                // `iconBuilder` / `IconNodeView`: nothing is drawn for an empty name.
                if !name.trim().is_empty() && cw > 0.0 && ch > 0.0 {
                    w.draw_icon_slot(cb, name, *tint, *flags, *weight, *point_size_px);
                }
            }
            Content::Button { radius, container, border } => {
                // M3 Surface (Button.kt): background(color, shape), then
                // border(BorderStroke, shape), on the content box.
                if cw <= 0.0 || ch <= 0.0 {
                    return;
                }
                let r = radius.unwrap_or(cw.min(ch) / 2.0);
                let radii = clamp_radii([r; 4], cw, ch);
                if alpha_of(*container) != 0 {
                    w.draw_rrect(cb, radii, *container);
                }
                if let Some((sw, argb)) = border {
                    if alpha_of(*argb) != 0 {
                        w.draw_border(cb, radii, *sw, *argb, BORDER_SOLID);
                    }
                }
            }
        }
    }

    /// Closes what [`Self::emit_before_children`] opened and draws the border
    /// over the children.
    pub fn emit_after_children(&self, w: &mut FlatOpWriter, border_box: RectPx, scope: PaintScope) {
        let bb = border_box;
        let (bw, bh) = (bb[2] - bb[0], bb[3] - bb[1]);
        let radii = self.radii_for(bb);
        // AetherModifiers.kt:969-1005. The op strokes `width / 2` inside the
        // box with every positive radius reduced by `width / 2` (never below
        // zero), as `RoundRect.adjustRadii(inner, -half)` does.
        if let Some(b) = self.border {
            if b.width > 0.0 && bw > 0.0 && bh > 0.0 && alpha_of(b.argb) != 0 {
                w.draw_border(bb, radii, b.width, b.argb, b.style);
            }
        }
        // AetherModifiers.kt:1007-1060: full-length lines with butt caps, no
        // radius, in the order top, right, bottom, left.
        for (i, side) in self.sides.iter().enumerate() {
            if let Some(s) = side {
                emit_side(w, bb, i, s);
            }
        }
        if scope.pushed_clip {
            w.pop_clip();
        }
        // AetherModifiers.kt:1062-1100: the stroke is centered `offset +
        // width / 2` outside the box, with positive radii grown by the same
        // amount. The op takes the outer edge, so both grow by another
        // `width / 2`.
        if let Some(o) = self.outline {
            let expand = o.offset + o.width / 2.0;
            if bw + 2.0 * expand > 0.0 && bh + 2.0 * expand > 0.0 && alpha_of(o.argb) != 0 {
                let e = expand + o.width / 2.0;
                let outer = [bb[0] - e, bb[1] - e, bb[2] + e, bb[3] + e];
                let grown =
                    radii
                        .map(|r| if r > 0.0 { (r + expand).max(0.0) + o.width / 2.0 } else { 0.0 });
                w.draw_border(outer, grown, o.width, o.argb, o.style);
            }
        }
        if scope.pushed_alpha {
            w.pop_alpha();
        }
        if scope.pushed_translate {
            w.pop_translate();
        }
        if scope.pushed_transform {
            w.pop_transform_2d();
        }
    }

    /// The node's static transform matrix for border box `bb`, if it has one.
    pub(crate) fn transform_matrix(&self, bb: RectPx) -> Option<[f32; 6]> {
        self.transform.map(|t| t.matrix(bb))
    }

    fn emit_shadow(&self, w: &mut FlatOpWriter, bb: RectPx, s: &Shadow) {
        if alpha_of(s.argb) == 0 {
            return;
        }
        // AetherModifiers.kt `drawAetherBeforeContent`: the shape is
        // re-outlined for the spread size (so radii re-clamp for it) and
        // filled with a paint whose color is the shadow color and whose shadow
        // layer is `setShadowLayer(blur, dx, dy, color)`, outside the box only
        // (the box is clipped out, as CSS draws no outer shadow under it). The
        // op records the spread so replayers can recover the box.
        let sw = (bb[2] - bb[0] + 2.0 * s.spread).max(0.0);
        let sh = (bb[3] - bb[1] + 2.0 * s.spread).max(0.0);
        if sw <= 0.0 || sh <= 0.0 {
            return;
        }
        let r = [bb[0] - s.spread, bb[1] - s.spread, bb[0] - s.spread + sw, bb[1] - s.spread + sh];
        // A percentage radius resolves against the border box, as CSS does, before the spread.
        let radii = match self.unclamped_radii(bb[2] - bb[0], bb[3] - bb[1]) {
            Some(radii) => clamp_radii(radii, sw, sh),
            None => NO_RADII,
        };
        w.draw_box_shadow(r, radii, s.dx, s.dy, s.blur, s.spread, s.argb);
    }
}

pub(super) fn emit_side(w: &mut FlatOpWriter, bb: RectPx, side: usize, s: &Stroke) {
    let sw = s.width;
    if sw <= 0.0 || alpha_of(s.argb) == 0 {
        return;
    }
    let [l, t, r, b] = bb;
    // Line extent along its axis and the rect of a span [a0, a1] of it.
    let (len, span): (f32, Box<dyn Fn(f32, f32) -> RectPx>) = match side {
        0 => (r - l, Box::new(move |a0, a1| [l + a0, t, l + a1, t + sw])),
        1 => (b - t, Box::new(move |a0, a1| [r - sw, t + a0, r, t + a1])),
        2 => (r - l, Box::new(move |a0, a1| [l + a0, b - sw, l + a1, b])),
        _ => (b - t, Box::new(move |a0, a1| [l, t + a0, l + sw, t + a1])),
    };
    if len <= 0.0 {
        return;
    }
    if s.style == BORDER_DASHED {
        // AetherModifiers.kt:311-316: 3w on, 3w off from the line start.
        let mut a = 0.0;
        while a < len {
            w.draw_rect(span(a, (a + 3.0 * sw).min(len)), s.argb);
            a += 6.0 * sw;
        }
    } else {
        w.draw_rect(span(0.0, len), s.argb);
    }
}

pub(super) fn offset_rect(r: RectPx, origin: RectPx) -> RectPx {
    [r[0] + origin[0], r[1] + origin[1], r[2] + origin[0], r[3] + origin[1]]
}

pub(super) fn alpha_of(argb: u32) -> u32 {
    argb >> 24
}

pub(super) fn with_alpha(argb: u32, alpha: f32) -> u32 {
    let a = ((alpha_of(argb) as f32) * alpha).round().clamp(0.0, 255.0) as u32;
    (a << 24) | (argb & 0x00FF_FFFF)
}

/// GradientBrush.kt:42-64: CSS geometry. Linear: the line through the center
/// at `angle_deg` (0 = bottom to top), long enough to reach the corners.
/// Radial: centered, radius to the farthest corner.
pub(super) fn gradient_geometry(g: &Gradient, bb: RectPx) -> [f32; 4] {
    let (w, h) = (bb[2] - bb[0], bb[3] - bb[1]);
    let (cx, cy) = (bb[0] + w / 2.0, bb[1] + h / 2.0);
    if g.radial {
        return [cx, cy, w.hypot(h) / 2.0, 0.0];
    }
    let a = (g.angle_deg as f64).to_radians();
    let dx = a.sin() as f32;
    let dy = -(a.cos() as f32);
    let half = ((w * dx).abs() + (h * dy).abs()) / 2.0;
    [cx - dx * half, cy - dy * half, cx + dx * half, cy + dy * half]
}

/// Clamps radii (tl, tr, br, bl) for a `w` x `h` box: first as
/// `CornerBasedShape.createOutline` does (each vertical pair scaled to fit
/// the smaller dimension), then as Skia's `SkRRect` does (one factor for all
/// corners so every side fits).
pub(super) fn clamp_radii(radii: RadiiPx, w: f32, h: f32) -> RadiiPx {
    if w <= 0.0 || h <= 0.0 {
        return NO_RADII;
    }
    let [mut tl, mut tr, mut br, mut bl] = radii.map(|r| r.max(0.0));
    let m = w.min(h);
    if tl + bl > m {
        let s = m / (tl + bl);
        tl *= s;
        bl *= s;
    }
    if tr + br > m {
        let s = m / (tr + br);
        tr *= s;
        br *= s;
    }
    let mut scale = 1.0f32;
    for (len, a, b) in [(w, tl, tr), (h, tr, br), (w, br, bl), (h, bl, tl)] {
        if a + b > len {
            scale = scale.min(len / (a + b));
        }
    }
    if scale < 1.0 {
        [tl * scale, tr * scale, br * scale, bl * scale]
    } else {
        [tl, tr, br, bl]
    }
}

/// M3 `LinearProgressIndicator` (material3 1.5.0-beta01, ProgressIndicator.kt
/// lines 139-186 and 397-434) with round caps, `gapSize = 0.dp` and no stop indicator, as
/// FormComponents.kt `LinearProgress` draws it (web's flat `<progress>` bar), in the theme's
/// colors: the value in `indicator`, the rest in `track`, for a `w` x `h` canvas in LTR. Returns
/// (rect, corner radius, color) in canvas pixels.
pub(super) fn progress_ops(
    p: f32,
    w: f32,
    h: f32,
    _density: f32,
    indicator: u32,
    track: u32,
) -> Vec<(RectPx, f32, u32)> {
    let mut out = Vec::new();
    if w <= 0.0 || h <= 0.0 {
        return out;
    }
    // "If there isn't enough space to draw the stroke caps, fall back to
    // StrokeCap.Butt."
    let butt = h > w;
    // M3 widens the gap by the stroke width for round caps, so a zero gap leaves the two caps
    // just touching.
    let gap = if butt { 0.0 } else { h };
    let gap_frac = gap / w;
    let mut line = |s: f32, e: f32, argb: u32| {
        let (x0, x1) = (s * w, e * w);
        if butt {
            if x1 > x0 {
                out.push(([x0, 0.0, x1, h], 0.0, argb));
            }
        } else {
            let cap = h / 2.0;
            let (x0, x1) = (x0.clamp(cap, w - cap), x1.clamp(cap, w - cap));
            if (e - s).abs() > 0.0 {
                out.push(([x0 - cap, 0.0, x1 + cap, h], cap, argb));
            }
        }
    };
    let track_start = p + p.min(gap_frac);
    if track_start <= 1.0 {
        line(track_start, 1.0, track);
    }
    line(0.0, p, indicator);
    out
}

/// `#rgb`, `#rrggbb` (opaque) or `#aarrggbb`.
pub(super) fn parse_hex(s: &str) -> Option<u32> {
    let hex = s.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => {
            let v = u32::from_str_radix(hex, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xF, (v >> 4) & 0xF, v & 0xF);
            Some(0xFF00_0000 | ((r * 0x11) << 16) | ((g * 0x11) << 8) | (b * 0x11))
        }
        6 => Some(0xFF00_0000 | u32::from_str_radix(hex, 16).ok()?),
        8 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
    }
}

/// Splits the inside of `var(...)` into the name and the optional fallback.
pub(super) fn split_var(s: &str) -> Option<(&str, Option<&str>)> {
    let inner = s.strip_prefix("var(")?;
    let inner = inner.strip_suffix(')').unwrap_or(inner).trim();
    Some(match inner.find(',') {
        Some(i) => {
            let fb = inner[i + 1..].trim();
            (inner[..i].trim(), if fb.is_empty() { None } else { Some(fb) })
        }
        None => (inner, None),
    })
}

/// PlatformAdapters.kt:274 `parseColor`: `var(name[, fallback])` through
/// `var_lookup`, then the fallback; hex colors; anything else transparent.
pub(super) fn parse_platform_color(s: &str, var_lookup: &dyn Fn(&str) -> Option<u32>) -> u32 {
    let s = s.trim();
    if let Some((name, fb)) = split_var(s) {
        if let Some(c) = var_lookup(name) {
            return c;
        }
        return fb.map(|fb| parse_platform_color(fb, var_lookup)).unwrap_or(0);
    }
    parse_hex(s).unwrap_or(0)
}

/// PlatformAdapters.kt:474 `resolveContentScale`.
pub(super) fn content_scale(mode: &str) -> i32 {
    let norm: String =
        mode.chars().filter(|c| *c != '-' && *c != '_').collect::<String>().to_ascii_lowercase();
    match norm.as_str() {
        "cover" | "crop" | "aspectfill" | "centercrop" => SCALE_COVER,
        "contain" | "fit" | "aspectfit" | "centerinside" => SCALE_CONTAIN,
        "fill" | "scaletofill" => SCALE_FILL,
        "inside" => SCALE_SCALE_DOWN,
        "none" => SCALE_NONE,
        _ => SCALE_CONTAIN,
    }
}

pub(super) fn wire_border_style(style: i32) -> i32 {
    // AetherModifiers.kt:300-324: wire DASHED = 2, DOTTED = 3, anything else
    // strokes solid.
    match style {
        2 => BORDER_DASHED,
        3 => BORDER_DOTTED,
        _ => BORDER_SOLID,
    }
}

/// A constant SVG expression value.
pub(super) enum ConstVal<'a> {
    Num(f64),
    Str(&'a str),
    Other,
}

pub(super) fn const_of<'a>(expr: ExprView<'a>) -> Result<ConstVal<'a>, Unsupported> {
    match expr.expr_kind() {
        ExprKindOneof::ConstExpr(c) => Ok(match c.constant_kind() {
            ConstantKindOneof::DoubleValue(d) => ConstVal::Num(d),
            ConstantKindOneof::Int64Value(i) => ConstVal::Num(i as f64),
            ConstantKindOneof::StringValue(s) => ConstVal::Str(s.to_str().unwrap_or("")),
            _ => ConstVal::Other,
        }),
        // ComponentRegistry.kt:2540-2543: anything else reads live state.
        _ => Err(Unsupported("svg attribute bound to state")),
    }
}

#[path = "flat_paint_resolver.rs"]
mod flat_paint_resolver;
#[cfg(test)]
#[path = "flat_paint_tests.rs"]
mod tests;

use flat_paint_resolver::*;
