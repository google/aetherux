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

use super::tags::list_marker_style_to_html;
use crate::constants::*;

/// Whether `node` is a chip (`ae-chip`), whose variant and size are chip classes, not button ones.
pub(in crate::html) fn is_chip_node(node: &layout_rust_proto::UINodeView<'_>) -> bool {
    node.class_selectors().iter().any(|c| c.to_str().ok() == Some(CLASS_CHIP))
}

/// The attribute a bound ARIA state key renders as, for the states a selected chip carries.
#[inline]
pub(in crate::html) fn bound_aria_state_attr(key: &str) -> Option<&'static str> {
    match key {
        "aria-pressed" | "ariaPressed" | "a11yPressed" => Some("aria-pressed"),
        "aria-selected" | "ariaSelected" | "a11ySelected" => Some("aria-selected"),
        _ => None,
    }
}

/// Whether an evaluated binding counts as on: anything but empty, `false`, `0`, `null` or
/// `undefined` (as `initial_semantic_flags` reads it).
#[inline]
pub(in crate::html) fn is_truthy_text(v: &str) -> bool {
    !matches!(v.trim(), "" | "false" | "0" | "null" | "undefined")
}

/// ` class="a b c"`, or `""` when there are no classes. Every class is
/// attribute-escaped: class names come from the layout (`class_selectors`)
/// and from proto strings such as `drawer_direction`, and this is the only
/// place they are written.
#[inline]
pub fn format_class_attr<I, S>(classes: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut iter = classes.into_iter();
    if let Some(first) = iter.next() {
        let first_str = first.as_ref();
        let mut s = String::with_capacity(32);
        s.push_str(" class=\"");
        crate::escape_html_into(&mut s, first_str);
        for c in iter {
            s.push(' ');
            crate::escape_html_into(&mut s, c.as_ref());
        }
        s.push('"');
        s
    } else {
        String::new()
    }
}

/// ` style="a; b; c"`, or `""` when there are no declarations. Every
/// declaration is attribute-escaped: `inline_styles` carries evaluated
/// bindings, and the state they are evaluated against includes the request's
/// `state_json`, so a value such as `red" onmouseover="...` is
/// request-reachable. `&quot;` inside the attribute reads back as `"` for the
/// CSS parser, so quoted `font-family` names and `url(...)` are unaffected.
#[inline]
pub fn format_style_attr<I, S>(styles: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut iter = styles.into_iter();
    if let Some(first) = iter.next() {
        let first_str = first.as_ref();
        let mut s = String::with_capacity(48);
        s.push_str(" style=\"");
        crate::escape_html_into(&mut s, first_str);
        for st in iter {
            s.push_str("; ");
            crate::escape_html_into(&mut s, st.as_ref());
        }
        s.push('"');
        s
    } else {
        String::new()
    }
}

#[inline]
pub(in crate::html) fn html_comment(payload: &str) -> String {
    let payload = crate::comment_safe(payload);
    let mut s = String::with_capacity(payload.len() + 7);
    s.push_str("<!--");
    s.push_str(&payload);
    s.push_str("-->");
    s
}

/// The class on a button rendered as a link (an external target; see `emit_button`),
/// so the web stylesheets lay it out like a `<button>` without restyling other links.
pub(in crate::html) const CLASS_LINK_BUTTON: &str = "ae-link-button";

/// Whether `url` is an absolute `http://` / `https://` URL: a target outside the app's
/// routes. Lowercase only, the same test the runtime uses to leave a target to the
/// browser (`aether.ts`); anything else it routes itself.
#[inline]
pub(in crate::html) fn is_external_http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// ` name="url"` for an attribute the browser navigates to or loads from
/// (`href`, `src`, `action`, `formaction`, `poster`, `ae-to`, ...). The URL
/// goes through [`crate::safe_url`] -- relative, `http(s):`, `mailto:` and
/// `tel:` pass, anything else (`javascript:`, `data:`, `vbscript:`, ...) is
/// replaced by [`crate::URL_INVALID`] -- and is then attribute-escaped. URLs
/// reach these attributes from state bindings evaluated against the request's
/// `state_json`, so this is a request-reachable sink, not a layout one.
#[inline]
pub(in crate::html) fn url_attr(name: &str, url: &str) -> String {
    // Inside a static build's `url_base` scope, root-absolute links and
    // loads go under the app's base path (`href`: the route's page URL;
    // `src` / `poster` / `data`: the file). `ae-to` stays the canonical
    // route; the runtime resolves it. `action` / `formaction` name endpoints.
    let url = match name {
        "href" | "xlink:href" => crate::url_base::page_link(url),
        "src" | "poster" | "data" => crate::url_base::asset_url(url),
        _ => std::borrow::Cow::Borrowed(url),
    };
    let mut s = String::with_capacity(name.len() + url.len() + 4);
    s.push(' ');
    s.push_str(name);
    s.push_str("=\"");
    crate::escape_html_into(&mut s, &crate::safe_url(&url));
    s.push('"');
    s
}

/// [`url_attr`] for an image source, which additionally accepts `data:image/`
/// URLs (LQIP placeholders; see [`crate::safe_image_url`]).
#[inline]
pub(in crate::html) fn image_url_attr(name: &str, url: &str) -> String {
    let url = crate::url_base::asset_url(url);
    let mut s = String::with_capacity(name.len() + url.len() + 4);
    s.push(' ');
    s.push_str(name);
    s.push_str("=\"");
    crate::escape_html_into(&mut s, &crate::safe_image_url(&url));
    s.push('"');
    s
}

/// The `<source>` tags of an image's `image_sources`, in order (empty when it has none). Like
/// the `<img>`'s own `srcset`, the candidates are escaped but not rewritten.
pub(in crate::html) fn picture_sources_html(node: &layout_rust_proto::UINodeView<'_>) -> String {
    let mut out = String::new();
    for source in node.image_sources() {
        out.push_str("<source");
        for (name, value) in [
            ("media", source.media()),
            ("type", source.r#type()),
            ("srcset", source.srcset()),
            ("sizes", source.sizes()),
        ] {
            let value = value.to_str().unwrap_or_default();
            if !value.is_empty() {
                out.push_str(&format!(" {name}=\"{}\"", crate::escape_html(value)));
            }
        }
        out.push_str(" />");
    }
    out
}

/// Whether an evaluated binding value is on, as the runtime's `isTruthy` reads it.
#[inline]
pub(in crate::html) fn is_truthy_value(v: &str) -> bool {
    !matches!(v.trim(), "" | "false" | "0" | "null" | "undefined" | "NaN")
}

/// `raw` when every character may appear in a CSS identifier or a timing function, else
/// `fallback`: the value lands in a stylesheet rule.
#[inline]
pub(in crate::html) fn css_safe_token<'v>(raw: &'v str, fallback: &'v str) -> &'v str {
    if !raw.is_empty()
        && raw.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ',' | '(' | ')' | ' ')
        })
    {
        raw
    } else {
        fallback
    }
}

/// Where the first real opening tag in a rendered fragment ends.
///
/// A fragment is rendered before the renderer knows everything it needs to say
/// about it, so bookkeeping attributes are spliced into the opening tag
/// afterwards. Leading comments are stepped over because a fragment routinely
/// begins with one. `None` means there was no tag to annotate — a bare text
/// fragment, say — and the caller should emit it untouched.
pub(in crate::html) fn open_tag_end(html: &str) -> Option<usize> {
    let mut start = 0;
    while start < html.len() {
        if html[start..].starts_with("<!--") {
            let end_comment = html[start..].find("-->")?;
            start += end_comment + 3;
            continue;
        }
        let tag_start = start + html[start..].find('<')?;
        if html[tag_start..].starts_with("<!--") {
            start = tag_start;
            continue;
        }
        return html[tag_start..].find('>').map(|pos| tag_start + pos);
    }
    None
}

/// Appends a list row's ` ae-item` attribute for the row at `index`, where
/// `prev` is the index of the list's previous tagged row (`None` before the
/// first), and records `index` as the new previous row.
///
/// The value is left out when the row stands for the index right after the
/// previous tagged row's (0 for the first) -- every row of an ordinary list.
/// The runtime counts a bare `ae-item` from the previous `[ae-item]` sibling
/// in the range (`range_patching.ts` `ssrItemIndex`). A run of distinct
/// numbers is most of what a long list's markup costs after compression; the
/// bare attribute compresses to almost nothing. A row that does not follow
/// on (the second root of a multi-root item, which repeats its index) keeps
/// the number.
#[inline]
pub(in crate::html) fn push_item_attr(
    out: &mut String,
    index: usize,
    prev: &mut Option<usize>,
    omit_bare: bool,
) {
    let follows = match *prev {
        Some(p) => p.checked_add(1) == Some(index),
        None => index == 0,
    };
    *prev = Some(index);
    if follows && omit_bare {
        return;
    }
    out.push(' ');
    out.push_str(ATTR_ITEM);
    if !follows {
        let mut buf = [0u8; 24];
        out.push_str("=\"");
        out.push_str(crate::expr::fmt_u64_stack(index as u64, &mut buf));
        out.push('"');
    }
}

/// Whether the node carries a "required" validation rule.
///
/// `required` has no boolean field of its own: authoring it produces a
/// `ValidationRule`, which is what also carries the human-readable message.
pub(in crate::html) fn has_required_rule(node: &layout_rust_proto::UINodeView<'_>) -> bool {
    node.validation_rules().iter().any(|r| r.rule_type().to_str().unwrap_or("") == "required")
}

/// Emits `<ol start reversed type>` / `<ul type>` from the typed
/// `ListMarkerInfo`.
///
/// Scoped to list containers for the same reason the transcoder scopes the
/// `type` attribute: `<button type>` and `<input type>` share the name, and a
/// list marker must never write over either of them.
pub(in crate::html) fn append_list_marker_attrs(
    node: &layout_rust_proto::UINodeView<'_>,
    out: &mut String,
) {
    if !node.has_list_marker() {
        return;
    }
    let is_list = matches!(
        node.semantic_tag(),
        layout_rust_proto::SemanticTag::Ol | layout_rust_proto::SemanticTag::Ul
    );
    if !is_list {
        return;
    }
    let marker = node.list_marker();
    // `start` is `optional` precisely so that `start="0"` survives; testing the
    // value for non-zero here would drop it.
    if marker.has_start() && !out.contains(" start=") {
        out.push_str(&format!(" start=\"{}\"", marker.start()));
    }
    if marker.reversed() && !out.contains(" reversed") {
        out.push_str(" reversed");
    }
    if let Some(t) = list_marker_style_to_html(marker.style()) {
        if !out.contains(" type=") {
            out.push_str(&format!(" type=\"{}\"", t));
        }
    }
}

/// Emits `<meter low high optimum>` from the typed `MeterThresholds`.
///
/// Each threshold is `optional` because 0 is a legitimate value, so presence
/// rather than non-zero-ness decides whether the attribute is written.
pub(in crate::html) fn append_meter_threshold_attrs(
    node: &layout_rust_proto::UINodeView<'_>,
    out: &mut String,
) {
    if !node.has_meter_thresholds() {
        return;
    }
    let t = node.meter_thresholds();
    if t.has_low() && !out.contains(" low=") {
        out.push_str(&format!(" low=\"{}\"", t.low()));
    }
    if t.has_high() && !out.contains(" high=") {
        out.push_str(&format!(" high=\"{}\"", t.high()));
    }
    if t.has_optimum() && !out.contains(" optimum=") {
        out.push_str(&format!(" optimum=\"{}\"", t.optimum()));
    }
}

/// Emits `name` and `form` from the typed form-association fields.
pub(in crate::html) fn append_form_association_attrs(
    node: &layout_rust_proto::UINodeView<'_>,
    out: &mut String,
) {
    let name = node.form_field_name().to_str().unwrap_or("");
    if !name.is_empty() && !out.contains(" name=") {
        out.push_str(&format!(" name=\"{}\"", crate::escape_html(name)));
    }
    let form = node.form_id().to_str().unwrap_or("");
    if !form.is_empty() && !out.contains(" form=") {
        out.push_str(&format!(" form=\"{}\"", crate::escape_html(form)));
    }
}
