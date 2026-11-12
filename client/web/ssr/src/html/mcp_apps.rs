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

//! MCP App embeds (`UIScreen.mcp_app_embeds`, `<McpApp>`) on the web.
//!
//! The SSR renders each embed's slot node as an empty, sandboxed frame shell
//! (`visitor/components/embed.rs`) and hands the runtime everything it needs to
//! resolve and bridge the embed (`client/web/runtime/src/mcp_app_host.ts`, run
//! by the `iframe` plugin) as one JSON table inside the root, like the
//! lifecycle scopes:
//!
//! ```text
//! <script type="application/json" data-ae-mcp-apps>[{
//!   "i": embed id,
//!   "s": server name ("" = routed by the resolver),
//!   "u": literal `ui://` URI | null,
//!   "ue": manifest id of `resource_uri_expr` | null,
//!   "in": manifest id of `input_expr` | null,
//!   "re": manifest id of `result_expr` | null,
//!   "tr": manifest id of `tool_call_result_expr` | null,
//!   "dm": "inline" | "pip" | "fullscreen",
//!   "a": {trigger: manifest action id}
//! }]</script>
//! ```
//!
//! Every expression and action is an ordinary manifest entry, so an untrusted
//! route's script handlers stay in its sandbox like any other handler, and no
//! program text ever reaches the table.
//!
//! The web always renders an embed as HTML (an Aether `.pb` resource arrives as
//! the server's HTML transcode), so the SSR seeds `mcp_apps.<id>.format =
//! "html"` and `mcp_apps.<id>.status = "loading"` into the page state: the
//! `HTML_CONTENT` child of a `HOST` layout passes its guard from the first
//! paint, and the `AETHER_CONTENT` child is never rendered on the web.

use super::actions::manifest_action;

/// The attribute that marks a frame as the slot of an embed, valued with the
/// embed id. Read by `client/web/runtime/src/mcp_app_host.ts`.
pub(crate) const ATTR_MCP_APP: &str = "data-ae-mcp-app";

/// The attribute on the JSON table of a screen's embeds.
pub(crate) const ATTR_MCP_APPS_TABLE: &str = "data-ae-mcp-apps";

/// The reserved, runtime-owned state prefix of embed slot state.
pub(crate) const MCP_APPS_STATE_PREFIX: &str = "mcp_apps.";

/// The frame's height before the app reports its own
/// (`ui/notifications/size-changed`): the HTML default for an `<iframe>`,
/// written out so the layout cannot shift if a stylesheet resets it.
pub(crate) const MCP_APP_PLACEHOLDER_HEIGHT_PX: u32 = 150;

/// The only sandbox an embed frame ever gets, trusted or not: scripts, an
/// opaque origin (never `allow-same-origin`), no forms, popups or top
/// navigation.
pub(crate) const MCP_APP_SANDBOX: &str = "allow-scripts";

/// Whether `id` is a valid embed id (`[A-Za-z0-9_-]+`), so `mcp_apps.<id>.` is
/// one state-key segment and the id is safe in an attribute and a selector.
pub(crate) fn is_valid_embed_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The embed a node renders, when it is an embed's frame: a `SOLE` or
/// `HTML_CONTENT` slot with a valid embed id.
pub(crate) fn frame_embed_id<'n>(node: &layout_rust_proto::UINodeView<'n>) -> Option<&'n str> {
    if !node.has_mcp_app_slot() {
        return None;
    }
    let slot = node.mcp_app_slot();
    match slot.role() {
        layout_rust_proto::McpAppSlotRole::Sole
        | layout_rust_proto::McpAppSlotRole::HtmlContent => {}
        _ => return None,
    }
    slot.embed_id().to_str().ok().filter(|id| is_valid_embed_id(id))
}

/// Whether the web never renders `node`: the `AETHER_CONTENT` branch of an
/// unknown-format embed (the web mounts the HTML branch for every format).
pub(crate) fn is_pruned_on_web(node: &layout_rust_proto::UINodeView<'_>) -> bool {
    node.has_mcp_app_slot()
        && node.mcp_app_slot().role() == layout_rust_proto::McpAppSlotRole::AetherContent
}

/// Seeds the slot state of every embed into the page state (only keys the
/// request did not already carry): `status = "loading"`, `format = "html"`.
pub(crate) fn seed_slot_state(
    screen: &layout_rust_proto::UIScreenView<'_>,
    state: &mut serde_json::Map<String, serde_json::Value>,
) {
    for embed in screen.mcp_app_embeds().iter() {
        let id = embed.id().to_str().unwrap_or("");
        if !is_valid_embed_id(id) {
            continue;
        }
        for (field, value) in [("status", "loading"), ("format", "html")] {
            state
                .entry(format!("{MCP_APPS_STATE_PREFIX}{id}.{field}"))
                .or_insert_with(|| serde_json::Value::String(value.to_string()));
        }
    }
}

/// The manifest id of an expression (added to `manifest_entries`), or null
/// when it is absent or does not lower.
fn expr_id(
    manifest_entries: &mut std::collections::HashMap<String, String>,
    present: bool,
    ast: crate::ProtoExprView<'_>,
) -> serde_json::Value {
    if !present {
        return serde_json::Value::Null;
    }
    let js = crate::expr::proto_ast_to_js_body(&ast);
    if js.is_empty() {
        return serde_json::Value::Null;
    }
    let id = crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(&ast));
    manifest_entries.insert(id.clone(), js);
    serde_json::Value::String(id)
}

fn display_mode_name(mode: layout_rust_proto::McpAppDisplayMode) -> &'static str {
    match mode {
        layout_rust_proto::McpAppDisplayMode::Pip => "pip",
        layout_rust_proto::McpAppDisplayMode::Fullscreen => "fullscreen",
        _ => "inline",
    }
}

/// The `<script>` holding the JSON table of the screen's embeds (see the module docs), with every
/// expression and action added to `manifest_entries`; `None` when the screen
/// has no valid embed. Embeds with an invalid id or no URI are skipped.
pub(crate) fn embed_table_html(
    screen: &layout_rust_proto::UIScreenView<'_>,
    manifest_entries: &mut std::collections::HashMap<String, String>,
    is_trusted: bool,
) -> Option<String> {
    let mut specs = Vec::new();
    for embed in screen.mcp_app_embeds().iter() {
        let id = embed.id().to_str().unwrap_or("");
        if !is_valid_embed_id(id) {
            continue;
        }
        let uri_expr =
            expr_id(manifest_entries, embed.has_resource_uri_expr(), embed.resource_uri_expr());
        let uri = embed.resource_uri().to_str().unwrap_or("");
        if uri.is_empty() && uri_expr.is_null() {
            continue;
        }
        let spec = serde_json::json!({
            "i": id,
            "s": embed.server().to_str().unwrap_or(""),
            "u": if uri.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(uri.to_string()) },
            "ue": uri_expr,
            "in": expr_id(manifest_entries, embed.has_input_expr(), embed.input_expr()),
            "re": expr_id(manifest_entries, embed.has_result_expr(), embed.result_expr()),
            "tr": expr_id(manifest_entries, embed.has_tool_call_result_expr(), embed.tool_call_result_expr()),
            "dm": display_mode_name(embed.display_mode()),
        });
        specs.push(spec);
        let mut actions = serde_json::Map::new();
        for act in embed.actions().iter() {
            let trigger = act.trigger().to_str().unwrap_or("");
            // The first action per trigger wins, as on a node; unknown
            // triggers are kept (the runtime ignores what it never fires).
            if trigger.is_empty() || actions.contains_key(trigger) {
                continue;
            }
            if let Some(m) = manifest_action(&act, is_trusted) {
                manifest_entries.insert(m.id.clone(), m.body);
                actions.insert(trigger.to_string(), serde_json::Value::String(m.id));
            }
        }
        if let Some(last) = specs.last_mut() {
            last["a"] = serde_json::Value::Object(actions);
        }
    }
    if specs.is_empty() {
        return None;
    }
    let json = serde_json::to_string(&specs).ok()?;
    Some(format!(
        "<script type=\"application/json\" {ATTR_MCP_APPS_TABLE}>{}</script>",
        crate::js::json_in_script(&json)
    ))
}
