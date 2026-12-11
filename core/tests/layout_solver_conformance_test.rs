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

//! End-to-end parity of the core layout path: stylesheet cascade
//! (style linker → `CoreStyleTable`) → `UpbNodeTree` → adapter (`computed.rs`) →
//! solver, against the headless-Chromium bounds in
//! `conformance/testdata/flex_layout_corpus.json`.
//!
//! - Tier A (synthetic fixed-size cases): every node within 0.01 dp.
//! - Tier B (the golden routes): every frame finite and non-negative. Their leaves are text and
//!   media, which need the platform measure bridge (Phase 3), so this host answers leaves with
//!   their style alone and the bounds are not compared.
//!
//! Unlike `core/layout_solver/tests/corpus_test.rs`, which converts the
//! protos by hand, everything here goes through production code: the
//! framework stylesheet (`aether-base.css`) is lowered the way the compiler
//! lowers it for mobile and cascaded onto the nodes, so classes such as
//! `.ae-center` reach the solver as typed fields.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use aether_client_core_shared::computed::{
    container_solve, screen_solve, AdapterEnv, ContainerSolve, DimensionTokens, NoTokens,
};
use aether_client_core_shared::flat_scene;
use aether_client_core_shared::layout_ffi::{
    layout_children, layout_solve, HostFailure, LayoutEnv, MeasureBridge, CHILD_ENTRY_LEN,
    SCREEN_WRAPPER_HANDLE,
};
use aether_client_core_shared::token_resolver::{CoreStyleTable, CoreTokenResolver};
use aether_client_core_shared::upb_node_tree::{
    strip_dev_marker, NodeHandle, UpbNodeTree, INVALID_NODE_HANDLE,
};
use aether_layout_solver::host::{FFI_MODE_LAYOUT, RUN_COMPUTE_SIZE, RUN_PERFORM_LAYOUT};
use aether_layout_solver::record::{
    read_output, required_len, OutputHeader, ERR_INVALID_INPUT, FLAG_EXCLUDED,
};
use aether_layout_solver::style::{Display, LengthPercentage, TextDirection};
use aether_layout_solver::{
    solve_container, ChildFrame, ComputedLayout, LayoutHost, LayoutInput, LayoutOutput, Point,
    RunMode, Size, WireInput,
};
use layout_rust_proto::{Layer, LayoutResponse, NodeType, StyleSheet, UINodeMut, UIScreen};
use protobuf::{AsMut as _, AsView as _, Parse};

const CORPUS_JSON: &str = include_str!("../../conformance/testdata/flex_layout_corpus.json");

/// Chromium bounds are rounded to 2 decimals.
const TOLERANCE: f32 = 0.01 + 1e-3;
const VIEWPORT: Size<f32> = Size::new(360.0, 640.0);
// The FALLBACK under route 12's SUSPENSE is hidden (README.md §7 rule 4d), and
// the SUSPENSE itself is `display: contents` (no box), as on the settled Web
// page.
// The corpus containers left unplaced are ones no client lays out: inside a
// closed drawer or dialog, a pending suspense fallback, a collapsed
// `<details>`, a table `<col>`, or an inactive nested route.
const TIER_B_MIN_NODES: usize = 774;
const TIER_B_MIN_CONTAINERS: usize = 396;

fn base64_decode(s: &str) -> Vec<u8> {
    let val = |c: u8| -> u32 {
        match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a' + 26) as u32,
            b'0'..=b'9' => (c - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => panic!("bad base64 byte {c}"),
        }
    };
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().filter(|&&b| b == b'=').count();
        let mut acc = 0u32;
        for &b in chunk {
            acc = (acc << 6) | if b == b'=' { 0 } else { val(b) };
        }
        let three = [(acc >> 16) as u8, (acc >> 8) as u8, acc as u8];
        out.extend_from_slice(&three[..3 - pad]);
    }
    out
}

fn find_runfile(suffix: &str) -> PathBuf {
    let mut candidates = vec![PathBuf::from(suffix)];
    if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
        let base = Path::new(&srcdir);
        if let Ok(ws) = std::env::var("TEST_WORKSPACE") {
            candidates.push(base.join(&ws).join(suffix));
        }
        candidates.push(base.join(suffix));
        if let Ok(entries) = std::fs::read_dir(base) {
            for entry in entries.flatten() {
                candidates.push(entry.path().join(suffix));
            }
        }
    }
    candidates
        .iter()
        .find(|c| c.is_file())
        .cloned()
        .or_else(|| runfile_by_suffix(suffix).filter(|p| p.is_file()))
        .unwrap_or_else(|| panic!("no runfile `{suffix}`; tried {candidates:?} and the manifest"))
}

/// The runfile for the project-relative `suffix`, wherever the project sits in the workspace:
/// under the project's runfiles directory, else the runfiles manifest entry whose path is `suffix`
/// or ends in `/{suffix}` (in the runfiles tree when that exists, else the entry's target). A
/// directory `suffix` resolves through any manifest entry under it.
fn runfile_by_suffix(suffix: &str) -> Option<PathBuf> {
    let srcdir = std::env::var_os("TEST_SRCDIR").map(PathBuf::from);
    // `file!()` is this source's path from the workspace root; less its project-relative path, it
    // locates the project in the runfiles tree.
    let project =
        file!().strip_suffix("core/tests/layout_solver_conformance_test.rs").unwrap_or_default();
    if let (Some(dir), Ok(ws)) = (&srcdir, std::env::var("TEST_WORKSPACE")) {
        let path = dir.join(ws).join(project).join(suffix);
        if path.exists() {
            return Some(path);
        }
    }
    let manifest = [
        std::env::var_os("RUNFILES_DIR").map(|d| PathBuf::from(d).join("MANIFEST")),
        srcdir.as_ref().map(|d| d.join("MANIFEST")),
        std::env::current_exe()
            .ok()
            .map(|exe| PathBuf::from(format!("{}.runfiles/MANIFEST", exe.display()))),
    ]
    .into_iter()
    .flatten()
    .find_map(|p| std::fs::read_to_string(p).ok())?;
    let resolve = |key: &str| srcdir.as_ref().map(|d| d.join(key));
    let (file_suffix, dir_infix) = (format!("/{suffix}"), format!("/{suffix}/"));
    manifest.lines().find_map(|line| {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == suffix || key.ends_with(&file_suffix) {
            let target = (!value.is_empty()).then(|| PathBuf::from(value));
            return resolve(key).filter(|p| p.exists()).or(target);
        }
        let (dir_key, rest) = key.split_at(format!("/{key}").find(&dir_infix)? + suffix.len());
        resolve(dir_key)
            .filter(|d| d.is_dir())
            .or_else(|| value.strip_suffix(rest).filter(|v| !v.is_empty()).map(PathBuf::from))
    })
}

// ---------------------------------------------------------------------------
// Cascade
// ---------------------------------------------------------------------------

/// The rule index holding the framework layer exactly as the compiler ships it
/// (`build_global_style_bundle`'s `Components` layer).
fn framework_resolver() -> aether_styles::RuleIndex {
    let (layer, _, _) = aether_web_ssr::css::parse_css_to_layer(
        Layer::Components,
        "components",
        aether_web_ssr::get_aether_base_css(),
    );
    let mut sheet = StyleSheet::new();
    sheet.layers_mut().push(layer);
    let mut index = aether_styles::RuleIndex::new();
    index.add_sheet(sheet.as_view(), "framework");
    index
}

/// Selects every node's set, as the core does at mount, and copies its base style into the
/// node: the table here is local, while the core's shared-style path reads
/// `GLOBAL_STYLE_TABLE`, which parallel tests cannot share. A node's own `layout_style` is
/// what the core resolves first, so layout sees the same style either way.
fn apply_styles(node: &mut UINodeMut<'_>, table: &CoreStyleTable) {
    if table.apply_style_to_node(node.as_mut()) {
        if let Some(base) = table.materialize(node.style(), 0) {
            node.set_layout_style((*base).clone());
        }
    }
    for i in 0..node.children().len() {
        if let Some(mut child) = node.children_mut().get_mut(i) {
            apply_styles(&mut child, table);
        }
    }
}

/// Links `screen` against `index` (as the bundler does) and writes every node's
/// precompiled style (as the core does at mount).
fn cascaded_tree(mut screen: UIScreen, index: &aether_styles::RuleIndex) -> UpbNodeTree {
    let mut builder = aether_styles::TableBuilder::new();
    aether_styles::link_tree(
        screen.root_mut(),
        index,
        &aether_styles::LinkOptions::CSS,
        &mut builder,
    );
    let mut table = CoreStyleTable::new();
    table.load_table(builder.finish());
    apply_styles(&mut screen.root_mut(), &table);
    UpbNodeTree::from_screen(screen)
}

// ---------------------------------------------------------------------------
// A recursive host over the adapter
// ---------------------------------------------------------------------------

struct Layout<'a> {
    tree: &'a UpbNodeTree,
    env: AdapterEnv<'a>,
}

struct Host<'a, 'b> {
    layout: &'b Layout<'a>,
    solve: &'b ContainerSolve,
}

impl LayoutHost for Host<'_, '_> {
    fn measure(&mut self, child: usize, input: &LayoutInput) -> Size<f32> {
        let c = &self.solve.children[child];
        match self.layout.solve(c.handle, &c.style, input) {
            Some((out, _)) => out.size,
            None => leaf_size(&c.style, input),
        }
    }

    fn baseline(&mut self, child: usize, size: Size<f32>) -> Option<f32> {
        let c = &self.solve.children[child];
        let input = LayoutInput { parent_size: Size::NONE, ..exact(size) };
        self.layout.solve(c.handle, &c.style, &input).and_then(|(out, _)| out.first_baseline)
    }
}

/// Tier A has no leaves; Tier B's leaves get their known size or 0 (no
/// platform text measurement here).
fn leaf_size(_style: &ComputedLayout, input: &LayoutInput) -> Size<f32> {
    Size::new(
        input.known_dimensions.width.unwrap_or(0.0),
        input.known_dimensions.height.unwrap_or(0.0),
    )
}

fn exact(size: Size<f32>) -> LayoutInput {
    LayoutInput::from_ffi(
        size.width,
        size.width,
        size.height,
        size.height,
        FFI_MODE_LAYOUT,
        f32::NAN,
        f32::NAN,
    )
    .unwrap()
}

impl Layout<'_> {
    /// Solves `handle` as a container (`None` for leaves). `style` is the
    /// node's style as its parent's solve saw it.
    fn solve(
        &self,
        handle: NodeHandle,
        style: &ComputedLayout,
        input: &LayoutInput,
    ) -> Option<(LayoutOutput, ContainerSolve)> {
        if !matches!(style.display, Display::Flex | Display::Overlay) {
            return None;
        }
        let solve = container_solve(self.tree, handle, &self.env)?;
        let out = self.run(&solve, input);
        Some((out, solve))
    }

    fn run(&self, solve: &ContainerSolve, input: &LayoutInput) -> LayoutOutput {
        let mut frames = vec![ChildFrame::default(); solve.children.len()];
        self.run_with_frames(solve, input, &mut frames)
    }

    fn run_with_frames(
        &self,
        solve: &ContainerSolve,
        input: &LayoutInput,
        frames: &mut [ChildFrame],
    ) -> LayoutOutput {
        let kids = solve.styles();
        let frames = if input.run_mode == RunMode::PerformLayout { frames } else { &mut [][..] };
        solve_container(&solve.style, &kids, input, &mut Host { layout: self, solve }, frames)
            .unwrap_or_else(|e| panic!("solve_container failed: {e:?}"))
    }

    /// Lays out `solve` at `origin` and records every descendant's
    /// viewport-absolute frame by node id.
    fn place(
        &self,
        solve: &ContainerSolve,
        origin: Point<f32>,
        input: &LayoutInput,
        bounds: &mut BTreeMap<String, [f32; 4]>,
    ) {
        let mut frames = vec![ChildFrame::default(); solve.children.len()];
        let out = self.run_with_frames(solve, input, &mut frames);
        let inner = content_box(&solve.style, out.size, input.parent_size.width);
        for (c, f) in solve.children.iter().zip(frames) {
            if f.flags & FLAG_EXCLUDED != 0 {
                continue;
            }
            let at = Point { x: origin.x + f.x, y: origin.y + f.y };
            if let Some(n) = self.tree.node(c.handle) {
                let id = n.id().to_str().unwrap_or("").to_string();
                if !id.is_empty() {
                    bounds.insert(id, [at.x, at.y, f.width, f.height]);
                }
            }
            if matches!(c.style.display, Display::Flex | Display::Overlay) {
                if let Some(child_solve) = container_solve(self.tree, c.handle, &self.env) {
                    let child_input = LayoutInput {
                        parent_size: Size::new(Some(inner.width), Some(inner.height)),
                        ..exact(Size::new(f.width, f.height))
                    };
                    self.place(&child_solve, at, &child_input, bounds);
                }
            }
        }
    }

    fn layout_screen(&self) -> BTreeMap<String, [f32; 4]> {
        let solve = screen_solve(self.tree, &self.env).expect("screen has a root");
        let input = LayoutInput {
            parent_size: Size::new(Some(VIEWPORT.width), Some(VIEWPORT.height)),
            ..exact(VIEWPORT)
        };
        let mut bounds = BTreeMap::new();
        self.place(&solve, Point::default(), &input, &mut bounds);
        bounds
    }
}

/// Content-box size of `style` at border-box `size`: the percentage basis for
/// its children.
fn content_box(style: &ComputedLayout, size: Size<f32>, cb_width: Option<f32>) -> Size<f32> {
    let lp = |v: LengthPercentage| match v {
        LengthPercentage::Length(v) => v,
        LengthPercentage::Percent(p) => cb_width.map_or(0.0, |w| w * p),
    };
    let (p, b) = (style.padding, style.border);
    Size::new(
        (size.width - lp(p.left) - lp(p.right) - b.left - b.right).max(0.0),
        (size.height - lp(p.top) - lp(p.bottom) - b.top - b.bottom).max(0.0),
    )
}

fn corpus() -> serde_json::Value {
    serde_json::from_str(CORPUS_JSON).unwrap()
}

#[test]
fn tier_a_matches_chromium_through_the_core_adapter() {
    let corpus = corpus();
    let cases = corpus["cases"].as_array().unwrap();
    assert!(!cases.is_empty());
    let resolver = framework_resolver();
    let mut failures = Vec::new();
    let (mut passed, mut compared) = (0, 0);
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let bytes = base64_decode(case["screen_pb_base64"].as_str().unwrap());
        let screen = UIScreen::parse(&bytes).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        let tree = cascaded_tree(screen, &resolver);
        let env = AdapterEnv {
            viewport: VIEWPORT,
            tokens: &NoTokens,
            active_route: None,
            root_direction: TextDirection::Ltr,
            errored_boundaries: &[],
            pending_suspense: &[],
            memo: None,
            headless_disclosure: false,
            apple_metrics: false,
        };
        let layout = Layout { tree: &tree, env };
        let bounds = layout.layout_screen();

        let mut case_failures = Vec::new();
        for node_id in case["node_order"].as_array().unwrap() {
            let node_id = node_id.as_str().unwrap();
            let web = &case["web_bounds"][node_id];
            let expected = ["x", "y", "width", "height"].map(|k| web[k].as_f64().unwrap() as f32);
            let Some(actual) = bounds.get(node_id) else {
                case_failures.push(format!("  {node_id}: not laid out"));
                continue;
            };
            compared += 1;
            if expected.iter().zip(actual).any(|(e, a)| (e - a).abs() > TOLERANCE) {
                case_failures
                    .push(format!("  {node_id}: core {actual:?} vs chromium {expected:?}"));
            }
        }
        if case_failures.is_empty() {
            passed += 1;
        } else {
            failures.push(format!("{id}:\n{}", case_failures.join("\n")));
        }
    }
    eprintln!(
        "TIER A CORE ADAPTER SUMMARY: {passed}/{} cases ({compared} nodes) match Chromium",
        cases.len()
    );
    assert!(compared > 4 * cases.len(), "only {compared} nodes compared");
    assert!(failures.is_empty(), "{} case(s) differ:\n{}", failures.len(), failures.join("\n"));
}

// ---------------------------------------------------------------------------
// The same layout through the FFI driver (`layout_ffi`), as a platform host
// drives it: list children, answer measures by re-entering the solve, place
// each container child at its frame with the header's content box.
// ---------------------------------------------------------------------------

struct FfiHost<'a> {
    tree: &'a UpbNodeTree,
    env: &'a LayoutEnv,
    kids: Vec<NodeHandle>,
}

impl<'a> FfiHost<'a> {
    /// `None` for a leaf.
    fn of(tree: &'a UpbNodeTree, env: &'a LayoutEnv, handle: NodeHandle) -> Option<Self> {
        let n = layout_children(tree, env, &NoTokens, handle, &mut []);
        if n == ERR_INVALID_INPUT {
            return None;
        }
        assert!(n >= 0, "layout_children({handle}) = {n}");
        let mut out = vec![0; CHILD_ENTRY_LEN * n as usize];
        layout_children(tree, env, &NoTokens, handle, &mut out);
        Some(Self { tree, env, kids: out.chunks_exact(CHILD_ENTRY_LEN).map(|e| e[0]).collect() })
    }

    /// Solves this host's container; the header and frames.
    fn solve(&mut self, handle: NodeHandle, input: &WireInput) -> (OutputHeader, Vec<ChildFrame>) {
        let records = if input.run_mode == RUN_PERFORM_LAYOUT { self.kids.len() } else { 0 };
        let mut out = vec![0.0; required_len(records)];
        let (tree, env) = (self.tree, self.env);
        let n = layout_solve(tree, env, &NoTokens, handle, input, self, &mut out);
        assert_eq!(n, records as i32, "layout_solve({handle})");
        read_output(&out, records).unwrap()
    }

    fn place(
        &mut self,
        handle: NodeHandle,
        origin: Point<f32>,
        input: &WireInput,
        bounds: &mut BTreeMap<String, [f32; 4]>,
    ) {
        let (header, frames) = self.solve(handle, input);
        for (&kid, f) in self.kids.iter().zip(frames) {
            if f.flags & FLAG_EXCLUDED != 0 {
                continue;
            }
            let at = Point { x: origin.x + f.x, y: origin.y + f.y };
            let id = self.tree.node(kid).map(|n| n.id().to_str().unwrap_or("").to_string());
            if let Some(id) = id.filter(|id| !id.is_empty()) {
                bounds.insert(id, [at.x, at.y, f.width, f.height]);
            }
            if let Some(mut child) = FfiHost::of(self.tree, self.env, kid) {
                let content = header.content_size;
                let input = LayoutInput {
                    parent_size: Size::new(Some(content.width), Some(content.height)),
                    ..exact(Size::new(f.width, f.height))
                };
                child.place(kid, at, &input.to_wire(), bounds);
            }
        }
    }
}

impl MeasureBridge for FfiHost<'_> {
    fn measure(&mut self, child: usize, input: &WireInput) -> Result<Size<f32>, HostFailure> {
        assert_eq!(input.run_mode, RUN_COMPUTE_SIZE);
        let handle = self.kids[child];
        Ok(match FfiHost::of(self.tree, self.env, handle) {
            Some(mut nested) => nested.solve(handle, input).0.size,
            None => {
                let known = |v: f32| if v.is_nan() { 0.0 } else { v };
                Size::new(known(input.known_w), known(input.known_h))
            }
        })
    }

    fn baseline(&mut self, child: usize, size: Size<f32>) -> Result<Option<f32>, HostFailure> {
        let handle = self.kids[child];
        Ok(FfiHost::of(self.tree, self.env, handle).and_then(|mut nested| {
            let input = LayoutInput { parent_size: Size::NONE, ..exact(size) };
            nested.solve(handle, &input.to_wire()).0.first_baseline
        }))
    }
}

#[test]
fn tier_a_matches_chromium_through_the_ffi_driver() {
    let corpus = corpus();
    let cases = corpus["cases"].as_array().unwrap();
    let resolver = framework_resolver();
    let env = LayoutEnv { viewport: VIEWPORT, ..LayoutEnv::default() };
    let mut failures = Vec::new();
    let (mut passed, mut compared) = (0, 0);
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let bytes = base64_decode(case["screen_pb_base64"].as_str().unwrap());
        let screen = UIScreen::parse(&bytes).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        let tree = cascaded_tree(screen, &resolver);
        let input = LayoutInput {
            parent_size: Size::new(Some(VIEWPORT.width), Some(VIEWPORT.height)),
            ..exact(VIEWPORT)
        };
        let mut bounds = BTreeMap::new();
        FfiHost::of(&tree, &env, SCREEN_WRAPPER_HANDLE).expect("screen wrapper").place(
            SCREEN_WRAPPER_HANDLE,
            Point::default(),
            &input.to_wire(),
            &mut bounds,
        );

        let mut case_failures = Vec::new();
        for node_id in case["node_order"].as_array().unwrap() {
            let node_id = node_id.as_str().unwrap();
            let web = &case["web_bounds"][node_id];
            let expected = ["x", "y", "width", "height"].map(|k| web[k].as_f64().unwrap() as f32);
            let Some(actual) = bounds.get(node_id) else {
                case_failures.push(format!("  {node_id}: not laid out"));
                continue;
            };
            compared += 1;
            if expected.iter().zip(actual).any(|(e, a)| (e - a).abs() > TOLERANCE) {
                case_failures.push(format!("  {node_id}: ffi {actual:?} vs chromium {expected:?}"));
            }
        }
        if case_failures.is_empty() {
            passed += 1;
        } else {
            failures.push(format!("{id}:\n{}", case_failures.join("\n")));
        }
    }
    eprintln!(
        "TIER A FFI DRIVER SUMMARY: {passed}/{} cases ({compared} nodes) match Chromium",
        cases.len()
    );
    assert!(compared > 4 * cases.len(), "only {compared} nodes compared");
    assert!(failures.is_empty(), "{} case(s) differ:\n{}", failures.len(), failures.join("\n"));
}

// ---------------------------------------------------------------------------
// The same layout through the flat-canvas path (`flat_scene::flat_layout`):
// every measure answered in Rust by `FlatLayoutHost`, no platform callback.
// ---------------------------------------------------------------------------

#[test]
fn tier_a_matches_chromium_through_the_flat_layout_host() {
    let corpus = corpus();
    let cases = corpus["cases"].as_array().unwrap();
    let resolver = framework_resolver();
    let env = LayoutEnv { viewport: VIEWPORT, ..LayoutEnv::default() };
    let mut failures = Vec::new();
    let (mut passed, mut compared, mut max_dev) = (0, 0, 0.0f32);
    let mut hosted = 0;
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let bytes = base64_decode(case["screen_pb_base64"].as_str().unwrap());
        let screen = UIScreen::parse(&bytes).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        let tree = cascaded_tree(screen, &resolver);
        let input = LayoutInput {
            parent_size: Size::new(Some(VIEWPORT.width), Some(VIEWPORT.height)),
            ..exact(VIEWPORT)
        };
        let layout = match flat_scene::flat_layout(
            &tree,
            &env,
            &NoTokens,
            0,
            None,
            SCREEN_WRAPPER_HANDLE,
            &input,
        ) {
            Ok(layout) => layout,
            Err(reasons) => {
                failures.push(format!("{id}: flat layout fell back ({reasons:#x})"));
                continue;
            }
        };
        let mut bounds = BTreeMap::new();
        let mut laid_out = std::collections::HashSet::new();
        for n in &layout.nodes {
            laid_out.insert(n.handle);
            let id = tree.node(n.handle).map(|n| n.id().to_str().unwrap_or("").to_string());
            if let Some(id) = id.filter(|id| !id.is_empty()) {
                bounds.insert(id, [n.x, n.y, n.width, n.height]);
            }
        }
        // A sized vertical SCROLL_VIEW is an opaque hybrid leaf: the flat path lays out its
        // box and the screen host mounts a native list for its items, so its descendants are
        // not part of the flat layout (the core adapter and FFI tiers above compare them).
        let inside_opaque_leaf = |node_id: &str| {
            let mut h = tree.parent(tree.find_by_id(node_id));
            while h != INVALID_NODE_HANDLE {
                if laid_out.contains(&h)
                    && tree.node(h).is_some_and(|n| n.r#type() == NodeType::ScrollView)
                {
                    return true;
                }
                h = tree.parent(h);
            }
            false
        };

        let mut case_failures = Vec::new();
        for node_id in case["node_order"].as_array().unwrap() {
            let node_id = node_id.as_str().unwrap();
            let web = &case["web_bounds"][node_id];
            let expected = ["x", "y", "width", "height"].map(|k| web[k].as_f64().unwrap() as f32);
            let Some(actual) = bounds.get(node_id) else {
                if inside_opaque_leaf(node_id) {
                    hosted += 1;
                } else {
                    case_failures.push(format!("  {node_id}: not laid out"));
                }
                continue;
            };
            compared += 1;
            for (e, a) in expected.iter().zip(actual) {
                max_dev = max_dev.max((e - a).abs());
            }
            if expected.iter().zip(actual).any(|(e, a)| (e - a).abs() > TOLERANCE) {
                case_failures
                    .push(format!("  {node_id}: flat {actual:?} vs chromium {expected:?}"));
            }
        }
        if case_failures.is_empty() {
            passed += 1;
        } else {
            failures.push(format!("{id}:\n{}", case_failures.join("\n")));
        }
    }
    eprintln!(
        "TIER A FLAT LAYOUT SUMMARY: {passed}/{} cases ({compared} nodes) match Chromium, \
         max deviation {max_dev} dp; {hosted} nodes inside opaque scroll leaves left to the host",
        cases.len()
    );
    assert!(compared > 4 * cases.len(), "only {compared} nodes compared");
    assert!(failures.is_empty(), "{} case(s) differ:\n{}", failures.len(), failures.join("\n"));
}

/// The route's own stylesheet and tokens, when the payload is a
/// `LayoutResponse` envelope.
fn route_resources(bytes: &[u8]) -> (aether_styles::RuleIndex, CoreTokenResolver) {
    let mut index = framework_resolver();
    let mut tokens = CoreTokenResolver::new();
    if let Ok(response) = LayoutResponse::parse(strip_dev_marker(bytes)) {
        if response.has_style_table() {
            if let Ok(sheet) = StyleSheet::parse(response.style_table()) {
                index.add_sheet(sheet.as_view(), "route");
            }
        }
        if response.has_tokens() {
            let _ = tokens.load_bytes(response.tokens());
        }
    }
    (index, tokens)
}

#[test]
fn tier_b_golden_routes_lay_out_without_non_finite_frames() {
    let corpus = corpus();
    let routes = corpus["golden_routes"].as_array().unwrap();
    assert_eq!(routes.len(), 18);
    let mut problems = Vec::new();
    let (mut total, mut containers, mut containers_placed) = (0, 0, 0);
    for route in routes {
        let name = route["route_name"].as_str().unwrap();
        let bytes = std::fs::read(find_runfile(route["suffix"].as_str().unwrap())).unwrap();
        // The authored screen, inline styles and all: this test runs the cascade itself.
        let screen =
            UpbNodeTree::parse_screen_envelope(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (resolver, tokens) = route_resources(&bytes);
        let tree = cascaded_tree(screen, &resolver);
        let tokens: &dyn DimensionTokens = &tokens;
        let env = AdapterEnv {
            viewport: VIEWPORT,
            tokens,
            active_route: None,
            root_direction: TextDirection::Ltr,
            errored_boundaries: &[],
            pending_suspense: &[],
            memo: None,
            headless_disclosure: false,
            apple_metrics: false,
        };
        let layout = Layout { tree: &tree, env };
        let bounds = layout.layout_screen();
        assert!(!bounds.is_empty(), "{name}: nothing laid out");
        total += bounds.len();
        for id in route["container_ids"].as_array().unwrap() {
            containers += 1;
            containers_placed += usize::from(bounds.contains_key(id.as_str().unwrap()));
        }
        for (id, b) in &bounds {
            if b.iter().any(|v| !v.is_finite()) || b[2] < 0.0 || b[3] < 0.0 {
                problems.push(format!("{name}/{id}: {b:?}"));
            }
        }
    }
    eprintln!(
        "TIER B CORE ADAPTER SUMMARY: {} routes, {total} nodes laid out, \
         {containers_placed}/{containers} corpus containers placed",
        routes.len()
    );
    // Floors, so a node-type mapping that stops the walk early (a root laid
    // out as a leaf placed 20 nodes) fails here. Raise them as coverage grows.
    assert!(total >= TIER_B_MIN_NODES, "only {total} nodes laid out");
    assert!(
        containers_placed >= TIER_B_MIN_CONTAINERS,
        "only {containers_placed}/{containers} corpus containers placed"
    );
    assert!(problems.is_empty(), "non-finite or negative frames:\n{}", problems.join("\n"));
}
