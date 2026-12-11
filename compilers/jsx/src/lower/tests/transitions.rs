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

//! Declarative transitions (STATE_SEMANTICS.md §17, §30): `style.transition` lowers to change
//! tracks (springs included), `enterFrom` / `exitTo` to mount / unmount tracks, and values no
//! track carries are AE1067 / AE1068.
#![cfg(test)]

use super::*;
use layout_rust_proto::{AnimatedPropertyType as P, SpringPreset};

#[test]
fn style_transition_lowers_to_change_tracks_with_springs() {
    let tsx = r#"
        export default function Card() {
            const [on, setOn] = useState(false);
            return (
                <Box
                    style={{
                        opacity: on ? 1 : 0.5,
                        transition: 'opacity 200ms ease-out 40ms, transform spring(bouncy)',
                    }}
                    onClick={() => setOn(!on)}
                >
                    <Text>Card</Text>
                </Box>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parses");
    let root = screen.root();
    let anim = root.animation();
    let tracks: Vec<_> = anim.tracks().iter().collect();
    assert_eq!(tracks.len(), 5, "opacity + four transform axes");
    let op = &tracks[0];
    assert_eq!(op.property(), P::AnimatedPropertyOpacity);
    assert!(op.transition_on_change());
    assert_eq!((op.duration_ms(), op.delay_ms()), (200, 40));
    assert_eq!(op.curve(), "ease-out");
    assert!(!op.has_spring());
    let tx = &tracks[1];
    assert_eq!(tx.property(), P::AnimatedPropertyTranslationX);
    assert_eq!(tx.spring().preset(), SpringPreset::Bouncy);
    assert_eq!(tx.duration_ms(), 0);
    // A per-property transition is not a node-level one.
    assert_eq!(root.layout_style().transition_duration_ms(), 0);
}

#[test]
fn transition_all_with_a_curve_stays_node_level_plus_a_color_track() {
    let tsx = r#"
        export default function Card() {
            return <Box style={{ transition: 'all 150ms ease' }}><Text>Card</Text></Box>;
        }
    "#;
    let screen = UIScreen::parse(&compile_str(tsx).expect("compiles")).expect("parses");
    assert_eq!(screen.root().layout_style().transition_duration_ms(), 150);
    // A text color track carries `all`'s timing to the texts that inherit the color (§17.3).
    let tracks = screen.root().animation().tracks();
    assert_eq!(tracks.len(), 1);
    let t = tracks.get(0).unwrap();
    assert_eq!(t.property(), layout_rust_proto::AnimatedPropertyType::AnimatedPropertyTextColor);
    assert_eq!(t.duration_ms(), 150);
    assert!(t.transition_on_change());
}

#[test]
fn enter_from_and_exit_to_lower_to_mount_and_unmount_tracks() {
    let tsx = r#"
        export default function Toast() {
            const [shown, setShown] = useState(true);
            return (
                <VStack>
                    {shown && (
                        <Box
                            enterFrom={{ opacity: 0, transform: 'translateY(16px)' }}
                            exitTo={{ opacity: 0 }}
                            style={{ transition: 'opacity 180ms ease-out' }}
                        >
                            <Text>Saved</Text>
                        </Box>
                    )}
                    <Button onClick={() => setShown(!shown)}>Toggle</Button>
                </VStack>
            );
        }
    "#;
    let screen = UIScreen::parse(&compile_str(tsx).expect("compiles")).expect("parses");
    let toast = screen.root().children().get(0).expect("toast");
    let anim = toast.animation();
    assert!(anim.animate_on_mount() && anim.animate_on_unmount());
    // Tracks without timing of their own (translateY) take the platform spring.
    assert_eq!(anim.spring().preset(), SpringPreset::PlatformDefault);
    let op = anim.tracks().get(0).expect("opacity");
    assert_eq!(op.property(), P::AnimatedPropertyOpacity);
    assert!(op.animate_on_mount() && op.animate_on_unmount() && op.transition_on_change());
    assert_eq!((op.enter_from(), op.exit_to(), op.duration_ms()), (0.0, 0.0, 180));
    let ty = anim.tracks().get(1).expect("translateY");
    assert_eq!(ty.property(), P::AnimatedPropertyTranslationY);
    assert_eq!(ty.enter_from(), 16.0);
}

#[test]
fn unsupported_transition_values_are_findings() {
    let tsx = r#"
        export default function Card() {
            return (
                <VStack>
                    <Box style={{ transition: 'opacity 1s steps(4)' }}><Text>A</Text></Box>
                    <Box style={{ transition: 'box-shadow 120ms' }}><Text>B</Text></Box>
                    <Box style={{ transitionDuration: '120ms' }}><Text>C</Text></Box>
                    <Box enterFrom={{ color: 'red' }}><Text>D</Text></Box>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("tx.tsx"), &mut sink);
    let codes: Vec<(String, String)> =
        sink.diagnostics().iter().map(|d| (d.code.to_string(), d.message.clone())).collect();
    let has = |code: &str, needle: &str| codes.iter().any(|(c, m)| c == code && m.contains(needle));
    assert!(has("AE1067", "steps(4)"), "{codes:?}");
    // A property no track carries falls back to the node-level duration, without a finding.
    assert!(!codes.iter().any(|(_, m)| m.contains("box-shadow")), "{codes:?}");
    assert!(has("AE1067", "120ms"), "{codes:?}");
    assert!(has("AE1067", "red"), "{codes:?}");
}
