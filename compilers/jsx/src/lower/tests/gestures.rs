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

//! Gesture physics (STATE_SEMANTICS.md §31): `onPinch` / `onRotate` setters name the scale and
//! rotation keys, `dragBounds` / `snapPointsX|Y` / `releaseSpring` / `snapIndexKey` /
//! `minScale` / `maxScale` fill `GestureConfig`, and malformed values are AE1067.
#![cfg(test)]

use super::*;
use layout_rust_proto::{BoundsBehavior, SpringPreset};

#[test]
fn gesture_attributes_lower_to_gesture_config() {
    let tsx = r#"
        export default function Carousel() {
            const [x, setX] = useState(0);
            const [page, setPage] = useState(0);
            const [scale, setScale] = useState(1);
            const [angle, setAngle] = useState(0);
            return (
                <Box
                    onDrag={(dx) => setX(dx)}
                    onPinch={(s) => setScale(s)}
                    onRotate={(deg) => setAngle(deg)}
                    dragBounds={{ minX: -600, maxX: 0, behavior: 'rubberBand' }}
                    snapPointsX={[0, -300, -600]}
                    snapIndexKey="page"
                    releaseSpring="spring(snappy)"
                    minScale={0.5}
                    maxScale={4}
                    style={{ transform: `translateX(${x}px) scale(${scale})` }}
                >
                    <Text>{page}</Text>
                </Box>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parses");
    let g = screen.root().gesture();
    assert_eq!(g.drag_x_key(), "x");
    assert_eq!(g.scale_key(), "scale");
    assert_eq!(g.rotation_key(), "angle");
    assert_eq!(g.snap_index_key(), "page");
    assert_eq!(g.snap_points_x().iter().collect::<Vec<f32>>(), vec![0.0, -300.0, -600.0]);
    assert!(g.snap_points_y().is_empty());
    let b = g.bounds();
    assert_eq!((b.min_x(), b.max_x()), (-600.0, 0.0));
    assert!(!b.has_min_y() && !b.has_max_y());
    assert_eq!(b.behavior(), BoundsBehavior::RubberBand);
    assert_eq!(g.release_spring().preset(), SpringPreset::Snappy);
    assert_eq!((g.min_scale(), g.max_scale()), (0.5, 4.0));
    // The setters are gesture keys, not actions.
    assert!(screen
        .root()
        .actions()
        .iter()
        .all(|a| a.trigger() != "onPinch" && a.trigger() != "onRotate"));
}

/// Percentages snap to fractions of the node's measured size (`snap_fractions_x` / `_y`, §31.3).
#[test]
fn percentage_snap_points_lower_to_snap_fractions() {
    let tsx = r#"
        export default function Sheet() {
            const [y, setY] = useState(0);
            return (
                <Box onDrag={(_dx, dy) => setY(dy)} snapPointsY={['0%', '-50%', '-100%']} snapIndexKey="stop">
                    <Text>{y}</Text>
                </Box>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parses");
    let g = screen.root().gesture();
    assert!(g.snap_points_y().is_empty());
    assert_eq!(g.snap_fractions_y().iter().collect::<Vec<f32>>(), vec![0.0, -0.5, -1.0]);
    assert_eq!(g.snap_index_key(), "stop");
}

#[test]
fn malformed_gesture_values_are_findings() {
    let tsx = r#"
        export default function Card() {
            const [x, setX] = useState(0);
            return (
                <VStack>
                    <Box onDrag={(dx) => setX(dx)} dragBounds={{ minX: 10, maxX: 0 }}><Text>A</Text></Box>
                    <Box onDrag={(dx) => setX(dx)} snapPointsX={[]}><Text>B</Text></Box>
                    <Box onDrag={(dx) => setX(dx)} releaseSpring="ease-out"><Text>C</Text></Box>
                    <Box onDrag={(dx) => setX(dx)} dragBounds={{ behavior: 'sticky' }}><Text>D</Text></Box>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("g.tsx"), &mut sink);
    let codes: Vec<(String, String)> =
        sink.diagnostics().iter().map(|d| (d.code.to_string(), d.message.clone())).collect();
    let count = codes.iter().filter(|(c, m)| {
        c == "AE1067"
            && (m.contains("dragBounds")
                || m.contains("snapPointsX")
                || m.contains("releaseSpring"))
    });
    assert_eq!(count.count(), 4, "{codes:?}");
}

/// `transition: 'color ...'` is a text-color track (§17.3).
#[test]
fn color_transition_lowers_to_a_text_color_track() {
    let tsx = r#"
        export default function Label() {
            const [on, setOn] = useState(false);
            return (
                <Text onClick={() => setOn(!on)} style={{ color: on ? '#6750a4' : '#49454f', transition: 'color 200ms ease-out' }}>
                    Inbox
                </Text>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parses");
    fn find(n: layout_rust_proto::UINodeView<'_>) -> Option<layout_rust_proto::AnimationTrack> {
        if n.has_animation() {
            if let Some(t) = n.animation().tracks().iter().find(|t| {
                t.property() == layout_rust_proto::AnimatedPropertyType::AnimatedPropertyTextColor
            }) {
                return Some(t.to_owned());
            }
        }
        n.children().iter().find_map(find)
    }
    let t = find(screen.root()).expect("a text color track");
    assert!(t.transition_on_change());
    assert_eq!(t.duration_ms(), 200);
}

#[test]
fn horizontal_only_swipe_props_set_horizontal_drag_axis() {
    let tsx = r#"
        import Aether, { useState, Box, ScrollView } from 'aetherux';

        export default function SwipeList() {
            const [last, setLast] = useState("");
            return (
                <ScrollView id="list">
                    <Box
                        id="h_row"
                        onSwipeLeft={() => setLast("archive")}
                        onSwipeRight={() => setLast("read")}
                    />
                    <Box
                        id="v_row"
                        onSwipeUp={() => setLast("up")}
                        onSwipeDown={() => setLast("down")}
                    />
                    <Box
                        id="explicit_row"
                        dragAxis="horizontal"
                        onDragEnd={() => setLast("drag")}
                    />
                </ScrollView>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let list = screen.root();
    let h_row = list.children().get(0).expect("h_row");
    assert_eq!(h_row.gesture().drag_axis(), layout_rust_proto::DragAxis::Horizontal);
    assert_eq!(h_row.actions().len(), 1);
    assert_eq!(h_row.actions().get(0).unwrap().trigger().to_str().unwrap(), "onDragEnd");

    let v_row = list.children().get(1).expect("v_row");
    assert_eq!(v_row.gesture().drag_axis(), layout_rust_proto::DragAxis::Vertical);

    let explicit_row = list.children().get(2).expect("explicit_row");
    assert_eq!(explicit_row.gesture().drag_axis(), layout_rust_proto::DragAxis::Horizontal);
}

#[test]
fn html_image_long_press_lowers_event_src_alt_and_share_file() {
    let tsx = r#"
import { Html, Aether, useState } from 'aether';
export default function MailView() {
  const [pickedSrc, setPickedSrc] = useState('');
  const [pickedAlt, setPickedAlt] = useState('');
  return (
    <Html
      id="mail_body"
      srcdoc={'<img src="/api/gmail/attachment?id=7" alt="Receipt" />'}
      onImageLongPress={({ src, alt }) => {
        setPickedSrc(src);
        setPickedAlt(alt);
        Aether.share({
          title: alt,
          files: [{ filename: 'receipt.png', mimeType: 'image/png', url: src }],
        });
      }}
    />
  );
}
"#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parses");
    fn find_html<'a>(
        n: layout_rust_proto::UINodeView<'a>,
    ) -> Option<layout_rust_proto::UINodeView<'a>> {
        if n.r#type() == layout_rust_proto::NodeType::Html {
            return Some(n);
        }
        n.children().iter().find_map(find_html)
    }
    let html_node = find_html(screen.root()).expect("expected HTML node");
    let act = html_node
        .actions()
        .iter()
        .find(|a| a.trigger().to_str().unwrap_or("") == "onImageLongPress")
        .expect("expected onImageLongPress action");
    assert!(
        act.script_payload().is_empty(),
        "onImageLongPress should lower to typed commands, not script: {:?}",
        act.script_payload()
    );
    let share_cmd = act
        .commands()
        .iter()
        .find(|c| c.r#type() == layout_rust_proto::CommandType::Share)
        .expect("expected typed Share command");
    let sp = share_cmd.share_params();
    assert_eq!(sp.files().len(), 1);
    let f = sp.files().get(0).unwrap();
    assert_eq!(f.filename().to_str().unwrap(), "receipt.png");
    assert_eq!(f.mime_type().to_str().unwrap(), "image/png");
    assert!(f.has_url_expr(), "ShareFile.url_expr should bind $event.src");
}

#[test]
fn scroll_view_on_refresh_and_refreshing_lower_to_typed_action_and_field() {
    let tsx = r#"
        import { useState, ScrollView, Text } from 'aetherux';

        export default function RefreshDemo() {
            const [syncing, setSyncing] = useState(false);
            return (
                <ScrollView
                    id="feed"
                    refreshing={syncing}
                    onRefresh={() => setSyncing(true)}
                >
                    <Text>Row</Text>
                </ScrollView>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parses");
    let feed = screen.root();
    assert_eq!(feed.r#type(), layout_rust_proto::NodeType::ScrollView);
    assert!(!feed.scroll_refreshing());
    let refresh_act = feed
        .actions()
        .iter()
        .find(|a| a.trigger().to_str().unwrap() == "onRefresh")
        .expect("onRefresh action present");
    assert!(!refresh_act.commands().is_empty());
    assert!(
        feed.state_bindings().iter().any(|b| b.key().to_str().unwrap() == "refreshing"),
        "expected reactive refreshing binding"
    );

    let static_tsx = r#"
        import { ScrollView, Text } from 'aetherux';
        export default function StaticRefresh() {
            return <ScrollView id="static_feed" refreshing={true}><Text>Row</Text></ScrollView>;
        }
    "#;
    let static_pb = compile_str(static_tsx).expect("compiles static");
    let static_screen = UIScreen::parse(&static_pb).expect("parses static");
    assert!(static_screen.root().scroll_refreshing());
}
