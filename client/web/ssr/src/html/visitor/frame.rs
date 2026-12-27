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

//! The per-node frame: the classes, styles and attributes every element-rendering arm
//! of the visitor starts from.

use super::*;

/// What every element-rendering arm starts from: the node's classes and inline styles,
/// its resolved base style, and its rendered `id`, `style`, navigation and action
/// attributes.
pub(in crate::html) struct NodeFrame<'a> {
    pub(in crate::html) classes: Vec<Cow<'a, str>>,
    pub(in crate::html) inline_styles: Vec<String>,
    pub(in crate::html) resolved_base: layout_rust_proto::LayoutStyle,
    pub(in crate::html) action_attr: String,
    pub(in crate::html) nav_target: Option<String>,
    pub(in crate::html) nav_attr: String,
    pub(in crate::html) id_attr: String,
    pub(in crate::html) style_attr: String,
}

/// What `frame_styles` hands to the later steps of `build_frame`.
struct FrameStyles<'a> {
    classes: Vec<Cow<'a, str>>,
    inline_styles: Vec<String>,
    resolved_base: layout_rust_proto::LayoutStyle,
    style_switch_attr: Option<String>,
    dynamic_style_comments: Vec<String>,
    bound_aria_states: Vec<(&'static str, bool)>,
    emit_attr_comments: bool,
}

impl<'a> SinglePassVisitor<'a> {
    /// The generic element prologue for `node`. Never inlined, so its many locals live
    /// in this frame only while it runs, not in every level of the recursive visit.
    #[inline(never)]
    pub(in crate::html) fn build_frame(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        kind: Kind<'a>,
        node_id: &str,
    ) -> NodeFrame<'a> {
        let FrameStyles {
            mut classes,
            mut inline_styles,
            resolved_base,
            style_switch_attr,
            mut dynamic_style_comments,
            bound_aria_states,
            emit_attr_comments,
        } = self.frame_styles(node, kind, node_id);
        let (mut action_attr, nav_target, nav_attr) = self.frame_actions(
            node,
            kind,
            node_id,
            &mut classes,
            &resolved_base,
            &style_switch_attr,
        );
        self.frame_attrs(
            node,
            kind,
            node_id,
            &resolved_base,
            nav_target.is_some(),
            &mut dynamic_style_comments,
            &bound_aria_states,
            emit_attr_comments,
            &mut action_attr,
        );
        let (visibility_comment, vis_binding) =
            self.frame_visibility(node, kind, node_id, &mut inline_styles, emit_attr_comments);

        // In a list row, bindings, actions, links and style cases are found
        // by DOM position or delegation, never by id, so they do not need an
        // auto id (which would repeat on every row); what is looked up by id
        // (command targets, class toggles, forms, gestures, ...) still does.
        let positional = self.repeater_row_depth > 0;
        let needs_id = !node_id.is_empty()
            && (self.render_options.emit_all_node_ids
                || !crate::base62::is_compiler_auto_id(node_id.as_bytes())
                || self.referenced_node_ids.contains(node_id)
                || self.class_toggles.contains_key(node_id)
                || !matches!(
                    kind,
                    Kind::Box | Kind::Stack | Kind::ScrollView | Kind::Text | Kind::Image
                )
                || (!positional
                    && (!node.state_bindings().is_empty()
                        || !node.style_overrides().is_empty()
                        || node.has_class_expr()
                        || vis_binding.is_some()
                        || !visibility_comment.is_empty()
                        || !dynamic_style_comments.is_empty()
                        || style_switch_attr.is_some()
                        || !node.actions().is_empty()
                        || nav_target.is_some()))
                || node.has_gesture()
                || !node.validation_rules().is_empty()
                || node.has_animation()
                || !node.popover_mode().is_empty()
                || !node.shared_element_tag().is_empty()
                || !node.scroll_active_item_state_key().is_empty()
                || !node.scroll_offset_key().is_empty()
                || !node.scroll_progress_key().is_empty()
                || !node.scroll_is_loading_key().is_empty()
                || node.scroll_virtualized()
                || matches!(
                    node.semantic_tag(),
                    layout_rust_proto::SemanticTag::Form
                        | layout_rust_proto::SemanticTag::Datalist
                        | layout_rust_proto::SemanticTag::Dialog
                        | layout_rust_proto::SemanticTag::Details
                ));
        let id_attr = if needs_id {
            format!(" id=\"{}\"", crate::escape_html(node_id))
        } else {
            "".to_string()
        };

        let style_attr = format_style_attr(&inline_styles);

        if !self.in_repeater_item {
            if !visibility_comment.is_empty() {
                self.html_buf.push_str(&visibility_comment);
            }
            for comment in &dynamic_style_comments {
                self.html_buf.push_str(comment);
            }
        }
        NodeFrame {
            classes,
            inline_styles,
            resolved_base,
            action_attr,
            nav_target,
            nav_attr,
            id_attr,
            style_attr,
        }
    }

    /// The scroll-driven animation of a bound opacity or transform override that reads exactly
    /// one scroll-linked key with a single writer (`scroll_timeline`, §13), sampled through the
    /// SSR evaluator with only that key set, or `None`.
    fn scroll_animation_for(
        &self,
        value: &ProtoExprView<'_>,
        spec: &aether_style_kv::StyleFieldSpec,
    ) -> Option<crate::html::scroll_timeline::ScrollAnimation> {
        let keys = crate::expr::find_all_proto_input_binding_keys(value);
        let [key] = keys.as_slice() else { return None };
        let key = key.trim_start_matches("state.");
        if key.contains('.') {
            return None;
        }
        let src = *self.scroll_timelines.get(key).filter(|s| s.writers == 1)?;
        let value_at = |v: f64| -> Option<String> {
            let mut state = serde_json::Map::new();
            state.insert(key.to_string(), serde_json::json!(v));
            let state = serde_json::Value::Object(state);
            let out = crate::expr::evaluate_proto_expr_value(value, Some(&state))?;
            (!aether_style_kv::is_unset_override_value(&out))
                .then(|| css_override_value(spec, &out))
        };
        crate::html::scroll_timeline::scroll_animation(spec.css, key, src, &value_at)
    }

    /// Classes and styles: the resolved web style, state bindings, style overrides,
    /// transitions-independent class handling and `class_expr`.
    #[inline]
    fn frame_styles(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        kind: Kind<'a>,
        node_id: &str,
    ) -> FrameStyles<'a> {
        // Style and Class Accumulation
        //
        // The node's static styles (its app classes, tag, semantic flags and inline styles)
        // are resolved by the style linker and rendered as atomic classes: no inline `style=`
        // for them. Inline styles below are dynamic bindings and animations.
        let mut classes: Vec<Cow<'_, str>> = Vec::with_capacity(16);
        let mut inline_styles = Vec::new();
        let (mut node_decls, shimmer) = node_prop_decls(node, kind);
        if self.in_repeater_item
            && kind != Kind::Button
            && node.semantic_tag() != layout_rust_proto::SemanticTag::A
            && node.semantic_tag() != layout_rust_proto::SemanticTag::Summary
            && node.a11y_role().to_str().unwrap_or("") != "button"
            && node.layout_style().cursor().is_unset()
            && node.actions().iter().any(|a| {
                matches!(
                    a.trigger().to_str().unwrap_or(""),
                    TRIGGER_TAP | TRIGGER_CLICK | TRIGGER_PRESS | "action"
                )
            })
        {
            node_decls.push(("cursor".to_string(), "pointer".to_string()));
        }
        let web_style = self.resolve_web_style(node, node_decls);
        let resolved_base = web_style.base;
        {
            // The framework's self-alignment classes stay: `.ae-self-center` also centres a
            // grid item (`justify-self`).
            let a_str = resolved_base.align_self().css();
            match aether_style_kv::parse_align_self(a_str).map(|v| v.as_css_str()) {
                Some("flex-start") => classes.push(Cow::Borrowed(CLASS_SELF_START)),
                Some("center") => classes.push(Cow::Borrowed(CLASS_SELF_CENTER)),
                Some("flex-end") => classes.push(Cow::Borrowed(CLASS_SELF_END)),
                Some("stretch") => classes.push(Cow::Borrowed(CLASS_SELF_STRETCH)),
                _ => {}
            }
        }
        classes.extend(web_style.atomic.into_iter().map(Cow::Owned));
        let kept_statics = web_style.kept_statics;
        let style_switch_attr = web_style.switch_attr;

        // A reactive state binding can still supply a background below. The static
        // background arrives through the typed layout style.
        let mut bg_val_opt: Option<String> = None;

        let mut dynamic_style_comments = Vec::new();
        let mut dynamic_class_parts: Vec<(
            String,
            String,
            String,
            Vec<String>,
            expr_rust_proto::ExprView<'_>,
        )> = Vec::new();
        // Bound `aria-pressed` / `aria-selected` (a selected chip): the first frame's value, for
        // a node with no compiled value of its own.
        let mut bound_aria_states: Vec<(&'static str, bool)> = Vec::new();
        let emit_attr_comments = !self.in_repeater_item
            && (!node_id.is_empty() || (!self.in_root_html_buf && self.scope_context.is_none()));

        for b in node.state_bindings().iter() {
            let key = aether_style_kv::effective_binding_key(b);
            if key == "backgroundColor" || key == "background_color" || key == "background" {
                if let Some(evaluated) = self.eval_expr(&b.ast()) {
                    if !evaluated.is_empty() {
                        bg_val_opt = Some(evaluated);
                    }
                }
                if crate::expr::is_proto_ast_reactive(&b.ast()) {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash_key, &b.ast());
                    let mut bind_keys = crate::expr::find_all_proto_input_binding_keys(&b.ast());
                    if bind_keys.is_empty() {
                        bind_keys.push("sys.theme".to_string());
                    }
                    for bind_key in bind_keys {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        if emit_attr_comments {
                            dynamic_style_comments.push(html_comment(&format!(
                                "{}{}:{}:style.backgroundColor:{}",
                                ATTR_ATTR_PREFIX, node_id, clean_key, hash_key
                            )));
                        }
                    }
                }
            } else if key == "color" || key == "textColor" || key == "text_color" {
                if let Some(evaluated) = self.eval_expr(&b.ast()) {
                    if !evaluated.is_empty() {
                        inline_styles.push(format!("color: {evaluated}"));
                    }
                }
                if crate::expr::is_proto_ast_reactive(&b.ast()) {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash_key, &b.ast());
                    let mut bind_keys = crate::expr::find_all_proto_input_binding_keys(&b.ast());
                    if bind_keys.is_empty() {
                        bind_keys.push("sys.theme".to_string());
                    }
                    for bind_key in bind_keys {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        if emit_attr_comments {
                            dynamic_style_comments.push(html_comment(&format!(
                                "{}{}:{}:style.color:{}",
                                ATTR_ATTR_PREFIX, node_id, clean_key, hash_key
                            )));
                        }
                    }
                }
            } else if key == "style" || key == "styleProperties" {
                if let Some(evaluated) = self.eval_expr(&b.ast()) {
                    let styles = crate::expr::parse_style_obj(&evaluated);
                    inline_styles.extend(styles);
                }
            } else if matches!(
                key,
                "display"
                    | "width"
                    | "height"
                    | "minWidth"
                    | "maxWidth"
                    | "minHeight"
                    | "maxHeight"
                    | "flex"
                    | "opacity"
                    | "border"
                    | "borderColor"
                    | "borderRadius"
                    | "transform"
                    | "cursor"
                    | "fontWeight"
                    | "textDecoration"
                    | "visibility"
                    | "pointerEvents"
            ) {
                let css_prop = match key {
                    "minWidth" => "min-width",
                    "maxWidth" => "max-width",
                    "minHeight" => "min-height",
                    "maxHeight" => "max-height",
                    "borderColor" => "border-color",
                    "borderRadius" => "border-radius",
                    "fontWeight" => "font-weight",
                    "textDecoration" => "text-decoration",
                    "pointerEvents" => "pointer-events",
                    other => other,
                };
                if let Some(evaluated) = self.eval_expr(&b.ast()) {
                    if !evaluated.is_empty() {
                        inline_styles.push(format!("{css_prop}: {evaluated}"));
                    }
                }
                if crate::expr::is_proto_ast_reactive(&b.ast()) {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash_key, &b.ast());
                    let mut bind_keys = crate::expr::find_all_proto_input_binding_keys(&b.ast());
                    if bind_keys.is_empty() {
                        bind_keys.push("sys.theme".to_string());
                    }
                    for bind_key in bind_keys {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        if emit_attr_comments {
                            dynamic_style_comments.push(html_comment(&format!(
                                "{}{}:{}:style.{}:{}",
                                ATTR_ATTR_PREFIX, node_id, clean_key, key, hash_key
                            )));
                        }
                    }
                }
            } else if let Some(name) = key.strip_prefix(aether_styles::CLASS_BINDING_PREFIX) {
                // A linker style input (`class=__ae_v<n>`) selects native style cases only: web
                // renders the overrides it stands for inline and updates them itself.
                if aether_styles::is_style_input_class(name) {
                    continue;
                }
                // `class=NAME`: the first frame's classes and case come from
                // `resolve_web_style`; the runtime toggles NAME (and swaps the case) as the
                // value changes.
                if crate::expr::is_proto_ast_reactive(&b.ast()) && emit_attr_comments {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash_key, &b.ast());
                    for bind_key in crate::expr::find_all_proto_input_binding_keys(&b.ast()) {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:{}:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, key, hash_key
                        )));
                    }
                }
            } else if key == "playbackRate" && matches!(kind, Kind::Video | Kind::Audio) {
                // A bound `<Video playbackRate={x}>`: the media plugin's
                // `data-playback-rate` handler assigns `el.playbackRate`, which
                // no attribute can.
                if crate::expr::is_proto_ast_reactive(&b.ast()) && emit_attr_comments {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash_key, &b.ast());
                    for bind_key in crate::expr::find_all_proto_input_binding_keys(&b.ast()) {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:data-playback-rate:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, hash_key
                        )));
                    }
                }
            } else if let (Some(field), true) =
                (key.strip_prefix("mediaSession."), matches!(kind, Kind::Video | Kind::Audio))
            {
                // A bound `mediaSession` field (STATE_SEMANTICS.md §23): `emit_video` /
                // `emit_audio` render its first value as `data-media-<field>`, and the runtime
                // keeps the attribute (and the browser's media session) current.
                if crate::expr::is_proto_ast_reactive(&b.ast()) && emit_attr_comments {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash_key, &b.ast());
                    for bind_key in crate::expr::find_all_proto_input_binding_keys(&b.ast()) {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:data-media-{}:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, field, hash_key
                        )));
                    }
                }
            } else if key == "variant" {
                let is_badge = kind == Kind::Text
                    && node
                        .class_selectors()
                        .iter()
                        .any(|c| c.to_str().unwrap_or("") == CLASS_BADGE);
                let variant_target = match kind {
                    Kind::Button if !is_chip_node(node) => Some((CLASS_BUTTON, "danger")),
                    Kind::Input => Some((CLASS_INPUT, "destructive")),
                    Kind::Picker => Some((CLASS_SELECT, "destructive")),
                    _ if is_badge => Some((CLASS_BADGE, "destructive")),
                    _ => None,
                };
                if let Some((cls_prefix, danger_sfx)) = variant_target {
                    if crate::expr::is_proto_ast_reactive(&b.ast()) {
                        let expr_str = format!(
                            "__variant_{cls_prefix}:{}",
                            crate::expr::proto_ast_to_expr_string(&b.ast())
                        );
                        let inner_js = crate::expr::proto_ast_to_js_body(&b.ast());
                        let body = if inner_js.is_empty() {
                            String::new()
                        } else {
                            format!(
                                "((__v)=>(__v===\"destructive\"||__v===\"danger\"?\"{cls_prefix}-{danger_sfx}\":__v===\"primary\"||__v===\"secondary\"||__v===\"outline\"||__v===\"ghost\"?\"{cls_prefix}-\"+__v:\"\"))(String(({inner_js})??\"\").trim().toLowerCase())"
                            )
                        };
                        let seed = self
                            .eval_expr(&b.ast())
                            .and_then(|eval_v| match eval_v.trim().to_ascii_lowercase().as_str() {
                                "primary" => Some(format!("{cls_prefix}-primary")),
                                "secondary" => Some(format!("{cls_prefix}-secondary")),
                                "outline" => Some(format!("{cls_prefix}-outline")),
                                "ghost" => Some(format!("{cls_prefix}-ghost")),
                                "destructive" | "danger" => {
                                    Some(format!("{cls_prefix}-{danger_sfx}"))
                                }
                                _ => None,
                            })
                            .unwrap_or_default();
                        let bind_keys = crate::expr::find_all_proto_input_binding_keys(&b.ast());
                        dynamic_class_parts.push((expr_str, body, seed, bind_keys, b.ast()));
                    }
                }
            } else if key == "size" {
                if kind == Kind::Icon {
                    if let Some(eval_s) = self.eval_expr(&b.ast()) {
                        let lower = eval_s.trim().to_ascii_lowercase();
                        let dp_opt = match lower.as_str() {
                            "xs" => Some(14.0_f32),
                            "sm" => Some(16.0_f32),
                            "md" => Some(20.0_f32),
                            "lg" => Some(24.0_f32),
                            "xl" => Some(32.0_f32),
                            _ => lower
                                .strip_suffix("px")
                                .or_else(|| lower.strip_suffix("dp"))
                                .or_else(|| lower.strip_suffix("sp"))
                                .unwrap_or(lower.as_str())
                                .trim()
                                .parse::<f32>()
                                .ok()
                                .filter(|&v| v.is_finite() && v > 0.0),
                        };
                        if let Some(dp) = dp_opt {
                            let dp_str = if (dp - (dp as i32 as f32)).abs() < f32::EPSILON {
                                format!("{}px", dp as i32)
                            } else {
                                format!("{dp}px")
                            };
                            inline_styles.push(format!("width: {dp_str}"));
                            inline_styles.push(format!("height: {dp_str}"));
                            inline_styles.push(format!("font-size: {dp_str}"));
                        }
                    }
                    if crate::expr::is_proto_ast_reactive(&b.ast()) && emit_attr_comments {
                        let expr_str = format!(
                            "__icon_size:{}",
                            crate::expr::proto_ast_to_expr_string(&b.ast())
                        );
                        let hash_key = crate::expr::compute_expression_hash(&expr_str);
                        if !hash_key.is_empty() && !self.manifest_entries.contains_key(&hash_key) {
                            let inner_js = crate::expr::proto_ast_to_js_body(&b.ast());
                            if !inner_js.is_empty() {
                                let body = format!(
                                    "((__s)=>{{const __l=String(__s??\"\").trim().toLowerCase();if(__l===\"xs\")return\"14px\";if(__l===\"sm\")return\"16px\";if(__l===\"md\")return\"20px\";if(__l===\"lg\")return\"24px\";if(__l===\"xl\")return\"32px\";const __n=parseFloat(__l.replace(/(px|dp|sp)$/,\"\"));return Number.isFinite(__n)&&__n>0?__n+\"px\":\"\";}})({inner_js})"
                                );
                                self.manifest_entries.insert(hash_key.clone(), body);
                                self.add_key_equality_hint(&hash_key, &b.ast());
                            }
                        }
                        for bind_key in crate::expr::find_all_proto_input_binding_keys(&b.ast()) {
                            let clean_key =
                                bind_key.trim_start_matches("state.").trim_start_matches("props.");
                            for prop in ["width", "height", "fontSize"] {
                                dynamic_style_comments.push(html_comment(&format!(
                                    "{}{}:{}:style.{}:{}",
                                    ATTR_ATTR_PREFIX, node_id, clean_key, prop, hash_key
                                )));
                            }
                        }
                    }
                } else {
                    // Shared with the native linker, which selects the same class from
                    // `class=` bindings (`aether_styles::builtin`).
                    if let Some(cls_prefix) = aether_styles::builtin::size_class_prefix(*node) {
                        if crate::expr::is_proto_ast_reactive(&b.ast()) {
                            let expr_str = format!(
                                "__size_{cls_prefix}:{}",
                                crate::expr::proto_ast_to_expr_string(&b.ast())
                            );
                            let inner_js = crate::expr::proto_ast_to_js_body(&b.ast());
                            let body = if inner_js.is_empty() {
                                String::new()
                            } else {
                                format!(
                                    "((__s)=>(__s===\"xs\"||__s===\"sm\"||__s===\"md\"||__s===\"lg\"||__s===\"xl\"?\"{cls_prefix}-\"+__s:\"\"))(String(({inner_js})??\"\").trim().toLowerCase())"
                                )
                            };
                            let seed = self
                                .eval_expr(&b.ast())
                                .and_then(|eval_s| {
                                    match eval_s.trim().to_ascii_lowercase().as_str() {
                                        "xs" => Some(format!("{cls_prefix}-xs")),
                                        "sm" => Some(format!("{cls_prefix}-sm")),
                                        "md" => Some(format!("{cls_prefix}-md")),
                                        "lg" => Some(format!("{cls_prefix}-lg")),
                                        "xl" => Some(format!("{cls_prefix}-xl")),
                                        _ => None,
                                    }
                                })
                                .unwrap_or_default();
                            let bind_keys =
                                crate::expr::find_all_proto_input_binding_keys(&b.ast());
                            dynamic_class_parts.push((expr_str, body, seed, bind_keys, b.ast()));
                        }
                    }
                }
            } else if let Some(attr) = bound_aria_state_attr(key) {
                if let Some(v) = self.eval_expr(&b.ast()) {
                    bound_aria_states.push((attr, is_truthy_text(&v)));
                }
                // The manifest entry yields the attribute's text, "true" / "false" (or "mixed"),
                // read as the first frame is (`is_truthy_text`); the kernel writes it as is.
                if crate::expr::is_proto_ast_reactive(&b.ast()) && emit_attr_comments {
                    let expr_str =
                        format!("__aria_state:{}", crate::expr::proto_ast_to_expr_string(&b.ast()));
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    if !hash_key.is_empty() && !self.manifest_entries.contains_key(&hash_key) {
                        let inner_js = crate::expr::proto_ast_to_js_body(&b.ast());
                        if !inner_js.is_empty() {
                            let body = format!(
                                "((__s)=>__s===\"mixed\"?__s:(__s===\"\"||__s===\"false\"||__s===\"0\"||__s===\"null\"||__s===\"undefined\")?\"false\":\"true\")(String(({inner_js})??\"\").trim())"
                            );
                            self.manifest_entries.insert(hash_key.clone(), body);
                            self.add_key_equality_hint(&hash_key, &b.ast());
                        }
                    }
                    for bind_key in crate::expr::find_all_proto_input_binding_keys(&b.ast()) {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:{}:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, attr, hash_key
                        )));
                    }
                }
            } else if kind == Kind::Icon
                && (matches!(
                    aether_style_kv::effective_binding_field(b),
                    Some(
                        layout_rust_proto::BindingField::FormFieldName
                            | layout_rust_proto::BindingField::Value
                    )
                ) || key == "name")
            {
                if crate::expr::is_proto_ast_reactive(&b.ast()) && emit_attr_comments {
                    let css_weight = resolved_base.text_style().font_weight() as i32;
                    let snapped = if css_weight > 0 {
                        aether_common::icons_config::snap_icon_weight(css_weight)
                    } else {
                        0
                    };
                    let explicit_fill = match node.icon_fill() {
                        layout_rust_proto::IconFill::Outline => "outline",
                        layout_rust_proto::IconFill::Filled => "filled",
                        _ => "",
                    };
                    let node_rtl = if node.mirror_in_rtl() { "1" } else { "" };
                    let mut cands = Vec::new();
                    collect_icon_expr_literals(&b.ast(), self.state_val, &mut cands);
                    let bundle_opt = self.frozen_registry.icons.as_deref();
                    let mut pre_map = serde_json::Map::new();
                    for cand in &cands {
                        let res = resolve_web_icon(cand, node.icon_fill(), css_weight, bundle_opt);
                        let fill_attr = if !explicit_fill.is_empty() {
                            explicit_fill
                        } else if res.implies_outline {
                            "outline"
                        } else {
                            ""
                        };
                        let rtl_flag =
                            if node.mirror_in_rtl() || res.mirror_rtl { "1" } else { "" };
                        let sym_id = match res.symbol {
                            Some((id, xml, _)) => {
                                if let Some(sym_map) = self.icon_symbols.as_deref_mut() {
                                    sym_map.entry(id.clone()).or_insert(xml);
                                }
                                id
                            }
                            None => String::new(),
                        };
                        let desc = format!(
                            "{sym_id}\t{}\t{fill_attr}\t{rtl_flag}\t{snapped}",
                            res.data_icon
                        );
                        pre_map.insert(cand.clone(), serde_json::Value::String(desc));
                    }
                    let expr_str = format!(
                        "__icon_name:{explicit_fill}:{snapped}:{node_rtl}:{}",
                        crate::expr::proto_ast_to_expr_string(&b.ast())
                    );
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    if !hash_key.is_empty() && !self.manifest_entries.contains_key(&hash_key) {
                        let inner_js = crate::expr::proto_ast_to_js_body(&b.ast());
                        if !inner_js.is_empty() {
                            let fallback_tail =
                                format!("\\t{explicit_fill}\\t{node_rtl}\\t{snapped}");
                            let body = if pre_map.is_empty() {
                                format!(
                                    "((__v)=>{{const __s=String(__v??\"\").trim();return \"\\t\"+__s+\"{fallback_tail}\";}})({inner_js})"
                                )
                            } else {
                                let map_js = serde_json::to_string(&pre_map)
                                    .unwrap_or_else(|_| "{}".to_string());
                                format!(
                                    "((__v)=>{{const __s=String(__v??\"\").trim();const __m={map_js};return Object.prototype.hasOwnProperty.call(__m,__s)?__m[__s]:(\"\\t\"+__s+\"{fallback_tail}\");}})({inner_js})"
                                )
                            };
                            self.manifest_entries.insert(hash_key.clone(), body);
                            self.add_key_equality_hint(&hash_key, &b.ast());
                        }
                    }
                    for bind_key in crate::expr::find_all_proto_input_binding_keys(&b.ast()) {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:data-icon:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, hash_key
                        )));
                    }
                }
            } else if key == "disabled" {
                if crate::expr::is_proto_ast_reactive(&b.ast()) && emit_attr_comments {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash_key, &b.ast());
                    for bind_key in crate::expr::find_all_proto_input_binding_keys(&b.ast()) {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:disabled:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, hash_key
                        )));
                    }
                }
            } else if key == "refreshing" || key == "scroll_refreshing" {
                if crate::expr::is_proto_ast_reactive(&b.ast()) && emit_attr_comments {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash_key, &b.ast());
                    for bind_key in crate::expr::find_all_proto_input_binding_keys(&b.ast()) {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:{}:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, ATTR_REFRESHING, hash_key
                        )));
                    }
                }
            }
        }

        // Bound style properties (`StyleOverride`): the first frame's value inline, after the
        // node's classes as an inline style is, and an `ae-attr` comment per input the runtime
        // re-evaluates the field on (`style.<key>`, CSSOM-assigned).
        // Opacity and transform driven by one scroll-linked key also run as scroll-driven CSS
        // animations where supported (`scroll_timeline`, §13). Not on a node with keyframe
        // animations or transitions of its own, whose `animation` the class would replace.
        let mut scroll_anims: Vec<crate::html::scroll_timeline::ScrollAnimation> = Vec::new();
        // A scroll transition (§13) runs as a view-timeline animation inside a scroll view, and
        // then owns the node's `animation`.
        let scroll_transition = (node.has_scroll_transition()
            && self.scroll_view_depth > 0
            && !node.has_animation()
            && !shimmer)
            .then(|| {
                let st = node.scroll_transition();
                crate::html::scroll_timeline::scroll_transition_css(
                    crate::html::scroll_timeline::TransitionEdge::of(st.leading()),
                    crate::html::scroll_timeline::TransitionEdge::of(st.trailing()),
                    self.vertical_scroll_depth == 0,
                )
            })
            .flatten();
        let may_scroll_animate = !self.scroll_timelines.is_empty()
            && !node.has_animation()
            && !shimmer
            && scroll_transition.is_none();
        for o in node.style_overrides().iter() {
            let Some(spec) = aether_style_kv::style_field_spec(o.field()) else {
                continue;
            };
            let value = o.value();
            if may_scroll_animate
                && matches!(
                    o.field(),
                    layout_rust_proto::StyleField::Opacity
                        | layout_rust_proto::StyleField::Transform
                )
            {
                if let Some(anim) = self.scroll_animation_for(&value, spec) {
                    scroll_anims.push(anim);
                }
            }
            let is_background = o.field() == layout_rust_proto::StyleField::Background;
            if let Some(evaluated) = self.eval_expr(&value) {
                if !aether_style_kv::is_unset_override_value(&evaluated) {
                    if is_background {
                        bg_val_opt = Some(evaluated.clone());
                    } else if o.field() == layout_rust_proto::StyleField::SurfaceMaterial {
                        let filter =
                            match aether_style_kv::parse_surface_material_keyword(evaluated.trim())
                            {
                                Some(layout_rust_proto::SurfaceMaterial::None) => Some("none"),
                                Some(layout_rust_proto::SurfaceMaterial::UltraThin) => {
                                    Some("blur(8px) saturate(180%)")
                                }
                                Some(layout_rust_proto::SurfaceMaterial::Thin) => {
                                    Some("blur(12px) saturate(180%)")
                                }
                                Some(layout_rust_proto::SurfaceMaterial::Regular) => {
                                    Some("blur(16px) saturate(180%)")
                                }
                                Some(layout_rust_proto::SurfaceMaterial::Thick) => {
                                    Some("blur(24px) saturate(180%)")
                                }
                                Some(layout_rust_proto::SurfaceMaterial::Chrome) => {
                                    Some("blur(20px) saturate(190%)")
                                }
                                Some(layout_rust_proto::SurfaceMaterial::LiquidGlass) => {
                                    Some("blur(20px) saturate(200%)")
                                }
                                Some(layout_rust_proto::SurfaceMaterial::LiquidGlassClear) => {
                                    Some("blur(12px) saturate(180%)")
                                }
                                _ => None,
                            };
                        if let Some(f) = filter {
                            inline_styles.push(format!("-webkit-backdrop-filter: {f}"));
                            inline_styles.push(format!("backdrop-filter: {f}"));
                        }
                    } else if o.field() == layout_rust_proto::StyleField::BackdropBlur {
                        let trimmed = evaluated.trim();
                        let filter = if trimmed.eq_ignore_ascii_case("none")
                            || trimmed == "0"
                            || trimmed == "0px"
                        {
                            "none".to_string()
                        } else if trimmed.contains('(') {
                            trimmed.to_string()
                        } else {
                            format!("blur({})", css_override_value(spec, trimmed))
                        };
                        inline_styles.push(format!("-webkit-backdrop-filter: {filter}"));
                        inline_styles.push(format!("backdrop-filter: {filter}"));
                    } else if o.field() == layout_rust_proto::StyleField::ImageTint {
                        let trimmed = evaluated.trim();
                        if !trimmed.is_empty() {
                            inline_styles.push(format!(
                                "--aether-image-tint: {}",
                                css_override_value(spec, trimmed)
                            ));
                        }
                    } else if matches!(
                        o.field(),
                        layout_rust_proto::StyleField::TouchFeedbackEnabled
                            | layout_rust_proto::StyleField::TouchFeedbackColor
                            | layout_rust_proto::StyleField::TouchFeedbackCornerRadius
                            | layout_rust_proto::StyleField::TouchFeedbackRadius
                            | layout_rust_proto::StyleField::TouchFeedbackClipToView
                            | layout_rust_proto::StyleField::HitSlop
                            | layout_rust_proto::StyleField::HitSlopTop
                            | layout_rust_proto::StyleField::HitSlopBottom
                            | layout_rust_proto::StyleField::HitSlopLeft
                            | layout_rust_proto::StyleField::HitSlopRight
                            | layout_rust_proto::StyleField::TextFadeWidth
                            | layout_rust_proto::StyleField::TextFadeOffset
                    ) {
                        let trimmed = evaluated.trim();
                        if !trimmed.is_empty() {
                            inline_styles.push(format!(
                                "--aether-{}: {}",
                                spec.css,
                                css_override_value(spec, trimmed)
                            ));
                        }
                    } else if o.field() == layout_rust_proto::StyleField::MaxLines {
                        if let Ok(n) = evaluated.trim().trim_end_matches('u').parse::<u32>() {
                            if n > 0 {
                                inline_styles.push(format!("-webkit-line-clamp: {}", n));
                            }
                        }
                    } else if o.field() == layout_rust_proto::StyleField::UserSelectable {
                        let css_val = match evaluated.trim().to_ascii_lowercase().as_str() {
                            "true" | "1" | "text" | "all" => Some("text"),
                            "false" | "0" | "none" => Some("none"),
                            _ => None,
                        };
                        if let Some(v) = css_val {
                            inline_styles.push(format!("user-select: {}", v));
                        }
                    } else {
                        inline_styles.push(format!(
                            "{}: {}",
                            spec.css,
                            css_override_value(spec, &evaluated)
                        ));
                    }
                }
            }
            if crate::expr::is_proto_ast_reactive(&value) && emit_attr_comments {
                let expr_str = crate::expr::proto_ast_to_expr_string(&value);
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, &value);
                let mut bind_keys = crate::expr::find_all_proto_input_binding_keys(&value);
                if bind_keys.is_empty() {
                    bind_keys.push("sys.theme".to_string());
                }
                // The background has always been driven as `backgroundColor`.
                let prop = if is_background {
                    "backgroundColor"
                } else if o.field() == layout_rust_proto::StyleField::BackdropBlur {
                    "backdropFilter"
                } else {
                    spec.key
                };
                for bind_key in bind_keys {
                    let clean_key =
                        bind_key.trim_start_matches("state.").trim_start_matches("props.");
                    dynamic_style_comments.push(html_comment(&format!(
                        "{}{}:{}:style.{}:{}",
                        ATTR_ATTR_PREFIX, node_id, clean_key, prop, hash_key
                    )));
                }
            }
        }

        if let Some((class, css)) = scroll_transition {
            if !self.page_css_builder.contains(&css) {
                self.page_css_builder.push_str(&css);
            }
            classes.push(Cow::Owned(class));
        }
        if let Some((class, css)) = crate::html::scroll_timeline::animations_css(&scroll_anims) {
            if !self.page_css_builder.contains(&css) {
                self.page_css_builder.push_str(&css);
            }
            for a in &scroll_anims {
                self.scroll_timelines_used.insert(a.timeline.clone());
            }
            classes.push(Cow::Owned(class));
        }

        if let Some(ref bg) = bg_val_opt {
            if !bg.is_empty() {
                if let Some(cls) = self.frozen_registry.lookup_class("background", bg) {
                    classes.push(Cow::Borrowed(cls));
                } else {
                    inline_styles.push(format!("background-color: {}", bg));
                }
            }
        }

        if shimmer {
            classes.push(Cow::Borrowed(CLASS_SHIMMER));
        }

        if node.mirror_in_rtl() {
            if !classes.iter().any(|c| c == "ae-mirror-rtl") {
                classes.push(Cow::Borrowed("ae-mirror-rtl"));
            }
            const MIRROR_RTL_CSS: &str = ".ae-mirror-rtl:dir(rtl) { transform: scaleX(-1); }\n";
            if !self.page_css_builder.contains(".ae-mirror-rtl:dir(rtl)") {
                self.page_css_builder.push_str(MIRROR_RTL_CSS);
            }
        }

        // Authored classes whose app rules the atomic classes above replace are left off.
        for s in kept_statics {
            if !s.starts_with("ae_compound_") && !classes.iter().any(|c| *c == s) {
                classes.push(Cow::Owned(s));
            }
        }

        // `class_expr` is the author's `className` when it depends on state.
        // It is a delta over the selectors above, never a replacement: read
        // after them and only ever appending, so the layout, animation and
        // frozen-registry classes it knows nothing about survive.
        if node.has_class_expr() {
            let class_ast = node.class_expr();
            // Paint the initial value, so the first frame is already right
            // and the class does not appear only once hydration has run.
            //
            // `added` is what this expression contributed *beyond* what the
            // element already carried, which is not the same as what it
            // evaluated to: a name it shares with a static selector was
            // already there. The runtime is told the difference, so that when
            // the value changes it takes back only what it put on.
            let mut added: Vec<String> = Vec::new();
            let registry: &'a FrozenAtomicRegistry = self.frozen_registry;
            if let Some(evaluated) = self.eval_expr(&class_ast) {
                for name in evaluated.split_whitespace() {
                    // Its styles are in the atomic classes of the node's current case.
                    if registry.web_styles().is_droppable(name) {
                        continue;
                    }
                    if !classes.iter().any(|c| c == name) {
                        classes.push(Cow::Owned(name.to_string()));
                        added.push(name.to_string());
                    }
                }
            }
            if crate::expr::is_proto_ast_reactive(&class_ast) {
                let expr_str = crate::expr::proto_ast_to_expr_string(&class_ast);
                let body = crate::expr::proto_ast_to_js_body(&class_ast);
                let mut bind_keys = crate::expr::find_all_proto_input_binding_keys(&class_ast);
                if bind_keys.is_empty() {
                    bind_keys.push("sys.theme".to_string());
                }
                let seed = added.join(" ");
                dynamic_class_parts.push((expr_str, body, seed, bind_keys, class_ast));
            }
        }
        if !dynamic_class_parts.is_empty() {
            if dynamic_class_parts.len() == 1 {
                let (expr_str, body, seed, bind_keys, ast) = &dynamic_class_parts[0];
                let hash_key = crate::expr::compute_expression_hash(expr_str);
                if !hash_key.is_empty() && !self.manifest_entries.contains_key(&hash_key) {
                    if !body.is_empty() {
                        self.manifest_entries.insert(hash_key.clone(), body.clone());
                        self.add_key_equality_hint(&hash_key, ast);
                    }
                }
                if emit_attr_comments {
                    for bind_key in bind_keys {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:{}:{}:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, SPEC_CLASS, hash_key, seed
                        )));
                    }
                }
            } else {
                let combined_expr = dynamic_class_parts
                    .iter()
                    .map(|(e, _, _, _, _)| e.as_str())
                    .collect::<Vec<_>>()
                    .join(" + \" \" + ");
                let hash_key = crate::expr::compute_expression_hash(&combined_expr);
                if !hash_key.is_empty() && !self.manifest_entries.contains_key(&hash_key) {
                    let bodies: Vec<&str> = dynamic_class_parts
                        .iter()
                        .map(|(_, b, _, _, _)| b.as_str())
                        .filter(|b| !b.is_empty())
                        .collect();
                    if !bodies.is_empty() {
                        let combined_body =
                            format!("[{}].filter(Boolean).join(\" \")", bodies.join(","));
                        self.manifest_entries.insert(hash_key.clone(), combined_body);
                        for (_, _, _, _, ast) in &dynamic_class_parts {
                            self.add_key_equality_hint(&hash_key, ast);
                        }
                    }
                }
                let combined_seed = dynamic_class_parts
                    .iter()
                    .map(|(_, _, s, _, _)| s.as_str())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                if emit_attr_comments {
                    let mut seen_keys: Vec<String> = Vec::new();
                    for (_, _, _, bind_keys, _) in &dynamic_class_parts {
                        for bind_key in bind_keys {
                            let clean_key = bind_key
                                .trim_start_matches("state.")
                                .trim_start_matches("props.")
                                .to_string();
                            if !seen_keys.contains(&clean_key) {
                                seen_keys.push(clean_key.clone());
                                dynamic_style_comments.push(html_comment(&format!(
                                    "{}{}:{}:{}:{}:{}",
                                    ATTR_ATTR_PREFIX,
                                    node_id,
                                    clean_key,
                                    SPEC_CLASS,
                                    hash_key,
                                    combined_seed
                                )));
                            }
                        }
                    }
                }
            }
        }
        FrameStyles {
            classes,
            inline_styles,
            resolved_base,
            style_switch_attr,
            dynamic_style_comments,
            bound_aria_states,
            emit_attr_comments,
        }
    }

    /// Actions, navigation, visibility actions and validation: `action_attr` so far, the
    /// navigation target and its `to` attribute.
    #[inline]
    fn frame_actions(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        classes: &mut Vec<Cow<'a, str>>,
        resolved_base: &layout_rust_proto::LayoutStyle,
        style_switch_attr: &Option<String>,
    ) -> (String, Option<String>, String) {
        let mut action_attr = String::new();
        if let Some(ref switch) = style_switch_attr {
            action_attr.push_str(&format!(
                " {}=\"{}\"",
                ATTR_STYLE_SWITCH,
                crate::escape_html(switch)
            ));
        }
        // Declarative transitions (STATE_SEMANTICS.md §17): the `ae-tx` track list for the
        // runtime, and the mount transitions' start as an `@starting-style` rule, so the
        // server-rendered markup animates in on first paint without waiting for the runtime.
        {
            let tx_tracks = transition_tracks(node, resolved_base.transition_duration_ms());
            if !tx_tracks.is_empty() {
                action_attr.push_str(&format!(
                    " {}=\"{}\"",
                    ATTR_TX,
                    crate::escape_html(&tx_attr_json(&tx_tracks))
                ));
                if let Some(body) = starting_style_body(&tx_tracks, &resolved_base) {
                    let hash = crate::expr::compute_expression_hash(&body);
                    let class = format!("ae-tx-{}", hash.trim_start_matches("e_"));
                    let rule = format!("@starting-style{{.{class}{{{body}}}}}\n");
                    if !self.page_css_builder.contains(&rule) {
                        self.page_css_builder.push_str(&rule);
                    }
                    classes.push(Cow::Owned(class));
                }
                if let Some((class, css)) = bounds_hold_css(&tx_tracks) {
                    if !self.page_css_builder.contains(&css) {
                        self.page_css_builder.push_str(&css);
                    }
                    classes.push(Cow::Owned(class));
                }
                // Spring tracks' per-platform-style `<duration> <easing>` (§30.4).
                for line in spring_vars_css(&tx_tracks).lines() {
                    if !self.page_css_builder.contains(line) {
                        self.page_css_builder.push_str(line);
                        self.page_css_builder.push('\n');
                    }
                }
            }
        }
        let mut nav_target: Option<String> = None;
        let mut nav_prefetch: Option<&'static str> = None;
        let mut nav_transition: Option<&'static str> = None;
        let mut nav_replace: bool = false;
        let mut sandbox_prevent: Vec<String> = Vec::new();
        let mut sandbox_stop: Vec<String> = Vec::new();
        // Visibility actions (STATE_SEMANTICS.md §11), read by the runtime's viewport tracker
        // (`plugins/lazy_views.ts`) from one `ae-visible` JSON list.
        let mut visible_specs: Vec<serde_json::Value> = Vec::new();
        // Manifest ids of `Action.once` actions (§12).
        let mut once_ids: Vec<String> = Vec::new();
        for act in node.actions().iter() {
            let trigger = act.trigger().to_str().unwrap_or("");
            if matches!(
                trigger,
                "drag_start"
                    | "drag_end"
                    | "drop"
                    | "press"
                    | "double_tap"
                    | "swipe"
                    | TRIGGER_END_REACHED
                    | TRIGGER_REFRESH
            ) {
                self.required_plugins.insert("gestures".to_string());
            }
            if matches!(trigger, TRIGGER_MESSAGE | TRIGGER_ON_MESSAGE | TRIGGER_IMAGE_LONG_PRESS) {
                self.required_plugins.insert("iframe".to_string());
            }
            if trigger == TRIGGER_NOTIFICATION
                || act.commands().iter().any(|c| command_uses_notifications(&c))
            {
                self.required_plugins.insert("notifications".to_string());
            }
            if act.commands().iter().any(|c| command_uses_web_grpc(&c)) {
                self.required_plugins.insert("grpc".to_string());
            }
            if self.scope_context.is_none() {
                for cmd in act.commands().iter() {
                    if cmd.r#type() == layout_rust_proto::CommandType::Camera {
                        *self.has_camera = true;
                    }
                }
            }
            let is_tap_trigger =
                matches!(trigger, TRIGGER_TAP | TRIGGER_CLICK | TRIGGER_PRESS | "action");
            let is_tap_nav = is_tap_trigger
                && act.commands().len() == 1
                && act.commands().iter().any(|c| {
                    c.r#type() == layout_rust_proto::CommandType::Navigate
                        && c.navigate_params().history_delta() == 0
                        && !c.navigate_params().screen_id().is_empty()
                });
            if is_tap_nav {
                if let Some(cmd) = act.commands().iter().next() {
                    let nav = cmd.navigate_params();
                    let s_id = nav.screen_id().to_str().unwrap_or("");
                    nav_target = Some(crate::safe_url(s_id).into_owned());
                    nav_prefetch = prefetch_strategy_to_html(nav.prefetch_strategy());
                    nav_transition = screen_transition_to_html(nav.transition());
                    nav_replace = nav.replace();
                }
            } else if let Some(m) = node_manifest_action(&act, self.is_trusted) {
                // On an untrusted route a script handler runs in the
                // sandbox frame, after the parent's dispatch has returned,
                // so it cannot cancel the event itself: the parent does it
                // synchronously when the element says so.
                if m.source == crate::expr::ActionSource::Script && !self.is_trusted {
                    if script_calls_event_method(&m.body, "preventDefault") {
                        sandbox_prevent.push(m.id.clone());
                    }
                    if script_calls_event_method(&m.body, "stopPropagation") {
                        sandbox_stop.push(m.id.clone());
                    }
                }
                let act_str = &m.body;
                let hash = &m.id;
                let mut recognized_trigger = true;
                match trigger {
                    TRIGGER_TAP | TRIGGER_CLICK | TRIGGER_PRESS | "action" => {
                        if !self.in_repeater_item {
                            action_attr.push_str(&format!(" {}=\"{}\"", ATTR_CLICK, hash));
                        }
                    }
                    TRIGGER_APPEAR => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_APPEAR, hash));
                    }
                    TRIGGER_VISIBLE
                    | TRIGGER_HIDDEN
                    | TRIGGER_VISIBILITY_CHANGE
                    | TRIGGER_DWELL_CANCEL
                    | TRIGGER_ACTIVE
                    | TRIGGER_INACTIVE => {
                        let mut spec = serde_json::json!({
                            "t": trigger,
                            "h": hash,
                            "r": act.intersection_ratio(),
                            "d": i32::from(act.intersection_direction()),
                            "w": act.dwell_ms(),
                        });
                        if act.has_intersection_exit_ratio() {
                            spec["x"] = serde_json::json!(act.intersection_exit_ratio());
                        }
                        if matches!(trigger, TRIGGER_ACTIVE | TRIGGER_INACTIVE) {
                            // Visibility groups (§15).
                            spec["g"] =
                                serde_json::json!(act.visibility_group().to_str().unwrap_or(""));
                        }
                        visible_specs.push(spec);
                    }
                    TRIGGER_CHANGE | "onValueChange" | "onChangeText" => {
                        let is_simple_setter = act_str.contains("$value")
                            || act_str.contains("setState")
                            || act_str.contains("setSession")
                            || act_str.contains("setStorage");
                        if !is_simple_setter {
                            action_attr.push_str(&format!(" {}=\"{}\"", ATTR_CHANGE, hash));
                        }
                    }
                    // Every edit (the DOM `input` event); `onChange` above runs on
                    // commit, as on Android and iOS (STATE_SEMANTICS.md §10).
                    TRIGGER_INPUT => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_INPUT, hash));
                    }
                    TRIGGER_SUBMIT => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_SUBMIT, hash));
                    }
                    TRIGGER_INVALID => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_INVALID, hash));
                    }
                    TRIGGER_BLUR => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_BLUR, hash));
                    }
                    TRIGGER_FOCUS => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_FOCUS, hash));
                    }
                    TRIGGER_ENTER => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_ENTER, hash));
                    }
                    "onKeyDown" if !act.commands().is_empty() => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_ENTER, hash));
                    }
                    TRIGGER_DOUBLE_TAP | "gestureOnDoubleTap" => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_DOUBLE_TAP, hash));
                    }
                    TRIGGER_LONG_PRESS | "gestureOnLongPress" => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_PRESS, hash));
                    }
                    TRIGGER_END_REACHED => {
                        // Read by the runtime's delegated scroll listener
                        // (`client/web/runtime/src/plugins/gestures.ts`),
                        // alongside `ae-threshold` / `ae-loading-key`,
                        // which the ScrollView render emits.
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_END_REACHED, hash));
                    }
                    TRIGGER_REFRESH => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_ON_REFRESH, hash));
                    }
                    // Scroll view triggers (STATE_SEMANTICS.md §13), run by the
                    // runtime's scroll view tracker (`scroll_views.ts`).
                    TRIGGER_SCROLL => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_ON_SCROLL, hash));
                    }
                    TRIGGER_SCROLL_START => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_SCROLL_START, hash));
                    }
                    TRIGGER_SCROLL_END => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_SCROLL_END, hash));
                    }
                    "swipe" | "onSwipe" => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_SWIPE, hash));
                    }
                    TRIGGER_DRAG_START => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_DRAG_START, hash));
                    }
                    TRIGGER_DRAG_END => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_DRAG_END, hash));
                    }
                    TRIGGER_PINCH_END => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_PINCH_END, hash));
                    }
                    TRIGGER_ROTATE_END => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_ROTATE_END, hash));
                    }
                    TRIGGER_DRAG_ENTER => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_DRAG_ENTER, hash));
                    }
                    TRIGGER_DRAG_LEAVE => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_DRAG_LEAVE, hash));
                    }
                    TRIGGER_DRAG_OVER => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_DRAG_OVER, hash));
                    }
                    TRIGGER_DROP => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_DROP, hash));
                    }
                    TRIGGER_MESH_CLICK => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_MESH_CLICK, hash));
                    }
                    TRIGGER_CAMERA_CHANGE => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_CAMERA_CHANGE, hash));
                    }
                    TRIGGER_MESSAGE | TRIGGER_ON_MESSAGE => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_MESSAGE, hash));
                    }
                    TRIGGER_IMAGE_LONG_PRESS => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_IMAGE_LONG_PRESS, hash));
                    }
                    TRIGGER_ANIMATION_COMPLETE => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_ANIMATION_COMPLETE, hash));
                    }
                    // Run by the runtime's transitions chunk (`transitions.ts`, §17.5).
                    TRIGGER_TRANSITION_COMPLETE | TRIGGER_TRANSITION_END => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_TX_COMPLETE, hash));
                    }
                    "onTimeUpdate" => {
                        action_attr.push_str(&format!(" data-on-time-update=\"{}\"", hash));
                    }
                    "onLoadedMetadata" => {
                        action_attr.push_str(&format!(" data-on-loaded-metadata=\"{}\"", hash));
                    }
                    "onEnded" => {
                        action_attr.push_str(&format!(" data-on-ended=\"{}\"", hash));
                    }
                    "onPlay" => {
                        action_attr.push_str(&format!(" data-on-play=\"{}\"", hash));
                    }
                    "onPause" => {
                        action_attr.push_str(&format!(" data-on-pause=\"{}\"", hash));
                    }
                    "onWaiting" => {
                        action_attr.push_str(&format!(" data-on-waiting=\"{}\"", hash));
                    }
                    "onPlaying" => {
                        action_attr.push_str(&format!(" data-on-playing=\"{}\"", hash));
                    }
                    "onFullscreenChange" => {
                        action_attr.push_str(&format!(" data-on-fullscreen-change=\"{}\"", hash));
                    }
                    // Media session events (STATE_SEMANTICS.md §23), run by the media plugin.
                    "onPipChange" => {
                        action_attr.push_str(&format!(" data-on-pip-change=\"{}\"", hash));
                    }
                    "onRemotePlaybackChange" => {
                        action_attr
                            .push_str(&format!(" data-on-remote-playback-change=\"{}\"", hash));
                    }
                    "onNextTrack" => {
                        action_attr.push_str(&format!(" data-on-next-track=\"{}\"", hash));
                    }
                    "onPreviousTrack" => {
                        action_attr.push_str(&format!(" data-on-previous-track=\"{}\"", hash));
                    }
                    // Foreground push notification handler (STATE_SEMANTICS.md §24), run by the
                    // notifications plugin.
                    TRIGGER_NOTIFICATION => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_ON_NOTIFICATION, hash));
                    }
                    TRIGGER_CLOSE => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_ON_CLOSE, hash));
                    }
                    TRIGGER_OPEN_CHANGE => {
                        action_attr.push_str(&format!(" {}=\"{}\"", ATTR_ON_OPEN_CHANGE, hash));
                    }
                    "onPrimaryAction" | "onConfirm" | "onCancel" | "onDismiss" => {
                        // Attached directly to the synthesized primary-action or
                        // dialog-action button below; still registered in the manifest.
                    }
                    _ => {
                        recognized_trigger = false;
                    }
                }
                if recognized_trigger && self.scope_context.is_none() {
                    if m.body.contains("Aether.camera.")
                        || m.body.contains("Aether?.camera.")
                        || m.body.contains("CameraView")
                        || m.body.contains("useCameraPermissions")
                    {
                        *self.has_camera = true;
                    }
                    if m.body.contains("Aether.notifications.")
                        || m.body.contains("Aether?.notifications")
                        || m.body.contains("useNotifications")
                    {
                        self.required_plugins.insert("notifications".to_string());
                    }
                    self.add_manifest_entry(m.id, m.body);
                }
            }
            // A keyed `once` is claimed session-wide inside its body
            // (`node_manifest_action`); an unkeyed one is per element.
            if act.once() && !act.has_once_key() {
                if let Some(m) = manifest_action(&act, self.is_trusted) {
                    once_ids.push(m.id);
                }
            }
            if act.debounce_ms() > 0 {
                action_attr.push_str(&format!(" {}=\"{}\"", ATTR_DEBOUNCE, act.debounce_ms()));
            }
            if act.throttle_ms() > 0 {
                action_attr.push_str(&format!(" {}=\"{}\"", ATTR_THROTTLE, act.throttle_ms()));
            }
        }
        if !visible_specs.is_empty() {
            action_attr.push_str(&format!(
                " {}=\"{}\"",
                ATTR_VISIBLE,
                crate::escape_html(&serde_json::Value::Array(visible_specs).to_string())
            ));
        }
        // Ids are `[a-z0-9_]`, so the space-separated lists need no escaping.
        if !once_ids.is_empty() {
            action_attr.push_str(&format!(" {}=\"{}\"", ATTR_ONCE, once_ids.join(" ")));
        }
        if !sandbox_prevent.is_empty() {
            action_attr.push_str(&format!(" {}=\"{}\"", ATTR_PREVENT, sandbox_prevent.join(" ")));
        }
        if !sandbox_stop.is_empty() {
            action_attr.push_str(&format!(" {}=\"{}\"", ATTR_STOP, sandbox_stop.join(" ")));
        }

        let nav_attr = if let Some(ref target) = nav_target {
            url_attr(ATTR_TO, target)
        } else {
            String::new()
        };

        if nav_target.is_some() {
            if let Some(p) = nav_prefetch {
                // `hover` is the client's own default, so emitting it would be
                // bytes on the wire that change nothing.
                if p != "hover" {
                    action_attr.push_str(&format!(" {}=\"{}\"", ATTR_PREFETCH, p));
                }
            }
            if let Some(t) = nav_transition {
                action_attr.push_str(&format!(" {}=\"{}\"", ATTR_TRANSITION, t));
            }
            if nav_replace {
                action_attr.push_str(&format!(" {}=\"true\"", ATTR_REPLACE));
            }
        }

        if node.has_gesture() {
            let g = node.gesture();
            if !g.drag_x_key().is_empty() {
                action_attr.push_str(&format!(
                    " {}=\"{}\"",
                    ATTR_DRAG_X,
                    crate::escape_html(g.drag_x_key().to_str().unwrap_or(""))
                ));
            }
            if !g.drag_y_key().is_empty() {
                action_attr.push_str(&format!(
                    " {}=\"{}\"",
                    ATTR_DRAG_Y,
                    crate::escape_html(g.drag_y_key().to_str().unwrap_or(""))
                ));
            }
            // Bounds, snap points, release spring, pinch / rotate keys (§31).
            if let Some(json) = crate::html::gestures::gesture_json(&g) {
                action_attr.push_str(&format!(
                    " {}=\"{}\"",
                    ATTR_GESTURE,
                    crate::escape_html(&json)
                ));
            }
        }

        for v in [node.component_props().get("haptic"), node.html_passthrough().get("haptic")]
            .into_iter()
            .flatten()
        {
            let h_str = literal_value_to_string(&v);
            if !h_str.is_empty() {
                action_attr.push_str(&format!(
                    " {}=\"{}\"",
                    ATTR_HAPTIC,
                    crate::escape_html(&h_str)
                ));
            }
        }

        if !node.validation_rules().is_empty() {
            let mut rules_list = Vec::new();
            let mut cel_conditions = Vec::new();
            for r in node.validation_rules().iter() {
                let mut rule_obj = serde_json::json!({
                    "ruleType": r.rule_type().to_str().unwrap_or(""),
                    "errorMessage": r.error_message().to_str().unwrap_or(""),
                    "pattern": r.pattern().to_str().unwrap_or(""),
                });
                if r.has_cel_condition() {
                    // A manifest id, not JavaScript: the runtime evaluates it
                    // with `Aether.evalExpr(id, state)` and never compiles.
                    let cel_ast = r.cel_condition();
                    let cel_id = crate::expr::compute_expression_hash(
                        &crate::expr::proto_ast_to_expr_string(&cel_ast),
                    );
                    let cel_js = crate::expr::proto_ast_to_js_body(&cel_ast);
                    if !cel_js.is_empty() {
                        self.add_manifest_entry(cel_id.clone(), cel_js);
                        if let Some(map) = rule_obj.as_object_mut() {
                            map.insert(
                                "celCondition".to_string(),
                                serde_json::Value::String(cel_id.clone()),
                            );
                        }
                        cel_conditions.push(cel_id);
                    }
                }
                rules_list.push(rule_obj);
            }
            if let Ok(r_json) = serde_json::to_string(&rules_list) {
                action_attr.push_str(&format!(
                    " {}=\"{}\"",
                    ATTR_RULES,
                    crate::escape_html(&r_json)
                ));
            }
            if !cel_conditions.is_empty() {
                // Space-separated `e_` ids; every one must hold.
                action_attr.push_str(&format!(
                    " data-validate-cel=\"{}\"",
                    crate::escape_html(&cel_conditions.join(" "))
                ));
            }
        }
        (action_attr, nav_target, nav_attr)
    }

    /// ARIA, a11y and the typed attributes, appended to `action_attr`.
    #[inline]
    fn frame_attrs(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        kind: Kind<'a>,
        node_id: &str,
        resolved_base: &layout_rust_proto::LayoutStyle,
        has_nav_target: bool,
        dynamic_style_comments: &mut Vec<String>,
        bound_aria_states: &[(&'static str, bool)],
        emit_attr_comments: bool,
        mut action_attr: &mut String,
    ) {
        let mut a11y_label_ast_opt: Option<ProtoExprView<'_>> = None;
        let mut a11y_hint_ast_opt: Option<ProtoExprView<'_>> = None;
        let mut title_ast_opt: Option<ProtoExprView<'_>> = None;
        let mut href_ast_opt: Option<ProtoExprView<'_>> = None;
        let can_bind_href = !has_nav_target
            && node.url().is_empty()
            && (matches!(kind, Kind::Box | Kind::Stack)
                || (kind == Kind::Text
                    && node.semantic_tag() == layout_rust_proto::SemanticTag::A));
        for b in node.state_bindings().iter() {
            match aether_style_kv::effective_binding_field(b) {
                Some(layout_rust_proto::BindingField::A11YLabel) => {
                    if a11y_label_ast_opt.is_none() {
                        a11y_label_ast_opt = Some(b.ast());
                    }
                }
                Some(layout_rust_proto::BindingField::A11YHint) => {
                    if a11y_hint_ast_opt.is_none() {
                        a11y_hint_ast_opt = Some(b.ast());
                    }
                }
                Some(layout_rust_proto::BindingField::NodeTitle) => {
                    if kind != Kind::Screen
                        && title_ast_opt.is_none()
                        && crate::expr::expr_contains_locale_format(&b.ast())
                    {
                        title_ast_opt = Some(b.ast());
                    }
                }
                Some(layout_rust_proto::BindingField::Url) => {
                    if can_bind_href && href_ast_opt.is_none() {
                        href_ast_opt = Some(b.ast());
                    }
                }
                _ => {
                    if can_bind_href
                        && href_ast_opt.is_none()
                        && aether_style_kv::effective_binding_key(b) == "to"
                    {
                        href_ast_opt = Some(b.ast());
                    }
                }
            }
        }

        let static_a11y_label = node.a11y_label().to_str().unwrap_or("");
        let (effective_a11y_label, a11y_label_read) = if !static_a11y_label.is_empty() {
            (static_a11y_label.to_string(), None)
        } else if let Some(ref ast) = a11y_label_ast_opt {
            let (val, read) = self.eval_expr_read(ast);
            (val.unwrap_or_default(), read)
        } else {
            (String::new(), None)
        };
        let is_image_fallback_alt = kind == Kind::Image
            && static_a11y_label.is_empty()
            && node.image_alt().is_empty()
            && !node.state_bindings().iter().any(|b| {
                aether_style_kv::effective_binding_field(b)
                    == Some(layout_rust_proto::BindingField::ImageAlt)
            });

        if !effective_a11y_label.is_empty() && !is_image_fallback_alt {
            action_attr.push_str(&self.slot_attr(
                "aria-label",
                a11y_label_read,
                &effective_a11y_label,
                SlotEscape::Html,
            ));
        }
        if let Some(ref ast) = a11y_label_ast_opt {
            if !is_image_fallback_alt && crate::expr::is_proto_ast_reactive(ast) {
                let expr_str = crate::expr::proto_ast_to_expr_string(ast);
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, ast);
                let mut dep_keys = crate::expr::find_all_proto_input_binding_keys(ast);
                if crate::expr::expr_contains_locale_format(ast) {
                    if !dep_keys.iter().any(|k| k == "sys.locale") {
                        dep_keys.push("sys.locale".to_string());
                    }
                    if !dep_keys.iter().any(|k| k == "sys.deviceLocale") {
                        dep_keys.push("sys.deviceLocale".to_string());
                    }
                }
                if !self.in_repeater_item
                    && (emit_attr_comments || crate::expr::expr_contains_locale_format(ast))
                {
                    for dep_key in dep_keys {
                        let clean_key =
                            dep_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:aria-label:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, hash_key
                        )));
                    }
                }
            }
        }

        let static_title = node.node_title().to_str().unwrap_or("");
        let (effective_title, title_read) = if !static_title.is_empty() {
            (static_title.to_string(), None)
        } else if let Some(ref ast) = title_ast_opt {
            let (val, read) = self.eval_expr_read(ast);
            (val.unwrap_or_default(), read)
        } else {
            (String::new(), None)
        };

        let static_a11y_hint = node.a11y_hint().to_str().unwrap_or("");
        let (effective_a11y_hint, a11y_hint_read) = if !static_a11y_hint.is_empty() {
            (static_a11y_hint.to_string(), None)
        } else if let Some(ref ast) = a11y_hint_ast_opt {
            let (val, read) = self.eval_expr_read(ast);
            (val.unwrap_or_default(), read)
        } else {
            (String::new(), None)
        };

        if !effective_a11y_hint.is_empty() && effective_title.is_empty() {
            action_attr.push_str(&self.slot_attr(
                "aria-describedby",
                a11y_hint_read,
                &effective_a11y_hint,
                SlotEscape::Html,
            ));
        }
        if let Some(ref ast) = a11y_hint_ast_opt {
            if effective_title.is_empty() && crate::expr::is_proto_ast_reactive(ast) {
                let expr_str = crate::expr::proto_ast_to_expr_string(ast);
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, ast);
                let mut dep_keys = crate::expr::find_all_proto_input_binding_keys(ast);
                if crate::expr::expr_contains_locale_format(ast) {
                    if !dep_keys.iter().any(|k| k == "sys.locale") {
                        dep_keys.push("sys.locale".to_string());
                    }
                    if !dep_keys.iter().any(|k| k == "sys.deviceLocale") {
                        dep_keys.push("sys.deviceLocale".to_string());
                    }
                }
                if !self.in_repeater_item
                    && (emit_attr_comments || crate::expr::expr_contains_locale_format(ast))
                {
                    for dep_key in dep_keys {
                        let clean_key =
                            dep_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:aria-describedby:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, hash_key
                        )));
                    }
                }
            }
        }

        if !effective_title.is_empty() {
            action_attr.push_str(&self.slot_attr(
                "title",
                title_read,
                &effective_title,
                SlotEscape::Html,
            ));
        }
        if let Some(ref ast) = title_ast_opt {
            if crate::expr::is_proto_ast_reactive(ast) {
                let expr_str = crate::expr::proto_ast_to_expr_string(ast);
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, ast);
                let mut dep_keys = crate::expr::find_all_proto_input_binding_keys(ast);
                if crate::expr::expr_contains_locale_format(ast) {
                    if !dep_keys.iter().any(|k| k == "sys.locale") {
                        dep_keys.push("sys.locale".to_string());
                    }
                    if !dep_keys.iter().any(|k| k == "sys.deviceLocale") {
                        dep_keys.push("sys.deviceLocale".to_string());
                    }
                }
                if !self.in_repeater_item
                    && (emit_attr_comments || crate::expr::expr_contains_locale_format(ast))
                {
                    for dep_key in dep_keys {
                        let clean_key =
                            dep_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:title:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, hash_key
                        )));
                    }
                }
            }
        }

        if let Some(ref ast) = href_ast_opt {
            if crate::expr::is_proto_ast_reactive(ast) {
                let expr_str = crate::expr::proto_ast_to_expr_string(ast);
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, ast);
                let mut dep_keys = crate::expr::find_all_proto_input_binding_keys(ast);
                if dep_keys.is_empty() {
                    dep_keys.push("href".to_string());
                }
                if !self.in_repeater_item && emit_attr_comments {
                    for dep_key in dep_keys {
                        let clean_key =
                            dep_key.trim_start_matches("state.").trim_start_matches("props.");
                        dynamic_style_comments.push(html_comment(&format!(
                            "{}{}:{}:href:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, hash_key
                        )));
                    }
                }
            }
        }

        // A role the element already has by being that element is not written
        // out: a table part's (`row`, `cell`, ...) and a `<button>`'s `button`
        // (the "Button" arm always writes `<button>`). Native clients keep it.
        if !node.a11y_role().is_empty()
            && !is_implicit_table_role(node.semantic_tag(), node.a11y_role().to_str().unwrap_or(""))
            && !(node.r#type() == layout_rust_proto::NodeType::Button
                && node.a11y_role().to_str().unwrap_or("") == "button")
        {
            action_attr.push_str(&format!(
                " role=\"{}\"",
                crate::escape_html(node.a11y_role().to_str().unwrap_or(""))
            ));
        }

        if node.a11y_hidden() {
            action_attr.push_str(" aria-hidden=\"true\"");
        }

        if node.has_a11y_expanded() {
            action_attr.push_str(&format!(" aria-expanded=\"{}\"", node.a11y_expanded()));
        }

        match node.a11y_live() {
            layout_rust_proto::A11YLiveMode::A11YLivePolite => {
                action_attr.push_str(" aria-live=\"polite\"")
            }
            layout_rust_proto::A11YLiveMode::A11YLiveAssertive => {
                action_attr.push_str(" aria-live=\"assertive\"")
            }
            _ => {}
        }

        if !node.date_time().is_empty() {
            action_attr.push_str(&format!(
                " datetime=\"{}\"",
                crate::escape_html(node.date_time().to_str().unwrap_or(""))
            ));
        }

        if !node.cite_url().is_empty() {
            action_attr.push_str(&format!(
                " cite=\"{}\"",
                crate::escape_html(node.cite_url().to_str().unwrap_or(""))
            ));
        }

        if !node.tracking_id().is_empty() {
            action_attr.push_str(&format!(
                " data-track-id=\"{}\"",
                crate::escape_html(node.tracking_id().to_str().unwrap_or(""))
            ));
        }

        if !node.tracking_type().is_empty() {
            action_attr.push_str(&format!(
                " data-track-type=\"{}\"",
                crate::escape_html(node.tracking_type().to_str().unwrap_or(""))
            ));
        }

        if !node.tracking_description().is_empty() {
            action_attr.push_str(&format!(
                " data-track-desc=\"{}\"",
                crate::escape_html(node.tracking_description().to_str().unwrap_or(""))
            ));
        }

        if !node.logging_payload().is_empty() {
            action_attr.push_str(&format!(
                " data-logging-payload=\"{}\"",
                crate::dictionary::encode_base64(node.logging_payload())
            ));
        }

        if !node.test_id().is_empty() {
            action_attr.push_str(&format!(
                " data-testid=\"{}\"",
                crate::escape_html(node.test_id().to_str().unwrap_or(""))
            ));
        }

        {
            match resolved_base.layout_direction() {
                layout_rust_proto::LayoutDirection::Ltr => action_attr.push_str(" dir=\"ltr\""),
                layout_rust_proto::LayoutDirection::Rtl => action_attr.push_str(" dir=\"rtl\""),
                layout_rust_proto::LayoutDirection::Auto => action_attr.push_str(" dir=\"auto\""),
                _ => {}
            }
        }

        let has_continuous_drag = node.has_gesture()
            && (!node.gesture().drag_x_key().is_empty() || !node.gesture().drag_y_key().is_empty());
        if node.draggable()
            && (!has_continuous_drag || action_attr.contains(&format!(" {}=", ATTR_DRAG_START)))
        {
            if !action_attr.contains(" draggable=") {
                action_attr.push_str(" draggable=\"true\"");
            }
        }

        if !node.language_tag().is_empty() && !action_attr.contains(" lang=") {
            let lang = node.language_tag().to_str().unwrap_or("");
            if !lang.is_empty() {
                action_attr.push_str(&format!(" lang=\"{}\"", crate::escape_html(lang)));
            }
        }
        if node.input_mode() != layout_rust_proto::InputMode::Unspecified {
            let im_str = match node.input_mode() {
                layout_rust_proto::InputMode::None => "none",
                layout_rust_proto::InputMode::Text => "text",
                layout_rust_proto::InputMode::Decimal => "decimal",
                layout_rust_proto::InputMode::Numeric => "numeric",
                layout_rust_proto::InputMode::Tel => "tel",
                layout_rust_proto::InputMode::Search => "search",
                layout_rust_proto::InputMode::Email => "email",
                layout_rust_proto::InputMode::Url => "url",
                _ => "",
            };
            if !im_str.is_empty() {
                action_attr.push_str(&format!(" inputmode=\"{}\"", im_str));
            }
        }
        if node.enter_key_hint() != layout_rust_proto::EnterKeyHint::Unspecified {
            let ekh_str = match node.enter_key_hint() {
                layout_rust_proto::EnterKeyHint::Enter => "enter",
                layout_rust_proto::EnterKeyHint::Done => "done",
                layout_rust_proto::EnterKeyHint::Go => "go",
                layout_rust_proto::EnterKeyHint::Next => "next",
                layout_rust_proto::EnterKeyHint::Previous => "previous",
                layout_rust_proto::EnterKeyHint::Search => "search",
                layout_rust_proto::EnterKeyHint::Send => "send",
                _ => "",
            };
            if !ekh_str.is_empty() {
                action_attr.push_str(&format!(" enterkeyhint=\"{}\"", ekh_str));
            }
        }
        if node.has_auto_correct() {
            action_attr.push_str(&format!(
                " autocorrect=\"{}\"",
                if node.auto_correct() { "on" } else { "off" }
            ));
        }
        if node.has_tab_index() {
            action_attr.push_str(&format!(" tabindex=\"{}\"", node.tab_index()));
        }
        let ce_val = node.content_editable().to_str().unwrap_or("");
        if !ce_val.is_empty() {
            action_attr.push_str(&format!(" contenteditable=\"{}\"", crate::escape_html(ce_val)));
        }
        let dl_val = node.datalist_id().to_str().unwrap_or("");
        if !dl_val.is_empty() {
            action_attr.push_str(&format!(" list=\"{}\"", crate::escape_html(dl_val)));
        }
        let pm_val = node.popover_mode().to_str().unwrap_or("");
        if !pm_val.is_empty() {
            action_attr.push_str(&format!(" popover=\"{}\"", crate::escape_html(pm_val)));
        }
        let pt_val = node.popover_target_id().to_str().unwrap_or("");
        if !pt_val.is_empty() {
            action_attr.push_str(&format!(" popovertarget=\"{}\"", crate::escape_html(pt_val)));
        }
        let pta_val = node.popover_target_action().to_str().unwrap_or("");
        if !pta_val.is_empty() {
            action_attr
                .push_str(&format!(" popovertargetaction=\"{}\"", crate::escape_html(pta_val)));
        }
        if node.has_a11y_checked() {
            action_attr.push_str(&format!(" aria-checked=\"{}\"", node.a11y_checked()));
        }
        let bound_aria =
            |name: &str| bound_aria_states.iter().find(|(n, _)| *n == name).map(|s| s.1);
        if node.has_a11y_selected() {
            action_attr.push_str(&format!(" aria-selected=\"{}\"", node.a11y_selected()));
        } else if let Some(v) = bound_aria("aria-selected") {
            action_attr.push_str(&format!(" aria-selected=\"{v}\""));
        }
        if node.has_a11y_disabled() {
            action_attr.push_str(&format!(" aria-disabled=\"{}\"", node.a11y_disabled()));
        }
        if node.has_a11y_readonly() {
            action_attr.push_str(&format!(" aria-readonly=\"{}\"", node.a11y_readonly()));
        }
        if node.has_a11y_required() {
            action_attr.push_str(&format!(" aria-required=\"{}\"", node.a11y_required()));
        }
        if node.has_a11y_invalid() {
            action_attr.push_str(&format!(" aria-invalid=\"{}\"", node.a11y_invalid()));
        }
        if node.has_a11y_pressed() {
            action_attr.push_str(&format!(" aria-pressed=\"{}\"", node.a11y_pressed()));
        } else if let Some(v) = bound_aria("aria-pressed") {
            action_attr.push_str(&format!(" aria-pressed=\"{v}\""));
        }
        if node.has_a11y_busy() {
            action_attr.push_str(&format!(" aria-busy=\"{}\"", node.a11y_busy()));
        }
        if node.has_a11y_modal() {
            action_attr.push_str(&format!(" aria-modal=\"{}\"", node.a11y_modal()));
        }
        if node.has_a11y_value_min() {
            action_attr.push_str(&format!(" aria-valuemin=\"{}\"", node.a11y_value_min()));
        }
        if node.has_a11y_value_max() {
            action_attr.push_str(&format!(" aria-valuemax=\"{}\"", node.a11y_value_max()));
        }
        if node.has_a11y_value_now() {
            action_attr.push_str(&format!(" aria-valuenow=\"{}\"", node.a11y_value_now()));
        }
        let vt = node.a11y_value_text().to_str().unwrap_or("");
        if !vt.is_empty() {
            action_attr.push_str(&format!(" aria-valuetext=\"{}\"", crate::escape_html(vt)));
        }
        let ctrl = node.a11y_controls().to_str().unwrap_or("");
        if !ctrl.is_empty() {
            action_attr.push_str(&format!(" aria-controls=\"{}\"", crate::escape_html(ctrl)));
        }
        let lby = node.a11y_labelled_by().to_str().unwrap_or("");
        if !lby.is_empty() {
            action_attr.push_str(&format!(" aria-labelledby=\"{}\"", crate::escape_html(lby)));
        }
        let curr = node.a11y_current().to_str().unwrap_or("");
        if !curr.is_empty() {
            action_attr.push_str(&format!(" aria-current=\"{}\"", crate::escape_html(curr)));
        }
        if node.has_a11y_activation_point_x() {
            action_attr.push_str(&format!(
                " data-a11y-activation-point-x=\"{}\"",
                node.a11y_activation_point_x()
            ));
        }
        if node.has_a11y_activation_point_y() {
            action_attr.push_str(&format!(
                " data-a11y-activation-point-y=\"{}\"",
                node.a11y_activation_point_y()
            ));
        }
        if node.has_link_active_color() {
            action_attr.push_str(&format!(
                " data-link-active-color=\"#{:08x}\"",
                node.link_active_color()
            ));
        }
        if node.has_highlight_padding_horizontal() {
            action_attr.push_str(&format!(
                " data-highlight-padding-horizontal=\"{}\"",
                node.highlight_padding_horizontal()
            ));
        }
        if node.has_highlight_padding_vertical() {
            action_attr.push_str(&format!(
                " data-highlight-padding-vertical=\"{}\"",
                node.highlight_padding_vertical()
            ));
        }
        if node.has_image_fade_transition() {
            action_attr.push_str(&format!(
                " data-image-fade-transition=\"{}\"",
                node.image_fade_transition()
            ));
        }
        if node.has_image_playback_playing() {
            action_attr.push_str(&format!(
                " data-image-playback-playing=\"{}\"",
                node.image_playback_playing()
            ));
        }
        if node.has_slider_show_value_label() && node.slider_show_value_label() {
            action_attr.push_str(" data-slider-show-value-label=\"true\"");
        }
        if node.has_slider_thumb_hollow_at_start() && node.slider_thumb_hollow_at_start() {
            action_attr.push_str(" data-slider-thumb-hollow-at-start=\"true\"");
        }
        if node.has_slider_tick_visibility() && node.slider_tick_visibility() != 0 {
            action_attr.push_str(&format!(
                " data-slider-tick-visibility=\"{}\"",
                node.slider_tick_visibility()
            ));
        }
        if node.has_slider_haptic_feedback() && node.slider_haptic_feedback() {
            action_attr.push_str(" data-slider-haptic-feedback=\"true\"");
        }
        if node.has_scale_to_fit() && node.scale_to_fit() {
            action_attr.push_str(" data-scale-to-fit=\"true\"");
        }

        for (k, v) in sorted_map_entries(node.data_attributes()) {
            let (k, v) = (k.to_str().unwrap_or(""), v.to_str().unwrap_or(""));
            let name = format!("data-{}", k);
            if !crate::is_safe_attr_name(&name) {
                warn_once(
                    format!("attr-name:{name}"),
                    &format!("[aether-ssr] dropped attribute {name:?}: not a valid attribute name"),
                );
                continue;
            }
            action_attr.push_str(&format!(" {}=\"{}\"", name, crate::escape_html(v)));
        }

        for (k, v) in sorted_map_entries(node.html_passthrough())
            .into_iter()
            .chain(sorted_map_entries(node.component_props()))
        {
            let key = k.to_str().unwrap_or("");
            if key == "data-testid"
                || key == "data-test"
                || key == "testID"
                || key == "testId"
                || key == "lang"
            {
                continue;
            }
            if key.starts_with(PREFIX_AE) || key.starts_with("data-") {
                if !crate::is_safe_attr_name(key) {
                    warn_once(
                        format!("attr-name:{key}"),
                        &format!(
                            "[aether-ssr] dropped attribute {key:?}: not a valid attribute name"
                        ),
                    );
                    continue;
                }
                let val_str = literal_value_to_string(&v);
                action_attr.push_str(&format!(" {}=\"{}\"", key, crate::escape_html(&val_str)));
            } else if key == "dir" && !action_attr.contains(" dir=") {
                let val_str = literal_value_to_string(&v);
                if !val_str.is_empty() {
                    action_attr.push_str(&format!(" dir=\"{}\"", crate::escape_html(&val_str)));
                }
            } else if key == "translate" {
                let val_str = literal_value_to_string(&v);
                if !val_str.is_empty() {
                    action_attr
                        .push_str(&format!(" translate=\"{}\"", crate::escape_html(&val_str)));
                }
            }
        }
        for (k, v) in sorted_map_entries(node.html_passthrough()) {
            let key = k.to_str().unwrap_or("");
            if key == "value"
                && !action_attr.contains(" value=")
                && (node.semantic_tag() == layout_rust_proto::SemanticTag::Data
                    || node.semantic_tag() == layout_rust_proto::SemanticTag::Li
                    || kind == Kind::Input)
            {
                let val_str = literal_value_to_string(&v);
                if !val_str.is_empty() {
                    action_attr.push_str(&format!(" value=\"{}\"", crate::escape_html(&val_str)));
                }
            } else if key == "wrap"
                && !action_attr.contains(" wrap=")
                && node.semantic_tag() == layout_rust_proto::SemanticTag::Pre
            {
                let val_str = literal_value_to_string(&v);
                if !val_str.is_empty() {
                    action_attr.push_str(&format!(" wrap=\"{}\"", crate::escape_html(&val_str)));
                }
            }
        }

        // These used to be branches of the loop above. They are typed
        // fields now, so they are read directly rather than looked up by name.
        //
        // `action_attr` is the element-agnostic bucket, so only attributes that
        // can appear on ANY tag belong here. `<details open>` and the `<meter>`
        // thresholds are emitted by the `widget_attrs` branches further down,
        // which are concatenated onto the same tag - writing them here as well
        // would emit each attribute twice.
        if node.auto_focus() {
            action_attr.push_str(" autofocus");
        }
        if node.hidden() {
            action_attr.push_str(" hidden");
        }
        if node.inert() {
            action_attr.push_str(" inert");
        }
        append_list_marker_attrs(node, &mut action_attr);
        append_form_association_attrs(node, &mut action_attr);
        if node.has_spell_check() {
            action_attr.push_str(if node.spell_check() {
                " spellcheck=\"true\""
            } else {
                " spellcheck=\"false\""
            });
        }
        if let Some(capitalization) = text_capitalization_to_html(node.text_capitalization()) {
            action_attr.push_str(" autocapitalize=\"");
            action_attr.push_str(capitalization);
            action_attr.push('"');
        }

        if let Some(target) = target_context_to_html(node.target_context()) {
            action_attr.push_str(" target=\"");
            action_attr.push_str(target);
            action_attr.push('"');
        }
        if !node.link_relations().is_empty() {
            action_attr.push_str(&format!(
                " rel=\"{}\"",
                crate::escape_html(node.link_relations().to_str().unwrap_or(""))
            ));
        }
        if node.has_download_filename() {
            // Presence alone means "download it"; the filename is the author's
            // suggestion and is optional, so a bare attribute is a bare
            // attribute in the output too.
            let filename = node.download_filename().to_str().unwrap_or("");
            if filename.is_empty() {
                action_attr.push_str(" download");
            } else {
                action_attr.push_str(&format!(" download=\"{}\"", crate::escape_html(filename)));
            }
        }
        if let Some(strategy) = prefetch_strategy_to_html(node.prefetch_strategy()) {
            action_attr.push_str(&format!(" {}=\"{}\"", ATTR_PREFETCH, strategy));
        }
        if node.replaces_history_entry() {
            action_attr.push_str(&format!(" {}=\"true\"", ATTR_REPLACE));
        }

        if !node.shared_element_tag().is_empty() {
            action_attr.push_str(&format!(
                " {}=\"{}\"",
                ATTR_SHARED_TAG,
                crate::escape_html(node.shared_element_tag().to_str().unwrap_or(""))
            ));
        }

        if !node.lfh().is_empty() {
            action_attr.push_str(&format!(
                " {}=\"{}\"",
                ATTR_LFH,
                crate::escape_html(node.lfh().to_str().unwrap_or(""))
            ));
        }
        if !self.agent_stamps.is_empty() {
            self.agent_stamps.append_attrs(
                node_id,
                node.semantic_tag() == layout_rust_proto::SemanticTag::Form,
                action_attr,
            );
        }
    }

    /// The visibility binding: its comment and the binding it renders under.
    #[inline]
    fn frame_visibility(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        kind: Kind<'a>,
        node_id: &str,
        inline_styles: &mut Vec<String>,
        emit_attr_comments: bool,
    ) -> (String, Option<(String, Option<String>, bool)>) {
        // Visibility binding & conditional rendering check (visibleKey, visible)
        let mut visibility_comment = String::new();
        let mut vis_dep_keys: Vec<String> = Vec::new();
        let mut vis_binding: Option<(String, Option<String>, bool)> = None;

        for b in node.state_bindings().iter() {
            if matches!(
                aether_style_kv::effective_binding_field(b),
                Some(
                    layout_rust_proto::BindingField::DialogVisibleKey
                        | layout_rust_proto::BindingField::ConditionalRender
                )
            ) {
                let ast_view = b.ast();
                let (expr_hash, clean_key) = if crate::expr::is_proto_ast_reactive(&ast_view) {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&ast_view);
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash_key, &ast_view);
                    let raw_key = crate::expr::find_proto_input_binding_key(&ast_view)
                        .unwrap_or_else(|| expr_str.clone());
                    vis_dep_keys = crate::expr::find_all_proto_input_binding_keys(&ast_view)
                        .into_iter()
                        .map(|k| {
                            k.trim_start_matches("state.").trim_start_matches("props.").to_string()
                        })
                        .collect();
                    let clean = raw_key
                        .trim_start_matches("state.")
                        .trim_start_matches("props.")
                        .to_string();
                    (Some(hash_key), clean)
                } else {
                    let raw_key = crate::expr::proto_ast_to_expr_string(&ast_view);
                    let clean = raw_key
                        .trim_start_matches("state.")
                        .trim_start_matches("props.")
                        .to_string();
                    (None, clean)
                };

                let unprefixed =
                    clean_key.trim_start_matches("session.").trim_start_matches("storage.");
                let is_visible = self
                    .eval_expr(&ast_view)
                    .map(|s| {
                        s == "true"
                            || s == "1"
                            || (!s.is_empty()
                                && s != "false"
                                && s != "0"
                                && s != "null"
                                && s != "undefined")
                    })
                    .unwrap_or_else(|| {
                        self.state_val
                            .and_then(|ctx| ctx.get(&clean_key).or_else(|| ctx.get(unprefixed)))
                            .map(|v| {
                                v.as_bool().unwrap_or(false)
                                    || v.as_str()
                                        .map(|s| {
                                            !s.is_empty()
                                                && s != "false"
                                                && s != "0"
                                                && s != "null"
                                                && s != "undefined"
                                        })
                                        .unwrap_or(false)
                            })
                            .unwrap_or(false)
                    });

                vis_binding = Some((clean_key, expr_hash, is_visible));
                break;
            }
        }

        if vis_binding.is_none() {
            for v in [
                node.component_props().get("visible"),
                node.component_props().get("visibleKey"),
                node.html_passthrough().get("visible"),
                node.html_passthrough().get("visibleKey"),
            ]
            .into_iter()
            .flatten()
            {
                let val_str = v.string_value().to_str().unwrap_or("");
                if !val_str.is_empty() {
                    let clean_key = val_str
                        .trim_start_matches("state.")
                        .trim_start_matches("props.")
                        .to_string();
                    let unprefixed =
                        clean_key.trim_start_matches("session.").trim_start_matches("storage.");
                    let is_visible = self
                        .state_val
                        .and_then(|ctx| {
                            ctx.get(&clean_key)
                                .or_else(|| ctx.get(unprefixed))
                                .or_else(|| ctx.get(val_str))
                        })
                        .map(|val| {
                            val.as_bool().unwrap_or(false)
                                || val
                                    .as_str()
                                    .map(|s| {
                                        !s.is_empty()
                                            && s != "false"
                                            && s != "0"
                                            && s != "null"
                                            && s != "undefined"
                                    })
                                    .unwrap_or(false)
                        })
                        .unwrap_or(false);
                    vis_binding = Some((clean_key, None, is_visible));
                    break;
                }
            }
        }

        if let Some((ref clean_key, ref expr_hash, is_visible)) = vis_binding {
            let is_unscoped_template_repeater_vis = !self.in_root_html_buf
                && self.scope_context.is_none()
                && vis_dep_keys.iter().chain(std::iter::once(clean_key)).any(|k| {
                    self.repeater_vars
                        .iter()
                        .any(|rv| !rv.is_empty() && (k == rv || k.starts_with(&format!("{rv}."))))
                });
            if !is_visible
                && !is_unscoped_template_repeater_vis
                && !matches!(kind, Kind::Dialog | Kind::Drawer)
            {
                inline_styles.insert(0, "display: none".to_string());
            }
            if emit_attr_comments && !matches!(kind, Kind::Dialog | Kind::Drawer) {
                let hash_suffix =
                    if let Some(ref h) = expr_hash { format!(":{}", h) } else { "".to_string() };
                if vis_dep_keys.is_empty() {
                    vis_dep_keys.push(clean_key.clone());
                }
                for dep_key in &vis_dep_keys {
                    visibility_comment.push_str(&html_comment(&format!(
                        "{}{}:{}:visibleKey{}",
                        ATTR_ATTR_PREFIX, node_id, dep_key, hash_suffix
                    )));
                }
            }
        }
        (visibility_comment, vis_binding)
    }
}
