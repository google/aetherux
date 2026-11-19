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

//! Camera, video, audio, icons and canvas.

use super::super::*;

impl<'a> SinglePassVisitor<'a> {
    /// A camera view.
    #[cold]
    #[inline(never)]
    pub(in crate::html) fn emit_camera_view(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        *self.has_camera = true;
        if !classes.iter().any(|c| c == CLASS_CAMERA_VIEWFINDER) {
            classes.push(Cow::Borrowed(CLASS_CAMERA_VIEWFINDER));
        }
        let class_attr = if !classes.is_empty() {
            format_class_attr(classes.iter().map(|s| s.as_ref()))
        } else {
            "".to_string()
        };

        let facing = match node.camera_facing() {
            layout_rust_proto::CameraFacing::Front => "front".to_string(),
            layout_rust_proto::CameraFacing::Back => "back".to_string(),
            _ => node
                .html_passthrough()
                .get("facing")
                .map(|v| literal_value_to_string(&v))
                .or_else(|| {
                    node.layout_style()
                        .css_passthrough()
                        .get("facing")
                        .map(|s| s.to_str().unwrap_or("").to_string())
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "back".to_string()),
        };

        let mut camera_attrs =
            format!(" {}=\"\" data-facing=\"{}\"", ATTR_CAMERA, crate::escape_html(&facing));

        let has_barcode = node.component_props().contains_key(TRIGGER_BARCODE_SCANNED)
            || node.html_passthrough().contains_key(TRIGGER_BARCODE_SCANNED)
            || node.component_props().contains_key("barcodeScannerSettings")
            || node.html_passthrough().contains_key("barcodeScannerSettings")
            || node.layout_style().css_passthrough().contains_key("on-barcode-scanned")
            || node
                .actions()
                .iter()
                .any(|a| a.trigger().to_str().unwrap_or("").contains("Barcode"));
        if has_barcode {
            camera_attrs.push_str(" data-barcode-scan=\"true\"");
        }

        self.html_buf.push_str(&format!(
            "<div{}{}{}{}{}>",
            id_attr, class_attr, style_attr, action_attr, camera_attrs
        ));

        // Embedded mechanical video surface
        self.html_buf.push_str(&format!(
            "<video class=\"{}\" playsinline autoplay muted></video>",
            CLASS_CAMERA_VIDEO
        ));

        // Children overlay container
        self.html_buf.push_str(&format!("<div class=\"{}\">", CLASS_CAMERA_CONTENT));
        for child in node.children().iter() {
            self.visit_node_inplace(&child);
        }
        self.html_buf.push_str("</div>");

        self.html_buf.push_str("</div>");
    }

    /// A video.
    pub(in crate::html) fn emit_video(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { classes, inline_styles, action_attr, id_attr, .. } = frame;
        let class_attr = if !classes.is_empty() {
            format_class_attr(classes.iter().map(|s| s.as_ref()))
        } else {
            "".to_string()
        };
        let src = if !node.media_src().is_empty() {
            node.media_src().to_str().unwrap_or("")
        } else {
            node.url().to_str().unwrap_or("")
        };
        let poster = node.media_poster().to_str().unwrap_or("");
        let mut video_attrs = String::new();
        if !src.is_empty() {
            video_attrs.push_str(&url_attr("src", src));
        }
        if !poster.is_empty() {
            video_attrs.push_str(&image_url_attr("poster", poster));
        }
        if node.media_auto_play() {
            video_attrs.push_str(" autoplay");
        }
        if node.media_muted() {
            video_attrs.push_str(" muted");
        }
        if node.media_loop() {
            video_attrs.push_str(" loop");
        }
        // Unset means Aether's default, which is to show controls and
        // to play inline; only an explicit false suppresses them.
        if !node.has_media_controls_visible() || node.media_controls_visible() {
            video_attrs.push_str(" controls");
        }
        if !node.has_plays_inline() || node.plays_inline() {
            video_attrs.push_str(" playsinline");
        }
        if let Some(preload) = media_preload_to_html(node.media_preload()) {
            video_attrs.push_str(&format!(" preload=\"{}\"", preload));
        }
        if let Some(mode) = cross_origin_to_html(node.cross_origin_mode()) {
            video_attrs.push_str(&format!(" crossorigin=\"{}\"", mode));
        }
        if node.has_media_playback_rate() {
            let rate = node.media_playback_rate();
            if (rate - 1.0).abs() > f32::EPSILON && rate > 0.0 {
                video_attrs.push_str(&format!(" data-playback-rate=\"{}\"", rate));
            }
        }
        video_attrs.push_str(&self.media_session_attrs(node, true));
        let all_s = inline_styles.clone();
        let combined_style_attr =
            if !all_s.is_empty() { format_style_attr(&all_s) } else { "".to_string() };

        let has_children = node.children().len() > 0;
        if has_children {
            self.html_buf.push_str(&format!(
                "<video{}{}{}{}{}>",
                id_attr, class_attr, combined_style_attr, action_attr, video_attrs
            ));
            for child in node.children().iter() {
                self.visit_node_inplace(&child);
            }
            self.html_buf.push_str("</video>");
        } else {
            self.html_buf.push_str(&format!(
                "<video{}{}{}{}{}></video>",
                id_attr, class_attr, combined_style_attr, action_attr, video_attrs
            ));
        }
    }

    /// An audio element.
    pub(in crate::html) fn emit_audio(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { classes, action_attr, id_attr, style_attr, .. } = frame;
        let class_attr = if !classes.is_empty() {
            format_class_attr(classes.iter().map(|s| s.as_ref()))
        } else {
            "".to_string()
        };
        let src = node.url().to_str().unwrap_or("");
        let mut audio_attrs = String::new();
        if !src.is_empty() {
            audio_attrs.push_str(&url_attr("src", src));
        }
        // Unset means Aether's default, which is to show controls.
        if !node.has_media_controls_visible() || node.media_controls_visible() {
            audio_attrs.push_str(" controls");
        }
        if node.media_auto_play() {
            audio_attrs.push_str(" autoplay");
        }
        if node.media_loop() {
            audio_attrs.push_str(" loop");
        }
        if node.media_muted() {
            audio_attrs.push_str(" muted");
        }
        if let Some(preload) = media_preload_to_html(node.media_preload()) {
            audio_attrs.push_str(&format!(" preload=\"{}\"", preload));
        }
        if let Some(mode) = cross_origin_to_html(node.cross_origin_mode()) {
            audio_attrs.push_str(&format!(" crossorigin=\"{}\"", mode));
        }
        if node.has_media_playback_rate() {
            let rate = node.media_playback_rate();
            if (rate - 1.0).abs() > f32::EPSILON && rate > 0.0 {
                audio_attrs.push_str(&format!(" data-playback-rate=\"{}\"", rate));
            }
        }
        audio_attrs.push_str(&self.media_session_attrs(node, false));

        let has_children = node.children().len() > 0;
        if has_children {
            self.html_buf.push_str(&format!(
                "<audio{}{}{}{}{}>",
                id_attr, class_attr, style_attr, action_attr, audio_attrs
            ));
            for child in node.children().iter() {
                self.visit_node_inplace(&child);
            }
            self.html_buf.push_str("</audio>");
        } else {
            self.html_buf.push_str(&format!(
                "<audio{}{}{}{}{}></audio>",
                id_attr, class_attr, style_attr, action_attr, audio_attrs
            ));
        }
    }

    /// The media-session attributes of a `<video>` / `<audio>` (STATE_SEMANTICS.md §23), as the
    /// node asks for them; the runtime's media plugin clamps them to the page's `__AE_MEDIA__`
    /// policy and the route's trust:
    ///
    /// - `data-media-session` and `data-media-{title,artist,album,artwork,duration}`: the
    ///   now-playing metadata, bound fields evaluated for the first paint;
    /// - `data-media-background="audio"`;
    /// - `data-pip="manual|auto"` on a video, else `disablepictureinpicture` (no PiP button);
    /// - `data-remote-playback`, else `disableremoteplayback` (no cast / AirPlay button).
    fn media_session_attrs(&self, node: &layout_rust_proto::UINodeView<'a>, video: bool) -> String {
        let mut out = String::new();
        if node.has_media_session() {
            let meta = node.media_session();
            let duration = meta.duration_seconds();
            let mut fields: [(&str, String); 5] = [
                ("title", meta.title().to_str().unwrap_or("").to_string()),
                ("artist", meta.artist().to_str().unwrap_or("").to_string()),
                ("album", meta.album().to_str().unwrap_or("").to_string()),
                ("artwork", meta.artwork_url().to_str().unwrap_or("").to_string()),
                (
                    "duration",
                    if duration.is_finite() && duration > 0.0 {
                        duration.to_string()
                    } else {
                        String::new()
                    },
                ),
            ];
            for sb in node.state_bindings().iter() {
                let key = aether_style_kv::effective_binding_key(sb);
                let Some(field) = key.strip_prefix("mediaSession.") else { continue };
                if let Some(slot) = fields.iter_mut().find(|(f, _)| *f == field) {
                    if let Some(v) = self.eval_expr(&sb.ast()) {
                        slot.1 = v;
                    }
                }
            }
            out.push_str(" data-media-session=\"\"");
            for (field, value) in fields.iter() {
                if value.is_empty() {
                    continue;
                }
                if *field == "artwork" {
                    out.push_str(&image_url_attr("data-media-artwork", value));
                } else {
                    out.push_str(&format!(
                        " data-media-{}=\"{}\"",
                        field,
                        crate::escape_html(value)
                    ));
                }
            }
        }
        if node.media_background() == layout_rust_proto::MediaBackgroundPolicy::Audio {
            out.push_str(" data-media-background=\"audio\"");
        }
        if video {
            match node.media_pip() {
                layout_rust_proto::MediaPipPolicy::Manual => out.push_str(" data-pip=\"manual\""),
                layout_rust_proto::MediaPipPolicy::Auto => out.push_str(" data-pip=\"auto\""),
                _ => out.push_str(" disablepictureinpicture"),
            }
        }
        if node.media_remote_playback() {
            out.push_str(" data-remote-playback=\"\"");
        } else {
            out.push_str(" disableremoteplayback");
        }
        out
    }

    /// An icon.
    pub(in crate::html) fn emit_icon(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, resolved_base, action_attr, id_attr, style_attr, .. } = frame;
        if !classes.iter().any(|c| c == "ae-icon") {
            classes.push(Cow::Borrowed("ae-icon"));
        }
        let class_attr = if !classes.is_empty() {
            format_class_attr(classes.iter().map(|s| s.as_ref()))
        } else {
            "".to_string()
        };
        let mut raw_name = node.text_value().to_str().unwrap_or("").to_string();
        if raw_name.is_empty() {
            raw_name = node.form_field_name().to_str().unwrap_or("").to_string();
        }
        if raw_name.is_empty() {
            if let Some(prop) = node.component_props().get("name") {
                raw_name = prop.string_value().to_str().unwrap_or("").to_string();
            }
        }
        let css_weight = resolved_base.text_style().font_weight() as i32;
        let bundle_opt = self.frozen_registry.icons.as_deref();
        let mut branch_literals = Vec::new();
        for sb in node.state_bindings().iter() {
            let b_key = aether_style_kv::effective_binding_key(sb);
            if matches!(
                aether_style_kv::effective_binding_field(sb),
                Some(
                    layout_rust_proto::BindingField::FormFieldName
                        | layout_rust_proto::BindingField::Value
                )
            ) || b_key == "name"
            {
                collect_icon_expr_literals(&sb.ast(), self.state_val, &mut branch_literals);
                if let Some(evaluated) = self.eval_expr(&sb.ast()) {
                    if !evaluated.is_empty() {
                        raw_name = evaluated;
                        break;
                    }
                }
            }
        }
        // Pre-inline `<symbol>` definitions for all reachable literal branches of a state-bound
        // icon expression so client-side state toggles swap `<use href="#...">` without fetching.
        if !branch_literals.is_empty() {
            if let Some(sym_map) = self.icon_symbols.as_deref_mut() {
                for cand in &branch_literals {
                    let branch_res =
                        resolve_web_icon(cand, node.icon_fill(), css_weight, bundle_opt);
                    if let Some((sym_id, sym_xml, _)) = branch_res.symbol {
                        sym_map.entry(sym_id).or_insert(sym_xml);
                    }
                }
            }
        }
        let resolved = resolve_web_icon(&raw_name, node.icon_fill(), css_weight, bundle_opt);
        let mut icon_attrs = format!(" data-icon=\"{}\"", crate::escape_html(&resolved.data_icon));
        if node.mirror_in_rtl() || resolved.mirror_rtl {
            icon_attrs.push_str(" data-rtl-mirror=\"true\"");
        }
        // Fill only; the corner style (`icon-style.family`) reaches CSS as the
        // `--icon-style-family` custom property, which knows the app's tokens.
        match node.icon_fill() {
            layout_rust_proto::IconFill::Outline => {
                icon_attrs.push_str(" data-icon-fill=\"outline\"")
            }
            layout_rust_proto::IconFill::Filled => {
                icon_attrs.push_str(" data-icon-fill=\"filled\"")
            }
            _ if resolved.implies_outline => icon_attrs.push_str(" data-icon-fill=\"outline\""),
            _ => {}
        }
        let inner = resolved.into_inner_html(&mut self.icon_symbols);
        if !node.a11y_label().is_empty() || action_attr.contains(" aria-label=") {
            if !action_attr.contains(" role=") {
                icon_attrs.push_str(" role=\"img\"");
            }
        } else if !action_attr.contains(" aria-hidden=") {
            icon_attrs.push_str(" aria-hidden=\"true\"");
        }
        self.html_buf.push_str(&format!(
            "<span{}{}{}{}{}>{}</span>",
            id_attr, class_attr, style_attr, action_attr, icon_attrs, inner
        ));
    }

    /// A canvas.
    #[cold]
    #[inline(never)]
    pub(in crate::html) fn emit_canvas(
        &mut self,
        node: &layout_rust_proto::UINodeView<'a>,
        _kind: Kind<'a>,
        _node_id: &str,
        frame: NodeFrame<'a>,
    ) {
        let NodeFrame { mut classes, action_attr, id_attr, style_attr, .. } = frame;
        if (node.r#type() == layout_rust_proto::NodeType::Canvas || node.has_canvas_2d())
            && !classes.iter().any(|c| c == CLASS_CANVAS)
        {
            classes.push(Cow::Borrowed(CLASS_CANVAS));
        }
        let class_attr = if !classes.is_empty() {
            format_class_attr(classes.iter().map(|s| s.as_ref()))
        } else {
            "".to_string()
        };
        let mut canvas_attrs = String::new();
        let cfg = node.canvas_2d();
        if node.has_canvas_2d() && cfg.has_width() {
            if let Some(w_val) = self.eval_expr(&cfg.width()) {
                if !w_val.is_empty() {
                    canvas_attrs.push_str(&format!(" width=\"{}\"", crate::escape_html(&w_val)));
                }
            }
        } else if let Some(w) = node.html_passthrough().get("width") {
            canvas_attrs.push_str(&format!(
                " width=\"{}\"",
                crate::escape_html(w.string_value().to_str().unwrap_or(""))
            ));
        }
        if node.has_canvas_2d() && cfg.has_height() {
            if let Some(h_val) = self.eval_expr(&cfg.height()) {
                if !h_val.is_empty() {
                    canvas_attrs.push_str(&format!(" height=\"{}\"", crate::escape_html(&h_val)));
                }
            }
        } else if let Some(h) = node.html_passthrough().get("height") {
            canvas_attrs.push_str(&format!(
                " height=\"{}\"",
                crate::escape_html(h.string_value().to_str().unwrap_or(""))
            ));
        }
        if node.has_canvas_2d() || node.r#type() == layout_rust_proto::NodeType::Canvas {
            canvas_attrs.push_str(&format!(" {}=\"true\"", ATTR_CANVAS));
            if cfg.animate() {
                canvas_attrs.push_str(&format!(" {}=\"true\"", ATTR_ANIMATE));
            }
            if cfg.target_fps() > 0 {
                canvas_attrs.push_str(&format!(" {}=\"{}\"", ATTR_FPS, cfg.target_fps()));
            }
            let draw_fn = cfg.draw_fn().to_str().unwrap_or("");
            if !draw_fn.is_empty() {
                canvas_attrs.push_str(&format!(
                    " {}=\"{}\"",
                    ATTR_DRAW_FN,
                    crate::escape_html(draw_fn)
                ));
                // The lazy canvas2d chunk is preloaded only on pages
                // that draw.
                self.required_plugins.insert("canvas2d".to_string());
            }
            if !cfg.watch_keys().is_empty() {
                let keys: Vec<&str> = cfg
                    .watch_keys()
                    .iter()
                    .filter_map(|k| k.to_str().ok())
                    .filter(|k| !k.is_empty())
                    .collect();
                if !keys.is_empty() {
                    canvas_attrs.push_str(&format!(
                        " {}=\"{}\"",
                        ATTR_WATCH,
                        crate::escape_html(&keys.join(","))
                    ));
                }
            }
        }
        if (!node.a11y_label().is_empty() || action_attr.contains(" aria-label="))
            && !action_attr.contains(" role=")
        {
            canvas_attrs.push_str(" role=\"img\"");
        }
        let has_children = node.children().len() > 0;
        let fallback_text = node.text_value().to_str().unwrap_or("");
        if has_children {
            self.html_buf.push_str(&format!(
                "<canvas{}{}{}{}{}>",
                id_attr, class_attr, style_attr, action_attr, canvas_attrs
            ));
            for child in node.children().iter() {
                self.visit_node_inplace(&child);
            }
            self.html_buf.push_str("</canvas>");
        } else if !fallback_text.is_empty() {
            self.html_buf.push_str(&format!(
                "<canvas{}{}{}{}{}>{}</canvas>",
                id_attr,
                class_attr,
                style_attr,
                action_attr,
                canvas_attrs,
                crate::escape_html(fallback_text)
            ));
        } else {
            self.html_buf.push_str(&format!(
                "<canvas{}{}{}{}{}></canvas>",
                id_attr, class_attr, style_attr, action_attr, canvas_attrs
            ));
        }
    }
}
