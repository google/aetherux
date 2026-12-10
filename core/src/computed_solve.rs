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

//! Container, screen, subtree, fixed-layer, and list-item solve builders.

use super::*;

/// One child of a container solve.
#[derive(Debug, Clone, PartialEq)]
pub struct SolveChild {
    pub handle: NodeHandle,
    pub style: ComputedLayout,
    /// A `position: fixed` descendant hoisted into this Screen's solve (rule
    /// 9a). Hoisted children follow the tree children, in tree order.
    pub hoisted: bool,
}

/// Everything one `solve_container` call needs, in record order: the tree
/// children in order, with each `display: contents` child replaced by its
/// own children (rule 4c), then the hoisted `fixed` descendants when the
/// container is a Screen. Records map to nodes through
/// [`SolveChild::handle`].
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerSolve {
    pub style: ComputedLayout,
    pub children: Vec<SolveChild>,
    /// The `display: contents` wrappers flattened into this solve, in tree
    /// order. A host gives each one the container's frame at `(0, 0)`, so its
    /// children's frames stay in the container's coordinate space.
    pub flattened: Vec<NodeHandle>,
}

impl ContainerSolve {
    pub fn styles(&self) -> Vec<ComputedLayout> {
        self.children.iter().map(|c| c.style.clone()).collect()
    }
}

/// What `handle` inherits, walking up to the screen.
pub fn inherited_for(tree: &UpbNodeTree, handle: NodeHandle, env: &AdapterEnv<'_>) -> Inherited {
    let mut stack: [Option<UINodeView<'_>>; 16] = [None; 16];
    let mut len = 0usize;
    let mut spill: Vec<UINodeView<'_>> = Vec::new();
    let mut h = tree.parent(handle);
    while let Some(n) = tree.node(h) {
        if len < stack.len() {
            stack[len] = Some(n);
            len += 1;
        } else {
            spill.push(n);
        }
        h = tree.parent(h);
    }
    let mut inherited = Inherited::root(screen_direction(tree, env));
    for n in spill.into_iter().rev() {
        inherited = Inherited::for_children_of(n, inherited);
    }
    for slot in stack[..len].iter().rev() {
        if let Some(n) = *slot {
            inherited = Inherited::for_children_of(n, inherited);
        }
    }
    inherited
}

pub(super) fn screen_direction(tree: &UpbNodeTree, env: &AdapterEnv<'_>) -> TextDirection {
    resolve_direction(tree.screen().layout_direction(), env.root_direction)
}

/// The solver children of `handle`: its tree children with `display:
/// contents` wrappers replaced by their own children (rule 4c), every
/// ROUTE but the active one hidden (rule 12), every FALLBACK hidden (rule
/// 4d) except an errored boundary's or a pending suspense's, whose other
/// children are hidden instead (rules 4d, 4e). Flattened wrappers are
/// appended to `flattened`.
pub(super) fn children_of(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    inherited: Inherited,
    env: &AdapterEnv<'_>,
    flattened: &mut Vec<NodeHandle>,
) -> Vec<(NodeHandle, ComputedLayout)> {
    let mut out = Vec::new();
    let swapped = tree.node(handle).is_some_and(|p| shows_fallback(p, env));
    // A headless render: a closed `<details>` laid out as a block shows only its `<summary>`.
    let closed_details = env.headless_disclosure
        && tree.node(handle).is_some_and(|p| {
            p.r#type() == NodeType::Box
                && p.semantic_tag() == SemanticTag::Details
                && !p.details_open()
        });
    for i in 0..tree.child_count(handle) {
        let c = tree.child(handle, i);
        let Some(n) = tree.node(c) else { continue };
        if n.r#type() == NodeType::Fallback || swapped {
            // Rule 4d: Web renders a FALLBACK as `display: none`, and a
            // SUSPENSE shows its FALLBACK only while it is pending (its
            // content streaming in, or a client-side suspension source under
            // it loading), so a settled one lays out none; a pending one lays
            // out its FALLBACK and no box for its content, which the hosts
            // keep mounted (hidden) so its sources can load. Rule 4e: an
            // errored ERROR_BOUNDARY swaps them the same way, showing its
            // FALLBACK and hiding the rest (`error_boundary.ts`).
            let mut style = computed_layout(n, inherited, env);
            if (n.r#type() == NodeType::Fallback) != swapped {
                style.display = Display::None;
            }
            out.push((c, style));
            continue;
        }
        if kind_of(n, inherited) == Kind::Contents {
            if display_override(n) != DisplayOverride::None {
                flattened.push(c);
                let for_children = Inherited::for_children_of(n, inherited);
                out.extend(children_of(tree, c, for_children, env, flattened));
            }
            continue;
        }
        let mut style = computed_layout(n, inherited, env);
        if n.r#type() == NodeType::Route && !route_is_active(tree, c, env) {
            style.display = Display::None;
        }
        if closed_details && n.semantic_tag() != SemanticTag::Summary {
            style.display = Display::None;
        }
        out.push((c, style));
    }
    out
}

fn prop<'a>(node: UINodeView<'a>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| {
        let v = node.component_props().get(*k)?.string_value().to_str().ok()?.trim();
        (!v.is_empty()).then_some(v)
    })
}

/// A ROUTE's path, read as the mobile hosts read it.
pub(super) fn route_path(node: UINodeView<'_>) -> Option<&str> {
    let url = node.url().to_str().unwrap_or("").trim();
    if !url.is_empty() {
        return Some(url);
    }
    prop(node, &["path", "route_path", "pathAttr"])
}

/// The routes a ROUTER owns: route nodes anywhere beneath it, without
/// descending into a matched route.
pub(super) fn collect_routes(tree: &UpbNodeTree, handle: NodeHandle, out: &mut Vec<NodeHandle>) {
    for i in 0..tree.child_count(handle) {
        let c = tree.child(handle, i);
        let Some(n) = tree.node(c) else { continue };
        if route_path(n).is_some() {
            out.push(c);
        } else {
            collect_routes(tree, c, out);
        }
    }
}

/// Rule 12: whether ROUTE `handle` is the one its nearest ROUTER shows. The
/// active path is `sys.active_route`, else the ROUTER's landing route
/// (`initialRoute`, default `/home`); the route whose path matches it with
/// leading slashes ignored wins, else the first route. A ROUTE outside any
/// ROUTER always shows.
pub(super) fn route_is_active(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    env: &AdapterEnv<'_>,
) -> bool {
    let mut h = tree.parent(handle);
    let router = loop {
        match tree.node(h) {
            None => return true,
            Some(n) if n.r#type() == NodeType::Router => break (h, n),
            Some(_) => h = tree.parent(h),
        }
    };
    let mut routes = Vec::new();
    collect_routes(tree, router.0, &mut routes);
    let active = env
        .active_route
        .or_else(|| prop(router.1, &["initialRoute", "initialPath", "initial-path"]))
        .unwrap_or("/home");
    fn clean(p: &str) -> &str {
        p.strip_prefix('/').unwrap_or(p)
    }
    let selected = routes
        .iter()
        .find(|&&r| tree.node(r).and_then(route_path).is_some_and(|p| clean(p) == clean(active)))
        .or(routes.first());
    selected.map_or(true, |&r| r == handle)
}

/// What child `c` of `parent` inherits, given `for_children`, what
/// `parent`'s children inherit: `c` came from [`children_of`], so it is a
/// tree child of `parent` unless a flattened `display: contents` wrapper sat
/// between them, in which case the chain is walked.
pub(super) fn inherited_for_child(
    tree: &UpbNodeTree,
    parent: NodeHandle,
    for_children: Inherited,
    c: NodeHandle,
    env: &AdapterEnv<'_>,
) -> Inherited {
    if tree.parent(c) == parent {
        for_children
    } else {
        inherited_for(tree, c, env)
    }
}

/// Appends every `fixed` node under `handle` (not `handle` itself) whose
/// containing block is the enclosing Screen: the walk stops at nested
/// `SCREEN`s, `display: none` subtrees and host-measured leaves.
///
/// Skips subtrees without `RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE`,
/// which the tree keeps exact under edits and sets for every authored
/// `position: fixed` (the only source of [`Position::Fixed`]), so most
/// pages walk nothing.
pub(super) fn collect_fixed(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    inherited: Inherited,
    env: &AdapterEnv<'_>,
    out: &mut Vec<SolveChild>,
) {
    if tree.render_flags(handle) & RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE == 0 {
        return;
    }
    let Some(node) = tree.node(handle) else { return };
    let for_children = Inherited::for_children_of(node, inherited);
    for (c, style) in children_of(tree, handle, for_children, env, &mut Vec::new()) {
        if style.display == Display::None {
            continue;
        }
        let Some(child) = tree.node(c) else { continue };
        if style.position == Position::Fixed {
            out.push(SolveChild { handle: c, style: style.clone(), hoisted: true });
        }
        let inherited = inherited_for_child(tree, handle, for_children, c, env);
        if style.display != Display::Leaf && kind_of(child, inherited) != Kind::Screen {
            collect_fixed(tree, c, inherited, env, out);
        }
    }
}

/// The solve for container `handle` (README.md §7). `None` for a stale handle
/// or a node that is not a solver container (`Leaf`, `None`).
///
/// A `fixed` child of a non-Screen container is excluded here (its record
/// comes back with `FLAG_EXCLUDED`) and laid out by the enclosing Screen.
pub fn container_solve(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    env: &AdapterEnv<'_>,
) -> Option<ContainerSolve> {
    let node = tree.node(handle)?;
    let inherited = inherited_for(tree, handle, env);
    let style = computed_layout(node, inherited, env);
    if !matches!(style.display, Display::Flex | Display::Overlay) {
        return None;
    }
    let is_screen = kind_of(node, inherited) == Kind::Screen;
    let for_children = Inherited::for_children_of(node, inherited);
    let mut flattened = Vec::new();
    let mut children: Vec<SolveChild> =
        children_of(tree, handle, for_children, env, &mut flattened)
            .into_iter()
            .map(|(c, mut style)| {
                if style.position == Position::Fixed && !is_screen {
                    style.display = Display::None;
                }
                SolveChild { handle: c, style, hoisted: false }
            })
            .collect();
    if is_screen {
        let direct: Vec<(NodeHandle, ComputedLayout)> = children
            .iter()
            .filter(|c| c.style.display != Display::None && c.style.display != Display::Leaf)
            .map(|c| (c.handle, c.style.clone()))
            .collect();
        for (c, _) in direct {
            let inherited = inherited_for_child(tree, handle, for_children, c, env);
            if tree.node(c).is_some_and(|n| kind_of(n, inherited) != Kind::Screen) {
                collect_fixed(tree, c, inherited, env, &mut children);
            }
        }
    }
    let mut style = style;
    collapsing_header_geometry(node, &mut style, &mut children, env);
    Some(ContainerSolve { style, children, flattened })
}

/// A collapsing header's container (STATE_SEMANTICS.md §13) as the clients draw it at rest: an
/// overlay whose header spans the width at the platform's expanded height, over the scroll view,
/// which fills the container and insets its content by that height. Without the shape (a header
/// and then a vertical scroll view) nothing changes.
fn collapsing_header_geometry(
    node: UINodeView<'_>,
    style: &mut ComputedLayout,
    children: &mut [SolveChild],
    env: &AdapterEnv<'_>,
) {
    if !node.has_collapsing_header() || children.len() != 2 {
        return;
    }
    let scroll = &children[1].style;
    if !scroll.is_scroll_container || scroll.flex_direction == FlexAxis::Row {
        return;
    }
    let variant = i32::from(node.collapsing_header().variant());
    let (expanded, _) =
        aether_common::collapsing_header::header_metrics(variant, env.apple_metrics);
    style.display = Display::Overlay;
    let header = &mut children[0].style;
    header.size = Size::new(Dimension::Percent(1.0), Dimension::Length(expanded));
    header.position = Position::Relative;
    let scroll = &mut children[1].style;
    scroll.size = Size::new(Dimension::Percent(1.0), Dimension::Percent(1.0));
    let top = match scroll.padding.top {
        LengthPercentage::Length(v) => v,
        _ => 0.0,
    };
    scroll.padding.top = LengthPercentage::Length(top + expanded);
}

/// The solve for the `.ae-screen` wrapper around the tree root: the root as
/// its one tree child, then every hoisted `fixed` descendant (rule 9a).
pub fn screen_solve(tree: &UpbNodeTree, env: &AdapterEnv<'_>) -> Option<ContainerSolve> {
    let root = tree.root();
    let node = tree.node(root)?;
    let direction = screen_direction(tree, env);
    let inherited = Inherited::root(direction);
    let style = screen_wrapper_layout(env, direction);
    if kind_of(node, inherited) == Kind::Contents {
        // A `display: contents` root: its children are the wrapper's.
        let mut flattened = Vec::new();
        if display_override(node) != DisplayOverride::None {
            flattened.push(root);
            let for_children = Inherited::for_children_of(node, inherited);
            let direct = children_of(tree, root, for_children, env, &mut flattened);
            let mut children: Vec<SolveChild> = direct
                .iter()
                .map(|(c, style)| SolveChild { handle: *c, style: style.clone(), hoisted: false })
                .collect();
            for (c, style) in direct {
                let inherited = inherited_for_child(tree, root, for_children, c, env);
                if !matches!(style.display, Display::None | Display::Leaf)
                    && tree.node(c).is_some_and(|n| kind_of(n, inherited) != Kind::Screen)
                {
                    collect_fixed(tree, c, inherited, env, &mut children);
                }
            }
            return Some(ContainerSolve { style, children, flattened });
        }
        return Some(ContainerSolve { style, children: Vec::new(), flattened });
    }
    let root_style = computed_layout(node, inherited, env);
    let mut children = vec![SolveChild { handle: root, style: root_style.clone(), hoisted: false }];
    if !matches!(root_style.display, Display::None | Display::Leaf)
        && kind_of(node, inherited) != Kind::Screen
    {
        collect_fixed(tree, root, inherited, env, &mut children);
    }
    Some(ContainerSolve { style, children, flattened: Vec::new() })
}

/// The solve for a wrapper around the subtree at `handle`, for a host that
/// renders that subtree on its own (outside the root's screen wrapper): the
/// node as its one tree child, then every hoisted `fixed` descendant, as
/// `screen_solve` does for the root. Unlike the `.ae-screen` wrapper it is
/// auto-sized, so the node keeps the size the host's constraints give it,
/// and the hoisted nodes are positioned against the wrapper rather than the
/// viewport; a host with a screen to draw over composes them through
/// [`fixed_layer_solve`] instead. `None` for a stale handle or a `display:
/// contents` node.
pub fn subtree_solve(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    env: &AdapterEnv<'_>,
) -> Option<ContainerSolve> {
    let node = tree.node(handle)?;
    let inherited = inherited_for(tree, handle, env);
    let kind = kind_of(node, inherited);
    if kind == Kind::Contents {
        return None;
    }
    let style = ComputedLayout {
        display: Display::Flex,
        flex_direction: FlexAxis::Column,
        position: Position::Relative,
        direction: inherited.direction,
        ..Default::default()
    };
    let own = computed_layout(node, inherited, env);
    let mut children = vec![SolveChild { handle, style: own.clone(), hoisted: false }];
    if !matches!(own.display, Display::None | Display::Leaf) && kind != Kind::Screen {
        collect_fixed(tree, handle, inherited, env, &mut children);
    }
    Some(ContainerSolve { style, children, flattened: Vec::new() })
}

/// The solve for the fixed layer of the subtree at `handle`: a viewport-sized
/// wrapper like `.ae-screen` that lays out only the subtree's hoisted `fixed`
/// descendants. A host rendering the subtree on its own (a loaded
/// `LAZY_VIEW`) composes the subtree wrapper without them and this layer over
/// its screen, so they sit against the viewport, as on Web.
pub fn fixed_layer_solve(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    env: &AdapterEnv<'_>,
) -> Option<ContainerSolve> {
    let direction = inherited_for(tree, handle, env).direction;
    let mut solve = subtree_solve(tree, handle, env)?;
    solve.children.retain(|c| c.hoisted);
    solve.style = screen_wrapper_layout(env, direction);
    Some(solve)
}

/// Resolves the percentage heights of an [`item_solve`]'s record against
/// `basis`, the content-box height of the scroll that lists it, as CSS does:
/// the item wrapper is auto-sized, so the solver alone would treat them as
/// indefinite.
pub fn resolve_item_percent_heights(solve: &mut ContainerSolve, basis: f32) {
    let resolve = |d: &mut Dimension| {
        if let Dimension::Percent(p) = *d {
            *d = Dimension::Length(p * basis);
        }
    };
    for c in &mut solve.children {
        resolve(&mut c.style.size.height);
        resolve(&mut c.style.min_size.height);
        resolve(&mut c.style.max_size.height);
    }
}

/// The solve for one item of a host's lazy list: the container `item`'s
/// record belongs to (its tree parent, or the nearest ancestor above
/// flattened wrappers), reduced to that one record. The container keeps its
/// direction and alignment but loses its padding, border, sizes and scroll
/// clipping: the list applies the padding around all its items, and the host
/// lays the item out at the list's width with an indefinite height, so the
/// wrapper is the item's margin box placed across the list as the full solve
/// would place it. `None` for a stale handle, an item with no in-flow record
/// (`display: none`, `absolute`, `fixed`), or one under no container.
pub fn item_solve(
    tree: &UpbNodeTree,
    item: NodeHandle,
    env: &AdapterEnv<'_>,
) -> Option<ContainerSolve> {
    let container = item_container(tree, item, env)?;
    let c_node = tree.node(container)?;
    let c_inh = inherited_for(tree, container, env);
    let c_style = computed_layout(c_node, c_inh, env);
    if !matches!(c_style.display, Display::Flex | Display::Overlay) {
        return None;
    }

    let mut cur = tree.parent(item);
    while cur != container {
        let anc_node = tree.node(cur)?;
        let p = tree.parent(cur);
        let errored = tree.node(p).is_some_and(|pn| shows_fallback(pn, env));
        if anc_node.r#type() == NodeType::Fallback
            || errored
            || display_override(anc_node) == DisplayOverride::None
        {
            return None;
        }
        cur = p;
    }

    let item_node = tree.node(item)?;
    let item_inh = inherited_for(tree, item, env);
    let p = tree.parent(item);
    let errored = tree.node(p).is_some_and(|pn| shows_fallback(pn, env));
    if item_node.r#type() == NodeType::Fallback || errored {
        if (item_node.r#type() == NodeType::Fallback) != errored {
            return None;
        }
    } else if kind_of(item_node, item_inh) == Kind::Contents
        || (item_node.r#type() == NodeType::Route && !route_is_active(tree, item, env))
    {
        return None;
    }

    let item_style = computed_layout(item_node, item_inh, env);
    if item_style.display == Display::None
        || matches!(item_style.position, Position::Absolute | Position::Fixed)
    {
        return None;
    }
    let style = ComputedLayout {
        padding: Default::default(),
        border: Default::default(),
        size: Size::new(Dimension::Auto, Dimension::Auto),
        min_size: Size::new(Dimension::Auto, Dimension::Auto),
        max_size: Size::new(Dimension::Auto, Dimension::Auto),
        aspect_ratio: None,
        justify_content: None,
        overflow: Size::new(Overflow::Visible, Overflow::Visible),
        is_scroll_container: false,
        ..c_style
    };
    Some(ContainerSolve {
        style,
        children: vec![SolveChild { handle: item, style: item_style, hoisted: false }],
        flattened: Vec::new(),
    })
}

/// The container whose solve lays out list item `item`: its nearest ancestor
/// that is not `display: contents`.
pub fn item_container(
    tree: &UpbNodeTree,
    item: NodeHandle,
    env: &AdapterEnv<'_>,
) -> Option<NodeHandle> {
    tree.node(item)?;
    let mut container = tree.parent(item);
    loop {
        let n = tree.node(container)?;
        if kind_of(n, inherited_for(tree, container, env)) != Kind::Contents {
            return Some(container);
        }
        container = tree.parent(container);
    }
}

/// [`item_solve`] from the solve of `item`'s [`item_container`], so a caller
/// that keeps that solve does not rebuild it (all siblings) for every item.
pub fn item_solve_in(solve: &ContainerSolve, item: NodeHandle) -> Option<ContainerSolve> {
    let child = solve.children.iter().find(|c| c.handle == item && !c.hoisted)?.clone();
    if child.style.display == Display::None
        || matches!(child.style.position, Position::Absolute | Position::Fixed)
    {
        return None;
    }
    let style = ComputedLayout {
        padding: Default::default(),
        border: Default::default(),
        size: Size::new(Dimension::Auto, Dimension::Auto),
        min_size: Size::new(Dimension::Auto, Dimension::Auto),
        max_size: Size::new(Dimension::Auto, Dimension::Auto),
        aspect_ratio: None,
        justify_content: None,
        overflow: Size::new(Overflow::Visible, Overflow::Visible),
        is_scroll_container: false,
        ..solve.style.clone()
    };
    Some(ContainerSolve { style, children: vec![child], flattened: Vec::new() })
}
