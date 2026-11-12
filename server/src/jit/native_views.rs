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

// Native View Def caching, template resolution, and rendering engine.

use aether_web_ssr::ProtoUINode;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

#[derive(Clone, Debug, PartialEq)]
pub enum NativeViewFormat {
    SingleFileTsx,
    DirectoryTsxPackage,
    SingleFileHtml,
    DirectoryHtmlPackage,
}

#[derive(Clone, Debug)]
pub struct NativeViewDef {
    pub name: String,
    pub format: NativeViewFormat,
    pub file_path: PathBuf,
    pub content: String,
    pub companion_script: Option<String>,
    pub companion_style: Option<String>,
}

pub static NATIVE_VIEWS_CACHE: RwLock<Option<HashMap<String, NativeViewDef>>> = RwLock::new(None);

pub fn get_dist_native_views_dir() -> PathBuf {
    crate::config::get_cached_app_config().dist_native_views_dir.clone()
}

pub fn reload_native_views_cache() {
    let app_cfg = crate::config::get_cached_app_config();
    let dirs_to_check = [get_dist_native_views_dir(), app_cfg.base_dir.join("src/native_views")];

    let mut new_cache: HashMap<String, NativeViewDef> = HashMap::new();

    for dir in &dirs_to_check {
        if !dir.exists() || !dir.is_dir() {
            continue;
        }

        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
                    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                    if stem.is_empty() || new_cache.contains_key(stem) {
                        continue;
                    }

                    if ext == "html" || ext == "htm" {
                        if let Ok(content) = std::fs::read_to_string(&path) {
                            new_cache.insert(
                                stem.to_string(),
                                NativeViewDef {
                                    name: stem.to_string(),
                                    format: NativeViewFormat::SingleFileHtml,
                                    file_path: path.clone(),
                                    content,
                                    companion_script: None,
                                    companion_style: None,
                                },
                            );
                        }
                    } else if ext == "mjs" || ext == "js" || ext == "tsx" || ext == "ts" {
                        if let Ok(content) = std::fs::read_to_string(&path) {
                            new_cache.insert(
                                stem.to_string(),
                                NativeViewDef {
                                    name: stem.to_string(),
                                    format: NativeViewFormat::SingleFileTsx,
                                    file_path: path.clone(),
                                    content,
                                    companion_script: None,
                                    companion_style: None,
                                },
                            );
                        }
                    }
                } else if path.is_dir() {
                    let dir_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if dir_name.is_empty() || new_cache.contains_key(dir_name) {
                        continue;
                    }

                    let web_html = path.join("web.html");
                    let web_tsx = path.join("web.tsx");
                    let fallback_tsx = path.join("fallback.tsx");

                    if web_html.exists() {
                        if let Ok(content) = std::fs::read_to_string(&web_html) {
                            let companion_style =
                                std::fs::read_to_string(path.join("web.css")).ok();
                            let companion_script =
                                std::fs::read_to_string(path.join("web.js")).ok();
                            new_cache.insert(
                                dir_name.to_string(),
                                NativeViewDef {
                                    name: dir_name.to_string(),
                                    format: NativeViewFormat::SingleFileHtml,
                                    file_path: web_html,
                                    content,
                                    companion_script,
                                    companion_style,
                                },
                            );
                        }
                    } else if web_tsx.exists() {
                        if let Ok(content) = std::fs::read_to_string(&web_tsx) {
                            new_cache.insert(
                                dir_name.to_string(),
                                NativeViewDef {
                                    name: dir_name.to_string(),
                                    format: NativeViewFormat::SingleFileTsx,
                                    file_path: web_tsx,
                                    content,
                                    companion_script: None,
                                    companion_style: None,
                                },
                            );
                        }
                    } else if fallback_tsx.exists() {
                        if let Ok(content) = std::fs::read_to_string(&fallback_tsx) {
                            new_cache.insert(
                                dir_name.to_string(),
                                NativeViewDef {
                                    name: dir_name.to_string(),
                                    format: NativeViewFormat::SingleFileTsx,
                                    file_path: fallback_tsx,
                                    content,
                                    companion_script: None,
                                    companion_style: None,
                                },
                            );
                        }
                    }
                }
            }
        }
    }

    let count = new_cache.len();
    let names: Vec<String> = new_cache.keys().cloned().collect();
    for (name, def) in &new_cache {
        if matches!(
            def.format,
            NativeViewFormat::SingleFileHtml | NativeViewFormat::DirectoryHtmlPackage
        ) {
            aether_web_ssr::native_views::register_native_view_template(
                name,
                &def.content,
                def.companion_style.as_deref(),
                def.companion_script.as_deref(),
            );
        }
    }
    if let Ok(mut cache) = NATIVE_VIEWS_CACHE.write() {
        *cache = Some(new_cache);
    }
    if let Some(dist_dir) = get_dist_native_views_dir().parent() {
        // Regenerates a catalog this server wrote (so added / removed views
        // show up) but keeps one staged by `aether build`.
        if let Err(e) =
            aether_a2ui_compiler::refresh_native_views_catalog(&app_cfg.base_dir, dist_dir)
        {
            println!("⚠️ [Native Views Cache] Could not write dist/a2ui/catalog.json: {e}");
        }
    }
    println!(
        "🗺️ [Native Views Cache] Cached {} native views from dist/native_views: {:?}",
        count, names
    );
}

pub fn is_native_view_supported(name: &str) -> bool {
    let needs_init = match NATIVE_VIEWS_CACHE.read() {
        Ok(cache) => cache.is_none(),
        Err(_) => true,
    };
    if needs_init {
        reload_native_views_cache();
    }
    if let Ok(cache) = NATIVE_VIEWS_CACHE.read() {
        if let Some(ref map) = *cache {
            return map.contains_key(name);
        }
    }
    false
}

pub fn substitute_native_view_template(template: &str, attrs: &HashMap<String, String>) -> String {
    let mut result = template.to_string();

    for (k, v) in attrs {
        result = result.replace(&format!("${{{}}}", k), v);
        let prefix = format!("${{{}||", k);
        while let Some(start_idx) = result.find(&prefix) {
            if let Some(end_rel) = result[start_idx..].find('}') {
                let full_tag = &result[start_idx..start_idx + end_rel + 1];
                result = result.replace(full_tag, v);
            } else {
                break;
            }
        }
    }

    let token = "${";
    while let Some(start_idx) = result.find(token) {
        if let Some(end_rel) = result[start_idx..].find('}') {
            let tag = &result[start_idx..start_idx + end_rel + 1];
            if let Some(pipe_idx) = tag.find("||") {
                let default_val = &tag[pipe_idx + 2..tag.len() - 1];
                result = result.replace(tag, default_val);
            } else {
                result = result.replace(tag, "");
            }
        } else {
            break;
        }
    }

    result
}

pub fn render_native_view_def(def: &NativeViewDef, node: &ProtoUINode) -> String {
    let mut attrs = HashMap::new();
    for (k, v) in node.component_props().iter().chain(node.html_passthrough().iter()) {
        let k_str = k.to_str().unwrap_or("").to_string();
        let v_str = if v.has_string_value() {
            v.string_value().to_str().unwrap_or("").to_string()
        } else if v.has_int_value() {
            v.int_value().to_string()
        } else if v.has_double_value() {
            v.double_value().to_string()
        } else if v.has_bool_value() {
            v.bool_value().to_string()
        } else {
            String::new()
        };
        attrs.insert(k_str, v_str);
    }
    let content = substitute_native_view_template(&def.content, &attrs);

    let mut style_block = String::new();
    if let Some(ref css) = def.companion_style {
        if !css.trim().is_empty() {
            style_block = format!("<style>{}</style>\n", css);
        }
    }

    let mut script_block = String::new();
    if let Some(ref js) = def.companion_script {
        if !js.trim().is_empty() {
            script_block = format!("\n<script>{}</script>", js);
        }
    }

    let combined = format!("{}{}{}", style_block, content, script_block);
    let trimmed_lower = combined.trim().to_lowercase();
    let is_full_doc = trimmed_lower.contains("<!doctype html>") || trimmed_lower.contains("<html");

    if is_full_doc {
        format!(
            r#"<iframe srcdoc="{}" style="width: 100%; height: 100%; border: none; display: block;"></iframe>"#,
            combined.replace('"', "&quot;")
        )
    } else {
        combined
    }
}
