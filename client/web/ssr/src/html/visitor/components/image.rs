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

//! Images.

use super::super::*;

impl<'a> SinglePassVisitor<'a> {
    /// An image.
    #[inline(never)]
    pub(in crate::html) fn emit_image(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, inline_styles, action_attr, id_attr, .. } = frame;
        if node.image_zoomable() {
            classes.push(Cow::Borrowed(CLASS_IMAGE_ZOOMABLE));
            *self.has_lightbox = true;
        }

        let class_attr = if !classes.is_empty() {
            format_class_attr(classes.iter().map(|s| s.as_ref()))
        } else {
            "".to_string()
        };
        let raw_src = node.url().to_str().unwrap_or("");
        let alt = node.image_alt().to_str().unwrap_or("");
        let mut img_attrs = String::new();
        if node.image_width() > 0 {
            img_attrs.push_str(&format!(" width=\"{}\"", node.image_width()));
        }
        if node.image_height() > 0 {
            img_attrs.push_str(&format!(" height=\"{}\"", node.image_height()));
        }
        if let Some(strategy) = loading_strategy_to_html(node.loading_strategy()) {
            img_attrs.push_str(&format!(" loading=\"{}\"", strategy));
        } else if node.image_priority() {
            img_attrs.push_str(" loading=\"eager\" fetchpriority=\"high\" decoding=\"async\"");
        } else {
            img_attrs.push_str(" loading=\"lazy\" decoding=\"async\"");
        }
        if let Some(priority) = fetch_priority_to_html(node.fetch_priority()) {
            img_attrs.push_str(&format!(" fetchpriority=\"{}\"", priority));
        }
        if let Some(mode) = cross_origin_to_html(node.cross_origin_mode()) {
            img_attrs.push_str(&format!(" crossorigin=\"{}\"", mode));
        }
        if let Some(policy) = referrer_policy_to_html(node.referrer_policy()) {
            img_attrs.push_str(&format!(" referrerpolicy=\"{}\"", policy));
        }
        if !node.image_srcset().is_empty() {
            img_attrs.push_str(&format!(
                " srcset=\"{}\"",
                crate::escape_html(node.image_srcset().to_str().unwrap_or(""))
            ));
        }
        if !node.image_sizes().is_empty() {
            img_attrs.push_str(&format!(
                " sizes=\"{}\"",
                crate::escape_html(node.image_sizes().to_str().unwrap_or(""))
            ));
        }
        if node.image_zoomable() {
            img_attrs.push_str(&format!(" {}=\"true\"", ATTR_ZOOMABLE));
        }
        if !node.image_full_res_url().is_empty() {
            img_attrs.push_str(&image_url_attr(
                ATTR_FULL_RES,
                node.image_full_res_url().to_str().unwrap_or(""),
            ));
        }
        if !node.image_gallery().is_empty() {
            img_attrs.push_str(&format!(
                " {}=\"{}\"",
                ATTR_GALLERY,
                crate::escape_html(node.image_gallery().to_str().unwrap_or(""))
            ));
        }
        if node.image_zoomable()
            || !node.image_gallery().is_empty()
            || !node.image_full_res_url().is_empty()
        {
            *self.has_lightbox = true;
        }
        if !node.image_placeholder().is_empty() {
            let ph = node.image_placeholder().to_str().unwrap_or("");
            if ph.starts_with("data:image") {
                img_attrs.push_str(&image_url_attr(ATTR_IMAGE_BLUR, ph));
            } else if !ph.is_empty() {
                img_attrs.push_str(&image_url_attr(ATTR_IMAGE_BLUR, ph));
                img_attrs.push_str(&format!(" {}=\"true\"", ATTR_IMAGE_SKELETON));
            }
        }
        if !node.image_error_placeholder().is_empty() {
            let err_ph = node.image_error_placeholder().to_str().unwrap_or("");
            if !err_ph.is_empty() {
                img_attrs.push_str(&image_url_attr("data-error-src", err_ph));
            }
        } else {
            for b in node.state_bindings().iter() {
                if aether_style_kv::effective_binding_field(b)
                    == Some(layout_rust_proto::BindingField::ImageErrorPlaceholder)
                {
                    if let Some(val) = self.eval_expr(&b.ast()) {
                        if !val.is_empty() {
                            img_attrs.push_str(&image_url_attr("data-error-src", &val));
                        }
                    }
                    break;
                }
            }
        }

        let mut alt_bind_ast_opt = None;
        let mut a11y_alt_fallback_ast_opt = None;
        let mut bind_ast_opt = None;
        for b in node.state_bindings().iter() {
            match aether_style_kv::effective_binding_field(b) {
                Some(layout_rust_proto::BindingField::Url) => {
                    bind_ast_opt = Some(b.ast());
                }
                Some(layout_rust_proto::BindingField::ImageAlt) => {
                    alt_bind_ast_opt = Some(b.ast());
                }
                Some(layout_rust_proto::BindingField::A11YLabel)
                    if a11y_alt_fallback_ast_opt.is_none() =>
                {
                    a11y_alt_fallback_ast_opt = Some(b.ast());
                }
                _ => {}
            }
        }
        if alt_bind_ast_opt.is_none() && alt.is_empty() {
            alt_bind_ast_opt = a11y_alt_fallback_ast_opt;
        }

        let (src_val, src_read, bind_attr, attr_comment) = if let Some(ref bind_ast) = bind_ast_opt
        {
            let (dyn_src, read) = if raw_src.is_empty() {
                let (v, r) = self.eval_expr_read(bind_ast);
                (v.unwrap_or_default(), r)
            } else {
                (self.eval_expr(bind_ast).unwrap_or_default(), None)
            };
            let effective_src = if !raw_src.is_empty() {
                raw_src.to_string()
            } else if !dyn_src.is_empty() {
                dyn_src
            } else {
                "".to_string()
            };
            let mut b_str = String::new();
            let mut comment_str = String::new();
            if crate::expr::is_proto_ast_expression(bind_ast) {
                let expr_str = crate::expr::proto_ast_to_expr_string(bind_ast);
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, bind_ast);
                let bind_key_opt = crate::expr::find_proto_input_binding_key(bind_ast);
                let bind_key = bind_key_opt.as_deref().unwrap_or(&expr_str);
                b_str = format!(
                    " {}=\"{}\" {}=\"{}\"",
                    ATTR_BIND,
                    crate::escape_html(bind_key),
                    ATTR_EXPR,
                    hash_key
                );
                if !node_id.is_empty() {
                    let mut dep_keys = crate::expr::find_all_proto_input_binding_keys(bind_ast);
                    if dep_keys.is_empty() {
                        dep_keys.push(bind_key.to_string());
                    }
                    for dep_key in dep_keys {
                        comment_str.push_str(&html_comment(&format!(
                            "{}{}:{}:src:{}",
                            ATTR_ATTR_PREFIX, node_id, dep_key, hash_key
                        )));
                    }
                }
            }
            (effective_src, read, b_str, comment_str)
        } else {
            (raw_src.to_string(), None, String::new(), String::new())
        };

        let (alt_val, alt_read, alt_comment) = if let Some(ref alt_ast) = alt_bind_ast_opt {
            let (dyn_alt, read) = if alt.is_empty() {
                let (v, r) = self.eval_expr_read(alt_ast);
                (v.unwrap_or_default(), r)
            } else {
                (self.eval_expr(alt_ast).unwrap_or_default(), None)
            };
            let effective_alt = if !alt.is_empty() {
                alt.to_string()
            } else if !dyn_alt.is_empty() {
                dyn_alt
            } else {
                "".to_string()
            };
            let mut comment_str = String::new();
            if crate::expr::is_proto_ast_expression(alt_ast) {
                let expr_str = crate::expr::proto_ast_to_expr_string(alt_ast);
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, alt_ast);
                let bind_key_opt = crate::expr::find_proto_input_binding_key(alt_ast);
                let bind_key = bind_key_opt.as_deref().unwrap_or(&expr_str);
                if !node_id.is_empty() || crate::expr::expr_contains_locale_format(alt_ast) {
                    let mut dep_keys = crate::expr::find_all_proto_input_binding_keys(alt_ast);
                    if crate::expr::expr_contains_locale_format(alt_ast) {
                        if !dep_keys.iter().any(|k| k == "sys.locale") {
                            dep_keys.push("sys.locale".to_string());
                        }
                        if !dep_keys.iter().any(|k| k == "sys.deviceLocale") {
                            dep_keys.push("sys.deviceLocale".to_string());
                        }
                    }
                    if dep_keys.is_empty() {
                        dep_keys.push(bind_key.to_string());
                    }
                    for dep_key in dep_keys {
                        comment_str.push_str(&html_comment(&format!(
                            "{}{}:{}:alt:{}",
                            ATTR_ATTR_PREFIX, node_id, dep_key, hash_key
                        )));
                    }
                }
            }
            (effective_alt, read, comment_str)
        } else {
            (alt.to_string(), None, String::new())
        };

        if !attr_comment.is_empty() {
            self.html_buf.push_str(&attr_comment);
        }
        if !alt_comment.is_empty() {
            self.html_buf.push_str(&alt_comment);
        }

        let combined_style_attr = if !inline_styles.is_empty() {
            format_style_attr(&inline_styles)
        } else {
            "".to_string()
        };

        let src_attr = if src_val.is_empty() {
            String::new()
        } else {
            // A literal source goes under the app's base path in a static
            // build's `url_base` scope; a state-bound one is the runtime's.
            let src_val = if src_read.is_none() {
                crate::url_base::asset_url(&src_val).into_owned()
            } else {
                src_val
            };
            let rendered_src = self.slot_value(src_read, &src_val, SlotEscape::ImageUrl);
            if rendered_src.is_empty() {
                String::new()
            } else {
                format!(" src=\"{}\"", rendered_src)
            }
        };

        // The `<source>`s of the enclosing `<picture>` (its box renders the
        // `<picture>` tag): the browser picks among them natively.
        self.html_buf.push_str(&picture_sources_html(node));
        self.html_buf.push_str(&format!(
            "<img{}{}{}{}{} alt=\"{}\"{}{} />",
            id_attr,
            class_attr,
            combined_style_attr,
            bind_attr,
            src_attr,
            self.slot_value(alt_read, &alt_val, SlotEscape::Html),
            img_attrs,
            action_attr
        ));
    }
}
