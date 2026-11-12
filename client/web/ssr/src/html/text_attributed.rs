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

use super::attrs::format_style_attr;
use super::attrs::image_url_attr;
use super::attrs::url_attr;
use super::text_runs::run_binding_color_css;
use super::text_runs::run_font_family_css;
use crate::constants::*;

/// A laid-out dynamic attributed string (`__ae_attributed`, see
/// `aether_common::attributed`) as the children of its text element. The web
/// runtime's `renderAttributed` (attributed.ts) writes the same markup when the
/// value changes. Every value is untrusted (it comes from state): text is
/// escaped, colours go through [`run_binding_color_css`], families through
/// [`run_font_family_css`], links and image sources through the URL allowlists.
///
/// A run is `<a href>` when it has a `link`, else the element its `sem` names,
/// else a `<span>`. A run with a `cmd` (command-table key(s)) carries them in
/// `ae-cmdref` and, unless it is already a link, `role="link" tabindex="0"`, so
/// it is reachable and announced like a link.
pub(in crate::html) fn attributed_html(laid: &aether_common::attributed::AttributedText) -> String {
    let text = laid.text.as_str();
    let mut utf16_to_byte: Vec<usize> = Vec::with_capacity(text.len() + 1);
    for (byte, ch) in text.char_indices() {
        for _ in 0..ch.len_utf16() {
            utf16_to_byte.push(byte);
        }
    }
    utf16_to_byte.push(text.len());
    let total = utf16_to_byte.len() - 1;
    let mut out = String::with_capacity(text.len() * 2);
    let mut cursor = 0usize;
    for run in &laid.runs {
        let (start, end) = (run.s.min(total), (run.s + run.l).min(total));
        if start < cursor || end <= start {
            continue;
        }
        crate::escape_html_into(&mut out, &text[utf16_to_byte[cursor]..utf16_to_byte[start]]);
        let f = &run.fields;
        let tag = if f.link.is_some() { "a" } else { f.sem.as_deref().unwrap_or("span") };
        out.push('<');
        out.push_str(tag);
        if let Some(link) = f.link.as_deref() {
            out.push_str(&url_attr("href", link));
        }
        out.push_str(&format_style_attr(&attributed_run_css(f)));
        if let Some(cmd) = &f.cmd {
            if f.link.is_none() {
                out.push_str(" role=\"link\" tabindex=\"0\"");
            }
            out.push_str(&format!(
                " {}=\"{}\"",
                ATTR_COMMANDS_REF,
                crate::escape_html(&cmd.to_string())
            ));
        }
        out.push('>');
        let slice = &text[utf16_to_byte[start]..utf16_to_byte[end]];
        match &f.att {
            Some(att) => {
                // The run is the one U+FFFC the image stands on.
                out.push_str(&attributed_attachment_html(att));
                crate::escape_html_into(&mut out, &slice.replacen('\u{FFFC}', "", 1));
            }
            None => crate::escape_html_into(&mut out, slice),
        }
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
        cursor = end;
    }
    crate::escape_html_into(&mut out, &text[utf16_to_byte[cursor]..]);
    out
}

/// The CSS declarations of an attributed run, in a fixed order (attributed.ts
/// writes the same).
pub(in crate::html) fn attributed_run_css(f: &aether_common::attributed::RunFields) -> Vec<String> {
    let mut css = Vec::new();
    if let Some(c) = f.color.as_deref().and_then(run_binding_color_css) {
        css.push(format!("color: {c}"));
    }
    if let Some(c) = f.bg.as_deref().and_then(run_binding_color_css) {
        css.push(format!("background-color: {c}"));
    }
    if let Some(r) = f.bg_radius.filter(|r| *r > 0.0) {
        css.push(format!("border-radius: {r}px"));
        css.push("-webkit-box-decoration-break: clone".to_string());
        css.push("box-decoration-break: clone".to_string());
    }
    if let Some(size) = f.size {
        css.push(format!("font-size: {size}px"));
    }
    if let Some(w) = f.weight {
        css.push(format!("font-weight: {w}"));
    }
    // Booleans only add: `false` is unset, as a native `StyledRun` (whose
    // flags cannot take a node's italic or line back) reads it.
    if f.italic == Some(true) {
        css.push("font-style: italic".to_string());
    }
    let lines: Vec<&str> = [(f.underline, "underline"), (f.strike, "line-through")]
        .iter()
        .filter(|(on, _)| *on == Some(true))
        .map(|(_, line)| *line)
        .collect();
    if !lines.is_empty() {
        css.push(format!("text-decoration-line: {}", lines.join(" ")));
    }
    if let Some(style) = f.deco_style.as_deref() {
        css.push(format!("text-decoration-style: {style}"));
    }
    match (f.family.as_deref().and_then(run_font_family_css), f.mono) {
        (Some(family), _) => css.push(format!("font-family: {family}")),
        (None, Some(true)) => css.push("font-family: monospace".to_string()),
        _ => {}
    }
    if let Some(t) = f.tracking {
        css.push(format!("letter-spacing: {t}px"));
    }
    css
}

/// An attributed run's inline image, as [`inline_attachment_html`] writes one.
pub(in crate::html) fn attributed_attachment_html(
    att: &aether_common::attributed::Attachment,
) -> String {
    let mut out = String::from("<img");
    out.push_str(&image_url_attr("src", &att.src));
    out.push_str(&format!(" width=\"{}\" height=\"{}\"", att.w, att.h));
    let align = match att.align.as_deref() {
        Some("baseline") => "baseline",
        Some("center") => "middle",
        _ => "text-bottom",
    };
    out.push_str(&format!(
        " alt=\"{}\" loading=\"lazy\" decoding=\"async\"",
        crate::escape_html(att.alt.as_deref().unwrap_or(""))
    ));
    out.push_str(&format_style_attr(&[
        format!("width: {}px", att.w),
        format!("height: {}px", att.h),
        format!("vertical-align: {align}"),
    ]));
    out.push('>');
    out
}
