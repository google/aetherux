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

//! Controllers that add state and widgets, matched on the file's syntax tree: scaffold
//! drawers, modal bottom sheets, tab controllers, animation controllers, pointer scrubbing,
//! media controllers, query refetches, and optimistic entity saves. Each replaces a controller
//! (a key, a `TabController`, an `AnimationController`, a `showModalBottomSheet` call) with a
//! state field and the internal widget the lowering understands, placed where it renders.

use super::classes::{
    all, arg_with_comma, call_of, prev_char, single_param, type_args, with_paths,
};
use crate::syntax::{named, positional, DartCode, Edits, Kind, Node};
use std::ops::Range;

/// A name not used as an identifier anywhere in `code`: `base`, `base2`, ...
fn fresh(code: &DartCode, base: &str) -> String {
    let used: std::collections::HashSet<String> =
        all(code.tree()).iter().filter_map(|n| n.ident().map(str::to_string)).collect();
    (1..)
        .map(|n| if n == 1 { base.to_string() } else { format!("{base}{n}") })
        .find(|v| !used.contains(v))
        .unwrap_or_else(|| base.to_string())
}

/// The `State<...>` class body containing byte `at`: the position just after its `{`.
fn state_class_brace(code: &DartCode, at: usize) -> Option<usize> {
    all(code.tree()).into_iter().find_map(|n| {
        let Kind::Class { body, .. } = &n.kind else { return None };
        let head = code.text(&(n.range.start..body.range.start));
        let in_state = head.contains("extends State<") || head.contains("extends State <");
        (in_state && body.range.contains(&at)).then_some(body.range.start + 1)
    })
}

/// The first `State<...>` class body: the position just after its `{`.
fn first_state_class_brace(code: &DartCode) -> Option<usize> {
    all(code.tree()).into_iter().find_map(|n| {
        let Kind::Class { body, .. } = &n.kind else { return None };
        let head = code.text(&(n.range.start..body.range.start));
        head.contains("extends State<").then_some(body.range.start + 1)
    })
}

/// The end of the element of the innermost list literal that contains `path`'s node: the end
/// of the call that is that element (its trailing comma when there is one).
fn after_list_element(code: &DartCode, path: &[&Node]) -> Option<(usize, bool)> {
    for (idx, a) in path.iter().enumerate().rev() {
        if !matches!(a.kind, Kind::Call { .. }) {
            continue;
        }
        let parent = idx.checked_sub(1).map(|p| path[p]);
        let grand = idx.checked_sub(2).map(|p| path[p]);
        let in_list = match parent.map(|p| &p.kind) {
            Some(Kind::List(_)) => true,
            Some(Kind::Prefix { op, .. }) if op == "const" => {
                matches!(grand.map(|g| &g.kind), Some(Kind::List(_)))
            }
            _ => false,
        };
        if in_list {
            let end = a.range.end;
            let rest = &code.as_str()[end..];
            let t = rest.trim_start();
            return Some(if t.starts_with(',') {
                (end + (rest.len() - t.len()) + 1, true)
            } else {
                (end, false)
            });
        }
    }
    None
}

/// The declaration statement containing the variable node `var` (a `VarDecl` in `path`).
fn decl_of<'a>(path: &[&'a Node]) -> Option<&'a Node> {
    path.iter().rev().find(|p| matches!(p.kind, Kind::VarDecl(_))).copied()
}

// ---------------------------------------------------------------------------
// Scaffold drawers
// ---------------------------------------------------------------------------

pub(super) struct DrawerSide {
    arg: &'static str,
    callback: &'static str,
    opener: &'static str,
    direction: &'static str,
    default_state: &'static str,
}

pub(super) const END_DRAWER: DrawerSide = DrawerSide {
    arg: "endDrawer",
    callback: "onEndDrawerChanged",
    opener: "openEndDrawer",
    direction: "right",
    default_state: "endDrawerOpen",
};

pub(super) const START_DRAWER: DrawerSide = DrawerSide {
    arg: "drawer",
    callback: "onDrawerChanged",
    opener: "openDrawer",
    direction: "left",
    default_state: "drawerOpen",
};

/// `Scaffold(key: _k, endDrawer: Drawer(...), body: ...)` opened by
/// `_k.currentState!.openEndDrawer()` -> a `bool` state field and an inline
/// `Drawer(open: ..., direction: 'right', ...)` placed after the widget that opens it.
pub(super) fn scaffold_drawer(src: &str, side: &DrawerSide) -> Option<String> {
    let code = DartCode::new(src);
    let paths = with_paths(code.tree());
    for (scaffold, _) in &paths {
        let Some(args) = call_of(scaffold, "Scaffold").filter(|_| scaffold.call().is_some()) else {
            continue;
        };
        let (Some(drawer), Some(body)) = (named(args, side.arg), named(args, "body")) else {
            continue;
        };
        let scaffold_key = named(args, "key").and_then(Node::ident).map(str::to_string);
        // `onEndDrawerChanged: (isOpened) => setState(() => drawerOpen = isOpened)` names the
        // state.
        let synced = named(args, side.callback).and_then(|cb| {
            let p = single_param(&code, cb)?;
            let mut target = None;
            cb.walk(&mut |n| {
                if target.is_none() {
                    if let Some((t, v)) = super::classes::arrow_set_state(n) {
                        if v.ident() == Some(p) {
                            target = t.ident().map(str::to_string);
                        }
                    }
                }
            });
            target
        });
        let state_var = synced.clone().unwrap_or_else(|| side.default_state.to_string());

        // Drawer contents with close calls rewritten.
        let Some(dargs) = call_of(drawer, "Drawer") else { continue };
        let mut dparts =
            vec![format!("open: {state_var}"), format!("direction: '{}'", side.direction)];
        dparts.extend(dargs.iter().map(|a| code.text(&a.range).to_string()));
        let mut drawer_src = format!("Drawer({})", dparts.join(",\n "));
        for pat in ["Navigator.of(context).pop()", "Navigator.pop(context)"] {
            drawer_src = drawer_src.replace(pat, &format!("setState(() => {state_var} = false)"));
        }

        let drop_args = |edits: &mut Edits| {
            for a in args {
                let Kind::Named { name, .. } = &a.kind else { continue };
                if name == side.arg
                    || name == side.callback
                    || (name == "key" && scaffold_key.is_some())
                {
                    edits.replace(arg_with_comma(&code, a), "");
                }
            }
        };

        // Place the drawer right after the widget that opens it (the list element containing
        // the `openEndDrawer()` call), which mirrors an inline side sheet.
        let opener = paths.iter().find(|(n, _)| {
            matches!(&n.kind, Kind::Call { callee, .. }
                if matches!(&callee.kind, Kind::Member { name, .. } if name == side.opener))
                && !drawer.range.contains(&n.range.start)
        });
        if let Some((after, has_comma)) = opener.and_then(|(_, p)| after_list_element(&code, p)) {
            let mut edits = Edits::default();
            drop_args(&mut edits);
            let text =
                if has_comma { format!("\n{drawer_src},") } else { format!(",\n{drawer_src}") };
            edits.replace(after..after, text);
            return finish_drawer(
                &code,
                edits,
                scaffold_key.as_deref(),
                synced.is_some(),
                &state_var,
                side.opener,
            );
        }

        // Otherwise append the drawer to a top-level Column body, or stack it over the body.
        let new_body = match call_of(body, "Column").filter(|_| body.call().is_some()) {
            Some(cargs) => {
                let kids = named(cargs, "children")?;
                let close = kids.range.end - 1;
                let sep = if prev_char(&code, close) == Some(',') { " " } else { ", " };
                format!(
                    "{}{sep}{drawer_src}{}",
                    &src[body.range.start..close],
                    &src[close..body.range.end]
                )
            }
            None => format!("Stack(children: [{}, {drawer_src}])", code.text(&body.range)),
        };
        let mut edits = Edits::default();
        drop_args(&mut edits);
        edits.replace(body.range.clone(), new_body);
        return finish_drawer(
            &code,
            edits,
            scaffold_key.as_deref(),
            synced.is_some(),
            &state_var,
            side.opener,
        );
    }
    None
}

/// Swaps the scaffold key field for the drawer state field (unless the drawer callback already
/// names one) and rewrites the open calls.
fn finish_drawer(
    code: &DartCode,
    mut edits: Edits,
    scaffold_key: Option<&str>,
    synced: bool,
    state_var: &str,
    opener: &str,
) -> Option<String> {
    let mut injected = false;
    if let Some(key) = scaffold_key {
        for n in all(code.tree()) {
            let Kind::VarDecl(vars) = &n.kind else { continue };
            let is_key = vars.iter().any(|v| {
                matches!(&v.kind, Kind::Variable { name, init: Some(init), .. }
                    if name == key && call_of(init, "GlobalKey").is_some())
            });
            if is_key {
                let decl =
                    if synced { String::new() } else { format!("bool {state_var} = false;") };
                edits.replace(n.range.clone(), decl);
                injected = true;
            }
        }
    }
    if !injected && !synced {
        let brace = first_state_class_brace(code)?;
        edits.replace(brace..brace, format!("\n  bool {state_var} = false;"));
    }
    let mut out = edits.apply(code.as_str())?;
    let mut opens = vec![format!("Scaffold.of(context).{opener}()")];
    if let Some(key) = scaffold_key {
        opens.push(format!("{key}.currentState!.{opener}()"));
        opens.push(format!("{key}.currentState?.{opener}()"));
    }
    for o in opens {
        out = out.replace(&o, &format!("setState(() => {state_var} = true)"));
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Modal bottom sheets
// ---------------------------------------------------------------------------

/// The widget node a builder closure returns: `(c) => W` or `(c) { return W; }`.
fn builder_body_node<'a>(builder: &'a Node) -> Option<&'a Node> {
    let Kind::Closure { body, .. } = &builder.kind else { return None };
    match &body.kind {
        Kind::Block(stmts) => stmts.iter().find_map(|s| match &s.kind {
            Kind::Group { tag: "return", children } => children.first(),
            _ => None,
        }),
        _ => Some(body),
    }
}

/// The widget a builder closure returns: `(c) => W` or `(c) { return W; }`.
fn builder_body<'a>(code: &'a DartCode, builder: &Node) -> Option<&'a str> {
    builder_body_node(builder).map(|n| code.text(&n.range))
}

/// Extract `(detents_list_expr, inner_child_src)` from a `DraggableScrollableSheet(...)` call.
fn extract_draggable_sheet(code: &DartCode, node: &Node) -> Option<(String, String)> {
    let (callee, args) = node.call()?;
    if callee.ident() != Some("DraggableScrollableSheet") {
        return None;
    }
    let builder = named(args, "builder")?;
    let body_src = builder_body(code, builder)?;

    // Strip `controller: <scrollParam>` from the inner scrollable if the builder took a 2nd param.
    let mut inner = body_src.to_string();
    if let Kind::Closure { params, .. } = &builder.kind {
        let param_list = code.text(params).trim().trim_start_matches('(').trim_end_matches(')');
        if let Some(second) = param_list.split(',').nth(1) {
            if let Some(p) = second.split_whitespace().last() {
                if !p.is_empty() && p != "_" {
                    for pat in [
                        format!("controller: {p}, "),
                        format!("controller: {p},"),
                        format!(", controller: {p}"),
                        format!("controller: {p}"),
                    ] {
                        inner = inner.replace(&pat, "");
                    }
                }
            }
        }
    }

    let detents = if let Some(snaps) = named(args, "snapSizes") {
        let raw = code.text(&snaps.range).trim();
        raw.strip_prefix("const ").unwrap_or(raw).trim().to_string()
    } else {
        let mut vals: Vec<(f64, String)> = Vec::new();
        for key in ["minChildSize", "initialChildSize", "maxChildSize"] {
            if let Some(arg) = named(args, key) {
                let txt = code.text(&arg.range).trim().to_string();
                let num = txt.parse::<f64>().unwrap_or(0.5);
                if !vals.iter().any(|(v, _)| (*v - num).abs() < 1e-6) {
                    vals.push((num, txt));
                }
            }
        }
        if vals.is_empty() {
            "[0.5, 1.0]".to_string()
        } else {
            vals.sort_by(|a, b| a.0.total_cmp(&b.0));
            format!("[{}]", vals.into_iter().map(|(_, s)| s).collect::<Vec<_>>().join(", "))
        }
    };

    Some((detents, inner))
}

/// `showModalBottomSheet(context: context, builder: (context) => W)` in a handler ->
/// `setState(() => bottomSheetOpen = true)`, a `bool bottomSheetOpen = false;` state field,
/// and `BottomSheet(open: bottomSheetOpen, child: W)` placed right after the widget whose
/// handler opens it. `Navigator.pop(context)` / `Navigator.of(context).pop()` inside `W`
/// closes it; the scrim, a swipe down, and back write `false` too.
pub(super) fn bottom_sheets(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let paths = with_paths(code.tree());
    for (n, path) in &paths {
        let Some((callee, args)) = n.call() else { continue };
        if callee.ident() != Some("showModalBottomSheet") {
            continue;
        }
        let Some(builder) = named(args, "builder") else { continue };
        let Some(body_node) = builder_body_node(builder) else { continue };
        let state_var = fresh(&code, "bottomSheetOpen");
        let param = single_param(&code, builder).unwrap_or("context").to_string();
        let (detents_opt, mut sheet_src) =
            if let Some((detents, inner)) = extract_draggable_sheet(&code, body_node) {
                (Some(detents), inner)
            } else {
                (None, code.text(&body_node.range).to_string())
            };
        for pat in [
            format!("Navigator.of({param}).pop()"),
            format!("Navigator.pop({param})"),
            "Navigator.of(context).pop()".to_string(),
            "Navigator.pop(context)".to_string(),
        ] {
            sheet_src = sheet_src.replace(&pat, &format!("setState(() => {state_var} = false)"));
        }
        let mut sheet_parts = vec![format!("open: {state_var}")];
        if let Some(d) = named(args, "isDismissible") {
            sheet_parts.push(format!("dismissible: {}", code.text(&d.range)));
        }
        if let Some(h) = named(args, "showDragHandle") {
            sheet_parts.push(format!("dragIndicator: {}", code.text(&h.range)));
        }
        if let Some(detents) = detents_opt {
            sheet_parts.push(format!("detents: {detents}"));
        }
        sheet_parts.push(format!("child: {sheet_src}"));
        let sheet = format!("BottomSheet({})", sheet_parts.join(", "));

        // Right after the list element whose handler calls `showModalBottomSheet`.
        let (after, has_comma) = after_list_element(&code, path)?;
        let call = match path.last() {
            Some(p) if matches!(&p.kind, Kind::Prefix { op, .. } if op == "await") => {
                p.range.clone()
            }
            _ => n.range.clone(),
        };
        let mut edits = Edits::default();
        edits.replace(call, format!("setState(() => {state_var} = true)"));
        let _ = has_comma;
        edits.replace(after..after, format!("\n{sheet},"));
        let field = state_class_brace(&code, n.range.start)?;
        edits.replace(field..field, format!("\n  bool {state_var} = false;"));
        return edits.apply(src);
    }
    None
}

/// Standalone `DraggableScrollableSheet(snapSizes: [...], builder: (ctx, sc) => W)` ->
/// `BottomSheet(open: true, modal: false, detents: [...], child: W)`.
pub(super) fn draggable_scrollable_sheets(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let mut found: Option<(std::ops::Range<usize>, String)> = None;
    code.tree().walk(&mut |n| {
        if found.is_some() {
            return;
        }
        if let Some((detents, inner)) = extract_draggable_sheet(&code, n) {
            let replacement =
                format!("BottomSheet(open: true, modal: false, detents: {detents}, child: {inner})");
            found = Some((n.range.clone(), replacement));
        }
    });
    let (range, replacement) = found?;
    let mut edits = Edits::default();
    edits.replace(range, replacement);
    edits.apply(src)
}

// ---------------------------------------------------------------------------
// Tabs
// ---------------------------------------------------------------------------

/// `DefaultTabController(length:, initialIndex:, child: ...)` around a
/// `TabBar(tabs: [Tab(text: 'A'), ...])` and a `TabBarView(children: [...])`,
/// or a `TabController` field passed to both as `controller:`, -> an `int`
/// state field and Aether's tabs: the bar is a `TabList` of `Tab(selected:,
/// onPressed:)` and the view a column of `TabPanel(selected:)`s.
pub(super) fn tab_controllers(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let paths = with_paths(code.tree());
    // `late final TabController _tabs = TabController(length: n, vsync: this);`
    let controller = paths.iter().find_map(|(n, path)| {
        let args = call_of(n, "TabController").filter(|_| n.call().is_some())?;
        if !type_args(&code, n).is_empty() {
            return None;
        }
        let decl = decl_of(path)?;
        let Kind::VarDecl(vars) = &decl.kind else { return None };
        let name = vars.iter().find_map(|v| match &v.kind {
            Kind::Variable { name, init: Some(init), .. }
                if init.range.contains(&n.range.start) =>
            {
                Some(name.clone())
            }
            _ => None,
        })?;
        let init = named(args, "initialIndex")
            .map_or("0".to_string(), |a| code.text(&a.range).to_string());
        Some((name, decl.range.clone(), init))
    });
    let (index_var, mut edits, scope): (String, Edits, Option<Range<usize>>) =
        if let Some((name, decl, init)) = &controller {
            let var = format!("{}Index", name.trim_start_matches('_'));
            let mut edits = Edits::default();
            edits.replace(decl.clone(), format!("int {var} = {init};"));
            (var, edits, None)
        } else {
            let (dtc, args) = paths
                .iter()
                .find_map(|(n, _)| call_of(n, "DefaultTabController").map(|a| (*n, a)))?;
            let child = named(args, "child")?;
            let init = named(args, "initialIndex")
                .map_or("0".to_string(), |a| code.text(&a.range).to_string());
            let var = fresh(&code, "tabIndex");
            let field_brace = state_class_brace(&code, dtc.range.start)?;
            let mut edits = Edits::default();
            edits.replace(dtc.range.start..child.range.start, "");
            edits.replace(child.range.end..dtc.range.end, "");
            edits.replace(field_brace..field_brace, format!("\n  int {var} = {init};"));
            (var, edits, Some(child.range.clone()))
        };
    let driven = |args: &[Node], at: usize| match (&controller, &scope) {
        (Some((name, ..)), _) => {
            named(args, "controller").is_some_and(|c| code.text(&c.range) == name)
        }
        (None, Some(r)) => r.contains(&at) && named(args, "controller").is_none(),
        (None, None) => false,
    };
    let mut found = false;
    for (n, _) in &paths {
        let Some((callee, args)) = n.without_const().call() else { continue };
        let (base, ctor) = match &callee.kind {
            Kind::Ident(b) => (b.as_str(), None),
            Kind::Member { target, name, .. } => match target.ident() {
                Some(b) => (b, Some(name.as_str())),
                None => continue,
            },
            _ => continue,
        };
        if base == "TabBar" && matches!(ctor, None | Some("secondary")) {
            if !driven(args, n.range.start) {
                continue;
            }
            let Kind::List(tabs) = &named(args, "tabs")?.without_const().kind else { return None };
            let items: Vec<String> = tabs
                .iter()
                .enumerate()
                .map(|(idx, t)| {
                    let label = t
                        .without_const()
                        .call()
                        .and_then(|(_, targs)| {
                            named(targs, "text")
                                .map(|x| format!("Text({})", code.text(&x.range)))
                                .or_else(|| named(targs, "child").map(|x| code.text(&x.range).to_string()))
                                .or_else(|| named(targs, "icon").map(|x| code.text(&x.range).to_string()))
                        })
                        .unwrap_or_else(|| code.text(&t.range).to_string());
                    format!(
                        "Tab(selected: {index_var} == {idx}, onPressed: () => setState(() => {index_var} = {idx}), child: {label})"
                    )
                })
                .collect();
            edits.replace(n.range.clone(), format!("TabList(children: [{}])", items.join(", ")));
            found = true;
        }
        if base == "TabBarView" && ctor.is_none() {
            if !driven(args, n.range.start) {
                continue;
            }
            let Kind::List(views) = &named(args, "children")?.without_const().kind else {
                return None;
            };
            let items: Vec<String> = views
                .iter()
                .enumerate()
                .map(|(idx, v)| {
                    format!(
                        "TabPanel(selected: {index_var} == {idx}, child: {})",
                        code.text(&v.range)
                    )
                })
                .collect();
            edits.replace(
                n.range.clone(),
                format!(
                    "Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [{}])",
                    items.join(", ")
                ),
            );
            found = true;
        }
    }
    if !found {
        return None;
    }
    let mut out = edits.apply(src)?;
    if let Some((name, ..)) = &controller {
        out = out.replace(&format!("{name}.index"), &index_var);
        out = out.replace(&format!("{name}.dispose();"), "");
        // `_tabs.animateTo(i)` -> `setState(() => tabsIndex = i)`
        let needle = format!("{name}.animateTo(");
        while let Some(p) = out.find(&needle) {
            let rest = &out[p + needle.len()..];
            let Some(end) = rest.find(')') else { break };
            let arg = rest[..end].split(',').next().unwrap_or("0").trim().to_string();
            out.replace_range(
                p..p + needle.len() + end + 1,
                &format!("setState(() => {index_var} = {arg})"),
            );
        }
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Explicit animations
// ---------------------------------------------------------------------------

/// Milliseconds of a `Duration(...)` literal.
fn duration_ms(code: &DartCode, n: &Node) -> Option<i64> {
    super::duration_ms(code.text(&n.range))
}

/// A repeating `AnimationController` in a `State` with a ticker mixin -> the declarative
/// animation each painter argument stands for: `Tween(begin: b, end: e).animate(c)` (also
/// through `CurvedAnimation(parent: c, ...)`) becomes `AnimatedValue(begin: b, end: e,
/// durationMs: d, reverse: r)`, which `lower/vector_canvas.rs` lowers to SVG `<animate>`, and
/// the controller itself becomes `AnimatedClock(durationMs: d, reverse: r)`, its `value` read
/// per frame by an animated `<canvas>`. The controller field, its `dispose()`, its `repeat()` /
/// `forward()` calls, and the ticker mixin go: the runtime owns the clock.
pub(super) fn animation_controllers(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let paths = with_paths(code.tree());
    struct Ctl {
        name: String,
        spec: String,
        decl: Range<usize>,
        /// The controller's starting value (`value:`, else its lower bound, `0.0`).
        initial: String,
    }
    let mut ctls: Vec<Ctl> = Vec::new();
    for (n, path) in &paths {
        let Some(args) = call_of(n, "AnimationController").filter(|_| n.call().is_some()) else {
            continue;
        };
        // `name = AnimationController(...)` as a declaration or an assignment statement.
        let parent = path.last().copied();
        let (name, decl) = match parent.map(|p| &p.kind) {
            Some(Kind::Variable { name, .. }) => {
                (name.clone(), decl_of(path).map(|d| d.range.clone()))
            }
            Some(Kind::Group { tag: "cascade", .. }) => {
                match path.iter().rev().nth(1).map(|p| &p.kind) {
                    Some(Kind::Variable { name, .. }) => {
                        (name.clone(), decl_of(path).map(|d| d.range.clone()))
                    }
                    Some(Kind::Group { tag: "assign", children }) => match children[0].ident() {
                        Some(t) => (
                            t.to_string(),
                            Some(stmt_range(&code, path.iter().rev().nth(1).unwrap())),
                        ),
                        None => continue,
                    },
                    _ => continue,
                }
            }
            Some(Kind::Group { tag: "assign", children }) => match children[0].ident() {
                Some(t) => (t.to_string(), Some(stmt_range(&code, parent.unwrap()))),
                None => continue,
            },
            _ => continue,
        };
        let Some(decl) = decl else { continue };
        let duration_ms =
            named(args, "duration").and_then(|d| duration_ms(&code, d)).unwrap_or(1000);
        let tail = &src[n.range.end..decl.end];
        let mut reverse = tail.contains("reverse: true");
        // `_c.repeat(reverse: true);` elsewhere (e.g. `initState`).
        let repeat_call = format!("{name}.repeat(");
        if let Some(p) = src.find(&repeat_call) {
            let end = src[p..].find(';').map_or(src.len(), |e| p + e);
            reverse |= src[p..end].contains("reverse: true");
        }
        let initial = named(args, "value")
            .or_else(|| named(args, "lowerBound"))
            .map_or("0.0".to_string(), |a| code.text(&a.range).to_string());
        ctls.push(Ctl {
            name,
            spec: format!("durationMs: {duration_ms}, reverse: {reverse}"),
            decl,
            initial,
        });
    }
    if ctls.is_empty() {
        return None;
    }
    let mut edits = Edits::default();
    for ctl in &ctls {
        edits.replace(ctl.decl.clone(), "");
    }
    for ctl in &ctls {
        let name = ctl.name.as_str();
        for (n, path) in &paths {
            if n.ident() != Some(name) || ctl.decl.contains(&n.range.start) {
                continue;
            }
            let parent = path.last().copied();
            // `_c.dispose();`, `_c.repeat(...);`, `_c.forward();`, `_c.stop();`
            if let Some(Kind::Member { name: m, .. }) = parent.map(|p| &p.kind) {
                if matches!(
                    m.as_str(),
                    "dispose" | "repeat" | "forward" | "reverse" | "stop" | "reset"
                ) {
                    let call = path.iter().rev().nth(1).copied().unwrap_or(parent.unwrap());
                    let end = src[call.range.end..]
                        .find(';')
                        .map_or(call.range.end, |e| call.range.end + e + 1);
                    edits.replace(n.range.start..end, "");
                }
                continue;
            }
            // `Tween<T>(begin: b, end: e).animate(_c)` / `.animate(CurvedAnimation(parent: _c,
            // ...))`
            if let Some((tween, targs)) = enclosing_tween_animate(path) {
                let b = named(targs, "begin")
                    .map_or("0".to_string(), |a| code.text(&a.range).to_string());
                let e = named(targs, "end")
                    .map_or("1".to_string(), |a| code.text(&a.range).to_string());
                edits.replace(
                    tween.range.clone(),
                    format!("AnimatedValue(begin: {b}, end: {e}, {})", ctl.spec),
                );
                continue;
            }
            // `_c.value` read by a widget (not a painter, which animates per frame): the
            // value the controller starts at, as a static frame shows it.
            let in_painter = path.iter().any(|p| call_of(p, "CustomPaint").is_some());
            if let Some(member) = parent.filter(|p| {
                matches!(&p.kind, Kind::Member { name: m, .. } if m == "value") && !in_painter
            }) {
                edits.replace(member.range.clone(), ctl.initial.clone());
                continue;
            }
            edits.replace(n.range.clone(), format!("AnimatedClock({})", ctl.spec));
        }
        // `late AnimationController _c;`
        for (n, _) in &paths {
            let Kind::VarDecl(vars) = &n.kind else { continue };
            let declares = vars.iter().any(
                |v| matches!(&v.kind, Kind::Variable { name: v, init: None, .. } if v == name),
            );
            if declares && code.text(&n.range).contains("AnimationController") {
                edits.replace(n.range.clone(), "");
            }
        }
    }
    let mut out = edits.apply(src)?;
    for mixin in [" with SingleTickerProviderStateMixin", " with TickerProviderStateMixin"] {
        out = out.replace(mixin, "");
    }
    Some(out)
}

/// `AnimatedBuilder(animation: a, builder: (context, child) => W, child: C)` (and
/// `ListenableBuilder(listenable: ...)`) rebuilds `W` when `a` ticks; with reactive state the
/// builder is just `W`, with `child` bound to `C`.
pub(super) fn animated_builders(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let nodes = all(code.tree());
    let mut edits = Edits::default();
    let mut changed = false;
    for n in &nodes {
        let Some(args) = call_of(n, "AnimatedBuilder").or_else(|| call_of(n, "ListenableBuilder"))
        else {
            continue;
        };
        let Some(builder) = named(args, "builder") else { continue };
        let Kind::Closure { params, body } = &builder.kind else { continue };
        let param_names: Vec<&str> = code
            .text(params)
            .trim_matches(|c| c == '(' || c == ')')
            .split(',')
            .map(|p| p.split_whitespace().last().unwrap_or(""))
            .collect();
        let child_param = param_names.get(1).copied().filter(|p| !p.is_empty() && *p != "_");
        let child_val = named(args, "child")
            .map_or("const SizedBox.shrink()".to_string(), |c| code.text(&c.range).to_string());
        let ret = match &body.kind {
            Kind::Block(stmts) => match stmts.as_slice() {
                [only] if code.text(&only.range).trim().starts_with("return") => {
                    let t = code.text(&only.range).trim();
                    let e = t["return".len()..].trim().trim_end_matches(';').trim();
                    let start = only.range.start + code.text(&only.range).find(e).unwrap_or(0);
                    (start..start + e.len(), e.to_string())
                }
                // A builder with locals before its `return`: a `Widget` helper method on the
                // enclosing class, which UI-helper inlining expands (locals included).
                _ => {
                    let Some(class_body) = enclosing_class_body(&nodes, n) else { continue };
                    let helper = format!("_aetherAnimatedBuilder{}", n.range.start);
                    let ctx_param =
                        param_names.first().copied().filter(|p| !p.is_empty() && *p != "_");
                    let mut sig = vec![format!("BuildContext {}", ctx_param.unwrap_or("_ctx"))];
                    let mut call = vec!["context".to_string()];
                    if let Some(cp) = child_param {
                        sig.push(format!("Widget {cp}"));
                        call.push(child_val.clone());
                    }
                    edits.replace(n.range.clone(), format!("{helper}({})", call.join(", ")));
                    let close = class_body.range.end - 1;
                    edits.replace(
                        close..close,
                        format!(
                            "\n  Widget {helper}({}) {}\n",
                            sig.join(", "),
                            code.text(&body.range)
                        ),
                    );
                    changed = true;
                    break;
                }
            },
            _ => (body.range.clone(), code.text(&body.range).to_string()),
        };
        // Substitute the `child` parameter inside the returned widget.
        let mut text = ret.1.clone();
        if let Some(cp) = child_param {
            let mut subs: Vec<Range<usize>> = all(body)
                .into_iter()
                .filter(|m| m.ident() == Some(cp) && ret.0.contains(&m.range.start))
                .map(|m| m.range.start - ret.0.start..m.range.end - ret.0.start)
                .collect();
            subs.sort_by_key(|r| std::cmp::Reverse(r.start));
            for r in subs {
                if r.end <= text.len() {
                    text.replace_range(r, &child_val);
                }
            }
        }
        edits.replace(n.range.clone(), text);
        changed = true;
        // One builder per pass (the fixpoint repeats), so nested builders never overlap.
        break;
    }
    if !changed {
        return None;
    }
    edits.apply(src)
}

/// A field holding a tween animation (`_scale = AnimatedValue(begin: b, ...)` after
/// [`animation_controllers`]) read as `_scale.value` by widgets: a static frame shows the
/// animation's start, `b`. When no painter reads the field, its declaration and assignment go.
pub(super) fn animated_value_fields(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let paths = with_paths(code.tree());
    let mut fields: Vec<(String, String, Range<usize>)> = Vec::new();
    for (n, path) in &paths {
        let Some(args) = call_of(n, "AnimatedValue") else { continue };
        let begin =
            named(args, "begin").map_or("0.0".to_string(), |b| code.text(&b.range).to_string());
        match path.last().map(|p| &p.kind) {
            Some(Kind::Group { tag: "assign", children }) => {
                if let Some(t) = children[0].ident() {
                    fields.push((t.to_string(), begin, stmt_range(&code, path.last().unwrap())));
                }
            }
            Some(Kind::Variable { name, .. }) => {
                if let Some(d) = decl_of(path) {
                    fields.push((name.clone(), begin, d.range.clone()));
                }
            }
            _ => {}
        }
    }
    if fields.is_empty() {
        return None;
    }
    let mut edits = Edits::default();
    let mut changed = false;
    for (field, begin, assign) in &fields {
        let mut painter_reads = false;
        for (n, path) in &paths {
            if n.ident() != Some(field.as_str()) || assign.contains(&n.range.start) {
                continue;
            }
            let in_painter = path.iter().any(|p| call_of(p, "CustomPaint").is_some());
            match path.last().copied() {
                Some(m)
                    if matches!(&m.kind, Kind::Member { name, .. } if name == "value")
                        && !in_painter =>
                {
                    edits.replace(m.range.clone(), format!("({begin})"));
                    changed = true;
                }
                _ if matches!(path.last().map(|p| &p.kind), Some(Kind::Variable { .. })) => {}
                _ => painter_reads = true,
            }
        }
        if !painter_reads {
            edits.replace(assign.clone(), "");
            for (n, _) in &paths {
                let Kind::VarDecl(vars) = &n.kind else { continue };
                if vars.iter().any(
                    |v| matches!(&v.kind, Kind::Variable { name, init: None, .. } if name == field),
                ) {
                    edits.replace(n.range.clone(), "");
                }
            }
            changed = true;
        }
    }
    if !changed {
        return None;
    }
    edits.apply(src)
}

/// The body block of the innermost class containing `n`.
fn enclosing_class_body<'a>(nodes: &[&'a Node], n: &Node) -> Option<&'a Node> {
    nodes
        .iter()
        .filter_map(|c| match &c.kind {
            Kind::Class { body, .. }
                if body.range.start < n.range.start && n.range.end <= body.range.end =>
            {
                Some(body.as_ref())
            }
            _ => None,
        })
        .min_by_key(|b| b.range.len())
}

/// The statement `n` is, with its `;`.
fn stmt_range(code: &DartCode, n: &Node) -> Range<usize> {
    let end =
        if code.as_str()[n.range.end..].starts_with(';') { n.range.end + 1 } else { n.range.end };
    n.range.start..end
}

/// For a controller read at the end of `path` that is `Tween(...).animate(<c>)` or
/// `Tween(...).animate(CurvedAnimation(parent: <c>, ...))`: the whole `Tween(...).animate(...)`
/// call and the `Tween` arguments.
fn enclosing_tween_animate<'a>(path: &[&'a Node]) -> Option<(&'a Node, &'a [Node])> {
    let i = path.len().checked_sub(1)?;
    // Through `CurvedAnimation(parent: c, ...)`.
    let animate = match &path[i].kind {
        Kind::Named { name, .. } if name == "parent" => {
            let curved = path.get(i.checked_sub(1)?)?;
            call_of(curved, "CurvedAnimation")?;
            path.get(i.checked_sub(2)?)?
        }
        _ => path[i],
    };
    let (callee, _) = animate.call()?;
    let Kind::Member { target, name, .. } = &callee.kind else { return None };
    if name != "animate" {
        return None;
    }
    let targs = call_of(target, "Tween")?;
    Some((animate, targs))
}

/// A pointer-scrubbed animated painter: a `GestureDetector` whose pan handlers only write a
/// `_scrubX` field read by a `CustomPaint(painter: ...(AnimatedClock(...), scrubX: _scrubX))`
/// child -> the `CustomPaint` alone, its painter reading `AnimatedPointer(axis: 'x')` (`'xy'`
/// for `d.localPosition`). Run after [`animation_controllers`].
pub(super) fn pointer_scrub(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let nodes = all(code.tree());
    let mut edits = Edits::default();
    for n in &nodes {
        let Some(args) = call_of(n, "GestureDetector").filter(|_| n.call().is_some()) else {
            continue;
        };
        let Some(child) = named(args, "child") else { continue };
        let child_text = code.text(&child.range);
        if !child_text.trim_start().trim_start_matches("const ").starts_with("CustomPaint(")
            || !child_text.contains("AnimatedClock(")
        {
            continue;
        }
        let mut var: Option<(String, &str)> = None;
        let mut ok = true;
        for a in args {
            let Kind::Named { name, value } = &a.kind else { continue };
            let text = code.text(&value.range);
            match name.as_str() {
                "onPanDown"
                | "onPanStart"
                | "onPanUpdate"
                | "onTapDown"
                | "onHorizontalDragUpdate" => {
                    let Some((v, rhs)) = assigned(text) else {
                        ok = false;
                        continue;
                    };
                    let axis = if rhs.ends_with("localPosition.dx") {
                        "x"
                    } else if rhs.ends_with("localPosition") {
                        "xy"
                    } else {
                        ok = false;
                        continue;
                    };
                    var = Some((v, axis));
                }
                "onPanEnd" | "onPanCancel" | "onTapUp" | "onTapCancel" | "onHorizontalDragEnd" => {
                    if !assigned(text).is_some_and(|(_, rhs)| rhs == "null") {
                        ok = false;
                    }
                }
                "child" | "key" | "behavior" => {}
                _ => ok = false,
            }
        }
        let (Some((v, axis)), true) = (var, ok) else { continue };
        // Every read of `v` in the child (not a `v:` label).
        let child_code = DartCode::new(child_text);
        let mut child_edits = Edits::default();
        child_code.tree().walk(&mut |c| {
            if c.ident() == Some(v.as_str()) {
                child_edits.replace(c.range.clone(), format!("AnimatedPointer(axis: '{axis}')"));
            }
        });
        let replaced = child_edits.apply(child_text).unwrap_or_else(|| child_text.to_string());
        edits.replace(n.range.clone(), replaced);
        // The `double? v;` / `Offset? v;` state field only the gestures wrote.
        for d in &nodes {
            let Kind::VarDecl(vars) = &d.kind else { continue };
            let only_v = vars.len() == 1
                && matches!(&vars[0].kind, Kind::Variable { name, init: None, .. } if *name == v);
            if only_v && code.text(&d.range).contains('?') {
                edits.replace(d.range.clone(), "");
            }
        }
    }
    edits.apply(src)
}

/// `(d) => setState(() => v = rhs)` / `(d) { setState(() { v = rhs; }); }` -> `(v, rhs)`.
fn assigned(handler: &str) -> Option<(String, String)> {
    let p = handler.find("setState(")?;
    let body = &handler[p + "setState(".len()..];
    let eq = body.find(" = ")?;
    let lhs =
        body[..eq].rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next()?.to_string();
    let rhs: String =
        body[eq + 3..].chars().take_while(|c| !matches!(c, ';' | ')' | '}')).collect();
    Some((lhs, rhs.trim().to_string()))
}

// ---------------------------------------------------------------------------
// Media controllers
// ---------------------------------------------------------------------------

/// `package:video_player`: a stock `VideoPlayerController.networkUrl(Uri.parse(url))` shown by
/// `VideoPlayer(c)` -> a `final c = VideoViewController();` field and
/// `VideoView(url: url, controller: c, showControls: false, loop:, muted:, autoplay:)`, so
/// `c.play()` / `pause()` / `seekTo(...)` / `setPlaybackSpeed(...)` drive the native player
/// (stock `VideoPlayer` draws no controls).
///
/// The controller is created in its field's initializer, or assigned in `initState` to a
/// `late VideoPlayerController c;` field, and configured by cascades on it or by statements in
/// `initState`: `initialize()` (with any `.then(...)`: the native player loads itself),
/// `setLooping(b)`, `setVolume(0)`, `play()`. `c.value.isPlaying` reads a `bool` field the
/// player's `onPlay` / `onPause` / `onEnded` keep current; `c.value.isInitialized` is `true`.
/// A controller configured or read any other way is left alone.
pub(super) fn stock_video_players(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let nodes = all(code.tree());
    struct Player {
        name: String,
        url: String,
        flags: Vec<(&'static str, &'static str)>,
        decl: Range<usize>,
    }
    // A configuring call (`setLooping(true)`, `initialize().then(...)`), whitespace removed.
    fn configure(call: &str, name: &str, flags: &mut Vec<(&'static str, &'static str)>) -> bool {
        if call.starts_with("initialize()") {
            if call.contains(&format!("{name}.play()")) || call.contains("..play()") {
                flags.push(("autoplay", "true"));
            }
            return true;
        }
        match call {
            "setLooping(true)" => flags.push(("loop", "true")),
            "setLooping(false)" => {}
            "setVolume(0)" | "setVolume(0.0)" => flags.push(("muted", "true")),
            "play()" => flags.push(("autoplay", "true")),
            _ => return false,
        }
        true
    }
    let squash = |r: &Range<usize>| -> String {
        code.text(r).chars().filter(|c| !c.is_whitespace()).collect()
    };
    // `VideoPlayerController.networkUrl(Uri.parse(u))[..cascades]` -> (url, flags).
    let controller_init =
        |init: &Node, name: &str| -> Option<(String, Vec<(&'static str, &'static str)>)> {
            let (ctor, sections): (&Node, &[Node]) = match &init.kind {
                Kind::Group { tag: "cascade", children } if !children.is_empty() => {
                    (&children[0], &children[1..])
                }
                _ => (init, &[]),
            };
            let (callee, args) = ctor.call()?;
            if callee.qualified() != Some(("VideoPlayerController", "networkUrl")) {
                return None;
            }
            let url = uri_parse_arg(&code, args)?.to_string();
            let mut flags = Vec::new();
            for s in sections {
                if !configure(&squash(&s.range), name, &mut flags) {
                    return None;
                }
            }
            Some((url, flags))
        };

    let mut players: Vec<Player> = Vec::new();
    let mut late_fields: Vec<(String, Range<usize>)> = Vec::new();
    let mut edits = Edits::default();
    for n in &nodes {
        let Kind::VarDecl(vars) = &n.kind else { continue };
        let [var] = vars.as_slice() else { continue };
        let Kind::Variable { name, init, .. } = &var.kind else { continue };
        match init {
            Some(init) => {
                if let Some((url, flags)) = controller_init(init, name) {
                    players.push(Player { name: name.clone(), url, flags, decl: n.range.clone() });
                }
            }
            None if code.text(&n.range).contains("VideoPlayerController") => {
                late_fields.push((name.clone(), n.range.clone()));
            }
            None => {}
        }
    }
    // `initState` statements: an assignment creating a `late` field's controller, and calls
    // configuring a controller.
    let mut removed: Vec<Range<usize>> = Vec::new();
    for n in &nodes {
        let Kind::Function { name: fname, body, .. } = &n.kind else { continue };
        if fname != "initState" {
            continue;
        }
        let Kind::Block(stmts) = &body.kind else { continue };
        for stmt in stmts {
            let expr = match &stmt.kind {
                Kind::Group { tag: "expr", children } if children.len() == 1 => &children[0],
                _ => stmt,
            };
            if let Kind::Group { tag: "assign", children } = &expr.kind {
                let [lhs, rhs] = children.as_slice() else { continue };
                let Some(target) = lhs.ident() else { continue };
                let Some((_, decl)) = late_fields.iter().find(|(f, _)| f == target) else {
                    continue;
                };
                if let Some((url, flags)) = controller_init(rhs, target) {
                    players.push(Player {
                        name: target.to_string(),
                        url,
                        flags,
                        decl: decl.clone(),
                    });
                    removed.push(stmt.range.clone());
                }
                continue;
            }
            let text = squash(&stmt.range);
            let Some(p) = players.iter_mut().find(|p| text.starts_with(&format!("{}.", p.name)))
            else {
                continue;
            };
            let call = text[p.name.len() + 1..].trim_end_matches(';').to_string();
            let name = p.name.clone();
            if configure(&call, &name, &mut p.flags) {
                removed.push(stmt.range.clone());
            }
        }
    }
    if players.is_empty() {
        return None;
    }
    // `c.value.isPlaying` / `c.value.isInitialized`; any other `c.value` is not ours to rewrite.
    let mut tracks_playing = std::collections::HashSet::new();
    for n in &nodes {
        let Kind::Member { target, name: prop, .. } = &n.kind else { continue };
        let Kind::Member { target: ctrl, name: value, .. } = &target.kind else { continue };
        let Some(p) = ctrl.ident().and_then(|c| players.iter().find(|p| p.name == c)) else {
            continue;
        };
        if value != "value" {
            continue;
        }
        match prop.as_str() {
            "isPlaying" => {
                edits.replace(n.range.clone(), format!("{}IsPlaying", p.name));
                tracks_playing.insert(p.name.clone());
            }
            "isInitialized" => edits.replace(n.range.clone(), "true".to_string()),
            _ => return None,
        }
    }
    for p in &players {
        let playing = if tracks_playing.contains(&p.name) {
            format!(" bool {}IsPlaying = false;", p.name)
        } else {
            String::new()
        };
        edits
            .replace(p.decl.clone(), format!("final {} = VideoViewController();{playing}", p.name));
    }
    for r in removed {
        // The statement and its `;`.
        let end =
            if code.text(&(r.end..(r.end + 1).min(src.len()))) == ";" { r.end + 1 } else { r.end };
        edits.replace(r.start..end, String::new());
    }
    let mut shown = std::collections::HashSet::new();
    for n in &nodes {
        let Some(args) = call_of(n, "VideoPlayer") else { continue };
        let Some(target) = positional(args).first().and_then(|a| a.ident()) else { continue };
        let Some(p) = players.iter().find(|p| p.name == target) else { continue };
        let mut out = Vec::new();
        if let Some(k) = named(args, "key") {
            out.push(format!("key: {}", code.text(&k.range)));
        }
        out.push(format!("url: {}", p.url));
        out.push(format!("controller: {}", p.name));
        out.push("showControls: false".to_string());
        let mut seen = std::collections::HashSet::new();
        out.extend(
            p.flags.iter().filter(|(k, _)| seen.insert(*k)).map(|(k, v)| format!("{k}: {v}")),
        );
        if tracks_playing.contains(&p.name) {
            for (event, playing) in [("onPlay", true), ("onPause", false), ("onEnded", false)] {
                out.push(format!("{event}: () => setState(() => {}IsPlaying = {playing})", p.name));
            }
        }
        edits.replace(n.range.clone(), format!("VideoView({})", out.join(", ")));
        shown.insert(p.name.clone());
    }
    // A controller no `VideoPlayer` shows is not ours to rewrite.
    if players.iter().any(|p| !shown.contains(&p.name)) {
        return None;
    }
    edits.apply(src)
}

/// Calls on a `VideoViewController` / `AudioViewController` field (lowered to `useVideo` /
/// `useAudio`, see `lower/state_class.rs`) in the playback control's spelling:
/// `enterPictureInPicture()` -> `enterPip()`, `seekTo(Duration(seconds: s))` -> `seek(s)`,
/// `setPlaybackSpeed(r)` -> `setPlaybackRate(r)`.
pub(super) fn media_controllers(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let nodes = all(code.tree());
    let names: Vec<String> = nodes
        .iter()
        .flat_map(|n| {
            let Kind::VarDecl(vars) = &n.kind else { return Vec::new() };
            vars.iter()
                .filter_map(|v| match &v.kind {
                    Kind::Variable { name, init: Some(init), .. }
                        if call_of(init, "VideoViewController").is_some()
                            || call_of(init, "AudioViewController").is_some() =>
                    {
                        Some(name.clone())
                    }
                    _ => None,
                })
                .collect()
        })
        .collect();
    if names.is_empty() {
        return None;
    }
    let mut edits = Edits::default();
    for n in &nodes {
        let Some((callee, args)) = n.call() else { continue };
        let Kind::Member { target, name, null_safe: false } = &callee.kind else { continue };
        let Some(t) = target.ident().filter(|t| names.iter().any(|x| x == t)) else { continue };
        match name.as_str() {
            "enterPictureInPicture" if args.is_empty() => {
                edits.replace(n.range.clone(), format!("{t}.enterPip()"))
            }
            "setPlaybackSpeed" => {
                let inner = code.text(&(callee.range.end + 1..n.range.end));
                edits.replace(n.range.clone(), format!("{t}.setPlaybackRate({inner}"));
            }
            "seekTo" => {
                let arg = code.text(&(callee.range.end + 1..n.range.end - 1)).trim().to_string();
                let secs = super::duration_ms(&arg)
                    .map(|ms| format_number(ms as f64 / 1000.0))
                    .unwrap_or(arg);
                edits.replace(n.range.clone(), format!("{t}.seek({secs})"));
            }
            _ => {}
        }
    }
    edits.apply(src)
}

fn format_number(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

// ---------------------------------------------------------------------------
// Query resources and optimistic entity saves
// ---------------------------------------------------------------------------

/// `u` of a `Uri.parse(u)` first argument.
fn uri_parse_arg<'a>(code: &'a DartCode, args: &[Node]) -> Option<&'a str> {
    let (callee, inner) = args.first()?.call()?;
    if callee.qualified() != Some(("Uri", "parse")) {
        return None;
    }
    positional(inner).first().map(|u| code.text(&u.range))
}

/// `http.get(Uri.parse(url))` where `url` is a `@QueryResource(url: ...)` field's URL ->
/// `<field>.refetch()`, as `@EntitySet` already is: fetching the resource's URL again is
/// what refetching it means.
pub(super) fn query_refetch(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let paths = with_paths(code.tree());
    let nodes: Vec<&Node> = paths.iter().map(|(n, _)| *n).collect();
    let mut queries: Vec<(String, String)> = Vec::new();
    for (k, n) in nodes.iter().enumerate() {
        let Kind::Annotation { name, args } = &n.kind else { continue };
        if !(name == "QueryResource" || name == "Query") || !code.text(&n.range).contains('(') {
            continue;
        }
        let Some(url) = named(args, "url") else { continue };
        let field = nodes[k + 1..].iter().find_map(|d| match &d.kind {
            Kind::Variable { name, .. } if d.range.start >= n.range.end => Some(name.clone()),
            _ => None,
        });
        let Some(field) = field else { continue };
        queries.push((code.text(&url.range).to_string(), field));
    }
    if queries.is_empty() {
        return None;
    }
    let mut edits = Edits::default();
    for (n, path) in &paths {
        let Some((callee, args)) = n.call() else { continue };
        if callee.qualified() != Some(("http", "get")) {
            continue;
        }
        let Some(url) = uri_parse_arg(&code, args) else { continue };
        let Some((_, field)) = queries.iter().find(|(u, _)| u == url) else { continue };
        let target = match path.last() {
            Some(p) if matches!(&p.kind, Kind::Prefix { op, .. } if op == "await") => {
                p.range.clone()
            }
            _ => n.range.clone(),
        };
        edits.replace(target, format!("{field}.refetch()"));
    }
    edits.apply(src)
}

/// Rewrites the hand-written optimistic-update idiom on an `@Entity` field:
///
/// ```dart
/// final previous = product;
/// setState(() { product = {...product, 'price': p}; ... });
/// try { await http.post(Uri.parse(url)); ... } catch (e) { setState(() { product = previous; ... }); }
/// ```
///
/// into `updateProduct({'price': p}, rollbackId: ...)` plus
/// `Aether.dispatchAction(url, rollbackOnError: true, rollbackId: ...).then(...).catchError(...)`.
pub(super) fn optimistic_entity_saves(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let paths = with_paths(code.tree());
    let nodes: Vec<&Node> = paths.iter().map(|(n, _)| *n).collect();
    let entities = super::classes::entity_updater_names(&code, &nodes);
    if entities.is_empty() {
        return None;
    }
    for (n, path) in &paths {
        // `final <prev> = <field>;` directly in a block.
        let Kind::VarDecl(vars) = &n.kind else { continue };
        let [v] = vars.as_slice() else { continue };
        let Kind::Variable { name: prev, init: Some(init), .. } = &v.kind else { continue };
        if !code.text(&n.range).starts_with("final") {
            continue;
        }
        let Some(field) = init.ident() else { continue };
        let Some((_, updater)) = entities.iter().find(|(f, _)| f == field) else { continue };
        let Some(block) = path.last().filter(|b| matches!(b.kind, Kind::Block(_))) else {
            continue;
        };
        if let Some(out) = rewrite_optimistic_body(&code, &paths, n, block, prev, field, updater) {
            return Some(out);
        }
    }
    None
}

fn rewrite_optimistic_body(
    code: &DartCode,
    paths: &[(&Node, Vec<&Node>)],
    decl: &Node,
    block: &Node,
    prev: &str,
    field: &str,
    updater: &str,
) -> Option<String> {
    let src = code.as_str();
    let rollback_id = format!("{field}_save");
    let Kind::Block(stmts) = &block.kind else { return None };
    let after_decl: Vec<&Node> = stmts.iter().filter(|s| s.range.start >= decl.range.end).collect();
    // 1. The patch `field = {...field, entries}` inside the first `setState` after the
    // declaration.
    let set_state = *after_decl.iter().find(|s| call_of(s, "setState").is_some())?;
    let patch = paths.iter().map(|(n, _)| *n).find(|n| {
        n.range.start >= set_state.range.start
            && n.range.end <= block.range.end
            && matches!(&n.kind, Kind::Group { tag: "assign", children }
                if children[0].ident() == Some(field)
                    && matches!(&children[1].kind, Kind::Group { tag: "map", children: m }
                        if matches!(m.first().map(|f| &f.kind), Some(Kind::Prefix { op, operand }) if op == "..." && operand.ident() == Some(field))))
    })?;
    let Kind::Group { children, .. } = &patch.kind else { return None };
    let Kind::Group { children: entries, .. } = &children[1].kind else { return None };
    let entries = match (entries.get(1), entries.last()) {
        (Some(a), Some(b)) => code.text(&(a.range.start..b.range.end)).to_string(),
        _ => String::new(),
    };
    let patch_end =
        if src[patch.range.end..].starts_with(';') { patch.range.end + 1 } else { patch.range.end };

    // 2. `try { await http.post(Uri.parse(url)); REST } catch (e) { CATCH }`
    let try_stmt = *after_decl.iter().find(|s| {
        s.range.start >= patch_end && matches!(&s.kind, Kind::Group { tag: "try", .. })
    })?;
    let Kind::Group { children: parts, .. } = &try_stmt.kind else { return None };
    let try_block = parts.first().filter(|b| matches!(b.kind, Kind::Block(_)))?;
    let Kind::Block(try_stmts) = &try_block.kind else { return None };
    let first = try_stmts.first()?;
    let post = match &first.kind {
        Kind::Prefix { op, operand } if op == "await" => operand.as_ref(),
        _ => first,
    };
    let (callee, args) = post.call()?;
    if callee.qualified() != Some(("http", "post")) {
        return None;
    }
    let url = uri_parse_arg(code, args)?;
    let payload =
        named(args, "body").map(|b| format!("{}, ", code.text(&b.range))).unwrap_or_default();
    let mut rest_start = first.range.end;
    if src[rest_start..].starts_with(';') {
        rest_start += 1;
    }
    let try_inner_end = try_block.range.end - 1;
    let rest = if rest_start < try_inner_end { src[rest_start..try_inner_end].trim() } else { "" };
    // `catch (e) { ... }`
    let after_try = src[try_block.range.end..].trim_start();
    let catch_rest = after_try.strip_prefix("catch")?.trim_start().strip_prefix('(')?;
    let err: String = catch_rest
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let catch_block = parts.iter().skip(1).find(|b| matches!(b.kind, Kind::Block(_)))?;
    let catch_inner = src[catch_block.range.start + 1..catch_block.range.end - 1].trim();
    let mut catch_body = strip_restore_statements(catch_inner, field, prev);
    catch_body = catch_body
        .replace(&format!("${{{err}}}"), &format!("${{{err}.message}}"))
        .replace(&format!("{err}.toString()"), &format!("{err}.message"));
    catch_body = replace_bare_interpolation(&catch_body, &err);

    // 3. Assemble the rewritten body.
    let body_open = block.range.start + 1;
    let mut out = String::new();
    out.push_str(&src[body_open..decl.range.start]);
    let before_set_state = &src[decl.range.end..set_state.range.start];
    out.push_str(before_set_state.trim_start_matches(['\r', '\n']));
    out.push_str(&format!("{updater}({{{entries}}}, rollbackId: '{rollback_id}');\n"));
    out.push_str(&src[set_state.range.start..patch.range.start]);
    out.push_str(&src[patch_end..try_stmt.range.start]);
    out.push_str(&format!(
        "Aether.dispatchAction({url}, {payload}rollbackOnError: true, rollbackId: '{rollback_id}').then(() {{{rest}}}).catchError(({err}) {{{catch_body}}});"
    ));
    out.push_str(&src[catch_block.range.end..block.range.end - 1]);

    // Drop `async` before the closure body.
    let head = &src[..block.range.start];
    let head_end = head.trim_end().strip_suffix("async").map_or(block.range.start, |h| h.len());
    let mut result = String::new();
    result.push_str(&src[..head_end]);
    result.push('{');
    result.push_str(&out);
    result.push_str(&src[block.range.end - 1..]);
    Some(result)
}

/// Removes `field = prev;` restores (and `setState(() => field = prev);` statements) from a
/// catch block; the runtime rolls the optimistic patch back.
fn strip_restore_statements(body: &str, field: &str, prev: &str) -> String {
    let code = DartCode::new(body);
    let mut edits = Edits::default();
    for (n, path) in with_paths(code.tree()) {
        let Kind::Group { tag: "assign", children } = &n.kind else { continue };
        if children[0].ident() != Some(field) || children[1].ident() != Some(prev) {
            continue;
        }
        // Arrow-form `setState(() => field = prev);`
        let set_state = path
            .iter()
            .rev()
            .nth(1)
            .copied()
            .filter(|s| super::classes::arrow_set_state(s).is_some());
        let target = set_state.unwrap_or(n);
        let end = if body[target.range.end..].starts_with(';') {
            target.range.end + 1
        } else {
            target.range.end
        };
        if set_state.is_some() || end > target.range.end {
            edits.replace(target.range.start..end, "");
        }
    }
    edits.apply(body).unwrap_or_else(|| body.to_string())
}

/// Replaces `$err` (not followed by an identifier character) with `${err.message}`.
fn replace_bare_interpolation(body: &str, err: &str) -> String {
    let needle = format!("${err}");
    let mut out = String::new();
    let mut rest = body;
    while let Some(idx) = rest.find(&needle) {
        let after = &rest[idx + needle.len()..];
        out.push_str(&rest[..idx]);
        if after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
            out.push_str(&needle);
        } else {
            out.push_str(&format!("${{{err}.message}}"));
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_controller_calls_take_the_playback_spelling() {
        let out = media_controllers(
            "final _player = VideoViewController();\nvoid f() { _player.enterPictureInPicture(); _player.seekTo(const Duration(seconds: 30)); }",
        )
        .unwrap();
        assert!(out.contains("_player.enterPip()"), "{out}");
        assert!(out.contains("_player.seek(30)"), "{out}");
    }

    #[test]
    fn repeating_controllers_become_declarative_animations() {
        let src = "class _S extends State<W> with TickerProviderStateMixin {
  late final AnimationController _pulse = AnimationController(vsync: this, duration: const Duration(milliseconds: 750))..repeat(reverse: true);
  late final AnimationController _wave = AnimationController(vsync: this, duration: const Duration(seconds: 2))..repeat();
  @override
  void dispose() { _pulse.dispose(); _wave.dispose(); super.dispose(); }
  Widget build(BuildContext context) => Column(children: [
    CustomPaint(painter: _Pulse(radius: Tween<double>(begin: 8, end: 22).animate(_pulse))),
    CustomPaint(painter: _Wave(_wave)),
  ]);
}";
        let out = animation_controllers(src).unwrap();
        assert!(!out.contains("AnimationController"), "{out}");
        assert!(!out.contains("TickerProviderStateMixin"), "{out}");
        assert!(
            out.contains(
                "_Pulse(radius: AnimatedValue(begin: 8, end: 22, durationMs: 750, reverse: true))"
            ),
            "{out}"
        );
        assert!(out.contains("_Wave(AnimatedClock(durationMs: 2000, reverse: false))"), "{out}");
        assert!(out.contains("void dispose() {   super.dispose(); }"), "{out}");
    }

    #[test]
    fn a_pan_scrubbed_animated_painter_reads_the_canvas_pointer() {
        let src = "GestureDetector(
  onPanDown: (d) => setState(() => _scrubX = d.localPosition.dx),
  onPanUpdate: (d) => setState(() => _scrubX = d.localPosition.dx),
  onPanEnd: (_) => setState(() => _scrubX = null),
  child: CustomPaint(painter: _Wave(AnimatedClock(durationMs: 1000, reverse: false), _scrubX: _scrubX)),
)";
        let out = pointer_scrub(src).unwrap();
        assert_eq!(
            out,
            "CustomPaint(painter: _Wave(AnimatedClock(durationMs: 1000, reverse: false), _scrubX: AnimatedPointer(axis: 'x')))"
        );
    }

    #[test]
    fn modal_bottom_sheet_becomes_state_and_a_sheet_node() {
        let src = "class _S extends State<W> {
  Widget build(BuildContext context) {
    return Column(children: [
      ElevatedButton(
        onPressed: () => showModalBottomSheet(context: context, builder: (ctx) => Column(children: [Text('Filters'), TextButton(onPressed: () => Navigator.pop(ctx), child: Text('Apply'))])),
        child: Text('Open'),
      ),
      Text('After'),
    ]);
  }
}";
        let out = bottom_sheets(src).unwrap();
        assert!(out.contains("bool bottomSheetOpen = false;"), "{out}");
        assert!(out.contains("onPressed: () => setState(() => bottomSheetOpen = true)"), "{out}");
        assert!(out.contains("BottomSheet(open: bottomSheetOpen, child: Column("), "{out}");
        assert!(
            out.contains("TextButton(onPressed: () => setState(() => bottomSheetOpen = false)"),
            "{out}"
        );
        assert!(out.find("BottomSheet(").unwrap() < out.find("Text('After')").unwrap(), "{out}");
    }

    #[test]
    fn default_tab_controller_becomes_tab_list_and_panels() {
        let src = "class _S extends State<W> {
  Widget build(BuildContext context) {
    return DefaultTabController(
      length: 2,
      child: Column(children: [
        const TabBar(tabs: [Tab(text: 'Overview'), Tab(text: 'Specs')]),
        SizedBox(height: 200, child: TabBarView(children: [Text('A'), Text('B')])),
      ]),
    );
  }
}";
        let out = tab_controllers(src).unwrap();
        assert!(out.contains("int tabIndex = 0;"), "{out}");
        assert!(!out.contains("DefaultTabController"), "{out}");
        assert!(out.contains("TabList(children: [Tab(selected: tabIndex == 0, onPressed: () => setState(() => tabIndex = 0), child: Text('Overview'))"), "{out}");
        assert!(out.contains("TabPanel(selected: tabIndex == 1, child: Text('B'))"), "{out}");
    }

    #[test]
    fn tab_controller_field_becomes_an_index_field() {
        let src = "class _S extends State<W> with SingleTickerProviderStateMixin {
  late final TabController _tabs = TabController(length: 2, vsync: this);
  void dispose() { _tabs.dispose(); super.dispose(); }
  Widget build(BuildContext context) {
    return Column(children: [
      TabBar(controller: _tabs, tabs: const [Tab(text: 'A'), Tab(text: 'B')]),
      TextButton(onPressed: () => _tabs.animateTo(1), child: Text('Next')),
      TabBarView(controller: _tabs, children: [Text('a'), Text('b')]),
    ]);
  }
}";
        let out = tab_controllers(src).unwrap();
        assert!(out.contains("int tabsIndex = 0;"), "{out}");
        assert!(out.contains("onPressed: () => setState(() => tabsIndex = 1)"), "{out}");
        assert!(out.contains("Tab(selected: tabsIndex == 1"), "{out}");
        assert!(!out.contains("TabController("), "{out}");
    }

    #[test]
    fn stock_video_player_becomes_a_controlled_video_view() {
        let src = "class _S extends State<W> {
  late final VideoPlayerController _clip =
      VideoPlayerController.networkUrl(Uri.parse('https://example.com/a.mp4'))
        ..initialize()
        ..setLooping(true);

  Widget build(BuildContext context) {
    return Column(children: [
      AspectRatio(aspectRatio: 16 / 9, child: VideoPlayer(_clip, key: const ValueKey('v'))),
      FilledButton(onPressed: () => _clip.play(), child: const Text('Play')),
    ]);
  }
}";
        let out = stock_video_players(src).unwrap();
        assert!(out.contains("final _clip = VideoViewController();"), "{out}");
        assert!(
            out.contains(
                "VideoView(key: const ValueKey('v'), url: 'https://example.com/a.mp4', controller: _clip, showControls: false, loop: true)"
            ),
            "{out}"
        );
        assert!(out.contains("_clip.play()"), "{out}");
        assert!(!out.contains("VideoPlayerController"), "{out}");

        // An unsupported cascade (or a controller nothing shows) is left alone.
        let other = "class _S extends State<W> {
  final _c = VideoPlayerController.networkUrl(Uri.parse('u'))..addListener(_tick);
  Widget build(BuildContext context) => VideoPlayer(_c);
}";
        assert_eq!(stock_video_players(other), None);
    }

    /// The `package:video_player` README form: a `late` controller created and initialized in
    /// `initState`, a play / pause toggle reading `value.isPlaying`.
    #[test]
    fn stock_video_player_created_in_init_state_tracks_is_playing() {
        let src = "class _S extends State<W> {
  late VideoPlayerController _controller;

  @override
  void initState() {
    super.initState();
    _controller = VideoPlayerController.networkUrl(Uri.parse('https://example.com/b.mp4'))
      ..initialize().then((_) {
        setState(() {});
      });
    _controller.setLooping(true);
  }

  Widget build(BuildContext context) {
    return Column(children: [
      _controller.value.isInitialized ? VideoPlayer(_controller) : const SizedBox(),
      IconButton(
        onPressed: () => setState(() {
          _controller.value.isPlaying ? _controller.pause() : _controller.play();
        }),
        icon: Icon(_controller.value.isPlaying ? Icons.pause : Icons.play_arrow),
      ),
    ]);
  }
}";
        let out = stock_video_players(src).unwrap();
        assert!(
            out.contains(
                "final _controller = VideoViewController(); bool _controllerIsPlaying = false;"
            ),
            "{out}"
        );
        assert!(!out.contains("VideoPlayerController"), "{out}");
        assert!(!out.contains("initialize()"), "{out}");
        assert!(!out.contains("setLooping"), "{out}");
        assert!(out.contains("super.initState();"), "{out}");
        assert!(out.contains("true ? VideoView("), "{out}");
        assert!(out.contains("showControls: false, loop: true, onPlay: () => setState(() => _controllerIsPlaying = true), onPause: () => setState(() => _controllerIsPlaying = false), onEnded: () => setState(() => _controllerIsPlaying = false))"), "{out}");
        assert!(
            out.contains("_controllerIsPlaying ? _controller.pause() : _controller.play()"),
            "{out}"
        );
        assert!(out.contains("Icon(_controllerIsPlaying ? Icons.pause"), "{out}");

        // A `value` read the native player has no counterpart for is left alone.
        let other = "class _S extends State<W> {
  final _c = VideoPlayerController.networkUrl(Uri.parse('u'));
  Widget build(BuildContext context) =>
      AspectRatio(aspectRatio: _c.value.aspectRatio, child: VideoPlayer(_c));
}";
        assert_eq!(stock_video_players(other), None);
    }
}

// ---------------------------------------------------------------------------
// One-shot code scans
// ---------------------------------------------------------------------------

/// The value `n` pops when it is `Navigator.pop(ctx, v)` or `Navigator.of(ctx).pop(v)`.
fn popped_value<'a>(code: &'a DartCode, n: &Node) -> Option<&'a str> {
    let (callee, args) = n.call()?;
    let Kind::Member { target, name, .. } = &callee.kind else { return None };
    if name != "pop" {
        return None;
    }
    let value = if target.ident() == Some("Navigator") {
        args.get(1)?
    } else {
        let (inner, _) = target.call()?;
        if inner.qualified() != Some(("Navigator", "of")) {
            return None;
        }
        args.first()?
    };
    Some(code.text(&value.range))
}

/// The end of the statement ending at `end`, past its `;`.
fn past_semicolon(src: &str, end: usize) -> usize {
    if src[end..].starts_with(';') {
        end + 1
    } else {
        end
    }
}

/// Whether `stmt` is a dismissal or lifecycle guard the scan continuation makes moot:
/// `if (code == null) return;`, `if (!mounted) return;`, `if (!context.mounted) return;`.
fn is_scan_guard(code: &DartCode, stmt: &Node, bound: &str) -> bool {
    let compact: String = code.text(&stmt.range).chars().filter(|c| !c.is_whitespace()).collect();
    let compact = compact.trim_end_matches(';');
    [format!("{bound}==null"), "!mounted".to_string(), "!context.mounted".to_string()]
        .iter()
        .any(|cond| compact == format!("if({cond})return") || compact == format!("if({cond}){{return;}}"))
}

/// The second parameter name of a `(context, error)` closure.
fn second_param<'a>(code: &'a DartCode, closure: &Node) -> Option<&'a str> {
    let Kind::Closure { params, .. } = &closure.kind else { return None };
    let inner = code.text(params).trim().strip_prefix('(')?.strip_suffix(')')?;
    inner.split(',').nth(1)?.split_whitespace().last()
}

/// The statements a `MobileScanner` `errorBuilder` runs for their effect, rewritten for the
/// runtime's error message: the body of its `addPostFrameCallback` (or its statements before
/// `return`), without the `Navigator.pop` that closes the modal (the runtime closes it).
fn scan_error_body(code: &DartCode, error_builder: &Node, err: &str) -> Option<String> {
    let Kind::Closure { body, .. } = &error_builder.kind else { return None };
    let Kind::Block(stmts) = &body.kind else { return None };
    let post_frame = all(body).into_iter().find_map(|n| {
        let (callee, args) = n.call()?;
        match &callee.kind {
            Kind::Member { name, .. } if name == "addPostFrameCallback" => args.first(),
            _ => None,
        }
    });
    let text = match post_frame.map(|cb| &cb.kind) {
        Some(Kind::Closure { body: cb_body, .. }) if matches!(cb_body.kind, Kind::Block(_)) => {
            code.text(&(cb_body.range.start + 1..cb_body.range.end - 1)).to_string()
        }
        Some(Kind::Closure { body: cb_body, .. }) => format!("{};", code.text(&cb_body.range)),
        _ => {
            let effects: Vec<&Node> = stmts
                .iter()
                .take_while(|s| !matches!(&s.kind, Kind::Group { tag: "return", .. }))
                .collect();
            match (effects.first(), effects.last()) {
                (Some(a), Some(b)) => code
                    .text(&(a.range.start..past_semicolon(code.as_str(), b.range.end)))
                    .to_string(),
                _ => String::new(),
            }
        }
    };
    let inner = DartCode::new(&text);
    let mut edits = Edits::default();
    for n in all(inner.tree()) {
        let is_bare_pop = matches!(n.call(), Some((callee, args))
            if matches!(&callee.kind, Kind::Member { name, .. } if name == "pop")
                && popped_value(&inner, n).is_none()
                && args.len() <= 1
                && code_mentions_navigator(&inner, callee));
        if is_bare_pop {
            edits.replace(n.range.start..past_semicolon(&text, n.range.end), "");
        }
    }
    let mut out = edits.apply(&text).unwrap_or(text);
    for op in ["==", "!="] {
        out = out.replace(
            &format!("{err}.errorCode {op} MobileScannerErrorCode.permissionDenied"),
            &format!("{err}.message {op} 'PermissionDenied'"),
        );
    }
    out = out
        .replace(&format!("${{{err}}}"), &format!("${{{err}.message}}"))
        .replace(&format!("{err}.toString()"), &format!("{err}.message"));
    Some(replace_bare_interpolation(out.trim(), err))
}

fn code_mentions_navigator(code: &DartCode, callee: &Node) -> bool {
    code.text(&callee.range).starts_with("Navigator")
}

/// A one-shot scan in an awaited modal:
///
/// ```dart
/// final code = await showModalBottomSheet<String>(
///   context: context,
///   builder: (context) => MobileScanner(
///     onDetect: (capture) => Navigator.pop(context, capture.barcodes.first.rawValue),
///     errorBuilder: (context, error) { ...; return const SizedBox.shrink(); },
///   ),
/// );
/// if (code == null) return;
/// REST
/// ```
///
/// (or `showDialog<String>`) -> `Aether.camera.scanQrCode().then((code) { REST })
/// .catchError((error) { if (error.message != 'Cancelled') { ERROR } })`: the runtime opens the
/// system scanner, the statements after the `await` run with the scanned value, dismissing
/// runs nothing, and the `errorBuilder`'s effects run on failure.
pub(super) fn scanner_modals(src: &str) -> Option<String> {
    if !src.contains("MobileScanner") {
        return None;
    }
    let code = DartCode::new(src);
    let paths = with_paths(code.tree());
    for (n, path) in &paths {
        let Some((callee, args)) = n.call() else { continue };
        if !matches!(callee.ident(), Some("showModalBottomSheet" | "showDialog")) {
            continue;
        }
        let Some(builder) = named(args, "builder") else { continue };
        let Some(scanner_args) = all(builder).into_iter().find_map(|x| call_of(x, "MobileScanner"))
        else {
            continue;
        };
        let Some(on_detect) = named(scanner_args, "onDetect") else { continue };
        if all(on_detect).iter().all(|x| popped_value(&code, x).is_none()) {
            continue;
        }
        // `final code = await showModalBottomSheet<String>(...);` directly in a block.
        let [.., block, decl, var, awaited] = path.as_slice() else { continue };
        let (Kind::Block(stmts), Kind::VarDecl(_), Kind::Variable { name: bound, .. }) =
            (&block.kind, &decl.kind, &var.kind)
        else {
            continue;
        };
        if !matches!(&awaited.kind, Kind::Prefix { op, .. } if op == "await") {
            continue;
        }
        let mut rest_start = past_semicolon(src, decl.range.end);
        let after_decl = rest_start;
        for s in stmts.iter().filter(|s| s.range.start >= after_decl) {
            if !is_scan_guard(&code, s, bound) {
                break;
            }
            rest_start = past_semicolon(src, s.range.end);
        }
        let body_end = block.range.end - 1;
        let rest = src[rest_start..body_end].trim();
        let err = named(scanner_args, "errorBuilder")
            .and_then(|eb| second_param(&code, eb).map(|p| (eb, p.to_string())));
        let catch = match err {
            Some((eb, err)) => {
                let body = scan_error_body(&code, eb, &err).unwrap_or_default();
                format!("({err}) {{ if ({err}.message != 'Cancelled') {{ {body} }} }}")
            }
            None => "(error) {}".to_string(),
        };
        let then_async = if rest.contains("await ") { " async" } else { "" };
        let scan = format!(
            "Aether.camera.scanQrCode().then(({bound}){then_async} {{ {rest} }}).catchError({catch});"
        );
        // Drop `async` before the body when nothing before the scan awaits.
        let head = src[..block.range.start].trim_end();
        let head = match head.strip_suffix("async") {
            Some(h) if !src[block.range.start..decl.range.start].contains("await ") => h.trim_end(),
            _ => head,
        };
        let mut out = String::new();
        out.push_str(head);
        out.push(' ');
        out.push_str(&src[block.range.start..decl.range.start]);
        out.push_str(&scan);
        out.push('\n');
        out.push_str(&src[body_end..]);
        return Some(out);
    }
    None
}
