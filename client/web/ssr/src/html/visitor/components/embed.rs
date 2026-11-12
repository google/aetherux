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

//! Embedded HTML.

use super::super::*;

impl<'a> SinglePassVisitor<'a> {
    /// Embedded HTML (an iframe).
    #[inline(never)]
    pub(in crate::html) fn emit_html(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        if let Some(embed_id) = crate::html::mcp_apps::frame_embed_id(node) {
            self.emit_mcp_app_frame(node, embed_id, frame);
            return;
        }
        let NodeFrame { classes, action_attr, id_attr, style_attr, .. } = frame;
        let src_html = node.html_source().to_str().unwrap_or("");
        let raw_url = node.url().to_str().unwrap_or("");

        // Emit developer classes only if present (no synthetic class injection)
        let class_attr = if !classes.is_empty() {
            format_class_attr(classes.iter().map(|s| s.as_ref()))
        } else {
            String::new()
        };

        // Dynamic trust-aware sandbox permissions for security & script execution
        let is_trusted = self.is_trusted;
        let custom_sandbox = if !node.sandbox().is_empty() {
            Some(node.sandbox().to_str().unwrap_or("").to_string())
        } else {
            node.html_passthrough().get("sandbox").map(|v| literal_value_to_string(&v))
        };
        let sandbox_attr = match custom_sandbox.as_deref() {
            Some("none") | Some("false") if is_trusted => String::new(),
            Some(custom) if is_trusted => {
                format!(" sandbox=\"{}\"", crate::escape_html(custom))
            }
            Some(custom) if !is_trusted => {
                // Enforce safe sandbox on untrusted routes: strip
                // allow-same-origin. Sandbox tokens are ASCII
                // case-insensitive to a browser, so the comparison is too.
                let filtered: Vec<&str> = custom
                    .split_whitespace()
                    .filter(|tok| !tok.eq_ignore_ascii_case("allow-same-origin"))
                    .collect();
                format!(" sandbox=\"{}\"", crate::escape_html(&filtered.join(" ")))
            }
            _ => {
                if is_trusted {
                    " sandbox=\"allow-scripts allow-same-origin allow-forms allow-popups\""
                        .to_string()
                } else {
                    // Strictly omit allow-same-origin for untrusted routes
                    " sandbox=\"allow-scripts allow-forms allow-popups\"".to_string()
                }
            }
        };

        // Params handling: static JSON and/or dynamic reactive slot comment
        let mut params_str = String::new();
        if let Some(b) =
            node.state_bindings().iter().find(|b| b.key().to_str().unwrap_or("") == "params")
        {
            if let Some(evaluated) = self.eval_expr(&b.ast()) {
                params_str = evaluated;
            }
            if crate::expr::is_proto_ast_reactive(&b.ast()) {
                let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, &b.ast());
                let mut bind_keys = crate::expr::find_all_proto_input_binding_keys(&b.ast());
                if bind_keys.is_empty() {
                    bind_keys.push("params".to_string());
                }
                for bind_key in bind_keys {
                    let clean_key =
                        bind_key.trim_start_matches("state.").trim_start_matches("props.");
                    let target_id = if !node_id.is_empty() { node_id } else { clean_key };
                    self.html_buf.push_str(&html_comment(&format!(
                        "{}{}:{}:{}:{}",
                        ATTR_ATTR_PREFIX, target_id, clean_key, ATTR_PARAMS, hash_key
                    )));
                }
            }
        }
        if params_str.is_empty() && !node.embed_params().is_empty() {
            params_str = node.embed_params().to_str().unwrap_or("").to_string();
        }

        let params_attr = if !params_str.is_empty() {
            format!(" {}=\"{}\"", ATTR_PARAMS, crate::escape_html(&params_str))
        } else {
            String::new()
        };

        // Dynamic srcdoc handling: static html_source or reactive binding
        let mut dyn_src_html = String::new();
        if let Some(b) = node.state_bindings().iter().find(|b| {
            aether_style_kv::effective_binding_field(*b)
                == Some(layout_rust_proto::BindingField::HtmlSource)
        }) {
            if let Some(evaluated) = self.eval_expr(&b.ast()) {
                dyn_src_html = evaluated;
            }
            if crate::expr::is_proto_ast_reactive(&b.ast()) {
                self.required_plugins.insert("iframe".to_string());
                let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, &b.ast());
                let mut bind_keys = crate::expr::find_all_proto_input_binding_keys(&b.ast());
                if bind_keys.is_empty() {
                    bind_keys.push("srcdoc".to_string());
                }
                for bind_key in bind_keys {
                    let clean_key =
                        bind_key.trim_start_matches("state.").trim_start_matches("props.");
                    let target_id = if !node_id.is_empty() { node_id } else { clean_key };
                    self.html_buf.push_str(&html_comment(&format!(
                        "{}{}:{}:srcdoc:{}",
                        ATTR_ATTR_PREFIX, target_id, clean_key, hash_key
                    )));
                }
            }
        }

        // Dynamic src/url handling: static url or reactive binding
        let mut dyn_url = String::new();
        if let Some(b) = node.state_bindings().iter().find(|b| {
            aether_style_kv::effective_binding_field(*b)
                == Some(layout_rust_proto::BindingField::Url)
        }) {
            if let Some(evaluated) = self.eval_expr(&b.ast()) {
                dyn_url = evaluated;
            }
            if crate::expr::is_proto_ast_reactive(&b.ast()) {
                let expr_str = crate::expr::proto_ast_to_expr_string(&b.ast());
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, &b.ast());
                let mut bind_keys = crate::expr::find_all_proto_input_binding_keys(&b.ast());
                if bind_keys.is_empty() {
                    bind_keys.push("src".to_string());
                }
                for bind_key in bind_keys {
                    let clean_key =
                        bind_key.trim_start_matches("state.").trim_start_matches("props.");
                    let target_id = if !node_id.is_empty() { node_id } else { clean_key };
                    self.html_buf.push_str(&html_comment(&format!(
                        "{}{}:{}:src:{}",
                        ATTR_ATTR_PREFIX, target_id, clean_key, hash_key
                    )));
                }
            }
        }

        let effective_src_html = if !src_html.is_empty() { src_html } else { &dyn_src_html };
        let effective_url = if !raw_url.is_empty() { raw_url } else { &dyn_url };

        // Frame title for accessibility (only emit if not already present in action_attr)
        let title_attr = if !action_attr.contains(" title=") {
            let frame_title = if !node.node_title().is_empty() {
                node.node_title().to_str().unwrap_or("HTML Viewport")
            } else if !node.a11y_label().is_empty() {
                node.a11y_label().to_str().unwrap_or("HTML Viewport")
            } else {
                "HTML Viewport"
            };
            format!(" title=\"{}\"", crate::escape_html(frame_title))
        } else {
            String::new()
        };

        if !effective_src_html.is_empty() {
            let escaped_srcdoc = crate::escape_html(effective_src_html);
            self.html_buf.push_str(&format!(
                "<iframe{}{}{}{}{}{}{} srcdoc=\"{}\"></iframe>",
                id_attr,
                class_attr,
                style_attr,
                action_attr,
                params_attr,
                title_attr,
                sandbox_attr,
                escaped_srcdoc
            ));
        } else if !effective_url.is_empty() {
            self.html_buf.push_str(&format!(
                "<iframe{}{}{}{}{}{}{}{}></iframe>",
                id_attr,
                class_attr,
                style_attr,
                action_attr,
                params_attr,
                title_attr,
                sandbox_attr,
                url_attr("src", effective_url)
            ));
        } else {
            self.html_buf.push_str(&format!(
                "<iframe{}{}{}{}{}{}{}></iframe>",
                id_attr, class_attr, style_attr, action_attr, params_attr, title_attr, sandbox_attr
            ));
        }
    }

    /// The frame of an MCP App embed (`<McpApp>`, a `SOLE` / `HTML_CONTENT`
    /// slot): an empty shell the runtime's host bridge resolves and loads
    /// (`client/web/runtime/src/mcp_app_host.ts`). Whatever the node or route
    /// says, the frame is `sandbox="allow-scripts"` (an opaque origin), has no
    /// `src` / `srcdoc` / `allow` until the runtime resolves it, loads lazily
    /// and holds a fixed placeholder height until the app reports its own.
    fn emit_mcp_app_frame(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        embed_id: &str,
        frame: NodeFrame<'a>,
    ) {
        use crate::html::mcp_apps::{ATTR_MCP_APP, MCP_APP_PLACEHOLDER_HEIGHT_PX, MCP_APP_SANDBOX};
        self.required_plugins.insert("iframe".to_string());
        let NodeFrame { classes, action_attr, id_attr, style_attr, .. } = frame;
        let class_attr = if !classes.is_empty() {
            format_class_attr(classes.iter().map(|s| s.as_ref()))
        } else {
            String::new()
        };
        let title_attr = if !action_attr.contains(" title=") {
            let frame_title = [node.node_title(), node.a11y_label()]
                .into_iter()
                .filter_map(|t| t.to_str().ok().filter(|t| !t.is_empty()))
                .next()
                .unwrap_or("Embedded app");
            format!(" title=\"{}\"", crate::escape_html(frame_title))
        } else {
            String::new()
        };
        // The frame's own attributes come first: a browser keeps the first of
        // two same-named attributes, so nothing the node carries through
        // `action_attr` (data attributes, passthrough) can replace them.
        self.html_buf.push_str(&format!(
            "<iframe{id_attr} sandbox=\"{MCP_APP_SANDBOX}\" {ATTR_MCP_APP}=\"{}\" loading=\"lazy\" height=\"{MCP_APP_PLACEHOLDER_HEIGHT_PX}\"{class_attr}{style_attr}{action_attr}{title_attr}></iframe>",
            crate::escape_html(embed_id),
        ));
    }
}
