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

//! Global style bundles, app stylesheets, transcoding and theme variables.

use super::*;

/// The framework stylesheets' source paths, as their diagnostics name them.
pub const AETHER_BASE_CSS_SOURCE: &str = "core/styles/aether-base.css";
pub const AETHER_COMPONENTS_CSS_SOURCE: &str = "core/styles/aether-components.css";
pub const AETHER_DOCS_CSS_SOURCE: &str = "core/styles/aether-docs.css";
pub const AETHER_DOCS_THEME_CSS_SOURCE: &str = "core/styles/aether-docs-theme.css";

/// The file name of an app's theme stylesheet. Its web-only companion is `theme.web.css`.
pub const THEME_STYLESHEET_NAME: &str = "theme.css";

/// Where a configured app stylesheet path (`styles/global.css`, or an absolute path) is on disk,
/// if it exists.
fn resolve_app_stylesheet(
    rel_path: &str,
    app_base_dir: Option<&std::path::Path>,
) -> Option<std::path::PathBuf> {
    let path_obj = std::path::Path::new(rel_path);
    if path_obj.is_absolute() {
        return path_obj.exists().then(|| path_obj.to_path_buf());
    }
    let direct = app_base_dir?.join(rel_path.trim_start_matches('/'));
    direct.exists().then_some(direct)
}

/// The app's theme stylesheets, by convention: the `theme.css` next to each of its global
/// stylesheets (`styles/theme.css` beside `styles/global.css`), else `styles/theme.css` under
/// `app_base_dir`. They compile into the theme layer, between the framework's structural
/// components and the app's own rules. An app with no `theme.css` has no theme: the framework
/// ships structure and tokens only.
pub fn theme_stylesheets_for(
    custom_stylesheets: &[String],
    app_base_dir: Option<&std::path::Path>,
) -> Vec<std::path::PathBuf> {
    let canonical =
        |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let globals: Vec<std::path::PathBuf> = custom_stylesheets
        .iter()
        .filter_map(|rel| resolve_app_stylesheet(rel, app_base_dir))
        .collect();
    let mut dirs: Vec<std::path::PathBuf> =
        globals.iter().filter_map(|p| p.parent().map(std::path::Path::to_path_buf)).collect();
    if let Some(src_dir) = app_base_dir {
        dirs.push(src_dir.join("styles"));
    }
    // A stylesheet the app lists as global stays global, whatever its name.
    let mut seen: HashSet<std::path::PathBuf> = globals.iter().map(|p| canonical(p)).collect();
    let mut out: Vec<std::path::PathBuf> = Vec::new();
    for dir in dirs {
        let cand = dir.join(THEME_STYLESHEET_NAME);
        if !cand.is_file() {
            continue;
        }
        if seen.insert(canonical(&cand)) {
            out.push(cand);
        }
    }
    out
}

pub fn build_global_style_bundle(
    custom_stylesheets: &[String],
    app_base_dir: Option<&std::path::Path>,
    tokens_css: Option<&str>,
    registry: &AtomicStyleRegistry,
    profile: CompilerProfile,
) -> TranscodedGlobalStylesResult {
    build_global_style_bundle_with_config(
        custom_stylesheets,
        app_base_dir,
        tokens_css,
        registry,
        profile,
        &FrameworkStylesConfig::default(),
    )
}

pub fn build_global_style_bundle_with_config(
    custom_stylesheets: &[String],
    app_base_dir: Option<&std::path::Path>,
    tokens_css: Option<&str>,
    registry: &AtomicStyleRegistry,
    profile: CompilerProfile,
    config: &FrameworkStylesConfig,
) -> TranscodedGlobalStylesResult {
    let mut all_dropped_rules = Vec::new();
    let mut sink = DiagnosticSink::new();

    // 1. Layer: Components / Base / Docs (the documentation shell's structure; its look is in the
    // theme layer, below)
    //
    // Each framework file is parsed on its own, under its source path and the
    // `Strict` profile, so a finding names the file and line to fix. The
    // findings go to their own sink: the app's author cannot fix them, so they
    // never count toward the app's profile (`framework_stylesheets_are_strict_clean`
    // keeps the list empty). The files define disjoint selectors
    // (`framework_stylesheets_define_disjoint_selectors`), so concatenating their
    // layers is the same as parsing one sheet.
    let mut framework_sink = DiagnosticSink::new();
    let framework_known_tokens = default_known_css_tokens(true);
    let mut comp_layer = StyleLayer::new();
    comp_layer.set_layer(Layer::Components);
    comp_layer.set_layer_name("components".to_string());
    let mut comp_css = String::new();
    let mut raw_comp = String::new();
    let docs_enabled = config.docs.unwrap_or(true) && (config.base || config.components);
    for (enabled, path, css) in [
        (config.base, AETHER_BASE_CSS_SOURCE, crate::get_aether_base_css()),
        (config.components, AETHER_COMPONENTS_CSS_SOURCE, crate::get_aether_components_css()),
        (docs_enabled, AETHER_DOCS_CSS_SOURCE, crate::get_aether_docs_css()),
    ] {
        if !enabled || css.trim().is_empty() {
            continue;
        }
        raw_comp.push_str(css);
        raw_comp.push('\n');
        let (layer, css_chunk, drops) = parse_css_to_layer_in_media(
            Layer::Components,
            "components",
            css,
            CompilerProfile::Strict,
            path,
            &mut framework_sink,
            "",
            &framework_known_tokens,
        );
        for cls in layer.classes() {
            comp_layer.classes_mut().push(cls.to_owned());
        }
        if !css_chunk.trim().is_empty() {
            comp_css.push_str(css_chunk.trim());
            comp_css.push('\n');
        }
        all_dropped_rules.extend(drops);
    }

    // 2. Layer: App
    let mut app_known_tokens = default_known_css_tokens(config.tokens);
    if let Some(t_css) = tokens_css {
        collect_custom_props_from_css(t_css, &mut app_known_tokens);
    }
    let load_tokens_json_into = |p: &std::path::Path, out: &mut HashSet<String>| {
        if let Ok(content) = std::fs::read_to_string(p) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                let mut path = Vec::new();
                collect_tokens_from_json_value(&val, &mut path, out);
            }
        }
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("tokens");
        if let Some(parent) = p.parent() {
            let map_path = parent.join(format!("{stem}.map.json"));
            if let Ok(map_content) = std::fs::read_to_string(&map_path) {
                if let Ok(map_json) = serde_json::from_str::<serde_json::Value>(&map_content) {
                    if let Some(mappings) = map_json.get("mappings").and_then(|m| m.as_object()) {
                        for (from_k, to_v) in mappings {
                            out.insert(format!("--{}", from_k.replace('.', "-")));
                            if let Some(to_k) = to_v.as_str() {
                                out.insert(format!("--{}", to_k.replace('.', "-")));
                            }
                        }
                    }
                }
            }
            for variant in ["web", "android", "ios", "macos", "windows", "chromeos", "linux"] {
                let var_path = parent.join(format!("{stem}.{variant}.json"));
                if let Ok(var_content) = std::fs::read_to_string(&var_path) {
                    if let Ok(var_val) = serde_json::from_str::<serde_json::Value>(&var_content) {
                        let mut path = Vec::new();
                        collect_tokens_from_json_value(&var_val, &mut path, out);
                    }
                }
            }
        }
    };
    if let Some(src_dir) = app_base_dir {
        for rel in ["styles/tokens.json", "styles/tutorial_tokens.json", "tokens.json"] {
            let cand = src_dir.join(rel);
            if cand.exists() {
                load_tokens_json_into(&cand, &mut app_known_tokens);
            }
        }
    }

    // 2a. Layer: Theme. The app's `theme.css` (`theme_stylesheets_for`), checked under the app's
    // profile like its other stylesheets. On web its rules stay real CSS in `@layer theme`, with
    // its `theme.web.css` companion, so the classes they select on stay on the DOM.
    let mut theme_layer = StyleLayer::new();
    theme_layer.set_layer(Layer::Theme);
    theme_layer.set_layer_name("theme".to_string());
    let mut theme_css = String::new();
    let mut theme_web_css = String::new();
    for theme_path in theme_stylesheets_for(custom_stylesheets, app_base_dir) {
        let Ok(theme_data) = std::fs::read_to_string(&theme_path) else { continue };
        if let Some(parent) = theme_path.parent() {
            for sib in ["tokens.json", "tutorial_tokens.json"] {
                let cand = parent.join(sib);
                if cand.exists() {
                    load_tokens_json_into(&cand, &mut app_known_tokens);
                }
            }
        }
        collect_custom_props_from_css(&theme_data, &mut app_known_tokens);
        let file_label = theme_path.to_string_lossy().to_string();
        let (layer_chunk, css_chunk, drops) = parse_css_to_layer_in_media(
            Layer::Theme,
            "theme",
            &theme_data,
            profile,
            &file_label,
            &mut sink,
            "",
            &app_known_tokens,
        );
        for cls in layer_chunk.classes() {
            theme_layer.classes_mut().push(cls.clone());
        }
        all_dropped_rules.extend(drops);
        let chunk = if css_chunk.trim().is_empty() {
            strip_license_comments(&theme_data).to_string()
        } else {
            css_chunk
        };
        if !chunk.trim().is_empty() {
            theme_css.push_str(chunk.trim());
            theme_css.push('\n');
        }
        let web_path = theme_path.with_file_name("theme.web.css");
        if let Ok(web_data) = std::fs::read_to_string(&web_path) {
            let clean = strip_license_comments(&web_data);
            if !clean.trim().is_empty() {
                theme_web_css.push_str(clean.trim());
                theme_web_css.push('\n');
            }
        }
    }

    // 2b. The documentation shell's look (`aether-docs-theme.css`): framework chrome drawn over the
    // app's theme, so its rules follow the theme's in the theme layer, and a theme's button, field
    // or badge rules do not restyle the shell. Its structure is in the components layer.
    let mut docs_css = String::new();
    let mut docs_web_css = String::new();
    if docs_enabled {
        let (layer, css_chunk, drops) = parse_css_to_layer_in_media(
            Layer::Theme,
            "theme",
            crate::get_aether_docs_theme_css(),
            CompilerProfile::Strict,
            AETHER_DOCS_THEME_CSS_SOURCE,
            &mut framework_sink,
            "",
            &framework_known_tokens,
        );
        for cls in layer.classes() {
            theme_layer.classes_mut().push(cls.to_owned());
        }
        all_dropped_rules.extend(drops);
        let chunk = if css_chunk.trim().is_empty() {
            strip_license_comments(crate::get_aether_docs_theme_css()).to_string()
        } else {
            css_chunk
        };
        docs_css.push_str(chunk.trim());
        docs_web_css.push_str(strip_license_comments(crate::get_aether_docs_theme_web_css()).trim());
    }

    let mut app_layer = StyleLayer::new();
    app_layer.set_layer(Layer::App);
    app_layer.set_layer_name("app".to_string());
    let mut app_css = String::new();
    // The app's `@font-face` rules, URLs rewritten to where the bundler serves the files: outside
    // the layers (they define faces, not styles), ahead of every rule.
    let mut font_face_css = String::new();

    for rel_path in custom_stylesheets {
        let path_obj = std::path::Path::new(rel_path);
        let target_path = if path_obj.is_absolute() && path_obj.exists() {
            Some(path_obj.to_path_buf())
        } else if let Some(src_dir) = app_base_dir {
            let clean_rel = rel_path.trim_start_matches('/');
            let direct = src_dir.join(clean_rel);
            if direct.exists() {
                Some(direct)
            } else {
                eprintln!(
                    "⚠️  [CSS Bundler Warning] Configured global stylesheet '{}' was not found at '{}'!",
                    rel_path,
                    direct.display()
                );
                None
            }
        } else {
            None
        };
        if let Some(target) = target_path {
            if let Some(parent) = target.parent() {
                for sib in ["tokens.json", "tutorial_tokens.json"] {
                    let cand = parent.join(sib);
                    if cand.exists() {
                        load_tokens_json_into(&cand, &mut app_known_tokens);
                    }
                }
            }
            if let Ok(override_data) = std::fs::read_to_string(&target) {
                if let (Some(src_dir), Some(css_dir)) = (app_base_dir, target.parent()) {
                    font_face_css.push_str(&crate::css::font_face_css_for_web(
                        &override_data,
                        css_dir,
                        src_dir,
                    ));
                }
                collect_custom_props_from_css(&override_data, &mut app_known_tokens);
                let file_label = target.to_str().unwrap_or(rel_path);
                let (layer_chunk, css_chunk, drops) = parse_css_to_layer_in_media(
                    Layer::App,
                    "app",
                    &override_data,
                    profile,
                    file_label,
                    &mut sink,
                    "",
                    &app_known_tokens,
                );
                // Every file's rules, in file order: a later file's `.card` refines an
                // earlier one's (the rule index merges identical duplicates).
                for cls in layer_chunk.classes() {
                    app_layer.classes_mut().push(cls.clone());
                }
                all_dropped_rules.extend(drops);

                app_css.push_str(&format!("/* --- Shared Multiplatform ({}) --- */\n", rel_path));
                if !css_chunk.trim().is_empty() {
                    // Class rules render through atomic classes (web SSR resolves them with
                    // the style linker); tag, `:root` and keyframe rules stay.
                    app_css.push_str(strip_class_rules(&css_chunk).trim());
                } else {
                    let clean_data = strip_license_comments(&override_data);
                    app_css.push_str(clean_data.trim());
                }
                app_css.push_str("\n\n");
            }
        }
    }

    // Companion *.web.css files: layer `web`, above the atomic classes. The class names
    // they (and the framework's web CSS) select on stay on the DOM.
    let mut web_css = String::new();
    let mut hook_classes = std::collections::BTreeSet::new();
    if config.base {
        hook_classes.extend(crate::atomic::selector_class_names(crate::get_aether_base_web_css()));
    }
    if config.components {
        hook_classes
            .extend(crate::atomic::selector_class_names(crate::get_aether_components_web_css()));
    }
    if docs_enabled {
        hook_classes.extend(crate::atomic::selector_class_names(crate::get_aether_docs_web_css()));
        hook_classes
            .extend(crate::atomic::selector_class_names(crate::get_aether_docs_theme_web_css()));
    }
    hook_classes.extend(crate::atomic::selector_class_names(&theme_web_css));
    for rel_path in custom_stylesheets {
        let web_candidate_rel = if rel_path.ends_with(".web.css") {
            None
        } else if rel_path.ends_with(".css") {
            Some(rel_path.strip_suffix(".css").unwrap().to_string() + ".web.css")
        } else {
            None
        };
        if let Some(web_rel) = web_candidate_rel {
            let path_obj = std::path::Path::new(&web_rel);
            let target_path = if path_obj.is_absolute() && path_obj.exists() {
                Some(path_obj.to_path_buf())
            } else if let Some(src_dir) = app_base_dir {
                let clean_rel = web_rel.trim_start_matches('/');
                let direct = src_dir.join(clean_rel);
                if direct.exists() {
                    Some(direct)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(target) = target_path {
                if let Ok(web_override_data) = std::fs::read_to_string(&target) {
                    let clean_web_data = strip_license_comments(&web_override_data);
                    hook_classes.extend(crate::atomic::selector_class_names(&clean_web_data));
                    web_css.push_str(&format!("/* --- Web Overrides ({}) --- */\n", web_rel));
                    web_css.push_str(clean_web_data.trim());
                    web_css.push_str("\n\n");
                }
            }
        }
    }

    // 3. Layer: Atomic
    let (atomic_layer, _) = registry.to_style_layer();

    // 4. Assemble Web 5-Layer Stylesheet
    let mut global_css = String::with_capacity(65536);
    global_css.push_str(crate::atomic::LAYER_ORDER);
    global_css.push_str("\n\n");

    // Layer 1: Reset Styles (Web only!)
    if config.reset {
        let clean_reset = strip_license_comments(crate::get_core_reset_css());
        if !clean_reset.trim().is_empty() {
            global_css.push_str("@layer reset {\n/* --- Layer 1: Universal Reset Styles --- */\n");
            global_css.push_str(clean_reset.trim());
            global_css.push_str("\n}\n\n");
        }
    }

    // Layer 2: Design Tokens
    if config.tokens {
        if let Some(t_css) = tokens_css {
            let clean_tokens = strip_license_comments(t_css);
            if !clean_tokens.trim().is_empty() {
                global_css.push_str("@layer tokens {\n/* --- Layer 2: Aether Design Tokens (Base & Multiplatform) --- */\n");
                global_css.push_str(clean_tokens.trim());
                global_css.push_str("\n}\n\n");
            }
        }
    }

    // Layer 3: Components
    if config.base || config.components {
        let final_comp_css = if !comp_css.trim().is_empty() {
            comp_css
        } else {
            strip_license_comments(&raw_comp).to_string()
        };
        if !final_comp_css.trim().is_empty() {
            global_css.push_str(
                "@layer components {\n/* --- Layer 3: Layout & Component Primitives --- */\n",
            );
            global_css.push_str(final_comp_css.trim());
            if config.base {
                let web_base = strip_license_comments(crate::get_aether_base_web_css());
                if !web_base.trim().is_empty() {
                    global_css.push_str("\n\n/* --- Framework Base Web Overrides --- */\n");
                    global_css.push_str(web_base.trim());
                }
            }
            if config.components {
                let web_comp = strip_license_comments(crate::get_aether_components_web_css());
                if !web_comp.trim().is_empty() {
                    global_css.push_str(
                        "\n\n/* --- Framework Components Web Overrides & Vendor Rules --- */\n",
                    );
                    global_css.push_str(web_comp.trim());
                }
            }
            if docs_enabled {
                let docs = strip_license_comments(crate::get_aether_docs_web_css());
                if !docs.trim().is_empty() {
                    global_css.push_str("\n\n/* --- Documentation Shell Web Overrides --- */\n");
                    global_css.push_str(docs.trim());
                }
            }
            global_css.push_str("\n}\n\n");
        }
    }

    // Layer 3b: Theme (the app's `theme.css` and `theme.web.css`, then the documentation shell's)
    let theme_parts = [
        ("App Theme", theme_css.trim()),
        ("App Theme Web Overrides", theme_web_css.trim()),
        ("Documentation Shell Theme", docs_css.trim()),
        ("Documentation Shell Theme Web Overrides", docs_web_css.trim()),
    ];
    if theme_parts.iter().any(|(_, css)| !css.is_empty()) {
        global_css.push_str("@layer theme {\n");
        for (label, css) in theme_parts.iter().filter(|(_, css)| !css.is_empty()) {
            global_css.push_str(&format!("/* --- Layer 3b: {label} --- */\n"));
            global_css.push_str(css);
            global_css.push_str("\n\n");
        }
        global_css.push_str("}\n\n");
    }

    if !font_face_css.trim().is_empty() {
        global_css.push_str("/* --- App Fonts (@font-face) --- */\n");
        global_css.push_str(font_face_css.trim());
        global_css.push_str("\n\n");
    }

    // Layer 4: App
    if !app_css.trim().is_empty() {
        global_css.push_str(
            "@layer app {\n/* --- Layer 4: Shared Multiplatform & Web Overrides --- */\n",
        );
        global_css.push_str(app_css.trim());
        global_css.push_str("\n}\n\n");
    }

    // Layer 5: Atomic (and the inline layer above `web`, placed by the order statement)
    global_css.push_str(&crate::atomic::format_layers(registry.rules.values()));

    // Layer 6: Web-only app overrides
    if !web_css.trim().is_empty() {
        global_css.push_str("\n@layer web {\n");
        global_css.push_str(web_css.trim());
        global_css.push_str("\n}\n");
    }

    let global_css_hash = crate::fnv1a_32_hex(global_css.as_bytes());

    // 5. Assemble In-Memory Mobile Protobuf StyleSheet (components + app only, zero web resets,
    //    zero atomic bloat)
    let mut mobile_proto_sheet = StyleSheet::new();
    mobile_proto_sheet.set_styles_hash(global_css_hash.clone());
    for name in &hook_classes {
        mobile_proto_sheet.web_hook_classes_mut().push(name.clone());
    }

    for layer in [&comp_layer, &theme_layer, &app_layer] {
        if !layer.classes().is_empty() {
            mobile_proto_sheet.layers_mut().push((*layer).clone());
            for cls in layer.classes() {
                mobile_proto_sheet.classes_mut().push(cls.clone());
            }
        }
    }

    // 6. Assemble Web Atomic Protobuf StyleSheet (atomic layer only)
    let mut atomic_proto_sheet = StyleSheet::new();
    atomic_proto_sheet.set_styles_hash(global_css_hash.clone());
    if !atomic_layer.classes().is_empty() {
        atomic_proto_sheet.layers_mut().push(atomic_layer.clone());
        for cls in atomic_layer.classes() {
            atomic_proto_sheet.classes_mut().push(cls.clone());
        }
    }

    let dropped_css_content = format_css_passthrough(&all_dropped_rules);

    TranscodedGlobalStylesResult {
        global_css_content: global_css,
        global_css_hash,
        proto_stylesheet: mobile_proto_sheet,
        atomic_proto_stylesheet: atomic_proto_sheet,
        dropped_rules: all_dropped_rules,
        dropped_css_content,
        diagnostics: sink.diagnostics,
        framework_diagnostics: framework_sink.diagnostics,
    }
}

pub fn generate_global_app_stylesheet_with_registry(
    custom_stylesheets: &[String],
    app_base_dir: Option<&std::path::Path>,
    tokens_css: Option<&str>,
    registry: &AtomicStyleRegistry,
) -> (String, String) {
    generate_global_app_stylesheet_with_registry_and_config(
        custom_stylesheets,
        app_base_dir,
        tokens_css,
        registry,
        &FrameworkStylesConfig::default(),
    )
}

pub fn generate_global_app_stylesheet_with_registry_and_config(
    custom_stylesheets: &[String],
    app_base_dir: Option<&std::path::Path>,
    tokens_css: Option<&str>,
    registry: &AtomicStyleRegistry,
    config: &FrameworkStylesConfig,
) -> (String, String) {
    let res = build_global_style_bundle_with_config(
        custom_stylesheets,
        app_base_dir,
        tokens_css,
        registry,
        CompilerProfile::Parity,
        config,
    );
    (res.global_css_content, res.global_css_hash)
}

pub fn generate_global_app_stylesheet_with_tokens(
    custom_stylesheets: &[String],
    app_base_dir: Option<&std::path::Path>,
    tokens_css: Option<&str>,
) -> (String, String) {
    // The build's mode, read as `aether_bundler` reads it (`AETHER_MODE`,
    // `AETHER_PROD`, `AETHER_RELEASE`); development unless one says production.
    let flag = |k: &str| std::env::var(k).is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let is_dev = !(flag("AETHER_PROD")
        || flag("AETHER_RELEASE")
        || std::env::var("AETHER_MODE").is_ok_and(|m| {
            matches!(m.trim().to_ascii_lowercase().as_str(), "production" | "prod" | "release")
        }));
    let comp_mode = if is_dev { CompilationMode::Development } else { CompilationMode::Production };
    let mut registry = AtomicStyleRegistry::new(comp_mode);
    if let Some(dir) = app_base_dir {
        if let Ok(tok_str) = std::fs::read_to_string(dir.join("styles/tokens.json"))
            .or_else(|_| std::fs::read_to_string(dir.join("tokens.json")))
        {
            registry.from_tokens_json(&tok_str);
        }
    }
    generate_global_app_stylesheet_with_registry(
        custom_stylesheets,
        app_base_dir,
        tokens_css,
        &registry,
    )
}

pub fn compile_global_styles(
    custom_stylesheets: &[String],
    app_base_dir: Option<&std::path::Path>,
    tokens_css: Option<&str>,
) -> (String, String) {
    generate_global_app_stylesheet_with_tokens(custom_stylesheets, app_base_dir, tokens_css)
}

/// Canonical disk writer for the unified global stylesheet bundle (Web .css, Atomic .pb and
/// Dropped report).
pub fn write_style_bundle_to_disk(
    styles_dir: &std::path::Path,
    bundle: &TranscodedGlobalStylesResult,
) -> std::io::Result<()> {
    std::fs::create_dir_all(styles_dir)?;
    let hash = &bundle.global_css_hash;

    // 1. Web Cascade CSS
    let aether_css_file_path = styles_dir.join(format!("aether.{}.css", hash));
    std::fs::write(&aether_css_file_path, &bundle.global_css_content)?;
    let latest_css_file_path = styles_dir.join("aether.latest.css");
    let _ = std::fs::write(&latest_css_file_path, &bundle.global_css_content);

    // 2. Web Atomic Registry PB (for Web SSR / JIT)
    let atomic_pb_bytes_res =
        protobuf::Serialize::serialize(&bundle.atomic_proto_stylesheet).map(|b| b.to_vec());
    if let Ok(atomic_pb_bytes) = atomic_pb_bytes_res {
        let atomic_pb_file_path = styles_dir.join(format!("aether.atomic.{}.pb", hash));
        let _ = std::fs::write(&atomic_pb_file_path, &atomic_pb_bytes);
        let latest_atomic_pb_file_path = styles_dir.join("aether.atomic.latest.pb");
        let _ = std::fs::write(&latest_atomic_pb_file_path, atomic_pb_bytes);
    }

    // 3. The native style asset (`styles.<hash>.pb`, a `StyleTable`) is not
    // written here: the bundler links every route against
    // `bundle.proto_stylesheet` and writes the table with the rules.

    // 4. Dropped Rules Report
    let dropped_file_path = styles_dir.join("styles.dropped.css");
    if !bundle.dropped_css_content.is_empty() {
        let _ = std::fs::write(&dropped_file_path, &bundle.dropped_css_content);
    } else if dropped_file_path.exists() {
        let _ = std::fs::remove_file(&dropped_file_path);
    }

    Ok(())
}

pub fn write_style_assets_to_disk(
    styles_dir: &std::path::Path,
    css_content: &str,
    css_hash: &str,
) -> std::io::Result<()> {
    if css_content.is_empty() || css_hash.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(styles_dir)?;
    let aether_css_file_path = styles_dir.join(format!("aether.{}.css", css_hash));
    std::fs::write(&aether_css_file_path, css_content)?;
    let latest_css_file_path = styles_dir.join("aether.latest.css");
    let _ = std::fs::write(&latest_css_file_path, css_content);

    let transcoded = parse_and_transcode_css(css_content, css_hash);

    let dropped_file_path = styles_dir.join("styles.dropped.css");
    if !transcoded.dropped_css_content.is_empty() {
        let _ = std::fs::write(&dropped_file_path, &transcoded.dropped_css_content);
    } else if dropped_file_path.exists() {
        let _ = std::fs::remove_file(&dropped_file_path);
    }

    Ok(())
}

#[derive(Clone, Debug)]
pub struct TranscodedCssResult {
    pub canonical_css: String,
    pub proto_stylesheet: StyleSheet,
    pub kotlin_dsl_code: String,
    pub dropped_rules: Vec<CssPassthroughRule>,
    pub dropped_css_content: String,
    pub diagnostics: Vec<AetherDiagnostic>,
}

pub fn parse_and_transcode_css(css_content: &str, css_hash: &str) -> TranscodedCssResult {
    parse_and_transcode_css_with_profile(css_content, css_hash, CompilerProfile::Parity)
}

pub fn parse_and_transcode_css_with_profile(
    css_content: &str,
    css_hash: &str,
    profile: CompilerProfile,
) -> TranscodedCssResult {
    let mut sink = DiagnosticSink::new();
    let (layer, canonical_css, dropped_rules) = parse_css_to_layer_with_sink(
        Layer::App,
        "app",
        css_content,
        profile,
        "<inline>",
        &mut sink,
    );
    let dropped_css_content = format_css_passthrough(&dropped_rules);

    let mut pb_sheet = StyleSheet::new();
    pb_sheet.set_styles_hash(css_hash.to_string());
    for cls in layer.classes() {
        pb_sheet.classes_mut().push(cls.clone());
    }
    if !layer.classes().is_empty() {
        pb_sheet.layers_mut().push(layer.clone());
    }

    let mut extracted_class_names: Vec<String> =
        layer.classes().iter().map(|c| c.class_name().to_string()).collect();
    extracted_class_names.sort();
    extracted_class_names.dedup();
    let mut kt_lines = vec![
        "// Auto-generated by AetherUX CSS Transcoder from theme CSS — DO NOT EDIT".to_string(),
        "package com.google.aetherux.styles".to_string(),
        "".to_string(),
        "import androidx.compose.ui.Modifier".to_string(),
        "import com.google.aetherux.className".to_string(),
        "".to_string(),
    ];

    for cls in &extracted_class_names {
        let camel = kebab_to_camel(cls);
        kt_lines.push(format!("fun Modifier.{}(): Modifier =", camel));
        kt_lines.push(format!("    this.className(\"{}\")", cls));
        kt_lines.push("".to_string());
    }
    let kotlin_dsl_code = kt_lines.join("\n");

    TranscodedCssResult {
        canonical_css,
        proto_stylesheet: pb_sheet,
        kotlin_dsl_code,
        dropped_rules,
        dropped_css_content,
        diagnostics: sink.diagnostics,
    }
}

fn kebab_to_camel(s: &str) -> String {
    let parts: Vec<&str> = s.split(|c| c == '-' || c == '_').collect();
    if parts.is_empty() {
        return s.to_string();
    }
    let mut camel = parts[0].to_lowercase();
    for p in &parts[1..] {
        if !p.is_empty() {
            let mut c = p.chars();
            if let Some(first) = c.next() {
                camel.push(first.to_ascii_uppercase());
                camel.push_str(&p[1..].to_lowercase());
            }
        }
    }
    camel
}

/// Parses CSS variables from :root and .dark blocks into light and dark theme variable maps.
pub fn extract_theme_variables_from_css(
    css_content: &str,
) -> (HashMap<String, String>, HashMap<String, String>) {
    let mut light = HashMap::new();
    let mut dark = HashMap::new();
    let cleaned = preprocess_css(css_content);

    let re_block = regex::Regex::new(r"([^{]+)\{([^}]+)\}").unwrap();
    for cap in re_block.captures_iter(&cleaned) {
        let selector = cap[1].trim();
        let body = &cap[2];
        let is_root = selector.contains(":root") || selector.contains(".theme-light");
        let is_dark = selector.contains(".theme-dark");

        if is_root || is_dark {
            for decl in body.split(';') {
                let decl_trimmed = decl.trim();
                if let Some(colon_idx) = decl_trimmed.find(':') {
                    let key = decl_trimmed[..colon_idx].trim().trim_start_matches('-').to_string();
                    let val = decl_trimmed[colon_idx + 1..].trim().to_string();
                    if !key.is_empty() && !val.is_empty() {
                        if is_root {
                            light.insert(key.clone(), val.clone());
                        }
                        if is_dark {
                            dark.insert(key, val);
                        }
                    }
                }
            }
        }
    }

    (light, dark)
}
