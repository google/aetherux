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

//! Per-route build products: install-time seeds, style linking, wire bytes, resource conflicts,
//! the incremental build cache and the docs manifest.

use super::*;

/// Fast, zero-dependency FNV-1a 32-bit hash function (8 lowercase hex characters).
pub(super) fn hash_bytes(data: &[u8]) -> String {
    aether_common::fnv1a_32_hex(data)
}

/// The native platforms that get an install-time seed and a mobile bundle.
const NATIVE_SEED_PLATFORMS: [&str; 3] = ["android", "ios", "macos"];

/// Builds one platform's install-time seed from the files the server sends
/// native clients: `<styles_dir>/styles.latest.pb` and
/// `_aether/styles/tokens.<platform>.latest.pb`. Each embeds its own hash
/// (`styles_hash`, `token_hash`), so the seed names the same versions the
/// server and static hosting do.
fn build_native_asset_seed(
    dist_path: &Path,
    styles_dir: &Path,
    platform: &str,
) -> repository_bundle_rust_proto::NativeAssetSeed {
    use aether_common::native_assets::{
        icons_bundle_file_name, style_table_file_name, tokens_file_name, ICONS_DIR, LATEST,
        STYLES_DIR,
    };
    let style_table = fs::read(styles_dir.join(style_table_file_name(LATEST))).unwrap_or_default();
    let tokens = fs::read(dist_path.join(STYLES_DIR).join(tokens_file_name(platform, LATEST)))
        .unwrap_or_default();
    let icon_bundle = fs::read(dist_path.join(ICONS_DIR).join(icons_bundle_file_name(LATEST)))
        .unwrap_or_default();
    let mut seed = repository_bundle_rust_proto::NativeAssetSeed::new();
    seed.set_platform(platform.to_string());
    seed.set_style_table(style_table);
    seed.set_tokens(tokens);
    if !icon_bundle.is_empty() {
        seed.set_icon_bundle(icon_bundle);
    }
    seed.set_protocol_epoch(aether_common::PROTOCOL_EPOCH);
    seed
}

/// Writes `aether_seed.<platform>.pb` for every native platform into
/// `bundles_dist_dir` and returns the seeds by platform. Apps package the seed
/// so the core holds the shipped styles and tokens before the first request.
/// The `.windows.` seed is emitted only when `emit_windows` is true. Flutter
/// apps package the seed of the OS they run on (client/flutter/tools/stage_flutter.py).
pub(super) fn write_native_asset_seeds(
    dist_path: &Path,
    styles_dir: &Path,
    bundles_dist_dir: &Path,
    emit_windows: bool,
) -> Vec<(&'static str, repository_bundle_rust_proto::NativeAssetSeed)> {
    let _ = fs::create_dir_all(bundles_dist_dir);
    let mut platforms: Vec<&'static str> = NATIVE_SEED_PLATFORMS.to_vec();
    if emit_windows {
        platforms.push("windows");
    }
    let mut seeds = Vec::new();
    for platform in platforms {
        let seed = build_native_asset_seed(dist_path, styles_dir, platform);
        if seed.style_table().is_empty() || seed.tokens().is_empty() {
            eprintln!(
                "⚠️  [Bundler] The {platform} seed is missing its {}; the app will receive it from the server on first launch.",
                if seed.style_table().is_empty() { "stylesheet" } else { "design tokens" }
            );
        }
        match seed.serialize() {
            Ok(bytes) => {
                let _ =
                    fs::write(bundles_dist_dir.join(format!("aether_seed.{platform}.pb")), &*bytes);
            }
            Err(e) => eprintln!("⚠️  [Bundler] Failed to serialize the {platform} seed: {e:?}"),
        }
        seeds.push((platform, seed));
    }
    seeds
}

/// Links every route's screen into one `StyleTable` against `rules` (the app's
/// resolved `StyleSheet`), splits it into the app table and per-route tables
/// (`aether_styles::partition_routes`: a style two routes or a component
/// screen use is the app's, the rest goes into the one screen that uses it,
/// as `UIScreen.route_styles`), and writes:
///
/// - `styles.<hash>.pb` / `styles.latest.pb`: the app table (the native style asset, and what the
///   install-time seed carries);
/// - `style_rules.latest.pb`: `rules`, which the server links JIT-compiled screens against;
/// - each route's `<route>.pb`, with the linked screen and the app table's hash.
///
/// Returns the linked screen bytes by route key. Each linker finding (a node whose
/// state-dependent styles the linker could not enumerate) is printed as a warning and
/// counted in `link_warnings`.
pub(super) fn link_route_styles(
    routes: &[ProcessedRouteOutput],
    rules: &layout_rust_proto::StyleSheet,
    styles_dir: &Path,
    link_warnings: &mut usize,
) -> (std::collections::HashMap<String, Vec<u8>>, layout_rust_proto::StyleTable) {
    use aether_common::native_assets::{style_table_file_name, LATEST, STYLE_RULES_FILE};
    let mut index = aether_styles::RuleIndex::new();
    index.add_sheet(protobuf::AsView::as_view(rules), "app");
    let mut builder = aether_styles::TableBuilder::new();
    let mut screens = Vec::new();
    for item in routes {
        let Some(mut screen) = aether_styles::ScreenBytes::parse(&item.pb_bytes) else {
            continue;
        };
        let inline_css = screen.screen.css_passthrough().to_str().unwrap_or("").to_string();
        let findings = if inline_css.trim().is_empty() {
            screen.link(&index, &mut builder)
        } else {
            let mut route_index = index.clone();
            let (style_layer, ..) = aether_web_ssr::css::parse_css_to_layer_with_profile(
                aether_web_ssr::Layer::App,
                "app",
                &inline_css,
                aether_web_ssr::CompilerProfile::Permissive,
            );
            let _ = route_index.add_layer(protobuf::AsView::as_view(&style_layer), "<inline>");
            screen.link(&route_index, &mut builder)
        };
        for finding in findings {
            eprintln!(
                "  [WARN] [Styles] {} {} #{}: {}",
                finding.code, item.route_key, finding.node_id, finding.message
            );
            *link_warnings += 1;
        }
        screens.push((item, screen));
    }
    let linked_table = builder.finish();
    let mut partition: Vec<aether_styles::PartitionRoute<'_>> = screens
        .iter_mut()
        .map(|(item, screen)| aether_styles::PartitionRoute {
            screen: &mut screen.screen,
            shared: item.route_key.contains("components/"),
        })
        .collect();
    let table = aether_styles::partition_routes(
        &linked_table,
        &mut partition,
        aether_styles::PartitionOptions::default(),
    );
    drop(partition);
    let hash = table.styles_hash().to_str().unwrap_or_default().to_string();
    let _ = fs::create_dir_all(styles_dir);
    if let Ok(bytes) = protobuf::Serialize::serialize(&table) {
        let _ = fs::write(styles_dir.join(style_table_file_name(&hash)), &*bytes);
        let _ = fs::write(styles_dir.join(style_table_file_name(LATEST)), &*bytes);
    }
    if let Ok(bytes) = protobuf::Serialize::serialize(rules) {
        let _ = fs::write(styles_dir.join(STYLE_RULES_FILE), &*bytes);
    }
    let (route_tables, route_sets) = screens
        .iter()
        .filter(|(_, s)| s.screen.has_route_styles())
        .fold((0usize, 0usize), |(n, sets), (_, s)| {
            (n + 1, sets + s.screen.route_styles().sets().len())
        });
    println!(
        "🎨 [Styles] Linked {} routes into app StyleTable {hash}: {} sets, {} layout / {} text / {} paint facets; {route_tables} route tables with {route_sets} route-only sets",
        screens.len(),
        table.sets().len(),
        table.layouts().len(),
        table.texts().len(),
        table.paints().len(),
    );

    let mut linked = std::collections::HashMap::new();
    for (item, screen) in screens {
        let bytes = screen.finish(&hash);
        // The static `<route>.pb` serves native clients: it carries the
        // stripped screen (with its route table) and names the app table, so a
        // native client holding another one fetches `styles.<hash>.pb`.
        if let Ok(raw) = fs::read(&item.target_pb) {
            if let Ok(mut resp) = LayoutResponse::parse(&raw) {
                resp.set_visual_tree(aether_styles::native_wire_bytes(&bytes));
                resp.set_styles_hash(hash.as_str());
                resp.set_protocol_epoch(aether_common::PROTOCOL_EPOCH);
                resp.set_is_trusted(item.is_trusted);
                if let Ok(out) = resp.serialize() {
                    let _ = fs::write(&item.target_pb, &*out);
                }
            }
        }
        linked.insert(item.route_key.clone(), bytes);
    }
    (linked, table)
}

/// Wire bytes of a repository bundle, in the canonical encoding from
/// `protocol/wire` (map entries sorted by key). `bundle_hash`, `bundle_id` and
/// the `bundle.<target>.<hash>.pb` file names are FNV-1a over these bytes, so
/// they must not depend on map iteration order or on which protobuf kernel
/// built this binary. Only the Bazel build has the shim; the Cargo manifest is
/// editor-only (see compilers/jsx/Cargo.toml).
#[cfg(feature = "bazel")]
pub(super) fn bundle_wire_bytes(
    bundle: &ProtoRepositoryBundle,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(bundle.serialize_canonical()?)
}
#[cfg(not(feature = "bazel"))]
pub(super) fn bundle_wire_bytes(
    bundle: &ProtoRepositoryBundle,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(bundle.serialize()?.to_vec())
}

/// Wire bytes of a compiled screen, canonical where the shim is available
/// (`compilers/jsx` already emits its screens this way; this keeps Markdown
/// routes' `.pb` artifacts byte-reproducible too). Canonicalization only fails
/// when the runtime cannot re-serialize its own message, which would be a
/// compiler bug: warn and fall back to the plain encoding rather than drop the
/// route.
pub(super) fn screen_wire_bytes(screen: &layout_rust_proto::UIScreen, what: &str) -> Vec<u8> {
    #[cfg(feature = "bazel")]
    {
        match screen.serialize_canonical() {
            Ok(bytes) => return bytes,
            Err(e) => eprintln!(
                "⚠️  {what}: not in canonical wire form ({e}); writing the plain encoding"
            ),
        }
    }
    #[cfg(not(feature = "bazel"))]
    let _ = what;
    screen.serialize().map(|b| b.to_vec()).unwrap_or_default()
}

/// The cache policy of one `Resource` declaration: the fields that decide how
/// the shared cache entry for its id is fetched, kept fresh, retried,
/// persisted and normalized. The per-route state keys (`loading_key`,
/// `error_key`) and the `enabled_expr` gate are not part of it: each screen
/// may name its own flags and decide when it needs the data.
#[derive(Debug, PartialEq)]
struct ResourcePolicy {
    fetch_url: String,
    /// Whether the URL is a `fetch_url_expr`. Two dynamic URLs are not
    /// compared further: expression node ids are assigned per compile, so
    /// equal sources need not encode to equal bytes.
    dynamic_url: bool,
    stale_time_ms: u64,
    revalidate_on_focus: bool,
    tags: Vec<String>,
    append_key: String,
    cursor_key: String,
    max_retries: u32,
    retry_backoff_ms: u64,
    persist_mode: i32,
    entity_type: String,
}

impl ResourcePolicy {
    pub(super) fn of(r: layout_rust_proto::ResourceView<'_>) -> Self {
        let text = |s: &protobuf::ProtoStr| s.to_str().unwrap_or("").to_string();
        Self {
            fetch_url: text(r.fetch_url()),
            dynamic_url: r.has_fetch_url_expr(),
            stale_time_ms: r.stale_time_ms(),
            revalidate_on_focus: r.revalidate_on_focus(),
            tags: r.tags().iter().map(text).collect(),
            append_key: text(r.append_key()),
            cursor_key: text(r.cursor_key()),
            max_retries: r.max_retries(),
            retry_backoff_ms: r.retry_backoff_ms(),
            persist_mode: r.persist_mode().into(),
            entity_type: text(r.entity_type()),
        }
    }

    /// The options that differ from `other`, named as authors write them.
    fn differences(&self, other: &Self) -> Vec<String> {
        let mut out = Vec::new();
        let mut field = |name: &str, a: String, b: String| {
            if a != b {
                out.push(format!("{name} {a} vs {b}"));
            }
        };
        let url = |p: &Self| {
            if p.dynamic_url {
                "<expression>".to_string()
            } else {
                format!("{:?}", p.fetch_url)
            }
        };
        field("url", url(self), url(other));
        field("staleTimeMs", self.stale_time_ms.to_string(), other.stale_time_ms.to_string());
        field(
            "revalidateOnFocus",
            self.revalidate_on_focus.to_string(),
            other.revalidate_on_focus.to_string(),
        );
        field("tags", format!("{:?}", self.tags), format!("{:?}", other.tags));
        field("appendKey", format!("{:?}", self.append_key), format!("{:?}", other.append_key));
        field("cursorKey", format!("{:?}", self.cursor_key), format!("{:?}", other.cursor_key));
        field("maxRetries", self.max_retries.to_string(), other.max_retries.to_string());
        field(
            "retryBackoffMs",
            self.retry_backoff_ms.to_string(),
            other.retry_backoff_ms.to_string(),
        );
        field("persist", self.persist_mode.to_string(), other.persist_mode.to_string());
        field("entityType", format!("{:?}", self.entity_type), format!("{:?}", other.entity_type));
        out
    }
}

/// Reports every resource id that two routes declare with different cache
/// policies (`AE1089`). Every runtime keeps one cache entry per resource id
/// for the whole app, so the routes that share an id share its data: when
/// their options disagree, whichever route mounts last silently decides when
/// the shared data is refetched (and, for an entity set, overwritten). The
/// first declaration in route order is the reference each other one is
/// compared with. Returns one message per conflicting route, sorted.
pub(super) fn conflicting_resource_declarations(routes: &[ProcessedRouteOutput]) -> Vec<String> {
    use aether_common::diagnostic::DiagnosticCode;
    let code = DiagnosticCode::ConflictingResourceDeclarations;
    let mut first: std::collections::BTreeMap<String, (&str, ResourcePolicy)> =
        std::collections::BTreeMap::new();
    let mut out = Vec::new();
    for item in routes {
        let Ok(screen) = layout_rust_proto::UIScreen::parse(&item.pb_bytes) else {
            continue;
        };
        for r in screen.resources().iter() {
            let id = r.id().to_str().unwrap_or("").to_string();
            if id.is_empty() {
                continue;
            }
            let policy = ResourcePolicy::of(r);
            let Some((first_route, first_policy)) = first.get(&id) else {
                first.insert(id, (item.route_key.as_str(), policy));
                continue;
            };
            let diffs = first_policy.differences(&policy);
            if diffs.is_empty() {
                continue;
            }
            out.push(format!(
                "❌ [{}] {}: resource {id:?} is declared by {first_route} and {} with different \
                 options ({}). Routes share one cache entry per resource id, so every \
                 declaration of it must use the same options. See {}",
                code.as_str(),
                code.default_title(),
                item.route_key,
                diffs.join(", "),
                code.default_doc_url()
            ));
        }
    }
    out.sort();
    out
}

/// Visits every `ServerActionParams` across a `UIScreen` (`root` subtree,
/// `command_table`, `lifecycle_scopes` and all nested command continuations).
pub(super) fn visit_screen_server_actions<F>(screen: &layout_rust_proto::UIScreenView<'_>, mut f: F)
where
    F: FnMut(&layout_rust_proto::ServerActionParamsView<'_>),
{
    fn visit_cmd<F>(cmd: &layout_rust_proto::CommandView<'_>, f: &mut F)
    where
        F: FnMut(&layout_rust_proto::ServerActionParamsView<'_>),
    {
        if cmd.has_server_action_params() {
            let sap = cmd.server_action_params();
            f(&sap);
            for sub in sap.on_success().iter().chain(sap.on_error().iter()) {
                visit_cmd(&sub, f);
            }
        }
        if cmd.has_delayed_command_params() {
            let dp = cmd.delayed_command_params();
            if dp.has_command() {
                visit_cmd(&dp.command(), f);
            }
        }
        let par = cmd.parallel_command_params();
        for sub in par.commands().iter().chain(par.on_success().iter()).chain(par.on_error().iter())
        {
            visit_cmd(&sub, f);
        }
        let fr = cmd.fetch_resource_params();
        for sub in fr.on_success().iter().chain(fr.on_error().iter()) {
            visit_cmd(&sub, f);
        }
        let dlg = cmd.dialog_params();
        for sub in dlg.on_confirm().iter().chain(dlg.on_cancel().iter()) {
            visit_cmd(&sub, f);
        }
        let clip = cmd.clipboard_params();
        for sub in clip.on_success().iter().chain(clip.on_error().iter()) {
            visit_cmd(&sub, f);
        }
        let cam = cmd.camera_params();
        for sub in cam.on_success().iter().chain(cam.on_error().iter()) {
            visit_cmd(&sub, f);
        }
        for sub in cmd.batch_params().commands() {
            visit_cmd(&sub, f);
        }
        let cond = cmd.conditional_params();
        for sub in cond.then_commands().iter().chain(cond.else_commands().iter()) {
            visit_cmd(&sub, f);
        }
        for sub in cmd.set_timer_params().commands() {
            visit_cmd(&sub, f);
        }
        for sub in cmd.for_each_params().commands() {
            visit_cmd(&sub, f);
        }
        for sub in cmd.let_params().commands() {
            visit_cmd(&sub, f);
        }
        let auth = cmd.auth_params();
        for sub in auth.on_success().iter().chain(auth.on_error().iter()) {
            visit_cmd(&sub, f);
        }
        let notif = cmd.notifications_params();
        for sub in notif.on_success().iter().chain(notif.on_error().iter()) {
            visit_cmd(&sub, f);
        }
    }

    fn visit_node<F>(node: &layout_rust_proto::UINodeView<'_>, f: &mut F)
    where
        F: FnMut(&layout_rust_proto::ServerActionParamsView<'_>),
    {
        for act in node.actions() {
            for cmd in act.commands() {
                visit_cmd(&cmd, f);
            }
        }
        for run in node.styled_runs() {
            for act in run.actions() {
                for cmd in act.commands() {
                    visit_cmd(&cmd, f);
                }
            }
        }
        if node.has_truncation_indicator() {
            for run in node.truncation_indicator().styled_runs() {
                for act in run.actions() {
                    for cmd in act.commands() {
                        visit_cmd(&cmd, f);
                    }
                }
            }
        }
        for comp in node.rich_text_components() {
            for act in comp.style().actions() {
                for cmd in act.commands() {
                    visit_cmd(&cmd, f);
                }
            }
        }
        for child in node.children() {
            visit_node(&child, f);
        }
    }

    if screen.has_root() {
        visit_node(&screen.root(), &mut f);
    }
    for (_, list) in screen.command_table().iter() {
        for cmd in list.commands() {
            visit_cmd(&cmd, &mut f);
        }
    }
    for scope in screen.lifecycle_scopes() {
        for act in scope.on_mount().iter().chain(scope.on_unmount().iter()) {
            for cmd in act.commands() {
                visit_cmd(&cmd, &mut f);
            }
        }
        for watcher in scope.watchers() {
            for cmd in watcher.commands().iter().chain(watcher.on_cleanup().iter()) {
                visit_cmd(&cmd, &mut f);
            }
        }
    }
}

/// Stamps `EndpointsConfig` onto every `ServerActionParams` in `screen` (for
/// compilers like A2UI that produce `ServerActionParams` with only `url` set).
pub(super) fn stamp_screen_endpoints(
    screen: &mut layout_rust_proto::UIScreen,
    endpoints: &aether_common::endpoints::EndpointsConfig,
) {
    use aether_common::endpoints::{EndpointAuth, Transport};
    use layout_rust_proto::{ActionTransport, EndpointAuth as ProtoEndpointAuth};

    fn stamp_node(
        node: &mut layout_rust_proto::UINodeMut<'_>,
        endpoints: &aether_common::endpoints::EndpointsConfig,
    ) {
        let mut actions = node.actions_mut();
        for i in 0..actions.len() {
            if let Some(mut act) = actions.get_mut(i) {
                let mut cmds = act.commands_mut();
                for j in 0..cmds.len() {
                    if let Some(mut cmd) = cmds.get_mut(j) {
                        if cmd.has_server_action_params() {
                            let url =
                                cmd.server_action_params().url().to_str().unwrap_or("").to_string();
                            if !url.is_empty() {
                                let resolved = endpoints.resolve(&url);
                                let mut sap = cmd.server_action_params_mut();
                                if resolved.mobile == Transport::Grpc {
                                    sap.set_mobile_transport(ActionTransport::Grpc);
                                }
                                if resolved.web == Transport::Grpc {
                                    sap.set_web_transport(ActionTransport::Grpc);
                                }
                                if resolved.uses_grpc() {
                                    sap.set_grpc_path(resolved.grpc_path.as_str());
                                }
                                if !resolved.endpoint_origin.is_empty() {
                                    sap.set_endpoint_origin(resolved.endpoint_origin.as_str());
                                }
                                if resolved.timeout_ms > 0 {
                                    sap.set_timeout_ms(resolved.timeout_ms);
                                }
                                match resolved.auth {
                                    EndpointAuth::None => {}
                                    EndpointAuth::Cookie => sap.set_auth(ProtoEndpointAuth::Cookie),
                                    EndpointAuth::Bearer => sap.set_auth(ProtoEndpointAuth::Bearer),
                                    EndpointAuth::Session => {
                                        sap.set_auth(ProtoEndpointAuth::Session)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut children = node.children_mut();
        for i in 0..children.len() {
            if let Some(mut child) = children.get_mut(i) {
                stamp_node(&mut child, endpoints);
            }
        }
    }

    if screen.has_root() {
        let mut root = screen.root_mut();
        stamp_node(&mut root, endpoints);
    }
}

/// Checks one screen's `ServerActionParams` against `allowed_rpcs` when the
/// route is untrusted (`!is_trusted`). Returns an error message per disallowed
/// URL (deduplicated and sorted).
pub(super) fn check_untrusted_screen_server_actions(
    route: &str,
    screen: &layout_rust_proto::UIScreenView<'_>,
    is_trusted: bool,
    allowed_rpcs: &[String],
) -> Vec<String> {
    if is_trusted {
        return Vec::new();
    }
    let mut disallowed = std::collections::BTreeSet::new();
    visit_screen_server_actions(screen, |sap| {
        let url = sap.url().to_str().unwrap_or("");
        if !url.is_empty() && !aether_common::route::is_rpc_allowed(url, allowed_rpcs) {
            disallowed.insert(url.to_string());
        }
    });
    disallowed
        .into_iter()
        .map(|url| {
            format!(
                "❌ [Aether Bundler Error] route '{route}' is untrusted (not matched by \
                 `sandbox.trusted_routes`), and its server action URL '{url}' is not in \
                 `sandbox.allowed_rpc` in aether_app_config.json"
            )
        })
        .collect()
}

/// Checks all processed routes (excluding shared `components/` fragments) for
/// untrusted routes whose `SERVER_ACTION` URL is missing from `allowed_rpcs`.
pub(super) fn unallowed_untrusted_server_actions(
    routes: &[ProcessedRouteOutput],
    trusted_routes: &[String],
    allowed_rpcs: &[String],
) -> Vec<String> {
    let mut out = Vec::new();
    for item in routes {
        if item.route_key.contains("components/") {
            continue;
        }
        let effective_route = if let Some(ref d) = item.doc_public_route {
            d.as_str()
        } else if !item.route_key_clean.is_empty() {
            item.route_key_clean.as_str()
        } else {
            item.route_key.as_str()
        };
        let is_md_item = item.doc_public_route.is_some()
            || Path::new(&item.file_path).extension().and_then(|s| s.to_str()) == Some("md");
        let is_trusted = is_md_item || is_route_trusted(effective_route, trusted_routes);
        let Ok(screen) = layout_rust_proto::UIScreen::parse(&item.pb_bytes) else {
            continue;
        };
        out.extend(check_untrusted_screen_server_actions(
            effective_route,
            &screen.as_view(),
            is_trusted,
            allowed_rpcs,
        ));
    }
    out.sort();
    out.dedup();
    out
}

/// Collects every compiled `ServerActionParams` across `routes` into the
/// `{"endpoints": [...]}` JSON object written to `dist/_aether/endpoints.json`,
/// reading fields 12–16 and 26 directly from the compiled protobuf messages.
pub(super) fn collect_compiled_endpoints(routes: &[ProcessedRouteOutput]) -> serde_json::Value {
    use layout_rust_proto::{ActionTransport, EndpointAuth};
    let mut by_url: std::collections::BTreeMap<String, serde_json::Value> =
        std::collections::BTreeMap::new();
    for item in routes {
        let Ok(screen) = layout_rust_proto::UIScreen::parse(&item.pb_bytes) else {
            continue;
        };
        visit_screen_server_actions(&screen.as_view(), |sap| {
            let url = sap.url().to_str().unwrap_or("");
            if url.is_empty() || by_url.contains_key(url) {
                return;
            }
            let mobile = match sap.mobile_transport() {
                ActionTransport::Grpc => "grpc",
                _ => "http",
            };
            let web = match sap.web_transport() {
                ActionTransport::Grpc => "grpc",
                _ => "http",
            };
            let grpc_path = sap.grpc_path().to_str().unwrap_or("");
            let endpoint_origin = sap.endpoint_origin().to_str().unwrap_or("");
            let timeout_ms = sap.timeout_ms();
            let auth = match sap.auth() {
                EndpointAuth::Cookie => "cookie",
                EndpointAuth::Bearer => "bearer",
                EndpointAuth::Session => "session",
                _ => "none",
            };
            by_url.insert(
                url.to_string(),
                serde_json::json!({
                    "url": url,
                    "mobile": mobile,
                    "web": web,
                    "grpc_path": grpc_path,
                    "endpoint_origin": endpoint_origin,
                    "timeout_ms": timeout_ms,
                    "auth": auth,
                }),
            );
        });
    }
    let endpoints: Vec<serde_json::Value> = by_url.into_values().collect();
    serde_json::json!({ "endpoints": endpoints })
}

/// Writes `dist/_aether/endpoints.json` for ingress/CDN config and `aether dev`.
pub(super) fn write_endpoints_manifest(dist_path: &Path, routes: &[ProcessedRouteOutput]) {
    let aether_dir = dist_path.join("_aether");
    let _ = fs::create_dir_all(&aether_dir);
    let payload = collect_compiled_endpoints(routes);
    if let Ok(json) = serde_json::to_string_pretty(&payload) {
        let _ = fs::write(aether_dir.join("endpoints.json"), json);
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct ProcessedRouteOutput {
    pub file_path: String,
    pub rel_route: String,
    pub route_key: String,
    pub route_key_clean: String,
    pub doc_public_route: Option<String>,
    pub hash_key: String,
    pub effective_offline_mode: String,
    pub effective_css_hash: String,
    pub pb_bytes: Vec<u8>,
    #[serde(default)]
    pub web_layout_pb_bytes: Vec<u8>,
    pub source_mtime_ms: u64,
    pub source_hash: String,
    pub target_pb: String,
    pub target_html: String,
    /// The route's scripts under `<sdk>/routes/` (page, and sandbox when the
    /// route has one), as absolute paths.
    #[serde(default)]
    pub route_script_files: Vec<String>,
    /// URL of the route's page script (`/_aether/scripts/routes/<stem>.<hash>.js`),
    /// empty when the route has none.
    #[serde(default)]
    pub route_script_url: String,
    /// URL of the route's sandbox script, when the route has one.
    #[serde(default)]
    pub sandbox_script_url: Option<String>,
    #[serde(default)]
    pub is_trusted: bool,
    #[serde(default)]
    pub atomic_rules: Vec<aether_web_ssr::css::AtomicRule>,
    /// Optional `<route>.mock.json` sidecar JSON text when bundled for development
    /// or showcase (`dev_host`) native offline hydration via `state_delta`.
    #[serde(default)]
    pub mock_state_json: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct AetherBuildCache {
    pub schema_version: String,
    pub engine_version: String,
    pub global_app_config_hash: String,
    pub global_css_hash: String,
    pub global_token_hash: String,
    #[serde(default)]
    pub android_token_hash: String,
    #[serde(default)]
    pub ios_token_hash: String,
    #[serde(default)]
    pub macos_token_hash: String,
    #[serde(default)]
    pub windows_token_hash: String,
    #[serde(default)]
    pub web_token_hash: String,
    pub entries: std::collections::HashMap<String, ProcessedRouteOutput>,
}

/// Bumped whenever `ProcessedRouteOutput` changes meaning, so a cache from an
/// older bundler is discarded instead of replayed. 4: route mock data no longer
/// built into pages or templates. 5: `SyncTriggerType` swapped its values
/// (`ALWAYS = 0`, `ON_COMMIT = 1`), so cached `pb_bytes` encoding `1` as ALWAYS
/// would replay as ON_COMMIT. 7: adds `mock_state_json` for `state_delta` in
/// development and `dev_host` showcase bundles.
pub(super) const BUILD_CACHE_SCHEMA_VERSION: &str = "7";

pub(super) fn source_and_mock_mtime_ms(file_path: &Path) -> u64 {
    let src_mtime = fs::metadata(file_path)
        .and_then(|m| m.modified())
        .map(|t| t.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as u64)
        .unwrap_or(0);
    let mock_path = mock_json_path_for_source(file_path);
    let mock_mtime = fs::metadata(&mock_path)
        .and_then(|m| m.modified())
        .map(|t| t.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as u64)
        .unwrap_or(0);
    src_mtime.max(mock_mtime)
}

pub(super) fn source_and_mock_hash(file_path: &Path, source_bytes: &[u8]) -> String {
    let mock_path = mock_json_path_for_source(file_path);
    if let Ok(mock_bytes) = fs::read(&mock_path) {
        let mut combined = Vec::with_capacity(source_bytes.len() + 1 + mock_bytes.len());
        combined.extend_from_slice(source_bytes);
        combined.push(0);
        combined.extend_from_slice(&mock_bytes);
        format!("{:016x}", fnv1a_hash_bytes(&combined))
    } else {
        format!("{:016x}", fnv1a_hash_bytes(source_bytes))
    }
}

pub(super) fn load_build_cache(dist_dir: &Path) -> Option<AetherBuildCache> {
    let cache_file = dist_dir.join(".aether_build_cache.json");
    if cache_file.exists() {
        if let Ok(content) = fs::read_to_string(&cache_file) {
            if let Ok(cache) = serde_json::from_str::<AetherBuildCache>(&content) {
                if cache.schema_version == BUILD_CACHE_SCHEMA_VERSION {
                    return Some(cache);
                }
            }
        }
    }
    None
}

pub(super) fn save_build_cache(dist_dir: &Path, cache: &AetherBuildCache) {
    let cache_file = dist_dir.join(".aether_build_cache.json");
    match serde_json::to_string_pretty(cache) {
        Ok(content) => {
            if let Err(e) = fs::write(&cache_file, content) {
                eprintln!("⚠️  Failed to write build cache '{}': {}", cache_file.display(), e);
            } else {
                println!(
                    "⚡ [Aether Build Cache] Saved cache ({} entries) to {}",
                    cache.entries.len(),
                    cache_file.display()
                );
            }
        }
        Err(e) => {
            eprintln!("⚠️  Failed to serialize build cache: {}", e);
        }
    }
}

pub(super) fn check_cache_entry(
    file_path: &Path,
    cache: &AetherBuildCache,
    global_app_config_hash: &str,
    global_css_hash: &str,
    global_token_hash: &str,
    android_token_hash: &str,
    ios_token_hash: &str,
    macos_token_hash: &str,
    windows_token_hash: &str,
    web_token_hash: &str,
) -> Option<ProcessedRouteOutput> {
    if cache.global_app_config_hash != global_app_config_hash
        || cache.global_css_hash != global_css_hash
        || cache.global_token_hash != global_token_hash
        || cache.android_token_hash != android_token_hash
        || cache.ios_token_hash != ios_token_hash
        || cache.macos_token_hash != macos_token_hash
        || cache.windows_token_hash != windows_token_hash
        || cache.web_token_hash != web_token_hash
    {
        return None;
    }

    let file_key = file_path.to_string_lossy().to_string();
    let entry = cache.entries.get(&file_key)?;

    // 1. Verify output files exist on disk
    if !Path::new(&entry.target_pb).exists()
        || !Path::new(&entry.target_html).exists()
        || entry.route_script_files.iter().any(|f| !Path::new(f).exists())
    {
        return None;
    }

    // 2. Check mtime (including companion `<route>.mock.json` if present)
    let current_mtime_ms = source_and_mock_mtime_ms(file_path);

    if current_mtime_ms == entry.source_mtime_ms {
        return Some(entry.clone());
    }

    // 3. If mtime shifted (e.g. branch checkout), check content hash
    let source_bytes = fs::read(file_path).ok()?;
    let current_hash = source_and_mock_hash(file_path, &source_bytes);
    if current_hash == entry.source_hash {
        let mut updated_entry = entry.clone();
        updated_entry.source_mtime_ms = current_mtime_ms;
        return Some(updated_entry);
    }

    None
}

pub(super) fn build_docs_manifest(
    src_path: &Path,
    app_config: &AppConfigSettings,
) -> Option<DocsManifest> {
    let mount = app_config.markdown_mounts.first()?;
    let mount_dir = mount.get("dir").and_then(|d| d.as_str()).unwrap_or("docs");
    Some(aether_md_compiler::build_docs_manifest_for_mount(
        mount,
        &src_path.join(mount_dir),
        &app_config.app_name,
    ))
}
