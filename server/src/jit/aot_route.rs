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

//! Server-rendered native view routes (`src/<route><ext>` and reactive `ActionResponse`
//! updates).
//!
//! A checked-in route file whose extension a package's manifest claims
//! (`aot.route_extensions`, native_views/README.md §8.3) is drawn by that package's
//! ahead-of-time compiler into a `UIScreen` (`NodeType::Svg` + `SvgHitRegion`s) or an
//! incremental `ActionResponse` (`TreePatches`), with **0 KB** of client JavaScript. The
//! route's inputs come from its `<route>.mock.json` sidecar and per-request data, typed by the
//! manifest (`aot.inputs`, `aot.route_state_input`). Nothing here names a package.
//!
//! Security invariant: the server only runs verified
//! [`crate::script_provenance::ScriptProvenance::CheckedInSource`] files inside the
//! application's `src/` or `dist/` root whose bytes match disk; runtime, agent-supplied,
//! external, traversal, or spoofed scripts are always refused on the server.

use super::*;
use crate::script_provenance::{verify_checked_in_script_path, ScriptProvenance};
use aether_native_view_aot_registry::{AotOutput, AotRequest, AotSeverity};
use aether_native_view_registry::BuiltinPackage;
use layout_rust_proto::{ActionResponse, DimensionValue, TreePatch, TreePatches, UpdateNode};
use serde_json::{Map, Value};

/// Route resolver tag for checked-in native view routes (`RouteFileMatch`).
pub const AOT_ROUTE_TAG: &str = "native_view";

/// The node a route's drawing becomes when the caller names none.
pub const DEFAULT_NODE_ID: &str = "native_view";

/// Hit regions a route keeps when its package's manifest sets no `aot.max_hit_regions`.
const DEFAULT_MAX_HIT_REGIONS: usize = 256;

/// The package drawing route file `path`, when its extension is claimed.
fn route_package(path: &Path) -> Option<(&'static str, &'static BuiltinPackage)> {
    let name = path.file_name()?.to_str()?;
    aether_native_view_registry::route_extension_of(name)
}

/// Returns `true` when `path` is a route file a package draws (`chart.d3.js`).
pub fn is_aot_route_path(path: &Path) -> bool {
    route_package(path).is_some()
}

/// Strips a trailing package route extension when present.
pub fn strip_aot_route_extension(rel: &str) -> &str {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    match aether_native_view_registry::route_extension_of(name) {
        Some((ext, _)) => &rel[..rel.len() - ext.len()],
        None => rel,
    }
}

/// Resolves an existing `src/<stem><ext>` route file for `rel_stem` when present.
pub fn find_aot_route_source(src_root: &Path, rel_stem: &str) -> Option<PathBuf> {
    let stem = strip_aot_route_extension(rel_stem.trim_start_matches('/'));
    if stem.is_empty() || stem.contains("..") {
        return None;
    }
    aether_native_view_registry::route_extensions()
        .iter()
        .map(|(ext, _)| src_root.join(format!("{stem}{ext}")))
        .find(|candidate| candidate.is_file())
}

/// Structured error returned by server-rendered native view routes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AotRouteError {
    /// Provenance check failed (runtime script, traversal, outside `src/`, or
    /// mismatched on-disk bytes).
    UntrustedProvenance(String),
    /// Reading the checked-in file failed.
    Io(String),
    /// No linked package compiler draws this file.
    NoCompiler(String),
    /// The package's compiler reported an error.
    Compile { code: String, message: String },
}

impl std::fmt::Display for AotRouteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UntrustedProvenance(m) => write!(f, "untrusted route script: {m}"),
            Self::Io(m) => write!(f, "route script I/O error: {m}"),
            Self::NoCompiler(m) => write!(f, "no compiler for route script: {m}"),
            Self::Compile { code, message } => write!(f, "{code}: {message}"),
        }
    }
}

impl std::error::Error for AotRouteError {}

/// A server-rendered route request with explicit script provenance.
#[derive(Clone, Debug)]
pub struct AotRouteRequest {
    pub provenance: ScriptProvenance,
    pub source_path: Option<PathBuf>,
    /// Optional pre-read source bytes; when `Some`, must byte-match the
    /// verified checked-in file on disk. When `None`, read directly from disk.
    pub inline_code: Option<String>,
    /// The props the package's compiler receives (`aot.inputs`).
    pub inputs: Map<String, Value>,
}

impl AotRouteRequest {
    /// A request for the checked-in route file `source_path`.
    pub fn checked_in(source_path: impl Into<PathBuf>) -> Self {
        Self {
            provenance: ScriptProvenance::CheckedInSource,
            source_path: Some(source_path.into()),
            inline_code: None,
            inputs: Map::new(),
        }
    }
}

/// A route file's drawing.
pub struct CompiledRoute {
    pub output: AotOutput,
    max_hit_regions: usize,
}

/// Strictly verifies that a request originates from a checked-in file inside `src/` or
/// `dist/` under `app_root` and returns `(canonical_path, verified_code)`.
pub fn verify_checked_in_source(
    app_root: &Path,
    src_dir: &Path,
    dist_dir: &Path,
    provenance: ScriptProvenance,
    source_path: Option<&Path>,
    inline_code: Option<&str>,
) -> Result<(PathBuf, String), AotRouteError> {
    if provenance != ScriptProvenance::CheckedInSource {
        return Err(AotRouteError::UntrustedProvenance(
            "the server refuses runtime or agent-supplied scripts; untrusted scripts must run in the client sandbox"
                .to_string(),
        ));
    }
    let Some(candidate) = source_path else {
        return Err(AotRouteError::UntrustedProvenance(
            "the server requires a checked-in source_path inside src/ or dist/".to_string(),
        ));
    };
    let canonical = verify_checked_in_script_path(app_root, src_dir, dist_dir, candidate)
        .map_err(AotRouteError::UntrustedProvenance)?;
    if !canonical.is_file() {
        return Err(AotRouteError::UntrustedProvenance(format!(
            "checked-in script {canonical:?} does not exist on disk"
        )));
    }
    let disk_code = std::fs::read_to_string(&canonical).map_err(|e| {
        AotRouteError::Io(format!("failed to read checked-in script {canonical:?}: {e}"))
    })?;
    if let Some(provided) = inline_code {
        if provided != disk_code {
            return Err(AotRouteError::UntrustedProvenance(format!(
                "provided script content does not match checked-in file {canonical:?}"
            )));
        }
    }
    Ok((canonical, disk_code))
}

/// Draws a verified checked-in route file with its package's compiler.
pub fn compile_checked_in(
    app_root: &Path,
    src_dir: &Path,
    dist_dir: &Path,
    req: &AotRouteRequest,
) -> Result<CompiledRoute, AotRouteError> {
    let (canonical, code) = verify_checked_in_source(
        app_root,
        src_dir,
        dist_dir,
        req.provenance,
        req.source_path.as_deref(),
        req.inline_code.as_deref(),
    )?;
    let Some((_, package)) = route_package(&canonical) else {
        return Err(AotRouteError::NoCompiler(format!(
            "no native view package draws {canonical:?}"
        )));
    };
    let Some(compiler) = aether_native_view_aot_registry::lookup(package.name()) else {
        return Err(AotRouteError::NoCompiler(format!(
            "`{}`'s ahead-of-time compiler is not linked into this server",
            package.name()
        )));
    };
    let output = compiler.compile(&AotRequest { source: &code, props: &req.inputs, handlers: &[] });
    if let Some(d) = output.diagnostics.iter().find(|d| d.severity == AotSeverity::Error) {
        return Err(AotRouteError::Compile {
            code: "AE3002".to_string(),
            message: format!("[{}] {}", d.code, d.message),
        });
    }
    if output.failed || !output.drawn {
        return Err(AotRouteError::Compile {
            code: "AE3002".to_string(),
            message: format!("`{}` could not draw {canonical:?}", package.name()),
        });
    }
    let max_hit_regions = package
        .aot()
        .and_then(|a| a.get("max_hit_regions"))
        .and_then(Value::as_u64)
        .map_or(DEFAULT_MAX_HIT_REGIONS, |n| n as usize);
    Ok(CompiledRoute { output, max_hit_regions })
}

#[inline]
fn dp_dim(v: f32) -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_dp(v);
    d
}

/// Lowers a route's drawing into a zero-JS `NodeType::Svg` [`UINode`] with its hit regions.
pub fn build_svg_node(node_id: &str, route: &CompiledRoute) -> UINode {
    let out = &route.output;
    let w = out.width.max(1.0);
    let h = out.height.max(1.0);
    let mut node = UINode::new();
    node.set_id(if node_id.is_empty() { DEFAULT_NODE_ID } else { node_id });
    node.set_type(NodeType::Svg);
    {
        let mut ls = node.layout_style_mut();
        ls.set_width(dp_dim(w));
        ls.set_height(dp_dim(h));
    }
    node.set_svg_element(out.svg.clone());
    {
        let mut svg = node.svg_element_mut();
        svg.width_mut().const_expr_mut().set_double_value(f64::from(w));
        svg.height_mut().const_expr_mut().set_double_value(f64::from(h));
        let mut regions = svg.hit_regions_mut();
        for hit in out.hits.iter().take(route.max_hit_regions) {
            regions.push(hit.clone());
        }
    }
    if !out.label.is_empty() {
        node.set_a11y_role("img");
        node.set_a11y_label(&out.label);
    }
    node
}

/// Builds a standalone zero-JS [`UIScreen`] wrapping a route's drawing.
pub fn build_screen(
    screen_id: &str,
    node_id: &str,
    route: &CompiledRoute,
    initial_state: Option<&Map<String, Value>>,
) -> UIScreen {
    let mut screen = UIScreen::new();
    screen.set_screen_id(if screen_id.is_empty() { "native_view_route" } else { screen_id });
    screen.set_root(build_svg_node(node_id, route));
    if let Some(state_obj) = initial_state {
        let mut init = screen.initial_state_mut();
        for (k, v) in state_obj {
            init.insert(k.as_str(), aether_literal_json::json_to_literal_value(v));
        }
    }
    screen
}

/// Builds an incremental [`ActionResponse`] updating `node_id` in place via
/// [`TreePatches`] (`UpdateNode`) plus optional [`StateDelta`] replacements.
pub fn build_action_response(
    node_id: &str,
    route: &CompiledRoute,
    state_updates: Option<&Map<String, Value>>,
) -> ActionResponse {
    let target_id = if node_id.is_empty() { DEFAULT_NODE_ID } else { node_id };
    let mut upd = UpdateNode::new();
    upd.set_node_id(target_id);
    upd.set_node(build_svg_node(target_id, route));
    upd.set_replace_children(true);

    let mut patch = TreePatch::new();
    patch.set_update(upd);
    let mut patches = TreePatches::new();
    patches.patches_mut().push(patch);

    let mut resp = ActionResponse::new();
    resp.set_tree_patches(patches);
    if let Some(updates) = state_updates {
        if !updates.is_empty() {
            resp.set_state_delta(aether_literal_json::json_object_to_replace_delta(updates));
        }
    }
    resp
}

/// `value` as input `name` of `package`, checked against the manifest's prop type: a number
/// must be positive and finite, an enum one of its values. `None` when it is not valid.
fn typed_input(package: &BuiltinPackage, name: &str, value: Value) -> Option<Value> {
    let prop = package.manifest().get("props").and_then(|p| p.get(name));
    match prop.and_then(|p| p.get("type")).and_then(Value::as_str) {
        Some("number" | "integer") => {
            value.as_f64().filter(|n| n.is_finite() && *n > 0.0).map(|_| value)
        }
        Some("enum") => {
            let values = prop.and_then(|p| p.get("values")).and_then(Value::as_array)?;
            values.contains(&value).then_some(value)
        }
        _ => Some(value),
    }
}

/// The route's inputs from its `<route>.mock.json` sidecar and per-request `live_json`: a
/// JSON array is the first `aot.inputs` entry; an object's `aot.inputs` keys are typed by the
/// manifest, and its other keys (with `aot.route_state_input`'s entries) are the route's
/// state. Returns `(inputs, state)`.
pub fn route_inputs(
    package: &BuiltinPackage,
    src_root: &Path,
    resolved_rel_stem: &str,
    live_json: &str,
) -> (Map<String, Value>, Map<String, Value>) {
    let aot = package.aot();
    let names: Vec<&str> = aot
        .and_then(|a| a.get("inputs"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let state_input = aot.and_then(|a| a.get("route_state_input")).and_then(Value::as_str);
    let mut inputs = Map::new();
    let mut state = Map::new();
    let mut apply = |val: Value| match val {
        Value::Array(_) => {
            if let Some(first) = names.first() {
                inputs.insert((*first).to_string(), val);
            }
        }
        Value::Object(obj) => {
            for (k, v) in obj {
                if Some(k.as_str()) == state_input {
                    if let Value::Object(entries) = v {
                        state.extend(entries);
                    }
                } else if names.contains(&k.as_str()) {
                    if let Some(v) = typed_input(package, &k, v) {
                        inputs.insert(k, v);
                    }
                } else {
                    state.insert(k, v);
                }
            }
        }
        _ => {}
    };
    let mock_path = src_root.join(format!("{resolved_rel_stem}.mock.json"));
    if let Some(parsed) = std::fs::read_to_string(&mock_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    {
        apply(parsed);
    }
    let live = live_json.trim();
    if !live.is_empty() && live != "{}" {
        if let Ok(parsed) = serde_json::from_str::<Value>(live) {
            apply(parsed);
        }
    }
    if let Some(name) = state_input {
        inputs.insert(name.to_string(), Value::Object(state.clone()));
    }
    (inputs, state)
}

/// Server-JIT compilation for a checked-in route file a package draws.
#[allow(clippy::too_many_arguments)]
pub(super) fn compile_aot_route(
    state: &ServerState,
    route: &str,
    clean_route: &str,
    rel_stem: &str,
    resolved_rel_stem: &str,
    client_cached_lfh: Option<&str>,
    live_user_data_json: &str,
    target_file_path: &Path,
    src_root: &Path,
    source_code: &str,
    source_hash: u64,
    requested_profile: CompilerProfile,
    disk_check_io_ms: f64,
    initial_read_us: u64,
) -> Result<ResolvedLayout, LayoutError> {
    let start_compile = std::time::Instant::now();
    let dist_dir = {
        let p = PathBuf::from(&state.config.routing.dist_dir);
        if p.is_absolute() {
            p
        } else {
            state.project_root.join(p)
        }
    };
    let Some((_, package)) = route_package(target_file_path) else {
        return Err(LayoutError::from(format!(
            "no native view package draws {target_file_path:?}"
        )));
    };
    let (inputs, state_map) =
        route_inputs(package, src_root, resolved_rel_stem, live_user_data_json);

    let mut req = AotRouteRequest::checked_in(target_file_path);
    req.inline_code = Some(source_code.to_string());
    req.inputs = inputs;
    let compiled = compile_checked_in(&state.project_root, src_root, &dist_dir, &req)
        .map_err(|e| LayoutError::from(e.to_string()))?;

    let screen = build_screen(clean_route, DEFAULT_NODE_ID, &compiled, Some(&state_map));
    let pb_bytes = screen
        .serialize()
        .map(|b| b.to_vec())
        .map_err(|e| LayoutError::from(format!("Failed to serialize route UIScreen: {e}")))?;
    let compile_us = start_compile.elapsed().as_micros() as u64;

    let server_lfh = aether_common::lfh(&pb_bytes);
    let (discovered_hash, discovered_url) = crate::jit::engine::resolve_styles_metadata();
    let resolved_css_hash = discovered_hash.unwrap_or_default();
    let global_style_url = discovered_url.unwrap_or_default();

    let state_json_val = Value::Object(state_map);
    let state_bytes = serde_json::to_vec(&state_json_val).unwrap_or_else(|_| b"{}".to_vec());

    let t_transcode = std::time::Instant::now();
    let app_cfg = crate::config::get_cached_app_config();
    let is_route_trusted = app_cfg.is_route_trusted(clean_route);
    let precomputed_artifacts = aether_web_ssr::transcode_upb_screen_view_direct_with_prepass(
        screen.as_view(),
        None,
        clean_route,
        &global_style_url,
        &resolved_css_hash,
        Some(&state_json_val),
        state.mode == "development",
        &*state.atomic_registry.read().unwrap(),
        is_route_trusted,
        &aether_web_ssr::lazy_scroll::SsrRenderOptions::default(),
    )
    .ok()
    .map(|mut art| {
        crate::handlers::layout::apply_route_trust(&mut art, is_route_trusted);
        crate::route_scripts::register(&art.route, &art.route_scripts);
        Arc::new(art)
    });
    let transcode_us = t_transcode.elapsed().as_micros() as u64;

    let mut resp = LayoutResponse::new();
    resp.set_lfh(server_lfh);
    resp.set_styles_hash(&resolved_css_hash);
    resp.set_dynamic_state(&state_bytes);
    resp.set_visual_tree(&pb_bytes);

    let shared_resp = Arc::new(resp);
    // Cache only when per-request dynamic data did not customize the drawing.
    if live_user_data_json.trim().is_empty() || live_user_data_json.trim() == "{}" {
        let entry = Arc::new(CachedScreenEntry {
            route: clean_route.to_string(),
            layout_response: shared_resp.clone(),
            source_type: LayoutSourceType::Tsx,
            precomputed_artifacts,
            diagnostics: Arc::default(),
            compiled_profile: Some(requested_profile),
            source_hash,
            compiled_at: Some(std::time::Instant::now()),
        });
        if let Ok(mut guard) = SCREEN_CACHE.write() {
            let map = guard.get_or_insert_with(HashMap::new);
            map.insert(route.to_string(), entry.clone());
            map.insert(clean_route.to_string(), entry.clone());
            map.insert(rel_stem.to_string(), entry.clone());
            map.insert(resolved_rel_stem.to_string(), entry.clone());
            map.insert(format!("/{}", resolved_rel_stem), entry);
        }
    }

    let mut final_resp = (*shared_resp).clone();
    let stripped_delta =
        apply_lfh_deduplication_and_indexing(&mut final_resp, route, client_cached_lfh, state);
    let total_io_us = ((disk_check_io_ms * 1000.0) as u64) + initial_read_us;

    Ok((
        final_resp,
        LayoutSourceType::Tsx,
        3,
        Some(AOT_ROUTE_TAG.to_string()),
        compile_us,
        transcode_us,
        total_io_us,
        stripped_delta,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{Request, StatusCode};

    fn temp_app_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aether_aot_route_{prefix}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(dir.join("src/charts")).unwrap();
        std::fs::create_dir_all(dir.join("dist")).unwrap();
        dir
    }

    #[test]
    fn route_inputs_follow_the_manifest() {
        let app = temp_app_dir("inputs");
        let src = app.join("src");
        std::fs::write(
            src.join("charts/sales.mock.json"),
            r#"{"data": [1, 2], "width": 480, "height": -5, "theme": "neon",
                "state": {"half": "H1"}, "region": "EU"}"#,
        )
        .unwrap();
        let (_, package) = route_package(Path::new("charts/sales.d3.js")).expect("route package");
        let (inputs, state) = route_inputs(package, &src, "charts/sales", r#"{"theme": "dark"}"#);
        assert_eq!(inputs.get("data"), Some(&serde_json::json!([1, 2])));
        assert_eq!(inputs.get("width"), Some(&serde_json::json!(480)));
        assert_eq!(inputs.get("height"), None, "a non-positive number is dropped");
        assert_eq!(inputs.get("theme"), Some(&serde_json::json!("dark")), "live data wins");
        assert_eq!(state.get("half"), Some(&serde_json::json!("H1")));
        assert_eq!(state.get("region"), Some(&serde_json::json!("EU")));
        assert_eq!(inputs.get("state"), Some(&serde_json::Value::Object(state.clone())));

        let (array_inputs, _) = route_inputs(package, &src, "charts/none", "[3]");
        assert_eq!(array_inputs.get("data"), Some(&serde_json::json!([3])));
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn route_paths_and_stems_are_recognized() {
        assert!(is_aot_route_path(Path::new("src/charts/revenue.d3.js")));
        assert!(!is_aot_route_path(Path::new("src/charts/.d3.js")));
        assert!(!is_aot_route_path(Path::new("src/charts/helper.js")));
        assert!(!is_aot_route_path(Path::new("src/index.tsx")));
        assert_eq!(strip_aot_route_extension("charts/revenue.d3.js"), "charts/revenue");
        assert_eq!(strip_aot_route_extension("charts/revenue"), "charts/revenue");

        let app = temp_app_dir("find");
        let chart = app.join("src/charts/revenue.d3.js");
        std::fs::write(&chart, "svg.append('rect');").unwrap();
        assert_eq!(find_aot_route_source(&app.join("src"), "/charts/revenue"), Some(chart));
        assert_eq!(find_aot_route_source(&app.join("src"), "../secret"), None);
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn strict_provenance_rejects_runtime_traversal_external_outside_src_and_spoofed_code() {
        let app = temp_app_dir("prov");
        let src_dir = app.join("src");
        let dist_dir = app.join("dist");
        let legit = src_dir.join("charts/bar.d3.js");
        let legit_code = "svg.append('rect').attr('width', 40).attr('height', 20);";
        std::fs::write(&legit, legit_code).unwrap();

        let outside = app.join("uploads/evil.d3.js");
        std::fs::create_dir_all(outside.parent().unwrap()).unwrap();
        std::fs::write(&outside, legit_code).unwrap();

        // 1. Verified CheckedInSource inside `src/` succeeds.
        let ok_req = AotRouteRequest::checked_in(&legit);
        let out = compile_checked_in(&app, &src_dir, &dist_dir, &ok_req)
            .expect("checked-in D3 script must compile");
        assert!(out.output.svg.children().len() > 0);

        // 2. Runtime provenance is strictly rejected even when pointing at a valid file.
        let mut runtime_req = AotRouteRequest::checked_in(&legit);
        runtime_req.provenance = ScriptProvenance::Runtime;
        assert!(matches!(
            compile_checked_in(&app, &src_dir, &dist_dir, &runtime_req),
            Err(AotRouteError::UntrustedProvenance(_))
        ));

        // 3. Missing `source_path` is rejected.
        let mut missing_path_req = AotRouteRequest::checked_in(&legit);
        missing_path_req.source_path = None;
        assert!(matches!(
            compile_checked_in(&app, &src_dir, &dist_dir, &missing_path_req),
            Err(AotRouteError::UntrustedProvenance(_))
        ));

        // 4. Parent-directory `..` traversal is rejected.
        let trav_req = AotRouteRequest::checked_in("src/../../etc/passwd");
        assert!(matches!(
            compile_checked_in(&app, &src_dir, &dist_dir, &trav_req),
            Err(AotRouteError::UntrustedProvenance(_))
        ));

        // 5. External URL is rejected.
        let url_req = AotRouteRequest::checked_in("https://evil.example/chart.d3.js");
        assert!(matches!(
            compile_checked_in(&app, &src_dir, &dist_dir, &url_req),
            Err(AotRouteError::UntrustedProvenance(_))
        ));

        // 6. File inside `app_root` but outside `src/` and `dist/` is rejected.
        let outside_req = AotRouteRequest::checked_in(&outside);
        assert!(matches!(
            compile_checked_in(&app, &src_dir, &dist_dir, &outside_req),
            Err(AotRouteError::UntrustedProvenance(_))
        ));

        // 7. Spoofed inline code that differs from checked-in bytes on disk is rejected.
        let mut spoof_req = AotRouteRequest::checked_in(&legit);
        spoof_req.inline_code = Some("svg.append('circle').attr('r', 99);".to_string());
        assert!(matches!(
            compile_checked_in(&app, &src_dir, &dist_dir, &spoof_req),
            Err(AotRouteError::UntrustedProvenance(_))
        ));

        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn concurrent_requests_are_byte_deterministic() {
        let app = temp_app_dir("conc");
        let src_dir = app.join("src");
        let dist_dir = app.join("dist");
        let donut = src_dir.join("charts/donut.d3.js");
        std::fs::write(
            &donut,
            r#"
            const pie = d3.pie().value(d => d.v).sort(null);
            const arc = d3.arc().innerRadius(36).outerRadius(84);
            const g = svg.append("g").attr("transform", `translate(${width / 2},${height / 2})`);
            g.selectAll("path.slice")
              .data(pie(data))
              .join("path")
              .attr("class", "slice")
              .attr("id", d => `slice_${d.data.k}`)
              .attr("d", arc)
              .attr("fill", (d, i) => d3.schemeTableau10[i % 10])
              .attr("aria-label", d => `${d.data.k}: ${d.data.v}`)
              .on("click", (ev, d) => emit("pick", d.data));
            "#,
        )
        .unwrap();

        let mut handles = Vec::new();
        for _ in 0..8 {
            let app_c = app.clone();
            let src_c = src_dir.clone();
            let dist_c = dist_dir.clone();
            let donut_c = donut.clone();
            handles.push(std::thread::spawn(move || {
                let mut req = AotRouteRequest::checked_in(donut_c);
                req.inputs.insert("width".into(), serde_json::json!(240));
                req.inputs.insert("height".into(), serde_json::json!(240));
                req.inputs.insert(
                    "data".into(),
                    serde_json::json!([
                        {"k": "Compute", "v": 45},
                        {"k": "Storage", "v": 30},
                        {"k": "Network", "v": 25}
                    ]),
                );
                let out = compile_checked_in(&app_c, &src_c, &dist_c, &req).unwrap();
                let screen = build_screen("charts/donut", DEFAULT_NODE_ID, &out, None);
                screen.serialize().unwrap().to_vec()
            }));
        }

        let results: Vec<Vec<u8>> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let baseline = &results[0];
        for (idx, bytes) in results.iter().enumerate().skip(1) {
            assert_eq!(bytes, baseline, "worker run {idx} diverged from baseline");
        }
        let parsed = UIScreen::parse(baseline).unwrap();
        assert!(parsed.component_dependencies().is_empty());
        assert!(parsed.script_module().is_empty());
        assert_eq!(parsed.root().r#type(), NodeType::Svg);
        assert_eq!(parsed.root().svg_element().hit_regions().len(), 3);
        assert!(parsed.root().svg_element().hit_regions().get(0).unwrap().polygon().len() >= 12);

        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn compiles_checked_in_route_and_action_response_with_zero_client_js() {
        let _globals = crate::SERVER_GLOBALS_TEST_LOCK.blocking_lock();
        let app = temp_app_dir("e2e");
        std::fs::write(
            app.join("aether_app_config.json"),
            r#"{
              "name": "d3-jit-test",
              "src": "src",
              "dist": "dist",
              "compiler": { "enable_production_jit": true }
            }"#,
        )
        .unwrap();
        let chart_path = app.join("src/charts/quarterly.d3.js");
        std::fs::write(
            &chart_path,
            r##"
            // @aether-d3 width=480 height=280 theme=light
            const x = d3.scaleBand().domain(data.map(d => d.q)).range([40, width - 16]).padding(0.2);
            const y = d3.scaleLinear().domain([0, d3.max(data, d => d.rev) || 100]).nice().range([height - 28, 16]);
            svg.append("g").attr("transform", `translate(0,${height - 28})`).call(d3.axisBottom(x));
            svg.append("g").attr("transform", "translate(40,0)").call(d3.axisLeft(y).ticks(4));
            svg.selectAll("rect.bar")
              .data(data, d => d.q)
              .join("rect")
              .attr("class", "bar")
              .attr("id", d => `bar_${d.q}`)
              .attr("x", d => x(d.q))
              .attr("y", d => y(d.rev))
              .attr("width", x.bandwidth())
              .attr("height", d => y(0) - y(d.rev))
              .attr("fill", "#2563eb")
              .attr("aria-label", d => `${d.q}: $${d.rev}M`)
              .on("click", (ev, d) => emit("selectQuarter", d));
            "##,
        )
        .unwrap();
        std::fs::write(
            app.join("src/charts/quarterly.mock.json"),
            r#"{"data": [{"q": "Q1", "rev": 42}, {"q": "Q2", "rev": 58}]}"#,
        )
        .unwrap();

        let server = crate::Server::builder(&app)
            .mode(crate::Mode::Development)
            .build()
            .expect("build embedded server");

        // 1. Resolve `/charts/quarterly` via the three-tier resolver (`compile_aot_route`).
        let (layout_resp, _src_ty, tier, sub_tier, ..) = crate::jit::resolve_layout_three_tier(
            server.state(),
            "/charts/quarterly",
            None,
            "{}",
            &[],
            None,
            None,
            true,
            None,
        )
        .expect("resolve .d3.js route");
        assert_eq!(tier, 3);
        assert_eq!(sub_tier.as_deref(), Some(AOT_ROUTE_TAG));

        let screen = UIScreen::parse(layout_resp.visual_tree()).expect("parse UIScreen");
        assert!(screen.component_dependencies().is_empty(), "Tier-2 D3 route ships 0 native views");
        assert!(screen.script_module().is_empty(), "Tier-2 D3 route ships 0 route JS");
        assert_eq!(screen.root().r#type(), NodeType::Svg);
        assert_eq!(screen.root().svg_element().view_box(), "0 0 480 280");
        assert_eq!(screen.root().svg_element().hit_regions().len(), 2);
        assert_eq!(screen.root().svg_element().hit_regions().get(0).unwrap().id(), "bar_Q1");

        // 2. Serve SSR HTML over HTTP and verify `<svg` is rendered inline with zero D3 bundle.
        let http_resp = server
            .handle_sync(
                Request::builder()
                    .uri("/charts/quarterly")
                    .header("accept", "text/html")
                    .body(Vec::new())
                    .unwrap(),
            )
            .expect("HTTP GET /charts/quarterly");
        assert_eq!(http_resp.status(), StatusCode::OK);
        let html = String::from_utf8_lossy(http_resp.body());
        assert!(html.contains("<svg"), "SSR HTML must contain inline <svg>: {html}");
        assert!(!html.contains("d3-live.min.mjs"), "SSR HTML must ship 0 KB client D3 bundle");
        assert!(!html.contains("ae-d3-live"), "SSR HTML must not mount Tier-3 custom element");

        // 3. Server-driven reactive dataset refresh via `ActionResponse` (`TreePatches`).
        let mut state_updates = serde_json::Map::new();
        state_updates.insert("fiscalHalf".to_string(), serde_json::json!("H2"));
        let action_resp = server
            .compile_native_view_action_response(
                Path::new("src/charts/quarterly.d3.js"),
                "d3_chart",
                serde_json::json!({
                    "data": [
                        {"q": "Q1", "rev": 42},
                        {"q": "Q2", "rev": 58},
                        {"q": "Q3", "rev": 74},
                        {"q": "Q4", "rev": 91}
                    ],
                    "state": {"fiscalHalf": "H2"},
                    "width": 480,
                    "height": 280,
                    "theme": "light"
                })
                .as_object()
                .cloned()
                .unwrap(),
                Some(&state_updates),
            )
            .expect("compile server-driven ActionResponse");
        assert_eq!(action_resp.tree_patches().patches().len(), 1);
        assert_eq!(action_resp.state_delta().operations().len(), 1);
        let patch0 = action_resp.tree_patches().patches().get(0).unwrap();
        let upd_svg = patch0.update().node();
        assert_eq!(upd_svg.r#type(), NodeType::Svg);
        assert_eq!(upd_svg.svg_element().hit_regions().len(), 4);
        assert_eq!(upd_svg.svg_element().hit_regions().get(3).unwrap().id(), "bar_Q4");

        // Verify `Server::web_patches_json` transcodes the SVG `TreePatches` cleanly for Web +
        // Mobile.
        let web_patch_json = server
            .web_patches_json("/charts/quarterly", &action_resp.tree_patches().to_owned())
            .expect("transcode D3 TreePatches");
        assert!(
            web_patch_json.get("tree_patches_proto").and_then(|v| v.as_str()).is_some(),
            "web_patches_json must include base64 tree_patches_proto: {web_patch_json}"
        );

        let _ = std::fs::remove_dir_all(&app);
    }
}
