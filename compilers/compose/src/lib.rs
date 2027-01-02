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

//! Aether Kotlin / Jetpack Compose Authoring Compiler (`aether_compose_compiler`).
//!
//! Compiles idiomatic Kotlin `@Composable` screen files (`.kt` / `.kts`) into
//! canonical, deterministic `UIScreen` (`protocol/layout.proto`) binary
//! Protobuf payloads (`.pb`).

pub mod ast;
pub mod diag;
pub mod expr;
pub mod lexer;
pub mod lower;
pub mod parser;
pub mod validate;
pub mod workspace;

use crate::diag::{
    ComposeCompilerProfile, ComposeDiagnostic, ComposeDiagnosticSink, Severity, Span,
};
use crate::lower::lower_compose_to_tsx;
use crate::parser::parse_kotlin_file;
use crate::validate::validate_kotlin_file_with_icons;
use crate::workspace::{ComposeWorkspace, VirtualTsxResolver};
use aether_compiler::{
    load_icons_config_from_resolve_dir, CompileOptions, CompiledScreen, DiagnosticSeverity,
    DiagnosticSink, Source, Trust,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Compilation options for `aether_compose_compiler`.
#[derive(Clone, Debug)]
pub struct ComposeCompileOptions {
    pub profile: ComposeCompilerProfile,
    pub scripting: bool,
    pub trust: Trust,
    pub resolve_dir: Option<PathBuf>,
    pub initial_state: Option<serde_json::Value>,
    pub known_mcp_app_uris: BTreeSet<String>,
    pub icons_config: Option<aether_common::icons_config::IconsConfig>,
}

impl Default for ComposeCompileOptions {
    fn default() -> Self {
        Self {
            profile: ComposeCompilerProfile::Parity,
            scripting: true,
            trust: Trust::Trusted,
            resolve_dir: None,
            initial_state: None,
            known_mcp_app_uris: BTreeSet::new(),
            icons_config: None,
        }
    }
}

impl ComposeCompileOptions {
    pub fn effective_icons_config(&self) -> aether_common::icons_config::IconsConfig {
        self.icons_config.clone().unwrap_or_else(|| {
            load_icons_config_from_resolve_dir(self.resolve_dir.as_deref(), None)
        })
    }
}

/// Error returned when a `.kt` screen fails to compile.
#[derive(Debug)]
pub enum ComposeCompileError {
    Io { path: PathBuf, message: String },
    Diagnostics(Vec<ComposeDiagnostic>),
    BackendError(String),
}

impl std::fmt::Display for ComposeCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, message } => {
                write!(f, "failed to read {}: {message}", path.display())
            }
            Self::Diagnostics(diags) => {
                let text = diags.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
                write!(f, "{text}")
            }
            Self::BackendError(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for ComposeCompileError {}

/// Compiles a `.kt` file on disk into canonical `UIScreen` Protobuf bytes (`.pb`).
pub fn compile_compose_file(
    path: &Path,
    opts: &ComposeCompileOptions,
    sink: &mut ComposeDiagnosticSink,
) -> Result<Vec<u8>, ComposeCompileError> {
    let src = std::fs::read_to_string(path).map_err(|e| ComposeCompileError::Io {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    compile_compose_str(&src, path, opts, sink)
}

/// Compiles an in-memory `.kt` source buffer associated with `path` into
/// canonical `UIScreen` Protobuf bytes (`.pb`).
pub fn compile_compose_str(
    src: &str,
    path: &Path,
    opts: &ComposeCompileOptions,
    sink: &mut ComposeDiagnosticSink,
) -> Result<Vec<u8>, ComposeCompileError> {
    compile_compose_str_with_spans(src, path, opts, sink).map(|c| c.bytes)
}

/// [`compile_compose_str`], also returning the Stage 2 [`CompiledScreen`] with its
/// `CompactSpanTable` remapped to the authored `.kt` source files and line numbers.
pub fn compile_compose_str_with_spans(
    src: &str,
    path: &Path,
    opts: &ComposeCompileOptions,
    sink: &mut ComposeDiagnosticSink,
) -> Result<CompiledScreen, ComposeCompileError> {
    let lowered = {
        let _mark_guard = aether_compiler::span_table::SpanMarkGuard::enable();
        transpile_compose_str_to_tsx(src, path, opts, sink)?
    };
    let (clean_entry_tsx, entry_marks) =
        aether_compiler::span_table::strip_span_marks(&lowered.tsx_source);
    let mut clean_virtual_files =
        std::collections::HashMap::with_capacity(lowered.virtual_files.len());
    let mut stripped_by_path = std::collections::HashMap::new();
    for (vpath, vsrc) in lowered.virtual_files {
        let (clean_vsrc, vmarks) = aether_compiler::span_table::strip_span_marks(&vsrc);
        stripped_by_path.insert(vpath.clone(), vmarks);
        clean_virtual_files.insert(vpath, clean_vsrc);
    }

    let mut jsx_sink = DiagnosticSink::new();
    let jsx_opts = CompileOptions {
        profile: opts.profile.to_jsx_profile(),
        scripting: opts.scripting,
        trust: if lowered.screen_untrusted { Trust::Untrusted } else { opts.trust },
        resolve_dir: opts.resolve_dir.as_deref(),
        initial_state: opts.initial_state.as_ref(),
        component_libraries: &[],
    };
    let mut known_uris = lowered.known_mcp_app_uris;
    known_uris.extend(opts.known_mcp_app_uris.iter().cloned());
    let resolver = VirtualTsxResolver::with_known_mcp_app_uris(clean_virtual_files, known_uris)
        .with_icons_config(opts.effective_icons_config());
    let compile_res = aether_compiler::compile_screen(
        Source::Text { text: &clean_entry_tsx, path: &lowered.virtual_tsx_path },
        &resolver,
        &jsx_opts,
        &mut jsx_sink,
    );

    let file_label = path.to_string_lossy().into_owned();
    let already_has_1102 = sink.diagnostics().iter().any(|d| d.code == "AE1102");
    for d in jsx_sink.diagnostics() {
        let code_static: Option<&'static str> = match d.code.as_str() {
            "AE1098" => Some("AE1098"),
            "AE1099" => Some("AE1099"),
            "AE1100" => Some("AE1100"),
            "AE1102" if !already_has_1102 => Some("AE1102"),
            "AE1103" => Some("AE1103"),
            "AE1106" => Some("AE1106"),
            _ => None,
        };
        if let Some(code) = code_static {
            if d.severity >= DiagnosticSeverity::Warning {
                let sev = match d.severity {
                    DiagnosticSeverity::Fatal => Severity::Fatal,
                    DiagnosticSeverity::Error => Severity::Error,
                    DiagnosticSeverity::Warning => Severity::Warning,
                    DiagnosticSeverity::Suggestion => Severity::Suggestion,
                };
                let in_entry = d.file_path.is_empty()
                    || Path::new(&d.file_path) == lowered.virtual_tsx_path.as_path();
                let mapped_span = in_entry
                    .then(|| entry_marks.resolve_tsx_offset_in_authored(d.span.offset, src))
                    .flatten()
                    .map(|(l, c, off, len)| Span::new(l, c, off, len))
                    .unwrap_or_else(|| Span::new(d.span.line, d.span.column, 0, 1));
                sink.report(
                    code,
                    sev,
                    file_label.clone(),
                    mapped_span,
                    d.message.clone(),
                    d.suggested_fix.clone(),
                );
            }
        }
    }

    if opts.profile.should_abort(sink) {
        return Err(ComposeCompileError::Diagnostics(sink.diagnostics().to_vec()));
    }

    let mut compiled = compile_res.map_err(|e| {
        ComposeCompileError::BackendError(describe_backend_errors(&jsx_sink, || {
            e.describe(&jsx_sink)
        }))
    })?;

    let virtual_dir = lowered.virtual_tsx_path.parent().unwrap_or_else(|| Path::new(""));
    let mut origins = vec![aether_compiler::span_table::AuthoredModuleOrigin {
        virtual_tsx_path: lowered.virtual_tsx_path.clone(),
        authored_path: file_label,
        authored_source: src.to_owned(),
        marks: entry_marks,
    }];
    for (mod_key, (mod_kt_path, mod_kt_src)) in lowered.module_sources {
        let vpath = virtual_dir.join(Path::new(&mod_key).with_extension("tsx"));
        let marks = stripped_by_path.remove(&vpath).unwrap_or_default();
        origins.push(aether_compiler::span_table::AuthoredModuleOrigin {
            virtual_tsx_path: vpath,
            authored_path: mod_kt_path.to_string_lossy().into_owned(),
            authored_source: mod_kt_src,
            marks,
        });
    }
    compiled.span_table.remap_authored_modules(&origins);
    Ok(compiled)
}

/// Formats only the errors from the JSX backend, each with its fix when there is one.
/// Suggestions and warnings are left out so the real error is not buried.
pub(crate) fn describe_backend_errors(
    jsx_sink: &DiagnosticSink,
    fallback: impl FnOnce() -> String,
) -> String {
    let lines: Vec<String> = jsx_sink
        .diagnostics()
        .iter()
        .filter(|d| d.severity >= DiagnosticSeverity::Error)
        .map(|d| match &d.suggested_fix {
            Some(fix) if !fix.trim().is_empty() => {
                format!("{}: {} Fix: {}", d.code, d.message, fix)
            }
            _ => format!("{}: {}", d.code, d.message),
        })
        .collect();
    if lines.is_empty() {
        fallback()
    } else {
        lines.join("\n")
    }
}

/// Transpiles a `.kt` file on disk into canonical Aether JSX (`.tsx`) source
/// for deterministic `aether_compose_migrate` (`ktc --emit-tsx`) workflows.
pub fn transpile_compose_file_to_tsx(
    path: &Path,
    opts: &ComposeCompileOptions,
    sink: &mut ComposeDiagnosticSink,
) -> Result<String, ComposeCompileError> {
    let src = std::fs::read_to_string(path).map_err(|e| ComposeCompileError::Io {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    Ok(transpile_compose_str_to_tsx(&src, path, opts, sink)?.tsx_source)
}

/// Parses, validates, and lowers a `.kt` source string into a [`lower::LoweredTsx`] bundle.
pub fn transpile_compose_str_to_tsx(
    src: &str,
    path: &Path,
    opts: &ComposeCompileOptions,
    sink: &mut ComposeDiagnosticSink,
) -> Result<lower::LoweredTsx, ComposeCompileError> {
    let file_label = path.to_string_lossy().into_owned();
    let ast = parse_kotlin_file(src, &file_label, sink);
    let mut ws = ComposeWorkspace::from_entry(path, &ast, opts.resolve_dir.as_deref());
    ws.icons_config = opts.effective_icons_config();
    let known_components = ws.known_component_names();
    validate_kotlin_file_with_icons(
        &ast,
        &file_label,
        &known_components,
        opts.scripting,
        &ws.icons_config,
        sink,
    );

    if opts.profile.should_abort(sink) {
        return Err(ComposeCompileError::Diagnostics(sink.diagnostics().to_vec()));
    }

    Ok(lower_compose_to_tsx(&ast, path, &ws))
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;

    /// Transpiles and fully compiles `kt_src`, returning the TSX.
    fn compile_ok(kt_src: &str) -> String {
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("Screen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = lowered.tsx_source.clone();
        let mut sink = ComposeDiagnosticSink::new();
        compile_compose_str(
            kt_src,
            Path::new("Screen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
        tsx
    }

    /// A slot forwarded with `content = content` (or a lambda passed as `content =`) fills the
    /// container like a trailing lambda; a positional `Modifier` chain is the `modifier`; and
    /// `Modifier.toggleable` makes the whole row one control that flips its value.
    #[test]
    fn content_slots_positional_modifiers_and_toggleable_rows() {
        let tsx = compile_ok(
            r#"
package demo.compose
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

@Composable
fun SlotScreen() {
    var on by remember { mutableStateOf(false) }
    Column {
        Section { Text("Inside the slot") }
        Column(modifier = Modifier.padding(4.dp), content = { Text("Lambda slot") })
        Row(Modifier.toggleable(value = on, role = Role.Checkbox, onValueChange = { on = it })) {
            Checkbox(checked = on, onCheckedChange = null)
            Text("Remember me")
        }
        Row(Modifier.padding(8.dp).toggleable(value = on) { v -> on = v }) { Text("Again") }
    }
}

@Composable
private fun Section(content: @Composable ColumnScope.() -> Unit) {
    Column(modifier = Modifier.padding(16.dp), content = content)
}
"#,
        );
        assert!(tsx.contains("Inside the slot") && tsx.contains("Lambda slot"), "{tsx}");
        assert!(!tsx.contains("content={"), "{tsx}");
        assert!(
            tsx.contains("role=\"checkbox\" aria-checked={on} onClick={() => setOn((!(on)))}"),
            "{tsx}"
        );
        assert_eq!(tsx.matches("setOn((!(on)))").count(), 2, "both toggleable rows: {tsx}");
        assert!(tsx.contains("padding: 8"), "the positional modifier chain applies: {tsx}");
    }

    /// A native view takes no children: its trailing lambda is its last parameter, `fallback`,
    /// lowered to `fallback={…}` (several composables in a fragment), as `fallback = {…}` is.
    #[test]
    fn native_view_trailing_lambda_is_its_fallback() {
        let tsx = compile_ok(
            r#"
package demo.compose
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*

@Composable
fun MapScreen() {
    Column {
        NativeView("CustomCard") {
            Text("No card")
            Text("Try later")
        }
        NativeView("CustomCard", fallback = { Text("Named") })
    }
}
"#,
        );
        assert!(!tsx.contains("</NativeView>"), "{tsx}");
        assert!(tsx.contains("fallback={<>"), "{tsx}");
        assert!(tsx.contains("No card") && tsx.contains("Try later"), "{tsx}");
        assert!(tsx.contains("fallback={<span>Named</span>}"), "{tsx}");
    }

    #[test]
    fn animated_content_and_crossfade_render_the_current_state() {
        let tsx = compile_ok(
            r#"
package demo.compose
import androidx.compose.animation.*
import androidx.compose.material3.*
import androidx.compose.runtime.*

@Composable
fun RouteScreen() {
    var route by remember { mutableStateOf("/home") }
    Column {
        Button(onClick = { route = "/details" }) { Text("Go") }
        Crossfade(targetState = route, label = "fade") { r ->
            if (r == "/home") Text("Home page") else Text("Details page")
        }
        AnimatedContent(
            targetState = route,
            transitionSpec = {
                if (targetState == "/details") { fadeIn() togetherWith fadeOut() } else { fadeIn() togetherWith fadeOut() }
            },
            label = "anim"
        ) { current -> Text("Route: $current") }
    }
}
"#,
        );
        assert!(!tsx.contains("<Crossfade") && !tsx.contains("<AnimatedContent"), "{tsx}");
        assert!(tsx.contains("Home page") && tsx.contains("Details page"), "{tsx}");
        assert!(!tsx.contains("transitionSpec") && !tsx.contains("togetherWith"), "{tsx}");
        assert!(!tsx.contains("current"), "lambda param must be bound to the state: {tsx}");
        // Crossfade branches fade in and out with the default `tween(300)`.
        assert_eq!(tsx.matches("enterFrom={{ opacity: 0 }}").count(), 2, "{tsx}");
        // The outgoing branch fades out while the incoming one fades in, overlapping in a `Box`.
        assert_eq!(tsx.matches("exitTo={{ opacity: 0 }}").count(), 2, "{tsx}");
        assert!(tsx.contains("opacity 300ms"), "{tsx}");
        // One stacking `Box` around the branches plus one per branch; AnimatedContent with
        // in-place content (no branches) renders without a transition or a `Box`.
        assert_eq!(tsx.matches("<Box").count(), 3, "{tsx}");
        assert!(tsx.contains("<Box>\n"), "{tsx}");
    }

    #[test]
    fn animated_text_color_lowers_to_a_color_transition() {
        let tsx = compile_ok(
            r#"
package demo.compose
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.Color

@Composable
fun TabLabel() {
    var selected by remember { mutableStateOf(false) }
    val labelColor by animateColorAsState(
        targetValue = if (selected) Color(0xFF6750A4) else Color(0xFF49454F),
        animationSpec = tween(250),
    )
    Column {
        Button(onClick = { selected = !selected }) { Text("Toggle") }
        Text("Inbox", color = labelColor)
    }
}
"#,
        );
        assert!(tsx.contains("color 250ms"), "{tsx}");
    }

    #[test]
    fn animated_content_branches_use_transition_spec_or_compose_default() {
        let tsx = compile_ok(
            r#"
package demo.compose
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.material3.*
import androidx.compose.runtime.*

@Composable
fun TabsScreen() {
    var tab by remember { mutableStateOf(0) }
    Column {
        AnimatedContent(
            targetState = tab,
            transitionSpec = { slideInHorizontally { 40 } + fadeIn(tween(150)) togetherWith fadeOut(tween(150)) },
            label = "tabs"
        ) { t ->
            when (t) {
                0 -> Text("First tab")
                else -> Text("Other tab")
            }
        }
        AnimatedContent(targetState = tab, label = "default") { t ->
            if (t == 0) { Text("Zero") } else { Text("Nonzero") }
        }
        Crossfade(targetState = tab, animationSpec = tween(500)) { t ->
            if (t == 0) Text("A") else Text("B")
        }
    }
}
"#,
        );
        assert!(tsx.contains("translateX(40px)"), "{tsx}");
        assert!(tsx.contains("opacity 150ms"), "{tsx}");
        // Compose's default AnimatedContent motion: fade + scale in, fade out.
        assert!(tsx.contains("scale(0.92)"), "{tsx}");
        assert!(tsx.contains("opacity 220ms"), "{tsx}");
        assert!(tsx.contains("opacity 500ms"), "{tsx}");
        // Exits: the spec's `fadeOut(tween(150))`, Compose's default `fadeOut(tween(90))`, and
        // Crossfade's `fadeOut`. A property has one transition, so an exit fade runs with the
        // enter side's opacity timing (§17.4).
        assert_eq!(tsx.matches("exitTo={{ opacity: 0 }}").count(), 6, "{tsx}");
        assert!(!tsx.contains("opacity 90ms"), "{tsx}");
        assert!(tsx.contains("First tab") && tsx.contains("Other tab"), "{tsx}");
        assert!(!tsx.contains("togetherWith"), "{tsx}");
    }

    #[test]
    fn crossfade_wraps_each_else_if_branch_and_accepts_size_transform() {
        let tsx = compile_ok(
            r#"
package demo.compose
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.material3.*
import androidx.compose.runtime.*

@Composable
fun StepsScreen() {
    var step by remember { mutableStateOf(0) }
    Column {
        Crossfade(targetState = step) { s ->
            if (s == 0) Text("Step zero") else if (s == 1) Text("Step one") else Text("Step two")
        }
        AnimatedContent(
            targetState = step,
            transitionSpec = {
                if (targetState > initialState) {
                    slideInVertically { 30 } + fadeIn() togetherWith fadeOut() using SizeTransform(clip = false)
                } else {
                    fadeIn() togetherWith fadeOut()
                }
            },
        ) { s ->
            Text("Count $s")
        }
        AnimatedContent(targetState = step, transitionSpec = { EnterTransition.None togetherWith ExitTransition.None }) { s ->
            when (s) { 0 -> Text("None zero") else -> Text("None other") }
        }
    }
}
"#,
        );
        // Three branches, three fade-in boxes (else-if chains are wrapped branch by branch).
        assert_eq!(tsx.matches("enterFrom={{ opacity: 0 }}").count(), 3, "{tsx}");
        assert!(tsx.contains("Step zero") && tsx.contains("Step one") && tsx.contains("Step two"));
        assert!(!tsx.contains("SizeTransform") && !tsx.contains("using"), "{tsx}");
        assert!(tsx.contains("None zero") && tsx.contains("None other"), "{tsx}");
        // Three Crossfade exits; `ExitTransition.None` writes none.
        assert_eq!(tsx.matches("exitTo={{ opacity: 0 }}").count(), 3, "{tsx}");
    }

    #[test]
    fn unsupported_crossfade_and_animated_content_transitions_are_warnings() {
        let src = r#"
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.material3.*
import androidx.compose.runtime.*

@Composable
fun WarnScreen() {
    var tab by remember { mutableStateOf(0) }
    Column {
        AnimatedContent(
            targetState = tab,
            transitionSpec = { slideIntoContainer(AnimatedContentTransitionScope.SlideDirection.Left) togetherWith fadeOut() },
        ) { t -> if (t == 0) Text("A") else Text("B") }
        AnimatedContent(
            targetState = tab,
            transitionSpec = { fadeIn() togetherWith slideOutOfContainer(AnimatedContentTransitionScope.SlideDirection.Left) },
        ) { t -> if (t == 0) Text("E") else Text("F") }
        AnimatedContent(
            targetState = tab,
            transitionSpec = { fadeIn() togetherWith ExitTransition.KeepUntilTransitionsFinished },
        ) { t -> if (t == 0) Text("G") else Text("H") }
        Crossfade(targetState = tab, animationSpec = keyframes { durationMillis = 300 }) { t ->
            if (t == 0) Text("C") else Text("D")
        }
    }
}
"#;
        let opts = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let _ = transpile_compose_str_to_tsx(src, Path::new("WarnScreen.kt"), &opts, &mut sink);
        let warnings: Vec<_> = sink
            .diagnostics()
            .iter()
            .filter(|d| d.code == "AE2002")
            .map(|d| d.message.clone())
            .collect();
        assert!(warnings.iter().any(|m| m.contains("slideIntoContainer")), "{warnings:?}");
        assert!(
            warnings.iter().any(|m| m.contains("exit transition `slideOutOfContainer`")),
            "{warnings:?}"
        );
        assert!(warnings.iter().any(|m| m.contains("KeepUntilTransitionsFinished")), "{warnings:?}");
        assert!(warnings.iter().any(|m| m.contains("Crossfade") && m.contains("keyframes")), "{warnings:?}");
    }

    #[test]
    fn basic_text_field_lowers_to_an_input_and_its_decoration_hint_to_the_placeholder() {
        let tsx = compile_ok(
            r#"
package demo.compose
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.*
import androidx.compose.runtime.*

@Composable
fun FilterScreen() {
    var q by remember { mutableStateOf("") }
    Column {
        BasicTextField(
            value = q,
            onValueChange = { q = it },
            decorationBox = { innerTextField ->
                Box(modifier = Modifier.padding(12.dp)) {
                    if (q.isEmpty()) {
                        Text("Filter feed items")
                    }
                    innerTextField()
                }
            }
        )
        BasicTextField(value = q, onValueChange = { q = it })
    }
}
"#,
        );
        assert!(!tsx.contains("BasicTextField") && !tsx.contains("innerTextField"), "{tsx}");
        assert_eq!(tsx.matches("<input").count(), 2, "{tsx}");
        assert!(tsx.contains("placeholder=\"Filter feed items\""), "{tsx}");
        assert_eq!(tsx.matches("Filter feed items").count(), 1, "hint is the placeholder: {tsx}");
        assert!(
            tsx.contains("backgroundColor: 'transparent'"),
            "BasicTextField has no chrome: {tsx}"
        );
    }

    #[test]
    fn material_type_roles_name_heading_levels() {
        let tsx = compile_ok(
            r#"
package demo.compose
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.*

@Composable
fun HeadingsScreen() {
    Column {
        Text("Hero", style = MaterialTheme.typography.displayMedium)
        Text("Page", style = MaterialTheme.typography.headlineLarge)
        Text("Section", style = MaterialTheme.typography.headlineMedium.copy(color = Color.Red))
        Text("Card", style = MaterialTheme.typography.titleMedium)
        Text("Small", style = MaterialTheme.typography.titleSmall)
        Text("Marked", modifier = Modifier.semantics { heading() })
        Text("Body", style = MaterialTheme.typography.bodyLarge)
        Text("Plain")
    }
}
"#,
        );
        for (tag, text) in [
            ("h1", "Hero"),
            ("h1", "Page"),
            ("h2", "Section"),
            ("h5", "Card"),
            ("h6", "Small"),
            ("h2", "Marked"),
            ("span", "Body"),
            ("span", "Plain"),
        ] {
            let at = tsx.find(&format!(">{text}</")).unwrap_or_else(|| panic!("{text}: {tsx}"));
            let open = tsx[..at].rfind('<').unwrap();
            assert!(tsx[open..].starts_with(&format!("<{tag}")), "{text} is not <{tag}>: {tsx}");
        }
        // Type roles emit `@layer components` classes (`.ae-*`) rather than inline styles, so
        // app stylesheets can override them while only `.copy(...)` overrides stay inline.
        assert!(tsx.contains(r#"<h1 className="ae-display-md">Hero</h1>"#), "{tsx}");
        assert!(tsx.contains(r#"<h1 className="ae-headline-lg">Page</h1>"#), "{tsx}");
        assert!(
            tsx.contains(
                r#"<h2 className="ae-headline-md" style={{color: '#ef4444'}}>Section</h2>"#
            ),
            "{tsx}"
        );
        assert!(tsx.contains(r#"<h5 className="ae-title-md">Card</h5>"#), "{tsx}");
        assert!(tsx.contains(r#"<h6 className="ae-title-sm">Small</h6>"#), "{tsx}");
        assert!(tsx.contains(r#"<span className="ae-body-lg">Body</span>"#), "{tsx}");
    }

    #[test]
    fn single_choice_segmented_buttons_lower_to_a_segmented_control() {
        let tsx = compile_ok(
            r#"
package demo.compose
import androidx.compose.material3.*
import androidx.compose.runtime.*

@Composable
fun FrequencyScreen() {
    var frequency by remember { mutableStateOf("Weekly") }
    var shown by remember { mutableStateOf("Daily") }
    val options = listOf("Daily", "Weekly", "Monthly")
    Column {
    SingleChoiceSegmentedButtonRow {
        options.forEachIndexed { index, option ->
            SegmentedButton(
                selected = frequency == option,
                onClick = { frequency = option },
                shape = SegmentedButtonDefaults.itemShape(index = index, count = options.size),
            ) {
                Text(option)
            }
        }
    }
    SingleChoiceSegmentedButtonRow {
        options.forEachIndexed { index, option ->
            SegmentedButton(
                selected = shown == option,
                onClick = { frequency = option },
                shape = SegmentedButtonDefaults.itemShape(index = index, count = options.size),
            ) {
                Text(option)
            }
        }
    }
    }
}
"#,
        );
        assert_eq!(tsx.matches("<SegmentedControl").count(), 2, "{tsx}");
        assert!(tsx.contains("value={frequency}"), "{tsx}");
        assert!(tsx.contains("value={shown}"), "{tsx}");
        assert!(!tsx.contains("SegmentedButton"), "{tsx}");
        assert_eq!(
            tsx.matches("=> setFrequency(e.target.value)").count(),
            2,
            "both rows write frequency: {tsx}"
        );
    }

    #[test]
    fn exposed_dropdown_menu_lowers_to_a_picker() {
        let tsx = compile_ok(
            r#"
package demo.compose
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier

@Composable
fun PlanScreen() {
    var plan by remember { mutableStateOf("Starter") }
    var expanded by remember { mutableStateOf(false) }
    ExposedDropdownMenuBox(expanded = expanded, onExpandedChange = { expanded = it }) {
        OutlinedTextField(
            value = plan,
            onValueChange = {},
            readOnly = true,
            modifier = Modifier.menuAnchor(MenuAnchorType.PrimaryNotEditable),
        )
        ExposedDropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            listOf("Starter", "Pro").forEach { option ->
                DropdownMenuItem(
                    text = { Text(option) },
                    onClick = {
                        plan = option
                        expanded = false
                    },
                )
            }
        }
    }
}
"#,
        );
        assert_eq!(tsx.matches("<Picker").count(), 1, "{tsx}");
        assert!(tsx.contains("value={plan}"), "{tsx}");
        assert!(tsx.contains("setPlan"), "{tsx}");
        assert!(!tsx.contains("DropdownMenuItem") && !tsx.contains("<input"), "{tsx}");
    }

    #[test]
    fn web_style_composable_names_are_unknown_components() {
        let names = ["Paragraph", "H1", "Link", "ScrollView", "Table", "SegmentedControl", "Gauge"];
        for name in names {
            let src = format!(
                "package demo.compose\n\
                 import androidx.compose.runtime.*\n\n\
                 @Composable\nfun S() {{\n    {name}(\"x\")\n}}\n"
            );
            let mut sink = ComposeDiagnosticSink::new();
            let _ = compile_compose_str(
                &src,
                Path::new("S.kt"),
                &ComposeCompileOptions::default(),
                &mut sink,
            );
            assert!(
                sink.diagnostics().iter().any(|d| d.code == "AE2005"),
                "{name}: {:?}",
                sink.diagnostics()
            );
        }
    }

    #[test]
    fn dp_value_on_a_unit_parameter_is_the_number() {
        let tsx = compile_ok(
            r#"
package demo.compose
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

@Composable
fun Level(elevation: Dp) {
    Text(text = "${elevation.value.toInt()}dp")
}

@Composable
fun LevelsScreen() {
    Column {
        Level(0.dp)
        Level(12.dp)
    }
}
"#,
        );
        assert!(!tsx.contains(".value"), "{tsx}");
    }

    #[test]
    fn tab_row_and_bottom_sheet_lower_to_tabs_and_a_sheet() {
        let kt_src = r#"
package demo.compose

import androidx.compose.runtime.*
import com.google.aetherux.*

@Screen(title = "Tabs")
@Composable
fun TabsScreen() {
  var tab by remember { mutableStateOf(0) }
  var showSheet by remember { mutableStateOf(false) }
  Column {
    TabRow(selectedTabIndex = tab) {
      Tab(selected = tab == 0, onClick = { tab = 0 }, text = { Text("Overview") })
      Tab(selected = tab == 1, onClick = { tab = 1 }, text = { Text("Specs") })
    }
    when (tab) {
      0 -> Text("Overview body")
      else -> Text("Specs body")
    }
    Button(onClick = { showSheet = true }) { Text("Filters") }
    ModalBottomSheet(visibleKey = "showSheet") {
      Text("Filter options")
    }
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("TabsScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert!(tsx.contains("<TabList"), "{tsx}");
        assert_eq!(tsx.matches("<Tab ").count(), 2, "{tsx}");
        assert!(tsx.contains("selected={"), "{tsx}");
        assert!(tsx.contains("<BottomSheet"), "{tsx}");
        assert!(!tsx.contains("direction=\"bottom\""), "{tsx}");
        let mut sink = ComposeDiagnosticSink::new();
        compile_compose_str(
            kt_src,
            Path::new("TabsScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
    }

    #[test]
    fn named_query_and_entity_set_status_read_the_status_bindings() {
        let kt_src = r#"
import androidx.compose.material3.*
import androidx.compose.runtime.*
import com.google.aetherux.*

@Composable
fun FeedScreen() {
  val (rows, feedMeta) = rememberQuery("feed", "/api/feed.json")
  val (ids, setMeta) = rememberEntitySet("items", "/api/items.json", entityType = "product")
  Column {
    Text(text = if (feedMeta.loading || setMeta.loading) "Loading" else rows.toString())
    Text(text = feedMeta.error ?: "")
    Button(onClick = { feedMeta.refetch() }) { Text("Reload") }
    Html(html = "<p>Inline</p>")
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("FeedScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert!(
            tsx.contains(
                "const [feed, {loading: feed_loading, error: feed_error, refetch: feed_refetch}] = useQuery('feed'"
            ),
            "{tsx}"
        );
        assert!(tsx.contains("(feed_loading || loading)"), "{tsx}");
        assert!(tsx.contains("String(feed)"), "the data variable reads the query rows:\n{tsx}");
        assert!(tsx.contains("feed_error"), "{tsx}");
        assert!(tsx.contains("feed_refetch()"), "{tsx}");
        assert!(!tsx.contains("feedMeta") && !tsx.contains("setMeta"), "{tsx}");
        assert!(tsx.contains("<iframe srcDoc="), "`Html` is a known composable:\n{tsx}");
        let mut sink = ComposeDiagnosticSink::new();
        compile_compose_str(
            kt_src,
            Path::new("FeedScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
    }

    #[test]
    fn stock_focus_key_form_field_and_color_role_idioms_lower() {
        let kt_src = r#"
import androidx.compose.foundation.background
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.*
import com.google.aetherux.*

@Composable
fun FieldsScreen() {
  var email by remember { mutableStateOf("") }
  var focused by remember { mutableStateOf(false) }
  var submitted by remember { mutableStateOf(0) }
  var note by remember { mutableStateOf<String?>(null) }
  Form(id = "signup") {
    OutlinedTextField(
      value = email,
      onValueChange = { email = it },
      modifier = Modifier
        .formField("email", required = true)
        .onFocusChanged { focused = it.isFocused }
        .onKeyEvent { event ->
          if (event.key == Key.Enter) {
            submitted += 1
            true
          } else false
        },
    )
    Text(
      text = note?.toString() ?: "",
      color = MaterialTheme.colorScheme.onSurfaceVariant,
      modifier = Modifier.background(MaterialTheme.colorScheme.primaryContainer),
    )
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("FieldsScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        // 1. `Modifier.formField(name, required)` names the control for its form.
        assert!(tsx.contains("name=\"email\"") && tsx.contains("required={true}"), "{tsx}");
        // 4. `onFocusChanged` is an `onFocus` / `onBlur` pair; `onKeyEvent` an `onKeyDown`.
        assert!(tsx.contains("onFocus={() => setFocused(true)}"), "{tsx}");
        assert!(tsx.contains("onBlur={() => setFocused(false)}"), "{tsx}");
        assert!(
            tsx.contains("onKeyDown={(e: any) =>") && tsx.contains("e.key === 'Enter'"),
            "{tsx}"
        );
        // 3. Material 3 roles without an Aether token of their name map to one.
        assert!(tsx.contains("var(--color-text-muted)"), "{tsx}");
        assert!(tsx.contains("var(--color-primary-subtle)"), "{tsx}");
        assert!(!tsx.contains("on-surface-variant") && !tsx.contains("primary-container"), "{tsx}");
        // 6. `x?.toString() ?: ""` is "" for null, never "null".
        assert!(tsx.contains("(note == null ? null : String(note))"), "{tsx}");
        let mut sink = ComposeDiagnosticSink::new();
        compile_compose_str(
            kt_src,
            Path::new("FieldsScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
    }

    #[test]
    fn expressive_sizes_destructive_buttons_and_image_modifiers_lower() {
        let kt_src = r#"
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import coil.compose.AsyncImage
import com.google.aetherux.*

@Composable
fun ButtonsScreen() {
  Column {
    FilledTonalButton(
      onClick = {},
      modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
      contentPadding = ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
    ) { Text("Edit") }
    Button(onClick = {}, modifier = Modifier.heightIn(ButtonDefaults.MediumContainerHeight)) {
      Text("Big")
    }
    DestructiveButton(onClick = {}) { Text("Delete") }
    Button(
      onClick = {},
      colors = ButtonDefaults.buttonColors(
        containerColor = MaterialTheme.colorScheme.error,
        contentColor = MaterialTheme.colorScheme.onError,
      ),
    ) { Text("Remove") }
    AsyncImage(
      model = "/images/a.png",
      contentDescription = "A",
      modifier = Modifier.zoomable().loading("lazy").gallery("feed"),
    )
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("ButtonsScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        let line = |needle: &str| {
            tsx.lines().find(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle}: {tsx}"))
        };
        // Material 3 Expressive container heights are Aether sizes, without inline heights.
        let edit = line(">Edit<");
        assert!(edit.contains("size=\"sm\"") && edit.contains("variant=\"secondary\""), "{edit}");
        assert!(!edit.contains("height") && !edit.contains("padding"), "{edit}");
        assert!(line(">Big<").contains("size=\"xl\""), "{tsx}");
        // `DestructiveButton` and the error-colored stock `Button` are the destructive variant.
        assert!(line(">Delete<").contains("variant=\"destructive\""), "{tsx}");
        let remove = line(">Remove<");
        assert!(remove.contains("variant=\"destructive\""), "{remove}");
        assert!(!remove.contains("backgroundColor"), "{remove}");
        // Aether image extensions as modifiers.
        let img = line("<img");
        assert!(
            img.contains("zoomable={true}")
                && img.contains("loading=\"lazy\"")
                && img.contains("gallery=\"feed\""),
            "{img}"
        );
        let mut sink = ComposeDiagnosticSink::new();
        compile_compose_str(
            kt_src,
            Path::new("ButtonsScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
    }

    #[test]
    fn stock_button_colors_badges_and_semantics_are_variants_and_attrs() {
        let kt_src = r#"
import androidx.compose.foundation.border
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import com.google.aetherux.*

@Composable
fun FilterScreen() {
  var filter by remember { mutableStateOf("all") }
  Row {
    Button(
      onClick = { filter = "all" },
      colors = if (filter == "all") ButtonDefaults.buttonColors() else ButtonDefaults.textButtonColors(),
    ) { Text("All") }
    Button(
      onClick = { filter = "mine" },
      colors = if (filter == "mine") ButtonDefaults.buttonColors() else ButtonDefaults.outlinedButtonColors(),
      border = if (filter == "mine") null else ButtonDefaults.outlinedButtonBorder(enabled = true),
    ) { Text("Mine") }
    Button(
      onClick = {},
      colors = ButtonDefaults.buttonColors(containerColor = Color(0xFF2563EB), contentColor = Color.White),
      modifier = Modifier.semantics { contentDescription = "Add blue" }.a11yHint("Adds a bar"),
    ) { Text("+") }
    Badge(containerColor = MaterialTheme.colorScheme.secondaryContainer) { Text("Beta") }
    Badge(
      containerColor = Color.Transparent,
      contentColor = MaterialTheme.colorScheme.onSurface,
      modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline, CircleShape),
    ) { Text("Draft") }
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("FilterScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        let line = |needle: &str| {
            tsx.lines().find(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle}: {tsx}"))
        };
        // A variant chosen by state is one button with a conditional variant.
        assert!(line(">All<").contains("variant={((filter === 'all') ? 'primary' : 'ghost')}"));
        let mine = line(">Mine<");
        assert!(mine.contains("variant={((filter === 'mine') ? 'primary' : 'outline')}"), "{mine}");
        assert!(!mine.contains("border"), "{mine}");
        // Custom colors stay inline styles on the filled button.
        let plus = line(">+<");
        assert!(plus.contains("variant=\"primary\"") && plus.contains("backgroundColor"), "{plus}");
        assert!(plus.contains("aria-label=\"Add blue\""), "{plus}");
        assert!(plus.contains("aria-description=\"Adds a bar\""), "{plus}");
        // Badge colors are the badge variants; the outline badge's border is the variant's own.
        assert!(line(">Beta<").contains("<Badge variant=\"secondary\">"), "{tsx}");
        assert_eq!(line(">Draft<").trim(), "<Badge variant=\"outline\">Draft</Badge>");
        let mut sink = ComposeDiagnosticSink::new();
        compile_compose_str(
            kt_src,
            Path::new("FilterScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
    }

    #[test]
    fn screen_parameters_are_its_props() {
        // A Compose screen takes its data as parameters: `newsFeed` is the route data's
        // `news_feed`, with the parameter's default when the key is absent.
        let kt_src = r#"
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import com.google.aetherux.*

@Screen(title = "Feed")
@Composable
fun FeedScreen(newsFeed: List<Map<String, Any?>> = emptyList(), title: String = "News") {
  var query by remember { mutableStateOf("") }
  Column {
    Text(text = title)
    LazyColumn {
      items(
        newsFeed.filter { item ->
          query.isEmpty() || (item["title"] as String? ?: "").lowercase().contains(query.lowercase())
        },
        key = { it["id"] as String },
      ) { item -> Text(text = item["title"] as String) }
    }
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("FeedScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert!(tsx.contains("{(props.title || 'News')}"), "{tsx}");
        assert!(tsx.contains("(props.news_feed || []).filter((item) =>"), "{tsx}");
        assert!(tsx.contains("(item.title || '').toLowerCase().includes(query.toLowerCase())"));
        assert!(tsx.contains("item.title"), "{tsx}");
        let mut sink = ComposeDiagnosticSink::new();
        compile_compose_str(
            kt_src,
            Path::new("FeedScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
    }

    #[test]
    fn map_index_reads_and_elvis_is_null_only() {
        let kt_src = r#"
import androidx.compose.material3.*
import androidx.compose.runtime.*
import com.google.aetherux.*

@Composable
fun CatalogScreen() {
  var draft by remember { mutableStateOf("") }
  var qty by remember { mutableStateOf("") }
  val (product) = rememberEntity("product", "item_1")
  val (rows) = rememberEntitySet("items", "/api/items.json", entityType = "product")
  val title = product["title"] as String? ?: "Untitled"
  val shown = draft.ifEmpty { title }
  val code = (product["code"] as String?).orEmpty().ifEmpty { "none" }
  val tags = rows.ifEmpty { listOf(product) }
  val n = qty.toIntOrNull() ?: 1
  Column {
    Text(text = shown + code + tags.size + n)
    Text(text = product["display-name"] as String? ?: "")
    rows.forEach { row -> Text(text = row["name"] as String) }
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("CatalogScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        // `m["key"]` on a data map is the property read `m.key`, whatever the map is called;
        // a key that is not an identifier stays bracketed.
        assert!(tsx.contains("(product.title ?? 'Untitled')"), "{tsx}");
        assert!(tsx.contains("row.name"), "{tsx}");
        // `?:` replaces only null; "empty means unset" is spelled `ifEmpty`, which on a
        // string is exactly `||` (also through `.orEmpty()`); on a list it stays a length test.
        assert!(tsx.contains("(draft || title)"), "{tsx}");
        assert!(tsx.contains("(product.code || 'none')"), "{tsx}");
        assert!(tsx.contains("rows.length === 0 ?"), "{tsx}");
        // `x ?: ""` is `x || ''` for a `String?`.
        assert!(tsx.contains("(product['display-name'] || '')"), "{tsx}");
        // `toIntOrNull()` lowers to a call that yields `NaN`, so its fallback stays `||`.
        assert!(tsx.contains(" || 1)"), "{tsx}");
        let mut sink = ComposeDiagnosticSink::new();
        compile_compose_str(
            kt_src,
            Path::new("CatalogScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
    }

    #[test]
    fn legacy_dsl_comparison_combinators_are_not_operators() {
        // `a.eq(b)` / `a.gt(b)` were the removed expression DSL's; Kotlin has no such members,
        // so they are left as written rather than read as `===` / `>`.
        let kt_src = r#"
import androidx.compose.material3.*
import androidx.compose.runtime.*

@Composable
fun CountScreen() {
  var count by remember { mutableStateOf(0) }
  val big = count.and(true)
  Text(text = if (count > 3 && big) "big" else "small")
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("CountScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        assert!(lowered.tsx_source.contains("(count && true)"), "{}", lowered.tsx_source);
    }

    #[test]
    fn compiles_idiomatic_compose_counter_to_ui_screen_pb() {
        let kt_src = r#"
package demo.compose

import androidx.compose.runtime.*
import com.google.aetherux.*

@Screen(title = "Compose Counter")
@Composable
fun CounterScreen() {
  var count by remember { mutableStateOf(5) }
  Column(modifier = Modifier.padding(20.dp).gap(12.dp)) {
    Text(
      text = "Count is $count",
      fontSize = 20.sp,
      fontWeight = "bold",
      color = AetherTheme.colors.text,
    )
    Button(onClick = { count += 1 }) {
      Text("Increment")
    }
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let bytes = compile_compose_str(
            kt_src,
            Path::new("CounterScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .expect("CounterScreen.kt should compile cleanly");
        assert!(sink.is_empty());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert_eq!(screen.title().to_str().unwrap(), "Compose Counter");
        assert!(screen.has_root());
        let count_init = screen.initial_state().get("count").expect("count in initial_state");
        assert_eq!(count_init.int_value(), 5);
    }

    #[test]
    fn compiles_local_data_class_and_conditional_qualified_border_stroke() {
        let kt_src = r#"
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

@Composable
fun Component() {
    data class Row(val id: String, val acked: Boolean)
    var rows by remember { mutableStateOf(listOf(Row("a", false), Row("b", true))) }
    Column(modifier = Modifier.padding(8.dp)) {
        rows.forEach { r ->
            Surface(
                color = Color(0xFF1E293B),
                border = if (r.acked) null else androidx.compose.foundation.BorderStroke(1.dp, Color(0xFF334155))
            ) {
                Text(r.id)
            }
        }
    }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let res = compile_compose_str(
            kt_src,
            Path::new("Component.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        );
        assert!(res.is_ok(), "compile failed: {res:?}\n{}", sink.to_text());
    }

    #[test]
    fn unknown_component_diagnostic_has_default_fix() {
        let mut sink = ComposeDiagnosticSink::new();
        sink.error("AE2005", "a.kt", Span::new(1, 1, 0, 1), "Unknown component `Foo`.");
        let d = &sink.diagnostics()[0];
        assert!(d.suggestion.as_deref().is_some_and(|s| s.contains("Import the component")));
    }
    #[test]
    fn compiles_material3_text_style_brush_gradient_and_helper_callbacks() {
        let kt_src = r#"
package com.example.aether.evals

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun EvalComponent() {
  var dragX by remember { mutableStateOf(0.0) }
  var isWin by remember { mutableStateOf(false) }
  val step = ((dragX + 22.5) / 45.0).toInt().coerceIn(0, 6)

  Column(
    modifier =
      Modifier.width(320.dp)
        .height(200.dp)
        .background(Brush.verticalGradient(listOf(Color(0xFF808080), Color(0xFFD3D3D3))))
        .padding(8.dp)
  ) {
    Box(
      modifier =
        Modifier.width(304.dp)
          .height(120.dp)
          .clip(
            RoundedCornerShape(
              topStart = 12.dp,
              topEnd = 12.dp,
              bottomEnd = 4.dp,
              bottomStart = 4.dp,
            )
          )
    ) {
      Image(
        painter = painterResource("assets/thumb.png"),
        contentDescription = null,
        modifier = Modifier.align(Alignment.Center).size(100.dp),
      )
      Box(
        modifier =
          Modifier.offset(x = 240.dp, y = 90.dp)
            .size(32.dp)
            .border(
              if (isWin) 3.dp else 0.dp,
              if (isWin) Color(0xFFFFFFFF) else Color(0x00000000),
            )
      ) {
        Text(
          text = "Step $step",
          maxLines = 1,
          overflow = TextOverflow.Ellipsis,
          style =
            TextStyle(
              fontSize = 12.sp,
              lineHeight = 16.sp,
              fontWeight = FontWeight.Bold,
              color = Color(0xFFFFFFFF),
            ),
        )
      }
    }
    ActionBtn(label = "Toggle") {
      isWin = !isWin
    }
  }
}

@Composable
fun ActionBtn(label: String, onClick: () -> Unit) {
  Box(
    modifier = Modifier.width(80.dp).height(32.dp).clickable { onClick() },
    contentAlignment = Alignment.Center,
  ) {
    Text(text = label)
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("EvalComponent.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .expect("should lower cleanly to TSX");
        assert!(sink.is_empty());
        assert!(lowered.tsx_source.contains("linear-gradient(180deg, #808080, #d3d3d3)"));
        assert!(lowered.tsx_source.contains("Math.trunc("));
        assert!(lowered.tsx_source.contains("borderTopStartRadius: 12"));
        assert!(lowered.tsx_source.contains("borderBottomEndRadius: 4"));
        assert!(lowered.tsx_source.contains("textOverflow: 'ellipsis'"));
        assert!(lowered.tsx_source.contains("transparent"));
        assert!(!lowered.tsx_source.contains("onClick()"));

        let bytes = compile_compose_str(
            kt_src,
            Path::new("EvalComponent.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .expect("EvalComponent.kt should compile cleanly to UIScreen.pb");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_nested_if_branches_local_lambda_helpers_and_conditional_modifiers_in_strict_mode() {
        let kt_src = r#"
package com.example.aether.evals

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

@Composable
fun ConnectFourAndPlaylistEval() {
  var winner by remember { mutableStateOf(0) }
  var isDraw by remember { mutableStateOf(false) }
  var turn by remember { mutableStateOf(1) }
  var board by remember { mutableStateOf(List(42) { 0 }) }
  var selectedTab by remember { mutableStateOf(0) }

  val onDrop = { col: Int ->
    if (winner == 0 && !isDraw) {
      var targetRow = -1
      for (r in 0..5) {
        val row = 5 - r
        if (board[row * 7 + col] == 0) {
          targetRow = row
          break
        }
      }
      if (targetRow != -1) {
        val hitIdx = targetRow * 7 + col
        board = board.mapIndexed { idx, v -> if (idx == hitIdx) turn else v }
        turn = if (turn == 1) 2 else 1
      }
    }
  }

  val statusPillModifier =
    if (winner == 1) {
      Modifier.clip(RoundedCornerShape(100.dp))
        .background(Color(0x33FF3B5C))
        .border(1.dp, Color(0x66FF3B5C), RoundedCornerShape(100.dp))
        .padding(horizontal = 14.dp, vertical = 6.dp)
    } else {
      Modifier.clip(RoundedCornerShape(100.dp))
        .background(Color(0x0FFFFFFF))
        .padding(horizontal = 14.dp, vertical = 6.dp)
    }

  Column(modifier = Modifier.width(360.dp).padding(16.dp)) {
    Row(modifier = statusPillModifier, verticalAlignment = Alignment.CenterVertically) {
      Text(text = if (winner == 1) "Player 1 Wins" else "In Progress")
    }
    Row(modifier = Modifier.fillMaxWidth()) {
      (0..6).forEach { col ->
        if (board[col] == 0) {
          val borderW = if (turn == 1) 2.dp else 0.dp
          val borderC = if (turn == 1) Color(0xFFFFFFFF) else Color.Transparent
          Box(
            modifier =
              Modifier.size(36.dp)
                .clip(CircleShape)
                .border(borderW, borderC, CircleShape)
                .clickable { onDrop(col) }
          )
        }
      }
    }
    if (selectedTab == 0) {
      Column { Text(text = "Tab 0") }
    } else {
      if (selectedTab == 1) {
        Column { Text(text = "Tab 1") }
      } else {
        Column { Text(text = "Tab 2") }
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions {
            profile: ComposeCompilerProfile::Strict,
            ..ComposeCompileOptions::default()
        };
        let mut sink = ComposeDiagnosticSink::new();
        let bytes = compile_compose_str(
            kt_src,
            Path::new("ConnectFourAndPlaylistEval.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile cleanly in strict mode");
        assert!(sink.is_empty());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn test_compile_varispeed_and_scicalc_eval_patterns() {
        let kt_src = r#"
import androidx.compose.runtime.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.*

fun evaluateExpression(expr: String): String {
  val trimmed = expr.trim()
  if (trimmed.endsWith("!")) {
    val numStr = trimmed.removeSuffix("!").trim()
    val n = numStr.toIntOrNull() ?: return "0"
    return n.toString()
  }
  val tokens = trimmed.split(" ").filter { it.isNotEmpty() }
  if (tokens.size == 1) {
    val d = tokens[0].toDoubleOrNull() ?: return tokens[0]
    return d.toInt().toString()
  }
  val pass1 = mutableListOf<String>()
  var i = 0
  while (i < tokens.size) {
    val t = tokens[i]
    if (t == "×" && pass1.size > 0 && i + 1 < tokens.size) {
      val prev = pass1.removeAt(pass1.size - 1).toDoubleOrNull() ?: 0.0
      val next = tokens[i + 1].toDoubleOrNull() ?: 0.0
      pass1.add((prev * next).toInt().toString())
      i += 2
    } else {
      pass1.add(t)
      i++
    }
  }
  return if (pass1.isEmpty()) "0" else pass1[0]
}

@Composable
fun EvalComponent() {
  var rateX100 by remember { mutableStateOf(105) }
  var expression by remember { mutableStateOf("") }
  var mainText by remember { mutableStateOf("0") }

  val whole = rateX100 / 100
  val frac = rateX100 % 100
  val fracStr = if (frac < 10) "0$frac" else "$frac"
  val rateText = "$whole.${fracStr}x"

  val onKey = { key: String ->
    if (key == "+") {
      expression =
        if (expression.endsWith(" ")) {
          expression.dropLast(3) + " + "
        } else {
          "$expression + "
        }
      mainText = expression
    } else if (key == "=") {
      mainText = evaluateExpression(expression)
    } else {
      expression += key
      mainText = expression
    }
  }

  Column(modifier = Modifier.width(300.dp).padding(16.dp)) {
    Text(text = rateText)
    Text(text = mainText)
    Box(modifier = Modifier.size(40.dp).clickable { onKey("7") }) {
      Text(text = "7")
    }
  }
}
"#;
        let options = ComposeCompileOptions {
            profile: ComposeCompilerProfile::Strict,
            ..ComposeCompileOptions::default()
        };
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("VarispeedAndSciCalcEval.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile cleanly");
        assert!(
            lowered.tsx_source.contains("Math.trunc(rateX100 / 100)"),
            "expected integer division truncation in TSX, got:\n{}",
            lowered.tsx_source
        );
        assert!(
            !lowered.tsx_source.contains("[...expression.slice"),
            "expected string concatenation instead of array spread on dropLast, got:\n{}",
            lowered.tsx_source
        );
        let bytes = compile_compose_str(
            kt_src,
            Path::new("VarispeedAndSciCalcEval.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile cleanly in strict mode");
        assert!(sink.is_empty());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_p0_and_p1_kotlin_compose_syntax_parity_features() {
        let kt_src = r#"
package com.example.aether.evals

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import java.text.NumberFormat
import java.util.Currency
import java.util.Locale
import kotlin.math.*

data class Product(
  val id: Int,
  val title: String,
  val price: Int,
  val discount: Int = 0,
  val tags: List<String> = emptyList(),
) {
  val finalPrice: Int
    get() = price - discount

  val formattedBadge: String
    get() {
      return "$title ($$finalPrice)"
    }

  fun priceWithTax(ratePct: Int): Int = finalPrice + (finalPrice * ratePct) / 100

  companion object {
    val DEFAULT_TAX_PCT = 10
    fun defaultProduct(): Product = Product(0, "Starter", 100, 15, listOf("featured", "new"))
  }
}

fun parseSignedInt(raw: String): Int {
  val s = raw.trim()
  if (s.startsWith("-")) {
    return -parseSignedInt(s.substring(1))
  }
  return s.toIntOrNull() ?: 0
}

@Composable
fun P0P1FeatureScreen() {
  var items by remember {
    mutableStateOf(
      listOf(
        Product(1, "Keyboard", 120, 20, listOf("hw", "input")),
        Product(2, "Mouse", 60, 5, listOf("hw", "pointer")),
      )
    )
  }
  var selectedId by remember { mutableStateOf(0) }
  var rawQuery by remember { mutableStateOf(" -42 ") }
  var mountedFlag by remember { mutableStateOf(false) }

  LaunchedEffect(Unit) {
    mountedFlag = true
  }

  val fallbackZero = selectedId ?: 99
  val parsedVal = parseSignedInt(rawQuery)
  val isDigitChar = '5' in '0'..'9' && 'z' !in '0'..'9'
  val inScoreRange = parsedVal in -100..100
  val rangeTier = when (selectedId) {
    in 1..10 -> "primary"
    !in 0..100 -> "out"
    else -> "none"
  }

  val sortedByPrice = items.sortedBy { it.price }
  val sortedDesc = items.sortedByDescending { it.price }
  val cheapest = items.minByOrNull { it.price }
  val priciest = items.maxByOrNull { it.price }
  val minPrice = items.minOf { it.price }
  val maxPrice = items.maxOf { it.price }
  val allTags = items.flatMap { it.tags }.distinct()
  val uniqueByDiscount = items.distinctBy { it.discount }.reversed()
  val lastMatch = items.findLast { it.price > 50 }
  val lastIdx = items.indexOfLast { it.price > 50 }
  val joinedTitles = items.joinToString(separator = " | ", prefix = "[", postfix = "]") { it.title }
  val remainingAfterMinus = items - items[0]
  val tagSet = setOf("a", "b") - listOf("b")
  val numList = listOf(10, 20, 30)
  val numSum = numList.sum()
  val numAvg = numList.average()
  val lastListIdx = numList.lastIndex

  val pairVal = Pair("Key", 123)
  val tripleVal = Triple("A", "B", "C")
  val (pairKey, pairNum) = pairVal
  val (prodId, prodTitle) = Product.defaultProduct()
  val pairsList = listOf("k1" to "v1", "k2" to "v2")
  val mappedPairs = pairsList.map { (k, v) -> "$k=$v" }

  val cleanStr = rawQuery.trimStart().trimEnd().removeSurrounding("\"").ifBlank { "empty" }.orEmpty()
  val capStr = cleanStr.capitalize().decapitalize().replaceFirst("-", "+")
  val charCode = 'A'.code + '7'.digitToInt()
  val bitVal = (1 shl 4) xor (32 shr 1) + (16 ushr 2) + 17.mod(5) + 17.floorDiv(5)
  val mathVal = cbrt(27.0) + hypot(3.0, 4.0) + log10(100.0) + log2(8.0) + ln(1.0) + sign(-5.0) + truncate(3.9)

  val timerText = String.format("%02d:%02d", 4, 9)
  val eurPrice = NumberFormat.getCurrencyInstance(Locale.getDefault()).apply {
    currency = Currency.getInstance("EUR")
  }.format(120)
  val i18nHello = stringResource(Res.string.hello_world)

  var localAcc = 0
  if (mountedFlag) {
    localAcc = 10
  } else {
    localAcc = 20
  }
  for (i in 1..3) {
    localAcc += i
  }

  Column(
    modifier = Modifier
      .fillMaxWidth()
      .background(Color.White.copy(alpha = 0.15f))
      .padding(16.dp)
  ) {
    Text(text = "$i18nHello $timerText $eurPrice $joinedTitles $rangeTier $fallbackZero")
    Text(text = "${Product.defaultProduct().formattedBadge} ${Product.defaultProduct().priceWithTax(Product.DEFAULT_TAX_PCT)}")
    Text(text = "$pairKey:$pairNum:${tripleVal.third}:$prodId:$prodTitle:$lastListIdx:$numSum:$numAvg:$localAcc")
    Text(text = "$isDigitChar:$inScoreRange:$minPrice:$maxPrice:${cheapest?.title}:${priciest?.title}:${lastMatch?.title}:$lastIdx")
    Text(text = "$capStr:$charCode:$bitVal:$mathVal:${allTags.size}:${uniqueByDiscount.size}:${remainingAfterMinus.size}:${tagSet.size}:${mappedPairs.size}")
    LazyColumn {
      items(pairsList) { (k, v) ->
        Text(text = "$k -> $v")
      }
    }
    Box(
      modifier = Modifier.clickable {
        var sum = 0
        for (idx in numList.indices) {
          sum += numList[idx]
        }
        repeat(3) { step ->
          sum += step
        }
        selectedId = sum
      }
    ) {
      Text(text = "Run")
    }
  }
}
"#;
        let options = ComposeCompileOptions {
            profile: ComposeCompilerProfile::Strict,
            ..ComposeCompileOptions::default()
        };
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("P0P1FeatureScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile cleanly to TSX");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        assert!(lowered.tsx_source.contains("useEffect(() => { setMountedFlag(true); }, []);"));
        assert!(lowered.tsx_source.contains("(selectedId ?? 99)"));
        assert!(lowered.tsx_source.contains("rgba(255, 255, 255, 0.15)"));
        assert!(lowered.tsx_source.contains("formatNumber(120, 'currency:EUR')"));
        assert!(lowered.tsx_source.contains("t('hello_world')"));

        let bytes =
            compile_compose_str(kt_src, Path::new("P0P1FeatureScreen.kt"), &options, &mut sink)
                .expect("should compile cleanly to UIScreen.pb in strict mode");
        assert!(sink.is_empty(), "unexpected compile diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_kotlin_mcp_app_producer_embed_guest_bridge_and_agent_tools() {
        let kt_src = r#"
package com.example.aether.mcp

import androidx.compose.runtime.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.ui.Modifier
import com.google.aetherux.*

@Screen(title = "Weather MCP App")
@McpApp(
  uri = "ui://weather/forecast",
  prefersBorder = true,
  domain = "weather.example.com",
  visibility = ["model", "app"],
  permissions = ["geolocation", "clipboardWrite"],
  csp = McpAppCsp(
    connectDomains = ["https://api.weather.example.com"],
    resourceDomains = ["https://cdn.weather.example.com"],
  ),
  entrypoints = [
    McpAppEntrypoint(
      type = "aux_pane",
      title = "Weather Forecast",
      icon = "cloud",
      defaultArguments = mapOf("city" to "Tokyo"),
    ),
  ],
)
@Composable
fun WeatherMcpScreen() {
  var city by remember { mutableStateOf("Seattle") }
  var units by remember { mutableStateOf("metric") }
  var count by remember { mutableStateOf(0) }
  val guest = rememberMcpApp()

  rememberTool(
    name = "set_forecast_city",
    description = "Update the active forecast city and temperature units.",
    title = "Set Forecast City",
    readOnly = false,
    consequential = true,
    untrustedContent = false,
    exposedTo = listOf("model", "app"),
    scope = ToolScope.Foreground,
    available = city.isNotEmpty(),
    parameters = mapOf(
      "city" to ToolParam(
        type = "string",
        description = "Target city name",
        required = true,
        bind = "city",
      ),
      "units" to ToolParam(
        type = "string",
        description = "Temperature unit system",
        enumValues = listOf("metric", "imperial"),
        bind = "units",
      ),
    ),
  ) { args ->
    count += 1
    return@rememberTool mapOf("updatedCity" to args["city"], "calls" to count)
  }

  rememberTool(
    name = "submit_booking",
    description = "Submit the travel booking form.",
    form = "booking-form",
    autoSubmit = true,
  )

  Column {
    Text(text = "Guest city: ${guest.input["city"]} / ${mcp.result["summary"]}")
    Form(id = "booking-form", onSubmit = { Aether.mcpApp.sendMessage("Submitted $city") }) {
      OutlinedTextField(
        value = city,
        onValueChange = { city = it },
        label = { Text("Destination city") },
        name = "destination",
        required = true,
      )
      Switch(
        name = "metric_units",
        label = "Use Celsius",
        checked = units == "metric",
        onCheckedChange = { units = if (it) "metric" else "imperial" },
      )
    }
    McpApp(
      id = "radar-embed",
      uri = "ui://weather/radar",
      server = "weather-mcp",
      format = McpAppFormat.Auto,
      displayMode = McpAppDisplayMode.Inline,
      input = mapOf("city" to city, "units" to units),
      onToolCall = { ev ->
        city = ev["name"]
        mapOf("handled" to true, "tool" to ev["name"])
      },
      onMessage = { ev -> Aether.mcpApp.updateModelContext(mapOf("lastMsg" to ev["text"])) },
      onOpenLink = { ev -> Aether.mcpApp.openLink(ev["url"]) },
    )
    Button(
      onClick = {
        Aether.mcpApp.callServerTool("refresh_weather", mapOf("city" to city))
        Aether.mcpApp.requestDisplayMode(McpAppDisplayMode.Fullscreen)
        Aether.mcpApp.downloadFile(mapOf("filename" to "forecast.json"))
        Aether.mcpApp.requestTeardown()
      }
    ) {
      Text(text = "Refresh")
    }
  }
}
"#;
        let mut known_uris = std::collections::BTreeSet::new();
        known_uris.insert("ui://weather/radar".to_string());
        let options = ComposeCompileOptions {
            profile: ComposeCompilerProfile::Strict,
            known_mcp_app_uris: known_uris,
            ..ComposeCompileOptions::default()
        };
        let mut sink = ComposeDiagnosticSink::new();
        let bytes =
            compile_compose_str(kt_src, Path::new("WeatherMcpScreen.kt"), &options, &mut sink)
                .expect("Kotlin MCP App + WebMCP screen should compile cleanly in Strict mode");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_mcp_app_meta(), "expected mcp_app_meta on UIScreen");
        let meta = screen.mcp_app_meta();
        assert_eq!(meta.resource_uri().to_str().unwrap(), "ui://weather/forecast");
        assert!(meta.prefers_border());
        assert_eq!(meta.domain().to_str().unwrap(), "weather.example.com");
        assert_eq!(meta.entrypoints().len(), 1);
        assert_eq!(screen.mcp_app_embeds().len(), 1, "expected 1 mcp_app_embed on UIScreen");
        assert_eq!(screen.agent_tools().len(), 2, "expected 2 agent_tools on UIScreen");
        let tool0 = screen.agent_tools().get(0).unwrap();
        assert_eq!(tool0.name().to_str().unwrap(), "set_forecast_city");
        assert!(tool0.consequential_hint());
        assert!(tool0.has_result_expr());
        let tool1 = screen.agent_tools().get(1).unwrap();
        assert_eq!(tool1.name().to_str().unwrap(), "submit_booking");
        assert_eq!(tool1.source_form_node_id().to_str().unwrap(), "booking-form");
        assert!(tool1.auto_submit());
        assert_eq!(tool1.parameters().len(), 2, "expected 2 harvested form parameters");
    }

    #[test]
    fn compiles_material3_idioms_row_scope_state_list_and_grid_count() {
        let kt_src = r#"
import androidx.compose.runtime.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.material3.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

@Composable
fun RowScope.PresetButton(label: String, onClick: () -> Unit) {
    OutlinedButton(
        onClick = onClick,
        modifier = Modifier.weight(1f),
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
        border = BorderStroke(1.dp, Color(0xFF334155)),
        colors = ButtonDefaults.buttonColors(
            containerColor = Color(0xFF1E293B),
            contentColor = Color.White,
        ),
    ) {
        Text(text = label)
    }
}

@Composable
fun PixelGridScreen() {
    val grid = remember { mutableStateListOf<Boolean>().apply { repeat(25) { add(false) } } }
    var board by remember { mutableStateOf(List(9) { "" }) }

    Column(modifier = Modifier.padding(PaddingValues(16.dp))) {
        Text("Pixel Painter", style = MaterialTheme.typography.headlineLarge)
        Text("Tap cells to toggle")
        Row {
            PresetButton("Clear", onClick = {
                for (i in grid.indices) {
                    grid[i] = false
                }
            })
            FilterChip(
                selected = true,
                onClick = { board = List(9) { "X" } },
                label = { Text("Fill Board") },
            )
        }
        LazyVerticalGrid(
            columns = GridCells.Fixed(5),
            contentPadding = PaddingValues(8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            items(25) { index ->
                Box(
                    modifier = Modifier
                        .size(32.dp)
                        .border(BorderStroke(1.dp, Color.Gray))
                        .clickable(onClickLabel = "Toggle cell") {
                            grid[index] = !grid[index]
                        }
                )
            }
        }
    }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let bytes =
            compile_compose_str(kt_src, Path::new("PixelGridScreen.kt"), &options, &mut sink)
                .expect("should compile Material3 idioms and RowScope helpers cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_eval_idioms_indexed_items_let_comprehension_and_early_return_lambdas() {
        let kt_src = r#"
import androidx.compose.runtime.*
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Locale

enum class Phase(val label: String, val minutes: Int) {
    FOCUS("Focus Session", 25),
    BREAK("Short Break", 5);
}

@Composable
fun EvalIdiomsScreen() {
    OptIn(ExperimentalLayoutApi::class)
    var running by remember { mutableStateOf(false) }
    var elapsed by remember { mutableIntStateOf(125) }
    var phase by remember { mutableStateOf(Phase.FOCUS) }
    val steps = remember { mutableStateListOf(true, false, true, false) }
    val counts = remember { mutableStateMapOf("a" to 1, "b" to 2) }
    val tags = remember { listOf("alpha", "beta") }
    val summary by remember {
        derivedStateOf {
            if (elapsed > 60) "Active" else "Warmup"
        }
    }
    val scope = rememberCoroutineScope()

    LaunchedEffect(running) {
        while (true) {
            if (running) {
                delay(250)
                elapsed += 1
            } else {
                delay(100)
            }
        }
    }

    @Composable
    fun StatusPill(title: String) {
        Text(text = title.uppercase(Locale.ROOT))
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .windowInsetsPadding(WindowInsets.safeDrawing)
            .background(
                brush = Brush.linearGradient(listOf(Color(0xFF0F172A), Color(0xFF1E293B))),
                shape = RoundedCornerShape(12.dp),
            )
            .padding(16.dp)
    ) {
        StatusPill(title = summary)
        Text(text = String.format(Locale.US, "%02d:%02d", elapsed / 60, elapsed % 60))
        Text(text = tags.map { t -> t.let { inner -> inner.uppercase() } }.joinToString(", "))
        Canvas(modifier = Modifier.size(64.dp)) {
            drawCircle(color = Color.Cyan)
        }
        Button(onClick = {
            if (elapsed >= 600) return@Button
            steps[0] = !steps[0]
            scope.launch {
                delay(200)
                elapsed += 1
            }
        }) {
            Text("Advance")
        }
        LazyColumn {
            itemsIndexed(tags) { idx, tag ->
                Text(text = "$idx: $tag")
            }
        }
    }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let bytes =
            compile_compose_str(kt_src, Path::new("EvalIdiomsScreen.kt"), &options, &mut sink)
                .expect("should compile Compose eval idioms cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_qualified_drawscope_receiver_scrollview_and_viewport_aliases() {
        let kt_src = r#"
package com.example.aether.evals

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.unit.dp

fun androidx.compose.ui.graphics.drawscope.DrawScope.drawMacroRing(radiusPx: Float) {
    drawCircle(color = Color.Cyan, radius = radiusPx)
}

@Composable
fun ViewportAndScrollScreen() {
    val config = LocalConfiguration.current
    val isWide = config.screenWidthDp >= 600
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val cols = if (maxWidth >= 600.dp || isWide) 2 else 1
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(16.dp)
        ) {
            Text(text = "Cols: $cols")
            Canvas(modifier = Modifier.size(80.dp)) {
                drawMacroRing(24f)
            }
        }
    }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("ViewportAndScrollScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should lower cleanly");
        assert!(
            lowered.tsx_source.contains("<ScrollView"),
            "expected verticalScroll Column to promote to <ScrollView:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("useWindowDimensions()"),
            "expected LocalConfiguration / BoxWithConstraints to emit useWindowDimensions():\n{}",
            lowered.tsx_source
        );
        let bytes = compile_compose_str(
            kt_src,
            Path::new("ViewportAndScrollScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_tight_cap_height_rows_recursive_helpers_array_deque_and_is_active_timers() {
        let kt_src = r#"
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

@Composable
fun InteractiveParityScreen() {
    var revealed by remember { mutableStateOf(List(9) { false }) }
    var cleared by remember { mutableIntStateOf(0) }
    var running by remember { mutableStateOf(false) }
    var toast by remember { mutableStateOf("") }

    fun floodReveal(startIdx: Int) {
        val visited = BooleanArray(9)
        val queue = ArrayDeque<Int>()
        queue.addLast(startIdx)
        var count = 0
        val next = revealed.toMutableList()
        while (queue.isNotEmpty()) {
            val cur = queue.removeFirst()
            if (cur < 0 || cur >= 9 || visited[cur]) {
                continue
            }
            visited[cur] = true
            if (!next[cur]) {
                next[cur] = true
                count += 1
                if (cur + 1 < 9) {
                    queue.addLast(cur + 1)
                }
            }
        }
        revealed = next
        cleared += count
    }

    fun dfsCount(idx: Int): Int {
        if (idx <= 0) return 0
        return 1 + dfsCount(idx - 1)
    }

    fun dfsStep(step: Int) {
        if (step <= 0) return
        cleared += 1
        dfsStep(step - 1)
    }

    LaunchedEffect(running) {
        while (running && isActive) {
            delay(500L)
            cleared += 1
        }
    }

    LaunchedEffect(toast) {
        delay(1500L)
        toast = ""
    }

    Column(modifier = Modifier.size(380.dp, 340.dp).padding(20.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth().height(15.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("TACTICAL GRID", fontSize = 17.sp, fontWeight = FontWeight.Bold)
            Text("CLEARED: $cleared", fontSize = 13.sp)
        }
        Spacer(modifier = Modifier.height(16.dp))
        Box(
            modifier = Modifier
                .width(160.dp)
                .height(68.dp)
                .background(Color(0xFF1E293B))
                .clickable {
                    val bonus = dfsCount(2)
                    floodReveal(0)
                    dfsStep(1)
                    toast = "Bonus $bonus"
                }
        ) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(top = 18.7.dp, bottom = 14.7.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Row {
                    Text("1A •", fontSize = 18.sp, fontWeight = FontWeight.Bold)
                    Text("WINDOW", fontSize = 12.sp)
                }
                Text("Row 1 Port", fontSize = 12.sp)
            }
        }
    }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("InteractiveParityScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile cleanly");
        assert!(
            lowered.tsx_source.contains("lineHeight: 15"),
            "expected tight 15dp Row around 17sp Text to clamp lineHeight: 15:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("lineHeight: 13.56")
                && lowered.tsx_source.contains("lineHeight: 9.04"),
            "expected tight 68dp card Column to floor-scale text lineHeights:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("function dfsStep(")
                && lowered.tsx_source.contains("function dfsCount(")
                && lowered.tsx_source.contains("function floodReveal(")
                && lowered.tsx_source.contains("queue.shift()"),
            "expected stateful/pure recursive helpers and ArrayDeque lowering:\n{}",
            lowered.tsx_source
        );
        let bytes = compile_compose_str(
            kt_src,
            Path::new("InteractiveParityScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile to UIScreen cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
        assert!(
            !screen.script_module().is_empty(),
            "expected imperative ArrayDeque / recursive helper handler to lower to Boa script_module"
        );
    }

    #[test]
    fn compiles_frame_callbacks_shadowed_helpers_deque_maps_and_bordered_tight_boxes() {
        let kt_src = r#"
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

@Composable
fun EdgeCaseParityScreen() {
    var isActive by remember { mutableStateOf(false) }
    var lastFrame by remember { mutableLongStateOf(0L) }
    var count by remember { mutableIntStateOf(0) }
    var queueState by remember { mutableStateOf(listOf(1, 2)) }

    val staticMap = mutableMapOf("alpha" to 10, "beta" to 20)
    val renderDeque = ArrayDeque<Int>()
    renderDeque.addLast(2)
    renderDeque.addFirst(1)

    // Pure helper whose local `count` shadows state `count` (must NOT emit `setCount`)
    fun sumWithShadow(seeds: List<Int>): Int {
        val uniq = HashSet(seeds)
        val q = ArrayDeque(uniq)
        var count = 0
        while (q.isNotEmpty()) {
            count += q.removeLast()
        }
        return count
    }

    // Stateful helper with nested early `return` inside `if/else` and `.forEach` state mutation
    fun markAndRecurse(depth: Int, steps: List<Int>) {
        if (depth <= 0) {
            return
        } else {
            steps.forEach { delta -> count += delta }
        }
        markAndRecurse(depth - 1, steps)
    }

    LaunchedEffect(isActive) {
        while (isActive) {
            delay(250L)
            count += 1
        }
    }

    LaunchedEffect(isActive) {
        while (isActive) {
            withFrameMillis { frameMs ->
                lastFrame = frameMs
            }
        }
    }

    LaunchedEffect(count) {
        delay(200L)
        lastFrame += 1L
        delay(400L)
        lastFrame += 2L
    }

    Column(modifier = Modifier.size(360.dp, 260.dp).padding(16.dp)) {
        // Bordered 37dp box (2 * 1dp border -> 35dp inner budget for 3 x 12sp = 36sp; floor -> 11.66)
        Box(
            modifier = Modifier
                .width(200.dp)
                .height(37.dp)
                .border(1.dp, Color(0xFF334155))
                .clickable {
                    fun localLoopSum(n: Int): Int {
                        val arr = IntArray(n)
                        val buckets = Array(2) { HashMap<String, Int>() }
                        buckets[0]["k"] = n
                        var acc = 0
                        for (i in 0 until arr.size) {
                            acc += i
                        }
                        return acc + (buckets[0]["k"] ?: 0)
                    }
                    val s = sumWithShadow(listOf(1, 2, 2, 3)) + localLoopSum(3)
                    queueState.addLast(s)
                    queueState.addFirst(0)
                    markAndRecurse(2, listOf(1))
                }
        ) {
            Column {
                Text("Row A ${staticMap["alpha"]}", fontSize = 12.sp)
                Text("Row B ${renderDeque.size}", fontSize = 12.sp)
                Text("Row C $lastFrame", fontSize = 12.sp)
            }
        }
        Spacer(modifier = Modifier.height(8.dp))
        // Multi-line explicit `\n` text inside 20dp box must NOT clamp lineHeight to single-line
        Box(modifier = Modifier.width(200.dp).height(20.dp)) {
            Text("Line 1\nLine 2", fontSize = 18.sp)
        }
    }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("EdgeCaseParityScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile cleanly");
        assert!(
            lowered.tsx_source.contains("const staticMap = {alpha: 10, beta: 20};"),
            "expected unmutated top-level mutableMapOf to stay const binding:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("[isActive]"),
            "expected user state named `isActive` not to be shadowed by coroutine alias:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("new Set("),
            "expected HashSet copy constructor to deduplicate via Set:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("lineHeight: 11.66"),
            "expected bordered 37dp Box (35dp inner) with 3x12sp Text to floor lineHeight to 11.66:\n{}",
            lowered.tsx_source
        );
        assert!(
            !lowered.tsx_source.contains("lineHeight: 20"),
            "expected multi-line explicit newline Text not to clamp lineHeight:\n{}",
            lowered.tsx_source
        );
        let bytes =
            compile_compose_str(kt_src, Path::new("EdgeCaseParityScreen.kt"), &options, &mut sink)
                .expect("should compile to UIScreen cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
        assert!(!screen.script_module().is_empty());
    }

    #[test]
    fn canonicalizes_relative_navigation_against_the_compose_route() {
        let kt_src = r#"
package demo.compose

import com.google.aetherux.*

@Screen(title = "Hub")
@Composable
fun HubScreen() {
  Column {
    Box(modifier = Modifier.onTap(navigate("01_first"))) { Text("One") }
    Box(modifier = Modifier.onTap(navigate("../jsx/02_second"))) { Text("Two") }
  }
}
"#;
        let src_root = std::env::temp_dir().join(format!("ktc_nav_{}", std::process::id()));
        let options = ComposeCompileOptions {
            resolve_dir: Some(src_root.clone()),
            ..ComposeCompileOptions::default()
        };
        let mut sink = ComposeDiagnosticSink::new();
        let bytes = compile_compose_str(
            kt_src,
            &src_root.join("compose").join("00_hub.kt"),
            &options,
            &mut sink,
        )
        .expect("hub should compile");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert_eq!(screen.screen_id().to_str().unwrap(), "/compose/00_hub");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/compose/01_first"), "relative target must stay in /compose/");
        assert!(text.contains("/jsx/02_second"), "explicit ../jsx/ target must resolve");
    }

    #[test]
    fn docs_idioms_screen_policy_text_fit_lottie_fallback_and_set_currency() {
        let kt_src = r#"
package demo.compose

import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import com.google.aetherux.Lottie
import com.google.aetherux.Screen
import java.text.NumberFormat
import java.util.Currency

@Screen(title = "Live Feed", revalidateSeconds = -1, channels = ["feed/1"])
@Composable
fun LiveFeedScreen() {
  Column {
    Text(
      "A very long headline",
      maxLines = 1,
      overflow = TextOverflow.MiddleEllipsis,
      autoSize = TextAutoSize.StepBased(minFontSize = 12.sp, maxFontSize = 16.sp),
    )
    Text(NumberFormat.getCurrencyInstance().apply { setCurrency(Currency.getInstance("EUR")) }.format(9.5))
    Lottie(
      url = "/assets/confetti.lottie",
      fallback = { AsyncImage(model = "/poster.png", contentDescription = "Confetti") },
    )
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered =
            transpile_compose_str_to_tsx(kt_src, Path::new("LiveFeed.kt"), &options, &mut sink)
                .expect("should transpile");
        let tsx = &lowered.tsx_source;
        assert!(tsx.contains("revalidateSeconds: -1"), "{tsx}");
        assert!(tsx.contains("textTruncation: 'middle'"), "{tsx}");
        assert!(tsx.contains("autoSize: '12px 16px'"), "{tsx}");
        assert!(tsx.contains("formatNumber(9.5, 'currency:EUR')"), "{tsx}");
        assert!(tsx.contains("import { Lottie } from '@aether/lottie';"), "{tsx}");
        assert!(tsx.contains("fallback={"), "{tsx}");
        let bytes = compile_compose_str(kt_src, Path::new("LiveFeed.kt"), &options, &mut sink)
            .expect("should compile");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert_eq!(screen.revalidate_seconds(), -1);
    }

    #[test]
    fn compiles_material3_button_variants_and_extended_fab_idioms() {
        let kt_src = r#"
package demo.compose

import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier

@Composable
fun ButtonsScreen() {
  var clicks by remember { mutableIntStateOf(0) }
  Column {
    OutlinedButton(onClick = { clicks += 1 }) { Text("Outline") }
    TextButton(onClick = { clicks += 1 }) { Text("Ghost") }
    FilledTonalButton(onClick = { clicks += 1 }) { Text("Tonal") }
    ElevatedButton(onClick = { clicks += 1 }) { Text("Elevated") }
    IconButton(onClick = { clicks += 1 }) { Icon("add", contentDescription = "Add") }
    ExtendedFloatingActionButton(
      onClick = { clicks += 1 },
      icon = { Icon("add", contentDescription = null) },
      text = { Text("Create") },
    )
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("ButtonsScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(lowered.tsx_source.contains("variant=\"outline\""), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("variant=\"ghost\""), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("variant=\"secondary\""), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<span>Create</span>"), "{}", lowered.tsx_source);

        let bytes = compile_compose_str(kt_src, Path::new("ButtonsScreen.kt"), &options, &mut sink)
            .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        let btns = &screen.root().children();
        assert_eq!(btns.len(), 6);
        assert_eq!(btns.get(0).unwrap().variant(), layout_rust_proto::ComponentVariant::Outline);
        assert_eq!(btns.get(1).unwrap().variant(), layout_rust_proto::ComponentVariant::Ghost);
        assert_eq!(btns.get(2).unwrap().variant(), layout_rust_proto::ComponentVariant::Secondary);
        assert_eq!(btns.get(3).unwrap().variant(), layout_rust_proto::ComponentVariant::Secondary);
        assert_eq!(btns.get(4).unwrap().variant(), layout_rust_proto::ComponentVariant::Ghost);
    }

    #[test]
    fn compiles_alert_dialog_and_modal_navigation_drawer_idioms() {
        let kt_src = r#"
package demo.compose

import androidx.compose.material3.*
import androidx.compose.runtime.*
import kotlinx.coroutines.launch

@Composable
fun OverlayIdiomsScreen() {
  var showDialog by remember { mutableStateOf(false) }
  var confirmed by remember { mutableStateOf(false) }
  val drawerState = rememberDrawerState(DrawerValue.Closed)
  val scope = rememberCoroutineScope()

  ModalNavigationDrawer(
    drawerState = drawerState,
    drawerContent = {
      ModalDrawerSheet {
        Text("Menu")
        NavigationDrawerItem(
          label = { Text("Home") },
          selected = true,
          onClick = { scope.launch { drawerState.close() } },
        )
      }
    },
  ) {
    Column {
      Button(onClick = { scope.launch { drawerState.open() } }) { Text("Open Drawer") }
      Button(onClick = { showDialog = true }) { Text("Open Dialog") }
      if (showDialog) {
        AlertDialog(
          onDismissRequest = { showDialog = false },
          title = { Text("Confirm Action") },
          text = { Text("Are you sure you want to proceed?") },
          confirmButton = {
            Button(onClick = { confirmed = true; showDialog = false }) { Text("Confirm") }
          },
          dismissButton = {
            OutlinedButton(onClick = { showDialog = false }) { Text("Cancel") }
          },
        )
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("OverlayIdiomsScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(lowered.tsx_source.contains("<Drawer "), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("setDrawerState(true)"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("setDrawerState(false)"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<Dialog "), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<DialogActions>"), "{}", lowered.tsx_source);

        let bytes =
            compile_compose_str(kt_src, Path::new("OverlayIdiomsScreen.kt"), &options, &mut sink)
                .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert!(screen.has_root());
        fn has_node_type(
            node: layout_rust_proto::UINodeView<'_>,
            ty: layout_rust_proto::NodeType,
        ) -> bool {
            if node.r#type() == ty {
                return true;
            }
            node.children().iter().any(|c| has_node_type(c, ty))
        }
        assert!(has_node_type(screen.root(), layout_rust_proto::NodeType::Dialog));
        assert!(has_node_type(screen.root(), layout_rust_proto::NodeType::Drawer));
    }

    #[test]
    fn compiles_kotlin_string_methods_and_build_annotated_string() {
        let kt_src = r#"
package demo.compose

import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.TextDecoration

@Composable
fun RichTextAndFilterScreen() {
  var query by remember { mutableStateOf("") }
  var bio by remember { mutableStateOf("") }
  val itemsList = remember { listOf("Alpha Note", "Beta Task", "Gamma Doc") }
  val styledOnly = buildAnnotatedString {
    append("Use ")
    withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append("remember") }
    append(" with ")
    withStyle(SpanStyle(fontWeight = FontWeight.Bold, color = Color.Red)) { append("state") }
  }
  val withLink = buildAnnotatedString {
    append("See ")
    withLink(LinkAnnotation.Url("https://example.com")) { append("docs") }
  }

  Column {
    Text(text = styledOnly)
    Text(text = withLink)
    Text(text = bio.ifEmpty { "No bio yet" })
    Text(text = query.ifBlank { "All items" })
    LazyColumn {
      items(itemsList.filter { it.contains(query, ignoreCase = true) }) { entry ->
        Text(entry)
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("RichTextAndFilterScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(lowered.tsx_source.contains("<code>remember</code>"), "{}", lowered.tsx_source);
        assert!(
            lowered.tsx_source.contains("<strong style={{color: '#ef4444'}}>state</strong>"),
            "{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("<a href=\"https://example.com\">docs</a>"),
            "{}",
            lowered.tsx_source
        );
        assert!(lowered.tsx_source.contains("toLowerCase().includes"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("No bio yet"), "{}", lowered.tsx_source);

        let bytes = compile_compose_str(
            kt_src,
            Path::new("RichTextAndFilterScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        let first_text = screen.root().children().get(0).unwrap();
        assert!(!first_text.styled_runs().is_empty(), "expected styled_runs on annotated Text");
    }

    #[test]
    fn compiles_semantics_combined_clickable_pointer_input_and_progress() {
        let kt_src = r#"
package demo.compose

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp

@Composable
fun InteractionsAndA11yScreen() {
  var count by remember { mutableIntStateOf(0) }
  var dragX by remember { mutableFloatStateOf(0f) }
  var showSheet by remember { mutableStateOf(false) }
  val scale by animateFloatAsState(targetValue = if (count > 0) 1.1f else 1.0f)
  val cardBg by animateColorAsState(targetValue = if (count > 0) Color.Green else Color.Gray)

  Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
    Text(
      "Accessibility Section",
      modifier = Modifier.semantics {
        heading()
        contentDescription = "Accessibility heading"
        liveRegion = LiveRegionMode.Polite
      },
    )
    Box(
      modifier = Modifier
        .size(120.dp)
        .combinedClickable(
          onClickLabel = "Interactive card",
          onClick = { count += 1 },
          onDoubleClick = { count += 10 },
          onLongClick = { count = 0 },
        )
    ) {
      Text("Count: $count")
    }
    Box(
      modifier = Modifier
        .size(120.dp)
        .pointerInput(Unit) {
          detectTapGestures(
            onDoubleTap = { count += 5 },
            onLongPress = { count = 0 },
          )
        }
        .pointerInput(Unit) {
          detectHorizontalDragGestures { _, dragAmount ->
            dragX += dragAmount
          }
        }
    ) {
      Text("Drag: $dragX")
    }
    LinearProgressIndicator(progress = { 0.75f })
    LinearProgressIndicator()
    CircularProgressIndicator(progress = { 0.5f })
    Button(onClick = { showSheet = true }, modifier = Modifier.scale(scale).background(cardBg)) {
      Text("Show Sheet")
    }
    if (showSheet) {
      ModalBottomSheet(onDismissRequest = { showSheet = false }) {
        Text("Sheet Content")
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("InteractionsAndA11yScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(lowered.tsx_source.contains("<h2 "), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("aria-live=\"polite\""), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("onDoubleTap="), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("onLongPress="), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("onDrag="), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<BottomSheet"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("open={showSheet}"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("'scale(' +"), "{}", lowered.tsx_source);
        assert!(!lowered.tsx_source.contains("animateFloatAsState"), "{}", lowered.tsx_source);
        assert!(!lowered.tsx_source.contains("animateColorAsState"), "{}", lowered.tsx_source);

        let bytes = compile_compose_str(
            kt_src,
            Path::new("InteractionsAndA11yScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        let children = &screen.root().children();
        assert_eq!(children.len(), 8);
        assert!(children.get(3).unwrap().has_progress_value());
        assert!(!children.get(4).unwrap().has_progress_value());
        assert!(children.get(5).unwrap().has_progress_value());
    }

    #[test]
    fn lowers_canvas_draw_scope_trailing_lambda_and_path() {
        let kt_src = r#"
@Screen(title = "Canvas DrawScope")
@Composable
fun CanvasDrawScopeScreen() {
  Canvas(modifier = Modifier.size(300.dp, 120.dp)) {
    drawRect(color = Color(0xFF0F172A), topLeft = Offset(0f, 0f), size = size)
    drawLine(
      color = Color(0xFF334155),
      start = Offset(0f, center.y),
      end = Offset(size.width, center.y),
      strokeWidth = 1.dp.toPx(),
    )
    val path = Path()
    for (x in 0..300 step 10) {
      val y = center.y + kotlin.math.sin(x * 0.05) * 20
      if (x == 0) path.moveTo(x, y) else path.lineTo(x, y)
    }
    drawPath(path = path, color = Color(0xFF10B981), style = Stroke(width = 2.dp.toPx()))
    drawCircle(color = Color(0xFF38BDF8), radius = 6.dp.toPx(), center = center)
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("CanvasDrawScopeScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(lowered.tsx_source.contains("<canvas"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("ctx.clearRect(0, 0, w, h)"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("ctx.fillRect(0, 0, w, h)"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("ctx.moveTo(0, (h / 2))"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("Math.sin((x * 0.05))"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("ctx.beginPath()"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("ctx.stroke()"), "{}", lowered.tsx_source);
        assert!(
            lowered.tsx_source.contains("ctx.arc((w / 2), (h / 2), 6, 0, Math.PI * 2)"),
            "{}",
            lowered.tsx_source
        );

        let bytes =
            compile_compose_str(kt_src, Path::new("CanvasDrawScopeScreen.kt"), &options, &mut sink)
                .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert_eq!(screen.root().children().len(), 1);
    }

    #[test]
    fn lowers_nav_host_composable_and_nav_controller() {
        let kt_src = r#"
@Screen(title = "NavHost Test")
@Composable
fun NavHostScreen() {
  val navController = rememberNavController()
  NavHost(navController = navController, startDestination = "/home", modifier = Modifier.fillMaxSize()) {
    composable("/home") {
      Column {
        Text("Home")
        Button(onClick = { navController.navigate("/details") }) {
          Text("Details")
        }
      }
    }
    composable("/details") {
      Column {
        Text("Details")
        Button(onClick = { navController.popBackStack() }) {
          Text("Back")
        }
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("NavHostScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(
            lowered.tsx_source.contains("const navController = useRouter();"),
            "{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("<Router initialPath=\"/home\""),
            "{}",
            lowered.tsx_source
        );
        assert!(lowered.tsx_source.contains("<Route path=\"/home\">"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<Route path=\"/details\">"), "{}", lowered.tsx_source);
        assert!(
            lowered.tsx_source.contains("navController.push('/details')"),
            "{}",
            lowered.tsx_source
        );
        assert!(lowered.tsx_source.contains("navController.back()"), "{}", lowered.tsx_source);

        let bytes = compile_compose_str(kt_src, Path::new("NavHostScreen.kt"), &options, &mut sink)
            .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert!(!screen.root().children().is_empty());
    }

    #[test]
    fn lowers_composition_local_device_apis_and_focus_requester() {
        let kt_src = r#"
@Screen(title = "Device CompositionLocals")
@Composable
fun DeviceLocalsScreen() {
  val clipboard = LocalClipboardManager.current
  val haptic = LocalHapticFeedback.current
  val focusManager = LocalFocusManager.current
  val uriHandler = LocalUriHandler.current
  val emailFocus = remember { FocusRequester() }
  val autoFocus = remember { FocusRequester() }
  var email by remember { mutableStateOf("") }

  Column {
    OutlinedTextField(
      value = email,
      onValueChange = { email = it },
      modifier = Modifier.id("email_input").focusRequester(emailFocus),
    )
    OutlinedTextField(
      value = email,
      onValueChange = { email = it },
      modifier = Modifier.focusRequester(autoFocus),
    )
    Button(onClick = {
      clipboard.setText(AnnotatedString(email))
      haptic.performHapticFeedback(HapticFeedbackType.LongPress)
      focusManager.clearFocus()
      uriHandler.openUri("https://example.com")
      emailFocus.requestFocus()
      autoFocus.requestFocus()
      LocalFocusManager.current.clearFocus()
    }) {
      Text("Trigger")
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("DeviceLocalsScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(
            lowered.tsx_source.contains("navigator.clipboard.writeText(email)"),
            "{}",
            lowered.tsx_source
        );
        assert!(lowered.tsx_source.contains("Aether.haptics('heavy')"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("Aether.blur()"), "{}", lowered.tsx_source);
        assert!(
            lowered.tsx_source.contains("location.assign('https://example.com')"),
            "{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("Aether.focus('email_input')"),
            "{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("Aether.focus('focus_autoFocus')"),
            "{}",
            lowered.tsx_source
        );
        assert!(lowered.tsx_source.contains("id=\"focus_autoFocus\""), "{}", lowered.tsx_source);

        let bytes =
            compile_compose_str(kt_src, Path::new("DeviceLocalsScreen.kt"), &options, &mut sink)
                .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        let col = screen.root().children().get(0).unwrap();
        assert_eq!(col.children().len(), 3);
    }

    /// `remember { derivedStateOf { helper() } }` and `remember(keys) { if ... else ... }` are
    /// derived values of the render, not opaque calls.
    #[test]
    fn remember_blocks_and_derived_state_lower_to_derived_values() {
        let kt_src = r#"
import androidx.compose.runtime.*
import androidx.compose.material3.*
import androidx.compose.foundation.layout.*
import kotlin.math.pow

private data class Res(val a: Double, val months: Int)

private fun calc(p: Double): Res {
    var balance = p
    var months = 0
    while (balance > 0.01 && months < 10) {
        months++
        balance -= minOf(balance, p / 4.0)
    }
    return Res(a = p.pow(2.0), months = maxOf(0, months))
}

@Composable
fun Derived() {
    var base by remember { mutableIntStateOf(5) }
    var adjusted by remember { mutableStateOf(false) }
    val res by remember { derivedStateOf { calc(p = base.toDouble()) } }
    val apy = remember(base, adjusted) {
        if (adjusted) (base - 2.5f).coerceAtLeast(0.1f) else base.toFloat()
    }
    val peak by remember(base) {
        derivedStateOf {
            var maxVal = 0.0f
            for (i in 0..120) {
                val v = i * base * 0.01f
                if (v > maxVal) maxVal = v
            }
            maxVal
        }
    }
    Column {
        Text("A=${res.a} M=${res.months}")
        Text("APY $apy")
        Text("Peak $peak")
    }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("Derived.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert!(tsx.contains("const res = calc("), "{tsx}");
        // `minOf` / `maxOf` over numbers and `Double.pow` in helper bodies.
        assert!(tsx.contains("Math.min(balance, (p / 4))"), "{tsx}");
        assert!(tsx.contains("Math.pow(p, 2)"), "{tsx}");
        assert!(tsx.contains("Math.max(0, months)"), "{tsx}");
        assert!(!tsx.contains("derivedStateOf"), "{tsx}");
        assert!(tsx.contains("const apy = (adjusted ?"), "{tsx}");
        // A block with a loop runs as written instead of unrolling into one expression.
        assert!(tsx.contains("const peak = (() => { let maxVal = 0; for ("), "{tsx}");
        assert!(!tsx.contains("remember("), "{tsx}");
        let mut sink = ComposeDiagnosticSink::new();
        compile_compose_str(
            kt_src,
            Path::new("Derived.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
    }

    /// `Modifier.weight(w)` sizes the child to its share regardless of content (basis 0, no
    /// content minimum); `weight(w, fill = false)` keeps the content basis.
    #[test]
    fn weight_lowers_to_a_share_of_the_free_space() {
        let kt_src = r#"
import androidx.compose.runtime.*
import androidx.compose.material3.*
import androidx.compose.foundation.layout.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
fun Weights() {
    Column(modifier = Modifier.height(120.dp)) {
        Text("Header")
        Box(modifier = Modifier.fillMaxWidth().weight(1f)) { Text("Chart") }
        Text("Footer", modifier = Modifier.weight(1f, fill = false))
    }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("Weights.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert_eq!(tsx.matches("flexBasis: 0").count(), 1, "{tsx}");
        assert!(tsx.contains("minHeight: 0"), "{tsx}");
        assert_eq!(tsx.matches("flexGrow: 1").count(), 2, "{tsx}");
    }

    #[test]
    fn fixed_size_modifiers_and_dividers_emit_flex_shrink_zero() {
        let kt_src = r#"
import androidx.compose.runtime.*
import androidx.compose.material3.*
import androidx.compose.foundation.layout.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

@Composable
fun FixedChildren() {
    Column(modifier = Modifier.width(200.dp).height(60.dp)) {
        Box(modifier = Modifier.size(24.dp))
        HorizontalDivider(color = Color(0xFF334155), thickness = 0.8.dp)
        VerticalDivider(color = Color(0xFF334155), thickness = 1.dp)
    }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("FixedChildren.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert!(tsx.contains("height: 0.8, flexShrink: 0, margin: 0"), "{tsx}");
        assert!(tsx.contains("width: 1, flexShrink: 0, margin: 0"), "{tsx}");
        assert!(tsx.contains("width: 24, height: 24, flexShrink: 0"), "{tsx}");
    }

    #[test]
    fn typecheckable_compose_idioms_lower_with_full_parity() {
        let tsx = compile_ok(
            r#"
package demo.compose
import android.icu.text.ListFormatter
import android.icu.text.RelativeDateTimeFormatter
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import com.google.aetherux.*
import kotlin.math.roundToInt

@Screen(title = "Idioms", offline = "eager")
@Composable
fun IdiomScreen() {
    var count by remember { mutableIntStateOf(3) }
    var query by remember { mutableStateOf("") }
    var chosenId by rememberSessionState<String>("chosenId")
    val platform = LocalAetherSys.current.platform
    val locale = LocalAetherSys.current.locale

    Column {
        Box(contentAlignment = Alignment.CenterStart, modifier = Modifier.padding(start = 16.dp, end = 8.dp)) {
            Text(count.toString())
            Text("$platform:$locale")
            Text(RelativeDateTimeFormatter.getInstance().format(
                RelativeDateTimeFormatter.Direction.LAST,
                RelativeDateTimeFormatter.AbsoluteUnit.DAY,
            ))
            Text(ListFormatter.getInstance().format(listOf("A", "B")))
        }
        Box(modifier = Modifier.absolutePadding(left = 4.dp, right = 6.dp))
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            keyboardOptions = KeyboardOptions.Default.copy(
                keyboardType = KeyboardType.Email,
                imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(onDone = { chosenId = query }),
        )
        Slider(
            value = count.toFloat(),
            onValueChange = { count = it.roundToInt() },
            valueRange = 0f..100f,
            steps = 19,
        )
        Form {
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                modifier = Modifier.formField(required = true, minLength = 2),
            )
            Button(onClick = {}, modifier = Modifier.formSubmit()) { Text("Go") }
        }
        Canvas(modifier = Modifier.size(100.dp, 40.dp), animate = true) {
            ctx.fillText(String.format("%.2f", t), 4f, 12f)
        }
    }
}
"#,
        );
        assert!(tsx.contains("offline: 'eager'"), "{tsx}");
        assert!(tsx.contains("const {t, i18n} = useTranslation();"), "{tsx}");
        assert!(tsx.contains("const [chosenId, setChosenId] = useSession();"), "{tsx}");
        assert!(tsx.contains("Platform.OS") && tsx.contains("i18n.language"), "{tsx}");
        assert!(
            tsx.contains("paddingInlineStart: 16, paddingInlineEnd: 8, alignItems: 'center'"),
            "{tsx}"
        );
        assert!(!tsx.contains("justifyContent: 'flex-start'"), "{tsx}");
        assert!(tsx.contains("paddingLeft: 4, paddingRight: 6"), "{tsx}");
        assert!(tsx.contains("<span>{count}</span>"), "{tsx}");
        assert!(tsx.contains("type=\"email\"") && tsx.contains("if (e.key === 'Enter')"), "{tsx}");
        assert!(
            tsx.contains("<Slider value={count} onInput={(e: any) => setCount(e.target.value)} min={0} max={100} step={5} />"),
            "{tsx}"
        );
        assert!(tsx.contains("required={true} minLength={2}"), "{tsx}");
        assert!(tsx.contains("<Button type=\"submit\" variant=\"primary\">Go</Button>"), "{tsx}");
        assert!(tsx.contains("frame.format.toFixed(t, 2)"), "{tsx}");
    }

    #[test]
    fn phase3a_android_view_and_accompanist_webview_lower_to_sandboxed_iframe() {
        use layout_rust_proto::{NodeType, SemanticTag};

        let kt_src = r#"
package demo.compose
import android.webkit.WebView
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import com.google.accompanist.web.*

@Composable
fun WebEmbedsScreen() {
  Column {
    AndroidView(
      factory = { context ->
        WebView(context).apply {
          loadDataWithBaseURL(null, "<p>Locked down</p>", "text/html", "UTF-8", null)
        }
      },
      modifier = Modifier.fillMaxWidth().height(100.dp),
    )
    AndroidView(
      factory = { ctx ->
        val wv = WebView(ctx)
        wv.settings.javaScriptEnabled = true
        wv.contentDescription = "Interactive widget"
        wv.loadUrl("https://example.com/embed")
        wv
      },
      modifier = Modifier.fillMaxWidth().height(120.dp),
    )
    AndroidView(
      factory = { ctx ->
        WebView(ctx).apply {
          settings.javaScriptEnabled = true
          loadUrl("https://example.com/initial")
        }
      },
      update = { view ->
        view.settings.javaScriptEnabled = false
        view.loadData("<b>Updated</b>", "text/html", "UTF-8")
      },
      modifier = Modifier.size(200.dp, 80.dp),
    )
    val urlState = rememberWebViewState("https://example.com/accompanist")
    WebView(state = urlState, modifier = Modifier.size(200.dp, 80.dp))
    WebView(
      state = rememberWebViewStateWithHTMLData(data = "<i>Accompanist HTML</i>"),
      onCreated = { it.settings.javaScriptEnabled = true },
      modifier = Modifier.size(200.dp, 80.dp),
    )
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let bytes =
            compile_compose_str(kt_src, Path::new("WebEmbedsScreen.kt"), &options, &mut sink)
                .unwrap_or_else(|e| panic!("{e}: {:?}", sink.diagnostics()));
        assert!(sink.is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).unwrap();
        let col = screen.root();
        assert_eq!(col.children().len(), 5);

        let n0 = col.children().get(0).unwrap();
        assert_eq!(n0.r#type(), NodeType::Html);
        assert_eq!(n0.semantic_tag(), SemanticTag::Iframe);
        assert_eq!(n0.html_source().to_str().unwrap(), "<p>Locked down</p>");
        assert_eq!(n0.sandbox().to_str().unwrap(), "");

        let n1 = col.children().get(1).unwrap();
        assert_eq!(n1.r#type(), NodeType::Html);
        assert_eq!(n1.url().to_str().unwrap(), "https://example.com/embed");
        assert_eq!(n1.sandbox().to_str().unwrap(), "allow-scripts");
        assert_eq!(n1.a11y_label().to_str().unwrap(), "Interactive widget");

        let n2 = col.children().get(2).unwrap();
        assert_eq!(n2.html_source().to_str().unwrap(), "<b>Updated</b>");
        assert_eq!(n2.sandbox().to_str().unwrap(), "");

        let n3 = col.children().get(3).unwrap();
        assert_eq!(n3.url().to_str().unwrap(), "https://example.com/accompanist");
        assert_eq!(n3.sandbox().to_str().unwrap(), "");

        let n4 = col.children().get(4).unwrap();
        assert_eq!(n4.html_source().to_str().unwrap(), "<i>Accompanist HTML</i>");
        assert_eq!(n4.sandbox().to_str().unwrap(), "allow-scripts");
    }

    #[test]
    fn phase3a_media3_player_surface_and_player_view_lower_to_video_and_commands() {
        use layout_rust_proto::NodeType;

        let kt_src = r#"
package demo.compose
import android.net.Uri
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.*
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.PlayerView
import androidx.media3.ui.compose.PlayerSurface

@Composable
fun Media3Screen() {
  val context = LocalContext.current
  var isPlaying by remember { mutableStateOf(false) }
  var ended by remember { mutableStateOf(false) }

  val surfacePlayer = remember {
    ExoPlayer.Builder(context).build().apply {
      setMediaItem(
        MediaItem.Builder()
          .setUri("https://example.com/hero.mp4")
          .setMediaMetadata(
            MediaMetadata.Builder()
              .setTitle("Hero Clip")
              .setArtist("Aether Team")
              .setArtworkUri(Uri.parse("https://example.com/poster.png"))
              .build()
          )
          .build()
      )
      playWhenReady = true
      repeatMode = Player.REPEAT_MODE_ONE
      volume = 0f
      setPlaybackSpeed(1.25f)
      addListener(
        object : Player.Listener {
          override fun onIsPlayingChanged(playing: Boolean) {
            if (playing) {
              isPlaying = true
            } else {
              isPlaying = false
            }
          }
          override fun onPlaybackStateChanged(playbackState: Int) {
            if (playbackState == Player.STATE_ENDED) {
              ended = true
            }
          }
        }
      )
      prepare()
    }
  }
  DisposableEffect(surfacePlayer) {
    onDispose { surfacePlayer.release() }
  }

  val viewPlayer = remember { ExoPlayer.Builder(context).build() }
  LaunchedEffect(viewPlayer) {
    viewPlayer.setMediaItem(MediaItem.fromUri("https://example.com/tutorial.mp4"))
    viewPlayer.prepare()
  }

  Column {
    PlayerSurface(player = surfacePlayer, modifier = Modifier.size(320.dp, 180.dp))
    AndroidView(
      factory = { ctx -> PlayerView(ctx).apply { player = viewPlayer } },
      modifier = Modifier.size(320.dp, 180.dp),
    )
    Row {
      Button(onClick = { surfacePlayer.play() }) { Text("Play") }
      Button(onClick = { surfacePlayer.pause() }) { Text("Pause") }
      Button(onClick = { surfacePlayer.seekTo(15_000L) }) { Text("Jump 15s") }
      Button(onClick = { surfacePlayer.seekBack(); surfacePlayer.seekForward() }) { Text("Skip") }
      Button(onClick = { surfacePlayer.setPlaybackSpeed(1.5f); surfacePlayer.volume = 0.5f }) {
        Text("Speed")
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered =
            transpile_compose_str_to_tsx(kt_src, Path::new("Media3Screen.kt"), &options, &mut sink)
                .unwrap_or_else(|e| panic!("{e}: {:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert!(
            tsx.contains("const surfacePlayer = useVideo('ae_player_surfacePlayer');"),
            "{tsx}"
        );
        assert!(tsx.contains("controls={false}"), "{tsx}");
        assert!(tsx.contains("controls={true}"), "{tsx}");
        assert!(tsx.contains("autoPlay={true}"), "{tsx}");
        assert!(tsx.contains("loop={true}"), "{tsx}");
        assert!(tsx.contains("muted={true}"), "{tsx}");
        assert!(tsx.contains("playbackRate={1.25}"), "{tsx}");
        assert!(tsx.contains("surfacePlayer.play()"), "{tsx}");
        assert!(tsx.contains("surfacePlayer.pause()"), "{tsx}");
        assert!(tsx.contains("surfacePlayer.seek(15)"), "{tsx}");
        assert!(tsx.contains("surfacePlayer.seekBy(-5)"), "{tsx}");
        assert!(tsx.contains("surfacePlayer.seekBy(15)"), "{tsx}");
        assert!(tsx.contains("surfacePlayer.setPlaybackRate(1.5)"), "{tsx}");
        assert!(tsx.contains("surfacePlayer.setVolume(0.5)"), "{tsx}");

        let bytes = compile_compose_str(kt_src, Path::new("Media3Screen.kt"), &options, &mut sink)
            .unwrap_or_else(|e| panic!("{e}: {:?}", sink.diagnostics()));
        assert!(sink.is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).unwrap();
        let col = screen.root();
        let v0 = col.children().get(0).unwrap();
        let v1 = col.children().get(1).unwrap();
        assert_eq!(v0.r#type(), NodeType::Video);
        assert!(!v0.media_controls_visible());
        assert_eq!(v0.url().to_str().unwrap(), "https://example.com/hero.mp4");
        assert_eq!(v1.r#type(), NodeType::Video);
        assert!(v1.media_controls_visible());
        assert_eq!(v1.url().to_str().unwrap(), "https://example.com/tutorial.mp4");
    }

    #[test]
    fn phase3a_rtl_modal_navigation_drawer_supports_right_and_dual_drawers() {
        let kt_src = r#"
package demo.compose
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import kotlinx.coroutines.launch

@Composable
fun DualDrawersScreen() {
  val navState = rememberDrawerState(DrawerValue.Closed)
  var filterOpen by remember { mutableStateOf(false) }
  val scope = rememberCoroutineScope()
  val baseDir = LocalLayoutDirection.current
  val oppositeDir = if (baseDir == LayoutDirection.Ltr) LayoutDirection.Rtl else LayoutDirection.Ltr

  ModalNavigationDrawer(
    drawerState = navState,
    drawerContent = {
      ModalDrawerSheet { Text("Left Nav") }
    },
  ) {
    CompositionLocalProvider(LocalLayoutDirection provides oppositeDir) {
      ModalNavigationDrawer(
        drawerState = DrawerState(if (filterOpen) DrawerValue.Open else DrawerValue.Closed),
        drawerContent = {
          CompositionLocalProvider(LocalLayoutDirection provides baseDir) {
            ModalDrawerSheet { Text("Right Filters") }
          }
        },
      ) {
        CompositionLocalProvider(LocalLayoutDirection provides baseDir) {
          Row {
            Button(onClick = { scope.launch { navState.open() } }) { Text("Menu") }
            Button(onClick = { filterOpen = true }) { Text("Filters") }
          }
        }
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("DualDrawersScreen.kt"),
            &options,
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}: {:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert!(tsx.contains("<Drawer direction=\"left\" open={navState}>"), "{tsx}");
        assert!(tsx.contains("<Drawer direction=\"right\" open={filterOpen}>"), "{tsx}");
        assert!(!tsx.contains("dir=\"rtl\""), "{tsx}");
        assert!(!tsx.contains("dir=\"ltr\""), "{tsx}");

        let bytes =
            compile_compose_str(kt_src, Path::new("DualDrawersScreen.kt"), &options, &mut sink)
                .unwrap_or_else(|e| panic!("{e}: {:?}", sink.diagnostics()));
        assert!(sink.is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).unwrap();
        assert!(screen.has_root());
    }

    #[test]
    fn phase3a_standalone_and_clickable_link_annotations_unwrap_cleanly() {
        use layout_rust_proto::SemanticTag;

        let kt_src = r#"
package demo.compose
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.*
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.*

@Composable
fun AnnotatedLinksScreen() {
  var clicks by remember { mutableIntStateOf(0) }
  Column {
    Text(
      text = buildAnnotatedString {
        withLink(
          LinkAnnotation.Url(
            "https://example.com/docs",
            TextLinkStyles(SpanStyle(textDecoration = TextDecoration.Underline)),
          )
        ) {
          append("Standalone Docs")
        }
      },
      color = Color(0xFF2563EB),
      fontSize = 14.sp,
      modifier = Modifier.padding(4.dp),
    )
    Text(
      buildAnnotatedString {
        withLink(LinkAnnotation.Clickable("action") { clicks += 1 }) {
          append("Action Link")
        }
      }
    )
    Text(
      text = buildAnnotatedString {
        withLink(LinkAnnotation.Url("/section")) { append("Section Heading Link") }
      },
      style = MaterialTheme.typography.headlineSmall,
    )
    Text(
      buildAnnotatedString {
        append("Read ")
        withLink(LinkAnnotation.Url("/guide")) { append("the guide") }
        append(" or ")
        withLink(LinkAnnotation.Clickable("inline") { clicks += 1 }) { append("tap here") }
      }
    )
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("AnnotatedLinksScreen.kt"),
            &options,
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}: {:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert!(
            tsx.contains("<a href=\"https://example.com/docs\" style={{padding: 4, color: '#2563eb', fontSize: 14, textDecoration: 'underline'}}>Standalone Docs</a>"),
            "{tsx}"
        );
        assert!(
            tsx.contains("<a onClick={() => setClicks(clicks + (1))}>Action Link</a>"),
            "{tsx}"
        );
        assert!(tsx.contains("<h3"), "{tsx}");

        let bytes =
            compile_compose_str(kt_src, Path::new("AnnotatedLinksScreen.kt"), &options, &mut sink)
                .unwrap_or_else(|e| panic!("{e}: {:?}", sink.diagnostics()));
        assert!(sink.is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).unwrap();
        let col = screen.root();
        assert_eq!(col.children().get(0).unwrap().semantic_tag(), SemanticTag::A);
        assert_eq!(col.children().get(0).unwrap().a11y_role().to_str().unwrap(), "link");
        assert_eq!(col.children().get(1).unwrap().semantic_tag(), SemanticTag::A);
        assert_eq!(col.children().get(2).unwrap().a11y_heading_level(), 3);
    }

    #[test]
    fn phase3a_stock_canvas_lowers_declarative_shapes_to_svg_and_procedural_to_canvas() {
        use layout_rust_proto::NodeType;

        let kt_src = r#"
package demo.compose
import androidx.compose.animation.core.*
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.*
import androidx.compose.ui.unit.*
import kotlin.math.sin

@Composable
fun DualCanvasScreen() {
  val textMeasurer = rememberTextMeasurer()
  val infinite = rememberInfiniteTransition(label = "pulse")
  val pulseR by infinite.animateFloat(
    initialValue = 8f,
    targetValue = 20f,
    animationSpec = infiniteRepeatable(
      animation = tween(durationMillis = 800),
      repeatMode = RepeatMode.Reverse,
    ),
    label = "r",
  )
  val spinDeg by infinite.animateFloat(
    initialValue = 0f,
    targetValue = 360f,
    animationSpec = infiniteRepeatable(animation = tween(durationMillis = 2000, easing = LinearEasing)),
    label = "spin",
  )

  Column {
    Canvas(modifier = Modifier.size(240.dp, 120.dp), contentDescription = "Declarative chart") {
      drawRect(
        brush = Brush.verticalGradient(listOf(Color(0xFF0F172A), Color(0xFF1E293B))),
        size = size,
      )
      drawRoundRect(
        color = Color(0xFF334155),
        topLeft = Offset(8f, 8f),
        size = Size(size.width - 16f, size.height - 16f),
        cornerRadius = CornerRadius(6f),
        style = Stroke(width = 1f),
      )
      drawLine(
        color = Color(0xFF64748B),
        start = Offset(16f, center.y),
        end = Offset(size.width - 16f, center.y),
        strokeWidth = 2f,
        cap = StrokeCap.Round,
      )
      drawOval(color = Color(0xFF0EA5E9), topLeft = Offset(20f, 20f), size = Size(40f, 24f), alpha = 0.5f)
      drawArc(
        color = Color(0xFF10B981),
        startAngle = -90f,
        sweepAngle = 210f,
        useCenter = false,
        topLeft = Offset(center.x - 30f, center.y - 30f),
        size = Size(60f, 60f),
        style = Stroke(width = 3f, cap = StrokeCap.Round),
      )
      val wave = Path().apply {
        moveTo(16f, 90f)
        quadraticTo(80f, 60f, 160f, 90f)
      }
      drawPath(
        path = wave,
        color = Color(0xFFF59E0B),
        style = Stroke(width = 2f, pathEffect = PathEffect.dashPathEffect(floatArrayOf(4f, 2f))),
      )
      drawPoints(
        points = listOf(Offset(20f, 100f), Offset(60f, 95f), Offset(100f, 105f)),
        pointMode = PointMode.Polygon,
        color = Color(0xFFA855F7),
        strokeWidth = 2f,
      )
      drawCircle(color = Color(0xFF3B82F6), radius = pulseR, center = center)
      rotate(degrees = spinDeg, pivot = center) {
        drawLine(color = Color.White, start = center, end = Offset(center.x, center.y - 24f), strokeWidth = 2f)
      }
      drawText(
        textMeasurer = textMeasurer,
        text = "A > B",
        topLeft = Offset(16f, 14f),
        style = TextStyle(color = Color.White, fontSize = 11.sp),
      )
    }

    Canvas(
      modifier = Modifier.size(100.dp, 60.dp),
      onDraw = { drawCircle(color = Color(0xFF22C55E), radius = 12f, center = center) },
    )

    Canvas(modifier = Modifier.size(200.dp, 80.dp)) {
      val y = center.y + sin(spinDeg * 0.01745f) * 20f
      drawCircle(color = Color(0xFFEF4444), radius = 6f, center = Offset(center.x, y))
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("DualCanvasScreen.kt"),
            &options,
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}: {:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert!(tsx.contains("<svg ") && tsx.contains("<defs>"), "{tsx}");
        assert!(tsx.contains("<animate attributeName=\"r\" values=\"8;20;8\""), "{tsx}");
        assert!(
            tsx.contains("<animateTransform attributeName=\"transform\" type=\"rotate\""),
            "{tsx}"
        );
        assert!(tsx.contains("animate={true}"), "{tsx}");

        let bytes =
            compile_compose_str(kt_src, Path::new("DualCanvasScreen.kt"), &options, &mut sink)
                .unwrap_or_else(|e| panic!("{e}: {:?}", sink.diagnostics()));
        assert!(sink.is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).unwrap();
        let col = screen.root();
        assert_eq!(col.children().len(), 3);
        assert_eq!(col.children().get(0).unwrap().r#type(), NodeType::Svg);
        assert_eq!(
            col.children().get(0).unwrap().a11y_label().to_str().unwrap(),
            "Declarative chart"
        );
        assert_eq!(col.children().get(1).unwrap().r#type(), NodeType::Svg);
        assert_eq!(col.children().get(2).unwrap().r#type(), NodeType::Canvas);
    }

    /// Google Code Scanner (`GmsBarcodeScanning`) lowers to one typed `SCAN_QR` camera command:
    /// the success listener is `on_success` (reading `barcode.rawValue`), and the cancel and
    /// failure listeners split `on_error` on the `"Cancelled"` message.
    #[test]
    fn google_code_scanner_lowers_to_scan_qr_continuations() {
        let kt_src = r#"
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning

@Composable
fun ScanScreen() {
  val context = LocalContext.current
  val scanner = remember {
    GmsBarcodeScanning.getClient(
      context,
      GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build(),
    )
  }
  var scanned by remember { mutableStateOf("") }
  var showCameraFallback by remember { mutableStateOf(false) }
  var cancelled by remember { mutableStateOf(false) }

  Column {
    Button(onClick = {
      scanner.startScan()
        .addOnSuccessListener { barcode -> scanned = barcode.rawValue ?: "" }
        .addOnCanceledListener { cancelled = true }
        .addOnFailureListener { e -> showCameraFallback = true }
    }) {
      Text("Scan QR code")
    }
    Text(scanned)
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered =
            transpile_compose_str_to_tsx(kt_src, Path::new("ScanScreen.kt"), &options, &mut sink)
                .expect("should transpile");
        let tsx = &lowered.tsx_source;
        assert!(tsx.contains("Aether.camera.scanQrCode().then((barcode: string) =>"), "{tsx}");
        assert!(!tsx.contains("rawValue"), "{tsx}");
        assert!(!tsx.contains("GmsBarcodeScanning"), "{tsx}");
        assert!(tsx.contains("if (e?.message === 'Cancelled')"), "{tsx}");

        let bytes = compile_compose_str(kt_src, Path::new("ScanScreen.kt"), &options, &mut sink)
            .expect("should compile");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        fn camera_commands(
            node: layout_rust_proto::UINodeView<'_>,
            out: &mut Vec<layout_rust_proto::Command>,
        ) {
            for action in node.actions().iter() {
                for cmd in action.commands().iter() {
                    if cmd.r#type() == layout_rust_proto::CommandType::Camera {
                        out.push(cmd.to_owned());
                    }
                }
            }
            for child in node.children().iter() {
                camera_commands(child, out);
            }
        }
        let mut cmds = Vec::new();
        camera_commands(screen.root(), &mut cmds);
        assert_eq!(cmds.len(), 1, "one typed SCAN_QR command: {cmds:?}");
        let cp = cmds[0].camera_params();
        assert_eq!(cp.action(), layout_rust_proto::camera_params::Action::ScanQr);
        assert!(!cp.on_success().is_empty(), "{cmds:?}");
        assert!(!cp.on_error().is_empty(), "{cmds:?}");
    }

    #[test]
    fn modal_bottom_sheet_lowers_detents_and_drag_handle() {
        let kt_src = r#"
import androidx.compose.runtime.*
import androidx.compose.material3.*
import androidx.compose.foundation.layout.*

@Composable
fun SheetScreen() {
  var open by remember { mutableStateOf(false) }
  var sheetDetent by remember { mutableStateOf(1) }
  Column {
    ModalBottomSheet(
      open = open,
      detents = listOf(0.25f, 0.5f, 1.0f),
      detentKey = "sheetDetent",
      dragHandle = null,
      backgroundInteractionUpTo = 0,
      onDismissRequest = { open = false },
    ) {
      Text("Detent sheet")
    }
    ModalBottomSheet(
      open = open,
      sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
      onDismissRequest = { open = false },
    ) {
      Text("Full-only sheet")
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let bytes = compile_compose_str(kt_src, Path::new("SheetScreen.kt"), &options, &mut sink)
            .expect("should compile");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        fn collect_sheets<'a>(
            node: layout_rust_proto::UINodeView<'a>,
            out: &mut Vec<layout_rust_proto::UINodeView<'a>>,
        ) {
            if node.r#type() == layout_rust_proto::NodeType::Dialog {
                out.push(node);
            }
            for child in node.children().iter() {
                collect_sheets(child, out);
            }
        }
        let mut sheets = Vec::new();
        collect_sheets(screen.root(), &mut sheets);
        assert_eq!(sheets.len(), 2, "expected 2 sheet dialogs");

        let s0 = sheets[0];
        assert_eq!(s0.dialog_sheet_detents().len(), 3);
        assert_eq!(s0.dialog_sheet_detent_key().to_str().unwrap(), "sheetDetent");
        assert!(s0.has_dialog_sheet_drag_indicator());
        assert!(!s0.dialog_sheet_drag_indicator());
        assert!(s0.has_dialog_sheet_background_interaction_up_to());
        assert_eq!(s0.dialog_sheet_background_interaction_up_to(), 0);

        let s1 = sheets[1];
        assert_eq!(s1.dialog_sheet_detents().len(), 1);
    }

    #[test]
    fn range_slider_lowers_start_end_keys_and_min_distance() {
        let kt_src = r#"
import androidx.compose.runtime.*
import androidx.compose.material3.*
import androidx.compose.foundation.layout.*

@Composable
fun PriceFilter() {
  var minPrice by remember { mutableStateOf(80) }
  var maxPrice by remember { mutableStateOf(420) }
  Column {
    RangeSlider(
      onValueChange = { r -> minPrice = r.start.toInt(); maxPrice = r.endInclusive.toInt() },
      value = minPrice.toFloat()..maxPrice.toFloat(),
      valueRange = 0f..500f,
      steps = 49,
      minDistance = 40f,
    )
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let bytes = compile_compose_str(kt_src, Path::new("PriceFilter.kt"), &options, &mut sink)
            .expect("should compile");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        fn find_slider<'a>(
            node: layout_rust_proto::UINodeView<'a>,
        ) -> Option<layout_rust_proto::UINodeView<'a>> {
            if node.r#type() == layout_rust_proto::NodeType::Slider {
                return Some(node);
            }
            for child in node.children().iter() {
                if let Some(s) = find_slider(child) {
                    return Some(s);
                }
            }
            None
        }
        let slider = find_slider(screen.root()).expect("expected Slider node");
        assert_eq!(slider.input_state_key().to_str().unwrap(), "minPrice");
        assert_eq!(slider.slider_range_end_key().to_str().unwrap(), "maxPrice");
        assert!(slider.has_slider_min_distance());
        assert!((slider.slider_min_distance() - 40.0).abs() < 1e-4);
    }

    #[test]
    fn compose_share_supports_share_file_list() {
        let kt_src = r#"
import androidx.compose.runtime.*
import com.google.aetherux.*

@Composable
fun ShareAttachmentScreen() {
  var attachmentUrl by remember { mutableStateOf("/api/gmail/attachment?id=99") }
  Button(
    onClick = {
      share(
        title = "Invoice",
        files = listOf(
          ShareFile(
            filename = "invoice.png",
            mimeType = "image/png",
            url = attachmentUrl,
          )
        ),
      )
    }
  ) {
    Text("Share")
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let bytes = compile_compose_str(kt_src, Path::new("ShareAttachment.kt"), &options, &mut sink)
            .expect("should compile");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        fn find_share_cmd<'a>(
            node: layout_rust_proto::UINodeView<'a>,
        ) -> Option<layout_rust_proto::CommandView<'a>> {
            for act in node.actions().iter() {
                for cmd in act.commands().iter() {
                    if cmd.r#type() == layout_rust_proto::CommandType::Share {
                        return Some(cmd);
                    }
                }
            }
            node.children().iter().find_map(find_share_cmd)
        }
        let share = find_share_cmd(screen.root()).expect("expected typed Share command");
        let sp = share.share_params();
        assert_eq!(sp.title().to_str().unwrap(), "Invoice");
        assert_eq!(sp.files().len(), 1);
        let file = sp.files().get(0).unwrap();
        assert_eq!(file.filename().to_str().unwrap(), "invoice.png");
        assert_eq!(file.mime_type().to_str().unwrap(), "image/png");
        assert!(file.has_url_expr());
    }

    #[test]
    fn default_min_size_lowers_to_min_dimensions() {
        let kt_src = r#"
@Composable
fun MinSizeScreen() {
  Column {
    Box(modifier = Modifier.defaultMinSize(48.dp, 40.dp)) { Text("Pos") }
    Box(modifier = Modifier.defaultMinSize(minHeight = 52.dp)) { Text("Named") }
    Box(modifier = Modifier.defaultMinSize(minWidth = Dp.Unspecified, minHeight = 36.dp)) { Text("Unspec") }
    Box(modifier = Modifier.widthIn(min = 100.dp).defaultMinSize(minWidth = 48.dp)) { Text("Preserved") }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("MinSizeScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        let tsx = lowered.tsx_source;
        assert_eq!(tsx.matches("minWidth: 48").count(), 1, "expected single minWidth: 48 in:\n{tsx}");
        assert!(tsx.contains("minWidth: 100"), "expected preserved minWidth: 100 in:\n{tsx}");
        assert!(tsx.contains("minHeight: 40"), "missing minHeight: 40 in:\n{tsx}");
        assert!(tsx.contains("minHeight: 52"), "missing minHeight: 52 in:\n{tsx}");
        assert!(tsx.contains("minHeight: 36"), "missing minHeight: 36 in:\n{tsx}");
        assert!(!tsx.contains("Unspecified"), "Dp.Unspecified leaked into:\n{tsx}");
    }

    #[test]
    fn slider_lowers_on_value_change_to_on_input_and_finished_to_on_change() {
        let kt_src = r#"
@Composable
fun SliderScreen() {
  var v by remember { mutableStateOf(0.5f) }
  var done by remember { mutableStateOf(0) }
  Slider(
    value = v,
    onValueChange = { next ->
      v = next
      done = done + 1
    },
    onValueChangeFinished = {
      done = 99
    },
  )
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("SliderScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        let tsx = lowered.tsx_source;
        assert!(tsx.contains("onInput={"), "expected onInput in:\n{tsx}");
        assert!(tsx.contains("onChange={"), "expected onChange in:\n{tsx}");
    }
}
