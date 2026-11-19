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

//! Expression idioms, lowered on the syntax tree of each [`DartCode`] as the parser stores it
//! ([`DartCode::authored`]): handler calls written against Flutter / pub.dev APIs become the
//! Aether commands the lowering emits.
//!
//! | Flutter | Lowers to |
//! | :------ | :-------- |
//! | `(v) => EasyDebounce.debounce('t', Duration(...), () => body)` | `Aether.debounce(ms, (v) => body)` |
//! | `() => EasyThrottle.throttle('t', Duration(...), () => body)` | `Aether.throttle(ms, () => body)` |
//! | `jsonEncode(['a', 'b'])` over string literals | `'["a","b"]'` |
//! | `http.post/put/patch/delete(Uri.parse(u), body: b)` | `Aether.dispatchAction(u, b)` |
//! | `http.get(Uri.parse(u))` of an `@EntitySet(url: u)` | `refetch()` |
//! | `Haptics.vibrate(HapticsType.k)`, `HapticFeedback.lightImpact()` | `Aether.haptics('k')` |
//! | `MethodChannel('aether/host').invokeMethod('fn', args)` | `Aether.host('fn', args)` |
//! | `Navigator.pushNamed(context, r)` | `Navigator.of(context).pushNamed(r)` |
//! | `NavigationOptions(prefetch: PrefetchMode.hover, ...)` | `const {'prefetch': 'hover', ...}` |
//! | `Bidi.detectRtlDirectionality(x) ? TextDirection.rtl : TextDirection.ltr` | `TextDirection.auto` |

use crate::syntax::{named, positional, DartCode, Edits, Kind, Node};
use std::cell::RefCell;

/// Quick reject: an idiom needs one of these in the code.
const TRIGGERS: &[&str] = &[
    "EasyDebounce.debounce",
    "EasyThrottle.throttle",
    "jsonEncode(",
    "http.",
    "Haptics.vibrate",
    "HapticFeedback.",
    "MethodChannel(",
    "Navigator.pushNamed",
    "Navigator.pushReplacementNamed",
    "NavigationOptions(",
    "Bidi.detectRtlDirectionality",
];

thread_local! {
    /// The `@EntitySet(url:)` URLs of the file being parsed.
    static ENTITY_SET_URLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Lowered code by source, for the current [`ExprScope`].
    static MEMO: RefCell<std::collections::HashMap<String, Option<String>>> =
        RefCell::new(std::collections::HashMap::new());
}

/// The file facts the expression idioms read, for one parse.
pub(crate) struct ExprScope(());

impl ExprScope {
    /// Records the `@EntitySet(url: u)` / `@EntitySetResource(url: u)` URLs of `src`.
    #[cfg(test)]
    pub(crate) fn begin(src: &str) -> Self {
        let file = crate::syntax::SourceFile::new(src);
        Self::begin_file(&file)
    }

    /// Records the `@EntitySet(url: u)` / `@EntitySetResource(url: u)` URLs of `file`.
    pub(crate) fn begin_file(file: &crate::syntax::SourceFile) -> Self {
        let urls = entity_set_urls_from_file(file);
        ENTITY_SET_URLS.with(|u| *u.borrow_mut() = urls);
        MEMO.with(|m| m.borrow_mut().clear());
        Self(())
    }
}

impl Drop for ExprScope {
    fn drop(&mut self) {
        ENTITY_SET_URLS.with(|u| u.borrow_mut().clear());
        MEMO.with(|m| m.borrow_mut().clear());
    }
}

fn entity_set_urls_from_file(file: &crate::syntax::SourceFile) -> Vec<String> {
    if !file.as_str().contains("EntitySet") {
        return Vec::new();
    }
    let mut urls = Vec::new();
    file.root().walk(&mut |n| {
        if let Kind::Annotation { name, args } = &n.kind {
            if name == "EntitySet" || name == "EntitySetResource" {
                if let Some(u) = named(args, "url") {
                    urls.push(file.text(&u.range).to_string());
                }
            }
        }
    });
    urls
}

/// The code with every expression idiom lowered; `None` when none applies.
pub(crate) fn lower(code: &DartCode) -> Option<String> {
    if !TRIGGERS.iter().any(|t| code.as_str().contains(t)) {
        return None;
    }
    // The same argument text is stored again when a widget idiom's replacement is parsed.
    if let Some(hit) = MEMO.with(|m| m.borrow().get(code.as_str()).cloned()) {
        return hit;
    }
    let out = lower_uncached(code);
    MEMO.with(|m| m.borrow_mut().insert(code.as_str().to_string(), out.clone()));
    out
}

fn lower_uncached(code: &DartCode) -> Option<String> {
    let urls = ENTITY_SET_URLS.with(|u| u.borrow().clone());
    let mut cur = code.clone();
    let mut changed = false;
    // An outer rewrite wins a round; the code it copies is lowered in the next one.
    for _ in 0..8 {
        let mut edits = Edits::default();
        cur.tree().walk(&mut |n| {
            debounce(&cur, n, &mut edits);
            json_encode(&cur, n, &mut edits);
            http(&cur, n, &urls, &mut edits);
            haptics(&cur, n, &mut edits);
            navigation(&cur, n, &mut edits);
            bidi(&cur, n, &mut edits);
        });
        match cur.apply(edits) {
            Some(next) => {
                cur = DartCode::new(next);
                changed = true;
            }
            None => break,
        }
    }
    changed.then(|| cur.into_string())
}

fn dart_quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// Milliseconds of a `Duration(...)` literal (`milliseconds:` / `seconds:` / `minutes:`).
fn duration_ms(code: &DartCode, n: &Node) -> Option<i64> {
    let (callee, args) = n.without_const().call()?;
    if callee.ident() != Some("Duration") || args.is_empty() {
        return None;
    }
    let mut total = 0i64;
    for a in args {
        let Kind::Named { name, value } = &a.kind else { return None };
        let v: i64 = code.text(&value.range).trim().parse().ok()?;
        total += match name.as_str() {
            "milliseconds" => v,
            "seconds" => v * 1000,
            "minutes" => v * 60_000,
            _ => return None,
        };
    }
    Some(total)
}

/// `(params) => EasyDebounce.debounce('tag', Duration(...), () => body)` (or a block body
/// containing the call) -> `Aether.debounce(ms, (params) => body)`; `EasyThrottle.throttle`
/// -> `Aether.throttle` (package:easy_debounce).
fn debounce(code: &DartCode, n: &Node, edits: &mut Edits) {
    let Kind::Closure { params, body } = &n.kind else { return };
    let calls: Vec<&Node> = match &body.kind {
        Kind::Block(stmts) => stmts.iter().collect(),
        _ => vec![body.as_ref()],
    };
    for call in calls {
        let Some((callee, args)) = call.call() else { continue };
        let kind = match callee.qualified() {
            Some(("EasyDebounce", "debounce")) => "debounce",
            Some(("EasyThrottle", "throttle")) => "throttle",
            _ => continue,
        };
        let pos = positional(args);
        if pos.len() < 3 {
            continue;
        }
        let Some(ms) = duration_ms(code, pos[1]) else { continue };
        // The callback `() => body` / `() { ... }`.
        let Kind::Closure { params: cb_params, body: cb_body } = &pos[2].kind else { continue };
        if code.text(cb_params).trim() != "()" {
            continue;
        }
        let rest = code.text(&(cb_params.end..cb_body.range.end)).trim_start();
        edits
            .replace(n.range.clone(), format!("Aether.{kind}({ms}, {} {rest})", code.text(params)));
        return;
    }
}

/// `jsonEncode(['a', 'b'])` over string literals -> the JSON string literal `'["a","b"]'`.
fn json_encode(code: &DartCode, n: &Node, edits: &mut Edits) {
    let Some((callee, args)) = n.call() else { return };
    if callee.ident() != Some("jsonEncode") || args.len() != 1 {
        return;
    }
    let Kind::List(items) = &args[0].without_const().kind else { return };
    let values: Option<Vec<String>> = items
        .iter()
        .map(|item| match &item.kind {
            Kind::Str(v, _) if !code.text(&item.range).contains(['\n']) => {
                Some(serde_json::Value::String(v.clone()).to_string())
            }
            _ => None,
        })
        .collect();
    let Some(values) = values else { return };
    edits.replace(n.range.clone(), dart_quote(&format!("[{}]", values.join(","))));
}

/// `u` of a `Uri.parse(u)` first argument.
fn uri_parse_arg<'a>(code: &'a DartCode, args: &[Node]) -> Option<&'a str> {
    let first = args.first()?;
    let (callee, inner) = first.call()?;
    if callee.qualified() != Some(("Uri", "parse")) {
        return None;
    }
    let u = positional(inner).into_iter().next()?;
    Some(code.text(&u.range))
}

/// `[await] http.post(Uri.parse(u), body: b)` -> `Aether.dispatchAction(u, b)`;
/// `[await] http.get(Uri.parse(u))` of an `@EntitySet(url: u)` -> `refetch()`.
fn http(code: &DartCode, n: &Node, urls: &[String], edits: &mut Edits) {
    let (target, call) = match &n.kind {
        Kind::Prefix { op, operand } if op == "await" && operand.call().is_some() => {
            (n, operand.as_ref())
        }
        Kind::Call { .. } => (n, n),
        _ => return,
    };
    let Some((callee, args)) = call.call() else { return };
    let Some(("http", method)) = callee.qualified() else { return };
    let Some(url) = uri_parse_arg(code, args) else { return };
    match method {
        "post" | "put" | "patch" | "delete" => {
            let payload = named(args, "body")
                .map(|b| format!(", {}", code.text(&b.range)))
                .unwrap_or_default();
            edits.replace(target.range.clone(), format!("Aether.dispatchAction({url}{payload})"));
        }
        "get" if urls.iter().any(|u| u == url) => edits.replace(target.range.clone(), "refetch()"),
        _ => {}
    }
}

/// `Haptics.vibrate(HapticsType.k)` (package:haptic_feedback) and the SDK's
/// `HapticFeedback.lightImpact()` / `mediumImpact()` / `selectionClick()` ->
/// `Aether.haptics('k')`; `[await] const MethodChannel('aether/host').invokeMethod('fn', args)`
/// -> `Aether.host('fn', args)`.
fn haptics(code: &DartCode, n: &Node, edits: &mut Edits) {
    // `await const MethodChannel(...).invokeMethod(...)` is replaced with its `await`.
    if let Kind::Prefix { op, operand } = &n.kind {
        if op == "await" {
            if let Some(inner) = host_call(code, operand, true) {
                edits.replace(n.range.clone(), inner);
            }
        }
        return;
    }
    let Some((callee, args)) = n.call() else { return };
    match callee.qualified() {
        Some(("Haptics", "vibrate")) => {
            if let Some(("HapticsType", kind)) = args.first().and_then(Node::qualified) {
                edits.replace(n.range.clone(), format!("Aether.haptics('{kind}')"));
            }
        }
        Some(("HapticFeedback", m)) => {
            let kind = match m {
                "lightImpact" => "light",
                "mediumImpact" => "medium",
                "selectionClick" => "selection",
                _ => return,
            };
            edits.replace(n.range.clone(), format!("Aether.haptics('{kind}')"));
        }
        _ => {
            if let Some(inner) = host_call(code, n, false) {
                edits.replace(n.range.clone(), inner);
            }
        }
    }
}

/// `Aether.host(args)` for `MethodChannel(...).invokeMethod(args)`; under `await`, only a
/// `const` channel (as the text pass required).
fn host_call(code: &DartCode, n: &Node, awaited: bool) -> Option<String> {
    let (callee, args) = n.call()?;
    let Kind::Member { target, name, null_safe: false } = &callee.kind else { return None };
    if name != "invokeMethod" {
        return None;
    }
    let is_const = matches!(&target.kind, Kind::Prefix { op, .. } if op == "const");
    if awaited && !is_const {
        return None;
    }
    let (channel, _) = target.without_const().call()?;
    if channel.ident() != Some("MethodChannel") {
        return None;
    }
    let inner = match (args.first(), args.last()) {
        (Some(a), Some(b)) => code.text(&(a.range.start..b.range.end)),
        _ => "",
    };
    Some(format!("Aether.host({inner})"))
}

/// `Navigator.pushNamed(context, r)` -> `Navigator.of(context).pushNamed(r)`, and
/// `NavigationOptions(prefetch: PrefetchMode.eager, transition: PageTransition.slideLeft)` ->
/// the internal route-hint map `const {'prefetch': 'eager', 'transition': 'slide-left'}`.
fn navigation(code: &DartCode, n: &Node, edits: &mut Edits) {
    let target = n;
    let call = n.without_const();
    let Some((callee, args)) = call.call() else { return };
    if callee.ident() == Some("NavigationOptions") {
        let mut parts = Vec::new();
        for a in args {
            let Kind::Named { name, value } = &a.kind else { continue };
            let last = match &value.kind {
                Kind::Member { name, .. } => name.as_str(),
                Kind::Ident(id) => id.as_str(),
                _ => continue,
            };
            parts.push(format!("'{name}': '{}'", super::anchor_id(last)));
        }
        edits.replace(target.range.clone(), format!("const {{{}}}", parts.join(", ")));
        return;
    }
    if !std::ptr::eq(target, call) {
        return;
    }
    let Some(("Navigator", m @ ("pushNamed" | "pushReplacementNamed"))) = callee.qualified() else {
        return;
    };
    if args.len() < 2 || args[0].ident() != Some("context") {
        return;
    }
    edits.replace(n.range.start..args[1].range.start, format!("Navigator.of(context).{m}("));
    let _ = code;
}

/// `Bidi.detectRtlDirectionality(x) ? TextDirection.rtl : TextDirection.ltr` (direction from
/// the content, `dir="auto"`) -> the internal `TextDirection.auto`.
fn bidi(_code: &DartCode, n: &Node, edits: &mut Edits) {
    let Kind::Ternary { cond, then, els } = &n.kind else { return };
    let Some((callee, _)) = cond.call() else { return };
    if callee.qualified() == Some(("Bidi", "detectRtlDirectionality"))
        && then.qualified() == Some(("TextDirection", "rtl"))
        && els.qualified() == Some(("TextDirection", "ltr"))
    {
        edits.replace(n.range.clone(), "TextDirection.auto");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn low(src: &str) -> String {
        lower(&DartCode::new(src)).unwrap_or_else(|| src.to_string())
    }

    #[test]
    fn debounce_and_throttle_wrap_the_handler() {
        assert_eq!(
            low("(val) => EasyDebounce.debounce('search', const Duration(milliseconds: 300), () => setState(() => q = val))"),
            "Aether.debounce(300, (val) => setState(() => q = val))"
        );
        assert_eq!(
            low("() { EasyThrottle.throttle('tap', const Duration(seconds: 1), () { n += 1; }); }"),
            "Aether.throttle(1000, () { n += 1; })"
        );
    }

    #[test]
    fn device_and_network_calls_become_aether_commands() {
        let _scope = ExprScope::begin("@EntitySet('s', url: '/feed.json') List items = [];");
        assert_eq!(
            low("() async { await http.post(Uri.parse('/delta.json'), body: d); await http.get(Uri.parse('/feed.json')); }"),
            "() async { Aether.dispatchAction('/delta.json', d); refetch(); }"
        );
        assert_eq!(
            low("() => Haptics.vibrate(HapticsType.success)"),
            "() => Aether.haptics('success')"
        );
        assert_eq!(low("() => HapticFeedback.lightImpact()"), "() => Aether.haptics('light')");
        assert_eq!(
            low("() async { await const MethodChannel('aether/host').invokeMethod('share', {'t': 1}); }"),
            "() async { Aether.host('share', {'t': 1}); }"
        );
        assert_eq!(low("jsonEncode(const ['a', 'b'])"), "'[\"a\",\"b\"]'");
    }

    #[test]
    fn navigation_and_bidi_take_the_internal_forms() {
        assert_eq!(
            low("() => Navigator.pushNamed(context, 'next')"),
            "() => Navigator.of(context).pushNamed('next')"
        );
        assert_eq!(
            low("Navigator.of(context).pushNamed('s', arguments: const NavigationOptions(prefetch: PrefetchMode.hover, transition: PageTransition.slideLeft))"),
            "Navigator.of(context).pushNamed('s', arguments: const {'prefetch': 'hover', 'transition': 'slide-left'})"
        );
        assert_eq!(
            low("Bidi.detectRtlDirectionality(name) ? TextDirection.rtl : TextDirection.ltr"),
            "TextDirection.auto"
        );
    }

    #[test]
    fn nested_idioms_lower_in_rounds() {
        assert_eq!(
            low("(v) => EasyDebounce.debounce('t', const Duration(milliseconds: 50), () => HapticFeedback.selectionClick())"),
            "Aether.debounce(50, (v) => Aether.haptics('selection'))"
        );
    }
}
