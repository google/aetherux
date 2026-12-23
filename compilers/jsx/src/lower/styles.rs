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

//! Style lowering: the `style` attribute in every form the dialect accepts
//! (`apply_style_expression` -- object literals, `StyleSheet.create` entries,
//! arrays, conditionals and bound values), the per-key writer
//! (`apply_static_style`, `bind_style`, `apply_style_kv` over
//! `aether_style_kv`) with its AE1067/AE1068 outcomes, and the stylesheet
//! declarations collected before lowering. Moved verbatim from `lower.rs`
//! (Stage 2.1) into a child module, so `use super::*` sees every private field
//! and helper. Every key and every static value here is borrowed from the
//! source text (`&'a str`, or a `Cow<'a, str>` for the few values the
//! compiler has to spell itself, such as a number's text); nothing is copied
//! to be looked up or to feed a setter (5.7).

use super::*;
use layout_rust_proto::StyleOverride;

/// The static entries of one `StyleSheet.create` block, in author order.
///
/// Order matters: entries are applied sequentially, so `{ padding: 8,
/// paddingTop: 0 }` must resolve the way the author wrote it (later wins, as
/// in CSS). A duplicate key keeps its first position and takes the last
/// value, which is what a JavaScript object literal does.
pub type StyleEntries<'a> = Vec<(&'a str, &'a Expression<'a>)>;

pub(super) fn push_style_entry<'a>(
    entries: &mut StyleEntries<'a>,
    key: &'a str,
    value: &'a Expression<'a>,
) {
    match entries.iter_mut().find(|(k, _)| *k == key) {
        Some(slot) => slot.1 = value,
        None => entries.push((key, value)),
    }
}

/// One property a conditional style branch contributes: a value folded at
/// compile time, or an expression lowered to CEL in the view it was written
/// in (a branch may be a style object a caller passed as a prop).
#[derive(Clone)]
pub(super) enum StyleValue<'a> {
    Static(Cow<'a, str>),
    Dynamic(&'a Expression<'a>, View),
}

/// Most steps a static property lookup takes through object spreads,
/// constants and member paths ([`Lowerer::lookup_static_object_prop_in`]).
pub(super) const STATIC_LOOKUP_DEPTH: usize = 8;

/// Most steps [`Lowerer::style_branch_entries`] takes through spreads, array
/// entries and constants.
const STYLE_BRANCH_DEPTH: usize = 32;

/// Most nested helper calls [`Lowerer::style_helper_return`] expands to
/// reach the style a `style={helper(...)}` returns.
const STYLE_HELPER_DEPTH: usize = 8;

/// What a static lookup of one property of an object found.
enum StaticProp<'a> {
    /// The value the property is last set to, with the view it was written in.
    Found(&'a Expression<'a>, View),
    /// The object is known, and does not have the property.
    Absent,
    /// The object, or a spread or computed key after the property's last
    /// setting, cannot be seen into.
    Unknown,
}

/// The properties one conditional style branch contributes, in author order.
pub(super) type BranchEntries<'a> = Vec<(&'a str, StyleValue<'a>)>;

/// Dual-edge style shorthands (`paddingHorizontal`, `marginVertical`,
/// `paddingInline`, ...) and the two typed edge [`StyleField`] keys one value
/// of them sets. A logical inline shorthand (`paddingInline`) maps to the
/// physical `Left` / `Right` pair: one value sets both inline edges, which
/// are the left and right edges in either direction. Accepts camelCase and
/// kebab-case keys.
pub(super) fn dual_edge_style_keys(key: &str) -> Option<(&'static str, &'static str)> {
    match aether_style_kv::normalize_style_key(key).as_ref() {
        "paddingHorizontal" | "paddingInline" => Some(("paddingLeft", "paddingRight")),
        "paddingVertical" | "paddingBlock" => Some(("paddingTop", "paddingBottom")),
        "marginHorizontal" | "marginInline" => Some(("marginLeft", "marginRight")),
        "marginVertical" | "marginBlock" => Some(("marginTop", "marginBottom")),
        "hitSlopHorizontal" => Some(("hitSlopLeft", "hitSlopRight")),
        "hitSlopVertical" => Some(("hitSlopTop", "hitSlopBottom")),
        "insetInline" => Some(("left", "right")),
        "insetBlock" => Some(("top", "bottom")),
        "placeItems" => Some(("alignItems", "justifyItems")),
        "placeSelf" => Some(("alignSelf", "justifySelf")),
        _ => None,
    }
}

/// Four-edge box shorthands (`inset`) and the four typed [`StyleField`] keys
/// (`top`, `right`, `bottom`, `left`) one value of them sets.
pub(super) fn quad_edge_style_keys(key: &str) -> Option<[&'static str; 4]> {
    match aether_style_kv::normalize_style_key(key).as_ref() {
        "inset" => Some(["top", "right", "bottom", "left"]),
        _ => None,
    }
}

/// The longhands of a CSS two-value logical shorthand (`paddingInline: '8px
/// 16px'`): `(first, second)` value's key. The inline ones stay logical
/// (`paddingInlineStart` / `paddingInlineEnd`), since which physical edge
/// is the start depends on the direction; the block ones are `Top` /
/// `Bottom`, Aether having horizontal writing modes only. The RN axis
/// shorthands (`paddingHorizontal`) take a single value.
fn two_value_longhands(key: &str) -> Option<(&'static str, &'static str)> {
    match aether_style_kv::normalize_style_key(key).as_ref() {
        "paddingInline" => Some(("paddingInlineStart", "paddingInlineEnd")),
        "marginInline" => Some(("marginInlineStart", "marginInlineEnd")),
        "insetInline" => Some(("insetInlineStart", "insetInlineEnd")),
        "paddingBlock" => Some(("paddingTop", "paddingBottom")),
        "marginBlock" => Some(("marginTop", "marginBottom")),
        "insetBlock" => Some(("top", "bottom")),
        "placeItems" => Some(("alignItems", "justifyItems")),
        "placeSelf" => Some(("alignSelf", "justifySelf")),
        _ => None,
    }
}

/// The whitespace-separated tokens of a CSS value, ignoring whitespace
/// inside parentheses (`calc(1px + 2px) 4px` is two tokens).
fn css_value_tokens(value: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut depth = 0usize;
    let mut start: Option<usize> = None;
    for (i, c) in value.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            c if c.is_whitespace() && depth == 0 => {
                if let Some(s) = start.take() {
                    tokens.push(&value[s..i]);
                }
                continue;
            }
            _ => {}
        }
        if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        tokens.push(&value[s..]);
    }
    tokens
}

/// Clears the logical `start` / `end` edges a logical inline shorthand
/// (`paddingInline`) sets, so the physical pair it is written as instead
/// wins: the core lets a logical edge override the physical one on its side.
fn clear_logical_inline_edges(node: &mut UINodeMut<'_>, key: &str) {
    fn clear(mut edges: layout_rust_proto::EdgeInsetsMut<'_>) {
        edges.clear_start();
        edges.clear_end();
    }
    if !node.has_layout_style() {
        return;
    }
    let mut ls = node.layout_style_mut();
    match aether_style_kv::normalize_style_key(key).as_ref() {
        "paddingInline" if ls.has_padding() => clear(ls.padding_mut()),
        "marginInline" if ls.has_margin() => clear(ls.margin_mut()),
        "insetInline" if ls.has_inset() => clear(ls.inset_mut()),
        "paddingStart" | "paddingInlineStart" if ls.has_padding() => ls.padding_mut().clear_start(),
        "paddingEnd" | "paddingInlineEnd" if ls.has_padding() => ls.padding_mut().clear_end(),
        "marginStart" | "marginInlineStart" if ls.has_margin() => ls.margin_mut().clear_start(),
        "marginEnd" | "marginInlineEnd" if ls.has_margin() => ls.margin_mut().clear_end(),
        "insetInlineStart" | "positionStart" | "start" if ls.has_inset() => {
            ls.inset_mut().clear_start()
        }
        "insetInlineEnd" | "positionEnd" | "end" if ls.has_inset() => ls.inset_mut().clear_end(),
        _ => {}
    }
}

/// Whether the lowered expression `e` can evaluate to a string constant of
/// more than one CSS token (`'8px 16px'`), which a single edge's override
/// cannot carry.
pub(super) fn cel_has_multi_token_string(e: &expr_rust_proto::ExprView<'_>) -> bool {
    if e.has_const_expr() {
        let c = e.const_expr();
        return c.has_string_value()
            && c.string_value().to_str().is_ok_and(|s| css_value_tokens(s).len() > 1);
    }
    if e.has_call_expr() {
        let call = e.call_expr();
        return (call.has_target() && cel_has_multi_token_string(&call.target()))
            || call.args().iter().any(|arg| cel_has_multi_token_string(&arg));
    }
    if e.has_list_expr() {
        return e.list_expr().elements().iter().any(|el| cel_has_multi_token_string(&el));
    }
    false
}

/// Parses a CSS `flex` shorthand string into `(flexGrow, flexShrink, Option<flexBasis>)`.
pub(super) fn parse_flex_shorthand_tokens(val: &str) -> Option<(String, String, Option<String>)> {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Some((String::new(), String::new(), Some(String::new())));
    }
    let parts = css_value_tokens(trimmed);
    match parts.as_slice() {
        [word] if word.eq_ignore_ascii_case("none") => {
            Some(("0".to_string(), "0".to_string(), Some("auto".to_string())))
        }
        [word] if word.eq_ignore_ascii_case("auto") => {
            Some(("1".to_string(), "1".to_string(), Some("auto".to_string())))
        }
        [word] if word.eq_ignore_ascii_case("initial") => {
            Some(("0".to_string(), "1".to_string(), Some("auto".to_string())))
        }
        [single] => {
            if single.parse::<f32>().is_ok() {
                Some(((*single).to_string(), "1".to_string(), None))
            } else {
                Some(("1".to_string(), "1".to_string(), Some((*single).to_string())))
            }
        }
        [first, second] => {
            first.parse::<f32>().ok()?;
            if second.parse::<f32>().is_ok() {
                Some(((*first).to_string(), (*second).to_string(), None))
            } else {
                Some(((*first).to_string(), "1".to_string(), Some((*second).to_string())))
            }
        }
        [first, second, third] => {
            first.parse::<f32>().ok()?;
            second.parse::<f32>().ok()?;
            Some(((*first).to_string(), (*second).to_string(), Some((*third).to_string())))
        }
        _ => None,
    }
}

/// Projects a dynamic `flex` CEL expression (including `?:` ternaries with multi-token string
/// constants like `on ? '1 0 auto' : '0'`) into `(flexGrow, flexShrink, Option<flexBasis>)`
/// CEL expressions when every leaf constant is a valid `flex` shorthand.
pub(super) fn try_project_dynamic_flex_shorthand(
    e: &expr_rust_proto::ExprView<'_>,
) -> Option<(ProtoExpr, ProtoExpr, Option<ProtoExpr>)> {
    fn project_node(
        e: &expr_rust_proto::ExprView<'_>,
        has_explicit_basis: &mut bool,
    ) -> Option<(ProtoExpr, ProtoExpr, ProtoExpr)> {
        if e.has_const_expr() {
            let c = e.const_expr();
            let (g, s, b) = if c.has_string_value() {
                let raw = c.string_value().to_str().ok()?;
                let (g, s, b_opt) = parse_flex_shorthand_tokens(raw)?;
                if b_opt.as_deref().is_some_and(|v| !v.is_empty()) {
                    *has_explicit_basis = true;
                }
                let b = b_opt.unwrap_or_else(|| {
                    if raw.trim().is_empty() {
                        String::new()
                    } else {
                        "0%".to_string()
                    }
                });
                (g, s, b)
            } else if c.has_int64_value() {
                (c.int64_value().to_string(), "1".to_string(), "0%".to_string())
            } else if c.has_uint64_value() {
                (c.uint64_value().to_string(), "1".to_string(), "0%".to_string())
            } else if c.has_double_value() {
                (c.double_value().to_string(), "1".to_string(), "0%".to_string())
            } else {
                return None;
            };
            let make_str = |val: &str| {
                let mut out = ProtoExpr::new();
                out.const_expr_mut().set_string_value(val);
                out
            };
            return Some((make_str(&g), make_str(&s), make_str(&b)));
        }
        if e.has_call_expr() {
            let call = e.call_expr();
            if call.function().to_str().ok() == Some("_?_:_") && call.args().len() == 3 {
                let cond = call.args().get(0)?;
                let then_arg = call.args().get(1)?;
                let else_arg = call.args().get(2)?;
                let (tg, ts, tb) = project_node(&then_arg, has_explicit_basis)?;
                let (eg, es, eb) = project_node(&else_arg, has_explicit_basis)?;
                let make_ternary = |t: ProtoExpr, f: ProtoExpr| {
                    let mut out = ProtoExpr::new();
                    let mut c_mut = out.call_expr_mut();
                    c_mut.set_function("_?_:_");
                    let mut args = c_mut.args_mut();
                    let mut cond_owned = ProtoExpr::new();
                    cond_owned.copy_from(cond);
                    args.push(cond_owned);
                    args.push(t);
                    args.push(f);
                    out
                };
                return Some((make_ternary(tg, eg), make_ternary(ts, es), make_ternary(tb, eb)));
            }
        }
        None
    }

    let mut has_explicit_basis = false;
    let (g, s, b) = project_node(e, &mut has_explicit_basis)?;
    Some((g, s, has_explicit_basis.then_some(b)))
}

fn try_eval_const_cel_string(e: &expr_rust_proto::ExprView<'_>) -> Option<String> {
    if e.has_const_expr() {
        let c = e.const_expr();
        if c.has_string_value() {
            return c.string_value().to_str().ok().map(str::to_owned);
        }
        if c.has_int64_value() {
            return Some(c.int64_value().to_string());
        }
        if c.has_uint64_value() {
            return Some(c.uint64_value().to_string());
        }
        if c.has_double_value() {
            return Some(c.double_value().to_string());
        }
        if c.has_bool_value() {
            return Some(c.bool_value().to_string());
        }
        return None;
    }
    if e.has_call_expr() {
        let call = e.call_expr();
        let func = call.function().to_str().ok()?;
        if func == "_+_" && call.args().len() == 2 {
            let lhs = try_eval_const_cel_string(&call.args().get(0)?)?;
            let rhs = try_eval_const_cel_string(&call.args().get(1)?)?;
            return Some(format!("{lhs}{rhs}"));
        }
        if func == "string" && call.args().len() == 1 {
            return try_eval_const_cel_string(&call.args().get(0)?);
        }
    }
    None
}

fn is_border_style_keyword(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "solid"
            | "dashed"
            | "dotted"
            | "double"
            | "none"
            | "hidden"
            | "groove"
            | "ridge"
            | "inset"
            | "outset"
    )
}

/// Projects a dynamic `border` shorthand CEL expression (such as template concatenation
/// `` `2px solid ${borderColor}` `` or a `?:` ternary of CSS border shorthand strings)
/// into `(borderWidth, borderStyle, borderColor)` CEL expressions.
pub(super) fn try_project_dynamic_border_shorthand(
    e: &expr_rust_proto::ExprView<'_>,
) -> Option<(ProtoExpr, ProtoExpr, ProtoExpr)> {
    let make_str = |val: &str| {
        let mut out = ProtoExpr::new();
        out.const_expr_mut().set_string_value(val);
        out
    };
    if e.has_const_expr() && e.const_expr().has_string_value() {
        let raw = e.const_expr().string_value().to_str().ok()?.trim();
        if raw.eq_ignore_ascii_case("none") || raw == "0" {
            return Some((make_str("0px"), make_str("none"), make_str("transparent")));
        }
        match css_value_tokens(raw).as_slice() {
            [w, s, c] if is_border_style_keyword(s) => {
                return Some((make_str(w), make_str(s), make_str(c)));
            }
            [w, s] if is_border_style_keyword(s) => {
                return Some((make_str(w), make_str(s), make_str("currentColor")));
            }
            _ => return None,
        }
    }
    if e.has_call_expr() {
        let call = e.call_expr();
        let fn_name = call.function().to_str().ok()?;
        if fn_name == "_+_" && call.args().len() == 2 {
            let left = call.args().get(0)?;
            let right = call.args().get(1)?;
            if left.has_const_expr() && left.const_expr().has_string_value() {
                let prefix = left.const_expr().string_value().to_str().ok()?;
                if let [w, s] = css_value_tokens(prefix).as_slice() {
                    if is_border_style_keyword(s) {
                        let mut color_owned = ProtoExpr::new();
                        color_owned.copy_from(right);
                        return Some((make_str(w), make_str(s), color_owned));
                    }
                }
            }
        }
        if fn_name == "_?_:_" && call.args().len() == 3 {
            let cond = call.args().get(0)?;
            let then_arg = call.args().get(1)?;
            let else_arg = call.args().get(2)?;
            let (tw, ts, tc) = try_project_dynamic_border_shorthand(&then_arg)?;
            let (ew, es, ec) = try_project_dynamic_border_shorthand(&else_arg)?;
            let merge_branch = |t: ProtoExpr, f: ProtoExpr| -> ProtoExpr {
                if t.has_const_expr()
                    && f.has_const_expr()
                    && t.const_expr().has_string_value()
                    && f.const_expr().has_string_value()
                    && t.const_expr().string_value() == f.const_expr().string_value()
                {
                    return t;
                }
                let mut out = ProtoExpr::new();
                let mut c_mut = out.call_expr_mut();
                c_mut.set_function("_?_:_");
                let mut args = c_mut.args_mut();
                let mut cond_owned = ProtoExpr::new();
                cond_owned.copy_from(cond);
                args.push(cond_owned);
                args.push(t);
                args.push(f);
                out
            };
            return Some((merge_branch(tw, ew), merge_branch(ts, es), merge_branch(tc, ec)));
        }
    }
    None
}

/// Adds `entry` to a branch's property list the way an object literal
/// evaluates: a repeated key keeps its first position and takes the last value.
/// A dual-edge shorthand is added as its two edge longhands, so that a
/// conditional branch binds the typed edge fields.
pub(super) fn upsert_style_value<'a>(
    entries: &mut BranchEntries<'a>,
    entry: (&'a str, StyleValue<'a>),
) {
    if let Some((k1, k2)) = dual_edge_style_keys(entry.0) {
        if let (Some((first_key, second_key)), StyleValue::Static(s)) =
            (two_value_longhands(entry.0), &entry.1)
        {
            if let [first, second] = css_value_tokens(s).as_slice() {
                let (first, second) = (first.to_string(), second.to_string());
                upsert_style_value(entries, (first_key, StyleValue::Static(Cow::Owned(first))));
                upsert_style_value(entries, (second_key, StyleValue::Static(Cow::Owned(second))));
                return;
            }
        }
        upsert_style_value(entries, (k1, entry.1.clone()));
        upsert_style_value(entries, (k2, entry.1));
        return;
    }
    if let Some([t, r, b, l]) = quad_edge_style_keys(entry.0) {
        if let StyleValue::Static(s) = &entry.1 {
            let expanded = match css_value_tokens(s).as_slice() {
                [a] => Some([*a, *a, *a, *a]),
                [v, h] => Some([*v, *h, *v, *h]),
                [top, h, bot] => Some([*top, *h, *bot, *h]),
                [top, right, bot, left] => Some([*top, *right, *bot, *left]),
                _ => None,
            };
            if let Some(vals) = expanded {
                let owned: [String; 4] = vals.map(str::to_owned);
                for (edge, val) in [t, r, b, l].into_iter().zip(owned) {
                    upsert_style_value(entries, (edge, StyleValue::Static(Cow::Owned(val))));
                }
                return;
            }
        } else {
            for edge in [t, r, b, l] {
                upsert_style_value(entries, (edge, entry.1.clone()));
            }
            return;
        }
    }
    if aether_style_kv::normalize_style_key(entry.0) == "flex" {
        match &entry.1 {
            StyleValue::Static(s) => {
                if css_value_tokens(s).len() <= 1
                    && !s.trim().eq_ignore_ascii_case("none")
                    && !s.trim().eq_ignore_ascii_case("auto")
                    && !s.trim().eq_ignore_ascii_case("initial")
                {
                    upsert_style_value(entries, ("flexGrow", entry.1));
                    return;
                }
                if let Some((grow, shrink, basis)) = parse_flex_shorthand_tokens(s) {
                    upsert_style_value(entries, ("flexGrow", StyleValue::Static(Cow::Owned(grow))));
                    upsert_style_value(
                        entries,
                        ("flexShrink", StyleValue::Static(Cow::Owned(shrink))),
                    );
                    if let Some(b) = basis {
                        upsert_style_value(
                            entries,
                            ("flexBasis", StyleValue::Static(Cow::Owned(b))),
                        );
                    }
                    return;
                }
            }
            StyleValue::Dynamic(..) => {
                upsert_style_value(entries, ("flexGrow", entry.1));
                return;
            }
        }
    }
    match entries.iter_mut().find(|(k, _)| *k == entry.0) {
        Some(slot) => slot.1 = entry.1,
        None => entries.push(entry),
    }
}

/// The key a dynamic style value is bound under: a [`StyleField`]'s own key
/// (`background`, `color`, `opacity`, `borderRadius`, ...) when the property
/// is one, which lowers to a `StyleOverride`; else the string key of a
/// `StateBinding`, with the React Native and CSS spellings folded.
pub(super) fn style_binding_key(key: &str) -> &str {
    match aether_style_kv::normalize_style_key(key).as_ref() {
        "align" => return "textAlign",
        "start" => return "left",
        "end" => return "right",
        _ => {}
    }
    if let Some(spec) =
        aether_style_kv::style_field_for_key(key).and_then(aether_style_kv::style_field_spec)
    {
        return spec.key;
    }
    match key {
        "flexDirection" => "direction",
        "cornerRadius" => "borderRadius",
        "backgroundColor" => "background",
        "textDecorationLine" => "textDecoration",
        other => other,
    }
}

/// Bookkeeping for one `style={...}` expression. Entries apply in author
/// order and later entries win, so a conditional entry needs to know what it
/// overrides (that is its value while the condition is false), and a later
/// static entry retires an earlier conditional one.
///
/// Two small vectors rather than maps: a style object has a handful of
/// properties, the keys are borrowed from the source, and the compiler keeps
/// one scope and reuses its buffers for every `style` expression it lowers
/// (`apply_style_expression`), so a static property costs no allocation.
#[derive(Default)]
pub(super) struct StyleScope<'a> {
    /// Raw key -> the last static value this expression applied, in the
    /// order the keys were first applied.
    statics: Vec<(&'a str, Cow<'a, str>)>,
    /// Binding keys (see [`style_binding_key`]) this expression created.
    /// Other bindings on the node -- an explicit `backgroundColor={...}`
    /// attribute -- are not ours to replace.
    bound: Vec<&'a str>,
    /// Whether a binding this expression made chooses its value by the
    /// theme (see [`cel_has_theme_ternary`]): reported once, as AE1084, when
    /// the expression is done.
    theme_ternary: bool,
    /// Whether a binding this expression made reads a `useMedia` result
    /// (see [`cel_reads_media`]): reported once, as AE1086.
    media_read: bool,
}

impl<'a> StyleScope<'a> {
    /// Empties the scope for the next `style` expression, keeping its buffers.
    fn clear(&mut self) {
        self.statics.clear();
        self.bound.clear();
        self.theme_ternary = false;
        self.media_read = false;
    }

    /// The last static value this expression applied under `key`.
    fn static_value(&self, key: &str) -> Option<&Cow<'a, str>> {
        self.statics.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    fn set_static(&mut self, key: &'a str, value: Cow<'a, str>) {
        match self.statics.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => self.statics.push((key, value)),
        }
    }

    fn remove_static(&mut self, key: &str) {
        if let Some(index) = self.statics.iter().position(|(k, _)| *k == key) {
            self.statics.remove(index);
        }
    }

    /// Whether this expression bound `key` (a binding key) dynamically.
    fn is_bound(&self, key: &str) -> bool {
        self.bound.iter().any(|k| *k == key)
    }

    fn bind(&mut self, key: &'a str) {
        if !self.is_bound(key) {
            self.bound.push(key);
        }
    }

    /// Forgets that `key` was bound; says whether it was.
    fn unbind(&mut self, key: &str) -> bool {
        match self.bound.iter().position(|k| *k == key) {
            Some(index) => {
                self.bound.swap_remove(index);
                true
            }
            None => false,
        }
    }
}

/// The name of a style object's property, or `None` for a key the compiler
/// does not read (numeric, private, computed from an expression).
pub(super) fn style_property_key<'k>(key: &'k PropertyKey<'_>) -> Option<&'k str> {
    match key {
        PropertyKey::StaticIdentifier(ident) => Some(ident.name.as_str()),
        PropertyKey::Identifier(ident) => Some(ident.name.as_str()),
        PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
        _ => None,
    }
}

/// A style entry React ignores: `null`, `undefined`, `false`, `0`, `""`.
pub(super) fn is_empty_style_literal(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::NullLiteral(_) => true,
        Expression::BooleanLiteral(b) => !b.value,
        Expression::NumericLiteral(n) => n.value == 0.0,
        Expression::StringLiteral(s) => s.value.is_empty(),
        Expression::Identifier(id) => id.name == "undefined",
        _ => false,
    }
}

/// How a refused style operand is named in its AE1058 message.
pub(super) fn describe_style_operand(expr: &Expression<'_>) -> String {
    match expr {
        Expression::Identifier(id) => format!("`{}`", id.name),
        Expression::StaticMemberExpression(mem) => match mem.object.get_inner_expression() {
            Expression::Identifier(obj) => format!("`{}.{}`", obj.name, mem.property.name),
            _ => "a member expression".to_string(),
        },
        Expression::CallExpression(_) => "a call".to_string(),
        Expression::LogicalExpression(_) | Expression::ConditionalExpression(_) => {
            "a condition whose branches are not all object literals or StyleSheet entries"
                .to_string()
        }
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::TemplateLiteral(_) => "a non-object literal".to_string(),
        _ => "this syntax".to_string(),
    }
}

/// The state keys that hold the theme, as a lowered binding reads them:
/// `sys.theme` is what `useTheme()`, `useColorScheme()` and `Aether.sys.theme`
/// lower to, `sys.colorScheme` what a `prefers-color-scheme` query reads; the
/// others are the spellings an author may reach for directly.
const THEME_STATE_KEYS: &[&str] = &[KEY_SYS_THEME, "sys.colorScheme", "sys.is_dark", "sys.isDark"];

/// Whether the lowered expression `e` reads the theme anywhere.
fn cel_reads_theme(e: &expr_rust_proto::ExprView<'_>) -> bool {
    let mut reads = false;
    super::snapshot::collect_reads(e, &mut Vec::new(), &mut |name| {
        reads |= THEME_STATE_KEYS.contains(&name);
    });
    reads
}

/// Whether the lowered expression `e` reads a `useMedia` result: a
/// `sys.media.<hash>` key, which a `<source media>` and `useMedia(query)`
/// lower to (AE1086).
pub(super) fn cel_reads_media(e: &expr_rust_proto::ExprView<'_>) -> bool {
    let mut reads = false;
    super::snapshot::collect_reads(e, &mut Vec::new(), &mut |name| {
        reads |= name.starts_with("sys.media.");
    });
    reads
}

/// Whether the lowered expression `e` holds a conditional (`_?_:_`, which
/// both `test ? a : b` and a style operand's `test && {...}` lower to) whose
/// test reads the theme: a value chosen per theme at run time, which a
/// design token with `modes.dark` would resolve in the paint pass (AE1084).
pub(super) fn cel_has_theme_ternary(e: &expr_rust_proto::ExprView<'_>) -> bool {
    if e.has_call_expr() {
        let call = e.call_expr();
        if call.function() == "_?_:_" {
            if let Some(test) = call.args().iter().next() {
                if cel_reads_theme(&test) {
                    return true;
                }
            }
        }
        return (call.has_target() && cel_has_theme_ternary(&call.target()))
            || call.args().iter().any(|arg| cel_has_theme_ternary(&arg));
    }
    if e.has_select_expr() {
        return cel_has_theme_ternary(&e.select_expr().operand());
    }
    if e.has_list_expr() {
        return e.list_expr().elements().iter().any(|el| cel_has_theme_ternary(&el));
    }
    false
}

/// Binds the style property `key` (a [`style_binding_key`]) to `ast`: a
/// `StyleOverride` for a [`StyleField`], a string-keyed `StateBinding` for
/// any other property (web-only ones, custom properties). Only the override
/// styles a node on Android and iOS: the core ignores a string-keyed style
/// binding (`Lowerer::bind_style` reports one, AE1048).
pub(super) fn push_style_binding(node: &mut UINodeMut<'_>, key: &str, ast: ProtoExpr) {
    match aether_style_kv::style_field_for_key(key) {
        Some(field) => {
            let mut overrides = node.style_overrides_mut();
            let mut o = overrides.push_default();
            o.set_field(field);
            o.set_value(ast);
        }
        None => push_binding(node, key, ast),
    }
}

/// Drops the style binding `key` (see [`push_style_binding`]) from `node`.
pub(super) fn remove_style_binding(node: &mut UINodeMut<'_>, key: &str) {
    let Some(field) = aether_style_kv::style_field_for_key(key) else {
        remove_state_binding(node, key);
        return;
    };
    let mut overrides = node.style_overrides_mut();
    if !overrides.iter().any(|o| o.field() == field) {
        return;
    }
    let kept: Vec<StyleOverride> = overrides
        .iter()
        .filter(|o| o.field() != field)
        .map(|view| {
            let mut copy = StyleOverride::new();
            copy.copy_from(view);
            copy
        })
        .collect();
    overrides.clear();
    for o in kept {
        overrides.push(o);
    }
}

/// A `borderStyle` bound to a choice between `solid` and `none` (`isWin ?
/// 'solid' : 'none'`, nested conditionals included), as the `borderWidth`
/// binding that draws the same thing: `none` (or `hidden`) is width 0, and
/// `solid` is the width the node already has -- the `borderWidth` this
/// style expression bound, else the static one it set, else 1 (what a
/// static `borderStyle` alone gives). `None` for any other value, such as a
/// switch to `dashed`, which has no typed binding.
fn border_style_as_width(
    node: UINodeView<'_>,
    ast: &ProtoExpr,
    scope: &StyleScope<'_>,
) -> Option<ProtoExpr> {
    let shown = if scope.is_bound("borderWidth") {
        style_binding_ast(node, "borderWidth")?
    } else if let Some(width) = scope.static_value("borderWidth") {
        cel_string(width)
    } else {
        let mut one = ProtoExpr::new();
        one.const_expr_mut().set_int64_value(1);
        one
    };
    fn rewrite(e: expr_rust_proto::ExprView<'_>, shown: &ProtoExpr) -> Option<ProtoExpr> {
        if e.has_const_expr() && e.const_expr().has_string_value() {
            let word = e.const_expr().string_value().to_str().ok()?.trim().to_ascii_lowercase();
            return match word.as_str() {
                "solid" => Some(shown.clone()),
                "none" | "hidden" => {
                    let mut zero = ProtoExpr::new();
                    zero.const_expr_mut().set_int64_value(0);
                    Some(zero)
                }
                _ => None,
            };
        }
        if e.has_call_expr() && e.call_expr().function() == "_?_:_" {
            let call = e.call_expr();
            let args: Vec<_> = call.args().iter().collect();
            let [test, then, otherwise] = args.as_slice() else {
                return None;
            };
            let mut out = ProtoExpr::new();
            let mut c = out.call_expr_mut();
            c.set_function("_?_:_");
            c.args_mut().push(test.to_owned());
            c.args_mut().push(rewrite(*then, shown)?);
            c.args_mut().push(rewrite(*otherwise, shown)?);
            return Some(out);
        }
        None
    }
    rewrite(ast.as_view(), &shown)
}

/// A copy of the expression the style binding `key` (see
/// [`push_style_binding`]) holds on `node`, if any.
pub(super) fn style_binding_ast(node: UINodeView<'_>, key: &str) -> Option<ProtoExpr> {
    let Some(field) = aether_style_kv::style_field_for_key(key) else {
        return state_binding_ast(node, key);
    };
    let overrides = node.style_overrides();
    let view = overrides.iter().find(|o| o.field() == field)?;
    let mut copy = ProtoExpr::new();
    copy.copy_from(view.value());
    Some(copy)
}

/// Drops the state binding `key` from `node`, if there is one.
pub(super) fn remove_state_binding(node: &mut UINodeMut<'_>, key: &str) {
    let target_field = aether_style_kv::binding_field_for_key(key);
    let matches_key = |b: layout_rust_proto::StateBindingView<'_>| {
        (target_field.is_some() && aether_style_kv::effective_binding_field(b) == target_field)
            || b.key().to_str().unwrap_or("") == key
    };
    let mut bindings = node.state_bindings_mut();
    if !bindings.iter().any(matches_key) {
        return;
    }
    let kept: Vec<StateBinding> = bindings
        .iter()
        .filter(|b| !matches_key(*b))
        .map(|view| {
            let mut copy = StateBinding::new();
            copy.copy_from(view);
            copy
        })
        .collect();
    bindings.clear();
    for binding in kept {
        bindings.push(binding);
    }
}

/// A copy of the expression bound under `key` on `node`, if any.
pub(super) fn state_binding_ast(node: UINodeView<'_>, key: &str) -> Option<ProtoExpr> {
    let target_field = aether_style_kv::binding_field_for_key(key);
    let bindings = node.state_bindings();
    let view = bindings.iter().find(|b| {
        (target_field.is_some() && aether_style_kv::effective_binding_field(*b) == target_field)
            || b.key().to_str().unwrap_or("") == key
    })?;
    let mut copy = ProtoExpr::new();
    copy.copy_from(view.ast());
    Some(copy)
}

/// The style sheets in sight, and the one [`StyleScope`].
#[derive(Default)]
pub(super) struct Styles<'a> {
    /// The entries of every `StyleSheet.create` / `stylex.create` block in
    /// sight, by (module, block, entry): `(m, "styles", "row")` for
    /// `styles.row` written in module `m`, under an importing file's local
    /// name for the block (`alias_stylesheet`) and under `"default"` for a
    /// default export. The module is part of the key so that two files with
    /// a block or entry of the same name do not overwrite each other, and
    /// the map is ordered so that copying one module's blocks into another
    /// is the same on every run (round 3 #14). There is no entry by name
    /// alone: a bare `row` is not a stylesheet's `row`.
    pub(super) table: BTreeMap<(ModuleId, &'a str, &'a str), StyleEntries<'a>>,
    /// Every name bound to such a block, with the module it is bound in.
    pub(super) names: HashSet<(ModuleId, &'a str)>,
    /// The one [`StyleScope`], kept between `style` expressions for its
    /// buffers (see `apply_style_expression`).
    pub(super) scope: StyleScope<'a>,
    /// Static CSS text extracted from inline `<style>{`...`}</style>` elements
    /// on the screen, in render order.
    pub(super) inline_css: Vec<String>,
}

impl<'a> Lowerer<'a> {
    pub(super) fn check_style_object_expression(
        &mut self,
        expr: &'a Expression<'a>,
        tag_name: &str,
        node_id: Option<&str>,
    ) {
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            Expression::ObjectExpression(obj) => {
                let mut has_flex_display = false;
                let mut flex_direction: Option<&str> = None;
                let file_path_str = self.walk.file_path.to_string_lossy();

                for prop in &obj.properties {
                    if let ObjectPropertyKind::ObjectProperty(p) = prop {
                        let prop_name = match &p.key {
                            PropertyKey::StaticIdentifier(id) => id.name.as_str(),
                            PropertyKey::Identifier(id) => id.name.as_str(),
                            PropertyKey::StringLiteral(s) => s.value.as_str(),
                            _ => "",
                        };

                        if prop_name == "display" {
                            if let Expression::StringLiteral(s) = p.value.without_parentheses() {
                                if s.value == "flex" {
                                    has_flex_display = true;
                                }
                            }
                        }
                        if prop_name == "flexDirection" {
                            if let Expression::StringLiteral(s) = p.value.without_parentheses() {
                                flex_direction = Some(s.value.as_str());
                            }
                        }

                        // AE1024: Web-Only CSS Property Discarded (only warn on layout-divergent
                        // Tier 2B properties)
                        let is_divergent_web_only = aether_style_kv::classify_web_only_style_key(
                            prop_name,
                        ) == Some(
                            aether_style_kv::WebOnlyKind::Divergent,
                        ) && !(prop_name == "boxSizing"
                            && matches!(p.value.without_parentheses(), Expression::StringLiteral(s) if s.value.as_str().trim() == "border-box"));
                        if is_divergent_web_only {
                            let span = self.resolve_source_span(
                                p.span.start as usize,
                                (p.span.end.saturating_sub(p.span.start)) as usize,
                            );
                            let mut diag = AetherDiagnostic::warning_code(
                                DiagnosticCode::WebOnlyCssPropertyDiscarded,
                                &format!("CSS property '{}' is web-only and ignored by native mobile renderers.", prop_name),
                                &*file_path_str,
                            )
                            .with_span(span)
                            .with_explanation(
                                "Native mobile UI frameworks (Jetpack Compose / SwiftUI) do not support desktop browser CSS layout and cursor properties.",
                            )
                            .with_suggested_fix("Remove web-only CSS properties or move to a global *.web.css file.");
                            if !tag_name.is_empty() {
                                diag = diag.with_component_name(tag_name);
                            }
                            if let Some(nid) = node_id {
                                diag = diag.with_node_id(nid);
                            }
                            self.sink.push(diag);
                        }

                        // Value checks: AE1030 (hex colors)
                        if let Expression::StringLiteral(s) = p.value.without_parentheses() {
                            let val_str = s.value.as_str().trim();
                            let bytes = val_str.as_bytes();

                            // AE1030: Hardcoded Color Literal
                            if bytes.len() >= 4
                                && bytes[0] == b'#'
                                && (bytes.len() == 4 || bytes.len() == 7 || bytes.len() == 9)
                                && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
                            {
                                let span = self.resolve_source_span(
                                    p.span.start as usize,
                                    (p.span.end.saturating_sub(p.span.start)) as usize,
                                );
                                let mut diag = AetherDiagnostic::suggestion_code(
                                    DiagnosticCode::HardcodedColorLiteral,
                                    &format!("Consider using a design token instead of hardcoded hex color '{}'.", val_str),
                                    &*file_path_str,
                                )
                                .with_span(span)
                                .with_explanation(
                                    "Hardcoded color values bypass Aether's dynamic theming and dark mode system. Design tokens adapt automatically to system theme changes.",
                                )
                                .with_suggested_fix("Use a theme token (e.g. 'var(--color-primary)' or 'useTheme()').");
                                if !tag_name.is_empty() {
                                    diag = diag.with_component_name(tag_name);
                                }
                                if let Some(nid) = node_id {
                                    diag = diag.with_node_id(nid);
                                }
                                self.sink.push(diag);
                            }
                        }
                    }
                }

                // AE1033: Prefer Semantic Layout Component
                if matches!(tag_name, "Box" | "div" | "View") && has_flex_display {
                    if let Some(dir) = flex_direction {
                        let semantic = if dir == "row" || dir == "row-reverse" {
                            "HStack"
                        } else if dir == "column" || dir == "column-reverse" {
                            "VStack"
                        } else {
                            ""
                        };
                        if !semantic.is_empty() {
                            let span = self.resolve_source_span(
                                obj.span.start as usize,
                                (obj.span.end.saturating_sub(obj.span.start)) as usize,
                            );
                            let mut diag = AetherDiagnostic::suggestion_code(
                                DiagnosticCode::PreferSemanticLayout,
                                &format!("Consider using '<{}>' instead of generic flex {}.", semantic, tag_name),
                                &*file_path_str,
                            )
                            .with_span(span)
                            .with_explanation(
                                "<HStack> and <VStack> are semantic layout primitives that transcode directly to optimized native stack layouts with smaller Protobuf IR.",
                            )
                            .with_suggested_fix(&format!("Replace <{}> with <{}>.", tag_name, semantic));
                            if !tag_name.is_empty() {
                                diag = diag.with_component_name(tag_name);
                            }
                            if let Some(nid) = node_id {
                                diag = diag.with_node_id(nid);
                            }
                            self.sink.push(diag);
                        }
                    }
                }
            }
            Expression::ArrayExpression(arr) => {
                for elem in &arr.elements {
                    if let Some(e) = elem.as_expression() {
                        self.check_style_object_expression(e, tag_name, node_id);
                    }
                }
            }
            _ => {}
        }
    }

    /// Reads `var_name = StyleSheet.create({..})` (or `stylex.create`) into
    /// the stylesheet table, checking each style object as it goes. Says
    /// whether `init` was such a call.
    pub(super) fn extract_stylesheet_from_expression(
        &mut self,
        var_name: &'a str,
        init: &'a Expression<'a>,
    ) -> bool {
        let unwrapped = init.without_parentheses();
        let mut is_stylesheet = false;
        let obj_opt: Option<&'a ObjectExpression<'a>> = match unwrapped {
            Expression::CallExpression(call) => {
                let path = self.get_callee_path(&call.callee);
                if matches!(path.as_slice(), ["StyleSheet", "create"] | ["stylex", "create"]) {
                    is_stylesheet = true;
                    self.styles.names.insert((self.walk.module, var_name));
                    call.arguments.first().and_then(|a| a.as_expression()).and_then(|e| {
                        match e.without_parentheses() {
                            Expression::ObjectExpression(obj) => Some(&**obj),
                            _ => None,
                        }
                    })
                } else {
                    None
                }
            }
            _ => None,
        };

        if let Some(obj) = obj_opt {
            for prop in &obj.properties {
                if let ObjectPropertyKind::ObjectProperty(p) = prop {
                    self.check_style_object_expression(&p.value, "", None);
                    let class_name = match &p.key {
                        PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                        PropertyKey::Identifier(id) => Some(id.name.as_str()),
                        PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                        _ => None,
                    };
                    if let Some(c_name) = class_name {
                        if let Expression::ObjectExpression(style_props_obj) =
                            p.value.without_parentheses()
                        {
                            let mut kv_map: StyleEntries<'a> = Vec::new();
                            for sp in &style_props_obj.properties {
                                if let ObjectPropertyKind::ObjectProperty(sp_prop) = sp {
                                    if let Some(pk) = style_property_key(&sp_prop.key) {
                                        push_style_entry(&mut kv_map, pk, &sp_prop.value);
                                    }
                                }
                            }
                            self.styles.table.insert((self.walk.module, var_name, c_name), kv_map);
                        }
                    }
                }
            }
        }
        is_stylesheet
    }

    /// [`Self::extract_stylesheet_from_expression`] for each declarator of a
    /// statement; a declarator that is one is classified a
    /// [`Binding::StyleSheet`].
    pub(super) fn extract_stylesheet_declarations(
        &mut self,
        var_decl: &'a VariableDeclaration<'a>,
    ) {
        for decl in &var_decl.declarations {
            if let BindingPattern::BindingIdentifier(ident) = &decl.id {
                let var_name = ident.name.as_str();
                if let Some(init) = &decl.init {
                    if self.extract_stylesheet_from_expression(var_name, init) {
                        self.classify(ident.symbol_id.get(), Binding::StyleSheet { init });
                    }
                }
            }
        }
    }

    /// Registers the entries of `from`'s `StyleSheet.create` block `block`
    /// in module `to` under `alias` as well: the local name an import
    /// specifier binds it to in the importing file, or `default` (with `from`
    /// and `to` the same module) for a block a module default-exports.
    pub(super) fn alias_stylesheet(
        &mut self,
        from: ModuleId,
        block: &str,
        to: ModuleId,
        alias: &'a str,
    ) {
        self.alias_blocks(from, to, alias, |b| b == block);
    }

    /// Registers every block of `from` in module `to` under `alias`
    /// (`import * as alias`).
    pub(super) fn alias_all_stylesheets(&mut self, from: ModuleId, to: ModuleId, alias: &'a str) {
        self.alias_blocks(from, to, alias, |_| true);
    }

    /// Copies the entries of `from`'s blocks that `wanted` accepts into `to`
    /// under `alias`. Blocks are visited in key order, so when two of them
    /// share an entry name, the same one wins every run.
    fn alias_blocks(
        &mut self,
        from: ModuleId,
        to: ModuleId,
        alias: &'a str,
        wanted: impl Fn(&str) -> bool,
    ) {
        let aliased: Vec<_> = self
            .styles
            .table
            .range((from, "", "")..)
            .take_while(|((m, _, _), _)| *m == from)
            .filter(|((_, block, _), _)| wanted(block))
            .map(|((_, _, entry), entries)| (*entry, entries.clone()))
            .collect();
        for (entry, entries) in aliased {
            self.styles.table.insert((to, alias, entry), entries);
        }
    }

    /// Lowers a `style={...}` value onto `node`.
    ///
    /// Operands apply in author order and later entries win, as in React:
    /// object literals (including `...spread` of another operand), entries
    /// of a `StyleSheet.create`/`stylex.create` block (`styles.x` or a bare
    /// name), a local constant or prop holding one of those, arrays, and
    /// `stylex(...)`/`stylex.props(...)` calls. A static entry lands in the
    /// typed style fields; a dynamic value (`{color: dark ? a : b}`) becomes
    /// a state binding. A conditional operand -- `cond && styles.x`,
    /// `cond ? styles.a : styles.b` -- becomes one binding per property it
    /// decides, whose other branch is whatever the property was before it
    /// (an earlier entry's value, or unset), so it rides the per-property
    /// style bindings clients already evaluate. Anything else in style
    /// position is refused (AE1058) rather than applied blindly or dropped.
    pub(super) fn apply_style_expression(
        &mut self,
        node: &mut UINodeMut<'_>,
        expr: &'a Expression<'a>,
    ) -> Result<(), CompileError> {
        // One scope, its buffers kept from one `style` expression to the
        // next. Style expressions do not nest (a node's attributes are
        // lowered before its children), so the spare is always at hand; if
        // one ever did, the inner expression would simply start empty.
        let mut scope = std::mem::take(&mut self.styles.scope);
        scope.clear();
        let result = self.apply_style_operand(node, expr, &mut scope);
        let theme_ternary = scope.theme_ternary;
        let media_read = scope.media_read;
        self.styles.scope = scope;
        if theme_ternary {
            let node_id = node.id().to_string();
            self.report_theme_ternary("a style", expr.span(), &node_id);
        }
        if media_read {
            let node_id = node.id().to_string();
            self.report_media_in_style("a style", expr.span(), &node_id);
        }
        result
    }

    pub(super) fn apply_style_operand(
        &mut self,
        node: &mut UINodeMut<'_>,
        expr: &'a Expression<'a>,
        scope: &mut StyleScope<'a>,
    ) -> Result<(), CompileError> {
        let unwrapped = expr.get_inner_expression();
        match unwrapped {
            Expression::ObjectExpression(obj) => {
                for prop in &obj.properties {
                    let p = match prop {
                        ObjectPropertyKind::ObjectProperty(p) => p,
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            self.apply_style_operand(node, &spread.argument, scope)?;
                            continue;
                        }
                    };
                    let Some(key) = style_property_key(&p.key) else {
                        continue;
                    };
                    match key {
                        "hoverStyle" => {
                            if let Expression::ObjectExpression(sub) =
                                p.value.get_inner_expression()
                            {
                                let id = format!("{}_hover", node.id());
                                let owner = node.id().to_string();
                                self.lower_static_style_object(
                                    sub,
                                    &id,
                                    &owner,
                                    &mut node.hover_style_mut(),
                                );
                            }
                        }
                        "pressedStyle" | "activeStyle" => {
                            if let Expression::ObjectExpression(sub) =
                                p.value.get_inner_expression()
                            {
                                let id = format!("{}_active", node.id());
                                let owner = node.id().to_string();
                                self.lower_static_style_object(
                                    sub,
                                    &id,
                                    &owner,
                                    &mut node.active_style_mut(),
                                );
                            }
                        }
                        _ => match self.extract_static_expr_value(&p.value) {
                            Some(value) => self.apply_static_style(node, key, value, p.span, scope),
                            None => {
                                let ast = self.to_proto_cel(&p.value);
                                self.bind_style(node, key, ast, p.span, scope);
                            }
                        },
                    }
                }
            }
            Expression::ArrayExpression(arr) => {
                for elem in &arr.elements {
                    if let Some(el_expr) = elem.as_expression() {
                        self.apply_style_operand(node, el_expr, scope)?;
                    }
                }
            }
            Expression::CallExpression(call) => {
                let path = self.get_callee_path(&call.callee);
                if matches!(path.as_slice(), ["stylex", "props"] | ["stylex"]) {
                    for arg in &call.arguments {
                        if let Some(arg_expr) = arg.as_expression() {
                            self.apply_style_operand(node, arg_expr, scope)?;
                        }
                    }
                } else if self.apply_platform_select_style(node, unwrapped, call, scope)? {
                } else if let Some((ret_expr, ret_view)) =
                    self.style_helper_return(call).filter(|(ret, _)| !std::ptr::eq(*ret, unwrapped))
                {
                    // `style={keyStyle('#282E3D')}`: a local helper returning
                    // a style is the style it returns, its parameters
                    // substituted with the arguments.
                    self.within_view(ret_view, |this| {
                        this.apply_style_operand(node, ret_expr, scope)
                    })?;
                } else {
                    self.refuse_style_operand(unwrapped);
                }
            }
            Expression::LogicalExpression(logical) => match logical.operator {
                LogicalOperator::And => {
                    self.apply_conditional_style(
                        node,
                        unwrapped,
                        &logical.left,
                        Some(&logical.right),
                        None,
                        scope,
                    )?;
                }
                // A style operand is an object, which is always truthy: the
                // left side alone applies, unless it is one of the literals
                // React skips. A left side that is neither (`props.style ||
                // styles.x`) cannot be decided here.
                LogicalOperator::Or | LogicalOperator::Coalesce => {
                    if is_empty_style_literal(logical.left.get_inner_expression()) {
                        self.apply_style_operand(node, &logical.right, scope)?;
                    } else if self.style_branch_entries(&logical.left).is_some() {
                        self.apply_style_operand(node, &logical.left, scope)?;
                    } else {
                        self.refuse_style_operand(unwrapped);
                    }
                }
            },
            Expression::ConditionalExpression(cond) => match self.static_truthiness(&cond.test) {
                Some(true) => self.apply_style_operand(node, &cond.consequent, scope)?,
                Some(false) => self.apply_style_operand(node, &cond.alternate, scope)?,
                None => self.apply_conditional_style(
                    node,
                    unwrapped,
                    &cond.test,
                    Some(&cond.consequent),
                    Some(&cond.alternate),
                    scope,
                )?,
            },
            _ => {
                if let Some(entries) = self.stylesheet_entries_for(unwrapped) {
                    for (key, value) in entries {
                        match self.extract_static_expr_value(value) {
                            Some(static_val) => {
                                self.apply_static_style(node, key, static_val, value.span(), scope)
                            }
                            None => {
                                let ast = self.to_proto_cel(value);
                                self.bind_style(node, key, ast, value.span(), scope);
                            }
                        }
                    }
                } else if let Some((bound, view)) = self.bound_style_expression(unwrapped) {
                    // A style a prop or constant names is applied where it
                    // was written: a caller's object reads the caller's names.
                    self.within_view(view, |this| this.apply_style_operand(node, bound, scope))?;
                } else if !is_empty_style_literal(unwrapped)
                    && !self.is_unpassed_prop_in(unwrapped, self.scope.view)
                {
                    self.refuse_style_operand(unwrapped);
                }
            }
        }
        Ok(())
    }

    /// `test ? then : otherwise` in style position (`otherwise` is `None`
    /// for `test && then`): one binding per property either branch decides.
    /// A property both branches give the same static value is applied
    /// statically. A property only one branch gives falls back, on the other
    /// branch, to what it was before this operand -- an earlier entry's
    /// binding or static value, else `""`, which every client treats as
    /// "no inline value". `operand` is the whole expression, reported when
    /// a branch cannot be taken apart property by property.
    pub(super) fn apply_conditional_style(
        &mut self,
        node: &mut UINodeMut<'_>,
        operand: &'a Expression<'a>,
        test: &'a Expression<'a>,
        then: Option<&'a Expression<'a>>,
        otherwise: Option<&'a Expression<'a>>,
        scope: &mut StyleScope<'a>,
    ) -> Result<(), CompileError> {
        // A branch that is itself a condition (`a ? x : b ? y : z`, which a multi-case `switch`
        // in a style helper folds to) is a tree: each key binds a nested ternary over its leaves.
        let is_nested = |e: Option<&'a Expression<'a>>| {
            e.is_some_and(|e| {
                matches!(e.get_inner_expression(), Expression::ConditionalExpression(_))
            })
        };
        if is_nested(then) || is_nested(otherwise) {
            let mut keys: Vec<&'a str> = Vec::new();
            for branch in [then, otherwise].into_iter().flatten() {
                if !self.collect_conditional_style_keys(branch, &mut keys, STYLE_BRANCH_DEPTH) {
                    self.refuse_style_operand(operand);
                    return Ok(());
                }
            }
            let test_ast = self.to_proto_cel(test);
            for key in keys {
                let then_ast = self.conditional_style_key_cel(node.as_view(), key, then, scope);
                let else_ast =
                    self.conditional_style_key_cel(node.as_view(), key, otherwise, scope);
                let ast = cel_ternary(test_ast.clone(), then_ast, else_ast);
                self.bind_style(node, key, ast, operand.span(), scope);
            }
            return Ok(());
        }
        let then_entries = then.map_or(Some(Vec::new()), |e| self.style_branch_entries(e));
        let else_entries = otherwise.map_or(Some(Vec::new()), |e| self.style_branch_entries(e));
        let (Some(then_entries), Some(else_entries)) = (then_entries, else_entries) else {
            self.refuse_style_operand(operand);
            return Ok(());
        };
        let mut keys: Vec<&'a str> = then_entries.iter().map(|(k, _)| *k).collect();
        for (k, _) in &else_entries {
            if !keys.contains(k) {
                keys.push(k);
            }
        }
        let test_ast = self.to_proto_cel(test);
        for key in keys {
            let then_value = then_entries.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
            let else_value = else_entries.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
            let then_static = self.static_branch_value(key, then_value, scope);
            let else_static = self.static_branch_value(key, else_value, scope);
            if then_static.is_some() && then_static == else_static {
                if let Some(value) = then_static.filter(|v| !v.is_empty()) {
                    self.apply_static_style(node, key, value, operand.span(), scope);
                }
                continue;
            }
            let then_ast = self.style_branch_value(node.as_view(), key, then_value, scope);
            let else_ast = self.style_branch_value(node.as_view(), key, else_value, scope);
            let ast = cel_ternary(test_ast.clone(), then_ast, else_ast);
            self.bind_style(node, key, ast, operand.span(), scope);
        }
        Ok(())
    }

    /// Adds the style keys of every leaf of a (possibly nested) conditional style branch to
    /// `keys`; `false` when a leaf is not a style the compiler can take apart.
    fn collect_conditional_style_keys(
        &self,
        branch: &'a Expression<'a>,
        keys: &mut Vec<&'a str>,
        depth: usize,
    ) -> bool {
        let Some(depth) = depth.checked_sub(1) else { return false };
        if let Expression::ConditionalExpression(c) = branch.get_inner_expression() {
            return self.collect_conditional_style_keys(&c.consequent, keys, depth)
                && self.collect_conditional_style_keys(&c.alternate, keys, depth);
        }
        let Some(entries) = self.style_branch_entries(branch) else { return false };
        for (k, _) in entries {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        true
    }

    /// The value `key` takes in a (possibly nested) conditional style branch, as CEL: a nested
    /// condition is a ternary over its own branches; a leaf is its entry for `key` (or the key's
    /// unset value when the leaf doesn't set it).
    fn conditional_style_key_cel(
        &mut self,
        node: UINodeView<'_>,
        key: &str,
        branch: Option<&'a Expression<'a>>,
        scope: &StyleScope<'a>,
    ) -> ProtoExpr {
        if let Some(Expression::ConditionalExpression(c)) = branch.map(|b| b.get_inner_expression())
        {
            match self.static_truthiness(&c.test) {
                Some(true) => {
                    return self.conditional_style_key_cel(node, key, Some(&c.consequent), scope)
                }
                Some(false) => {
                    return self.conditional_style_key_cel(node, key, Some(&c.alternate), scope)
                }
                None => {
                    let test = self.to_proto_cel(&c.test);
                    let t = self.conditional_style_key_cel(node, key, Some(&c.consequent), scope);
                    let e = self.conditional_style_key_cel(node, key, Some(&c.alternate), scope);
                    return cel_ternary(test, t, e);
                }
            }
        }
        let entries = branch.and_then(|b| self.style_branch_entries(b)).unwrap_or_default();
        let value = entries.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
        self.style_branch_value(node, key, value, scope)
    }

    /// `Platform.select({ ios, android, web, native, default })` in style position:
    /// resolves each platform's style branch and binds differing properties over `sys.platform`.
    fn apply_platform_select_style(
        &mut self,
        node: &mut UINodeMut<'_>,
        operand: &'a Expression<'a>,
        call: &'a CallExpression<'a>,
        scope: &mut StyleScope<'a>,
    ) -> Result<bool, CompileError> {
        let Expression::StaticMemberExpression(mem) = call.callee.get_inner_expression() else {
            return Ok(false);
        };
        if mem.property.name != "select" {
            return Ok(false);
        }
        let is_platform = match mem.object.get_inner_expression() {
            Expression::Identifier(id) => id.name == "Platform" && self.bound(&id.name).is_none(),
            Expression::StaticMemberExpression(sub) if sub.property.name == "Platform" => {
                matches!(
                    sub.object.get_inner_expression(),
                    Expression::Identifier(id) if id.name == "Aether" && self.bound(&id.name).is_none()
                )
            }
            _ => false,
        };
        if !is_platform || call.arguments.len() != 1 {
            return Ok(false);
        }
        let Some(arg_expr) = call.arguments[0].as_expression() else {
            self.refuse_style_operand(operand);
            return Ok(true);
        };
        let (obj_expr, view) = match arg_expr.get_inner_expression() {
            Expression::ObjectExpression(_) => (arg_expr.get_inner_expression(), self.scope.view),
            other => match self.bound_style_expression(other) {
                Some((bound, v)) => (bound.get_inner_expression(), v),
                None => {
                    self.refuse_style_operand(operand);
                    return Ok(true);
                }
            },
        };
        let Expression::ObjectExpression(obj) = obj_expr else {
            self.refuse_style_operand(operand);
            return Ok(true);
        };
        let mut ios: Option<BranchEntries<'a>> = None;
        let mut android: Option<BranchEntries<'a>> = None;
        let mut web: Option<BranchEntries<'a>> = None;
        let mut native: Option<BranchEntries<'a>> = None;
        let mut aether: Option<BranchEntries<'a>> = None;
        let mut default: Option<BranchEntries<'a>> = None;
        for prop in &obj.properties {
            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                self.refuse_style_operand(operand);
                return Ok(true);
            };
            let Some(k) = style_property_key(&p.key) else {
                self.refuse_style_operand(operand);
                return Ok(true);
            };
            let Some(branch) = self.style_branch_entries_in(&p.value, view, STYLE_BRANCH_DEPTH)
            else {
                self.refuse_style_operand(operand);
                return Ok(true);
            };
            match k {
                "ios" => ios = Some(branch),
                "android" => android = Some(branch),
                "web" => web = Some(branch),
                "native" => native = Some(branch),
                "aether" => aether = Some(branch),
                "default" => default = Some(branch),
                _ => {}
            }
        }
        let empty: BranchEntries<'a> = Vec::new();
        let def_entries = aether.as_ref().or(default.as_ref()).unwrap_or(&empty);
        let ios_entries = ios.as_ref().or(native.as_ref()).unwrap_or(def_entries);
        let and_entries = android.as_ref().or(native.as_ref()).unwrap_or(def_entries);
        let web_entries = web.as_ref().unwrap_or(def_entries);

        let mut keys: Vec<&'a str> = Vec::new();
        for list in [ios_entries, and_entries, web_entries] {
            for (k, _) in list {
                if !keys.contains(k) {
                    keys.push(k);
                }
            }
        }
        for key in keys {
            let ios_val = ios_entries.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
            let and_val = and_entries.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
            let web_val = web_entries.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
            let ios_static = self.static_branch_value(key, ios_val, scope);
            let and_static = self.static_branch_value(key, and_val, scope);
            let web_static = self.static_branch_value(key, web_val, scope);
            if ios_static.is_some() && ios_static == and_static && and_static == web_static {
                if let Some(value) = ios_static.filter(|v| !v.is_empty()) {
                    self.apply_static_style(node, key, value, operand.span(), scope);
                }
                continue;
            }
            let ios_ast = self.style_branch_value(node.as_view(), key, ios_val, scope);
            let and_ast = self.style_branch_value(node.as_view(), key, and_val, scope);
            let web_ast = self.style_branch_value(node.as_view(), key, web_val, scope);
            let and_same_as_web = and_static.is_some() && and_static == web_static;
            let ios_same_as_web = ios_static.is_some() && ios_static == web_static;
            let ios_same_as_and = ios_static.is_some() && ios_static == and_static;
            let plat_eq = |p: aether_style_kv::Platform| {
                cel_binary(
                    "_==_",
                    ident_expr(crate::expr::lower::KEY_SYS_PLATFORM),
                    crate::expr::lower::cel_platform(p),
                )
            };
            let ast = if and_same_as_web {
                cel_ternary(plat_eq(aether_style_kv::Platform::Ios), ios_ast, web_ast)
            } else if ios_same_as_web {
                cel_ternary(plat_eq(aether_style_kv::Platform::Android), and_ast, web_ast)
            } else if ios_same_as_and {
                cel_ternary(plat_eq(aether_style_kv::Platform::Web), web_ast, ios_ast)
            } else {
                cel_ternary(
                    plat_eq(aether_style_kv::Platform::Ios),
                    ios_ast,
                    cel_ternary(plat_eq(aether_style_kv::Platform::Android), and_ast, web_ast),
                )
            };
            self.bind_style(node, key, ast, operand.span(), scope);
        }
        Ok(true)
    }

    /// The value of `key` on one branch when it is known at compile time:
    /// the branch's own static value, or -- for a branch that does not
    /// mention the key -- the static value an earlier entry gave it (`""`
    /// when none did), unless an earlier entry bound it dynamically.
    pub(super) fn static_branch_value(
        &self,
        key: &str,
        value: Option<&StyleValue<'a>>,
        scope: &StyleScope<'a>,
    ) -> Option<Cow<'a, str>> {
        match value {
            Some(StyleValue::Static(s)) => Some(s.clone()),
            Some(StyleValue::Dynamic(..)) => None,
            None => {
                if scope.is_bound(style_binding_key(key)) {
                    None
                } else {
                    Some(scope.static_value(key).cloned().unwrap_or(Cow::Borrowed("")))
                }
            }
        }
    }

    /// The CEL value of `key` on one branch of a conditional style operand.
    pub(super) fn style_branch_value(
        &mut self,
        node: UINodeView<'_>,
        key: &str,
        value: Option<&StyleValue<'a>>,
        scope: &StyleScope<'a>,
    ) -> ProtoExpr {
        match value {
            Some(StyleValue::Dynamic(e, view)) => self.to_proto_cel_in(e, *view),
            _ => match self.static_branch_value(key, value, scope) {
                Some(s) => cel_string(&s),
                None => style_binding_ast(node, style_binding_key(key))
                    .unwrap_or_else(|| cel_string("")),
            },
        }
    }

    /// The properties a conditional branch contributes, in author order with
    /// a repeated key taking its last value, or `None` when the branch is not
    /// something this compiler can take apart property by property.
    pub(super) fn style_branch_entries(
        &self,
        expr: &'a Expression<'a>,
    ) -> Option<BranchEntries<'a>> {
        self.style_branch_entries_in(expr, self.scope.view, STYLE_BRANCH_DEPTH)
    }

    /// [`Self::style_branch_entries`] for a branch written at `view`, with
    /// at most `depth` more steps through spreads, array entries and the
    /// constants a name stands for: a cycle among constants (`const a =
    /// [b]; const b = [a]`) is not something to take apart.
    fn style_branch_entries_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<BranchEntries<'a>> {
        let depth = depth.checked_sub(1)?;
        let unwrapped = expr.get_inner_expression();
        let mut entries: BranchEntries<'a> = Vec::new();
        match unwrapped {
            Expression::ObjectExpression(obj) => {
                for prop in &obj.properties {
                    match prop {
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            for entry in
                                self.style_branch_entries_in(&spread.argument, view, depth)?
                            {
                                upsert_style_value(&mut entries, entry);
                            }
                        }
                        ObjectPropertyKind::ObjectProperty(p) => {
                            let key = style_property_key(&p.key)?;
                            if matches!(key, "hoverStyle" | "pressedStyle" | "activeStyle") {
                                return None;
                            }
                            let value = match self.extract_static_expr_value_in(&p.value, view) {
                                Some(v) => StyleValue::Static(v),
                                None => StyleValue::Dynamic(&p.value, view),
                            };
                            upsert_style_value(&mut entries, (key, value));
                        }
                    }
                }
            }
            Expression::ArrayExpression(arr) => {
                for elem in &arr.elements {
                    for entry in self.style_branch_entries_in(elem.as_expression()?, view, depth)? {
                        upsert_style_value(&mut entries, entry);
                    }
                }
            }
            _ => {
                if let Some(sheet) = self.stylesheet_entries_for_in(unwrapped, view) {
                    for (key, value) in sheet {
                        let value = match self.extract_static_expr_value_in(value, view) {
                            Some(v) => StyleValue::Static(v),
                            None => StyleValue::Dynamic(value, view),
                        };
                        upsert_style_value(&mut entries, (key, value));
                    }
                } else if let Some((bound, view)) =
                    self.bound_style_expression_in(unwrapped, view, depth)
                {
                    return self.style_branch_entries_in(bound, view, depth);
                } else if !is_empty_style_literal(unwrapped)
                    && !self.is_unpassed_prop_in(unwrapped, view)
                {
                    return None;
                }
            }
        }
        Some(entries)
    }

    /// The entries of the `StyleSheet.create` block entry a style operand
    /// names: `styles.x`, with `styles` a block of the current module or
    /// imported into it, or `ns.styles.x` through a module namespace.
    /// Nothing else: `other.x` where `other` has no `x`, or a bare `x`, is
    /// not some block's `x` (both used to be, through a table of entries by
    /// name alone -- so `style={row}` on a local object took a stylesheet's
    /// `row`).
    pub(super) fn stylesheet_entries_for(&self, expr: &Expression<'a>) -> Option<StyleEntries<'a>> {
        self.stylesheet_entries_for_in(expr, self.scope.view)
    }

    fn stylesheet_entries_for_in(
        &self,
        expr: &Expression<'a>,
        view: View,
    ) -> Option<StyleEntries<'a>> {
        let Expression::StaticMemberExpression(mem) = expr else {
            return None;
        };
        let cur_mod =
            view.body.map(|b| self.scope.bodies[b.index()].module).unwrap_or(self.walk.module);
        match mem.object.get_inner_expression() {
            Expression::Identifier(block) => {
                let key = (cur_mod, block.name.as_str(), mem.property.name.as_str());
                self.styles.table.get(&key).cloned()
            }
            Expression::StaticMemberExpression(outer) => {
                let ns_mod = self.resolve_expr_namespace(&outer.object, view.body)?;
                let key = (ns_mod, outer.property.name.as_str(), mem.property.name.as_str());
                self.styles.table.get(&key).cloned()
            }
            _ => None,
        }
    }

    /// The expression a bare name or static member in style position stands
    /// for -- a local constant, a module constant, a namespace member, a
    /// static object property, or a prop the caller passed -- when it is one,
    /// with the view it was written in.
    pub(super) fn bound_style_expression(
        &self,
        expr: &'a Expression<'a>,
    ) -> Option<(&'a Expression<'a>, View)> {
        self.bound_style_expression_in(expr, self.scope.view, STATIC_LOOKUP_DEPTH)
    }

    /// [`Self::bound_style_expression`] for an expression written at `view`,
    /// with at most `depth` more steps through the static property lookups
    /// it makes (which come back here): one budget for the whole chain, so a
    /// cycle of spreads through member accesses (`const a = { ...b.x }; const
    /// b = { ...a.y }`) ends.
    fn bound_style_expression_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<(&'a Expression<'a>, View)> {
        let depth = depth.checked_sub(1)?;
        match expr.get_inner_expression() {
            Expression::Identifier(ident) => {
                let name = ident.name.as_str();
                if let Some(Bound { value: BoundValue::Expression(e), view }) =
                    self.bound_in(name, view)
                {
                    return Some((e, view));
                }
                // A render callback's parameter shadows a module constant
                // of its name (`rows.map(row => <View style={row} />)`).
                if self.is_callback_local(name, view) {
                    return None;
                }
                if let Some((body, Binding::ModuleValue { init: Some(init) })) =
                    self.binding_named_within(ident.name.as_str(), view.body)
                {
                    return Some((*init, View { frame: None, body: Some(body) }));
                }
                None
            }
            Expression::StaticMemberExpression(mem) => {
                if let Some((body, init)) = self.resolve_namespace_value_init(mem, view.body) {
                    return Some((init, View { frame: None, body: Some(body) }));
                }
                self.lookup_static_object_prop_in(
                    &mem.object,
                    mem.property.name.as_str(),
                    view,
                    depth,
                )
                .filter(|(val, _)| {
                    matches!(
                        val.get_inner_expression(),
                        Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
                    )
                })
            }
            _ => None,
        }
    }

    /// The value property `prop_name` of the object `expr` stands for has,
    /// with the view it was written in: through object literals (last
    /// writer wins, spreads included), the constants and props a name
    /// stands for and static member paths, in at most `depth` steps.
    /// `None` when that is not known statically -- including when a spread
    /// or computed key the compiler cannot see through comes after the last
    /// property that sets it, since it may set it again at runtime.
    pub(super) fn lookup_static_object_prop_in(
        &self,
        expr: &'a Expression<'a>,
        prop_name: &str,
        view: View,
        depth: usize,
    ) -> Option<(&'a Expression<'a>, View)> {
        match self.static_object_prop_in(expr, prop_name, view, depth) {
            StaticProp::Found(value, view) => Some((value, view)),
            StaticProp::Absent | StaticProp::Unknown => None,
        }
    }

    /// [`Self::lookup_static_object_prop_in`], telling an object known not
    /// to have the property (which a spread of it leaves alone) from one
    /// that cannot be seen into (which may override anything).
    fn static_object_prop_in(
        &self,
        expr: &'a Expression<'a>,
        prop_name: &str,
        view: View,
        depth: usize,
    ) -> StaticProp<'a> {
        let Some(depth) = depth.checked_sub(1) else {
            return StaticProp::Unknown;
        };
        match expr.get_inner_expression() {
            Expression::ObjectExpression(obj) => {
                let mut found = StaticProp::Absent;
                for prop in &obj.properties {
                    match prop {
                        ObjectPropertyKind::ObjectProperty(p) => {
                            // `[k]: v` sets whatever `k` holds at runtime.
                            let key =
                                if p.computed && !matches!(p.key, PropertyKey::StringLiteral(_)) {
                                    None
                                } else {
                                    style_property_key(&p.key)
                                };
                            match key {
                                Some(key) if key == prop_name => {
                                    found = StaticProp::Found(&p.value, view);
                                }
                                Some(_) => {}
                                None if p.computed => found = StaticProp::Unknown,
                                None => {}
                            }
                        }
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            match self.static_object_prop_in(
                                &spread.argument,
                                prop_name,
                                view,
                                depth,
                            ) {
                                StaticProp::Absent => {}
                                other => found = other,
                            }
                        }
                    }
                }
                found
            }
            _ => {
                let Some((bound, bound_view)) = self.bound_style_expression_in(expr, view, depth)
                else {
                    return StaticProp::Unknown;
                };
                if std::ptr::eq(bound, expr) {
                    return StaticProp::Unknown;
                }
                self.static_object_prop_in(bound, prop_name, bound_view, depth)
            }
        }
    }

    /// Applies a style property written as an attribute (`marginTop={8}`), as
    /// the same entry in a `style` object: the bound form (`marginTop={x}`)
    /// already is one. A conditional entry for the property in the element's
    /// `style` still wins, as an override does over any static value.
    pub(super) fn apply_static_style_attribute(
        &mut self,
        node: &mut UINodeMut<'_>,
        attr: super::attr_table::StaticAttr<'_>,
    ) {
        let mut scope = std::mem::take(&mut self.styles.scope);
        scope.clear();
        let key: &'a str = self.allocator.alloc_str(attr.name);
        let span = Span::new(attr.span_start, attr.span_start + attr.name.len() as u32);
        let value = Cow::Owned(attr.value.to_owned());
        self.apply_static_style(node, key, value, span, &mut scope);
        self.styles.scope = scope;
    }

    /// Applies one static style value, retiring a conditional binding this
    /// expression made for the same property earlier (later entries win).
    pub(super) fn apply_static_style(
        &mut self,
        node: &mut UINodeMut<'_>,
        key: &'a str,
        value: Cow<'a, str>,
        span: Span,
        scope: &mut StyleScope<'a>,
    ) {
        if let Some((k1, k2)) = dual_edge_style_keys(key) {
            self.apply_static_dual_edge_style(node, key, (k1, k2), value, span, scope);
            return;
        }
        if let Some(edges) = quad_edge_style_keys(key) {
            for edge in edges {
                if scope.unbind(edge) {
                    remove_style_binding(node, edge);
                }
            }
            let expanded: Option<[String; 4]> = match css_value_tokens(&value).as_slice() {
                [a] => Some([*a, *a, *a, *a].map(str::to_owned)),
                [v, h] => Some([*v, *h, *v, *h].map(str::to_owned)),
                [t, h, b] => Some([*t, *h, *b, *h].map(str::to_owned)),
                [t, r, b, l] => Some([*t, *r, *b, *l].map(str::to_owned)),
                _ => None,
            };
            if let Some(vals) = expanded {
                for (edge, val) in edges.into_iter().zip(vals) {
                    scope.set_static(edge, Cow::Owned(val));
                }
            }
        } else if aether_style_kv::normalize_style_key(key) == "flex" {
            for sub in ["flexGrow", "flexShrink", "flexBasis"] {
                if scope.unbind(sub) {
                    remove_style_binding(node, sub);
                }
            }
            if css_value_tokens(&value).len() == 1
                && !value.trim().eq_ignore_ascii_case("none")
                && !value.trim().eq_ignore_ascii_case("auto")
                && !value.trim().eq_ignore_ascii_case("initial")
            {
                scope.set_static("flexGrow", value.clone());
            } else if let Some((grow, shrink, basis)) = parse_flex_shorthand_tokens(&value) {
                scope.set_static("flexGrow", Cow::Owned(grow));
                scope.set_static("flexShrink", Cow::Owned(shrink));
                if let Some(b) = basis {
                    scope.set_static("flexBasis", Cow::Owned(b));
                }
            }
        }
        let bound_key = style_binding_key(key);
        if scope.unbind(bound_key) {
            remove_style_binding(node, bound_key);
        }
        let outcome = Self::apply_style_kv(node, key, &value);
        if !outcome.is_typed() {
            let nid = node.id().to_string();
            self.report_style_outcome(outcome, key, &value, span.start, span.end, &nid);
        }
        scope.set_static(key, value);
    }

    /// [`Self::apply_static_style`] for a dual-edge shorthand `key` whose one
    /// value sets the edge longhands `(k1, k2)`. It retires the edge bindings
    /// this expression made earlier, and records the static value of each
    /// edge it writes, which is what a later conditional entry on that edge
    /// falls back to. A two-value logical shorthand (`paddingInline: '8px
    /// 16px'`) is written as its two longhands; a one-value logical inline
    /// shorthand is written as the physical pair, with any logical edges it
    /// supersedes cleared, so that a later dynamic edge binding (which is
    /// physical) is not shadowed by a logical edge.
    fn apply_static_dual_edge_style(
        &mut self,
        node: &mut UINodeMut<'_>,
        key: &'a str,
        (k1, k2): (&'static str, &'static str),
        value: Cow<'a, str>,
        span: Span,
        scope: &mut StyleScope<'a>,
    ) {
        for edge in [k1, k2] {
            if scope.unbind(edge) {
                remove_style_binding(node, edge);
            }
        }
        let tokens: Vec<String> = css_value_tokens(&value).into_iter().map(str::to_owned).collect();
        let longhands = two_value_longhands(key);
        let logical_inline = matches!(
            aether_style_kv::normalize_style_key(key).as_ref(),
            "paddingInline" | "marginInline" | "insetInline"
        );
        let outcome = match (longhands, tokens.as_slice()) {
            (Some((first_key, second_key)), [first, second]) => {
                for edge in [first_key, second_key] {
                    if scope.unbind(edge) {
                        remove_style_binding(node, edge);
                    }
                }
                let outcome = Self::apply_style_kv(node, first_key, first);
                let second_outcome = Self::apply_style_kv(node, second_key, second);
                scope.remove_static(k1);
                scope.remove_static(k2);
                scope.set_static(first_key, Cow::Owned(first.clone()));
                scope.set_static(second_key, Cow::Owned(second.clone()));
                if outcome.is_typed() {
                    second_outcome
                } else {
                    outcome
                }
            }
            (_, [_]) if logical_inline => {
                clear_logical_inline_edges(node, key);
                let outcome = Self::apply_style_kv(node, k1, &value);
                Self::apply_style_kv(node, k2, &value);
                scope.set_static(k1, value.clone());
                scope.set_static(k2, value.clone());
                outcome
            }
            _ => {
                let outcome = Self::apply_style_kv(node, key, &value);
                scope.set_static(k1, value.clone());
                scope.set_static(k2, value.clone());
                outcome
            }
        };
        if !outcome.is_typed() {
            let nid = node.id().to_string();
            self.report_style_outcome(outcome, key, &value, span.start, span.end, &nid);
        }
        scope.set_static(key, value);
    }

    /// Binds the style property `key` to `ast`, replacing a binding this
    /// expression made for it earlier. A property outside the closed
    /// [`StyleField`] set keeps its string-keyed binding (web may still read
    /// it), but Android and iOS do not style from one, so it is reported
    /// (AE1048) at `span`.
    ///
    /// A dual-edge shorthand (`paddingHorizontal`) binds its two typed edge
    /// fields to the one value, unless the value can be a multi-token string
    /// (`on ? '8px 16px' : '4px'`), which no single edge can carry: that one
    /// keeps its string-keyed binding and is reported. A logical inline
    /// shorthand binds the physical pair, which a logical edge set earlier by
    /// a two-value static (`paddingInline: '8px 16px'`) still overrides.
    pub(super) fn bind_style(
        &mut self,
        node: &mut UINodeMut<'_>,
        key: &'a str,
        ast: ProtoExpr,
        span: Span,
        scope: &mut StyleScope<'a>,
    ) {
        if let Some((k1, k2)) = dual_edge_style_keys(key) {
            if !cel_has_multi_token_string(&ast.as_view()) {
                if scope.unbind(key) {
                    remove_style_binding(node, key);
                }
                scope.remove_static(key);
                self.bind_style(node, k1, ast.clone(), span, scope);
                self.bind_style(node, k2, ast, span, scope);
                return;
            }
        }
        if let Some(edges) = quad_edge_style_keys(key) {
            if !cel_has_multi_token_string(&ast.as_view()) {
                if scope.unbind(key) {
                    remove_style_binding(node, key);
                }
                scope.remove_static(key);
                for edge in edges {
                    self.bind_style(node, edge, ast.clone(), span, scope);
                }
                return;
            }
        }
        if aether_style_kv::normalize_style_key(key) == "flex" {
            if !cel_has_multi_token_string(&ast.as_view()) {
                if scope.unbind(key) {
                    remove_style_binding(node, key);
                }
                scope.remove_static(key);
                self.bind_style(node, "flexGrow", ast, span, scope);
                return;
            }
            if let Some((grow_ast, shrink_ast, basis_ast)) =
                try_project_dynamic_flex_shorthand(&ast.as_view())
            {
                if scope.unbind(key) {
                    remove_style_binding(node, key);
                }
                scope.remove_static(key);
                self.bind_style(node, "flexGrow", grow_ast, span, scope);
                self.bind_style(node, "flexShrink", shrink_ast, span, scope);
                if let Some(b_ast) = basis_ast {
                    self.bind_style(node, "flexBasis", b_ast, span, scope);
                }
                return;
            }
        }
        if aether_style_kv::normalize_style_key(key) == "border" {
            // Only when the style is the same in every branch: no style field
            // carries a bound `borderStyle` (`dashed` vs `solid`), so such a
            // shorthand stays one bound `border`.
            if let Some((w_ast, s_ast, c_ast)) =
                try_project_dynamic_border_shorthand(&ast.as_view())
                    .filter(|(_, s, _)| s.has_const_expr())
            {
                if scope.unbind(key) {
                    remove_style_binding(node, key);
                }
                scope.remove_static(key);
                for (sub_key, sub_ast) in
                    [("borderWidth", w_ast), ("borderStyle", s_ast), ("borderColor", c_ast)]
                {
                    let const_str =
                        if sub_ast.has_const_expr() && sub_ast.const_expr().has_string_value() {
                            sub_ast.const_expr().string_value().to_str().ok().map(str::to_owned)
                        } else {
                            None
                        };
                    if let Some(s) = const_str {
                        self.apply_static_style(node, sub_key, Cow::Owned(s), span, scope);
                    } else {
                        self.bind_style(node, sub_key, sub_ast, span, scope);
                    }
                }
                return;
            }
        }
        if aether_style_kv::normalize_style_key(key) == "borderStyle" {
            if let Some(width_ast) = border_style_as_width(node.as_view(), &ast, scope) {
                if scope.unbind(key) {
                    remove_style_binding(node, key);
                }
                scope.remove_static(key);
                // `none` is a zero-width border (CSS computes it so); every
                // other branch draws solid at the width it already had.
                Self::apply_style_kv(node, "borderStyle", "solid");
                self.bind_style(node, "borderWidth", width_ast, span, scope);
                return;
            }
        }
        clear_logical_inline_edges(node, key);
        let bound_key = style_binding_key(key);
        if scope.is_bound(bound_key) {
            remove_style_binding(node, bound_key);
        }
        scope.remove_static(key);
        if aether_style_kv::style_field_for_key(bound_key).is_none() {
            if let Some(s) = try_eval_const_cel_string(&ast.as_view()) {
                self.apply_static_style(node, key, Cow::Owned(s), span, scope);
                return;
            }
            let nid = node.id().to_string();
            self.report_unbindable_style_key(key, span.start, span.end, &nid);
        }
        scope.theme_ternary |= cel_has_theme_ternary(&ast.as_view());
        scope.media_read |= cel_reads_media(&ast.as_view());
        push_style_binding(node, bound_key, ast);
        scope.bind(bound_key);
    }

    /// AE1084: `what` (`"a style"`, `` "`className`" ``, a style prop) at
    /// `span` chooses its value with a ternary on the theme
    /// ([`cel_has_theme_ternary`]). It still lowers -- to a `StyleOverride`
    /// or a `StyleSwitch` case -- so this is a suggestion: such a value costs
    /// payload, is re-evaluated on every theme switch and has no
    /// high-contrast value, where a design token does all three in the
    /// paint pass.
    pub(super) fn report_theme_ternary(&mut self, what: &str, span: Span, node_id: &str) {
        let span = self
            .resolve_source_span(span.start as usize, span.end.saturating_sub(span.start) as usize);
        let mut diag = AetherDiagnostic::suggestion_code(
            DiagnosticCode::ThemeTernaryInStyle,
            format!(
                "`sys.theme` ternary in {what}: use a design token with `modes.dark` (and `modes.highContrast`) instead; tokens switch theme and contrast with one paint pass and no re-evaluation."
            ),
            self.walk.file_path.to_string_lossy().to_string(),
        )
        .with_span(span)
        .with_explanation(
            "A style value or class list chosen by the theme compiles to a per-node style override or style switch case: it adds to the screen's payload, is re-evaluated whenever the theme changes, and has no high-contrast value. Design tokens are bound late: a theme or contrast switch repaints them in one pass, with nothing re-evaluated.",
        )
        .with_suggested_fix(
            "Define the color once in tokens.json with `modes.dark` (and `modes.highContrast` / `modes.highContrastDark`) and reference it, e.g. `backgroundColor: 'var(--color-surface)'`.",
        );
        if !node_id.is_empty() {
            diag = diag.with_node_id(node_id);
        }
        self.push_diagnostic_once(diag);
    }

    /// AE1086: `what` (`"a style"`, `` "`className`" ``, a style prop) at
    /// `span` reads a `useMedia` result ([`cel_reads_media`]). It still
    /// lowers, so this is a suggestion: an `@media` rule does the same with
    /// precomputed cases on Android and iOS and native CSS on web.
    pub(super) fn report_media_in_style(&mut self, what: &str, span: Span, node_id: &str) {
        let span = self
            .resolve_source_span(span.start as usize, span.end.saturating_sub(span.start) as usize);
        let mut diag = AetherDiagnostic::suggestion_code(
            DiagnosticCode::MediaQueryInStyle,
            format!(
                "`useMedia` in {what}: write an `@media` rule in CSS instead; it compiles to precomputed style cases on Android and iOS and to native `@media` on web, with no flash before hydration."
            ),
            self.walk.file_path.to_string_lossy().to_string(),
        )
        .with_span(span)
        .with_explanation(
            "A style value or class list chosen by a `useMedia` result compiles to a per-node style override or style switch case that is re-evaluated on every resize, and on web it only applies once the page is interactive. An `@media` rule is resolved by the compiler: Android and iOS swap precomputed styles when the query changes, and web emits real `@media` CSS that is correct on the first paint.",
        )
        .with_suggested_fix(
            "Move the responsive values into a stylesheet rule, e.g. `.card { padding: 8px } @media (min-width: 600px) { .card { padding: 24px } }`. For images, use `<picture>` with `<source media>`. Keep `useMedia` for behavior (what to render, not how it looks).",
        );
        if !node_id.is_empty() {
            diag = diag.with_node_id(node_id);
        }
        self.push_diagnostic_once(diag);
    }

    /// Writes the static entries of `obj` onto `sub_node`, the node-shaped
    /// sub-message `hover_style`/`active_style` take. Untyped keys are
    /// reported against `owner_id`, the node the sub-style belongs to.
    pub(super) fn lower_static_style_object(
        &mut self,
        obj: &'a ObjectExpression<'a>,
        id: &str,
        owner_id: &str,
        sub_node: &mut UINodeMut<'_>,
    ) {
        sub_node.set_id(id);
        sub_node.set_type(NodeType::Box);
        for prop in &obj.properties {
            let ObjectPropertyKind::ObjectProperty(sp) = prop else {
                continue;
            };
            let Some(key) = style_property_key(&sp.key) else {
                continue;
            };
            if let Some(value) = self.extract_static_expr_value(&sp.value) {
                let outcome = Self::apply_style_kv(sub_node, key, &value);
                self.report_style_outcome(
                    outcome,
                    key,
                    &value,
                    sp.span.start,
                    sp.span.end,
                    owner_id,
                );
            }
        }
    }

    /// The style a helper call in style position returns
    /// (`const keyStyle = (bg) => ({ backgroundColor: bg, ... })`), with its
    /// parameters substituted, and the view to read it in -- when what it
    /// returns is a shape [`Self::apply_style_operand`] takes apart without
    /// calling again (an object or array literal, or a condition or `&&` /
    /// `||` over those). `None` for any other call.
    fn style_helper_return(
        &self,
        call: &'a CallExpression<'a>,
    ) -> Option<(&'a Expression<'a>, View)> {
        let (ret_expr, ret_view) =
            self.expand_helper_call_return_expr(call, self.scope.view, None, STYLE_HELPER_DEPTH)?;
        matches!(
            ret_expr.get_inner_expression(),
            Expression::ObjectExpression(_)
                | Expression::ArrayExpression(_)
                | Expression::ConditionalExpression(_)
                | Expression::LogicalExpression(_)
        )
        .then_some((ret_expr, ret_view))
    }

    /// Whether `expr` names a prop the call site did not pass (bound to `undefined`): as in
    /// React, `style={style}` / `...style` with no `style` prop contributes no style.
    fn is_unpassed_prop_in(&self, expr: &Expression<'a>, view: View) -> bool {
        let Expression::Identifier(ident) = expr.get_inner_expression() else { return false };
        matches!(
            self.bound_in(ident.name.as_str(), view),
            Some(Bound { value: BoundValue::Null, .. })
        )
    }

    /// Records a style operand the compiler cannot take apart -- neither an
    /// object literal, a StyleSheet entry, a constant holding one, nor a
    /// condition over those -- for the AE1058 report.
    pub(super) fn refuse_style_operand(&self, expr: &Expression<'a>) {
        let span = expr.span();
        self.audit.unsupported_expressions.borrow_mut().push(UnsupportedExpression {
            what: format!("{} as a style value", describe_style_operand(expr)),
            span,
            use_site: span,
            file: self.walk.file_path.clone(),
            fix: None,
        });
    }

    /// Lowers one style key/value onto `node`. Everything that targets
    /// `LayoutStyle`/`TextStyle` is delegated to the shared
    /// `aether_style_kv` mapper (also used by the CSS transcoder and the mobile
    /// core); only node-level keys are handled here.
    ///
    /// Returns what happened so the caller can route it to a finding
    /// (`report_style_outcome`): an untyped key, a value the typed field could
    /// not carry, or one carried as a stand-in.
    pub(super) fn apply_style_kv(
        node: &mut UINodeMut<'_>,
        name: &str,
        val_str: &str,
    ) -> StyleKvOutcome {
        if name == "animation" {
            if let Some(config) = crate::aether_web_ssr::parse_animation_shorthand(val_str, None) {
                node.set_animation(config);
            }
            return StyleKvOutcome::Typed;
        }
        // Declarative transitions (STATE_SEMANTICS.md §17, §30): per-property tracks on the
        // node's `AnimationConfig`; `all` with a curve stays the node-level duration.
        if name == "transition" {
            let Ok(entries) = aether_style_kv::transition::parse_transition(val_str) else {
                return StyleKvOutcome::Rejected {
                    accepts: aether_style_kv::transition::TRANSITION_ACCEPTS,
                };
            };
            let had_animation = node.has_animation();
            let (outcome, node_duration) =
                aether_style_kv::transition::apply_transition(&mut node.animation_mut(), &entries);
            // `all` alone carries no tracks: don't leave an empty `AnimationConfig` behind.
            if !had_animation && node.animation().tracks().is_empty() {
                node.clear_animation();
            }
            if let Some(ms) = node_duration {
                node.layout_style_mut().set_transition_duration_ms(ms);
            }
            return outcome;
        }
        if matches!(
            name,
            "transitionProperty"
                | "transition-property"
                | "transitionDuration"
                | "transition-duration"
                | "transitionDelay"
                | "transition-delay"
                | "transitionTimingFunction"
                | "transition-timing-function"
        ) {
            return StyleKvOutcome::Rejected {
                accepts: "the `transition` shorthand (`opacity 200ms ease-out, transform spring`)",
            };
        }
        if name == "objectFit" || name == "object-fit" {
            let trimmed = val_str.trim();
            node.set_image_aspect_scale(trimmed);
            node.set_media_object_fit(trimmed);
            return StyleKvOutcome::Typed;
        }
        if name == "display" && matches!(val_str.trim(), "grid" | "inline-grid") {
            for (k, v) in [("display", "flex"), ("flexDirection", "row"), ("flexWrap", "wrap")] {
                aether_style_kv::apply_layout_style_kv(
                    node.layout_style_mut(),
                    k,
                    v,
                    UntypedPolicy::Store,
                );
            }
            return StyleKvOutcome::Typed;
        }
        aether_style_kv::apply_layout_style_kv(
            node.layout_style_mut(),
            name,
            val_str,
            UntypedPolicy::Store,
        )
    }

    /// Routes what `apply_style_kv` did with a declaration to its finding: an
    /// untyped key to AE1048, a value the typed field could not carry to
    /// AE1067, a value carried as a stand-in to AE1068. Typed and web-only
    /// outcomes have nothing to say. The message comes from
    /// `StyleKvOutcome::value_finding`, shared with the CSS transcoder, so the
    /// same declaration reads the same in a `.tsx` and a `.css` finding. A
    /// declaration is reported once however many nodes are built from it.
    pub(super) fn report_style_outcome(
        &mut self,
        outcome: StyleKvOutcome,
        key: &str,
        value: &str,
        span_start: u32,
        span_end: u32,
        node_id: &str,
    ) {
        let (code, explanation, fix) = match outcome {
            StyleKvOutcome::Typed | StyleKvOutcome::WebOnly => return,
            StyleKvOutcome::Untyped => return self.report_untyped_style_key(key, span_start, span_end, node_id),
            StyleKvOutcome::Rejected { .. } => (
                DiagnosticCode::StyleValueNotCarried,
                "This property has a typed style field, but its value cannot be represented in that field. Web renders the CSS declaration via css_passthrough, while Android and iOS ignore it.",
                "Use a supported value format (listed in the warning message), or move the declaration to a web-only stylesheet.",
            ),
            StyleKvOutcome::Approximated { .. } => (
                DiagnosticCode::StyleValueApproximated,
                "The typed style field stores a simplified approximation of this value on Android and iOS, while Web renders the exact CSS declaration via css_passthrough.",
                "Use a value format supported across all platforms, or keep this value if the mobile approximation is acceptable.",
            ),
        };
        let Some(message) = outcome.value_finding(key, value) else {
            return;
        };
        if !self.audit.style_findings.insert((
            self.walk.module,
            span_start,
            span_end,
            message.clone(),
        )) {
            return;
        }
        let span = self
            .resolve_source_span(span_start as usize, span_end.saturating_sub(span_start) as usize);
        let file_path_str = self.walk.file_path.to_string_lossy();
        self.sink.push(
            AetherDiagnostic::warning_code(code, &message, &*file_path_str)
                .with_span(span)
                .with_node_id(node_id)
                .with_explanation(explanation)
                .with_suggested_fix(fix),
        );
    }

    /// AE1048: a style key fell through `apply_style_kv` into
    /// `LayoutStyle.css_passthrough`. Android and iOS never read that map, so the
    /// property is silently dropped on mobile. Keys that are web-only by design
    /// are already covered by AE1024 and are not reported again here. A
    /// declaration is reported once however many nodes are built from it.
    pub(super) fn report_untyped_style_key(
        &mut self,
        key: &str,
        span_start: u32,
        span_end: u32,
        node_id: &str,
    ) {
        if is_web_only_style_key(key) {
            return;
        }
        let message = format!(
            "Style property '{}' has no typed style field and was emitted to css_passthrough (ignored on Android and iOS).",
            key
        );
        if !self.audit.style_findings.insert((
            self.walk.module,
            span_start,
            span_end,
            message.clone(),
        )) {
            return;
        }
        let span = self
            .resolve_source_span(span_start as usize, span_end.saturating_sub(span_start) as usize);
        let file_path_str = self.walk.file_path.to_string_lossy();
        self.sink.push(
            AetherDiagnostic::warning_code(DiagnosticCode::UntypedStylePropertyDropped, &message, &*file_path_str)
            .with_span(span)
            .with_node_id(node_id)
            .with_explanation(
                "Only Web reads css_passthrough; Android and iOS render exclusively from typed style fields, so this property is ignored on mobile.",
            )
            .with_suggested_fix(
                "Use a supported typed style property, or move web-only styles to a '*.web.css' stylesheet.",
            ),
        );
    }

    /// AE1048 for a dynamic value: a style key outside the closed
    /// [`StyleField`] set bound to a runtime value. Only a `StyleOverride`
    /// styles a node on Android and iOS, so the binding is ignored there.
    /// Keys that are web-only by design are covered by AE1024 and not
    /// reported. A declaration is reported once however many nodes are built
    /// from it.
    pub(super) fn report_unbindable_style_key(
        &mut self,
        key: &str,
        span_start: u32,
        span_end: u32,
        node_id: &str,
    ) {
        if is_web_only_style_key(key) {
            return;
        }
        let message = format!(
            "Style '{}' cannot be bound to a runtime value on Android and iOS, so the binding is ignored there.",
            key
        );
        if !self.audit.style_findings.insert((
            self.walk.module,
            span_start,
            span_end,
            message.clone(),
        )) {
            return;
        }
        let span = self
            .resolve_source_span(span_start as usize, span_end.saturating_sub(span_start) as usize);
        let file_path_str = self.walk.file_path.to_string_lossy();
        self.sink.push(
            AetherDiagnostic::warning_code(DiagnosticCode::UntypedStylePropertyDropped, &message, &*file_path_str)
            .with_span(span)
            .with_node_id(node_id)
            .with_explanation(
                "Android and iOS can only bind typed styles such as width, padding, background, and opacity.",
            )
            .with_suggested_fix(
                "Bind a typed style instead, or switch between two static styles.",
            ),
        );
    }
}
