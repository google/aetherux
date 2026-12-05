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

//! Text inputs.

use super::super::*;

impl<'a> SinglePassVisitor<'a> {
    /// A text field or textarea.
    #[inline(never)]
    pub(in crate::html) fn emit_input(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        if !classes.iter().any(|c| c == CLASS_INPUT) {
            classes.push(Cow::Borrowed(CLASS_INPUT));
        }
        let eff_variant = self.effective_variant(node);
        if eff_variant != layout_rust_proto::ComponentVariant::Unspecified {
            let v_str = match eff_variant {
                layout_rust_proto::ComponentVariant::Primary => "primary",
                layout_rust_proto::ComponentVariant::Secondary => "secondary",
                layout_rust_proto::ComponentVariant::Outline => "outline",
                layout_rust_proto::ComponentVariant::Ghost => "ghost",
                layout_rust_proto::ComponentVariant::Destructive => "destructive",
                _ => "primary",
            };
            let v_cls = format!("{}-{}", CLASS_INPUT, v_str);
            if !classes.iter().any(|c| c == &v_cls) {
                classes.push(Cow::Owned(v_cls));
            }
        }
        let eff_size = self.effective_size(node);
        if eff_size != layout_rust_proto::ComponentSize::Unspecified {
            let s_str = match eff_size {
                layout_rust_proto::ComponentSize::Xs => "xs",
                layout_rust_proto::ComponentSize::Sm => "sm",
                layout_rust_proto::ComponentSize::Md => "md",
                layout_rust_proto::ComponentSize::Lg => "lg",
                layout_rust_proto::ComponentSize::Xl => "xl",
                _ => "md",
            };
            let s_cls = format!("{}-{}", CLASS_INPUT, s_str);
            if !classes.iter().any(|c| c == &s_cls) {
                classes.push(Cow::Owned(s_cls));
            }
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let static_ph = node.input_placeholder().to_str().unwrap_or("");
        let mut ph_bind_ast_opt: Option<ProtoExprView<'_>> = None;
        let mut state_k = node.input_state_key().to_str().unwrap_or("").to_string();
        // A computed value (`draft === '' ? template : draft`) with no
        // two-way key: shown as evaluated and re-rendered from the expression
        // through `ATTR_VALUE_DEP` comments, never bound to a key the
        // expression reads (that would show the key's raw value).
        let mut computed_value: Option<(String, String)> = None;
        for b in node.state_bindings().iter() {
            match aether_style_kv::effective_binding_field(b) {
                Some(layout_rust_proto::BindingField::Value)
                    if state_k.is_empty() && computed_value.is_none() =>
                {
                    let ast = b.ast();
                    if is_plain_control_read(&ast) {
                        if let Some(key) = crate::expr::find_proto_input_binding_key(&ast) {
                            state_k = key;
                        }
                    } else {
                        // In a list row the row re-renders the value itself
                        // (`computed_control_value_comments` is `None`).
                        let comments =
                            self.computed_control_value_comments(node_id, &ast).unwrap_or_default();
                        computed_value = Some((comments, self.eval_expr(&ast).unwrap_or_default()));
                    }
                }
                Some(layout_rust_proto::BindingField::InputPlaceholder)
                    if ph_bind_ast_opt.is_none() =>
                {
                    ph_bind_ast_opt = Some(b.ast());
                }
                _ => {}
            }
        }
        let (effective_ph, ph_read, ph_comment) = if let Some(ref ph_ast) = ph_bind_ast_opt {
            let (dyn_ph, read) = if static_ph.is_empty() {
                let (v, r) = self.eval_expr_read(ph_ast);
                (v.unwrap_or_default(), r)
            } else {
                (self.eval_expr(ph_ast).unwrap_or_default(), None)
            };
            let resolved = if !static_ph.is_empty() { static_ph.to_string() } else { dyn_ph };
            let mut comment_str = String::new();
            if crate::expr::is_proto_ast_reactive(ph_ast) {
                let expr_str = crate::expr::proto_ast_to_expr_string(ph_ast);
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, ph_ast);
                let mut dep_keys = crate::expr::find_all_proto_input_binding_keys(ph_ast);
                if crate::expr::expr_contains_locale_format(ph_ast) {
                    if !dep_keys.iter().any(|k| k == "sys.locale") {
                        dep_keys.push("sys.locale".to_string());
                    }
                    if !dep_keys.iter().any(|k| k == "sys.deviceLocale") {
                        dep_keys.push("sys.deviceLocale".to_string());
                    }
                }
                if !node_id.is_empty() || crate::expr::expr_contains_locale_format(ph_ast) {
                    for dep_key in dep_keys {
                        let clean_key =
                            dep_key.trim_start_matches("state.").trim_start_matches("props.");
                        comment_str.push_str(&html_comment(&format!(
                            "{}{}:{}:placeholder:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, hash_key
                        )));
                    }
                }
            }
            (resolved, read, comment_str)
        } else {
            (static_ph.to_string(), None, String::new())
        };
        if state_k.is_empty() && computed_value.is_none() {
            // Fall back to the key the change handler writes: the first
            // typed `SetState` / `ToggleState` command of an
            // `onChange`-family action. Keys already carry their
            // `storage.` / `session.` prefix, so they are used verbatim.
            'actions: for act in node.actions().iter() {
                let trigger = act.trigger().to_str().unwrap_or("");
                if trigger != TRIGGER_CHANGE
                    && trigger != "onChangeText"
                    && trigger != "onValueChange"
                {
                    continue;
                }
                for cmd in act.commands().iter() {
                    let k = match cmd.r#type() {
                        layout_rust_proto::CommandType::SetState => {
                            cmd.set_state_params().key().to_str().unwrap_or("").to_string()
                        }
                        layout_rust_proto::CommandType::ToggleState => {
                            cmd.toggle_state_params().key().to_str().unwrap_or("").to_string()
                        }
                        _ => continue,
                    };
                    if !k.is_empty() {
                        state_k = k;
                        break 'actions;
                    }
                }
            }
        }
        let mut bind_attr = String::new();
        if !state_k.is_empty() {
            bind_attr.push_str(&format!(" {}=\"{}\"", ATTR_BIND, crate::escape_html(&state_k)));
        }
        if node.input_sync_trigger() == layout_rust_proto::SyncTriggerType::OnCommit {
            bind_attr.push_str(&format!(" {}=\"commit\"", ATTR_SYNC_TRIGGER));
        }
        if node.input_sync_debounce_ms() > 0 {
            bind_attr.push_str(&format!(
                " {}=\"{}\"",
                ATTR_DEBOUNCE,
                node.input_sync_debounce_ms()
            ));
        }

        let mut val_str = if !node.text_value().is_empty() {
            node.text_value().to_str().unwrap_or_default().to_string()
        } else {
            String::new()
        };
        if let Some((_, evaluated)) = &computed_value {
            val_str = evaluated.clone();
        } else if let Some(ctx) = self.state_val {
            if let Some(found) = crate::expr::lookup_state_scalar_cow(ctx, &state_k) {
                val_str = found.into_owned();
            }
        }

        let mut pattern_attr = String::new();
        let mut required_attr = String::new();
        for r in node.validation_rules().iter() {
            let r_type = r.rule_type().to_str().unwrap_or("");
            if r_type == "pattern" && !r.pattern().is_empty() {
                pattern_attr = format!(
                    " pattern=\"{}\"",
                    crate::escape_html(r.pattern().to_str().unwrap_or(""))
                );
            } else if r_type == "required" {
                required_attr = " required".to_string();
            }
        }
        // Everything here used to be fished out of `custom_properties`
        // by name. It is all typed now, so the map is consulted only
        // for the two attributes that still have no proto field.
        let mut input_extra_attrs = String::new();
        if node.has_min_value() {
            input_extra_attrs.push_str(&format!(
                " min=\"{}\"",
                crate::escape_html(&value_bound_to_string(&node.min_value()))
            ));
        }
        if node.has_max_value() {
            input_extra_attrs.push_str(&format!(
                " max=\"{}\"",
                crate::escape_html(&value_bound_to_string(&node.max_value()))
            ));
        }
        if node.has_value_step() {
            let step = node.value_step();
            if step == 0.0 {
                input_extra_attrs.push_str(" step=\"any\"");
            } else {
                input_extra_attrs.push_str(&format!(" step=\"{}\"", step));
            }
        }
        if node.min_length() > 0 {
            input_extra_attrs.push_str(&format!(" minlength=\"{}\"", node.min_length()));
        }
        if node.max_length() > 0 {
            input_extra_attrs.push_str(&format!(" maxlength=\"{}\"", node.max_length()));
        }
        if node.visible_line_count() > 0 {
            input_extra_attrs.push_str(&format!(" rows=\"{}\"", node.visible_line_count()));
        }
        if node.visible_column_count() > 0 {
            input_extra_attrs.push_str(&format!(" cols=\"{}\"", node.visible_column_count()));
        }
        if node.accepted_media_types().len() > 0 {
            // Re-joined here rather than stored pre-joined, because
            // every other client wants the tokens, not the list.
            input_extra_attrs.push_str(" accept=\"");
            for (i, media_type) in node.accepted_media_types().iter().enumerate() {
                if i > 0 {
                    input_extra_attrs.push(',');
                }
                input_extra_attrs.push_str(&crate::escape_html(media_type.to_str().unwrap_or("")));
            }
            input_extra_attrs.push('"');
        }
        if node.allows_multiple_selection() {
            input_extra_attrs.push_str(" multiple");
        }
        if node.read_only() {
            input_extra_attrs.push_str(" readonly");
        }
        if node.disabled() {
            input_extra_attrs.push_str(" disabled");
        }
        if node.auto_focus() {
            input_extra_attrs.push_str(" autofocus");
        }
        if !node.autofill_hint().is_empty() {
            input_extra_attrs.push_str(&format!(
                " autocomplete=\"{}\"",
                crate::escape_html(node.autofill_hint().to_str().unwrap_or(""))
            ));
        }
        // `name`, `form`, and `list` (`datalist_id`) are emitted from their
        // typed fields in the shared attribute block, which lands on this same tag.
        if let Some(v) = node.html_passthrough().get("list") {
            let s = literal_value_to_string(&v);
            if !s.is_empty() && !action_attr.contains(" list=") {
                input_extra_attrs.push_str(&format!(" list=\"{}\"", crate::escape_html(&s)));
            }
        }

        // The typed field wins. The map is still consulted as a fallback
        // because `type` values with no `InputType` member - "checkbox",
        // "radio", "submit" and friends - have nowhere else to live.
        let explicit_type =
            input_type_to_html(node.input_type()).map(|t| t.to_string()).or_else(|| {
                node.html_passthrough()
                    .get("type")
                    .or_else(|| node.component_props().get("type"))
                    .map(|v| literal_value_to_string(&v))
            });
        let is_textarea = node.input_multiline();

        if !ph_comment.is_empty() {
            self.html_buf.push_str(&ph_comment);
        }
        if let Some((comments, _)) = &computed_value {
            self.html_buf.push_str(comments);
        }

        if is_textarea {
            if node.has_soft_wrap() && !node.soft_wrap() {
                input_extra_attrs.push_str(" wrap=\"off\"");
            }
            self.html_buf.push_str("<textarea");
            self.html_buf.push_str(&id_attr);
            self.html_buf.push_str(&class_attr);
            self.html_buf.push_str(&required_attr);
            self.html_buf.push_str(&input_extra_attrs);
            self.html_buf.push_str(" placeholder=\"");
            self.html_buf.push_str(&self.slot_value(ph_read, &effective_ph, SlotEscape::Html));
            self.html_buf.push('"');
            self.html_buf.push_str(&style_attr);
            self.html_buf.push_str(&bind_attr);
            self.html_buf.push_str(&action_attr);
            self.html_buf.push('>');
            let slot_start = self.html_buf.len();
            self.html_buf.push_str(&crate::escape_html(&val_str));
            let slot_end = self.html_buf.len();
            if self.in_root_html_buf && self.scope_context.is_none() && !state_k.is_empty() {
                self.state_slots.push(crate::web::HtmlSlot {
                    start: slot_start,
                    end: slot_end,
                    state_key: state_k,
                    kind: crate::web::HtmlSlotKind::TextareaBody,
                });
            }
            self.html_buf.push_str("</textarea>");
        } else {
            let type_str = explicit_type.unwrap_or_else(|| "text".to_string());
            let type_attr = format!(" type=\"{}\"", crate::escape_html(&type_str));
            let val_attr = if !val_str.is_empty() {
                format!(" value=\"{}\"", crate::escape_html(&val_str))
            } else {
                "".to_string()
            };
            self.html_buf.push_str("<input");
            self.html_buf.push_str(&type_attr);
            self.html_buf.push_str(&id_attr);
            self.html_buf.push_str(&class_attr);
            self.html_buf.push_str(&pattern_attr);
            self.html_buf.push_str(&required_attr);
            self.html_buf.push_str(&input_extra_attrs);
            self.html_buf.push_str(" placeholder=\"");
            self.html_buf.push_str(&self.slot_value(ph_read, &effective_ph, SlotEscape::Html));
            self.html_buf.push('"');
            let slot_start = self.html_buf.len();
            self.html_buf.push_str(&val_attr);
            let slot_end = self.html_buf.len();
            if self.in_root_html_buf && self.scope_context.is_none() && !state_k.is_empty() {
                self.state_slots.push(crate::web::HtmlSlot {
                    start: slot_start,
                    end: slot_end,
                    state_key: state_k,
                    kind: crate::web::HtmlSlotKind::InputValueAttr,
                });
            }
            self.html_buf.push_str(&style_attr);
            self.html_buf.push_str(&bind_attr);
            self.html_buf.push_str(&action_attr);
            self.html_buf.push_str(" />");
        }
    }
}
