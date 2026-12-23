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

//! Buttons and form controls.

use super::super::*;

impl<'a> SinglePassVisitor<'a> {
    /// A button.
    #[inline(never)]
    pub(in crate::html) fn emit_button(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame {
            mut classes, action_attr, nav_attr, nav_target, id_attr, style_attr, ..
        } = frame;
        // A pressable chip's variant and size are its `ae-chip-*` classes; the button ones
        // would win on hover / active (`.ae-button-primary:hover`).
        let is_chip = is_chip_node(node);
        let variant_opt = if is_chip {
            None
        } else {
            match self.effective_variant(node) {
                layout_rust_proto::ComponentVariant::Primary => Some("primary"),
                layout_rust_proto::ComponentVariant::Secondary => Some("secondary"),
                layout_rust_proto::ComponentVariant::Outline => Some("outline"),
                layout_rust_proto::ComponentVariant::Ghost => Some("ghost"),
                layout_rust_proto::ComponentVariant::Destructive => Some("danger"),
                _ => None,
            }
        };
        if let Some(variant) = variant_opt {
            let v_cls = format!("{}-{}", CLASS_BUTTON, variant);
            if !classes.iter().any(|c| c == &v_cls) {
                classes.push(Cow::Owned(v_cls));
            }
        }
        // The size suffixes are shared with the native linker (`aether_styles::builtin`).
        let size_opt = if is_chip {
            None
        } else {
            aether_styles::builtin::size_suffix(self.effective_size(node))
        };
        if let Some(size) = size_opt {
            let s_cls = format!("{}-{}", CLASS_BUTTON, size);
            if !classes.iter().any(|c| c == &s_cls) {
                classes.push(Cow::Owned(s_cls));
            }
        }
        let filtered_classes: Vec<&str> = classes
            .iter()
            .map(|s| s.as_ref())
            .filter(|c| *c != "button" && *c != CLASS_BUTTON)
            .collect();
        let class_attr = if !filtered_classes.is_empty() {
            format_class_attr(filtered_classes.clone())
        } else {
            "".to_string()
        };

        let btn_type = match node.button_type() {
            layout_rust_proto::ButtonType::Submit => "submit".to_string(),
            layout_rust_proto::ButtonType::Reset => "reset".to_string(),
            _ => "button".to_string(),
        };
        let mut disabled = node.disabled();
        let disabled_binding = node.state_bindings().iter().find(|b| {
            aether_style_kv::effective_binding_field(*b)
                == Some(layout_rust_proto::BindingField::Disabled)
        });
        let has_disabled_binding = disabled_binding.is_some();
        if !disabled {
            if let Some(b) = disabled_binding {
                if let Some(val) = self.eval_expr(&b.ast()) {
                    disabled = val == "true" || val == "1";
                }
            }
        }
        let mut button_attrs = String::new();

        for (k, v) in sorted_map_entries(node.html_passthrough())
            .into_iter()
            .chain(sorted_map_entries(node.component_props()))
        {
            let key = k.to_str().unwrap_or("");
            match key {
                "formAction" | "formaction" => {
                    if v.has_string_value() {
                        button_attrs.push_str(&url_attr(
                            "formaction",
                            v.string_value().to_str().unwrap_or(""),
                        ));
                    }
                }
                "formMethod" | "formmethod" => {
                    if v.has_string_value() {
                        button_attrs.push_str(&format!(
                            " formmethod=\"{}\"",
                            crate::escape_html(v.string_value().to_str().unwrap_or(""))
                        ));
                    }
                }
                "formTarget" | "formtarget" => {
                    if v.has_string_value() {
                        button_attrs.push_str(&format!(
                            " formtarget=\"{}\"",
                            crate::escape_html(v.string_value().to_str().unwrap_or(""))
                        ));
                    }
                }
                "formNoValidate" | "formnovalidate" => {
                    let is_novalidate = if v.has_bool_value() {
                        v.bool_value()
                    } else if v.has_string_value() {
                        v.string_value().to_str().unwrap_or("") == "true"
                    } else {
                        false
                    };
                    if is_novalidate {
                        button_attrs.push_str(" formnovalidate");
                    }
                }
                _ => {}
            }
        }
        if let Some(enc) = form_enc_type_to_html(node.form_enc_type()) {
            if !button_attrs.contains(" formenctype=") {
                button_attrs.push_str(&format!(" formenctype=\"{}\"", enc));
            }
        }

        let type_attr = format!(" type=\"{}\"", crate::escape_html(&btn_type));
        let disabled_attr = if disabled { " disabled" } else { "" };

        // A static external target (`http://` / `https://`) renders as a link the browser
        // opens itself: `ae-to` is for the app's own routes, and the runtime leaves external
        // targets to the browser, which does nothing for a `<button>`. A target or `rel` the
        // author set is already in `action_attr` (`build_frame`), so ours are defaults. A
        // disabled button (or one whose state can disable it) stays a `<button>`: a link
        // has no `disabled`.
        if let Some(href) = nav_target
            .as_deref()
            .filter(|t| !disabled && !has_disabled_binding && is_external_http_url(t))
        {
            let mut link_classes = filtered_classes;
            link_classes.push(CLASS_LINK_BUTTON);
            let target_attr = if target_context_to_html(node.target_context()).is_none() {
                " target=\"_blank\""
            } else {
                ""
            };
            let rel_attr =
                if node.link_relations().is_empty() { " rel=\"noopener noreferrer\"" } else { "" };
            self.html_buf.push_str(&format!(
                "<a{}{}{}{}{}{}{}>",
                id_attr,
                format_class_attr(link_classes),
                url_attr("href", href),
                target_attr,
                rel_attr,
                style_attr,
                action_attr
            ));
            self.emit_button_label(node);
            self.html_buf.push_str("</a>");
            return;
        }

        self.html_buf.push_str(&format!(
            "<button{}{}{}{}{}{}{}{}>",
            id_attr,
            class_attr,
            type_attr,
            disabled_attr,
            button_attrs,
            style_attr,
            action_attr,
            nav_attr
        ));
        self.emit_button_label(node);
        self.html_buf.push_str("</button>");
    }

    /// A button's children, or its static label when it has none.
    fn emit_button_label(&mut self, node: &layout_rust_proto::UINodeView<'a>) {
        let before_len = self.html_buf.len();
        for child in node.children().iter() {
            self.visit_node_inplace(&child);
        }
        // A button's static label is its text, not a `<span>` of it.
        crate::unwrap_bare_span(self.html_buf, before_len);
        if self.html_buf.len() == before_len && !node.text_value().is_empty() {
            self.html_buf.push_str(&crate::escape_html(node.text_value().to_str().unwrap_or("")));
        }
    }

    /// A switch.
    pub(in crate::html) fn emit_switch(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        if !classes.iter().any(|c| c == CLASS_SWITCH) {
            classes.push(Cow::Borrowed(CLASS_SWITCH));
        }
        let eff_size = self.effective_size(node);
        if eff_size != layout_rust_proto::ComponentSize::Unspecified {
            let s_str = match eff_size {
                layout_rust_proto::ComponentSize::Xs => "xs",
                layout_rust_proto::ComponentSize::Sm => "sm",
                layout_rust_proto::ComponentSize::Lg => "lg",
                layout_rust_proto::ComponentSize::Xl => "xl",
                _ => "md",
            };
            let s_cls = format!("{}-{}", CLASS_SWITCH, s_str);
            if !classes.iter().any(|c| c == &s_cls) {
                classes.push(Cow::Owned(s_cls));
            }
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let mut is_checked = false;
        let mut state_k = String::new();
        let mut computed_value: Option<String> = None;
        for b in node.state_bindings().iter() {
            if matches!(
                aether_style_kv::effective_binding_field(b),
                Some(
                    layout_rust_proto::BindingField::Checked
                        | layout_rust_proto::BindingField::Value
                )
            ) {
                let key = aether_style_kv::effective_binding_key(b);
                state_k = crate::expr::extract_proto_form_binding_key(&b.ast())
                    .unwrap_or_else(|| key.to_string());
                computed_value = self.computed_control_value_comments(node_id, &b.ast());
                if let Some(eval_s) = self.eval_expr(&b.ast()) {
                    is_checked = eval_s == "true" || eval_s == "1";
                }
            }
        }
        if !is_checked && node.checked() {
            is_checked = true;
        }
        if state_k.is_empty() && !node.input_state_key().is_empty() {
            state_k = node.input_state_key().to_str().unwrap_or("").to_string();
        }
        let checked_attr =
            if is_checked { " aria-checked=\"true\"" } else { " aria-checked=\"false\"" };
        let disabled_attr = if node.disabled() { " disabled" } else { "" };
        if let Some(ref comments) = computed_value {
            self.html_buf.push_str(comments);
        }
        let bind_attr = if !state_k.is_empty() && computed_value.is_none() {
            format!(" {}=\"checked:{}\"", ATTR_BIND, state_k)
        } else {
            "".to_string()
        };
        let lbl = node.label().to_str().unwrap_or("");
        if !lbl.is_empty() {
            self.html_buf.push_str(
                "<label class=\"ae-form-control-label\"><button type=\"button\" role=\"switch\"",
            );
        } else {
            self.html_buf.push_str("<button type=\"button\" role=\"switch\"");
        }
        self.html_buf.push_str(&id_attr);
        self.html_buf.push_str(&class_attr);
        let slot_start = self.html_buf.len();
        self.html_buf.push_str(checked_attr);
        let slot_end = self.html_buf.len();
        if self.in_root_html_buf && self.scope_context.is_none() && !state_k.is_empty() {
            self.state_slots.push(crate::web::HtmlSlot {
                start: slot_start,
                end: slot_end,
                state_key: state_k,
                kind: crate::web::HtmlSlotKind::SwitchAriaChecked,
            });
        }
        self.html_buf.push_str(disabled_attr);
        self.html_buf.push_str(&style_attr);
        self.html_buf.push_str(&bind_attr);
        self.html_buf.push_str(&action_attr);
        self.html_buf.push_str("><span class=\"");
        self.html_buf.push_str(CLASS_SWITCH_THUMB);
        if !lbl.is_empty() {
            self.html_buf.push_str("\"></span></button><span class=\"ae-form-label\">");
            self.html_buf.push_str(&crate::escape_html(lbl));
            self.html_buf.push_str("</span></label>");
        } else {
            self.html_buf.push_str("\"></span></button>");
        }
    }

    /// A checkbox.
    pub(in crate::html) fn emit_checkbox(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        if !classes.iter().any(|c| c == CLASS_CHECKBOX) {
            classes.push(Cow::Borrowed(CLASS_CHECKBOX));
        }
        let eff_size = self.effective_size(node);
        if eff_size != layout_rust_proto::ComponentSize::Unspecified {
            let s_str = match eff_size {
                layout_rust_proto::ComponentSize::Xs => "xs",
                layout_rust_proto::ComponentSize::Sm => "sm",
                layout_rust_proto::ComponentSize::Lg => "lg",
                layout_rust_proto::ComponentSize::Xl => "xl",
                _ => "md",
            };
            let s_cls = format!("{}-{}", CLASS_CHECKBOX, s_str);
            if !classes.iter().any(|c| c == &s_cls) {
                classes.push(Cow::Owned(s_cls));
            }
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let mut is_checked = false;
        let mut state_k = String::new();
        let mut computed_value: Option<String> = None;
        for b in node.state_bindings().iter() {
            if matches!(
                aether_style_kv::effective_binding_field(b),
                Some(
                    layout_rust_proto::BindingField::Checked
                        | layout_rust_proto::BindingField::Value
                )
            ) {
                let key = aether_style_kv::effective_binding_key(b);
                state_k = crate::expr::extract_proto_form_binding_key(&b.ast())
                    .unwrap_or_else(|| key.to_string());
                computed_value = self.computed_control_value_comments(node_id, &b.ast());
                if let Some(eval_s) = self.eval_expr(&b.ast()) {
                    is_checked = eval_s == "true" || eval_s == "1";
                }
            }
        }
        if !is_checked && node.checked() {
            is_checked = true;
        }
        let checked_attr = if is_checked { " checked" } else { "" };
        let mut cb_attrs = String::new();
        if node.disabled() {
            cb_attrs.push_str(" disabled");
        }
        if has_required_rule(&node) {
            cb_attrs.push_str(" required");
        }
        if node.auto_focus() {
            cb_attrs.push_str(" autofocus");
        }
        for (k, v) in sorted_map_entries(node.html_passthrough()) {
            let key = k.to_str().unwrap_or("");
            match key {
                "name" => {
                    let s = literal_value_to_string(&v);
                    if !s.is_empty() && !action_attr.contains(" name=") {
                        cb_attrs.push_str(&format!(" name=\"{}\"", crate::escape_html(&s)));
                    }
                }
                "value" => {
                    let s = literal_value_to_string(&v);
                    if !s.is_empty() {
                        cb_attrs.push_str(&format!(" value=\"{}\"", crate::escape_html(&s)));
                    }
                }
                _ => {}
            }
        }
        if let Some(ref comments) = computed_value {
            self.html_buf.push_str(comments);
        }
        let bind_attr = if !state_k.is_empty() && computed_value.is_none() {
            format!(" {}=\"checked:{}\"", ATTR_BIND, state_k)
        } else {
            "".to_string()
        };
        let lbl = node.label().to_str().unwrap_or("");
        if !lbl.is_empty() {
            self.html_buf
                .push_str("<label class=\"ae-form-control-label\"><input type=\"checkbox\"");
        } else {
            self.html_buf.push_str("<input type=\"checkbox\"");
        }
        self.html_buf.push_str(&id_attr);
        self.html_buf.push_str(&class_attr);
        let slot_start = self.html_buf.len();
        self.html_buf.push_str(checked_attr);
        let slot_end = self.html_buf.len();
        if self.in_root_html_buf && self.scope_context.is_none() && !state_k.is_empty() {
            self.state_slots.push(crate::web::HtmlSlot {
                start: slot_start,
                end: slot_end,
                state_key: state_k,
                kind: crate::web::HtmlSlotKind::CheckboxChecked,
            });
        }
        self.html_buf.push_str(&cb_attrs);
        self.html_buf.push_str(&style_attr);
        self.html_buf.push_str(&bind_attr);
        self.html_buf.push_str(&action_attr);
        if !lbl.is_empty() {
            self.html_buf.push_str(" /><span class=\"ae-form-label\">");
            self.html_buf.push_str(&crate::escape_html(lbl));
            self.html_buf.push_str("</span></label>");
        } else {
            self.html_buf.push_str(" />");
        }
    }

    /// A radio button.
    pub(in crate::html) fn emit_radio_button(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        if !classes.iter().any(|c| c == CLASS_RADIO) {
            classes.push(Cow::Borrowed(CLASS_RADIO));
        }
        let eff_size = self.effective_size(node);
        if eff_size != layout_rust_proto::ComponentSize::Unspecified {
            let s_str = match eff_size {
                layout_rust_proto::ComponentSize::Xs => "xs",
                layout_rust_proto::ComponentSize::Sm => "sm",
                layout_rust_proto::ComponentSize::Lg => "lg",
                layout_rust_proto::ComponentSize::Xl => "xl",
                _ => "md",
            };
            let s_cls = format!("{}-{}", CLASS_RADIO, s_str);
            if !classes.iter().any(|c| c == &s_cls) {
                classes.push(Cow::Owned(s_cls));
            }
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let mut is_checked = false;
        let mut state_k = String::new();
        let option_value = if !node.text_value().is_empty() {
            node.text_value().to_str().unwrap_or("").to_string()
        } else {
            node.html_passthrough()
                .get("value")
                .map(|v| literal_value_to_string(&v))
                .unwrap_or_default()
        };
        for b in node.state_bindings().iter() {
            if matches!(
                aether_style_kv::effective_binding_field(b),
                Some(
                    layout_rust_proto::BindingField::Checked
                        | layout_rust_proto::BindingField::IsSelected
                        | layout_rust_proto::BindingField::Value
                )
            ) {
                let key = aether_style_kv::effective_binding_key(b);
                state_k = crate::expr::extract_proto_form_binding_key(&b.ast())
                    .unwrap_or_else(|| key.to_string());
                if let Some(eval_s) = self.eval_expr(&b.ast()) {
                    if !option_value.is_empty() {
                        is_checked = eval_s == option_value;
                    } else {
                        is_checked = eval_s == "true" || eval_s == "1";
                    }
                }
            }
        }
        if !is_checked
            && (node.checked()
                || (node.has_is_selected() && node.is_selected())
                || node
                    .html_passthrough()
                    .get("selected")
                    .map(|v| literal_value_to_bool(&v))
                    .unwrap_or(false))
        {
            is_checked = true;
        }
        let checked_attr = if is_checked { " checked" } else { "" };
        let mut rb_attrs = String::new();
        if node.disabled() {
            rb_attrs.push_str(" disabled");
        }
        if has_required_rule(&node) {
            rb_attrs.push_str(" required");
        }
        if node.auto_focus() {
            rb_attrs.push_str(" autofocus");
        }
        if !option_value.is_empty() {
            rb_attrs.push_str(&format!(" value=\"{}\"", crate::escape_html(&option_value)));
        }
        for (k, v) in sorted_map_entries(node.html_passthrough()) {
            let key = k.to_str().unwrap_or("");
            match key {
                "name" => {
                    let s = literal_value_to_string(&v);
                    if !s.is_empty() && !action_attr.contains(" name=") {
                        rb_attrs.push_str(&format!(" name=\"{}\"", crate::escape_html(&s)));
                    }
                }
                "value" if option_value.is_empty() => {
                    let s = literal_value_to_string(&v);
                    if !s.is_empty() {
                        rb_attrs.push_str(&format!(" value=\"{}\"", crate::escape_html(&s)));
                    }
                }
                _ => {}
            }
        }
        let bind_attr = if !state_k.is_empty() {
            format!(" {}=\"value:{}\"", ATTR_BIND, state_k)
        } else {
            "".to_string()
        };
        self.html_buf.push_str("<input type=\"radio\"");
        self.html_buf.push_str(&id_attr);
        self.html_buf.push_str(&class_attr);
        let slot_start = self.html_buf.len();
        self.html_buf.push_str(checked_attr);
        let slot_end = self.html_buf.len();
        if self.in_root_html_buf && self.scope_context.is_none() && !state_k.is_empty() {
            self.state_slots.push(crate::web::HtmlSlot {
                start: slot_start,
                end: slot_end,
                state_key: state_k,
                kind: crate::web::HtmlSlotKind::RadioChecked { option_value },
            });
        }
        self.html_buf.push_str(&rb_attrs);
        self.html_buf.push_str(&style_attr);
        self.html_buf.push_str(&bind_attr);
        self.html_buf.push_str(&action_attr);
        self.html_buf.push_str(" />");
    }

    /// A slider.
    pub(in crate::html) fn emit_slider(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        if !classes.iter().any(|c| c == CLASS_SLIDER) {
            classes.push(Cow::Borrowed(CLASS_SLIDER));
        }
        let eff_size = self.effective_size(node);
        if eff_size != layout_rust_proto::ComponentSize::Unspecified {
            let s_str = match eff_size {
                layout_rust_proto::ComponentSize::Xs => "xs",
                layout_rust_proto::ComponentSize::Sm => "sm",
                layout_rust_proto::ComponentSize::Lg => "lg",
                layout_rust_proto::ComponentSize::Xl => "xl",
                _ => "md",
            };
            let s_cls = format!("{}-{}", CLASS_SLIDER, s_str);
            if !classes.iter().any(|c| c == &s_cls) {
                classes.push(Cow::Owned(s_cls));
            }
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let mut state_k = String::new();
        let mut slot_state_key = String::new();
        let mut val_str = if !node.text_value().is_empty() {
            node.text_value().to_str().unwrap_or_default().to_string()
        } else {
            String::new()
        };
        let mut computed_value: Option<String> = None;
        for b in node.state_bindings().iter() {
            if aether_style_kv::effective_binding_field(b)
                == Some(layout_rust_proto::BindingField::Value)
            {
                let key = aether_style_kv::effective_binding_key(b);
                slot_state_key = crate::expr::find_proto_input_binding_key(&b.ast())
                    .unwrap_or_else(|| key.to_string());
                computed_value = self.computed_control_value_comments(node_id, &b.ast());
                state_k = slot_state_key.clone();
                if let Some(eval_s) = self.eval_expr(&b.ast()) {
                    val_str = eval_s;
                }
            }
        }
        if state_k.is_empty() && !node.input_state_key().is_empty() {
            state_k = node.input_state_key().to_str().unwrap_or("").to_string();
        }
        let min_str = if node.has_min_value() {
            value_bound_to_string(&node.min_value())
        } else {
            "0".to_string()
        };
        let max_str = if node.has_max_value() {
            value_bound_to_string(&node.max_value())
        } else {
            "100".to_string()
        };
        let step_attr = if node.has_value_step() {
            let step = node.value_step();
            if step == 0.0 {
                " step=\"any\"".to_string()
            } else {
                format!(" step=\"{}\"", step)
            }
        } else {
            String::new()
        };
        let val_attr = if !val_str.is_empty() {
            format!(" value=\"{}\"", crate::escape_html(&val_str))
        } else {
            String::new()
        };
        let disabled_attr = if node.disabled() { " disabled" } else { "" };
        if let Some(ref comments) = computed_value {
            self.html_buf.push_str(comments);
        }
        let bind_attr = if !state_k.is_empty() && computed_value.is_none() {
            format!(" {}=\"value:{}\"", ATTR_BIND, state_k)
        } else {
            "".to_string()
        };
        let range_end_key = node.slider_range_end_key().to_str().unwrap_or("");
        if !range_end_key.is_empty() {
            let min_dist = if node.has_slider_min_distance() {
                node.slider_min_distance().max(0.0)
            } else {
                0.0
            };
            self.html_buf.push_str("<div");
            self.html_buf.push_str(&id_attr);
            self.html_buf.push_str(" class=\"ae-range-slider\"");
            self.html_buf.push_str(&style_attr);
            if min_dist > 0.0 {
                self.html_buf.push_str(&format!(" data-ae-min-distance=\"{}\"", min_dist));
            }
            self.html_buf.push('>');
            // Start thumb ("Minimum")
            self.html_buf.push_str("<input type=\"range\" class=\"ae-range-thumb ae-range-start\" aria-label=\"Minimum\" min=\"");
            self.html_buf.push_str(&crate::escape_html(&min_str));
            self.html_buf.push_str("\" max=\"");
            self.html_buf.push_str(&crate::escape_html(&max_str));
            self.html_buf.push('"');
            self.html_buf.push_str(&step_attr);
            self.html_buf.push_str(&val_attr);
            self.html_buf.push_str(disabled_attr);
            self.html_buf.push_str(&bind_attr);
            self.html_buf.push_str(&action_attr);
            self.html_buf.push_str(" />");
            // End thumb ("Maximum")
            let end_bind = format!(" {}=\"value:{}\"", ATTR_BIND, crate::escape_html(range_end_key));
            self.html_buf.push_str("<input type=\"range\" class=\"ae-range-thumb ae-range-end\" aria-label=\"Maximum\" min=\"");
            self.html_buf.push_str(&crate::escape_html(&min_str));
            self.html_buf.push_str("\" max=\"");
            self.html_buf.push_str(&crate::escape_html(&max_str));
            self.html_buf.push('"');
            self.html_buf.push_str(&step_attr);
            self.html_buf.push_str(" value=\"");
            self.html_buf.push_str(&crate::escape_html(&max_str));
            self.html_buf.push('"');
            self.html_buf.push_str(disabled_attr);
            self.html_buf.push_str(&end_bind);
            self.html_buf.push_str(&action_attr);
            self.html_buf.push_str(" /></div>");
            return;
        }
        self.html_buf.push_str("<input type=\"range\" min=\"");
        self.html_buf.push_str(&crate::escape_html(&min_str));
        self.html_buf.push_str("\" max=\"");
        self.html_buf.push_str(&crate::escape_html(&max_str));
        self.html_buf.push('"');
        self.html_buf.push_str(&step_attr);
        let slot_start = self.html_buf.len();
        self.html_buf.push_str(&val_attr);
        let slot_end = self.html_buf.len();
        if self.in_root_html_buf && self.scope_context.is_none() && !slot_state_key.is_empty() {
            self.state_slots.push(crate::web::HtmlSlot {
                start: slot_start,
                end: slot_end,
                state_key: slot_state_key,
                kind: crate::web::HtmlSlotKind::InputValueAttr,
            });
        }
        self.html_buf.push_str(&id_attr);
        self.html_buf.push_str(&class_attr);
        self.html_buf.push_str(disabled_attr);
        self.html_buf.push_str(&style_attr);
        self.html_buf.push_str(&bind_attr);
        self.html_buf.push_str(&action_attr);
        self.html_buf.push_str(" />");
    }

    /// A picker (select).
    #[inline(never)]
    pub(in crate::html) fn emit_picker(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        if !classes.iter().any(|c| c == CLASS_SELECT) {
            classes.push(Cow::Borrowed(CLASS_SELECT));
        }
        let eff_variant = self.effective_variant(node);
        if eff_variant != layout_rust_proto::ComponentVariant::Unspecified {
            let v_str = match eff_variant {
                layout_rust_proto::ComponentVariant::Secondary => "secondary",
                layout_rust_proto::ComponentVariant::Outline => "outline",
                layout_rust_proto::ComponentVariant::Ghost => "ghost",
                layout_rust_proto::ComponentVariant::Destructive => "destructive",
                _ => "primary",
            };
            let v_cls = format!("{}-{}", CLASS_SELECT, v_str);
            if !classes.iter().any(|c| c == &v_cls) {
                classes.push(Cow::Owned(v_cls));
            }
        }
        let eff_size = self.effective_size(node);
        if eff_size != layout_rust_proto::ComponentSize::Unspecified {
            let s_str = match eff_size {
                layout_rust_proto::ComponentSize::Xs => "xs",
                layout_rust_proto::ComponentSize::Sm => "sm",
                layout_rust_proto::ComponentSize::Lg => "lg",
                layout_rust_proto::ComponentSize::Xl => "xl",
                _ => "md",
            };
            let s_cls = format!("{}-{}", CLASS_SELECT, s_str);
            if !classes.iter().any(|c| c == &s_cls) {
                classes.push(Cow::Owned(s_cls));
            }
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let mut select_extra_attrs = String::new();
        if node.disabled() {
            select_extra_attrs.push_str(" disabled");
        }
        if has_required_rule(&node) {
            select_extra_attrs.push_str(" required");
        }
        if node.allows_multiple_selection() {
            select_extra_attrs.push_str(" multiple");
        }
        for (k, v) in sorted_map_entries(node.html_passthrough()) {
            let key = k.to_str().unwrap_or("");
            match key {
                "name" => {
                    let s = literal_value_to_string(&v);
                    if !s.is_empty() && !action_attr.contains(" name=") {
                        select_extra_attrs
                            .push_str(&format!(" name=\"{}\"", crate::escape_html(&s)));
                    }
                }
                "size" => {
                    let s = literal_value_to_string(&v);
                    if !s.is_empty() {
                        select_extra_attrs
                            .push_str(&format!(" size=\"{}\"", crate::escape_html(&s)));
                    }
                }
                _ => {}
            }
        }
        let mut bind_attr = String::new();
        let mut bound_val: Option<String> = None;
        for b in node.state_bindings().iter() {
            if matches!(
                aether_style_kv::effective_binding_field(b),
                Some(
                    layout_rust_proto::BindingField::Value
                        | layout_rust_proto::BindingField::IsSelected
                        | layout_rust_proto::BindingField::InputStateKey
                )
            ) {
                let key = aether_style_kv::effective_binding_key(b);
                // `key` is the binding's name ("value"), not the state it reads.
                let state_key = crate::expr::find_proto_input_binding_key(&b.ast())
                    .unwrap_or_else(|| key.to_string());
                match self.computed_control_value_comments(node_id, &b.ast()) {
                    Some(comments) => {
                        self.html_buf.push_str(&comments);
                        bind_attr.clear();
                    }
                    None => {
                        bind_attr = format!(" {}=\"value:{}\"", ATTR_BIND, state_key);
                    }
                }
                if let Some(evaluated) = self.eval_expr(&b.ast()) {
                    if !evaluated.is_empty() {
                        bound_val = Some(evaluated);
                    }
                }
            }
        }
        self.html_buf.push_str(&format!(
            "<select{}{}{}{}{}{}>",
            id_attr, class_attr, select_extra_attrs, style_attr, bind_attr, action_attr
        ));
        let current_val =
            bound_val.unwrap_or_else(|| node.text_value().to_str().unwrap_or_default().to_string());

        if !node.select_options().is_empty() {
            // The typed list is flat and carries the group heading on
            // each choice, so a group boundary is a change of label
            // rather than a nesting level. Consecutive choices sharing
            // a heading are re-wrapped here.
            let mut current_group = String::new();
            for opt in node.select_options().iter() {
                let group = opt.group_label().to_str().unwrap_or("");
                if group != current_group {
                    if !current_group.is_empty() {
                        self.html_buf.push_str("</optgroup>");
                    }
                    if !group.is_empty() {
                        self.html_buf.push_str(&format!(
                            "<optgroup label=\"{}\">",
                            crate::escape_html(group)
                        ));
                    }
                    current_group = group.to_string();
                }
                let label = opt.label().to_str().unwrap_or("");
                let val = opt.value().to_str().unwrap_or("");
                let effective_val = if val.is_empty() { label } else { val };
                let disabled_attr = if opt.disabled() { " disabled" } else { "" };
                let selected_attr = if !current_val.is_empty() && current_val == effective_val {
                    " selected"
                } else {
                    ""
                };
                let val_attr = if !val.is_empty() {
                    format!(" value=\"{}\"", crate::escape_html(val))
                } else {
                    String::new()
                };
                self.html_buf.push_str(&format!(
                    "<option{}{}{}>{}</option>",
                    val_attr,
                    disabled_attr,
                    selected_attr,
                    crate::escape_html(label)
                ));
            }
            if !current_group.is_empty() {
                self.html_buf.push_str("</optgroup>");
            }
        }
        // Every producer moves `<option>` out of `children` and into
        // `select_options`, so a leftover option child means a producer
        // regressed. Skipping it here costs nothing and turns a visible
        // double-render into a silent no-op.
        let options_already_rendered = !node.select_options().is_empty();
        let prev_select_value =
            std::mem::replace(&mut self.current_select_value, Some(current_val.clone()));
        for child in node.children().iter() {
            if options_already_rendered
                && matches!(
                    child.semantic_tag(),
                    layout_rust_proto::SemanticTag::Option
                        | layout_rust_proto::SemanticTag::Optgroup
                )
            {
                continue;
            }
            self.visit_node_inplace(&child);
        }
        self.current_select_value = prev_select_value;
        self.html_buf.push_str("</select>");
    }

    /// A segmented control.
    pub(in crate::html) fn emit_segmented_control(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        if !classes.iter().any(|c| c == CLASS_SEGMENT) {
            classes.push(Cow::Borrowed(CLASS_SEGMENT));
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let mut state_key = String::new();
        let mut bound_val: Option<String> = None;
        let mut computed_value: Option<String> = None;
        for b in node.state_bindings().iter() {
            if matches!(
                aether_style_kv::effective_binding_field(b),
                Some(
                    layout_rust_proto::BindingField::Value
                        | layout_rust_proto::BindingField::IsSelected
                        | layout_rust_proto::BindingField::InputStateKey
                )
            ) {
                let key = aether_style_kv::effective_binding_key(b);
                state_key = crate::expr::find_proto_input_binding_key(&b.ast())
                    .unwrap_or_else(|| key.to_string());
                computed_value = self.computed_control_value_comments(node_id, &b.ast());
                if let Some(evaluated) = self.eval_expr(&b.ast()) {
                    if !evaluated.is_empty() {
                        bound_val = Some(evaluated);
                    }
                }
            }
        }
        if state_key.is_empty() && !node.input_state_key().is_empty() {
            state_key = node.input_state_key().to_str().unwrap_or("").to_string();
        }
        if let Some(ref comments) = computed_value {
            self.html_buf.push_str(comments);
        }
        let bind_attr = if !state_key.is_empty() && computed_value.is_none() {
            format!(" {}=\"value:{}\"", ATTR_BIND, state_key)
        } else {
            String::new()
        };
        let current_val = bound_val.unwrap_or_else(|| {
            let tv = node.text_value().to_str().unwrap_or_default();
            if !tv.is_empty() {
                tv.to_string()
            } else {
                node.component_props()
                    .get("selected")
                    .or_else(|| node.html_passthrough().get("selected"))
                    .or_else(|| node.component_props().get("value"))
                    .or_else(|| node.html_passthrough().get("value"))
                    .map(|v| literal_value_to_string(&v))
                    .unwrap_or_default()
            }
        });
        let data_val_attr = if !current_val.is_empty() {
            format!(" data-value=\"{}\"", crate::escape_html(&current_val))
        } else {
            String::new()
        };
        self.html_buf.push_str(&format!(
            "<div role=\"radiogroup\"{}{}{}{}{}{}>",
            id_attr, class_attr, data_val_attr, style_attr, bind_attr, action_attr
        ));
        for opt in node.select_options().iter() {
            let label = opt.label().to_str().unwrap_or("");
            let val = opt.value().to_str().unwrap_or("");
            let effective_val = if val.is_empty() { label } else { val };
            let is_selected = !current_val.is_empty() && current_val == effective_val;
            let checked_attr = if is_selected {
                " aria-checked=\"true\" data-selected=\"true\""
            } else {
                " aria-checked=\"false\""
            };
            let disabled_attr = if opt.disabled() { " disabled" } else { "" };
            self.html_buf.push_str(&format!(
                "<button type=\"button\" role=\"radio\" class=\"{}\" data-value=\"{}\"{}{}>{}</button>",
                CLASS_SEGMENT_BTN,
                crate::escape_html(effective_val),
                checked_attr,
                disabled_attr,
                crate::escape_html(label)
            ));
        }
        for child in node.children().iter() {
            self.visit_node_inplace(&child);
        }
        self.html_buf.push_str("</div>");
    }
}
