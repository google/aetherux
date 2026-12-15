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

//! Dialogs and drawers.

use super::super::*;

impl<'a> SinglePassVisitor<'a> {
    /// A dialog.
    pub(in crate::html) fn emit_dialog(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { classes, mut inline_styles, action_attr, id_attr, .. } = frame;
        let mut filtered_classes: Vec<&str> =
            if node.semantic_tag() == layout_rust_proto::SemanticTag::Dialog {
                classes.iter().map(|s| s.as_ref()).collect()
            } else {
                classes.iter().map(|s| s.as_ref()).filter(|c| *c != CLASS_DIALOG).collect()
            };
        if node.dialog_presentation() == layout_rust_proto::DialogPresentation::BottomSheet
            && !filtered_classes.contains(&CLASS_SHEET)
        {
            filtered_classes.push(CLASS_SHEET);
        }
        if node.has_dialog_sheet_drag_indicator() && !node.dialog_sheet_drag_indicator() {
            filtered_classes.push("ae-sheet-no-handle");
        }
        let class_attr = if !filtered_classes.is_empty() {
            format_class_attr(filtered_classes)
        } else {
            "".to_string()
        };
        let mut vis_attr = String::new();
        let mut slot_comment = String::new();
        let mut vis_key = node.dialog_visible_key().to_str().unwrap_or("").to_string();
        if vis_key.is_empty() {
            if let Some(v) = node.html_passthrough().get("visibleKey") {
                vis_key = literal_value_to_string(&v);
            }
        }
        if !vis_key.is_empty() {
            vis_attr = format!(" {}=\"{}\"", ATTR_SHOW, crate::escape_html(&vis_key));
            if !node_id.is_empty() {
                slot_comment =
                    html_comment(&format!("{}:{}:{}:visibleKey", ATTR_ATTR, node_id, vis_key));
            }
        } else if !node_id.is_empty() {
            let (comments, _) = self.emit_overlay_open_binding_comments(node, node_id);
            slot_comment = comments;
        }
        let is_modal = if node.has_dialog_modal() { node.dialog_modal() } else { true };
        if is_modal {
            vis_attr.push_str(&format!(" {}=\"true\"", ATTR_MODAL));
        }
        let is_dismissible =
            if node.has_dialog_dismissible() { node.dialog_dismissible() } else { true };
        if is_dismissible {
            vis_attr.push_str(&format!(" {}=\"true\"", ATTR_DISMISS));
        }
        let auto_dismiss_ms = node.dialog_auto_dismiss_ms();
        if auto_dismiss_ms > 0 {
            vis_attr.push_str(&format!(" {}=\"{}\"", ATTR_AUTO_DISMISS, auto_dismiss_ms));
        }
        if node.has_dialog_scrim_opacity() {
            let scrim = node.dialog_scrim_opacity().clamp(0.0, 1.0);
            inline_styles.push(format!("--ae-dialog-scrim: {}", scrim));
        }
        if node.has_dialog_sheet_peek_fraction() {
            let peek = node.dialog_sheet_peek_fraction().clamp(0.0, 1.0);
            if peek > 0.0 {
                inline_styles.push(format!("--ae-sheet-peek: {}", peek));
            }
        }
        let has_sheet_detents = !node.dialog_sheet_detents().is_empty()
            || !node.dialog_sheet_detent_key().is_empty()
            || node.has_dialog_sheet_drag_indicator()
            || node.has_dialog_sheet_background_interaction_up_to();
        if has_sheet_detents {
            let mut detents_json = Vec::new();
            for d in node.dialog_sheet_detents().iter() {
                if d.has_fraction() {
                    detents_json.push(format!("{{\"f\":{}}}", d.fraction().clamp(0.0, 1.0)));
                } else if d.has_height_dp() {
                    detents_json.push(format!("{{\"h\":{}}}", d.height_dp().max(0.0)));
                } else if d.has_fit_content() && d.fit_content() {
                    detents_json.push("{\"fit\":true}".to_string());
                }
            }
            let mut parts = vec![format!("\"d\":[{}]", detents_json.join(","))];
            let dkey = node.dialog_sheet_detent_key().to_str().unwrap_or("");
            if !dkey.is_empty() {
                parts.push(format!(
                    "\"k\":{}",
                    serde_json::to_string(dkey).unwrap_or_else(|_| "\"\"".to_string())
                ));
            }
            if node.has_dialog_sheet_drag_indicator() {
                parts.push(format!("\"i\":{}", node.dialog_sheet_drag_indicator()));
            }
            if node.has_dialog_sheet_background_interaction_up_to() {
                parts.push(format!("\"bg\":{}", node.dialog_sheet_background_interaction_up_to()));
            }
            let cfg_json = format!("{{{}}}", parts.join(","));
            vis_attr.push_str(&format!(
                " {}=\"{}\"",
                ATTR_SHEET_DETENTS,
                crate::escape_html(&cfg_json)
            ));
            // Set initial height from the first detent if none was set by peek_fraction.
            if !node.has_dialog_sheet_peek_fraction() {
                if let Some(first) = node.dialog_sheet_detents().iter().next() {
                    if first.has_fraction() {
                        inline_styles
                            .push(format!("--ae-sheet-peek: {}", first.fraction().clamp(0.0, 1.0)));
                    } else if first.has_height_dp() {
                        inline_styles
                            .push(format!("--ae-sheet-height: {}px", first.height_dp().max(0.0)));
                    }
                }
            }
        }
        let blur_val = if node.dialog_backdrop_blur() > 0 {
            node.dialog_backdrop_blur()
        } else if let Some(v) = node.html_passthrough().get("backdropBlur") {
            let s = literal_value_to_string(&v);
            if s == "true" || s.is_empty() {
                20
            } else {
                s.parse::<i32>().unwrap_or(0)
            }
        } else {
            0
        };
        if blur_val > 0 {
            inline_styles.push(format!("--aether-backdrop-blur: {}px", blur_val));
        }
        let style_attr = format_style_attr(&inline_styles);
        self.html_buf.push_str(&format!(
            "{}<dialog{}{}{}{}{}>",
            slot_comment, id_attr, class_attr, vis_attr, style_attr, action_attr
        ));
        for child in node.children().iter() {
            self.visit_node_inplace(&child);
        }
        self.emit_dialog_semantic_actions_if_any(node);
        self.html_buf.push_str("</dialog>");
    }

    /// A drawer.
    pub(in crate::html) fn emit_drawer(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, mut inline_styles, action_attr, id_attr, .. } = frame;
        let node_id = node.id().to_str().unwrap_or("");
        let vis_key = node.drawer_visible_key().to_str().unwrap_or("");
        let mut slot_comment = String::new();
        let mut has_open_binding = false;
        let mut open_binding_initially_visible = false;
        if !vis_key.is_empty() {
            if !node_id.is_empty() {
                slot_comment =
                    html_comment(&format!("{}:{}:{}:visibleKey", ATTR_ATTR, node_id, vis_key));
            }
        } else if !node_id.is_empty() {
            let (comments, init_vis) = self.emit_overlay_open_binding_comments(node, node_id);
            if !comments.is_empty() {
                slot_comment = comments;
                has_open_binding = true;
                open_binding_initially_visible = init_vis;
            }
        }
        if !classes.iter().any(|c| c == CLASS_DRAWER) {
            classes.push(Cow::Borrowed(CLASS_DRAWER));
        }
        if !node.drawer_direction().is_empty() {
            classes.push(Cow::Owned(format!(
                "{}-{}",
                CLASS_DRAWER,
                drawer_direction_class_suffix(node.drawer_direction().to_str().unwrap_or("left"))
            )));
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let mut vis_attr = String::new();
        if !vis_key.is_empty() {
            vis_attr = format!(" {}=\"{}\"", ATTR_SHOW, crate::escape_html(vis_key));
            inline_styles.push("display: none".to_string());
        } else if has_open_binding && !open_binding_initially_visible {
            inline_styles.push("display: none".to_string());
        }
        let is_drawer_modal = if node.has_drawer_modal() { node.drawer_modal() } else { true };
        if is_drawer_modal {
            vis_attr.push_str(&format!(" {}=\"true\"", ATTR_MODAL));
        }
        let style_attr = format_style_attr(&inline_styles);
        self.html_buf.push_str(&format!(
            "{}<div{} {}=\"true\"{}{}{}{}>",
            slot_comment, id_attr, ATTR_DRAWER, class_attr, vis_attr, style_attr, action_attr
        ));
        for child in node.children().iter() {
            self.visit_node_inplace(&child);
        }
        self.html_buf.push_str("</div>");
    }

    /// Emits `<!--ae-attr:{node_id}:{dep}:visibleKey:{hash}-->` comments for an
    /// expression-driven `<Dialog open={a && b}>` or `<Drawer open={a && b}>`
    /// (where the compiler leaves `dialog_visible_key`/`drawer_visible_key` empty
    /// and stores a `BindingField::DetailsOpen` / `"open"` state binding).
    fn emit_overlay_open_binding_comments(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        node_id: &str,
    ) -> (String, bool) {
        let mut comments = String::new();
        let mut init_visible = false;
        for b in node.state_bindings().iter() {
            let is_open = b.field() == layout_rust_proto::BindingField::DetailsOpen
                || aether_style_kv::effective_binding_key(b) == "open";
            if !is_open || !b.has_ast() {
                continue;
            }
            let ast_view = b.ast();
            let (hash_suffix, dep_keys) = if crate::expr::is_proto_ast_reactive(&ast_view) {
                let expr_str = crate::expr::proto_ast_to_expr_string(&ast_view);
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, &ast_view);
                let mut deps: Vec<String> =
                    crate::expr::find_all_proto_input_binding_keys(&ast_view)
                        .into_iter()
                        .map(|k| {
                            k.trim_start_matches("state.").trim_start_matches("props.").to_string()
                        })
                        .collect();
                if deps.is_empty() {
                    if let Some(raw) = crate::expr::find_proto_input_binding_key(&ast_view) {
                        deps.push(
                            raw.trim_start_matches("state.")
                                .trim_start_matches("props.")
                                .to_string(),
                        );
                    }
                }
                (format!(":{}", hash_key), deps)
            } else {
                let raw = crate::expr::proto_ast_to_expr_string(&ast_view);
                let clean =
                    raw.trim_start_matches("state.").trim_start_matches("props.").to_string();
                (String::new(), if clean.is_empty() { Vec::new() } else { vec![clean] })
            };
            if let Some(s) = self.eval_expr(&ast_view) {
                init_visible =
                    !s.is_empty() && s != "false" && s != "0" && s != "null" && s != "undefined";
            }
            for dep in dep_keys {
                comments.push_str(&html_comment(&format!(
                    "{}:{}:{}:visibleKey{}",
                    ATTR_ATTR, node_id, dep, hash_suffix
                )));
            }
            break;
        }
        (comments, init_visible)
    }

    pub(in crate::html) fn is_primary_dialog_button(
        &self,
        node: &layout_rust_proto::UINodeView<'_>,
    ) -> bool {
        let eff_variant = self.effective_variant(node);
        if eff_variant == layout_rust_proto::ComponentVariant::Primary
            || eff_variant == layout_rust_proto::ComponentVariant::Destructive
        {
            return true;
        }
        node.class_selectors().iter().any(|c| {
            let s = c.to_str().unwrap_or("");
            s.contains("primary") || s.contains("confirm")
        })
    }

    pub(in crate::html) fn emit_primary_action_slot_if_any(
        &mut self,
        node: &layout_rust_proto::UINodeView<'_>,
    ) {
        let mut icon = node
            .component_props()
            .get("primaryActionIcon")
            .map(|v| literal_value_to_string(&v))
            .unwrap_or_default();
        let mut label = node
            .component_props()
            .get("primaryActionLabel")
            .map(|v| literal_value_to_string(&v))
            .unwrap_or_default();
        for sb in node.state_bindings().iter() {
            let k = sb.key().to_str().unwrap_or("");
            if k == "primaryActionIcon" {
                if let Some(eval) = self.eval_expr(&sb.ast()) {
                    if !eval.is_empty() {
                        icon = eval;
                    }
                }
            } else if k == "primaryActionLabel" {
                if let Some(eval) = self.eval_expr(&sb.ast()) {
                    if !eval.is_empty() {
                        label = eval;
                    }
                }
            }
        }
        let mut click_attr = String::new();
        for act in node.actions().iter() {
            if act.trigger().to_str().unwrap_or("") == "onPrimaryAction" {
                if let Some(m) = node_manifest_action(&act, self.is_trusted) {
                    click_attr = format!(" {}=\"{}\"", ATTR_CLICK, m.id);
                    if self.scope_context.is_none() {
                        self.add_manifest_entry(m.id, m.body);
                    }
                }
                break;
            }
        }
        if icon.is_empty() && label.is_empty() && click_attr.is_empty() {
            return;
        }
        let mut inner_html = String::new();
        let mut fallback_aria_label = String::new();
        if !icon.is_empty() {
            let semantic_key = icons::semantic_key(&icon);
            fallback_aria_label = semantic_key.to_string();
            let resolved = resolve_web_icon(
                &icon,
                layout_rust_proto::IconFill::Unspecified,
                0,
                self.frozen_registry.icons.as_deref(),
            );
            let data_icon = crate::escape_html(&resolved.data_icon);
            let inner = resolved.into_inner_html(&mut self.icon_symbols);
            inner_html.push_str(&format!(
                "<span class=\"ae-icon\" data-icon=\"{data_icon}\" aria-hidden=\"true\">{inner}</span>"
            ));
        }
        if !label.is_empty() {
            inner_html.push_str(&format!("<span>{}</span>", crate::escape_html(&label)));
        }
        let aria_label_attr = if label.is_empty() {
            let a11y = if fallback_aria_label.is_empty() {
                "Primary action"
            } else {
                fallback_aria_label.as_str()
            };
            format!(" aria-label=\"{}\"", crate::escape_html(a11y))
        } else {
            String::new()
        };
        self.html_buf.push_str(&format!(
            "<button type=\"button\" class=\"ae-btn ae-btn-primary ae-primary-action\"{}{}>{}</button>",
            aria_label_attr, click_attr, inner_html
        ));
    }

    pub(in crate::html) fn emit_dialog_semantic_actions_if_any(
        &mut self,
        node: &layout_rust_proto::UINodeView<'_>,
    ) {
        let mut confirm_text = node
            .component_props()
            .get("confirmText")
            .or_else(|| node.component_props().get("confirmLabel"))
            .map(|v| literal_value_to_string(&v))
            .unwrap_or_default();
        let mut dismiss_text = node
            .component_props()
            .get("dismissText")
            .or_else(|| node.component_props().get("cancelText"))
            .or_else(|| node.component_props().get("cancelLabel"))
            .map(|v| literal_value_to_string(&v))
            .unwrap_or_default();
        for sb in node.state_bindings().iter() {
            let k = sb.key().to_str().unwrap_or("");
            if k == "confirmText" || k == "confirmLabel" {
                if let Some(eval) = self.eval_expr(&sb.ast()) {
                    if !eval.is_empty() {
                        confirm_text = eval;
                    }
                }
            } else if matches!(k, "dismissText" | "cancelText" | "cancelLabel") {
                if let Some(eval) = self.eval_expr(&sb.ast()) {
                    if !eval.is_empty() {
                        dismiss_text = eval;
                    }
                }
            }
        }
        if confirm_text.is_empty() && dismiss_text.is_empty() {
            return;
        }
        let mut confirm_click_attr = String::new();
        let mut cancel_click_attr = String::new();
        for act in node.actions().iter() {
            let trig = act.trigger().to_str().unwrap_or("");
            if trig == "onConfirm" {
                if let Some(m) = node_manifest_action(&act, self.is_trusted) {
                    confirm_click_attr = format!(" {}=\"{}\"", ATTR_CLICK, m.id);
                    if self.scope_context.is_none() {
                        self.add_manifest_entry(m.id, m.body);
                    }
                }
            } else if trig == "onCancel" || trig == "onDismiss" {
                if let Some(m) = node_manifest_action(&act, self.is_trusted) {
                    cancel_click_attr = format!(" {}=\"{}\"", ATTR_CLICK, m.id);
                    if self.scope_context.is_none() {
                        self.add_manifest_entry(m.id, m.body);
                    }
                }
            }
        }
        self.html_buf.push_str(
            "<div class=\"ae-dialog-actions\" style=\"display: flex; flex-direction: row; justify-content: flex-end; gap: 8px\">",
        );
        if !dismiss_text.is_empty() {
            self.html_buf.push_str(&format!(
                "<button type=\"button\" class=\"ae-btn ae-btn-secondary ae-dialog-dismiss\"{}><span>{}</span></button>",
                cancel_click_attr,
                crate::escape_html(&dismiss_text)
            ));
        }
        if !confirm_text.is_empty() {
            self.html_buf.push_str(&format!(
                "<button type=\"button\" class=\"ae-btn ae-btn-primary ae-dialog-confirm\"{}><span>{}</span></button>",
                confirm_click_attr,
                crate::escape_html(&confirm_text)
            ));
        }
        self.html_buf.push_str("</div>");
    }
}
