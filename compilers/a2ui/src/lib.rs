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

//! A2UI v1.0 -> Aether compiler.
//!
//! Compiles an A2UI v1.0 agent-to-renderer message stream (JSONL, a JSON
//! array, a single message, or a `{"messages": [...]}` file) into an Aether
//! `UIScreen`, so any A2UI agent renders natively on Android (Compose), iOS
//! (SwiftUI) and the web (SSR + runtime) through Aether's existing clients.
//!
//! # Pipeline (single pass, zero copy, one arena)
//!
//! 1. [`json`]: the input is scanned once into a flat, preallocated tape. Strings are borrowed from
//!    the source; only escaped strings are decoded, once, into one side buffer.
//! 2. [`model`]: the tape is folded into surfaces -- a borrowed adjacency list of components and a
//!    flattened data model. Nothing is copied.
//! 3. [`lower`] / [`controls`]: each surface is walked from `root`, writing every `UINode`,
//!    `StateBinding`, CEL `Expr` and `Command` directly into the `UIScreen`'s upb arena with
//!    `push_default()` / `*_mut()`. No intermediate tree, no standalone message built and copied
//!    in.
//!
//! [`session::Session`] layers streaming on top: it re-lowers the surface as
//! messages arrive and diffs the result into `TreePatches` + `StateDelta`.
//!
//! See `README.md` for the full A2UI -> `layout.proto` mapping.

#![deny(unsafe_code)]

pub mod action;
pub mod catalog;
pub mod controls;
pub mod data;
pub mod diag;
pub mod diff;
pub mod expr;
pub mod express;
pub mod ffi;
pub mod json;
pub mod lower;
pub mod markdown;
pub mod model;
pub mod session;

use aether_common::DiagnosticSink;
use layout_rust_proto::{NodeType, StackDirection, UIScreen};

pub use action::{
    action_message, action_message_at, action_message_with_catalogs,
    action_message_with_catalogs_at, capabilities_message, error_messages, function_error_message,
    normalize_route, ActionEnvelope,
};
pub use catalog::{
    basic_function_spec, discover_native_views_catalog, is_aether_native_views_catalog_id,
    is_basic_catalog_id, is_basic_component, is_component_name, is_minimal_catalog_id,
    refresh_native_views_catalog, write_native_views_catalog, AllowedCallers, CatalogRegistry,
    CatalogSchema, ComponentSpec, FunctionSpec, MemberKind, PropType,
    AETHER_NATIVE_VIEWS_CATALOG_PATH, AETHER_NATIVE_VIEWS_CATALOG_URI, BASIC_CATALOG_COMPONENTS,
    COMPILER_CATALOG_GENERATOR, MINIMAL_CATALOG_COMPONENTS, MINIMAL_CATALOG_ID,
    MINIMAL_CATALOG_ID_V0_9, PACKAGES_CATALOG_GENERATOR,
};
pub use controls::{
    PARAM_CALL_AGENT_FUNCTION, PARAM_CATALOG_IDS, PARAM_DATA_MODEL, PARAM_EVENT,
    PARAM_FUNCTION_CALL_ID, PARAM_FUNCTION_CATALOG_ID, PARAM_ROUTE, PARAM_SOURCE, PARAM_SURFACE,
    PARAM_USER_MESSAGE, PARAM_VERSION,
};
pub use diag::Code;
pub use express::{
    compile_express_to_a2ui_json, compile_express_to_a2ui_jsonl, count_express_loc,
    decompile_a2ui_json_to_express, decompile_doc_to_express, is_express_source,
};
pub use ffi::*;
pub use model::{
    is_supported_version, is_v09_version, BASIC_CATALOG_ID, BASIC_CATALOG_ID_V0_9,
    PROTOCOL_VERSION, PROTOCOL_VERSION_V0_9, PROTOCOL_VERSION_V0_9_1,
};

/// File extensions of A2UI route sources.
pub const A2UI_EXTENSIONS: [&str; 3] = [".a2ui.json", ".a2ui.jsonl", ".a2ui"];

/// The app endpoint `action.event`s post to. One URL serves every surface:
/// each action carries `__a2ui_route` and `__a2ui_surface`, so the app can
/// dispatch to the right agent.
pub const ACTION_URL: &str = "/api/a2ui";

/// The action URL for an app whose `sandbox.allowed_rpc` is `allowed_rpc`:
/// [`ACTION_URL`] when the allowlist admits it (exactly or by pattern, as the
/// clients check it), else `None`, leaving events unwired. Listing the
/// endpoint is what opts an app in, so no A2UI-specific config is needed.
pub fn action_url_for(allowed_rpc: &[String]) -> Option<&'static str> {
    aether_common::route::is_rpc_allowed(ACTION_URL, allowed_rpc).then_some(ACTION_URL)
}

/// Node ids of the screen chrome every compiled surface sits in.
pub const SCREEN_ROOT_ID: &str = "a2ui-screen";
pub const SCREEN_CONTENT_ID: &str = "a2ui-content";

/// What a compile varies by.
#[derive(Clone, Copy, Debug)]
pub struct CompileOptions<'a> {
    /// Source name for diagnostics.
    pub file: &'a str,
    /// The canonical route the screen is served at (`/restaurants`). Becomes
    /// `UIScreen.screen_id` and the target actions reload.
    pub route: &'a str,
    /// Where `action.event`s are posted: an app-owned endpoint that forwards
    /// them to the agent. Aether apps use [`action_url_for`]. `None` (a static
    /// surface with no agent behind it): events are not wired, and a note
    /// says so.
    pub action_url: Option<&'a str>,
    /// State-key prefix for the data model. `None`: `sandbox.a2ui.<surface>`
    /// (`sandbox.` is the namespace an untrusted route may write and a server
    /// response may patch, and it is purged when the user navigates away).
    pub state_prefix: Option<&'a str>,
    /// Lower only this surface (default: every surface, in creation order).
    pub surface_id: Option<&'a str>,
    /// After an action succeeds, replace-navigate to `route` so the client
    /// fetches the surface the agent answered with.
    pub reload_on_action: bool,
    /// `UIScreen.title` (default: the first surface id).
    pub title: Option<&'a str>,
    /// Optional `endpoints` configuration from `aether_app_config.json` used
    /// to stamp transport, origin, timeout, and auth onto `ServerActionParams`.
    pub endpoints: Option<&'a aether_common::endpoints::EndpointsConfig>,
    /// Strict mode (`true`): using a component not declared in the surface's
    /// `createSurface.catalogId` is a compile error (`error[A2UI1011]`).
    /// Permissive mode (`false`, default): rescues components that match a
    /// registered Aether native view with `warning[A2UI1011]`.
    pub strict: bool,
    /// Optional base directory for resolving relative `catalogId` file paths
    /// and `dist/a2ui/catalog.json`.
    pub base_dir: Option<&'a std::path::Path>,
    /// Optional pre-loaded custom catalogs keyed by `catalogId`.
    pub catalogs: Option<&'a catalog::CatalogRegistry>,
}

impl Default for CompileOptions<'_> {
    fn default() -> Self {
        Self {
            file: "surface.a2ui.json",
            route: "/",
            action_url: None,
            state_prefix: None,
            surface_id: None,
            reload_on_action: true,
            title: None,
            endpoints: None,
            strict: false,
            base_dir: None,
            catalogs: None,
        }
    }
}

/// Whether `path` names an A2UI route source.
pub fn is_a2ui_source(path: &str) -> bool {
    A2UI_EXTENSIONS.iter().any(|ext| path.ends_with(ext))
}

/// A route stem with any A2UI extension removed (`restaurants.a2ui.json` ->
/// `restaurants`).
pub fn strip_a2ui_extension(path: &str) -> &str {
    for ext in A2UI_EXTENSIONS {
        if let Some(stem) = path.strip_suffix(ext) {
            return stem;
        }
    }
    path
}

/// The default state prefix for surface `surface_id`.
pub fn default_state_prefix(surface_id: &str) -> String {
    let mut out = String::with_capacity(12 + surface_id.len());
    out.push_str("sandbox.a2ui.");
    for c in surface_id.chars() {
        out.push(if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' });
    }
    out
}

/// Compiles A2UI v1.0 messages (JSON, JSONL, or A2UI Express `.a2ui` DSL) into
/// a `UIScreen`. Returns `None` only when the input cannot be parsed; protocol
/// problems are reported to `sink` and the screen holds whatever could be
/// lowered (an empty content stack when no surface has a `root` yet, which is
/// a valid state mid-stream).
pub fn compile(
    src: &str,
    opts: &CompileOptions<'_>,
    sink: &mut DiagnosticSink,
) -> Option<UIScreen> {
    let owned_json;
    let effective_src = if express::is_express_source(src, opts.file) {
        match express::compile_express_to_a2ui_json(src) {
            Ok(json_str) => {
                owned_json = json_str;
                owned_json.as_str()
            }
            Err(errs) => {
                for err in errs {
                    diag::error(sink, Code::InvalidJson, opts.file, &err);
                }
                return None;
            }
        }
    } else {
        src
    };
    let doc = match json::Doc::parse(effective_src) {
        Ok(doc) => doc,
        Err(e) => {
            let (line, col) = e.line_col(effective_src);
            diag::error(
                sink,
                Code::InvalidJson,
                opts.file,
                &format!("{} at line {line}, column {col}", e.message),
            );
            return None;
        }
    };
    let msgs = model::messages(&doc);
    let mut surfaces = model::Surfaces::default();
    model::fold(&msgs, &mut surfaces, sink, opts.file);
    Some(lower_surfaces(&surfaces, opts, sink))
}

/// Lowers already-folded surfaces (the second half of [`compile`]).
pub fn lower_surfaces(
    surfaces: &model::Surfaces<'_>,
    opts: &CompileOptions<'_>,
    sink: &mut DiagnosticSink,
) -> UIScreen {
    let selected: Vec<&model::Surface<'_>> = surfaces
        .surfaces
        .iter()
        .filter(|s| opts.surface_id.map_or(true, |id| id == s.id))
        .collect();
    let mut screen = UIScreen::new();
    screen.set_screen_id(opts.route);
    let theme_title = selected
        .first()
        .and_then(|s| s.theme)
        .and_then(|t| t.get("agentDisplayName"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());
    screen.set_title(
        opts.title.or(theme_title).or_else(|| selected.first().map(|s| s.id)).unwrap_or("A2UI"),
    );
    // Agent-driven content: revalidate on every navigation.
    screen.set_revalidate_seconds(-1);
    let multi = selected.len() > 1;
    let mut seeds: Vec<(String, layout_rust_proto::LiteralValue)> = Vec::new();
    {
        let mut root = screen.root_mut();
        root.set_id(SCREEN_ROOT_ID);
        root.set_type(NodeType::Stack);
        {
            let mut ls = root.layout_style_mut();
            ls.set_direction(StackDirection::Vertical);
            ls.width_mut().set_percentage(1.0);
        }
        let mut root_kids = root.children_mut();
        let mut content = root_kids.push_default();
        content.set_id(SCREEN_CONTENT_ID);
        content.set_type(NodeType::Stack);
        {
            let mut ls = content.layout_style_mut();
            ls.set_direction(StackDirection::Vertical);
            ls.width_mut().set_percentage(1.0);
            ls.max_width_mut().set_dp(840.0);
            ls.set_align_self(layout_rust_proto::CssAlign::Center);
            ls.gap_mut().set_dp(lower::SPACE_LG);
            lower::set_insets(&mut ls.padding_mut(), lower::SPACE_LG);
        }
        if selected.iter().all(|s| s.component("root").is_none()) {
            diag::warning(
                sink,
                Code::MissingRoot,
                opts.file,
                "no surface defines a 'root' component yet; the screen is empty",
            );
        }
        for surface in &selected {
            let prefix = match opts.state_prefix {
                Some(p) if !multi => p.to_string(),
                Some(p) => format!(
                    "{p}.{}",
                    default_state_prefix(surface.id).trim_start_matches("sandbox.a2ui.")
                ),
                None => default_state_prefix(surface.id),
            };
            let id_prefix = if multi { format!("{}/", surface.id) } else { String::new() };
            for (k, v) in surface.data.iter() {
                let mut lit = data::literal(v);
                for p in surface.data.patches_for(k) {
                    data::apply_list_patch(&mut lit, &p.segments, p.value);
                }
                seeds.push((expr::state_key(&prefix, k), lit));
            }
            if let Some(theme) = surface.theme {
                for (k, v) in theme.members() {
                    let rel = format!("__theme.{}", data::key_segment(k));
                    seeds.push((expr::state_key(&prefix, &rel), data::literal(v)));
                }
            }
            let active_catalog = match catalog::resolve_surface_catalog(surface.catalog_id, opts) {
                Ok(cat) => cat,
                Err(reason) => {
                    let cat_name = surface.catalog_id.unwrap_or("");
                    let msg = format!(
                        "catalog '{cat_name}' is not the v1.0 basic catalog or a resolved custom catalog ({reason}); only basic catalog components are lowered"
                    );
                    if opts.strict {
                        diag::error(sink, Code::UnknownCatalog, opts.file, &msg);
                    } else {
                        diag::warning(sink, Code::UnknownCatalog, opts.file, &msg);
                    }
                    catalog::CatalogSchema::basic()
                }
            };
            if surface.component("root").is_none() {
                continue;
            }
            let mut em =
                lower::Emitter::new(surface, opts, sink, prefix, id_prefix, active_catalog);
            em.emit_child(&mut content, "root");
            seeds.append(&mut em.extra_state);
        }
    }
    for (k, v) in seeds {
        screen.initial_state_mut().insert(k.as_str(), v);
    }
    screen
}

#[cfg(test)]
mod tests;
