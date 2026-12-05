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

//! Widget-level idioms, lowered on the parsed tree.
//!
//! Every [`WidgetNode`] the parser builds passes through [`lower_parsed_widget`]. A registry
//! keyed by the Flutter constructor ([`IDIOMS`]) matches the call's arguments structurally
//! ([`Call`], [`Ex`]) and returns the internal call the lowering understands (`DataTable` ->
//! table sections, `SegmentedButton` -> `SegmentedControl`, `SvgPicture` -> `SvgImage`, ...),
//! which is parsed into the node that replaces it. Nothing is rewritten outside the matched
//! call, and a call whose shape an idiom owns but cannot map is reported at the call's own
//! span ([`Lowered::Unsupported`]): an error, not a fatal one, so the permissive profile still
//! emits the generic lowering.
//!
//! The groups live in [`controls`], [`media`], and [`tables`]; native view package calls
//! lower as their manifests say ([`native_views`]); [`captions`] is the one rule
//! that reads siblings (a header right before a table is its caption).

mod captions;
mod controls;
mod media;
mod native_views;
mod tables;

use crate::ast::WidgetNode;
use crate::diag::{DartDiagnosticSink, Severity, Span};
use crate::syntax::{DartCode, Kind, Node};
use std::cell::RefCell;
use std::collections::HashSet;

// ---------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------

/// What an idiom makes of a call it owns.
pub(super) enum Lowered {
    /// Not this idiom's shape (or already lowered); the call is left as it is.
    Keep,
    /// The internal call that replaces it.
    Replace(String),
    /// The idiom owns the call but cannot map this shape.
    Unsupported { code: &'static str, message: String },
}

impl Lowered {
    fn unsupported(message: impl Into<String>) -> Self {
        Self::Unsupported { code: UNSUPPORTED_IDIOM, message: message.into() }
    }
}

/// The diagnostic for an idiom whose shape cannot be mapped.
pub(crate) const UNSUPPORTED_IDIOM: &str = "AE2013";

struct Idiom {
    /// The constructors (without a `.named` suffix) this idiom matches.
    owns: &'static [&'static str],
    lower: fn(&Call) -> Lowered,
}

const BUTTONS: &[&str] =
    &["ElevatedButton", "FilledButton", "OutlinedButton", "TextButton", "IconButton"];

/// In application order. A replacement is matched again from the top until no idiom changes
/// it, so an idiom whose output another idiom owns (`Semantics(label:, child: FilledButton(...))`
/// -> `FilledButton(semanticLabel:, ...)`) composes.
const IDIOMS: &[Idiom] = &[
    Idiom { owns: &["SvgPicture"], lower: media::svg_picture },
    Idiom { owns: &["Link"], lower: media::url_launcher_link },
    Idiom { owns: &["ExpansionTile"], lower: controls::expansion_tile },
    Idiom { owns: &["AnimatedCrossFade"], lower: controls::animated_cross_fade },
    Idiom { owns: &["VideoView", "AudioView"], lower: media::media_view },
    Idiom { owns: &["WebViewWidget"], lower: media::web_view },
    Idiom { owns: &["StyledText"], lower: controls::styled_text },
    Idiom { owns: BUTTONS, lower: controls::button_style },
    Idiom { owns: BUTTONS, lower: controls::disabled_button },
    Idiom { owns: &["Semantics"], lower: controls::semantics_on_control },
    Idiom { owns: &["SizedBox"], lower: controls::sized_progress },
    Idiom { owns: &["LinearProgressIndicator"], lower: controls::linear_progress },
    Idiom { owns: &["SegmentedButton"], lower: controls::segmented_button },
    Idiom { owns: &["DropdownButton"], lower: controls::dropdown_button },
    Idiom { owns: &["CheckboxListTile"], lower: controls::checkbox_list_tile },
    Idiom { owns: &["InputDatePickerFormField"], lower: controls::date_picker_field },
    Idiom { owns: &["SfLinearGauge"], lower: controls::linear_gauge },
    Idiom { owns: &["TableView"], lower: tables::table_view },
    Idiom { owns: &["DataTable"], lower: tables::data_table },
    Idiom { owns: &["DataRow"], lower: tables::data_row },
    Idiom { owns: &["DataColumn"], lower: tables::data_column },
    Idiom { owns: &["DataCell"], lower: tables::data_cell },
    Idiom { owns: &["Table"], lower: tables::semantic_table },
];

fn owned(widget_type: &str) -> bool {
    let base = widget_type.split('.').next().unwrap_or(widget_type);
    IDIOMS.iter().any(|i| i.owns.contains(&base)) || native_view_package(base).is_some()
}

/// The native view package whose component Flutter authors write as `name`.
fn native_view_package(name: &str) -> Option<&'static aether_native_view_registry::BuiltinPackage> {
    aether_native_view_registry::by_dialect_name(native_views::DIALECT, name)
}

/// Lowers the call `code` through the registry: `Ok(None)` when no idiom changes it.
pub(super) fn lower_call_code(code: &DartCode) -> Result<Option<String>, (&'static str, String)> {
    let mut cur_ex = Ex::from_code(code.clone());
    let mut cur_text: Option<String> = None;
    'rounds: for _ in 0..8 {
        let Some(call) = cur_ex.call() else { break };
        let statics = IDIOMS.iter().filter(|i| i.owns.contains(&call.name.as_str()));
        let package = native_view_package(&call.name);
        let results = statics
            .map(|idiom| (idiom.lower)(&call))
            .chain(package.map(|pkg| native_views::native_view(&call, pkg)));
        for result in results {
            match result {
                Lowered::Keep => {}
                Lowered::Replace(next) => {
                    if cur_ex.text() == next {
                        break 'rounds;
                    }
                    cur_ex = Ex::new(&next);
                    cur_text = Some(next);
                    continue 'rounds;
                }
                Lowered::Unsupported { code, message } => return Err((code, message)),
            }
        }
        break;
    }
    Ok(cur_text)
}

/// Lowers the call `text` through the registry: `Ok(None)` when no idiom changes it.
#[cfg(test)]
pub(super) fn lower_call_text(text: &str) -> Result<Option<String>, (&'static str, String)> {
    lower_call_code(&DartCode::new(text.trim()))
}

/// The parser's hook: lowers `node` if an idiom owns it, then attaches table captions.
pub(crate) fn lower_parsed_widget(node: WidgetNode) -> WidgetNode {
    let mut node = node;
    if owned(&node.widget_type) {
        match lower_call_code(&node.raw_source) {
            Ok(Some(text)) => {
                if let Some(lowered) = reparse(&node.raw_source, &text, node.span) {
                    node = lowered;
                }
            }
            Ok(None) => {}
            Err((code, message)) => record(code, message, node.span, node.raw_source.as_str()),
        }
    }
    captions::attach(&mut node);
    node
}

/// Parses the internal call `text` into the node that replaces `orig` at `span`. The new node
/// itself is not matched again (it is already lowered); its arguments are, as they are parsed,
/// with their source map projected from `orig`.
fn reparse(orig: &DartCode, text: &str, span: Span) -> Option<WidgetNode> {
    let file = orig.file().rewrite_slice(orig.range(), text.to_string());
    let code = DartCode::from_file(file);
    let parsed = crate::parser::parse_widget_node(&code);
    parsed.map(|mut n| {
        n.span = span;
        n
    })
}

// ---------------------------------------------------------------------------
// Diagnostics
// ---------------------------------------------------------------------------

#[derive(Default)]
struct State {
    collecting: bool,
    pending: Vec<(&'static str, String, Span)>,
    seen: HashSet<(&'static str, String, String)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn record(code: &'static str, message: String, span: Span, raw: &str) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.collecting {
            return;
        }
        // A call copied into a replacement is parsed again: report it once, at the first
        // (authored) span.
        if !s.seen.insert((code, message.clone(), raw.to_string())) {
            return;
        }
        s.pending.push((code, message, span));
    });
}

/// Collects idiom diagnostics for one compilation; [`IdiomDiagnostics::drain`] moves them into
/// the compilation's sink.
pub(crate) struct IdiomDiagnostics(());

impl IdiomDiagnostics {
    pub(crate) fn begin() -> Self {
        STATE.with(|s| *s.borrow_mut() = State { collecting: true, ..State::default() });
        Self(())
    }

    pub(crate) fn drain(&self, file: &str, sink: &mut DartDiagnosticSink) {
        let pending = STATE.with(|s| std::mem::take(&mut s.borrow_mut().pending));
        for (code, message, span) in pending {
            sink.report(code, Severity::Error, file, span, message, None);
        }
    }
}

impl Drop for IdiomDiagnostics {
    fn drop(&mut self) {
        STATE.with(|s| *s.borrow_mut() = State::default());
    }
}

// ---------------------------------------------------------------------------
// Expression views
// ---------------------------------------------------------------------------

/// A Dart expression as written (an argument value, a list item), backed by [`DartCode`].
#[derive(Clone, Debug)]
pub(super) struct Ex {
    code: DartCode,
}

impl Ex {
    pub(super) fn new(text: &str) -> Self {
        Self { code: DartCode::new(text.trim()) }
    }

    pub(super) fn from_code(code: DartCode) -> Self {
        Self { code }
    }

    pub(super) fn code(&self) -> &DartCode {
        &self.code
    }

    pub(super) fn node(&self) -> &Node {
        self.code.expr()
    }

    pub(super) fn text(&self) -> &str {
        self.code.as_str()
    }

    pub(super) fn sub_node(&self, n: &Node) -> Ex {
        Self { code: self.code.sub(n) }
    }

    /// The value of a lone string literal.
    pub(super) fn string_lit(&self) -> Option<&str> {
        match &self.node().kind {
            Kind::Str(s, _) => Some(s.as_str()),
            _ => None,
        }
    }

    /// First string literal inside this expression.
    pub(super) fn first_string_lit(&self) -> Option<String> {
        let mut found = None;
        self.node().walk(&mut |n| {
            if found.is_none() {
                if let Kind::Str(s, _) = &n.kind {
                    found = Some(s.clone());
                }
            }
        });
        found
    }

    pub(super) fn is_null(&self) -> bool {
        matches!(&self.node().kind, Kind::Lit) && self.text() == "null"
    }

    /// The constructor call this whole expression is (`Foo(...)`, `const Foo.bar<T>(...)`).
    pub(super) fn call(&self) -> Option<Call> {
        self.call_at(self.node())
    }

    pub(super) fn call_at(&self, node: &Node) -> Option<Call> {
        let (callee, args) = node.without_const().call()?;
        let (name, ctor) = match &callee.kind {
            Kind::Ident(n) => (n.clone(), None),
            Kind::Member { target, name, null_safe: false } => {
                (target.ident()?.to_string(), Some(name.clone()))
            }
            _ => return None,
        };
        let args = args
            .iter()
            .map(|a| match &a.kind {
                Kind::Named { name, value } => {
                    Arg { name: Some(name.clone()), value: self.sub_node(value) }
                }
                _ => Arg { name: None, value: self.sub_node(a) },
            })
            .collect();
        Some(Call { name, ctor, args })
    }

    /// Finds the first call to `target_name` inside this expression.
    pub(super) fn find_call(&self, target_name: &str) -> Option<Call> {
        let mut found = None;
        self.node().walk(&mut |n| {
            if found.is_none() {
                if let Some(c) = self.call_at(n) {
                    if c.name == target_name && c.ctor.is_none() {
                        found = Some(c);
                    }
                }
            }
        });
        found
    }

    /// The items of the list literal this whole expression is (`[a, b]`, `const <T>[a, b]`).
    pub(super) fn list(&self) -> Option<Vec<Ex>> {
        match &self.node().without_const().kind {
            Kind::List(items) => Some(items.iter().map(|i| self.sub_node(i)).collect()),
            _ => None,
        }
    }

    /// The `(key, value)` pairs of the map literal this whole expression is (`{k: v}`, `const {k:
    /// v}`).
    pub(super) fn map_pairs(&self) -> Option<Vec<(Ex, Ex)>> {
        match &self.node().without_const().kind {
            Kind::Group { tag: "map", children } if children.len() % 2 == 0 => Some(
                children
                    .chunks_exact(2)
                    .map(|pair| (self.sub_node(&pair[0]), self.sub_node(&pair[1])))
                    .collect(),
            ),
            _ => None,
        }
    }

    /// `cond ? a : b` split at the top level.
    pub(super) fn ternary(&self) -> Option<(Ex, Ex, Ex)> {
        match &self.node().kind {
            Kind::Ternary { cond, then, els } => {
                Some((self.sub_node(cond), self.sub_node(then), self.sub_node(els)))
            }
            _ => None,
        }
    }

    /// First parameter identifier of a closure `(a, b) => ...` or `a => ...`.
    pub(super) fn closure_first_param(&self) -> Option<String> {
        let Kind::Closure { params, .. } = &self.node().kind else { return None };
        let raw =
            self.code.text(params).trim().trim_start_matches('(').trim_end_matches(')').trim();
        let first = raw.split(',').next()?.trim().split_whitespace().last()?;
        (!first.is_empty()).then(|| first.to_string())
    }

    /// `(a, b) => expr` / `(a, b) { ... }` with its parameters dropped: `() => expr`.
    pub(super) fn as_zero_arg_closure(&self) -> Option<String> {
        let Kind::Closure { params, body } = &self.node().kind else { return None };
        let rest = self.code.text(&(params.end..body.range.end)).trim_start();
        Some(format!("() {rest}"))
    }

    /// The body of a `(params) => body` closure.
    pub(super) fn arrow_body(&self) -> Option<Ex> {
        let Kind::Closure { body, .. } = &self.node().kind else { return None };
        (!matches!(body.kind, Kind::Block(_))).then(|| self.sub_node(body))
    }
}

/// One argument of a [`Call`].
#[derive(Clone, Debug)]
pub(super) struct Arg {
    pub(super) name: Option<String>,
    pub(super) value: Ex,
}

impl Arg {
    pub(super) fn named(name: &str, value: impl AsRef<str>) -> Self {
        Self { name: Some(name.to_string()), value: Ex::new(value.as_ref()) }
    }

    pub(super) fn positional(value: impl AsRef<str>) -> Self {
        Self { name: None, value: Ex::new(value.as_ref()) }
    }

    fn render(&self) -> String {
        match &self.name {
            Some(n) => format!("{n}: {}", self.value.text()),
            None => self.value.text().to_string(),
        }
    }
}

/// A constructor call: the shape every widget idiom matches and builds.
#[derive(Clone, Debug)]
pub(super) struct Call {
    pub(super) name: String,
    pub(super) ctor: Option<String>,
    pub(super) args: Vec<Arg>,
}

impl Call {
    pub(super) fn new(name: &str, args: Vec<Arg>) -> Self {
        Self { name: name.to_string(), ctor: None, args }
    }

    pub(super) fn named(&self, name: &str) -> Option<&Ex> {
        self.args.iter().find(|a| a.name.as_deref() == Some(name)).map(|a| &a.value)
    }

    pub(super) fn positional(&self) -> Option<&Ex> {
        self.args.iter().find(|a| a.name.is_none()).map(|a| &a.value)
    }

    /// `Name` or `Name.ctor`.
    pub(super) fn callee(&self) -> String {
        match &self.ctor {
            Some(c) => format!("{}.{c}", self.name),
            None => self.name.clone(),
        }
    }

    pub(super) fn render(&self) -> String {
        let args: Vec<String> = self.args.iter().map(Arg::render).collect();
        format!("{}({})", self.callee(), args.join(", "))
    }
}

/// `'text'`, escaped.
pub(super) fn dart_quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// The child of `Semantics(header: true, child: x)`.
pub(super) fn semantics_header_child(e: &Ex) -> Option<String> {
    let call = e.call()?;
    if call.name != "Semantics" || call.ctor.is_some() {
        return None;
    }
    if call.named("header")?.text() != "true" {
        return None;
    }
    call.named("child").map(|c| c.text().to_string())
}

#[cfg(test)]
mod tests;
