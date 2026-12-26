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

//! The visitor's shared helpers: the expression manifest, buffer and scope switching,
//! row-template recording, expression evaluation and slots, run bindings, semantic
//! flags, web style resolution and styled-run attributes.

use super::*;

impl<'a> SinglePassVisitor<'a> {
    /// Records the JavaScript body of the expression or handler with id
    /// `key` (`e_<hash>`), through which every manifest entry of a page goes.
    ///
    /// The id is a 32-bit FNV-1a of the expression's canonical text
    /// (`compute_expression_hash`), so two different bodies can arrive under
    /// one id: a hash collision, or two expressions whose canonical texts
    /// coincide (`state.x` and `x` both print as `x`). The map used to take
    /// the second silently, and every slot keyed by the id then evaluated
    /// the wrong closure with nothing reported. The second still wins -- the
    /// page is renderable and the choice is deterministic -- but the
    /// collision is reported once per route and id, with both bodies.
    pub(in crate::html) fn add_manifest_entry(&mut self, key: String, body: String) {
        if let Some(existing) = self.manifest_entries.get(&key) {
            if *existing == body {
                return;
            }
            // Bounded: a handler body can be a whole script.
            let head = |s: &str| -> String {
                let cut: String = s.chars().take(160).collect();
                if cut.len() < s.len() {
                    format!("{cut}...")
                } else {
                    cut
                }
            };
            warn_once(
                format!("manifest-collision:{}:{key}", self.current_route),
                &format!(
                    "[Aether SSR] {}: expression id {key} is shared by two different expressions; the later one wins. First: {} Second: {}",
                    self.current_route,
                    crate::js::quote(&head(existing)),
                    crate::js::quote(&head(&body))
                ),
            );
        }
        self.manifest_entries.insert(key, body);
    }

    #[inline(always)]
    /// A form control's bound value when it is computed (`draft || saved`)
    /// rather than a read of one state key (`draft`, `!enabled`): one
    /// `ATTR_VALUE_DEP` comment per key the expression reads, each naming its
    /// manifest closure. `None` for a plain read, a constant, or a list row
    /// (rows bind their own). A computed value has no key that user input
    /// could be written back to, so the control gets no two-way `ATTR_BIND`:
    /// the author's change handler writes state, and the runtime re-renders
    /// the control from the expression when any input changes. Two-way
    /// binding it to the expression's first key showed that key's raw value
    /// instead (an empty draft selected nothing).
    pub(in crate::html) fn computed_control_value_comments(
        &mut self,
        node_id: &str,
        ast: &ProtoExprView<'_>,
    ) -> Option<String> {
        if self.in_repeater_item || is_plain_control_read(ast) {
            return None;
        }
        let keys = crate::expr::find_all_proto_input_binding_keys(ast);
        if keys.is_empty() {
            return None;
        }
        let expr_str = crate::expr::proto_ast_to_expr_string(ast);
        let hash = crate::expr::compute_expression_hash(&expr_str);
        self.ensure_manifest_entry(&hash, ast);
        let mut out = String::new();
        let mut seen = std::collections::BTreeSet::new();
        for key in keys {
            let clean_key =
                key.trim_start_matches("state.").trim_start_matches("props.").to_string();
            if seen.insert(clean_key.clone()) {
                out.push_str(&html_comment(&format!(
                    "{}:{}:{}:{}",
                    ATTR_VALUE_DEP, node_id, hash, clean_key
                )));
            }
        }
        Some(out)
    }

    pub(in crate::html) fn ensure_manifest_entry(
        &mut self,
        hash_key: &str,
        ast_view: &ProtoExprView<'_>,
    ) {
        if hash_key.is_empty() || self.manifest_entries.contains_key(hash_key) {
            return;
        }
        // Inside a list row this reads the row item from the row's props
        // (`crate::expr::enter_row_scope`).
        let body = crate::expr::proto_ast_to_js_body(ast_view);
        if !body.is_empty() {
            self.manifest_entries.insert(hash_key.to_string(), body);
            self.add_key_equality_hint(hash_key, ast_view);
        }
    }

    /// Records, next to manifest entry `hash_key`, the key-equality hint for
    /// its expression (see [`crate::expr::proto_key_equality_pairs`]) as the
    /// data entry `KEY_EQ_HINT_PREFIX + hash_key`. Only pairs whose row side is
    /// rooted at a list item variable are kept: the runtime uses the hint for
    /// list-row bindings alone, so a page pays for none elsewhere.
    pub(in crate::html) fn add_key_equality_hint(
        &mut self,
        hash_key: &str,
        ast_view: &ProtoExprView<'_>,
    ) {
        let pairs: Vec<[String; 2]> = crate::expr::proto_key_equality_pairs(ast_view)
            .into_iter()
            .filter(|[p, _]| self.repeater_vars.contains(p.split('.').next().unwrap_or(p.as_str())))
            .collect();
        if pairs.is_empty() {
            return;
        }
        if let Ok(hint) = serde_json::to_string(&pairs) {
            self.manifest_entries.insert(format!("{KEY_EQ_HINT_PREFIX}{hash_key}"), hint);
        }
    }

    #[inline(always)]
    pub fn with_buffer<F>(&mut self, new_buf: &mut String, f: F)
    where
        F: FnOnce(&mut Self),
    {
        let prev_in_root = self.in_root_html_buf;
        self.in_root_html_buf = false;
        std::mem::swap(self.html_buf, new_buf);
        f(self);
        std::mem::swap(self.html_buf, new_buf);
        self.in_root_html_buf = prev_in_root;
    }

    #[inline(always)]
    pub fn with_scope<F>(
        &mut self,
        new_html_buf: &mut String,
        scope: Option<crate::expr::ScopeContext<'a>>,
        f: F,
    ) where
        F: FnOnce(&mut Self),
    {
        let prev_in_root = self.in_root_html_buf;
        self.in_root_html_buf = false;
        std::mem::swap(self.html_buf, new_html_buf);
        let prev_scope = self.scope_context;
        self.scope_context = scope;
        f(self);
        self.scope_context = prev_scope;
        std::mem::swap(self.html_buf, new_html_buf);
        self.in_root_html_buf = prev_in_root;
    }

    /// Appends one rendered repeater row, its root tagged with `ae-item` (see
    /// [`push_item_attr`]).
    pub(in crate::html) fn push_repeater_row(
        &mut self,
        item_html: &str,
        index: usize,
        prev_item: &mut Option<usize>,
    ) {
        if let Some(pos) = open_tag_end(item_html) {
            self.html_buf.push_str(&item_html[..pos]);
            push_item_attr(self.html_buf, index, prev_item, self.in_repeater_item);
            self.html_buf.push_str(&item_html[pos..]);
        } else {
            self.html_buf.push_str(item_html);
        }
    }

    /// Renders `child` for `scope` while recording its reads, as a sentinel
    /// render and a probe render (see `RowTemplate`). `None` when the row is
    /// not replayable; the caller then renders it, and the list's remaining
    /// rows, normally. Side effects the recording renders appended (deferred
    /// fragments, page CSS) are rolled back in that case.
    pub(in crate::html) fn record_row_template(
        &mut self,
        child: &layout_rust_proto::UINodeView<'a>,
        scope: crate::expr::ScopeContext<'a>,
    ) -> Option<RowTemplate> {
        let fragments_len = self.deferred_fragments.len();
        let css_len = self.page_css_builder.len();
        let record = |vis: &mut Self, fill: RowSlotFill| -> (String, RowRecorder) {
            *vis.row_recorder.borrow_mut() = Some(RowRecorder::new(fill));
            let mut html = String::with_capacity(512);
            vis.with_scope(&mut html, Some(scope), |v| v.visit_node_inplace(child));
            let rec = vis.row_recorder.borrow_mut().take().expect("recorder set above");
            (html, rec)
        };
        let (sentinel_html, sentinel) = record(self, RowSlotFill::Sentinel);
        // A row that appends to page-level buffers would have those appends
        // repeated (or missing) per replay; render such lists normally.
        let appended = self.deferred_fragments.len() != fragments_len
            || self.page_css_builder.len() != css_len;
        let template = if sentinel.untemplatable || appended {
            None
        } else {
            let (probe_html, probe) = record(self, RowSlotFill::Probe);
            row_template_parts(&sentinel_html, &sentinel.reads).and_then(|parts| {
                let template = RowTemplate::new(sentinel.reads, parts);
                let probe_values: Vec<String> = template
                    .reads
                    .iter()
                    .map(|r| r.slot().map_or_else(String::new, |e| e.probe().to_string()))
                    .collect();
                let mut replayed = String::with_capacity(probe_html.len());
                template.render(&probe_values, None, &mut replayed);
                let faithful = !probe.untemplatable
                    && probe.reads.len() == template.reads.len()
                    && replayed == probe_html
                    && !probe_html.contains(ROW_SLOT_OPEN);
                faithful.then_some(template).map(|mut t| {
                    t.dedupe_reads();
                    t
                })
            })
        };
        if template.is_none() {
            self.deferred_fragments.truncate(fragments_len);
            self.page_css_builder.truncate(css_len);
        }
        template
    }

    #[inline(always)]
    pub(in crate::html) fn eval_expr(&self, expr: &ProtoExprView<'_>) -> Option<String> {
        let value = crate::expr::evaluate_proto_expr_value_with_scope(
            expr,
            self.state_val,
            self.scope_context.as_ref(),
        );
        if let Some(rec) = self.row_recorder.borrow_mut().as_mut() {
            rec.reads.push(RowRead::Eval {
                expr: expr.to_owned(),
                value: value.clone(),
                slot: None,
            });
        }
        value
    }

    /// [`Self::eval_expr`], plus the index of the read it recorded while a
    /// row template is being recorded, for [`Self::slot_value`].
    pub(in crate::html) fn eval_expr_read(
        &self,
        expr: &ProtoExprView<'_>,
    ) -> (Option<String>, Option<usize>) {
        let value = self.eval_expr(expr);
        let read = self.row_recorder.borrow().as_ref().map(|rec| rec.reads.len() - 1);
        (value, read)
    }

    /// `node`'s compiled `variant`, or the first frame's evaluated `"variant"` state binding
    /// when the static field is `Unspecified`.
    pub(in crate::html) fn effective_variant(
        &self,
        node: &layout_rust_proto::UINodeView<'_>,
    ) -> layout_rust_proto::ComponentVariant {
        if node.variant() != layout_rust_proto::ComponentVariant::Unspecified {
            return node.variant();
        }
        for b in node.state_bindings().iter() {
            if aether_style_kv::effective_binding_field(b)
                == Some(layout_rust_proto::BindingField::Variant)
            {
                if let Some(eval_v) = self.eval_expr(&b.ast()) {
                    return match eval_v.trim().to_ascii_lowercase().as_str() {
                        "primary" => layout_rust_proto::ComponentVariant::Primary,
                        "secondary" => layout_rust_proto::ComponentVariant::Secondary,
                        "outline" => layout_rust_proto::ComponentVariant::Outline,
                        "ghost" => layout_rust_proto::ComponentVariant::Ghost,
                        "destructive" | "danger" => {
                            layout_rust_proto::ComponentVariant::Destructive
                        }
                        _ => layout_rust_proto::ComponentVariant::Unspecified,
                    };
                }
                break;
            }
        }
        layout_rust_proto::ComponentVariant::Unspecified
    }

    /// `node`'s compiled `size`, or the first frame's evaluated `"size"` state binding
    /// when the static field is `Unspecified`.
    pub(in crate::html) fn effective_size(
        &self,
        node: &layout_rust_proto::UINodeView<'_>,
    ) -> layout_rust_proto::ComponentSize {
        if node.size() != layout_rust_proto::ComponentSize::Unspecified {
            return node.size();
        }
        for b in node.state_bindings().iter() {
            if aether_style_kv::effective_binding_field(b)
                == Some(layout_rust_proto::BindingField::Size)
            {
                if let Some(eval_s) = self.eval_expr(&b.ast()) {
                    return match eval_s.trim().to_ascii_lowercase().as_str() {
                        "xs" => layout_rust_proto::ComponentSize::Xs,
                        "sm" => layout_rust_proto::ComponentSize::Sm,
                        "md" => layout_rust_proto::ComponentSize::Md,
                        "lg" => layout_rust_proto::ComponentSize::Lg,
                        "xl" => layout_rust_proto::ComponentSize::Xl,
                        _ => layout_rust_proto::ComponentSize::Unspecified,
                    };
                }
                break;
            }
        }
        layout_rust_proto::ComponentSize::Unspecified
    }

    /// `node`'s `run:<binding_id>:<field>` bindings, evaluated for the first frame, with the
    /// manifest entries the runtime re-evaluates the reactive ones from.
    pub(in crate::html) fn collect_run_bindings(
        &mut self,
        node: &layout_rust_proto::UINodeView<'_>,
    ) -> Vec<RunBinding> {
        let mut out = Vec::new();
        for b in node.state_bindings().iter() {
            let key = b.key().to_str().unwrap_or("");
            let Some((id, field)) = key
                .strip_prefix(aether_common::constants::RUN_BINDING_PREFIX)
                .and_then(|rest| rest.rsplit_once(':'))
            else {
                continue;
            };
            // The id and field go into `ae-attr` comments, which split on ':'.
            if id.is_empty()
                || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                || !field.chars().all(|c| c.is_ascii_alphanumeric())
            {
                continue;
            }
            let ast = b.ast();
            let value =
                self.eval_expr(&ast).filter(|v| !aether_style_kv::is_unset_override_value(v));
            let reactive = crate::expr::is_proto_ast_reactive(&ast).then(|| {
                let expr_str = crate::expr::proto_ast_to_expr_string(&ast);
                let hash = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash, &ast);
                let mut keys = crate::expr::find_all_proto_input_binding_keys(&ast);
                if keys.is_empty() {
                    keys.push("sys.theme".to_string());
                }
                (hash, keys)
            });
            out.push(RunBinding { id: id.to_string(), field: field.to_string(), value, reactive });
        }
        out
    }

    /// The `ae-attr` comments that re-apply `bindings` to the element after them (spec
    /// `run.<binding_id>.<field>`). None inside a list item, which binds its own slots.
    pub(in crate::html) fn run_binding_comments(
        &self,
        node_id: &str,
        bindings: &[RunBinding],
    ) -> String {
        let mut out = String::new();
        if self.in_repeater_item {
            return out;
        }
        for b in bindings {
            let Some((hash, keys)) = &b.reactive else {
                continue;
            };
            for key in keys {
                let clean_key = key.trim_start_matches("state.").trim_start_matches("props.");
                out.push_str(&html_comment(&format!(
                    "{}{}:{}:{}{}.{}:{}",
                    ATTR_ATTR_PREFIX, node_id, clean_key, SPEC_RUN_PREFIX, b.id, b.field, hash
                )));
            }
        }
        out
    }

    /// `value` written the way `escape` says. While a row template is being
    /// recorded and `value` (non-empty) came from `read`, the read becomes a
    /// slot and this returns its sentinel or probe instead. Only call this
    /// where `value` is written nowhere else and nothing but its emptiness
    /// decides what else the site emits.
    pub(in crate::html) fn slot_value(
        &self,
        read: Option<usize>,
        value: &str,
        escape: SlotEscape,
    ) -> String {
        if let (Some(index), false) = (read, value.is_empty()) {
            if let Some(rec) = self.row_recorder.borrow_mut().as_mut() {
                if let Some(RowRead::Eval { slot, .. }) = rec.reads.get_mut(index) {
                    *slot = Some(escape);
                    return match rec.fill {
                        RowSlotFill::Sentinel => format!("{ROW_SLOT_OPEN}{index}{ROW_SLOT_CLOSE}"),
                        RowSlotFill::Probe => escape.apply(escape.probe()),
                    };
                }
            }
        }
        escape.apply(value)
    }

    /// ` name="value"` through [`Self::slot_value`]; for `SlotEscape::Url`
    /// and `SlotEscape::ImageUrl`, the same bytes as `url_attr` and
    /// `image_url_attr`.
    pub(in crate::html) fn slot_attr(
        &self,
        name: &str,
        read: Option<usize>,
        value: &str,
        escape: SlotEscape,
    ) -> String {
        // A literal URL (no state read) goes under the app's base path inside a
        // static build's `url_base` scope, as `url_attr` does. A state-bound
        // one is left to the runtime, which resolves it at navigation time.
        let value = match (read, escape) {
            (None, SlotEscape::Url) if matches!(name, "href" | "xlink:href") => {
                crate::url_base::page_link(value)
            }
            (None, SlotEscape::Url) if matches!(name, "src" | "poster" | "data") => {
                crate::url_base::asset_url(value)
            }
            (None, SlotEscape::ImageUrl) => crate::url_base::asset_url(value),
            _ => std::borrow::Cow::Borrowed(value),
        };
        format!(" {name}=\"{}\"", self.slot_value(read, &value, escape))
    }

    /// Marks the row being recorded (if any) as one a template cannot replay.
    pub(in crate::html) fn mark_row_untemplatable(&self) {
        if let Some(rec) = self.row_recorder.borrow_mut().as_mut() {
            rec.untemplatable = true;
        }
    }

    /// The semantic flags `node` renders with: the compiled ones, with each flag a state
    /// binding drives evaluated against the initial state.
    pub(in crate::html) fn initial_semantic_flags(
        &self,
        node: &layout_rust_proto::UINodeView<'_>,
        compiled: aether_styles::SemanticFlags,
    ) -> aether_styles::SemanticFlags {
        let mut flags = compiled;
        for b in node.state_bindings().iter() {
            let set: fn(&mut aether_styles::SemanticFlags, bool) =
                match aether_style_kv::effective_binding_field(b) {
                    Some(
                        layout_rust_proto::BindingField::Disabled
                        | layout_rust_proto::BindingField::A11YDisabled,
                    ) => |f, v| f.disabled = v,
                    Some(
                        layout_rust_proto::BindingField::Checked
                        | layout_rust_proto::BindingField::A11YChecked,
                    ) => |f, v| f.checked = v,
                    Some(
                        layout_rust_proto::BindingField::IsSelected
                        | layout_rust_proto::BindingField::A11YSelected,
                    ) => |f, v| f.selected = v,
                    Some(layout_rust_proto::BindingField::A11YInvalid) => |f, v| f.invalid = v,
                    _ => continue,
                };
            if let Some(v) = self.eval_expr(&b.ast()) {
                set(&mut flags, !matches!(v.trim(), "" | "false" | "0" | "null" | "undefined"));
            }
        }
        flags
    }

    /// Resolves `node`'s app styles with the style linker (the cascade the mobile
    /// `StyleTable` is built from) and turns them into atomic classes, the `@media` rules that
    /// match it into `@media` atomic rules. A node whose class list or semantic flags change at
    /// runtime gets every case's classes, keyed like the mobile `StyleSwitch`, for the runtime
    /// to swap (`ae-sw`); media queries are not cases on web, the browser applies them.
    pub(in crate::html) fn resolve_web_style(
        &mut self,
        node: &layout_rust_proto::UINodeView<'_>,
        node_decls: Vec<crate::atomic::Decl>,
    ) -> WebNodeStyle {
        let registry: &'a FrozenAtomicRegistry = self.frozen_registry;
        let web = registry.web_styles();
        let mut intent = aether_styles::StyleIntent::from_ui_node(*node);
        if !node.applied_style_overrides().is_empty() && node.has_layout_style() {
            let mut inline = layout_rust_proto::LayoutStyle::new();
            aether_style_kv::overlay_style_fields(
                &mut inline,
                node.layout_style(),
                node.applied_style_overrides().iter(),
            );
            intent.inline = Some(inline);
        }
        let ctx = crate::atomic::ProjectCtx {
            horizontal_default: crate::is_horizontal_direction(node),
            has_children: !node.children().is_empty(),
            table_layout: is_table_part_tag(node.semantic_tag()),
        };
        let origin = crate::atomic::EmitOrigin::from_intent(&intent, &ctx, node_decls);
        let mut kept_statics: Vec<String> = intent
            .static_classes
            .iter()
            // The compiler's `_c_` pair classes are for the mobile style
            // table's O(1) compound lookup; no web style sheet names one.
            .filter(|c| {
                !web.is_droppable(c) && !crate::css::is_compound_class(c, &intent.static_classes)
            })
            .cloned()
            .collect();
        // The `class=NAME` bindings on in the first frame.
        let mut bound_on: Vec<String> = Vec::new();
        for b in node.state_bindings().iter() {
            let key = b.key().to_str().unwrap_or_default();
            let Some(name) = key.strip_prefix(aether_styles::CLASS_BINDING_PREFIX) else {
                continue;
            };
            let name = name.strip_prefix('.').unwrap_or(name);
            // The linker's style-input classes stand for enumerated override values, which web
            // renders inline.
            if name.is_empty()
                || aether_styles::is_style_input_class(name)
                || bound_on.iter().any(|n| n == name)
            {
                continue;
            }
            if self.eval_expr(&b.ast()).is_some_and(|v| is_truthy_value(&v)) {
                bound_on.push(name.to_string());
                if !web.is_droppable(name) && !kept_statics.iter().any(|k| k == name) {
                    kept_statics.push(name.to_string());
                }
            }
        }
        let mut findings = Vec::new();
        let Some(cases) = aether_styles::switch_cases(
            *node,
            &intent,
            &web.index,
            &self.class_toggles,
            &mut findings,
        ) else {
            let (atomic, resolved) = self.atomic.emit_intent(&intent, &web.index, &ctx, &origin);
            return WebNodeStyle { atomic, kept_statics, base: resolved.base, switch_attr: None };
        };

        // The case the first frame shows: the static classes, the class expression's initial
        // value and the flags' initial values.
        let mut dynamic: Vec<String> = Vec::new();
        if node.has_class_expr() {
            if let Some(v) = self.eval_expr(&node.class_expr()) {
                for name in v.split_whitespace() {
                    let name = name.strip_prefix('.').unwrap_or(name);
                    if !name.is_empty() && !dynamic.iter().any(|d| d == name) {
                        dynamic.push(name.to_string());
                    }
                }
            }
        }
        let flags = self.initial_semantic_flags(node, intent.flags);
        let case_keys: Vec<&str> = cases.iter().map(|(k, _)| k.as_str()).collect();
        let initial_key = aether_styles::style_switch_key(
            aether_styles::known_switch_classes(
                intent
                    .static_classes
                    .iter()
                    .chain(dynamic.iter())
                    .chain(bound_on.iter())
                    .map(String::as_str),
                &case_keys,
            ),
            flags,
        );
        let mut by_key = serde_json::Map::new();
        let mut initial: Option<(Vec<String>, layout_rust_proto::LayoutStyle)> = None;
        for (key, case_intent) in &cases {
            let (atomic, resolved) =
                self.atomic.emit_intent(case_intent, &web.index, &ctx, &origin);
            by_key.insert(key.clone(), serde_json::Value::String(atomic.join(" ")));
            if *key == initial_key {
                initial = Some((atomic, resolved.base));
            }
        }
        let (atomic, base, key) = match initial {
            Some((atomic, base)) => (atomic, base, initial_key),
            // A class list no case matches (the expression could not be bounded): the
            // static classes with the initial flags, like mobile.
            None => {
                let mut fallback = intent.clone();
                fallback.has_dynamic_classes = false;
                fallback.flags = flags;
                let (atomic, resolved) =
                    self.atomic.emit_intent(&fallback, &web.index, &ctx, &origin);
                let key = aether_styles::style_switch_key(
                    intent.static_classes.iter().map(String::as_str),
                    flags,
                );
                (atomic, resolved.base, key)
            }
        };
        // Every case paints the same: nothing for the runtime to swap.
        let joined = atomic.join(" ");
        if by_key.values().all(|v| v.as_str() == Some(joined.as_str())) {
            return WebNodeStyle { atomic, kept_statics, base, switch_attr: None };
        }
        let switch = serde_json::json!({
            "s": intent.static_classes.join(" "),
            "d": dynamic.join(" "),
            "t": bound_on.join(" "),
            "k": key,
            "c": by_key,
        });
        WebNodeStyle { atomic, kept_statics, base, switch_attr: Some(switch.to_string()) }
    }

    /// Each run's action attributes, as HTML (see [`Self::styled_run_action_pairs`]).
    pub(in crate::html) fn styled_run_action_attrs(
        &mut self,
        runs: ::protobuf::RepeatedView<'_, layout_rust_proto::StyledRun>,
    ) -> Vec<String> {
        runs.iter()
            .map(|run| {
                self.styled_run_action_pairs(run)
                    .into_iter()
                    .map(|(k, v)| format!(" {k}=\"{}\"", crate::escape_html(&v)))
                    .collect()
            })
            .collect()
    }

    /// A run's action attributes: `ae-click` for a tap and `ae-press` for a long press (plus
    /// debounce / throttle and the untrusted-route sandbox flags), registering the handlers in
    /// the manifest the way a node's actions are. A run with a tap action that is not a link
    /// also gets `role="button"` and `tabindex="0"`, so it is reachable and announced as a
    /// control (the runtime activates it on Enter and Space).
    pub(in crate::html) fn styled_run_action_pairs(
        &mut self,
        run: layout_rust_proto::StyledRunView<'_>,
    ) -> Vec<(&'static str, String)> {
        let mut pairs: Vec<(&'static str, String)> = Vec::new();
        let mut tappable = false;
        let mut prevent: Vec<String> = Vec::new();
        let mut stop: Vec<String> = Vec::new();
        // One action per gesture, in the native trigger order (STATE_SEMANTICS.md §9): a tap
        // runs the first of onTap / onPress / onClick, a long press onLongPress / onContextMenu.
        let rank = |trigger: &str| -> Option<(&'static str, usize)> {
            match trigger {
                TRIGGER_TAP => Some((ATTR_CLICK, 0)),
                TRIGGER_PRESS => Some((ATTR_CLICK, 1)),
                TRIGGER_CLICK => Some((ATTR_CLICK, 2)),
                "action" => Some((ATTR_CLICK, 3)),
                TRIGGER_LONG_PRESS => Some((ATTR_PRESS, 0)),
                "onContextMenu" => Some((ATTR_PRESS, 1)),
                "gestureOnLongPress" => Some((ATTR_PRESS, 2)),
                _ => None,
            }
        };
        let mut chosen: [Option<(usize, layout_rust_proto::ActionView<'_>)>; 2] = [None, None];
        for act in run.actions().iter() {
            let Some((attr, r)) = rank(act.trigger().to_str().unwrap_or("")) else { continue };
            let slot = &mut chosen[usize::from(attr == ATTR_PRESS)];
            if slot.as_ref().map_or(true, |(best, _)| r < *best) {
                *slot = Some((r, act));
            }
        }
        for (slot, attr) in chosen.into_iter().zip([ATTR_CLICK, ATTR_PRESS]) {
            let Some((_, act)) = slot else { continue };
            if act.commands().iter().any(|c| command_uses_web_grpc(&c)) {
                self.required_plugins.insert("grpc".to_string());
            }
            if act.commands().iter().any(|c| command_uses_notifications(&c)) {
                self.required_plugins.insert("notifications".to_string());
            }
            if act.commands().iter().any(|c| command_uses_device(&c)) {
                self.required_plugins.insert("device".to_string());
            }
            let Some(m) = manifest_action(&act, self.is_trusted) else {
                continue;
            };
            if attr == ATTR_PRESS {
                self.required_plugins.insert("gestures".to_string());
            } else {
                tappable = true;
            }
            if m.source == crate::expr::ActionSource::Script && !self.is_trusted {
                if script_calls_event_method(&m.body, "preventDefault") {
                    prevent.push(m.id.clone());
                }
                if script_calls_event_method(&m.body, "stopPropagation") {
                    stop.push(m.id.clone());
                }
            }
            pairs.push((attr, m.id.clone()));
            if act.debounce_ms() > 0 {
                pairs.push((ATTR_DEBOUNCE, act.debounce_ms().to_string()));
            }
            if act.throttle_ms() > 0 {
                pairs.push((ATTR_THROTTLE, act.throttle_ms().to_string()));
            }
            if self.scope_context.is_none() {
                self.add_manifest_entry(m.id, m.body);
            }
        }
        if !prevent.is_empty() {
            pairs.push((ATTR_PREVENT, prevent.join(" ")));
        }
        if !stop.is_empty() {
            pairs.push((ATTR_STOP, stop.join(" ")));
        }
        if tappable && run.link_url().is_empty() {
            pairs.push(("role", "button".to_string()));
            pairs.push(("tabindex", "0".to_string()));
        }
        pairs
    }

    /// The classes of a styled run: atomic classes for its resolved style plus the authored
    /// classes web-only CSS still selects on.
    pub(in crate::html) fn styled_run_classes(
        &mut self,
        node: &layout_rust_proto::UINodeView<'_>,
        runs: ::protobuf::RepeatedView<'_, layout_rust_proto::StyledRun>,
    ) -> Vec<Vec<String>> {
        let registry: &'a FrozenAtomicRegistry = self.frozen_registry;
        let web = registry.web_styles();
        let mut out = Vec::with_capacity(runs.len());
        for run in runs.iter() {
            let statics: Vec<String> = run
                .class_selectors()
                .iter()
                .filter_map(|c| {
                    let c = c.to_str().unwrap_or_default();
                    let c = c.strip_prefix('.').unwrap_or(c);
                    (!c.is_empty()).then(|| c.to_string())
                })
                .collect();
            if statics.is_empty() {
                out.push(Vec::new());
                continue;
            }
            let intent = aether_styles::StyleIntent {
                node_id: node.id().to_str().unwrap_or_default().to_string(),
                node_type: layout_rust_proto::NodeType::Text,
                semantic_tag: run.semantic_tag(),
                progress_style: layout_rust_proto::ProgressStyle::Linear,
                static_classes: statics.clone(),
                has_dynamic_classes: false,
                flags: aether_styles::SemanticFlags::default(),
                inline: None,
                inline_hover: None,
                inline_pressed: None,
                animation: None,
                active_media: Default::default(),
            };
            let resolved =
                aether_styles::resolve(&intent, &web.index, &aether_styles::LinkOptions::CSS);
            let mut classes: Vec<String> = statics
                .iter()
                .filter(|c| !web.is_droppable(c) && !crate::css::is_compound_class(c, &statics))
                .cloned()
                .collect();
            classes.extend(self.atomic.emit(&resolved, &crate::atomic::ProjectCtx::default()));
            out.push(classes);
        }
        out
    }
}
