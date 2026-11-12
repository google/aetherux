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

use super::attrs::url_attr;

/// One rich-text run from `formatMessageRuns` (UTF-16 offsets).
#[derive(serde::Deserialize)]
pub(in crate::html) struct RichRun {
    tag: String,
    start: usize,
    length: usize,
}

/// The HTML element (and optional `href`) a `<Trans components>` entry renders
/// as, or `None` when the message tag has no component (rendered as plain text).
pub(in crate::html) fn rich_component_element(
    node: &layout_rust_proto::UINodeView<'_>,
    tag: &str,
) -> Option<(&'static str, String)> {
    let component = node.rich_text_components().iter().find(|c| c.tag() == tag)?;
    let style = component.style();
    let element = match style.semantic_tag() {
        layout_rust_proto::SemanticTag::B => "b",
        layout_rust_proto::SemanticTag::Strong => "strong",
        layout_rust_proto::SemanticTag::I => "i",
        layout_rust_proto::SemanticTag::Em => "em",
        layout_rust_proto::SemanticTag::Code => "code",
        layout_rust_proto::SemanticTag::A => "a",
        _ if !style.link_url().is_empty() => "a",
        _ => "span",
    };
    let href = if element == "a" {
        style.link_url().to_str().unwrap_or("").to_string()
    } else {
        String::new()
    };
    Some((element, href))
}

/// A rich-text component's action attributes by catalog tag
/// (`SinglePassVisitor::styled_run_action_pairs` of its `style`).
pub(in crate::html) type RichComponentAttrs =
    std::collections::HashMap<String, Vec<(&'static str, String)>>;

/// The `ae-rich-c` attribute value: `{"<tag>":["<element>","<href>"?,{"<attr>":"<value>"}?]}`
/// (the href is `""` when only attributes follow).
pub(in crate::html) fn rich_components_json(
    node: &layout_rust_proto::UINodeView<'_>,
    attrs: &RichComponentAttrs,
) -> String {
    let mut map = serde_json::Map::new();
    for component in node.rich_text_components().iter() {
        let tag = component.tag().to_str().unwrap_or("");
        if let Some((element, href)) = rich_component_element(node, tag) {
            let mut entry = vec![serde_json::Value::from(element)];
            let extra = attrs.get(tag).filter(|a| !a.is_empty());
            if !href.is_empty() || extra.is_some() {
                let href = if href.is_empty() { href } else { crate::safe_url(&href).into_owned() };
                entry.push(serde_json::Value::from(href));
            }
            if let Some(extra) = extra {
                let obj: serde_json::Map<String, serde_json::Value> =
                    extra.iter().map(|(k, v)| (k.to_string(), v.clone().into())).collect();
                entry.push(serde_json::Value::Object(obj));
            }
            map.insert(tag.to_string(), serde_json::Value::Array(entry));
        }
    }
    serde_json::Value::Object(map).to_string()
}

/// Escapes `text` for HTML, rendering `\n` (from `<br/>`) as `<br>`.
pub(in crate::html) fn push_rich_plain(html_buf: &mut String, text: &str) {
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            html_buf.push_str("<br>");
        }
        crate::escape_html_into(html_buf, line);
    }
}

/// Renders a localized rich-text message: `text` is the plain
/// `formatMessage` output and `runs_json` the `formatMessageRuns` output.
/// Runs nest (outer runs precede inner ones); overlapping runs are dropped.
/// All text is escaped; only allowlisted elements are emitted.
pub(in crate::html) fn render_rich_text_to_html(
    html_buf: &mut String,
    text: &str,
    runs_json: &str,
    node: &layout_rust_proto::UINodeView<'_>,
    attrs: &RichComponentAttrs,
) {
    let mut runs: Vec<RichRun> = serde_json::from_str(runs_json).unwrap_or_default();
    runs.sort_by(|a, b| a.start.cmp(&b.start).then(b.length.cmp(&a.length)));
    let mut utf16_to_byte = Vec::with_capacity(text.len() + 1);
    for (byte_idx, ch) in text.char_indices() {
        utf16_to_byte.push(byte_idx);
        if ch.len_utf16() == 2 {
            utf16_to_byte.push(byte_idx);
        }
    }
    utf16_to_byte.push(text.len());
    let total = utf16_to_byte.len() - 1;
    let mut next = 0usize;
    render_rich_range(html_buf, text, &utf16_to_byte, &runs, &mut next, 0, total, node, attrs);
}

#[allow(clippy::too_many_arguments)]
pub(in crate::html) fn render_rich_range(
    html_buf: &mut String,
    text: &str,
    utf16_to_byte: &[usize],
    runs: &[RichRun],
    next: &mut usize,
    start: usize,
    end: usize,
    node: &layout_rust_proto::UINodeView<'_>,
    attrs: &RichComponentAttrs,
) {
    let slice = |a: usize, b: usize| -> &str {
        match (utf16_to_byte.get(a), utf16_to_byte.get(b)) {
            (Some(&x), Some(&y)) if x <= y => text.get(x..y).unwrap_or(""),
            _ => "",
        }
    };
    let mut cursor = start;
    while let Some(run) = runs.get(*next) {
        let run_start = run.start;
        if run_start >= end {
            break;
        }
        *next += 1;
        let run_end = run_start.saturating_add(run.length).min(end);
        if run_start < cursor || run_end <= run_start {
            continue;
        }
        push_rich_plain(html_buf, slice(cursor, run_start));
        let element = rich_component_element(node, &run.tag);
        if let Some((tag, href)) = &element {
            html_buf.push('<');
            html_buf.push_str(tag);
            if !href.is_empty() {
                html_buf.push_str(&url_attr("href", href));
            }
            for (k, v) in attrs.get(&run.tag).into_iter().flatten() {
                html_buf.push_str(&format!(" {k}=\"{}\"", crate::escape_html(v)));
            }
            html_buf.push('>');
        }
        render_rich_range(
            html_buf,
            text,
            utf16_to_byte,
            runs,
            next,
            run_start,
            run_end,
            node,
            attrs,
        );
        if let Some((tag, _)) = &element {
            html_buf.push_str("</");
            html_buf.push_str(tag);
            html_buf.push('>');
        }
        cursor = run_end;
    }
    push_rich_plain(html_buf, slice(cursor, end));
}
