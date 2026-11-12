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

//! A repeater (`Each`, or any node with `repeater`): its rows, row templates and the
//! `ae-r` range the runtime re-renders.

use super::*;

impl<'a> SinglePassVisitor<'a> {
    /// Renders the repeater `node`.
    #[inline(never)]
    pub(in crate::html) fn emit_each(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        node_id: &str,
    ) {
        // A nested list renders rows of its own scope; its rows are not
        // reads a template of the enclosing row could replay.
        self.mark_row_untemplatable();
        // Typed RepeaterInfo is the only source. No compiler writes the old
        // `items` / `as` / `indexAs` custom properties any more, so there is
        // deliberately no string fallback here.
        let (clean_items_key, item_var_name, index_var_name) = if node.has_repeater() {
            let rep = node.repeater();
            let raw_items = rep.items_state_key().to_str().unwrap_or("");
            let clean = raw_items
                .strip_prefix("state.")
                .or_else(|| raw_items.strip_prefix("props."))
                .or_else(|| raw_items.strip_prefix("_component."))
                .unwrap_or(raw_items);
            let item_var = rep.item_variable_name().to_str().unwrap_or("");
            let idx_var = rep.index_variable_name().to_str().unwrap_or("");
            (clean, item_var, idx_var)
        } else {
            ("", "", "")
        };
        if !item_var_name.is_empty() {
            self.repeater_vars.insert(item_var_name.to_string());
        }
        if !index_var_name.is_empty() {
            self.repeater_vars.insert(index_var_name.to_string());
        }

        // The filter is read from the same typed message as everything else
        // above it, so a list narrows the same way here as it does on a
        // native client.
        let filter_spec: Option<crate::FilterSpec> =
            if node.has_repeater() && node.repeater().has_filter() {
                let f = node.repeater().filter();
                let raw_query = f.query_state_key().to_str().unwrap_or("");
                let query = raw_query
                    .strip_prefix("state.")
                    .or_else(|| raw_query.strip_prefix("props."))
                    .unwrap_or(raw_query)
                    .to_string();
                let fields: Vec<String> =
                    f.match_fields().iter().map(|s| s.to_str().unwrap_or("").to_string()).collect();
                Some(crate::FilterSpec {
                    query_key: query,
                    fields,
                    match_mode: f.match_mode(),
                    max_results: f.max_results().max(0) as usize,
                })
            } else {
                None
            };

        let range_id = if !node_id.is_empty() && !clean_items_key.is_empty() {
            format!("{}:{}", clean_items_key, node_id)
        } else if !node_id.is_empty() {
            node_id.to_string()
        } else {
            clean_items_key.to_string()
        };

        // The rows the prerender emits: every item that passes the
        // filter, up to its cap. The query is usually absent on a first
        // paint, in which case every item passes. When a request does
        // carry one, the prerendered rows have to agree with it or the
        // first frame would show rows the runtime is about to remove.
        let visible: Option<Vec<&serde_json::Value>> = self.state_val.and_then(|state| {
            let items = lookup_state_key(state, clean_items_key)?.as_array()?;
            let query = crate::lazy_scroll::active_filter_query(filter_spec.as_ref(), state);
            Some(crate::lazy_scroll::visible_items(items, filter_spec.as_ref(), &query))
        });
        let total_visible = visible.as_ref().map_or(0, |v| v.len());
        // A spliced repeater of a lazy ScrollView, or an eligible standalone /
        // table repeater whose visible item count exceeds `repeater_window`,
        // renders only its first window of rows; the template records the
        // window and the total so the runtime can append the rest as the user
        // scrolls.
        let window = if self.scope_context.is_none() {
            self.windowed_repeaters.get(&range_id).copied().or_else(|| {
                if self.scroll_view_depth == 0 && !self.parent_virtualization_opted_out {
                    crate::lazy_scroll::standalone_repeater_window(
                        node,
                        total_visible,
                        self.parent_is_horizontal,
                        self.parent_has_non_start_justify,
                        &self.render_options,
                    )
                } else {
                    None
                }
            })
        } else {
            None
        };
        let slot_window = if self.scope_context.is_none() {
            window.or_else(|| {
                if (self.scroll_view_depth == 0
                    || (self.scroll_view_depth == 1 && self.vertical_scroll_depth == 1))
                    && !self.parent_virtualization_opted_out
                {
                    crate::lazy_scroll::standalone_repeater_window(
                        node,
                        usize::MAX,
                        self.parent_is_horizontal,
                        self.parent_has_non_start_justify,
                        &self.render_options,
                    )
                } else {
                    None
                }
            })
        } else {
            None
        };

        self.html_buf.push_str(&format!(
            "<template id=\"{}{}\"",
            ID_TPL_PREFIX,
            crate::escape_html(&range_id)
        ));
        if !item_var_name.is_empty() {
            self.html_buf.push_str(&format!(
                " {}=\"{}\"",
                ATTR_AS,
                crate::escape_html(item_var_name)
            ));
        }
        if !index_var_name.is_empty() {
            self.html_buf.push_str(&format!(
                " {}=\"{}\"",
                ATTR_INDEX_AS,
                crate::escape_html(index_var_name)
            ));
        }
        if let Some(key_path) = repeater_key_path(node, item_var_name) {
            self.html_buf.push_str(&format!(" {}=\"{}\"", ATTR_KEY, crate::escape_html(&key_path)));
        }
        if let Some(spec) = filter_spec.as_ref() {
            if !spec.query_key.is_empty() {
                self.html_buf.push_str(&format!(
                    " {}=\"{}\"",
                    ATTR_FILTER_QUERY,
                    crate::escape_html(&spec.query_key)
                ));
                if let Ok(json) = serde_json::to_string(&spec.fields) {
                    self.html_buf.push_str(&format!(
                        " {}=\"{}\"",
                        ATTR_FILTER_FIELDS,
                        crate::escape_html(&json)
                    ));
                }
                self.html_buf.push_str(&format!(" {}=\"{}\"", ATTR_FILTER_MODE, spec.mode_str()));
                if spec.max_results > 0 {
                    self.html_buf
                        .push_str(&format!(" {}=\"{}\"", ATTR_FILTER_MAX, spec.max_results));
                }
            }
        }
        let tpl_window_attr_start = self.html_buf.len();
        if let Some(w) = window {
            // A virtualized list's slice is not a window that grows, so
            // it records only the total.
            if !w.virtualized {
                self.html_buf.push_str(&format!(" {}=\"{}\"", ATTR_WINDOW, w.window));
            }
            self.html_buf.push_str(&format!(
                " {}=\"{}\" {}=\"{}\"",
                ATTR_TOTAL, total_visible, ATTR_ITEM_WEIGHT, w.item_weight
            ));
            self.required_plugins.insert("virtual_list".to_string());
        }
        let tpl_window_attr_end = self.html_buf.len();
        let total_attr_span = if self.in_root_html_buf && self.scope_context.is_none() {
            Some((tpl_window_attr_start, tpl_window_attr_end))
        } else {
            None
        };
        self.html_buf.push('>');
        let tpl_content_start = self.html_buf.len();
        let prev_in_root = self.in_root_html_buf;
        let prev_in_rep = self.in_repeater_item;
        self.in_root_html_buf = false;
        self.in_repeater_item = false;
        for child in node.children().iter() {
            self.visit_node_inplace(&child);
        }
        self.in_root_html_buf = prev_in_root;
        self.in_repeater_item = prev_in_rep;
        let tpl_slice = &self.html_buf[tpl_content_start..];
        let comment_free_items = node.children().len() == 1
            && !tpl_slice.contains("<template")
            && !tpl_slice.contains("<canvas")
            && !tpl_slice.contains("<svg");
        self.html_buf.push_str("</template>");
        self.html_buf.push_str(&html_comment(&format!("{}:{}", ATTR_R, range_id)));
        let rows_start = self.html_buf.len();

        // How many rows the prerender emitted, and whether it got far enough
        // to say. An empty state means "this list filtered down to nothing",
        // which is a different claim from "this list has not arrived yet" —
        // and the second is the normal case for data fetched client-side.
        let mut rendered_count = 0usize;
        let is_root_repeater =
            self.in_root_html_buf && self.scope_context.is_none() && !clean_items_key.is_empty();
        let mut repeater_templates: Vec<RowTemplate> = Vec::new();
        let mut repeater_templated = false;

        // Pre-populate SSR items if present in state_val (mock.json or dynamic request state)
        if let Some(visible) = visible.as_ref() {
            let rows = window.map_or(visible.len(), |w| w.window.min(visible.len()));
            let mut item_html = String::with_capacity(512);
            let prev_in_rep = self.in_repeater_item;
            self.in_repeater_item = comment_free_items;
            // Rows render from templates (see `RowTemplate`) for a
            // single-child list, unless this list is itself inside a row
            // being recorded.
            let single_child = node.children().len() == 1;
            let mut templating = self.render_options.row_templates
                && single_child
                && (rows > 1 || (rows == 1 && is_root_repeater))
                && self.row_recorder.borrow().is_none();
            let mut templates: Vec<RowTemplate> = Vec::new();
            let mut outer_cache: Vec<Vec<Option<crate::expr::EvalScalar<'_>>>> = Vec::new();
            let mut prev_item: Option<usize> = None;
            for &item_val in visible.iter().take(rows) {
                let scope = crate::expr::ScopeContext {
                    item_val,
                    item_var_name,
                    index: rendered_count,
                    index_var_name,
                };
                if templating {
                    let child = node.children().get(0).expect("single child");
                    if templates.iter().zip(outer_cache.iter()).any(|(t, outer)| {
                        t.render_if_matches_with_outer(
                            self.state_val,
                            &scope,
                            rendered_count,
                            &mut prev_item,
                            outer,
                            self.html_buf,
                        )
                    }) {
                        #[cfg(debug_assertions)]
                        ROW_TEMPLATE_HITS.with(|h| h.set(h.get() + 1));
                        rendered_count += 1;
                        continue;
                    }
                    if templates.len() < MAX_ROW_TEMPLATES {
                        if let Some(t) = self.record_row_template(&child, scope) {
                            let before = self.html_buf.len();
                            t.render(
                                &t.recorded_values(),
                                Some((rendered_count, &mut prev_item)),
                                self.html_buf,
                            );
                            if templates.is_empty() {
                                let row_len = self.html_buf.len() - before;
                                self.html_buf.reserve(
                                    row_len.saturating_mul(rows.saturating_sub(rendered_count)),
                                );
                            }
                            let mut outer = Vec::new();
                            t.plan.precompute_outer(self.state_val, &mut outer);
                            outer_cache.push(outer);
                            templates.push(t);
                            rendered_count += 1;
                            continue;
                        }
                    }
                    templating = false;
                }
                for child in node.children().iter() {
                    item_html.clear();
                    self.with_scope(&mut item_html, Some(scope), |vis| {
                        vis.visit_node_inplace(&child);
                    });
                    self.push_repeater_row(&item_html, rendered_count, &mut prev_item);
                }
                rendered_count += 1;
            }
            self.in_repeater_item = prev_in_rep;
            if templating && !templates.is_empty() {
                repeater_templated = true;
                repeater_templates = templates;
            }
        }

        if repeater_templates.is_empty()
            && rendered_count == 0
            && is_root_repeater
            && self.render_options.row_templates
            && node.children().len() == 1
            && self.row_recorder.borrow().is_none()
        {
            if let Some(cell) = self.probe_cells.get(self.next_probe_cell) {
                self.next_probe_cell += 1;
                let state_val = self.state_val;
                let probes = cell.get_or_init(|| {
                    repeater_probe_items_for_node(node, state_val).unwrap_or_default()
                });
                if !probes.is_empty() {
                    let child = node.children().get(0).expect("single child");
                    let prev_in_rep = self.in_repeater_item;
                    let prev_atomic = std::mem::replace(
                        &mut self.atomic,
                        crate::atomic::AtomicSink::new(self.is_development),
                    );
                    self.in_repeater_item = comment_free_items;
                    let mut all_ok = true;
                    for probe_val in probes {
                        let scope = crate::expr::ScopeContext {
                            item_val: probe_val,
                            item_var_name,
                            index: 0,
                            index_var_name,
                        };
                        if let Some(t) = self.record_row_template(&child, scope) {
                            repeater_templates.push(t);
                        } else {
                            all_ok = false;
                            break;
                        }
                    }
                    self.in_repeater_item = prev_in_rep;
                    self.atomic = prev_atomic;
                    if all_ok && !repeater_templates.is_empty() {
                        repeater_templated = true;
                    } else {
                        repeater_templates.clear();
                    }
                }
            }
        }

        let rows_end = self.html_buf.len();
        if is_root_repeater && repeater_templated && !repeater_templates.is_empty() {
            self.repeater_slots.push(crate::web::RepeaterSlot {
                rows_start,
                rows_end,
                total_attr_span,
                items_state_key: clean_items_key.to_string(),
                item_var_name: item_var_name.to_string(),
                index_var_name: index_var_name.to_string(),
                filter_spec,
                window: slot_window,
                templates: repeater_templates,
            });
        }

        self.html_buf.push_str(&html_comment(&format!("/{}:{}", ATTR_R, range_id)));

        return;
    }
}
