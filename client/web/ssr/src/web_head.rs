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

//! Aether root wrappers, style tags, bootstrap scripts and SEO meta tags.

use super::*;

/// Neutralizes `</style` (ASCII case-insensitive) inside `<style>...</style>` elements so raw
/// CSS (e.g. `UIScreen.css_passthrough` or stylesheet text) cannot terminate the tag and inject
/// arbitrary HTML. Matches the `<\/style` convention in `client/web/runtime/src/plugins/offline.ts`
/// and `js::escape_inline_script`.
pub fn escape_inline_style(css: &str) -> std::borrow::Cow<'_, str> {
    let bytes = css.as_bytes();
    let mut out: Option<String> = None;
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && bytes.len() >= i + 7
            && bytes[i + 1..i + 7].eq_ignore_ascii_case(b"/style")
        {
            let buf = out.get_or_insert_with(|| String::with_capacity(css.len() + 8));
            buf.push_str(&css[copied..=i]);
            buf.push('\\');
            copied = i + 1;
        }
        i += 1;
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&css[copied..]);
            std::borrow::Cow::Owned(buf)
        }
        None => std::borrow::Cow::Borrowed(css),
    }
}

pub fn generate_aether_host_bridge_script(host_bridge_js: Option<&str>) -> String {
    if let Some(js) = host_bridge_js {
        let trimmed = js.trim();
        if !trimmed.is_empty() {
            return format!("<script id=\"{ID_BRIDGE}\">\n{}\n</script>", trimmed);
        }
    }
    "".to_string()
}

/// Canonical HTML root container for Aether screens and fragments.
pub fn format_aether_root(content_html: &str, route: Option<&str>) -> String {
    format_aether_root_with_trust_and_slots(content_html, route, false, None)
}

/// Canonical HTML root container for Aether screens and fragments, shifting `slots` offsets in
/// place.
pub fn format_aether_root_with_slots(
    content_html: &str,
    route: Option<&str>,
    slots: &mut [HtmlSlot],
) -> String {
    format_aether_root_with_trust_and_slots(content_html, route, false, Some(slots))
}

/// Canonical HTML root container for Aether screens and fragments, shifting both `state_slots`
/// and `repeater_slots` offsets in place.
pub fn format_aether_root_with_all_slots(
    content_html: &str,
    route: Option<&str>,
    state_slots: &mut [HtmlSlot],
    repeater_slots: &mut [RepeaterSlot],
) -> String {
    format_aether_root_with_trust_and_all_slots(
        content_html,
        route,
        false,
        Some(state_slots),
        Some(repeater_slots),
    )
}

/// Canonical HTML root container with explicit route trust designation.
pub fn format_aether_root_with_trust(
    content_html: &str,
    route: Option<&str>,
    is_trusted: bool,
) -> String {
    format_aether_root_with_trust_and_slots(content_html, route, is_trusted, None)
}

pub fn format_aether_root_with_trust_and_slots(
    content_html: &str,
    route: Option<&str>,
    is_trusted: bool,
    slots: Option<&mut [HtmlSlot]>,
) -> String {
    format_aether_root_with_trust_and_all_slots(content_html, route, is_trusted, slots, None)
}

pub fn format_aether_root_with_trust_and_all_slots(
    content_html: &str,
    route: Option<&str>,
    is_trusted: bool,
    mut slots: Option<&mut [HtmlSlot]>,
    mut repeater_slots: Option<&mut [RepeaterSlot]>,
) -> String {
    let trusted_attr =
        if is_trusted { format!(r#" {ATTR_TRUSTED}="true""#) } else { "".to_string() };
    let id_root_dq = format!(r#"id="{ID_ROOT}""#);
    let id_root_sq = format!(r#"id='{ID_ROOT}'"#);
    let trusted_search = format!("{ATTR_TRUSTED}=");
    let route_search = format!("{ATTR_ROUTE}=");

    if content_html.contains(&id_root_dq) || content_html.contains(&id_root_sq) {
        let mut attrs_to_add = String::new();
        if is_trusted && !content_html.contains(&trusted_search) {
            attrs_to_add.push_str(&format!(r#" {ATTR_TRUSTED}="true""#));
        }
        if let Some(r) = route {
            if !r.trim().is_empty() && !content_html.contains(&route_search) {
                attrs_to_add.push_str(&format!(r#" {ATTR_ROUTE}="{}""#, html_escape(r)));
            }
        }
        if !attrs_to_add.is_empty() {
            if let Some(idx) = content_html.find(&id_root_dq) {
                let insert_at = idx + id_root_dq.len();
                let mut res = content_html.to_string();
                res.insert_str(insert_at, &attrs_to_add);
                if let Some(ref mut s) = slots {
                    shift_slots_after(s, insert_at, attrs_to_add.len() as isize);
                }
                if let Some(ref mut rs) = repeater_slots {
                    shift_repeater_slots_after(rs, insert_at, attrs_to_add.len() as isize);
                }
                return res;
            } else if let Some(idx) = content_html.find(&id_root_sq) {
                let insert_at = idx + id_root_sq.len();
                let mut res = content_html.to_string();
                res.insert_str(insert_at, &attrs_to_add);
                if let Some(ref mut s) = slots {
                    shift_slots_after(s, insert_at, attrs_to_add.len() as isize);
                }
                if let Some(ref mut rs) = repeater_slots {
                    shift_repeater_slots_after(rs, insert_at, attrs_to_add.len() as isize);
                }
                return res;
            }
        }
        return content_html.to_string();
    }
    let route_attr = match route {
        Some(r) if !r.trim().is_empty() => format!(r#" {ATTR_ROUTE}="{}""#, html_escape(r)),
        _ => "".to_string(),
    };

    let leading_ws = content_html.len() - content_html.trim_start().len();
    let trimmed = content_html.trim();
    if trimmed.starts_with("<main") {
        if let Some(tag_end) = trimmed.find('>') {
            let opening_tag = &trimmed[..tag_end];
            let rest = &trimmed[tag_end..];

            let raw_attrs = opening_tag[5..].trim();
            let mut in_quote = false;
            let mut quote_char = '"';
            let mut current_token = String::new();
            let mut tokens = Vec::new();
            for c in raw_attrs.chars() {
                if in_quote {
                    current_token.push(c);
                    if c == quote_char {
                        in_quote = false;
                        tokens.push(std::mem::take(&mut current_token));
                    }
                } else if c == '"' || c == '\'' {
                    in_quote = true;
                    quote_char = c;
                    current_token.push(c);
                } else if c.is_whitespace() {
                    if !current_token.is_empty() {
                        tokens.push(std::mem::take(&mut current_token));
                    }
                } else {
                    current_token.push(c);
                }
            }
            if !current_token.is_empty() {
                tokens.push(current_token);
            }

            let mut existing_classes = String::new();
            let mut remaining_attrs = Vec::new();

            for tok in tokens {
                if (tok.starts_with("class=\"") && tok.ends_with('"'))
                    || (tok.starts_with("class='") && tok.ends_with('\''))
                {
                    existing_classes = tok[7..tok.len() - 1].to_string();
                } else if tok.starts_with("id=\"") || tok.starts_with("id='") {
                    // Skip existing id, since id="ae-root" will be set
                } else if tok.starts_with(&format!("{}=", ATTR_ROUTE)) {
                    // Skip existing route if we're setting it
                } else if tok.starts_with(&format!("{}=", ATTR_TRUSTED)) {
                    // Skip existing trust attribute if setting it
                } else {
                    remaining_attrs.push(tok);
                }
            }

            let mut merged_classes = CLASS_SCREEN.to_string();
            for cls in existing_classes.split_whitespace() {
                // The screen element is already a flex column; `.ae-block`
                // (from the `<main>` semantic tag) would only add noise.
                if cls != CLASS_SCREEN && cls != "main" && cls != CLASS_BLOCK {
                    merged_classes.push(' ');
                    merged_classes.push_str(cls);
                }
            }

            let mut merged_tag = format!(
                "<main id=\"{}\"{}{}{} class=\"{}\"",
                ID_ROOT,
                trusted_attr,
                route_attr,
                if is_trusted { "" } else { "" },
                merged_classes
            );
            for attr in remaining_attrs {
                merged_tag.push(' ');
                merged_tag.push_str(&attr);
            }
            let old_rest_start = leading_ws + tag_end;
            let new_rest_start = merged_tag.len();
            let delta = new_rest_start as isize - old_rest_start as isize;
            if let Some(ref mut s) = slots {
                shift_slots_after(s, old_rest_start, delta);
            }
            if let Some(ref mut rs) = repeater_slots {
                shift_repeater_slots_after(rs, old_rest_start, delta);
            }
            merged_tag.push_str(rest);
            return merged_tag;
        }
    }

    let out = if is_trusted {
        format!(
            r#"<main id="{}" {}="true" class="{}"{}>{}</main>"#,
            ID_ROOT, ATTR_TRUSTED, CLASS_SCREEN, route_attr, content_html
        )
    } else {
        format!(
            r#"<main id="{}" class="{}"{}>{}</main>"#,
            ID_ROOT, CLASS_SCREEN, route_attr, content_html
        )
    };
    let prefix_len = out.len() - content_html.len() - "</main>".len();
    if let Some(ref mut s) = slots {
        shift_slots_after(s, 0, prefix_len as isize);
    }
    if let Some(ref mut rs) = repeater_slots {
        shift_repeater_slots_after(rs, 0, prefix_len as isize);
    }
    out
}

/// Formats an embedded Aether layout container, demoting <main> to <div> and avoiding id="ae-root".
pub fn format_aether_embedded_root(content_html: &str, route: Option<&str>) -> String {
    format_aether_embedded_root_with_slots(content_html, route, None)
}

pub fn format_aether_embedded_root_with_slots(
    content_html: &str,
    route: Option<&str>,
    slots: Option<&mut [HtmlSlot]>,
) -> String {
    format_aether_embedded_root_with_all_slots(content_html, route, slots, None)
}

pub fn format_aether_embedded_root_with_all_slots(
    content_html: &str,
    route: Option<&str>,
    mut slots: Option<&mut [HtmlSlot]>,
    mut repeater_slots: Option<&mut [RepeaterSlot]>,
) -> String {
    let route_attr = match route {
        Some(r) if !r.trim().is_empty() => format!(r#" {}="{}""#, ATTR_DATA_ROUTE, html_escape(r)),
        _ => "".to_string(),
    };
    let leading_ws = content_html.len() - content_html.trim_start().len();
    let trimmed = content_html.trim();
    if trimmed.starts_with("<main") {
        let after_main = &trimmed[5..];
        if let Some(tag_end) = after_main.find('>') {
            let raw_attrs = after_main[..tag_end].trim();
            let rest = &after_main[tag_end + 1..];
            let inner_without_close = rest.strip_suffix("</main>").unwrap_or(rest);

            let mut in_quote = false;
            let mut quote_char = '"';
            let mut current_token = String::new();
            let mut tokens = Vec::new();
            for c in raw_attrs.chars() {
                if in_quote {
                    current_token.push(c);
                    if c == quote_char {
                        in_quote = false;
                        tokens.push(std::mem::take(&mut current_token));
                    }
                } else if c == '"' || c == '\'' {
                    in_quote = true;
                    quote_char = c;
                    current_token.push(c);
                } else if c.is_whitespace() {
                    if !current_token.is_empty() {
                        tokens.push(std::mem::take(&mut current_token));
                    }
                } else {
                    current_token.push(c);
                }
            }
            if !current_token.is_empty() {
                tokens.push(current_token);
            }

            let mut existing_classes = String::new();
            let mut remaining_attrs = Vec::new();

            for tok in tokens {
                if (tok.starts_with("class=\"") && tok.ends_with('"'))
                    || (tok.starts_with("class='") && tok.ends_with('\''))
                {
                    existing_classes = tok[7..tok.len() - 1].to_string();
                } else if tok.starts_with(&format!("{}=", ATTR_DATA_ROUTE)) {
                    // Skip existing route if we're setting it
                } else {
                    remaining_attrs.push(tok);
                }
            }

            let mut merged_classes = format!("{} {}", CLASS_LAYOUT_ROOT, CLASS_EMBED);
            for cls in existing_classes.split_whitespace() {
                if cls != CLASS_LAYOUT_ROOT
                    && cls != CLASS_EMBED
                    && cls != "main"
                    && cls != CLASS_SCREEN
                {
                    merged_classes.push(' ');
                    merged_classes.push_str(cls);
                }
            }

            let mut merged_tag = format!("<div class=\"{}\"{}", merged_classes, route_attr);
            for attr in remaining_attrs {
                merged_tag.push(' ');
                merged_tag.push_str(&attr);
            }
            merged_tag.push('>');
            let old_inner_start = leading_ws + 5 + tag_end + 1;
            let new_inner_start = merged_tag.len();
            let delta = new_inner_start as isize - old_inner_start as isize;
            if let Some(ref mut s) = slots {
                shift_slots_after(s, old_inner_start, delta);
            }
            if let Some(ref mut rs) = repeater_slots {
                shift_repeater_slots_after(rs, old_inner_start, delta);
            }
            merged_tag.push_str(inner_without_close);
            merged_tag.push_str("</div>");
            return merged_tag;
        }
    }
    let out = format!(
        r#"<div class="{} {}"{}>{}</div>"#,
        CLASS_LAYOUT_ROOT, CLASS_EMBED, route_attr, content_html
    );
    let prefix_len = out.len() - content_html.len() - "</div>".len();
    if let Some(ref mut s) = slots {
        shift_slots_after(s, 0, prefix_len as isize);
    }
    if let Some(ref mut rs) = repeater_slots {
        shift_repeater_slots_after(rs, 0, prefix_len as isize);
    }
    out
}

pub fn format_style_tag(css_content: &str, css_hash: &str) -> String {
    format_style_tag_with_strategy(
        css_content,
        css_hash,
        crate::css::StyleInlineStrategy::Cold,
        true,
    )
}

pub fn format_style_tag_with_strategy(
    css_content: &str,
    css_hash: &str,
    strategy: crate::css::StyleInlineStrategy,
    compression_dict: bool,
) -> String {
    if css_hash.is_empty() {
        return "".to_string();
    }
    let s_url = if css_hash.starts_with('/') {
        css_hash.to_string()
    } else if css_hash.ends_with(".css") {
        format!("/_aether/styles/{}", css_hash)
    } else {
        format!("/_aether/styles/aether.{}.css", css_hash)
    };
    // Under the app's base path inside a static build's `url_base` scope.
    let s_url = crate::url_base::asset_url(&s_url).into_owned();
    let dict_tag = if compression_dict {
        format!(
            r#"<link rel="compression-dictionary" href="{}">"#,
            crate::url_base::asset_url("/_aether/dict/aether_v1.dict")
        )
    } else {
        String::new()
    };

    match strategy {
        crate::css::StyleInlineStrategy::Always => {
            if !css_content.trim().is_empty() {
                let safe_css = escape_inline_style(css_content);
                format!(
                    r#"<style id="{id_inline}" {attr_styles}="{css_hash}">{css_content}</style>{dict_tag}"#,
                    id_inline = ID_INLINE_STYLES,
                    attr_styles = ATTR_STYLES,
                    css_hash = css_hash,
                    css_content = safe_css,
                    dict_tag = dict_tag
                )
            } else if !css_hash.is_empty() {
                format!(
                    r#"<link id="{}" rel="stylesheet" href="{}" {}="{}">{}"#,
                    ID_STYLES, s_url, ATTR_STYLES, css_hash, dict_tag
                )
            } else {
                "".to_string()
            }
        }
        crate::css::StyleInlineStrategy::Never => {
            if !css_hash.is_empty() {
                format!(
                    r#"<link id="{}" rel="stylesheet" href="{}" {}="{}">{}"#,
                    ID_STYLES, s_url, ATTR_STYLES, css_hash, dict_tag
                )
            } else {
                "".to_string()
            }
        }
        crate::css::StyleInlineStrategy::Cold => {
            if css_content.trim().is_empty() {
                if !css_hash.is_empty() {
                    format!(
                        r#"<link id="{}" rel="stylesheet" href="{}" {}="{}">{}"#,
                        ID_STYLES, s_url, ATTR_STYLES, css_hash, dict_tag
                    )
                } else {
                    "".to_string()
                }
            } else {
                // The external sheet is preloaded (warming the cache for the
                // next visit) and the runtime promotes it to a stylesheet at
                // boot. No inline `onload`: a hash-based CSP cannot allow an
                // inline event handler, and the inline <style> already
                // renders the page.
                let safe_css = escape_inline_style(css_content);
                format!(
                    r#"<style id="{id_inline}" {attr_styles}="{css_hash}">{css_content}</style><link id="{id_styles}" rel="preload" href="{s_url}" as="style" {attr_styles}="{css_hash}">{dict_tag}"#,
                    id_inline = ID_INLINE_STYLES,
                    id_styles = ID_STYLES,
                    attr_styles = ATTR_STYLES,
                    css_hash = css_hash,
                    css_content = safe_css,
                    s_url = s_url,
                    dict_tag = dict_tag
                )
            }
        }
    }
}

fn clean_color_scheme_js() -> &'static str {
    static CLEAN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CLEAN.get_or_init(|| {
        crate::css::strip_license_comments(crate::get_aether_color_scheme_js()).trim().to_string()
    })
}

fn clean_media_query_js() -> &'static str {
    static CLEAN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CLEAN.get_or_init(|| {
        crate::css::strip_license_comments(crate::get_aether_media_query_js()).trim().to_string()
    })
}

fn bootstrap_script_cached(theme_str: &str) -> Option<&'static (String, String)> {
    let build = |t: &str| -> (String, String) {
        let body = format!(
            "window.{}={};{}",
            ID_DEFAULT_THEME,
            crate::js::quote(t),
            clean_color_scheme_js()
        );
        let hash = crate::csp::script_hash_source(&body);
        let tag = format!("<script>{body}</script>");
        (tag, hash)
    };
    match theme_str {
        "system" => {
            static SYSTEM: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();
            Some(SYSTEM.get_or_init(|| build("system")))
        }
        "dark" => {
            static DARK: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();
            Some(DARK.get_or_init(|| build("dark")))
        }
        "light" => {
            static LIGHT: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();
            Some(LIGHT.get_or_init(|| build("light")))
        }
        _ => None,
    }
}

pub fn format_bootstrap_head_script(theme: Option<&str>) -> String {
    format_bootstrap_head_script_with_config(theme, true)
}

pub fn format_bootstrap_head_script_with_config(theme: Option<&str>, enabled: bool) -> String {
    format_bootstrap_head_script_and_hash(theme, enabled).0.into_owned()
}

pub(super) fn format_bootstrap_head_script_and_hash(
    theme: Option<&str>,
    enabled: bool,
) -> (std::borrow::Cow<'static, str>, Option<String>) {
    if !enabled {
        return (std::borrow::Cow::Borrowed(""), None);
    }
    let theme_str = theme.unwrap_or("system");
    if let Some((tag, hash)) = bootstrap_script_cached(theme_str) {
        return (std::borrow::Cow::Borrowed(tag.as_str()), Some(hash.clone()));
    }
    let body = format!(
        "window.{}={};{}",
        ID_DEFAULT_THEME,
        crate::js::quote(theme_str),
        clean_color_scheme_js()
    );
    let hash = crate::csp::script_hash_source(&body);
    (std::borrow::Cow::Owned(format!("<script>{body}</script>")), Some(hash))
}

/// The head script that answers this page's media queries, or `""`.
///
/// Emitted only when the page has something for it to do. `media_query.js` is
/// not in the runtime bundle, so a page with no `useMedia` and no
/// `useWindowDimensions` ships none of this -- which is the entire reason the
/// script is a separate file rather than part of `aether.ts`.
///
/// The two globals gate the two halves independently, and the script reads
/// them before it does anything, so emitting one without the other is normal.
pub fn format_media_query_script(artifacts: &CanonicalLayoutArtifacts) -> String {
    format_media_query_script_and_hash(artifacts).0.to_string()
}

pub(super) fn format_media_query_script_and_hash(
    artifacts: &CanonicalLayoutArtifacts,
) -> (&str, Option<&str>) {
    if artifacts.media_queries.is_empty() && !artifacts.needs_viewport {
        return ("", None);
    }
    let (tag, hash) = artifacts.render_cache.media_query_script.get_or_init(|| {
        let clean_script = clean_media_query_js();
        let mut body = String::with_capacity(clean_script.len() + 128);
        if !artifacts.media_queries.is_empty() {
            // `serde_json` rather than hand-quoting: a query is developer-authored
            // text on its way into a <script>, so it has to be escaped by
            // something that knows the rules.
            let map: serde_json::Map<String, serde_json::Value> = artifacts
                .media_queries
                .iter()
                .map(|(k, q)| {
                    let web_q = aether_style_kv::media::web_media_query(q)
                        .unwrap_or_else(|| "not all".to_string());
                    (k.clone(), serde_json::Value::String(web_q))
                })
                .collect();
            body.push_str(&format!("window.__AE_MQ__={};", serde_json::Value::Object(map)));
        }
        if artifacts.needs_viewport {
            body.push_str("window.__AE_MQ_VP__=true;");
        }
        body.push_str(clean_script);
        let hash = crate::csp::script_hash_source(&body);
        (format!("<script>{body}</script>"), Some(hash))
    });
    (tag.as_str(), hash.as_deref())
}

pub(super) fn html_escape_cow(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.bytes().any(|b| matches!(b, b'&' | b'"' | b'<' | b'>')) {
        return std::borrow::Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    std::borrow::Cow::Owned(out)
}

pub(super) fn html_escape(s: &str) -> String {
    html_escape_cow(s).into_owned()
}

/// One `class` token: ASCII letters, digits, `-` and `_`, non-empty. A value
/// with a space would be two classes; one with `"` would end the attribute.
pub(super) fn is_class_token(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A plain CSS `<number>`: optional sign, digits, at most one `.`, at least
/// one digit, and finite when parsed. Written verbatim when it passes, so
/// `1.0` stays `1.0`.
pub(super) fn is_css_number(s: &str) -> bool {
    let body = s.strip_prefix('+').or_else(|| s.strip_prefix('-')).unwrap_or(s);
    let digits = body.chars().filter(|c| c.is_ascii_digit()).count();
    let dots = body.chars().filter(|c| *c == '.').count();
    digits > 0
        && dots <= 1
        && body.chars().all(|c| c.is_ascii_digit() || c == '.')
        && s.parse::<f32>().map(f32::is_finite).unwrap_or(false)
}

pub fn format_seo_meta_tags(
    artifacts: &CanonicalLayoutArtifacts,
    site_url: Option<&str>,
) -> String {
    format_seo_meta_tags_with_config(artifacts, site_url, &WebHeadConfig::default())
}

pub fn format_seo_meta_tags_with_config(
    artifacts: &CanonicalLayoutArtifacts,
    site_url: Option<&str>,
    head_config: &WebHeadConfig,
) -> String {
    format_seo_meta_tags_for_locale(artifacts, site_url, head_config, "")
}

/// The public path of `route` in `locale` under `head_config`'s URL strategy:
/// `/es/docs` with locale prefixes (the default locale stays unprefixed unless
/// `prefix_default_locale`), else `route` itself.
pub fn localized_route_path(route: &str, locale: &str, head_config: &WebHeadConfig) -> String {
    if !head_config.locale_url_prefix
        || locale.is_empty()
        || (locale == head_config.default_locale && !head_config.prefix_default_locale)
    {
        return route.to_string();
    }
    if route == "/" {
        format!("/{locale}")
    } else {
        format!("/{locale}{route}")
    }
}

/// [`format_seo_meta_tags_with_config`] for a page rendered in `locale`: with
/// locale URL prefixes, the canonical URL and the `hreflang` alternates are
/// the prefixed paths; otherwise alternates use `?lang=`.
pub fn format_seo_meta_tags_for_locale(
    artifacts: &CanonicalLayoutArtifacts,
    site_url: Option<&str>,
    head_config: &WebHeadConfig,
    locale: &str,
) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(384);
    let push_tag = |out: &mut String, line: &str| {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    };

    let screen_title = {
        let t = artifacts.page_title.trim();
        if !t.is_empty() {
            t
        } else {
            "Aether Screen"
        }
    };

    if head_config.open_graph {
        out.push_str("  <meta property=\"og:title\" content=\"");
        out.push_str(&html_escape_cow(screen_title));
        out.push_str("\">");
    }

    if let Some(ref desc) = artifacts.description {
        let trimmed = desc.trim();
        if !trimmed.is_empty() {
            let d = html_escape_cow(trimmed);
            if !out.is_empty() {
                out.push('\n');
            }
            let _ = write!(out, "  <meta name=\"description\" content=\"{d}\">");
            if head_config.open_graph {
                let _ = write!(out, "\n  <meta property=\"og:description\" content=\"{d}\">");
            }
        }
    }

    fn non_empty(s: Option<&str>) -> Option<&str> {
        s.map(str::trim).filter(|s| !s.is_empty())
    }
    let raw_og_image = non_empty(artifacts.og_image.as_deref())
        .or_else(|| non_empty(head_config.og_image.as_deref()))
        .unwrap_or("");
    if !raw_og_image.is_empty() {
        let full_og_image: std::borrow::Cow<'_, str> =
            if raw_og_image.starts_with("http://") || raw_og_image.starts_with("https://") {
                std::borrow::Cow::Borrowed(raw_og_image)
            } else if let Some(base) =
                site_url.map(|s| s.trim_end_matches('/')).filter(|s| !s.is_empty())
            {
                if raw_og_image.starts_with('/') {
                    // Under the build's base path, like every asset it links.
                    let image = crate::url_base::asset_url(raw_og_image);
                    std::borrow::Cow::Owned(format!("{base}{image}"))
                } else {
                    std::borrow::Cow::Owned(format!("{base}/{raw_og_image}"))
                }
            } else {
                std::borrow::Cow::Borrowed(raw_og_image)
            };
        let img = html_escape_cow(&full_og_image);
        if head_config.open_graph {
            if !out.is_empty() {
                out.push('\n');
            }
            let _ = write!(out, "  <meta property=\"og:image\" content=\"{img}\">");
        }
        if head_config.twitter {
            push_tag(&mut out, "  <meta name=\"twitter:card\" content=\"summary_large_image\">");
        }
    }

    let route_trimmed = artifacts.route.trim();
    let route_norm: std::borrow::Cow<'_, str> = if !route_trimmed.is_empty() {
        if route_trimmed.starts_with('/') {
            std::borrow::Cow::Borrowed(route_trimmed)
        } else {
            std::borrow::Cow::Owned(format!("/{route_trimmed}"))
        }
    } else {
        std::borrow::Cow::Borrowed("/")
    };
    let site_base =
        site_url.map(|s| s.trim_end_matches('/')).filter(|s| !s.is_empty()).unwrap_or("");
    // A page path as it is published: under the build's base path, and as
    // `<route>.html` with the `html` URL style (`url_base::page_link`; the
    // server's own pages are unchanged).
    let public = |path: &str| crate::url_base::page_link(path).into_owned();
    let page_locale = if locale.is_empty() { head_config.default_locale.as_str() } else { locale };
    let in_page_locales = |loc: &str| {
        head_config
            .page_locales
            .as_ref()
            .map_or(true, |list| list.iter().any(|l| l.eq_ignore_ascii_case(loc)))
    };
    // An untranslated page served in `page_locale` is the default-locale
    // original: point crawlers at that original and advertise no alternates,
    // so the fallback copy isn't indexed as a translation.
    let is_fallback_page = !in_page_locales(page_locale);
    let canonical_locale =
        if is_fallback_page { head_config.default_locale.as_str() } else { page_locale };
    let full_canonical_url: std::borrow::Cow<'_, str> = if head_config.locale_url_prefix {
        std::borrow::Cow::Owned(format!(
            "{site_base}{}",
            public(&localized_route_path(&route_norm, canonical_locale, head_config))
        ))
    } else {
        std::borrow::Cow::Owned(format!("{site_base}{}", public(&route_norm)))
    };
    let canonical = html_escape_cow(&full_canonical_url);
    if head_config.canonical {
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = write!(out, "  <link rel=\"canonical\" href=\"{canonical}\">");
    }
    if head_config.open_graph {
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = write!(out, "  <meta property=\"og:url\" content=\"{canonical}\">");
    }
    // Pseudo-locales (`en-XA`, `ar-XB`) stay negotiable for previews but are never
    // advertised to crawlers as alternates; neither are locales this page has no
    // translation in.
    let public_locales: Vec<&String> = if is_fallback_page {
        Vec::new()
    } else {
        head_config
            .supported_locales
            .iter()
            .filter(|loc| !aether_common::locale_direction::is_pseudo_locale(loc))
            .filter(|loc| in_page_locales(loc))
            .collect()
    };
    if public_locales.len() > 1 && head_config.locale_url_prefix {
        for loc in &public_locales {
            let href = format!(
                "{site_base}{}",
                public(&localized_route_path(&route_norm, loc, head_config))
            );
            if !out.is_empty() {
                out.push('\n');
            }
            let _ = write!(
                out,
                "  <link rel=\"alternate\" hreflang=\"{}\" href=\"{}\">",
                html_escape_cow(loc),
                html_escape_cow(&href)
            );
        }
        let x_default_path = if head_config.prefix_default_locale {
            localized_route_path(&route_norm, &head_config.default_locale, head_config)
        } else {
            route_norm.to_string()
        };
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = write!(
            out,
            "  <link rel=\"alternate\" hreflang=\"x-default\" href=\"{}\">",
            html_escape_cow(&format!("{site_base}{}", public(&x_default_path)))
        );
    } else if public_locales.len() > 1 {
        let sep = if canonical.contains('?') { "&amp;" } else { "?" };
        for loc in public_locales {
            let loc_esc = html_escape_cow(loc);
            if !out.is_empty() {
                out.push('\n');
            }
            let _ = write!(
                out,
                "  <link rel=\"alternate\" hreflang=\"{loc_esc}\" href=\"{canonical}{sep}lang={loc_esc}\">"
            );
        }
        if !out.is_empty() {
            out.push('\n');
        }
        let _ =
            write!(out, "  <link rel=\"alternate\" hreflang=\"x-default\" href=\"{canonical}\">");
    }

    if head_config.markdown_alternate {
        let sep = if canonical.contains('?') { "&amp;" } else { "?" };
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = write!(
            out,
            "  <link rel=\"alternate\" type=\"text/markdown\" href=\"{canonical}{sep}format=md\">"
        );
    }

    out
}
