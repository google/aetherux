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

//! Viewport patching and upb layout parsing: components, bindings, animations, attributes.

use super::*;

#[test]
fn test_viewport_nested_patching() {
    let viewport = AetherHostState::new();

    // 1. Insert Root (parentId = "")
    viewport.apply_patch_instruction(
        0, // INSERT_NODE
        "".to_string(),
        "root".to_string(),
        0, // Box
        HashMap::new(),
        HashMap::new(), // actions
        HashMap::new(),
    );

    // 2. Insert Child under Root
    viewport.apply_patch_instruction(
        0, // INSERT_NODE
        "root".to_string(),
        "child".to_string(),
        1, // Stack
        HashMap::new(),
        HashMap::new(), // actions
        HashMap::new(),
    );

    // 3. Insert Grandchild under Child
    viewport.apply_patch_instruction(
        0, // INSERT_NODE
        "child".to_string(),
        "grandchild".to_string(),
        2, // Text
        HashMap::from([("value".to_string(), "Hello".to_string())]),
        HashMap::new(), // actions
        HashMap::new(),
    );

    // Fetch Root Node and verify recursive nesting!
    let root = viewport.get_node_proto("root").unwrap();
    assert_eq!(root.children().len(), 1);

    let child_copy = root.children().get(0).unwrap();
    assert_eq!(child_copy.id().to_str().unwrap(), "child");
    assert_eq!(child_copy.children().len(), 1);

    let grandchild_copy = child_copy.children().get(0).unwrap();
    assert_eq!(grandchild_copy.id().to_str().unwrap(), "grandchild");
    assert_eq!(grandchild_copy.text_value().to_str().unwrap(), "Hello");
}

#[test]
#[cfg(all(not(target_arch = "wasm32"), not(feature = "wasm_scripting")))]
fn test_upb_parser_patching() {
    #[allow(unused_imports)]
    use crate::ProtoSerialize;

    let viewport = std::sync::Arc::new(AetherHostState::new());
    viewport.apply_patch_instruction(
        0,
        "".to_string(),
        "root_upb".to_string(),
        1, // Stack
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
    );

    // 1. A typed UpdateNode that re-lays the root out vertically, linked as a server links the
    //    nodes it patches in.
    let linked = crate::test_link::lock();
    let mut replacement = viewport.get_node_proto("root_upb").unwrap();
    replacement.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    let replacement = linked.root(replacement).root().to_owned();
    let mut patches = crate::ProtoTreePatches::new();
    let mut patch = crate::ProtoTreePatch::new();
    let mut update = patch.update_mut();
    update.set_node_id("root_upb");
    update.set_node(replacement);
    patches.patches_mut().push(patch);

    // 2. Apply it on the copy-on-write path.
    let root_before = viewport.render_tree.load().as_ref().unwrap().root();
    let changed = viewport.apply_tree_patches(patches.serialize().unwrap()).unwrap();
    assert_eq!(changed, vec![root_before], "an update names exactly the node it replaced");

    // 3. Verify the state
    let root_id = viewport.get_root_node_id().unwrap();
    assert_eq!(root_id, "root_upb");

    let root_node = viewport.get_node_proto(&root_id).unwrap();
    assert_eq!(root_node.r#type(), layout_rust_proto::NodeType::Stack);
    assert_eq!(root_node.layout_style().direction(), layout_rust_proto::StackDirection::Vertical);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn test_upb_layout_parsing() {
    let viewport = std::sync::Arc::new(AetherHostState::new());
    let state_store = std::sync::Arc::new(StateStore::new());

    let json_input = r#"{
            "screenId": "test_search_dashboard",
            "title": "Search Dashboard",
            "root": {
                "id": "dashboard_root",
                "type": "Stack",
                "attributes": {
                    "direction": "vertical"
                },
                "children": [
                    {
                        "id": "mvp_header_box",
                        "type": "Box",
                        "attributes": {}
                    }
                ]
            }
        }"#;

    let bytes = aether_web_ssr::transcode_dynamic_layout(json_input);
    assert!(!bytes.is_empty(), "Transcoding failed");

    super::apply_serialized_layout(bytes, viewport.clone(), state_store.clone()).unwrap();

    // Verify root node in upb arena
    let root_id = viewport.get_root_node_id().unwrap();
    assert_eq!(root_id, "dashboard_root");

    let root_proto = viewport.get_node_proto(&root_id).unwrap();
    assert_eq!(root_proto.r#type(), layout_rust_proto::NodeType::Stack);
    assert!(!root_proto.has_layout_style(), "the JSON transcoder writes no styles");

    let tree_guard = viewport.render_tree.load();
    let arena_tree = tree_guard.as_ref().expect("render_tree should be published");
    assert!(arena_tree.find_by_id("dashboard_root") >= 0);
    assert!(arena_tree.find_by_id("mvp_header_box") >= 0);

    // Verify some child node
    let header_node = viewport.get_node_proto("mvp_header_box").unwrap();
    assert_eq!(header_node.r#type(), layout_rust_proto::NodeType::Box);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn test_custom_components_and_state_bindings_parsing() {
    let viewport = std::sync::Arc::new(AetherHostState::new());
    let state_store = std::sync::Arc::new(StateStore::new());

    let json_input = r#"{
            "screenId": "test_custom_screen",
            "title": "Custom Components Test",
            "root": {
                "id": "root_box",
                "type": "Box",
                "attributes": {
                    "custom_type": "GoogleMapsViewport",
                    "latitude": "37.4220",
                    "longitude": "-122.0841"
                },
                "children": [
                    {
                        "id": "label_text",
                        "type": "Text",
                        "attributes": {
                            "value": "Initial Value"
                        },
                        "stateBindings": {
                            "value": "counter_indicator_val"
                        }
                    }
                ]
            }
        }"#;

    let pb_bytes = aether_web_ssr::transcode_dynamic_layout(json_input);
    assert!(!pb_bytes.is_empty(), "Transcoding failed");

    super::apply_serialized_layout(pb_bytes, viewport.clone(), state_store.clone()).unwrap();

    let root_id = viewport.get_root_node_id().unwrap();
    assert_eq!(root_id, "root_box");

    let root_proto = viewport.get_node_proto(&root_id).unwrap();
    assert_eq!(root_proto.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(root_proto.custom_type().to_str().unwrap(), "GoogleMapsViewport");
    assert_eq!(
        root_proto.component_props().get("latitude").map(|v| v.string_value().to_str().unwrap()),
        Some("37.4220")
    );
    assert_eq!(
        root_proto.component_props().get("longitude").map(|v| v.string_value().to_str().unwrap()),
        Some("-122.0841")
    );

    let child_proto = viewport.get_node_proto("label_text").unwrap();
    assert_eq!(child_proto.r#type(), layout_rust_proto::NodeType::Text);
    assert_eq!(child_proto.text_value().to_str().unwrap(), "Initial Value");
    viewport.ensure_archetype_maps_materialized();
    let bindings = viewport.reactive_ast_bindings.lock().unwrap();
    assert!(bindings.contains_key("counter_indicator_val"));
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn test_animations_gestures_and_pagination_parsing() {
    let viewport = std::sync::Arc::new(AetherHostState::new());
    let state_store = std::sync::Arc::new(StateStore::new());

    let json_input = r##"{
            "screenId": "test_gaps_screen",
            "title": "API Gaps Test",
            "root": {
                "id": "scroll_list",
                "type": "ScrollView",
                "attributes": {
                    "width": "100%",
                    "height": "match_parent",
                    "scrollOnEndReached": "load_more_items();",
                    "scrollEndReachedThreshold": "150.0",
                    "scrollIsLoadingKey": "is_loading_data"
                },
                "children": [
                    {
                        "id": "animated_card",
                        "type": "Box",
                        "attributes": {
                            "background": "#ffffff",
                            "animationTriggerKey": "card_expanded_state",
                            "animationDurationMs": "350",
                            "animationCurve": "spring",
                            "animationProperties": "height,opacity",
                            "animationStartValues": "100,0.5",
                            "animationEndValues": "300,1.0",
                            "gestureOnDoubleTap": "like_card_action()",
                            "gestureDragXKey": "drag_card_x_pos",
                            "gestureDragYKey": "drag_card_y_pos"
                        }
                    }
                ]
            }
        }"##;

    let pb_bytes = aether_web_ssr::transcode_dynamic_layout(json_input);
    assert!(!pb_bytes.is_empty(), "Transcoding failed");

    super::apply_serialized_layout(pb_bytes, viewport.clone(), state_store.clone()).unwrap();

    // Script-only handlers travel as `Action{trigger, script_payload}`;
    // the deprecated string fields are never written.
    fn script_of(node: &layout_rust_proto::UINode, trigger: &str) -> Option<String> {
        node.actions()
            .iter()
            .find(|a| a.trigger().to_str().unwrap_or("") == trigger)
            .map(|a| a.script_payload().to_str().unwrap_or("").to_string())
    }

    // Verify scroll pagination properties on the root node
    let root_id = viewport.get_root_node_id().unwrap();
    assert_eq!(root_id, "scroll_list");
    let root_proto = viewport.get_node_proto(&root_id).unwrap();
    assert_eq!(root_proto.r#type(), layout_rust_proto::NodeType::ScrollView);
    assert_eq!(script_of(&root_proto, "onEndReached").as_deref(), Some("load_more_items();"));
    assert!(root_proto.scroll_on_end_reached().is_empty());
    assert_eq!(root_proto.scroll_end_reached_threshold(), 150.0);
    assert_eq!(root_proto.scroll_is_loading_key().to_str().unwrap(), "is_loading_data");

    // Verify animation and gesture properties on the child card node
    let card_proto = viewport.get_node_proto("animated_card").unwrap();
    assert_eq!(card_proto.r#type(), layout_rust_proto::NodeType::Box);
    assert_eq!(card_proto.animation().duration_ms(), 350);
    assert_eq!(card_proto.animation().curve().to_str().unwrap(), "spring");

    assert_eq!(script_of(&card_proto, "onDoubleTap").as_deref(), Some("like_card_action()"));
    assert!(card_proto.gesture().on_double_tap().is_empty());
    assert_eq!(card_proto.gesture().drag_x_key().to_str().unwrap(), "drag_card_x_pos");
    assert_eq!(card_proto.gesture().drag_y_key().to_str().unwrap(), "drag_card_y_pos");
}

/// A node built from an attribute map with script-only scroll-end /
/// gesture handlers carries them as `Action{trigger, script_payload}`.
/// The deprecated `scroll_on_end_reached` / `GestureConfig.on_double_tap`
/// / `on_long_press` string fields are left empty, and re-applying the map
/// updates the existing `Action` instead of appending a duplicate.
#[test]
fn test_attribute_map_handlers_become_typed_actions() {
    fn script_of(node: &layout_rust_proto::UINode, trigger: &str) -> Vec<String> {
        node.actions()
            .iter()
            .filter(|a| a.trigger().to_str().unwrap_or("") == trigger)
            .map(|a| {
                assert!(a.commands().is_empty(), "{trigger} must be script-only");
                a.script_payload().to_str().unwrap_or("").to_string()
            })
            .collect()
    }

    let mut attrs: HashMap<String, String> = HashMap::new();
    attrs.insert("scrollOnEndReached".to_string(), "loadMore()".to_string());
    attrs.insert("scrollIsLoadingKey".to_string(), "isLoading".to_string());
    attrs.insert("gestureOnDoubleTap".to_string(), "likeCard()".to_string());
    attrs.insert("onLongPress".to_string(), "openMenu()".to_string());
    attrs.insert("gestureDragXKey".to_string(), "dragX".to_string());
    let mut node = super::create_proto_node(
        "list",
        ClientNodeType::ScrollView,
        &attrs,
        &HashMap::new(),
        &HashMap::new(),
    );

    assert_eq!(script_of(&node, "onEndReached"), vec!["loadMore()".to_string()]);
    assert_eq!(script_of(&node, "onDoubleTap"), vec!["likeCard()".to_string()]);
    assert_eq!(script_of(&node, "onLongPress"), vec!["openMenu()".to_string()]);
    assert!(node.scroll_on_end_reached().is_empty(), "deprecated string field must not be written");
    assert!(
        node.gesture().on_double_tap().is_empty(),
        "deprecated string field must not be written"
    );
    assert!(
        node.gesture().on_long_press().is_empty(),
        "deprecated string field must not be written"
    );
    assert_eq!(node.scroll_is_loading_key().to_str().unwrap(), "isLoading");
    assert_eq!(node.gesture().drag_x_key().to_str().unwrap(), "dragX");
    // Handler keys are consumed, not leaked into component_props.
    for key in ["scrollOnEndReached", "gestureOnDoubleTap", "onLongPress"] {
        assert!(node.component_props().get(key).is_none(), "{key} leaked into component_props");
    }

    // The `onEndReached` alias and the patch path (is_new_node = false)
    // update the existing Action in place.
    let mut patch: HashMap<String, String> = HashMap::new();
    patch.insert("onEndReached".to_string(), "loadMore(2)".to_string());
    super::apply_attributes_to_proto_node(
        node.as_mut(),
        &patch,
        &HashMap::new(),
        &HashMap::new(),
        false,
    );
    assert_eq!(script_of(&node, "onEndReached"), vec!["loadMore(2)".to_string()]);
    assert_eq!(node.actions().len(), 3);
}

#[test]
fn rich_text_runs_become_styled_runs_from_components() {
    let mut node = layout_rust_proto::UINode::new();
    node.set_type(layout_rust_proto::NodeType::Text);
    for (tag, weight, url) in [("b", 700, ""), ("link", 0, "/terms")] {
        let mut style = layout_rust_proto::StyledRun::new();
        if weight > 0 {
            style.set_weight(weight);
        }
        if !url.is_empty() {
            style.set_link_url(url);
        }
        let mut component = layout_rust_proto::RichTextComponent::new();
        component.set_tag(tag);
        component.set_style(style);
        node.rich_text_components_mut().push(component);
    }
    let mut attrs: HashMap<String, String> = HashMap::new();
    attrs.insert("value".to_string(), "Read the terms now".to_string());
    attrs.insert(
            ATTR_RICH_RUNS.to_string(),
            r#"[{"tag":"link","start":9,"length":9},{"tag":"b","start":9,"length":5},{"tag":"zz","start":0,"length":4}]"#
                .to_string(),
        );
    super::apply_attributes_to_proto_node(
        node.as_mut(),
        &attrs,
        &HashMap::new(),
        &HashMap::new(),
        true,
    );
    assert_eq!(node.text_value().to_str().unwrap(), "Read the terms now");
    let runs: Vec<(i32, i32, String, i32)> = node
        .styled_runs()
        .iter()
        .map(|r| {
            (r.start_index(), r.length(), r.link_url().to_str().unwrap().to_string(), r.weight())
        })
        .collect();
    // Unknown tags render unstyled; outer runs come first.
    assert_eq!(runs, vec![(9, 9, "/terms".to_string(), 0), (9, 5, String::new(), 700)]);

    // A locale change re-evaluates the runs and replaces the old spans.
    attrs.insert(ATTR_RICH_RUNS.to_string(), "[]".to_string());
    super::apply_attributes_to_proto_node(
        node.as_mut(),
        &attrs,
        &HashMap::new(),
        &HashMap::new(),
        false,
    );
    assert!(node.styled_runs().is_empty());
}

#[test]
fn test_apply_attributes_lays_out_attributed_value() {
    let mut node = layout_rust_proto::UINode::new();
    node.set_id("t");
    node.set_type(layout_rust_proto::NodeType::Text);
    // Stale compile-time runs and text are replaced wholesale.
    node.set_text_value("old");
    let mut stale = layout_rust_proto::StyledRun::new();
    stale.set_length(3);
    stale.set_weight(900);
    node.styled_runs_mut().push(stale);
    let value = serde_json::json!({
        "t": "Hi @sam :wave:",
        "r": [
            {"s": 3, "l": 4, "color": "#ff0000", "cmd": ["log", "open_sam"], "weight": 700},
            {"s": 3, "l": 4, "bg": "var(--zz-no-such-token, #00ff00)", "bgRadius": 4, "sem": "mark"},
            {"s": 8, "l": 6, "att": {"src": "client_resource://WAVE", "w": 16, "h": 18,
                                     "align": "center", "alt": "wave"}},
            {"s": 0, "l": 2, "italic": true, "underline": true, "strike": true, "mono": true,
             "decoStyle": "wavy", "family": "Custom Sans", "tracking": 0.5, "size": 13,
             "link": "https://e.com"}
        ]
    });
    let mut attrs: HashMap<String, String> = HashMap::new();
    attrs.insert("text".to_string(), "ignored".to_string());
    attrs.insert(ATTR_ATTRIBUTED.to_string(), value.to_string());
    super::apply_attributes_to_proto_node(
        node.as_mut(),
        &attrs,
        &HashMap::new(),
        &HashMap::new(),
        false,
    );
    assert_eq!(node.text_value(), "Hi @sam \u{FFFC}");
    let runs: Vec<_> = node.styled_runs().iter().collect();
    assert_eq!(runs.len(), 3, "{runs:?}");
    let (first, sam, wave) = (runs[0], runs[1], runs[2]);
    assert_eq!((first.start_index(), first.length()), (0, 2));
    assert!(first.italic() && first.strikethrough() && first.monospace());
    assert_eq!(first.underline(), "underline");
    assert_eq!(first.decoration_style(), layout_rust_proto::TextDecorationStyle::Wavy);
    assert_eq!(first.font_family(), "Custom Sans");
    assert_eq!((first.letter_spacing(), first.font_size()), (0.5, 13.0));
    assert_eq!(first.link_url(), "https://e.com");

    assert_eq!((sam.start_index(), sam.length()), (3, 4));
    assert_eq!(sam.font_color(), 0xFFFF0000);
    assert_eq!(sam.background_color(), 0xFF00FF00, "unknown token takes its fallback");
    assert_eq!((sam.background_radius(), sam.weight()), (4.0, 700));
    assert_eq!(sam.semantic_tag(), layout_rust_proto::SemanticTag::Mark);
    let tap = sam.actions().get(0).unwrap();
    assert_eq!(tap.trigger(), "onTap");
    let refs = tap.commands_ref().list_expr();
    let keys: Vec<String> =
        refs.elements().iter().map(|e| e.const_expr().string_value().to_string()).collect();
    assert_eq!(keys, ["log", "open_sam"]);

    assert_eq!((wave.start_index(), wave.length()), (8, 1));
    let att = wave.attachment();
    assert_eq!(att.url(), "client_resource://WAVE");
    assert_eq!((att.width().dp(), att.height().dp()), (16.0, 18.0));
    assert_eq!(att.align(), layout_rust_proto::InlineAttachmentAlign::Center);
    assert_eq!(att.alt(), "wave");

    // A plain string is text without runs.
    attrs.insert(ATTR_ATTRIBUTED.to_string(), "plain".to_string());
    super::apply_attributes_to_proto_node(
        node.as_mut(),
        &attrs,
        &HashMap::new(),
        &HashMap::new(),
        false,
    );
    assert_eq!(node.text_value(), "plain");
    assert!(node.styled_runs().is_empty());
}

#[test]
fn test_apply_attributes_writes_run_bindings_and_truncation_text() {
    let run = |start: i32, length: i32, id: &str| {
        let mut r = layout_rust_proto::StyledRun::new();
        r.set_start_index(start);
        r.set_length(length);
        r.set_binding_id(id);
        r
    };
    let mut node = layout_rust_proto::UINode::new();
    node.set_type(layout_rust_proto::NodeType::Text);
    node.styled_runs_mut().push(run(0, 2, "1"));
    node.styled_runs_mut().push(run(2, 2, "12"));
    node.styled_runs_mut().push(run(4, 1, ""));
    let mut attachment = layout_rust_proto::StyledRun::new();
    attachment.set_start_index(5);
    attachment.set_length(1);
    attachment.set_binding_id("2");
    attachment.attachment_mut().set_url("https://a/old.png");
    node.styled_runs_mut().push(attachment);
    let mut indicator = layout_rust_proto::TruncationIndicator::new();
    indicator.set_text("old");
    indicator.styled_runs_mut().push(run(0, 0, "t1"));
    node.set_truncation_indicator(indicator);

    let mut attrs: HashMap<String, String> = HashMap::new();
    attrs.insert("value".to_string(), "abcd e\u{FFFC}".to_string());
    attrs.insert("run:1:color".to_string(), "#FF0000".to_string());
    attrs.insert("run:12:fontSize".to_string(), "18".to_string());
    attrs.insert("run:2:attachmentUrl".to_string(), "https://a/new.png".to_string());
    attrs.insert("run:t1:color".to_string(), "#00FF00".to_string());
    attrs.insert(ATTR_TRUNCATION_TEXT.to_string(), "…more".to_string());
    super::apply_attributes_to_proto_node(
        node.as_mut(),
        &attrs,
        &HashMap::new(),
        &HashMap::new(),
        true,
    );
    let runs: Vec<_> = node.styled_runs().iter().collect();
    assert_eq!(runs[0].font_color(), 0xFFFF0000);
    assert!(!runs[0].has_font_size());
    assert!(!runs[1].has_font_color(), "`1` must not match `12`");
    assert_eq!(runs[1].font_size(), 18.0);
    assert!(!runs[2].has_font_color() && !runs[2].has_font_size());
    assert_eq!(runs[3].attachment().url().to_str().unwrap(), "https://a/new.png");
    let indicator = node.truncation_indicator();
    assert_eq!(indicator.text().to_str().unwrap(), "…more");
    assert_eq!(indicator.styled_runs().get(0).unwrap().font_color(), 0xFF00FF00);
    // The bindings are not written anywhere else.
    assert!(!node.component_props().contains_key("truncationText"));
    assert!(!node.component_props().contains_key("run:1:color"));

    // A value that does not parse (an unset binding) clears the field: the run inherits.
    attrs.insert("run:1:color".to_string(), "null".to_string());
    attrs.insert("run:12:fontSize".to_string(), "".to_string());
    super::apply_attributes_to_proto_node(
        node.as_mut(),
        &attrs,
        &HashMap::new(),
        &HashMap::new(),
        false,
    );
    let runs: Vec<_> = node.styled_runs().iter().collect();
    assert!(!runs[0].has_font_color());
    assert!(!runs[1].has_font_size());
}

#[test]
fn sync_trigger_attribute_defaults_to_always_and_accepts_commit_words() {
    let parse = |key: &str, value: &str| {
        let mut node = layout_rust_proto::UINode::new();
        node.set_type(layout_rust_proto::NodeType::Input);
        let mut attrs: HashMap<String, String> = HashMap::new();
        attrs.insert(key.to_string(), value.to_string());
        super::apply_attributes_to_proto_node(
            node.as_mut(),
            &attrs,
            &HashMap::new(),
            &HashMap::new(),
            true,
        );
        node.input_sync_trigger()
    };
    use layout_rust_proto::SyncTriggerType;
    const ALWAYS: SyncTriggerType = SyncTriggerType::Always;
    const ON_COMMIT: SyncTriggerType = SyncTriggerType::OnCommit;
    // No attribute: the proto default, live per-keystroke sync.
    let mut bare = layout_rust_proto::UINode::new();
    bare.set_type(layout_rust_proto::NodeType::Input);
    assert_eq!(bare.input_sync_trigger(), ALWAYS);
    for key in ["syncTrigger", "inputSyncTrigger", "sync_trigger", "sync-trigger"] {
        for word in ["onBlur", "blur", "onCommit", "commit", "submit", "SyncTrigger.OnBlur"] {
            assert_eq!(parse(key, word), ON_COMMIT, "{key}={word}");
        }
        for word in ["onChange", "always", "input", "keystroke"] {
            assert_eq!(parse(key, word), ALWAYS, "{key}={word}");
        }
    }
}
