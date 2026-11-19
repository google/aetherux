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

//! Nodes that render as a container of their children without the generic element
//! prologue: Suspense, SubLayoutRef, Screen, Each, LazyView, ErrorBoundary, NativeView and
//! Fallback.

use super::*;

impl<'a> SinglePassVisitor<'a> {
    /// Renders `node` if it is one of the special containers, and says whether it was.
    /// Also sets the parent-layout flags its children read.
    #[inline(never)]
    pub(in crate::html) fn try_emit_special_container(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        kind: Kind<'a>,
        node_id: &str,
    ) -> bool {
        // Special Containers
        if kind == Kind::Suspense {
            let slot_id = format!("ae_suspense_slot_{}", node_id);
            let mut fallback_html = String::new();
            let mut real_html = String::new();

            for child in node.children().iter() {
                if child.r#type() == layout_rust_proto::NodeType::Fallback {
                    for fc in child.children().iter() {
                        self.with_buffer(&mut fallback_html, |vis| {
                            vis.visit_node_inplace(&fc);
                        });
                    }
                } else {
                    self.with_buffer(&mut real_html, |vis| {
                        vis.visit_node_inplace(&child);
                    });
                }
            }

            self.deferred_fragments.push(SlotFragment {
                slot_id: slot_id.clone(),
                html_content: real_html,
                timing: Some(FragmentTiming::Deferred),
                repeater_key: None,
            });

            self.html_buf.push_str("<div id=\"");
            self.html_buf.push_str(&slot_id);
            self.html_buf
                .push_str(&format!("\" class=\"{} {}\">", CLASS_SUSPENSE_STREAMED, CLASS_BOX));
            self.html_buf.push_str(&fallback_html);
            self.html_buf.push_str("</div>");
            return true;
        }

        if kind == Kind::SubLayoutRef {
            let lfh = if !node.lfh().is_empty() { node.lfh().to_str().unwrap_or("") } else { "" };
            self.html_buf.push_str(&format!("<{} {}=\"", ATTR_REF, ATTR_LFH));
            self.html_buf.push_str(&crate::escape_html(lfh));
            self.html_buf.push_str(&format!("\"></{}>", ATTR_REF));
            return true;
        }

        if kind == Kind::Screen {
            for child in node.children().iter() {
                self.visit_node_inplace(&child);
            }
            self.emit_primary_action_slot_if_any(node);
            return true;
        }

        if kind == Kind::Each || node.has_repeater() {
            self.emit_each(node, node_id);
            return true;
        }

        self.parent_is_horizontal = crate::is_horizontal_direction(node);
        self.parent_has_non_start_justify = crate::lazy_scroll::has_non_start_justify(node);
        if node.has_scroll_virtualized() && !node.scroll_virtualized() {
            self.parent_virtualization_opted_out = true;
        }

        if kind == Kind::LazyView && crate::html::mcp_apps::frame_embed_id(node).is_none() {
            // The typed `url`, the one place every client reads a lazy view's
            // target (the compilers lower `lazyTargetUrl` onto it). A dynamic
            // `src` / `lazyTargetUrl` arrives as a `url` binding instead.
            let (target_url, binding_comments) = self.lazy_view_target(node, node_id);

            // `.ae-block`, like a semantic `BOX`: its content stacks.
            let mut classes: Vec<Cow<'_, str>> =
                vec![Cow::Borrowed(CLASS_LAZY_VIEW), Cow::Borrowed(CLASS_BLOCK)];
            let web_style = self.resolve_web_style(node, Vec::new());
            for s in web_style.kept_statics.into_iter().chain(web_style.atomic) {
                if !classes.iter().any(|c| *c == s) {
                    classes.push(Cow::Owned(s));
                }
            }

            // The binding comments sit right before the element: with no id,
            // the runtime binds the comment's next element sibling.
            self.html_buf.push_str(&binding_comments);
            self.html_buf.push_str("<div");
            if !node_id.is_empty() {
                self.html_buf.push_str(" id=\"");
                crate::escape_html_into(&mut self.html_buf, node_id);
                self.html_buf.push('"');
            }
            self.html_buf.push_str(&format_class_attr(classes.iter().map(|s| s.as_ref())));
            self.html_buf.push_str(&format!(" {}=\"", ATTR_LAZY));
            self.html_buf.push_str(&crate::escape_html(&target_url));
            self.html_buf.push('"');
            // A lazy view loads once it comes within a viewport of the screen
            // (the default); `loading="eager"` loads it at mount.
            if node.loading_strategy() == layout_rust_proto::LoadingStrategy::Eager {
                self.html_buf.push_str(" loading=\"eager\"");
            }
            self.html_buf.push('>');
            for child in node.children().iter() {
                self.visit_node_inplace(&child);
            }
            self.html_buf.push_str("</div>");
            return true;
        }

        if kind == Kind::ErrorBoundary {
            self.html_buf.push_str("<div");
            if !node_id.is_empty() {
                self.html_buf.push_str(" id=\"");
                crate::escape_html_into(&mut self.html_buf, node_id);
                self.html_buf.push('"');
            }
            self.html_buf.push_str(&format!(
                " class=\"{}\" {}=\"\">",
                CLASS_ERROR_BOUNDARY, ATTR_ERROR_BOUNDARY
            ));
            for child in node.children().iter() {
                self.visit_node_inplace(&child);
            }
            self.html_buf.push_str("</div>");
            return true;
        }

        if kind == Kind::NativeView {
            self.html_buf.push_str("<div");
            if !node_id.is_empty() {
                self.html_buf.push_str(" id=\"");
                crate::escape_html_into(&mut self.html_buf, node_id);
                self.html_buf.push('"');
            }
            self.html_buf
                .push_str(&format!(" class=\"{}\" {}=\"\">", CLASS_NATIVE_VIEW, CLASS_NATIVE_VIEW));
            // A host naming no view shows its fallback: its only child (contract 3).
            if let Some(fb) =
                node.children().iter().find(|c| c.r#type() == layout_rust_proto::NodeType::Fallback)
            {
                for child in fb.children().iter() {
                    self.visit_node_inplace(&child);
                }
            }
            self.html_buf.push_str("</div>");
            return true;
        }

        if kind == Kind::Fallback {
            self.html_buf.push_str(&format!(
                "<div class=\"{}\" {}=\"\" style=\"display: none;\">",
                CLASS_FALLBACK, ATTR_FALLBACK
            ));
            for child in node.children().iter() {
                self.visit_node_inplace(&child);
            }
            self.html_buf.push_str("</div>");
            return true;
        }
        false
    }

    /// A lazy view's target URL for `ae-lazy`, and the `ae-attr` comments that keep it live.
    ///
    /// A dynamic `src` / `lazyTargetUrl` is a `url` binding (C6): its value now (through the URL
    /// policy, as the runtime applies it to `ae-lazy` later) is the initial target, and the binding
    /// is registered against `ae-lazy` so a state change rewrites the attribute and
    /// `lazy_views.ts` reloads the view. With no binding, or one that has no value yet, the typed
    /// `url` is the target, as before.
    fn lazy_view_target(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        node_id: &str,
    ) -> (String, String) {
        let static_url = node.url().to_str().unwrap_or("").to_string();
        let Some(binding) = node.state_bindings().iter().find(|b| {
            aether_style_kv::effective_binding_field(*b)
                == Some(layout_rust_proto::BindingField::Url)
        }) else {
            return (static_url, String::new());
        };
        let target_url = match self.eval_expr(&binding.ast()) {
            Some(bound) if !bound.is_empty() => crate::safe_url(&bound).into_owned(),
            _ => static_url,
        };
        let mut comments = String::new();
        if crate::expr::is_proto_ast_reactive(&binding.ast()) {
            let expr_str = crate::expr::proto_ast_to_expr_string(&binding.ast());
            let hash_key = crate::expr::compute_expression_hash(&expr_str);
            self.ensure_manifest_entry(&hash_key, &binding.ast());
            let mut bind_keys = crate::expr::find_all_proto_input_binding_keys(&binding.ast());
            if bind_keys.is_empty() {
                bind_keys.push("url".to_string());
            }
            for bind_key in bind_keys {
                let clean_key = bind_key.trim_start_matches("state.").trim_start_matches("props.");
                // An empty id binds the element right after the comment.
                comments.push_str(&html_comment(&format!(
                    "{}{}:{}:{}:{}",
                    ATTR_ATTR_PREFIX, node_id, clean_key, ATTR_LAZY, hash_key
                )));
            }
        }
        (target_url, comments)
    }
}

#[cfg(test)]
mod tests {
    use crate::constants::*;
    use crate::html::entry::transcode_upb_screen_direct;
    use expr_rust_proto::expr::{Call, Ident};
    use expr_rust_proto::{Constant, Expr};
    use layout_rust_proto::{NodeType, StateBinding, UINode, UIScreen};

    fn ident(name: &str) -> Expr {
        let mut e = Expr::new();
        let mut id = Ident::new();
        id.set_name(name);
        e.set_ident_expr(id);
        e
    }

    /// `"/flights/" + tab`, what `<LazyView src={`/flights/${tab}`} />` lowers to.
    fn flights_tab() -> Expr {
        let mut prefix = Expr::new();
        let mut c = Constant::new();
        c.set_string_value("/flights/");
        prefix.set_const_expr(c);
        let mut call = Call::new();
        call.set_function("_+_");
        call.args_mut().push(prefix);
        call.args_mut().push(ident("tab"));
        let mut e = Expr::new();
        e.set_call_expr(call);
        e
    }

    fn render_lazy_view(id: &str, static_url: &str, ast: Option<Expr>, state: &str) -> String {
        let mut lazy = UINode::new();
        lazy.set_id(id);
        lazy.set_type(NodeType::LazyView);
        if !static_url.is_empty() {
            lazy.set_url(static_url);
        }
        if let Some(ast) = ast {
            let mut binding = StateBinding::new();
            binding.set_key("url");
            binding.set_ast(ast);
            lazy.state_bindings_mut().push(binding);
        }
        let mut placeholder = UINode::new();
        placeholder.set_id("placeholder");
        placeholder.set_type(NodeType::Text);
        placeholder.set_text_value("Loading");
        lazy.children_mut().push(placeholder);
        let mut root = UINode::new();
        root.set_id("root");
        root.set_type(NodeType::Box);
        root.children_mut().push(lazy);
        let mut screen = UIScreen::new();
        screen.set_screen_id("lazy_view_binding_test");
        screen.set_root(root);
        let frozen =
            crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
        transcode_upb_screen_direct(
            &screen,
            "/lazy_view_binding_test",
            "/_aether/styles/aether.css",
            "hash",
            state,
            true,
            &frozen,
        )
        .unwrap()
        .shell_root_html
    }

    /// A bound `url` renders its value now into `ae-lazy` and registers the binding against
    /// `ae-lazy`, right before the element, so a state change rewrites the attribute (C6).
    #[test]
    fn bound_lazy_view_url_renders_its_value_and_binds_ae_lazy() {
        let html = render_lazy_view("lv", "", Some(flights_tab()), r#"{"tab":"overview"}"#);
        assert!(html.contains(&format!(r#"{ATTR_LAZY}="/flights/overview""#)), "{html}");
        let comment = format!("<!--{ATTR_ATTR_PREFIX}lv:tab:{ATTR_LAZY}:");
        let at = html.find(&comment).unwrap_or_else(|| panic!("no ae-lazy binding: {html}"));
        let rest = &html[at..];
        let close = rest.find("-->").expect("the comment's end") + 3;
        assert!(
            rest[close..].starts_with(r#"<div id="lv""#),
            "the binding comment sits right before the lazy view: {html}"
        );
        assert!(html.contains("Loading"), "the placeholder children still render: {html}");
    }

    /// Without an id, the comment carries an empty id: the runtime binds the comment's next
    /// element sibling, never some other element that happens to have the key's name as its id.
    #[test]
    fn bound_lazy_view_without_an_id_binds_the_next_element() {
        let html = render_lazy_view("", "", Some(ident("route")), r#"{"route":"/a"}"#);
        let comment = format!("<!--{ATTR_ATTR_PREFIX}:route:{ATTR_LAZY}:");
        let at = html.find(&comment).unwrap_or_else(|| panic!("no ae-lazy binding: {html}"));
        let after = &html[at..];
        let close = after.find("-->").unwrap() + 3;
        assert!(after[close..].starts_with("<div class="), "{html}");
        assert!(html.contains(&format!(r#"{ATTR_LAZY}="/a""#)), "{html}");
    }

    /// The bound value goes through the URL policy, as the runtime's `ae-lazy` sink does; an
    /// unknown value falls back to the typed `url`.
    #[test]
    fn bound_lazy_view_url_is_policed_and_falls_back_to_the_typed_url() {
        let html =
            render_lazy_view("lv", "", Some(ident("route")), r#"{"route":"javascript:alert(1)"}"#);
        assert!(!html.contains("javascript:"), "{html}");
        assert!(html.contains(&format!(r#"{ATTR_LAZY}="about:invalid#zAetherz""#)), "{html}");

        let html = render_lazy_view("lv", "/fallback", Some(ident("route")), "{}");
        assert!(html.contains(&format!(r#"{ATTR_LAZY}="/fallback""#)), "{html}");
        assert!(html.contains(&format!("<!--{ATTR_ATTR_PREFIX}lv:route:{ATTR_LAZY}:")), "{html}");
    }

    /// A static target renders as before, with no binding comment.
    #[test]
    fn static_lazy_view_url_has_no_binding() {
        let html = render_lazy_view("lv", "feed", None, "{}");
        assert!(html.contains(&format!(r#"{ATTR_LAZY}="feed""#)), "{html}");
        assert!(!html.contains(&format!(":{ATTR_LAZY}:")), "{html}");
    }
}
