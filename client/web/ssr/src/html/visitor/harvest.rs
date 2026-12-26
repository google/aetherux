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

//! What a node requires of the page (plugins, assets, components) and the reactive
//! expressions it contributes to the manifest, harvested before it renders.

use super::*;

impl<'a> SinglePassVisitor<'a> {
    /// Records `node`'s requirements and its reactive bindings' manifest entries.
    #[inline(never)]
    pub(in crate::html) fn harvest_requirements(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        kind: Kind<'a>,
    ) {
        // Requirement triad harvesting:
        match node.r#type() {
            layout_rust_proto::NodeType::NativeView => {
                if let Kind::Named(name) = kind {
                    self.required_components.insert(name.to_string());
                    if node.has_media_session()
                        || crate::native_views::native_view_schema(name).is_some_and(|s| s.media)
                    {
                        self.required_plugins.insert("media".to_string());
                    }
                }
            }
            layout_rust_proto::NodeType::CameraView => {
                *self.has_camera = true;
                self.required_plugins.insert("device".to_string());
            }
            layout_rust_proto::NodeType::Video => {
                self.required_plugins.insert("media".to_string());
                let src = if !node.media_src().is_empty() {
                    node.media_src().to_str().unwrap_or("")
                } else {
                    node.url().to_str().unwrap_or("")
                };
                if !src.is_empty() {
                    self.required_assets.insert(src.to_string());
                }
                let poster = node.media_poster().to_str().unwrap_or("");
                if !poster.is_empty() {
                    self.required_assets.insert(poster.to_string());
                }
            }
            layout_rust_proto::NodeType::Image => {
                let src = node.url().to_str().unwrap_or("");
                if !src.is_empty() {
                    self.required_assets.insert(src.to_string());
                }
            }
            layout_rust_proto::NodeType::Dialog | layout_rust_proto::NodeType::Drawer => {
                self.required_plugins.insert("overlays".to_string());
            }
            layout_rust_proto::NodeType::Html => {
                self.required_plugins.insert("iframe".to_string());
            }
            layout_rust_proto::NodeType::LazyView
                if crate::html::mcp_apps::frame_embed_id(node).is_some() =>
            {
                self.required_plugins.insert("iframe".to_string());
            }
            layout_rust_proto::NodeType::Audio => {
                self.required_plugins.insert("media".to_string());
            }
            // A host-rendered component is a component the page requires.
            layout_rust_proto::NodeType::Custom => {
                if let Kind::Named(name) = kind {
                    self.required_components.insert(name.to_string());
                }
            }
            _ => {}
        }

        // Action trigger harvesting is merged into the single `node.actions()` loop below.

        // Custom property checks:
        if node.scroll_virtualized() {
            self.required_plugins.insert("virtual_list".to_string());
        }

        // 1. In-place reactive expression harvesting (Single DFS pass, skip for repeated items).
        // Action manifest harvesting is merged directly into the single `node.actions()` loop
        // below.
        if self.scope_context.is_none() {
            // The renderer below dispatches on the same kind (`Kind::Text =>`).
            let is_text_node = kind == Kind::Text;
            for b in node.state_bindings().iter() {
                let ast_view = b.ast();
                // A text node's static message (`formatMessage('key')`) is
                // left to the text renderer, which binds it by key
                // (`ATTR_I18N`) or, where it cannot, records the closure
                // itself (`ensure_manifest_entry`).
                //
                // The same holds for every text node's text: the text renderer
                // records a closure exactly when its markup names one
                // (`ae-expr`); a plain path slot (`<!--ae-s:id:row.id-->`) is
                // resolved by the runtime from the path itself, so a closure
                // for it would never run.
                let field = aether_style_kv::effective_binding_field(b);
                if is_text_node && field == Some(layout_rust_proto::BindingField::Value) {
                    continue;
                }
                // A list row's `key` is the repeater's (`ae-key`, read by
                // path); nothing evaluates the binding itself.
                if aether_style_kv::effective_binding_key(b) == "key" {
                    continue;
                }
                if crate::expr::is_proto_ast_reactive(&ast_view) {
                    let expr_str = crate::expr::proto_ast_to_expr_string(&ast_view);
                    if expr_str.contains("Aether.camera.")
                        || expr_str.contains("Aether?.camera.")
                        || expr_str.contains("CameraView")
                        || expr_str.contains("useCameraPermissions")
                    {
                        *self.has_camera = true;
                    }
                    if expr_str.contains("sys.notifications.")
                        || expr_str.contains("Aether.notifications.")
                        || expr_str.contains("Aether?.notifications")
                        || expr_str.contains("useNotifications")
                    {
                        self.required_plugins.insert("notifications".to_string());
                    }
                    let key = crate::expr::compute_expression_hash(&expr_str);
                    let body = crate::expr::proto_ast_to_js_body(&ast_view);
                    if !key.is_empty() && !body.is_empty() {
                        self.add_key_equality_hint(&key, &ast_view);
                        self.add_manifest_entry(key, body);
                    }
                }
            }
        }

        // 2. Direct in-place node rendering
        if kind == Kind::CameraView {
            *self.has_camera = true;
        }
    }
}
