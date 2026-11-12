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

//! Transcoder parity between the entry points, and small formatting helpers.

use super::*;

#[test]
fn test_has_top_level_semicolon() {
    // The `stateValue` helper is one expression even though its arrow body has `;`.
    assert!(!has_top_level_semicolon(
        "((__k) => { if (__k == null) return null; return __k; })(\"a;b\")"
    ));
    assert!(!has_top_level_semicolon("'a;b' + \"c;d\" + `e;f`"));
    assert!(!has_top_level_semicolon("'it\\'s;' + x"));
    assert!(has_top_level_semicolon("Aether.setState('x', 1); go()"));
    assert!(has_top_level_semicolon("f((x) => { a; });"));
}

#[test]
fn test_format_dimension_value_zero_dp_and_omitted() {
    let mut dv_zero_dp = layout_rust_proto::DimensionValue::new();
    dv_zero_dp.set_dp(0.0);
    assert_eq!(format_dimension_value(&dv_zero_dp.as_view()), Some("0px".to_string()));

    let mut dv_positive_dp = layout_rust_proto::DimensionValue::new();
    dv_positive_dp.set_dp(22.0);
    assert_eq!(format_dimension_value(&dv_positive_dp.as_view()), Some("22px".to_string()));

    let mut dv_pct = layout_rust_proto::DimensionValue::new();
    dv_pct.set_percentage(0.0);
    assert_eq!(format_dimension_value(&dv_pct.as_view()), Some("0%".to_string()));

    let dv_unset = layout_rust_proto::DimensionValue::new();
    assert_eq!(format_dimension_value(&dv_unset.as_view()), None);
}

#[test]
fn test_pure_upb_direct_single_pass_telemetry_and_parity() {
    let mut reg = AtomicStyleRegistry::new(CompilationMode::Development);
    reg.register_rule("padding", "16px", None, true);
    reg.register_rule("background-color", "#ffffff", None, true);
    reg.register_rule("color", "#333333", None, true);
    reg.register_rule("border-radius", "8px", None, true);
    let frozen = reg.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("/home");
    screen.set_title("Home Page");

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    let mut root_padding = layout_rust_proto::EdgeInsets::new();
    root_padding.top_mut().set_dp(16.0);
    root_padding.right_mut().set_dp(16.0);
    root_padding.bottom_mut().set_dp(16.0);
    root_padding.left_mut().set_dp(16.0);
    root.layout_style_mut().set_padding(root_padding);
    let mut root_bg = layout_rust_proto::ColorValue::new();
    root_bg.set_argb(0xFFFFFFFFu32);
    root.layout_style_mut().set_background_color(root_bg);

    let mut btn = layout_rust_proto::UINode::new();
    btn.set_id("btn");
    btn.set_type(layout_rust_proto::NodeType::Button);
    btn.set_text_value("Click Me");
    btn.set_url("/profile");
    root.children_mut().push(btn);

    let mut susp = layout_rust_proto::UINode::new();
    susp.set_id("susp");
    susp.set_type(layout_rust_proto::NodeType::Suspense);

    let mut fb = layout_rust_proto::UINode::new();
    fb.set_id("fb");
    fb.set_type(layout_rust_proto::NodeType::Box);
    let mut skel = layout_rust_proto::UINode::new();
    skel.set_id("skel");
    skel.set_type(layout_rust_proto::NodeType::Text);
    skel.set_text_value("Loading...");
    fb.children_mut().push(skel);
    susp.children_mut().push(fb);

    let mut content = layout_rust_proto::UINode::new();
    content.set_id("content");
    content.set_type(layout_rust_proto::NodeType::Text);
    content.set_text_value("Real Data");
    susp.children_mut().push(content);

    root.children_mut().push(susp);
    screen.set_root(root);

    let pb_bytes = screen.serialize().unwrap();

    let upb_screen = parse_upb_screen_from_bytes(&pb_bytes).unwrap();
    let upb_art = transcode_upb_screen_direct(
        &upb_screen,
        "/home",
        "/_aether/styles/aether.12345678.css",
        "12345678",
        r#"{"user": "Alex"}"#,
        true,
        &frozen,
    )
    .unwrap();

    let single_art = transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/home",
        "/_aether/styles/aether.12345678.css",
        "12345678",
        r#"{"user": "Alex"}"#,
        true,
        &frozen,
    )
    .unwrap();

    assert_eq!(single_art.route, upb_art.route);
    assert_eq!(single_art.lfh, upb_art.lfh);
    assert_eq!(single_art.page_title, upb_art.page_title);
    assert_eq!(single_art.shell_root_html, upb_art.shell_root_html);
    assert_eq!(single_art.deferred_fragments.len(), upb_art.deferred_fragments.len());

    // Performance Benchmark (200 iterations)
    let iterations = 200;
    let mut warm_chunk1_times = Vec::with_capacity(iterations);
    let mut upb_transcode_times = Vec::with_capacity(iterations);
    let mut upb_chunk1_times = Vec::with_capacity(iterations);

    let precomputed_art = single_art.clone();

    for _ in 0..iterations {
        // Warm path: In-memory pre-warmed artifacts -> Chunk 1 HTML string
        let t0 = std::time::Instant::now();
        let (chunk1, _, _, _) = crate::web::build_aether_html_chunks_from_artifacts(
            &precomputed_art,
            "body { margin: 0; }",
            "12345678",
            r#"{"user": "Alex"}"#,
            None,
            false,
            None,
            None,
            None,
            None,
            None,
            true,
            None,
        );
        let t1 = std::time::Instant::now();
        warm_chunk1_times.push(t1.duration_since(t0).as_nanos());

        // UPB Direct path: In-memory .pb bytes -> Zero-Copy UPB Transcoder -> Chunk 1 HTML
        // string
        let t_u0 = std::time::Instant::now();
        let art_upb = transcode_protobuf_direct_single_pass(
            &pb_bytes,
            "/home",
            "/_aether/styles/aether.12345678.css",
            "12345678",
            r#"{"user": "Alex"}"#,
            true,
            &frozen,
        )
        .unwrap();
        let t_u_trans = std::time::Instant::now();
        let (chunk1_upb, _, _, _) = crate::web::build_aether_html_chunks_from_artifacts(
            &art_upb,
            "body { margin: 0; }",
            "12345678",
            r#"{"user": "Alex"}"#,
            None,
            false,
            None,
            None,
            None,
            None,
            None,
            true,
            None,
        );
        let t_u1 = std::time::Instant::now();
        upb_transcode_times.push(t_u_trans.duration_since(t_u0).as_nanos());
        upb_chunk1_times.push(t_u1.duration_since(t_u0).as_nanos());
        assert!(!chunk1_upb.is_empty());
        assert!(!chunk1.is_empty());
    }

    let mean = |v: &[u128]| v.iter().sum::<u128>() as f64 / (v.len() as f64 * 1000.0);
    let p50 = |v: &mut [u128]| {
        v.sort_unstable();
        v[v.len() * 50 / 100] as f64 / 1000.0
    };

    let mut t_warm = warm_chunk1_times.clone();
    let mut t_upb_trans = upb_transcode_times.clone();
    let mut t_upb = upb_chunk1_times.clone();

    eprintln!("============================================================");
    eprintln!("  CHUNK 1 HTML GENERATION (IN-MEMORY ASSETS, 0 DISK I/O)    ");
    eprintln!("  [1] Zero-Copy UPB Transcoder (.pb -> Artifacts):  Mean: {:>8.2} µs | P50: {:>8.2} µs ({:.4} ms)", mean(&upb_transcode_times), p50(&mut t_upb_trans), p50(&mut t_upb_trans) / 1000.0);
    eprintln!("  [2] Warm Chunk 1 Assembly (Artifacts -> Chunk 1): Mean: {:>8.2} µs | P50: {:>8.2} µs ({:.4} ms)", mean(&warm_chunk1_times), p50(&mut t_warm), p50(&mut t_warm) / 1000.0);
    eprintln!("  [3] Combined UPB Direct (.pb -> Chunk 1 HTML):    Mean: {:>8.2} µs | P50: {:>8.2} µs ({:.4} ms)", mean(&upb_chunk1_times), p50(&mut t_upb), p50(&mut t_upb) / 1000.0);
    eprintln!("============================================================");
}
