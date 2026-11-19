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

use super::*;
use crate::computed::NoTokens;
use aether_layout_solver::host::{RUN_COMPUTE_SIZE, RUN_PERFORM_LAYOUT};
use aether_layout_solver::record::{read_output, ERR_INVALID_INPUT, HEADER_LEN};
use layout_rust_proto::{NodeType, PositionType, UINode, UIScreen};

const VIEWPORT: Size<f32> = Size::new(360.0, 640.0);

fn env() -> LayoutEnv {
    LayoutEnv { viewport: VIEWPORT, ..LayoutEnv::default() }
}

fn node(id: &str, t: NodeType) -> UINode {
    let mut n = UINode::new();
    n.set_id(id);
    n.set_type(t);
    n
}

fn sized(id: &str, w: f32, h: f32) -> UINode {
    let mut n = node(id, NodeType::Box);
    n.layout_style_mut().width_mut().set_dp(w);
    n.layout_style_mut().height_mut().set_dp(h);
    n
}

fn tree_of(root: UINode) -> UpbNodeTree {
    let mut screen = UIScreen::new();
    screen.set_root(root);
    UpbNodeTree::from_screen(screen)
}

/// root(Stack, padding 10, width 200) > [a(40x20), row(Stack row) >
/// [b(30x30), text(Text)], fab(fixed 50x50)]
fn sample_tree() -> UpbNodeTree {
    let mut root = node("root", NodeType::Stack);
    root.layout_style_mut().padding_mut().left_mut().set_dp(10.0);
    root.layout_style_mut().padding_mut().right_mut().set_dp(10.0);
    root.layout_style_mut().padding_mut().top_mut().set_dp(10.0);
    root.layout_style_mut().padding_mut().bottom_mut().set_dp(10.0);
    root.layout_style_mut().width_mut().set_dp(200.0);
    root.children_mut().push(sized("a", 40.0, 20.0));
    let mut row = node("row", NodeType::Stack);
    row.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    row.children_mut().push(sized("b", 30.0, 30.0));
    row.children_mut().push(node("text", NodeType::Text));
    root.children_mut().push(row);
    let mut fab = sized("fab", 50.0, 50.0);
    fab.layout_style_mut().set_position(PositionType::Fixed);
    root.children_mut().push(fab);
    tree_of(root)
}

fn id(tree: &UpbNodeTree, h: NodeHandle) -> String {
    tree.node(h).unwrap().id().to_str().unwrap().to_string()
}

fn children(tree: &UpbNodeTree, handle: NodeHandle) -> Vec<(NodeHandle, u32)> {
    let n = layout_children(tree, &env(), &NoTokens, handle, &mut []);
    assert!(n >= 0, "layout_children({handle}) = {n}");
    let mut out = vec![0; CHILD_ENTRY_LEN * n as usize];
    assert_eq!(layout_children(tree, &env(), &NoTokens, handle, &mut out), n);
    out.chunks_exact(2).map(|e| (e[0], e[1] as u32)).collect()
}

fn exact(w: f32, h: f32) -> WireInput {
    LayoutInput::from_ffi(w, w, h, h, 0, w, h).unwrap().to_wire()
}

/// A host that does what Compose and SwiftUI will: lists children,
/// answers measure callbacks by re-entering `layout_solve` for container
/// children, and measures `TEXT` leaves as 24x12.
struct Host<'a> {
    tree: &'a UpbNodeTree,
    kids: Vec<(NodeHandle, u32)>,
    calls: usize,
}

impl<'a> Host<'a> {
    fn new(tree: &'a UpbNodeTree, handle: NodeHandle) -> Self {
        // A leaf has no child list; its (unused) nested host starts empty.
        let leaf = layout_children(tree, &env(), &NoTokens, handle, &mut []) == ERR_INVALID_INPUT;
        Self { tree, kids: if leaf { Vec::new() } else { children(tree, handle) }, calls: 0 }
    }
}

impl MeasureBridge for Host<'_> {
    fn measure(&mut self, child: usize, input: &WireInput) -> Result<Size<f32>, HostFailure> {
        self.calls += 1;
        assert_eq!(input.run_mode, RUN_COMPUTE_SIZE);
        let handle = self.kids[child].0;
        let mut nested = Host::new(self.tree, handle);
        let mut out = [0.0; HEADER_LEN];
        match layout_solve(self.tree, &env(), &NoTokens, handle, input, &mut nested, &mut out) {
            0 => Ok(Size::new(out[0], out[1])),
            ERR_INVALID_INPUT => Ok(Size::new(24.0, 12.0)),
            code => panic!("nested solve failed: {code}"),
        }
    }

    fn baseline(&mut self, _: usize, _: Size<f32>) -> Result<Option<f32>, HostFailure> {
        Ok(None)
    }
}

fn solve(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    input: WireInput,
) -> (OutputHeader, Vec<ChildFrame>) {
    let mut host = Host::new(tree, handle);
    let records = host.kids.len();
    let mut out = vec![0.0; record::required_len(records)];
    let n = layout_solve(tree, &env(), &NoTokens, handle, &input, &mut host, &mut out);
    assert_eq!(n, records as i32);
    read_output(&out, records).unwrap()
}

#[test]
fn children_are_listed_in_record_order_with_their_flags() {
    let tree = sample_tree();
    let root = tree.root();
    let screen: Vec<(String, u32)> =
        children(&tree, SCREEN_WRAPPER_HANDLE).iter().map(|&(h, f)| (id(&tree, h), f)).collect();
    let hoisted = FLAG_OUT_OF_FLOW | CHILD_FLAG_HOISTED;
    assert_eq!(screen, [("root".to_string(), 0), ("fab".to_string(), hoisted)]);
    // In its tree parent the hoisted child is excluded.
    let kids: Vec<(String, u32)> =
        children(&tree, root).iter().map(|&(h, f)| (id(&tree, h), f)).collect();
    assert_eq!(
        kids,
        [("a".to_string(), 0), ("row".to_string(), 0), ("fab".to_string(), FLAG_EXCLUDED)]
    );
    // A short buffer reports the count and is left untouched.
    let mut short = [7_i64; 3];
    assert_eq!(layout_children(&tree, &env(), &NoTokens, root, &mut short), 3);
    assert_eq!(short, [7; 3]);
}

#[test]
fn non_containers_and_stale_handles_are_rejected() {
    let tree = sample_tree();
    let text = tree.child(tree.child(tree.root(), 1), 1);
    assert_eq!(layout_children(&tree, &env(), &NoTokens, text, &mut []), ERR_INVALID_INPUT);
    let stale = tree.root() + (1_i64 << 32);
    assert_eq!(layout_children(&tree, &env(), &NoTokens, stale, &mut []), ERR_STALE_HANDLE);
    let mut host = Host { tree: &tree, kids: Vec::new(), calls: 0 };
    let mut out = [0.0; HEADER_LEN];
    assert_eq!(
        layout_solve(&tree, &env(), &NoTokens, stale, &exact(10.0, 10.0), &mut host, &mut out),
        ERR_STALE_HANDLE
    );
    let bad = WireInput { avail_w_kind: 9, ..exact(10.0, 10.0) };
    assert_eq!(
        layout_solve(&tree, &env(), &NoTokens, tree.root(), &bad, &mut host, &mut out),
        ERR_INVALID_INPUT
    );
}

#[test]
fn a_nested_host_lays_out_the_tree() {
    let tree = sample_tree();
    let (screen, frames) = solve(&tree, SCREEN_WRAPPER_HANDLE, exact(360.0, 640.0));
    assert_eq!(screen.size, VIEWPORT);
    assert_eq!(screen.content_size, VIEWPORT);
    assert_eq!(screen.revision, tree.revision());
    // root: 200 wide, 10 + a(20) + row(max(30, 12)) + 10 tall.
    assert_eq!(frames[0], ChildFrame { x: 0.0, y: 0.0, width: 200.0, height: 70.0, flags: 0 });
    // fab: fixed at the screen's start corner.
    assert_eq!(
        frames[1],
        ChildFrame { x: 0.0, y: 0.0, width: 50.0, height: 50.0, flags: FLAG_OUT_OF_FLOW }
    );

    // The root, laid out at its frame, with the screen's content box as
    // its percentage basis.
    let root_input = LayoutInput::from_ffi(200.0, 200.0, 70.0, 70.0, 0, 360.0, 640.0).unwrap();
    let (root, frames) = solve(&tree, tree.root(), root_input.to_wire());
    assert_eq!(root.content_size, Size::new(180.0, 50.0));
    assert_eq!(frames[0], ChildFrame { x: 10.0, y: 10.0, width: 40.0, height: 20.0, flags: 0 });
    assert_eq!(frames[1], ChildFrame { x: 10.0, y: 30.0, width: 180.0, height: 30.0, flags: 0 });
    assert_eq!(frames[2], ChildFrame::EXCLUDED);
}

#[test]
fn a_subtree_wrapper_hoists_the_subtree_fixed_nodes() {
    let tree = sample_tree();
    let wrapper = subtree_wrapper_handle(tree.root());
    assert!(wrapper < SCREEN_WRAPPER_HANDLE);
    let kids: Vec<(String, u32)> =
        children(&tree, wrapper).iter().map(|&(h, f)| (id(&tree, h), f)).collect();
    let hoisted = FLAG_OUT_OF_FLOW | CHILD_FLAG_HOISTED;
    assert_eq!(kids, [("root".to_string(), 0), ("fab".to_string(), hoisted)]);
    // Auto-sized: the root keeps its own width; the fab sits at the
    // wrapper's start corner.
    let input = LayoutInput::from_ffi(0.0, 300.0, 0.0, 400.0, 0, 300.0, 400.0).unwrap().to_wire();
    let (header, frames) = solve(&tree, wrapper, input);
    assert_eq!(frames[0], ChildFrame { x: 0.0, y: 0.0, width: 200.0, height: 70.0, flags: 0 });
    assert_eq!(header.size.height, 70.0);
    assert_eq!(
        frames[1],
        ChildFrame { x: 0.0, y: 0.0, width: 50.0, height: 50.0, flags: FLAG_OUT_OF_FLOW }
    );
    // A leaf subtree is its one record; a stale target is rejected.
    let text = tree.child(tree.child(tree.root(), 1), 1);
    assert_eq!(children(&tree, subtree_wrapper_handle(text)).len(), 1);
    let stale = subtree_wrapper_handle(tree.root() + (1_i64 << 32));
    assert_eq!(layout_children(&tree, &env(), &NoTokens, stale, &mut []), ERR_STALE_HANDLE);
}

#[test]
fn an_item_wrapper_lays_out_one_item_without_the_padding() {
    let tree = sample_tree();
    let row = tree.child(tree.root(), 1);
    let wrapper = item_wrapper_handle(row);
    assert!(wrapper < fixed_layer_handle((1 << 61) - 3));
    let kids: Vec<(String, u32)> =
        children(&tree, wrapper).iter().map(|&(h, f)| (id(&tree, h), f)).collect();
    assert_eq!(kids, [("row".to_string(), 0)]);
    // At the root's content width (180) with an open height: the row
    // stretches and sits at the wrapper's origin, the root's padding gone.
    let input = LayoutInput::from_ffi(180.0, 180.0, 0.0, f32::INFINITY, 0, 180.0, f32::NAN)
        .unwrap()
        .to_wire();
    let (header, frames) = solve(&tree, wrapper, input);
    assert_eq!(frames[0], ChildFrame { x: 0.0, y: 0.0, width: 180.0, height: 30.0, flags: 0 });
    assert_eq!(header.size, Size::new(180.0, 30.0));
    // The fixed child has no in-flow record.
    let fab = tree.child(tree.root(), 2);
    assert_eq!(
        layout_children(&tree, &env(), &NoTokens, item_wrapper_handle(fab), &mut []),
        ERR_INVALID_INPUT
    );
}

#[test]
fn compute_size_writes_the_header_only() {
    let tree = sample_tree();
    let input = WireInput { run_mode: RUN_COMPUTE_SIZE, ..exact(200.0, 70.0) };
    let mut host = Host::new(&tree, tree.root());
    let mut out = [f32::NAN; HEADER_LEN];
    assert_eq!(layout_solve(&tree, &env(), &NoTokens, tree.root(), &input, &mut host, &mut out), 0);
    assert_eq!(&out[..2], &[200.0, 70.0]);
    assert!(out[6].is_nan(), "no baseline in ComputeSize");

    // PerformLayout needs room for every record.
    let input = WireInput { run_mode: RUN_PERFORM_LAYOUT, ..input };
    assert_eq!(
        layout_solve(&tree, &env(), &NoTokens, tree.root(), &input, &mut host, &mut out),
        ERR_BUFFER_TOO_SMALL
    );
}

#[test]
fn a_failing_host_stops_after_the_first_callback() {
    struct Failing(usize);
    impl MeasureBridge for Failing {
        fn measure(&mut self, _: usize, _: &WireInput) -> Result<Size<f32>, HostFailure> {
            self.0 += 1;
            Err(HostFailure)
        }
        fn baseline(&mut self, _: usize, _: Size<f32>) -> Result<Option<f32>, HostFailure> {
            self.0 += 1;
            Err(HostFailure)
        }
    }
    let tree = sample_tree();
    let row = tree.child(tree.root(), 1);
    // An auto-sized row must measure its TEXT child.
    let input = LayoutInput::from_ffi(0.0, 300.0, 0.0, f32::INFINITY, 0, 300.0, f32::NAN).unwrap();
    let mut failing = Failing(0);
    let mut out = vec![0.0; record::required_len(2)];
    assert_eq!(
        layout_solve(&tree, &env(), &NoTokens, row, &input.to_wire(), &mut failing, &mut out),
        ERR_HOST_FAILURE
    );
    assert_eq!(failing.0, 1);
}

#[test]
fn insane_host_answers_are_clamped() {
    struct Insane;
    impl MeasureBridge for Insane {
        fn measure(&mut self, _: usize, _: &WireInput) -> Result<Size<f32>, HostFailure> {
            Ok(Size::new(f32::NAN, -5.0))
        }
        fn baseline(&mut self, _: usize, _: Size<f32>) -> Result<Option<f32>, HostFailure> {
            Ok(Some(f32::INFINITY))
        }
    }
    let tree = sample_tree();
    let row = tree.child(tree.root(), 1);
    let input = LayoutInput::from_ffi(0.0, 300.0, 0.0, f32::INFINITY, 0, 300.0, f32::NAN).unwrap();
    let mut out = vec![0.0; record::required_len(2)];
    assert_eq!(
        layout_solve(&tree, &env(), &NoTokens, row, &input.to_wire(), &mut Insane, &mut out),
        2
    );
    let (header, frames) = read_output(&out, 2).unwrap();
    // The TEXT child's NaN x -5 answer counts as 0 x 0; it then stretches
    // to the row's 30 dp cross size.
    assert_eq!(header.size.height, 30.0);
    assert_eq!((frames[1].width, frames[1].height), (0.0, 30.0));
}

#[test]
fn the_screen_wrapper_falls_back_to_its_constraints_without_a_viewport() {
    let tree = sample_tree();
    let unpublished = LayoutEnv::default();
    let mut host = Host::new(&tree, SCREEN_WRAPPER_HANDLE);
    let mut out = vec![0.0; record::required_len(host.kids.len())];
    let n = layout_solve(
        &tree,
        &unpublished,
        &NoTokens,
        SCREEN_WRAPPER_HANDLE,
        &exact(320.0, 480.0),
        &mut host,
        &mut out,
    );
    assert_eq!(n, 2);
    assert_eq!(&out[..2], &[320.0, 480.0]);
}

#[test]
fn env_reads_the_document_direction_from_sys_dir() {
    let vp = crate::AetherHostState::new();
    assert_eq!(LayoutEnv::from_viewport(&vp).root_direction, TextDirection::Ltr);
    let store = std::sync::Arc::new(crate::StateStore::new());
    *vp.state_store.lock().unwrap() = Some(store.clone());
    assert_eq!(LayoutEnv::from_viewport(&vp).root_direction, TextDirection::Ltr);
    store.set_state("sys.dir".to_string(), " RTL ".to_string());
    assert_eq!(LayoutEnv::from_viewport(&vp).root_direction, TextDirection::Rtl);
    store.set_state("sys.dir".to_string(), "ltr".to_string());
    assert_eq!(LayoutEnv::from_viewport(&vp).root_direction, TextDirection::Ltr);
    assert!(LayoutEnv::from_viewport(&vp).errored_boundaries.is_empty());
    store.set_state("sys.error_boundaries".to_string(), " eb1  eb2\n".to_string());
    assert_eq!(LayoutEnv::from_viewport(&vp).errored_boundaries, ["eb1", "eb2"]);
    assert!(LayoutEnv::from_viewport(&vp).pending_suspense.is_empty());
    store.set_state("sys.suspense_pending".to_string(), "s1 \t s2".to_string());
    let env = LayoutEnv::from_viewport(&vp);
    assert_eq!(env.pending_suspense, ["s1", "s2"]);
    // A change in pending suspense or platform invalidates a cached solve.
    assert!(!env.same_sys(&LayoutEnv { pending_suspense: vec![], ..env.clone() }));
    store.set_state("sys.platform".to_string(), "android".to_string());
    let android_env = LayoutEnv::from_viewport(&vp);
    assert_eq!(android_env.platform, LayoutPlatform::Android);
    assert!(!env.same_sys(&android_env));
    store.set_state("sys.platform".to_string(), "flutter".to_string());
    assert_eq!(LayoutEnv::from_viewport(&vp).platform, LayoutPlatform::Android);
    store.set_state("sys.platform".to_string(), "ios".to_string());
    let ios_env = LayoutEnv::from_viewport(&vp);
    assert_eq!(ios_env.platform, LayoutPlatform::Ios);
    assert!(!android_env.same_sys(&ios_env));
    store.set_state("sys.platform".to_string(), "web".to_string());
    assert_eq!(LayoutEnv::from_viewport(&vp).platform, LayoutPlatform::Web);
}

#[test]
fn a_fixed_layer_lays_out_the_subtree_fixed_nodes_over_the_viewport() {
    let tree = sample_tree();
    let layer = fixed_layer_handle(tree.root());
    assert!(layer < subtree_wrapper_handle((1 << 61) - 3));
    assert!(layer > item_wrapper_handle((1 << 61) - 3));
    let hoisted = FLAG_OUT_OF_FLOW | CHILD_FLAG_HOISTED;
    let kids: Vec<(String, u32)> =
        children(&tree, layer).iter().map(|&(h, f)| (id(&tree, h), f)).collect();
    assert_eq!(kids, [("fab".to_string(), hoisted)]);
    let (header, frames) = solve(&tree, layer, exact(360.0, 640.0));
    assert_eq!(header.size, VIEWPORT);
    assert_eq!(
        frames[0],
        ChildFrame { x: 0.0, y: 0.0, width: 50.0, height: 50.0, flags: FLAG_OUT_OF_FLOW }
    );
    // The subtree wrapper and fixed layer of the same node do not collide.
    assert_ne!(subtree_wrapper_target(layer), Some(tree.root()));
    let stale = fixed_layer_handle(tree.root() + (1_i64 << 32));
    assert_eq!(layout_children(&tree, &env(), &NoTokens, stale, &mut []), ERR_STALE_HANDLE);
}

#[test]
fn an_item_wrapper_resolves_percentage_heights_against_parent_h() {
    // scroll(ScrollView) > [half(Box, height 50%)]
    let mut half = node("half", NodeType::Box);
    half.layout_style_mut().height_mut().set_percentage(0.5);
    let mut scroll = node("scroll", NodeType::ScrollView);
    scroll.children_mut().push(half);
    let tree = tree_of(scroll);
    let wrapper = item_wrapper_handle(tree.child(tree.root(), 0));
    let input =
        LayoutInput::from_ffi(300.0, 300.0, 0.0, f32::INFINITY, 0, 300.0, 400.0).unwrap().to_wire();
    let (header, frames) = solve(&tree, wrapper, input);
    assert_eq!(frames[0], ChildFrame { x: 0.0, y: 0.0, width: 300.0, height: 200.0, flags: 0 });
    assert_eq!(header.size.height, 200.0);
    // With no basis the percentage stays indefinite: the empty box is 0 tall.
    let open = LayoutInput::from_ffi(300.0, 300.0, 0.0, f32::INFINITY, 0, 300.0, f32::NAN)
        .unwrap()
        .to_wire();
    assert_eq!(solve(&tree, wrapper, open).1[0].height, 0.0);
}

#[test]
fn insets_are_padding_plus_border_with_percentages_resolved() {
    let tree = sample_tree();
    let mut out = [0.0_f32; INSETS_LEN];
    let n = layout_insets(&tree, &env(), &NoTokens, tree.root(), None, &mut out);
    assert_eq!((n, out), (INSETS_LEN as i32, [10.0, 10.0, 10.0, 10.0]));

    let mut boxed = node("boxed", NodeType::Stack);
    boxed.layout_style_mut().padding_mut().start_mut().set_percentage(0.1);
    boxed.layout_style_mut().border_mut().set_width(2.0);
    boxed.layout_style_mut().border_mut().set_style(layout_rust_proto::BorderStyle::Solid);
    let tree = tree_of(boxed);
    let n = layout_insets(&tree, &env(), &NoTokens, tree.root(), Some(200.0), &mut out);
    assert_eq!((n, out), (INSETS_LEN as i32, [22.0, 2.0, 2.0, 2.0]));
    // A leaf is not a container; a short buffer is rejected.
    let text = sample_tree();
    let leaf = text.child(text.child(text.root(), 1), 1);
    assert_eq!(layout_insets(&text, &env(), &NoTokens, leaf, None, &mut out), ERR_INVALID_INPUT);
    assert_eq!(
        layout_insets(&tree, &env(), &NoTokens, tree.root(), None, &mut out[..2]),
        ERR_BUFFER_TOO_SMALL
    );
}

/// [`Host`] through a shared [`SolveCache`]: container children re-enter
/// [`layout_solve_cached`]; every leaf answer is counted.
struct CachedHost<'a> {
    cache: &'a SolveCache,
    tree: &'a UpbNodeTree,
    env: &'a LayoutEnv,
    kids: Vec<NodeHandle>,
    leaves: &'a std::cell::Cell<usize>,
    /// Reports image size changes ([`MeasureBridge::notifies_dirty`]) and
    /// defers container baselines, as the Android host does.
    android: bool,
}

impl<'a> CachedHost<'a> {
    fn new(
        cache: &'a SolveCache,
        tree: &'a UpbNodeTree,
        env: &'a LayoutEnv,
        handle: NodeHandle,
        leaves: &'a std::cell::Cell<usize>,
    ) -> Self {
        let n = layout_children(tree, env, &NoTokens, handle, &mut []);
        let mut out = vec![0; CHILD_ENTRY_LEN * n.max(0) as usize];
        layout_children(tree, env, &NoTokens, handle, &mut out);
        let kids = out.chunks_exact(2).map(|e| e[0]).collect();
        Self { cache, tree, env, kids, leaves, android: false }
    }

    fn solve(&mut self, handle: NodeHandle, input: &WireInput, out: &mut [f32]) -> i32 {
        let (cache, tree, env) = (self.cache, self.tree, self.env);
        layout_solve_cached(cache, tree, env, &NoTokens, 0, handle, input, self, out)
    }
}

thread_local! {
    /// Container size queries [`CachedHost`] answered on this thread.
    static CONTAINER_QUERIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl MeasureBridge for CachedHost<'_> {
    fn measure(&mut self, child: usize, input: &WireInput) -> Result<Size<f32>, HostFailure> {
        let handle = self.kids[child];
        if layout_children(self.tree, self.env, &NoTokens, handle, &mut []) == ERR_INVALID_INPUT {
            self.leaves.set(self.leaves.get() + 1);
            return Ok(Size::new(24.0, 12.0));
        }
        CONTAINER_QUERIES.with(|q| q.set(q.get() + 1));
        let mut nested = CachedHost::new(self.cache, self.tree, self.env, handle, self.leaves);
        nested.android = self.android;
        let mut out = [0.0; HEADER_LEN];
        match nested.solve(handle, input, &mut out) {
            0 => Ok(Size::new(out[0], out[1])),
            code => panic!("nested solve failed: {code}"),
        }
    }

    /// Answers every baseline (a host that cannot answer yet makes the
    /// solve uncacheable; see [`BridgeHost`]).
    fn baseline(&mut self, _: usize, size: Size<f32>) -> Result<Option<f32>, HostFailure> {
        assert!(!self.android, "a deferring host is not asked without baseline alignment");
        Ok(Some(size.height))
    }

    fn defers_first_baseline(&self) -> bool {
        self.android
    }

    fn notifies_dirty(&self, t: NodeType) -> bool {
        self.android && t == NodeType::Image
    }
}

/// Lays `handle` out at 360x640 through `cache`; returns the frames and
/// how many leaves the host measured.
fn cached_layout(
    cache: &SolveCache,
    tree: &UpbNodeTree,
    env: &LayoutEnv,
    handle: NodeHandle,
) -> (Vec<ChildFrame>, usize) {
    let (frames, leaves, _) = cached_layout_as(cache, tree, env, handle, false);
    (frames, leaves)
}

/// [`cached_layout`] with [`CachedHost::android`]; also returns the header.
fn cached_layout_as(
    cache: &SolveCache,
    tree: &UpbNodeTree,
    env: &LayoutEnv,
    handle: NodeHandle,
    android: bool,
) -> (Vec<ChildFrame>, usize, OutputHeader) {
    let leaves = std::cell::Cell::new(0);
    let mut host = CachedHost::new(cache, tree, env, handle, &leaves);
    host.android = android;
    let records = host.kids.len();
    let input = WireInput { run_mode: RUN_PERFORM_LAYOUT, ..exact(360.0, 640.0) };
    let mut out = vec![0.0; record::required_len(records)];
    assert_eq!(host.solve(handle, &input, &mut out), records as i32);
    let (header, frames) = read_output(&out, records).unwrap();
    assert_eq!(header.revision, tree.revision());
    (frames, leaves.get(), header)
}

/// root(Stack) > [left(Stack) > [t1], right(Stack) > [t2]]
fn two_column_tree() -> UpbNodeTree {
    let mut root = node("root", NodeType::Stack);
    for (column, text) in [("left", "t1"), ("right", "t2")] {
        let mut c = node(column, NodeType::Stack);
        c.children_mut().push(node(text, NodeType::Text));
        root.children_mut().push(c);
    }
    tree_of(root)
}

#[test]
fn the_solve_cache_answers_repeats_without_the_host() {
    let tree = two_column_tree();
    let cache = SolveCache::default();
    let (first, cold) = cached_layout(&cache, &tree, &env(), tree.root());
    assert!(cold >= 2, "both texts are measured, got {cold}");
    assert!(cache.len() >= 3, "root and both columns are stored, got {}", cache.len());
    let (again, leaves) = cached_layout(&cache, &tree, &env(), tree.root());
    assert_eq!((again, leaves), (first, 0));
}

#[test]
fn an_edit_drops_only_the_solves_on_its_path_and_below() {
    let tree = two_column_tree();
    let cache = SolveCache::default();
    let (before, cold) = cached_layout(&cache, &tree, &env(), tree.root());
    let t2 = tree.find_by_id("t2");
    let mut edited = crate::upb_node_tree::copy_node_shallow(tree.node(t2).unwrap());
    edited.set_text_value("changed");
    let (next, delta) = tree
        .with_edits(vec![crate::upb_node_tree::TreeEdit::ReplaceNode { handle: t2, node: edited }]);
    cache.invalidate_edits(&tree, &next, &delta.changed_handles);

    // The root and the edited column solve again; the untouched column's
    // nested solves still hit, so only t2 is measured.
    let (after, leaves) = cached_layout(&cache, &next, &env(), next.root());
    assert_eq!(leaves * 2, cold);
    assert_eq!(after, before);

    // A reader still on the old tree neither hits nor disturbs the cache.
    let stored = cache.len();
    let (_, leaves) = cached_layout(&cache, &tree, &env(), tree.root());
    assert_eq!(leaves, cold);
    assert_eq!(cache.len(), stored);
}

#[test]
fn a_stored_container_size_is_not_asked_of_the_host() {
    let tree = two_column_tree();
    let cache = SolveCache::default();
    CONTAINER_QUERIES.with(|q| q.set(0));
    let (before, _) = cached_layout(&cache, &tree, &env(), tree.root());
    let cold = CONTAINER_QUERIES.with(|q| q.replace(0));
    assert!(cold >= 2, "both columns are asked cold, got {cold}");
    let t2 = tree.find_by_id("t2");
    let mut edited = crate::upb_node_tree::copy_node_shallow(tree.node(t2).unwrap());
    edited.set_text_value("changed");
    let (next, delta) = tree
        .with_edits(vec![crate::upb_node_tree::TreeEdit::ReplaceNode { handle: t2, node: edited }]);
    cache.invalidate_edits(&tree, &next, &delta.changed_handles);

    // The root solves again, but only the edited column's size is asked
    // of the host: the untouched column's comes from the cache.
    let (after, _) = cached_layout(&cache, &next, &env(), next.root());
    assert_eq!(after, before);
    let warm = CONTAINER_QUERIES.with(|q| q.get());
    assert!(warm < cold, "the untouched column is answered by the cache: {warm} vs {cold}");
}

#[test]
fn a_solve_base_survives_an_unrelated_edit_and_not_its_own() {
    let tree = two_column_tree();
    let cache = SolveCache::default();
    cached_layout(&cache, &tree, &env(), tree.root());
    let (left, right) = (tree.find_by_id("left"), tree.find_by_id("right"));
    assert!(cache.lock().bases.contains_key(&left));
    let t2 = tree.find_by_id("t2");
    let mut edited = crate::upb_node_tree::copy_node_shallow(tree.node(t2).unwrap());
    edited.set_text_value("changed");
    let (next, delta) = tree
        .with_edits(vec![crate::upb_node_tree::TreeEdit::ReplaceNode { handle: t2, node: edited }]);
    cache.invalidate_edits(&tree, &next, &delta.changed_handles);
    let state = cache.lock();
    assert!(state.bases.contains_key(&left));
    assert!(!state.bases.contains_key(&right));
    assert!(!state.bases.contains_key(&next.root()));
}

#[test]
fn an_edited_ancestor_drops_the_solves_below_it() {
    let tree = two_column_tree();
    let cache = SolveCache::default();
    let (_, cold) = cached_layout(&cache, &tree, &env(), tree.root());
    let root = tree.root();
    let mut edited = crate::upb_node_tree::copy_node_shallow(tree.node(root).unwrap());
    edited.layout_style_mut().padding_mut().left_mut().set_dp(4.0);
    let (next, delta) = tree.with_edits(vec![crate::upb_node_tree::TreeEdit::ReplaceNode {
        handle: root,
        node: edited,
    }]);
    cache.invalidate_edits(&tree, &next, &delta.changed_handles);
    let (_, leaves) = cached_layout(&cache, &next, &env(), next.root());
    assert_eq!(leaves, cold, "styles may inherit from an edited ancestor");
}

#[test]
fn a_new_environment_starts_the_cache_over() {
    let tree = two_column_tree();
    let cache = SolveCache::default();
    let (_, cold) = cached_layout(&cache, &tree, &env(), tree.root());
    let scaled = LayoutEnv { font_scale: Some("1.5".to_string()), ..env() };
    let (_, leaves) = cached_layout(&cache, &tree, &scaled, tree.root());
    assert_eq!(leaves, cold);
}

#[test]
fn an_image_measured_by_the_host_keeps_every_enclosing_solve_out() {
    // root(Stack) > box(Stack) > img(Image, no size): the image's natural
    // size can arrive later without a tree edit.
    let mut root = node("root", NodeType::Stack);
    let mut boxed = node("box", NodeType::Stack);
    boxed.children_mut().push(node("img", NodeType::Image));
    root.children_mut().push(boxed);
    let tree = tree_of(root);
    let cache = SolveCache::default();
    let (_, cold) = cached_layout(&cache, &tree, &env(), tree.root());
    assert!(cold >= 1);
    assert!(cache.is_empty(), "nothing enclosing the image is stored");
    let (_, leaves) = cached_layout(&cache, &tree, &env(), tree.root());
    assert_eq!(leaves, cold);
}

/// root(Stack) > [box(Stack) > [img(Image)], side(Stack) > [t(Text)]]
fn image_tree() -> UpbNodeTree {
    let mut root = node("root", NodeType::Stack);
    let mut boxed = node("box", NodeType::Stack);
    boxed.children_mut().push(node("img", NodeType::Image));
    let mut side = node("side", NodeType::Stack);
    side.children_mut().push(node("t", NodeType::Text));
    root.children_mut().push(boxed);
    root.children_mut().push(side);
    tree_of(root)
}

#[test]
fn a_reported_image_is_cached_until_marked_dirty() {
    let tree = image_tree();
    let cache = SolveCache::default();
    let (first, cold, _) = cached_layout_as(&cache, &tree, &env(), tree.root(), true);
    assert!(cold >= 2, "the image and the text are measured, got {cold}");
    assert!(cache.len() >= 3, "root, box and side are stored, got {}", cache.len());
    let (again, leaves, _) = cached_layout_as(&cache, &tree, &env(), tree.root(), true);
    assert_eq!((again, leaves), (first.clone(), 0));

    // The image loaded: its solve and its ancestors' go; `side` stays.
    cache.mark_dirty(&tree, tree.find_by_id("img"));
    let (after, leaves, _) = cached_layout_as(&cache, &tree, &env(), tree.root(), true);
    assert_eq!(after, first);
    assert_eq!(leaves * 2, cold, "only the image is measured again");

    // A host that does not report image changes still never caches them.
    let cache = SolveCache::default();
    let (_, cold) = cached_layout(&cache, &tree, &env(), tree.root());
    let (_, leaves) = cached_layout(&cache, &tree, &env(), tree.root());
    assert_eq!(leaves * 2, cold, "only `side` was stored");
}

#[test]
fn marking_a_node_of_another_tree_starts_the_cache_over() {
    let tree = image_tree();
    let cache = SolveCache::default();
    cached_layout_as(&cache, &tree, &env(), tree.root(), true);
    let other = image_tree();
    cache.mark_dirty(&other, other.find_by_id("img"));
    assert!(cache.is_empty());
}

#[test]
fn a_deferring_host_gets_the_baseline_source_flag() {
    let tree = two_column_tree();
    let cache = SolveCache::default();
    // `CachedHost::baseline` asserts it is never asked.
    let (frames, _, header) = cached_layout_as(&cache, &tree, &env(), tree.root(), true);
    assert_eq!(header.first_baseline, None);
    let flags: Vec<u32> = frames.iter().map(|f| f.flags).collect();
    assert_eq!(flags, vec![record::FLAG_BASELINE_SOURCE, 0]);
}

#[test]
fn a_host_sized_lazy_view_is_asked_of_the_host_even_when_its_unloaded_solve_is_cached() {
    // An unloaded `LAZY_VIEW` solves as a container (16dp vertical padding,
    // 0 content height) and stores that `RUN_COMPUTE_SIZE` entry in
    // `SolveCache`. Once the sub-viewport loads (without mutating the
    // parent tree), the host switches the `LAZY_VIEW` slot to a leaf and
    // answers its loaded size (56dp); `BridgeHost::cached_size` must not
    // short-circuit with the stale unloaded solve.
    let mut root = node("page", NodeType::Stack);
    root.layout_style_mut().width_mut().set_dp(360.0);
    let mut lv = node("lv", NodeType::LazyView);
    lv.layout_style_mut().padding_mut().top_mut().set_dp(10.0);
    lv.layout_style_mut().padding_mut().bottom_mut().set_dp(6.0);
    root.children_mut().push(lv);
    let tree = tree_of(root);
    let cache = SolveCache::default();

    // 1. Unloaded pass: `CachedHost` treats `lv` as a container and stores
    // its 16dp `RUN_COMPUTE_SIZE` solve in `cache`.
    let (unloaded_frames, _) = cached_layout(&cache, &tree, &env(), tree.root());
    assert_eq!(unloaded_frames[0].height, 16.0);

    // 2. Loaded pass: the host now measures `lv` as a 360x56 leaf on the
    // same `tree` and `cache`.
    struct LoadedLazyHost;
    impl MeasureBridge for LoadedLazyHost {
        fn measure(&mut self, _: usize, _: &WireInput) -> Result<Size<f32>, HostFailure> {
            Ok(Size::new(360.0, 56.0))
        }
        fn baseline(&mut self, _: usize, s: Size<f32>) -> Result<Option<f32>, HostFailure> {
            Ok(Some(s.height))
        }
    }
    let input = WireInput { run_mode: RUN_PERFORM_LAYOUT, ..exact(360.0, 640.0) };
    let mut out = vec![0.0; record::required_len(1)];
    assert_eq!(
        layout_solve_cached(
            &cache,
            &tree,
            &env(),
            &NoTokens,
            0,
            tree.root(),
            &input,
            &mut LoadedLazyHost,
            &mut out
        ),
        1
    );
    let (_, loaded_frames) = read_output(&out, 1).unwrap();
    assert_eq!(loaded_frames[0].height, 56.0);
}
