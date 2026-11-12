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

//! The accepted dialects: React Native components and `StyleSheet`, StyleX, Expo haptics, clipboard
//! and camera, with and without their imports; four spellings of one screen compile to the same
//! screen.
//!
//! Split out of `lib.rs`'s tests (Stage 2.2); a child of `crate::tests`, so
//! `use super::*` sees the crate root and the shared SSR helpers.
#![cfg(test)]

use super::*;

#[test]
fn react_native_components_and_stylesheet_lower_to_aether_nodes() {
    use layout_rust_proto::{CommandType, NodeType, UIScreen};
    use protobuf::Parse;

    let tsx = r##"
            import React, { useState } from 'react';
            import {
                View,
                Text,
                TouchableOpacity,
                TextInput,
                Image,
                Modal,
                FlatList,
                StyleSheet,
                Alert,
                Platform,
                Dimensions,
            } from 'react-native';

            const styles = StyleSheet.create({
                container: {
                    flex: 1,
                    backgroundColor: '#ffffff',
                    borderWidth: 2,
                    borderColor: '#000000',
                    borderStyle: 'solid',
                    paddingHorizontal: 12,
                    paddingVertical: 8,
                },
                headerText: {
                    fontSize: 20,
                    fontWeight: 'bold',
                    color: '#111111',
                },
                card: {
                    padding: 16,
                    borderRadius: 8,
                }
            });

            export default function App() {
                const [query, setQuery] = useState('');
                const [showModal, setShowModal] = useState(false);
                const items = [{ id: '1', title: 'Item 1' }];

                return (
                    <View id="root_view" style={[styles.container, styles.card]}>
                        <Text id="hdr" style={styles.headerText}>React Native Title</Text>
                        <TouchableOpacity
                            id="touch_btn"
                            onPress={() => Alert.alert('Action Alert', 'You tapped the button!')}
                        >
                            <Text>Tap Me</Text>
                        </TouchableOpacity>
                        <TextInput
                            id="search_input"
                            placeholder="Type here..."
                            placeholderTextColor="#888888"
                            secureTextEntry
                            onChangeText={setQuery}
                        />
                        <Image
                            id="hero_img"
                            source={{ uri: 'https://images.example.com/logo.png' }}
                        />
                        <Modal id="dialog_modal" visible={showModal}>
                            <Text>Modal Body</Text>
                        </Modal>
                        <FlatList
                            id="item_list"
                            data={items}
                            renderItem={({ item, index }) => (
                                <Text id={index}>{item.title}</Text>
                            )}
                        />
                    </View>
                );
            }
        "##;

    let pb_bytes = compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Parity)
        .expect("React Native compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    // 1. Root View & StyleSheet array resolution: [styles.container, styles.card]
    assert_eq!(root.r#type(), NodeType::Box);
    assert_eq!(root.id().to_str().unwrap(), "root_view");
    assert_eq!(root.layout_style().flex_grow(), 1.0);
    assert_eq!(root.layout_style().flex_shrink(), 1.0);
    assert!(root.layout_style().has_border());
    assert_eq!(root.layout_style().border().width(), 2.0);
    // styles.card overrides padding to 16
    assert_eq!(root.layout_style().padding().top().dp(), 16.0);
    assert_eq!(root.layout_style().padding().bottom().dp(), 16.0);
    assert_eq!(root.layout_style().padding().left().dp(), 16.0);
    assert_eq!(root.layout_style().padding().right().dp(), 16.0);

    let children = root.children();
    assert_eq!(children.len(), 6);

    // 2. Text with styles.headerText
    let hdr = children.get(0).unwrap();
    assert_eq!(hdr.r#type(), NodeType::Text);
    assert_eq!(hdr.id().to_str().unwrap(), "hdr");
    assert_eq!(hdr.text_value().to_str().unwrap(), "React Native Title");
    assert_eq!(hdr.layout_style().text_style().font_size().dp(), 20.0);
    assert_eq!(hdr.layout_style().text_style().font_weight(), 700);

    // 3. TouchableOpacity with onPress and Alert.alert
    let touch_btn = children.get(1).unwrap();
    assert_eq!(touch_btn.r#type(), NodeType::Box);
    assert_eq!(touch_btn.id().to_str().unwrap(), "touch_btn");
    assert_eq!(touch_btn.actions().len(), 1);
    let act = touch_btn.actions().get(0).unwrap();
    assert_eq!(act.trigger().to_str().unwrap(), "onPress");
    assert_eq!(act.commands().len(), 1);
    let cmd = act.commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::Dialog);
    assert_eq!(cmd.dialog_params().title().to_str().unwrap(), "Action Alert");
    assert_eq!(cmd.dialog_params().message().to_str().unwrap(), "You tapped the button!");

    // 4. TextInput with placeholderTextColor, secureTextEntry, onChangeText
    let input_node = children.get(2).unwrap();
    assert_eq!(input_node.r#type(), NodeType::Input);
    assert_eq!(input_node.id().to_str().unwrap(), "search_input");
    assert_eq!(input_node.input_type(), layout_rust_proto::InputType::Password);
    assert_eq!(
        input_node
            .component_props()
            .get("placeholderTextColor")
            .unwrap()
            .string_value()
            .to_str()
            .unwrap(),
        "#888888"
    );
    assert!(!input_node.input_state_key().is_empty());

    // 5. Image with source={{ uri }}
    let img_node = children.get(3).unwrap();
    assert_eq!(img_node.r#type(), NodeType::Image);
    assert_eq!(img_node.id().to_str().unwrap(), "hero_img");
    assert_eq!(img_node.url().to_str().unwrap(), "https://images.example.com/logo.png");
    // Typed only: `source` is not duplicated into either untyped map.
    assert!(
        img_node.html_passthrough().get("source").is_none()
            && img_node.component_props().get("source").is_none()
    );

    // 6. Modal with visible
    let modal_node = children.get(4).unwrap();
    assert_eq!(modal_node.r#type(), NodeType::Dialog);
    assert_eq!(modal_node.id().to_str().unwrap(), "dialog_modal");
    assert!(modal_node.dialog_modal());
    assert!(!modal_node.dialog_visible_key().is_empty());

    // 7. FlatList with data and renderItem
    let list_node = children.get(5).unwrap();
    assert_eq!(list_node.r#type(), NodeType::Each);
    assert_eq!(list_node.id().to_str().unwrap(), "item_list");
    assert_eq!(list_node.repeater().items_state_key().to_str().unwrap(), "items");
    assert_eq!(list_node.repeater().item_variable_name().to_str().unwrap(), "item");
    assert_eq!(list_node.repeater().index_variable_name().to_str().unwrap(), "index");
    assert_eq!(list_node.children().len(), 1);

    // 8. SSR HTML rendering roundtrip
    let artifacts = ssr_artifacts(&pb_bytes, "/react-native-demo");

    let html = &artifacts.shell_root_html;
    assert!(html.contains("React Native Title"), "Missing RN title in HTML: {}", html);
    assert!(html.contains("Tap Me"), "Missing Tap Me in HTML: {}", html);
    assert!(html.contains("type=\"password\""), "Missing password type in HTML: {}", html);
}

#[test]
fn test_stylex_create_and_no_overeager_matches() {
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;

    let tsx = r##"
            import * as stylex from '@stylexjs/stylex';

            // Overeager name that should NOT be treated as a stylesheet
            const lifestyleGuide = {
                card: {
                    padding: 99,
                    backgroundColor: '#ff0000',
                }
            };

            const styles = stylex.create({
                container: {
                    padding: 16,
                    backgroundColor: '#ffffff',
                    borderRadius: 8,
                },
                header: {
                    fontSize: 24,
                    color: '#333333',
                }
            });

            export default function App() {
                return (
                    <div id="root" {...stylex.props(styles.container)}>
                        <h1 id="title" style={styles.header}>StyleX Heading</h1>
                        <p id="desc">Description text</p>
                    </div>
                );
            }
        "##;

    let pb_bytes = compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Parity)
        .expect("StyleX compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    assert_eq!(root.id().to_str().unwrap(), "root");
    // styles.container has padding 16, NOT 99 from lifestyleGuide
    assert_eq!(root.layout_style().padding().top().dp(), 16.0);
    assert_eq!(root.layout_style().padding().bottom().dp(), 16.0);
    assert_eq!(root.layout_style().padding().left().dp(), 16.0);
    assert_eq!(root.layout_style().padding().right().dp(), 16.0);
    assert_eq!(root.layout_style().radius().top_left().dp(), 8.0);

    let children = root.children();
    let title = children.get(0).unwrap();
    assert_eq!(title.id().to_str().unwrap(), "title");
    assert_eq!(title.layout_style().text_style().font_size().dp(), 24.0);
}

#[test]
fn react_native_components_lower_without_imports() {
    use layout_rust_proto::{NodeType, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
            export default function App() {
                return (
                    <View id="v1">
                        <Text id="t1">Zero Import RN</Text>
                        <TouchableOpacity id="b1" onPress={() => Alert.alert('Hello')}>
                            <Text>Press</Text>
                        </TouchableOpacity>
                    </View>
                );
            }
        "#;

    let pb_bytes = compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Parity)
        .expect("Zero import compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Box);
    assert_eq!(root.children().len(), 2);
    assert_eq!(root.children().get(0).unwrap().r#type(), NodeType::Text);
    assert_eq!(root.children().get(1).unwrap().r#type(), NodeType::Box);
    assert_eq!(
        root.children().get(1).unwrap().actions().get(0).unwrap().trigger().to_str().unwrap(),
        "onPress"
    );
}

#[test]
fn expo_haptics_and_clipboard_lower_to_native_commands() {
    use layout_rust_proto::{CommandType, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
            import * as Haptics from 'expo-haptics';
            import * as Clipboard from 'expo-clipboard';

            export default function ActionsScreen() {
                return (
                    <View id="root">
                        <TouchableOpacity
                            id="btn_haptic_impact"
                            onPress={() => Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light)}
                        >
                            <Text>Impact</Text>
                        </TouchableOpacity>
                        <TouchableOpacity
                            id="btn_haptic_notification"
                            onPress={() => Haptics.notificationAsync(Haptics.NotificationFeedbackType.Success)}
                        >
                            <Text>Notify</Text>
                        </TouchableOpacity>
                        <TouchableOpacity
                            id="btn_haptic_selection"
                            onPress={() => Haptics.selectionAsync()}
                        >
                            <Text>Select</Text>
                        </TouchableOpacity>
                        <TouchableOpacity
                            id="btn_clipboard_set"
                            onPress={() => Clipboard.setStringAsync('Copied via Expo Clipboard')}
                        >
                            <Text>Copy</Text>
                        </TouchableOpacity>
                    </View>
                );
            }
        "#;

    let pb_bytes = compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Parity)
        .expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let children = root.children();
    assert_eq!(children.len(), 4);

    // 1. Haptics.impactAsync(Light)
    let btn_impact = children.get(0).unwrap();
    let act_impact = btn_impact.actions().get(0).unwrap();
    assert_eq!(act_impact.trigger().to_str().unwrap(), "onPress");
    let cmd_impact = act_impact.commands().get(0).unwrap();
    assert_eq!(cmd_impact.r#type(), CommandType::Haptic);
    assert_eq!(cmd_impact.haptic_params().pattern(), layout_rust_proto::HapticPattern::ImpactLight);

    // 2. Haptics.notificationAsync(Success)
    let btn_notify = children.get(1).unwrap();
    let act_notify = btn_notify.actions().get(0).unwrap();
    let cmd_notify = act_notify.commands().get(0).unwrap();
    assert_eq!(cmd_notify.r#type(), CommandType::Haptic);
    assert_eq!(
        cmd_notify.haptic_params().pattern(),
        layout_rust_proto::HapticPattern::NotificationSuccess
    );

    // 3. Haptics.selectionAsync()
    let btn_select = children.get(2).unwrap();
    let act_select = btn_select.actions().get(0).unwrap();
    let cmd_select = act_select.commands().get(0).unwrap();
    assert_eq!(cmd_select.r#type(), CommandType::Haptic);
    assert_eq!(cmd_select.haptic_params().pattern(), layout_rust_proto::HapticPattern::Selection);

    // 4. Clipboard.setStringAsync(...)
    let btn_clip = children.get(3).unwrap();
    let act_clip = btn_clip.actions().get(0).unwrap();
    let cmd_clip = act_clip.commands().get(0).unwrap();
    assert_eq!(cmd_clip.r#type(), CommandType::Clipboard);
    assert_eq!(
        cmd_clip.clipboard_params().action(),
        layout_rust_proto::clipboard_params::Action::Write
    );
    assert_eq!(cmd_clip.clipboard_params().text().to_str().unwrap(), "Copied via Expo Clipboard");
}

#[test]
fn expo_camera_view_and_permissions_lower_to_camera_node_and_state() {
    use layout_rust_proto::{CommandType, NodeType, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
            import { CameraView, useCameraPermissions } from 'expo-camera';

            export default function CameraScreen() {
                const [permission, requestPermission] = useCameraPermissions();

                return (
                    <View id="root">
                        <CameraView
                            id="cam_view"
                            facing="back"
                            barcodeScannerSettings={{ barcodeTypes: ['qr', 'code128'] }}
                            onBarcodeScanned={(result) => console.log(result)}
                        />
                        <TouchableOpacity id="perm_btn" onPress={requestPermission}>
                            <Text>Request Permission</Text>
                        </TouchableOpacity>
                    </View>
                );
            }
        "#;

    let pb_bytes = compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Parity)
        .expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");

    // The first paint says nobody has asked the OS yet (D6): the
    // permission is `undetermined`, not a fabricated `granted`.
    let perm_val =
        screen.initial_state().get("permission").expect("Missing permission in initial_state");
    assert!(perm_val.has_struct_value(), "the permission is a native struct: {perm_val:?}");
    let perm_json = aether_literal_json::literal_value_to_json(&perm_val);
    assert_eq!(perm_json["granted"], false);
    assert_eq!(perm_json["status"], "undetermined");
    assert_eq!(perm_json["canAskAgain"], true);

    let root = screen.root();
    let children = root.children();
    assert_eq!(children.len(), 2);

    // Verify CameraView lowered to CameraView primitive
    let cam = children.get(0).unwrap();
    assert_eq!(cam.r#type(), NodeType::CameraView);
    assert_eq!(cam.id().to_str().unwrap(), "cam_view");
    assert!(cam.class_selectors().iter().any(|c| c.to_str().unwrap() == "camera-view"));
    // `facing` lands on the typed `camera_facing` field (140); Android and
    // iOS read only that field, never `component_props`.
    assert_eq!(cam.camera_facing(), layout_rust_proto::CameraFacing::Back);
    assert!(cam.component_props().get("facing").is_none());

    // Verify barcodeScannerSettings JSON
    let settings_str = cam
        .component_props()
        .get("barcodeScannerSettings")
        .unwrap()
        .string_value()
        .to_str()
        .unwrap();
    let settings_json: serde_json::Value =
        serde_json::from_str(settings_str).expect("Valid JSON for barcodeScannerSettings");
    let types = settings_json["barcodeTypes"].as_array().expect("barcodeTypes is array");
    assert_eq!(types.len(), 2);
    assert_eq!(types[0], "qr");
    assert_eq!(types[1], "code128");

    // Verify onBarcodeScanned action trigger
    assert_eq!(cam.actions().len(), 1);
    let act = cam.actions().get(0).unwrap();
    assert_eq!(act.trigger().to_str().unwrap(), "onBarcodeScanned");

    // `requestPermission` is the typed camera command, and it stores the
    // OS's answer in the permission's own state key.
    let perm_btn = children.get(1).unwrap();
    let perm_act = perm_btn.actions().get(0).unwrap();
    let perm_cmd = perm_act.commands().get(0).unwrap();
    assert_eq!(perm_cmd.r#type(), CommandType::Camera);
    assert_eq!(
        perm_cmd.camera_params().action(),
        layout_rust_proto::camera_params::Action::RequestPermission
    );
    assert_eq!(perm_cmd.camera_params().target_state_key().to_str().unwrap(), "permission");
}

#[test]
fn a_camera_permission_request_call_targets_the_permission_key_unless_told_otherwise() {
    use layout_rust_proto::{CommandType, UIScreen};
    use protobuf::Parse;

    // A script-tier handler gives the route a script module, so the prelude is emitted.
    let tsx = r#"
            export default function CameraScreen() {
                const [permission, requestPermission] = useCameraPermissions();
                const [n, setN] = useState(0);
                return (
                    <View id="root">
                        <Button id="ask" onPress={() => requestPermission()}>Ask</Button>
                        <Button id="ask_elsewhere" onPress={() => requestPermission({ targetStateKey: "cam" })}>Ask</Button>
                        <Button id="count" onPress={() => { while (false) {} setN(n + 1); }}>{n}</Button>
                        <Text id="t">{permission.status}</Text>
                    </View>
                );
            }
        "#;
    let pb_bytes = compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Parity)
        .expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let children = root.children();
    let command_of = |i: usize| {
        let node = children.get(i).unwrap();
        let act = node.actions().get(0).unwrap();
        let cmd = act.commands().get(0).unwrap();
        assert_eq!(cmd.r#type(), CommandType::Camera);
        assert_eq!(
            cmd.camera_params().action(),
            layout_rust_proto::camera_params::Action::RequestPermission
        );
        cmd.camera_params().target_state_key().to_str().unwrap().to_owned()
    };
    assert_eq!(command_of(0), "permission");
    assert_eq!(command_of(1), "cam");

    // The script tier invents nothing either: no stub answers `granted`
    // on its own, and the request function publishes the runtime's
    // answer to the permission's key.
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(!module.is_empty(), "the route is expected to have a script module");
    assert!(!module.contains("status: \"granted\""), "{module}");
    assert!(module.contains("status: \"undetermined\""), "{module}");
    assert!(module.contains(r#"Aether.write("permission", r);"#), "{module}");
}

#[test]
fn expo_components_lower_without_imports() {
    use layout_rust_proto::{CommandType, NodeType, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
            export default function App() {
                return (
                    <View id="v1">
                        <CameraView id="cam" facing="front" />
                        <TouchableOpacity id="hapt" onPress={() => Haptics.selectionAsync()}>
                            <Text>Haptic</Text>
                        </TouchableOpacity>
                        <TouchableOpacity id="clip" onPress={() => Clipboard.setStringAsync('Zero Import')}>
                            <Text>Copy</Text>
                        </TouchableOpacity>
                    </View>
                );
            }
        "#;

    let pb_bytes = compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Parity)
        .expect("Zero import Expo compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3);

    let cam = root.children().get(0).unwrap();
    assert_eq!(cam.r#type(), NodeType::CameraView);
    assert_eq!(cam.camera_facing(), layout_rust_proto::CameraFacing::Front);
    assert!(cam.component_props().get("facing").is_none());

    let hapt = root.children().get(1).unwrap();
    let hapt_cmd = hapt.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(hapt_cmd.r#type(), CommandType::Haptic);
    assert_eq!(hapt_cmd.haptic_params().pattern(), layout_rust_proto::HapticPattern::Selection);

    let clip = root.children().get(2).unwrap();
    let clip_cmd = clip.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(clip_cmd.r#type(), CommandType::Clipboard);
    assert_eq!(
        clip_cmd.clipboard_params().action(),
        layout_rust_proto::clipboard_params::Action::Write
    );
    assert_eq!(clip_cmd.clipboard_params().text().to_str().unwrap(), "Zero Import");

    // SSR HTML rendering roundtrip
    let artifacts = ssr_artifacts(&pb_bytes, "/expo-demo");

    let html = &artifacts.shell_root_html;
    assert!(html.contains("id=\"cam\""), "Missing cam id in HTML: {}", html);
    assert!(html.contains("camera-view"), "Missing camera-view in HTML: {}", html);
}

#[test]
fn four_dialects_of_one_screen_compile_to_the_same_screen() {
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;

    let canonical_tsx = r#"
            import Aether, { Box, Text, haptic, clipboard } from 'aetherux';

            export default function App() {
                return (
                    <Box id="root">
                        <Text id="title">Universal Parity Screen</Text>
                        <Box id="btn_haptic" onPress={() => Aether.haptics('light')}>
                            <Text id="lbl_haptic">Haptic Feedback</Text>
                        </Box>
                        <Box id="btn_clipboard" onPress={() => Aether.clipboard.writeText('Parity Success')}>
                            <Text id="lbl_clipboard">Copy Text</Text>
                        </Box>
                    </Box>
                );
            }
        "#;

    let web_tsx = r#"
            export default function App() {
                return (
                    <div id="root">
                        <span id="title">Universal Parity Screen</span>
                        <div id="btn_haptic" onPress={() => navigator.vibrate('light')}>
                            <span id="lbl_haptic">Haptic Feedback</span>
                        </div>
                        <div id="btn_clipboard" onPress={() => navigator.clipboard.writeText('Parity Success')}>
                            <span id="lbl_clipboard">Copy Text</span>
                        </div>
                    </div>
                );
            }
        "#;

    let rn_tsx = r#"
            import { View, Text, TouchableOpacity } from 'react-native';

            export default function App() {
                return (
                    <View id="root">
                        <Text id="title">Universal Parity Screen</Text>
                        <TouchableOpacity id="btn_haptic" onPress={() => Aether.haptics('light')}>
                            <Text id="lbl_haptic">Haptic Feedback</Text>
                        </TouchableOpacity>
                        <TouchableOpacity id="btn_clipboard" onPress={() => Aether.clipboard.writeText('Parity Success')}>
                            <Text id="lbl_clipboard">Copy Text</Text>
                        </TouchableOpacity>
                    </View>
                );
            }
        "#;

    let expo_tsx = r#"
            import { View, Text, TouchableOpacity } from 'react-native';
            import * as Haptics from 'expo-haptics';
            import * as Clipboard from 'expo-clipboard';

            export default function App() {
                return (
                    <View id="root">
                        <Text id="title">Universal Parity Screen</Text>
                        <TouchableOpacity id="btn_haptic" onPress={() => Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Light)}>
                            <Text id="lbl_haptic">Haptic Feedback</Text>
                        </TouchableOpacity>
                        <TouchableOpacity id="btn_clipboard" onPress={() => Clipboard.setStringAsync('Parity Success')}>
                            <Text id="lbl_clipboard">Copy Text</Text>
                        </TouchableOpacity>
                    </View>
                );
            }
        "#;

    let canonical_pb = compile_tsx_to_protobuf_with_profile(canonical_tsx, CompilerProfile::Parity)
        .expect("Canonical compilation failed");
    let web_pb = compile_tsx_to_protobuf_with_profile(web_tsx, CompilerProfile::Parity)
        .expect("Web Standard compilation failed");
    let rn_pb = compile_tsx_to_protobuf_with_profile(rn_tsx, CompilerProfile::Parity)
        .expect("React Native compilation failed");
    let expo_pb = compile_tsx_to_protobuf_with_profile(expo_tsx, CompilerProfile::Parity)
        .expect("Expo compilation failed");

    let canonical_screen = UIScreen::parse(&canonical_pb).expect("Protobuf parse failed");
    let web_screen = UIScreen::parse(&web_pb).expect("Protobuf parse failed");
    let rn_screen = UIScreen::parse(&rn_pb).expect("Protobuf parse failed");
    let expo_screen = UIScreen::parse(&expo_pb).expect("Protobuf parse failed");

    fn assert_screen_parity(s1: &UIScreen, s2: &UIScreen, dialect_name: &str) {
        let r1 = s1.root();
        let r2 = s2.root();
        assert_eq!(r1.r#type(), r2.r#type(), "Root NodeType mismatch for {}", dialect_name);
        assert_eq!(
            r1.id().to_str().unwrap(),
            r2.id().to_str().unwrap(),
            "Root ID mismatch for {}",
            dialect_name
        );
        assert_eq!(
            r1.children().len(),
            r2.children().len(),
            "Children count mismatch for {}",
            dialect_name
        );

        // Child 0: Title
        let c1_0 = r1.children().get(0).unwrap();
        let c2_0 = r2.children().get(0).unwrap();
        assert_eq!(c1_0.r#type(), c2_0.r#type(), "Child 0 NodeType mismatch for {}", dialect_name);
        assert_eq!(
            c1_0.id().to_str().unwrap(),
            c2_0.id().to_str().unwrap(),
            "Child 0 ID mismatch for {}",
            dialect_name
        );
        assert_eq!(
            c1_0.text_value().to_str().unwrap(),
            c2_0.text_value().to_str().unwrap(),
            "Child 0 text_value mismatch for {}",
            dialect_name
        );

        // Child 1: Haptic Button
        let c1_1 = r1.children().get(1).unwrap();
        let c2_1 = r2.children().get(1).unwrap();
        assert_eq!(c1_1.r#type(), c2_1.r#type(), "Child 1 NodeType mismatch for {}", dialect_name);
        assert_eq!(
            c1_1.id().to_str().unwrap(),
            c2_1.id().to_str().unwrap(),
            "Child 1 ID mismatch for {}",
            dialect_name
        );
        assert_eq!(
            c1_1.actions().len(),
            c2_1.actions().len(),
            "Child 1 action count mismatch for {}",
            dialect_name
        );
        let a1_1 = c1_1.actions().get(0).unwrap();
        let a2_1 = c2_1.actions().get(0).unwrap();
        assert_eq!(
            a1_1.trigger().to_str().unwrap(),
            a2_1.trigger().to_str().unwrap(),
            "Child 1 trigger mismatch for {}",
            dialect_name
        );
        let cmd1_1 = a1_1.commands().get(0).unwrap();
        let cmd2_1 = a2_1.commands().get(0).unwrap();
        assert_eq!(
            cmd1_1.r#type(),
            cmd2_1.r#type(),
            "Child 1 command type mismatch for {}",
            dialect_name
        );
        assert_eq!(cmd1_1.r#type(), layout_rust_proto::CommandType::Haptic);
        assert_eq!(
            cmd1_1.haptic_params().pattern(),
            cmd2_1.haptic_params().pattern(),
            "Child 1 haptic pattern mismatch for {}",
            dialect_name
        );

        // Child 2: Clipboard Button
        let c1_2 = r1.children().get(2).unwrap();
        let c2_2 = r2.children().get(2).unwrap();
        assert_eq!(c1_2.r#type(), c2_2.r#type(), "Child 2 NodeType mismatch for {}", dialect_name);
        assert_eq!(
            c1_2.id().to_str().unwrap(),
            c2_2.id().to_str().unwrap(),
            "Child 2 ID mismatch for {}",
            dialect_name
        );
        assert_eq!(
            c1_2.actions().len(),
            c2_2.actions().len(),
            "Child 2 action count mismatch for {}",
            dialect_name
        );
        let a1_2 = c1_2.actions().get(0).unwrap();
        let a2_2 = c2_2.actions().get(0).unwrap();
        assert_eq!(
            a1_2.trigger().to_str().unwrap(),
            a2_2.trigger().to_str().unwrap(),
            "Child 2 trigger mismatch for {}",
            dialect_name
        );
        let cmd1_2 = a1_2.commands().get(0).unwrap();
        let cmd2_2 = a2_2.commands().get(0).unwrap();
        assert_eq!(
            cmd1_2.r#type(),
            cmd2_2.r#type(),
            "Child 2 command type mismatch for {}",
            dialect_name
        );
        assert_eq!(cmd1_2.r#type(), layout_rust_proto::CommandType::Clipboard);
        assert_eq!(
            cmd1_2.clipboard_params().action(),
            cmd2_2.clipboard_params().action(),
            "Child 2 clipboard action mismatch for {}",
            dialect_name
        );
        assert_eq!(
            cmd1_2.clipboard_params().text().to_str().unwrap(),
            cmd2_2.clipboard_params().text().to_str().unwrap(),
            "Child 2 clipboard text mismatch for {}",
            dialect_name
        );
    }

    // Verify multi-dialect parity
    assert_screen_parity(&canonical_screen, &web_screen, "Web Standard");
    assert_screen_parity(&canonical_screen, &rn_screen, "React Native");
    assert_screen_parity(&canonical_screen, &expo_screen, "Expo");
}

#[test]
fn camera_view_lowers_to_a_camera_node_with_typed_facing() {
    use layout_rust_proto::{NodeType, UIScreen};
    use protobuf::Parse;

    let tsx = r#"
            export default function App() {
                return (
                    <Box id="root">
                        <CameraView id="cam" facing="back" />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("CameraView compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let cam = screen.root().children().get(0).unwrap();
    assert_eq!(cam.r#type(), NodeType::CameraView);
    assert_eq!(cam.id().to_str().unwrap(), "cam");
    assert_eq!(cam.camera_facing(), layout_rust_proto::CameraFacing::Back);
    assert!(cam.component_props().get("facing").is_none());
}
