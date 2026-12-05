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

//! `--standalone` mode: checks that a Compose (`.kt`), SwiftUI (`.swift`), Flutter (`.dart`), or
//! React (`.tsx`/`.jsx`) source uses only its platform's own APIs, so it builds and runs in an
//! ordinary app with no Aether runtime, SDK, or imports.
//!
//! Aether's compilers accept a few extensions on top of each dialect (`@Screen`,
//! `import com.google.aetherux.*`, `package:aether_flutter/...`, `<VStack>` without an import,
//! `Color(hex:)`, ...). [`standalone_violations`] reports each one as `AE2119` with the stock
//! idiom to use instead. The scan is lexical (comments and string literals are skipped, and
//! names the file declares itself are never flagged), so it needs no compiler and works on
//! sources Aether cannot compile.
//!
//! Standalone mode also changes what the fast preview reports, because a stock app is not held
//! to Aether's cross-platform rules: [`STANDALONE_SUPPRESSED_COMPILER_CODES`] (the 150-icon
//! cross-platform catalog) are dropped here and the flat-canvas render-tier audit codes in
//! `aether_render_lib` (`STANDALONE_SUPPRESSED_AUDIT_CODES`), and `AE2002` is relabeled by
//! [`standalone_relabel_message`] as a construct the preview does not model rather than one the
//! platform rejects.

use std::collections::HashSet;
use std::sync::OnceLock;

/// The diagnostic code for an Aether-only construct in a standalone source.
pub const STANDALONE_CODE: &str = "AE2119";

/// Compiler codes that only concern Aether's cross-platform catalogs: an SF Symbol or Material
/// icon outside Aether's 150-icon catalog is valid native code (`AE1093`).
pub const STANDALONE_SUPPRESSED_COMPILER_CODES: [&str; 1] = ["AE1093"];

/// One Aether-only construct found in a standalone source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandaloneViolation {
    /// 1-based line.
    pub line: usize,
    /// 1-based column, in characters.
    pub column: usize,
    /// Byte offset of the construct.
    pub offset: usize,
    /// Byte length of the construct.
    pub len: usize,
    /// The construct as written (`@Screen`, `import com.google.aetherux.*`, `<VStack>`).
    pub construct: String,
    /// What is wrong.
    pub message: String,
    /// The stock idiom to use instead.
    pub suggestion: String,
}

/// The source dialect a standalone scan applies, from a file extension or dialect name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandaloneDialect {
    Compose,
    SwiftUi,
    Flutter,
    React,
}

impl StandaloneDialect {
    pub fn from_hint(hint: &str) -> Option<Self> {
        match hint.trim().trim_start_matches('.').to_ascii_lowercase().as_str() {
            "kt" | "kts" | "kotlin" | "compose" => Some(Self::Compose),
            "swift" | "swiftui" => Some(Self::SwiftUi),
            "dart" | "flutter" => Some(Self::Flutter),
            "tsx" | "jsx" | "ts" | "js" | "react" | "web" => Some(Self::React),
            _ => None,
        }
    }

    /// The platform name used in messages (`Jetpack Compose`, `SwiftUI`, ...).
    pub fn platform_name(self) -> &'static str {
        match self {
            Self::Compose => "Jetpack Compose",
            Self::SwiftUi => "SwiftUI",
            Self::Flutter => "Flutter",
            Self::React => "React",
        }
    }
}

/// Whether a compiler finding is hidden in standalone mode.
pub fn standalone_suppresses(code: &str) -> bool {
    STANDALONE_SUPPRESSED_COMPILER_CODES.contains(&code)
}

/// A compiler message as standalone mode reports it: `AE2002` (a construct outside Aether's
/// supported subset) is valid native code that the fast preview does not model.
pub fn standalone_relabel_message(code: &str, dialect: StandaloneDialect, message: &str) -> String {
    const PREFIX: &str = "Unmodeled in Aether fast preview";
    if code == "AE2002" && !message.starts_with(PREFIX) {
        format!("{PREFIX} (valid in native {}): {message}", dialect.platform_name())
    } else {
        message.to_owned()
    }
}

/// The Aether-only constructs in `src`, in source order.
pub fn standalone_violations(dialect: StandaloneDialect, src: &str) -> Vec<StandaloneViolation> {
    let masked = mask_comments_and_strings(src, dialect);
    let declared = declared_names(&masked, dialect);
    let mut out = Vec::new();
    let mut push =
        |offset: usize, len: usize, construct: &str, message: String, suggestion: &str| {
            let (line, column) = line_col(src, offset);
            out.push(StandaloneViolation {
                line,
                column,
                offset,
                len,
                construct: construct.to_owned(),
                message,
                suggestion: suggestion.to_owned(),
            });
        };
    let platform = dialect.platform_name();

    // Imports of Aether packages, read from the raw source (the module path is a string in Dart
    // and JS).
    for (line_start, line) in lines_with_offsets(src) {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let at = line_start + indent;
        // Skip imports inside block comments.
        if masked.as_bytes().get(at).is_some_and(|b| *b == b' ') && !trimmed.is_empty() {
            continue;
        }
        let stmt = trimmed.trim_end();
        let hit = match dialect {
            StandaloneDialect::Compose => stmt.strip_prefix("import ").is_some_and(|p| {
                let p = p.trim();
                p.starts_with("com.google.aetherux") || p.starts_with("com.aether.")
            }),
            StandaloneDialect::SwiftUi => matches!(
                stmt.strip_prefix("import ").map(str::trim),
                Some("Aether" | "AetherUX" | "AetherUXSdk" | "AetherSwiftDSL")
            ),
            StandaloneDialect::Flutter => {
                stmt.starts_with("import ") && stmt.contains("package:aether_flutter/")
            }
            StandaloneDialect::React => {
                (stmt.starts_with("import ") || stmt.starts_with("export "))
                    && is_aether_js_module(stmt)
            }
        };
        if hit {
            let suggestion = match dialect {
                StandaloneDialect::Compose => {
                    "Remove the import and use the stock `androidx.compose.*` API it stood in for."
                }
                StandaloneDialect::SwiftUi => "Remove the import; use SwiftUI and Foundation APIs.",
                StandaloneDialect::Flutter => {
                    "Remove the import and use the `package:flutter/...` widget it stood in for."
                }
                StandaloneDialect::React => {
                    "Import components and hooks from `react` (or your own modules) instead."
                }
            };
            push(
                at,
                stmt.len(),
                stmt,
                format!("`{stmt}` imports an Aether package, which a standalone {platform} app does not have."),
                suggestion,
            );
        }
    }

    let rules: &[Rule] = match dialect {
        StandaloneDialect::Compose => COMPOSE_RULES,
        StandaloneDialect::SwiftUi => SWIFT_RULES,
        StandaloneDialect::Flutter => FLUTTER_RULES,
        StandaloneDialect::React => REACT_RULES,
    };
    let bytes = masked.as_bytes();
    for rule in rules.iter().chain(native_view_rules(dialect)) {
        let needle = rule.needle.as_bytes();
        let first = needle[0];
        let last = needle[needle.len() - 1];
        let shown = rule.needle.trim_end_matches(['(', '{', ':', '=', '\'', '"']).trim_end();
        let mut from = 0;
        while let Some(rel) = masked[from..].find(rule.needle) {
            let at = from + rel;
            let end = at + needle.len();
            from = end;
            let before = at.checked_sub(1).map(|i| bytes[i]);
            // `Video(` is not `myVideo(` or `player.Video(`; `.loading(` is not `..loading(`;
            // `@Entity` is not `@EntitySet`; `Color.text` is not `Color.textMuted`.
            let starts_ok = match first {
                b'.' => before != Some(b'.'),
                b'@' => !before.is_some_and(is_ident),
                c if is_ident(c) => !before.is_some_and(|b| is_ident(b) || b == b'.'),
                _ => true,
            };
            let ends_ok = !(is_ident(last) && bytes.get(end).copied().is_some_and(is_ident));
            if !starts_ok || !ends_ok {
                continue;
            }
            if rule.declared_guard.is_some_and(|name| declared.contains(name)) {
                continue;
            }
            push(
                at,
                needle.len(),
                shown,
                format!("`{shown}` is an Aether extension, not part of {platform}."),
                rule.suggestion,
            );
        }
    }

    match dialect {
        StandaloneDialect::SwiftUi => scan_swift_aether_identifiers(&masked, &declared, &mut push),
        StandaloneDialect::React => scan_react_undeclared(&masked, &declared, &mut push),
        _ => {}
    }

    out.sort_by_key(|v| (v.offset, v.len));
    out.dedup_by(|a, b| a.offset == b.offset);
    // A construct inside a reported import line is the import's.
    let mut kept: Vec<StandaloneViolation> = Vec::with_capacity(out.len());
    for v in out {
        if kept.last().is_some_and(|k| v.offset >= k.offset && v.offset < k.offset + k.len) {
            continue;
        }
        kept.push(v);
    }
    kept
}

/// A substring rule: `needle` (matched on identifier boundaries, outside comments and strings)
/// and the stock idiom to use instead. `declared_guard` names the identifier the file may declare
/// itself (a local `fun Video(`), in which case the rule does not apply.
struct Rule {
    needle: &'static str,
    declared_guard: Option<&'static str>,
    suggestion: &'static str,
}

const fn rule(needle: &'static str, suggestion: &'static str) -> Rule {
    Rule { needle, declared_guard: None, suggestion }
}

const fn named(needle: &'static str, name: &'static str, suggestion: &'static str) -> Rule {
    Rule { needle, declared_guard: Some(name), suggestion }
}

/// The stock idiom for native view component `name` in `dialect`
/// (`dialects.<dialect>.standalone_hint`). Aliases are stock names (SwiftUI `Map`), so only the
/// component itself is flagged.
fn native_view_hint(dialect: &str, name: &str) -> Option<&'static str> {
    aether_native_view_registry::by_component(name)?.standalone_hint(dialect)
}

/// `Component(` rules for every native view package with a standalone hint in `dialect`
/// (SwiftUI scans identifiers instead: [`native_view_hint`]).
fn native_view_rules(dialect: StandaloneDialect) -> &'static [Rule] {
    static COMPOSE: OnceLock<Vec<Rule>> = OnceLock::new();
    static FLUTTER: OnceLock<Vec<Rule>> = OnceLock::new();
    let (cell, name) = match dialect {
        StandaloneDialect::Compose => (&COMPOSE, "compose"),
        StandaloneDialect::Flutter => (&FLUTTER, "flutter"),
        _ => return &[],
    };
    cell.get_or_init(|| {
        aether_native_view_registry::builtin_packages()
            .iter()
            .filter_map(|p| {
                let hint = p.standalone_hint(name)?;
                let needle: &'static str =
                    Box::leak(format!("{}(", p.component()).into_boxed_str());
                Some(named(needle, p.component(), hint))
            })
            .collect()
    })
}

const COMPOSE_RULES: &[Rule] = &[
    rule("@Screen", "Remove the annotation; register the route in your `NavHost` (`composable(\"route\") { ... }`)."),
    rule("@McpApp", "Remove the annotation; MCP App metadata is an Aether runtime feature."),
    named("DestructiveButton(", "DestructiveButton", "Use `Button(colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error))`."),
    named("Form(", "Form", "Use `Column` and validate fields in your state holder."),
    named("Form {", "Form", "Use `Column` and validate fields in your state holder."),
    named("Suspense(", "Suspense", "Show a loading state from your `ViewModel`/`produceState` instead."),
    named("ErrorBoundary(", "ErrorBoundary", "Render an error state from your state holder instead."),
    named("LazyView(", "LazyView", "Use `LazyColumn`/`LazyRow` or load content in a `LaunchedEffect`."),
    named("McpApp(", "McpApp", "Remove; MCP Apps are an Aether runtime feature."),
    named("Video(", "Video", "Use Media3: `AndroidView(factory = { PlayerView(it).apply { player = exoPlayer } })`."),
    named("Audio(", "Audio", "Use Media3 `ExoPlayer` driven from your state holder."),
    named("CameraView(", "CameraView", "Use CameraX `PreviewView` inside `AndroidView`."),
    rule(".borderDashed(", "Use `Modifier.drawBehind { drawRoundRect(color, style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(on, off)))) }`."),
    rule(".zoomable(", "Use `Modifier.transformable(rememberTransformableState { ... })` with `graphicsLayer`."),
    rule(".loading(", "Show a `CircularProgressIndicator` from your state instead."),
    rule(".gallery(", "Open images in your own full-screen composable or dialog."),
    rule(".formField(", "Validate the field in your state holder and show `supportingText`/`isError`."),
    rule(".a11yHint(", "Use `Modifier.semantics { onClick(label = \"...\") { ... } }`."),
    rule(".a11yRole(", "Use `Modifier.semantics { role = Role.Button }`."),
    rule(".semanticTag(", "Use `Modifier.semantics { heading() }` or `testTag`."),
    rule("Aether.", "Call your app's own navigation, storage, or platform APIs."),
];

const SWIFT_RULES: &[Rule] = &[
    rule("@Screen", "Remove the macro; present the view from your `App`/`NavigationStack`."),
    rule("@McpApp", "Remove the macro; MCP App metadata is an Aether runtime feature."),
    rule("Color(hex:", "Use `Color(red: 0x1A / 255, green: 0x73 / 255, blue: 0xE8 / 255)` or an asset catalog color."),
    rule("aetherIcon:", "Use `Image(systemName:)`."),
    rule(".animatePulse(", "Use `.symbolEffect(.pulse)` or `withAnimation(.easeInOut.repeatForever())`."),
    rule(".animateSpin(", "Use `.rotationEffect` driven by `withAnimation(.linear.repeatForever(autoreverses: false))`."),
    rule(".animatePing(", "Use `.scaleEffect`/`.opacity` with a repeating animation."),
    rule(".animateBounce(", "Use `.symbolEffect(.bounce)` or an `.offset` animation."),
    rule(".required(", "Validate the field in your model and show the error yourself."),
    rule(".minLength(", "Validate the field in your model and show the error yourself."),
    rule(".maxLength(", "Validate the field in your model and show the error yourself."),
    rule(".pattern(", "Validate the field in your model and show the error yourself."),
    rule(".onNextTrack(", "Handle remote commands with `MPRemoteCommandCenter`."),
    rule(".onPreviousTrack(", "Handle remote commands with `MPRemoteCommandCenter`."),
    rule(".onNotification(", "Handle notifications with `UNUserNotificationCenter` in your app delegate."),
    rule(".buttonStyle(.primary)", "Use `.buttonStyle(.borderedProminent)` or a custom `ButtonStyle`."),
    rule(".buttonStyle(.secondary)", "Use `.buttonStyle(.bordered)` or a custom `ButtonStyle`."),
    rule(".buttonStyle(.outline)", "Use `.buttonStyle(.bordered)` or a custom `ButtonStyle`."),
    rule(".buttonStyle(.ghost)", "Use `.buttonStyle(.borderless)` or `.plain`."),
    rule(".buttonStyle(.destructive)", "Use `Button(role: .destructive)` with `.buttonStyle(.borderedProminent)`."),
    rule(".surfaceSubtle", "Use a system color (`Color(.secondarySystemBackground)`) or an asset catalog color."),
    rule(".surfaceElevated", "Use a system color (`Color(.tertiarySystemBackground)`) or an asset catalog color."),
    rule(".surfaceContainer", "Use a system color (`Color(.secondarySystemBackground)`) or an asset catalog color."),
    rule(".textMuted", "Use `.secondary` (or `Color.secondary`)."),
    rule(".textSecondary", "Use `.secondary` (or `Color.secondary`)."),
    rule(".primarySubtle", "Use `Color.accentColor.opacity(0.15)` or an asset catalog color."),
    rule(".onPrimary", "Use `.white` or an asset catalog color."),
    rule(".accentSubtle", "Use `Color.accentColor.opacity(0.15)` or an asset catalog color."),
    rule(".successSubtle", "Use `Color.green.opacity(0.15)` or an asset catalog color."),
    rule(".warningSubtle", "Use `Color.orange.opacity(0.15)` or an asset catalog color."),
    rule(".errorSubtle", "Use `Color.red.opacity(0.15)` or an asset catalog color."),
    rule("Color.surface", "Use `Color(.systemBackground)` or an asset catalog color."),
    rule("Color.text", "Use `Color.primary`."),
    rule("Color.border", "Use `Color(.separator)`."),
    rule("Color.success", "Use `Color.green`."),
    rule("Color.warning", "Use `Color.orange`."),
    rule("Color.error", "Use `Color.red`."),
    rule("Color.accent", "Use `Color.accentColor`."),
];

/// SwiftUI view and helper types the Aether DSL adds
/// (`compilers/swiftui/lib/AetherSwiftDSL.swift`), with the stock idiom for each. Any other
/// identifier starting with `Aether` is flagged too.
const SWIFT_AETHER_TYPES: &[(&str, &str)] = &[
    ("FlowLayout", "Write a small custom `Layout` (or use `LazyVGrid(columns: [GridItem(.adaptive(minimum:))])`)."),
    ("Badge", "Use `Text(...).padding(.horizontal, 8).background(Capsule().fill(...))` or `.badge(_:)` on list rows."),
    ("BadgeVariant", "Use your own style enum."),
    ("Suspense", "Show a `ProgressView` while your model loads."),
    ("ErrorBoundary", "Render an error state from your model."),
    ("LazyView", "Use `LazyVStack`/`LazyHStack`, or load content in `.task {}`."),
    ("MediaSession", "Use `MPNowPlayingInfoCenter` and `MPRemoteCommandCenter`."),
    ("MediaBackground", "Configure `AVAudioSession` and background modes."),
    ("Pip", "Use `AVPictureInPictureController`."),
    ("Video", "Use AVKit: `VideoPlayer(player: AVPlayer(url: url))`."),
    ("Audio", "Use `AVPlayer` driven from your model."),
    ("useVideo", "Hold an `AVPlayer` in your model."),
    ("ScriptCanvas", "Use stock `Canvas { context, size in ... }`."),
    ("Svg", "Use `Canvas`/`Path`/`Shape`, or ship the SVG as an asset."),
    ("SvgCircle", "Use `Circle()` or `Path`."),
    ("SvgRect", "Use `Rectangle()` or `Path`."),
    ("SvgLine", "Use `Path { p in p.move(to:); p.addLine(to:) }`."),
    ("SvgPath", "Use `Path`."),
    ("SvgText", "Use `Text` (or `context.draw(Text(...))` in a `Canvas`)."),
    ("SvgGroup", "Use `ZStack`/`Group`."),
    ("SvgAnimate", "Use `withAnimation` or `TimelineView`."),
    ("DataTable", "Use `Grid { GridRow { ... } }` (or `Table` on iPadOS/macOS)."),
    ("DataTableRow", "Use `GridRow`."),
    ("TableCaption", "Use a `Text` above the `Grid`."),
    ("ColGroup", "Use `Grid` column alignment and `.gridColumnAlignment`."),
    ("Col", "Use `.gridCellColumns` / `.frame(width:)` in a `Grid`."),
    ("Thead", "Use the first `GridRow`."),
    ("TableBody", "Use `GridRow`s."),
    ("TableFooter", "Use the last `GridRow`."),
    ("TableHeader", "Use a `Text` in the header `GridRow`."),
    ("TableCell", "Use a view in a `GridRow`."),
    ("CameraView", "Use `AVCaptureSession` with a `UIViewRepresentable` preview."),
    ("haptic", "Use `.sensoryFeedback(.impact, trigger:)` or `UIImpactFeedbackGenerator`."),
];

const FLUTTER_RULES: &[Rule] = &[
    rule(
        "@Screen",
        "Remove the annotation; register the route with `MaterialApp(routes:)` or go_router.",
    ),
    rule("@McpApp", "Remove the annotation; MCP App metadata is an Aether runtime feature."),
    rule("@McpAppMeta", "Remove the annotation; MCP App metadata is an Aether runtime feature."),
    rule(
        "@SessionState",
        "Keep the value in your `State`, a `ChangeNotifier`, or `shared_preferences`.",
    ),
    // Aether's forms take a string entity type first (`@Entity('product', keyGetter: ...)`);
    // `@Entity()` from ObjectBox and similar packages does not match.
    rule(
        "@Entity('",
        "Load the record in your own repository/state management (Provider, Riverpod, Bloc).",
    ),
    rule(
        "@Entity(\"",
        "Load the record in your own repository/state management (Provider, Riverpod, Bloc).",
    ),
    rule("@EntitySet('", "Load the records in your own repository/state management."),
    rule("@EntitySet(\"", "Load the records in your own repository/state management."),
    rule(
        "@QueryResource",
        "Fetch with `package:http` in a `FutureBuilder` or your state management.",
    ),
    rule("@AgentTool", "Remove; agent tools are an Aether runtime feature."),
    named(
        "DashedBorder",
        "DashedBorder",
        "Use a `CustomPainter` that draws a dashed path (or the `dotted_border` package).",
    ),
    named("VideoView(", "VideoView", "Use `package:video_player`: `VideoPlayer(controller)`."),
    named(
        "AudioView(",
        "AudioView",
        "Use an audio package such as `just_audio` or `audioplayers`.",
    ),
    rule("context.setLocale(", "Change `MaterialApp.locale` from your app state."),
    named("useTool(", "useTool", "Remove; agent tools are an Aether runtime feature."),
    rule("Aether.", "Call your app's own navigation, storage, or platform APIs."),
];

const REACT_RULES: &[Rule] = &[
    rule("Aether.", "Call your app's own router, storage, or platform APIs (no `Aether` global exists in React)."),
    rule("a11yLabel=", "Use `aria-label`."),
    rule("a11yHint=", "Use `aria-description` or `title`."),
    rule("a11yRole=", "Use `role`."),
];

/// Hooks React itself exports, with their stock import.
const REACT_HOOKS: &[&str] = &[
    "useState",
    "useEffect",
    "useLayoutEffect",
    "useMemo",
    "useCallback",
    "useRef",
    "useReducer",
    "useContext",
    "useId",
    "useTransition",
    "useDeferredValue",
    "useSyncExternalStore",
    "useImperativeHandle",
    "useInsertionEffect",
    "useDebugValue",
    "useOptimistic",
    "useActionState",
];

fn is_aether_js_module(stmt: &str) -> bool {
    [
        "'@aether/",
        "\"@aether/",
        "'aether'",
        "\"aether\"",
        "'aether-ux'",
        "\"aether-ux\"",
        "'@aetherux/",
        "\"@aetherux/",
    ]
    .iter()
    .any(|m| stmt.contains(m))
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn line_col(src: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(src.len());
    let before = &src[..offset];
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, src[line_start..offset].chars().count() + 1)
}

fn lines_with_offsets(src: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut start = 0;
    src.split_inclusive('\n').map(move |l| {
        let at = start;
        start += l.len();
        (at, l.trim_end_matches(['\n', '\r']))
    })
}

/// `src` with comments and string/char literal contents replaced by spaces (newlines kept), so
/// byte offsets and lines stay those of `src`. String delimiters are kept, and interpolations
/// inside strings (`${...}`, `\(...)`) are blanked with the string.
fn mask_comments_and_strings(src: &str, dialect: StandaloneDialect) -> String {
    let single_quote_strings =
        matches!(dialect, StandaloneDialect::Flutter | StandaloneDialect::React);
    let backtick_strings = dialect == StandaloneDialect::React;
    let bytes = src.as_bytes();
    let mut out = bytes.to_vec();
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
        for b in &mut out[from..to] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    };
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let end = src[i..].find('\n').map_or(bytes.len(), |e| i + e);
            blank(&mut out, i, end);
            i = end;
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let end = src[i + 2..].find("*/").map_or(bytes.len(), |e| i + 2 + e + 2);
            blank(&mut out, i, end);
            i = end;
        } else if bytes[i..].starts_with(b"\"\"\"")
            || (single_quote_strings && bytes[i..].starts_with(b"'''"))
        {
            let delim = &src[i..i + 3];
            let end = src[i + 3..].find(delim).map_or(bytes.len(), |e| i + 3 + e);
            blank(&mut out, i + 3, end);
            i = (end + 3).min(bytes.len());
        } else if b == b'"'
            || (single_quote_strings && b == b'\'')
            || (backtick_strings && b == b'`')
        {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b && (bytes[j] != b'\n' || b == b'`') {
                if bytes[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
            let end = j.min(bytes.len());
            blank(&mut out, i + 1, end);
            i = (end + 1).min(bytes.len());
        } else {
            i += 1;
        }
    }
    // Only ASCII bytes were replaced, by ASCII spaces, but a multi-byte character inside a
    // blanked range was split; rebuild lossily (those bytes are all spaces now).
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Names `masked` declares itself (functions, types, variables, imports), which are never
/// flagged even when they collide with an Aether extension's name.
fn declared_names(masked: &str, dialect: StandaloneDialect) -> HashSet<String> {
    let keywords: &[&str] = match dialect {
        StandaloneDialect::Compose => {
            &["fun", "class", "object", "interface", "val", "var", "typealias"]
        }
        StandaloneDialect::SwiftUi => {
            &["struct", "class", "enum", "func", "let", "var", "protocol", "typealias", "actor"]
        }
        StandaloneDialect::Flutter => {
            &["class", "enum", "mixin", "typedef", "final", "var", "const", "void", "Widget"]
        }
        StandaloneDialect::React => {
            &["function", "class", "const", "let", "var", "interface", "type", "enum"]
        }
    };
    let mut out = HashSet::new();
    let words: Vec<(usize, &str)> = word_spans(masked).collect();
    for (idx, (_, w)) in words.iter().enumerate() {
        if keywords.contains(w) {
            if let Some((_, next)) = words.get(idx + 1) {
                out.insert((*next).to_owned());
            }
        }
    }
    if dialect == StandaloneDialect::Compose {
        // `import com.example.Video` / `import com.example.Player as Video`: the library's.
        for (_, line) in lines_with_offsets(masked) {
            if let Some(path) = line.trim_start().strip_prefix("import ") {
                let path = path.trim().trim_end_matches(';');
                let name = match path.split_once(" as ") {
                    Some((_, alias)) => alias.trim(),
                    None => path.rsplit('.').next().unwrap_or(path),
                };
                if !name.is_empty() && name != "*" {
                    out.insert(name.to_owned());
                }
            }
        }
    }
    if dialect == StandaloneDialect::React {
        // `import X, { A, B as C } from '...'`, `import * as N from '...'`.
        for (_, line) in lines_with_offsets(masked) {
            let t = line.trim_start();
            if let Some(rest) = t.strip_prefix("import ") {
                let head = rest.split(" from ").next().unwrap_or(rest);
                for part in head.split([',', '{', '}']) {
                    let part = part.trim();
                    let name = part.rsplit(" as ").next().unwrap_or(part).trim();
                    let name = name.trim_start_matches("type ").trim_start_matches("* as ").trim();
                    if !name.is_empty() && name.bytes().all(is_ident) {
                        out.insert(name.to_owned());
                    }
                }
            }
        }
        // Destructured bindings and parameters: `const [a, setA] =`, `({ title, onTap })`.
        let bytes = masked.as_bytes();
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'{' || *b == b'[' || *b == b'(' || *b == b',' {
                let rest = &masked[i + 1..];
                let name: String = rest
                    .trim_start()
                    .bytes()
                    .take_while(|c| is_ident(*c))
                    .map(char::from)
                    .collect();
                if !name.is_empty() {
                    let after = rest.trim_start()[name.len()..].trim_start();
                    if after.starts_with([',', '}', ']', ')', ':', '=']) && !after.starts_with("==")
                    {
                        out.insert(name);
                    }
                }
            }
        }
    }
    out
}

fn word_spans(s: &str) -> impl Iterator<Item = (usize, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < bytes.len() && !is_ident(bytes[i]) {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let start = i;
        while i < bytes.len() && is_ident(bytes[i]) {
            i += 1;
        }
        Some((start, &s[start..i]))
    })
}

fn scan_swift_aether_identifiers(
    masked: &str,
    declared: &HashSet<String>,
    push: &mut impl FnMut(usize, usize, &str, String, &str),
) {
    let bytes = masked.as_bytes();
    for (at, w) in word_spans(masked) {
        if declared.contains(w) || (at > 0 && bytes[at - 1] == b'.') {
            continue;
        }
        let next = masked[at + w.len()..].trim_start().bytes().next();
        let used_as_type_or_call = matches!(
            next,
            Some(b'(' | b'{' | b'.' | b'<' | b')' | b',' | b'>' | b'?' | b'!' | b']')
        ) || (at > 0 && matches!(bytes[at - 1], b':' | b'<' | b'@'))
            || masked[..at].trim_end().ends_with([':', '<', '@', '-', '>']);
        let suggestion = if w.starts_with("Aether") && w.len() > "Aether".len() {
            Some("Use the SwiftUI/Foundation equivalent (system colors, `ButtonStyle`, `@State`/`@Observable` models).")
        } else if w == "Aether" {
            Some("Call your app's own navigation, storage, or platform APIs (no `Aether` namespace exists in SwiftUI).")
        } else {
            SWIFT_AETHER_TYPES
                .iter()
                .find(|(n, _)| *n == w)
                .map(|(_, s)| *s)
                .or_else(|| native_view_hint("swiftui", w))
        };
        let Some(suggestion) = suggestion else { continue };
        if !used_as_type_or_call {
            continue;
        }
        let at_sign = at > 0 && bytes[at - 1] == b'@';
        let start = if at_sign { at - 1 } else { at };
        let construct = if at_sign { format!("@{w}") } else { w.to_owned() };
        push(
            start,
            construct.len(),
            &construct,
            format!("`{construct}` is an Aether extension, not part of SwiftUI."),
            suggestion,
        );
    }
}

fn scan_react_undeclared(
    masked: &str,
    declared: &HashSet<String>,
    push: &mut impl FnMut(usize, usize, &str, String, &str),
) {
    let bytes = masked.as_bytes();
    // `<Name` JSX tags with an uppercase first letter that the file neither imports nor declares.
    let mut i = 0;
    while let Some(rel) = masked[i..].find('<') {
        let at = i + rel;
        i = at + 1;
        let Some(&c) = bytes.get(at + 1) else { break };
        if !c.is_ascii_uppercase() {
            continue;
        }
        // A tag follows `(`, `=>`, `return`, `?`, `:`, `&&`, `||`, `,`, `{`, `>` or a line start;
        // a comparison follows an identifier, a number, or `)`.
        let prev = masked[..at].trim_end();
        let is_tag = prev.is_empty()
            || prev.ends_with(['(', '?', ':', ',', '{', '>', '=', '&', '|', '['])
            || prev.ends_with("return");
        if !is_tag {
            continue;
        }
        let name: String =
            masked[at + 1..].bytes().take_while(|b| is_ident(*b)).map(char::from).collect();
        if name.is_empty() || declared.contains(&name) || name == "React" {
            continue;
        }
        // A generic parameter list (`<T,>(x: T) => ...`, `<T extends Item>`), not a tag.
        let after = masked[at + 1 + name.len()..].trim_start();
        if after.starts_with(',') || after.starts_with("extends ") || after.starts_with('=') {
            continue;
        }
        push(
            at,
            name.len() + 1,
            &format!("<{name}>"),
            format!("`<{name}>` is used without an import: in Aether it is a built-in primitive, but React has no `{name}` component."),
            "Import the component from your own module or a library, or use a DOM element (`<div>`, `<span>`, `<button>`, `<input>`) with styles.",
        );
    }
    // `useX(` hooks that the file neither imports nor declares.
    for (at, w) in word_spans(masked) {
        if !(w.len() > 3 && w.starts_with("use") && w.as_bytes()[3].is_ascii_uppercase()) {
            continue;
        }
        if declared.contains(w) || (at > 0 && bytes[at - 1] == b'.') {
            continue;
        }
        if !masked[at + w.len()..].trim_start().starts_with('(') {
            continue;
        }
        let (message, suggestion) = if REACT_HOOKS.contains(&w) {
            (
                format!("`{w}` is used without an import: Aether provides it as an ambient global, React does not."),
                "Add `import { ... } from 'react';` for it.",
            )
        } else {
            (
                format!("`{w}` is used without an import: it is an Aether hook, not part of React."),
                "Implement it with React state and effects, or import it from your own module or a library.",
            )
        };
        push(at, w.len(), w, message, suggestion);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constructs(d: StandaloneDialect, src: &str) -> Vec<String> {
        standalone_violations(d, src).into_iter().map(|v| v.construct).collect()
    }

    #[test]
    fn compose_flags_aether_imports_annotations_and_extensions() {
        let src = "package app\n\nimport androidx.compose.runtime.*\nimport com.google.aetherux.*\n\n@Screen(\"/home\")\n@Composable\nfun Home() {\n    // Video(\"in a comment\")\n    Text(\"Video(not code)\")\n    Box(modifier = Modifier.borderDashed(1.dp, Color.Red)) { DestructiveButton(onClick = {}) { Text(\"x\") } }\n}\n";
        let v = standalone_violations(StandaloneDialect::Compose, src);
        let c: Vec<&str> = v.iter().map(|x| x.construct.as_str()).collect();
        assert_eq!(
            c,
            vec!["import com.google.aetherux.*", "@Screen", ".borderDashed", "DestructiveButton"]
        );
        assert_eq!((v[0].line, v[0].column), (4, 1));
        assert_eq!((v[1].line, v[1].column), (6, 1));
        assert!(v[2].suggestion.contains("dashPathEffect"));
        // A stock file is clean, and a local composable named like an extension is the file's own.
        let stock = "import androidx.compose.material3.*\n\n@Composable\nfun Video(url: String) { Text(url) }\n\n@Composable\nfun S() { Video(\"a\") }\n";
        assert!(constructs(StandaloneDialect::Compose, stock).is_empty());
        let imported = "import com.example.media.Video\nimport com.example.forms.FormLayout as Form\n\n@Composable\nfun S() { Form { Video(\"a\") } }\n";
        assert!(constructs(StandaloneDialect::Compose, imported).is_empty());
    }

    #[test]
    fn swiftui_flags_dsl_types_modifiers_and_colors_but_not_stock_code() {
        let src = "import SwiftUI\n\n@Screen(\"/\")\nstruct Home: View {\n    var body: some View {\n        VStack {\n            Badge(\"New\")\n            Text(\"Hi\").foregroundStyle(.textMuted).animatePulse()\n            Button(\"Go\") {}.buttonStyle(.primary)\n            Rectangle().fill(Color(hex: 0xFF1A73E8))\n            Text(AetherTheme.name)\n        }\n    }\n}\n";
        let c = constructs(StandaloneDialect::SwiftUi, src);
        assert_eq!(
            c,
            vec![
                "@Screen",
                "Badge",
                ".textMuted",
                ".animatePulse",
                ".buttonStyle(.primary)",
                "Color(hex",
                "AetherTheme"
            ]
        );
        let stock = "import SwiftUI\n\nstruct Home: View {\n    @State private var on = false\n    var body: some View {\n        VStack {\n            Text(\"Badge\").badge(3)\n            Toggle(\"On\", isOn: $on).buttonStyle(.borderedProminent)\n            Image(systemName: \"arrow.up.circle.fill\")\n            Color.secondary.frame(height: 1)\n        }\n    }\n}\n";
        assert!(
            constructs(StandaloneDialect::SwiftUi, stock).is_empty(),
            "{:?}",
            constructs(StandaloneDialect::SwiftUi, stock)
        );
    }

    #[test]
    fn flutter_flags_aether_packages_and_annotations() {
        let src = "import 'package:flutter/material.dart';\nimport 'package:aether_flutter/aether_annotations.dart';\n\n@Screen('/home')\nclass Home extends StatefulWidget {\n  const Home({super.key});\n  @override\n  State<Home> createState() => _HomeState();\n}\n\nclass _HomeState extends State<Home> {\n  @SessionState()\n  int count = 0;\n  @override\n  Widget build(BuildContext context) {\n    return Container(decoration: BoxDecoration(border: DashedBorder.all(color: Colors.red)));\n  }\n}\n";
        let c = constructs(StandaloneDialect::Flutter, src);
        assert_eq!(
            c,
            vec![
                "import 'package:aether_flutter/aether_annotations.dart';",
                "@Screen",
                "@SessionState",
                "DashedBorder"
            ]
        );
        let objectbox = "import 'package:objectbox/objectbox.dart';\n\n@Entity()\nclass Note {\n  int id = 0;\n}\n";
        assert!(constructs(StandaloneDialect::Flutter, objectbox).is_empty());
        let aether_entity = "@Entity('product', keyGetter: 'productId')\nclass P {}\n";
        assert_eq!(constructs(StandaloneDialect::Flutter, aether_entity), vec!["@Entity"]);
        let stock = "import 'package:flutter/material.dart';\n\nclass Home extends StatelessWidget {\n  const Home({super.key});\n  @override\n  Widget build(BuildContext context) => const Text('@Screen DashedBorder');\n}\n";
        assert!(constructs(StandaloneDialect::Flutter, stock).is_empty());
    }

    #[test]
    fn react_requires_imports_for_components_and_hooks() {
        let src = "export default function Counter() {\n  const [n, setN] = useState(0);\n  const items = useQuery('items', '/api/items');\n  return (\n    <VStack gap={8}>\n      <button a11yLabel=\"Add\" onClick={() => setN(n + 1)}>{n < 3 ? 'low' : 'high'}</button>\n      <Card />\n    </VStack>\n  );\n}\nfunction Card() { return <div />; }\n";
        let v = standalone_violations(StandaloneDialect::React, src);
        let c: Vec<&str> = v.iter().map(|x| x.construct.as_str()).collect();
        assert_eq!(c, vec!["useState", "useQuery", "<VStack>", "a11yLabel"]);
        assert!(v[0].suggestion.contains("from 'react'"));
        let stock = "import { useState } from 'react';\nimport { Card } from './Card';\n\nexport default function Counter() {\n  const [n, setN] = useState(0);\n  return (\n    <div>\n      <button aria-label=\"Add\" onClick={() => setN(n + 1)}>{n}</button>\n      {n > 0 && <Card />}\n    </div>\n  );\n}\n";
        assert!(
            constructs(StandaloneDialect::React, stock).is_empty(),
            "{:?}",
            constructs(StandaloneDialect::React, stock)
        );
        let generic = "import { useState } from 'react';\nconst first = <T,>(xs: T[]): T => xs[0];\nexport default function A() { const [n] = useState(first([1])); return <div>{n}</div>; }\n";
        assert!(
            constructs(StandaloneDialect::React, generic).is_empty(),
            "{:?}",
            constructs(StandaloneDialect::React, generic)
        );
        let aether_import = "import { VStack } from '@aether/ui';\nexport default function A() { return <VStack />; }\n";
        assert_eq!(
            constructs(StandaloneDialect::React, aether_import),
            vec!["import { VStack } from '@aether/ui';"]
        );
    }

    #[test]
    fn non_ascii_text_outside_strings_does_not_panic() {
        // JSX text, comments and identifiers may hold multi-byte characters at any byte offset
        // the scanner looks at.
        let jsx = "export default function A() {\n  return <p>Hello \u{4F60}\u{597D} \u{1F600} \u{05E9}</p>; // \u{00E9}t\u{00E9}\n}\n";
        assert!(
            constructs(StandaloneDialect::React, jsx).is_empty(),
            "{:?}",
            constructs(StandaloneDialect::React, jsx)
        );
        let swift = "import SwiftUI\nstruct \u{00C9}cran: View { var body: some View { Text(\"\u{4F60}\") } } /* \u{1F600} */\n";
        let _ = constructs(StandaloneDialect::SwiftUi, swift);
        let dart = "import 'package:flutter/material.dart';\n// \u{4F60}\nclass A extends StatelessWidget { Widget build(c) => const Text('\u{1F600}'); }\n";
        let _ = constructs(StandaloneDialect::Flutter, dart);
        let kt = "@Composable\nfun A() { \u{4F60}(); Text(\"\"\"\u{4F60}\"\"\") } // \u{05E9}\n";
        let _ = constructs(StandaloneDialect::Compose, kt);
    }

    #[test]
    fn suppressed_codes_and_relabeling() {
        assert!(standalone_suppresses("AE1093"));
        assert!(!standalone_suppresses("AE2002") && !standalone_suppresses("AE6102"));
        let m = standalone_relabel_message(
            "AE2002",
            StandaloneDialect::SwiftUi,
            "`Foo` is not supported.",
        );
        assert!(
            m.starts_with("Unmodeled in Aether fast preview (valid in native SwiftUI): "),
            "{m}"
        );
        assert_eq!(standalone_relabel_message("AE2002", StandaloneDialect::SwiftUi, &m), m);
        assert_eq!(standalone_relabel_message("AE1001", StandaloneDialect::React, "x"), "x");
    }
}
