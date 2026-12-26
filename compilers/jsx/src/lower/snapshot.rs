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

//! Render-snapshot analysis for handlers (design tension 3).
//!
//! In React, `const [count, setCount] = useState(0)` binds `count` once per
//! render: a handler that calls `setCount(count + 1)` and then reads `count`
//! still sees the value the render had, and `setA(b); setB(a)` swaps. Aether
//! has no render function at run time: every tier reads state from the live
//! store, so without help the second read sees the write that came before it.
//!
//! This module finds the state keys whose reads would diverge: a key written
//! by a setter call and read *after* that call (or written inside a loop and
//! read anywhere in the same function). It also snapshots a key read inside a
//! loop: in React the value is the same on every iteration whatever the loop
//! calls, and one store read replaces one per iteration. The typed tier (`commands.rs`)
//! copies such a key into a scratch key before its first write and reads the
//! copy afterwards; the script tier (`script/fold.rs`) binds a `const` at the
//! top of the function and reads that instead.
//!
//! Only a function's own straight-line body is analyzed. A nested function
//! (a `setTimeout` callback, a `.then`, a listener) may run after later
//! writes, and code written for Aether reads the latest value there
//! (`const latest = items`), so its reads stay live; a block body of its own
//! is analyzed on its own.
//!
//! A key assigned directly (`count += 1`, `count++`, `count = 0`) is left
//! alone: that is Aether's imperative spelling, and whoever writes
//! `count += 1; log(count)` expects the new value. Updaters
//! (`setCount(c => c + 1)`) read their parameter, which is the live value on
//! every tier, and are not reads of the key.

use expr_rust_proto::ExprView;
use layout_rust_proto::{Command, CommandType, CommandView};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_syntax::scope::ScopeFlags;
use std::collections::{BTreeMap, BTreeSet};

/// How a name that the analysis meets is classified by the tier asking.
pub(super) trait StateNames {
    /// The state key a read of `ident` reads from the store, if it is a
    /// state value the tier would spell as a store read.
    fn read_key(&self, ident: &IdentifierReference<'_>) -> Option<String>;
    /// The state key a call of `ident` writes, if it is a setter.
    fn writer_key(&self, ident: &IdentifierReference<'_>) -> Option<String>;
}

#[derive(Default)]
struct KeyUse {
    /// `(end of the call, inside a loop)` for every setter call writing it.
    writes: Vec<(u32, bool)>,
    /// `(start, inside a loop)` for every read.
    reads: Vec<(u32, bool)>,
    /// Assigned or updated directly somewhere in the function.
    direct: bool,
}

struct Scan<'n, N: StateNames + ?Sized> {
    names: &'n N,
    loops: u32,
    keys: BTreeMap<String, KeyUse>,
}

impl<'n, N: StateNames + ?Sized> Scan<'n, N> {
    fn entry(&mut self, key: String) -> &mut KeyUse {
        self.keys.entry(key).or_default()
    }

    fn note_direct_target(&mut self, target: &SimpleAssignmentTarget<'_>) {
        let ident = match target {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => Some(&**id),
            SimpleAssignmentTarget::TSAsExpression(e) => inner_identifier(&e.expression),
            SimpleAssignmentTarget::TSSatisfiesExpression(e) => inner_identifier(&e.expression),
            SimpleAssignmentTarget::TSNonNullExpression(e) => inner_identifier(&e.expression),
            SimpleAssignmentTarget::TSTypeAssertion(e) => inner_identifier(&e.expression),
            _ => None,
        };
        if let Some(key) = ident.and_then(|ident| self.names.read_key(ident)) {
            self.entry(key).direct = true;
        }
    }
}

fn inner_identifier<'b, 'a>(expr: &'b Expression<'a>) -> Option<&'b IdentifierReference<'a>> {
    match expr.get_inner_expression() {
        Expression::Identifier(id) => Some(id),
        _ => None,
    }
}

impl<'a, N: StateNames + ?Sized> Visit<'a> for Scan<'_, N> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(callee) = call.callee.get_inner_expression() {
            if let Some(key) = self.names.writer_key(callee) {
                let in_loop = self.loops > 0;
                self.entry(key).writes.push((call.span.end, in_loop));
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_identifier_reference(&mut self, ident: &IdentifierReference<'a>) {
        if let Some(key) = self.names.read_key(ident) {
            let in_loop = self.loops > 0;
            self.entry(key).reads.push((ident.span.start, in_loop));
        }
    }

    fn visit_assignment_expression(&mut self, assign: &AssignmentExpression<'a>) {
        if let Some(target) = assign.left.as_simple_assignment_target() {
            self.note_direct_target(target);
        }
        walk::walk_assignment_expression(self, assign);
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        self.note_direct_target(&update.argument);
        walk::walk_update_expression(self, update);
    }

    fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
        self.loops += 1;
        walk::walk_for_statement(self, it);
        self.loops -= 1;
    }

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        self.loops += 1;
        walk::walk_for_in_statement(self, it);
        self.loops -= 1;
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        self.loops += 1;
        walk::walk_for_of_statement(self, it);
        self.loops -= 1;
    }

    fn visit_while_statement(&mut self, it: &WhileStatement<'a>) {
        self.loops += 1;
        walk::walk_while_statement(self, it);
        self.loops -= 1;
    }

    fn visit_do_while_statement(&mut self, it: &DoWhileStatement<'a>) {
        self.loops += 1;
        walk::walk_do_while_statement(self, it);
        self.loops -= 1;
    }

    // A nested function is not part of this body's straight-line run: it
    // may run later (a timer, a promise, a listener), where a read of state
    // means the latest value, or once per element. It is left out -- its
    // reads stay live -- and a block body of its own is analyzed on its own
    // when the tier folds it. An updater (`setX(c => c + 1)`) reads its
    // parameter, never the key, so leaving it out loses nothing.
    fn visit_function(&mut self, _func: &Function<'a>, _flags: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _arrow: &ArrowFunctionExpression<'a>) {}
}

/// The state keys of `stmts` (one function body, nested functions left
/// out) whose reads must see the value the function started with, in key
/// order.
pub(super) fn stale_read_keys<'a, N: StateNames + ?Sized>(
    names: &N,
    stmts: &[Statement<'a>],
) -> Vec<String> {
    let mut scan = Scan { names, loops: 0, keys: BTreeMap::new() };
    for stmt in stmts {
        scan.visit_statement(stmt);
    }
    stale(scan.keys)
}

/// [`stale_read_keys`] over a handler's units -- the expressions it runs
/// in order (its statements' expressions, or a comma sequence's operands).
pub(super) fn stale_read_keys_in<'a, N: StateNames + ?Sized>(
    names: &N,
    units: &[&Expression<'a>],
) -> Vec<String> {
    let mut scan = Scan { names, loops: 0, keys: BTreeMap::new() };
    for unit in units {
        scan.visit_expression(unit);
    }
    stale(scan.keys)
}

fn stale(keys: BTreeMap<String, KeyUse>) -> Vec<String> {
    keys.into_iter()
        .filter(|(_, used)| {
            !used.direct
                && !used.reads.is_empty()
                && (used.reads.iter().any(|&(_, in_loop)| in_loop)
                    || used.writes.iter().any(|&(end, in_loop)| {
                        in_loop || used.reads.iter().any(|&(read, _)| read >= end)
                    }))
        })
        .map(|(key, _)| key)
        .collect()
}

/// The keys a setter call in `expr` writes, in key order.
pub(super) fn keys_written<'a, N: StateNames + ?Sized>(
    names: &N,
    expr: &Expression<'a>,
) -> Vec<String> {
    let mut scan = Scan { names, loops: 0, keys: BTreeMap::new() };
    scan.visit_expression(expr);
    scan.keys.into_iter().filter(|(_, used)| !used.writes.is_empty()).map(|(key, _)| key).collect()
}

/// What [`stale_command_reads`] found in a handler's typed commands.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum CommandReads {
    /// Every state read sees the value the handler started with.
    Fresh,
    /// These keys are read after a command before the read wrote them (in
    /// key order): the commands see the write, React may see the render.
    /// A read the compiler meant to be live -- an updater's parameter, a
    /// predicated write keeping its own value (`cond ? v : key`) -- looks
    /// the same in the commands as a render read (`setKey(cond ? v : key)`
    /// written by hand), so both are reported; lowered again with the keys
    /// snapshotted, the render reads name the scratch keys and what still
    /// names a key is the live reads.
    Stale(Vec<String>),
    /// A toggle of a key an earlier command wrote: the toggle reads its
    /// key live, which is a setter's updater (`setOn(v => !v)`) but not
    /// `setOn(!on)`, and it has no expression a snapshot could redirect.
    Ambiguous,
}

/// The post-lowering half of the render-snapshot analysis: the typed
/// commands of one handler, in the order they run, checked for a state read
/// that follows a write of the same key. It works on the lowered commands
/// rather than the source because the typed tier moves reads -- a `const`
/// substitutes its initializer at each use, an inlined helper's body runs
/// in place, an if-converted branch reads its condition once per write --
/// so a read written before a setter can run after it.
///
/// Reads and writes of a key overlap when one is the other or a field of it
/// (`form` and `form.name`), and the shorter of the two is reported, which
/// is the key a snapshot must copy. Scratch keys the compiler writes itself
/// (`_ae_local_*`, `_ae_snap_*`) and event paths (`$event.*`) are not state.
/// A read of a key in `live` is known to be meant live: the commands were
/// lowered with reads of those exact keys resolving to their snapshots, so
/// a read still naming one came from an updater or a predicated write.
/// Nested command lists that run later (`on_success` / `on_error` of a
/// `ServerAction` or a `Camera`, a delayed command) are left out: a nested function's reads stay
/// live (see the module docs), and each callback was checked on its own when it lowered.
pub(super) fn stale_command_reads(
    cmds: &[Command],
    live: &[String],
    derived: &[super::hooks::DerivedBindingEntry],
) -> CommandReads {
    let mut scan = CommandScan { live, derived, ..CommandScan::default() };
    for cmd in cmds {
        scan.command(cmd.as_view());
    }
    if scan.ambiguous {
        CommandReads::Ambiguous
    } else if scan.stale.is_empty() {
        CommandReads::Fresh
    } else {
        CommandReads::Stale(scan.stale.into_iter().collect())
    }
}

/// Whether `name` occurs anywhere in the encoding of `cmds`, nested command
/// lists and every expression field included. A conservative test for a
/// root the typed tier cannot carry (an error parameter's own value): it
/// sees every command type, and a string that merely contains `name` only
/// makes the caller refuse a handler it could have lowered. A command that
/// fails to encode counts as a mention.
pub(super) fn commands_mention(cmds: &[Command], name: &str) -> bool {
    use protobuf::Serialize as _;
    let needle = name.as_bytes();
    cmds.iter().any(|cmd| {
        cmd.serialize().map_or(true, |bytes| bytes.windows(needle.len()).any(|w| w == needle))
    })
}

/// `name` is `root` or a field path under it.
fn overlaps_or_under(name: &str, root: &str) -> bool {
    name == root || name.strip_prefix(root).is_some_and(|rest| rest.starts_with('.'))
}

/// One key is the other, or a field path under it.
pub(super) fn keys_overlap(a: &str, b: &str) -> bool {
    overlaps_or_under(a, b) || overlaps_or_under(b, a)
}

/// Names the compiler writes and reads itself, and event paths: not state a
/// render could have read.
fn is_compiler_name(name: &str) -> bool {
    name.starts_with('$') || name.starts_with("_ae_") || name.starts_with("__ae")
}

#[derive(Default)]
struct CommandScan<'k> {
    /// Keys whose reads are known to be live (see [`stale_command_reads`]).
    live: &'k [String],
    /// Materialized CEL derived bindings and their transitive state dependencies.
    derived: &'k [super::hooks::DerivedBindingEntry],
    /// Keys written so far, in order.
    written: Vec<String>,
    stale: BTreeSet<String>,
    ambiguous: bool,
}

impl CommandScan<'_> {
    fn command(&mut self, cmd: CommandView<'_>) {
        match cmd.r#type() {
            CommandType::SetState => {
                let sp = cmd.set_state_params();
                let key = sp.key().to_str().unwrap_or_default().to_owned();
                if sp.has_key_expr() {
                    self.reads(&sp.key_expr());
                }
                if sp.has_value_expr() {
                    self.reads(&sp.value_expr());
                }
                self.write(key);
            }
            // The toggle reads its key live, which is a setter's updater
            // (`setOn(v => !v)`) but not `setOn(!on)`; after a write of the key
            // the two differ and cannot be told apart.
            CommandType::ToggleState => {
                let key = cmd.toggle_state_params().key().to_str().unwrap_or_default().to_owned();
                if self.written.iter().any(|w| keys_overlap(w, &key)) {
                    self.ambiguous = true;
                }
                self.write(key);
            }
            CommandType::Navigate => {
                let np = cmd.navigate_params();
                if np.has_screen_id_expr() {
                    self.reads(&np.screen_id_expr());
                }
            }
            CommandType::SetLocale => {
                let lp = cmd.set_locale_params();
                if lp.has_locale_expr() {
                    self.reads(&lp.locale_expr());
                }
            }
            CommandType::Delayed => {
                let dp = cmd.delayed_command_params();
                if dp.has_delay_ms_expr() {
                    self.reads(&dp.delay_ms_expr());
                }
            }
            // The id and interval are read at dispatch; the timer's commands run
            // later, each run its own dispatch, as a delayed command's does.
            CommandType::SetTimer => {
                let tp = cmd.set_timer_params();
                if tp.has_timer_id_expr() {
                    self.reads(&tp.timer_id_expr());
                }
                if tp.has_interval_ms_expr() {
                    self.reads(&tp.interval_ms_expr());
                }
            }
            CommandType::CancelTimer => {
                let cp = cmd.cancel_timer_params();
                if cp.has_timer_id_expr() {
                    self.reads(&cp.timer_id_expr());
                }
            }
            // The list (or the bindings) are read at dispatch; the body runs
            // then, in order, like a batch's commands. Its bindings are
            // `_ae_local_*` names, not state.
            CommandType::ForEach => {
                let fp = cmd.for_each_params();
                if fp.has_list_expr() {
                    self.reads(&fp.list_expr());
                }
                for sub in fp.commands().iter() {
                    self.command(sub);
                }
            }
            CommandType::Let => {
                let lp = cmd.let_params();
                for binding in lp.bindings().iter() {
                    if binding.has_value_expr() {
                        self.reads(&binding.value_expr());
                    }
                }
                for sub in lp.commands().iter() {
                    self.command(sub);
                }
            }
            CommandType::FetchResource => {
                let fp = cmd.fetch_resource_params();
                if fp.has_url_expr() {
                    self.reads(&fp.url_expr());
                }
            }
            CommandType::InvalidateResources => {
                let ip = cmd.invalidate_resources_params();
                if ip.has_tag_pattern_expr() {
                    self.reads(&ip.tag_pattern_expr());
                }
            }
            CommandType::FocusNode => {
                let fp = cmd.focus_node_params();
                if fp.has_target_node_id_expr() {
                    self.reads(&fp.target_node_id_expr());
                }
            }
            CommandType::BlurNode => {
                let bp = cmd.blur_node_params();
                if bp.has_target_node_id_expr() {
                    self.reads(&bp.target_node_id_expr());
                }
            }
            CommandType::ScrollIntoView => {
                let sp = cmd.scroll_into_view_params();
                if sp.has_target_node_id_expr() {
                    self.reads(&sp.target_node_id_expr());
                }
            }
            CommandType::ScrollNode => {
                let sp = cmd.scroll_node_params();
                if sp.has_target_node_id_expr() {
                    self.reads(&sp.target_node_id_expr());
                }
                if sp.has_x_expr() {
                    self.reads(&sp.x_expr());
                }
                if sp.has_y_expr() {
                    self.reads(&sp.y_expr());
                }
            }
            CommandType::Dialog => {
                let dp = cmd.dialog_params();
                if dp.has_message_expr() {
                    self.reads(&dp.message_expr());
                }
                if dp.has_title_expr() {
                    self.reads(&dp.title_expr());
                }
            }
            CommandType::ToggleClass => {
                let tp = cmd.toggle_class_params();
                if tp.has_target_node_id_expr() {
                    self.reads(&tp.target_node_id_expr());
                }
                if tp.has_class_name_expr() {
                    self.reads(&tp.class_name_expr());
                }
            }
            CommandType::SetMetadata => {
                let mp = cmd.set_metadata_params();
                if mp.has_title_expr() {
                    self.reads(&mp.title_expr());
                }
            }
            CommandType::Clipboard => {
                let cp = cmd.clipboard_params();
                if cp.has_text_expr() {
                    self.reads(&cp.text_expr());
                }
            }
            CommandType::Share => {
                let sp = cmd.share_params();
                if sp.has_title_expr() {
                    self.reads(&sp.title_expr());
                }
                if sp.has_text_expr() {
                    self.reads(&sp.text_expr());
                }
                if sp.has_url_expr() {
                    self.reads(&sp.url_expr());
                }
                if sp.has_dialog_title_expr() {
                    self.reads(&sp.dialog_title_expr());
                }
                for sf in sp.files() {
                    if sf.has_filename_expr() {
                        self.reads(&sf.filename_expr());
                    }
                    if sf.has_mime_type_expr() {
                        self.reads(&sf.mime_type_expr());
                    }
                    if sf.has_data_expr() {
                        self.reads(&sf.data_expr());
                    }
                    if sf.has_url_expr() {
                        self.reads(&sf.url_expr());
                    }
                }
            }
            // The optimistic state is read when the action is dispatched; the
            // response's writes and the callbacks come later.
            CommandType::ServerAction => {
                let sap = cmd.server_action_params();
                if sap.has_optimistic_state() {
                    self.reads(&sap.optimistic_state());
                }
                if sap.has_url_expr() {
                    self.reads(&sap.url_expr());
                }
                if sap.has_params_expr() {
                    self.reads(&sap.params_expr());
                }
                if sap.has_headers_expr() {
                    self.reads(&sap.headers_expr());
                }
                if sap.has_body_expr() {
                    self.reads(&sap.body_expr());
                }
            }
            CommandType::SerializeForm => {
                let sf = cmd.serialize_form_params();
                for key in [sf.target_state_key(), sf.target_binding()] {
                    let key = key.to_str().unwrap_or_default();
                    if !key.is_empty() {
                        self.write(key.to_owned());
                    }
                }
            }
            CommandType::Batch => {
                for sub in cmd.batch_params().commands().iter() {
                    self.command(sub);
                }
            }
            CommandType::Parallel => {
                for sub in cmd.parallel_command_params().commands().iter() {
                    self.command(sub);
                }
            }
            // The condition is read once, before either branch runs. Each branch
            // sees only the writes before the conditional and its own; what
            // follows sees the writes of both, since either may have run.
            CommandType::Conditional => {
                let cp = cmd.conditional_params();
                if cp.has_condition() {
                    self.reads(&cp.condition());
                }
                let before = self.written.clone();
                for sub in cp.then_commands().iter() {
                    self.command(sub);
                }
                let after_then = std::mem::replace(&mut self.written, before);
                for sub in cp.else_commands().iter() {
                    self.command(sub);
                }
                for key in after_then {
                    self.write(key);
                }
            }
            CommandType::PatchEntities => {
                let pep = cmd.patch_entities_params();
                for patch in pep.patches().iter() {
                    if patch.has_entity_id_expr() {
                        self.reads(&patch.entity_id_expr());
                    }
                    for field in patch.fields().iter() {
                        if field.has_value_expr() {
                            self.reads(&field.value_expr());
                        }
                    }
                }
                for patch in pep.patches().iter() {
                    let et = patch.entity_type().to_str().unwrap_or_default();
                    if !et.is_empty() {
                        self.write(format!("entities.{et}"));
                    }
                }
            }
            CommandType::Auth => {
                let ap = cmd.auth_params();
                if ap.has_account_id_expr() {
                    self.reads(&ap.account_id_expr());
                }
            }
            _ => {}
        }
    }

    fn write(&mut self, key: String) {
        if !key.is_empty() && !is_compiler_name(&key) && !self.written.contains(&key) {
            self.written.push(key);
        }
    }

    /// The reads of `e`, each checked against the keys written before it.
    fn reads(&mut self, e: &ExprView<'_>) {
        let written = &self.written;
        let live = self.live;
        let derived = self.derived;
        let stale = &mut self.stale;
        collect_reads(e, &mut Vec::new(), &mut |name| {
            let clean = name.strip_prefix("state.").unwrap_or(name);
            if clean.starts_with("__ae_derived_cel_") {
                let root = clean.split('.').next().unwrap_or(clean);
                if live.iter().any(|key| overlaps_or_under(clean, key)) {
                    return;
                }
                if let Some(entry) = derived.iter().find(|d| d.key == root) {
                    if entry
                        .state_deps
                        .iter()
                        .any(|dep| written.iter().any(|w| keys_overlap(dep, w)))
                    {
                        stale.insert(root.to_owned());
                    }
                }
                return;
            }
            if is_compiler_name(name) || live.iter().any(|key| overlaps_or_under(name, key)) {
                return;
            }
            for w in written {
                if keys_overlap(name, w) {
                    let shorter = if name.len() <= w.len() { name } else { w.as_str() };
                    stale.insert(shorter.to_owned());
                }
            }
        });
    }
}

/// Calls `on_read(name)` for every identifier `e` reads that no
/// comprehension in it binds.
pub(super) fn collect_reads(
    e: &ExprView<'_>,
    bound: &mut Vec<String>,
    on_read: &mut dyn FnMut(&str),
) {
    if e.has_ident_expr() {
        let name = e.ident_expr().name().to_str().unwrap_or_default();
        if bound.iter().any(|b| overlaps_or_under(name, b)) {
            return;
        }
        on_read(name);
    } else if e.has_select_expr() {
        collect_reads(&e.select_expr().operand(), bound, on_read);
    } else if e.has_call_expr() {
        let call = e.call_expr();
        if call.has_target() {
            collect_reads(&call.target(), bound, on_read);
        }
        for arg in call.args().iter() {
            collect_reads(&arg, bound, on_read);
        }
    } else if e.has_list_expr() {
        for el in e.list_expr().elements().iter() {
            collect_reads(&el, bound, on_read);
        }
    } else if e.has_struct_expr() {
        for entry in e.struct_expr().entries().iter() {
            if entry.has_map_key() {
                collect_reads(&entry.map_key(), bound, on_read);
            }
            collect_reads(&entry.value(), bound, on_read);
        }
    } else if e.has_comprehension_expr() {
        let comp = e.comprehension_expr();
        collect_reads(&comp.iter_range(), bound, on_read);
        collect_reads(&comp.accu_init(), bound, on_read);
        let base = bound.len();
        bound.push(comp.iter_var().to_str().unwrap_or_default().to_owned());
        bound.push(comp.accu_var().to_str().unwrap_or_default().to_owned());
        collect_reads(&comp.loop_condition(), bound, on_read);
        collect_reads(&comp.loop_step(), bound, on_read);
        collect_reads(&comp.result(), bound, on_read);
        bound.truncate(base);
    }
}

fn sanitized(key: &str) -> impl Iterator<Item = char> + '_ {
    key.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
}

/// The identifier a snapshot of `key` is bound to in a script:
/// `__ae_snap_` and the key with everything but ASCII alphanumerics
/// replaced by `_`.
pub(super) fn snapshot_ident(key: &str) -> String {
    let mut out = String::from("__ae_snap_");
    out.extend(sanitized(key));
    out
}

/// The scratch state key the typed tier copies `key` into before its first
/// write: `_ae_snap_` and the key, sanitized as [`snapshot_ident`] does.
pub(super) fn snapshot_key(key: &str) -> String {
    let mut out = String::from("_ae_snap_");
    out.extend(sanitized(key));
    out
}
