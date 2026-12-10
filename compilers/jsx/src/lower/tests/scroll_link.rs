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
