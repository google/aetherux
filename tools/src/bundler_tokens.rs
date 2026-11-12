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

//! Design-token resolution per platform.

use super::*;

#[derive(Clone, Debug, Default)]
pub struct ResolvedPlatformTokens {
    pub hash: String,
    pub pb_bytes: Vec<u8>,
    pub proto: DesignTokens,
    pub css_content: String,
    pub kt_content: String,
}

#[derive(Clone, Debug, Default)]
pub struct MultiplatformTokensInfo {
    pub default_tokens: Option<ResolvedPlatformTokens>,
    pub android_tokens: Option<ResolvedPlatformTokens>,
    pub ios_tokens: Option<ResolvedPlatformTokens>,
    pub macos_tokens: Option<ResolvedPlatformTokens>,
    pub flutter_tokens: Option<ResolvedPlatformTokens>,
    pub windows_tokens: Option<ResolvedPlatformTokens>,
    pub web_tokens: Option<ResolvedPlatformTokens>,
    pub android_hash: String,
    pub ios_hash: String,
    pub macos_hash: String,
    pub flutter_hash: String,
    pub windows_hash: String,
    pub web_hash: String,
    pub default_hash: String,
    pub combined_web_css: String,
    pub has_platform_overrides: bool,
}

fn deep_merge_tokens(base: &mut serde_json::Value, overrides: &serde_json::Value) {
    match (base, overrides) {
        (serde_json::Value::Object(b_map), serde_json::Value::Object(o_map)) => {
            for (k, o_val) in o_map {
                if let Some(b_val) = b_map.get_mut(k) {
                    deep_merge_tokens(b_val, o_val);
                } else {
                    b_map.insert(k.clone(), o_val.clone());
                }
            }
        }
        (b, o) => {
            *b = o.clone();
        }
    }
}

fn kebab_to_pascal(s: &str) -> String {
    let mut out = String::new();
    for word in s.split('-') {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() {
        s.to_string()
    } else {
        out
    }
}

fn generate_kt_object(
    val: &serde_json::Value,
    name: &str,
    indent: usize,
    path: &mut Vec<String>,
) -> String {
    let ind = " ".repeat(indent);
    if let Some(obj) = val.as_object() {
        if obj.contains_key("$value") || obj.contains_key("value") {
            let key_str = path.join("-");
            let prop_name = if name == "xs"
                || name == "sm"
                || name == "md"
                || name == "lg"
                || name == "xl"
                || name == "pill"
            {
                name.to_string()
            } else {
                kebab_to_pascal(name)
            };
            return format!("{}const val {} = \"{}\"", ind, prop_name, key_str);
        } else {
            let mut lines = Vec::new();
            let obj_name = kebab_to_pascal(name);
            lines.push(format!("{}object {} {{", ind, obj_name));
            for (k, sub_val) in obj {
                if k.starts_with('$') {
                    continue;
                }
                path.push(k.clone());
                lines.push(generate_kt_object(sub_val, k, indent + 4, path));
                path.pop();
            }
            lines.push(format!("{}}}", ind));
            return lines.join("\n");
        }
    }
    String::new()
}

fn get_json_dot_path<'a>(val: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    let mut curr = val;
    for part in path.split('.') {
        curr = curr.get(part)?;
    }
    Some(curr)
}

fn set_json_dot_path(val: &mut serde_json::Value, path: &str, target_val: serde_json::Value) {
    let parts: Vec<&str> = path.split('.').collect();
    if parts.is_empty() {
        return;
    }
    let mut curr = val;
    for &part in &parts[..parts.len() - 1] {
        if !curr.is_object() {
            *curr = serde_json::json!({});
        }
        curr = curr.as_object_mut().unwrap().entry(part).or_insert_with(|| serde_json::json!({}));
    }
    if let Some(last) = parts.last() {
        if !curr.is_object() {
            *curr = serde_json::json!({});
        }
        curr.as_object_mut().unwrap().insert(last.to_string(), target_val);
    }
}

/// A token's `modes` entries and the `DesignToken` key suffix each bundles to. The core resolves
/// them per theme (`core/src/token_resolver.rs` `TokenTheme`).
const TOKEN_MODES: [(&str, &str); 3] =
    [("dark", ".dark"), ("highContrast", ".hc"), ("highContrastDark", ".hc.dark")];

/// The CSS custom-property lines of every token mode, by the theme block they go in.
#[derive(Default)]
struct ModeCssLines {
    pub(super) dark: Vec<String>,
    /// Light high contrast: `modes.highContrast`.
    pub(super) hc: Vec<String>,
    /// Dark high contrast, resolved with the core's fallback: `modes.highContrastDark`, else
    /// `modes.highContrast` for a token without `modes.dark`. A token with `modes.dark` and
    /// `modes.highContrast` only keeps its dark value, which the dark block already sets.
    pub(super) hc_dark: Vec<String>,
}

impl ModeCssLines {
    pub(super) fn is_empty(&self) -> bool {
        self.dark.is_empty() && self.hc.is_empty() && self.hc_dark.is_empty()
    }
}

/// A token value as CSS text: numbers are `px`.
fn token_css_value(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => format!("{}px", n),
        _ => v.to_string(),
    }
}

/// The token CSS blocks of the modes in `modes`, scoped by `scope` (`""` for the document, or
/// a platform selector like `.platform-ios`). High contrast is on while `<html>` carries
/// `data-contrast="more"` (color_scheme.js mirrors `prefers-contrast: more` before first paint).
fn mode_css_blocks(scope: &str, modes: ModeCssLines) -> Vec<String> {
    let mut out = Vec::new();
    let mut block = |selector: String, lines: Vec<String>| {
        if lines.is_empty() {
            return;
        }
        out.push(String::new());
        out.push(format!("{selector} {{"));
        out.extend(lines);
        out.push("}".to_string());
    };
    block(format!("{scope}.theme-dark, {scope}[data-theme=\"dark\"]"), modes.dark);
    block(
        format!("{scope}[data-contrast=\"more\"]:not([data-theme=\"dark\"]):not(.theme-dark)"),
        modes.hc,
    );
    block(
        format!(
            "{scope}[data-contrast=\"more\"][data-theme=\"dark\"], {scope}[data-contrast=\"more\"].theme-dark"
        ),
        modes.hc_dark,
    );
    out
}

fn traverse_tokens(
    val: &serde_json::Value,
    path: &mut Vec<String>,
    tokens: &mut Vec<DesignToken>,
    light_css_lines: &mut Vec<String>,
    mode_css_lines: &mut ModeCssLines,
    slot_indirections: Option<&std::collections::HashMap<String, String>>,
) {
    if let Some(obj) = val.as_object() {
        if obj.contains_key("$value") || obj.contains_key("value") {
            let v = obj.get("$value").or(obj.get("value")).unwrap();
            let t =
                obj.get("$type").or(obj.get("type")).and_then(|t| t.as_str()).unwrap_or("string");
            let key_str = path.join("-");
            let css_var = format!("--{}", key_str);

            if let Some(source_var) = slot_indirections.and_then(|m| m.get(&css_var)) {
                light_css_lines.push(format!("  {}: var({});", css_var, source_var));
            } else {
                let val_str = match v {
                    serde_json::Value::String(s) => s.clone(),
                    serde_json::Value::Number(n) => format!("{}px", n),
                    _ => v.to_string(),
                };
                light_css_lines.push(format!("  {}: {};", css_var, val_str));

                if let Some(modes) = obj.get("modes").and_then(|m| m.as_object()) {
                    let mode = |name: &str| modes.get(name).map(token_css_value);
                    let dark = mode("dark");
                    let hc = mode("highContrast");
                    let hc_dark = mode("highContrastDark").or_else(|| {
                        if dark.is_none() {
                            hc.clone()
                        } else {
                            None
                        }
                    });
                    for (lines, value) in [
                        (&mut mode_css_lines.dark, dark),
                        (&mut mode_css_lines.hc, hc),
                        (&mut mode_css_lines.hc_dark, hc_dark),
                    ] {
                        if let Some(value) = value {
                            lines.push(format!("  {}: {};", css_var, value));
                        }
                    }
                }
            }

            let mut dt = DesignToken::new();
            dt.set_key(key_str.clone());
            dt.set_type(t.to_string());
            match v {
                serde_json::Value::String(s) => {
                    dt.set_string_val(s.clone());
                    if t == "dimension" {
                        if let Some(num_str) = s.strip_suffix("rem") {
                            if let Ok(f) = num_str.trim().parse::<f32>() {
                                dt.set_float_val(f * 16.0);
                            }
                        } else if let Some(num_str) = s.strip_suffix("px") {
                            if let Ok(f) = num_str.trim().parse::<f32>() {
                                dt.set_float_val(f);
                            }
                        }
                    }
                }
                serde_json::Value::Number(n) => {
                    if let Some(f) = n.as_f64() {
                        dt.set_float_val(f as f32);
                    }
                }
                _ => dt.set_string_val(v.to_string()),
            }
            tokens.push(dt);

            if let Some(modes) = obj.get("modes").and_then(|m| m.as_object()) {
                for (mode, suffix) in TOKEN_MODES {
                    let Some(mode_v) = modes.get(mode) else {
                        continue;
                    };
                    let mut mode_dt = DesignToken::new();
                    mode_dt.set_key(format!("{}{}", key_str, suffix));
                    mode_dt.set_type(t.to_string());
                    match mode_v {
                        serde_json::Value::String(s) => mode_dt.set_string_val(s.clone()),
                        serde_json::Value::Number(n) => {
                            if let Some(f) = n.as_f64() {
                                mode_dt.set_float_val(f as f32);
                            }
                        }
                        _ => mode_dt.set_string_val(mode_v.to_string()),
                    }
                    tokens.push(mode_dt);
                }
            }
        } else {
            for (k, sub_val) in obj {
                if k.starts_with('$') {
                    continue;
                }
                path.push(k.clone());
                traverse_tokens(
                    sub_val,
                    path,
                    tokens,
                    light_css_lines,
                    mode_css_lines,
                    slot_indirections,
                );
                path.pop();
            }
        }
    }
}

pub(super) fn extract_platform_token_css_blocks(
    platform_name: Option<&str>,
    os_names: &[&str],
    val: &serde_json::Value,
    slot_indirections: Option<&std::collections::HashMap<String, String>>,
) -> String {
    let mut light_lines = Vec::new();
    let mut mode_lines = ModeCssLines::default();
    let mut tokens = Vec::new();
    let mut path_stack = Vec::new();
    traverse_tokens(
        val,
        &mut path_stack,
        &mut tokens,
        &mut light_lines,
        &mut mode_lines,
        slot_indirections,
    );

    if light_lines.is_empty() && mode_lines.is_empty() {
        return String::new();
    }

    let mut light_sels = Vec::new();
    let mut dark_sels = Vec::new();
    if let Some(p) = platform_name {
        light_sels.push(format!(".platform-{}", p));
        light_sels.push(format!("[data-platform=\"{}\"]", p));
        dark_sels.push(format!(".platform-{}.theme-dark", p));
        dark_sels.push(format!(".platform-{}[data-theme=\"dark\"]", p));
        dark_sels.push(format!("[data-platform=\"{}\"][data-theme=\"dark\"]", p));
    }
    for os in os_names {
        light_sels.push(format!(":root:not([data-platform])[data-os=\"{}\"]", os));
        dark_sels.push(format!(":root:not([data-platform])[data-os=\"{}\"].theme-dark", os));
        dark_sels
            .push(format!(":root:not([data-platform])[data-os=\"{}\"][data-theme=\"dark\"]", os));
    }
    if light_sels.is_empty() {
        return String::new();
    }

    let mut out = Vec::new();
    out.push(format!("{} {{", light_sels.join(", ")));
    out.extend(light_lines);
    out.push("}".to_string());

    if !mode_lines.dark.is_empty() {
        out.push("".to_string());
        out.push(format!("{} {{", dark_sels.join(", ")));
        out.extend(std::mem::take(&mut mode_lines.dark));
        out.push("}".to_string());
    }
    if let Some(p) = platform_name {
        out.extend(mode_css_blocks(&format!(".platform-{}", p), mode_lines));
    } else if let Some(first_os) = os_names.first() {
        out.extend(mode_css_blocks(
            &format!(":root:not([data-platform])[data-os=\"{}\"]", first_os),
            mode_lines,
        ));
    }

    out.join("\n")
}

/// A face of the app's stylesheets (`@font-face`): its `DesignTokens.font_faces` entry and the
/// font file it ships.
#[derive(Clone, Debug)]
pub(super) struct BundledFontFace {
    pub(super) proto: FontFace,
    pub(super) file: PathBuf,
}

/// Where the build ships the app's font files for native clients, under the bundles directory:
/// apps package it as the Android asset directory and the iOS resource folder of that name, where
/// the SDKs look a face's `src` up.
pub(super) const NATIVE_FONTS_DIR: &str = "aether_fonts";

/// The `@font-face` rules of the app's global stylesheets (`app_styles.global_styles`, relative
/// to `src_root`), each with the font file its first TrueType / OpenType `src` names, resolved
/// against the stylesheet's directory (`/`-rooted URLs against `src_root`). A face's `src` is that
/// file's path under `src_root`, which the web serves at `/<src>` (raw assets) and the native
/// clients find under [`NATIVE_FONTS_DIR`]. Rules without such a source (only WOFF / WOFF2, a
/// remote URL, a missing file) are skipped with a warning: native clients cannot load them.
pub(super) fn collect_app_font_faces(
    src_root: &Path,
    stylesheets: &[PathBuf],
) -> Vec<BundledFontFace> {
    let mut out: Vec<BundledFontFace> = Vec::new();
    for rel in stylesheets {
        let css_path = if rel.is_absolute() {
            rel.clone()
        } else {
            src_root.join(rel.to_string_lossy().trim_start_matches('/'))
        };
        let Ok(css) = fs::read_to_string(&css_path) else { continue };
        let css_dir = css_path.parent().unwrap_or(src_root).to_path_buf();
        for face in font_faces_from_css(&css, &css_dir, src_root, &css_path.display().to_string()) {
            let duplicate = out.iter().any(|o| {
                o.proto.family().to_string() == face.proto.family().to_string()
                    && o.proto.weight() == face.proto.weight()
                    && o.proto.italic() == face.proto.italic()
            });
            if !duplicate {
                out.push(face);
            }
        }
    }
    out
}

/// The faces of the `@font-face` rules in `css` (see [`collect_app_font_faces`]); `label` names
/// the stylesheet in warnings.
pub(super) fn font_faces_from_css(
    css: &str,
    css_dir: &Path,
    src_root: &Path,
    label: &str,
) -> Vec<BundledFontFace> {
    let mut out = Vec::new();
    for rule in aether_web_ssr::css::extract_font_faces(css) {
        let Some(url) = rule.native_src.clone() else {
            eprintln!(
                "⚠️  [Fonts] '{}' in {label} has no TrueType / OpenType source (only {}): native clients will draw that family with the platform font. Add a .ttf / .otf src.",
                rule.family,
                rule.srcs.join(", ")
            );
            continue;
        };
        let lower = url.to_ascii_lowercase();
        if lower.starts_with("http:") || lower.starts_with("https:") || lower.starts_with("data:") {
            eprintln!(
                "⚠️  [Fonts] '{}' in {label} loads from '{url}': native clients only use font files the app bundles.",
                rule.family
            );
            continue;
        }
        let path_part = url.split(['?', '#']).next().unwrap_or("");
        let file = if let Some(rooted) = path_part.strip_prefix('/') {
            src_root.join(rooted)
        } else {
            css_dir.join(path_part)
        };
        let exists_in_bindir = || {
            ["AETHER_FONTS_GENDIR", "AETHER_FONTS_BINDIR"].into_iter().any(|var| {
                std::env::var(var).ok().is_some_and(|b| {
                    Path::new(&b).join(path_part.trim_start_matches('/')).is_file()
                })
            })
        };
        if !file.is_file() && !exists_in_bindir() {
            eprintln!(
                "⚠️  [Fonts] '{}' in {label}: font file '{}' not found.",
                rule.family,
                file.display()
            );
            continue;
        }
        // The path under `src_root` as written (lexically, `..` resolved), not through symlinks:
        // a build sandbox links every file to content-addressed storage.
        let normalize = |p: &Path| {
            let mut out = PathBuf::new();
            for c in p.components() {
                match c {
                    std::path::Component::ParentDir => {
                        out.pop();
                    }
                    std::path::Component::CurDir => {}
                    other => out.push(other),
                }
            }
            out
        };
        let lexical = normalize(&file);
        let root = normalize(src_root);
        let src = lexical
            .strip_prefix(&root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| {
                file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            });
        let mut proto = FontFace::new();
        proto.set_family(rule.family.clone());
        proto.set_weight(rule.weight);
        proto.set_max_weight(rule.max_weight);
        proto.set_italic(rule.italic);
        proto.set_src(src);
        out.push(BundledFontFace { proto, file });
    }
    out
}

/// Copies each face's file to `<bundles_dir>/`[`NATIVE_FONTS_DIR`]`/<src>`, where native apps
/// package it.
pub(super) fn write_native_font_files(bundles_dir: &Path, faces: &[BundledFontFace]) {
    for face in faces {
        let dest = bundles_dir.join(NATIVE_FONTS_DIR).join(face.proto.src().to_string());
        if let Some(parent) = dest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(e) = fs::copy(&face.file, &dest) {
            eprintln!(
                "⚠️  [Fonts] could not copy '{}' to '{}': {e}",
                face.file.display(),
                dest.display()
            );
        }
    }
}

pub(super) fn build_single_platform_tokens(
    val: &serde_json::Value,
    slot_indirections: Option<&std::collections::HashMap<String, String>>,
    font_faces: &[FontFace],
) -> Result<ResolvedPlatformTokens, Box<dyn std::error::Error>> {
    let mut light_css_lines = Vec::new();
    let mut mode_css_lines = ModeCssLines::default();
    let mut bundle = DesignTokens::new();
    let mut tokens = Vec::new();

    let mut path_stack = Vec::new();
    traverse_tokens(
        val,
        &mut path_stack,
        &mut tokens,
        &mut light_css_lines,
        &mut mode_css_lines,
        slot_indirections,
    );

    let mut css_lines = Vec::new();
    css_lines.push("/* Auto-generated by Aether CLI — DO NOT EDIT DIRECTLY */".to_string());
    css_lines.push(":root, .theme-light, [data-theme=\"light\"] {".to_string());
    css_lines.extend(light_css_lines);
    css_lines.push("}".to_string());
    css_lines.push("".to_string());
    css_lines.push(".theme-dark, [data-theme=\"dark\"] {".to_string());
    css_lines.extend(std::mem::take(&mut mode_css_lines.dark));
    css_lines.push("}".to_string());
    css_lines.extend(mode_css_blocks("", mode_css_lines));
    let css_content = css_lines.join("\n");

    let mut kt_lines = Vec::new();
    kt_lines.push("// Auto-generated by Aether CLI — DO NOT EDIT DIRECTLY".to_string());
    kt_lines.push("package com.google.aetherux.tokens".to_string());
    kt_lines.push("".to_string());
    let mut kt_path = Vec::new();
    kt_lines.push(generate_kt_object(val, "Theme", 0, &mut kt_path));
    let kt_content = kt_lines.join("\n");

    for t in tokens {
        bundle.tokens_mut().push(t);
    }
    // The faces are part of the bundle's identity: a client holding the same tokens with other
    // fonts must receive the new bundle.
    let mut hash_input = css_content.clone();
    for f in font_faces {
        bundle.font_faces_mut().push(f.clone());
        hash_input.push_str(&format!(
            "\n@font-face {}|{}|{}|{}|{}",
            f.family(),
            f.weight(),
            f.max_weight(),
            f.italic(),
            f.src()
        ));
    }
    let hash =
        format!("{:08x}", (fnv1a_hash_bytes(hash_input.as_bytes()) & 0x0000_0000_FFFF_FFFF) as u32);
    // The bundle names itself: native clients identify (and static hosts
    // address, `tokens.<platform>.<token_hash>.pb`) tokens by this hash.
    bundle.set_token_hash(hash.clone());
    #[cfg(feature = "bazel")]
    let pb_bytes = protobuf::Serialize::serialize(&bundle)?.to_vec();
    #[cfg(not(feature = "bazel"))]
    let pb_bytes = serde_json::to_vec(&bundle).map_err(|e| e.to_string())?;

    Ok(ResolvedPlatformTokens { hash, pb_bytes, proto: bundle, css_content, kt_content })
}

pub(super) fn process_design_tokens(
    src_path: &Path,
    dist_path: &Path,
    tokens_config_rel: Option<&Path>,
    include_framework_tokens: bool,
    emit_flutter: bool,
    emit_windows: bool,
    font_faces: &[FontFace],
) -> Result<Option<MultiplatformTokensInfo>, Box<dyn std::error::Error>> {
    let default_token_fallback = |src_path: &Path| {
        let cand1 = src_path.join("styles/tokens.json");
        let cand2 = src_path.join("styles/tutorial_tokens.json");
        if cand1.exists() {
            cand1
        } else if cand2.exists() {
            cand2
        } else {
            cand1
        }
    };
    let base_token_path = if let Some(tc) = tokens_config_rel {
        let direct = src_path.join(tc);
        if direct.exists() {
            direct
        } else if let Some(parent) = src_path.parent() {
            let parent_cand = parent.join(tc);
            if parent_cand.exists() {
                parent_cand
            } else {
                default_token_fallback(src_path)
            }
        } else {
            default_token_fallback(src_path)
        }
    } else {
        default_token_fallback(src_path)
    };

    // 1. Foundation system tokens (`core/styles/tokens.json`) when enabled in `framework_styles`.
    let mut base_val = serde_json::json!({});
    let mut resolved_system_dir: Option<std::path::PathBuf> = None;
    if include_framework_tokens {
        let system_candidates = [
            src_path.join("../../../core/styles/tokens.json"),
            src_path.join("../../core/styles/tokens.json"),
            src_path.join("../core/styles/tokens.json"),
            src_path.join("core/styles/tokens.json"),
            std::path::PathBuf::from("core/styles/tokens.json"),
        ];
        for sys_cand in &system_candidates {
            if sys_cand.exists() {
                if let Ok(sys_content) = fs::read_to_string(sys_cand) {
                    if let Ok(sys_json) = serde_json::from_str::<serde_json::Value>(&sys_content) {
                        base_val = sys_json;
                        resolved_system_dir = sys_cand.parent().map(|p| p.to_path_buf());
                        break;
                    }
                }
            }
        }
        if base_val.as_object().map(|o| o.is_empty()).unwrap_or(true) {
            if let Ok(sys_json) =
                serde_json::from_str::<serde_json::Value>(aether_web_ssr::get_aether_tokens_json())
            {
                base_val = sys_json;
            }
        }
    }

    if base_token_path.exists() {
        let base_content = fs::read_to_string(&base_token_path)?;
        let app_val: serde_json::Value = serde_json::from_str(&base_content)?;
        if base_val.is_object() && !base_val.as_object().unwrap().is_empty() {
            deep_merge_tokens(&mut base_val, &app_val);
        } else {
            base_val = app_val;
        }
    } else if base_val.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        return Ok(None);
    }

    let base_stem = base_token_path.file_stem().and_then(|s| s.to_str()).unwrap_or("tokens");
    let parent_dir = base_token_path.parent().unwrap_or(src_path);

    // Apply companion .map.json slot mappings (e.g. brand.primary -> color.primary)
    let mut slot_indirections: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let map_path = parent_dir.join(format!("{}.map.json", base_stem));
    if map_path.exists() {
        if let Ok(map_content) = fs::read_to_string(&map_path) {
            if let Ok(map_json) = serde_json::from_str::<serde_json::Value>(&map_content) {
                if let Some(mappings_obj) = map_json.get("mappings").and_then(|m| m.as_object()) {
                    for (from_key, to_val) in mappings_obj {
                        if let Some(to_key) = to_val.as_str() {
                            if let Some(src_token) = get_json_dot_path(&base_val, from_key) {
                                let cloned = src_token.clone();
                                set_json_dot_path(&mut base_val, to_key, cloned);

                                let src_css_var = format!("--{}", from_key.replace('.', "-"));
                                let target_css_var = format!("--{}", to_key.replace('.', "-"));
                                slot_indirections.insert(target_css_var, src_css_var);
                            }
                        }
                    }
                }
            }
        }
    }

    let load_variant_override = |variant: &str| -> Option<serde_json::Value> {
        let mut combined_override: Option<serde_json::Value> = None;
        if let Some(ref sys_dir) = resolved_system_dir {
            let sys_variant_path = sys_dir.join(format!("tokens.{}.json", variant));
            if sys_variant_path.exists() {
                if let Ok(content) = fs::read_to_string(&sys_variant_path) {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                        combined_override = Some(val);
                    }
                }
            }
        }
        let app_variant_path = parent_dir.join(format!("{}.{}.json", base_stem, variant));
        if app_variant_path.exists() {
            if let Ok(content) = fs::read_to_string(&app_variant_path) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                    match combined_override {
                        Some(ref mut base_ov) => deep_merge_tokens(base_ov, &val),
                        None => combined_override = Some(val),
                    }
                }
            }
        }
        combined_override
    };

    let default_tokens =
        build_single_platform_tokens(&base_val, Some(&slot_indirections), font_faces)?;
    let default_hash = default_tokens.hash.clone();

    let android_override_val = load_variant_override("android");
    let ios_override_val = load_variant_override("ios");
    let web_override_val = load_variant_override("web");
    let macos_override_val = load_variant_override("macos");
    let windows_override_val = load_variant_override("windows");
    let chromeos_override_val = load_variant_override("chromeos");
    let linux_override_val = load_variant_override("linux");

    let mut android_tokens = None;
    let mut android_hash = default_hash.clone();
    if let Some(ref override_val) = android_override_val {
        let mut merged = base_val.clone();
        deep_merge_tokens(&mut merged, override_val);
        if let Ok(resolved) =
            build_single_platform_tokens(&merged, Some(&slot_indirections), font_faces)
        {
            android_hash = resolved.hash.clone();
            android_tokens = Some(resolved);
        }
    }

    let mut ios_tokens = None;
    let mut ios_hash = default_hash.clone();
    if let Some(ref override_val) = ios_override_val {
        let mut merged = base_val.clone();
        deep_merge_tokens(&mut merged, override_val);
        if let Ok(resolved) =
            build_single_platform_tokens(&merged, Some(&slot_indirections), font_faces)
        {
            ios_hash = resolved.hash.clone();
            ios_tokens = Some(resolved);
        }
    }

    // Family fallback: macOS inherits `.ios.json` token overrides unless an explicit
    // `.macos.json` overrides them, matching the CSS fallback below.
    let mut macos_tokens = ios_tokens.clone();
    let mut macos_hash = ios_hash.clone();
    if let Some(ref override_val) = macos_override_val {
        let mut merged = base_val.clone();
        if let Some(ref ios_ov) = ios_override_val {
            deep_merge_tokens(&mut merged, ios_ov);
        }
        deep_merge_tokens(&mut merged, override_val);
        if let Ok(resolved) =
            build_single_platform_tokens(&merged, Some(&slot_indirections), font_faces)
        {
            macos_hash = resolved.hash.clone();
            macos_tokens = Some(resolved);
        }
    }

    let mut flutter_tokens = None;
    let mut flutter_hash = default_hash.clone();
    if emit_flutter {
        if let Some(override_val) = load_variant_override("flutter") {
            let mut merged = base_val.clone();
            deep_merge_tokens(&mut merged, &override_val);
            if let Ok(resolved) =
                build_single_platform_tokens(&merged, Some(&slot_indirections), font_faces)
            {
                flutter_hash = resolved.hash.clone();
                flutter_tokens = Some(resolved);
            }
        }
    }

    let mut windows_tokens = None;
    let mut windows_hash = default_hash.clone();
    if emit_windows {
        if let Some(ref override_val) = windows_override_val {
            let mut merged = base_val.clone();
            deep_merge_tokens(&mut merged, override_val);
            if let Ok(resolved) =
                build_single_platform_tokens(&merged, Some(&slot_indirections), font_faces)
            {
                windows_hash = resolved.hash.clone();
                windows_tokens = Some(resolved);
            }
        }
    }

    let mut web_tokens = None;
    let mut web_hash = default_hash.clone();
    if let Some(ref override_val) = web_override_val {
        let mut merged = base_val.clone();
        deep_merge_tokens(&mut merged, override_val);
        if let Ok(resolved) =
            build_single_platform_tokens(&merged, Some(&slot_indirections), font_faces)
        {
            web_hash = resolved.hash.clone();
            web_tokens = Some(resolved);
        }
    }

    let has_platform_overrides = android_tokens.is_some()
        || ios_tokens.is_some()
        || web_tokens.is_some()
        || macos_override_val.is_some()
        || windows_override_val.is_some()
        || chromeos_override_val.is_some()
        || linux_override_val.is_some();

    // Construct combined web CSS with [data-platform] and :root:not([data-platform])[data-os]
    // blocks. Family fallback: `macos` falls back to `ios` overrides when no explicit
    // `.macos.json` exists, and `chromeos` falls back to `android` overrides when no explicit
    // `.chromeos.json` exists.
    let mut combined_web_css = web_tokens
        .as_ref()
        .map(|wt| wt.css_content.clone())
        .unwrap_or_else(|| default_tokens.css_content.clone());

    if let Some(ref override_val) = android_override_val {
        let os_targets: &[&str] =
            if chromeos_override_val.is_none() { &["android", "chromeos"] } else { &["android"] };
        let android_css = extract_platform_token_css_blocks(
            Some("android"),
            os_targets,
            override_val,
            Some(&slot_indirections),
        );
        if !android_css.is_empty() {
            combined_web_css.push_str("\n\n");
            combined_web_css.push_str(&android_css);
        }
    }
    if let Some(ref override_val) = ios_override_val {
        let os_targets: &[&str] =
            if macos_override_val.is_none() { &["ios", "macos"] } else { &["ios"] };
        let ios_css = extract_platform_token_css_blocks(
            Some("ios"),
            os_targets,
            override_val,
            Some(&slot_indirections),
        );
        if !ios_css.is_empty() {
            combined_web_css.push_str("\n\n");
            combined_web_css.push_str(&ios_css);
        }
    }
    for (os_name, os_override) in [
        ("macos", &macos_override_val),
        ("windows", &windows_override_val),
        ("chromeos", &chromeos_override_val),
        ("linux", &linux_override_val),
    ] {
        if let Some(ref override_val) = os_override {
            let os_css = extract_platform_token_css_blocks(
                None,
                &[os_name],
                override_val,
                Some(&slot_indirections),
            );
            if !os_css.is_empty() {
                combined_web_css.push_str("\n\n");
                combined_web_css.push_str(&os_css);
            }
        }
    }
    if has_platform_overrides {
        web_hash = format!(
            "{:08x}",
            (fnv1a_hash_bytes(combined_web_css.as_bytes()) & 0x0000_0000_FFFF_FFFF) as u32
        );
    }

    // Write output files
    let user_styles_dist = dist_path.join("styles");
    fs::create_dir_all(&user_styles_dist)?;
    let internal_styles_dist = dist_path.join("_aether/styles");
    fs::create_dir_all(&internal_styles_dist)?;

    // Write default / base
    let _ = fs::write(user_styles_dist.join(format!("{}.css", base_stem)), &combined_web_css);
    let _ =
        fs::write(user_styles_dist.join(format!("{}.kt", base_stem)), &default_tokens.kt_content);
    let _ = fs::write(user_styles_dist.join(format!("{}.pb", base_stem)), &default_tokens.pb_bytes);

    if let Some(ref at) = android_tokens {
        let _ = fs::write(user_styles_dist.join(format!("{}.android.pb", base_stem)), &at.pb_bytes);
        let _ =
            fs::write(user_styles_dist.join(format!("{}.android.kt", base_stem)), &at.kt_content);
        let _ = fs::write(
            internal_styles_dist.join(format!("tokens.android.{}.kt", at.hash)),
            &at.kt_content,
        );
        let _ = fs::write(internal_styles_dist.join("tokens.android.latest.kt"), &at.kt_content);
    }

    if let Some(ref it) = ios_tokens {
        let _ = fs::write(user_styles_dist.join(format!("{}.ios.pb", base_stem)), &it.pb_bytes);
    }

    if let Some(ref mt) = macos_tokens {
        let _ = fs::write(user_styles_dist.join(format!("{}.macos.pb", base_stem)), &mt.pb_bytes);
    }

    if emit_flutter {
        if let Some(ref ft) = flutter_tokens {
            let _ =
                fs::write(user_styles_dist.join(format!("{}.flutter.pb", base_stem)), &ft.pb_bytes);
        }
    }

    if emit_windows {
        if let Some(ref wt) = windows_tokens {
            let _ =
                fs::write(user_styles_dist.join(format!("{}.windows.pb", base_stem)), &wt.pb_bytes);
        }
    }

    // Native clients always receive their platform's tokens: without an
    // override file that is the default set. `tokens.<platform>.latest.pb` is
    // what the server sends (`LayoutResponse.tokens`) and what the install-time
    // seed carries; `tokens.<platform>.<token_hash>.pb` is what a client served
    // a static layout fetches by the hash in `platform_tokens_hashes`.
    let mut native_token_targets: Vec<(&str, &Option<ResolvedPlatformTokens>)> =
        vec![("android", &android_tokens), ("ios", &ios_tokens), ("macos", &macos_tokens)];
    if emit_flutter {
        native_token_targets.push(("flutter", &flutter_tokens));
    }
    if emit_windows {
        native_token_targets.push(("windows", &windows_tokens));
    }
    for (platform, resolved) in native_token_targets {
        use aether_common::native_assets::{tokens_file_name, LATEST};
        let effective = resolved.as_ref().unwrap_or(&default_tokens);
        let _ = fs::write(
            internal_styles_dist.join(tokens_file_name(platform, &effective.hash)),
            &effective.pb_bytes,
        );
        let _ = fs::write(
            internal_styles_dist.join(tokens_file_name(platform, LATEST)),
            &effective.pb_bytes,
        );
    }

    if let Some(ref wt) = web_tokens {
        let _ = fs::write(user_styles_dist.join(format!("{}.web.css", base_stem)), &wt.css_content);
        let _ = fs::write(user_styles_dist.join(format!("{}.web.pb", base_stem)), &wt.pb_bytes);
        let _ = fs::write(
            internal_styles_dist.join(format!("tokens.web.{}.pb", wt.hash)),
            &wt.pb_bytes,
        );
        let _ = fs::write(internal_styles_dist.join("tokens.web.latest.pb"), &wt.pb_bytes);
    }

    if map_path.exists() {
        if let Ok(map_content) = fs::read_to_string(&map_path) {
            let _ =
                fs::write(user_styles_dist.join(format!("{}.map.json", base_stem)), &map_content);
        }
    }

    // TypeScript definitions
    let mut dts_lines = Vec::new();
    dts_lines.push("// Auto-generated by Aether CLI — DO NOT EDIT DIRECTLY".to_string());
    dts_lines.push("declare module 'aetherux' {".to_string());
    dts_lines.push("  export interface AetherTheme {".to_string());
    dts_lines.push("    [key: string]: any;".to_string());
    dts_lines.push("  }".to_string());
    dts_lines.push("  export const Theme: AetherTheme;".to_string());
    dts_lines.push("}".to_string());
    dts_lines.push("declare const Theme: import('aetherux').AetherTheme;".to_string());
    let _ = fs::write(user_styles_dist.join(format!("{}.d.ts", base_stem)), dts_lines.join("\n"));

    let theme_css_path = parent_dir.join("global.css");
    if theme_css_path.exists() {
        if let Ok(theme_css_text) = fs::read_to_string(&theme_css_path) {
            let transcoded_theme =
                aether_web_ssr::css::parse_and_transcode_css(&theme_css_text, "theme");
            let theme_kt_out = user_styles_dist.join("global.kt");
            let _ = fs::write(&theme_kt_out, &transcoded_theme.kotlin_dsl_code);
        }
    }

    println!(
        "✨ [Bundler] Generated Design Tokens (default: {}{})",
        default_hash,
        if has_platform_overrides {
            format!(", android: {}, ios: {}, web: {}", android_hash, ios_hash, web_hash)
        } else {
            "".to_string()
        }
    );

    Ok(Some(MultiplatformTokensInfo {
        default_tokens: Some(default_tokens),
        android_tokens,
        ios_tokens,
        macos_tokens,
        flutter_tokens,
        windows_tokens,
        web_tokens,
        android_hash,
        ios_hash,
        macos_hash,
        flutter_hash,
        windows_hash,
        web_hash,
        default_hash,
        combined_web_css,
        has_platform_overrides,
    }))
}
