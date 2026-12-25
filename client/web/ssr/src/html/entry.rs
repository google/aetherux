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

use super::actions::manifest_action;
use super::commands::extract_single_command_js;
use super::commands::COMMAND_TABLE_MANIFEST_ID;
use super::lfh::compute_upb_screen_lfh;
use super::prepass::compute_upb_screen_node_metrics;
use super::prepass::ScreenPrepassMeta;
use super::proto_util::literal_value_view_to_json;
use super::proto_util::sorted_map_entries;
use super::proto_util::with_zero_copy_screen_view;
use super::route_scripts::{
    generate_route_scripts_with_bindings, generate_route_scripts_with_entity_bindings,
};
use super::visitor::Kind;
use super::visitor::SinglePassVisitor;
use crate::constants::*;
use crate::warn_once;
use crate::CanonicalLayoutArtifacts;
use crate::FrozenAtomicRegistry;

/// `<!--payload-->`, the only way this module writes a slot comment. The
/// payload is passed through [`crate::comment_safe`], so a `--` inside a key
/// or an expression text cannot close the comment early and turn the rest of
/// it into markup. Everything the runtime matches on (ids, dotted state keys,
/// `e_` hashes) contains no `--` and is written unchanged.
#[inline]
/// The message catalog as the page ships it (`__AE_SYSTEM__.messages`): a
/// message that is a single plain literal, `{"tokens":[{"literal":"Hi"}]}`,
/// is written as just its text, `"Hi"`; every other message keeps its AST.
/// The runtime reads both (`i18n_format.ts` `asMessage`), and the two render
/// identically: a lone literal is never bidi-isolated.
pub(in crate::html) fn compact_message_catalog(catalog: serde_json::Value) -> serde_json::Value {
    let serde_json::Value::Object(map) = catalog else {
        return catalog;
    };
    let lone_literal = |msg: &serde_json::Value| -> Option<String> {
        let obj = msg.as_object()?;
        if obj.len() != 1 {
            return None;
        }
        let [token] = obj.get("tokens")?.as_array()?.as_slice() else {
            return None;
        };
        let token = token.as_object()?;
        if token.len() != 1 {
            return None;
        }
        token.get("literal")?.as_str().map(str::to_string)
    };
    serde_json::Value::Object(
        map.into_iter()
            .map(|(k, v)| match lone_literal(&v) {
                Some(text) => (k, serde_json::Value::String(text)),
                None => (k, v),
            })
            .collect(),
    )
}

/// The screen's `initial_state` as a parsed JSON `Value::Object`, keys in sorted order.
///
/// A null seed (`useState(null)`) is kept as JSON `null`: null is a value of
/// the binding language, so `v === null` and `v ?? d` must see it. Only
/// display turns it into nothing (`String(v ?? '')` in the runtime).
pub fn extract_upb_screen_initial_state_value(
    screen: layout_rust_proto::UIScreenView<'_>,
) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for (k, v) in sorted_map_entries(screen.initial_state()) {
        let key = k.to_str().unwrap_or("").to_string();
        map.insert(key, literal_value_view_to_json(v));
    }
    serde_json::Value::Object(map)
}

/// The screen's `initial_state` as a JSON object, keys in sorted order: the
/// proto map iterates in hash order, which differs from process to process, and
/// this string ends up in `dynamic_state`, in the SSR'd HTML and in every
/// content hash taken over them.
pub fn extract_upb_screen_initial_state_json(screen: &layout_rust_proto::UIScreen) -> String {
    serde_json::to_string(&extract_upb_screen_initial_state_value(screen.as_view()))
        .unwrap_or_else(|_| "{}".to_string())
}

pub fn transcode_protobuf_single_pass(
    pb_bytes: &[u8],
    route: &str,
    global_style_url: &str,
    global_css_hash: &str,
    state_json: &str,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
) -> Result<CanonicalLayoutArtifacts, String> {
    transcode_protobuf_direct_single_pass(
        pb_bytes,
        route,
        global_style_url,
        global_css_hash,
        state_json,
        is_development,
        frozen_registry,
    )
}

/// Renders `pb_bytes` as an *untrusted* route. Trust is a property of the
/// route, decided by whoever owns `aether_app_config.json`
/// (`sandbox.trusted_routes`); a caller that has made that decision passes
/// it to [`transcode_protobuf_direct_single_pass_with_trust`]. This form is
/// for tools that never render a trusted route and fails closed.
pub fn transcode_protobuf_direct_single_pass(
    pb_bytes: &[u8],
    route: &str,
    global_style_url: &str,
    global_css_hash: &str,
    state_json: &str,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
) -> Result<CanonicalLayoutArtifacts, String> {
    transcode_protobuf_direct_single_pass_with_trust(
        pb_bytes,
        route,
        global_style_url,
        global_css_hash,
        state_json,
        is_development,
        frozen_registry,
        false,
    )
}

/// [`transcode_protobuf_direct_single_pass`] with the route's trust decision.
/// `is_trusted` is what the server computed from `sandbox.trusted_routes`
/// (`aether_web_ssr::route::is_route_trusted`); the renderer never infers
/// it from the route string or from the layout.
#[allow(clippy::too_many_arguments)]
pub fn transcode_protobuf_direct_single_pass_with_trust(
    pb_bytes: &[u8],
    route: &str,
    global_style_url: &str,
    global_css_hash: &str,
    state_json: &str,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
    is_trusted: bool,
) -> Result<CanonicalLayoutArtifacts, String> {
    transcode_protobuf_direct_single_pass_with_options(
        pb_bytes,
        route,
        global_style_url,
        global_css_hash,
        state_json,
        is_development,
        frozen_registry,
        is_trusted,
        &crate::lazy_scroll::SsrRenderOptions::default(),
    )
}

/// Renders a parsed screen as an *untrusted* route; see
/// [`transcode_protobuf_direct_single_pass`] for why the trust decision is
/// not made here.
pub fn transcode_upb_screen_direct(
    screen: &layout_rust_proto::UIScreen,
    route: &str,
    global_style_url: &str,
    global_css_hash: &str,
    state_json: &str,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
) -> Result<CanonicalLayoutArtifacts, String> {
    transcode_upb_screen_direct_with_trust(
        screen,
        route,
        global_style_url,
        global_css_hash,
        state_json,
        is_development,
        frozen_registry,
        false,
    )
}

/// [`transcode_upb_screen_direct`] with the route's trust decision. Trust
/// changes what the page may do -- whether sandboxed frames keep
/// `allow-same-origin`, and (from the runtime's side) whether route script
/// runs in the main realm -- and is never read out of the layout: a
/// node-carried override would let an untrusted layout escalate its own
/// privileges, and so would the screen's own `screen_id`.
#[allow(clippy::too_many_arguments)]
pub fn transcode_upb_screen_direct_with_trust(
    screen: &layout_rust_proto::UIScreen,
    route: &str,
    global_style_url: &str,
    global_css_hash: &str,
    state_json: &str,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
    is_trusted: bool,
) -> Result<CanonicalLayoutArtifacts, String> {
    transcode_upb_screen_direct_with_options(
        screen,
        route,
        global_style_url,
        global_css_hash,
        state_json,
        is_development,
        frozen_registry,
        is_trusted,
        &crate::lazy_scroll::SsrRenderOptions::default(),
    )
}

/// [`transcode_protobuf_direct_single_pass_with_trust`] with per-request
/// [`crate::lazy_scroll::SsrRenderOptions`] (e.g. a crawler gets every
/// repeater row).
#[allow(clippy::too_many_arguments)]
pub fn transcode_protobuf_direct_single_pass_with_options(
    pb_bytes: &[u8],
    route: &str,
    global_style_url: &str,
    global_css_hash: &str,
    state_json: &str,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
    is_trusted: bool,
    render_options: &crate::lazy_scroll::SsrRenderOptions,
) -> Result<CanonicalLayoutArtifacts, String> {
    let req_state = if state_json.trim().is_empty() || state_json.trim() == "{}" {
        None
    } else {
        serde_json::from_str::<serde_json::Value>(state_json).ok()
    };
    with_zero_copy_screen_view(pb_bytes, |screen_view| {
        transcode_upb_screen_direct_impl(
            screen_view,
            None,
            route,
            global_style_url,
            global_css_hash,
            req_state.as_ref().map(std::borrow::Cow::Borrowed),
            is_development,
            frozen_registry,
            is_trusted,
            render_options,
        )
    })
}

/// [`transcode_protobuf_direct_single_pass_with_options`] accepting a
/// pre-parsed request state `Option<&serde_json::Value>` so callers that
/// already hold parsed JSON skip serializing and re-parsing.
#[allow(clippy::too_many_arguments)]
pub fn transcode_protobuf_direct_single_pass_with_parsed_state(
    pb_bytes: &[u8],
    route: &str,
    global_style_url: &str,
    global_css_hash: &str,
    req_state: Option<&serde_json::Value>,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
    is_trusted: bool,
    render_options: &crate::lazy_scroll::SsrRenderOptions,
) -> Result<CanonicalLayoutArtifacts, String> {
    with_zero_copy_screen_view(pb_bytes, |screen_view| {
        transcode_upb_screen_direct_impl(
            screen_view,
            None,
            route,
            global_style_url,
            global_css_hash,
            req_state.map(std::borrow::Cow::Borrowed),
            is_development,
            frozen_registry,
            is_trusted,
            render_options,
        )
    })
}

/// [`transcode_upb_screen_direct_with_options`] accepting a pre-parsed request
/// state `Option<&serde_json::Value>` so callers that already hold parsed JSON
/// skip serializing and re-parsing.
#[allow(clippy::too_many_arguments)]
pub fn transcode_upb_screen_direct_with_parsed_state(
    screen: &layout_rust_proto::UIScreen,
    route: &str,
    global_style_url: &str,
    global_css_hash: &str,
    req_state: Option<&serde_json::Value>,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
    is_trusted: bool,
    render_options: &crate::lazy_scroll::SsrRenderOptions,
) -> Result<CanonicalLayoutArtifacts, String> {
    transcode_upb_screen_direct_impl(
        screen.as_view(),
        None,
        route,
        global_style_url,
        global_css_hash,
        req_state.map(std::borrow::Cow::Borrowed),
        is_development,
        frozen_registry,
        is_trusted,
        render_options,
    )
}

/// Zero-copy [`layout_rust_proto::UIScreenView`] transcoder accepting optional
/// compiler-populated [`ScreenPrepassMeta`] so SSR runs in a single tree pass
/// without any protobuf serialization, re-parsing, or pre-SSR tree walks.
#[allow(clippy::too_many_arguments)]
pub fn transcode_upb_screen_view_direct_with_prepass(
    screen: layout_rust_proto::UIScreenView<'_>,
    prepass: Option<&ScreenPrepassMeta>,
    route: &str,
    global_style_url: &str,
    global_css_hash: &str,
    req_state: Option<&serde_json::Value>,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
    is_trusted: bool,
    render_options: &crate::lazy_scroll::SsrRenderOptions,
) -> Result<CanonicalLayoutArtifacts, String> {
    transcode_upb_screen_direct_impl(
        screen,
        prepass,
        route,
        global_style_url,
        global_css_hash,
        req_state.map(std::borrow::Cow::Borrowed),
        is_development,
        frozen_registry,
        is_trusted,
        render_options,
    )
}

/// [`transcode_upb_screen_direct_with_trust`] with per-request
/// [`crate::lazy_scroll::SsrRenderOptions`].
#[allow(clippy::too_many_arguments)]
pub fn transcode_upb_screen_direct_with_options(
    screen: &layout_rust_proto::UIScreen,
    route: &str,
    global_style_url: &str,
    global_css_hash: &str,
    state_json: &str,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
    is_trusted: bool,
    render_options: &crate::lazy_scroll::SsrRenderOptions,
) -> Result<CanonicalLayoutArtifacts, String> {
    let req_state = if state_json.trim().is_empty() || state_json.trim() == "{}" {
        None
    } else {
        serde_json::from_str::<serde_json::Value>(state_json).ok().map(std::borrow::Cow::Owned)
    };
    transcode_upb_screen_direct_impl(
        screen.as_view(),
        None,
        route,
        global_style_url,
        global_css_hash,
        req_state,
        is_development,
        frozen_registry,
        is_trusted,
        render_options,
    )
}

#[allow(clippy::too_many_arguments)]
pub(in crate::html) fn transcode_upb_screen_direct_impl(
    screen: layout_rust_proto::UIScreenView<'_>,
    prepass: Option<&ScreenPrepassMeta>,
    route: &str,
    global_style_url: &str,
    global_css_hash: &str,
    req_state: Option<std::borrow::Cow<'_, serde_json::Value>>,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
    is_trusted: bool,
    render_options: &crate::lazy_scroll::SsrRenderOptions,
) -> Result<CanonicalLayoutArtifacts, String> {
    let norm_clean = if route.starts_with('/') { route.to_string() } else { format!("/{}", route) };
    let req_covers_screen_state = match req_state.as_deref() {
        Some(serde_json::Value::Object(req_obj)) => {
            req_obj.len() >= screen.initial_state().len()
                && screen
                    .initial_state()
                    .keys()
                    .all(|k| req_obj.contains_key(k.to_str().unwrap_or("")))
        }
        _ => false,
    };
    let mut state_map = if req_covers_screen_state {
        match req_state {
            Some(std::borrow::Cow::Owned(serde_json::Value::Object(req_obj))) => req_obj,
            Some(std::borrow::Cow::Borrowed(serde_json::Value::Object(req_obj))) => req_obj.clone(),
            _ => serde_json::Map::new(),
        }
    } else {
        let mut map = serde_json::Map::new();
        // Sorted: the proto map iterates in hash order (per process), and this
        // object is the page's `dynamic_state`, embedded in the shell HTML and the
        // canonical JSON that the bundle hashes.
        for (k, v) in sorted_map_entries(screen.initial_state()) {
            let key = k.to_str().unwrap_or("").to_string();
            map.insert(key, literal_value_view_to_json(v));
        }
        match req_state {
            Some(std::borrow::Cow::Owned(serde_json::Value::Object(req_obj))) => {
                for (k, v) in req_obj {
                    map.insert(k, v);
                }
            }
            Some(std::borrow::Cow::Borrowed(serde_json::Value::Object(req_obj))) => {
                for (k, v) in req_obj {
                    map.insert(k.clone(), v.clone());
                }
            }
            _ => {}
        }
        map
    };
    let screen_messages_map =
        std::rc::Rc::new(aether_literal_json::screen_messages_to_map(&screen));
    let _active_messages_guard = if screen_messages_map.is_empty() {
        None
    } else {
        Some(crate::expr::install_active_screen_messages(std::rc::Rc::clone(&screen_messages_map)))
    };
    let messages_json = if screen_messages_map.is_empty() {
        None
    } else {
        let screen_lang = screen.language_tag().to_str().unwrap_or("");
        if !screen_lang.is_empty() {
            state_map.insert(
                "__i18n_screen_locale".to_string(),
                serde_json::Value::String(screen_lang.to_string()),
            );
        }
        serde_json::to_value(&*screen_messages_map)
            .ok()
            .map(|v| compact_message_catalog(v).to_string())
    };
    // Embed slot state (`mcp_apps.<id>.*`), so a `HOST` layout's HTML branch renders.
    super::mcp_apps::seed_slot_state(&screen, &mut state_map);
    let mut state_val = serde_json::Value::Object(state_map);
    if !screen.derived_bindings().is_empty() {
        crate::expr::evaluate_screen_derived_bindings_into_state(&screen, &mut state_val);
    }

    let computed_prepass;
    let active_prepass = match prepass {
        Some(meta) => meta,
        None => {
            computed_prepass = ScreenPrepassMeta::from_screen_view(&screen);
            &computed_prepass
        }
    };

    let mut body_html = String::with_capacity(32 * 1024);
    let mut manifest_entries = std::collections::HashMap::with_capacity(32);
    let mut deferred_fragments = Vec::new();
    let mut page_css = String::with_capacity(4 * 1024);
    let mut has_camera = active_prepass.has_camera_script;
    let mut has_lightbox = active_prepass.has_lightbox_script;

    let mut required_plugins = std::collections::HashSet::new();
    if !is_trusted {
        required_plugins.insert("sandbox".to_string());
    }
    let mut required_components = std::collections::HashSet::new();
    let mut required_assets = std::collections::HashSet::new();

    let root_view = screen.root();

    let mut repeater_vars = std::collections::HashSet::new();
    let mut state_slots = Vec::with_capacity(16);
    let mut repeater_slots = Vec::new();
    let probe_cells: [std::cell::OnceCell<Vec<serde_json::Value>>; 16] =
        std::array::from_fn(|_| std::cell::OnceCell::new());
    let agent_stamps = super::agent_tools::AgentToolStamps::from_screen(&screen, is_trusted);
    let mut icon_symbols = std::collections::BTreeMap::new();
    let mut visitor = SinglePassVisitor {
        html_buf: &mut body_html,
        manifest_entries: &mut manifest_entries,
        deferred_fragments: &mut deferred_fragments,
        page_css_builder: &mut page_css,
        frozen_registry,
        current_route: &norm_clean,
        state_val: Some(&state_val),
        scope_context: None,
        is_development,
        has_camera: &mut has_camera,
        has_lightbox: &mut has_lightbox,
        router_active_path: None,
        is_trusted,
        required_plugins: &mut required_plugins,
        required_components: &mut required_components,
        required_assets: &mut required_assets,
        repeater_vars: &mut repeater_vars,
        current_select_value: None,
        state_slots: &mut state_slots,
        repeater_slots: &mut repeater_slots,
        probe_cells: &probe_cells,
        next_probe_cell: 0,
        in_root_html_buf: true,
        in_repeater_item: false,
        repeater_row_depth: 0,
        render_options: *render_options,
        windowed_repeaters: std::collections::HashMap::new(),
        vertical_scroll_depth: 0,
        scroll_view_depth: 0,
        collapsing_container: None,
        collapsing_scroll: None,
        parent_is_horizontal: false,
        parent_has_non_start_justify: false,
        parent_virtualization_opted_out: false,
        atomic: crate::atomic::AtomicSink::new(is_development),
        class_toggles: &active_prepass.class_toggles,
        referenced_node_ids: &active_prepass.referenced_node_ids,
        scroll_timelines: &active_prepass.scroll_timelines,
        scroll_timelines_used: std::collections::BTreeSet::new(),
        row_recorder: std::cell::RefCell::new(None),
        agent_stamps: &agent_stamps,
        icon_symbols: Some(&mut icon_symbols),
    };
    visitor.visit_node_inplace(&root_view);
    let atomic_sink = std::mem::take(&mut visitor.atomic);
    let timeline_scope = super::scroll_timeline::timeline_scope_css(&std::mem::take(
        &mut visitor.scroll_timelines_used,
    ));
    let mut dynamic_screen_title: Option<String> = None;
    let mut dynamic_screen_description: Option<String> = None;
    if Kind::of(&root_view) == Kind::Screen {
        for b in root_view.state_bindings().iter() {
            let field = aether_style_kv::effective_binding_field(b);
            let k = aether_style_kv::effective_binding_key(b);
            if field == Some(layout_rust_proto::BindingField::NodeTitle)
                && screen.title().is_empty()
            {
                if let Some(ev) = crate::expr::evaluate_proto_expr_value(&b.ast(), Some(&state_val))
                {
                    if !ev.is_empty() {
                        dynamic_screen_title = Some(ev);
                    }
                }
            } else if k == "description" && screen.description().is_empty() {
                if let Some(ev) = crate::expr::evaluate_proto_expr_value(&b.ast(), Some(&state_val))
                {
                    if !ev.is_empty() {
                        dynamic_screen_description = Some(ev);
                    }
                }
            }
        }
    }
    if let Some(obj) = state_val.as_object_mut() {
        obj.remove("__i18n_messages");
        obj.remove("__i18n_screen_locale");
    }

    let root_lfh = compute_upb_screen_lfh(&screen);

    // A resource's `enabledExpr` is a manifest id like every other expression:
    // the rpc plugin evaluates it with `Aether.evalExpr` and never compiles.
    let resource_enabled_ids: Vec<Option<String>> = screen
        .resources()
        .iter()
        .map(|r| {
            if !r.has_enabled_expr() {
                return None;
            }
            let ast = r.enabled_expr();
            let js = crate::expr::proto_ast_to_js_body(&ast);
            if js.is_empty() {
                return None;
            }
            let id =
                crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(&ast));
            manifest_entries.insert(id.clone(), js);
            Some(id)
        })
        .collect();

    let resource_fetch_url_ids: Vec<Option<String>> = screen
        .resources()
        .iter()
        .map(|r| {
            if !r.has_fetch_url_expr() {
                return None;
            }
            let ast = r.fetch_url_expr();
            let js = crate::expr::proto_ast_to_js_body(&ast);
            if js.is_empty() {
                return None;
            }
            let id =
                crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(&ast));
            manifest_entries.insert(id.clone(), js);
            Some(id)
        })
        .collect();

    let mut entity_binding_specs = Vec::new();
    for eb in screen.entity_bindings().iter() {
        let state_key = eb.state_key().to_str().unwrap_or("");
        let entity_type = eb.entity_type().to_str().unwrap_or("");
        if state_key.is_empty()
            || entity_type.is_empty()
            || entity_type.contains(':')
            || !eb.has_entity_id_expr()
        {
            continue;
        }
        let ast = eb.entity_id_expr();
        let js = crate::expr::proto_ast_to_js_body(&ast);
        if js.is_empty() {
            continue;
        }
        let id = crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(&ast));
        manifest_entries.insert(id.clone(), js);
        entity_binding_specs.push(serde_json::json!({
            "stateKey": state_key,
            "entityType": entity_type,
            "idExpr": id,
        }));
    }

    let mut derived_binding_specs: Vec<(String, String)> = Vec::new();
    for db in screen.derived_bindings().iter() {
        let key = db.key().to_str().unwrap_or("").to_string();
        if key.is_empty() || !db.has_expr() {
            continue;
        }
        let ast = db.expr();
        let js = crate::expr::proto_ast_to_js_body(&ast);
        if js.is_empty() {
            continue;
        }
        let id = crate::expr::compute_expression_hash(&format!("derived:{js}"));
        manifest_entries.insert(id.clone(), js);
        derived_binding_specs.push((key, id));
    }

    // `UIScreen.command_table`: each entry becomes an ordinary typed handler
    // (lowered all-or-nothing, like an action's `commands`), and one data entry
    // maps table key -> handler id for `Aether.runCommandsRef`.
    let mut command_table_ids = serde_json::Map::new();
    for (key, list) in screen.command_table().iter() {
        let key = key.to_str().unwrap_or("").to_string();
        let lowered: Option<Vec<String>> =
            list.commands().iter().map(|c| extract_single_command_js(&c)).collect();
        let Some(js) = lowered else {
            warn_once(
                format!("command-table-nolower:{key}"),
                &format!(
                    "⚠️ [Aether Web] command_table entry {key:?} has a command with no web \
                     lowering; the entry is dropped rather than run partially."
                ),
            );
            continue;
        };
        let body = crate::expr::normalize_item_action_expr(&js.join("; "));
        if body.trim().is_empty() {
            continue;
        }
        let id = crate::expr::compute_action_id(crate::expr::ActionSource::Commands, &body);
        manifest_entries.insert(id.clone(), body);
        command_table_ids.insert(key, serde_json::Value::String(id));
    }
    if !command_table_ids.is_empty() {
        manifest_entries.insert(
            COMMAND_TABLE_MANIFEST_ID.to_string(),
            serde_json::Value::Object(command_table_ids).to_string(),
        );
    }

    // Component lifecycles (STATE_SEMANTICS.md §11.1): each scope's guard and
    // actions are manifest entries like any binding and handler, and the
    // table rides inside the root, so an SPA navigation carries it with the
    // markup it belongs to (`client/web/runtime/src/lifecycle.ts`).
    let mut scope_specs = Vec::new();
    for scope in screen.lifecycle_scopes().iter() {
        let guard = if scope.has_guard() {
            let ast = scope.guard();
            let js = crate::expr::proto_ast_to_js_body(&ast);
            let id =
                crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(&ast));
            manifest_entries.insert(id.clone(), js);
            serde_json::Value::String(id)
        } else {
            serde_json::Value::Null
        };
        let mut ids = |actions: &[layout_rust_proto::ActionView<'_>]| -> Vec<String> {
            let mut out = Vec::new();
            for act in actions {
                if let Some(m) = manifest_action(act, is_trusted) {
                    manifest_entries.insert(m.id.clone(), m.body);
                    out.push(m.id);
                }
            }
            out
        };
        let mount: Vec<_> = scope.on_mount().iter().collect();
        let unmount: Vec<_> = scope.on_unmount().iter().collect();
        let teardown: Vec<_> =
            scope.on_unmount().iter().filter(|act| act.commands().is_empty()).collect();
        let (m, u, t) = (ids(&mount), ids(&unmount), ids(&teardown));
        // Reactive effects: each dep a manifest expression, the run and cleanup lists each one
        // action (`null` when a list does not lower or is empty).
        let mut watchers = Vec::new();
        for watch in scope.watchers().iter() {
            let mut deps = Vec::new();
            for dep in watch.deps().iter() {
                let id = crate::expr::compute_expression_hash(
                    &crate::expr::proto_ast_to_expr_string(&dep),
                );
                manifest_entries.insert(id.clone(), crate::expr::proto_ast_to_js_body(&dep));
                deps.push(serde_json::Value::String(id));
            }
            let mut list_id = |trigger: &str,
                               cmds: protobuf::RepeatedView<'_, layout_rust_proto::Command>|
             -> serde_json::Value {
                if cmds.is_empty() {
                    return serde_json::Value::Null;
                }
                let mut action = layout_rust_proto::Action::new();
                action.set_trigger(trigger);
                for cmd in cmds.iter() {
                    action.commands_mut().push(cmd.to_owned());
                }
                match manifest_action(&action.as_view(), is_trusted) {
                    Some(m) => {
                        manifest_entries.insert(m.id.clone(), m.body);
                        serde_json::Value::String(m.id)
                    }
                    None => serde_json::Value::Null,
                }
            };
            let run = list_id("onWatch", watch.commands());
            let cleanup = list_id("onWatchCleanup", watch.on_cleanup());
            watchers.push(serde_json::json!({
                "i": watch.id().to_str().unwrap_or(""),
                "d": deps,
                "r": run,
                "c": cleanup,
            }));
        }
        let mut spec = serde_json::json!({
            "i": scope.id().to_str().unwrap_or(""),
            "d": scope.depth(),
            "g": guard,
            "m": m,
            "u": u,
            "t": t,
        });
        if !watchers.is_empty() {
            spec["w"] = serde_json::Value::Array(watchers);
        }
        scope_specs.push(spec);
    }
    let mut root_tail = String::new();
    if !scope_specs.is_empty() {
        root_tail.push_str(&format!(
            "<script type=\"application/json\" ae-scopes>{}</script>",
            crate::js::json_in_script(
                &serde_json::to_string(&scope_specs).unwrap_or_else(|_| "[]".to_string())
            )
        ));
    }

    // MCP App embeds (`UIScreen.mcp_app_embeds`): their table rides inside
    // `#ae-root`, like the scopes, for the `iframe` plugin's host bridge.
    if let Some(table) =
        super::mcp_apps::embed_table_html(&screen, &mut manifest_entries, is_trusted)
    {
        root_tail.push_str(&table);
        required_plugins.insert("iframe".to_string());
    }

    // Agent tools (`UIScreen.agent_tools`): their table rides inside `#ae-root`
    // too, for the `webmcp` plugin (`super::agent_tools`).
    if let Some(table) = super::agent_tools::tool_table_html(
        &screen,
        &agent_stamps,
        &mut manifest_entries,
        is_trusted,
    ) {
        root_tail.push_str(&table);
        required_plugins.insert("webmcp".to_string());
    }

    // Per-page deduplicated SVG `<symbol>` sprite for all static and branch-bound icons on this
    // route; rides inside `#ae-root` so SPA navigations swap it with the route's markup.
    if !icon_symbols.is_empty() {
        root_tail.push_str(&super::icon::format_icon_sprite_svg(&icon_symbols));
    }

    let script_mod = screen.script_module().to_str().unwrap_or("");
    let route_scripts = generate_route_scripts_with_bindings(
        &manifest_entries,
        &repeater_vars,
        script_mod,
        is_trusted,
        &entity_binding_specs,
        &derived_binding_specs,
        is_development,
    );
    // The closures carry handler text as the compiler printed it, so the
    // page's inline copy guarantees the element's own end whatever a body
    // contains (`js::escape_inline_script`). Correct input is untouched; a
    // rewrite is a defect upstream and is reported.
    if let std::borrow::Cow::Owned(_) = crate::js::escape_inline_script(&route_scripts.page_js) {
        warn_once(
            format!("manifest-inline-hazard:{route}"),
            &format!(
                "[Aether SSR] {route}: the route script contained `</script` or `<!--` raw; its inline copy was broken with a backslash so that the element cannot end early. The handler text that carried it is a compiler defect."
            ),
        );
    }

    let offline_mode_str = match screen.offline_mode() {
        layout_rust_proto::OfflineMode::OfflineEager => "eager",
        layout_rust_proto::OfflineMode::OfflineLazy => "lazy",
        _ => "none",
    };
    let offline_tag = if offline_mode_str != "none" {
        format!(
            "<script id=\"{}\" type=\"application/json\">{}</script>\n  ",
            ID_OFFLINE_MODE,
            crate::js::json_in_script(&serde_json::to_string(offline_mode_str).unwrap_or_default())
        )
    } else {
        "".to_string()
    };

    let resources_tag = if !screen.resources().is_empty() {
        let mut res_list = Vec::new();
        for (i, r) in screen.resources().iter().enumerate() {
            let mut tags = Vec::new();
            for t in r.tags().iter() {
                tags.push(t.to_str().unwrap_or("").to_string());
            }
            let persist_mode: i32 = r.persist_mode().into();
            let mut res_obj = serde_json::json!({
                "id": r.id().to_str().unwrap_or(""),
                "fetchUrl": r.fetch_url().to_str().unwrap_or(""),
                "staleTimeMs": r.stale_time_ms(),
                "revalidateOnFocus": r.revalidate_on_focus(),
                "loadingKey": r.loading_key().to_str().unwrap_or(""),
                "errorKey": r.error_key().to_str().unwrap_or(""),
                "tags": tags,
                "appendKey": r.append_key().to_str().unwrap_or(""),
                "cursorKey": r.cursor_key().to_str().unwrap_or(""),
                "maxRetries": r.max_retries(),
                "retryBackoffMs": r.retry_backoff_ms(),
                "persistMode": persist_mode,
                "enabled": true,
            });
            if let Some(Some(id)) = resource_enabled_ids.get(i) {
                if let Some(map) = res_obj.as_object_mut() {
                    map.insert("enabledExpr".to_string(), serde_json::Value::String(id.clone()));
                }
            }
            if let Some(Some(id)) = resource_fetch_url_ids.get(i) {
                if let Some(map) = res_obj.as_object_mut() {
                    map.insert("fetchUrlExpr".to_string(), serde_json::Value::String(id.clone()));
                }
            }
            // Only an entity-set resource carries a type; a plain resource's
            // body is never normalized into the entity store.
            let entity_type = r.entity_type().to_str().unwrap_or("");
            if !entity_type.is_empty() {
                if let Some(map) = res_obj.as_object_mut() {
                    map.insert(
                        "entityType".to_string(),
                        serde_json::Value::String(entity_type.to_string()),
                    );
                }
            }
            res_list.push(res_obj);
        }
        let res_json = serde_json::to_string(&res_list).unwrap_or_else(|_| "[]".to_string());
        format!(
            "<script id=\"{}\" type=\"application/json\">{}</script>\n  ",
            ID_RESOURCES,
            crate::js::json_in_script(&res_json)
        )
    } else {
        "".to_string()
    };

    let revalidate_seconds = screen.revalidate_seconds();
    let mut manifest_map = serde_json::Map::new();
    manifest_map.insert("lfh".to_string(), serde_json::Value::String(root_lfh.clone()));
    manifest_map.insert("route".to_string(), serde_json::Value::String(norm_clean.clone()));
    if !screen.transition().is_empty() {
        manifest_map.insert(
            "transition".to_string(),
            serde_json::Value::String(screen.transition().to_str().unwrap_or("").to_string()),
        );
    }
    if revalidate_seconds != 0 {
        manifest_map.insert(
            "revalidate_seconds".to_string(),
            serde_json::Value::Number(revalidate_seconds.into()),
        );
    }
    if let Some(ih) =
        frozen_registry.icons.as_ref().map(|b| b.bundle_hash()).filter(|s| !s.is_empty())
    {
        manifest_map
            .insert("icon_bundle_hash".to_string(), serde_json::Value::String(ih.to_string()));
    }
    let lfh_manifest_tag = format!(
        "<script id=\"{}\" type=\"application/json\">{}</script>",
        ID_MANIFEST,
        crate::js::json_in_script(
            &serde_json::to_string(&manifest_map).unwrap_or_else(|_| "{}".to_string())
        )
    );

    let is_embedded = screen.embedded();
    let mut shell_root_html = if is_embedded {
        crate::web::format_aether_embedded_root_with_all_slots(
            &body_html,
            Some(&norm_clean),
            Some(&mut state_slots),
            Some(&mut repeater_slots),
        )
    } else {
        crate::web::format_aether_root_with_all_slots(
            &body_html,
            Some(&norm_clean),
            &mut state_slots,
            &mut repeater_slots,
        )
    };
    append_inside_root_element(&mut shell_root_html, &root_tail);
    if !screen.channels().is_empty() {
        let raw_channels: Vec<String> = screen
            .channels()
            .iter()
            .filter_map(|c| {
                c.to_str().ok().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
            })
            .collect();
        if !raw_channels.is_empty() {
            required_plugins.insert("sse".to_string());
            let has_template = raw_channels.iter().any(|c| c.contains("${"));
            let resolved_channels: Vec<String> =
                raw_channels.iter().map(|c| interpolate_channel_template(c, &state_val)).collect();
            let resolved_joined = crate::escape_html(&resolved_channels.join(","));
            let mut channel_attrs = format!(" {}=\"{}\"", ATTR_CHANNELS, resolved_joined);
            if has_template {
                let raw_joined = crate::escape_html(&raw_channels.join(","));
                channel_attrs.push_str(&format!(" {}=\"{}\"", ATTR_DATA_CHANNELS, raw_joined));
            }
            if let Some(first_tag_end) = shell_root_html.find('>') {
                let first_tag = &shell_root_html[..first_tag_end];
                if !first_tag.contains(ATTR_CHANNELS) {
                    shell_root_html.insert_str(first_tag_end, &channel_attrs);
                    crate::web::shift_slots_after(
                        &mut state_slots,
                        first_tag_end,
                        channel_attrs.len() as isize,
                    );
                    crate::web::shift_repeater_slots_after(
                        &mut repeater_slots,
                        first_tag_end,
                        channel_attrs.len() as isize,
                    );
                }
            }
        }
    }
    let page_title = if !screen.title().is_empty() {
        screen.title().to_str().unwrap_or(&norm_clean).to_string()
    } else if let Some(dyn_title) = dynamic_screen_title {
        dyn_title
    } else {
        norm_clean.clone()
    };

    let mut route_style_urls = Vec::new();
    if has_camera {
        route_style_urls.push("/_aether/styles/aether-camera.css".to_string());
    }
    if has_lightbox {
        route_style_urls.push("/_aether/styles/aether-lightbox.css".to_string());
    }

    // The page's atomic rules first: their `@layer` statement fixes the layer order before
    // any other rule names a layer.
    // Atomic rules the global stylesheet (inlined on a cold start, else cached) already has are
    // not repeated.
    let passthrough_css =
        crate::web::escape_inline_style(screen.css_passthrough().to_str().unwrap_or(""));
    let inlined_css = format!(
        "{}{}{}{}",
        atomic_sink.page_css_excluding(&frozen_registry.global_classes),
        page_css,
        timeline_scope,
        passthrough_css
    );

    let description_str = screen.description().to_str().unwrap_or("");
    let description = if !description_str.trim().is_empty() {
        Some(description_str.trim().to_string())
    } else {
        dynamic_screen_description
    };

    let og_image_str = screen.og_image().to_str().unwrap_or("");
    let og_image =
        if og_image_str.trim().is_empty() { None } else { Some(og_image_str.trim().to_string()) };

    let canonical = Some(norm_clean.clone());

    let mut script_urls = Vec::new();
    if is_trusted {
        for s in screen.script_urls().iter() {
            script_urls.push(s.to_str().unwrap_or("").to_string());
        }
    }
    let script_urls_opt = if !script_urls.is_empty() { Some(script_urls) } else { None };

    // Each `useMedia` on the screen, paired with the text the browser will
    // hand to `matchMedia`. The compiler also shipped a lowered comparison as
    // a fallback, but the web ignores it: `matchMedia` understands the whole
    // media grammar, and the lowering only a subset of it.
    let mut media_queries = Vec::new();
    for mq in screen.media_queries() {
        let key = mq.key().to_str().unwrap_or("");
        let query = mq.query().to_str().unwrap_or("");
        if key.is_empty() || query.is_empty() {
            continue;
        }
        let web_query =
            aether_style_kv::media::web_media_query(query).unwrap_or_else(|| "not all".to_string());
        media_queries.push((key.to_string(), web_query));
    }

    // Live viewport dimensions are a separate cost from media queries, so they
    // are detected separately: a page using `useWindowDimensions` needs them
    // with no media query present, and a media query needs none of them.
    //
    // Detected by scanning the emitted output rather than by walking the tree,
    // the same way `has_feature` recognises `ae-media` and `ae-native-view`.
    // The keys are emitted verbatim wherever they are read -- in a binding
    // expression, in the state blob, or in script -- so a substring test sees
    // every reader, and erring towards emitting costs a page one small script.
    //
    // The route script is the important one and the easiest to forget: a
    // reactive binding does not put its expression in the markup, it compiles
    // into the route script's expression manifest. A scan that covered only the shell would miss
    // every `useWindowDimensions` and leave the dimensions frozen at their
    // initial values with nothing listening for a resize.
    let needs_viewport = [
        shell_root_html.as_str(),
        route_scripts.page_js.as_str(),
        route_scripts.sandbox_js.as_deref().unwrap_or(""),
        script_mod,
    ]
    .iter()
    .any(|hay| hay.contains("viewportWidth") || hay.contains("viewportHeight"));

    let (node_count, tree_depth) = if active_prepass.node_count > 0 || !screen.has_root() {
        (active_prepass.node_count, active_prepass.tree_depth)
    } else {
        compute_upb_screen_node_metrics(&screen)
    };
    let language_tag = aether_common::locale_direction::canonicalize_tag(
        screen.language_tag().to_str().unwrap_or(""),
    );
    let layout_direction = match screen.layout_direction() {
        layout_rust_proto::LayoutDirection::Ltr => Some("ltr".to_string()),
        layout_rust_proto::LayoutDirection::Rtl => Some("rtl".to_string()),
        _ => None,
    };

    Ok(CanonicalLayoutArtifacts {
        route: norm_clean,
        lfh: root_lfh,
        page_title,
        shell_root_html,
        state_slots,
        repeater_slots,
        offline_tag,
        resources_tag,
        lfh_manifest_tag,
        route_scripts,
        deferred_fragments,
        dynamic_state: state_val,
        style_url: global_style_url.to_string(),
        style_hash: if global_css_hash.is_empty() {
            None
        } else {
            Some(global_css_hash.to_string())
        },
        route_style_urls,
        embedded: is_embedded,
        is_trusted,
        description,
        og_image,
        canonical,
        script_urls: script_urls_opt,
        allowed_rpcs: Vec::new(),
        prefetch: None,
        language_tag,
        layout_direction,
        messages_json,
        atomic_rules: atomic_sink.rules().cloned().collect(),
        inlined_css,
        react_native_views: Vec::new(),
        required_plugins,
        required_components: {
            let mut v: Vec<String> = required_components.into_iter().collect();
            v.sort();
            v
        },
        required_assets: {
            let mut v: Vec<String> = required_assets.into_iter().collect();
            v.sort();
            v
        },
        media_queries,
        needs_viewport,
        node_count,
        tree_depth,
        render_cache: Default::default(),
    })
}
fn interpolate_channel_template(raw: &str, state_val: &serde_json::Value) -> String {
    if !raw.contains("${") {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        if let Some(end) = after_open.find('}') {
            let key = after_open[..end].trim();
            if let Some(resolved) = lookup_state_string(state_val, key) {
                out.push_str(&resolved);
            } else {
                out.push_str("${");
                out.push_str(key);
                out.push('}');
            }
            rest = &after_open[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn lookup_state_string(state_val: &serde_json::Value, key: &str) -> Option<String> {
    let val_to_str = |v: &serde_json::Value| -> Option<String> {
        match v {
            serde_json::Value::String(s) if !s.is_empty() => Some(s.clone()),
            serde_json::Value::Number(n) => Some(n.to_string()),
            serde_json::Value::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    };
    if let Some(v) = state_val.get(key) {
        if let Some(s) = val_to_str(v) {
            return Some(s);
        }
    }
    let mut cur = state_val;
    for part in key.split('.') {
        cur = cur.get(part)?;
    }
    val_to_str(cur)
}

fn default_replace_children_true() -> bool {
    true
}

/// A single DOM patch operation transcoded from [`layout_rust_proto::TreePatch`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WebDomPatch {
    pub op: String,
    pub target_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    #[serde(default = "default_replace_children_true")]
    pub replace_children: bool,
}

/// Transcoded web bundle for a [`layout_rust_proto::TreePatches`] delta.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct WebTreePatchBundle {
    pub patches: Vec<WebDomPatch>,
    #[serde(skip)]
    pub route_scripts: super::route_scripts::RouteScripts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandbox_script_url: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub css: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_plugins: Vec<String>,
}

/// Computes the synthetic route script path stem used to register and serve
/// incremental `TreePatches` script deltas without evicting the route's main
/// page script from the route-script registry.
pub fn tree_patch_script_route(route: &str) -> String {
    let stem =
        super::route_scripts::route_script_stem(route).unwrap_or_else(|| "index".to_string());
    format!("/_patches/{stem}")
}

/// Transcodes a serialized [`layout_rust_proto::TreePatches`] protobuf payload
/// into a [`WebTreePatchBundle`].
pub fn transcode_tree_patches_bytes(
    pb_bytes: &[u8],
    route: &str,
    state_json: &str,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
    is_trusted: bool,
) -> Result<WebTreePatchBundle, String> {
    use protobuf::Parse as _;
    let stripped = crate::strip_magic_bytes(pb_bytes);
    let tree_patches = layout_rust_proto::TreePatches::parse(stripped)
        .map_err(|e| format!("Failed to parse TreePatches protobuf: {e:?}"))?;
    transcode_tree_patches(
        &tree_patches,
        route,
        state_json,
        is_development,
        frozen_registry,
        is_trusted,
    )
}

/// Transcodes a [`layout_rust_proto::TreePatches`] message into DOM patch fragments,
/// CSP-safe external route script URLs, and incremental atomic/page CSS.
pub fn transcode_tree_patches(
    tree_patches: &layout_rust_proto::TreePatches,
    route: &str,
    state_json: &str,
    is_development: bool,
    frozen_registry: &FrozenAtomicRegistry,
    is_trusted: bool,
) -> Result<WebTreePatchBundle, String> {
    use layout_rust_proto::tree_patch::OpOneof;

    let norm_clean = if route.starts_with('/') { route.to_string() } else { format!("/{route}") };
    let state_val = if state_json.trim().is_empty() || state_json.trim() == "{}" {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_str::<serde_json::Value>(state_json)
            .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::new()))
    };

    let mut prepass = ScreenPrepassMeta::default();
    for patch in tree_patches.patches() {
        match patch.op() {
            OpOneof::Insert(ins) if ins.has_node() => {
                prepass.observe_node_recursive(&ins.node());
            }
            OpOneof::Update(upd) if upd.has_node() => {
                prepass.observe_node_recursive(&upd.node());
            }
            _ => {}
        }
    }

    let mut manifest_entries = std::collections::HashMap::with_capacity(16);
    let mut deferred_fragments = Vec::new();
    let mut page_css = String::new();
    let mut has_camera = prepass.has_camera_script;
    let mut has_lightbox = prepass.has_lightbox_script;
    let mut required_plugins = std::collections::HashSet::new();
    if !is_trusted {
        required_plugins.insert("sandbox".to_string());
    }
    let mut required_components = std::collections::HashSet::new();
    let mut required_assets = std::collections::HashSet::new();
    let mut repeater_vars = std::collections::HashSet::new();
    let mut state_slots = Vec::new();
    let mut repeater_slots = Vec::new();
    let probe_cells: [std::cell::OnceCell<Vec<serde_json::Value>>; 16] =
        std::array::from_fn(|_| std::cell::OnceCell::new());
    let mut atomic = crate::atomic::AtomicSink::new(is_development);

    let render_options = crate::lazy_scroll::SsrRenderOptions {
        emit_all_node_ids: true,
        ..crate::lazy_scroll::SsrRenderOptions::default()
    };

    // A patch carries nodes, not the screen's tools: no declarative stamps.
    let agent_stamps = super::agent_tools::AgentToolStamps::default();
    let mut render_node = |node_view: layout_rust_proto::UINodeView<'_>| -> String {
        let mut html_buf = String::with_capacity(512);
        let mut visitor = SinglePassVisitor {
            html_buf: &mut html_buf,
            manifest_entries: &mut manifest_entries,
            deferred_fragments: &mut deferred_fragments,
            page_css_builder: &mut page_css,
            frozen_registry,
            current_route: &norm_clean,
            state_val: Some(&state_val),
            scope_context: None,
            is_development,
            has_camera: &mut has_camera,
            has_lightbox: &mut has_lightbox,
            router_active_path: None,
            is_trusted,
            required_plugins: &mut required_plugins,
            required_components: &mut required_components,
            required_assets: &mut required_assets,
            repeater_vars: &mut repeater_vars,
            current_select_value: None,
            state_slots: &mut state_slots,
            repeater_slots: &mut repeater_slots,
            probe_cells: &probe_cells,
            next_probe_cell: 0,
            in_root_html_buf: true,
            in_repeater_item: false,
            repeater_row_depth: 0,
            render_options,
            windowed_repeaters: std::collections::HashMap::new(),
            vertical_scroll_depth: 0,
            scroll_view_depth: 0,
            collapsing_container: None,
            collapsing_scroll: None,
            parent_is_horizontal: false,
            parent_has_non_start_justify: false,
            parent_virtualization_opted_out: false,
            atomic: std::mem::replace(&mut atomic, crate::atomic::AtomicSink::new(is_development)),
            class_toggles: &prepass.class_toggles,
            referenced_node_ids: &prepass.referenced_node_ids,
            scroll_timelines: &prepass.scroll_timelines,
            scroll_timelines_used: std::collections::BTreeSet::new(),
            row_recorder: std::cell::RefCell::new(None),
            agent_stamps: &agent_stamps,
            icon_symbols: None,
        };
        visitor.visit_node_inplace(&node_view);
        atomic =
            std::mem::replace(&mut visitor.atomic, crate::atomic::AtomicSink::new(is_development));
        html_buf
    };

    let mut out_patches = Vec::with_capacity(tree_patches.patches().len());
    for patch in tree_patches.patches() {
        match patch.op() {
            OpOneof::Insert(ins) => {
                if !ins.has_node() {
                    continue;
                }
                let parent_id = ins.parent_id().to_str().unwrap_or("").to_string();
                let html = render_node(ins.node());
                out_patches.push(WebDomPatch {
                    op: "insert".to_string(),
                    target_id: parent_id,
                    index: Some(ins.index()),
                    html: Some(html),
                    replace_children: true,
                });
            }
            OpOneof::Update(upd) => {
                if !upd.has_node() {
                    continue;
                }
                let node_id = upd.node_id().to_str().unwrap_or("").to_string();
                let raw_node = upd.node();
                let replace_children = upd.replace_children()
                    || (raw_node.r#type() == layout_rust_proto::NodeType::Each
                        && raw_node.has_repeater());
                let html = if !replace_children || (raw_node.id().is_empty() && !node_id.is_empty())
                {
                    let mut owned = raw_node.to_owned();
                    if owned.id().is_empty() && !node_id.is_empty() {
                        owned.set_id(node_id.as_str());
                    }
                    if !replace_children {
                        owned.children_mut().clear();
                    }
                    render_node(owned.as_view())
                } else {
                    render_node(raw_node)
                };
                out_patches.push(WebDomPatch {
                    op: "update".to_string(),
                    target_id: node_id,
                    index: None,
                    html: Some(html),
                    replace_children,
                });
            }
            OpOneof::Remove(rem) => {
                let node_id = rem.node_id().to_str().unwrap_or("").to_string();
                out_patches.push(WebDomPatch {
                    op: "remove".to_string(),
                    target_id: node_id,
                    index: None,
                    html: None,
                    replace_children: true,
                });
            }
            _ => {}
        }
    }

    let route_scripts = generate_route_scripts_with_entity_bindings(
        &manifest_entries,
        &repeater_vars,
        "",
        is_trusted,
        &[],
        is_development,
    );
    let patch_route = tree_patch_script_route(&norm_clean);
    let script_url = route_scripts
        .page_path(&patch_route)
        .map(|p| format!("{}{}", super::route_scripts::ROUTE_SCRIPTS_URL_PREFIX, p));
    let sandbox_script_url = route_scripts
        .sandbox_path(&patch_route)
        .map(|p| format!("{}{}", super::route_scripts::ROUTE_SCRIPTS_URL_PREFIX, p));
    let css = format!("{}{}", atomic.page_css_excluding(&frozen_registry.global_classes), page_css);
    let mut plugins: Vec<String> = required_plugins.into_iter().collect();
    plugins.sort();

    Ok(WebTreePatchBundle {
        patches: out_patches,
        route_scripts,
        script_url,
        sandbox_script_url,
        css,
        required_plugins: plugins,
    })
}

/// Inserts root-scoped tables and sprites immediately before the closing tag of `#ae-root`
/// (or the embedded `.ae-layout-root` container) so SPA navigations that swap `#ae-root`
/// always carry them along even when the screen's own root node rendered `<main>...</main>`.
fn append_inside_root_element(root_html: &mut String, tail: &str) {
    if tail.is_empty() {
        return;
    }
    let trimmed_end = root_html.trim_end().len();
    if let Some(close_start) = root_html[..trimmed_end].rfind("</") {
        let close_tag = &root_html[close_start..trimmed_end];
        if close_tag.ends_with('>') && !close_tag[2..].contains('<') {
            root_html.insert_str(close_start, tail);
            return;
        }
    }
    root_html.push_str(tail);
}
