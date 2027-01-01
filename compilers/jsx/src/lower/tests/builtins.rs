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

//! Built-in components: each is identified by its `NodeType` alone, with
//! nothing in `custom_type`, and keeps the attribute routing it had when it
//! was sent by name.
#![cfg(test)]

use super::*;

/// Built-in components are identified by `NodeType` alone: none of them
/// carries its name in `custom_type`, which is left to native-view keys and
/// host-rendered components.
#[test]
fn builtin_components_lower_to_node_types_without_custom_type() {
    use layout_rust_proto::NodeType;
    let tsx = r#"
        export default function App() {
            return (
                <VStack>
                    <SegmentedControl id="seg" options={["a", "b"]} />
                    <Audio id="aud" src="https://example.com/a.mp3" />
                    <LazyView id="lazy" lazyTargetUrl="feed" fallback={<Text>Loading</Text>} />
                    <ErrorBoundary id="eb" fallback={<Text>Oops</Text>}><Text>Body</Text></ErrorBoundary>
                    <NativeView id="nv" />
                    <ActivityIndicator id="spin" size="large" />
                    <StatusBar id="bar" barStyle="dark-content" />
                    <Slot id="slot" />
                    <Icon id="icon" name="add" />
                    <AppBar id="app_bar" direction="vertical"><Text>T</Text></AppBar>
                </VStack>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };
    for (id, ty) in [
        ("seg", NodeType::SegmentedControl),
        ("aud", NodeType::Audio),
        ("lazy", NodeType::LazyView),
        ("eb", NodeType::ErrorBoundary),
        ("nv", NodeType::NativeView),
        ("spin", NodeType::Progress),
        ("bar", NodeType::Box),
        ("slot", NodeType::Box),
        ("icon", NodeType::Icon),
        ("app_bar", NodeType::AppBar),
    ] {
        let node = by_id(id);
        assert_eq!(node.r#type(), ty, "{id}");
        assert!(node.custom_type().is_empty(), "{id}: custom_type {:?}", node.custom_type());
    }
    assert!(screen.component_dependencies().is_empty());
    // A lazy view and an error boundary still take their `fallback` child.
    for id in ["lazy", "eb"] {
        assert!(
            by_id(id).children().iter().any(|c| c.r#type() == NodeType::Fallback),
            "{id} lost its fallback"
        );
    }
    // React Native's own props stay component props, not AE1066.
    assert_eq!(
        by_id("bar").component_props().get("barStyle").unwrap().string_value().to_str().unwrap(),
        "dark-content"
    );
    // `<ActivityIndicator>` is the progress indicator as a ring; RN's `size="large"` is the
    // typed size.
    assert_eq!(by_id("spin").progress_style(), layout_rust_proto::ProgressStyle::Circular);
    assert_eq!(by_id("spin").size(), layout_rust_proto::ComponentSize::Lg);
    assert!(by_id("spin").component_props().is_empty());
    // An app bar lays out as a stack: `direction` is still typed.
    assert_eq!(
        by_id("app_bar").layout_style().direction(),
        layout_rust_proto::StackDirection::Vertical
    );
    // A lazy view's target is the typed `url`, where the mobile clients read it.
    assert_eq!(by_id("lazy").url().to_str().unwrap(), "feed");
    assert!(by_id("lazy").component_props().get("lazyTargetUrl").is_none());
}

#[test]
fn icon_imported_from_aether_is_the_builtin_icon() {
    let tsx = r##"
        import { Icon } from 'aether';
        export default function App() {
            return <HStack><Icon id="i" name="share" color="#FF0000" /></HStack>;
        }
    "##;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let icon = screen.root().children().get(0).unwrap();
    assert_eq!(icon.r#type(), layout_rust_proto::NodeType::Icon);
    assert!(icon.custom_type().is_empty());
    assert_eq!(icon.text_value().to_str().unwrap(), "share");
    assert_eq!(icon.layout_style().text_style().color().argb(), 0xFFFF0000);
}

#[test]
fn chip_lowers_like_badge_or_button() {
    use layout_rust_proto::NodeType;
    let tsx = r#"
        export default function App() {
            const [on, setOn] = useState(false);
            return (
                <HStack>
                    <Chip id="plain">Tag</Chip>
                    <Chip id="styled" variant="outline" size="sm">Filter</Chip>
                    <Chip id="pressable" onClick={() => setOn(!on)}>Toggle</Chip>
                </HStack>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let classes = |i: usize| -> Vec<String> {
        root.children()
            .get(i)
            .unwrap()
            .class_selectors()
            .iter()
            .map(|c| c.to_str().unwrap().to_string())
            .collect()
    };
    let plain = root.children().get(0).unwrap();
    assert_eq!(plain.r#type(), NodeType::Text);
    assert_eq!(plain.semantic_tag(), SemanticTag::Span);
    assert!(plain.custom_type().is_empty());
    assert_eq!(classes(0), vec!["ae-chip"]);
    assert_eq!(classes(1), vec!["ae-chip", "ae-chip-outline", "ae-chip-sm"]);
    let pressable = root.children().get(2).unwrap();
    assert_eq!(pressable.r#type(), NodeType::Button);
    assert_eq!(classes(2), vec!["ae-chip"]);
}

#[test]
fn dividers_lower_to_semantic_hr() {
    use layout_rust_proto::NodeType;
    let tsx = r#"
        export default function App() {
            return (
                <VStack>
                    <Divider id="div" />
                    <Divider id="div_vert" vertical />
                    <Divider id="div_horiz" vertical={false} />
                    <Divider id="div_orient_vert" orientation="vertical" />
                    <Divider id="div_orient_horiz" orientation="horizontal" />
                    <hr id="hr_lower" />
                </VStack>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    for child in root.children().iter() {
        assert_eq!(child.r#type(), NodeType::Box);
        assert_eq!(child.semantic_tag(), SemanticTag::Hr);
        assert!(child.custom_type().is_empty());
    }
    let classes = |i: usize| -> Vec<String> {
        root.children()
            .get(i)
            .unwrap()
            .class_selectors()
            .iter()
            .map(|c| c.to_str().unwrap().to_string())
            .filter(|c| !c.starts_with("_c_"))
            .collect()
    };
    assert_eq!(classes(0), vec!["ae-divider"]);
    assert_eq!(classes(1), vec!["ae-divider", "ae-divider-vertical"]);
    assert_eq!(classes(2), vec!["ae-divider"]);
    assert_eq!(classes(3), vec!["ae-divider", "ae-divider-vertical"]);
    assert_eq!(classes(4), vec!["ae-divider"]);
    assert!(classes(5).is_empty());
    for idx in [1, 3] {
        let v = root.children().get(idx).unwrap();
        assert_eq!(v.a11y_role().to_str().unwrap(), "separator");
        assert_eq!(
            v.html_passthrough().get("aria-orientation").unwrap().string_value().to_str().unwrap(),
            "vertical"
        );
    }
}

/// A custom element (`<my-widget>`) is a host-rendered component named by
/// its tag, its attributes the component's own props.
#[test]
fn hyphenated_tag_is_a_host_component() {
    let tsx = r#"
        export default function App() {
            return <VStack><my-widget id="w" mode="compact" /></VStack>;
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let widget = screen.root().children().get(0).unwrap();
    assert_eq!(widget.r#type(), layout_rust_proto::NodeType::Custom);
    assert_eq!(widget.custom_type().to_str().unwrap(), "my-widget");
    assert_eq!(
        widget.component_props().get("mode").unwrap().string_value().to_str().unwrap(),
        "compact"
    );
    assert!(screen.component_dependencies().get("my-widget").is_some());
}

/// The component-props routing of `<Slot>` is its own attributes' only: a
/// child element lowers its attributes as itself.
#[test]
fn component_props_routing_does_not_reach_the_subtree() {
    let tsx = r#"
        export default function App() {
            return (
                <Slot id="slot" size="huge">
                    <Button id="b" size="sm">Go</Button>
                </Slot>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let slot = screen.root();
    assert_eq!(
        slot.component_props().get("size").unwrap().string_value().to_str().unwrap(),
        "huge"
    );
    let button = slot.children().get(0).unwrap();
    assert_eq!(button.size(), layout_rust_proto::ComponentSize::Sm);
    assert!(button.component_props().get("size").is_none());
}

/// `<NativeView type="X">` names its package: `X` is the node's
/// `custom_type` (the registry key every platform resolves), as Kotlin's
/// `NativeView(type = "X")` sets it, and it is not left in
/// `html_passthrough`. `viewType` is the same attribute; a constant bound
/// to a string is as static as the literal.
#[test]
fn native_view_static_type_is_its_custom_type() {
    use layout_rust_proto::NodeType;
    let tsx = r#"
        export default function App() {
            const KIND = "ThreeLive";
            return (
                <VStack>
                    <NativeView id="lit" type="CustomCard" props={{ title: "Hi" }} />
                    <NativeView id="expr" type={"CustomCard"} />
                    <NativeView id="tpl" type={`CustomCard`} />
                    <NativeView id="alias" viewType="NativeMapView" />
                    <NativeView id="konst" type={KIND} />
                    <NativeView id="host" />
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink(tsx, Path::new("native_view_type.tsx"), &mut sink)
        .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };
    for (id, key) in [
        ("lit", "CustomCard"),
        ("expr", "CustomCard"),
        ("tpl", "CustomCard"),
        ("alias", "NativeMapView"),
        ("konst", "ThreeLive"),
        ("host", ""),
    ] {
        let node = by_id(id);
        assert_eq!(node.r#type(), NodeType::NativeView, "{id}");
        assert_eq!(node.custom_type().to_str().unwrap(), key, "{id}");
        for attr in ["type", "viewType"] {
            assert!(
                node.html_passthrough().get(attr).is_none(),
                "{id}: {attr} in html_passthrough"
            );
            assert!(node.component_props().get(attr).is_none(), "{id}: {attr} in component_props");
        }
    }
    assert_eq!(
        by_id("lit").component_props().get("title").unwrap().string_value().to_str().unwrap(),
        "Hi"
    );
    // The generic host takes no children either (contract 3).
    assert_eq!(by_id("host").children().len(), 0);
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE1091" || d.code == "AE1049"),
        "{:?}",
        sink.diagnostics().iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>()
    );
}

/// Native view contract 3: a native view takes no children (`error[AE1104]`
/// at the first one, none lowered), typed or not, and its per-instance
/// fallback is `fallback={…}`, lowered to one `FALLBACK` child. Whitespace
/// and JSX comments are not children.
#[test]
fn native_view_refuses_children_and_lowers_fallback_prop() {
    use layout_rust_proto::NodeType;
    let tsx = r#"
        export default function App() {
            return (
                <VStack>
                    <NativeView id="kids" type="CustomCard" title="Hi">
                        <Text>Card unavailable</Text>
                        <Text>Second</Text>
                    </NativeView>
                    <NativeView id="host"><Text>Inside</Text></NativeView>
                    <NativeView id="fb" type="CustomCard" fallback={<Text id="fb_text">Card unavailable</Text>}>
                        {/* a comment is not a child */}
                    </NativeView>
                    <NativeView id="none" type="CustomCard" />
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("native_view_children.tsx"), &mut sink);
    let refused: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1104").collect();
    assert_eq!(
        refused.len(),
        2,
        "one AE1104 per native view with children: {:?}",
        sink.diagnostics().iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>()
    );
    assert!(refused.iter().any(|d| d.message.contains("<NativeView>")), "{refused:?}");

    // Without children the route compiles, and `fallback` is the only child.
    let ok = r#"
        export default function App() {
            return (
                <VStack>
                    <NativeView id="fb" type="CustomCard" fallback={<Text id="fb_text">Card unavailable</Text>}>
                        {/* a comment is not a child */}
                    </NativeView>
                    <NativeView id="none" type="CustomCard" />
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink(ok, Path::new("native_view_fallback.tsx"), &mut sink)
        .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1104"), "{}", sink.to_text());
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };
    assert_eq!(by_id("none").children().len(), 0);
    let fb = by_id("fb");
    assert_eq!(fb.children().len(), 1, "the fallback prop is the only child");
    let fallback = fb.children().get(0).unwrap();
    assert_eq!(fallback.r#type(), NodeType::Fallback);
    assert_eq!(fallback.children().len(), 1);
    assert!(fb.component_props().get("fallback").is_none(), "fallback is not a prop");
}

/// Native view contract 4: a container native view (`"children": true` in its
/// manifest) lowers authored JSX children alongside its optional `fallback`
/// prop without emitting `AE1104`, while leaf native views keep refusing
/// children.
#[test]
fn contract_4_container_native_view_lowers_children_and_fallback() {
    use layout_rust_proto::NodeType;
    aether_web_ssr::native_views::register_native_view_schema(
        "Contract4PanelTest",
        &serde_json::json!({
            "name": "@test/contract4-panel",
            "version": "1.0.0",
            "contract": "^4",
            "component": "Contract4PanelTest",
            "children": true,
            "props": {
                "title": {"type": "string"}
            }
        }),
    );
    let tsx = r#"
        export default function App() {
            return (
                <VStack>
                    <NativeView
                        id="panel"
                        type="Contract4PanelTest"
                        title="Controls"
                        fallback={<Text id="fb_text">Unavailable</Text>}
                    >
                        <Text id="child_1">First child</Text>
                        <Button id="child_2" title="Action" />
                    </NativeView>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink(tsx, Path::new("contract4_panel.tsx"), &mut sink)
        .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1104"), "{}", sink.to_text());
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let panel = screen
        .root()
        .children()
        .iter()
        .find(|c| c.id().to_str().unwrap() == "panel")
        .expect("panel node");
    assert_eq!(panel.r#type(), NodeType::NativeView);
    assert_eq!(panel.custom_type().to_str().unwrap(), "Contract4PanelTest");
    // Static `title` declared in the native view schema lowers to `component_props["title"]`,
    // not `node_title` / `a11y_hint`.
    assert_eq!(
        panel.component_props().get("title").unwrap().string_value().to_str().unwrap(),
        "Controls"
    );
    assert!(panel.node_title().is_empty());
    assert_eq!(panel.children().len(), 3, "two content children + one FALLBACK child");
    assert_eq!(panel.children().get(0).unwrap().id().to_str().unwrap(), "child_1");
    assert_eq!(panel.children().get(1).unwrap().id().to_str().unwrap(), "child_2");
    let fb = panel.children().get(2).unwrap();
    assert_eq!(fb.r#type(), NodeType::Fallback);
    assert_eq!(fb.children().get(0).unwrap().id().to_str().unwrap(), "fb_text");
}

/// A `type` that is not known at compile time cannot name a package:
/// `error[AE1091]`, at the attribute, and the node stays the generic host
/// with nothing written for the type.
#[test]
fn native_view_dynamic_type_is_an_error() {
    use layout_rust_proto::NodeType;
    let tsx = r#"
        export default function App() {
            const [kind, setKind] = useState("CustomCard");
            return (
                <VStack>
                    <NativeView id="dyn" type={kind} />
                    <NativeView id="num" viewType={3} />
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("native_view_dynamic_type.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .expect("permissive ships the generic host");
    let found: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1091").collect();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found.iter().all(|d| d.severity == aether_web_ssr::DiagnosticSeverity::Error),
        "{found:?}"
    );
    assert!(found.iter().any(|d| d.message.contains("`type`")));
    assert!(found.iter().any(|d| d.message.contains("`viewType`")));
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    for node in screen.root().children().iter() {
        assert_eq!(node.r#type(), NodeType::NativeView);
        assert!(node.custom_type().is_empty());
        assert!(node.html_passthrough().get("type").is_none());
        assert!(node
            .state_bindings()
            .iter()
            .all(|b| aether_style_kv::effective_binding_key(b) != "type"));
    }

    // The parity profile refuses it.
    let mut parity_sink = aether_web_ssr::DiagnosticSink::new();
    assert!(compile_tsx_with_sink(
        tsx,
        Path::new("native_view_dynamic_type.tsx"),
        &mut parity_sink
    )
    .is_err());
}

/// A `<NativeView type="X">` is checked against `X`'s package manifest as
/// a registered tag `<X>` is: declared props are typed, an undeclared one is
/// `warning[AE1049]` naming the package.
#[test]
fn native_view_static_type_props_are_typed_by_the_package_manifest() {
    aether_web_ssr::native_views::register_native_view_template(
        "TypedHostView",
        "<x-typed-host></x-typed-host>",
        None,
        None,
    );
    aether_web_ssr::native_views::register_native_view_schema(
        "TypedHostView",
        &serde_json::json!({
            "name": "@acme/typed-host",
            "props": {
                "loop": {"type": "boolean"},
                "repeat": {"type": "integer"},
            },
        }),
    );
    let tsx = r#"
        export default function Demo() {
            return (
                <VStack>
                    <NativeView id="nv" type="TypedHostView" loop="true" repeat="3" tint="red" />
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink(tsx, Path::new("native_view_typed_host.tsx"), &mut sink)
        .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let nv = screen.root().children().get(0).unwrap();
    assert_eq!(nv.custom_type().to_str().unwrap(), "TypedHostView");
    let props = nv.component_props();
    assert!(props.get("loop").unwrap().has_bool_value());
    assert!(props.get("loop").unwrap().bool_value());
    assert_eq!(props.get("repeat").unwrap().int_value(), 3);
    let warning = sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1049" && d.message.contains("`tint`"))
        .unwrap_or_else(|| panic!("{}", sink.to_text()));
    assert!(warning.message.contains("@acme/typed-host"), "{}", warning.message);
}

/// A bound prop is checked against the manifest as a static one is: a
/// renamed prop (`selectedMesh`, now `selectedMeshes`) used to compile clean
/// and do nothing on every client. The binding is still written.
#[test]
fn native_view_bound_props_are_checked_against_the_package_manifest() {
    aether_web_ssr::native_views::register_native_view_template(
        "BoundHostView",
        "<x-bound-host></x-bound-host>",
        None,
        None,
    );
    aether_web_ssr::native_views::register_native_view_schema(
        "BoundHostView",
        &serde_json::json!({
            "name": "@acme/bound-host",
            "props": {"selectedMeshes": {"type": "string"}},
            "events": {"onPick": {}},
        }),
    );
    let compile = |attributes: &str| {
        let tsx = format!(
            r#"
            export default function Demo() {{
                const [mesh, setMesh] = useState("");
                const [wide, setWide] = useState(100);
                return (
                    <VStack>
                        <NativeView id="nv" type="BoundHostView" {attributes} />
                        <Text onTap={{() => {{ setMesh("a"); setWide(2); }}}}>{{mesh}}</Text>
                    </VStack>
                );
            }}
        "#
        );
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let pb = compile_tsx_with_sink(&tsx, Path::new("native_view_bound.tsx"), &mut sink)
            .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
        let warnings: Vec<_> =
            sink.diagnostics().iter().filter(|d| d.code == "AE1049").cloned().collect();
        (pb, warnings)
    };

    let (pb, warnings) = compile("selectedMesh={mesh}");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let message = &warnings[0].message;
    assert!(message.contains("`selectedMesh` is not a prop of <BoundHostView>"), "{message}");
    assert!(message.contains("selectedMeshes"), "{message}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let nv = screen.root().children().get(0).unwrap();
    assert!(nv.state_bindings().iter().any(|b| b.key().to_str() == Ok("selectedMesh")));

    // Declared props, and names every node takes, are not findings.
    for attributes in [
        "selectedMeshes={mesh}",
        "width={wide} aria-label={mesh} data-mesh={mesh} key={mesh}",
        "style={{ width: wide }}",
        "maxScale={wide} options={mesh} placeholderTextColor={mesh} props={mesh}",
        "onPick={() => setMesh('b')}",
    ] {
        let (_, warnings) = compile(attributes);
        assert!(warnings.is_empty(), "{attributes}: {warnings:?}");
    }
}

/// A native view's `props={{...}}` is one prop per key, named like an
/// attribute, as every client reads them: a static value is the literal in
/// `component_props[key]` (a whole number an int, an object a struct), a
/// dynamic one the binding `state_bindings[key]`. Kotlin's
/// `props = mapOf(...)` lowers the same way. An object that cannot be split
/// by name (a spread) is left whole.
#[test]
fn native_view_props_object_is_one_prop_per_key() {
    let tsx = r#"
        export default function App() {
            const [name, setName] = useState("Ada");
            const rest = { b: 1 };
            return (
                <VStack>
                    <NativeView id="nv" type="CustomCard"
                        props={{ title: "Hi", "sub-title": `x`, count: 2, ratio: 1.5, on: true,
                                 meta: { a: [1, "b"] }, who: name }} />
                    <NativeView id="spread" type="CustomCard" props={{ ...rest, c: 2 }} />
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("native_view_props_object.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let nv = root.children().get(0).unwrap();
    let props = nv.component_props();
    assert!(props.get("props").is_none());
    assert_eq!(props.get("title").unwrap().string_value().to_str().unwrap(), "Hi");
    assert_eq!(props.get("sub-title").unwrap().string_value().to_str().unwrap(), "x");
    assert!(props.get("count").unwrap().has_int_value());
    assert_eq!(props.get("count").unwrap().int_value(), 2);
    assert_eq!(props.get("ratio").unwrap().double_value(), 1.5);
    assert!(props.get("on").unwrap().bool_value());
    assert!(props.get("meta").unwrap().has_struct_value());
    assert!(props.get("who").is_none());
    let bound: Vec<String> = nv
        .state_bindings()
        .iter()
        .map(|b| aether_style_kv::effective_binding_key(b).to_string())
        .collect();
    assert_eq!(bound, vec!["who".to_string()]);
    // The spread keeps the object whole.
    let spread = root.children().get(1).unwrap();
    assert!(spread.component_props().get("c").is_none());
    assert!(
        spread.component_props().get("props").is_some()
            || spread
                .state_bindings()
                .iter()
                .any(|b| aether_style_kv::effective_binding_key(b) == "props")
    );
}

/// `<Icon fill="outline|filled">` and the `filled` shorthand are the typed
/// `icon_fill`; a word outside the two is `error[AE1066]`, and without either
/// the platform draws its default. A dp `size` that is a named icon size is
/// that `ComponentSize` too.
#[test]
fn icon_fill_and_named_dp_size_are_typed() {
    use layout_rust_proto::{ComponentSize, IconFill};
    let tsx = r#"
        export default function App() {
            return (
                <HStack>
                    <Icon id="outline" name="favorite" fill="outline" />
                    <Icon id="filled" name="favorite" fill="filled" />
                    <Icon id="short" name="star" filled />
                    <Icon id="off" name="star" filled={false} />
                    <Icon id="plain" name="star" size={24} />
                    <Icon id="odd" name="star" size={18} />
                </HStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink(tsx, Path::new("icon_fill.tsx"), &mut sink)
        .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };
    assert_eq!(by_id("outline").icon_fill(), IconFill::Outline);
    assert_eq!(by_id("filled").icon_fill(), IconFill::Filled);
    assert_eq!(by_id("short").icon_fill(), IconFill::Filled);
    assert_eq!(by_id("off").icon_fill(), IconFill::Unspecified);
    assert_eq!(by_id("plain").icon_fill(), IconFill::Unspecified);
    for id in ["outline", "short"] {
        let n = by_id(id);
        assert!(n.component_props().get("fill").is_none(), "{id}");
        assert!(n.component_props().get("filled").is_none(), "{id}");
        assert!(!n.has_svg_element(), "{id}");
    }
    assert_eq!(by_id("plain").size(), ComponentSize::Lg);
    assert_eq!(by_id("plain").layout_style().width().dp(), 24.0);
    assert_eq!(by_id("odd").size(), ComponentSize::Unspecified);
    assert_eq!(by_id("odd").layout_style().width().dp(), 18.0);

    let mut bad_sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink_and_profile(
        r#"export default function App() { return <Icon id="i" name="star" fill="solid" />; }"#,
        Path::new("icon_bad_fill.tsx"),
        &mut bad_sink,
        CompilerProfile::Permissive,
    );
    assert!(
        bad_sink.diagnostics().iter().any(|d| d.code == "AE1066" && d.message.contains("solid")),
        "{}",
        bad_sink.to_text()
    );
}

/// An icon's fill is not bindable: a `fill` or `filled` the compiler cannot
/// read is `error[AE1092]`, and nothing is bound.
#[test]
fn icon_dynamic_fill_is_an_error() {
    let tsx = r#"
        export default function App() {
            const [on, setOn] = useState(false);
            return (
                <HStack>
                    <Icon id="a" name="star" fill={on ? "filled" : "outline"} />
                    <Icon id="b" name="star" filled={on} />
                </HStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("icon_dynamic_fill.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    let errors: Vec<_> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1092" && d.severity == aether_web_ssr::DiagnosticSeverity::Error)
        .collect();
    assert_eq!(errors.len(), 2, "{}", sink.to_text());
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    for node in screen.root().children().iter() {
        assert_eq!(node.icon_fill(), layout_rust_proto::IconFill::Unspecified);
        assert!(node
            .state_bindings()
            .iter()
            .all(|b| !matches!(aether_style_kv::effective_binding_key(b), "fill" | "filled")));
        assert!(!node.has_svg_element());
    }
}

/// A chip's `selected` (the s3 contract): a pressable chip is a toggle
/// (`is_selected` + `a11y_pressed`; bound: `selected` + `aria-pressed`), a
/// plain chip a selectable item (`a11y_selected`; bound: `aria-selected`). A
/// bound `variant` is the class expression `"ae-chip-" + variant`.
#[test]
fn chip_selected_and_bound_variant() {
    let tsx = r#"
        export default function App() {
            const [on, setOn] = useState(false);
            const [kind, setKind] = useState("outline");
            const [sz, setSz] = useState("sm");
            return (
                <HStack>
                    <Chip id="toggle" selected onClick={() => setOn(!on)}>Toggle</Chip>
                    <Chip id="toggle_off" selected={false} onClick={() => setOn(!on)}>Off</Chip>
                    <Chip id="plain" selected>Tag</Chip>
                    <Chip id="bound_toggle" selected={on} onClick={() => setOn(!on)}>Bound</Chip>
                    <Chip id="bound_plain" selected={on}>Bound tag</Chip>
                    <Chip id="bound_variant" variant={kind}>Kind</Chip>
                    <Chip id="bound_size" size={sz}>Size</Chip>
                </HStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink(tsx, Path::new("chip_selected.tsx"), &mut sink)
        .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };
    let keys = |id: &str| -> Vec<String> {
        by_id(id)
            .state_bindings()
            .iter()
            .map(|b| aether_style_kv::effective_binding_key(b).to_string())
            .collect()
    };
    let toggle = by_id("toggle");
    assert_eq!(toggle.r#type(), layout_rust_proto::NodeType::Button);
    assert!(toggle.is_selected() && toggle.a11y_pressed());
    let off = by_id("toggle_off");
    assert!(off.has_a11y_pressed() && !off.a11y_pressed() && !off.is_selected());
    let plain = by_id("plain");
    assert!(plain.a11y_selected());
    assert!(!plain.has_is_selected());
    let bt = keys("bound_toggle");
    assert!(
        bt.contains(&"selected".to_string())
            && (bt.contains(&"aria-pressed".to_string())
                || bt.contains(&"a11yPressed".to_string())),
        "{bt:?}"
    );
    let bp = keys("bound_plain");
    assert!(
        (bp.contains(&"aria-selected".to_string()) || bp.contains(&"a11ySelected".to_string()))
            && !bp.contains(&"selected".to_string()),
        "{bp:?}"
    );
    let bv = by_id("bound_variant");
    assert!(keys("bound_variant").iter().all(|k| k != "variant"));
    assert!(bv.has_class_expr());
    let call = bv.class_expr().call_expr();
    assert_eq!(call.function().to_str().unwrap(), "_+_");
    assert_eq!(
        call.args().get(0).unwrap().const_expr().string_value().to_str().unwrap(),
        "ae-chip-"
    );
    // `danger` maps to `destructive` (`.ae-chip-destructive`), as the button variant spells it.
    let word = call.args().get(1).unwrap().call_expr();
    assert_eq!(word.function().to_str().unwrap(), "_?_:_");
    assert_eq!(
        word.args().get(1).unwrap().const_expr().string_value().to_str().unwrap(),
        "destructive"
    );
    let bs = by_id("bound_size");
    assert!(keys("bound_size").iter().all(|k| k != "size"));
    assert!(bs.has_class_expr());
    let sz_call = bs.class_expr().call_expr();
    assert_eq!(sz_call.function().to_str().unwrap(), "_+_");
    assert_eq!(
        sz_call.args().get(0).unwrap().const_expr().string_value().to_str().unwrap(),
        "ae-chip-"
    );
    assert_eq!(sz_call.args().get(1).unwrap().ident_expr().name().to_str().unwrap(), "sz");
}

/// An outline alias (`favorite_border`) is normalized at compile time to its
/// semantic name plus `icon_fill` OUTLINE, unless the element chose a fill; a
/// name the shared table doesn't know is `warning[AE1093]` and passes through.
/// Token references and `sf:` / `material:` names are left alone.
#[test]
fn icon_outline_alias_normalizes_and_unknown_name_warns() {
    use layout_rust_proto::IconFill;
    let tsx = r#"
        export default function App() {
            return (
                <HStack>
                    <Icon id="alias" name="favorite_border" />
                    <Icon id="alias_filled" name="star_border" fill="filled" />
                    <Icon id="plain" name="favorite" />
                    <Icon id="unknown" name="not_an_icon_name" />
                    <Icon id="token" name="$sys.icon.overflow" />
                    <Icon id="raw_sf" name="sf:heart.circle" />
                </HStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("icon_names.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let by_id = |id: &str| {
        root.children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"))
    };
    let alias = by_id("alias");
    assert_eq!(alias.text_value().to_str().unwrap(), "favorite");
    assert_eq!(alias.icon_fill(), IconFill::Outline);
    assert_eq!(
        alias.component_props().get("name").unwrap().string_value().to_str().unwrap(),
        "favorite"
    );
    let alias_filled = by_id("alias_filled");
    assert_eq!(alias_filled.text_value().to_str().unwrap(), "star");
    assert_eq!(alias_filled.icon_fill(), IconFill::Filled);
    assert_eq!(by_id("plain").icon_fill(), IconFill::Unspecified);
    assert_eq!(by_id("unknown").text_value().to_str().unwrap(), "not_an_icon_name");
    let warnings: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1093").collect();
    assert_eq!(warnings.len(), 1, "{}", sink.to_text());
    assert!(warnings[0].message.contains("not_an_icon_name"), "{}", sink.to_text());
    assert_eq!(warnings[0].severity, aether_web_ssr::DiagnosticSeverity::Warning);
}

#[test]
fn react_router_error_boundary_and_lucide_shims_compile_and_encourage_zero_import() {
    use layout_rust_proto::NodeType;
    let tsx = r#"
        import React, { useState, Suspense } from 'react';
        import { ErrorBoundary } from 'react-error-boundary';
        import { Link, NavLink } from 'react-router-dom';
        import { Heart, Trash2, X } from 'lucide-react';

        export default function App() {
            const [count, setCount] = useState(0);
            return (
                <div>
                    <React.Suspense id="susp" fallback={<span>Loading</span>}>
                        <ErrorBoundary id="eb" fallback={<span>Failed</span>}>
                            <Link id="lnk" to="/home">Home</Link>
                            <NavLink id="navlnk" to="/docs">Docs</NavLink>
                            <Heart id="ic_heart" size={20} color="var(--color-primary)" />
                            <Trash2 id="ic_trash" size={18} />
                            <X id="ic_close" size={16} />
                            <button id="btn" onClick={() => setCount(count + 1)}>{count}</button>
                        </ErrorBoundary>
                    </React.Suspense>
                </div>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink(tsx, Path::new("native_imports.tsx"), &mut sink)
        .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    let non_suggestions: Vec<_> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.severity != aether_web_ssr::DiagnosticSeverity::Suggestion)
        .collect();
    assert!(
        non_suggestions.is_empty(),
        "expected zero errors or warnings on React/Lucide compatibility imports, got:\n{}",
        sink.to_text()
    );
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE1032"),
        "expected AE1032 suggestion encouraging zero-import ambient useState, got:\n{}",
        sink.to_text()
    );
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let susp = screen.root().children().get(0).unwrap();
    assert_eq!(susp.r#type(), NodeType::Suspense);
    let eb = susp.children().iter().find(|c| c.id().to_str().unwrap() == "eb").unwrap();
    assert_eq!(eb.r#type(), NodeType::ErrorBoundary);
    let heart = eb.children().iter().find(|c| c.id().to_str().unwrap() == "ic_heart").unwrap();
    assert_eq!(heart.r#type(), NodeType::Icon);
    assert!(!heart.text_value().is_empty());
    let close = eb.children().iter().find(|c| c.id().to_str().unwrap() == "ic_close").unwrap();
    assert_eq!(close.r#type(), NodeType::Icon);
    assert_eq!(close.text_value().to_str().unwrap(), "close");
}

#[test]
fn material_custom_and_dynamic_icon_diagnostics_follow_profile_rules() {
    use aether_common::icons_config::IconsConfig;
    use std::collections::HashMap;

    // 1. Valid `material:`, custom `brand_mark` / `app:brand_mark`, and finite ternary pass Strict.
    let icons_cfg = IconsConfig::from_app_config(&serde_json::json!({
        "icons": {
            "custom": {
                "entries": {
                    "brand_mark": { "src": "icons/brand_mark.svg", "tint": "original" }
                }
            }
        }
    }))
    .unwrap();
    let resolver = crate::MemoryFileResolver::new(HashMap::new()).with_icons_config(icons_cfg);
    let valid_tsx = r#"
        const STATUS_ICONS: Record<string, string> = {
            ok: "check_circle",
            launch: "material:rocket_launch",
        };
        export default function App() {
            const [active, setActive] = useState(false);
            const [status] = useState("ok");
            const derivedIcon = active ? "favorite" : "material:trending_up";
            return (
                <HStack>
                    <Icon id="mat" name="material:rocket_launch" />
                    <Icon id="cust_bare" name="brand_mark" />
                    <Icon id="cust_prefixed" name="app:brand_mark" />
                    <Icon id="cond" name={active ? "favorite" : "material:trending_up"} />
                    <Icon id="derived" name={derivedIcon} />
                    <Icon id="map_lookup" name={STATUS_ICONS[status] ?? "info"} />
                </HStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let opts = crate::CompileOptions {
        profile: CompilerProfile::Strict,
        scripting: true,
        trust: crate::Trust::Trusted,
        resolve_dir: None,
        initial_state: None,
        component_libraries: &[],
    };
    let compiled = crate::compile(
        crate::Source::Text { text: valid_tsx, path: Path::new("icons_valid.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("{e:?}\n{}", sink.to_text()));
    assert!(sink.is_empty(), "expected zero diagnostics, got:\n{}", sink.to_text());
    let screen = UIScreen::parse(&compiled).unwrap();
    let root = screen.root();
    let pref =
        root.children().iter().find(|c| c.id().to_str().unwrap() == "cust_prefixed").unwrap();
    assert_eq!(pref.text_value().to_str().unwrap(), "brand_mark");

    // 2. Misspelled `material:` emits AE1102 Error with edit-distance suggestion (blocks Parity).
    let typo_tsx = r#"
        export default function App() {
            return <Icon name="material:rocket_lanch" />;
        }
    "#;
    let mut typo_sink = aether_web_ssr::DiagnosticSink::new();
    let parity_opts = crate::CompileOptions { profile: CompilerProfile::Parity, ..opts };
    let typo_res = crate::compile(
        crate::Source::Text { text: typo_tsx, path: Path::new("icons_typo.tsx") },
        &resolver,
        &parity_opts,
        &mut typo_sink,
    );
    assert!(typo_res.is_err(), "AE1102 Error must block Parity");
    let ae1102 =
        typo_sink.diagnostics().iter().find(|d| d.code == "AE1102").expect("expected AE1102");
    assert_eq!(ae1102.severity, aether_web_ssr::DiagnosticSeverity::Error);
    assert!(ae1102.message.contains("material:rocket_launch"), "{}", ae1102.message);

    // 3. Unbounded dynamic `<Icon name={row.icon}/>`: always Warning (`AE1103`), non-blocking in
    //    Parity, blocking in Strict when `icons.material.include` is empty, and silenced when
    //    `icons.material.include` is populated!
    let dyn_tsx = r#"
        export default function App() {
            const [row] = useState({ icon: "rocket_launch" });
            return <Icon name={row.icon} />;
        }
    "#;
    let mut parity_dyn_sink = aether_web_ssr::DiagnosticSink::new();
    let parity_dyn_res = crate::compile(
        crate::Source::Text { text: dyn_tsx, path: Path::new("icons_dyn.tsx") },
        &resolver,
        &parity_opts,
        &mut parity_dyn_sink,
    );
    assert!(parity_dyn_res.is_ok(), "AE1103 Warning must not block Parity");
    let w_parity = parity_dyn_sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1103")
        .expect("expected AE1103 in Parity");
    assert_eq!(w_parity.severity, aether_web_ssr::DiagnosticSeverity::Warning);

    let mut strict_dyn_sink = aether_web_ssr::DiagnosticSink::new();
    let strict_dyn_res = crate::compile(
        crate::Source::Text { text: dyn_tsx, path: Path::new("icons_dyn.tsx") },
        &resolver,
        &opts,
        &mut strict_dyn_sink,
    );
    assert!(strict_dyn_res.is_err(), "AE1103 Warning must block Strict");
    let w_strict = strict_dyn_sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1103")
        .expect("expected AE1103 in Strict");
    assert_eq!(
        w_strict.severity,
        aether_web_ssr::DiagnosticSeverity::Warning,
        "AE1103 severity must stay Warning in Strict"
    );

    let bounded_cfg = IconsConfig::from_app_config(&serde_json::json!({
        "icons": { "material": { "include": ["rocket_launch"] } }
    }))
    .unwrap();
    let bounded_resolver =
        crate::MemoryFileResolver::new(HashMap::new()).with_icons_config(bounded_cfg);
    let mut bounded_sink = aether_web_ssr::DiagnosticSink::new();
    crate::compile(
        crate::Source::Text { text: dyn_tsx, path: Path::new("icons_dyn.tsx") },
        &bounded_resolver,
        &opts,
        &mut bounded_sink,
    )
    .expect("icons.material.include satisfies AE1103 in Strict");
    assert!(bounded_sink.is_empty(), "{}", bounded_sink.to_text());
}
