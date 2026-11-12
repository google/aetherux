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

//! Text nodes.

use super::super::*;

impl<'a> SinglePassVisitor<'a> {
    /// A text node: static, bound, styled runs, rich text.
    #[inline(never)]
    pub(in crate::html) fn emit_text(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame {
            mut classes,
            inline_styles,
            action_attr,
            nav_target,
            nav_attr,
            id_attr,
            ..
        } = frame;
        // Text styles are in the node's atomic classes.
        let text_styles: Vec<String> = Vec::new();

        // The element is the node's semantic tag, else its heading level, else a link
        // when it navigates; an author's class is only a class.
        let tag = if let Some(stag) = semantic_tag_to_html(node.semantic_tag()) {
            stag
        } else {
            match node.a11y_heading_level() {
                1 => "h1",
                2 => "h2",
                3 => "h3",
                4 => "h4",
                5 => "h5",
                6 => "h6",
                _ if nav_target.is_some() || !node.url().is_empty() => "a",
                _ => "span",
            }
        };

        let is_a = tag == "a" || nav_target.is_some() || !node.url().is_empty();
        let is_th = tag == "th";
        let is_td = tag == "td";
        let is_option = tag == "option";
        let is_output = tag == "output";
        let is_label = tag == "label";
        let is_br = tag == "br";
        let is_wbr = tag == "wbr";

        if classes.iter().any(|c| c == CLASS_BADGE) {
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
                let v_cls = format!("{}-{}", CLASS_BADGE, v_str);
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
                let s_cls = format!("{}-{}", CLASS_BADGE, s_str);
                if !classes.iter().any(|c| c == &s_cls) {
                    classes.push(Cow::Owned(s_cls));
                }
            }
        }

        // On a semantic element the typography classes (`ae-h*`) give way to the
        // element's own styles.
        let is_semantic_element = tag != "span";
        let filtered_classes: Vec<&str> = classes
            .iter()
            .map(|s| s.as_ref())
            .filter(|c| {
                *c != CLASS_TEXT
                    && (!is_semantic_element
                        || !c.strip_prefix(PREFIX_AE).map_or(false, |r| r.starts_with('h')))
            })
            .collect();

        let class_attr = if filtered_classes.is_empty() {
            String::new()
        } else {
            format_class_attr(filtered_classes)
        };

        let raw_val_opt = if !node.text_value().is_empty() {
            Some(node.text_value().to_str().unwrap_or(""))
        } else {
            None
        };

        let mut bind_ast_opt: Option<ProtoExprView<'_>> = None;
        for b in node.state_bindings().iter() {
            if aether_style_kv::effective_binding_field(b)
                == Some(layout_rust_proto::BindingField::Value)
            {
                bind_ast_opt = Some(b.ast());
                break;
            }
        }
        let run_bindings = self.collect_run_bindings(&node);
        // The bound truncation indicator text: its first-frame value, and the manifest
        // hash and state keys the runtime re-evaluates it from.
        let truncation_binding = node
            .state_bindings()
            .iter()
            .find(|b| {
                aether_style_kv::effective_binding_field(*b)
                    == Some(layout_rust_proto::BindingField::TruncationText)
            })
            .map(|b| {
                let ast = b.ast();
                let value = self.eval_expr(&ast);
                let reactive = crate::expr::is_proto_ast_reactive(&ast).then(|| {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&ast);
                    let hash = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash, &ast);
                    (hash, crate::expr::find_all_proto_input_binding_keys(&ast))
                });
                (value, reactive)
            });

        let (prefix, bind_key, dynamic_val, suffix) =
            crate::expr::extract_proto_text_slot_and_affixes_with_scope(
                bind_ast_opt.as_ref(),
                raw_val_opt,
                self.state_val,
                self.scope_context.as_ref(),
            );
        // Recording a row template: the slot is a read of the item,
        // structural until the body below proves transparent.
        let text_read_index = self.row_recorder.borrow_mut().as_mut().map(|rec| {
            rec.reads.push(RowRead::Text {
                bind: bind_ast_opt.as_ref().map(|b| b.to_owned()),
                plan: crate::expr::TextSlotPlan::new(bind_ast_opt.as_ref()),
                raw: raw_val_opt.map(str::to_string),
                prefix: prefix.clone(),
                bind_key: bind_key.clone(),
                value: dynamic_val.clone(),
                suffix: suffix.clone(),
                transparent: false,
            });
            rec.reads.len() - 1
        });

        let is_locale_formatted =
            bind_ast_opt.as_ref().is_some_and(crate::expr::expr_contains_locale_format);
        let format_attr =
            if is_locale_formatted { format!(" {}=\"true\"", ATTR_FORMAT) } else { String::new() };
        let mut expr_attr = String::new();
        let mut slot_comment = String::new();
        let mut closing_comment = String::new();
        // `<Trans components>`: evaluate the runs binding and ship the
        // component map so the runtime can re-render on change.
        let mut rich_runs: Option<String> = None;
        let mut rich_attrs = RichComponentAttrs::new();
        if !node.rich_text_components().is_empty() {
            if let Some(b) = node.state_bindings().iter().find(|b| {
                aether_style_kv::effective_binding_field(*b)
                    == Some(layout_rust_proto::BindingField::RichRuns)
            }) {
                let runs_ast = b.ast();
                for component in node.rich_text_components().iter() {
                    let pairs = self.styled_run_action_pairs(component.style());
                    if !pairs.is_empty() {
                        rich_attrs
                            .insert(component.tag().to_str().unwrap_or("").to_string(), pairs);
                    }
                }
                let runs_expr = crate::expr::proto_ast_to_expr_string(&runs_ast);
                if !runs_expr.is_empty() {
                    let runs_hash = crate::expr::compute_expression_hash(&runs_expr);
                    self.ensure_manifest_entry(&runs_hash, &runs_ast);
                    expr_attr.push_str(&format!(
                        " {}=\"{}\" {}=\"{}\"",
                        ATTR_RICH,
                        runs_hash,
                        ATTR_RICH_COMPONENTS,
                        crate::escape_html(&rich_components_json(node, &rich_attrs))
                    ));
                }
                rich_runs = Some(self.eval_expr(&runs_ast).unwrap_or_default());
            }
        }

        // A dynamic attributed string (`__ae_attributed`): its text and
        // runs, laid out now; the runtime re-renders the element's
        // children from the same binding (`ae-attributed`).
        let mut attributed: Option<String> = None;
        // The manifest hash and state keys the runtime re-renders it on.
        let mut attributed_reactive: Option<(String, Vec<String>)> = None;
        if let Some(b) = node.state_bindings().iter().find(|b| {
            aether_style_kv::effective_binding_field(*b)
                == Some(layout_rust_proto::BindingField::Attributed)
        }) {
            let ast = b.ast();
            let expr = crate::expr::proto_ast_to_expr_string(&ast);
            if !expr.is_empty() {
                let hash = crate::expr::compute_expression_hash(&expr);
                self.ensure_manifest_entry(&hash, &ast);
                expr_attr.push_str(&format!(" {}=\"{}\"", ATTR_ATTRIBUTED_EXPR, hash));
                if !crate::expr::is_json_evaluable(&ast) {
                    expr_attr.push_str(&format!(" {ATTR_ATTRIBUTED_PARTIAL}"));
                }
                if crate::expr::is_proto_ast_reactive(&ast) {
                    // As for other attribute bindings: a value that reads only
                    // the list item still needs a slot (a row template fills new
                    // rows through it), keyed on `sys.theme`.
                    let mut keys = crate::expr::find_all_proto_input_binding_keys(&ast);
                    if keys.is_empty() {
                        keys.push("sys.theme".to_string());
                    }
                    attributed_reactive = Some((hash, keys));
                }
            }
            // The laid-out markup is not a slot a precompiled row template
            // can replay; render every row in full.
            if let Some(rec) = self.row_recorder.borrow_mut().as_mut() {
                rec.untemplatable = true;
            }
            let value = crate::expr::evaluate_proto_expr_json_with_scope(
                &ast,
                self.state_val,
                self.scope_context.as_ref(),
            )
            .unwrap_or(serde_json::Value::Null);
            // The text a native binding delivers (`to_state_string`): a
            // string as is, an object or list as JSON, null as "".
            let delivered = match value {
                serde_json::Value::String(s) => s,
                serde_json::Value::Null => String::new(),
                other => other.to_string(),
            };
            let laid = aether_common::attributed::layout_attributed_json(&delivered);
            attributed = Some(attributed_html(&laid));
        }

        // A text that is exactly one static message: the runtime formats
        // the key itself (`ATTR_I18N`, i18n.ts `seedI18nState`), so the
        // element needs neither a manifest closure nor a slot comment.
        // Not inside a list item, whose slots the range patcher binds
        // through those comments.
        let static_message_key = if is_locale_formatted
            && !self.in_repeater_item
            && prefix.is_empty()
            && suffix.is_empty()
            && node.styled_runs().is_empty()
            && node.children().is_empty()
            && rich_runs.is_none()
            && attributed.is_none()
        {
            bind_ast_opt.as_ref().and_then(crate::expr::static_format_message_key)
        } else {
            None
        };

        // The keys an expression slot already names: the slot comment
        // names one, so each other key it reads gets an
        // `ATTR_TEXT_DEP` comment.
        let mut text_dep: Option<Vec<String>> = None;
        if let Some(ref msg_key) = static_message_key {
            expr_attr.push_str(&format!(
                " {}=\"{}\"{}",
                ATTR_I18N,
                crate::escape_html(msg_key),
                format_attr
            ));
        } else if let Some(ref key) = bind_key {
            if let Some(ref bind_ast) = bind_ast_opt {
                let expr_str = crate::expr::proto_ast_to_expr_string(bind_ast);
                let clean_expr = expr_str
                    .trim_start_matches("session.")
                    .trim_start_matches("storage.")
                    .trim_start_matches("state.")
                    .trim_start_matches("props.");
                let clean_key = key
                    .trim_start_matches("session.")
                    .trim_start_matches("storage.")
                    .trim_start_matches("state.")
                    .trim_start_matches("props.");
                if !expr_str.is_empty()
                    && clean_expr != clean_key
                    && ((prefix.is_empty() && suffix.is_empty())
                        || !node.styled_runs().is_empty()
                        || rich_runs.is_some())
                {
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash_key, bind_ast);
                    expr_attr.push_str(&format!(" {}=\"{}\"{}", ATTR_EXPR, hash_key, format_attr));
                    text_dep = Some(vec![key.clone()]);
                }
            }
            slot_comment = html_comment(&format!("{}:{}:{}", ATTR_S, node_id, key));
            closing_comment = html_comment(&format!("/{}:{}", ATTR_S, node_id));
        } else if let Some(ref bind_ast) = bind_ast_opt {
            let expr_str = crate::expr::proto_ast_to_expr_string(bind_ast);
            if !expr_str.is_empty() {
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, bind_ast);
                expr_attr.push_str(&format!(" {}=\"{}\"{}", ATTR_EXPR, hash_key, format_attr));
                slot_comment = html_comment(&format!("{}:{}:{}", ATTR_S, node_id, expr_str));
                closing_comment = html_comment(&format!("/{}:{}", ATTR_S, node_id));
                text_dep = Some(Vec::new());
            }
        }
        // Every input key but the slot's own (list rows bind their own).
        let text_dep_comments = match (&text_dep, &bind_ast_opt) {
            (Some(slot_keys), Some(bind_ast)) if !self.in_repeater_item => {
                let clean = |k: &str| {
                    k.trim_start_matches("state.").trim_start_matches("props.").to_string()
                };
                let own: Vec<String> = slot_keys.iter().map(|k| clean(k)).collect();
                let mut out = String::new();
                let mut seen = std::collections::BTreeSet::new();
                for key in crate::expr::find_all_proto_input_binding_keys(bind_ast) {
                    let clean_key = clean(&key);
                    if own.contains(&clean_key) || !seen.insert(clean_key.clone()) {
                        continue;
                    }
                    out.push_str(&html_comment(&format!(
                        "{}:{}:{}",
                        ATTR_TEXT_DEP, node_id, clean_key
                    )));
                }
                out
            }
            _ => String::new(),
        };

        let combined_style_attr = if !inline_styles.is_empty() || !text_styles.is_empty() {
            let mut all_s = inline_styles.clone();
            for ts in text_styles {
                if !all_s.contains(&ts) {
                    all_s.push(ts);
                }
            }
            format_style_attr(&all_s)
        } else {
            "".to_string()
        };

        let (href_attr, nav_attr_for_text) = if is_a {
            let target_url = if let Some(ref target) = nav_target {
                target.as_str()
            } else if !node.url().is_empty() {
                node.url().to_str().unwrap_or("")
            } else {
                ""
            };
            let mut bound_url = None;
            let mut bound_read = None;
            if target_url.is_empty() {
                for b in node.state_bindings().iter() {
                    let k = aether_style_kv::effective_binding_key(b);
                    if aether_style_kv::effective_binding_field(b)
                        == Some(layout_rust_proto::BindingField::Url)
                        || k == "to"
                    {
                        let (val, read) = self.eval_expr_read(&b.ast());
                        if let Some(val) = val {
                            if !val.is_empty() {
                                bound_url = Some(val);
                                bound_read = read;
                                break;
                            }
                        }
                    }
                }
                if bound_url.is_none() {
                    if let Some(custom_h) = node
                        .html_passthrough()
                        .get("href")
                        .or_else(|| node.html_passthrough().get("url"))
                        .or_else(|| node.html_passthrough().get("to"))
                        .or_else(|| node.component_props().get("href"))
                        .or_else(|| node.component_props().get("url"))
                        .or_else(|| node.component_props().get("to"))
                    {
                        let s = literal_value_to_string(&custom_h);
                        if !s.is_empty() {
                            bound_url = Some(s);
                        }
                    }
                }
            }
            let effective_url = bound_url.as_deref().unwrap_or(target_url);
            if !effective_url.is_empty() {
                (self.slot_attr("href", bound_read, effective_url, SlotEscape::Url), "")
            } else {
                ("".to_string(), "")
            }
        } else {
            ("".to_string(), nav_attr.as_str())
        };

        let elem_text_attrs = if is_th || is_td {
            let mut a = String::new();
            if node.has_table_cell() {
                let tc = node.table_cell();
                if tc.column_span() > 0 {
                    a.push_str(&format!(" colspan=\"{}\"", tc.column_span()));
                }
                if tc.row_span() > 0 {
                    a.push_str(&format!(" rowspan=\"{}\"", tc.row_span()));
                }
                match tc.scope() {
                    layout_rust_proto::TableHeaderScope::Row => a.push_str(" scope=\"row\""),
                    layout_rust_proto::TableHeaderScope::Col => a.push_str(" scope=\"col\""),
                    layout_rust_proto::TableHeaderScope::RowGroup => {
                        a.push_str(" scope=\"rowgroup\"")
                    }
                    layout_rust_proto::TableHeaderScope::ColGroup => {
                        a.push_str(" scope=\"colgroup\"")
                    }
                    _ => {}
                }
                if !tc.header_ids().is_empty() {
                    let ids: Vec<&str> =
                        tc.header_ids().iter().map(|s| s.to_str().unwrap_or("")).collect();
                    a.push_str(&format!(" headers=\"{}\"", crate::escape_html(&ids.join(" "))));
                }
                if !tc.abbreviation().is_empty() {
                    a.push_str(&format!(
                        " abbr=\"{}\"",
                        crate::escape_html(tc.abbreviation().to_str().unwrap_or(""))
                    ));
                }
            }
            a
        } else if is_option {
            let opt_val = node
                .html_passthrough()
                .get("value")
                .or_else(|| node.component_props().get("value"))
                .map(|v| literal_value_to_string(&v));
            let opt_val_attr = opt_val
                .as_ref()
                .map(|s| format!(" value=\"{}\"", crate::escape_html(s)))
                .unwrap_or_default();
            let matches_select = self
                .current_select_value
                .as_deref()
                .filter(|sv| !sv.is_empty())
                .zip(opt_val.as_deref())
                .map(|(sv, ov)| sv == ov)
                .unwrap_or(false);
            let opt_sel_attr = if (node.has_is_selected() && node.is_selected()) || matches_select {
                " selected".to_string()
            } else {
                String::new()
            };
            let opt_dis_attr =
                if node.disabled() { " disabled".to_string() } else { String::new() };
            format!("{}{}{}", opt_val_attr, opt_sel_attr, opt_dis_attr)
        } else if is_output {
            // `name` comes from the typed `form_field_name` in the
            // shared attribute block, so only `for` is element-specific.
            if node.labels_node_id().is_empty() {
                String::new()
            } else {
                format!(
                    " for=\"{}\"",
                    crate::escape_html(node.labels_node_id().to_str().unwrap_or(""))
                )
            }
        } else if is_label {
            if node.labels_node_id().is_empty() {
                String::new()
            } else {
                format!(
                    " for=\"{}\"",
                    crate::escape_html(node.labels_node_id().to_str().unwrap_or(""))
                )
            }
        } else {
            String::new()
        };

        if is_br {
            self.html_buf.push_str(&format!(
                "<br{}{}{}{} />",
                id_attr, class_attr, combined_style_attr, action_attr
            ));
        } else if is_wbr {
            self.html_buf.push_str(&format!(
                "<wbr{}{}{}{} />",
                id_attr, class_attr, combined_style_attr, action_attr
            ));
        } else {
            // The plain-text branch below writes the value only as this
            // escaped body, so a recorded row's slot can be substituted.
            let body_slot_fill = match text_read_index {
                Some(index)
                    if !dynamic_val.is_empty()
                        && rich_runs.is_none()
                        && node.styled_runs().is_empty() =>
                {
                    let mut recorder = self.row_recorder.borrow_mut();
                    recorder.as_mut().and_then(|rec| {
                        if let Some(RowRead::Text { transparent, .. }) = rec.reads.get_mut(index) {
                            *transparent = true;
                        }
                        Some((rec.fill, index))
                    })
                }
                _ => None,
            };
            self.html_buf.push_str(&self.run_binding_comments(node_id, &run_bindings));
            if let Some((_, Some((hash, keys)))) = &truncation_binding {
                if !self.in_repeater_item {
                    for key in keys {
                        let clean_key =
                            key.trim_start_matches("state.").trim_start_matches("props.");
                        self.html_buf.push_str(&html_comment(&format!(
                            "{}{}:{}:{}:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, SPEC_FIT_INDICATOR, hash
                        )));
                    }
                }
            }
            // Spec `attributed`: re-render the element's children when a
            // key its value reads changes (list rows bind their own).
            if let Some((hash, keys)) = &attributed_reactive {
                if !self.in_repeater_item {
                    for key in keys {
                        let clean_key =
                            key.trim_start_matches("state.").trim_start_matches("props.");
                        self.html_buf.push_str(&html_comment(&format!(
                            "{}{}:{}:{}:{}",
                            ATTR_ATTR_PREFIX, node_id, clean_key, SPEC_ATTRIBUTED, hash
                        )));
                    }
                }
            }
            self.html_buf.push_str(&text_dep_comments);
            let val_content = match body_slot_fill {
                Some((RowSlotFill::Sentinel, index)) => {
                    format!("{ROW_SLOT_OPEN}{index}{ROW_SLOT_CLOSE}")
                }
                Some((RowSlotFill::Probe, _)) => crate::escape_html(ROW_SLOT_PROBE),
                None if !dynamic_val.is_empty() => crate::escape_html(&dynamic_val),
                None if !slot_comment.is_empty() => " ".to_string(),
                None => "".to_string(),
            };
            self.html_buf.push('<');
            self.html_buf.push_str(tag);
            self.html_buf.push_str(&id_attr);
            self.html_buf.push_str(&class_attr);
            self.html_buf.push_str(&href_attr);
            self.html_buf.push_str(&elem_text_attrs);
            self.html_buf.push_str(&combined_style_attr);
            self.html_buf.push_str(&expr_attr);
            self.html_buf.push_str(&action_attr);
            self.html_buf.push_str(&nav_attr_for_text);
            let has_styled_runs =
                !node.styled_runs().is_empty() && rich_runs.is_none() && attributed.is_none();
            let bound_styled_runs =
                has_styled_runs && (bind_ast_opt.is_some() || !slot_comment.is_empty());
            let (styled_run_classes, styled_run_attrs) = if has_styled_runs {
                let run_classes = self.styled_run_classes(node, node.styled_runs());
                let run_action_pairs: Vec<Vec<(&'static str, String)>> = node
                    .styled_runs()
                    .iter()
                    .map(|run| self.styled_run_action_pairs(run))
                    .collect();
                if bound_styled_runs {
                    let runs_json = styled_runs_json(
                        node.styled_runs(),
                        &run_classes,
                        &run_action_pairs,
                        &run_bindings,
                    );
                    self.html_buf.push_str(&format!(
                        " {}=\"{}\"",
                        ATTR_RUNS,
                        crate::escape_html(&runs_json)
                    ));
                }
                let run_attrs: Vec<String> = run_action_pairs
                    .into_iter()
                    .map(|pairs| {
                        pairs
                            .into_iter()
                            .map(|(k, v)| format!(" {k}=\"{}\"", crate::escape_html(&v)))
                            .collect()
                    })
                    .collect();
                (run_classes, run_attrs)
            } else {
                (Vec::new(), Vec::new())
            };
            let static_text = bind_ast_opt.is_none()
                && slot_comment.is_empty()
                && rich_runs.is_none()
                && attributed.is_none();
            let fit = text_fit_spec(node, static_text);
            if let Some(ref spec) = fit {
                self.required_plugins.insert("text_fit".to_string());
                self.html_buf.push_str(&format!(" {}=\"{}\"", ATTR_FIT, crate::escape_html(spec)));
            }
            self.html_buf.push('>');
            if has_styled_runs {
                let text = format!("{prefix}{dynamic_val}{suffix}");
                self.html_buf.push_str(&slot_comment);
                render_styled_runs_to_html(
                    &mut self.html_buf,
                    &text,
                    node.styled_runs(),
                    &styled_run_classes,
                    &styled_run_attrs,
                    &run_bindings,
                );
                self.html_buf.push_str(&closing_comment);
            } else if let Some(html) = attributed.as_deref() {
                self.html_buf.push_str(html);
            } else if let Some(runs_json) = rich_runs.as_deref() {
                // The slot binds the element itself (`ae-rich`): the
                // runtime re-renders its children on change.
                let text = format!("{prefix}{dynamic_val}{suffix}");
                self.html_buf.push_str(&slot_comment);
                render_rich_text_to_html(&mut self.html_buf, &text, runs_json, &node, &rich_attrs);
                self.html_buf.push_str(&closing_comment);
            } else {
                let emit_text_comments = !self.in_repeater_item
                    || !prefix.is_empty()
                    || !suffix.is_empty()
                    || !node.children().is_empty();
                if !prefix.is_empty() {
                    self.html_buf.push_str(&crate::escape_html(&prefix));
                }
                if emit_text_comments {
                    self.html_buf.push_str(&slot_comment);
                }
                let slot_start = self.html_buf.len();
                self.html_buf.push_str(&val_content);
                let slot_end = self.html_buf.len();
                if self.in_root_html_buf
                    && self.scope_context.is_none()
                    && expr_attr.is_empty()
                    && crate::expr::is_direct_proto_text_slot(bind_ast_opt.as_ref())
                {
                    if let Some(ref key) = bind_key {
                        self.state_slots.push(crate::web::HtmlSlot {
                            start: slot_start,
                            end: slot_end,
                            state_key: key.clone(),
                            kind: crate::web::HtmlSlotKind::TextBody,
                        });
                    }
                }
                if emit_text_comments {
                    self.html_buf.push_str(&closing_comment);
                }
                if !suffix.is_empty() {
                    self.html_buf.push_str(&crate::escape_html(&suffix));
                }
            }
            for child in node.children().iter() {
                self.visit_node_inplace(&child);
            }
            // The indicator the text_fit chunk puts after the cut; a template, so it
            // is not page text until then.
            if fit.as_deref().is_some_and(|s| s.contains("\"t\""))
                && node.has_truncation_indicator()
            {
                let indicator = node.truncation_indicator();
                // A bound indicator (`truncationText`) ships its runs so the runtime
                // can re-render it when the text changes (`SPEC_FIT_INDICATOR`).
                let (text, bound) = match &truncation_binding {
                    Some((value, _)) => (value.clone().unwrap_or_default(), true),
                    None => (indicator.text().to_str().unwrap_or("").to_string(), false),
                };
                if !text.is_empty() || bound {
                    let classes = self.styled_run_classes(node, indicator.styled_runs());
                    let attrs = self.styled_run_action_attrs(indicator.styled_runs());
                    let runs_attr = if bound {
                        let pairs: Vec<Vec<(&'static str, String)>> = indicator
                            .styled_runs()
                            .iter()
                            .map(|run| self.styled_run_action_pairs(run))
                            .collect();
                        format!(
                            " {}=\"{}\"",
                            ATTR_RUNS,
                            crate::escape_html(&styled_runs_json(
                                indicator.styled_runs(),
                                &classes,
                                &pairs,
                                &run_bindings,
                            ))
                        )
                    } else {
                        String::new()
                    };
                    self.html_buf.push_str(&format!("<template {ATTR_FIT_INDICATOR}{runs_attr}>"));
                    render_styled_runs_to_html(
                        &mut self.html_buf,
                        &text,
                        indicator.styled_runs(),
                        &classes,
                        &attrs,
                        &run_bindings,
                    );
                    self.html_buf.push_str("</template>");
                }
            }
            self.html_buf.push_str("</");
            self.html_buf.push_str(tag);
            self.html_buf.push('>');
        }
    }
}
