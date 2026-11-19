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

//! Node paint style resolver (`Resolver`) for the flat-canvas path.

use super::*;

pub(super) struct Resolver<'e, 'a, 't> {
    pub(super) env: &'e PaintEnv<'a>,
    pub(super) tree: &'t UpbNodeTree,
    pub(super) handle: NodeHandle,
    /// `Some(None)` when the direction is AUTO and therefore unknown here.
    pub(super) direction: OnceCell<Option<PaintDirection>>,
    /// Whether the node is drawn with its active style.
    pub(super) pressed: bool,
    /// Whether headless container node types and translations are enabled.
    pub(super) headless: bool,
}

impl<'e, 'a, 't> Resolver<'e, 'a, 't> {
    pub(super) fn new(
        env: &'e PaintEnv<'a>,
        tree: &'t UpbNodeTree,
        handle: NodeHandle,
        pressed: bool,
    ) -> Self {
        Self { env, tree, handle, direction: OnceCell::new(), pressed, headless: false }
    }
}

impl Resolver<'_, '_, '_> {
    /// The node's inline direction, or `Unsupported` when it is AUTO.
    pub(super) fn direction(&self) -> Result<PaintDirection, Unsupported> {
        let d = *self.direction.get_or_init(|| {
            let mut h = self.handle;
            while h != INVALID_NODE_HANDLE {
                if let Some(ls) = self.tree.style(h) {
                    match i32::from(ls.layout_direction()) {
                        1 => return Some(PaintDirection::Ltr),
                        2 => return Some(PaintDirection::Rtl),
                        3 => return None,
                        _ => {}
                    }
                }
                h = self.tree.parent(h);
            }
            match i32::from(self.tree.screen().layout_direction()) {
                2 => Some(PaintDirection::Rtl),
                3 => None,
                _ => Some(PaintDirection::Ltr),
            }
        });
        d.ok_or(Unsupported("direction-dependent style under dir=auto"))
    }

    fn px(&self, dp: f32) -> f32 {
        dp * self.env.density
    }

    /// UpbTree.kt `resolveTokenKeyToColor`.
    fn token_color(&self, key: &str, dark: bool) -> Option<u32> {
        if key.is_empty() {
            return None;
        }
        let colors = self.env.colors;
        colors.theme_color(key).or_else(|| colors.resolver_color(key, dark))
    }

    /// A `Theme.colorScheme` slot (`TokenResolver.resolveColorScheme`): token `key` in the
    /// active scheme, else the SDK's default scheme color for it.
    pub(super) fn scheme_color(&self, slot: SchemeSlot) -> u32 {
        let (key, light, dark) = slot.spec();
        self.token_color(key, self.env.dark).unwrap_or(if self.env.dark { dark } else { light })
    }

    /// The app's `--button-<variant>-<slot>` role token (`button.secondary.bg` in `tokens.json`)
    /// for a button `variant`, or `None` when it defines none and the semantic default applies, as
    /// the web's `var(--button-secondary-bg, var(--color-surface-container))` does.
    fn button_role(&self, variant: i32, slot: &str) -> Option<u32> {
        let role = match variant {
            1 => "primary",
            2 => "secondary",
            3 => "outline",
            4 => "ghost",
            5 => "danger",
            _ => return None,
        };
        self.token_color(&format!("button-{role}-{slot}"), self.env.dark)
    }

    /// The content color `RenderButtonNode` gives a button's label when the label has no
    /// color of its own: the button's own text color, else its variant's, or `None` for a
    /// button with neither (its label keeps the ambient color).
    pub(super) fn button_content_color(&self, node: lp::UINodeView<'_>) -> Option<u32> {
        if let Some(fg) = self.text_color() {
            return Some(fg);
        }
        // The role colors of `.ae-button-<variant>` (aether-components.css): the app's
        // `--button-<variant>-fg`, else secondary and ghost labels in `--color-text`, outline in
        // `--color-primary`.
        if let Some(fg) = self.button_role(i32::from(node.variant()), "fg") {
            return Some(fg);
        }
        Some(match i32::from(node.variant()) {
            1 => self.scheme_color(SchemeSlot::OnPrimary),
            2 | 4 => self.scheme_color(SchemeSlot::Text),
            3 => self.scheme_color(SchemeSlot::Primary),
            5 => self.scheme_color(SchemeSlot::OnError),
            _ => return None,
        })
    }

    /// A style color: ARGB, else a token resolved for the light theme with
    /// the current scheme as fallback (UpbTree.kt:2349 `backgroundColorVal`).
    fn color(&self, has: bool, cv: lp::ColorValueView<'_>) -> Option<u32> {
        if !has {
            return None;
        }
        if cv.has_argb() {
            return Some(cv.argb());
        }
        if cv.has_token_key() {
            if let Some(argb) = self.token_color(cv.token_key().to_str().unwrap_or(""), false) {
                return Some(argb);
            }
        }
        // CSS `var(--x, fallback)`: an unknown token takes its fallback.
        if cv.has_fallback() {
            return self.color(true, cv.fallback());
        }
        None
    }

    /// UpbTree.kt:1395 `resolveTokenKeyToDp`, in dp.
    pub(super) fn token_dp(&self, key: &str) -> Option<f32> {
        if key.is_empty() {
            return None;
        }
        if let Some(v) = self.env.colors.dimension(key) {
            return Some(v);
        }
        let clean = key.strip_prefix("--").unwrap_or(key);
        if let Some(n) = clean.strip_prefix("space-") {
            if let Ok(n) = n.parse::<i32>() {
                return Some((n * 4) as f32);
            }
        }
        if let Some(s) = clean.strip_prefix("sys-spacing-") {
            return Some(match s {
                "xxs" => 2.0,
                "xs" => 4.0,
                "small" => 8.0,
                "medium" => 16.0,
                "large" => 24.0,
                "xl" => 32.0,
                "xxl" => 48.0,
                _ => 0.0,
            });
        }
        None
    }

    /// A `dp` or `token_key` dimension in dp; percentages and viewport units
    /// are not read by these Android accessors.
    fn dim_dp(&self, has: bool, d: lp::DimensionValueView<'_>) -> Option<f32> {
        if !has {
            return None;
        }
        if d.has_dp() {
            return Some(d.dp());
        }
        if d.has_token_key() {
            return self.token_dp(d.token_key().to_str().unwrap_or(""));
        }
        None
    }

    /// A `percentage` dimension's fraction (`50%` is `0.5`), else 0.
    fn dim_frac(has: bool, d: lp::DimensionValueView<'_>) -> f32 {
        if has && d.has_percentage() && d.percentage().is_finite() {
            d.percentage()
        } else {
            0.0
        }
    }

    /// A corner radius as `(dp, fraction of the shorter side)`: `dp` / `token_key` as
    /// [`Self::dim_dp`], a percentage as Compose's `CornerSize(percent)`. `None` when unset.
    fn corner(&self, has: bool, d: lp::DimensionValueView<'_>) -> Option<(f32, f32)> {
        if let Some(dp) = self.dim_dp(has, d) {
            return Some((dp, 0.0));
        }
        if has && d.has_percentage() {
            return Some((0.0, Self::dim_frac(has, d)));
        }
        None
    }

    pub(super) fn resolve(&self, node: lp::UINodeView<'_>) -> Result<NodePaint, Unsupported> {
        let ty = i32::from(node.r#type());
        // BOX, STACK, TEXT, BUTTON, IMAGE, EACH, SUB_LAYOUT_REF, SVG, PROGRESS
        // (plus SCROLL_VIEW, SCREEN, ROUTER, ROUTE, LAZY_VIEW, SUSPENSE,
        // ERROR_BOUNDARY, FALLBACK in headless mode).
        let is_flat = matches!(ty, 0 | 1 | 2 | 3 | 4 | 7 | 14 | 20 | 30 | 34)
            || (self.headless && matches!(ty, 6 | 8 | 9 | 10 | 15 | 16 | 17 | 18));
        if !is_flat {
            return Err(Unsupported("node type has no flat painter"));
        }
        let mut p = NodePaint {
            alpha: 1.0,
            density: self.env.density,
            headless: self.headless,
            ..Default::default()
        };
        // AetherHost.kt:2705-2714: mirror_in_rtl flips the node in RTL.
        // An ICON flips its glyph only (`OP_DRAW_ICON_SLOT`'s `ICON_FLAG_MIRROR_IN_RTL`).
        if ty != 34 && node.mirror_in_rtl() && self.direction()? == PaintDirection::Rtl {
            return Err(Unsupported("mirror_in_rtl in RTL"));
        }
        if let Some(ls) = self.tree.style(self.handle) {
            self.resolve_style(ls, ty, &mut p)?;
        }
        if ty == 3 {
            // NodeStyleModifiers.kt / BoxModelModifiers.kt: a button's background and border
            // are its container's (`Content::Button`), never painted on the node's box too.
            p.background = 0;
            p.border = None;
        }
        if self.pressed {
            self.apply_active(node, ty, &mut p)?;
        }
        p.content = match ty {
            4 => self.resolve_image(node)?,
            20 => self.resolve_svg(node)?,
            30 => self.resolve_progress(node)?,
            3 => self.resolve_button(node)?,
            34 => self.resolve_icon(node),
            0 if self.headless
                && (node.semantic_tag() == lp::SemanticTag::Meter
                    || node
                        .a11y_role()
                        .to_str()
                        .is_ok_and(|r| r.eq_ignore_ascii_case("meter"))) =>
            {
                self.resolve_meter(node)?
            }
            _ => Content::None,
        };
        self.fold_alpha(ty, &mut p);
        Ok(p)
    }

    fn resolve_style(
        &self,
        ls: lp::LayoutStyleView<'_>,
        ty: i32,
        p: &mut NodePaint,
    ) -> Result<(), Unsupported> {
        // A non-zero `z-index` reorders the node among its siblings, and flat ops paint in
        // tree order: the platform renderers apply it (`Modifier.zIndex`, `.zIndex`,
        // `Canvas.ZIndex`), so the subtree leaves the flat path. Headless renders (which paint an
        // unsupported node blank) keep tree order instead.
        if !self.headless && ls.has_z_index() && ls.z_index() != 0 {
            return Err(Unsupported("z-index"));
        }
        // UpbTree.kt:2700 `transformVal`: identity transforms are dropped.
        if ls.has_transform() {
            let t = ls.transform();
            let tx = self.dim_dp(t.has_translate_x(), t.translate_x()).unwrap_or(0.0);
            let ty_ = self.dim_dp(t.has_translate_y(), t.translate_y()).unwrap_or(0.0);
            // A percentage translate is a fraction of the node's own border box (CSS).
            let fx = Self::dim_frac(t.has_translate_x(), t.translate_x());
            let fy = Self::dim_frac(t.has_translate_y(), t.translate_y());
            let sx = if t.scale_x() == 0.0 { 1.0 } else { t.scale_x() };
            let sy = if t.scale_y() == 0.0 { 1.0 } else { t.scale_y() };
            if self.headless
                && sx == 1.0
                && sy == 1.0
                && t.rotate_deg() == 0.0
                && t.skew_x_deg() == 0.0
                && t.skew_y_deg() == 0.0
            {
                p.translate = [self.px(tx), self.px(ty_)];
                p.translate_frac = [fx, fy];
            } else if tx != 0.0
                || ty_ != 0.0
                || fx != 0.0
                || fy != 0.0
                || sx != 1.0
                || sy != 1.0
                || t.rotate_deg() != 0.0
                || t.skew_x_deg() != 0.0
                || t.skew_y_deg() != 0.0
            {
                // A static scale / rotation / translation about the box centre draws on the
                // canvas (`OP_PUSH_TRANSFORM_2D`); skew (`aetherSkew`), a custom
                // `transform-origin` and headless renders keep the platform path.
                if self.headless
                    || t.skew_x_deg() != 0.0
                    || t.skew_y_deg() != 0.0
                    || !transform_origin_is_center(ls.transform_origin().to_str().unwrap_or(""))
                    || !(sx.is_finite() && sy.is_finite() && t.rotate_deg().is_finite())
                {
                    return Err(Unsupported("transform"));
                }
                p.transform = Some(Transform2d {
                    tx: self.px(tx),
                    ty: self.px(ty_),
                    fx,
                    fy,
                    sx,
                    sy,
                    rotate_deg: t.rotate_deg(),
                });
            }
        }

        if let Some((dp, frac)) = self.resolve_radii(ls)? {
            p.radii = Some(dp.map(|v| self.px(v)));
            p.radii_frac = frac;
        }

        // UpbTree.kt `boxShadowsList`: a nonzero dp wins over a token; a
        // color token that does not resolve draws no shadow.
        for s in ls.box_shadows().iter() {
            if s.inset() {
                // The flat scene has no inset-shadow op: the platform renderers paint it.
                return Err(Unsupported("inset box shadow"));
            }
            let len = |has: bool, d: lp::DimensionValueView<'_>| -> f32 {
                if !has {
                    return 0.0;
                }
                if d.dp() != 0.0 {
                    return d.dp();
                }
                if d.has_token_key() {
                    return self.token_dp(d.token_key().to_str().unwrap_or("")).unwrap_or(0.0);
                }
                0.0
            };
            let argb = match self.color(s.has_color(), s.color()) {
                Some(argb) => argb,
                None if s.has_color() && s.color().has_token_key() => continue,
                None => 0xFF000000,
            };
            p.shadows.push(Shadow {
                dx: self.px(len(s.has_offset_x(), s.offset_x())),
                dy: self.px(len(s.has_offset_y(), s.offset_y())),
                blur: self.px(len(s.has_blur_radius(), s.blur_radius())),
                spread: self.px(len(s.has_spread_radius(), s.spread_radius())),
                argb,
            });
        }

        // UpbTree.kt:2349 `backgroundColorVal`, transparent when unresolved.
        p.background = self.color(ls.has_background_color(), ls.background_color()).unwrap_or(0);

        if ls.has_surface_material() {
            let sm = ls.surface_material();
            if sm.has_token_key() || i32::from(sm.material()) > 1 {
                return Err(Unsupported("surface material"));
            }
        }
        if ls.has_backdrop_blur() {
            let bb = ls.backdrop_blur();
            if bb.has_token_key() || bb.dp() > 0.0 {
                return Err(Unsupported("backdrop blur"));
            }
        }
        if !self.headless && ls.has_image_tint() {
            return Err(Unsupported("image tint"));
        }
        if !self.headless && ls.has_touch_feedback() {
            return Err(Unsupported("touch feedback"));
        }
        if !self.headless && ls.has_hit_slop() {
            return Err(Unsupported("hit slop"));
        }
        if ls.has_text_style()
            && (ls.text_style().has_user_selectable()
                || i32::from(ls.text_style().truncation()) == 5
                || ls.text_style().has_fade_width()
                || ls.text_style().has_fade_offset())
        {
            return Err(Unsupported("user selectable or text fade"));
        }
        // `text-shadow` (TextComponents.kt `textShadowsList`, as box shadows: a nonzero dp wins
        // over a token; a color token that does not resolve draws no shadow). The TEXT node's
        // glyph runs draw each layer (`OP_PUSH_TEXT_SHADOW`); headless renders paint without.
        if !self.headless && ls.has_text_style() {
            for s in ls.text_style().text_shadows().iter() {
                let len = |has: bool, d: lp::DimensionValueView<'_>| -> f32 {
                    if !has {
                        return 0.0;
                    }
                    if d.dp() != 0.0 {
                        return d.dp();
                    }
                    if d.has_token_key() {
                        return self.token_dp(d.token_key().to_str().unwrap_or("")).unwrap_or(0.0);
                    }
                    0.0
                };
                let argb = match self.color(s.has_color(), s.color()) {
                    Some(argb) => argb,
                    None if s.has_color() && s.color().has_token_key() => continue,
                    None => 0xFF000000,
                };
                p.text_shadows.push(Shadow {
                    dx: self.px(len(s.has_offset_x(), s.offset_x())),
                    dy: self.px(len(s.has_offset_y(), s.offset_y())),
                    blur: self.px(len(s.has_blur_radius(), s.blur_radius())),
                    spread: 0.0,
                    argb,
                });
            }
        }
        // Flat ops draw no `background-size` tile grid: the platform renderers paint it
        // (headless renders paint without it).
        if !self.headless && ls.has_background_gradient() && !ls.background_size().is_empty() {
            return Err(Unsupported("background-size tile"));
        }

        // UpbTree.kt:2829 `backgroundGradientVal`: at least two stops.
        if ls.has_background_gradient() {
            let g = ls.background_gradient();
            let stops: Vec<(f32, u32)> = g
                .stops()
                .iter()
                .map(|s| (s.offset(), self.color(s.has_color(), s.color()).unwrap_or(0)))
                .collect();
            if stops.len() >= 2 {
                p.gradient = Some(Gradient {
                    radial: i32::from(g.kind()) == 2,
                    angle_deg: g.angle_deg(),
                    stops,
                });
            }
        }

        // UpbTreeStyle.kt:296 `borderVal` and VisualModifiers.kt:612: only
        // positive widths draw a border (`borderWidth: 0` draws nothing).
        if ls.has_border() {
            let b = ls.border();
            let style = i32::from(b.style());
            let dp = self.side_width_dp(b);
            if style > 0 && dp > 0.0 {
                let width = self.px(dp);
                let argb = self.color(b.has_color(), b.color()).unwrap_or(0);
                p.border = Some(Stroke { width, argb, style: wire_border_style(style) });
            }
        }

        // UpbTree.kt:2444 `borderSidesVal`, UpbTree.kt:2433-2441: a logical
        // side wins over the physical one on the same side.
        if ls.has_border_sides() {
            let bs = ls.border_sides();
            let side = |has: bool, s: lp::BorderSideView<'_>| -> Option<Stroke> {
                let style = i32::from(s.style());
                if !has || style <= 0 {
                    return None;
                }
                Some(Stroke {
                    width: self.px(self.side_width_dp(s)),
                    argb: self.color(s.has_color(), s.color()).unwrap_or(0),
                    style: wire_border_style(style),
                })
            };
            let top = side(bs.has_top(), bs.top());
            let bottom = side(bs.has_bottom(), bs.bottom());
            let mut left = side(bs.has_left(), bs.left());
            let mut right = side(bs.has_right(), bs.right());
            let start = side(bs.has_start(), bs.start());
            let end = side(bs.has_end(), bs.end());
            if start.is_some() || end.is_some() {
                let (l, r) = match self.direction()? {
                    PaintDirection::Ltr => (start, end),
                    PaintDirection::Rtl => (end, start),
                };
                left = l.or(left);
                right = r.or(right);
            }
            p.sides = [top, right, bottom, left];
            for s in p.sides.iter().flatten() {
                if s.style == BORDER_DOTTED && s.width > 0.0 {
                    // `drawLine` has butt caps, so the 0.01px dots of
                    // `cssStroke` are close to invisible on Android.
                    return Err(Unsupported("dotted border side"));
                }
            }
        }

        // UpbTree.kt:2864 `outlineVal`.
        if ls.has_outline() {
            let o = ls.outline();
            let w = self.dim_dp(o.has_width(), o.width());
            let style = i32::from(o.style());
            if let Some(w) = w {
                if w > 0.0 && style != 0 {
                    p.outline = Some(Outline {
                        width: self.px(w),
                        offset: self.px(self.dim_dp(o.has_offset(), o.offset()).unwrap_or(0.0)),
                        argb: self.color(o.has_color(), o.color()).unwrap_or(0),
                        style: wire_border_style(style),
                    });
                }
            }
        }

        // AetherHost.kt:2919-2923: overflow hidden on any axis, or a
        // rounded image or video. In headless renders, scroll containers also
        // clip to their viewport bounds.
        let hidden = [ls.overflow(), ls.overflow_x(), ls.overflow_y()]
            .into_iter()
            .any(|o| i32::from(o) == 2 || (self.headless && matches!(i32::from(o), 3 | 4)));
        p.clip = hidden || (p.radii.is_some() && ty == 4) || (self.headless && ty == 6);

        // AetherHost.kt:2716-2751: graphicsLayer alpha when opacity is
        // present and not 1.
        if ls.has_opacity() && ls.opacity() != 1.0 {
            p.alpha = ls.opacity().clamp(0.0, 1.0);
            p.alpha_mode = AlphaMode::Layer(self.margin_px(ls)?);
        }
        Ok(())
    }

    /// Overrides `p` with the node's active style (AetherHost.kt:4076-4127
    /// and 4299-4317). The active style never scales (`finalScale` is 1) and
    /// transitions are classified out of the flat path, so the pressed frame
    /// is the target style.
    fn apply_active(
        &self,
        node: lp::UINodeView<'_>,
        ty: i32,
        p: &mut NodePaint,
    ) -> Result<(), Unsupported> {
        let _ = node;
        let active = active_style_of(self.tree, self.handle);
        let Some(als) = self.tree.style(active) else { return Ok(()) };
        let base = self.tree.style(self.handle).unwrap_or_default();
        // `activeUpb.backgroundColorVal ?: baseBgColor`. The BUTTON Surface
        // keeps the base color.
        if let Some(c) = self.color(als.has_background_color(), als.background_color()) {
            p.background = c;
        }
        // `activeUpb.opacityVal ?: baseOpacity`; a layer only when not 1, with
        // the base node's margin as its bounds.
        if als.has_opacity() {
            if als.opacity() != 1.0 {
                p.alpha = als.opacity().clamp(0.0, 1.0);
                p.alpha_mode = AlphaMode::Layer(self.margin_px(base)?);
            } else {
                p.alpha = 1.0;
                p.alpha_mode = AlphaMode::None;
            }
        }
        let flags = self.tree.render_flags(active);
        // UpbTreeStyle.kt:296 `borderVal` on the active style replaces the typed
        // border (not the border sides, and not the BUTTON Surface border).
        if flags & STYLE_MASK_BORDER != 0 && als.has_border() {
            let b = als.border();
            let style = i32::from(b.style());
            let dp = self.side_width_dp(b);
            if style > 0 && dp > 0.0 {
                let width = self.px(dp);
                let argb = self.color(b.has_color(), b.color()).unwrap_or(0);
                p.border = Some(Stroke { width, argb, style: wire_border_style(style) });
            } else {
                p.border = None;
            }
        }
        // AetherHost.kt:2604-2610: a uniform active radius wins.
        if flags & STYLE_MASK_RADIUS != 0 {
            if let Some(r) = self.uniform_radius_dp(als) {
                p.radii = if r > 0.0 { Some([self.px(r); 4]) } else { None };
                p.radii_frac = [0.0; 4];
                let hidden = [base.overflow(), base.overflow_x(), base.overflow_y()]
                    .into_iter()
                    .any(|o| i32::from(o) == 2);
                p.clip = hidden || (p.radii.is_some() && ty == 4);
            }
        }
        Ok(())
    }

    /// UpbTree.kt:2228 `cornerRadiusDp`: `None` when any logical corner
    /// resolves, or when the four physical corners do not all resolve to the
    /// same value.
    fn uniform_radius_dp(&self, ls: lp::LayoutStyleView<'_>) -> Option<f32> {
        if !ls.has_radius() {
            return None;
        }
        let r = ls.radius();
        let logical = [
            self.dim_dp(r.has_top_start(), r.top_start()),
            self.dim_dp(r.has_top_end(), r.top_end()),
            self.dim_dp(r.has_bottom_start(), r.bottom_start()),
            self.dim_dp(r.has_bottom_end(), r.bottom_end()),
        ];
        if logical.iter().any(|v| v.is_some()) {
            return None;
        }
        let tl = self.dim_dp(r.has_top_left(), r.top_left())?;
        let tr = self.dim_dp(r.has_top_right(), r.top_right())?;
        let bl = self.dim_dp(r.has_bottom_left(), r.bottom_left())?;
        let br = self.dim_dp(r.has_bottom_right(), r.bottom_right())?;
        if tl == tr && tl == bl && tl == br {
            Some(tl)
        } else {
            None
        }
    }

    /// `iconBuilder` (MediaComponents.kt) / `IconNodeView` (MediaComponents.swift): the
    /// icon's name, size, weight, fill and RTL flip, tinted with its own or inherited text color,
    /// else the scheme's `OnSurface` (flagged as the default, for hosts whose renderer defaults to
    /// another color). An interaction color replaces the tint in the flattener.
    fn resolve_icon(&self, node: lp::UINodeView<'_>) -> Content {
        let style = self.tree.style(self.handle);
        let token = |k: &str| self.token_dp(k);
        let point = crate::flat_icon::icon_point_size_dp(node, style, &token);
        let (tint, mut flags) = match self.text_color() {
            Some(argb) => (argb, 0),
            None => {
                let parent_h = self.tree.parent(self.handle);
                let button_tint = (parent_h != crate::upb_node_tree::INVALID_NODE_HANDLE)
                    .then(|| self.tree.node(parent_h))
                    .flatten()
                    .filter(|n| n.r#type() == lp::NodeType::Button)
                    .and_then(|n| self.button_content_color(n));
                (
                    button_tint.unwrap_or_else(|| self.scheme_color(SchemeSlot::OnSurface)),
                    ICON_FLAG_DEFAULT_TINT,
                )
            }
        };
        if self.direction().ok() == Some(PaintDirection::Rtl) {
            flags |= ICON_FLAG_RTL;
        }
        if node.mirror_in_rtl() {
            flags |= ICON_FLAG_MIRROR_IN_RTL;
        }
        match node.icon_fill() {
            lp::IconFill::Filled => flags |= ICON_FLAG_FILL_FILLED,
            lp::IconFill::Outline => flags |= ICON_FLAG_FILL_OUTLINE,
            _ => {}
        }
        Content::Icon {
            name: crate::flat_icon::icon_name(node),
            tint,
            flags,
            weight: crate::flat_icon::icon_weight(style),
            point_size_px: point * self.env.density,
        }
    }

    /// UpbTree.kt:2368 `textColorVal`.
    pub(super) fn text_color(&self) -> Option<u32> {
        let ls = self.tree.style(self.handle)?;
        if !ls.has_text_style() {
            return None;
        }
        let ts = ls.text_style();
        self.color(ts.has_color(), ts.color())
    }

    /// UpbTreeProps.kt `accentColorVal`.
    fn accent_color(&self) -> Option<u32> {
        let ls = self.tree.style(self.handle)?;
        self.color(ls.has_accent_color(), ls.accent_color())
    }

    fn side_width_dp(&self, s: lp::BorderSideView<'_>) -> f32 {
        // UpbTree.kt:2399-2406: `width_dim` dp, else token, else the legacy
        // float.
        if s.has_width_dim() {
            let d = s.width_dim();
            if d.has_dp() {
                return d.dp();
            }
            if d.has_token_key() {
                if let Some(v) = self.token_dp(d.token_key().to_str().unwrap_or("")) {
                    return v;
                }
            }
        }
        s.width()
    }

    /// Margin outsets (left, top, right, bottom) in pixels, for the opacity
    /// layer bounds.
    fn margin_px(&self, ls: lp::LayoutStyleView<'_>) -> Result<[f32; 4], Unsupported> {
        if !ls.has_margin() {
            return Ok([0.0; 4]);
        }
        let m = ls.margin();
        let get = |has: bool, d: lp::DimensionValueView<'_>| self.dim_dp(has, d);
        let mut left = get(m.has_left(), m.left());
        let mut right = get(m.has_right(), m.right());
        let start = get(m.has_start(), m.start());
        let end = get(m.has_end(), m.end());
        if start.is_some() || end.is_some() {
            let (l, r) = match self.direction()? {
                PaintDirection::Ltr => (start, end),
                PaintDirection::Rtl => (end, start),
            };
            left = l.or(left);
            right = r.or(right);
        }
        let top = get(m.has_top(), m.top());
        let bottom = get(m.has_bottom(), m.bottom());
        Ok([left, top, right, bottom].map(|v| self.px(v.unwrap_or(0.0))))
    }

    /// AetherHost.kt:2577 `resolveNodeCornerShape`: the corners (tl, tr, br, bl) in dp
    /// and, for percentage corners, as fractions of the shorter side, or `None` for a rectangle.
    #[allow(clippy::type_complexity)]
    fn resolve_radii(
        &self,
        ls: lp::LayoutStyleView<'_>,
    ) -> Result<Option<([f32; 4], [f32; 4])>, Unsupported> {
        if !ls.has_radius() {
            return Ok(None);
        }
        let r = ls.radius();
        let tl = self.corner(r.has_top_left(), r.top_left());
        let tr = self.corner(r.has_top_right(), r.top_right());
        let bl = self.corner(r.has_bottom_left(), r.bottom_left());
        let br = self.corner(r.has_bottom_right(), r.bottom_right());
        let ts = self.corner(r.has_top_start(), r.top_start());
        let te = self.corner(r.has_top_end(), r.top_end());
        let bs = self.corner(r.has_bottom_start(), r.bottom_start());
        let be = self.corner(r.has_bottom_end(), r.bottom_end());
        let has_logical = ts.is_some() || te.is_some() || bs.is_some() || be.is_some();
        let has_physical = tl.is_some() || tr.is_some() || bl.is_some() || br.is_some();
        let shape = |c: [(f32, f32); 4]| {
            let dp = c.map(|v| v.0.max(0.0));
            let frac = c.map(|v| v.1.max(0.0));
            if dp.iter().chain(frac.iter()).any(|v| *v > 0.0) {
                Some((dp, frac))
            } else {
                None
            }
        };
        let uniform = |a: Option<(f32, f32)>, b, c, d| match a {
            Some(v) if a == b && a == c && a == d => Some(v),
            _ => None,
        };
        if !has_logical && !has_physical {
            return Ok(None);
        }
        let z = |o: Option<(f32, f32)>| o.unwrap_or((0.0, 0.0));
        if !has_logical {
            if let Some(v) = uniform(tl, tr, bl, br) {
                return Ok(shape([v; 4]));
            }
            return Ok(shape([z(tl), z(tr), z(br), z(bl)]));
        }
        if !has_physical {
            if let Some(v) = uniform(ts, te, bs, be) {
                return Ok(shape([v; 4]));
            }
        }
        let rtl = self.direction()? == PaintDirection::Rtl;
        let pick = |logical_ltr: Option<(f32, f32)>,
                    logical_rtl: Option<(f32, f32)>,
                    physical: Option<(f32, f32)>| {
            z((if rtl { logical_rtl } else { logical_ltr }).or(physical))
        };
        Ok(shape([pick(ts, te, tl), pick(te, ts, tr), pick(be, bs, br), pick(bs, be, bl)]))
    }

    /// ComponentRegistry.kt:976-1163.
    fn resolve_image(&self, node: lp::UINodeView<'_>) -> Result<Content, Unsupported> {
        if !self.headless && !node.image_srcset().is_empty() {
            return Err(Unsupported("image srcset"));
        }
        // ComponentRegistry.kt:1055-1063: a data URI placeholder is decoded
        // and drawn while loading.
        if !self.headless
            && node.has_image_placeholder()
            && node.image_placeholder().to_str().unwrap_or("").starts_with("data:image")
        {
            return Err(Unsupported("image data-uri placeholder"));
        }
        if !self.headless
            && node.has_image_error_placeholder()
            && !node.image_error_placeholder().is_empty()
        {
            return Err(Unsupported("image error placeholder"));
        }
        let url = node.url().to_str().unwrap_or("");
        let url = if url.is_empty() { node.media_poster().to_str().unwrap_or("") } else { url };
        let url = if url.is_empty() && self.headless {
            node.image_srcset()
                .to_str()
                .unwrap_or("")
                .split(',')
                .next()
                .unwrap_or("")
                .split_whitespace()
                .next()
                .unwrap_or("")
        } else {
            url
        };
        if url.is_empty() {
            // Compose shows a "No Image" text placeholder.
            return Err(Unsupported("image without url"));
        }
        // UpbTree.kt:3992 `imageAspectScaleStr`.
        let mode = node.image_aspect_scale().to_str().unwrap_or("");
        let mode =
            if mode.is_empty() { node.media_object_fit().to_str().unwrap_or("") } else { mode };
        Ok(Content::Image { url: url.to_string(), scale: content_scale(mode) })
    }

    /// FormComponents.kt `progressBuilder`: a determinate `LinearProgressIndicator`.
    fn resolve_progress(&self, node: lp::UINodeView<'_>) -> Result<Content, Unsupported> {
        if node.progress_style() == lp::ProgressStyle::Circular {
            // A ring (`<ActivityIndicator>`), drawn by Compose's CircularProgressIndicator.
            return Err(Unsupported("circular progress"));
        }
        let value = if node.has_progress_value() {
            Some(node.progress_value())
        } else if let Ok(v) = node.text_value().to_str().unwrap_or("").trim().parse::<f64>() {
            Some(v)
        } else {
            None
        };
        let Some(value) = value else {
            if self.headless {
                let rtl = self.direction()? == PaintDirection::Rtl;
                let indicator = self
                    .accent_color()
                    .or_else(|| self.text_color())
                    .unwrap_or_else(|| self.scheme_color(SchemeSlot::Primary));
                let track = self.scheme_color(SchemeSlot::SurfaceContainer);
                return Ok(Content::Progress { fraction: 0.45, rtl, indicator, track });
            }
            return Err(Unsupported("indeterminate progress"));
        };
        let max = if node.has_max_value() && node.max_value().has_number() {
            node.max_value().number()
        } else {
            100.0
        };
        let fraction = if max <= 0.0 { 0.0 } else { (value / max) as f32 };
        if !fraction.is_finite() {
            return Err(Unsupported("progress value is not finite"));
        }
        let rtl = self.direction()? == PaintDirection::Rtl;
        // The native indicator in the theme's colors (FormComponents.kt `progressBuilder`): the
        // node's accent color, else its text color, else the theme's primary, over its
        // `surface-container`.
        let indicator = self
            .accent_color()
            .or_else(|| self.text_color())
            .unwrap_or_else(|| self.scheme_color(SchemeSlot::Primary));
        let track = self.scheme_color(SchemeSlot::SurfaceContainer);
        Ok(Content::Progress { fraction: fraction.clamp(0.0, 1.0), rtl, indicator, track })
    }

    /// LayoutComponents.kt `meterBuilder`: `<meter>` / `Gauge` coloured by `meter_thresholds`.
    fn resolve_meter(&self, node: lp::UINodeView<'_>) -> Result<Content, Unsupported> {
        let val = if node.has_progress_value() {
            node.progress_value()
        } else {
            node.text_value().to_str().unwrap_or("").trim().parse::<f64>().unwrap_or(0.0)
        };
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
        let range = (max - min).max(0.001);
        let fraction = ((val - min) / range).clamp(0.0, 1.0) as f32;
        let rtl = self.direction()? == PaintDirection::Rtl;

        let success = self
            .token_color("color-success", self.env.dark)
            .unwrap_or(if self.env.dark { 0xFF4ADE80 } else { 0xFF16A34A });
        let warning = self
            .token_color("color-warning", self.env.dark)
            .unwrap_or(if self.env.dark { 0xFFFBBF24 } else { 0xFFD97706 });
        let error = self.scheme_color(SchemeSlot::Error);

        let indicator = if node.has_meter_thresholds() {
            let mt = node.meter_thresholds();
            if mt.has_optimum() && mt.has_low() && mt.has_high() {
                let opt = mt.optimum();
                let low = mt.low();
                let high = mt.high();
                if opt >= high {
                    if val >= high {
                        success
                    } else if val >= low {
                        warning
                    } else {
                        error
                    }
                } else if opt <= low {
                    if val <= low {
                        success
                    } else if val <= high {
                        warning
                    } else {
                        error
                    }
                } else if val >= low && val <= high {
                    success
                } else {
                    warning
                }
            } else {
                success
            }
        } else {
            success
        };
        let track = self.scheme_color(SchemeSlot::SurfaceContainer);
        Ok(Content::Progress { fraction, rtl, indicator, track })
    }

    /// ComponentRegistry.kt:3354-3712: an M3 button Surface on the content
    /// box, in addition to the node's own background and border.
    fn resolve_button(&self, node: lp::UINodeView<'_>) -> Result<Content, Unsupported> {
        let style = self.tree.style(self.handle);
        let has_ls = style.is_some();
        let ls = style.unwrap_or_default();
        // `backgroundColorVal` is null (not transparent) when a token does not
        // resolve, so the variant color applies.
        let typed_bg = if has_ls {
            self.color(ls.has_background_color(), ls.background_color())
        } else {
            None
        };
        // `borderVal` and `BorderStroke` only when the width is positive
        // (ComponentRegistry.kt:3535-3538).
        let typed_border = if has_ls && ls.has_border() && i32::from(ls.border().style()) > 0 {
            let b = ls.border();
            let dp = self.side_width_dp(b);
            if dp > 0.0 {
                Some((self.px(dp), self.color(b.has_color(), b.color()).unwrap_or(0)))
            } else {
                None
            }
        } else {
            None
        };
        // UpbTree.kt:2228 `cornerRadiusDp`: four equal physical corners and no
        // logical ones; otherwise `ButtonDefaults.shape` (a pill).
        let radius = if has_ls && ls.has_radius() {
            let r = ls.radius();
            let logical =
                r.has_top_start() || r.has_top_end() || r.has_bottom_start() || r.has_bottom_end();
            let c = [
                self.dim_dp(r.has_top_left(), r.top_left()),
                self.dim_dp(r.has_top_right(), r.top_right()),
                self.dim_dp(r.has_bottom_left(), r.bottom_left()),
                self.dim_dp(r.has_bottom_right(), r.bottom_right()),
            ];
            let logical_resolves = [
                self.dim_dp(r.has_top_start(), r.top_start()),
                self.dim_dp(r.has_top_end(), r.top_end()),
                self.dim_dp(r.has_bottom_start(), r.bottom_start()),
                self.dim_dp(r.has_bottom_end(), r.bottom_end()),
            ]
            .iter()
            .any(|v| v.is_some());
            match c {
                [Some(a), Some(b), Some(cc), Some(d)]
                    if !(logical && logical_resolves) && a == b && a == cc && a == d =>
                {
                    Some(self.px(a.max(0.0)))
                }
                _ => None,
            }
        } else {
            None
        };
        let variant = i32::from(node.variant());
        let disabled = node.disabled();
        // `RenderButtonNode`'s variant palette, in the theme's colors: the button's own
        // background, else its variant's role token, else its scheme slot. A disabled filled
        // button's container is the theme's `onSurface` at 12% (`ButtonDefaults` disabled
        // container).
        let typed_bg = typed_bg.or_else(|| self.button_role(variant, "bg"));
        let container = match variant {
            // OUTLINE, GHOST: transparent unless the button or its role sets a background.
            3 | 4 => {
                if disabled {
                    0
                } else {
                    typed_bg.unwrap_or(0)
                }
            }
            _ => {
                if disabled {
                    (self.scheme_color(SchemeSlot::OnSurface) & 0x00FF_FFFF) | 0x1F00_0000
                } else {
                    typed_bg.unwrap_or_else(|| match variant {
                        2 => self.scheme_color(SchemeSlot::SurfaceContainer),
                        5 => self.scheme_color(SchemeSlot::Error),
                        _ => self.scheme_color(SchemeSlot::Primary),
                    })
                }
            }
        };
        // `.ae-button-outline` / `.ae-button-secondary`: 1dp of `--button-<variant>-border`, else
        // `--color-border`; the other variants have a stroke only when their role sets one.
        let role_border = self.button_role(variant, "border").map(|c| (self.px(1.0), c));
        let border = if variant == 2 || variant == 3 {
            Some(
                typed_border
                    .or(role_border)
                    .unwrap_or_else(|| (self.px(1.0), self.scheme_color(SchemeSlot::Border))),
            )
        } else {
            typed_border.or(role_border)
        };
        Ok(Content::Button { radius, container, border })
    }

    /// ComponentRegistry.kt:2520-2742: the static Compose SVG renderer.
    fn resolve_svg(&self, node: lp::UINodeView<'_>) -> Result<Content, Unsupported> {
        // In headless mode, SVGs with `svg_element` are evaluated dynamically via
        // `eval_svg_display_list` + `replay_ae2d_display_list` in `render_scene.rs`
        // so reactive CEL state bindings, `<text>`, `<g>`, gradients, and transforms render.
        if self.headless && node.has_svg_element() {
            return Ok(Content::None);
        }
        // ComponentRegistry.kt:2522-2525: animated SVGs (including SVG child
        // nodes) and anything `svgElementNeedsAe2d` flags use AE2D instead.
        if !self.headless {
            if node.has_svg_element() && !node.svg_element().hit_regions().is_empty() {
                return Err(Unsupported("svg has hit_regions"));
            }
            let mut animated = node.has_svg_element()
                && crate::canvas2d::svg_subtree_is_animated(node.svg_element());
            for i in 0..self.tree.child_count(self.handle) {
                if let Some(ch) = self.tree.node(self.tree.child(self.handle, i)) {
                    if ch.has_svg_element()
                        && crate::canvas2d::svg_subtree_is_animated(ch.svg_element())
                    {
                        animated = true;
                    }
                }
            }
            if animated {
                return Err(Unsupported("animated svg"));
            }
        }
        let mut ops = Vec::new();
        if node.has_svg_element() {
            if self.headless {
                let _ = self.svg_element(node.svg_element(), &mut ops);
            } else {
                self.svg_element(node.svg_element(), &mut ops)?;
            }
        }
        if self.headless {
            for i in 0..self.tree.child_count(self.handle) {
                if let Some(ch) = self.tree.node(self.tree.child(self.handle, i)) {
                    if ch.has_svg_element() {
                        let _ = self.svg_element(ch.svg_element(), &mut ops);
                    }
                }
            }
        }
        Ok(Content::Svg(ops))
    }

    fn svg_num(&self, has: bool, e: ExprView<'_>, fallback: f64) -> Result<f32, Unsupported> {
        if !has {
            return Ok(fallback as f32);
        }
        Ok(match const_of(e)? {
            ConstVal::Num(n) => n as f32,
            ConstVal::Str(s) => s.trim().parse::<f64>().unwrap_or(fallback) as f32,
            ConstVal::Other => fallback as f32,
        })
    }

    fn svg_str<'x>(&self, has: bool, e: ExprView<'x>) -> Result<Option<&'x str>, Unsupported> {
        if !has {
            return Ok(None);
        }
        Ok(match const_of(e)? {
            ConstVal::Str(s) => Some(s),
            ConstVal::Num(_) | ConstVal::Other => None,
        })
    }

    /// ComponentRegistry.kt:2562 `parseColor` of the SVG renderer; `None` is
    /// `Color.Unspecified` (nothing drawn).
    fn svg_color(&self, s: Option<&str>, fallback: Option<u32>) -> Option<u32> {
        let Some(s) = s else { return fallback };
        let s = s.trim();
        if s.is_empty() {
            return fallback;
        }
        if s == "none" {
            return Some(0);
        }
        if s == "currentColor" {
            return self
                .token_color("color-on-background", self.env.dark)
                .or_else(|| self.token_color("color-text", self.env.dark))
                .or(fallback);
        }
        if s.starts_with("var(") {
            return self.theme_color_expr(s).or(fallback);
        }
        if s.starts_with('#') {
            return parse_hex(s).or(fallback);
        }
        fallback
    }

    /// AetherHost.kt:5483 `resolveThemeColor` with the current scheme
    /// and `isDark`; `None` is `Color.Unspecified`.
    fn theme_color_expr(&self, s: &str) -> Option<u32> {
        let s = s.trim();
        let Some((name, fb)) = split_var(s) else {
            return Some(parse_platform_color(s, &|_| None));
        };
        if let Some(c) = self.token_color(name, self.env.dark) {
            return Some(c);
        }
        fb.and_then(|fb| self.theme_color_expr(fb))
    }

    fn svg_element(
        &self,
        el: lp::SvgElementView<'_>,
        ops: &mut Vec<SvgOp>,
    ) -> Result<(), Unsupported> {
        let ty = i32::from(el.r#type());
        // Canvas2D.kt:568 `svgElementNeedsAe2d`: G, POLYLINE, POLYGON,
        // TEXT, TSPAN, DEFS, gradients, STOP, CLIP_PATH, ANIMATE*.
        if !self.headless && matches!(ty, 7..=18) {
            return Err(Unsupported("svg element needs AE2D"));
        }
        // Presentation attributes the static renderer ignores (see
        // proto_cursor.rs `needs_ae2d`); Compose would draw them wrong.
        if !self.headless
            && (el.has_transform()
                || el.has_opacity()
                || el.has_fill_opacity()
                || el.has_stroke_opacity()
                || el.has_stroke_dasharray()
                || el.has_stroke_dashoffset()
                || el.has_progress()
                || el.has_playback_speed()
                || el.has_progress_start()
                || el.has_progress_end()
                || el.has_playback_state()
                || !el.clip_path_ref().is_empty()
                || !el.mask_ref().is_empty()
                || i32::from(el.stroke_linecap()) != 0
                || i32::from(el.stroke_linejoin()) != 0
                || el.fill_rule().to_str().is_ok_and(|r| r.trim().eq_ignore_ascii_case("evenodd")))
        {
            return Err(Unsupported("svg presentation attribute"));
        }
        let fill_str = if self.headless {
            self.svg_str(el.has_fill(), el.fill()).ok().flatten()
        } else {
            self.svg_str(el.has_fill(), el.fill())?
        };
        if !self.headless && fill_str.is_some_and(|f| f.contains("url(")) {
            return Err(Unsupported("svg paint server"));
        }
        let stroke_str = if self.headless {
            self.svg_str(el.has_stroke(), el.stroke()).ok().flatten()
        } else {
            self.svg_str(el.has_stroke(), el.stroke())?
        };
        let sw = if self.headless {
            self.svg_num(el.has_stroke_width(), el.stroke_width(), 1.0).unwrap_or(1.0)
        } else {
            self.svg_num(el.has_stroke_width(), el.stroke_width(), 1.0)?
        };
        let visible = |c: Option<u32>| c.filter(|c| alpha_of(*c) != 0);
        let fill = visible(self.svg_color(fill_str, Some(0xFF000000)));
        let stroke = visible(self.svg_color(stroke_str, Some(0)));
        // `Stroke(width = 0)` is a hairline on Android.
        let check_stroke = |c: Option<u32>| {
            if c.is_some() && sw <= 0.0 && !self.headless {
                Err(Unsupported("svg hairline stroke"))
            } else {
                Ok(())
            }
        };
        match ty {
            // RECT (ComponentRegistry.kt:2606-2654).
            3 => {
                let x = self.svg_num(el.has_x(), el.x(), 0.0)?;
                let y = self.svg_num(el.has_y(), el.y(), 0.0)?;
                let w = self.svg_num(el.has_width(), el.width(), 0.0)?;
                let h = self.svg_num(el.has_height(), el.height(), 0.0)?;
                let rx = self.svg_num(el.has_rx(), el.rx(), 0.0)?;
                let ry = self.svg_num(el.has_ry(), el.ry(), rx as f64)?;
                let radius = if rx > 0.0 || ry > 0.0 {
                    if rx != ry && !self.headless {
                        return Err(Unsupported("svg elliptical corner"));
                    }
                    rx.max(ry)
                } else {
                    0.0
                };
                let r = [x, y, x + w, y + h];
                if let Some(c) = fill {
                    ops.push(SvgOp::Fill { r, radius: clamp_radii([radius; 4], w, h)[0], argb: c });
                }
                check_stroke(stroke)?;
                if let Some(c) = stroke {
                    let half = sw / 2.0;
                    let outer = [x - half, y - half, x + w + half, y + h + half];
                    let rr =
                        if radius > 0.0 { clamp_radii([radius; 4], w, h)[0] + half } else { 0.0 };
                    ops.push(SvgOp::Stroke { r: outer, radius: rr, width: sw, argb: c });
                }
            }
            // CIRCLE and ELLIPSE (ComponentRegistry.kt:2655-2694).
            4 | 5 => {
                let cx = self.svg_num(el.has_cx(), el.cx(), 0.0)?;
                let cy = self.svg_num(el.has_cy(), el.cy(), 0.0)?;
                let r = if ty == 4 {
                    self.svg_num(el.has_r(), el.r(), 0.0)?
                } else {
                    let rx = self.svg_num(el.has_rx(), el.rx(), 0.0)?;
                    let ry = self.svg_num(el.has_ry(), el.ry(), 0.0)?;
                    if rx != ry && !self.headless {
                        return Err(Unsupported("svg ellipse"));
                    }
                    rx.max(ry)
                };
                if r > 0.0 {
                    if let Some(c) = fill {
                        ops.push(SvgOp::Fill {
                            r: [cx - r, cy - r, cx + r, cy + r],
                            radius: r,
                            argb: c,
                        });
                    }
                    check_stroke(stroke)?;
                    if let Some(c) = stroke {
                        let o = r + sw / 2.0;
                        ops.push(SvgOp::Stroke {
                            r: [cx - o, cy - o, cx + o, cy + o],
                            radius: o,
                            width: sw,
                            argb: c,
                        });
                    }
                }
            }
            // LINE (ComponentRegistry.kt:2695-2713): stroke color, else fill.
            2 => {
                let x1 = self.svg_num(el.has_x1(), el.x1(), 0.0)?;
                let y1 = self.svg_num(el.has_y1(), el.y1(), 0.0)?;
                let x2 = self.svg_num(el.has_x2(), el.x2(), 0.0)?;
                let y2 = self.svg_num(el.has_y2(), el.y2(), 0.0)?;
                if let Some(c) = stroke.or(fill) {
                    check_stroke(Some(c))?;
                    ops.push(SvgOp::Path {
                        d: format!("M{x1} {y1}L{x2} {y2}"),
                        fill: 0,
                        stroke: c,
                        width: sw,
                    });
                }
            }
            // PATH (ComponentRegistry.kt:2714-2729).
            6 => {
                if el.has_d() && !matches!(const_of(el.d())?, ConstVal::Str(_)) {
                    return Err(Unsupported("svg path data is not a string"));
                }
                let d = self.svg_str(el.has_d(), el.d())?.unwrap_or("");
                if !d.is_empty() && (fill.is_some() || stroke.is_some()) {
                    check_stroke(stroke)?;
                    ops.push(SvgOp::Path {
                        d: d.to_string(),
                        fill: fill.unwrap_or(0),
                        stroke: stroke.unwrap_or(0),
                        width: if stroke.is_some() { sw } else { 0.0 },
                    });
                }
            }
            // POLYLINE (8) and POLYGON (9) in headless mode.
            8 | 9 if self.headless => {
                let pts_str =
                    self.svg_str(el.has_points(), el.points()).ok().flatten().unwrap_or("");
                let nums: Vec<f32> = pts_str
                    .split(|c: char| c == ',' || c.is_ascii_whitespace())
                    .filter(|p| !p.is_empty())
                    .filter_map(|p| p.parse::<f32>().ok())
                    .collect();
                if nums.len() >= 4 {
                    let mut d = format!("M{} {}", nums[0], nums[1]);
                    let mut idx = 2;
                    while idx + 1 < nums.len() {
                        d.push_str(&format!(" L{} {}", nums[idx], nums[idx + 1]));
                        idx += 2;
                    }
                    if ty == 9 {
                        d.push_str(" Z");
                    }
                    ops.push(SvgOp::Path {
                        d,
                        fill: if ty == 9 { fill.unwrap_or(0) } else { 0 },
                        stroke: stroke.unwrap_or(0),
                        width: if stroke.is_some() { sw.max(1.0) } else { 0.0 },
                    });
                }
            }
            // SVG, G, UNSPECIFIED: draw the children (ComponentRegistry.kt:2730).
            _ => {
                for child in el.children().iter() {
                    if self.headless {
                        let _ = self.svg_element(child, ops);
                    } else {
                        self.svg_element(child, ops)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Folds the opacity into the node's colors when it draws at most one
    /// non-overlapping op and has no children, which is pixel-identical to an
    /// offscreen layer and cheaper to replay.
    fn fold_alpha(&self, ty: i32, p: &mut NodePaint) {
        let AlphaMode::Layer(_) = p.alpha_mode else { return };
        if ty == 2 || self.tree.child_count(self.handle) > 0 {
            return;
        }
        if !p.shadows.is_empty() || p.sides.iter().any(|s| s.is_some()) {
            return;
        }
        let content_ops = match &p.content {
            Content::None => 0,
            Content::Svg(ops) if ops.len() == 1 => match &ops[0] {
                SvgOp::Path { fill, stroke, .. } if *fill != 0 && *stroke != 0 => return,
                _ => 1,
            },
            Content::Svg(ops) if ops.is_empty() => 0,
            _ => return,
        };
        let own = usize::from(alpha_of(p.background) != 0)
            + usize::from(p.gradient.is_some())
            + usize::from(p.border.is_some())
            + usize::from(p.outline.is_some())
            + content_ops;
        if own > 1 {
            return;
        }
        let a = p.alpha;
        p.background = with_alpha(p.background, a);
        if let Some(g) = &mut p.gradient {
            for s in &mut g.stops {
                s.1 = with_alpha(s.1, a);
            }
        }
        if let Some(b) = &mut p.border {
            b.argb = with_alpha(b.argb, a);
        }
        if let Some(o) = &mut p.outline {
            o.argb = with_alpha(o.argb, a);
        }
        if let Content::Svg(ops) = &mut p.content {
            for op in ops {
                match op {
                    SvgOp::Fill { argb, .. } | SvgOp::Stroke { argb, .. } => {
                        *argb = with_alpha(*argb, a)
                    }
                    SvgOp::Path { fill, stroke, .. } => {
                        *fill = with_alpha(*fill, a);
                        *stroke = with_alpha(*stroke, a);
                    }
                }
            }
        }
        p.alpha_mode = AlphaMode::None;
        p.alpha = 1.0;
    }
}
