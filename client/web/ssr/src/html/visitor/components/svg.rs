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

//! SVG.

use super::super::*;

impl<'a> SinglePassVisitor<'a> {
    /// An SVG node.
    #[inline(never)]
    pub(in crate::html) fn emit_svg(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        if classes.iter().any(|c| c == "ae-nv-svg") {
            *self.has_lightbox = true;
        }
        if !classes.iter().any(|c| c == CLASS_SVG) {
            classes.push(Cow::Borrowed(CLASS_SVG));
        }
        let class_attr = if !classes.is_empty() {
            format_class_attr(classes.iter().map(|s| s.as_ref()))
        } else {
            "".to_string()
        };
        if node.has_svg_element() {
            let svg_view = node.svg_element();
            self.render_svg_element_inplace(
                &svg_view,
                true,
                &id_attr,
                &class_attr,
                &style_attr,
                &action_attr,
            );
        } else {
            self.html_buf
                .push_str(&format!("<svg{}{}{}{}>", id_attr, class_attr, style_attr, action_attr));
            for child in node.children().iter() {
                self.visit_node_inplace(&child);
            }
            self.html_buf.push_str("</svg>");
        }
    }

    pub fn render_svg_element_inplace(
        &mut self,
        svg: &layout_rust_proto::SvgElementView<'_>,
        is_root: bool,
        root_id_attr: &str,
        root_class_attr: &str,
        root_style_attr: &str,
        root_action_attr: &str,
    ) {
        // Id-less children with reactive attributes get ids derived from the
        // root's id and their child path, so their `ae-attr` bindings have an
        // element to address (the runtime finds bindings by id). Not inside a
        // repeater row, where the same subtree repeats.
        let root_id = if !svg.id().is_empty() {
            svg.id().to_str().unwrap_or("").to_string()
        } else {
            root_id_attr
                .trim()
                .strip_prefix("id=\"")
                .and_then(|r| r.split('"').next())
                .unwrap_or("")
                .to_string()
        };
        let auto_base = if is_root && self.scope_context.is_none() && !root_id.is_empty() {
            format!("{root_id}__s")
        } else {
            String::new()
        };
        self.render_svg_node(
            svg,
            is_root,
            root_id_attr,
            root_class_attr,
            root_style_attr,
            root_action_attr,
            &[],
            "",
            &auto_base,
        );
    }

    /// Renders one SVG element and its subtree. `parent_vals` are the
    /// parent's rendered attribute values (a SMIL endpoint left empty takes
    /// the animated attribute's value from there). `own_auto_id` is the id
    /// this element takes if it needs one and has none, and `child_prefix`
    /// the prefix of its children's (both "" when ids are not generated).
    #[allow(clippy::too_many_arguments)]
    pub(in crate::html) fn render_svg_node(
        &mut self,
        svg: &layout_rust_proto::SvgElementView<'_>,
        is_root: bool,
        root_id_attr: &str,
        root_class_attr: &str,
        root_style_attr: &str,
        root_action_attr: &str,
        parent_vals: &[(String, String)],
        own_auto_id: &str,
        child_prefix: &str,
    ) {
        let tag = match svg.r#type() {
            layout_rust_proto::SvgElementType::Svg => "svg",
            layout_rust_proto::SvgElementType::Line => "line",
            layout_rust_proto::SvgElementType::Rect => "rect",
            layout_rust_proto::SvgElementType::Circle => "circle",
            layout_rust_proto::SvgElementType::Ellipse => "ellipse",
            layout_rust_proto::SvgElementType::Path => "path",
            layout_rust_proto::SvgElementType::Polyline => "polyline",
            layout_rust_proto::SvgElementType::Polygon => "polygon",
            layout_rust_proto::SvgElementType::Text => "text",
            layout_rust_proto::SvgElementType::Tspan => "tspan",
            layout_rust_proto::SvgElementType::G => "g",
            layout_rust_proto::SvgElementType::Defs => "defs",
            layout_rust_proto::SvgElementType::LinearGradient => "linearGradient",
            layout_rust_proto::SvgElementType::RadialGradient => "radialGradient",
            layout_rust_proto::SvgElementType::Stop => "stop",
            layout_rust_proto::SvgElementType::ClipPath => "clipPath",
            layout_rust_proto::SvgElementType::Animate => "animate",
            layout_rust_proto::SvgElementType::AnimateTransform => "animateTransform",
            _ => {
                if is_root {
                    "svg"
                } else {
                    "g"
                }
            }
        };

        let is_container = matches!(
            svg.r#type(),
            layout_rust_proto::SvgElementType::Svg
                | layout_rust_proto::SvgElementType::G
                | layout_rust_proto::SvgElementType::Defs
                | layout_rust_proto::SvgElementType::LinearGradient
                | layout_rust_proto::SvgElementType::RadialGradient
                | layout_rust_proto::SvgElementType::ClipPath
                | layout_rust_proto::SvgElementType::Text
                | layout_rust_proto::SvgElementType::Tspan
        ) || is_root;

        let mut attrs = String::new();
        let mut slot_comments = Vec::new();
        let elem_id = svg.id().to_str().unwrap_or("");
        let root_node_id = if is_root {
            root_id_attr
                .trim()
                .strip_prefix("id=\"")
                .and_then(|r| r.split('"').next())
                .unwrap_or("")
        } else {
            ""
        };

        if is_root {
            if !root_id_attr.is_empty() {
                attrs.push_str(root_id_attr);
            } else if !elem_id.is_empty() {
                attrs.push_str(&format!(" id=\"{}\"", crate::escape_html(elem_id)));
            }
            if !root_class_attr.is_empty() {
                attrs.push_str(root_class_attr);
            }
            if !root_style_attr.is_empty() {
                attrs.push_str(root_style_attr);
            }
            if !root_action_attr.is_empty() {
                attrs.push_str(root_action_attr);
            }
            let has_playback_controls = svg.has_progress()
                || svg.has_playback_speed()
                || svg.has_progress_start()
                || svg.has_progress_end()
                || svg.has_playback_state()
                || root_action_attr.contains(ATTR_ANIMATION_COMPLETE);
            if svg.animate() {
                attrs.push_str(&format!(" {}=\"true\"", ATTR_ANIMATE));
                self.required_plugins.insert("canvas2d".to_string());
            }
            if (!svg.animate() && svg_has_smil(svg, 0)) || has_playback_controls {
                // Native SMIL plays without any script, but only a plugin can
                // restart it at hydration, pause it offscreen or under
                // reduced motion, and drive scrubbing / playback controls.
                attrs.push_str(&format!(" {}=\"true\"", ATTR_SMIL));
                self.required_plugins.insert("svg_motion".to_string());
            }
            if svg.target_fps() > 0 {
                attrs.push_str(&format!(" {}=\"{}\"", ATTR_FPS, svg.target_fps()));
            }
            if svg.hit_regions().iter().any(|r| r.width() > 0.0 && r.height() > 0.0) {
                attrs.push_str(&format!(" {}=\"true\"", ATTR_SVG_HITS));
            }
        } else if !elem_id.is_empty() {
            attrs.push_str(&format!(" id=\"{}\"", crate::escape_html(elem_id)));
        }

        if !svg.view_box().is_empty() {
            attrs.push_str(&format!(
                " viewBox=\"{}\"",
                crate::escape_html(svg.view_box().to_str().unwrap_or(""))
            ));
        }
        if !svg.preserve_aspect_ratio().is_empty() {
            attrs.push_str(&format!(
                " preserveAspectRatio=\"{}\"",
                crate::escape_html(svg.preserve_aspect_ratio().to_str().unwrap_or(""))
            ));
        }
        if !svg.text_anchor().is_empty() {
            attrs.push_str(&format!(
                " text-anchor=\"{}\"",
                crate::escape_html(svg.text_anchor().to_str().unwrap_or(""))
            ));
        }

        for (attr_name, val_bytes) in [
            ("fill-rule", svg.fill_rule()),
            ("font-weight", svg.font_weight()),
            ("font-family", svg.font_family()),
            ("dominant-baseline", svg.dominant_baseline()),
            ("gradientUnits", svg.gradient_units()),
            ("gradientTransform", svg.gradient_transform()),
            ("clip-path", svg.clip_path_ref()),
            ("mask", svg.mask_ref()),
        ] {
            let val_str = val_bytes.to_str().unwrap_or("");
            if !val_str.is_empty() {
                attrs.push_str(&format!(" {}=\"{}\"", attr_name, crate::escape_html(val_str)));
            }
        }

        if matches!(
            svg.r#type(),
            layout_rust_proto::SvgElementType::Animate
                | layout_rust_proto::SvgElementType::AnimateTransform
        ) {
            let attr_name = svg.attribute_name().to_str().unwrap_or("");
            if !attr_name.is_empty() {
                attrs.push_str(&format!(" attributeName=\"{}\"", crate::escape_html(attr_name)));
            }
            match svg.transform_type() {
                layout_rust_proto::SvgTransformType::Translate => {
                    attrs.push_str(" type=\"translate\"")
                }
                layout_rust_proto::SvgTransformType::Scale => attrs.push_str(" type=\"scale\""),
                layout_rust_proto::SvgTransformType::Rotate => attrs.push_str(" type=\"rotate\""),
                layout_rust_proto::SvgTransformType::SkewX => attrs.push_str(" type=\"skewX\""),
                layout_rust_proto::SvgTransformType::SkewY => attrs.push_str(" type=\"skewY\""),
                _ => {}
            }
            if !svg.values().is_empty() {
                let vals: Vec<&str> = svg.values().iter().filter_map(|v| v.to_str().ok()).collect();
                if vals.iter().any(|v| v.trim().is_empty()) {
                    // A from/to pair with one end left empty (`to`-only or
                    // `from`-only authoring). `values=";20"` is invalid SMIL,
                    // so the empty end becomes the attribute's own value, as
                    // on mobile: a `to` animation starts from it, and a
                    // missing `to` is the parent's rendered value. Without
                    // one the animation is dropped, as mobile ignores it.
                    let is_transform =
                        matches!(svg.r#type(), layout_rust_proto::SvgElementType::AnimateTransform);
                    match vals.as_slice() {
                        [from, to] if from.trim().is_empty() && !to.trim().is_empty() => {
                            attrs.push_str(&format!(" to=\"{}\"", crate::escape_html(to.trim())));
                        }
                        [from, to] if to.trim().is_empty() && !from.trim().is_empty() => {
                            let base = parent_vals
                                .iter()
                                .find(|(k, _)| k == attr_name)
                                .map(|(_, v)| v.as_str())
                                .filter(|_| !is_transform);
                            let Some(base) = base else {
                                warn_once(
                                    format!("smil-empty-to:{attr_name}"),
                                    &format!("[aether-ssr] dropped an animation of {attr_name:?}: it has no end value and the parent does not set one"),
                                );
                                return;
                            };
                            attrs.push_str(&format!(
                                " from=\"{}\" to=\"{}\"",
                                crate::escape_html(from.trim()),
                                crate::escape_html(base)
                            ));
                        }
                        _ => {
                            warn_once(
                                format!("smil-empty-values:{attr_name}"),
                                &format!("[aether-ssr] dropped an animation of {attr_name:?}: its values list has an empty entry"),
                            );
                            return;
                        }
                    }
                } else if !vals.is_empty() {
                    attrs.push_str(&format!(" values=\"{}\"", crate::escape_html(&vals.join(";"))));
                }
            }
            if !svg.key_times().is_empty() {
                let kt: Vec<String> =
                    svg.key_times()
                        .iter()
                        .map(|v| {
                            if v.fract() == 0.0 {
                                format!("{}", v as i64)
                            } else {
                                format!("{}", v)
                            }
                        })
                        .collect();
                attrs.push_str(&format!(" keyTimes=\"{}\"", crate::escape_html(&kt.join(";"))));
            }
            if !svg.key_splines().is_empty() {
                let ks: Vec<&str> =
                    svg.key_splines().iter().filter_map(|v| v.to_str().ok()).collect();
                if !ks.is_empty() {
                    attrs.push_str(&format!(
                        " keySplines=\"{}\"",
                        crate::escape_html(&ks.join(";"))
                    ));
                }
            }
            match svg.calc_mode() {
                layout_rust_proto::SvgCalcMode::Discrete => {
                    attrs.push_str(" calcMode=\"discrete\"")
                }
                layout_rust_proto::SvgCalcMode::Paced => attrs.push_str(" calcMode=\"paced\""),
                layout_rust_proto::SvgCalcMode::Spline => attrs.push_str(" calcMode=\"spline\""),
                layout_rust_proto::SvgCalcMode::Linear => {
                    if !svg.key_splines().is_empty() {
                        attrs.push_str(" calcMode=\"linear\"");
                    }
                }
                _ => {}
            }
            if svg.dur_ms() > 0 {
                attrs.push_str(&format!(" dur=\"{}ms\"", svg.dur_ms()));
            }
            if svg.begin_ms() > 0 {
                attrs.push_str(&format!(" begin=\"{}ms\"", svg.begin_ms()));
            }
            if svg.repeat_count() < 0.0 {
                attrs.push_str(" repeatCount=\"indefinite\"");
            } else if svg.repeat_count() > 0.0 {
                let rc = svg.repeat_count();
                if rc.fract() == 0.0 {
                    attrs.push_str(&format!(" repeatCount=\"{}\"", rc as i64));
                } else {
                    attrs.push_str(&format!(" repeatCount=\"{}\"", rc));
                }
            }
            if svg.additive_sum() {
                attrs.push_str(" additive=\"sum\"");
            }
            if svg.freeze_on_end() {
                attrs.push_str(" fill=\"freeze\"");
            }
        }

        match svg.stroke_linecap() {
            layout_rust_proto::SvgStrokeLinecap::Round => {
                attrs.push_str(" stroke-linecap=\"round\"")
            }
            layout_rust_proto::SvgStrokeLinecap::Square => {
                attrs.push_str(" stroke-linecap=\"square\"")
            }
            layout_rust_proto::SvgStrokeLinecap::Butt => {}
            _ => {}
        }

        match svg.stroke_linejoin() {
            layout_rust_proto::SvgStrokeLinejoin::Round => {
                attrs.push_str(" stroke-linejoin=\"round\"")
            }
            layout_rust_proto::SvgStrokeLinejoin::Bevel => {
                attrs.push_str(" stroke-linejoin=\"bevel\"")
            }
            layout_rust_proto::SvgStrokeLinejoin::Miter => {}
            _ => {}
        }

        // Evaluate and attach dynamic expression attributes.
        //
        // A paint (`fill`, `stroke`, `stop-color`) that names a design token
        // is written as a CSS declaration: presentation attributes do not
        // resolve `var(--token)` and would paint black. Its binding updates
        // go through CSS too (`style.fill`), so a later value can never lose
        // to the declaration.
        let auto_id = if !is_root && elem_id.is_empty() { own_auto_id } else { "" };
        let mut used_auto_id = false;
        let mut style_decls: Vec<String> = Vec::new();
        let mut own_vals: Vec<(String, String)> = Vec::new();
        let mut process_expr_attr = |attr_name: &str, expr_view: &expr_rust_proto::ExprView<'_>| {
            // `evaluate_svg_expr_at_t0` reads the item without going through
            // `eval_expr`, so a row template could not replay it.
            self.mark_row_untemplatable();
            let css_paint = svg_paint_css_property(attr_name);
            let has_frame_vars = crate::expr::expr_references_frame_vars(expr_view);
            let val_opt = if has_frame_vars {
                crate::expr::evaluate_svg_expr_at_t0(
                    expr_view,
                    self.state_val,
                    self.scope_context.as_ref(),
                )
                .or_else(|| self.eval_expr(expr_view))
            } else {
                self.eval_expr(expr_view).or_else(|| {
                    crate::expr::evaluate_svg_expr_at_t0(
                        expr_view,
                        self.state_val,
                        self.scope_context.as_ref(),
                    )
                })
            };
            if let Some(val) = val_opt {
                if !val.is_empty() {
                    match css_paint {
                        Some((css, _)) if val.trim_start().starts_with("var(") => {
                            style_decls.push(format!("{}: {}", css, val.trim()));
                        }
                        _ => {
                            attrs.push_str(&format!(
                                " {}=\"{}\"",
                                attr_name,
                                crate::escape_html(&val)
                            ));
                        }
                    }
                    own_vals.push((attr_name.to_string(), val));
                }
            }
            // The binding spec: a paint is applied through CSS.
            let spec: std::borrow::Cow<'_, str> = match css_paint {
                Some((_, camel)) => format!("style.{camel}").into(),
                None => attr_name.into(),
            };
            let attr_name: &str = &spec;
            if crate::expr::is_proto_ast_reactive(expr_view) || has_frame_vars {
                let expr_str = crate::expr::proto_ast_to_expr_string(expr_view);
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, expr_view);
                let elem_id = if !elem_id.is_empty() {
                    elem_id
                } else if !root_node_id.is_empty() {
                    root_node_id
                } else if !has_frame_vars && !auto_id.is_empty() {
                    used_auto_id = true;
                    auto_id
                } else {
                    elem_id
                };
                if has_frame_vars && elem_id.is_empty() {
                    slot_comments.push(html_comment(&format!(
                        "{}:__frame__:{}:{}",
                        ATTR_ATTR_PREFIX, attr_name, hash_key
                    )));
                } else if !elem_id.is_empty() {
                    let mut bind_keys = crate::expr::find_all_proto_input_binding_keys(expr_view);
                    if bind_keys.is_empty() {
                        bind_keys.push("sys.theme".to_string());
                    }
                    for bind_key in bind_keys {
                        let clean_key =
                            bind_key.trim_start_matches("state.").trim_start_matches("props.");
                        slot_comments.push(html_comment(&format!(
                            "{}{}:{}:{}:{}",
                            ATTR_ATTR_PREFIX, elem_id, clean_key, attr_name, hash_key
                        )));
                    }
                }
            }
        };

        if svg.has_x() {
            process_expr_attr("x", &svg.x());
        }
        if svg.has_y() {
            process_expr_attr("y", &svg.y());
        }
        if svg.has_width() {
            process_expr_attr("width", &svg.width());
        }
        if svg.has_height() {
            process_expr_attr("height", &svg.height());
        }
        if svg.has_x1() {
            process_expr_attr("x1", &svg.x1());
        }
        if svg.has_y1() {
            process_expr_attr("y1", &svg.y1());
        }
        if svg.has_x2() {
            process_expr_attr("x2", &svg.x2());
        }
        if svg.has_y2() {
            process_expr_attr("y2", &svg.y2());
        }
        if svg.has_cx() {
            process_expr_attr("cx", &svg.cx());
        }
        if svg.has_cy() {
            process_expr_attr("cy", &svg.cy());
        }
        if svg.has_r() {
            process_expr_attr("r", &svg.r());
        }
        if svg.has_rx() {
            process_expr_attr("rx", &svg.rx());
        }
        if svg.has_ry() {
            process_expr_attr("ry", &svg.ry());
        }
        if svg.has_d() {
            process_expr_attr("d", &svg.d());
        }
        if svg.has_points() {
            process_expr_attr("points", &svg.points());
        }
        if svg.has_fill() {
            process_expr_attr("fill", &svg.fill());
        }
        if svg.has_stroke() {
            process_expr_attr("stroke", &svg.stroke());
        }
        if svg.has_stroke_width() {
            process_expr_attr("stroke-width", &svg.stroke_width());
        }
        if svg.has_stroke_dasharray() {
            process_expr_attr("stroke-dasharray", &svg.stroke_dasharray());
        }
        if svg.has_stroke_dashoffset() {
            process_expr_attr("stroke-dashoffset", &svg.stroke_dashoffset());
        }
        if svg.has_opacity() {
            process_expr_attr("opacity", &svg.opacity());
        }
        if svg.has_fill_opacity() {
            process_expr_attr("fill-opacity", &svg.fill_opacity());
        }
        if svg.has_stroke_opacity() {
            process_expr_attr("stroke-opacity", &svg.stroke_opacity());
        }
        if svg.has_transform() {
            process_expr_attr("transform", &svg.transform());
        }
        if svg.has_font_size() {
            process_expr_attr("font-size", &svg.font_size());
        }
        if svg.has_offset() {
            process_expr_attr("offset", &svg.offset());
        }
        if svg.has_stop_color() {
            process_expr_attr("stop-color", &svg.stop_color());
        }
        if svg.has_stop_opacity() {
            process_expr_attr("stop-opacity", &svg.stop_opacity());
        }
        if svg.has_progress() {
            process_expr_attr(ATTR_SVG_PROGRESS, &svg.progress());
        }
        if svg.has_playback_speed() {
            process_expr_attr(ATTR_SVG_SPEED, &svg.playback_speed());
        }
        if svg.has_progress_start() {
            process_expr_attr(ATTR_SVG_START, &svg.progress_start());
        }
        if svg.has_progress_end() {
            process_expr_attr(ATTR_SVG_END, &svg.progress_end());
        }
        if svg.has_playback_state() {
            process_expr_attr(ATTR_SVG_STATE, &svg.playback_state());
        }

        if used_auto_id {
            attrs.push_str(&format!(" id=\"{}\"", crate::escape_html(auto_id)));
        }

        // The compiler forwards any SVG attribute it does not type here, so
        // the name is checked as syntax (no `on*`, attribute-name charset) and
        // the two URL-valued names go through the URL policy. A camelCase
        // presentation name (`fontSize`) is written in its SVG spelling
        // (`font-size`); the browser ignores the camelCase one.
        for (k, v) in sorted_map_entries(svg.custom_attributes()) {
            let key_str = svg_attribute_spelling(k.to_str().unwrap_or(""));
            let key_str: &str = &key_str;
            let val_str = literal_value_to_string(&v);
            if key_str.is_empty() || val_str.is_empty() {
                continue;
            }
            if let Some((css, _)) = svg_paint_css_property(key_str) {
                if val_str.trim_start().starts_with("var(") {
                    style_decls.push(format!("{}: {}", css, val_str.trim()));
                    own_vals.push((key_str.to_string(), val_str));
                    continue;
                }
            }
            if !crate::is_safe_attr_name(key_str) {
                warn_once(format!("attr-name:{key_str}"), &format!("[aether-ssr] dropped SVG attribute {key_str:?}: not a valid attribute name"));
                continue;
            }
            if key_str == "href" || key_str == "xlink:href" {
                attrs.push_str(&url_attr(key_str, &val_str));
            } else {
                attrs.push_str(&format!(" {}=\"{}\"", key_str, crate::escape_html(&val_str)));
                own_vals.push((key_str.to_string(), val_str));
            }
        }

        if !style_decls.is_empty() {
            let decls = crate::escape_html(&style_decls.join("; "));
            let root_style = root_style_attr.trim_end();
            if is_root && root_style.ends_with('"') && attrs.contains(root_style) {
                let merged = format!("{}; {}\"", &root_style[..root_style.len() - 1], decls);
                attrs = attrs.replacen(root_style, &merged, 1);
            } else {
                attrs.push_str(&format!(" style=\"{}\"", decls));
            }
        }

        for comment in &slot_comments {
            self.html_buf.push_str(comment);
        }

        let text_content_opt = if svg.has_text_content() {
            let tv = svg.text_content();
            let val = self.eval_expr(&tv).unwrap_or_default();
            if crate::expr::is_proto_ast_reactive(&tv) {
                let expr_str = crate::expr::proto_ast_to_expr_string(&tv);
                let hash_key = crate::expr::compute_expression_hash(&expr_str);
                self.ensure_manifest_entry(&hash_key, &tv);
            }
            Some(val)
        } else {
            None
        };

        if is_container || !svg.children().is_empty() || text_content_opt.is_some() {
            self.html_buf.push_str(&format!("<{}{}>", tag, attrs));
            if let Some(txt) = text_content_opt {
                self.html_buf.push_str(&crate::escape_html(&txt));
            }
            for (i, child) in svg.children().iter().enumerate() {
                let (child_id, grandchild_prefix) = if child_prefix.is_empty() {
                    (String::new(), String::new())
                } else {
                    let id = format!("{child_prefix}{i}");
                    let prefix = format!("{id}_");
                    (id, prefix)
                };
                self.render_svg_node(
                    &child,
                    false,
                    "",
                    "",
                    "",
                    "",
                    &own_vals,
                    &child_id,
                    &grandchild_prefix,
                );
            }
            if is_root {
                self.emit_svg_hit_regions(svg);
            }
            self.html_buf.push_str("</");
            self.html_buf.push_str(tag);
            self.html_buf.push('>');
        } else {
            self.html_buf.push_str(&format!("<{}{} />", tag, attrs));
        }
    }

    /// Emits transparent interactive targets for `SvgElement.hit_regions`
    /// (STATE_SEMANTICS.md §16.1): a `<rect>`, or for a region with an outline a
    /// `<polygon>` (closed) or a `<polyline>` stroked `2 * stroke_slop` wide
    /// (open), so the browser's hover cursor and tooltip follow the shape. Every
    /// target keeps `x`, `y`, `width` and `height` attributes (the bounds the
    /// runtime reads). Subgraphs emit before non-subgraph targets so child node
    /// targets paint on top while keyboard focus preserves logical region order
    /// within each group.
    fn emit_svg_hit_regions(&mut self, svg: &layout_rust_proto::SvgElementView<'_>) {
        let regions = svg.hit_regions();
        if regions.is_empty() {
            return;
        }
        let mut ordered: Vec<_> =
            regions.iter().filter(|r| r.width() > 0.0 && r.height() > 0.0).collect();
        ordered.sort_by_key(|r| {
            let kind = r.kind().to_str().unwrap_or("");
            u8::from(!kind.trim().eq_ignore_ascii_case("subgraph"))
        });
        for r in ordered {
            let id = r.id().to_str().unwrap_or("");
            let kind = r.kind().to_str().unwrap_or("");
            let label = r.label().to_str().unwrap_or("");
            let callback = r.callback().to_str().unwrap_or("");
            let tooltip = r.tooltip().to_str().unwrap_or("");
            let from = r.from_id().to_str().unwrap_or("");
            let to = r.to_id().to_str().unwrap_or("");
            let edge_name;
            let a11y_name = if !label.is_empty() {
                label
            } else if kind == "edge" && !from.is_empty() && !to.is_empty() {
                edge_name = format!("{from} → {to}");
                edge_name.as_str()
            } else {
                id
            };
            let outline: Vec<f32> = r.polygon().iter().collect();
            let n = outline.len();
            let slop = r.stroke_slop();
            let points = || {
                outline
                    .chunks(2)
                    .map(|p| format!("{},{}", p[0], p[1]))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let tag = if slop > 0.0 && n >= 4 && n & 1 == 0 {
                self.html_buf.push_str(&format!(
                    "<polyline points=\"{}\" fill=\"none\" stroke=\"transparent\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" pointer-events=\"stroke\" {}=\"{}\" ",
                    points(),
                    2.0 * slop,
                    ATTR_HIT_SLOP,
                    slop,
                ));
                "polyline"
            } else if (slop.is_nan() || slop <= 0.0) && n >= 6 && n & 1 == 0 {
                self.html_buf.push_str(&format!("<polygon points=\"{}\" ", points()));
                "polygon"
            } else {
                self.html_buf.push_str("<rect ");
                "rect"
            };
            let fill =
                if tag == "polyline" { "" } else { " fill=\"transparent\" pointer-events=\"all\"" };
            self.html_buf.push_str(&format!(
                "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{} style=\"cursor: pointer\" role=\"button\" tabindex=\"0\" aria-label=\"{}\" {}=\"{}\"",
                r.x(),
                r.y(),
                r.width(),
                r.height(),
                fill,
                crate::escape_html(a11y_name),
                ATTR_HIT_ID,
                crate::escape_html(id),
            ));
            if !kind.is_empty() {
                self.html_buf.push_str(&format!(
                    " {}=\"{}\"",
                    ATTR_HIT_KIND,
                    crate::escape_html(kind)
                ));
            }
            if !label.is_empty() {
                self.html_buf.push_str(&format!(
                    " {}=\"{}\"",
                    ATTR_HIT_LABEL,
                    crate::escape_html(label)
                ));
            }
            if !callback.is_empty() {
                self.html_buf.push_str(&format!(
                    " {}=\"{}\"",
                    ATTR_HIT_CALLBACK,
                    crate::escape_html(callback)
                ));
            }
            for (attr, value) in [(ATTR_HIT_FROM, from), (ATTR_HIT_TO, to)] {
                if !value.is_empty() {
                    self.html_buf.push_str(&format!(" {attr}=\"{}\"", crate::escape_html(value)));
                }
            }
            if !tooltip.is_empty() {
                self.html_buf.push_str(&format!(
                    " {}=\"{}\"><title>{}</title></{}>",
                    ATTR_HIT_TOOLTIP,
                    crate::escape_html(tooltip),
                    crate::escape_html(tooltip),
                    tag,
                ));
            } else {
                self.html_buf.push_str(" />");
            }
        }
    }
}
