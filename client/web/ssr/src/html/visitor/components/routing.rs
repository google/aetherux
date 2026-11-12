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

//! Router outlets and routes.

use super::super::*;

impl<'a> SinglePassVisitor<'a> {
    /// A router outlet.
    #[cold]
    #[inline(never)]
    pub(in crate::html) fn emit_router(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        if !classes.iter().any(|c| c == CLASS_ROUTER) {
            classes.push(Cow::Borrowed(CLASS_ROUTER));
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let mut initial_path = "/home".to_string();
        let mut history_mode = "memory".to_string();
        for (k, v) in sorted_map_entries(node.component_props())
            .into_iter()
            .chain(sorted_map_entries(node.html_passthrough()))
        {
            let key = k.to_str().unwrap_or("");
            if key == "initialPath"
                || key == "initial_path"
                || key == "activePath"
                || key == "active_path"
            {
                let ip = literal_value_to_string(&v);
                if !ip.is_empty() {
                    initial_path = ip;
                }
            } else if key == "historyMode" || key == "history_mode" {
                let hm = literal_value_to_string(&v);
                if !hm.is_empty() {
                    history_mode = hm;
                }
            }
        }
        if initial_path.is_empty() {
            if let Some(first_child) = node.children().iter().next() {
                let is_route = first_child.r#type() == layout_rust_proto::NodeType::Route;
                if is_route {
                    for (k, v) in sorted_map_entries(first_child.component_props())
                        .into_iter()
                        .chain(sorted_map_entries(first_child.html_passthrough()))
                    {
                        let key = k.to_str().unwrap_or("");
                        if key == "path" {
                            initial_path = literal_value_to_string(&v);
                        }
                    }
                }
            }
        }
        let router_attr = format!(
            " {}=\"true\" {}=\"{}\" {}=\"{}\" {}=\"{}\"",
            ATTR_ROUTER,
            ATTR_ACTIVE,
            crate::escape_html(&initial_path),
            ATTR_INITIAL,
            crate::escape_html(&initial_path),
            ATTR_HISTORY,
            crate::escape_html(&history_mode),
        );
        self.html_buf.push_str(&format!(
            "<div{}{}{}{}{}>",
            id_attr, class_attr, router_attr, style_attr, action_attr
        ));

        let prev_active_path = self.router_active_path.take();
        self.router_active_path = Some(initial_path);

        for child in node.children().iter() {
            self.visit_node_inplace(&child);
        }

        self.router_active_path = prev_active_path;
        self.html_buf.push_str("</div>");
    }

    /// A route.
    #[cold]
    #[inline(never)]
    pub(in crate::html) fn emit_route(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, inline_styles, resolved_base, action_attr, id_attr, .. } =
            frame;
        let mut route_path = String::new();
        for (k, v) in sorted_map_entries(node.component_props())
            .into_iter()
            .chain(sorted_map_entries(node.html_passthrough()))
        {
            let key = k.to_str().unwrap_or("");
            if key == "path" || key == "subroute" || key == "route" {
                route_path = literal_value_to_string(&v);
            }
        }
        if !classes.iter().any(|c| c == CLASS_ROUTE) {
            classes.push(Cow::Borrowed(CLASS_ROUTE));
        }
        let class_attr = format_class_attr(classes.iter().map(|s| s.as_ref()));
        let is_active =
            self.router_active_path.as_ref().map(|ap| ap == &route_path).unwrap_or(true);

        let route_attr = if !route_path.is_empty() {
            format!(" {}=\"{}\"", ATTR_ROUTE, crate::escape_html(&route_path))
        } else {
            "".to_string()
        };
        let hidden_attr = if !is_active { " hidden" } else { "" };
        let mut route_styles = inline_styles.clone();
        if !is_active {
            route_styles.push("display: none".to_string());
        } else if resolved_base.display().is_unset()
            && !route_styles.iter().any(|s| s.starts_with("display:"))
        {
            route_styles.push("display: flex".to_string());
        }
        let style_attr = if !route_styles.is_empty() {
            format_style_attr(&route_styles)
        } else {
            "".to_string()
        };

        self.html_buf.push_str(&format!(
            "<div{}{}{}{}{}{}>",
            id_attr, class_attr, route_attr, hidden_attr, style_attr, action_attr
        ));
        for child in node.children().iter() {
            self.visit_node_inplace(&child);
        }
        self.html_buf.push_str("</div>");
    }
}
