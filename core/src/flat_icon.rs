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

//! `ICON` nodes on the flat path.
//!
//! An icon used to be a hybrid leaf: a native view mounted over the scene, which cost one of the
//! item's four hybrid slots and needed a definite size. It is now drawn on the item's canvas with
//! `OP_DRAW_ICON_SLOT`, which names the icon and leaves the glyph to the host, so each platform
//! draws exactly what its own renderer draws for the node:
//!
//! - Android (`MediaComponents.kt` `iconBuilder`) draws a Material baseline path scaled into a
//!   square box whose side is the icon's size ([`icon_point_size_dp`]).
//! - iOS (`MediaComponents.swift` `IconNodeView`) draws an SF Symbol at that point size, whose
//!   frame is the symbol's own, not square. The flat layout reads that frame from the symbol
//!   metrics the host registers ([`register_icon_symbol_metrics`]); until a symbol's metrics are
//!   known, a scene that contains it falls back to SwiftUI for that bind, which registers them.
//!
//! An icon whose name is bound to state (`value` / `name` / `text`), or whose font size is a
//! percentage (which the platform renderers read as raw dp), keeps the hybrid leaf.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::RwLock;

use crate::layout_rust_proto as lp;

/// Android's `iconComponentSizeDp` and iOS's `IconSpec.pointSize`: the typed sizes.
pub(crate) fn icon_component_size_dp(size: lp::ComponentSize) -> Option<f32> {
    match size {
        lp::ComponentSize::Xs => Some(14.0),
        lp::ComponentSize::Sm => Some(16.0),
        lp::ComponentSize::Md => Some(20.0),
        lp::ComponentSize::Lg => Some(24.0),
        lp::ComponentSize::Xl => Some(32.0),
        _ => None,
    }
}

/// The size an icon draws at when nothing sets one.
pub(crate) const ICON_DEFAULT_DP: f32 = 20.0;

/// The icon's raw name: `text_value`, else `form_field_name`, else `component_props["name"]`
/// (the order of `iconBuilder`).
pub(crate) fn icon_name<'a>(node: lp::UINodeView<'a>) -> String {
    let text = node.text_value().to_str().unwrap_or("");
    if !text.is_empty() {
        return text.to_string();
    }
    let field = node.form_field_name().to_str().unwrap_or("");
    if !field.is_empty() {
        return field.to_string();
    }
    node.component_props()
        .get("name")
        .map(|v| v.string_value().to_str().unwrap_or("").to_string())
        .unwrap_or_default()
}

/// Whether the icon's name comes from state the platform renderer observes itself
/// (`typedStateBindings["value" | "name" | "text"]`).
pub(crate) fn icon_name_is_bound(node: lp::UINodeView<'_>) -> bool {
    node.state_bindings().iter().any(|b| {
        let key = b.key().to_str().unwrap_or("");
        matches!(key, "value" | "name" | "text")
            || matches!(b.field(), lp::BindingField::Value | lp::BindingField::FormFieldName)
    })
}

/// Whether `ICON` `node` stays a hybrid leaf rather than drawing on the flat canvas.
pub(crate) fn icon_stays_hybrid(
    node: lp::UINodeView<'_>,
    style: Option<lp::LayoutStyleView<'_>>,
) -> bool {
    if icon_name_is_bound(node) {
        return true;
    }
    style.is_some_and(|ls| {
        ls.has_text_style()
            && ls.text_style().has_font_size()
            && ls.text_style().font_size().has_percentage()
    })
}

/// A `dp` or `token_key` dimension in dp (UpbTreeLayout.kt `widthDp`, UpbTreeStyle.kt
/// `fontSizeSp` read as dp); other arms are `None`.
fn dim_dp(
    has: bool,
    d: lp::DimensionValueView<'_>,
    token_dp: &dyn Fn(&str) -> Option<f32>,
) -> Option<f32> {
    if !has {
        return None;
    }
    if d.has_token_key() {
        return token_dp(d.token_key().to_str().unwrap_or(""));
    }
    if d.has_dp() {
        return Some(d.dp());
    }
    None
}

/// The icon's size in dp: its explicit width, else its typed `size`, else its font size, else
/// [`ICON_DEFAULT_DP`]. Icons do not inherit a font size.
pub(crate) fn icon_point_size_dp(
    node: lp::UINodeView<'_>,
    style: Option<lp::LayoutStyleView<'_>>,
    token_dp: &dyn Fn(&str) -> Option<f32>,
) -> f32 {
    let positive = |v: Option<f32>| v.filter(|v| v.is_finite() && *v > 0.0);
    if let Some(ls) = style {
        if let Some(w) = positive(dim_dp(ls.has_width(), ls.width(), token_dp)) {
            return w;
        }
    }
    if let Some(s) = icon_component_size_dp(node.size()) {
        return s;
    }
    if let Some(ls) = style.filter(|ls| ls.has_text_style()) {
        let ts = ls.text_style();
        if let Some(fs) = positive(dim_dp(ts.has_font_size(), ts.font_size(), token_dp)) {
            return fs;
        }
    }
    ICON_DEFAULT_DP
}

/// The icon's CSS font weight, or 0 when it sets none.
pub(crate) fn icon_weight(style: Option<lp::LayoutStyleView<'_>>) -> i32 {
    style
        .filter(|ls| ls.has_text_style())
        .map(|ls| ls.text_style().font_weight() as i32)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Symbol metrics (iOS)
// ---------------------------------------------------------------------------

/// Whether icons lay out at their symbol's own frame ([`register_icon_symbol_metrics`]) rather
/// than in a square box. Set by hosts whose icon renderer draws font symbols (iOS).
static SYMBOL_METRICS_MODE: AtomicBool = AtomicBool::new(false);
/// Bumped on every registration and mode change.
static SYMBOL_METRICS_GENERATION: AtomicU64 = AtomicU64::new(0);

/// `(name hash, CSS weight)` -> `(width, height)` per point of size.
fn metrics() -> &'static RwLock<HashMap<(u64, i32), (f32, f32)>> {
    static METRICS: std::sync::OnceLock<RwLock<HashMap<(u64, i32), (f32, f32)>>> =
        std::sync::OnceLock::new();
    METRICS.get_or_init(|| RwLock::new(HashMap::new()))
}

fn name_hash(name: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.trim().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Makes icons lay out at their registered symbol frames (`true`) or in square boxes (`false`,
/// the default).
pub fn set_icon_symbol_metrics_mode(on: bool) {
    SYMBOL_METRICS_MODE.store(on, Ordering::SeqCst);
    SYMBOL_METRICS_GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// Whether icons lay out at registered symbol frames.
pub fn icon_symbol_metrics_mode() -> bool {
    SYMBOL_METRICS_MODE.load(Ordering::SeqCst)
}

/// Records that icon `name` drawn at CSS `weight` (0: unset) has a frame of `width_per_pt` x
/// `height_per_pt` per point of size. Non-finite or negative ratios are ignored.
pub fn register_icon_symbol_metrics(
    name: &str,
    weight: i32,
    width_per_pt: f32,
    height_per_pt: f32,
) {
    let ok = |v: f32| v.is_finite() && v >= 0.0;
    if name.trim().is_empty() || !ok(width_per_pt) || !ok(height_per_pt) {
        return;
    }
    if let Ok(mut m) = metrics().write() {
        let key = (name_hash(name), weight);
        if m.get(&key) == Some(&(width_per_pt, height_per_pt)) {
            return;
        }
        m.insert(key, (width_per_pt, height_per_pt));
    }
    SYMBOL_METRICS_GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// Changes on every registration or mode change, for caches keyed by icon layout.
pub fn icon_symbol_metrics_generation() -> u64 {
    SYMBOL_METRICS_GENERATION.load(Ordering::SeqCst)
}

/// Forgets the metrics of `name` (tests).
#[cfg(test)]
pub(crate) fn forget_icon_symbol_metrics(name: &str) {
    if let Ok(mut m) = metrics().write() {
        let h = name_hash(name);
        m.retain(|(k, _), _| *k != h);
    }
}

/// The content size, in dp, of an icon named `name` at CSS `weight` and `point_dp`: a square in
/// the default mode; the registered symbol frame in symbol mode, or `None` when its metrics are
/// not registered yet.
pub(crate) fn icon_content_size_dp(name: &str, weight: i32, point_dp: f32) -> Option<(f32, f32)> {
    content_size_in_mode(icon_symbol_metrics_mode(), name, weight, point_dp)
}

fn content_size_in_mode(
    symbol_mode: bool,
    name: &str,
    weight: i32,
    point_dp: f32,
) -> Option<(f32, f32)> {
    if !symbol_mode || name.trim().is_empty() {
        // A square of the icon's size; an empty name draws nothing in that box on every
        // platform.
        return Some((point_dp, point_dp));
    }
    if crate::token_resolver::has_ios_vector_icon_glyph(name) {
        return Some((point_dp, point_dp));
    }
    let m = metrics().read().ok()?;
    m.get(&(name_hash(name), weight)).map(|&(w, h)| (w * point_dp, h * point_dp))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_precedence_width_then_typed_size_then_font_size_then_default() {
        let none = |_: &str| None;
        let mut n = lp::UINode::new();
        n.set_type(lp::NodeType::Icon);
        assert_eq!(icon_point_size_dp(n.as_view(), None, &none), ICON_DEFAULT_DP);
        n.layout_style_mut().text_style_mut().font_size_mut().set_dp(18.0);
        assert_eq!(icon_point_size_dp(n.as_view(), Some(n.layout_style()), &none), 18.0);
        n.set_size(lp::ComponentSize::Xl);
        assert_eq!(icon_point_size_dp(n.as_view(), Some(n.layout_style()), &none), 32.0);
        n.layout_style_mut().width_mut().set_dp(40.0);
        assert_eq!(icon_point_size_dp(n.as_view(), Some(n.layout_style()), &none), 40.0);
        n.layout_style_mut().width_mut().set_token_key("--icon-w");
        let tok = |k: &str| (k == "--icon-w").then_some(28.0);
        assert_eq!(icon_point_size_dp(n.as_view(), Some(n.layout_style()), &tok), 28.0);
    }

    #[test]
    fn name_order_and_bound_or_percent_icons_stay_hybrid() {
        let mut n = lp::UINode::new();
        n.set_type(lp::NodeType::Icon);
        let mut prop = lp::LiteralValue::new();
        prop.set_string_value("share");
        n.component_props_mut().insert("name", prop);
        assert_eq!(icon_name(n.as_view()), "share");
        n.set_form_field_name("menu");
        assert_eq!(icon_name(n.as_view()), "menu");
        n.set_text_value("favorite");
        assert_eq!(icon_name(n.as_view()), "favorite");
        assert!(!icon_stays_hybrid(n.as_view(), None));

        let mut pct = n.clone();
        pct.layout_style_mut().text_style_mut().font_size_mut().set_percentage(1.5);
        assert!(icon_stays_hybrid(pct.as_view(), Some(pct.layout_style())));

        let mut bound = n.clone();
        let mut b = lp::StateBinding::new();
        b.set_key("name");
        bound.state_bindings_mut().push(b);
        assert!(icon_stays_hybrid(bound.as_view(), None));
    }

    #[test]
    fn symbol_mode_reads_registered_frames() {
        // The global mode is left alone: other tests build scenes concurrently.
        let name = "test_symbol_heart";
        forget_icon_symbol_metrics(name);
        assert_eq!(content_size_in_mode(false, name, 0, 20.0), Some((20.0, 20.0)));
        assert_eq!(content_size_in_mode(true, name, 0, 20.0), None, "unregistered");
        assert_eq!(content_size_in_mode(true, "", 0, 20.0), Some((20.0, 20.0)));
        let g = icon_symbol_metrics_generation();
        register_icon_symbol_metrics(name, 0, 1.1, 0.95);
        assert!(icon_symbol_metrics_generation() > g);
        let (w, h) = content_size_in_mode(true, name, 0, 20.0).unwrap();
        assert!((w - 22.0).abs() < 1e-4 && (h - 19.0).abs() < 1e-4);
        assert_eq!(content_size_in_mode(true, name, 700, 20.0), None, "weights are separate");
        register_icon_symbol_metrics(name, 0, f32::NAN, 1.0);
        assert!(content_size_in_mode(true, name, 0, 20.0).is_some(), "bad ratios are ignored");
        forget_icon_symbol_metrics(name);
    }
}
