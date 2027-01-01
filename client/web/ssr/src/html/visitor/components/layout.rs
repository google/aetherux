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

//! Layout containers, and the generic element for every other kind.

use super::super::*;

impl<'a> SinglePassVisitor<'a> {
    /// A stack.
    #[inline(never)]
    pub(in crate::html) fn emit_stack(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, inline_styles, action_attr, nav_target, id_attr, .. } = frame;
        // A table part keeps its table layout: `.ae-stack` is
        // `display: flex`, which would turn `<table>` / `<tr>` into
        // flex boxes whose columns no longer line up.
        if !is_table_part_tag(node.semantic_tag()) {
            if !classes.iter().any(|c| c == CLASS_STACK) {
                classes.push(Cow::Borrowed(CLASS_STACK));
            }
            let is_horiz = crate::is_horizontal_direction(node);
            let dir = if is_horiz { CLASS_ROW } else { CLASS_COL };
            if !classes.iter().any(|c| c == dir) {
                classes.push(Cow::Borrowed(dir));
            }
        } else if node.semantic_tag() == layout_rust_proto::SemanticTag::Table
            && node.class_selectors().is_empty()
        {
            // Aether's default table look (`.ae-table` in the
            // framework components) is for a table its author did not
            // style: one with a class keeps the author's look alone.
            classes.push(Cow::Borrowed(CLASS_TABLE));
        }

        let sem_tag_opt = semantic_tag_to_html(node.semantic_tag());
        let tag = if let Some(stag) = sem_tag_opt {
            stag
        } else if nav_target.is_some() || !node.url().is_empty() {
            "a"
        } else {
            "div"
        };

        let tag = if tag == "div" && (nav_target.is_some() || !node.url().is_empty()) {
            "a"
        } else {
            tag
        };

        let is_details = tag == "details";
        let is_progress = tag == "progress";
        let is_meter = tag == "meter";
        let is_table = tag == "table";
        let is_th = tag == "th";
        let is_td = tag == "td";
        let is_colgroup = tag == "colgroup";
        let is_col = tag == "col";

        let filtered_classes: Vec<&str> = classes.iter().map(|s| s.as_ref()).collect();
        let class_attr = if !filtered_classes.is_empty() {
            format_class_attr(filtered_classes)
        } else {
            "".to_string()
        };
        let href_attr = if let Some(ref target) = nav_target {
            url_attr("href", target)
        } else if !node.url().is_empty() {
            url_attr("href", node.url().to_str().unwrap_or(""))
        } else {
            let mut bound_href = None;
            let mut href_read = None;
            for b in node.state_bindings().iter() {
                let k = aether_style_kv::effective_binding_key(b);
                if aether_style_kv::effective_binding_field(b)
                    == Some(layout_rust_proto::BindingField::Url)
                    || k == "to"
                {
                    let (val, read) = self.eval_expr_read(&b.ast());
                    if let Some(val) = val {
                        if !val.is_empty() {
                            bound_href = Some(val);
                            href_read = read;
                            break;
                        }
                    }
                }
            }
            if let Some(h) = bound_href {
                self.slot_attr("href", href_read, &h, SlotEscape::Url)
            } else if let Some(custom_h) = node
                .html_passthrough()
                .get("href")
                .or_else(|| node.html_passthrough().get("url"))
                .or_else(|| node.html_passthrough().get("to"))
            {
                let s = literal_value_to_string(&custom_h);
                if !s.is_empty() {
                    url_attr("href", &s)
                } else {
                    "".to_string()
                }
            } else {
                "".to_string()
            }
        };
        let mut table_attrs = String::new();
        if is_table {
            for (k, v) in sorted_map_entries(node.html_passthrough())
                .into_iter()
                .chain(sorted_map_entries(node.component_props()))
            {
                let key = k.to_str().unwrap_or("");
                match key {
                    "border" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            table_attrs
                                .push_str(&format!(" border=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    "cellspacing" | "cellSpacing" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            table_attrs
                                .push_str(&format!(" cellspacing=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    "cellpadding" | "cellPadding" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            table_attrs
                                .push_str(&format!(" cellpadding=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    "summary" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            table_attrs
                                .push_str(&format!(" summary=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    _ => {}
                }
            }
        } else if is_th || is_td {
            if node.has_table_cell() {
                let tc = node.table_cell();
                if tc.column_span() > 0 {
                    table_attrs.push_str(&format!(" colspan=\"{}\"", tc.column_span()));
                }
                if tc.row_span() > 0 {
                    table_attrs.push_str(&format!(" rowspan=\"{}\"", tc.row_span()));
                }
                match tc.scope() {
                    layout_rust_proto::TableHeaderScope::Row => {
                        table_attrs.push_str(" scope=\"row\"")
                    }
                    layout_rust_proto::TableHeaderScope::Col => {
                        table_attrs.push_str(" scope=\"col\"")
                    }
                    layout_rust_proto::TableHeaderScope::RowGroup => {
                        table_attrs.push_str(" scope=\"rowgroup\"")
                    }
                    layout_rust_proto::TableHeaderScope::ColGroup => {
                        table_attrs.push_str(" scope=\"colgroup\"")
                    }
                    _ => {}
                }
                if !tc.header_ids().is_empty() {
                    let ids: Vec<&str> =
                        tc.header_ids().iter().map(|s| s.to_str().unwrap_or("")).collect();
                    table_attrs
                        .push_str(&format!(" headers=\"{}\"", crate::escape_html(&ids.join(" "))));
                }
                if !tc.abbreviation().is_empty() {
                    table_attrs.push_str(&format!(
                        " abbr=\"{}\"",
                        crate::escape_html(tc.abbreviation().to_str().unwrap_or(""))
                    ));
                }
            }
        } else if is_colgroup || is_col {
            for (k, v) in sorted_map_entries(node.html_passthrough())
                .into_iter()
                .chain(sorted_map_entries(node.component_props()))
            {
                let key = k.to_str().unwrap_or("");
                match key {
                    "span" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            table_attrs.push_str(&format!(" span=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    "width" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            table_attrs.push_str(&format!(" width=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    _ => {}
                }
            }
        }
        let widget_attrs = if is_details {
            let mut a = String::new();
            if node.details_open() {
                a.push_str(" open");
            }
            a
        } else if is_progress {
            let mut a = String::new();
            if node.has_progress_value() {
                a.push_str(&format!(" value=\"{}\"", node.progress_value()));
            } else if let Some(v) = node.html_passthrough().get("value") {
                let s = literal_value_to_string(&v);
                if !s.is_empty() {
                    a.push_str(&format!(" value=\"{}\"", crate::escape_html(&s)));
                }
            } else if !node.text_value().is_empty() {
                a.push_str(&format!(
                    " value=\"{}\"",
                    crate::escape_html(node.text_value().to_str().unwrap_or(""))
                ));
            }
            if node.has_max_value() {
                a.push_str(&format!(
                    " max=\"{}\"",
                    crate::escape_html(&value_bound_to_string(&node.max_value()))
                ));
            }
            a
        } else if is_meter {
            let mut a = String::new();
            if node.has_progress_value() {
                a.push_str(&format!(" value=\"{}\"", node.progress_value()));
            } else if let Some(v) = node.html_passthrough().get("value") {
                let s = literal_value_to_string(&v);
                if !s.is_empty() {
                    a.push_str(&format!(" value=\"{}\"", crate::escape_html(&s)));
                }
            } else if !node.text_value().is_empty() {
                a.push_str(&format!(
                    " value=\"{}\"",
                    crate::escape_html(node.text_value().to_str().unwrap_or(""))
                ));
            }
            if node.has_min_value() {
                a.push_str(&format!(
                    " min=\"{}\"",
                    crate::escape_html(&value_bound_to_string(&node.min_value()))
                ));
            }
            if node.has_max_value() {
                a.push_str(&format!(
                    " max=\"{}\"",
                    crate::escape_html(&value_bound_to_string(&node.max_value()))
                ));
            }
            append_meter_threshold_attrs(node, &mut a);
            a
        } else {
            String::new()
        };
        let style_attr = format_style_attr(&inline_styles);
        self.html_buf.push('<');
        self.html_buf.push_str(tag);
        self.html_buf.push_str(&id_attr);
        self.html_buf.push_str(&class_attr);
        self.html_buf.push_str(&href_attr);
        self.html_buf.push_str(&table_attrs);
        self.html_buf.push_str(&widget_attrs);
        self.html_buf.push_str(&style_attr);
        self.html_buf.push_str(&action_attr);
        self.html_buf.push('>');
        for child in node.children().iter() {
            self.visit_node_inplace(&child);
        }
        self.html_buf.push_str("</");
        self.html_buf.push_str(tag);
        self.html_buf.push('>');
    }

    /// A box (a semantic element or a plain container).
    #[inline(never)]
    pub(in crate::html) fn emit_box(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame {
            mut classes,
            action_attr,
            nav_target,
            id_attr,
            style_attr,
            resolved_base,
            ..
        } = frame;
        let sem_tag_opt = semantic_tag_to_html(node.semantic_tag());
        let tag = if let Some(stag) = sem_tag_opt {
            stag
        } else if node.a11y_role() == "form" {
            "form"
        } else if nav_target.is_some() || !node.url().is_empty() {
            "a"
        } else {
            "div"
        };

        // A `<div>`, including a `BOX` that only became an `<a>` because
        // it links somewhere, is the `.ae-box` overlay; block-layout
        // semantic tags are `.ae-block` (README.md §7 of the layout
        // solver). Other tags keep their HTML layout.
        // A plain `<div>` with no authored `display` is a block too: its children stack, as
        // in the browser's block flow. `<Box>` (no semantic tag) keeps the overlay. Mirrors
        // `kind_of_with` in `core/src/computed.rs`.
        let plain_div_block =
            resolved_base.display().is_unset() && crate::html::tags::is_plain_block_div(node);
        let layout_class = if is_block_layout_tag(node.semantic_tag()) || plain_div_block {
            Some(CLASS_BLOCK)
        } else if tag == "div" || (sem_tag_opt.is_none() && tag == "a") {
            Some(CLASS_BOX)
        } else {
            None
        };

        let tag = if tag == "div" && (nav_target.is_some() || !node.url().is_empty()) {
            "a"
        } else {
            tag
        };

        let is_table = tag == "table";
        let is_th = tag == "th";
        let is_td = tag == "td";
        let is_colgroup = tag == "colgroup";
        let is_col = tag == "col";
        let is_details = tag == "details";
        let is_progress = tag == "progress";
        let is_meter = tag == "meter";
        let is_fieldset = tag == "fieldset";
        let is_optgroup = tag == "optgroup";
        let is_label = tag == "label";
        let is_hr = tag == "hr";
        let is_form = tag == "form";

        if let Some(layout_class) = layout_class {
            if !classes.iter().any(|c| c == CLASS_BOX || c == CLASS_STACK || c == CLASS_BLOCK) {
                classes.push(Cow::Borrowed(layout_class));
            }
        }
        let filtered_classes: Vec<&str> = classes.iter().map(|s| s.as_ref()).collect();
        let class_attr = if !filtered_classes.is_empty() {
            format_class_attr(filtered_classes)
        } else {
            "".to_string()
        };
        let href_attr = if let Some(ref target) = nav_target {
            url_attr("href", target)
        } else if !node.url().is_empty() {
            url_attr("href", node.url().to_str().unwrap_or(""))
        } else {
            let mut bound_href = None;
            let mut href_read = None;
            for b in node.state_bindings().iter() {
                let k = aether_style_kv::effective_binding_key(b);
                if aether_style_kv::effective_binding_field(b)
                    == Some(layout_rust_proto::BindingField::Url)
                    || k == "to"
                {
                    let (val, read) = self.eval_expr_read(&b.ast());
                    if let Some(val) = val {
                        if !val.is_empty() {
                            bound_href = Some(val);
                            href_read = read;
                            break;
                        }
                    }
                }
            }
            if let Some(h) = bound_href {
                self.slot_attr("href", href_read, &h, SlotEscape::Url)
            } else if let Some(custom_h) = node
                .html_passthrough()
                .get("href")
                .or_else(|| node.html_passthrough().get("url"))
                .or_else(|| node.html_passthrough().get("to"))
            {
                let s = literal_value_to_string(&custom_h);
                if !s.is_empty() {
                    url_attr("href", &s)
                } else {
                    "".to_string()
                }
            } else {
                "".to_string()
            }
        };
        let form_attrs = if is_form {
            let mut attrs = String::new();
            for (k, v) in sorted_map_entries(node.html_passthrough())
                .into_iter()
                .chain(sorted_map_entries(node.component_props()))
            {
                let key = k.to_str().unwrap_or("");
                match key {
                    "action" => {
                        if v.has_string_value() {
                            attrs.push_str(&url_attr(
                                "action",
                                v.string_value().to_str().unwrap_or(""),
                            ));
                        }
                    }
                    "method" => {
                        if v.has_string_value() {
                            attrs.push_str(&format!(
                                " method=\"{}\"",
                                crate::escape_html(v.string_value().to_str().unwrap_or(""))
                            ));
                        }
                    }
                    "encType" | "enctype" => {
                        if v.has_string_value() {
                            attrs.push_str(&format!(
                                " enctype=\"{}\"",
                                crate::escape_html(v.string_value().to_str().unwrap_or(""))
                            ));
                        }
                    }
                    "autoComplete" | "autocomplete" => {
                        if v.has_string_value() {
                            attrs.push_str(&format!(
                                " autocomplete=\"{}\"",
                                crate::escape_html(v.string_value().to_str().unwrap_or(""))
                            ));
                        }
                    }
                    "noValidate" | "novalidate" => {
                        let is_novalidate = if v.has_bool_value() {
                            v.bool_value()
                        } else if v.has_string_value() {
                            v.string_value().to_str().unwrap_or("") == "true"
                        } else {
                            false
                        };
                        if is_novalidate {
                            attrs.push_str(" novalidate");
                        }
                    }
                    _ => {}
                }
            }
            if let Some(enc) = form_enc_type_to_html(node.form_enc_type()) {
                if !attrs.contains(" enctype=") {
                    attrs.push_str(&format!(" enctype=\"{}\"", enc));
                }
            }
            attrs
        } else {
            String::new()
        };
        let elem_box_attrs = if is_fieldset {
            let mut a = String::new();
            if node.disabled() {
                a.push_str(" disabled");
            }
            // `name` is emitted from the typed `form_field_name` in the
            // shared attribute block, which lands on this same tag.
            a
        } else if is_optgroup {
            let mut a = String::new();
            let lbl_str = if !node.label().is_empty() {
                node.label().to_str().unwrap_or("").to_string()
            } else if let Some(lbl_v) = node.html_passthrough().get("label") {
                literal_value_to_string(&lbl_v)
            } else {
                String::new()
            };
            if !lbl_str.is_empty() {
                a.push_str(&format!(" label=\"{}\"", crate::escape_html(&lbl_str)));
            }
            if node.disabled() {
                a.push_str(" disabled");
            }
            a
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
        let table_attrs = if is_table {
            let mut a = String::new();
            for (k, v) in sorted_map_entries(node.html_passthrough())
                .into_iter()
                .chain(sorted_map_entries(node.component_props()))
            {
                let key = k.to_str().unwrap_or("");
                match key {
                    "border" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            a.push_str(&format!(" border=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    "cellspacing" | "cellSpacing" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            a.push_str(&format!(" cellspacing=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    "cellpadding" | "cellPadding" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            a.push_str(&format!(" cellpadding=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    "summary" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            a.push_str(&format!(" summary=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    _ => {}
                }
            }
            a
        } else if is_th || is_td {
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
        } else if is_colgroup || is_col {
            let mut a = String::new();
            for (k, v) in sorted_map_entries(node.html_passthrough())
                .into_iter()
                .chain(sorted_map_entries(node.component_props()))
            {
                let key = k.to_str().unwrap_or("");
                match key {
                    "span" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            a.push_str(&format!(" span=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    "width" => {
                        let s = literal_value_to_string(&v);
                        if !s.is_empty() {
                            a.push_str(&format!(" width=\"{}\"", crate::escape_html(&s)));
                        }
                    }
                    _ => {}
                }
            }
            a
        } else {
            String::new()
        };
        let widget_attrs = if is_details {
            let mut a = String::new();
            if node.details_open() {
                a.push_str(" open");
            }
            a
        } else if is_progress {
            let mut a = String::new();
            if node.has_progress_value() {
                a.push_str(&format!(" value=\"{}\"", node.progress_value()));
            }
            if node.has_max_value() {
                a.push_str(&format!(
                    " max=\"{}\"",
                    crate::escape_html(&value_bound_to_string(&node.max_value()))
                ));
            }
            a
        } else if is_meter {
            let mut a = String::new();
            if node.has_progress_value() {
                a.push_str(&format!(" value=\"{}\"", node.progress_value()));
            }
            if node.has_min_value() {
                a.push_str(&format!(
                    " min=\"{}\"",
                    crate::escape_html(&value_bound_to_string(&node.min_value()))
                ));
            }
            if node.has_max_value() {
                a.push_str(&format!(
                    " max=\"{}\"",
                    crate::escape_html(&value_bound_to_string(&node.max_value()))
                ));
            }
            append_meter_threshold_attrs(node, &mut a);
            a
        } else {
            String::new()
        };
        if is_hr {
            self.html_buf
                .push_str(&format!("<hr{}{}{}{} />", id_attr, class_attr, style_attr, action_attr));
        } else if is_col {
            self.html_buf.push_str(&format!(
                "<col{}{}{}{}{} />",
                id_attr, class_attr, table_attrs, style_attr, action_attr
            ));
        } else {
            self.html_buf.push('<');
            self.html_buf.push_str(tag);
            self.html_buf.push_str(&id_attr);
            self.html_buf.push_str(&class_attr);
            self.html_buf.push_str(&href_attr);
            self.html_buf.push_str(&form_attrs);
            self.html_buf.push_str(&elem_box_attrs);
            self.html_buf.push_str(&table_attrs);
            self.html_buf.push_str(&widget_attrs);
            self.html_buf.push_str(&style_attr);
            self.html_buf.push_str(&action_attr);
            self.html_buf.push('>');
            for child in node.children().iter() {
                self.visit_node_inplace(&child);
            }
            self.emit_primary_action_slot_if_any(node);
            self.html_buf.push_str("</");
            self.html_buf.push_str(tag);
            self.html_buf.push('>');
        }
    }

    /// A scroll view.
    #[inline(never)]
    pub(in crate::html) fn emit_scroll_view(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, mut inline_styles, action_attr, id_attr, style_attr, .. } =
            frame;
        let frame_inline_len = inline_styles.len();
        if !classes.iter().any(|c| c == CLASS_SCROLL) {
            classes.push(Cow::Borrowed(CLASS_SCROLL));
        }
        let is_horiz = crate::is_horizontal_direction(node);
        let dir = if is_horiz { CLASS_ROW } else { CLASS_COL };
        if !classes.iter().any(|c| c == dir) {
            classes.push(Cow::Borrowed(dir));
        }
        let mut scroll_attrs = String::new();
        // `ae-end-reached` is stamped by the typed `onEndReached` arm
        // above (it lives in `action_attr`); only the scroll tuning
        // attributes are emitted here.
        if node.scroll_end_reached_threshold() > 0.0 {
            scroll_attrs.push_str(&format!(
                " {}=\"{}\"",
                ATTR_THRESHOLD,
                node.scroll_end_reached_threshold()
            ));
        }
        if !node.scroll_is_loading_key().is_empty() {
            scroll_attrs.push_str(&format!(
                " {}=\"{}\"",
                ATTR_LOADING_KEY,
                crate::escape_html(node.scroll_is_loading_key().to_str().unwrap_or(""))
            ));
        }

        if node.scroll_virtualized() {
            scroll_attrs.push_str(&format!(" {}=\"true\"", ATTR_VIRTUAL));
        }
        if node.scroll_item_height() > 0 {
            scroll_attrs.push_str(&format!(
                " {}=\"{}\"",
                ATTR_ROW_HEIGHT,
                node.scroll_item_height()
            ));
        }
        if node.scroll_overscan_count() > 0 {
            scroll_attrs.push_str(&format!(
                " {}=\"{}\"",
                ATTR_OVERSCAN,
                node.scroll_overscan_count()
            ));
        }
        // Scroll primitives (STATE_SEMANTICS.md §13): snap and fade are
        // CSS (`aether.web.css`), the active item is the runtime's.
        let snap = match i32::from(node.scroll_snap_mode()) {
            1 => "start",
            2 => "center",
            3 => "end",
            _ => "",
        };
        if !snap.is_empty() {
            scroll_attrs.push_str(&format!(" {}=\"{}\"", ATTR_SNAP, snap));
            if i32::from(node.scroll_snap_deceleration()) == 1 {
                scroll_attrs.push_str(&format!(" {}", ATTR_SNAP_FREE));
            }
        }
        let fade_s = node.scroll_fade_start_dp();
        let fade_e = node.scroll_fade_end_dp();
        let fade_vars = if fade_s > 0.0 || fade_e > 0.0 {
            scroll_attrs.push_str(&format!(" {}", ATTR_FADE));
            Some(format!("--ae-fade-s: {}px; --ae-fade-e: {}px", fade_s.max(0.0), fade_e.max(0.0)))
        } else {
            None
        };
        let active_key = node.scroll_active_item_state_key();
        if !active_key.is_empty() {
            scroll_attrs.push_str(&format!(
                " {}=\"{}\"",
                ATTR_ACTIVE_KEY,
                crate::escape_html(active_key.to_str().unwrap_or(""))
            ));
        }
        // Scroll-linked state (STATE_SEMANTICS.md §13), written by `scroll_views.ts`.
        for (attr, key) in [
            (ATTR_SCROLL_OFFSET_KEY, node.scroll_offset_key()),
            (ATTR_SCROLL_PROGRESS_KEY, node.scroll_progress_key()),
        ] {
            if !key.is_empty() {
                scroll_attrs.push_str(&format!(
                    " {}=\"{}\"",
                    attr,
                    crate::escape_html(key.to_str().unwrap_or(""))
                ));
            }
        }
        // Its named scroll timelines, for scroll-driven animations of the keys' consumers
        // (`scroll_timeline`); ignored where unsupported.
        let keys = [
            node.scroll_offset_key().to_str().unwrap_or(""),
            node.scroll_progress_key().to_str().unwrap_or(""),
        ];
        if let Some(style) =
            crate::html::scroll_timeline::scroll_view_timeline_style(&keys, self.scroll_timelines)
        {
            inline_styles.push(style);
        }
        // Collapsing header (STATE_SEMANTICS.md §13): the first child becomes a
        // sticky app bar (`emit_collapsing_header`); the runtime writes the
        // collapsed fraction and snaps.
        let container = self.collapsing_scroll.take().filter(|_| !is_horiz);
        let header = container.map(|c| (c.children().iter().next(), c.collapsing_header()));
        if let Some((_, cfg)) = &header {
            let snap = !cfg.has_snap() || cfg.snap();
            scroll_attrs.push_str(&format!(
                " {}=\"{}\"",
                ATTR_COLLAPSING_HEADER,
                crate::escape_html(
                    &serde_json::json!({
                        "b": collapse_behavior(cfg),
                        "k": cfg.collapsed_fraction_key().to_str().unwrap_or(""),
                        "s": snap,
                    })
                    .to_string()
                )
            ));
        }
        if node.has_disable_nested_scroll() && node.disable_nested_scroll() {
            inline_styles.push("overscroll-behavior: contain".to_string());
        } else {
            match i32::from(node.scroll_overscroll_mode()) {
                1 => inline_styles.push("overscroll-behavior: none".to_string()),
                2 | 3 => inline_styles.push("overscroll-behavior: auto".to_string()),
                _ => {}
            }
        }
        if node.has_safe_area_scroll_insets() && node.safe_area_scroll_insets() {
            scroll_attrs.push_str(" data-safe-area-scroll-insets=\"true\"");
        }
        if node.has_initial_scroll_x() {
            scroll_attrs
                .push_str(&format!(" data-initial-scroll-x=\"{}\"", node.initial_scroll_x()));
        }
        if node.has_initial_scroll_y() {
            scroll_attrs
                .push_str(&format!(" data-initial-scroll-y=\"{}\"", node.initial_scroll_y()));
        }
        if node.scroll_refreshing() {
            scroll_attrs.push_str(&format!(" {}=\"true\"", ATTR_REFRESHING));
        }

        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        // `scroll_item_height` is a fixed row size on every platform
        // (layout_solver README §7 rule 13): `:where(.ae-scroll
        // [ae-row-height]) > *` reads it from this variable.
        let row_var = (node.scroll_item_height() > 0)
            .then(|| format!("--ae-row-height: {}px", node.scroll_item_height()));
        // Re-rendered when this arm added declarations (scroll timelines, overscroll) or
        // variables.
        let style_attr = if row_var.is_some()
            || fade_vars.is_some()
            || inline_styles.len() != frame_inline_len
        {
            format_style_attr(
                inline_styles
                    .iter()
                    .map(|s| s.as_ref())
                    .chain(row_var.as_deref())
                    .chain(fade_vars.as_deref()),
            )
        } else {
            style_attr
        };
        self.html_buf.push_str(&format!(
            "<div{}{}{}{}{}>",
            id_attr, class_attr, scroll_attrs, style_attr, action_attr
        ));
        // Lazy scrolling: the shared planner decides, as on mobile,
        // and the spliced repeaters of a lazy plan render a window of
        // rows that the `virtual_list` plugin grows. Rows of a
        // repeater are rendered from item scope, never planned.
        let mut added_windows = Vec::new();
        if self.scope_context.is_none() {
            let windows = crate::lazy_scroll::windowed_repeaters(
                *node,
                self.state_val,
                &self.render_options,
                self.vertical_scroll_depth > 0,
                Some(&self.frozen_registry.web_styles().index),
            );
            for (range_id, window) in windows {
                if !self.windowed_repeaters.contains_key(&range_id) {
                    self.windowed_repeaters.insert(range_id.clone(), window);
                    added_windows.push(range_id);
                }
            }
        }
        self.scroll_view_depth += 1;
        if !is_horiz {
            self.vertical_scroll_depth += 1;
        }
        if let Some((Some(h), cfg)) = &header {
            self.emit_collapsing_header(h, cfg);
        }
        for child in node.children().iter() {
            self.visit_node_inplace(&child);
        }
        if !is_horiz {
            self.vertical_scroll_depth -= 1;
        }
        self.scroll_view_depth -= 1;
        for range_id in added_windows {
            self.windowed_repeaters.remove(&range_id);
        }
        self.html_buf.push_str("</div>");
    }

    /// A scroll view's collapsing header (STATE_SEMANTICS.md §13): the header
    /// node's title (its first child, or the node itself when it is a TEXT) and
    /// actions (its other children) in the platform app bar's structure. The
    /// stylesheet sizes it per platform family and makes it `position: sticky`
    /// with a negative `top`, so it collapses with the scroll without script.
    fn emit_collapsing_header(
        &mut self,
        header: &layout_rust_proto::UINodeView<'a>,
        cfg: &layout_rust_proto::CollapsingHeaderView<'_>,
    ) {
        let variant = match i32::from(cfg.variant()) {
            2 => "medium",
            3 => "small",
            _ => "large",
        };
        let behavior = match collapse_behavior(cfg) {
            2 => "enter",
            3 => "pinned",
            _ => "exit",
        };
        let leaf = header.children().is_empty();
        let has_leading = cfg.leading() && header.children().len() >= 2;
        let leading = if has_leading { header.children().iter().next() } else { None };
        let title_idx = usize::from(has_leading);
        let actions_skip = if has_leading { 2 } else { 1 };
        let title = if leaf { Some(*header) } else { header.children().iter().nth(title_idx) };
        let id = header.id().to_str().unwrap_or("");
        let id_attr = if id.is_empty() {
            String::new()
        } else {
            format!(" id=\"{}\"", crate::escape_html(id))
        };
        self.html_buf.push_str(&format!(
            "<header{id_attr} class=\"ae-ch ae-ch-{variant} ae-ch-{behavior}\">"
        ));
        let open_title = "<div class=\"ae-ch-title\" role=\"heading\" aria-level=\"1\">";
        self.html_buf.push_str("<div class=\"ae-ch-bar\">");
        if let Some(l) = &leading {
            self.html_buf.push_str("<div class=\"ae-ch-leading\">");
            self.visit_node_inplace(l);
            self.html_buf.push_str("</div>");
        }
        if variant == "small" {
            self.html_buf.push_str(open_title);
            if let Some(t) = &title {
                self.visit_node_inplace(t);
            }
            self.html_buf.push_str("</div>");
        } else {
            // The toolbar-size title that fades in as the header collapses: a
            // copy for sighted users only (the runtime keeps its text current).
            let text = title.map(|t| t.text_value().to_str().unwrap_or("").to_string());
            self.html_buf.push_str(&format!(
                "<span class=\"ae-ch-inline\" aria-hidden=\"true\">{}</span>",
                crate::escape_html(text.as_deref().unwrap_or(""))
            ));
        }
        self.html_buf.push_str("<div class=\"ae-ch-actions\">");
        if !leaf {
            for action in header.children().iter().skip(actions_skip) {
                self.visit_node_inplace(&action);
            }
        }
        self.html_buf.push_str("</div></div>");
        if variant != "small" {
            self.html_buf.push_str(open_title);
            if let Some(t) = &title {
                self.visit_node_inplace(t);
            }
            self.html_buf.push_str("</div>");
        }
        self.html_buf.push_str("</header>");
    }

    /// Every other kind: AppBar, DialogActions, custom and named components.
    #[inline(never)]
    pub(in crate::html) fn emit_generic(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        kind: Kind<'a>,
        node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { classes, inline_styles, action_attr, id_attr, style_attr, .. } = frame;
        // A component rendered by name (its name is the native-view registry key) and the
        // `AppBar` / `DialogActions` rows.
        let name = if let Kind::Named(name) = kind { name } else { "" };
        // A package that blocks untrusted routes renders its fallback (the node's
        // `FALLBACK` child, below) there, as on Android and iOS (native_views/README.md §6).
        let cap_policy = crate::native_views::native_view_capability_policy(name);
        let untrusted_blocked = !self.is_trusted
            && (crate::native_views::blocks_untrusted_routes(name)
                || cap_policy.as_ref().is_some_and(|p| p.untrusted_blocked));
        let rendered_native = if crate::native_views::has_native_view_template(name)
            && !untrusted_blocked
        {
            let mut attrs_map = std::collections::HashMap::new();
            if !node_id.is_empty() {
                attrs_map.insert("id".to_string(), node_id.to_string());
            }
            if !classes.is_empty() {
                let class_joined = classes.iter().map(|s| s.as_ref()).collect::<Vec<_>>().join(" ");
                attrs_map.insert("class".to_string(), crate::escape_html(&class_joined));
            }
            if !inline_styles.is_empty() {
                let style_joined = inline_styles.join("; ");
                attrs_map.insert("style".to_string(), crate::escape_html(&style_joined));
            }
            // Template values land in attribute (or text) context: escape them.
            // Only `children` (rendered HTML) is inserted raw.
            for (k, v) in sorted_map_entries(node.component_props())
                .into_iter()
                .chain(sorted_map_entries(node.html_passthrough()))
            {
                let key = k.to_str().unwrap_or("");
                if key == "children"
                    || key == "fallback"
                    || crate::native_views::is_reserved_capability_attr(key)
                {
                    continue;
                }
                let val_str = literal_value_to_string(&v);
                if !self.is_trusted {
                    if let Some(ref policy) = cap_policy {
                        if !policy.missing_capabilities_for_prop(key).is_empty()
                            || policy.missing_capability_for_prop_value(key, &val_str).is_some()
                        {
                            continue;
                        }
                    }
                }
                attrs_map.insert(key.to_string(), crate::escape_html(&val_str));
            }
            // Bound props (native_views/README.md §6.1): the first frame's value, and an
            // `ae-attr` binding per dependency so the runtime rewrites the element's
            // attribute (named like the prop) when it changes.
            if node.has_media_session() {
                attrs_map.insert("mediaSession".to_string(), "true".to_string());
                let meta = node.media_session();
                let title = meta.title().to_str().unwrap_or("");
                if !title.is_empty() {
                    attrs_map.insert("mediaSessionTitle".to_string(), crate::escape_html(title));
                }
                let artist = meta.artist().to_str().unwrap_or("");
                if !artist.is_empty() {
                    attrs_map.insert("mediaSessionArtist".to_string(), crate::escape_html(artist));
                }
                let album = meta.album().to_str().unwrap_or("");
                if !album.is_empty() {
                    attrs_map.insert("mediaSessionAlbum".to_string(), crate::escape_html(album));
                }
                let artwork = meta.artwork_url().to_str().unwrap_or("");
                if !artwork.is_empty() {
                    let safe = crate::safe_image_url(artwork);
                    if !safe.is_empty() {
                        attrs_map
                            .insert("mediaSessionArtwork".to_string(), crate::escape_html(&safe));
                    }
                }
                let dur = meta.duration_seconds();
                if dur.is_finite() && dur > 0.0 {
                    attrs_map.insert("mediaSessionDuration".to_string(), dur.to_string());
                }
            }
            if node.media_background() == layout_rust_proto::MediaBackgroundPolicy::Audio {
                attrs_map.insert("background".to_string(), "audio".to_string());
            }
            match node.media_pip() {
                layout_rust_proto::MediaPipPolicy::Manual => {
                    attrs_map.insert("pip".to_string(), "manual".to_string());
                    attrs_map.entry("pipEnabled".to_string()).or_insert_with(|| "true".to_string());
                }
                layout_rust_proto::MediaPipPolicy::Auto => {
                    attrs_map.insert("pip".to_string(), "auto".to_string());
                    attrs_map.entry("pipEnabled".to_string()).or_insert_with(|| "true".to_string());
                }
                _ => {}
            }
            if node.media_remote_playback()
                && (self.is_trusted
                    || cap_policy.as_ref().map_or(true, |p| {
                        p.missing_capabilities_for_prop("remotePlayback").is_empty()
                    }))
            {
                attrs_map.insert("remotePlayback".to_string(), "true".to_string());
            }
            let mut native_bindings = Vec::new();
            for b in node.state_bindings().iter() {
                let key = aether_style_kv::effective_binding_key(b);
                if key.is_empty()
                    || key == "children"
                    || key == "fallback"
                    || key == "id"
                    || crate::native_views::is_reserved_capability_attr(&key)
                {
                    continue;
                }
                if !self.is_trusted {
                    if let Some(ref policy) = cap_policy {
                        if !policy.missing_capabilities_for_prop(&key).is_empty() {
                            continue;
                        }
                    }
                }
                let (evaluated, read) = self.eval_expr_read(&b.ast());
                if !self.is_trusted {
                    if let (Some(ref policy), Some(ref eval_val)) = (&cap_policy, &evaluated) {
                        if policy.missing_capability_for_prop_value(&key, eval_val).is_some() {
                            continue;
                        }
                    }
                }
                if let Some(field) = key.strip_prefix("mediaSession.") {
                    if let Some(evaluated) = evaluated {
                        let attr_key = match field {
                            "title" => "mediaSessionTitle",
                            "artist" => "mediaSessionArtist",
                            "album" => "mediaSessionAlbum",
                            "artwork" => "mediaSessionArtwork",
                            "duration" => "mediaSessionDuration",
                            _ => "",
                        };
                        if !attr_key.is_empty() {
                            attrs_map.insert(
                                attr_key.to_string(),
                                self.slot_value(read, &evaluated, SlotEscape::Html),
                            );
                        }
                    }
                    if !node_id.is_empty() && crate::expr::is_proto_ast_reactive(&b.ast()) {
                        let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                        let hash_key = crate::expr::compute_expression_hash(&expr_str);
                        self.ensure_manifest_entry(&hash_key, &b.ast());
                        for bind_key in crate::expr::find_all_proto_input_binding_keys(&b.ast()) {
                            let clean_key =
                                bind_key.trim_start_matches("state.").trim_start_matches("props.");
                            native_bindings.push(html_comment(&format!(
                                "{}{}:{}:data-media-{}:{}",
                                ATTR_ATTR_PREFIX, node_id, clean_key, field, hash_key
                            )));
                        }
                    }
                    continue;
                }
                if let Some(evaluated) = evaluated {
                    attrs_map.insert(
                        key.to_string(),
                        self.slot_value(read, &evaluated, SlotEscape::Html),
                    );
                }
                if !node_id.is_empty() && crate::expr::is_proto_ast_reactive(&b.ast()) {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                    let hash_key = crate::expr::compute_expression_hash(&expr_str);
                    self.ensure_manifest_entry(&hash_key, &b.ast());
                    for bind_key in crate::expr::find_all_proto_input_binding_keys(&b.ast()) {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        native_bindings.push(html_comment(&format!(
                            "{}{}:{}:{}:{}",
                            ATTR_ATTR_PREFIX,
                            node_id,
                            clean_key,
                            key.to_ascii_lowercase(),
                            hash_key
                        )));
                    }
                }
            }
            // Actions by trigger name, as manifest ids the element passes to
            // `Aether.executeAction` with its `$event` (§6.2).
            for act in node.actions().iter() {
                let trigger = act.trigger().to_str().unwrap_or("");
                if trigger.is_empty() || trigger == "children" || trigger == "fallback" {
                    continue;
                }
                if !self.is_trusted {
                    if let Some(ref policy) = cap_policy {
                        if !policy.missing_capabilities_for_event(trigger).is_empty() {
                            continue;
                        }
                    }
                }
                if let Some(m) = node_manifest_action(&act, self.is_trusted) {
                    attrs_map.insert(trigger.to_string(), m.id.clone());
                    self.add_manifest_entry(m.id, m.body);
                }
            }
            let capabilities_token = match (&cap_policy, self.is_trusted) {
                (_, true) => "all".to_string(),
                (Some(policy), false) => policy.format_capability_tokens(false),
                (None, false) => "all".to_string(),
            };
            attrs_map.insert("capabilities".to_string(), crate::escape_html(&capabilities_token));
            // The per-instance fallback (`${fallback}`): a native view's `FALLBACK` child
            // (authored as `fallback`, native view contract 3/4), shown as the first paint
            // until the element mounts. Rendered via `with_buffer` (`in_root_html_buf = false`)
            // so template expansion cannot shift `state_slots` / `repeater_slots` byte offsets.
            let fallback_child = node
                .children()
                .iter()
                .find(|c| c.r#type() == layout_rust_proto::NodeType::Fallback);
            if let Some(fb) = fallback_child {
                let mut fallback_html = String::new();
                self.with_buffer(&mut fallback_html, |vis| {
                    for child in fb.children() {
                        vis.visit_node_inplace(&child);
                    }
                });
                attrs_map.insert("fallback".to_string(), fallback_html);
            }
            // Contract 4 (`"children": true`): render non-FALLBACK authored children into
            // `${children}` for container native views. Only insert when at least one
            // authored child exists so `${children||default}` honors its default when empty.
            if crate::native_views::native_view_schema(name).is_some_and(|s| s.children) {
                let has_content = node
                    .children()
                    .iter()
                    .any(|c| c.r#type() != layout_rust_proto::NodeType::Fallback);
                if has_content {
                    let mut children_html = String::new();
                    self.with_buffer(&mut children_html, |vis| {
                        for child in node.children().iter() {
                            if child.r#type() != layout_rust_proto::NodeType::Fallback {
                                vis.visit_node_inplace(&child);
                            }
                        }
                    });
                    attrs_map.insert("children".to_string(), children_html);
                }
            }
            crate::native_views::try_render_native_view(name, &attrs_map)
                .map(|html| html + &native_bindings.concat())
        } else {
            None
        };
        if let Some(rendered) = rendered_native {
            // A view driven by the shared playback model needs the
            // runtime's `playback` plugin (`Aether.playback`).
            if crate::native_views::native_view_schema(name).is_some_and(|s| s.playback) {
                self.required_plugins.insert("playback".to_string());
            }
            self.html_buf.push_str(&rendered);
        } else if node.r#type() == layout_rust_proto::NodeType::NativeView
            && (!crate::native_views::is_registered_native_view(name) || untrusted_blocked)
        {
            // Unavailable here: its `FALLBACK` child if it has one, else nothing.
            if let Some(fb) =
                node.children().iter().find(|c| c.r#type() == layout_rust_proto::NodeType::Fallback)
            {
                let class_attr = if !classes.is_empty() {
                    format_class_attr(classes.iter().map(|s| s.as_ref()))
                } else {
                    "".to_string()
                };
                self.html_buf.push_str(&format!(
                    "<div{}{}{}{}>",
                    id_attr, class_attr, style_attr, action_attr
                ));
                for child in fb.children().iter() {
                    self.visit_node_inplace(&child);
                }
                self.html_buf.push_str("</div>");
            }
        } else {
            let class_attr = if !classes.is_empty() {
                format_class_attr(classes.iter().map(|s| s.as_ref()))
            } else {
                "".to_string()
            };

            self.html_buf
                .push_str(&format!("<div{}{}{}{}>", id_attr, class_attr, style_attr, action_attr));
            let before_len = self.html_buf.len();
            if kind == Kind::DialogActions && node.children().len() == 2 {
                let c0 = node.children().get(0).unwrap();
                let c1 = node.children().get(1).unwrap();
                if self.is_primary_dialog_button(&c0) && !self.is_primary_dialog_button(&c1) {
                    self.visit_node_inplace(&c1);
                    self.visit_node_inplace(&c0);
                } else {
                    self.visit_node_inplace(&c0);
                    self.visit_node_inplace(&c1);
                }
            } else if node.r#type() == layout_rust_proto::NodeType::NativeView {
                // A registered view with no template (a React-bridged or JS module mounts
                // into this element): its `FALLBACK` child's content is the first
                // paint, shown rather than hidden as a `FALLBACK` element is.
                // Contract 4 container views (`"children": true`) also emit authored
                // non-FALLBACK children inside a dedicated wrapper element.
                let accepts_children =
                    crate::native_views::native_view_schema(name).is_some_and(|s| s.children);
                let has_fallback = node
                    .children()
                    .iter()
                    .any(|c| c.r#type() == layout_rust_proto::NodeType::Fallback);
                if has_fallback {
                    if accepts_children {
                        self.html_buf.push_str("<div data-ae-nv-fallback=\"true\">");
                    }
                    for child in node.children().iter() {
                        if child.r#type() == layout_rust_proto::NodeType::Fallback {
                            for grand in child.children().iter() {
                                self.visit_node_inplace(&grand);
                            }
                        }
                    }
                    if accepts_children {
                        self.html_buf.push_str("</div>");
                    }
                }
                if accepts_children {
                    let has_content = node
                        .children()
                        .iter()
                        .any(|c| c.r#type() != layout_rust_proto::NodeType::Fallback);
                    if has_content {
                        self.html_buf.push_str("<div data-ae-nv-children=\"true\">");
                        for child in node.children().iter() {
                            if child.r#type() != layout_rust_proto::NodeType::Fallback {
                                self.visit_node_inplace(&child);
                            }
                        }
                        self.html_buf.push_str("</div>");
                    }
                }
            } else {
                for child in node.children().iter() {
                    self.visit_node_inplace(&child);
                }
            }
            if self.html_buf.len() == before_len && !node.text_value().is_empty() {
                self.html_buf
                    .push_str(&crate::escape_html(node.text_value().to_str().unwrap_or("")));
            }
            if kind == Kind::AppBar {
                self.emit_primary_action_slot_if_any(node);
            }
            self.html_buf.push_str("</div>");
        }
    }
}

/// A collapsing header's behavior discriminant, with UNSPECIFIED read as
/// EXIT_UNTIL_COLLAPSED (`layout.proto`).
fn collapse_behavior(cfg: &layout_rust_proto::CollapsingHeaderView<'_>) -> i32 {
    match i32::from(cfg.behavior()) {
        0 => 1,
        b => b,
    }
}
