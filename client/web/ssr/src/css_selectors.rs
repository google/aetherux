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

//! Selector normalization, classification and hints, and passthrough formatting.

use super::*;

/// Formats a flat rules map into standard CSS stylesheet content.
pub fn format_css_rules_to_string(css_rules: &HashMap<String, HashMap<String, String>>) -> String {
    let mut selectors: Vec<String> = css_rules.keys().cloned().collect();
    selectors.sort();
    format_css_rules_to_string_ordered(&selectors, css_rules)
}

lazy_static::lazy_static! {
    static ref CLASS_ATTRIBUTE_RE: regex::Regex = regex::Regex::new(r"\*?\[class~='([^']+)'\]").unwrap();
}

pub fn normalize_selector(sel: &str) -> String {
    let normalized = CLASS_ATTRIBUTE_RE.replace_all(sel, ".$1");
    normalized.trim().to_string()
}

pub fn map_allowed_tag_selector(tag: &str) -> Option<&'static str> {
    let t = tag.trim().trim_start_matches('*');
    match t {
        "h1" => Some("h1"),
        "h2" => Some("h2"),
        "h3" => Some("h3"),
        "h4" => Some("h4"),
        "h5" => Some("h5"),
        "h6" => Some("h6"),
        "p" => Some("p"),
        "span" => Some("span"),
        "strong" => Some("strong"),
        "b" => Some("b"),
        "em" => Some("em"),
        "i" => Some("i"),
        "u" => Some("u"),
        "s" => Some("s"),
        "del" => Some("del"),
        "code" => Some("code"),
        "pre" => Some("pre"),
        "blockquote" => Some("blockquote"),
        "hr" => Some("hr"),
        "small" => Some("small"),
        "sub" => Some("sub"),
        "sup" => Some("sup"),
        "mark" => Some("mark"),
        "kbd" => Some("kbd"),
        "br" => Some("br"),
        "div" => Some("div"),
        "section" => Some("section"),
        "article" => Some("article"),
        "header" => Some("header"),
        "footer" => Some("footer"),
        "main" => Some("main"),
        "nav" => Some("nav"),
        "aside" => Some("aside"),
        "address" => Some("address"),
        "hgroup" => Some("hgroup"),
        "search" => Some("search"),
        "a" => Some("a"),
        "dialog" => Some("dialog"),
        "details" => Some("details"),
        "summary" => Some("summary"),
        "ul" => Some("ul"),
        "ol" => Some("ol"),
        "li" => Some("li"),
        "dl" => Some("dl"),
        "dt" => Some("dt"),
        "dd" => Some("dd"),
        "button" => Some("button"),
        "form" => Some("form"),
        "input" => Some("input"),
        "textarea" => Some("textarea"),
        "select" => Some("select"),
        "label" => Some("label"),
        "fieldset" => Some("fieldset"),
        "legend" => Some("legend"),
        "optgroup" => Some("optgroup"),
        "option" => Some("option"),
        "datalist" => Some("datalist"),
        "output" => Some("output"),
        "progress" => Some("progress"),
        "meter" => Some("meter"),
        "img" => Some("img"),
        "video" => Some("video"),
        "audio" => Some("audio"),
        "iframe" => Some("iframe"),
        "canvas" => Some("canvas"),
        "svg" => Some("svg"),
        "table" => Some("table"),
        "thead" => Some("thead"),
        "tbody" => Some("tbody"),
        "tfoot" => Some("tfoot"),
        "tr" => Some("tr"),
        "th" => Some("th"),
        "td" => Some("td"),
        "caption" => Some("caption"),
        "colgroup" => Some("colgroup"),
        "col" => Some("col"),
        _ => None,
    }
}

pub fn parse_selector_target(sel: &str) -> Option<(String, Option<&'static str>)> {
    let norm = normalize_selector(sel);
    let s = norm.trim();
    if s == ":root" {
        return Some((":root".to_string(), None));
    }
    if s.is_empty()
        || s.contains(' ')
        || s.contains('>')
        || s.contains('+')
        || (s.contains('~') && !s.contains("~="))
        || s.contains("::")
        || s.contains('[')
    {
        return None;
    }

    let (base, state) = if let Some(idx) = s.find(':') {
        let (b, st) = s.split_at(idx);
        let pseudo = &st[1..];
        let state_val = match pseudo {
            "hover" => Some("hover"),
            "active" => Some("active"),
            "focus" => Some("focus"),
            "disabled" => Some("disabled"),
            "checked" => Some("checked"),
            "selected" => Some("selected"),
            "focus-visible" => Some("focus-visible"),
            "invalid" => Some("invalid"),
            "root" => return Some((":root".to_string(), None)),
            _ => return None,
        };
        (b, state_val)
    } else {
        (s, None)
    };

    if let Some(allowed_tag) = map_allowed_tag_selector(base) {
        return Some((allowed_tag.to_string(), state));
    }

    if base.starts_with('.') {
        let escaped = base.replace(r"\.", "\x00DOT\x00").replace(r"\/", "/");
        let classes: Vec<String> = escaped
            .split('.')
            .filter(|c| !c.is_empty())
            .map(|c| c.replace("\x00DOT\x00", "."))
            .collect();
        if classes.is_empty() {
            return None;
        }
        if classes.len() == 1 {
            return Some((classes.into_iter().next().unwrap(), state));
        } else {
            let mut sorted = classes;
            sorted.sort();
            return Some((format!("ae_compound_{}", sorted.join("_")), state));
        }
    }

    None
}

pub fn generate_suggestion_hint(selector: &str, is_error: bool) -> Option<String> {
    let norm = normalize_selector(selector);
    let s = norm.trim();
    if s.contains('[') {
        if is_error {
            Some(
                "💡 Fix: Replace attribute selector with a tag selector (e.g. 'input') or a class selector (e.g. '.text-input')."
                    .to_string(),
            )
        } else {
            Some("💡 Suggestion: Attribute selectors are not supported on mobile. Target the tag directly (e.g. 'input { ... }') or apply a class selector (e.g. '.text-input { ... }').".to_string())
        }
    } else if s.contains('>') {
        if is_error {
            Some("💡 Fix: Flatten child combinator to a single class (e.g. '.card-title') or compound class (e.g. '.card.title').".to_string())
        } else {
            Some("💡 Suggestion: Direct tree combinators are not supported on native mobile runtimes. Apply class '.card-title' directly or use compound class (e.g. '.card.title').".to_string())
        }
    } else if s.contains('+') || (s.contains('~') && !s.contains("~=")) {
        if is_error {
            Some("💡 Fix: Use explicit state bindings or separate class modifiers instead of sibling combinators.".to_string())
        } else {
            Some("💡 Suggestion: Sibling combinators are not supported on mobile. Use component state or direct class modifiers.".to_string())
        }
    } else if s.contains("::before")
        || s.contains(":before")
        || s.contains("::after")
        || s.contains(":after")
    {
        if is_error {
            Some("💡 Fix: Use explicit child elements (<Text>, <Box>, or <Icon>) instead of pseudo-elements.".to_string())
        } else {
            Some("💡 Suggestion: Pseudo-elements are not rendered on mobile. Insert an explicit child element (<Text>, <Box>, or <Icon>) inside your component.".to_string())
        }
    } else {
        None
    }
}

pub fn classify_unsupported_selector(selector: &str) -> Option<&'static str> {
    let norm = normalize_selector(selector);
    let s = norm.trim();
    if s.is_empty() || s.starts_with("@") || s == ":root" {
        return None;
    }
    if parse_selector_target(s).is_some() {
        return None;
    }
    // Single token theme/aether token scopes (e.g. `.theme-dark { --bg: #000 }`) are handled by
    // token extraction
    if !s.contains(' ')
        && !s.contains('>')
        && !s.contains('+')
        && !s.contains('~')
        && (s.starts_with(".theme-") || s.starts_with(".aether-"))
    {
        return None;
    }
    if s.contains('>') {
        return Some("Child combinator");
    }
    if s.contains('+') {
        return Some("Adjacent sibling combinator");
    }
    if s.contains('~') && !s.contains("~=") {
        return Some("General sibling combinator");
    }
    if s.contains("::before")
        || s.contains(":before")
        || s.contains("::after")
        || s.contains(":after")
        || s.contains("::placeholder")
    {
        return Some("Pseudo-element");
    }
    if s.contains(":nth-child")
        || s.contains(":first-child")
        || s.contains(":last-child")
        || s.contains(":first-of-type")
        || s.contains(":last-of-type")
        || s.contains(":not(")
        || s.contains(":has(")
        || s.contains(":checked")
    {
        return Some("Structural/dynamic pseudo-class");
    }
    let tokens: Vec<&str> = s.split_whitespace().collect();
    if tokens.len() > 1 {
        return Some("Descendant combinator");
    }
    if !s.starts_with('.')
        && !s.starts_with('#')
        && !s.starts_with('[')
        && !s.starts_with(':')
        && !s.starts_with('*')
    {
        return Some("Tag selector");
    }
    Some("Unsupported complex selector")
}

pub fn format_css_passthrough(passthrough_rules: &[CssPassthroughRule]) -> String {
    if passthrough_rules.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    out.push_str("/* Aether CSS Transcoder: Dropped Selectors Report\n");
    out.push_str(" * The selectors below were found in shared *.css files but cannot be\n");
    out.push_str(" * mapped to native mobile layout engines (SwiftUI / Jetpack Compose).\n");
    out.push_str(" * - To make these styles cross-platform, use flat utility classes.\n");
    out.push_str(" * - For web-only styles, move them to a companion *.web.css file.\n");
    out.push_str(" */\n\n");

    for rule in passthrough_rules {
        if rule.declarations.is_empty() {
            if let Some(ref sug) = rule.suggestion {
                out.push_str(&format!(
                    "/* Dropped: {} ({})\n   {} */\n{} {{\n  /* block omitted */\n}}\n\n",
                    rule.selector, rule.reason, sug, rule.selector
                ));
            } else {
                out.push_str(&format!(
                    "/* Dropped: {} ({}) */\n{} {{\n  /* block omitted */\n}}\n\n",
                    rule.selector, rule.reason, rule.selector
                ));
            }
        } else {
            let decls = rule
                .declarations
                .iter()
                .map(|(k, v)| format!("  {}: {};", k, v))
                .collect::<Vec<_>>()
                .join("\n");
            if let Some(ref sug) = rule.suggestion {
                out.push_str(&format!(
                    "/* Dropped: {} ({})\n   {} */\n{} {{\n{}\n}}\n\n",
                    rule.selector, rule.reason, sug, rule.selector, decls
                ));
            } else {
                out.push_str(&format!(
                    "/* Dropped: {} ({}) */\n{} {{\n{}\n}}\n\n",
                    rule.selector, rule.reason, rule.selector, decls
                ));
            }
        }
    }
    out
}

lazy_static::lazy_static! {
    static ref LICENSE_COMMENT_RE: regex::Regex = regex::Regex::new(r"(?ms)/\*[\s\*]*(?:Copyright|Licensed under).*?\*/").unwrap();
}

pub fn strip_license_comments(css: &str) -> String {
    LICENSE_COMMENT_RE.replace_all(css, "").to_string()
}
