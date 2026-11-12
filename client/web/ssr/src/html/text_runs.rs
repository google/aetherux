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

use super::attrs::format_class_attr;
use super::attrs::format_style_attr;
use super::attrs::image_url_attr;
use super::attrs::url_attr;
use super::values::font_variation_settings_css;
use super::values::format_argb_hex_or_rgba;
use super::values::text_decoration_style_css;
use crate::constants::*;
use aether_style_kv::CssKeyword;

/// An `InlineAttachment` as an `<img>`: fixed dp size, vertical alignment, alt text and lazy
/// loading. The URL goes through the same policy as other images (`url_attr`).
pub(in crate::html) fn inline_attachment_html(
    att: &layout_rust_proto::InlineAttachmentView<'_>,
    url: &str,
) -> String {
    let mut out = String::from("<img");
    out.push_str(&image_url_attr("src", url));
    let mut styles: Vec<String> = Vec::new();
    for (name, has, dim) in
        [("width", att.has_width(), att.width()), ("height", att.has_height(), att.height())]
    {
        if has && dim.has_dp() && dim.dp().is_finite() && dim.dp() >= 0.0 {
            out.push_str(&format!(" {name}=\"{}\"", dim.dp()));
            styles.push(format!("{name}: {}px", dim.dp()));
        }
    }
    let align = match att.align() {
        layout_rust_proto::InlineAttachmentAlign::Baseline => "baseline",
        layout_rust_proto::InlineAttachmentAlign::Center => "middle",
        layout_rust_proto::InlineAttachmentAlign::Bottom => "text-bottom",
        _ => "text-bottom",
    };
    styles.push(format!("vertical-align: {align}"));
    out.push_str(&format!(
        " alt=\"{}\" loading=\"lazy\" decoding=\"async\"",
        crate::escape_html(att.alt().to_str().unwrap_or(""))
    ));
    out.push_str(&format_style_attr(&styles));
    out.push('>');
    out
}

/// The `ae-fit` spec (see `ATTR_FIT`) of a text node whose cut or font size the text_fit chunk
/// must compute, or `None` when CSS does it all (no auto-size, and an end cut with the default
/// "…", which is `line-clamp`). `static_text` is whether the node's content is server-rendered
/// once: the chunk rewrites the DOM to cut, which would fight a bound slot's updates, so bound
/// text keeps the CSS end cut (auto-size, which only sets `font-size`, still applies).
pub(in crate::html) fn text_fit_spec(
    node: &layout_rust_proto::UINodeView<'_>,
    static_text: bool,
) -> Option<String> {
    use layout_rust_proto::TextTruncation;
    let ts = node.has_layout_style().then(|| node.layout_style().text_style());
    let truncation = ts.map(|t| t.truncation()).unwrap_or(TextTruncation::Unspecified);
    let kind = match truncation {
        TextTruncation::Start => "start",
        TextTruncation::Middle => "middle",
        TextTruncation::EndAtWord => "word",
        TextTruncation::Fade => "fade",
        TextTruncation::End => "end",
        _ => "end",
    };
    let max_lines = ts.map(|t| t.max_lines()).unwrap_or(0);
    let nowrap = ts.is_some_and(|t| t.white_space().css() == "nowrap");
    let lines = if max_lines > 0 {
        max_lines
    } else if matches!(truncation, TextTruncation::Start | TextTruncation::Middle) || nowrap {
        1
    } else {
        0
    };
    let cut = static_text
        && lines > 0
        && kind != "fade"
        && (kind != "end" || node.has_truncation_indicator());
    let mut spec = serde_json::Map::new();
    if cut {
        spec.insert("t".into(), kind.into());
        spec.insert("l".into(), lines.into());
    }
    if let Some(auto) = ts.filter(|t| t.has_auto_size()).map(|t| t.auto_size()) {
        let px = |d: layout_rust_proto::DimensionValueView<'_>| {
            (d.has_dp() && d.dp().is_finite() && d.dp() > 0.0).then(|| d.dp())
        };
        let sizes: Vec<f32> = auto.candidates().iter().filter_map(px).collect();
        if !sizes.is_empty() {
            spec.insert("c".into(), sizes.into());
        } else if let (Some(min), Some(max)) = (px(auto.min_font_size()), px(auto.max_font_size()))
        {
            let step = px(auto.step()).unwrap_or(1.0);
            spec.insert("a".into(), vec![min.min(max), max.max(min), step].into());
        }
    }
    (!spec.is_empty()).then(|| serde_json::Value::Object(spec).to_string())
}

pub(in crate::html) fn styled_run_tag_and_styles(
    run: layout_rust_proto::StyledRunView<'_>,
) -> (&'static str, Vec<String>) {
    let is_bold = run.weight() >= 600;
    let is_underlined = !run.underline().is_empty();
    let run_tag = match run.semantic_tag() {
        layout_rust_proto::SemanticTag::Strong => "strong",
        layout_rust_proto::SemanticTag::B => "b",
        layout_rust_proto::SemanticTag::Em => "em",
        layout_rust_proto::SemanticTag::I => "i",
        layout_rust_proto::SemanticTag::U => "u",
        layout_rust_proto::SemanticTag::S => "s",
        layout_rust_proto::SemanticTag::Del => "del",
        layout_rust_proto::SemanticTag::Ins => "ins",
        layout_rust_proto::SemanticTag::Code => "code",
        layout_rust_proto::SemanticTag::Mark => "mark",
        layout_rust_proto::SemanticTag::Small => "small",
        layout_rust_proto::SemanticTag::Sub => "sub",
        layout_rust_proto::SemanticTag::Sup => "sup",
        layout_rust_proto::SemanticTag::Kbd => "kbd",
        layout_rust_proto::SemanticTag::Samp => "samp",
        layout_rust_proto::SemanticTag::Var => "var",
        layout_rust_proto::SemanticTag::Q => "q",
        layout_rust_proto::SemanticTag::A => "a",
        _ => {
            if !run.link_url().is_empty() {
                "a"
            } else if run.monospace() {
                "code"
            } else if is_bold
                && !run.italic()
                && !is_underlined
                && !run.strikethrough()
                && !run.has_font_color()
                && !run.has_background_color()
                && !run.has_font_size()
            {
                "strong"
            } else if run.italic()
                && !is_bold
                && !is_underlined
                && !run.strikethrough()
                && !run.has_font_color()
                && !run.has_background_color()
                && !run.has_font_size()
                && !run.has_weight()
            {
                "em"
            } else {
                "span"
            }
        }
    };

    let mut run_styles: Vec<String> = Vec::new();
    if run.has_weight()
        && run.weight() > 0
        && !(run.weight() == 700 && (run_tag == "strong" || run_tag == "b"))
    {
        run_styles.push(format!("font-weight: {}", run.weight()));
    }
    if run.italic() && run_tag != "em" && run_tag != "i" && run_tag != "var" {
        run_styles.push("font-style: italic".to_string());
    }
    let need_u = is_underlined && run_tag != "u" && run_tag != "ins";
    let need_s = run.strikethrough() && run_tag != "s" && run_tag != "del";
    if need_u && need_s {
        run_styles.push("text-decoration: underline line-through".to_string());
    } else if need_u {
        run_styles.push("text-decoration: underline".to_string());
    } else if need_s {
        run_styles.push("text-decoration: line-through".to_string());
    }
    if run.monospace() && run_tag != "code" && run_tag != "kbd" && run_tag != "samp" {
        run_styles.push("font-family: monospace".to_string());
    }
    if run.has_font_size() && run.font_size() > 0.0 {
        run_styles.push(format!("font-size: {}px", run.font_size()));
    }
    if run.has_font_color() && run.font_color() != 0 {
        run_styles.push(format!("color: {}", format_argb_hex_or_rgba(run.font_color())));
    }
    if run.has_background_color() && run.background_color() != 0 {
        run_styles
            .push(format!("background-color: {}", format_argb_hex_or_rgba(run.background_color())));
    }
    if run.has_background_radius()
        && run.background_radius() > 0.0
        && run.background_radius().is_finite()
    {
        // One rounded box per line fragment, as on mobile.
        run_styles.push(format!("border-radius: {}px", run.background_radius()));
        run_styles.push("-webkit-box-decoration-break: clone".to_string());
        run_styles.push("box-decoration-break: clone".to_string());
    }
    if let Some(s) = text_decoration_style_css(run.decoration_style()) {
        run_styles.push(format!("text-decoration-style: {s}"));
    }
    if let Some(v) = font_variation_settings_css(run.font_variations().iter()) {
        run_styles.push(format!("font-variation-settings: {v}"));
    }
    if run.has_letter_spacing() && run.letter_spacing().is_finite() && run.letter_spacing() != 0.0 {
        run_styles.push(format!("letter-spacing: {}px", run.letter_spacing()));
    }
    if let Some(family) = run_font_family_css(run.font_family().to_str().unwrap_or("")) {
        run_styles.push(format!("font-family: {family}"));
    }
    (run_tag, run_styles)
}

/// `StyledRun.font_family` as a CSS `font-family` list: generic families as they are, every
/// other name quoted, characters outside `[A-Za-z0-9 _.-]` dropped (the value is untrusted).
pub(in crate::html) fn run_font_family_css(raw: &str) -> Option<String> {
    const GENERIC: [&str; 9] = [
        "serif",
        "sans-serif",
        "monospace",
        "cursive",
        "fantasy",
        "system-ui",
        "ui-serif",
        "ui-sans-serif",
        "ui-monospace",
    ];
    let families: Vec<String> = raw
        .split(',')
        .filter_map(|name| {
            let name: String = name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '.' | '-'))
                .collect();
            let name = name.trim();
            if name.is_empty() {
                None
            } else if name.eq_ignore_ascii_case("mono") {
                // The native renderers read "mono" as monospace too.
                Some("monospace".to_string())
            } else if GENERIC.contains(&name.to_ascii_lowercase().as_str()) {
                Some(name.to_ascii_lowercase())
            } else {
                Some(format!("'{name}'"))
            }
        })
        .collect();
    if families.is_empty() {
        return None;
    }
    // Like the native renderers (`fontFamilyFromCss`), a list naming no generic family falls
    // back to the default sans face rather than to the browser's default (often a serif).
    let has_generic = families.iter().any(|f| !f.starts_with('\''));
    let mut css = families.join(", ");
    if !has_generic {
        css.push_str(", sans-serif");
    }
    Some(css)
}

/// A text node's `run:<binding_id>:<field>` state bindings (`StyledRun.binding_id`), which
/// rewrite one field of the runs with that `binding_id` (and of its truncation indicator's).
pub(in crate::html) struct RunBinding {
    pub(in crate::html) id: String,
    pub(in crate::html) field: String,
    /// The first frame's value; `None` when unset or unsafe (the run inherits the node's).
    pub(in crate::html) value: Option<String>,
    /// The manifest hash the runtime re-evaluates and the state keys that make it, when the
    /// value can change.
    pub(in crate::html) reactive: Option<(String, Vec<String>)>,
}

/// A bound run colour as CSS, or `None` (inherit) when unset or when it could escape the
/// declaration.
pub(in crate::html) fn run_binding_color_css(value: &str) -> Option<String> {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if aether_style_kv::is_unset_override_value(value)
        || value.contains(|c| matches!(c, ';' | '{' | '}' | '<' | '>' | '\\' | '"' | '\''))
        || lower.contains("url(")
        || lower.contains("expression(")
    {
        return None;
    }
    Some(value.to_string())
}

/// A bound run font size (sp, as `StyledRun.font_size`) as CSS px, or `None` (inherit).
pub(in crate::html) fn run_binding_font_size_css(value: &str) -> Option<String> {
    let size = value.trim().parse::<f64>().ok().filter(|s| s.is_finite() && *s > 0.0)?;
    Some(format!("{size}px"))
}

/// The bindings of `run`'s `binding_id`.
pub(in crate::html) fn bindings_of_run<'b>(
    run: layout_rust_proto::StyledRunView<'_>,
    bindings: &'b [RunBinding],
) -> impl Iterator<Item = &'b RunBinding> {
    let id = run.binding_id().to_str().unwrap_or("").to_string();
    bindings.iter().filter(move |b| !id.is_empty() && b.id == id)
}

/// `run`'s declarations with its bound colour and font size applied over them.
pub(in crate::html) fn styles_with_run_bindings(
    run: layout_rust_proto::StyledRunView<'_>,
    mut styles: Vec<String>,
    bindings: &[RunBinding],
) -> Vec<String> {
    for b in bindings_of_run(run, bindings) {
        let (prop, css) = match b.field.as_str() {
            aether_common::constants::RUN_BINDING_FIELD_COLOR => {
                ("color", b.value.as_deref().and_then(run_binding_color_css))
            }
            aether_common::constants::RUN_BINDING_FIELD_FONT_SIZE => {
                ("font-size", b.value.as_deref().and_then(run_binding_font_size_css))
            }
            _ => continue,
        };
        let decl_prefix = format!("{prop}:");
        styles.retain(|s| !s.starts_with(&decl_prefix));
        if let Some(css) = css {
            styles.push(format!("{prop}: {css}"));
        }
    }
    styles
}

/// `run`'s attachment URL: its bound one when it has an `attachmentUrl` binding.
pub(in crate::html) fn run_attachment_url<'r>(
    run: layout_rust_proto::StyledRunView<'r>,
    bindings: &'r [RunBinding],
) -> std::borrow::Cow<'r, str> {
    match bindings_of_run(run, bindings)
        .find(|b| b.field == aether_common::constants::RUN_BINDING_FIELD_ATTACHMENT_URL)
    {
        Some(b) => std::borrow::Cow::Borrowed(b.value.as_deref().unwrap_or("")),
        None => std::borrow::Cow::Borrowed(run.attachment().url().to_str().unwrap_or("")),
    }
}

/// An inline attachment for `ae-runs` (see `inline_attachment_html`): `{"u": src, "w": px,
/// "h": px, "v": vertical-align, "alt": text}`.
pub(in crate::html) fn inline_attachment_json(
    att: &layout_rust_proto::InlineAttachmentView<'_>,
    url: &str,
) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    obj.insert("u".to_string(), crate::safe_image_url(url).into_owned().into());
    for (name, has, dim) in
        [("w", att.has_width(), att.width()), ("h", att.has_height(), att.height())]
    {
        if has && dim.has_dp() && dim.dp().is_finite() && dim.dp() >= 0.0 {
            obj.insert(name.to_string(), dim.dp().into());
        }
    }
    let align = match att.align() {
        layout_rust_proto::InlineAttachmentAlign::Baseline => "baseline",
        layout_rust_proto::InlineAttachmentAlign::Center => "middle",
        _ => "text-bottom",
    };
    obj.insert("v".to_string(), align.into());
    let alt = att.alt().to_str().unwrap_or("");
    if !alt.is_empty() {
        obj.insert("alt".to_string(), alt.into());
    }
    serde_json::Value::Object(obj)
}

/// Serializes `runs` for `ae-runs` on a state-bound text element (or on a truncation indicator
/// template) so the web runtime can re-render styled runs when the bound text changes
/// (`STATE_SEMANTICS.md` §9). `bindings` are the node's `run:` bindings.
pub(in crate::html) fn styled_runs_json(
    runs: ::protobuf::RepeatedView<'_, layout_rust_proto::StyledRun>,
    run_classes: &[Vec<String>],
    run_action_pairs: &[Vec<(&'static str, String)>],
    bindings: &[RunBinding],
) -> String {
    let mut out = Vec::with_capacity(runs.len());
    for (i, run) in runs.iter().enumerate() {
        let (run_tag, run_styles) = styled_run_tag_and_styles(run);
        let run_styles = styles_with_run_bindings(run, run_styles, bindings);
        let mut obj = serde_json::Map::new();
        obj.insert("s".to_string(), serde_json::Value::from(run.start_index()));
        obj.insert("l".to_string(), serde_json::Value::from(run.length()));
        obj.insert("t".to_string(), serde_json::Value::from(run_tag));
        if let Some(classes) = run_classes.get(i).filter(|c| !c.is_empty()) {
            obj.insert("c".to_string(), serde_json::Value::from(classes.join(" ")));
        }
        if run_tag == "a" && !run.link_url().is_empty() {
            let raw_url = run.link_url().to_str().unwrap_or("");
            obj.insert(
                "h".to_string(),
                serde_json::Value::from(crate::safe_url(raw_url).into_owned()),
            );
        }
        if !run_styles.is_empty() {
            obj.insert("st".to_string(), serde_json::Value::from(run_styles.join("; ")));
        }
        if let Some(pairs) = run_action_pairs.get(i).filter(|p| !p.is_empty()) {
            let attrs: serde_json::Map<String, serde_json::Value> =
                pairs.iter().map(|(k, v)| (k.to_string(), v.clone().into())).collect();
            obj.insert("a".to_string(), serde_json::Value::Object(attrs));
        }
        if run.has_attachment() {
            obj.insert(
                "i".to_string(),
                inline_attachment_json(&run.attachment(), &run_attachment_url(run, bindings)),
            );
        }
        if bindings_of_run(run, bindings).next().is_some() {
            obj.insert("r".to_string(), run.binding_id().to_str().unwrap_or("").into());
        }
        out.push(serde_json::Value::Object(obj));
    }
    serde_json::Value::Array(out).to_string()
}

/// Renders `text` with `runs` (UTF-16 ranges) as inline elements. `run_classes` holds each run's
/// class list (see `SinglePassVisitor::styled_run_classes`) and `run_attrs` its extra attributes
/// (action handlers, see `SinglePassVisitor::styled_run_action_attrs`); both may be shorter than
/// `runs`. `bindings` are the node's `run:` bindings: a run they rewrite renders with their
/// first-frame values and carries `ATTR_RUN` for the runtime to update.
pub(in crate::html) fn render_styled_runs_to_html(
    html_buf: &mut String,
    text: &str,
    runs: ::protobuf::RepeatedView<'_, layout_rust_proto::StyledRun>,
    run_classes: &[Vec<String>],
    run_attrs: &[String],
    bindings: &[RunBinding],
) {
    let mut utf16_to_byte = Vec::with_capacity(text.len() + 1);
    for (byte_idx, ch) in text.char_indices() {
        utf16_to_byte.push(byte_idx);
        if ch.len_utf16() == 2 {
            utf16_to_byte.push(byte_idx);
        }
    }
    utf16_to_byte.push(text.len());
    let total_utf16 = utf16_to_byte.len() - 1;

    let mut cursor_utf16 = 0usize;
    for (run_index, run) in runs.iter().enumerate() {
        let raw_start = run.start_index();
        let raw_end = if run.length() > 0 {
            raw_start.saturating_add(run.length())
        } else {
            total_utf16 as i32
        };
        let mut start_u16 = (raw_start.max(0) as usize).min(total_utf16);
        let mut end_u16 = (raw_end.max(0) as usize).clamp(start_u16, total_utf16);
        // Snap surrogate splits outward: a UTF-16 index on a low surrogate shares `utf16_to_byte`
        // with its preceding high surrogate.
        if start_u16 > 0
            && start_u16 < total_utf16
            && utf16_to_byte[start_u16] == utf16_to_byte[start_u16 - 1]
        {
            start_u16 -= 1;
        }
        if end_u16 > start_u16
            && end_u16 < total_utf16
            && utf16_to_byte[end_u16] == utf16_to_byte[end_u16 - 1]
        {
            end_u16 += 1;
        }
        let actual_start = start_u16.max(cursor_utf16);
        if end_u16 <= actual_start {
            continue;
        }
        if actual_start > cursor_utf16 {
            let plain_slice = &text[utf16_to_byte[cursor_utf16]..utf16_to_byte[actual_start]];
            html_buf.push_str(&crate::escape_html(plain_slice));
        }
        let (run_tag, run_styles) = styled_run_tag_and_styles(run);
        let class_attr = match run_classes.get(run_index) {
            Some(classes) if !classes.is_empty() => {
                format_class_attr(classes.iter().map(String::as_str))
            }
            _ => String::new(),
        };
        let href_attr = if run_tag == "a" && !run.link_url().is_empty() {
            url_attr("href", run.link_url().to_str().unwrap_or(""))
        } else {
            String::new()
        };
        let run_styles = styles_with_run_bindings(run, run_styles, bindings);
        let style_attr = format_style_attr(&run_styles);
        let extra_attrs = run_attrs.get(run_index).map(String::as_str).unwrap_or("");
        let run_id_attr = if bindings_of_run(run, bindings).next().is_some() {
            format!(
                " {}=\"{}\"",
                ATTR_RUN,
                crate::escape_html(run.binding_id().to_str().unwrap_or(""))
            )
        } else {
            String::new()
        };

        let run_slice = &text[utf16_to_byte[actual_start]..utf16_to_byte[end_u16]];
        html_buf.push('<');
        html_buf.push_str(run_tag);
        html_buf.push_str(&class_attr);
        html_buf.push_str(&href_attr);
        html_buf.push_str(&style_attr);
        html_buf.push_str(extra_attrs);
        html_buf.push_str(&run_id_attr);
        html_buf.push('>');
        if run.has_attachment() {
            // The run covers the U+FFFC the image stands in for; any other text it covers stays.
            let att = run.attachment();
            let url = run_attachment_url(run, bindings);
            let mut placed = false;
            for piece in run_slice.split_inclusive('\u{FFFC}') {
                match piece.strip_suffix('\u{FFFC}') {
                    Some(before) if !placed => {
                        html_buf.push_str(&crate::escape_html(before));
                        html_buf.push_str(&inline_attachment_html(&att, &url));
                        placed = true;
                    }
                    _ => html_buf.push_str(&crate::escape_html(piece)),
                }
            }
            if !placed {
                html_buf.push_str(&inline_attachment_html(&att, &url));
            }
        } else {
            html_buf.push_str(&crate::escape_html(run_slice));
        }
        html_buf.push_str("</");
        html_buf.push_str(run_tag);
        html_buf.push('>');

        cursor_utf16 = end_u16;
    }
    if cursor_utf16 < total_utf16 {
        let tail_slice = &text[utf16_to_byte[cursor_utf16]..text.len()];
        html_buf.push_str(&crate::escape_html(tail_slice));
    }
}
