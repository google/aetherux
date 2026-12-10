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

//! Flutter API signature guardrail (`AE2002`).
//!
//! Aether Flutter screens must be real Flutter code: every named argument must
//! exist on the constructor (or static method) being called, and every
//! `Enum.member` / `Class.staticMember` must exist. The accepted surface is
//! the signature-accurate stub library in `compilers/flutter/lib/*.dart`
//! (Flutter SDK subset plus the pub.dev packages Aether supports), which is
//! parsed once at first use.

use crate::diag::{DartDiagnosticSink, Severity, Span};
use crate::lexer::{tokenize, Token, TokenKind};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::OnceLock;

/// Stub sources compiled into the binary.
const STUB_SOURCES: &[(&str, &str)] = &[
    ("painting.dart", include_str!("../lib/painting.dart")),
    ("widgets.dart", include_str!("../lib/widgets.dart")),
    ("material.dart", include_str!("../lib/material.dart")),
    ("services.dart", include_str!("../lib/services.dart")),
    ("intl.dart", include_str!("../lib/intl.dart")),
    ("http.dart", include_str!("../lib/http.dart")),
    ("mobile_scanner.dart", include_str!("../lib/mobile_scanner.dart")),
    ("haptic_feedback.dart", include_str!("../lib/haptic_feedback.dart")),
    ("styled_text.dart", include_str!("../lib/styled_text.dart")),
    ("share_plus.dart", include_str!("../lib/share_plus.dart")),
    ("localization.dart", include_str!("../lib/localization.dart")),
    ("media.dart", include_str!("../lib/media.dart")),
    ("gestures.dart", include_str!("../lib/gestures.dart")),
    ("borders.dart", include_str!("../lib/borders.dart")),
    ("video_player.dart", include_str!("../lib/video_player.dart")),
    ("webview_flutter.dart", include_str!("../lib/webview_flutter.dart")),
    ("aether_annotations.dart", include_str!("../lib/aether_annotations.dart")),
    ("easy_debounce.dart", include_str!("../lib/easy_debounce.dart")),
    ("url_launcher.dart", include_str!("../lib/url_launcher.dart")),
    ("flutter_svg.dart", include_str!("../lib/flutter_svg.dart")),
    ("syncfusion_flutter_gauges.dart", include_str!("../lib/syncfusion_flutter_gauges.dart")),
    ("two_dimensional_scrollables.dart", include_str!("../lib/two_dimensional_scrollables.dart")),
];

/// Every native view package's Flutter stub (`native_views/<pkg>/dialects/<library>.dart`),
/// bundled by `native_views:flutter_dialect_stubs_bundle` with a `// file: <library>.dart`
/// line before each.
const DIALECT_STUBS: &str = include_str!(env!("AETHER_FLUTTER_DIALECT_STUBS"));

/// `(library file name, source)` for each package's Flutter stub.
fn dialect_stubs() -> &'static [(&'static str, &'static str)] {
    static STUBS: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    STUBS.get_or_init(|| {
        let mut out = Vec::new();
        let mut rest = DIALECT_STUBS;
        while let Some(start) = rest.find("// file: ") {
            let after = &rest[start + "// file: ".len()..];
            let name_end = after.find('\n').unwrap_or(after.len());
            let name = after[..name_end].trim();
            let body = &after[name_end..];
            let body_end = body.find("\n// file: ").map_or(body.len(), |i| i + 1);
            out.push((name, &body[..body_end]));
            rest = &body[body_end..];
        }
        out
    })
}

/// The native view package a screen means by `import '<uri>'`: the package whose component
/// the imported stub library (`package:aether_flutter/<library>.dart`, or its
/// `dialects.flutter.pub_package`'s) declares.
pub(crate) fn native_view_for_import(
    uri: &str,
) -> Option<&'static aether_native_view_registry::BuiltinPackage> {
    let file = uri.rsplit('/').next().unwrap_or(uri);
    let package = uri.strip_prefix("package:").and_then(|r| r.split('/').next());
    if !matches!(package, Some("aether_flutter")) && !package.is_some_and(is_pub_package_of_view) {
        return None;
    }
    let (_, src) = dialect_stubs().iter().find(|(name, _)| *name == file)?;
    aether_native_view_registry::builtin_packages().iter().find(|p| {
        let decl = format!("class {}", p.component());
        src.match_indices(&decl).any(|(i, _)| {
            !src[i + decl.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
        })
    })
}

/// [`SUPPORTED_PACKAGES`] and the pub.dev packages native views' stubs mirror, sorted.
fn supported_packages() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = SUPPORTED_PACKAGES.to_vec();
    out.extend(aether_native_view_registry::builtin_packages().iter().filter_map(|p| {
        p.dialect("flutter").and_then(|d| d.get("pub_package")).and_then(|v| v.as_str())
    }));
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether `package` is a pub.dev package a native view's Flutter stub mirrors
/// (`dialects.flutter.pub_package`).
fn is_pub_package_of_view(package: &str) -> bool {
    aether_native_view_registry::builtin_packages().iter().any(|p| {
        p.dialect("flutter").and_then(|d| d.get("pub_package")).and_then(|v| v.as_str())
            == Some(package)
    })
}

/// Classes whose static members are open-ended (icon / color catalogs) and
/// are validated elsewhere (`AE1093`) or not at all.
const OPEN_STATIC_CLASSES: &[&str] = &["Icons", "Symbols", "Colors", "CupertinoIcons"];

/// Dart core / `dart:math` / `dart:ui` classes that screens may construct or reference.
const DART_CORE_CLASSES: &[&str] = &[
    "Object",
    "String",
    "int",
    "double",
    "num",
    "bool",
    "List",
    "Map",
    "Set",
    "MapEntry",
    "Iterable",
    "DateTime",
    "Duration",
    "Uri",
    "RegExp",
    "Future",
    "Stream",
    "Timer",
    "Random",
    "StringBuffer",
    "Exception",
    "Error",
    "StateError",
    "ArgumentError",
    "FormatException",
    "UnimplementedError",
    "Completer",
    "Function",
    "Null",
    "Comparable",
    "BigInt",
    "Point",
    "PlatformDispatcher",
    "Uint8List",
    "Symbol",
    "Type",
    "Record",
    "Iterator",
    "Sink",
];

/// Signature of one stub class or enum.
#[derive(Clone, Debug, Default)]
pub struct ClassSig {
    /// Constructor name (`""` for the unnamed constructor) -> named parameters.
    pub ctors: BTreeMap<String, BTreeSet<String>>,
    /// Static method name -> named parameters.
    pub static_methods: BTreeMap<String, BTreeSet<String>>,
    /// Static fields, getters, and enum values.
    pub static_members: BTreeSet<String>,
    /// Instance method names (`void play()`, `Future<void> seekTo(...)`).
    pub instance_methods: BTreeSet<String>,
    /// The `extends` superclass, whose instance methods this class inherits.
    pub superclass: Option<String>,
    pub is_enum: bool,
}

impl ClassSig {
    fn has_member(&self, name: &str) -> bool {
        self.ctors.contains_key(name)
            || self.static_methods.contains_key(name)
            || self.static_members.contains(name)
            || (self.is_enum && matches!(name, "values"))
    }
}

/// Parsed stub library: class name -> signature.
pub fn stub_signatures() -> &'static BTreeMap<String, ClassSig> {
    static SIGS: OnceLock<BTreeMap<String, ClassSig>> = OnceLock::new();
    SIGS.get_or_init(|| {
        let mut out = BTreeMap::new();
        for (name, src) in STUB_SOURCES {
            parse_stub_source(src, name, &mut out);
        }
        for (name, src) in dialect_stubs() {
            parse_stub_source(src, name, &mut out);
        }
        out
    })
}

fn is_kind(tokens: &[Token], idx: usize, kind: &TokenKind) -> bool {
    tokens.get(idx).is_some_and(|t| &t.kind == kind)
}

fn ident_at(tokens: &[Token], idx: usize) -> Option<&str> {
    match tokens.get(idx).map(|t| &t.kind) {
        Some(TokenKind::Ident(s)) => Some(s.as_str()),
        _ => None,
    }
}

/// Index of the token closing the bracket opened at `open`.
fn matching_close(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (j, t) in tokens.iter().enumerate().skip(open) {
        match t.kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => depth += 1,
            TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
    }
    None
}

/// Index just past a balanced `<...>` type-argument list starting at `lt`.
fn skip_type_args(tokens: &[Token], lt: usize) -> usize {
    let mut depth = 0i32;
    let mut j = lt;
    while j < tokens.len() {
        match tokens[j].kind {
            TokenKind::Lt => depth += 1,
            TokenKind::Gt => {
                depth -= 1;
                if depth == 0 {
                    return j + 1;
                }
            }
            TokenKind::LParen | TokenKind::RParen | TokenKind::Semicolon | TokenKind::LBrace => {
                return lt;
            }
            _ => {}
        }
        j += 1;
    }
    lt
}

/// Named parameters declared inside a parameter list `(` .. `)` (`{a, this.b, Type? c = d}`).
fn named_params(tokens: &[Token], open: usize, close: usize) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(brace) = (open + 1..close).find(|&j| is_kind(tokens, j, &TokenKind::LBrace)) else {
        return out;
    };
    let Some(brace_close) = matching_close(tokens, brace) else {
        return out;
    };
    let mut seg_start = brace + 1;
    let mut depth = 0i32;
    let mut angle = 0i32;
    let flush = |from: usize, to: usize, out: &mut BTreeSet<String>| {
        let mut last = None;
        for (n, t) in tokens[from..to].iter().enumerate() {
            match &t.kind {
                TokenKind::Eq => break,
                // `required` as a modifier (first word), not a parameter named `required`.
                TokenKind::Ident(s) if n == 0 && s == "required" => {}
                TokenKind::Ident(s) => last = Some(s.clone()),
                _ => {}
            }
        }
        if let Some(name) = last {
            out.insert(name);
        }
    };
    for j in brace + 1..brace_close {
        match tokens[j].kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => depth += 1,
            TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => depth -= 1,
            TokenKind::Lt => angle += 1,
            TokenKind::Gt => angle -= 1,
            TokenKind::Comma if depth == 0 && angle == 0 => {
                flush(seg_start, j, &mut out);
                seg_start = j + 1;
            }
            _ => {}
        }
    }
    flush(seg_start, brace_close, &mut out);
    out
}

fn parse_stub_source(src: &str, file: &str, out: &mut BTreeMap<String, ClassSig>) {
    let mut sink = DartDiagnosticSink::new();
    let tokens = tokenize(src, file, &mut sink);
    let mut i = 0;
    while i < tokens.len() {
        match ident_at(&tokens, i) {
            Some("enum") => {
                let Some(name) = ident_at(&tokens, i + 1) else {
                    i += 1;
                    continue;
                };
                let Some(open) =
                    (i + 2..tokens.len()).find(|&j| is_kind(&tokens, j, &TokenKind::LBrace))
                else {
                    break;
                };
                let close = matching_close(&tokens, open).unwrap_or(tokens.len() - 1);
                let sig = out.entry(name.to_string()).or_default();
                sig.is_enum = true;
                let mut depth = 0i32;
                for j in open + 1..close {
                    match &tokens[j].kind {
                        TokenKind::Semicolon if depth == 0 => break,
                        TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => depth += 1,
                        TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => depth -= 1,
                        TokenKind::Ident(v) if depth == 0 => {
                            let prev_ok =
                                j == open + 1 || is_kind(&tokens, j - 1, &TokenKind::Comma);
                            if prev_ok {
                                sig.static_members.insert(v.clone());
                            }
                        }
                        _ => {}
                    }
                }
                i = close + 1;
            }
            Some("class") => {
                let Some(name) = ident_at(&tokens, i + 1).map(str::to_string) else {
                    i += 1;
                    continue;
                };
                let Some(open) =
                    (i + 2..tokens.len()).find(|&j| is_kind(&tokens, j, &TokenKind::LBrace))
                else {
                    break;
                };
                let close = matching_close(&tokens, open).unwrap_or(tokens.len() - 1);
                let mut sig = out.remove(&name).unwrap_or_default();
                if let Some(e) = (i + 2..open).find(|&k| ident_at(&tokens, k) == Some("extends")) {
                    sig.superclass = ident_at(&tokens, e + 1).map(str::to_string);
                }
                parse_class_body(&tokens, open, close, &name, &mut sig);
                out.insert(name, sig);
                i = close + 1;
            }
            _ => i += 1,
        }
    }
}

fn parse_class_body(tokens: &[Token], open: usize, close: usize, name: &str, sig: &mut ClassSig) {
    let mut j = open + 1;
    let mut member_start = j;
    while j < close {
        match &tokens[j].kind {
            TokenKind::LBrace | TokenKind::LBracket => {
                j = matching_close(tokens, j).unwrap_or(close) + 1;
                // A `{...}` body ends a member.
                member_start = j;
                continue;
            }
            TokenKind::Semicolon => {
                record_static_field(tokens, member_start, j, sig);
                j += 1;
                member_start = j;
                continue;
            }
            TokenKind::LParen if (member_start..j).any(|k| is_kind(tokens, k, &TokenKind::Eq)) => {
                // Initializer expression of a field (`static const X y = X._(1);`).
                j = matching_close(tokens, j).unwrap_or(close) + 1;
                continue;
            }
            TokenKind::LParen => {
                let pclose = matching_close(tokens, j).unwrap_or(close);
                let is_static = (member_start..j).any(|k| ident_at(tokens, k) == Some("static"));
                // `Name(` / `Name.ctor(` / `factory Name.ctor(` constructors.
                let ctor = if ident_at(tokens, j - 1) == Some(name) {
                    Some(String::new())
                } else if j >= 3
                    && is_kind(tokens, j - 2, &TokenKind::Dot)
                    && ident_at(tokens, j - 3) == Some(name)
                {
                    ident_at(tokens, j - 1).map(str::to_string)
                } else {
                    None
                };
                if let (Some(ctor), false) = (ctor, is_static) {
                    sig.ctors.entry(ctor).or_default().extend(named_params(tokens, j, pclose));
                } else if !is_static {
                    // An instance method: `T name(` / `T name<U>(`.
                    let mut name_idx = j - 1;
                    if is_kind(tokens, name_idx, &TokenKind::Gt) {
                        while name_idx > member_start && !is_kind(tokens, name_idx, &TokenKind::Lt)
                        {
                            name_idx -= 1;
                        }
                        name_idx = name_idx.saturating_sub(1);
                    }
                    let is_operator =
                        name_idx > 0 && ident_at(tokens, name_idx - 1) == Some("operator");
                    if let (Some(m), false) = (ident_at(tokens, name_idx), is_operator) {
                        if !matches!(m, "get" | "set") {
                            sig.instance_methods.insert(m.to_string());
                        }
                    }
                } else if is_static {
                    // `static T name<U>(` -> skip the method's type parameters.
                    let mut name_idx = j - 1;
                    if is_kind(tokens, name_idx, &TokenKind::Gt) {
                        let mut depth = 0i32;
                        while name_idx > member_start {
                            match tokens[name_idx].kind {
                                TokenKind::Gt => depth += 1,
                                TokenKind::Lt => {
                                    depth -= 1;
                                    if depth == 0 {
                                        break;
                                    }
                                }
                                _ => {}
                            }
                            name_idx -= 1;
                        }
                        name_idx = name_idx.saturating_sub(1);
                    }
                    if let Some(m) = ident_at(tokens, name_idx) {
                        sig.static_methods
                            .entry(m.to_string())
                            .or_default()
                            .extend(named_params(tokens, j, pclose));
                    }
                }
                j = pclose + 1;
                // Skip initializer lists / redirects up to the member terminator.
                while j < close {
                    match tokens[j].kind {
                        TokenKind::Semicolon => {
                            j += 1;
                            break;
                        }
                        TokenKind::LBrace => {
                            j = matching_close(tokens, j).unwrap_or(close) + 1;
                            break;
                        }
                        TokenKind::Arrow => {
                            while j < close && !is_kind(tokens, j, &TokenKind::Semicolon) {
                                if matches!(
                                    tokens[j].kind,
                                    TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket
                                ) {
                                    j = matching_close(tokens, j).unwrap_or(close);
                                }
                                j += 1;
                            }
                            j += 1;
                            break;
                        }
                        TokenKind::LParen | TokenKind::LBracket => {
                            j = matching_close(tokens, j).unwrap_or(close) + 1;
                        }
                        _ => j += 1,
                    }
                }
                member_start = j;
                continue;
            }
            _ => {}
        }
        j += 1;
    }
}

/// Records `static const T name = ...;` / `static T get name => ...;` members.
fn record_static_field(tokens: &[Token], from: usize, to: usize, sig: &mut ClassSig) {
    if !(from..to).any(|k| ident_at(tokens, k) == Some("static")) {
        return;
    }
    if let Some(g) = (from..to).find(|&k| ident_at(tokens, k) == Some("get")) {
        if let Some(n) = ident_at(tokens, g + 1) {
            sig.static_members.insert(n.to_string());
        }
        return;
    }
    let end = (from..to).find(|&k| is_kind(tokens, k, &TokenKind::Eq)).unwrap_or(to);
    if let Some(n) = (from..end).rev().find_map(|k| ident_at(tokens, k)) {
        sig.static_members.insert(n.to_string());
    }
}

/// Hint appended to the diagnostic for well-known JSX/DOM-isms.
fn hint_for(class: &str, member: &str) -> Option<&'static str> {
    Some(match (class, member) {
        (_, "disabled") => "Pass `onPressed: null` (or `onChanged: null`) to disable the control.",
        ("CircularProgressIndicator" | "LinearProgressIndicator", "size") => {
            "Size the indicator with a parent `SizedBox.square(dimension: ...)`."
        }
        ("LinearProgressIndicator" | "CircularProgressIndicator", "max") => {
            "Omit `value` for an indeterminate indicator, or pass a `value` between 0.0 and 1.0."
        }
        ("TextDirection", "auto") => {
            "Flutter runs the Unicode bidi algorithm on `Text` automatically; drop the `Directionality` wrapper."
        }
        ("BorderStyle", "dashed") => {
            "Flutter borders are solid; use `DashedBorder.all(color: ..., width: ...)` from \
             `package:aether_flutter/borders.dart`."
        }
        ("Text", "matchTextDirection") => {
            "Wrap the glyph in `Transform.flip(flipX: Directionality.of(context) == \
             TextDirection.rtl, child: ...)`, or use `Icon(..., matchTextDirection: true)`."
        }
        (_, "className" | "style" | "id" | "ariaLabel" | "role") => {
            "Use Flutter widgets (`Container`, `Padding`, `Semantics(label: ...)`) instead of DOM attributes."
        }
        _ => return None,
    })
}

/// Validates named arguments and static member references in `src` against the stub library.
pub fn check_flutter_signatures(
    src: &str,
    file_name: &str,
    workspace_classes: &HashSet<String>,
    sink: &mut DartDiagnosticSink,
) {
    let sigs = stub_signatures();
    let mut lex_sink = DartDiagnosticSink::new();
    let tokens = tokenize(src, file_name, &mut lex_sink);

    // Classes declared by the screen itself shadow stub classes.
    let mut local_classes: HashSet<&str> = HashSet::new();
    for k in 0..tokens.len() {
        if matches!(ident_at(&tokens, k), Some("class" | "enum" | "extension" | "mixin")) {
            if let Some(n) = ident_at(&tokens, k + 1) {
                local_classes.insert(n);
            }
        }
    }

    let mut report = |span: Span, msg: String, hint: Option<&str>| {
        let fix = hint.map(str::to_string).unwrap_or_else(|| {
            "Use only constructors, parameters, and members that exist in Flutter or a supported \
             package (see `compilers/flutter/lib/*.dart`)."
                .to_string()
        });
        sink.report("AE2002", Severity::Error, file_name, span, msg, Some(fix));
    };

    for i in 0..tokens.len() {
        let Some(class) = ident_at(&tokens, i) else {
            continue;
        };
        if local_classes.contains(class) {
            continue;
        }
        let Some(sig) = sigs.get(class) else {
            check_unknown_class(&tokens, i, class, workspace_classes, &mut report);
            continue;
        };
        // Skip declarations (`class X`, `extends X`), member accesses (`a.X`), and type positions.
        if i > 0
            && (is_kind(&tokens, i - 1, &TokenKind::Dot)
                || is_kind(&tokens, i - 1, &TokenKind::QuestionDot)
                || matches!(
                    ident_at(&tokens, i - 1),
                    Some("class" | "extends" | "implements" | "with" | "enum" | "is" | "as")
                ))
        {
            continue;
        }
        let mut j = i + 1;
        if is_kind(&tokens, j, &TokenKind::Lt) {
            j = skip_type_args(&tokens, j);
        }
        let (member, call_open) = if is_kind(&tokens, j, &TokenKind::LParen) {
            (String::new(), Some(j))
        } else if is_kind(&tokens, j, &TokenKind::Dot) {
            let Some(m) = ident_at(&tokens, j + 1) else {
                continue;
            };
            let open = is_kind(&tokens, j + 2, &TokenKind::LParen).then_some(j + 2);
            (m.to_string(), open)
        } else {
            continue;
        };

        if !member.is_empty() && !sig.has_member(&member) {
            let open_ended = OPEN_STATIC_CLASSES.contains(&class);
            // Instance-style accesses on classes without any declared statics are not checked.
            let checkable = sig.is_enum
                || (!open_ended
                    && (!sig.static_members.is_empty() || !sig.static_methods.is_empty()));
            if checkable {
                let msg = format!("`{class}.{member}` does not exist in Flutter");
                report(tokens[j + 1].span, msg, hint_for(class, &member));
            }
            continue;
        }

        let Some(open) = call_open else {
            continue;
        };
        let params = if let Some(p) = sig.ctors.get(&member) {
            p
        } else if let Some(p) = sig.static_methods.get(&member) {
            p
        } else {
            continue;
        };
        let Some(close) = matching_close(&tokens, open) else {
            continue;
        };
        let mut depth = 0i32;
        for k in open + 1..close {
            match tokens[k].kind {
                TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => depth += 1,
                TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => depth -= 1,
                TokenKind::Ident(ref arg)
                    if depth == 0
                        && is_kind(&tokens, k + 1, &TokenKind::Colon)
                        && (k == open + 1 || is_kind(&tokens, k - 1, &TokenKind::Comma)) =>
                {
                    if !params.contains(arg) {
                        let callee = if member.is_empty() {
                            class.to_string()
                        } else {
                            format!("{class}.{member}")
                        };
                        let msg = format!("`{arg}` is not a parameter of `{callee}`");
                        report(tokens[k].span, msg, hint_for(class, arg));
                    }
                }
                _ => {}
            }
        }
    }

    check_duplicate_named_arguments(&tokens, &mut report);
    check_controller_methods(&tokens, &local_classes, sigs, &mut report);
    check_package_imports(&tokens, file_name, sink);
}

/// A named argument passed twice in one call: a compile-time error in Dart ("Duplicated
/// named argument"), reported at the repeat.
fn check_duplicate_named_arguments(
    tokens: &[Token],
    report: &mut dyn FnMut(Span, String, Option<&str>),
) {
    for open in 0..tokens.len() {
        if !is_kind(tokens, open, &TokenKind::LParen) || open == 0 {
            continue;
        }
        // A call: `f(`, `A.b(`, `f<T>(`, `f()(`.
        if !matches!(tokens[open - 1].kind, TokenKind::Ident(_) | TokenKind::Gt | TokenKind::RParen)
        {
            continue;
        }
        let Some(close) = matching_close(tokens, open) else { continue };
        let mut seen: HashSet<&str> = HashSet::new();
        let mut depth = 0i32;
        for k in open + 1..close {
            match &tokens[k].kind {
                TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => depth += 1,
                TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => depth -= 1,
                TokenKind::Ident(arg)
                    if depth == 0
                        && is_kind(tokens, k + 1, &TokenKind::Colon)
                        && (k == open + 1 || is_kind(tokens, k - 1, &TokenKind::Comma)) =>
                {
                    if !seen.insert(arg.as_str()) {
                        report(
                            tokens[k].span,
                            format!("Duplicated named argument `{arg}`"),
                            Some("Pass each named argument once; merge the two values into one."),
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

/// Classes whose instance methods the guardrail checks on a receiver constructed in the
/// screen (`final _player = VideoViewController();` ... `_player.enterPip()`): the
/// controllers screens call methods on, where a misspelled method would otherwise lower
/// to a runtime call that does nothing.
const CHECKED_CONTROLLERS: &[&str] =
    &["AnimationController", "AudioViewController", "TabController", "VideoViewController"];

/// Methods every Dart object has.
const OBJECT_METHODS: &[&str] =
    &["toString", "noSuchMethod", "dispose", "addListener", "removeListener"];

fn has_instance_method(sigs: &BTreeMap<String, ClassSig>, class: &str, method: &str) -> bool {
    let mut cur = Some(class.to_string());
    let mut hops = 0;
    while let Some(c) = cur {
        let Some(sig) = sigs.get(&c) else { return true };
        if sig.instance_methods.contains(method) {
            return true;
        }
        cur = sig.superclass.clone();
        hops += 1;
        if hops > 8 {
            return true;
        }
    }
    false
}

/// `x.method(...)` / `Ctor(...)..method(...)` on a [`CHECKED_CONTROLLERS`] receiver must
/// call a method the stub declares.
fn check_controller_methods(
    tokens: &[Token],
    local_classes: &HashSet<&str>,
    sigs: &BTreeMap<String, ClassSig>,
    report: &mut impl FnMut(Span, String, Option<&str>),
) {
    let mut receivers: BTreeMap<&str, &str> = BTreeMap::new();
    for k in 1..tokens.len() {
        let Some(ctor) = ident_at(tokens, k) else { continue };
        if !CHECKED_CONTROLLERS.contains(&ctor) || local_classes.contains(ctor) {
            continue;
        }
        if !is_kind(tokens, k + 1, &TokenKind::LParen) && !is_kind(tokens, k + 1, &TokenKind::Dot) {
            continue;
        }
        if is_kind(tokens, k - 1, &TokenKind::Eq) && k >= 2 {
            if let Some(name) = ident_at(tokens, k - 2) {
                receivers.insert(name, ctor);
            }
        }
        // `Ctor(...)..method()` cascades.
        let open = if is_kind(tokens, k + 1, &TokenKind::LParen) {
            k + 1
        } else if is_kind(tokens, k + 3, &TokenKind::LParen) {
            k + 3
        } else {
            continue;
        };
        let Some(mut c) = matching_close(tokens, open) else { continue };
        while is_kind(tokens, c + 1, &TokenKind::Cascade) {
            let Some(m) = ident_at(tokens, c + 2) else { break };
            if !is_kind(tokens, c + 3, &TokenKind::LParen) {
                break;
            }
            if !OBJECT_METHODS.contains(&m) && !has_instance_method(sigs, ctor, m) {
                report(tokens[c + 2].span, format!("`{ctor}` has no method `{m}`"), None);
            }
            let Some(next) = matching_close(tokens, c + 3) else { break };
            c = next;
        }
    }
    if receivers.is_empty() {
        return;
    }
    for k in 0..tokens.len().saturating_sub(3) {
        let Some(recv) = ident_at(tokens, k) else { continue };
        let Some(&ctor) = receivers.get(recv) else { continue };
        if k > 0 && is_kind(tokens, k - 1, &TokenKind::Dot) {
            continue;
        }
        if !(is_kind(tokens, k + 1, &TokenKind::Dot)
            || is_kind(tokens, k + 1, &TokenKind::QuestionDot))
            || !is_kind(tokens, k + 3, &TokenKind::LParen)
        {
            continue;
        }
        let Some(m) = ident_at(tokens, k + 2) else { continue };
        if !OBJECT_METHODS.contains(&m) && !has_instance_method(sigs, ctor, m) {
            report(tokens[k + 2].span, format!("`{ctor}` has no method `{m}`"), None);
        }
    }
}

/// The packages a screen may import: Flutter, Aether's own, and the pub.dev packages with
/// stubs in `compilers/flutter/lib/`.
const SUPPORTED_PACKAGES: &[&str] = &[
    "aether_flutter",
    "aether_ux",
    "easy_debounce",
    "flutter",
    "flutter_gen",
    "flutter_localizations",
    "flutter_svg",
    "haptic_feedback",
    "http",
    "intl",
    "mobile_scanner",
    "share_plus",
    "styled_text",
    "syncfusion_flutter_gauges",
    "two_dimensional_scrollables",
    "url_launcher",
    "video_player",
    "webview_flutter",
];

/// A warning for `import 'package:x/...'` of a package without stubs: none of its APIs
/// will pass the guardrail.
fn check_package_imports(tokens: &[Token], file_name: &str, sink: &mut DartDiagnosticSink) {
    for k in 0..tokens.len().saturating_sub(1) {
        if ident_at(tokens, k) != Some("import") {
            continue;
        }
        let TokenKind::StringLit(uri) = &tokens[k + 1].kind else { continue };
        let Some(rest) = uri.strip_prefix("package:") else { continue };
        let pkg = rest.split('/').next().unwrap_or(rest);
        if !SUPPORTED_PACKAGES.contains(&pkg) && !is_pub_package_of_view(pkg) {
            sink.report(
                "AE2002",
                Severity::Warning,
                file_name,
                tokens[k + 1].span,
                format!("`package:{pkg}` is not a package Aether supports, so none of its APIs will compile"),
                Some(format!(
                    "Use Flutter SDK widgets or one of the supported packages: {}.",
                    supported_packages().join(", ")
                )),
            );
        }
    }
}

/// Reports `Foo(...)` / `Foo.bar(...)` / `Foo<T>(...)` calls of capitalized names that are not
/// Flutter, Dart core, supported-package, workspace, or screen-local classes.
fn check_unknown_class(
    tokens: &[Token],
    i: usize,
    class: &str,
    workspace_classes: &HashSet<String>,
    report: &mut impl FnMut(Span, String, Option<&str>),
) {
    if !class.starts_with(|c: char| c.is_ascii_uppercase())
        || DART_CORE_CLASSES.contains(&class)
        || workspace_classes.contains(class)
    {
        return;
    }
    if i > 0
        && (is_kind(tokens, i - 1, &TokenKind::Dot)
            || is_kind(tokens, i - 1, &TokenKind::QuestionDot)
            || matches!(
                ident_at(tokens, i - 1),
                Some("class" | "extends" | "implements" | "with" | "enum" | "is" | "as" | "new")
            ))
    {
        return;
    }
    let mut j = i + 1;
    if is_kind(tokens, j, &TokenKind::Lt) {
        j = skip_type_args(tokens, j);
    }
    let is_call = is_kind(tokens, j, &TokenKind::LParen)
        || (is_kind(tokens, j, &TokenKind::Dot)
            && ident_at(tokens, j + 1).is_some()
            && is_kind(tokens, j + 2, &TokenKind::LParen));
    if !is_call {
        return;
    }
    report(
        tokens[i].span,
        format!("`{class}` is not a Flutter widget or class"),
        Some(match class {
            "SegmentedControl" => "Use `SegmentedButton<T>(segments: [...], selected: {...}, onSelectionChanged: ...)`.",
            "DatePicker" => "Use `InputDatePickerFormField(...)` or `showDatePicker(...)`.",
            "TableHead" | "TableBody" | "TableFoot" | "TableHeaderCell" | "TableCaption"
            | "TableCol" | "TableColGroup" => {
                "Use `DataTable(columns: [DataColumn(...)], rows: [DataRow(cells: [DataCell(...)])])`."
            }
            "ScrollViewReader" => "Use a `ScrollController` or `Scrollable.ensureVisible(key.currentContext!)`.",
            _ => "Use Flutter SDK widgets or a supported package (see `compilers/flutter/lib/*.dart`).",
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn errors(src: &str) -> Vec<String> {
        let mut sink = DartDiagnosticSink::new();
        check_flutter_signatures(src, "t.dart", &HashSet::new(), &mut sink);
        sink.diagnostics()
            .iter()
            .map(|d| format!("{} {}", d.message, d.suggestion.clone().unwrap_or_default()))
            .collect()
    }

    #[test]
    fn controller_methods_must_exist() {
        let errs = errors(
            "final _player = VideoViewController();\nvoid f() { _player.enterPictureInPicture(); _player.enterPip(); }\n\
             late final c = AnimationController(vsync: this)..repeat(reverse: true)..spin();",
        );
        assert!(
            errs.iter().any(|e| e.contains("`VideoViewController` has no method `enterPip`")),
            "{errs:?}"
        );
        assert!(
            errs.iter().any(|e| e.contains("`AnimationController` has no method `spin`")),
            "{errs:?}"
        );
        assert!(!errs.iter().any(|e| e.contains("enterPictureInPicture")), "{errs:?}");
        assert!(!errs.iter().any(|e| e.contains("`repeat`")), "{errs:?}");
        // Inherited from `VideoViewController`.
        assert!(errors("final a = AudioViewController();\nvoid f() { a.play(); }").is_empty());
    }

    #[test]
    fn unsupported_packages_are_a_warning() {
        let mut sink = DartDiagnosticSink::new();
        check_flutter_signatures(
            "import 'package:flutter/material.dart';\nimport 'package:provider/provider.dart';\nimport 'global.dart';",
            "t.dart",
            &HashSet::new(),
            &mut sink,
        );
        let d = sink.diagnostics();
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].message.contains("package:provider"));
        assert_eq!(d[0].severity, Severity::Warning);
    }

    #[test]
    fn parses_stub_constructors_static_methods_and_enums() {
        let sigs = stub_signatures();
        let tb = &sigs["TextButton"];
        assert!(tb.ctors[""].contains("onPressed"));
        assert!(tb.ctors.contains_key("icon"));
        assert!(tb.static_methods.contains_key("styleFrom"));
        assert!(sigs["TextDirection"].is_enum);
        assert!(sigs["TextDirection"].static_members.contains("rtl"));
        assert!(sigs["HapticFeedback"].static_methods.contains_key("lightImpact"));
        assert!(sigs["Navigator"].static_methods.contains_key("pop"));
        assert!(sigs["Navigator"].static_methods.contains_key("pushNamed"));
    }

    #[test]
    fn rejects_dom_style_named_arguments_with_hints() {
        let errs =
            errors("final w = TextButton(disabled: true, onPressed: null, child: Text('x'));");
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(errs[0].contains("`disabled` is not a parameter of `TextButton`"));
        assert!(errs[0].contains("onPressed: null"));

        let errs = errors("final w = CircularProgressIndicator(size: 'small');");
        assert!(errs[0].contains("SizedBox.square"), "{errs:?}");
    }

    #[test]
    fn rejects_unknown_enum_and_static_members() {
        let errs =
            errors("final d = TextDirection.auto; final h = HapticFeedback.notificationSuccess();");
        assert_eq!(errs.len(), 2, "{errs:?}");
        assert!(errs[0].contains("`TextDirection.auto` does not exist"));
        assert!(errs[1].contains("`HapticFeedback.notificationSuccess` does not exist"));
    }

    #[test]
    fn rejects_non_flutter_dashed_borders_and_text_mirroring_with_aether_hints() {
        let errs = errors(
            "Widget b() => Container(decoration: BoxDecoration(border: Border.all(style: BorderStyle.dashed)), child: const Text('→', matchTextDirection: true));",
        );
        assert_eq!(errs.len(), 2, "{errs:?}");
        assert!(
            errs.iter().any(|e| e.contains("BorderStyle.dashed") && e.contains("DashedBorder.all")),
            "{errs:?}"
        );
        assert!(
            errs.iter().any(|e| e.contains("matchTextDirection") && e.contains("Transform.flip")),
            "{errs:?}"
        );
        let ok = errors(
            "Widget b() => Container(decoration: BoxDecoration(border: DashedBorder.all(color: const Color(0xFF94A3B8), width: 2)), child: Transform.flip(flipX: Directionality.of(context) == TextDirection.rtl, child: const Text('→')));",
        );
        assert!(ok.is_empty(), "{ok:?}");
        let video = errors(
            "final c = VideoPlayerController.networkUrl(Uri.parse('u'))..initialize()..setLooping(true); Widget b() => VideoPlayer(c, key: const ValueKey('v'));",
        );
        assert!(video.is_empty(), "{video:?}");
    }

    #[test]
    fn rejects_duplicated_named_arguments() {
        let errs = errors(
            "Widget b() => ElevatedButton(style: ElevatedButton.styleFrom(), style: null, onPressed: () => f(a: 1, b: c ? d : e), child: Text('x'));",
        );
        assert_eq!(
            errs.iter().filter(|e| e.contains("Duplicated named argument `style`")).count(),
            1,
            "{errs:?}"
        );
        assert!(!errs.iter().any(|e| e.contains("Duplicated named argument `a`")), "{errs:?}");
    }

    #[test]
    fn rejects_unknown_widget_classes() {
        let errs = errors("final w = SegmentedControl(value: 'a', options: const ['a']);");
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(errs[0].contains("`SegmentedControl` is not a Flutter widget"));
        assert!(errs[0].contains("SegmentedButton"));
    }

    #[test]
    fn accepts_real_flutter_calls_generics_and_local_shadowing() {
        assert!(errors(
            "final w = SizedBox.square(dimension: 20, child: CircularProgressIndicator(strokeWidth: 2));\n\
             final t = DragTarget<int>(builder: (c, a, r) => Text('x'));\n\
             final i = Icons.anything_goes;\n\
             final d = DateTime.fromMillisecondsSinceEpoch(0);\n\
             class Text { const Text(String s, {int? foo}); }\n\
             final s = Text('x', bogus: 1);"
        )
        .is_empty());
    }
}
