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

//! Date pickers and progress bars.

use super::super::*;

impl<'a> SinglePassVisitor<'a> {
    /// A date picker.
    #[cold]
    #[inline(never)]
    pub(in crate::html) fn emit_date_picker(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        if !classes.iter().any(|c| c == CLASS_DATEPICKER) {
            classes.push(Cow::Borrowed(CLASS_DATEPICKER));
        }
        if !classes.iter().any(|c| c == CLASS_INPUT) {
            classes.push(Cow::Borrowed(CLASS_INPUT));
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let mut date_bounds_attr = String::new();
        if node.has_min_value() {
            date_bounds_attr.push_str(&format!(
                " min=\"{}\"",
                crate::escape_html(&value_bound_to_string(&node.min_value()))
            ));
        }
        if node.has_max_value() {
            date_bounds_attr.push_str(&format!(
                " max=\"{}\"",
                crate::escape_html(&value_bound_to_string(&node.max_value()))
            ));
        }
        let mut val_attr = String::new();
        let mut bind_attr = String::new();
        for b in node.state_bindings().iter() {
            if matches!(
                aether_style_kv::effective_binding_field(b),
                Some(
                    layout_rust_proto::BindingField::Value
                        | layout_rust_proto::BindingField::InputStateKey
                )
            ) {
                let key = aether_style_kv::effective_binding_key(b);
                let state_key = crate::expr::find_proto_input_binding_key(&b.ast())
                    .unwrap_or_else(|| key.to_string());
                bind_attr = format!(" {}=\"value:{}\"", ATTR_BIND, state_key);
                if let Some(eval_val) = self.eval_expr(&b.ast()) {
                    if !eval_val.is_empty() {
                        val_attr = format!(" value=\"{}\"", crate::escape_html(&eval_val));
                    }
                }
            }
        }
        self.html_buf.push_str(&format!(
            "<input type=\"date\"{}{}{}{}{}{}{} />",
            id_attr, class_attr, date_bounds_attr, style_attr, val_attr, bind_attr, action_attr
        ));
    }

    /// A progress bar.
    pub(in crate::html) fn emit_progress(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, mut style_attr, .. } = frame;
        if !classes.iter().any(|c| c == CLASS_PROGRESS) {
            classes.push(Cow::Borrowed(CLASS_PROGRESS));
        }
        // `<ActivityIndicator>`: the same `<progress>` (value, max and bindings work as for a
        // bar), drawn as a ring by `.ae-spinner` in aether-components.web.css.
        let circular = node.progress_style() == layout_rust_proto::ProgressStyle::Circular;
        if circular {
            classes.push(Cow::Borrowed(CLASS_SPINNER));
            let size_class = match node.size() {
                layout_rust_proto::ComponentSize::Xs => Some("ae-spinner-xs"),
                layout_rust_proto::ComponentSize::Sm => Some("ae-spinner-sm"),
                layout_rust_proto::ComponentSize::Lg => Some("ae-spinner-lg"),
                layout_rust_proto::ComponentSize::Xl => Some("ae-spinner-xl"),
                _ => None,
            };
            if let Some(c) = size_class {
                classes.push(Cow::Borrowed(c));
            }
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let mut val_attr = String::new();
        let mut bind_attr = String::new();
        for b in node.state_bindings().iter() {
            if matches!(
                aether_style_kv::effective_binding_field(b),
                Some(
                    layout_rust_proto::BindingField::ProgressValue
                        | layout_rust_proto::BindingField::Value
                )
            ) {
                let key = aether_style_kv::effective_binding_key(b);
                let state_key = crate::expr::find_proto_input_binding_key(&b.ast())
                    .unwrap_or_else(|| key.to_string());
                bind_attr = format!(" {}=\"value:{}\"", ATTR_BIND, state_key);
                let ast_view = b.ast();
                if let Some(eval_val) = self.eval_expr(&ast_view) {
                    val_attr = format!(" value=\"{}\"", crate::escape_html(&eval_val));
                }
            }
        }
        if val_attr.is_empty() {
            if node.has_progress_value() {
                val_attr = format!(" value=\"{}\"", node.progress_value());
            }
        }
        let max_str = if node.has_max_value() {
            value_bound_to_string(&node.max_value())
        } else {
            "100".to_string()
        };
        // A determinate ring sweeps `--ae-progress` of the circle (CSS cannot read `value`).
        if circular && node.has_progress_value() {
            let max = max_str.parse::<f64>().unwrap_or(100.0);
            let pct = if max > 0.0 {
                (node.progress_value() / max * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            let decl = format!("--ae-progress:{}%", (pct * 100.0).round() / 100.0);
            style_attr = match style_attr.strip_suffix('"') {
                Some(head) if !head.is_empty() => format!("{head};{decl}\""),
                _ => format!(" style=\"{decl}\""),
            };
        }
        self.html_buf.push_str(&format!(
            "<progress{}{}{}{} max=\"{}\"{}{}></progress>",
            id_attr,
            class_attr,
            style_attr,
            val_attr,
            crate::escape_html(&max_str),
            bind_attr,
            action_attr
        ));
    }
}
