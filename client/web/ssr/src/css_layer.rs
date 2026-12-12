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

//! Lowering CSS to a style layer, with token and media-query diagnostics.

use super::*;

/// Generates the unified global application stylesheet combining design tokens,
/// core resets, micro-runtime layout primitives (.ae-box, .ae-stack, etc.), and configured
/// global stylesheets from aether_app_config.json.
pub fn generate_global_app_stylesheet(
    custom_stylesheets: &[String],
    app_base_dir: Option<&std::path::Path>,
) -> (String, String) {
    generate_global_app_stylesheet_with_tokens(custom_stylesheets, app_base_dir, None)
}

#[derive(Clone, Debug)]
pub struct TranscodedGlobalStylesResult {
    pub global_css_content: String,
    pub global_css_hash: String,
    pub proto_stylesheet: StyleSheet,
    pub atomic_proto_stylesheet: StyleSheet,
    pub dropped_rules: Vec<CssPassthroughRule>,
    pub dropped_css_content: String,
    /// Findings for the app's own stylesheets, at the severity the profile
    /// gives them. These are the author's to fix and the bundler's to act on.
    pub diagnostics: Vec<AetherDiagnostic>,
    /// Findings for the framework layer (`aether-base.css`,
    /// `aether-components.css`), checked under the `Strict` profile and named
    /// by source path. Never counted against a build (an app author cannot
    /// change them); the framework's own tests keep the list empty.
    pub framework_diagnostics: Vec<AetherDiagnostic>,
}

pub fn parse_css_to_layer(
    layer_enum: Layer,
    layer_name: &str,
    css_content: &str,
) -> (StyleLayer, String, Vec<CssPassthroughRule>) {
    parse_css_to_layer_with_profile(layer_enum, layer_name, css_content, CompilerProfile::Parity)
}

pub fn parse_css_to_layer_with_profile(
    layer_enum: Layer,
    layer_name: &str,
    css_content: &str,
    profile: CompilerProfile,
) -> (StyleLayer, String, Vec<CssPassthroughRule>) {
    let mut sink = DiagnosticSink::new();
    parse_css_to_layer_with_sink(
        layer_enum,
        layer_name,
        css_content,
        profile,
        "<stylesheet>",
        &mut sink,
    )
}

fn should_emit_css_diagnostic_once(file_path: &str, line: usize, col: usize, code: &str) -> bool {
    if file_path == "<inline>" {
        return false;
    }
    static EMITTED: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashSet<(String, usize, usize, String)>>,
    > = std::sync::OnceLock::new();
    let set = EMITTED.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    if let Ok(mut guard) = set.lock() {
        guard.insert((file_path.to_string(), line, col, code.to_string()))
    } else {
        true
    }
}

pub(super) fn collect_tokens_from_json_value(
    val: &serde_json::Value,
    path: &mut Vec<String>,
    out: &mut HashSet<String>,
) {
    let Some(obj) = val.as_object() else { return };
    if obj.contains_key("$value") || obj.contains_key("value") {
        if !path.is_empty() {
            let joined = path.join("-");
            out.insert(format!("--{joined}"));
        }
        return;
    }
    for (k, sub_val) in obj {
        if k.starts_with('$') {
            continue;
        }
        path.push(k.clone());
        collect_tokens_from_json_value(sub_val, path, out);
        path.pop();
    }
}

pub(super) fn collect_custom_props_from_css(css: &str, out: &mut HashSet<String>) {
    let bytes = css.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut prev_sig = b'{';
    while i < len {
        let b = bytes[i];
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        if b == b'\'' || b == b'"' {
            let quote = b;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            prev_sig = quote;
            continue;
        }
        if b == b'-'
            && i + 1 < len
            && bytes[i + 1] == b'-'
            && (prev_sig == b'{' || prev_sig == b';')
        {
            let start = i;
            i += 2;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
            {
                i += 1;
            }
            if i > start + 2 {
                let ident = &css[start..i];
                let mut j = i;
                while j < len && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < len && bytes[j] == b':' {
                    out.insert(ident.to_string());
                }
            }
            prev_sig = b'-';
            continue;
        }
        if !b.is_ascii_whitespace() {
            prev_sig = b;
        }
        i += 1;
    }
}

pub(super) fn default_known_css_tokens(include_framework_tokens: bool) -> HashSet<String> {
    let mut out = HashSet::new();
    if include_framework_tokens {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(crate::get_aether_tokens_json())
        {
            let mut path = Vec::new();
            collect_tokens_from_json_value(&val, &mut path, &mut out);
        }
        collect_custom_props_from_css(crate::get_aether_base_css(), &mut out);
    }
    out
}

/// Extracts every `--token` referenced via `var(--token)` in `value` that has NO fallback
/// argument (`var(--token, fallback)` is excluded for the outer token, though its fallback is
/// scanned recursively).
fn extract_unfallback_var_tokens(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = value.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i + 4 < len {
        let is_var = bytes[i..i + 4].eq_ignore_ascii_case(b"var(")
            && (i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'-'
                    || bytes[i - 1] == b'_'));
        if !is_var {
            i += 1;
            continue;
        }
        let inner_start = i + 4;
        let mut depth = 1usize;
        let mut j = inner_start;
        let mut comma_at_top: Option<usize> = None;
        let mut in_single = false;
        let mut in_double = false;
        while j < len && depth > 0 {
            let b = bytes[j];
            if in_single {
                if b == b'\\' && j + 1 < len {
                    j += 2;
                    continue;
                }
                if b == b'\'' {
                    in_single = false;
                }
            } else if in_double {
                if b == b'\\' && j + 1 < len {
                    j += 2;
                    continue;
                }
                if b == b'"' {
                    in_double = false;
                }
            } else {
                match b {
                    b'\'' => in_single = true,
                    b'"' => in_double = true,
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    b',' if depth == 1 && comma_at_top.is_none() => {
                        comma_at_top = Some(j);
                    }
                    _ => {}
                }
            }
            j += 1;
        }
        if depth == 0 {
            if let Some(comma_idx) = comma_at_top {
                // Has a fallback: inspect the fallback expression itself in case it chains
                // another `var(--other)` without a fallback, or is empty (`var(--token, )`).
                let fallback_slice = value[comma_idx + 1..j].trim();
                if fallback_slice.is_empty() {
                    let ident = value[inner_start..comma_idx].trim();
                    if ident.starts_with("--") {
                        out.push(ident.to_string());
                    }
                } else {
                    out.extend(extract_unfallback_var_tokens(fallback_slice));
                }
            } else {
                let ident = value[inner_start..j].trim();
                if ident.starts_with("--") {
                    out.push(ident.to_string());
                }
            }
            i = j + 1;
        } else {
            break;
        }
    }
    out
}

/// The button variant classes whose colors are token roles, with their role
/// (`.ae-button-tonal` is `.ae-button-secondary`'s alias, reading `--button-secondary-*`).
const BUTTON_VARIANT_ROLES: [(&str, &str); 8] = [
    ("primary", "primary"),
    ("filled", "primary"),
    ("secondary", "secondary"),
    ("tonal", "secondary"),
    ("outline", "outline"),
    ("ghost", "ghost"),
    ("text", "ghost"),
    ("danger", "danger"),
];

/// The button role a selector restyles (`.ae-button-secondary:hover` is `secondary`), if any.
fn button_variant_role(selector: &str) -> Option<&'static str> {
    BUTTON_VARIANT_ROLES.iter().find_map(|(class, role)| {
        let needle = format!(".ae-button-{class}");
        selector.match_indices(&needle).any(|(at, _)| {
            let next = selector[at + needle.len()..].chars().next();
            !next.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
        .then_some(*role)
    })
}

/// AE5009 for an app rule that colors a button variant class directly. Web applies it, but
/// Android, iOS and Flutter draw a variant from its role tokens, so the rule restyles web only;
/// the finding names the token (`button.secondary.bg`) that restyles every platform.
fn report_variant_color_overrides(
    selector: &str,
    decl_pairs: &[(String, String)],
    span: &SourceSpan,
    file_path: &str,
    sink: &mut DiagnosticSink,
    seen: &mut std::collections::HashSet<(String, String)>,
) {
    let Some(role) = button_variant_role(selector) else { return };
    let state = if selector.contains(":hover") {
        "hover-"
    } else if selector.contains(":active") {
        "active-"
    } else {
        ""
    };
    for (key, value) in decl_pairs {
        let slot = match key.as_str() {
            "background" | "background-color" => "bg",
            "color" => "fg",
            "border-color" => "border",
            _ => continue,
        };
        // A value read from the role token itself keeps every platform in step.
        if value.contains("var(--button-") {
            continue;
        }
        if !seen.insert((selector.to_string(), format!("AE5009:{key}"))) {
            continue;
        }
        let token = format!("button.{role}.{state}{slot}");
        let message = format!(
            "'{selector}' sets '{key}' on a button variant, which restyles web only: Android, iOS \
             and Flutter draw the variant from its role tokens. Define '{token}' in tokens.json instead."
        );
        sink.push(
            AetherDiagnostic::from_code(
                DiagnosticCode::VariantColorOutsideTokenRole,
                DiagnosticSeverity::Warning,
                message,
                file_path,
            )
            .with_span(span.clone())
            .with_explanation(
                "A button variant's colors are token roles (`.ae-button-secondary` reads `--button-secondary-bg`, falling back to the semantic color). Every platform reads the role tokens; only web reads a CSS rule on the variant class.",
            )
            .with_suggested_fix(format!(
                "Remove '{key}' from '{selector}' and set '{token}' in 'styles/tokens.json'."
            )),
        );
    }
}

fn closest_known_token<'a>(target: &str, known: &'a HashSet<String>) -> Option<&'a str> {
    let mut best: Option<(&'a str, usize)> = None;
    for cand in known {
        if cand.len().abs_diff(target.len()) > 3 {
            continue;
        }
        let a: Vec<char> = target.chars().collect();
        let b: Vec<char> = cand.chars().collect();
        let mut prev: Vec<usize> = (0..=b.len()).collect();
        let mut curr = vec![0usize; b.len() + 1];
        for (i, &ca) in a.iter().enumerate() {
            curr[0] = i + 1;
            for (j, &cb) in b.iter().enumerate() {
                let cost = usize::from(ca != cb);
                curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
            }
            std::mem::swap(&mut prev, &mut curr);
        }
        let dist = prev[b.len()];
        if dist <= 3
            && best
                .map_or(true, |(_, d)| dist < d || (dist == d && cand.as_str() < best.unwrap().0))
        {
            best = Some((cand.as_str(), dist));
        }
    }
    best.map(|(s, _)| s)
}

/// AE1067/AE1068/AE5008 for the declarations of one accepted rule: a value the
/// typed field cannot carry (`width: fit-content`, `height: calc(100vh -
/// var(--h))`), one it carries as a stand-in (`inset: 0 auto`, `clamp()`), or a
/// `var(--token)` reference without a fallback whose token is not defined in
/// `core/styles/tokens.json` (when enabled) or the app's `tokens.json`.
/// Web renders the raw stylesheet either way; the finding says what mobile
/// does with the declaration.
///
/// The lowering is a dry run through the same mapper and policy the typed
/// sheet uses, so this reports exactly what `lower_css_props_to_layout_style`
/// refuses or approximates, with the same words the JSX compiler uses for an
/// inline `style={{}}` (`StyleKvOutcome::value_finding`). Findings are
/// warnings in `Parity` (and errors in `Strict` for `AE5008`); the profile
/// decides whether they stop the bundle. One finding per (selector, property)
/// per call; printed once per (file, position, code, property) across calls,
/// the way the selector findings are.
fn report_declaration_findings(
    selector: &str,
    decl_pairs: &[(String, String)],
    span: &SourceSpan,
    profile: CompilerProfile,
    file_path: &str,
    sink: &mut DiagnosticSink,
    seen: &mut std::collections::HashSet<(String, String)>,
    known_tokens: &HashSet<String>,
) {
    let mut scratch = LayoutStyle::new();
    for (key, value) in decl_pairs {
        // Custom property declarations (`--foo: ...`) define tokens; still check any `var()`
        // references on their right-hand side.
        if !key.starts_with("--") && key != "animation" && !key.starts_with("animation-") {
            let outcome = aether_style_kv::apply_layout_style_kv_owned(
                &mut scratch,
                key,
                value,
                aether_style_kv::UntypedPolicy::Drop,
            );
            if let Some(message) = outcome.value_finding(key, value) {
                if seen.insert((selector.to_string(), key.clone())) {
                    let (code, explanation, fix) = match outcome {
                        aether_style_kv::StyleKvOutcome::Rejected { .. } => (
                            DiagnosticCode::StyleValueNotCarried,
                            "This property has a typed style field, but its value cannot be represented in that field. Web renders the CSS declaration from the raw stylesheet, while Android and iOS ignore it.",
                            "Use a supported value format (listed in the warning message), or move the declaration to a '*.web.css' stylesheet.",
                        ),
                        _ => (
                            DiagnosticCode::StyleValueApproximated,
                            "The mobile stylesheet stores a simplified approximation of this value on Android and iOS, while Web renders the exact CSS declaration.",
                            "Use a value format supported across all platforms, or keep this value if the mobile approximation is acceptable.",
                        ),
                    };
                    sink.push(
                        AetherDiagnostic::from_code(
                            code,
                            DiagnosticSeverity::Warning,
                            message.clone(),
                            file_path,
                        )
                        .with_span(span.clone())
                        .with_explanation(explanation)
                        .with_suggested_fix(fix),
                    );
                    if profile != CompilerProfile::Permissive
                        && should_emit_css_diagnostic_once(
                            file_path,
                            span.line,
                            span.column,
                            &format!("{}:{}", code.as_str(), key),
                        )
                    {
                        eprintln!(
                            "[CSS Transcoder Warning] [{}] {} (in '{}', line {}:{})",
                            code.as_str(),
                            message,
                            selector,
                            span.line,
                            span.column
                        );
                        if !span.snippet.is_empty() {
                            eprintln!("  --> {}:{}:{}", file_path, span.line, span.column);
                            eprintln!("   |");
                            eprintln!("{:>2} | {}", span.line, span.snippet);
                            eprintln!("   |");
                        }
                        eprintln!("     💡 {}", fix);
                    }
                }
                continue;
            }
        }

        for token in extract_unfallback_var_tokens(value) {
            if known_tokens.contains(&token) {
                continue;
            }
            if !seen.insert((selector.to_string(), format!("{key}:{token}"))) {
                continue;
            }
            let sev = match profile {
                CompilerProfile::Strict => DiagnosticSeverity::Error,
                CompilerProfile::Parity => DiagnosticSeverity::Warning,
                CompilerProfile::Permissive => DiagnosticSeverity::Suggestion,
            };
            let did_you_mean = closest_known_token(&token, known_tokens)
                .map(|s| format!(" Did you mean '{s}'?"))
                .unwrap_or_default();
            let message = format!(
                "Unknown design token '{token}' in '{key}: {value}' has no fallback and is not defined in tokens.json.{did_you_mean}"
            );
            let fix = format!(
                "Define '{token}' in 'styles/tokens.json', enable 'framework_styles.tokens', or provide a CSS fallback value such as 'var({token}, <fallback>)'."
            );
            sink.push(
                AetherDiagnostic::from_code(
                    DiagnosticCode::UnknownDesignToken,
                    sev,
                    message.clone(),
                    file_path,
                )
                .with_span(span.clone())
                .with_explanation("Native mobile runtimes (Android Compose and iOS SwiftUI) and Web SSR resolve design tokens from the compiled token bundle and contain no hardcoded runtime fallback color tables. An undefined token without a CSS fallback ('var(--token, fallback)') resolves to transparent/unset at runtime.")
                .with_suggested_fix(&fix),
            );
            if profile != CompilerProfile::Permissive
                && should_emit_css_diagnostic_once(
                    file_path,
                    span.line,
                    span.column,
                    &format!("{}:{}:{}", DiagnosticCode::UnknownDesignToken.as_str(), key, token),
                )
            {
                let label = if profile == CompilerProfile::Strict { "Error" } else { "Warning" };
                eprintln!(
                    "[CSS Transcoder {label}] [{}] {} (in '{}', line {}:{})",
                    DiagnosticCode::UnknownDesignToken.as_str(),
                    message,
                    selector,
                    span.line,
                    span.column
                );
                if !span.snippet.is_empty() {
                    eprintln!("  --> {}:{}:{}", file_path, span.line, span.column);
                    eprintln!("   |");
                    eprintln!("{:>2} | {}", span.line, span.snippet);
                    eprintln!("   |");
                }
                eprintln!("     💡 {}", fix);
            }
        }
    }
}

pub fn parse_css_to_layer_with_sink(
    layer_enum: Layer,
    layer_name: &str,
    css_content: &str,
    profile: CompilerProfile,
    file_path: &str,
    sink: &mut DiagnosticSink,
) -> (StyleLayer, String, Vec<CssPassthroughRule>) {
    let mut known_tokens = default_known_css_tokens(true);
    collect_custom_props_from_css(css_content, &mut known_tokens);
    parse_css_to_layer_in_media(
        layer_enum,
        layer_name,
        css_content,
        profile,
        file_path,
        sink,
        "",
        &known_tokens,
    )
}

/// The query of a `@media <raw>` block inside a block of query `outer` (empty at the top
/// level), canonicalized (`StyleClass.media`): empty for a media type every Aether surface is
/// (`screen`), whose rules always apply. `None` when the two cannot be joined into one query
/// (either is a comma list).
fn media_block_query(outer: &str, raw: &str) -> Option<String> {
    if aether_style_kv::media::is_screen_media_type(raw) {
        return Some(outer.to_string());
    }
    let query = aether_style_kv::media::canonical_media_query(raw);
    if outer.is_empty() {
        Some(query)
    } else if outer.contains(',') || query.contains(',') {
        None
    } else {
        Some(format!("{outer} and {query}"))
    }
}

/// The findings for one top-level `@media` query: none when Android and iOS evaluate it
/// exactly; AE1054 for a web-only feature that gates an enhancement (its rules do not apply on
/// mobile), AE1055 for a breakpoint mobile cannot place (`em` units), AE5004 for a query
/// mobile has no reading of at all (`print`). Its rules render on web regardless.
fn report_media_query(
    query: &str,
    span: &SourceSpan,
    profile: CompilerProfile,
    file_path: &str,
    sink: &mut DiagnosticSink,
) {
    let (code, message, fix) = match aether_style_kv::media::compile_media_query(query) {
        Some(c) => match c.tier {
            None => return,
            Some(aether_style_kv::WebOnlyKind::Additive) => (
                DiagnosticCode::WebOnlyMediaFeature,
                format!("'@media {query}' uses a media feature only the web can evaluate; its rules do not apply on Android and iOS."),
                "No change needed if the rules are a progressive enhancement. To style all three platforms, use min-width, max-width, min-height, max-height, prefers-color-scheme or orientation.",
            ),
            Some(aether_style_kv::WebOnlyKind::Divergent) => (
                DiagnosticCode::DivergentMediaQuery,
                format!("'@media {query}' resolves a different layout on web than on Android and iOS, where its rules do not apply."),
                "Express the breakpoint in px, for example '(min-width: 640px)' rather than '(min-width: 40em)'.",
            ),
        },
        None => (
            DiagnosticCode::CssUnsupportedAtRule,
            format!("'@media {query}' is not a media query Android and iOS can evaluate; its rules apply on web only."),
            "Keep print and other web-only media in the shared stylesheet if web-only is intended, or move them to a companion *.web.css file.",
        ),
    };
    let sev = match profile {
        CompilerProfile::Strict => DiagnosticSeverity::Error,
        CompilerProfile::Parity => DiagnosticSeverity::Warning,
        CompilerProfile::Permissive => DiagnosticSeverity::Suggestion,
    };
    sink.push(
        AetherDiagnostic::from_code(code, sev, message.clone(), file_path)
            .with_span(span.clone())
            .with_explanation("Shared `@media` rules are resolved at compile time for Android and iOS from `sys.viewportWidth`, `sys.viewportHeight`, `sys.colorScheme` and orientation; web renders them as real `@media` rules.")
            .with_suggested_fix(fix),
    );
    if profile != CompilerProfile::Permissive
        && should_emit_css_diagnostic_once(file_path, span.line, span.column, code.as_str())
    {
        eprintln!(
            "[CSS Transcoder Warning] [{}] {} (line {}:{})\n     💡 {}",
            code.as_str(),
            message,
            span.line,
            span.column,
            fix
        );
    }
}

/// [`parse_css_to_layer_with_sink`] for CSS inside a `@media` block of query `media` (empty
/// at the top level). Rules inside `@media` blocks are parsed on their own, with the source
/// offsets kept so findings point at them, and tagged with the block's query
/// (`StyleClass.media`); they follow every rule outside `@media` in the layer, which is the
/// order the style linker and the web's atomic `@media` rules give them.
pub(super) fn parse_css_to_layer_in_media(
    layer_enum: Layer,
    layer_name: &str,
    css_content: &str,
    profile: CompilerProfile,
    file_path: &str,
    sink: &mut DiagnosticSink,
    media: &str,
    known_tokens: &HashSet<String>,
) -> (StyleLayer, String, Vec<CssPassthroughRule>) {
    let mut reported_declarations: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    let (cleaned, at_rule_drops, media_blocks) = preprocess_css_at_rules(css_content, true);
    let (ordered_spans, raw_rules) = parse_css_from_cleaned_ordered_with_spans(&cleaned);
    let line_index = LineIndex::new(css_content);
    let mut class_map: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut hover_map: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut active_map: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut focus_map: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut disabled_map: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut checked_map: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut selected_map: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut focus_visible_map: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut invalid_map: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut extracted_class_names: Vec<String> = Vec::new();
    let mut ordered_class_names: Vec<String> = Vec::new();
    let mut ordered_hover_classes: Vec<String> = Vec::new();
    let mut ordered_active_classes: Vec<String> = Vec::new();
    let mut ordered_focus_classes: Vec<String> = Vec::new();
    let mut ordered_disabled_classes: Vec<String> = Vec::new();
    let mut ordered_checked_classes: Vec<String> = Vec::new();
    let mut ordered_selected_classes: Vec<String> = Vec::new();
    let mut ordered_focus_visible_classes: Vec<String> = Vec::new();
    let mut ordered_invalid_classes: Vec<String> = Vec::new();
    let mut dropped_rules: Vec<CssPassthroughRule> = Vec::new();
    // Class name -> the selector its declarations are keyed by in the maps.
    let mut selector_of: HashMap<String, String> = HashMap::new();

    for at_drop in at_rule_drops {
        let span = line_index.resolve_span(at_drop.offset, at_drop.length);
        let sev = match profile {
            CompilerProfile::Strict => DiagnosticSeverity::Error,
            CompilerProfile::Parity => DiagnosticSeverity::Warning,
            CompilerProfile::Permissive => DiagnosticSeverity::Suggestion,
        };
        let mut diag = AetherDiagnostic::from_code(
            DiagnosticCode::CssUnsupportedAtRule,
            sev,
            format!(
                "Dropped unsupported {} '{}' for mobile targets",
                at_drop.reason.to_lowercase(),
                at_drop.selector
            ),
            file_path,
        )
        .with_span(span.clone())
        .with_explanation(at_drop.reason.clone());
        if let Some(ref hint) = at_drop.suggestion {
            diag = diag.with_suggested_fix(hint);
        }
        sink.push(diag);

        let should_print = should_emit_css_diagnostic_once(
            file_path,
            span.line,
            span.column,
            DiagnosticCode::CssUnsupportedAtRule.as_str(),
        );
        if should_print {
            match profile {
                CompilerProfile::Parity => {
                    eprintln!(
                        "[CSS Transcoder Warning] [{}] Dropped unsupported {} '{}' for mobile targets (line {}:{})",
                        DiagnosticCode::CssUnsupportedAtRule.as_str(),
                        at_drop.reason.to_lowercase(),
                        at_drop.selector,
                        span.line,
                        span.column
                    );
                    if !span.snippet.is_empty() {
                        eprintln!("  --> {}:{}:{}", file_path, span.line, span.column);
                        eprintln!("   |");
                        eprintln!("{:>2} | {}", span.line, span.snippet);
                        eprintln!("   |");
                    }
                    if let Some(ref hint) = at_drop.suggestion {
                        eprintln!("     {}", hint);
                    }
                }
                CompilerProfile::Strict => {
                    eprintln!(
                        "[CSS Transcoder Error] [{}] Unsupported {} '{}' is disallowed in strict mode (line {}:{})",
                        DiagnosticCode::CssUnsupportedAtRule.as_str(),
                        at_drop.reason.to_lowercase(),
                        at_drop.selector,
                        span.line,
                        span.column
                    );
                    if !span.snippet.is_empty() {
                        eprintln!("  --> {}:{}:{}", file_path, span.line, span.column);
                        eprintln!("   |");
                        eprintln!("{:>2} | {}", span.line, span.snippet);
                        eprintln!("   |");
                    }
                    if let Some(ref hint) = at_drop.suggestion {
                        eprintln!("     {}", hint);
                    }
                }
                CompilerProfile::Permissive => {}
            }
        }
        dropped_rules.push(at_drop);
    }

    for span_entry in &ordered_spans {
        let sel_str = &span_entry.selector;
        let props = match raw_rules.get(sel_str) {
            Some(p) => p,
            None => continue,
        };
        let normalized_sel = normalize_selector(sel_str);
        let mut decl_pairs: Vec<(String, String)> =
            props.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        decl_pairs.sort_by(|a, b| a.0.cmp(&b.0));

        if let Some((target_class, state_opt)) = parse_selector_target(&normalized_sel) {
            let base_tag =
                normalized_sel.split(':').next().unwrap_or("").trim().trim_start_matches('*');
            let is_tag = map_allowed_tag_selector(base_tag).is_some();
            let is_root = target_class == ":root" || normalized_sel == ":root";

            if is_root && layer_enum == Layer::App {
                let span = line_index.resolve_span(span_entry.offset, span_entry.length);
                let sev = match profile {
                    CompilerProfile::Strict => DiagnosticSeverity::Error,
                    CompilerProfile::Parity => DiagnosticSeverity::Warning,
                    CompilerProfile::Permissive => DiagnosticSeverity::Suggestion,
                };
                let diag = AetherDiagnostic::from_code(
                    DiagnosticCode::CssRootSelectorInMultiplatform,
                    sev,
                    "':root' selector detected in shared multiplatform stylesheet. Global CSS variables in :root are not supported on native mobile runtimes and should be declared in tokens.json.",
                    file_path,
                )
                .with_span(span.clone())
                .with_explanation("Shared application styles in @layer app are compiled for multiplatform targets (Web, Android, iOS). Native mobile engines do not support the DOM ':root' pseudo-class or CSS custom property cascading.")
                .with_suggested_fix("Move design tokens and theme variables to 'styles/tokens.json' or use a companion '*.web.css' file for web-only styles.");
                sink.push(diag);

                if should_emit_css_diagnostic_once(
                    file_path,
                    span.line,
                    span.column,
                    DiagnosticCode::CssRootSelectorInMultiplatform.as_str(),
                ) {
                    match profile {
                        CompilerProfile::Parity => {
                            eprintln!(
                                "[CSS Transcoder Warning] [{}] ':root' selector detected in shared multiplatform stylesheet (line {}:{})",
                                DiagnosticCode::CssRootSelectorInMultiplatform.as_str(),
                                span.line,
                                span.column
                            );
                            if !span.snippet.is_empty() {
                                eprintln!("  --> {}:{}:{}", file_path, span.line, span.column);
                                eprintln!("   |");
                                eprintln!("{:>2} | {}", span.line, span.snippet);
                                eprintln!("   |");
                            }
                            eprintln!("     💡 Suggestion: Move CSS variables to 'styles/tokens.json' or use a companion '*.web.css' file.");
                        }
                        CompilerProfile::Strict => {
                            eprintln!(
                                "[CSS Transcoder Error] [{}] ':root' selector is disallowed in strict mode (line {}:{})",
                                DiagnosticCode::CssRootSelectorInMultiplatform.as_str(),
                                span.line,
                                span.column
                            );
                            if !span.snippet.is_empty() {
                                eprintln!("  --> {}:{}:{}", file_path, span.line, span.column);
                                eprintln!("   |");
                                eprintln!("{:>2} | {}", span.line, span.snippet);
                                eprintln!("   |");
                            }
                            eprintln!("     💡 Fix: Move CSS variables to 'styles/tokens.json' or use a companion '*.web.css' file.");
                        }
                        CompilerProfile::Permissive => {}
                    }
                }
            }

            if !is_root {
                let span = line_index.resolve_span(span_entry.offset, span_entry.length);
                report_declaration_findings(
                    &normalized_sel,
                    &decl_pairs,
                    &span,
                    profile,
                    file_path,
                    sink,
                    &mut reported_declarations,
                    known_tokens,
                );
                if matches!(layer_enum, Layer::Theme | Layer::App) {
                    report_variant_color_overrides(
                        &normalized_sel,
                        &decl_pairs,
                        &span,
                        file_path,
                        sink,
                        &mut reported_declarations,
                    );
                }
            }

            if !extracted_class_names.contains(&target_class) {
                extracted_class_names.push(target_class.clone());
            }

            // The rule's selector without its state: `button:hover` keys `button`, `.a.b`
            // keys `.a.b` (its class is `ae_compound_a_b`).
            let css_selector = if is_root {
                ":root".to_string()
            } else if is_tag {
                target_class.clone()
            } else {
                let base_sel = normalized_sel.split(':').next().unwrap_or(&normalized_sel).trim();
                if base_sel.starts_with('.') || base_sel.starts_with('#') {
                    base_sel.to_string()
                } else {
                    format!(".{}", base_sel)
                }
            };

            selector_of.entry(target_class.clone()).or_insert_with(|| css_selector.clone());

            match state_opt {
                None => {
                    if !ordered_class_names.contains(&css_selector) {
                        ordered_class_names.push(css_selector.clone());
                    }
                    merge_declarations(class_map.entry(css_selector).or_default(), &props);
                }
                Some("hover") => {
                    if !ordered_hover_classes.contains(&css_selector) {
                        ordered_hover_classes.push(css_selector.clone());
                    }
                    merge_declarations(hover_map.entry(css_selector).or_default(), &props);
                }
                Some("active") => {
                    if !ordered_active_classes.contains(&css_selector) {
                        ordered_active_classes.push(css_selector.clone());
                    }
                    merge_declarations(active_map.entry(css_selector).or_default(), &props);
                }
                Some("focus") => {
                    if !ordered_focus_classes.contains(&css_selector) {
                        ordered_focus_classes.push(css_selector.clone());
                    }
                    merge_declarations(focus_map.entry(css_selector).or_default(), &props);
                }
                Some("disabled") => {
                    if !ordered_disabled_classes.contains(&css_selector) {
                        ordered_disabled_classes.push(css_selector.clone());
                    }
                    merge_declarations(disabled_map.entry(css_selector).or_default(), &props);
                }
                Some("checked") => {
                    if !ordered_checked_classes.contains(&css_selector) {
                        ordered_checked_classes.push(css_selector.clone());
                    }
                    merge_declarations(checked_map.entry(css_selector).or_default(), &props);
                }
                Some("selected") => {
                    if !ordered_selected_classes.contains(&css_selector) {
                        ordered_selected_classes.push(css_selector.clone());
                    }
                    merge_declarations(selected_map.entry(css_selector).or_default(), &props);
                }
                Some("focus-visible") => {
                    if !ordered_focus_visible_classes.contains(&css_selector) {
                        ordered_focus_visible_classes.push(css_selector.clone());
                    }
                    merge_declarations(focus_visible_map.entry(css_selector).or_default(), &props);
                }
                Some("invalid") => {
                    if !ordered_invalid_classes.contains(&css_selector) {
                        ordered_invalid_classes.push(css_selector.clone());
                    }
                    merge_declarations(invalid_map.entry(css_selector).or_default(), &props);
                }
                _ => {}
            }
        } else if let Some(reason) = classify_unsupported_selector(&normalized_sel) {
            let is_err = profile == CompilerProfile::Strict;
            let suggestion = generate_suggestion_hint(&normalized_sel, is_err);

            dropped_rules.push(CssPassthroughRule {
                selector: normalized_sel.clone(),
                reason: reason.to_string(),
                suggestion: suggestion.clone(),
                declarations: decl_pairs,
                offset: span_entry.offset,
                length: span_entry.length,
            });

            let diag_code = match reason {
                "Child combinator"
                | "Adjacent sibling combinator"
                | "General sibling combinator"
                | "Descendant combinator" => DiagnosticCode::CssUnsupportedCombinator,
                "Pseudo-element" | "Structural/dynamic pseudo-class" => {
                    DiagnosticCode::CssUnsupportedPseudo
                }
                _ => DiagnosticCode::CssSyntaxError,
            };

            let span = line_index.resolve_span(span_entry.offset, span_entry.length);
            let sev = match profile {
                CompilerProfile::Strict => DiagnosticSeverity::Error,
                CompilerProfile::Parity => DiagnosticSeverity::Warning,
                CompilerProfile::Permissive => DiagnosticSeverity::Suggestion,
            };
            let mut diag = AetherDiagnostic::from_code(
                diag_code,
                sev,
                format!(
                    "Dropped unsupported {} '{}' for mobile targets",
                    reason.to_lowercase(),
                    normalized_sel
                ),
                file_path,
            )
            .with_span(span.clone())
            .with_explanation(reason.to_string());
            if let Some(ref hint) = suggestion {
                diag = diag.with_suggested_fix(hint);
            }
            sink.push(diag);

            if should_emit_css_diagnostic_once(
                file_path,
                span.line,
                span.column,
                diag_code.as_str(),
            ) {
                match profile {
                    CompilerProfile::Parity => {
                        eprintln!(
                            "[CSS Transcoder Warning] [{}] Dropped unsupported {} '{}' for mobile targets (line {}:{})",
                            diag_code.as_str(),
                            reason.to_lowercase(),
                            normalized_sel,
                            span.line,
                            span.column
                        );
                        if !span.snippet.is_empty() {
                            eprintln!("  --> {}:{}:{}", file_path, span.line, span.column);
                            eprintln!("   |");
                            eprintln!("{:>2} | {}", span.line, span.snippet);
                            eprintln!("   |");
                        }
                        if let Some(ref hint) = suggestion {
                            eprintln!("     {}", hint);
                        }
                    }
                    CompilerProfile::Strict => {
                        eprintln!(
                            "[CSS Transcoder Error] [{}] Unsupported selector '{}' is disallowed in strict mode (line {}:{})",
                            diag_code.as_str(),
                            normalized_sel,
                            span.line,
                            span.column
                        );
                        if !span.snippet.is_empty() {
                            eprintln!("  --> {}:{}:{}", file_path, span.line, span.column);
                            eprintln!("   |");
                            eprintln!("{:>2} | {}", span.line, span.snippet);
                            eprintln!("   |");
                        }
                        if let Some(ref hint) = suggestion {
                            eprintln!("{}", hint);
                        }
                    }
                    CompilerProfile::Permissive => {}
                }
            }
        }
    }

    let mut layer = StyleLayer::new();
    layer.set_layer(layer_enum);
    layer.set_layer_name(layer_name.to_string());

    let keyframe_registry = extract_keyframes_from_css(css_content);

    // Source order (first appearance): the style linker breaks specificity ties by it.
    for cls in &extracted_class_names {
        let mut style_cls = StyleClass::new();
        style_cls.set_class_name(cls.clone());
        style_cls.set_layer(layer_enum);

        let selector = if let Some(sel) = selector_of.get(cls) {
            sel.clone()
        } else if cls.starts_with('.')
            || cls.starts_with('#')
            || cls.starts_with(':')
            || cls.starts_with('*')
            || cls.starts_with('[')
            || map_allowed_tag_selector(cls).is_some()
        {
            cls.clone()
        } else {
            format!(".{}", cls)
        };
        let anim_prop_opt = class_map
            .get(&selector)
            .or_else(|| class_map.get(cls))
            .and_then(|p| p.get("animation").or_else(|| p.get("animation-name")));

        if let Some(anim_str) = anim_prop_opt {
            if let Some(config) = parse_animation_shorthand(anim_str, Some(&keyframe_registry)) {
                style_cls.set_animation(config);
            }
        } else if let Some(config) = create_builtin_animation_config(cls) {
            style_cls.set_animation(config);
        }

        // `transition: opacity 200ms, color 150ms` as per-property transition tracks for mobile
        // (STATE_SEMANTICS.md §17.3), the same tracks an inline `transition` writes; the node-level
        // duration stays in the base style. Web takes the declaration as written.
        // A keyframe `animation` on the same class keeps the properties it animates
        // (`merge_transition_tracks`). The node-level duration becomes what an inline
        // `transition` leaves (`all` with a curve, or untracked properties), so a property
        // without a track animates natively only when the web animates it too.
        let mut class_node_duration: Option<Option<u32>> = None;
        if let Some(entries) = class_map
            .get(&selector)
            .or_else(|| class_map.get(cls))
            .and_then(|p| p.get("transition"))
            .and_then(|t| aether_style_kv::transition::parse_transition(t).ok())
        {
            let mut tracks = layout_rust_proto::AnimationConfig::new();
            let (_, node_duration) =
                aether_style_kv::transition::apply_transition(&mut tracks.as_mut(), &entries);
            class_node_duration = Some(node_duration);
            let mut config = if style_cls.has_animation() {
                style_cls.animation().to_owned()
            } else {
                layout_rust_proto::AnimationConfig::new()
            };
            aether_style_kv::transition::merge_transition_tracks(
                &mut config.as_mut(),
                tracks.as_view(),
            );
            // Marks the declaration (`transition: none` included) so it overrides a lower
            // class's transition in the cascade; the linker drops the marker.
            config.tracks_mut().push(aether_style_kv::transition::transition_declared_marker());
            style_cls.set_animation(config);
        }

        // Typed styles for the mobile resolver. The CSS text above is what web
        // renders; these are what Android/iOS merge at mount.
        if let Some(props) = class_map.get(&selector).or_else(|| class_map.get(cls)) {
            if let Some(mut ls) = lower_css_props_to_layout_style(props) {
                if let Some(node_duration) = class_node_duration {
                    ls.set_transition_duration_ms(node_duration.unwrap_or(0));
                }
                style_cls.set_base_style(ls);
            }
        }
        if let Some(ls) = hover_map
            .get(&selector)
            .or_else(|| hover_map.get(cls))
            .and_then(lower_css_props_to_layout_style)
        {
            style_cls.set_hover_style(ls);
        }
        if let Some(ls) = active_map
            .get(&selector)
            .or_else(|| active_map.get(cls))
            .and_then(lower_css_props_to_layout_style)
        {
            style_cls.set_active_style(ls);
        }
        if let Some(ls) = focus_map
            .get(&selector)
            .or_else(|| focus_map.get(cls))
            .and_then(lower_css_props_to_layout_style)
        {
            style_cls.set_focus_style(ls);
        }
        if let Some(ls) = disabled_map
            .get(&selector)
            .or_else(|| disabled_map.get(cls))
            .and_then(lower_css_props_to_layout_style)
        {
            style_cls.set_disabled_style(ls);
        }
        if let Some(ls) = checked_map
            .get(&selector)
            .or_else(|| checked_map.get(cls))
            .and_then(lower_css_props_to_layout_style)
        {
            style_cls.set_checked_style(ls);
        }
        if let Some(ls) = selected_map
            .get(&selector)
            .or_else(|| selected_map.get(cls))
            .and_then(lower_css_props_to_layout_style)
        {
            style_cls.set_selected_style(ls);
        }
        if let Some(ls) = focus_visible_map
            .get(&selector)
            .or_else(|| focus_visible_map.get(cls))
            .and_then(lower_css_props_to_layout_style)
        {
            style_cls.set_focus_visible_style(ls);
        }
        if let Some(ls) = invalid_map
            .get(&selector)
            .or_else(|| invalid_map.get(cls))
            .and_then(lower_css_props_to_layout_style)
        {
            style_cls.set_invalid_style(ls);
        }

        layer.classes_mut().push(style_cls);
    }

    let mut canonical_css = format_css_rules_to_string_ordered(&ordered_class_names, &class_map);
    for (state_name, ordered_classes, map) in [
        (":hover", &ordered_hover_classes, &hover_map),
        (":active", &ordered_active_classes, &active_map),
        (":focus", &ordered_focus_classes, &focus_map),
        (":disabled", &ordered_disabled_classes, &disabled_map),
        (":checked", &ordered_checked_classes, &checked_map),
        (":selected", &ordered_selected_classes, &selected_map),
        (":focus-visible", &ordered_focus_visible_classes, &focus_visible_map),
        (":invalid", &ordered_invalid_classes, &invalid_map),
    ] {
        for cls in ordered_classes {
            if let Some(props) = map.get(cls) {
                if props.is_empty() {
                    continue;
                }
                let selector = if cls.starts_with('.')
                    || cls.starts_with('#')
                    || cls.starts_with(':')
                    || cls.starts_with('*')
                    || cls.starts_with('[')
                {
                    format!("{}{}", cls, state_name)
                } else if map_allowed_tag_selector(cls).is_some() {
                    format!("{}{}", cls, state_name)
                } else {
                    format!(".{}{}", cls, state_name)
                };
                canonical_css.push_str(&format!("\n{} {{\n", selector));
                let mut prop_keys: Vec<&String> = props.keys().collect();
                prop_keys.sort();
                for k in prop_keys {
                    canonical_css.push_str(&format!("  {}: {};\n", k, props[k]));
                }
                canonical_css.push_str("}\n");
            }
        }
    }

    let raw_keyframes = extract_raw_keyframes_from_css(css_content);
    for kf in raw_keyframes {
        if !canonical_css.is_empty() && !canonical_css.ends_with('\n') {
            canonical_css.push('\n');
        }
        canonical_css.push_str(&kf);
        canonical_css.push('\n');
    }

    for block in media_blocks {
        let span = line_index.resolve_span(block.offset, block.length);
        let Some(query) = media_block_query(media, &block.query) else {
            let reason = "Nested comma-separated media query (@media)";
            sink.push(
                AetherDiagnostic::from_code(
                    DiagnosticCode::CssUnsupportedAtRule,
                    DiagnosticSeverity::Warning,
                    format!("Dropped '@media {}' nested in '@media {media}': comma lists cannot be nested", block.query),
                    file_path,
                )
                .with_span(span.clone())
                .with_explanation(reason)
                .with_suggested_fix("Write the combined query as one top-level @media block."),
            );
            dropped_rules.push(CssPassthroughRule {
                selector: format!("@media {}", block.query),
                reason: reason.to_string(),
                suggestion: None,
                declarations: Vec::new(),
                offset: block.offset,
                length: block.length,
            });
            continue;
        };
        if media.is_empty() && !query.is_empty() {
            report_media_query(&query, &span, profile, file_path, sink);
        }
        // The block's contents at their own offsets, everything else blanked.
        let bytes = css_content.as_bytes();
        let mut padded = String::with_capacity(bytes.len());
        for (k, &b) in bytes.iter().enumerate() {
            if !block.body.contains(&k) {
                padded.push(if b == b'\n' { '\n' } else { ' ' });
            }
            if k == block.body.start {
                padded.push_str(&css_content[block.body.clone()]);
            }
        }
        let (inner, inner_css, inner_drops) = parse_css_to_layer_in_media(
            layer_enum,
            layer_name,
            &padded,
            profile,
            file_path,
            sink,
            &query,
            known_tokens,
        );
        for cls in inner.classes() {
            let mut cls = cls.to_owned();
            if cls.media().is_empty() {
                cls.set_media(query.clone());
            }
            layer.classes_mut().push(cls);
        }
        if !inner_css.trim().is_empty() {
            if query.is_empty() {
                canonical_css.push_str(&inner_css);
            } else if let Some((rem_q, os_prefix)) =
                aether_style_kv::media::split_web_os_media_query(&query)
            {
                let body = match os_prefix {
                    Some(ref prefix) => prefix_css_selectors(inner_css.trim(), prefix),
                    None => inner_css.trim().to_string(),
                };
                match rem_q {
                    Some(web_q) => {
                        canonical_css.push_str(&format!("\n@media {web_q} {{\n{body}\n}}\n"));
                    }
                    None => {
                        canonical_css.push_str(&format!("\n{body}\n"));
                    }
                }
            }
        }
        dropped_rules.extend(inner_drops);
    }

    (layer, canonical_css, dropped_rules)
}

fn prefix_css_selectors(css: &str, prefix: &str) -> String {
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len() + prefix.len() * 2);
    let mut i = 0;
    while i < bytes.len() {
        let Some(open_rel) = css[i..].find('{') else {
            out.push_str(&css[i..]);
            break;
        };
        let open = i + open_rel;
        let sel_raw = css[i..open].trim();
        let mut depth = 0usize;
        let mut close = bytes.len();
        for (j, b) in bytes.iter().enumerate().skip(open) {
            match b {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = j + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        if sel_raw.is_empty() || sel_raw.starts_with('@') {
            out.push_str(&css[i..close]);
        } else {
            let prefixed_sel: Vec<String> = sel_raw
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| format!("{prefix} {s}"))
                .collect();
            out.push_str(&prefixed_sel.join(", "));
            out.push(' ');
            out.push_str(&css[open..close]);
        }
        i = close;
    }
    out
}

/// `css` without its top-level class rules (selectors starting with `.`, state rules
/// included): what stays in the web `app` layer once web SSR renders app classes as atomic
/// classes. Tag, `:root` and at-rule blocks (keyframes) are kept.
pub fn strip_class_rules(css: &str) -> String {
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len());
    let mut i = 0;
    while i < bytes.len() {
        let Some(open_rel) = css[i..].find('{') else {
            out.push_str(&css[i..]);
            break;
        };
        let open = i + open_rel;
        let mut depth = 0usize;
        let mut close = bytes.len();
        for (j, b) in bytes.iter().enumerate().skip(open) {
            match b {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = j + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        let prelude = css[i..open].trim();
        if prelude.starts_with("@media") {
            // Its class rules render as atomic `@media` rules too; anything else stays.
            let inner = strip_class_rules(&css[open + 1..close.saturating_sub(1).max(open + 1)]);
            if !inner.trim().is_empty() {
                out.push_str(&css[i..open + 1]);
                out.push_str(&inner);
                out.push('}');
            }
        } else if !prelude.starts_with('.') {
            out.push_str(&css[i..close]);
        }
        i = close;
    }
    out
}

/// Lowers a parsed CSS declaration block into a typed `LayoutStyle` for
/// `StyleClass.base_style` / `hover_style` / `active_style` / `focus_style`.
///
/// Uses the same `aether_style_kv` mapper as the JSX compiler's inline
/// `style={{}}` path, so `.card { padding: 8px }` and `<Box style={{padding: 8}}>`
/// produce the identical proto. A declaration with no typed field, or whose
/// value the typed field holds only approximately or not at all, is kept
/// verbatim in `css_passthrough` (`UntypedPolicy::Store`): web SSR resolves
/// classes into atomic CSS from these styles, so the passthrough is the web's
/// copy of the authored declaration. The style linker leaves it out of the
/// mobile `StyleTable`. `animation` is kept there too (mobile reads
/// `StyleClass.animation`). Findings are reported at parse time by
/// `report_declaration_findings`, not here. Returns `None` when nothing was
/// carried so empty messages are not serialised into the sheet.
pub fn lower_css_props_to_layout_style(props: &HashMap<String, String>) -> Option<LayoutStyle> {
    let mut ls = LayoutStyle::new();
    let mut any_typed = false;
    // Shorthands before their longhands (`padding` before `padding-left`, `place-items`
    // before `align-items`), so a longhand that survived parsing refines its shorthand.
    // Parsing already dropped every declaration a later one covers
    // (`insert_declaration`), so this order reproduces CSS source order for those pairs.
    // Two properties that only partly overlap (`border-color` / `border-top`) apply in
    // name order at the same depth.
    let mut keys: Vec<&String> = props.keys().collect();
    keys.sort_by_key(|k| (aether_styles::css_property_depth(k), k.as_str()));
    for k in keys {
        // Animation is carried by `StyleClass.animation` for mobile; web takes the
        // declaration as written.
        if k == "animation" || k.starts_with("animation-") {
            ls.css_passthrough_mut().insert(k.as_str(), props[k].as_str());
            continue;
        }
        if aether_style_kv::apply_layout_style_kv_owned(
            &mut ls,
            k,
            &props[k],
            aether_style_kv::UntypedPolicy::Store,
        )
        .wrote_typed_fields()
        {
            any_typed = true;
        }
    }
    if any_typed || !ls.css_passthrough().is_empty() {
        Some(ls)
    } else {
        None
    }
}
