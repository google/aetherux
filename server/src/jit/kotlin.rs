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

use protobuf::prelude::*;

/// Populates `UIScreen.messages` on a Kotlin-compiled protobuf screen (`pb_bytes`)
/// from the comma-separated `X-I18n-Keys` response header reported by the Kotlin
/// daemon (and any placeholder keys already present in `screen.messages()`), using
/// the server's default-locale [`aether_i18n_catalog::CatalogBundle`] (M5.6a).
pub fn populate_kotlin_screen_messages(
    pb_bytes: &mut Vec<u8>,
    referenced_keys_header: Option<&str>,
    catalog: &aether_i18n_catalog::CatalogBundle,
) -> bool {
    if pb_bytes.is_empty() {
        return false;
    }
    let mut header_keys: Vec<String> = referenced_keys_header
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(aether_i18n_catalog::normalize_catalog_key)
        .filter(|s| !s.is_empty())
        .collect();

    let Ok(mut screen) = aether_web_ssr::parse_upb_screen_from_bytes(pb_bytes) else {
        return false;
    };
    if !catalog.locales.is_empty() {
        fn collect_validation_keys(
            node: &layout_rust_proto::UINodeView<'_>,
            out: &mut Vec<String>,
        ) {
            let mut saw_minlength = false;
            for rule in node.validation_rules().iter() {
                let rtype = rule.rule_type().to_str().unwrap_or("").trim().to_ascii_lowercase();
                if rtype == "minlength" {
                    saw_minlength = true;
                }
                if !rule.error_message().to_str().unwrap_or("").is_empty() {
                    continue;
                }
                let fw_key = match rtype.as_str() {
                    "required" => Some("aether.validation.required"),
                    "pattern" | "regex" => Some("aether.validation.pattern"),
                    "minlength" => Some("aether.validation.minlength"),
                    "maxlength" => Some("aether.validation.maxlength"),
                    "min" => Some("aether.validation.min"),
                    "max" => Some("aether.validation.max"),
                    "cel" | "custom" => Some("aether.validation.cel"),
                    _ => None,
                };
                if let Some(k) = fw_key {
                    out.push(k.to_string());
                }
            }
            if node.min_length() > 0 && !saw_minlength {
                out.push("aether.validation.minlength".to_string());
            }
            for child in node.children().iter() {
                collect_validation_keys(&child, out);
            }
        }
        collect_validation_keys(&screen.root(), &mut header_keys);
    }

    let mut messages_map = aether_literal_json::screen_messages_to_map(&screen.as_view());
    if header_keys.is_empty() && messages_map.is_empty() {
        return false;
    }

    let existing_keys: Vec<String> = messages_map.keys().cloned().collect();
    for existing_key in existing_keys {
        let ordinal = existing_key.ends_with("$ordinal");
        let lookup_key = existing_key.strip_suffix("$ordinal").unwrap_or(&existing_key);
        if let Some(msg) = catalog
            .resolve_message(&catalog.default_locale, lookup_key, ordinal)
            .or_else(|| aether_i18n_catalog::builtin_aether_message(lookup_key))
        {
            messages_map.insert(existing_key, msg);
        }
    }

    for key in header_keys {
        if let Some(prefix) = key.strip_suffix('*') {
            for matched_key in catalog.keys_with_prefix(prefix) {
                if let Some(msg) =
                    catalog.resolve_message(&catalog.default_locale, &matched_key, false)
                {
                    messages_map.insert(matched_key, msg);
                }
            }
            continue;
        }
        let ordinal = key.ends_with("$ordinal");
        let lookup_key = key.strip_suffix("$ordinal").unwrap_or(&key);
        if let Some(msg) = catalog
            .resolve_message(&catalog.default_locale, lookup_key, ordinal)
            .or_else(|| aether_i18n_catalog::builtin_aether_message(lookup_key))
        {
            messages_map.insert(key, msg);
        } else {
            messages_map
                .entry(key.clone())
                .or_insert_with(|| aether_common::I18nMessage::literal(lookup_key));
        }
    }

    if messages_map.is_empty() {
        return false;
    }
    aether_literal_json::set_screen_messages(&mut screen, &messages_map);
    if let Ok(serialized) = screen.serialize() {
        *pb_bytes = serialized.to_vec();
        true
    } else {
        false
    }
}

/// Compiles a Kotlin Compose (`.kt` / `.kts`) layout in-process using
/// `aether_compose_compiler` (`compilers/compose`), populating any referenced
/// i18n catalog messages on the resulting `UIScreen`.
pub fn compile_kotlin_in_process(
    code: &str,
    layout_path: &std::path::Path,
    resolve_dir: Option<&std::path::Path>,
    profile: aether_web_ssr::CompilerProfile,
    scripting: bool,
) -> Result<(Vec<u8>, u64), String> {
    use aether_compose_compiler::diag::{ComposeCompilerProfile, ComposeDiagnosticSink};
    use aether_compose_compiler::{compile_compose_str, ComposeCompileOptions};

    let t_start = std::time::Instant::now();
    let compose_profile = match profile {
        aether_web_ssr::CompilerProfile::Strict => ComposeCompilerProfile::Strict,
        aether_web_ssr::CompilerProfile::Permissive => ComposeCompilerProfile::Permissive,
        aether_web_ssr::CompilerProfile::Parity => ComposeCompilerProfile::Parity,
    };
    let opts = ComposeCompileOptions {
        profile: compose_profile,
        scripting,
        resolve_dir: resolve_dir.map(|p| p.to_path_buf()),
        ..Default::default()
    };
    let mut sink = ComposeDiagnosticSink::new();
    let mut bytes = compile_compose_str(code, layout_path, &opts, &mut sink)
        .map_err(|e| format!("Kotlin Compile Error:\n{}", e))?;
    let catalog_bundle = crate::config::get_cached_catalog_bundle();
    populate_kotlin_screen_messages(&mut bytes, None, &catalog_bundle);
    let compile_latency = t_start.elapsed().as_micros() as u64;
    Ok((bytes, compile_latency))
}

pub async fn compile_via_daemon(
    _daemon_url_base: &str,
    code: String,
    layout_filename: String,
    _recompile_mode: &str,
) -> Result<(Vec<u8>, u64), String> {
    let app_cfg = crate::config::get_cached_app_config();
    let src_root = app_cfg.base_dir.join(&app_cfg.src);
    let layout_path = src_root.join(&layout_filename);
    let profile = app_cfg.get_compiler_profile();
    let scripting = app_cfg.is_scripting_enabled();
    compile_kotlin_in_process(&code, &layout_path, Some(&src_root), profile, scripting)
}
