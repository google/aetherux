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

//! The docs search index keys and search modal.

use super::*;

/// State key holding the fetched documentation search index.
///
/// This doubles as the id of the `Resource` that fetches it (see
/// `build_markdown_screen`), and the two must agree: the runtime stores an
/// array payload under the resource id verbatim, so the key is flat rather
/// than a path into a larger object.
pub const SEARCH_INDEX_STATE_KEY: &str = "docs_search_index";

/// How long a client may keep the documentation search index in persistent
/// cache before revalidating (24 hours, in milliseconds).
///
/// The search index changes only when the documentation corpus is rebuilt, so
/// caching it across navigations avoids re-fetching `{mount_route}/search_index.json`
/// on every page transition. On native mobile hosts (`Compose` / `SwiftUI`),
/// the relative `fetch_url` is resolved against the host's configured base URL.
pub const SEARCH_INDEX_STALE_TIME_MS: u64 = 24 * 60 * 60 * 1_000;

/// Most results a search shows at once.
const SEARCH_MAX_RESULTS: i32 = 15;

fn init_bound_text_node(node: &mut UINodeMut<'_>, ident_name: &str, classes: &[&str]) {
    init_text_node(node, "", "", classes);
    let mut bindings = node.state_bindings_mut();
    let mut binding = bindings.push_default();
    binding.set_field(layout_rust_proto::BindingField::Value);
    binding.ast_mut().ident_expr_mut().set_name(ident_name);
}

fn init_doc_search_result_template(row: &mut UINodeMut<'_>) {
    init_node(row, "", NodeType::Stack, &["ae-doc-search-item"]);
    row.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    row.layout_style_mut().set_gap(dp(2.0));

    {
        let mut row_children = row.children_mut();
        {
            let mut header_row = row_children.push_default();
            init_node(&mut header_row, "", NodeType::Stack, &["ae-doc-search-item-header"]);
            header_row
                .layout_style_mut()
                .set_direction(layout_rust_proto::StackDirection::Horizontal);
            header_row
                .layout_style_mut()
                .set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween);
            header_row.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
            header_row.layout_style_mut().set_gap(dp(8.0));

            let mut header_children = header_row.children_mut();
            {
                let mut title_child = header_children.push_default();
                init_bound_text_node(
                    &mut title_child,
                    "item.display_title",
                    &[CLASS_FORM_LABEL, "ae-doc-search-item-title"],
                );
            }
            {
                let mut cat_child = header_children.push_default();
                init_bound_text_node(
                    &mut cat_child,
                    "item.display_category",
                    &[CLASS_BADGE, CLASS_BADGE_SECONDARY, CLASS_BADGE_XS],
                );
            }
        }
        {
            let mut snippet_child = row_children.push_default();
            init_bound_text_node(
                &mut snippet_child,
                "item.description",
                &["ae-doc-helper", "ae-doc-search-item-snippet"],
            );
        }
    }

    // Cross-platform typed action (`I-2`):
    // 1. Navigate to `item.route` via `NavigateParams.screen_id_expr` (`ident_expr: "item.route"`).
    // 2. Close the search modal (`sys.search_modal_open = false`).
    // 3. Reset the search query (`sys.search_query = ""`).
    let mut actions = row.actions_mut();
    let mut act = actions.push_default();
    act.set_trigger(TRIGGER_TAP);
    let mut cmds = act.commands_mut();
    {
        let mut nav_cmd = cmds.push_default();
        nav_cmd.set_type(CommandType::Navigate);
        nav_cmd.navigate_params_mut().screen_id_expr_mut().ident_expr_mut().set_name("item.route");
    }
    {
        let mut close_cmd = cmds.push_default();
        close_cmd.set_type(CommandType::SetState);
        let mut params = close_cmd.set_state_params_mut();
        params.set_key(SEARCH_MODAL_OPEN_STATE_KEY);
        params.value_mut().set_bool_value(false);
    }
    {
        let mut clear_cmd = cmds.push_default();
        clear_cmd.set_type(CommandType::SetState);
        let mut params = clear_cmd.set_state_params_mut();
        params.set_key(SEARCH_QUERY_STATE_KEY);
        params.value_mut().set_string_value("");
    }
}

pub(super) fn init_doc_search_modal(dialog: &mut UINodeMut<'_>) {
    init_node(dialog, "ae_search_modal", NodeType::Dialog, &["ae-doc-search-modal"]);
    dialog.set_dialog_visible_key(SEARCH_MODAL_OPEN_STATE_KEY);
    dialog.set_dialog_modal(true);
    dialog.set_dialog_dismissible(true);

    let mut dialog_children = dialog.children_mut();
    let mut card = dialog_children.push_default();
    init_node(&mut card, "ae_doc_search_card", NodeType::Stack, &["ae-doc-search-card"]);
    card.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    card.layout_style_mut().set_gap(dp(12.0));

    let mut card_children = card.children_mut();

    // Search header input
    {
        let mut input = card_children.push_default();
        init_node(&mut input, "ae_search_input", NodeType::Input, &[]);
        input.set_input_type(layout_rust_proto::InputType::Search);
        input.set_enter_key_hint(layout_rust_proto::EnterKeyHint::Search);
        input.set_input_sync_trigger(layout_rust_proto::SyncTriggerType::Always);
        input.set_input_placeholder(&chrome_label("aether.docs.search_placeholder"));
        input.set_input_state_key(SEARCH_QUERY_STATE_KEY);
    }

    // Search results list container (hidden until the user types a non-empty query)
    {
        let mut results_container = card_children.push_default();
        init_node(
            &mut results_container,
            "ae_search_results",
            NodeType::Stack,
            &["ae-doc-search-results"],
        );
        results_container
            .layout_style_mut()
            .set_direction(layout_rust_proto::StackDirection::Vertical);
        results_container.layout_style_mut().set_gap(dp(2.0));
        push_state_neq_binding(
            &mut results_container,
            "conditional_render",
            SEARCH_QUERY_STATE_KEY,
            "",
        );

        // `Each` rather than a plain container: Android dispatches its repeater
        // renderer by node type name, so a Box carrying a repeater would render as
        // an ordinary box and the list would never appear.
        let mut res_children = results_container.children_mut();
        let mut repeater_node = res_children.push_default();
        init_node(&mut repeater_node, "ae_search_results_repeater", NodeType::Each, &[]);

        {
            let mut repeater = repeater_node.repeater_mut();
            repeater.set_items_state_key(SEARCH_INDEX_STATE_KEY);
            repeater.set_item_variable_name("item");

            let mut filter = repeater.filter_mut();
            filter.set_query_state_key(SEARCH_QUERY_STATE_KEY);
            filter.match_fields_mut().push("title");
            filter.match_fields_mut().push("parent_title");
            filter.match_fields_mut().push("category");
            filter.match_fields_mut().push("description");
            filter.match_fields_mut().push("keywords");
            filter.set_match_mode(layout_rust_proto::MatchMode::Substring);
            filter.set_max_results(SEARCH_MAX_RESULTS);
        }

        let mut rep_children = repeater_node.children_mut();
        let mut row_template = rep_children.push_default();
        init_doc_search_result_template(&mut row_template);
    }

    // Search footer with key shortcuts
    {
        let mut footer = card_children.push_default();
        init_node(&mut footer, "ae_doc_search_footer", NodeType::Stack, &["ae-doc-search-footer"]);
        footer.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
        footer
            .layout_style_mut()
            .set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween);

        let mut footer_children = footer.children_mut();
        {
            let mut keys_text = footer_children.push_default();
            init_text_node(
                &mut keys_text,
                "",
                "↑ ↓ Navigate  ↵ Select  ESC Close",
                &["ae-doc-helper"],
            );
        }
    }
}

/// Builds the ⌘K Search Modal dialog bound to `sys.search_modal_open`.
pub fn build_doc_search_modal() -> UINode {
    let mut dialog = UINode::new();
    init_doc_search_modal(&mut dialog.as_mut());
    dialog
}
