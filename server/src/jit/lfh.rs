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

//! Layout fingerprint (LFH) deduplication and subtree stripping.

use super::*;

/// The `custom_type` of the stub [`strip_cached_subtrees`] leaves in place of a subtree the
/// client already caches; the client splices its cached copy back in by `lfh`.
pub const CACHE_MATCH_CUSTOM_TYPE: &str = "CacheMatch";

/// Whether `node` is a stub [`strip_cached_subtrees`] left for a client-cached subtree.
pub fn is_cache_match_stub(node: layout_rust_proto::UINodeView<'_>) -> bool {
    node.r#type() == layout_rust_proto::NodeType::Custom
        && node.custom_type().to_str() == Ok(CACHE_MATCH_CUSTOM_TYPE)
}

pub fn lfh_matches(a: &str, b: &str) -> bool {
    let clean_a = a.trim_matches('"').strip_prefix("lfh_").unwrap_or(a.trim_matches('"'));
    let clean_b = b.trim_matches('"').strip_prefix("lfh_").unwrap_or(b.trim_matches('"'));
    !clean_a.is_empty() && clean_a == clean_b
}

pub fn apply_lfh_deduplication_and_indexing(
    final_response: &mut layout_rust_proto::LayoutResponse,
    route: &str,
    client_cached_lfh: Option<&str>,
    state: &crate::state::ServerState,
) -> usize {
    // `sys.base_path` for native clients (aether_common::route_url): where the
    // app's other routes and assets are. Server responses use clean URLs, so
    // `url_style` stays unset.
    if final_response.base_path().is_empty() {
        let base_path = crate::config::get_base_path();
        if !base_path.is_empty() {
            final_response.set_base_path(base_path);
        }
    }
    if final_response.styles_hash().is_empty() {
        let (discovered_hash, _) = crate::jit::engine::resolve_styles_metadata();
        if let Some(dh) = discovered_hash {
            final_response.set_styles_hash(dh);
        }
    }

    let current_lfh = final_response.lfh().to_string();
    let current_css_hash = final_response.styles_hash().to_string();
    ensure_style_assets_on_disk(
        state,
        final_response.styles().to_str().unwrap_or_default(),
        &current_css_hash,
    );

    if !current_lfh.is_empty() {
        let already_indexed = state
            .lfh_store
            .read()
            .ok()
            .and_then(|store| {
                store
                    .get(&current_lfh)
                    .map(|m| m.route == route && m.style_hash == current_css_hash)
            })
            .unwrap_or(false);
        if !already_indexed {
            let meta = std::sync::Arc::new(crate::state::LfhMeta {
                lfh: current_lfh.clone(),
                route: route.to_string(),
                style_hash: current_css_hash.clone(),
            });
            if let Ok(mut store) = state.lfh_store.write() {
                store.insert(current_lfh.clone(), meta);
            }
        }
    }

    let mut stripped_delta = 0;
    if let Some(client_lfhs_str) = client_cached_lfh {
        let mut known_hashes = std::collections::HashSet::new();

        if let Ok(store) = state.lfh_store.read() {
            for token in client_lfhs_str.split(',') {
                let clean_token = token.trim();
                if !clean_token.is_empty() {
                    known_hashes.insert(clean_token.to_string());
                    if let Some(client_meta) = store.get(clean_token) {
                        if !client_meta.style_hash.is_empty()
                            && client_meta.style_hash == current_css_hash
                        {
                            aether_log!("   ⚡ [Three-Tier Cross-Route LFH] Suppressing duplicate stylesheet for route '{}' (matches active client style hash {})", route, current_css_hash);
                            final_response.set_styles(String::new());
                        }
                    }
                }
            }
        }

        let is_root_match = !current_lfh.is_empty()
            && (known_hashes.contains(&current_lfh)
                || known_hashes.iter().any(|h| lfh_matches(&current_lfh, h)));

        if is_root_match {
            aether_log!("   ⚡ [Three-Tier Resolver] Layout hash matches client cached version. Stripping visual tree!");
            final_response.set_visual_tree(Vec::new());
            stripped_delta = 1;
        } else if !known_hashes.is_empty() {
            if let Ok(mut proto_screen) =
                aether_web_ssr::parse_upb_screen_from_bytes(final_response.visual_tree())
            {
                stripped_delta = strip_cached_subtrees(proto_screen.root_mut(), &known_hashes);
                if stripped_delta > 0 {
                    if let Ok(stripped_bytes) = proto_screen.serialize() {
                        final_response.set_visual_tree(stripped_bytes);
                    }
                }
            }
        }
    }
    stripped_delta
}

pub fn strip_cached_subtrees(
    mut node: layout_rust_proto::UINodeMut<'_>,
    known_client_lfhs: &std::collections::HashSet<String>,
) -> usize {
    let mut total_stripped = 0;
    let num_children = node.children().len();
    for i in 0..num_children {
        let child_lfh = node.children().get(i).map(|c| c.lfh().to_string()).unwrap_or_default();

        if !child_lfh.is_empty()
            && (known_client_lfhs.contains(&child_lfh)
                || known_client_lfhs.iter().any(|h| lfh_matches(&child_lfh, h)))
        {
            aether_log!(
                "   ⚡ [Sub-Tree Deduplication] Stripping cached component sub-tree (LFH: '{}') for client",
                child_lfh
            );
            let child_id = node.children().get(i).map(|c| c.id().to_string()).unwrap_or_default();
            if let Some(mut child_mut) = node.children_mut().get_mut(i) {
                child_mut.set_id(&child_id);
                child_mut.set_type(layout_rust_proto::NodeType::Custom);
                child_mut.set_custom_type(CACHE_MATCH_CUSTOM_TYPE);
                child_mut.set_lfh(&child_lfh);
                child_mut.children_mut().clear();
            }
            total_stripped += 1;
            continue;
        }

        if let Some(child_mut) = node.children_mut().get_mut(i) {
            total_stripped += strip_cached_subtrees(child_mut, known_client_lfhs);
        }
    }
    total_stripped
}
