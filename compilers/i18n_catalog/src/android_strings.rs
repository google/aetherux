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

//! Import adapter for Android `res/values*/strings.xml` (`P7b`).
//!
//! Converts Android string resources into i18next JSON v4 so Kotlin-first apps
//! can reuse existing translations. There is deliberately no export: i18next
//! JSON stays the single source of truth, and on a conflicting key it wins.
//!
//! | Android | i18next |
//! | :--- | :--- |
//! | `<string name="k">` | `"k"` |
//! | `<plurals name="k"><item quantity="one">` | `"k_one"` |
//! | `%1$s`, `%2$d` | `{{arg1}}`, `{{arg2}}` |
//! | `<xliff:g id="name">%1$s</xliff:g>` | `{{name}}` |
//! | `%d` in a plural item | `{{count}}` |
//! | `<b>`, `<i>`, `<u>` … | rich-text tags (`<b>…</b>`) |
//! | `values-es-rMX`, `values-b+sr+Latn` | `es-MX`, `sr-Latn` |

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// One Android `values*` directory's strings, converted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AndroidStrings {
    /// Flat i18next keys → message text.
    pub messages: BTreeMap<String, String>,
    /// Resources that could not be represented (`<string-array>`, malformed
    /// entries), as human-readable notes.
    pub warnings: Vec<String>,
}

/// Maps a resource directory name to a BCP-47 tag.
///
/// `values` is the default locale and yields `Some(None)`. Directories with
/// non-locale qualifiers (`values-night`, `values-v21`, `values-es-land`) are
/// configuration overrides rather than translations and yield `None`.
pub fn android_values_dir_locale(dir_name: &str) -> Option<Option<String>> {
    let rest = dir_name.strip_prefix("values")?;
    if rest.is_empty() {
        return Some(None);
    }
    let rest = rest.strip_prefix('-')?;
    if let Some(bcp) = rest.strip_prefix("b+") {
        // `b+sr+Latn`, `b+es+419`: BCP-47 subtags joined by '+'.
        let subtags: Vec<&str> = bcp.split('+').collect();
        let valid = !subtags.is_empty()
            && subtags.iter().all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()));
        return valid.then(|| Some(subtags.join("-")));
    }
    let mut parts = rest.split('-');
    let lang = parts.next().unwrap_or("");
    if !(2..=3).contains(&lang.len()) || !lang.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let mut tag = lang.to_string();
    for part in parts {
        // Only an `rXX` region may follow; anything else is a config qualifier.
        let region = part.strip_prefix('r')?;
        let is_region = (region.len() == 2 && region.bytes().all(|b| b.is_ascii_uppercase()))
            || (region.len() == 3 && region.bytes().all(|b| b.is_ascii_digit()));
        if !is_region {
            return None;
        }
        tag.push('-');
        tag.push_str(region);
    }
    Some(Some(tag))
}

/// Undoes Android resource string escaping: unescaped double quotes are
/// dropped (whitespace inside them is kept verbatim), whitespace runs outside
/// quotes collapse to one space, and `\'`, `\"`, `\\`, `\n`, `\t`, `\@`,
/// `\?`, `\uXXXX` are decoded.
fn unescape_android(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    let mut in_quotes = false;
    let mut pending_space = false;
    while let Some(c) = chars.next() {
        if c == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if c.is_whitespace() && !in_quotes {
            pending_space = true;
            continue;
        }
        if pending_space {
            if !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
        }
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(ch) => out.push(ch),
                    None => {
                        out.push_str("\\u");
                        out.push_str(&hex);
                    }
                }
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Rewrites `printf` specifiers to i18next placeholders. `named` maps a
/// 1-based position to an `xliff:g id`; `plural` names the first integer
/// argument `count`.
fn convert_format_specifiers(text: &str, named: &BTreeMap<usize, String>, plural: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut next_implicit = 1usize;
    let mut count_assigned = false;
    while i < bytes.len() {
        if bytes[i] != b'%' {
            let ch_len = text[i..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&text[i..i + ch_len]);
            i += ch_len;
            continue;
        }
        if bytes.get(i + 1) == Some(&b'%') {
            out.push('%');
            i += 2;
            continue;
        }
        // %[n$][flags][width][.precision]conv
        let mut j = i + 1;
        let digits_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        let mut position = None;
        if j < bytes.len() && bytes[j] == b'$' && j > digits_start {
            position = text[digits_start..j].parse::<usize>().ok();
            j += 1;
        } else {
            j = i + 1;
        }
        while j < bytes.len() && b"-+ 0,#.".contains(&bytes[j]) || (j < bytes.len() && bytes[j].is_ascii_digit()) {
            j += 1;
        }
        let Some(&conv) = bytes.get(j) else {
            out.push_str(&text[i..]);
            break;
        };
        if !b"sdfeEgGxXoc".contains(&conv) {
            out.push('%');
            i += 1;
            continue;
        }
        let pos = position.unwrap_or_else(|| {
            let p = next_implicit;
            next_implicit += 1;
            p
        });
        let name = if let Some(n) = named.get(&pos) {
            n.clone()
        } else if plural && conv == b'd' && !count_assigned {
            count_assigned = true;
            "count".to_string()
        } else {
            format!("arg{pos}")
        };
        out.push_str("{{");
        out.push_str(&name);
        out.push_str("}}");
        i = j + 1;
    }
    out
}

/// Inline HTML tags Android allows in string resources that the rich-text
/// message format understands.
const RICH_TAGS: &[&str] = &["b", "i", "u", "em", "strong", "code", "br"];

/// Flattens a `<string>` / `<item>` element's mixed content into message text.
fn element_text(node: roxmltree::Node<'_, '_>, named: &mut BTreeMap<usize, String>, out: &mut String) {
    for child in node.children() {
        if child.is_text() {
            out.push_str(child.text().unwrap_or(""));
        } else if child.is_element() {
            let tag = child.tag_name().name();
            if tag == "g" {
                // <xliff:g id="name">%1$s</xliff:g>
                let inner: String = child.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect();
                if let Some(id) = child.attribute("id").filter(|s| !s.trim().is_empty()) {
                    let pos = position_of_first_specifier(&inner, named.len() + 1);
                    named.insert(pos, id.trim().to_string());
                }
                out.push_str(&inner);
            } else if RICH_TAGS.contains(&tag) {
                if tag == "br" {
                    out.push_str("<br/>");
                } else {
                    out.push('<');
                    out.push_str(tag);
                    out.push('>');
                    element_text(child, named, out);
                    out.push_str("</");
                    out.push_str(tag);
                    out.push('>');
                }
            } else {
                element_text(child, named, out);
            }
        }
    }
}

/// The 1-based position of the first specifier in `s` (`%2$s` → 2), or
/// `fallback` for an implicit `%s`.
fn position_of_first_specifier(s: &str, fallback: usize) -> usize {
    let Some(idx) = s.find('%') else { return fallback };
    let rest = &s[idx + 1..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if !digits.is_empty() && rest[digits.len()..].starts_with('$') {
        return digits.parse().unwrap_or(fallback);
    }
    fallback
}

fn convert_entry(node: roxmltree::Node<'_, '_>, plural: bool) -> String {
    let mut named = BTreeMap::new();
    let mut raw = String::new();
    element_text(node, &mut named, &mut raw);
    convert_format_specifiers(&unescape_android(&raw), &named, plural)
}

/// Parses one `strings.xml` document.
pub fn parse_android_strings_xml(xml: &str) -> Result<AndroidStrings, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("invalid strings.xml: {e}"))?;
    let mut out = AndroidStrings::default();
    for node in doc.root_element().children().filter(|n| n.is_element()) {
        let Some(name) = node.attribute("name").map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        match node.tag_name().name() {
            "string" => {
                out.messages.insert(name.to_string(), convert_entry(node, false));
            }
            "plurals" => {
                for item in node.children().filter(|n| n.is_element() && n.has_tag_name("item")) {
                    match item.attribute("quantity").map(str::trim) {
                        Some(q @ ("zero" | "one" | "two" | "few" | "many" | "other")) => {
                            out.messages.insert(format!("{name}_{q}"), convert_entry(item, true));
                        }
                        other => out.warnings.push(format!(
                            "plurals `{name}`: unknown quantity {other:?} skipped"
                        )),
                    }
                }
            }
            "string-array" | "integer-array" | "array" => out.warnings.push(format!(
                "`{name}`: <{}> has no i18next equivalent and was skipped",
                node.tag_name().name()
            )),
            _ => {}
        }
    }
    Ok(out)
}

/// Every translation under an Android `res` directory, keyed by locale. The
/// default `values/` directory is keyed by `default_locale`.
pub fn load_android_res_dir(
    res_dir: &Path,
    default_locale: &str,
) -> BTreeMap<String, AndroidStrings> {
    let mut by_locale: BTreeMap<String, AndroidStrings> = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(res_dir) else {
        return by_locale;
    };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    for dir in dirs {
        let Some(dir_name) = dir.file_name().and_then(|n| n.to_str()) else { continue };
        let Some(locale) = android_values_dir_locale(dir_name) else { continue };
        let locale = locale.unwrap_or_else(|| default_locale.to_string());
        let file = dir.join("strings.xml");
        let Ok(xml) = std::fs::read_to_string(&file) else { continue };
        let entry = by_locale.entry(locale).or_default();
        match parse_android_strings_xml(&xml) {
            Ok(parsed) => {
                entry.messages.extend(parsed.messages);
                entry.warnings.extend(parsed.warnings);
            }
            Err(e) => entry.warnings.push(format!("{}: {e}", file.display())),
        }
    }
    by_locale
}

/// True when `dir` looks like an Android `res` directory.
pub fn is_android_res_dir(dir: &Path) -> bool {
    dir.join("values").join("strings.xml").is_file()
}

/// Merges Android `messages` under an i18next JSON object. Keys the JSON
/// already defines win; they are returned as conflicts.
pub fn merge_android_into_i18next(json: &mut Map<String, Value>, messages: &BTreeMap<String, String>) -> Vec<String> {
    let mut conflicts = Vec::new();
    for (key, text) in messages {
        if json.contains_key(key) {
            conflicts.push(key.clone());
        } else {
            json.insert(key.clone(), Value::String(text.clone()));
        }
    }
    conflicts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_dir_qualifiers_map_to_bcp47() {
        assert_eq!(android_values_dir_locale("values"), Some(None));
        assert_eq!(android_values_dir_locale("values-es"), Some(Some("es".into())));
        assert_eq!(android_values_dir_locale("values-es-rMX"), Some(Some("es-MX".into())));
        assert_eq!(android_values_dir_locale("values-es-r419"), Some(Some("es-419".into())));
        assert_eq!(android_values_dir_locale("values-b+sr+Latn"), Some(Some("sr-Latn".into())));
        assert_eq!(android_values_dir_locale("values-night"), None);
        assert_eq!(android_values_dir_locale("values-v21"), None);
        assert_eq!(android_values_dir_locale("values-es-land"), None);
        assert_eq!(android_values_dir_locale("drawable"), None);
    }

    #[test]
    fn strings_plurals_args_xliff_and_markup_convert() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<resources xmlns:xliff="urn:oasis:names:tc:xliff:document:1.2">
    <string name="app_name">Aether</string>
    <string name="greeting">Hello, <xliff:g id="user">%1$s</xliff:g>! You have %2$d messages.</string>
    <string name="quoted">"Don\'t panic"\nok</string>
    <string name="pct">100%% done</string>
    <string name="styled">Read the <b>terms</b></string>
    <plurals name="items">
        <item quantity="one">%d item</item>
        <item quantity="other">%d items</item>
        <item quantity="bogus">x</item>
    </plurals>
    <string-array name="planets"><item>Mercury</item></string-array>
</resources>"#;
        let parsed = parse_android_strings_xml(xml).unwrap();
        let m = &parsed.messages;
        assert_eq!(m["app_name"], "Aether");
        assert_eq!(m["greeting"], "Hello, {{user}}! You have {{arg2}} messages.");
        assert_eq!(m["quoted"], "Don't panic\nok");
        assert_eq!(m["pct"], "100% done");
        assert_eq!(m["styled"], "Read the <b>terms</b>");
        assert_eq!(m["items_one"], "{{count}} item");
        assert_eq!(m["items_other"], "{{count}} items");
        assert!(!m.contains_key("items_bogus"));
        assert_eq!(parsed.warnings.len(), 2, "{:?}", parsed.warnings);
    }

    #[test]
    fn malformed_xml_is_an_error_not_a_panic() {
        assert!(parse_android_strings_xml("<resources><string name=\"a\">").is_err());
        assert_eq!(convert_format_specifiers("50%", &BTreeMap::new(), false), "50%");
        assert_eq!(convert_format_specifiers("%5.2f%", &BTreeMap::new(), false), "{{arg1}}%");
    }

    #[test]
    fn json_wins_on_conflict() {
        let mut json = Map::new();
        json.insert("a".into(), Value::String("json".into()));
        let mut msgs = BTreeMap::new();
        msgs.insert("a".to_string(), "xml".to_string());
        msgs.insert("b".to_string(), "xml".to_string());
        let conflicts = merge_android_into_i18next(&mut json, &msgs);
        assert_eq!(conflicts, vec!["a".to_string()]);
        assert_eq!(json["a"], "json");
        assert_eq!(json["b"], "xml");
    }
}
