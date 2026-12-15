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

//! Scroll-linked state (STATE_SEMANTICS.md §13): `useScrollOffset` / `useScrollProgress` link a
//! state to the scroll view with that id, `scrollOffsetKey` / `scrollProgressKey` name one
//! directly, and a binding that reads it must be paint-only (AE1106).
#![cfg(test)]

use super::*;

fn find_scroll(n: layout_rust_proto::UINodeView<'_>) -> Option<layout_rust_proto::UINodeView<'_>> {
    if !n.scroll_offset_key().is_empty() || !n.scroll_progress_key().is_empty() {
        return Some(n);
    }
    n.children().iter().find_map(find_scroll)
}

fn codes(tsx: &str) -> Vec<(String, String)> {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("s.tsx"), &mut sink);
    sink.diagnostics().iter().map(|d| (d.code.to_string(), d.message.clone())).collect()
}

#[test]
fn hooks_link_state_to_the_scroll_view_and_paint_bindings_are_fine() {
    let tsx = r#"
        export default function Feed() {
            const y = useScrollOffset('feed');
            const p = useScrollProgress('feed');
            return (
                <VStack>
                    <Box style={{ opacity: 1 - p, transform: `translateY(${-y / 2}px)` }}>
                        <Text>Header</Text>
                    </Box>
                    <ScrollView id="feed"><Text>Row</Text></ScrollView>
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parses");
    let sv = find_scroll(screen.root()).expect("scroll view with keys");
    assert_eq!(sv.scroll_offset_key(), "y");
    assert_eq!(sv.scroll_progress_key(), "p");
    assert!(!codes(tsx).iter().any(|(c, _)| c == "AE1106"), "{:?}", codes(tsx));
}

#[test]
fn attributes_name_the_keys_directly() {
    let tsx = r#"
        export default function Feed() {
            const [y] = useState(0);
            return (
                <ScrollView scrollOffsetKey="y" scrollProgressKey="p">
                    <Text style={{ opacity: y > 10 ? 0.5 : 1 }}>Row</Text>
                </ScrollView>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parses");
    let sv = find_scroll(screen.root()).expect("scroll view with keys");
    assert_eq!((sv.scroll_offset_key(), sv.scroll_progress_key()), ("y".into(), "p".into()));
}

#[test]
fn layout_bindings_and_dangling_hooks_are_ae1106() {
    let layout = r#"
        export default function Feed() {
            const y = useScrollOffset('feed');
            return (
                <VStack>
                    <Box style={{ height: 200 - y }}><Text>Header</Text></Box>
                    <ScrollView id="feed"><Text>Row</Text></ScrollView>
                </VStack>
            );
        }
    "#;
    assert!(
        codes(layout).iter().any(|(c, m)| c == "AE1106" && m.contains('y')),
        "{:?}",
        codes(layout)
    );
    let dangling = r#"
        export default function Feed() {
            const y = useScrollOffset('nowhere');
            return <Text style={{ opacity: y }}>Row</Text>;
        }
    "#;
    assert!(codes(dangling).iter().any(|(c, m)| c == "AE1106" && m.contains("nowhere")));
}

/// The AE1106 messages of `tsx` that name scroll-linked state `y`.
fn scroll_findings(tsx: &str) -> Vec<String> {
    codes(tsx)
        .into_iter()
        .filter(|(c, m)| c == "AE1106" && m.contains("`y`"))
        .map(|(_, m)| m)
        .collect()
}

/// A screen whose header reads `y` (the feed's offset) through `header`, and whose `n` is plain
/// state.
fn feed(header: &str) -> String {
    format!(
        r#"
        export default function Feed() {{
            const y = useScrollOffset('feed');
            const [n, setN] = useState(0);
            return (
                <VStack>
                    {header}
                    <ScrollView id="feed"><Text>Row</Text></ScrollView>
                </VStack>
            );
        }}
    "#
    )
}

#[test]
fn computed_classes_that_read_scroll_state_are_ae1106() {
    let positive = feed(r#"<Box className={y > 100 ? 'compact' : 'tall'}><Text>H</Text></Box>"#);
    let found = scroll_findings(&positive);
    assert!(found.iter().any(|m| m.contains("className")), "{found:?}");
    // A class list from other state, next to a paint-only read of `y`, is fine.
    let negative = feed(
        r#"<Box className={n > 1 ? 'compact' : 'tall'} style={{ opacity: 1 - y / 200 }}><Text>H</Text></Box>"#,
    );
    assert!(scroll_findings(&negative).is_empty(), "{:?}", scroll_findings(&negative));
}

#[test]
fn class_toggles_decided_by_scroll_state_are_ae1106() {
    let positive = feed(
        r#"<Button id="hdr" onClick={() => { if (y > 100) { document.getElementById('hdr').classList.add('compact'); } }}>H</Button>"#,
    );
    let found = scroll_findings(&positive);
    assert!(found.iter().any(|m| m.contains("classList")), "{found:?}");
    let negative = feed(
        r#"<Button id="hdr" onClick={() => { if (n > 1) { document.getElementById('hdr').classList.add('compact'); } }}>H</Button>"#,
    );
    assert!(scroll_findings(&negative).is_empty(), "{:?}", scroll_findings(&negative));
}

#[test]
fn bound_flags_and_text_that_read_scroll_state_are_ae1106() {
    // A bound flag switches the node's style case (`style_switch`); text relayouts.
    for header in [
        r#"<Button disabled={y > 10}>H</Button>"#,
        r#"<Text>{`Scrolled ${y}`}</Text>"#,
        r#"<Box style={{ padding: y > 50 ? 8 : 16 }}><Text>H</Text></Box>"#,
    ] {
        assert!(!scroll_findings(&feed(header)).is_empty(), "{header}");
    }
    for header in [
        r#"<Button disabled={n > 10} style={{ transform: `scale(${1 - y / 1000})` }}>H</Button>"#,
        r#"<Box style={{ background: y > 50 ? 'red' : 'blue' }}><Text>{n}</Text></Box>"#,
    ] {
        assert!(
            scroll_findings(&feed(header)).is_empty(),
            "{header}: {:?}",
            scroll_findings(&feed(header))
        );
    }
}

fn find_header(n: layout_rust_proto::UINodeView<'_>) -> Option<layout_rust_proto::UINodeView<'_>> {
    if n.has_collapsing_header() {
        return Some(n);
    }
    n.children().iter().find_map(find_header)
}

/// `<CollapsingHeader>` (§13) lowers to a box with the config, its header and scroll view as
/// children, and `useCollapsedFraction('id')` names its fraction key, which only paint-only
/// bindings may read.
#[test]
fn collapsing_header_lowers_to_its_config_and_fraction_key() {
    use layout_rust_proto::{CollapseBehavior, CollapsingHeaderVariant, NodeType};
    let tsx = r#"
        export default function Inbox() {
            const collapsed = useCollapsedFraction('inbox');
            return (
                <CollapsingHeader id="inbox" variant="medium" behavior="enterAlways" snap={false}>
                    <AppBar>
                        <Text>Inbox</Text>
                        <Box style={{ opacity: collapsed }}><Text>Search</Text></Box>
                    </AppBar>
                    <ScrollView><Text>Row</Text></ScrollView>
                </CollapsingHeader>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parses");
    let header = find_header(screen.root()).expect("a collapsing header");
    assert_eq!(header.r#type(), NodeType::Box);
    let cfg = header.collapsing_header();
    assert_eq!(cfg.variant(), CollapsingHeaderVariant::Medium);
    assert_eq!(cfg.behavior(), CollapseBehavior::EnterAlways);
    assert!(cfg.has_snap() && !cfg.snap());
    assert_eq!(cfg.collapsed_fraction_key(), "collapsed");
    let kids: Vec<_> = header.children().iter().collect();
    assert_eq!(kids.len(), 2);
    assert_eq!(kids[1].r#type(), NodeType::ScrollView);
    assert!(codes(tsx).is_empty(), "{:?}", codes(tsx));

    // Defaults: the variant and behavior stay unspecified (large, exit-until-collapsed).
    let plain = r#"
        export default function Inbox() {
            return (
                <CollapsingHeader>
                    <AppBar><Text>Inbox</Text></AppBar>
                    <ScrollView><Text>Row</Text></ScrollView>
                </CollapsingHeader>
            );
        }
    "#;
    let pb = compile_str(plain).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parses");
    let cfg = find_header(screen.root()).expect("a collapsing header").collapsing_header();
    assert_eq!(cfg.variant(), CollapsingHeaderVariant::Unspecified);
    assert_eq!(cfg.behavior(), CollapseBehavior::Unspecified);
    assert!(!cfg.has_snap());
}

#[test]
fn collapsed_fraction_misuse_is_reported() {
    // Layout that reads the fraction relayouts every frame.
    let layout = r#"
        export default function Inbox() {
            const collapsed = useCollapsedFraction('inbox');
            return (
                <CollapsingHeader id="inbox">
                    <AppBar><Text style={{ height: 40 + collapsed * 20 }}>Inbox</Text></AppBar>
                    <ScrollView><Text>Row</Text></ScrollView>
                </CollapsingHeader>
            );
        }
    "#;
    assert!(codes(layout).iter().any(|(c, _)| c == "AE1106"), "{:?}", codes(layout));
    // A hook naming a scroll view (not a collapsing header).
    let wrong = r#"
        export default function Inbox() {
            const collapsed = useCollapsedFraction('feed');
            return (
                <VStack style={{ opacity: collapsed }}>
                    <ScrollView id="feed"><Text>Row</Text></ScrollView>
                </VStack>
            );
        }
    "#;
    let found = codes(wrong);
    assert!(
        found.iter().any(|(c, m)| c == "AE1106" && m.contains("no collapsing header")),
        "{found:?}"
    );
    // The wrong shape, and an unknown behavior.
    let shape = r#"
        export default function Inbox() {
            return (
                <CollapsingHeader behavior="sometimes">
                    <AppBar><Text>Inbox</Text></AppBar>
                    <ScrollView direction="horizontal"><Text>Row</Text></ScrollView>
                </CollapsingHeader>
            );
        }
    "#;
    let found = codes(shape);
    assert_eq!(found.iter().filter(|(c, _)| c == "AE1108").count(), 2, "{found:?}");
}

/// `scrollTransition` lowers to `UINode.scroll_transition` (§13): both edges, or per edge.
#[test]
fn scroll_transition_lowers_to_both_edges_or_each() {
    let tsx = r#"
        export default function Feed() {
            return (
                <ScrollView>
                    <Box id="card" scrollTransition={{ opacity: 0.3, scale: 0.75 }}><Text>A</Text></Box>
                    <Box id="tilt" scrollTransition={{ leading: { offsetY: -20, rotation: -8 }, trailing: { offsetY: 20, rotation: 8 } }}>
                        <Text>B</Text>
                    </Box>
                </ScrollView>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parses");
    fn find<'a>(
        n: layout_rust_proto::UINodeView<'a>,
        id: &str,
    ) -> Option<layout_rust_proto::UINodeView<'a>> {
        if n.id() == id {
            return Some(n);
        }
        n.children().iter().find_map(|c| find(c, id))
    }
    let card = find(screen.root(), "card").expect("card");
    assert!(card.has_scroll_transition());
    let st = card.scroll_transition();
    assert_eq!((st.leading().opacity(), st.leading().scale()), (0.3, 0.75));
    assert_eq!((st.trailing().opacity(), st.trailing().scale()), (0.3, 0.75));
    assert!(!st.leading().has_offset_y());
    let tilt = find(screen.root(), "tilt").expect("tilt").scroll_transition();
    assert_eq!((tilt.leading().offset_y(), tilt.leading().rotation_deg()), (-20.0, -8.0));
    assert_eq!((tilt.trailing().offset_y(), tilt.trailing().rotation_deg()), (20.0, 8.0));
    assert!(!tilt.trailing().has_opacity());
    assert!(codes(tsx).iter().all(|(c, _)| c != "AE1109"), "{:?}", codes(tsx));
    let bad = r#"
        export default function Feed() {
            return <ScrollView><Box scrollTransition={{ blur: 4 }}><Text>A</Text></Box></ScrollView>;
        }
    "#;
    assert!(
        codes(bad).iter().any(|(c, m)| c == "AE1109" && m.contains("blur")),
        "{:?}",
        codes(bad)
    );
}
