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

//! Class-level idioms, matched on the file's lossless syntax tree ([`DartCode`]).
//!
//! These rewrite more than one call: they change a class's fields (a
//! `TextEditingController` becomes string state, a scaffold key becomes a drawer flag), every
//! use of a member, and where a widget goes in the tree. Each matches declarations, calls, and
//! identifier uses on the tree of the whole file and edits node ranges; untouched code stays
//! byte-for-byte as written, and the semantic AST (`parser.rs`) is built from the result.

use crate::syntax::{named, positional, DartCode, Edits, Kind, Node};
use std::ops::Range;

// ---------------------------------------------------------------------------
// Tree helpers
// ---------------------------------------------------------------------------

/// Every node of `root` with its ancestors (outermost first), in source order.
pub(super) fn with_paths(root: &Node) -> Vec<(&Node, Vec<&Node>)> {
    fn rec<'a>(n: &'a Node, path: &mut Vec<&'a Node>, out: &mut Vec<(&'a Node, Vec<&'a Node>)>) {
        out.push((n, path.clone()));
        path.push(n);
        for c in n.children() {
            rec(c, path, out);
        }
        path.pop();
    }
    let mut out = Vec::new();
    rec(root, &mut Vec::new(), &mut out);
    out
}

/// Every node of `root`, outermost first.
pub(super) fn all(root: &Node) -> Vec<&Node> {
    let mut out = Vec::new();
    root.walk(&mut |n| out.push(n));
    out
}

/// `Name(...)` (no `.named` constructor, any `const`): its arguments.
pub(super) fn call_of<'a>(n: &'a Node, name: &str) -> Option<&'a [Node]> {
    let (callee, args) = n.without_const().call()?;
    (callee.ident() == Some(name)).then_some(args)
}

/// The type arguments written between a call's callee and its `(`: `<FormState>`.
pub(super) fn type_args<'a>(code: &'a DartCode, call: &Node) -> &'a str {
    let Some((callee, _)) = call.without_const().call() else { return "" };
    let rest = code.text(&(callee.range.end..call.range.end));
    rest.split('(').next().unwrap_or("").trim()
}

/// The end of `end` extended over a following `,` (and the whitespace before it).
pub(super) fn past_comma(code: &DartCode, end: usize) -> usize {
    let rest = &code.as_str()[end..];
    let trimmed = rest.trim_start();
    if trimmed.starts_with(',') {
        end + (rest.len() - trimmed.len()) + 1
    } else {
        end
    }
}

/// An argument's range with its trailing comma, for removing it.
pub(super) fn arg_with_comma(code: &DartCode, arg: &Node) -> Range<usize> {
    arg.range.start..past_comma(code, arg.range.end)
}

/// The character before `pos`, skipping whitespace.
pub(super) fn prev_char(code: &DartCode, pos: usize) -> Option<char> {
    code.as_str()[..pos].trim_end().chars().last()
}

pub(super) fn dart_quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// The `(p)` parameter of a one-parameter closure.
pub(super) fn single_param<'a>(code: &'a DartCode, closure: &Node) -> Option<&'a str> {
    let Kind::Closure { params, .. } = &closure.kind else { return None };
    let inner = code.text(params).trim().strip_prefix('(')?.strip_suffix(')')?.trim();
    let name = inner.split_whitespace().last()?;
    (!name.is_empty() && !inner.contains(',')).then_some(name)
}

/// `setState(() => target = value)` as `(target, value)` (an arrow body with one assignment).
pub(super) fn arrow_set_state<'a>(n: &'a Node) -> Option<(&'a Node, &'a Node)> {
    let args = call_of(n, "setState")?;
    let [cb] = args else { return None };
    let Kind::Closure { body, .. } = &cb.kind else { return None };
    let Kind::Group { tag: "assign", children } = &body.kind else { return None };
    let [target, value] = children.as_slice() else { return None };
    Some((target, value))
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// The variables of a field / local declaration with a call initializer: `(variable, call)`.
fn initialized_vars(n: &Node) -> Vec<(&str, &Node)> {
    let Kind::VarDecl(vars) = &n.kind else { return Vec::new() };
    vars.iter()
        .filter_map(|v| match &v.kind {
            Kind::Variable { name, init: Some(init), .. } => Some((name.as_str(), init.as_ref())),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Forms
// ---------------------------------------------------------------------------

/// `GlobalKey<FormState>` -> `Form.of(context)`: the key field and `key: _formKey` go away,
/// and `_formKey.currentState!.validate()` reads the enclosing form.
pub(super) fn form_keys(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let nodes = all(code.tree());
    let mut keys = Vec::new();
    let mut edits = Edits::default();
    for n in &nodes {
        for (name, init) in initialized_vars(n) {
            if call_of(init, "GlobalKey").is_some() && type_args(&code, init).contains("FormState")
            {
                keys.push(name.to_string());
                edits.replace(n.range.clone(), "");
            }
        }
    }
    if keys.is_empty() {
        return None;
    }
    let is_key = |n: &Node| n.ident().is_some_and(|i| keys.iter().any(|k| k == i));
    for n in &nodes {
        match &n.kind {
            // `_formKey.currentState!.validate()` / `?.validate()`
            Kind::Member { target, name, null_safe: false }
                if name == "currentState" && is_key(target) =>
            {
                let rest = &src[n.range.end..];
                let mut j = usize::from(rest.starts_with('!'));
                if rest[j..].starts_with("?.") {
                    j += 2;
                } else if rest[j..].starts_with('.') {
                    j += 1;
                } else {
                    continue;
                }
                edits.replace(n.range.start..n.range.end + j, "Form.of(context).");
            }
            // `key: _formKey,`
            Kind::Named { name, value } if name == "key" && is_key(value) => {
                edits.replace(arg_with_comma(&code, n), "");
            }
            _ => {}
        }
    }
    edits.apply(src)
}

/// `ValueKey('name')` / `const ValueKey('name')` -> `name`.
fn value_key_name(n: &Node) -> Option<String> {
    let args = call_of(n, "ValueKey")?;
    match &args.first()?.kind {
        Kind::Str(v, _) => Some(v.clone()),
        _ => None,
    }
}

/// Forms keyed with `ValueKey('form-id')` are agent-fillable forms (`useTool(form: ...)`):
/// their `ValueKey`-keyed fields become named form inputs.
///
/// * `Form(key: ValueKey('f'), ...)` -> `Form(id: 'f', ...)`
/// * `TextFormField(key: ValueKey('n'), decoration: InputDecoration(labelText: l), validator: ...,
///   ...)` -> `TextField(name: 'n', label: l, required: true, ...)`
/// * `SwitchListTile(key: ValueKey('n'), title: Text(l), ...)` -> `Switch(name: 'n', label: l,
///   ...)`
pub(super) fn named_form_fields(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let mut edits = Edits::default();
    for form in all(code.tree()) {
        let Some(args) = call_of(form, "Form") else { continue };
        let Some(key) =
            args.iter().find(|a| matches!(&a.kind, Kind::Named { name, .. } if name == "key"))
        else {
            continue;
        };
        let Some(id) = named(args, "key").and_then(value_key_name) else { continue };
        edits.replace(key.range.clone(), format!("id: {}", dart_quote(&id)));
        for field in all(form) {
            for widget in ["TextFormField", "SwitchListTile"] {
                let Some(fargs) = call_of(field, widget) else { continue };
                let Some(name) = named(fargs, "key").and_then(value_key_name) else { continue };
                let mut parts = vec![format!("name: {}", dart_quote(&name))];
                for a in fargs {
                    let Kind::Named { name: arg, value } = &a.kind else {
                        parts.push(code.text(&a.range).to_string());
                        continue;
                    };
                    match arg.as_str() {
                        "key" => {}
                        "decoration" => {
                            let label = value
                                .without_const()
                                .call()
                                .and_then(|(_, d)| named(d, "labelText"))
                                .map(|l| code.text(&l.range).to_string());
                            if let Some(l) = label {
                                parts.push(format!("label: {l}"));
                            }
                        }
                        "title" => {
                            if let Some(Kind::Str(l, _)) =
                                call_of(value, "Text").and_then(|t| t.first()).map(|t| &t.kind)
                            {
                                parts.push(format!("label: {}", dart_quote(l)));
                            }
                        }
                        "initialValue" => parts.push(format!("value: {}", code.text(&value.range))),
                        "validator" => parts.push("required: true".to_string()),
                        _ => parts.push(code.text(&a.range).to_string()),
                    }
                }
                let out = if widget == "TextFormField" { "TextField" } else { "Switch" };
                edits.replace(field.range.clone(), format!("{out}({})", parts.join(",\n ")));
            }
        }
    }
    edits.apply(src)
}

// ---------------------------------------------------------------------------
// Text input: `TextEditingController` fields become string state
// ---------------------------------------------------------------------------

const TEXT_FIELDS: &[&str] = &["TextField", "TextFormField"];

/// `late TextEditingController _c;` assigned once in `initState`
/// (`_c = TextEditingController(text: x);`) is the same field as one initialized at its
/// declaration: the assignment moves into the declaration, so [`text_controllers`] sees one
/// idiom.
pub(super) fn late_controller_inits(src: &str) -> Option<String> {
    const CTRL: &str = "TextEditingController";
    let code = DartCode::new(src);
    let nodes = all(code.tree());
    let mut late: Vec<(&str, Range<usize>)> = Vec::new();
    for n in &nodes {
        let Kind::VarDecl(vars) = &n.kind else { continue };
        let [v] = vars.as_slice() else { continue };
        let Kind::Variable { name, init: None, .. } = &v.kind else { continue };
        if code.text(&n.range).contains(CTRL) {
            late.push((name.as_str(), n.range.clone()));
        }
    }
    if late.is_empty() {
        return None;
    }
    let mut edits = Edits::default();
    let mut done: Vec<&str> = Vec::new();
    for n in &nodes {
        let Kind::Function { name, body, .. } = &n.kind else { continue };
        if name != "initState" {
            continue;
        }
        for m in all(body) {
            let Kind::Group { tag: "assign", children } = &m.kind else { continue };
            let [lhs, rhs] = children.as_slice() else { continue };
            let Some(target) = lhs.ident() else { continue };
            let Some((field, decl)) = late.iter().find(|(l, _)| *l == target) else { continue };
            if done.contains(field) || call_of(rhs, CTRL).is_none() || code.text(&m.range).contains("..") {
                continue;
            }
            done.push(field);
            edits.replace(decl.clone(), format!("{CTRL} {field} = {};", code.text(&rhs.range)));
            let end = if src[m.range.end..].starts_with(';') { m.range.end + 1 } else { m.range.end };
            edits.replace(m.range.start..end, "");
        }
    }
    if done.is_empty() {
        return None;
    }
    edits.apply(src)
}

/// Whether a listener closure only asks for a rebuild (`() { setState(() {}); }`), which
/// reactive state makes redundant.
fn is_rebuild_only_listener(text: &str) -> bool {
    let t: String = text.split_whitespace().collect();
    matches!(
        t.as_str(),
        "(){setState((){});}" | "(){setState((){})}" | "()=>setState((){})" | "(){setState((){});};"
    )
}

pub(super) fn text_controllers(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let paths = with_paths(code.tree());
    let mut ctrls: Vec<String> = Vec::new();
    let mut edits = Edits::default();
    for (n, _) in &paths {
        for (name, init) in initialized_vars(n) {
            let Some(args) = call_of(init, "TextEditingController") else { continue };
            let value =
                named(args, "text").map_or("''".to_string(), |a| code.text(&a.range).to_string());
            ctrls.push(name.to_string());
            edits.replace(n.range.clone(), format!("String {name} = {value};"));
        }
    }
    if ctrls.is_empty() {
        return None;
    }
    let is_ctrl = |n: &Node| n.ident().is_some_and(|i| ctrls.iter().any(|c| c == i));
    // `c.addListener(f)` with a listener that does more than rebuild: `f` runs whenever the
    // field bound to `c` changes its text (Flutter notifies listeners on every edit).
    let mut listeners: Vec<(String, String)> = Vec::new();
    for (n, path) in &paths {
        let Kind::Member { target, name, null_safe: false } = &n.kind else { continue };
        if name != "addListener" || !is_ctrl(target) {
            continue;
        }
        let Some(Kind::Call { args, .. }) = path.last().map(|p| &p.kind) else { continue };
        if let [listener] = args.as_slice() {
            let text = code.text(&listener.range).trim().to_string();
            if !is_rebuild_only_listener(&text) {
                let call = if listener.ident().is_some() { format!("{text}()") } else { format!("({text})()") };
                listeners.push((target.ident().unwrap_or("").to_string(), call));
            }
        }
    }
    for (n, path) in &paths {
        let parent = path.last().copied();
        match &n.kind {
            Kind::Member { target, name, null_safe: false } if is_ctrl(target) => {
                let id = target.ident().unwrap_or("");
                let rest = src[n.range.end..].trim_start();
                match name.as_str() {
                    // `c.text = v` -> `c = v`
                    "text" if rest.starts_with('=') && !rest.starts_with("==") => {
                        let eq = n.range.end + (src[n.range.end..].len() - rest.len()) + 1;
                        edits.replace(n.range.start..eq, format!("{id} ="));
                    }
                    "text" => edits.replace(n.range.clone(), id.to_string()),
                    // `c.clear()` -> `c = ''`
                    "clear" => {
                        if let Some(p) = parent.filter(
                            |p| matches!(&p.kind, Kind::Call { args, .. } if args.is_empty()),
                        ) {
                            edits.replace(p.range.clone(), format!("{id} = ''"));
                        }
                    }
                    // `c.addListener(() { setState(() {}); });` -> nothing: the text is state.
                    // Any other listener runs from the bound field's `onChanged` (below), so the
                    // registration and its `removeListener` go away too.
                    "addListener" | "removeListener" => {
                        if let Some(p) = parent {
                            if let Kind::Call { args, .. } = &p.kind {
                                if let [_listener] = args.as_slice() {
                                    {
                                        let end = if src[p.range.end..].starts_with(';') {
                                            p.range.end + 1
                                        } else {
                                            p.range.end
                                        };
                                        edits.replace(p.range.start..end, "");
                                    }
                                }
                            }
                        }
                    }
                    // `c.dispose();` -> nothing
                    "dispose" => {
                        if let Some(p) = parent.filter(
                            |p| matches!(&p.kind, Kind::Call { args, .. } if args.is_empty()),
                        ) {
                            let end = if src[p.range.end..].starts_with(';') {
                                p.range.end + 1
                            } else {
                                p.range.end
                            };
                            if end > p.range.end {
                                edits.replace(p.range.start..end, "");
                            }
                        }
                    }
                    _ => {}
                }
            }
            // `controller: c` on a text field -> `value: c` (+ an `onChanged` that writes it).
            Kind::Named { name, value } if name == "controller" && is_ctrl(value) => {
                let Some(field) = parent else { continue };
                let Some((callee, fargs)) = field.call() else { continue };
                if !callee.ident().is_some_and(|c| TEXT_FIELDS.contains(&c)) {
                    continue;
                }
                let id = value.ident().unwrap_or("");
                let notify: String = listeners
                    .iter()
                    .filter(|(c, _)| c == id)
                    .map(|(_, call)| format!(" {call};"))
                    .collect();
                match named(fargs, "onChanged") {
                    // The field's own `onChanged` also writes the text, then does its own work
                    // (a rebuild-only `(_) => setState(() {})` is just the write).
                    Some(on_changed) => {
                        let arg = fargs.iter().find(|a| {
                            matches!(&a.kind, Kind::Named { name, .. } if name == "onChanged")
                        });
                        let merged = merge_text_write_into_on_changed(&code, on_changed, id, &notify);
                        if let (Some(arg), Some(merged)) = (arg, merged) {
                            edits.replace(n.range.clone(), format!("value: {id}"));
                            edits.replace(arg.range.clone(), format!("onChanged: {merged}"));
                        } else {
                            edits.replace(n.range.clone(), format!("value: {id}"));
                        }
                    }
                    None if notify.is_empty() => edits.replace(
                        n.range.clone(),
                        format!("value: {id},\n onChanged: (val) => setState(() => {id} = val)"),
                    ),
                    None => edits.replace(
                        n.range.clone(),
                        format!("value: {id},\n onChanged: (val) {{ setState(() => {id} = val);{notify} }}"),
                    ),
                }
            }
            _ => {}
        }
    }
    let out = edits.apply(src)?;
    // Drop `dispose()` overrides left with only `super.dispose();`.
    Some(strip_empty_dispose(&out))
}

/// A text field's `onChanged` closure that first stores the new text in the controller's state
/// `id`, then runs `notify` (the controller's listeners) and the closure's own body. `None` when
/// the handler isn't a closure (a tear-off keeps its plain form).
fn merge_text_write_into_on_changed(
    code: &DartCode,
    on_changed: &Node,
    id: &str,
    notify: &str,
) -> Option<String> {
    let Kind::Closure { params, body } = &on_changed.kind else { return None };
    let param = code.text(params).trim().trim_start_matches('(').trim_end_matches(')').trim();
    let param = param.split_whitespace().last().unwrap_or("");
    let p = if param.is_empty() || param == "_" { "__aeText" } else { param };
    let own = code.text(&body.range).trim();
    let rebuild_only = is_rebuild_only_listener(&format!("(){{{own};}}"))
        || is_rebuild_only_listener(&format!("(){own}"));
    let own_stmts = if rebuild_only {
        String::new()
    } else if matches!(body.kind, Kind::Block(_)) {
        own.trim_start_matches('{').trim_end_matches('}').trim().to_string()
    } else {
        format!("{own};")
    };
    Some(format!("({p}) {{ setState(() => {id} = {p});{notify} {own_stmts} }}"))
}

fn strip_empty_dispose(src: &str) -> String {
    let code = DartCode::new(src);
    let mut edits = Edits::default();
    let nodes = all(code.tree());
    for (k, n) in nodes.iter().enumerate() {
        let Kind::Function { name, body, getter: false, params } = &n.kind else { continue };
        if name != "dispose"
            || code.text(params).trim() != "()"
            || !code.text(&n.range).starts_with("void")
        {
            continue;
        }
        let Kind::Block(_) = &body.kind else { continue };
        let inner: String =
            code.text(&(body.range.start + 1..body.range.end - 1)).split_whitespace().collect();
        if inner == "super.dispose();" || inner.is_empty() {
            // With a directly preceding `@override`.
            let start = nodes[..k]
                .iter()
                .rev()
                .find(|p| {
                    p.range.end <= n.range.start
                        && matches!(&p.kind, Kind::Annotation { name, .. } if name == "override")
                })
                .filter(|p| src[p.range.end..n.range.start].trim().is_empty())
                .map_or(n.range.start, |p| p.range.start);
            edits.replace(start..n.range.end, "");
        }
    }
    edits.apply(src).unwrap_or_else(|| src.to_string())
}

/// `TextField(onChanged: (v) => setState(() => name = v))` mirrors `name`, so bind it as the
/// field's value (`value: name`), matching a controlled `<input>`.
pub(super) fn controlled_text_fields(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let mut edits = Edits::default();
    for n in all(code.tree()) {
        let Some((callee, args)) = n.call() else { continue };
        if callee.ident() != Some("TextField") {
            continue;
        }
        if named(args, "value").is_some() || named(args, "controller").is_some() {
            continue;
        }
        let Some(arg) = args
            .iter()
            .find(|a| matches!(&a.kind, Kind::Named { name, .. } if name == "onChanged"))
        else {
            continue;
        };
        let Kind::Named { value: cb, .. } = &arg.kind else { continue };
        let Some(param) = single_param(&code, cb) else { continue };
        let Kind::Closure { body, .. } = &cb.kind else { continue };
        let Some((target, value)) = arrow_set_state(body) else { continue };
        let (Some(target), Some(v)) = (target.ident(), value.ident()) else { continue };
        if v != param {
            continue;
        }
        edits.replace(arg.range.start..arg.range.start, format!("value: {target},\n "));
    }
    edits.apply(src)
}

// ---------------------------------------------------------------------------
// Session hand-off and entities
// ---------------------------------------------------------------------------

/// The field a declaration annotated with `annotation` declares: `(annotation node, its
/// declaration, field name)`.
fn annotated_fields<'a>(
    nodes: &[&'a Node],
    annotation: &[&str],
) -> Vec<(&'a Node, &'a Node, String)> {
    let mut out = Vec::new();
    for (k, n) in nodes.iter().enumerate() {
        let Kind::Annotation { name, .. } = &n.kind else { continue };
        if !annotation.contains(&name.as_str()) {
            continue;
        }
        // The next declaration after the annotation (other annotations may come between).
        let decl = nodes[k + 1..]
            .iter()
            .find(|d| d.range.start >= n.range.end && matches!(d.kind, Kind::VarDecl(_)));
        let Some(decl) = decl else { continue };
        let Kind::VarDecl(vars) = &decl.kind else { continue };
        if let Some(Kind::Variable { name, .. }) = vars.first().map(|v| &v.kind) {
            out.push((*n, *decl, name.clone()));
        }
    }
    out
}

/// A `@SessionState` field the screen only writes (`setState(() => selectedId = id)`, never
/// read) is a hand-off to another screen: write the session key without binding state here.
pub(super) fn write_only_session_state(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let paths = with_paths(code.tree());
    let nodes: Vec<&Node> = paths.iter().map(|(n, _)| *n).collect();
    for (ann, decl, name) in annotated_fields(&nodes, &["SessionState"]) {
        let Kind::Annotation { args, .. } = &ann.kind else { continue };
        let key = match args.first().map(|a| &a.kind) {
            Some(Kind::Str(k, _)) => k.clone(),
            _ => name.clone(),
        };
        // Every other use must be `setState(() => name = value)`.
        let mut writes = Vec::new();
        let mut other_use = false;
        for (n, path) in &paths {
            if n.ident() != Some(name.as_str())
                || decl.range.start <= n.range.start && n.range.end <= decl.range.end
            {
                continue;
            }
            let set_state = path.iter().rev().nth(2).copied();
            match set_state.and_then(|s| arrow_set_state(s).map(|(t, v)| (s, t, v))) {
                Some((s, t, v)) if std::ptr::eq(t, *n) => {
                    writes.push((s.range.clone(), code.text(&v.range).to_string()))
                }
                _ => {
                    other_use = true;
                    break;
                }
            }
        }
        if other_use || writes.is_empty() {
            continue;
        }
        let mut edits = Edits::default();
        edits.replace(ann.range.start..decl.range.end, "");
        for (range, value) in writes {
            edits.replace(range, format!("Aether.session.set({}, {value})", dart_quote(&key)));
        }
        return edits.apply(src);
    }
    None
}

/// `@Entity` fields: `(annotation, field, updater)`.
fn entity_fields<'a>(
    code: &DartCode,
    nodes: &[&'a Node],
) -> Vec<(&'a Node, String, Option<String>)> {
    annotated_fields(nodes, &["Entity", "EntityResource"])
        .into_iter()
        .filter_map(|(ann, _, field)| {
            let Kind::Annotation { args, .. } = &ann.kind else { return None };
            if !code.text(&ann.range).contains('(') {
                return None;
            }
            let updater = named(args, "updater").and_then(|a| match &a.kind {
                Kind::Str(v, _) => Some(v.clone()),
                _ => None,
            });
            Some((ann, field, updater))
        })
        .collect()
}

/// `@Entity` fields and their updaters (`updater:`, else `update<Field>`).
pub(super) fn entity_updater_names(code: &DartCode, nodes: &[&Node]) -> Vec<(String, String)> {
    entity_fields(code, nodes)
        .into_iter()
        .map(|(_, field, updater)| {
            let u = updater.unwrap_or_else(|| format!("update{}", capitalize(&field)));
            (field, u)
        })
        .collect()
}

/// `@Entity('t', key: id)` without `updater:` -> `updater: 'update<Field>'`.
pub(super) fn entity_updaters(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let nodes = all(code.tree());
    let mut edits = Edits::default();
    for (ann, field, updater) in entity_fields(&code, &nodes) {
        let Kind::Annotation { args, .. } = &ann.kind else { continue };
        if updater.is_some() || named(args, "updater").is_some() {
            continue;
        }
        let close = ann.range.end - 1;
        let sep = if prev_char(&code, close) == Some(',') { " " } else { ", " };
        edits.replace(close..close, format!("{sep}updater: 'update{}'", capitalize(&field)));
    }
    edits.apply(src)
}

// ---------------------------------------------------------------------------
// Camera scanner
// ---------------------------------------------------------------------------

/// `MobileScanner(controller: MobileScannerController(facing: f), onDetect: (capture) {...})`
/// (optionally first in a `Stack` whose remaining children overlay it) -> `CameraPreview(...)`.
pub(super) fn mobile_scanner(src: &str) -> Option<String> {
    if !src.contains("MobileScanner") && !src.contains("CameraFacing") {
        return None;
    }
    let code = DartCode::new(src);
    let nodes = all(code.tree());
    let mut facing_edits = Edits::default();
    // Fields typed `CameraFacing` become strings.
    let mut facing_fields: Vec<String> = Vec::new();
    for n in &nodes {
        let Kind::VarDecl(vars) = &n.kind else { continue };
        let Some(Kind::Variable { name, name_range, init: Some(_) }) =
            vars.first().map(|v| &v.kind)
        else {
            continue;
        };
        let head = &src[n.range.start..name_range.start];
        if head.trim_end().ends_with("CameraFacing") {
            let at = n.range.start + head.trim_end().len() - "CameraFacing".len();
            facing_fields.push(name.clone());
            facing_edits.replace(at..at + "CameraFacing".len(), "String");
        }
    }
    for n in &nodes {
        match &n.kind {
            // `CameraFacing.front` -> `'front'`
            Kind::Member { target, name, null_safe: false }
                if target.ident() == Some("CameraFacing") =>
            {
                facing_edits.replace(n.range.clone(), format!("'{name}'"));
            }
            // `facing.name` -> `facing`
            Kind::Member { target, name, null_safe: false }
                if name == "name"
                    && target.ident().is_some_and(|t| facing_fields.iter().any(|f| f == t)) =>
            {
                facing_edits.replace(target.range.end..n.range.end, "");
            }
            _ => {}
        }
    }
    let after_facing = facing_edits.apply(src);
    let cur_src = after_facing.as_deref().unwrap_or(src);
    if !cur_src.contains("MobileScanner") {
        return after_facing;
    }
    let code = DartCode::new(cur_src);
    let nodes = all(code.tree());
    let mut edits = Edits::default();
    for n in &nodes {
        let Some(args) = call_of(n, "Stack") else { continue };
        let Some(children) = named(args, "children") else { continue };
        let Kind::List(kids) = &children.kind else { continue };
        let Some(first) = kids.first() else { continue };
        if call_of(first, "MobileScanner").is_none() {
            continue;
        }
        let overlay = match kids.len() {
            1 => None,
            2 => Some(code.text(&kids[1].range).to_string()),
            _ => Some(format!(
                "Stack(children: [{}])",
                kids[1..].iter().map(|k| code.text(&k.range)).collect::<Vec<_>>().join(", ")
            )),
        };
        let Some(preview) = camera_preview(&code, first, overlay) else { continue };
        edits.replace(n.range.clone(), preview);
    }
    for n in &nodes {
        if call_of(n, "MobileScanner").is_some() {
            if let Some(preview) = camera_preview(&code, n, None) {
                edits.replace(n.range.clone(), preview);
            }
        }
    }
    edits.apply(cur_src).or(after_facing)
}

fn camera_preview(code: &DartCode, n: &Node, overlay: Option<String>) -> Option<String> {
    let args = call_of(n, "MobileScanner")?;
    let mut parts = Vec::new();
    let facing = named(args, "controller")
        .and_then(|c| c.without_const().call())
        .and_then(|(_, ca)| named(ca, "facing"))
        .map(|f| code.text(&f.range).to_string());
    parts.push(format!("facing: {}", facing.unwrap_or_else(|| "'back'".to_string())));
    if let Some(cb) = named(args, "onDetect") {
        let param = single_param(code, cb).unwrap_or("capture").to_string();
        let body = code
            .text(&cb.range)
            .replace(&format!("{param}.barcodes.first.rawValue"), &format!("{param}['data']"))
            .replace(&format!("{param}.barcodes.first.displayValue"), &format!("{param}['data']"));
        parts.push(format!("onBarcodeScanned: {body}"));
    }
    if let Some(o) = overlay {
        parts.push(format!("child: {o}"));
    }
    Some(format!("CameraPreview({})", parts.join(",\n ")))
}

// ---------------------------------------------------------------------------
// In-page anchors
// ---------------------------------------------------------------------------

/// In-page navigation with `GlobalKey`s:
///
/// ```dart
/// final featuresKey = GlobalKey();
/// ... Container(key: featuresKey, ...)
/// ... onPressed: () => Scrollable.ensureVisible(featuresKey.currentContext!, duration: ...)
/// ```
///
/// -> `key: const ValueKey('features')` on the section and a `#features` anchor navigation.
///
/// A map of keys built from a list (`final keys = {for (final s in sections) s: GlobalKey()};`,
/// with `key: keys[s]` and `Scrollable.ensureVisible(keys[s]!.currentContext!)`) works the same
/// way, with one anchor per entry: `ValueKey('keys-$s')` and `#keys-$s`.
pub(super) fn scroll_anchors(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let paths = with_paths(code.tree());
    let mut keys: Vec<String> = Vec::new();
    let mut key_maps: Vec<String> = Vec::new();
    let mut edits = Edits::default();
    for (n, _) in &paths {
        for (name, init) in initialized_vars(n) {
            // `final x = GlobalKey();` (no type arguments, no arguments)
            if call_of(init, "GlobalKey").is_some_and(<[Node]>::is_empty)
                && type_args(&code, init).is_empty()
            {
                keys.push(name.to_string());
                edits.replace(n.range.clone(), "");
            } else if is_global_key_map(code.text(&init.range)) && only_indexed(src, name) {
                key_maps.push(name.to_string());
                edits.replace(n.range.clone(), "");
            }
        }
    }
    if keys.is_empty() && key_maps.is_empty() {
        return None;
    }
    // The anchor a key expression names, as the text of a Dart string literal's contents: a
    // fixed id for a key field, and an interpolated one for an entry of a key map.
    let anchor = |n: &Node| -> Option<String> {
        if let Some(id) = n.ident().filter(|i| keys.iter().any(|k| k == i)).map(super::anchor_id) {
            return Some(id);
        }
        let mut t = n;
        while let Kind::Group { tag: "assert", children } = &t.kind {
            t = &children[0];
        }
        match &t.kind {
            Kind::Group { tag: "index", children } if children.len() == 2 => {
                let map = children[0].ident().filter(|i| key_maps.iter().any(|k| k == i))?;
                Some(format!("{}-${{{}}}", super::anchor_id(map), code.text(&children[1].range)))
            }
            _ => None,
        }
    };
    for (n, path) in &paths {
        match &n.kind {
            Kind::Named { name, value } if name == "key" => {
                if let Some(id) = anchor(value) {
                    let konst = if id.contains("${") { "" } else { "const " };
                    edits.replace(value.range.clone(), format!("{konst}ValueKey('{id}')"));
                }
            }
            Kind::Call { callee, args }
                if callee.qualified() == Some(("Scrollable", "ensureVisible")) =>
            {
                // `featuresKey.currentContext!` / `keys[s]!.currentContext!`
                let key = positional(args).first().and_then(|a| {
                    let mut t = *a;
                    loop {
                        if let Some(id) = anchor(t) {
                            return Some(id);
                        }
                        match &t.kind {
                            Kind::Group { tag: "assert", children } => t = &children[0],
                            Kind::Member { target, .. } => t = target,
                            _ => return None,
                        }
                    }
                });
                let Some(id) = key else { continue };
                let target = match path.last() {
                    Some(p) if matches!(&p.kind, Kind::Prefix { op, .. } if op == "await") => {
                        p.range.clone()
                    }
                    _ => n.range.clone(),
                };
                edits.replace(target, format!("Navigator.of(context).pushNamed('#{id}')"));
            }
            _ => {}
        }
    }
    edits.apply(src)
}

/// Whether every use of `name` in `src` after its declaration is an index (`name[...]`): the
/// key-map idiom removes the declaration, so any other use (`name.length`) keeps it as written.
fn only_indexed(src: &str, name: &str) -> bool {
    let bytes = src.as_bytes();
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    let mut uses = src.match_indices(name).filter(|(i, _)| {
        let before_ok = *i == 0 || !is_ident(bytes[i - 1]);
        let end = i + name.len();
        before_ok && (end >= bytes.len() || !is_ident(bytes[end]))
    });
    uses.next(); // the declaration
    uses.all(|(i, _)| src[i + name.len()..].trim_start().starts_with('['))
}

/// `{for (final s in xs) s: GlobalKey()}` (optionally typed `<String, GlobalKey>{...}`): one new
/// key per element of a list.
fn is_global_key_map(init: &str) -> bool {
    let t = init.trim();
    let t = match t.find('{') {
        Some(i) if t[..i].trim().is_empty() || t[..i].trim().starts_with('<') => &t[i..],
        _ => return false,
    };
    let Some(inner) = t.strip_prefix('{').and_then(|r| r.strip_suffix('}')) else { return false };
    let inner = inner.trim().trim_end_matches(',').trim();
    let Some(rest) = inner.strip_prefix("for") else { return false };
    let rest = rest.trim_start();
    if !rest.starts_with('(') {
        return false;
    }
    let mut depth = 0i32;
    let mut close = None;
    for (i, c) in rest.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(close) = close else { return false };
    let body = rest[close + 1..].trim();
    body.split_once(':').is_some_and(|(_, v)| {
        let v = v.trim();
        v == "GlobalKey()" || (v.starts_with("GlobalKey<") && v.ends_with(">()"))
    })
}
