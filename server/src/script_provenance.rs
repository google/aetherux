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

//! Server-side script provenance enforcement.
//!
//! Independent of route trust, production servers may execute or trust only
//! scripts that originate from checked-in, reviewed files inside the
//! application's `src/` or `dist/` tree. Runtime-supplied scripts (such as
//! agent-generated, user-edited, or `LayoutProvider` / SSE push payloads) must
//! never execute on production servers and are forced into sandboxed client
//! execution.

use std::path::{Component, Path, PathBuf};

/// Origin of a layout or script payload handled by the server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScriptProvenance {
    /// Supplied dynamically at runtime (agent-generated, user-edited, AI-edited,
    /// or session-scoped [`crate::ProvidedLayout`]).
    #[default]
    Runtime,
    /// Loaded from checked-in, reviewed files under the application's source or
    /// distribution tree.
    CheckedInSource,
}

/// Lexically normalizes `path` while rejecting parent-directory (`..`) escapes.
fn normalize_lexical(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => return None,
            other => out.push(other.as_os_str()),
        }
    }
    Some(out)
}

/// Verifies that `candidate` names a local file inside `src_dir` or `dist_dir`
/// under `app_root` (never an external URL, `..` traversal, or symlink outside
/// `app_root`).
pub fn verify_checked_in_script_path(
    app_root: &Path,
    src_dir: &Path,
    dist_dir: &Path,
    candidate: &Path,
) -> Result<PathBuf, String> {
    let raw = candidate.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("script source path is empty".to_string());
    }
    if trimmed.contains("://") || trimmed.starts_with("//") {
        return Err(format!(
            "external script URL {trimmed:?} is not a checked-in application file"
        ));
    }
    let clean_rel = normalize_lexical(candidate).ok_or_else(|| {
        format!("script path {trimmed:?} contains parent-directory ('..') traversal")
    })?;
    let joined = if clean_rel.is_absolute() { clean_rel } else { app_root.join(clean_rel) };

    let canonical_root = std::fs::canonicalize(app_root).unwrap_or_else(|_| app_root.to_path_buf());
    let canonical_src = std::fs::canonicalize(src_dir).unwrap_or_else(|_| {
        if src_dir.is_absolute() {
            src_dir.to_path_buf()
        } else {
            canonical_root.join(src_dir)
        }
    });
    let canonical_dist = std::fs::canonicalize(dist_dir).unwrap_or_else(|_| {
        if dist_dir.is_absolute() {
            dist_dir.to_path_buf()
        } else {
            canonical_root.join(dist_dir)
        }
    });
    let resolved = if joined.exists() {
        std::fs::canonicalize(&joined)
            .map_err(|e| format!("failed to canonicalize script path {:?}: {e}", joined))?
    } else {
        normalize_lexical(&joined)
            .ok_or_else(|| format!("script path {:?} escapes root", joined))?
    };

    if !resolved.starts_with(&canonical_root) {
        return Err(format!(
            "script path {:?} is outside application root {:?}",
            resolved, canonical_root
        ));
    }
    if !resolved.starts_with(&canonical_src) && !resolved.starts_with(&canonical_dist) {
        return Err(format!(
            "script path {:?} must reside under checked-in src ({:?}) or dist ({:?})",
            resolved, canonical_src, canonical_dist
        ));
    }
    Ok(resolved)
}

/// Checks `app_cfg` paths and enforces that production server-side script
/// execution accepts only verified `CheckedInSource` files.
pub fn can_execute_script_on_server(
    mode: &str,
    provenance: ScriptProvenance,
    source_path: Option<&Path>,
    app_cfg: &crate::config::AppConfig,
) -> Result<PathBuf, String> {
    let app_root = if !app_cfg.base_dir.as_os_str().is_empty() {
        app_cfg.base_dir.clone()
    } else {
        crate::config::resolve_project_root()
    };
    let src_rel = if app_cfg.src.is_empty() { "src" } else { app_cfg.src.trim_start_matches("./") };
    let src_dir = app_root.join(src_rel);
    let dist_dir = app_cfg.dist_dir();

    if mode != "development" && provenance != ScriptProvenance::CheckedInSource {
        return Err(
            "production server refuses runtime-provided scripts; scripts arriving at runtime must execute sandboxed on clients"
                .to_string(),
        );
    }
    let Some(path) = source_path else {
        if mode != "development" {
            return Err(
                "production server requires a checked-in source path for server-side scripts"
                    .to_string(),
            );
        }
        return Ok(src_dir);
    };
    verify_checked_in_script_path(&app_root, &src_dir, &dist_dir, path)
}

fn node_carries_executable_script(node: &layout_rust_proto::UINodeView<'_>) -> bool {
    if node.has_canvas_2d() && !node.canvas_2d().draw_fn().is_empty() {
        return true;
    }
    for act in node.actions().iter() {
        if !act.script_payload().is_empty() || !act.trusted_web_script().is_empty() {
            return true;
        }
    }
    if node.r#type() == layout_rust_proto::NodeType::NativeView {
        for (k, v) in node.component_props().iter().chain(node.html_passthrough().iter()) {
            let key = aether_web_ssr::native_views::normalize_native_view_prop_key(
                k.to_str().unwrap_or(""),
            );
            if matches!(key.as_str(), "code" | "scriptsrc") && !v.string_value().is_empty() {
                return true;
            }
        }
        for (k, v) in node.data_attributes().iter() {
            let key = aether_web_ssr::native_views::normalize_native_view_prop_key(
                k.to_str().unwrap_or(""),
            );
            if matches!(key.as_str(), "code" | "scriptsrc") && !v.is_empty() {
                return true;
            }
        }
        for b in node.state_bindings().iter() {
            let key = aether_web_ssr::native_views::normalize_native_view_prop_key(
                b.key().to_str().unwrap_or(""),
            );
            if matches!(key.as_str(), "code" | "scriptsrc") {
                return true;
            }
        }
    }
    for child in node.children().iter() {
        if node_carries_executable_script(&child) {
            return true;
        }
    }
    false
}

/// Whether a serialized `UIScreen` carries route scripts, canvas draw scripts,
/// or native-view scene scripts (`code` / `scriptSrc`).
pub fn screen_carries_executable_scripts(screen_bytes: &[u8]) -> bool {
    if screen_bytes.is_empty() {
        return false;
    }
    aether_web_ssr::with_zero_copy_screen_view(screen_bytes, |screen| {
        if !screen.script_module().is_empty() {
            return Ok(true);
        }
        Ok(node_carries_executable_script(&screen.root()))
    })
    .unwrap_or(false)
}

/// Whether a `TreePatches` delta carries inline action scripts, canvas draw
/// scripts, or native-view scene scripts (`code` / `scriptSrc`).
pub fn patches_carry_executable_scripts(patches: &layout_rust_proto::TreePatches) -> bool {
    use layout_rust_proto::tree_patch::OpOneof;
    for patch in patches.patches() {
        match patch.op() {
            OpOneof::Insert(ins)
                if ins.has_node() && node_carries_executable_script(&ins.node()) =>
            {
                return true;
            }
            OpOneof::Update(upd)
                if upd.has_node() && node_carries_executable_script(&upd.node()) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Computes effective client script trust for a layout, forcing sandboxed
/// execution when runtime-provided scripts arrive on a production server.
pub fn effective_trust_for_layout(
    mode: &str,
    route_is_trusted: bool,
    provenance: ScriptProvenance,
    source_path: Option<&Path>,
    screen_bytes: &[u8],
    app_cfg: &crate::config::AppConfig,
) -> bool {
    if !route_is_trusted {
        return false;
    }
    if provenance == ScriptProvenance::CheckedInSource {
        if mode != "development" {
            if let Some(p) = source_path {
                if can_execute_script_on_server(mode, provenance, Some(p), app_cfg).is_err() {
                    return false;
                }
            }
        }
        return true;
    }
    // Runtime-provided layout: if it carries executable scripts, production
    // servers never grant trusted execution; scripts run sandboxed on clients.
    if mode != "development" && screen_carries_executable_scripts(screen_bytes) {
        return false;
    }
    route_is_trusted
}

#[cfg(test)]
mod tests {
    use super::*;
    use protobuf::prelude::*;

    #[test]
    fn production_server_accepts_only_checked_in_source_paths() {
        let tmp = std::env::temp_dir().join(format!(
            "aether_script_prov_{}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let src_dir = tmp.join("src");
        let dist_dir = tmp.join("dist");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&dist_dir).unwrap();
        let checked_in = src_dir.join("dashboard.tsx");
        std::fs::write(&checked_in, "export default function App() {}").unwrap();

        let mut cfg = crate::config::AppConfig::default();
        cfg.base_dir = tmp.clone();
        cfg.src = "src".to_string();
        cfg.dist = dist_dir.to_string_lossy().to_string();

        // Checked-in source inside `src/` succeeds in production.
        assert!(can_execute_script_on_server(
            "production",
            ScriptProvenance::CheckedInSource,
            Some(Path::new("src/dashboard.tsx")),
            &cfg,
        )
        .is_ok());

        // Runtime provenance is rejected in production even with a valid path.
        let err = can_execute_script_on_server(
            "production",
            ScriptProvenance::Runtime,
            Some(Path::new("src/dashboard.tsx")),
            &cfg,
        )
        .unwrap_err();
        assert!(err.contains("runtime-provided"), "{err}");

        // Missing source path, `..` traversal, paths outside `src/`/`dist/`, and external URLs
        // fail.
        assert!(can_execute_script_on_server(
            "production",
            ScriptProvenance::CheckedInSource,
            None,
            &cfg,
        )
        .is_err());
        assert!(can_execute_script_on_server(
            "production",
            ScriptProvenance::CheckedInSource,
            Some(Path::new("src/../../etc/passwd")),
            &cfg,
        )
        .is_err());
        assert!(can_execute_script_on_server(
            "production",
            ScriptProvenance::CheckedInSource,
            Some(Path::new("https://evil.example/payload.js")),
            &cfg,
        )
        .is_err());
        assert!(can_execute_script_on_server(
            "production",
            ScriptProvenance::CheckedInSource,
            Some(Path::new("uploads/user_script.js")),
            &cfg,
        )
        .is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn runtime_layout_with_scripts_forces_sandboxed_client_execution_in_production() {
        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_screen_id("agent_live");
        screen.set_script_module("export function init() { return 1; }");
        let mut root = layout_rust_proto::UINode::new();
        root.set_id("root");
        root.set_type(layout_rust_proto::NodeType::Box);
        screen.set_root(root);
        let bytes = screen.serialize().unwrap().to_vec();

        let cfg = crate::config::AppConfig::default();
        assert!(screen_carries_executable_scripts(&bytes));
        assert!(!effective_trust_for_layout(
            "production",
            true,
            ScriptProvenance::Runtime,
            None,
            &bytes,
            &cfg,
        ));
        assert!(effective_trust_for_layout(
            "development",
            true,
            ScriptProvenance::Runtime,
            None,
            &bytes,
            &cfg,
        ));
    }
}
