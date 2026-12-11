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

//! Scroll-linked state (STATE_SEMANTICS.md §13): `useScrollOffset('id')` /
//! `useScrollProgress('id')` and the `scrollOffsetKey` / `scrollProgressKey` attributes name the
//! state a scroll view writes once per frame. A binding that reads it must be paint-only
//! (opacity, transform, colors): one that could change layout or text would relayout the screen
//! on every scrolled frame, and a layout that moves the scroll content can feed back into the
//! offset. `AE1106` reports both a hook without a scroll view and such a binding.

use std::collections::{HashMap, HashSet};

use layout_rust_proto::{CommandType, CommandView};

use super::*;

/// `STYLE_PHASE_PAINT`: the only phase a scroll-linked binding may invalidate.
const PAINT_ONLY: u8 = 4;

/// The style fields whose change repaints without relayout.
fn paint_only_style_field(field: layout_rust_proto::StyleField) -> bool {
    use layout_rust_proto::StyleField as F;
    matches!(
        field,
        F::Background
            | F::Color
            | F::Opacity
            | F::BorderColor
            | F::BorderRadius
            | F::BoxShadow
            | F::Transform
            | F::ImageTint
            | F::BackdropBlur
            | F::TextShadow
            | F::Outline
    )
}

/// Whether `cmd` toggles a class, directly or in a command it runs (a branch, batch, delay,
/// timer, or parallel group).
fn toggles_class(cmd: &CommandView<'_>) -> bool {
    if cmd.r#type() == CommandType::ToggleClass {
        return true;
    }
    let mut nested: Vec<CommandView<'_>> = Vec::new();
    if cmd.has_conditional_params() {
        let p = cmd.conditional_params();
        nested.extend(p.then_commands().iter().chain(p.else_commands().iter()));
    }
    if cmd.has_batch_params() {
        nested.extend(cmd.batch_params().commands().iter());
    }
    if cmd.has_delayed_command_params() && cmd.delayed_command_params().has_command() {
        nested.push(cmd.delayed_command_params().command());
    }
    if cmd.has_set_timer_params() {
        nested.extend(cmd.set_timer_params().commands().iter());
    }
    if cmd.has_parallel_command_params() {
        nested.extend(cmd.parallel_command_params().commands().iter());
    }
    nested.iter().any(toggles_class)
}

/// Binding fields that pick a node's `style_switch` case (`StyleCase.key` flags).
fn restyling_flag(field: layout_rust_proto::BindingField) -> bool {
    use layout_rust_proto::BindingField as B;
    matches!(
        field,
        B::Checked
            | B::Disabled
            | B::IsSelected
            | B::A11YChecked
            | B::A11YSelected
            | B::A11YDisabled
            | B::A11YInvalid
    )
}

/// Collects all string literal constants reachable in `expr` (e.g. `commands_ref` table keys).
fn collect_string_literals(e: &expr_rust_proto::ExprView<'_>, out: &mut Vec<String>) {
    if e.has_const_expr() && e.const_expr().has_string_value() {
        let s = e.const_expr().string_value().to_str().unwrap_or("");
        if !s.is_empty() {
            out.push(s.to_string());
        }
    } else if e.has_select_expr() {
        collect_string_literals(&e.select_expr().operand(), out);
    } else if e.has_call_expr() {
        let call = e.call_expr();
        if call.has_target() {
            collect_string_literals(&call.target(), out);
        }
        for arg in call.args().iter() {
            collect_string_literals(&arg, out);
        }
    } else if e.has_list_expr() {
        for el in e.list_expr().elements().iter() {
            collect_string_literals(&el, out);
        }
    } else if e.has_struct_expr() {
        for entry in e.struct_expr().entries().iter() {
            if entry.has_map_key() {
                collect_string_literals(&entry.map_key(), out);
            }
            collect_string_literals(&entry.value(), out);
        }
    } else if e.has_comprehension_expr() {
        let comp = e.comprehension_expr();
        collect_string_literals(&comp.iter_range(), out);
        collect_string_literals(&comp.accu_init(), out);
        collect_string_literals(&comp.loop_condition(), out);
        collect_string_literals(&comp.loop_step(), out);
        collect_string_literals(&comp.result(), out);
    }
}

/// The first tainted state key `expr` reads.
fn tainted_read(expr: &expr_rust_proto::ExprView<'_>, tainted: &HashSet<String>) -> Option<String> {
    let mut read: Option<String> = None;
    super::snapshot::collect_reads(expr, &mut Vec::new(), &mut |name| {
        let clean = name.strip_prefix("state.").unwrap_or(name);
        let head = clean.split('.').next().unwrap_or(clean);
        if read.is_none() && tainted.contains(head) {
            read = Some(head.to_string());
        }
    });
    read
}

/// What a scroll-linked hook reads (STATE_SEMANTICS.md §13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScrollLinkKind {
    /// `useScrollOffset('scroll view id')`: `scroll_offset_key`.
    Offset,
    /// `useScrollProgress('scroll view id')`: `scroll_progress_key`.
    Progress,
    /// `useCollapsedFraction('collapsing header id')`:
    /// `collapsing_header.collapsed_fraction_key`.
    CollapsedFraction,
}

impl ScrollLinkKind {
    pub(super) fn of_hook(hook: &str) -> Self {
        match hook {
            "useScrollProgress" => Self::Progress,
            "useCollapsedFraction" => Self::CollapsedFraction,
            _ => Self::Offset,
        }
    }

    pub(super) fn hook(self) -> &'static str {
        match self {
            Self::Offset => "useScrollOffset",
            Self::Progress => "useScrollProgress",
            Self::CollapsedFraction => "useCollapsedFraction",
        }
    }
}

impl<'a> Lowerer<'a> {
    /// Sets the keys a `useScrollOffset` / `useScrollProgress` hook links to the scroll view whose
    /// `id` is `id`, and a `useCollapsedFraction` hook to the collapsing header with that id.
    pub(super) fn link_scroll_view_id(&mut self, node: &mut UINodeMut<'_>, id: &str) {
        for (target, kind, key) in &self.state.scroll_links {
            if target != id {
                continue;
            }
            match kind {
                ScrollLinkKind::Progress => node.set_scroll_progress_key(key.as_str()),
                ScrollLinkKind::Offset => node.set_scroll_offset_key(key.as_str()),
                ScrollLinkKind::CollapsedFraction if node.has_collapsing_header() => {
                    node.collapsing_header_mut().set_collapsed_fraction_key(key.as_str())
                }
                ScrollLinkKind::CollapsedFraction => {}
            }
        }
    }

    /// `AE1106` for a scroll-link hook whose argument is not a scroll view id literal.
    pub(super) fn report_scroll_link_target(&mut self, hook: &str, span: Span) {
        let source =
            self.resolve_source_span(span.start as usize, (span.end - span.start) as usize);
        let file = self.walk.file_path.display().to_string();
        self.sink.push(
            AetherDiagnostic::error_code(
                DiagnosticCode::ScrollLinkedStateMisused,
                &format!("`{hook}` needs the id of a scroll view as a string literal."),
                &*file,
            )
            .with_span(source)
            .with_explanation(
                "The scroll view with that id writes the value once per frame while it scrolls (STATE_SEMANTICS.md §13). Without one, nothing writes it.",
            )
            .with_suggested_fix(format!(
                "Write `const y = {hook}('feed')` and give the scroll view `id=\"feed\"`."
            )),
        );
    }

    /// `AE1106` for every binding that reads scroll-linked state (directly or through a derived
    /// value) and is not paint-only, and for every hook whose scroll view id matched no node.
    pub(super) fn check_scroll_linked_bindings(&mut self, root: UINodeView<'_>) {
        let mut keys: HashSet<String> = HashSet::new();
        let mut ids: HashSet<String> = HashSet::new();
        let mut header_ids: HashSet<String> = HashSet::new();
        fn collect(
            n: UINodeView<'_>,
            keys: &mut HashSet<String>,
            ids: &mut HashSet<String>,
            header_ids: &mut HashSet<String>,
        ) {
            for k in [n.scroll_offset_key(), n.scroll_progress_key()] {
                if !k.is_empty() {
                    keys.insert(k.to_str().unwrap_or("").to_string());
                }
            }
            if n.has_collapsing_header() {
                let k = n.collapsing_header().collapsed_fraction_key();
                if !k.is_empty() {
                    keys.insert(k.to_str().unwrap_or("").to_string());
                }
                if !n.id().is_empty() {
                    header_ids.insert(n.id().to_str().unwrap_or("").to_string());
                }
            }
            if !n.id().is_empty() {
                ids.insert(n.id().to_str().unwrap_or("").to_string());
            }
            for c in n.children() {
                collect(c, keys, ids, header_ids);
            }
        }
        collect(root, &mut keys, &mut ids, &mut header_ids);
        let file = self.walk.file_path.display().to_string();
        let unmatched: Vec<(String, ScrollLinkKind)> = self
            .state
            .scroll_links
            .iter()
            .filter(|(target, kind, _)| match kind {
                ScrollLinkKind::CollapsedFraction => !header_ids.contains(target),
                _ => !ids.contains(target),
            })
            .map(|(target, kind, _)| (target.clone(), *kind))
            .collect();
        for (target, kind) in unmatched {
            let hook = kind.hook();
            let (what, fix) = if kind == ScrollLinkKind::CollapsedFraction {
                ("collapsing header", format!("Give the `<CollapsingHeader>` `id=\"{target}\"`."))
            } else {
                ("scroll view", format!("Give the scroll view `id=\"{target}\"`."))
            };
            self.sink.push(
                AetherDiagnostic::error_code(
                    DiagnosticCode::ScrollLinkedStateMisused,
                    &format!("`{hook}('{target}')` names no element: no {what} has id `{target}`."),
                    &*file,
                )
                .with_explanation(
                    "Scroll-linked state is written by the scroll view (or collapsing header) with the hook's id (STATE_SEMANTICS.md §13).",
                )
                .with_suggested_fix(fix),
            );
        }
        if keys.is_empty() {
            return;
        }
        // Derived values computed from scroll-linked state are scroll-linked too.
        let mut tainted = keys.clone();
        loop {
            let before = tainted.len();
            for d in &self.state.derived_bindings {
                if d.state_deps.iter().chain(d.cel_deps.iter()).any(|k| tainted.contains(k)) {
                    tainted.insert(d.key.clone());
                }
            }
            if tainted.len() == before {
                break;
            }
        }
        let findings = find_scroll_linked_violations(
            root,
            self.screen.command_table(),
            &tainted,
        );
        for (node_id, field, key) in findings {
            self.sink.push(
                AetherDiagnostic::error_code(
                    DiagnosticCode::ScrollLinkedStateMisused,
                    &format!(
                        "`{field}` reads scroll-linked state `{key}`, but only paint-only properties may: opacity, transform, and colors."
                    ),
                    &*file,
                )
                .with_node_id(node_id)
                .with_explanation(
                    "Scroll-linked state changes on every scrolled frame. A binding that can change layout or text would relayout the screen each frame, and one that moves the scroll content feeds back into the offset (STATE_SEMANTICS.md §13).",
                )
                .with_suggested_fix(
                    "Animate opacity, transform (translate, scale, rotate), or a color from the scroll value instead of a size, position, or text.",
                ),
            );
        }
    }
}

/// Walks `root` and `command_table` to collect `(node_id, field, tainted_key)` AE1106 violations.
fn find_scroll_linked_violations(
    root: UINodeView<'_>,
    command_table: protobuf::MapView<'_, protobuf::ProtoString, layout_rust_proto::CommandList>,
    tainted: &HashSet<String>,
) -> Vec<(String, String, String)> {
    // Pre-index shared command-table entries (`UIScreen.command_table`) so actions referencing
    // them via `Action.commands_ref` are checked for class toggles reading scroll-linked state.
    let mut table_toggles_class: HashSet<String> = HashSet::new();
    let mut table_tainted_class_read: HashMap<String, String> = HashMap::new();
    for (table_key_bytes, list) in command_table {
        let table_key = table_key_bytes.to_str().unwrap_or("").to_string();
        for cmd in list.commands() {
            if !toggles_class(&cmd) {
                continue;
            }
            table_toggles_class.insert(table_key.clone());
            let mut read: Option<String> = None;
            Lowerer::visit_command_exprs(&cmd, 0, &table_key, &mut |e, _, _, _| {
                if read.is_none() {
                    read = tainted_read(e, tainted);
                }
            });
            if let Some(key) = read {
                table_tainted_class_read.entry(table_key.clone()).or_insert(key);
            }
        }
    }
    let mut findings: Vec<(String, String, String)> = Vec::new();
    fn walk(
        n: UINodeView<'_>,
        tainted: &HashSet<String>,
        table_toggles_class: &HashSet<String>,
        table_tainted_class_read: &HashMap<String, String>,
        out: &mut Vec<(String, String, String)>,
    ) {
        let id = n.id().to_str().unwrap_or("").to_string();
        for b in n.state_bindings() {
            let Some(key) = tainted_read(&b.ast(), tainted) else { continue };
            let phases = aether_style_kv::binding_phases_for_binding(n.r#type(), b);
            // A bound flag is paint-only by itself, but the style linker makes it pick the
            // node's style case (`style_switch`), whose style set can change layout.
            let switches_style = restyling_flag(b.field());
            if switches_style || phases != Some(PAINT_ONLY) {
                let field = if b.key().is_empty() {
                    format!("{:?}", b.field())
                } else {
                    b.key().to_str().unwrap_or("").to_string()
                };
                out.push((id.clone(), field, key));
            }
        }
        for o in n.style_overrides() {
            let Some(key) = tainted_read(&o.value(), tainted) else { continue };
            if !paint_only_style_field(o.field()) {
                out.push((id.clone(), format!("{:?}", o.field()), key));
            }
        }
        // A computed class list switches between whole style sets (`style_switch`), which
        // can change layout.
        if n.has_class_expr() {
            if let Some(key) = tainted_read(&n.class_expr(), tainted) {
                out.push((id.clone(), "className".to_string(), key));
            }
        }
        // So does a class toggled by a handler whose command reads the value (inline or via
        // `commands_ref` into `UIScreen.command_table`).
        for act in n.actions() {
            for cmd in act.commands() {
                if !toggles_class(&cmd) {
                    continue;
                }
                let mut read: Option<String> = None;
                Lowerer::visit_command_exprs(&cmd, 0, &id, &mut |e, _, _, _| {
                    if read.is_none() {
                        read = tainted_read(e, tainted);
                    }
                });
                if let Some(key) = read {
                    out.push((id.clone(), "classList".to_string(), key));
                }
            }
            if act.has_commands_ref() {
                let ref_expr = act.commands_ref();
                let mut ref_keys = Vec::new();
                collect_string_literals(&ref_expr, &mut ref_keys);
                let ref_tainted = tainted_read(&ref_expr, tainted);
                let mut reported = false;
                for rk in &ref_keys {
                    if let Some(key) = table_tainted_class_read.get(rk) {
                        out.push((id.clone(), "classList".to_string(), key.clone()));
                        reported = true;
                    } else if let Some(ref key) = ref_tainted {
                        if table_toggles_class.contains(rk) {
                            out.push((id.clone(), "classList".to_string(), key.clone()));
                            reported = true;
                        }
                    }
                }
                if !reported && ref_keys.is_empty() {
                    if let Some(key) = ref_tainted {
                        if !table_toggles_class.is_empty() {
                            out.push((id.clone(), "classList".to_string(), key));
                        }
                    }
                }
            }
        }
        for c in n.children() {
            walk(c, tainted, table_toggles_class, table_tainted_class_read, out);
        }
    }
    walk(root, tainted, &table_toggles_class, &table_tainted_class_read, &mut findings);
    findings
}

#[cfg(test)]
mod commands_ref_tests {
    use super::*;
    use expr_rust_proto::{Constant, Expr};
    use layout_rust_proto::{Action, Command, CommandList, UINode, UIScreen};

    fn str_expr(s: &str) -> Expr {
        let mut e = Expr::new();
        let mut c = Constant::new();
        c.set_string_value(s);
        e.set_const_expr(c);
        e
    }

    fn ident_expr(name: &str) -> Expr {
        let mut e = Expr::new();
        e.ident_expr_mut().set_name(name);
        e
    }

    fn cond_call_expr(cond_ident: &str, then_key: &str, else_key: &str) -> Expr {
        let mut e = Expr::new();
        let mut call = e.call_expr_mut();
        call.set_function("_?_:_");
        call.args_mut().push(ident_expr(cond_ident));
        call.args_mut().push(str_expr(then_key));
        call.args_mut().push(str_expr(else_key));
        e
    }

    #[test]
    fn follows_class_toggles_through_commands_ref() {
        let mut screen = UIScreen::new();

        // 1. Table entry whose conditional ToggleClass command reads tainted key `y`.
        let mut list_tainted = CommandList::new();
        let mut cmd_tainted = Command::new();
        cmd_tainted.set_type(CommandType::Conditional);
        let mut inner_toggle = Command::new();
        inner_toggle.set_type(CommandType::ToggleClass);
        cmd_tainted.conditional_params_mut().set_condition(ident_expr("y"));
        cmd_tainted.conditional_params_mut().then_commands_mut().push(inner_toggle);
        list_tainted.commands_mut().push(cmd_tainted);
        screen.command_table_mut().insert("toggle_tainted", list_tainted);

        // 2. Table entry whose ToggleClass command does NOT read `y`.
        let mut list_plain_toggle = CommandList::new();
        let mut cmd_plain_toggle = Command::new();
        cmd_plain_toggle.set_type(CommandType::ToggleClass);
        list_plain_toggle.commands_mut().push(cmd_plain_toggle);
        screen.command_table_mut().insert("toggle_plain", list_plain_toggle);

        // 3. Table entry with a non-class-toggling command.
        let mut list_state = CommandList::new();
        let mut cmd_state = Command::new();
        cmd_state.set_type(CommandType::SetState);
        list_state.commands_mut().push(cmd_state);
        screen.command_table_mut().insert("set_state_only", list_state);

        let mut root = UINode::new();
        root.set_id("root");

        // Node A: commands_ref = "toggle_tainted" -> MUST flag AE1106.
        let mut node_a = UINode::new();
        node_a.set_id("node_a");
        let mut act_a = Action::new();
        act_a.set_commands_ref(str_expr("toggle_tainted"));
        node_a.actions_mut().push(act_a);
        root.children_mut().push(node_a);

        // Node B: commands_ref = y ? "toggle_plain" : "" -> MUST flag AE1106.
        let mut node_b = UINode::new();
        node_b.set_id("node_b");
        let mut act_b = Action::new();
        act_b.set_commands_ref(cond_call_expr("y", "toggle_plain", ""));
        node_b.actions_mut().push(act_b);
        root.children_mut().push(node_b);

        // Node C: commands_ref = y ? "set_state_only" : "" -> MUST NOT flag AE1106.
        let mut node_c = UINode::new();
        node_c.set_id("node_c");
        let mut act_c = Action::new();
        act_c.set_commands_ref(cond_call_expr("y", "set_state_only", ""));
        node_c.actions_mut().push(act_c);
        root.children_mut().push(node_c);

        // Node D: commands_ref = "toggle_plain" (untainted) -> MUST NOT flag AE1106.
        let mut node_d = UINode::new();
        node_d.set_id("node_d");
        let mut act_d = Action::new();
        act_d.set_commands_ref(str_expr("toggle_plain"));
        node_d.actions_mut().push(act_d);
        root.children_mut().push(node_d);

        screen.set_root(root);

        let tainted = HashSet::from(["y".to_string()]);
        let findings =
            find_scroll_linked_violations(screen.root(), screen.command_table(), &tainted);
        assert_eq!(
            findings,
            vec![
                ("node_a".to_string(), "classList".to_string(), "y".to_string()),
                ("node_b".to_string(), "classList".to_string(), "y".to_string()),
            ]
        );
    }
}
