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

//! Aether SwiftUI Authoring Compiler (`aether_swift_compiler`).
//!
//! Compiles idiomatic SwiftUI screen files (`.swift`) into canonical,
//! deterministic `UIScreen` (`protocol/layout.proto`) binary Protobuf payloads
//! (`.pb`) in-process in pure Rust with zero Xcode, `swiftc`, or macOS
//! toolchain dependency.

pub mod ast;
pub mod diag;
pub mod expr;
pub mod lexer;
pub mod lower;
pub mod parser;
pub mod validate;
pub mod workspace;

use crate::ast::SwiftFile;
use crate::diag::{Severity, Span, SwiftCompilerProfile, SwiftDiagnostic, SwiftDiagnosticSink};
use crate::lower::{lower_swift_to_tsx, LoweredTsx};
use crate::parser::parse_swift_file;
use crate::validate::validate_swift_file_with_icons;
use crate::workspace::{SwiftWorkspace, VirtualTsxResolver};
use aether_compiler::{
    load_icons_config_from_resolve_dir, CompileOptions, DiagnosticSeverity, DiagnosticSink, Source,
    Trust,
};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

/// Compilation options for `aether_swift_compiler`.
#[derive(Clone, Debug)]
pub struct SwiftCompileOptions {
    pub profile: SwiftCompilerProfile,
    pub scripting: bool,
    pub trust: Trust,
    pub resolve_dir: Option<PathBuf>,
    pub initial_state: Option<serde_json::Value>,
    pub known_mcp_app_uris: BTreeSet<String>,
    pub icons_config: Option<aether_common::icons_config::IconsConfig>,
}

impl Default for SwiftCompileOptions {
    fn default() -> Self {
        Self {
            profile: SwiftCompilerProfile::Parity,
            scripting: true,
            trust: Trust::Trusted,
            resolve_dir: None,
            initial_state: None,
            known_mcp_app_uris: BTreeSet::new(),
            icons_config: None,
        }
    }
}

impl SwiftCompileOptions {
    pub fn effective_icons_config(
        &self,
        entry_path: Option<&Path>,
    ) -> aether_common::icons_config::IconsConfig {
        self.icons_config.clone().unwrap_or_else(|| {
            let fallback_dir =
                self.resolve_dir.as_deref().or_else(|| entry_path.and_then(Path::parent));
            load_icons_config_from_resolve_dir(fallback_dir, None)
        })
    }
}

/// Error returned when a `.swift` screen fails to parse, validate, or compile.
#[derive(Debug)]
pub enum SwiftCompileError {
    Io { path: PathBuf, message: String },
    Diagnostics(Vec<SwiftDiagnostic>),
    BackendError(String),
}

impl std::fmt::Display for SwiftCompileError {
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

impl std::error::Error for SwiftCompileError {}

/// Parses and validates an in-memory `.swift` source buffer against Aether's
/// SwiftUI AST guardrails and profile rules.
pub fn parse_and_validate_swift_str(
    src: &str,
    path: &Path,
    opts: &SwiftCompileOptions,
    known_workspace_components: &HashSet<String>,
    sink: &mut SwiftDiagnosticSink,
) -> Result<SwiftFile, SwiftCompileError> {
    let file_label = path.to_string_lossy().into_owned();
    let ast = parse_swift_file(src, &file_label, sink);
    let icons_config = opts.effective_icons_config(Some(path));
    validate_swift_file_with_icons(
        &ast,
        &file_label,
        known_workspace_components,
        opts.scripting,
        &icons_config,
        sink,
    );

    if opts.profile.should_abort(sink) {
        return Err(SwiftCompileError::Diagnostics(sink.diagnostics().to_vec()));
    }
    Ok(ast)
}

/// Compiles a `.swift` file on disk into canonical `UIScreen` Protobuf bytes (`.pb`).
pub fn compile_swift_file(
    path: &Path,
    opts: &SwiftCompileOptions,
    sink: &mut SwiftDiagnosticSink,
) -> Result<Vec<u8>, SwiftCompileError> {
    let src = std::fs::read_to_string(path)
        .map_err(|e| SwiftCompileError::Io { path: path.to_path_buf(), message: e.to_string() })?;
    compile_swift_str(&src, path, opts, sink)
}

/// Compiles an in-memory `.swift` source buffer associated with `path` into
/// canonical `UIScreen` Protobuf bytes (`.pb`).
pub fn compile_swift_str(
    src: &str,
    path: &Path,
    opts: &SwiftCompileOptions,
    sink: &mut SwiftDiagnosticSink,
) -> Result<Vec<u8>, SwiftCompileError> {
    compile_swift_str_with_spans(src, path, opts, sink).map(|c| c.bytes)
}

/// [`compile_swift_str`], also returning the Stage 2 [`aether_compiler::CompiledScreen`] with
/// its `CompactSpanTable` remapped to the authored `.swift` source files and line numbers.
pub fn compile_swift_str_with_spans(
    src: &str,
    path: &Path,
    opts: &SwiftCompileOptions,
    sink: &mut SwiftDiagnosticSink,
) -> Result<aether_compiler::CompiledScreen, SwiftCompileError> {
    let lowered = {
        let _mark_guard = aether_compiler::span_table::SpanMarkGuard::enable();
        transpile_swift_str_to_tsx(src, path, opts, sink)?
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
    let resolver = VirtualTsxResolver::with_known_mcp_app_uris(
        clean_virtual_files,
        known_uris,
        path.parent().map(Path::to_path_buf),
    )
    .with_icons_config(opts.effective_icons_config(Some(path)));
    let compile_res = aether_compiler::compile_screen(
        Source::Text { text: &clean_entry_tsx, path: &lowered.virtual_tsx_path },
        &resolver,
        &jsx_opts,
        &mut jsx_sink,
    );

    let file_label = path.to_string_lossy().into_owned();
    let already_has_1093 = sink.diagnostics().iter().any(|d| d.code == "AE1093");
    let already_has_1102 = sink.diagnostics().iter().any(|d| d.code == "AE1102");
    for d in jsx_sink.diagnostics() {
        let code_static: Option<&'static str> = match d.code.as_str() {
            "AE1093" if !already_has_1093 => Some("AE1093"),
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
        return Err(SwiftCompileError::Diagnostics(sink.diagnostics().to_vec()));
    }

    let mut compiled = compile_res.map_err(|e| {
        SwiftCompileError::BackendError(describe_backend_errors(&jsx_sink, || {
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
    for (mod_key, (mod_swift_path, mod_swift_src)) in lowered.module_sources {
        let vpath = virtual_dir.join(Path::new(&mod_key).with_extension("tsx"));
        let marks = stripped_by_path.remove(&vpath).unwrap_or_default();
        origins.push(aether_compiler::span_table::AuthoredModuleOrigin {
            virtual_tsx_path: vpath,
            authored_path: mod_swift_path.to_string_lossy().into_owned(),
            authored_source: mod_swift_src,
            marks,
        });
    }
    compiled.span_table.remap_authored_modules(&origins);
    Ok(compiled)
}

fn describe_backend_errors(jsx_sink: &DiagnosticSink, fallback: impl FnOnce() -> String) -> String {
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

/// Transpiles a `.swift` file on disk into canonical Aether JSX (`.tsx`) source
/// for deterministic `aether_swiftui_migrate` (`swc --emit-tsx`) workflows.
pub fn transpile_swift_file_to_tsx(
    path: &Path,
    opts: &SwiftCompileOptions,
    sink: &mut SwiftDiagnosticSink,
) -> Result<String, SwiftCompileError> {
    let src = std::fs::read_to_string(path)
        .map_err(|e| SwiftCompileError::Io { path: path.to_path_buf(), message: e.to_string() })?;
    Ok(transpile_swift_str_to_tsx(&src, path, opts, sink)?.tsx_source)
}

/// Parses, validates, and lowers a `.swift` source string into a [`LoweredTsx`] bundle.
pub fn transpile_swift_str_to_tsx(
    src: &str,
    path: &Path,
    opts: &SwiftCompileOptions,
    sink: &mut SwiftDiagnosticSink,
) -> Result<LoweredTsx, SwiftCompileError> {
    let file_label = path.to_string_lossy().into_owned();
    let ast = parse_swift_file(src, &file_label, sink);
    let mut ws = SwiftWorkspace::from_entry(path, &ast, opts.resolve_dir.as_deref());
    ws.icons_config = opts.effective_icons_config(Some(path));
    let known_components = ws.known_component_names();
    validate_swift_file_with_icons(
        &ast,
        &file_label,
        &known_components,
        opts.scripting,
        &ws.icons_config,
        sink,
    );

    if opts.profile.should_abort(sink) {
        return Err(SwiftCompileError::Diagnostics(sink.diagnostics().to_vec()));
    }

    Ok(lower_swift_to_tsx(&ast, path, &ws))
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;

    /// Transpiles and fully compiles `swift_src`, returning the TSX.
    fn compile_ok(swift_src: &str) -> String {
        let mut sink = SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(
            swift_src,
            Path::new("Screen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("transpile failed"))
        .tsx_source;
        let mut sink = SwiftDiagnosticSink::new();
        compile_swift_str(
            swift_src,
            Path::new("Screen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
        tsx
    }

    #[test]
    fn entry_view_is_the_composition_root_not_the_last_helper() {
        // `Component` first, zero-prop helpers after it.
        let tsx = compile_ok(
            r#"
import SwiftUI
struct Component: View {
    var body: some View { VStack { IntroCard(); FooterBadge() } }
}
struct IntroCard: View { var body: some View { Text("Intro card") } }
struct FooterBadge: View { var body: some View { Text("Footer") } }
"#,
        );
        assert!(tsx.contains("export default function Component"), "{tsx}");
        // No contract name: the view nothing else uses is the screen.
        let tsx = compile_ok(
            r#"
import SwiftUI
struct LessonScreen: View {
    var body: some View { VStack { Header(); Card() } }
}
struct Header: View { var body: some View { Text("Header") } }
struct Card: View { var body: some View { Text("Card") } }
"#,
        );
        assert!(tsx.contains("export default function LessonScreen"), "{tsx}");
    }

    #[test]
    fn greedy_shape_with_a_finite_max_frame_takes_the_max() {
        let tsx = compile_ok(
            r#"
import SwiftUI
struct Component: View {
    var body: some View {
        ZStack {
            Color.white.frame(height: 140)
            Rectangle()
                .fill(Color.gray)
                .frame(maxWidth: .infinity, maxHeight: 1)
                .padding(.horizontal, 20)
        }
    }
}
"#,
        );
        assert!(tsx.contains("maxHeight: 1") && tsx.contains("height: 1"), "{tsx}");
    }

    #[test]
    fn conditional_icon_tint_and_conditional_background_opacity_stay_dynamic() {
        let tsx = compile_ok(
            r#"
import SwiftUI
struct Component: View {
    @State private var on = false
    var body: some View {
        Button(action: { on.toggle() }) {
            HStack {
                Image(systemName: on ? "checkmark.square.fill" : "square")
                    .foregroundColor(on ? Color.blue : Color.gray)
                Text("Share metrics")
                    .background((on ? Color.green : Color.blue).opacity(0.18))
            }
        }
    }
}
"#,
        );
        assert!(tsx.contains("tint={(on ?"), "tint must be an expression: {tsx}");
        assert!(!tsx.contains("tint=\"(on"), "{tsx}");
        assert!(tsx.contains("backgroundColor: (on ?"), "{tsx}");
        assert!(!tsx.contains("<ZStack"), "a background color is not a layered view: {tsx}");
    }

    #[test]
    fn text_fields_use_swiftui_defaults_unless_styled() {
        let src = r#"
import SwiftUI
struct Component: View {
    @State private var a = ""
    @State private var b = ""
    @State private var c = ""
    var body: some View {
        VStack {
            TextField("Plain", text: $a)
            TextField("Rounded", text: $b).textFieldStyle(.roundedBorder)
            TextField("Themed", text: $b).textFieldStyle(.aether)
            VStack { Text("Form row") }.textFieldStyle(.roundedBorder)
            TextField("Styled", text: $c)
                .font(.system(size: 14))
                .frame(height: 40)
                .background(Color.gray)
        }
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(
            src,
            Path::new("Screen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("transpile failed"))
        .tsx_source;
        let mut sink = SwiftDiagnosticSink::new();
        compile_swift_str(
            src,
            Path::new("Screen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
        let line = |ph: &str| {
            tsx.lines()
                .find(|l| l.contains(&format!("placeholder=\"{ph}\"")))
                .unwrap_or_else(|| panic!("no {ph} field in {tsx}"))
                .to_string()
        };
        let plain = line("Plain");
        assert!(plain.contains("padding: 0") && plain.contains("border: 'none'"), "{plain}");
        assert!(
            plain.contains("backgroundColor: 'transparent'") && plain.contains("height: 20"),
            "{plain}"
        );
        // `.roundedBorder` is the platform's own field: no inline box chrome, only default
        // SwiftUI flexible width.
        let rounded = line("Rounded");
        assert!(
            !rounded.contains("border:")
                && !rounded.contains("backgroundColor:")
                && !rounded.contains("padding:")
                && !rounded.contains("height:")
                && !rounded.contains("className=")
                && rounded.contains("width: '100%'"),
            "{rounded}"
        );
        assert!(!tsx.contains("__ae-swiftui"), "internal markers never render: {tsx}");
        // `.aether` is Aether's field on every platform.
        let themed = line("Themed");
        assert!(
            themed.contains("className=\"ae-input\"")
                && !themed.contains("height:")
                && !themed.contains("border:")
                && !themed.contains("__ae-swiftui"),
            "{themed}"
        );
        let styled = line("Styled");
        assert!(
            styled.contains("height: 40") && !styled.contains("height: 17"),
            "explicit frame wins: {styled}"
        );
        assert!(!styled.contains("'transparent'"), "explicit background wins: {styled}");
    }

    /// `.textFieldStyle` on a container styles every text field inside it (SwiftUI's
    /// environment): the style closest to a field wins, and `.plain` resets an outer one.
    #[test]
    fn text_field_style_on_a_container_reaches_its_fields() {
        let src = r#"
import SwiftUI
struct Component: View {
    @State private var a = ""
    var body: some View {
        VStack {
            Form {
                TextField("Inherited", text: $a)
                HStack { TextField("Nested", text: $a) }
                TextField("Own", text: $a).textFieldStyle(.plain)
                VStack { TextField("Reset", text: $a) }.textFieldStyle(.automatic)
                TextField("Themed", text: $a).textFieldStyle(.aether)
            }
            .textFieldStyle(.roundedBorder)
            TextField("Outside", text: $a)
        }
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(
            src,
            Path::new("Screen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("transpile failed"))
        .tsx_source;
        let line = |ph: &str| {
            tsx.lines()
                .find(|l| l.contains(&format!("placeholder=\"{ph}\"")))
                .unwrap_or_else(|| panic!("no {ph} field in {tsx}"))
                .to_string()
        };
        let is_rounded = |l: &str| {
            !l.contains("border:")
                && !l.contains("backgroundColor:")
                && !l.contains("padding:")
                && !l.contains("height:")
                && !l.contains("className=")
        };
        let is_plain = |l: &str| l.contains("border: 'none'") && l.contains("height: 20");
        assert!(is_rounded(&line("Inherited")), "{}", line("Inherited"));
        assert!(is_rounded(&line("Nested")), "{}", line("Nested"));
        assert!(is_plain(&line("Own")), "the field's own style wins: {}", line("Own"));
        assert!(is_plain(&line("Reset")), "a closer container's style wins: {}", line("Reset"));
        let themed = line("Themed");
        assert!(themed.contains("className=\"ae-input\""), "{themed}");
        assert!(!themed.contains("height:") && !themed.contains("border:"), "{themed}");
        assert!(is_plain(&line("Outside")), "the style is scoped: {}", line("Outside"));
        assert!(!tsx.contains("__ae-swiftui"), "internal markers never render: {tsx}");
    }

    /// SwiftUI text fields (`TextField`, `SecureField`, `TextEditor`) are horizontally flexible:
    /// they fill remaining space in an `HStack` and full width in a `VStack`, unless constrained.
    #[test]
    fn text_fields_fill_available_width_unless_constrained() {
        let src = r#"
import SwiftUI
struct Component: View {
    @State private var a = ""
    var body: some View {
        VStack(alignment: .leading) {
            HStack(spacing: 8) {
                TextField("RowField", text: $a).textFieldStyle(.roundedBorder)
                Button("Go") {}
            }
            HStack(spacing: 8) {
                TextField("PaddedRow", text: $a).textFieldStyle(.roundedBorder).padding(4)
                Button("Go") {}
            }
            HStack {
                TextField("FixedWidth", text: $a).textFieldStyle(.roundedBorder).frame(width: 120)
                TextField("FixedSize", text: $a).textFieldStyle(.roundedBorder).fixedSize()
            }
            TextField("ColField", text: $a).textFieldStyle(.roundedBorder)
            SecureField("Secret", text: $a).textFieldStyle(.roundedBorder)
            TextEditor(text: $a)
        }
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(
            src,
            Path::new("Screen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("transpile failed"))
        .tsx_source;
        let line = |needle: &str| {
            tsx.lines()
                .find(|l| l.contains(needle))
                .unwrap_or_else(|| panic!("no {needle} in {tsx}"))
                .to_string()
        };
        let row = line("placeholder=\"RowField\"");
        assert!(row.contains("flex: 1") && row.contains("minWidth: 0"), "{row}");

        let padded_idx = tsx
            .lines()
            .position(|l| l.contains("placeholder=\"PaddedRow\""))
            .unwrap_or_else(|| panic!("no PaddedRow in {tsx}"));
        let lines_vec: Vec<&str> = tsx.lines().collect();
        let padded_box = lines_vec[padded_idx - 1];
        let padded_input = lines_vec[padded_idx];
        assert!(
            padded_box.contains("padding: 4")
                && padded_box.contains("flex: 1")
                && padded_box.contains("minWidth: 0"),
            "{padded_box}"
        );
        assert!(padded_input.contains("width: '100%'"), "{padded_input}");

        let fixed_w = line("placeholder=\"FixedWidth\"");
        assert!(
            fixed_w.contains("width: 120")
                && !fixed_w.contains("flex: 1")
                && !fixed_w.contains("width: '100%'"),
            "{fixed_w}"
        );
        let fixed_sz = line("placeholder=\"FixedSize\"");
        assert!(
            fixed_sz.contains("flexShrink: 0")
                && !fixed_sz.contains("flex: 1")
                && !fixed_sz.contains("width: '100%'"),
            "{fixed_sz}"
        );
        let col = line("placeholder=\"ColField\"");
        assert!(col.contains("width: '100%'"), "{col}");
        let secret = line("placeholder=\"Secret\"");
        assert!(secret.contains("width: '100%'"), "{secret}");
        let editor = line("<textarea");
        assert!(editor.contains("width: '100%'"), "{editor}");
    }

    #[test]
    fn compiles_idiomatic_swiftui_counter_to_ui_screen_pb() {
        let swift_src = r#"
import SwiftUI

@Screen(title: "SwiftUI Counter")
struct CounterScreen: View {
    @State private var count: Int = 5

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Count is \(count)")
                .font(.system(size: 20, weight: .bold))
                .foregroundStyle(AetherTheme.colors.text)

            Button("Increment") {
                count += 1
            }
        }
        .padding(20)
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let bytes = compile_swift_str(
            swift_src,
            Path::new("CounterScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("CounterScreen.swift should compile cleanly");
        assert!(sink.is_empty());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert_eq!(screen.title().to_str().unwrap(), "SwiftUI Counter");
        assert!(screen.has_root());
        let count_init = screen.initial_state().get("count").expect("count in initial_state");
        assert_eq!(count_init.int_value(), 5);
    }

    /// A `GeometryReader` fills its parent, so a size computed from its proxy's size on the
    /// same axis is that fraction of the parent, also when clamped with `min` / `max`; a
    /// breakpoint or a size no percentage expresses keeps reading the viewport.
    #[test]
    fn geometry_reader_sizes_are_fractions_of_the_parent() {
        let swift_src = r#"
import SwiftUI

struct GeoScreen: View {
    @State private var ratio: Double = 0.4
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            GeometryReader { barGeo in
                Capsule().fill(Color.green)
                    .frame(width: max(0, min(barGeo.size.width, barGeo.size.width * CGFloat(ratio))), height: 6)
            }
            .frame(height: 6)
            GeometryReader { proxy in
                Rectangle().fill(Color.blue).frame(width: proxy.size.width * 0.25, height: proxy.size.height / 2)
            }
            .frame(height: 40)
            GeometryReader { g in
                if g.size.width > 600 {
                    Text("wide")
                } else {
                    Text("narrow").frame(width: g.size.width - 32, height: g.size.width * 0.1)
                }
            }
        }
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let lowered = transpile_swift_str_to_tsx(
            swift_src,
            Path::new("GeoScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("transpile should succeed");
        let tsx = &lowered.tsx_source;
        assert!(
            tsx.contains("width: `${Math.min(Math.max((parseNumber(ratio)), 0), 1) * 100}%`"),
            "a clamped fraction stays within the reader:\n{tsx}"
        );
        assert!(tsx.contains("width: '25%'"), "{tsx}");
        assert!(
            tsx.contains("height: `${(1 / (2)) * 100}%`") || tsx.contains("height: '50%'"),
            "{tsx}"
        );
        assert!(
            tsx.contains("__ae_viewportWidth > 600"),
            "a breakpoint reads the viewport:\n{tsx}"
        );
        assert!(tsx.contains("width: (__ae_viewportWidth - 32)"), "{tsx}");
        let narrow = tsx.lines().find(|l| l.contains("narrow")).unwrap_or_default();
        assert!(
            narrow.contains("height: (__ae_viewportWidth * 0.1)") && !narrow.contains('%'),
            "a height read from the width is no fraction of the parent's height:\n{tsx}"
        );
        let mut sink = SwiftDiagnosticSink::new();
        compile_swift_str(
            swift_src,
            Path::new("GeoScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("GeoScreen.swift should compile cleanly");
    }

    /// Inside a `View` struct, `Name.member` reads its own static member, as `Self.member`
    /// does. It used to stay `Name.initialGrid()`, a call on the component, which does not exist
    /// at runtime (`AE2106`).
    #[test]
    fn own_type_static_members_resolve_like_self() {
        let swift_src = r#"
import SwiftUI

struct Board: View {
    static let side = 3
    @State private var cells: [Int] = Board.initialGrid()

    static func initialGrid() -> [Int] {
        var list: [Int] = []
        for i in 0..<(Board.side * Board.side) {
            list.append(i)
        }
        return list
    }

    var body: some View {
        VStack {
            Text("\(cells.count) cells")
            Button("Reset") {
                cells = Board.initialGrid()
            }
        }
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let lowered = transpile_swift_str_to_tsx(
            swift_src,
            Path::new("Board.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("transpile should succeed");
        assert!(!lowered.tsx_source.contains("Board.initialGrid"), "{}", lowered.tsx_source);
        assert!(!lowered.tsx_source.contains("Board.side"), "{}", lowered.tsx_source);
        let mut sink = SwiftDiagnosticSink::new();
        compile_swift_str(
            swift_src,
            Path::new("Board.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e:?}: {:?}\n{}", sink.diagnostics(), lowered.tsx_source));
    }

    /// `.position(x:y:)` centers a view of unknown size on the point through a zero-size anchor
    /// (no percentage translate, which Android, iOS and the headless scene do not apply);
    /// `Circle()` is a full radius; `truncatingRemainder(dividingBy:)` is JS `%`.
    #[test]
    fn position_anchors_circles_and_truncating_remainders_lower_portably() {
        let swift_src = r#"
import SwiftUI

struct Track: View {
    var body: some View {
        Capsule().fill(Color.gray).frame(width: 300, height: 30)
    }
}

struct PositionScreen: View {
    @State private var hue: Double = 400
    var body: some View {
        ZStack {
            Track().position(x: 190, y: 190)
            Circle().fill(Color.red).frame(width: 8, height: 8).position(x: 20, y: 20)
            Text("\(Int(hue.truncatingRemainder(dividingBy: 360)))°").position(x: 190, y: 300)
        }
        .frame(width: 380, height: 440)
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let lowered = transpile_swift_str_to_tsx(
            swift_src,
            Path::new("PositionScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("transpile should succeed");
        let tsx = &lowered.tsx_source;
        assert!(!tsx.contains("translate(-50%"), "{tsx}");
        assert!(
            tsx.contains("position: 'absolute', left: 190, top: 190, width: 0, height: 0, display: 'flex', alignItems: 'center', justifyContent: 'center'"),
            "{tsx}"
        );
        assert!(tsx.contains("flexShrink: 0"), "{tsx}");
        assert!(
            tsx.contains("left: 16, top: 16"),
            "a known-size view still gets exact offsets:\n{tsx}"
        );
        assert!(tsx.contains("borderRadius: 9999") && !tsx.contains("'50%'"), "{tsx}");
        assert!(tsx.contains("% (360)") && !tsx.contains("truncatingRemainder"), "{tsx}");
        let mut sink = SwiftDiagnosticSink::new();
        compile_swift_str(
            swift_src,
            Path::new("PositionScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e:?}: {:?}\n{tsx}", sink.diagnostics()));
    }

    /// SwiftUI composition the eval misses exposed: padding wraps what is before it (stacking
    /// on padding, growing a fixed frame), a `Group`'s modifiers reach its view, a
    /// `GeometryReader` and `.frame(maxHeight: .infinity)` in an HStack fill the height, labeled
    /// tuple literals keep their labels, a `LazyVGrid` takes the width, a `Divider` never shrinks,
    /// a background that ignores the safe area still paints, and `0..<list.count` stays a list.
    #[test]
    fn swiftui_composition_lowers_as_swiftui_lays_it_out() {
        let swift_src = r#"
import SwiftUI

struct LayoutScreen: View {
    @State private var wide = false
    private let opts: [(label: String, x: CGFloat)] = [("Low", 78), ("High", 200)]
    private let modes = ["A", "B", "C"]
    var body: some View {
        VStack(spacing: 0) {
            Text("Header").frame(height: 36).padding(.top, 10)
            Text("Stacked").padding(16).padding(.top, 4)
            Text("Framed").padding(8).frame(width: 100, height: 40).padding(.horizontal, 12)
            Group {
                if wide { Text("Wide") } else { Text("Narrow") }
            }
            .padding(12)
            .background(Color.red)
            HStack {
                Text("Tall").frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .frame(height: 42)
            ForEach(opts, id: \.label) { o in Text(o.label).frame(width: o.x) }
            ForEach(0..<modes.count, id: \.self) { i in Text(modes[i]) }
            LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())]) {
                Text("1")
                Text("2")
            }
            Divider()
            GeometryReader { geo in
                Text("Fill").frame(width: geo.size.width, height: geo.size.height)
            }
        }
        .frame(width: 380, height: 440)
        .background(Color(red: 0.04, green: 0.04, blue: 0.05).ignoresSafeArea())
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let lowered = transpile_swift_str_to_tsx(
            swift_src,
            Path::new("LayoutScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("transpile should succeed");
        let tsx = &lowered.tsx_source;
        for want in [
            "height: 46, paddingTop: 10",
            "paddingTop: 20, paddingBottom: 16, paddingInlineStart: 16, paddingInlineEnd: 16",
            "width: 124, height: 40, paddingTop: 8, paddingBottom: 8, paddingInlineStart: 20, paddingInlineEnd: 20",
            "<span style={{padding: 12, backgroundColor: '#ef4444'}}>Wide</span>",
            "<span style={{padding: 12, backgroundColor: '#ef4444'}}>Narrow</span>",
            "flex: 1, minWidth: 0, alignSelf: 'stretch'",
            "const opts = [{label: 'Low', x: 78}, {label: 'High', x: 200}];",
            "gridTemplateColumns: 'minmax(0, 1fr) minmax(0, 1fr)', width: '100%'",
            "height: 1, flexShrink: 0",
            "<Box style={{width: '100%', flex: 1}}>",
            "backgroundColor: '#0a0a0d'",
        ] {
            assert!(tsx.contains(want), "missing `{want}`:\n{tsx}");
        }
        let mut sink = SwiftDiagnosticSink::new();
        compile_swift_str(
            swift_src,
            Path::new("LayoutScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e:?}: {:?}\n{tsx}", sink.diagnostics()));
    }

    #[test]
    fn preserves_inside_out_swiftui_modifier_order() {
        let swift_src = r#"
import SwiftUI

struct ModifierOrderScreen: View {
    var body: some View {
        VStack(spacing: 12) {
            Text("Inner Padded Pill")
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(Color(hex: 0x2563EB))
                .cornerRadius(8)
                .padding(.top, 16)
        }
    }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let lowered = transpile_swift_str_to_tsx(
            swift_src,
            Path::new("ModifierOrderScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("transpile should succeed");
        assert!(
            lowered.tsx_source.contains("<Box style={{paddingTop: 16}}>"),
            "expected outer padding after background/cornerRadius to wrap in outer <Box>, got:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("paddingLeft: 12")
                && lowered.tsx_source.contains("backgroundColor: '#2563eb'"),
            "expected inner padding + backgroundColor on inner span, got:\n{}",
            lowered.tsx_source
        );

        let bytes = compile_swift_str(
            swift_src,
            Path::new("ModifierOrderScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("should compile to UIScreen.pb");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_bindings_storage_child_views_canvas_and_timers_in_strict_mode() {
        let swift_src = r#"
import SwiftUI

enum TodoFilter: String, CaseIterable {
    case all = "All"
    case active = "Active"
}

struct TodoItem: Identifiable {
    let id: Int
    var title: String
    var done: Bool = false
}

struct ToggleRow: View {
    let label: String
    @Binding var isOn: Bool

    var body: some View {
        HStack {
            Text(label)
            Spacer()
            Toggle("", isOn: $isOn)
        }
    }
}

struct FullFeatureScreen: View {
    @State private var items: [TodoItem] = [
        TodoItem(id: 1, title: "Write Swift parser", done: true),
        TodoItem(id: 2, title: "Lower modifiers", done: false)
    ]
    @State private var query: String = ""
    @State private var volume: Double = 40
    @State private var ticks: Int = 0
    @AppStorage("filter") private var filter: String = "All"
    @SceneStorage("draft") private var draft: String = ""
    @Environment(\.colorScheme) private var colorScheme

    var visibleItems: [TodoItem] {
        items.filter { filter == "All" || !$0.done }
    }

    func addTodo() {
        let clean = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return }
        items.append(TodoItem(id: items.count + 1, title: clean, done: false))
        query = ""
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(colorScheme == .dark ? "Dark Mode (\(ticks))" : "Light Mode (\(ticks))")
                .font(.headline)

            TextField("New task...", text: $query)
                .onSubmit {
                    addTodo()
                }

            Slider(value: $volume, in: 0...100, step: 5)

            Picker("Filter", selection: $filter) {
                Text("All").tag("All")
                Text("Active").tag("Active")
            }
            .pickerStyle(.segmented)

            ForEach(visibleItems, id: \.id) { item in
                HStack {
                    Circle()
                        .fill(item.done ? Color.green : Color.gray)
                        .frame(width: 10, height: 10)
                    Text(item.title)
                    Spacer()
                }
            }

            ToggleRow(label: "First Done", isOn: $items[0].done)

            Canvas { context, size in
                var path = Path()
                path.move(to: CGPoint(x: 0, y: size.height / 2))
                path.addLine(to: CGPoint(x: size.width, y: size.height / 2))
                context.stroke(path, with: .color(.blue), lineWidth: 2)
            }
            .frame(width: 240, height: 60)

            Button {
                addTodo()
            } label: {
                Label("Add", systemImage: "plus.circle.fill")
            }
        }
        .padding(16)
        .task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(500))
                ticks += 1
            }
        }
    }
}
"#;
        let opts =
            SwiftCompileOptions { profile: SwiftCompilerProfile::Strict, ..Default::default() };
        let mut sink = SwiftDiagnosticSink::new();
        let bytes =
            compile_swift_str(swift_src, Path::new("FullFeatureScreen.swift"), &opts, &mut sink)
                .expect("FullFeatureScreen.swift should compile cleanly in Strict mode");
        assert!(sink.is_empty(), "unexpected diagnostics: {}", sink.to_text());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert!(screen.has_root());
        assert!(screen.initial_state().get("storage.filter").is_some());
        assert!(screen.initial_state().get("session.draft").is_some());
    }

    #[test]
    fn disclosure_group_label_closure_lowers_into_summary() {
        let swift_src = r#"
import SwiftUI

struct DisclosureScreen: View {
    @State private var expanded = true

    var body: some View {
        DisclosureGroup(isExpanded: $expanded) {
            Text("Hidden body")
        } label: {
            Text("Advanced").font(.subheadline.weight(.bold))
        }
    }
}
"#;
        let opts =
            SwiftCompileOptions { profile: SwiftCompilerProfile::Strict, ..Default::default() };
        let mut sink = SwiftDiagnosticSink::new();
        let lowered = transpile_swift_str_to_tsx(
            swift_src,
            Path::new("DisclosureScreen.swift"),
            &opts,
            &mut sink,
        )
        .expect("DisclosureScreen.swift should transpile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {}", sink.to_text());
        let tsx = &lowered.tsx_source;
        let summary = tsx.find("<summary>").unwrap_or_else(|| panic!("no <summary>:\n{tsx}"));
        let label = tsx.find("Advanced").unwrap_or_else(|| panic!("no label text:\n{tsx}"));
        let summary_end = tsx.find("</summary>").unwrap_or_else(|| panic!("no </summary>:\n{tsx}"));
        let body = tsx.find("Hidden body").unwrap_or_else(|| panic!("no body text:\n{tsx}"));
        assert!(summary < label && label < summary_end && summary_end < body, "{tsx}");
        assert!(
            tsx.contains("fontWeight"),
            "expected the label's bold font in the summary:\n{tsx}"
        );
        let bytes =
            compile_swift_str(swift_src, Path::new("DisclosureScreen.swift"), &opts, &mut sink)
                .expect("DisclosureScreen.swift should compile cleanly");
        assert!(UIScreen::parse(&bytes).expect("valid UIScreen").has_root());
    }

    #[test]
    fn compiles_view_extensions_tab_view_menu_and_color_opacity_views() {
        let swift_src = r#"
import SwiftUI

extension View {
    func cardSurface(radius: Double = 12) -> some View {
        self
            .padding(16)
            .background(Color(hex: 0x1E293B))
            .cornerRadius(radius)
    }
}

struct DashboardTabsScreen: View {
    @State private var selectedTab: Int = 0

    var body: some View {
        ZStack {
            Color.black.opacity(0.35)

            VStack(spacing: 12) {
                TabView(selection: $selectedTab) {
                    Text("Overview Content")
                        .cardSurface()
                        .tabItem { Label("Overview", systemImage: "house") }
                        .tag(0)

                    Text("Metrics Content")
                        .cardSurface(radius: 16)
                        .tabItem { Label("Metrics", systemImage: "sparkles") }
                        .tag(1)
                }

                Menu("Actions") {
                    Button("Reset") { selectedTab = 0 }
                }
            }
        }
    }
}
"#;
        let opts =
            SwiftCompileOptions { profile: SwiftCompilerProfile::Strict, ..Default::default() };
        let mut sink = SwiftDiagnosticSink::new();
        let bytes =
            compile_swift_str(swift_src, Path::new("DashboardTabsScreen.swift"), &opts, &mut sink)
                .expect("DashboardTabsScreen.swift should compile cleanly");
        assert!(sink.is_empty());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert!(screen.has_root());
    }

    #[test]
    fn tab_view_and_sheet_lower_to_tabs_and_a_bottom_sheet() {
        let swift_src = r#"
import SwiftUI

struct TabsAndSheetScreen: View {
    @State private var selectedTab: Int = 0
    @State private var showFilters = false

    var body: some View {
        VStack(spacing: 12) {
            TabView(selection: $selectedTab) {
                Text("Overview Content")
                    .tabItem { Label("Overview", systemImage: "house") }
                    .tag(0)
                Text("Metrics Content")
                    .tabItem { Label("Metrics", systemImage: "sparkles") }
                    .tag(1)
            }
            Button("Filters") { showFilters = true }
                .sheet(isPresented: $showFilters) {
                    Text("Filter options")
                        .presentationDetents([.medium])
                }
        }
    }
}
"#;
        let opts = SwiftCompileOptions::default();
        let mut sink = SwiftDiagnosticSink::new();
        let lowered = transpile_swift_str_to_tsx(
            swift_src,
            Path::new("TabsAndSheetScreen.swift"),
            &opts,
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert!(tsx.contains("<Tabs value={"), "{tsx}");
        assert!(tsx.contains("<TabList>"), "{tsx}");
        assert_eq!(tsx.matches("<TabPanel ").count(), 2, "{tsx}");
        assert!(tsx.contains("<BottomSheet"), "{tsx}");
        assert!(tsx.contains("peekFraction={0.5}"), "{tsx}");
        let mut sink = SwiftDiagnosticSink::new();
        compile_swift_str(swift_src, Path::new("TabsAndSheetScreen.swift"), &opts, &mut sink)
            .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
    }

    #[test]
    fn compiles_else_if_chains_and_callback_prop_forwarding() {
        let swift_src = r#"
import SwiftUI

struct ActionButton: View {
    let label: String
    let onPress: () -> Void

    var body: some View {
        Button(label, action: onPress)
            .buttonStyle(.borderedProminent)
    }
}

struct StatusPanel: View {
    @State private var status = "ready"
    @State private var error = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if status == "loading" {
                Text("Loading...")
            } else if status == "error" {
                Text(error)
                    .foregroundStyle(Color(hex: 0xEF4444))
            } else {
                Text("Ready")
            }
            ActionButton(label: "Retry", onPress: { status = "loading" })
        }
    }
}
"#;
        let opts =
            SwiftCompileOptions { profile: SwiftCompilerProfile::Strict, ..Default::default() };
        let mut sink = SwiftDiagnosticSink::new();
        let bytes = compile_swift_str(swift_src, Path::new("StatusPanel.swift"), &opts, &mut sink)
            .expect("else-if ViewBuilder chains and callback prop forwarding must compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {}", sink.to_text());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert!(screen.has_root());
    }

    /// Lowers `src` to TSX and also compiles it to a `UIScreen` (so the JSX backend accepts it).
    fn tsx_and_compile(src: &str) -> String {
        let opts =
            SwiftCompileOptions { profile: SwiftCompilerProfile::Strict, ..Default::default() };
        let mut sink = SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(src, Path::new("Audit.swift"), &opts, &mut sink)
            .expect("must lower")
            .tsx_source;
        assert!(sink.is_empty(), "unexpected diagnostics: {}", sink.to_text());
        let mut sink = SwiftDiagnosticSink::new();
        let bytes = compile_swift_str(src, Path::new("Audit.swift"), &opts, &mut sink)
            .unwrap_or_else(|e| panic!("must compile: {e:?}\n{tsx}"));
        assert!(UIScreen::parse(&bytes).expect("valid UIScreen").has_root());
        tsx
    }

    #[test]
    fn audit_fixes_state_writes_and_control_flow() {
        let tsx = tsx_and_compile(
            r#"
import SwiftUI

struct Profile { var name: String; var age: Int }

struct Audit: View {
    @State private var profile = Profile(name: "a", age: 1)
    @State private var scores = [1, 2]
    @State private var tags: Set<String> = []
    @State private var count = 0
    @State private var new = 1
    static let greeting = "hi"

    func label(_ v: Int?) -> String {
        guard let v else { return "none" }
        return "v\(v)"
    }

    func grade(_ s: Int) -> String {
        switch s {
        case 90...: return "A"
        case ..<50: return "F"
        default: return "B"
        }
    }

    var body: some View {
        let (a, b) = (1, 2)
        VStack {
            Text("\(a)-\(b) \(Self.greeting) \(label(3)) \(grade(95)) \(new)")
            Text("\(self.count) \([1, 2, 3].reduce(0, +))")
            Button("go") {
                profile.name = "Z"
                profile.age += 1
                scores[0] += 1
                scores[1] = 9
                tags.insert("x")
                self.count += 1
            }
        }
    }
}
"#,
        );
        assert!(tsx.contains("const [a, b] = [1, 2];"), "{tsx}");
        assert!(tsx.contains("'hi'") || tsx.contains("greeting"), "{tsx}");
        assert!(!tsx.contains("const v = v"), "{tsx}");
        assert!(tsx.contains("(s >= 90)") && tsx.contains("(s < 50)"), "{tsx}");
        assert!(tsx.contains("const [new_, setNew_] = useState(1);"), "{tsx}");
        assert!(tsx.contains("(__p0 + __p1)"), "{tsx}");
        assert!(!tsx.contains("this."), "{tsx}");
        assert!(tsx.contains("setProfile((__prev: any) => ({...__prev, name: 'Z'}))"), "{tsx}");
        assert!(
            tsx.contains("setProfile((__prev: any) => ({...__prev, age: __prev.age + (1)}))"),
            "{tsx}"
        );
        assert!(tsx.contains("setScores((__prev: any) => __prev.map("), "{tsx}");
        assert!(tsx.contains(".includes('x') ?"), "{tsx}");
        assert!(tsx.contains("setCount((__prev: any) => __prev + (1))"), "{tsx}");
    }

    #[test]
    fn audit_fixes_view_lowering() {
        let tsx = tsx_and_compile(
            r#"
import SwiftUI

struct Todo: Identifiable { var id: Int; var title: String; var done: Bool }

struct Audit: View {
    @State private var todos = [Todo(id: 1, title: "a", done: false)]
    @State private var query = ""
    @State private var n = 0
    @State private var delta = 0
    let price = 3.14159

    var body: some View {
        NavigationStack {
            List {
                Section(header: Text("Todos"), footer: Text("End")) {
                    ForEach($todos) { $t in
                        Toggle(t.title, isOn: $t.done)
                    }
                }
                List(["x", "y"], id: \.self) { Text($0) }
                Text("a").bold() + Text("b")
                Text("\(price, specifier: "%.2f")")
                Text(Date(), style: .time)
                ContentUnavailableView("Empty", systemImage: "tray")
            }
            .navigationTitle("T")
            .searchable(text: $query)
            .toolbar { ToolbarItem(placement: .topBarTrailing) { Button("Add") { n += 1 } } }
            .onChange(of: n) { old, new in delta = new - old }
        }
    }
}
"#,
        );
        assert!(tsx.contains("setTodos(todos.map((__el: any, __i: number) => __i === (__idx) ? {...__el, done: e.target.checked} : __el))"), "{tsx}");
        assert!(tsx.contains(">Todos</span>") && tsx.contains(">End</span>"), "{tsx}");
        assert!(tsx.contains("['x', 'y'].map((__p0: any"), "{tsx}");
        assert!(tsx.contains("<span style={{fontWeight: '700'}}>a</span>"), "{tsx}");
        assert!(tsx.contains("Number(price).toFixed(2)"), "{tsx}");
        assert!(tsx.contains("formatDateTime(Date.now(), 'time')"), "{tsx}");
        assert!(tsx.contains("<Input type=\"search\""), "{tsx}");
        assert!(tsx.contains(">Add</Button>"), "{tsx}");
        assert!(tsx.contains("if (ocPrev0 === n) return;"), "{tsx}");
        assert!(tsx.contains("setDelta((n - ocPrev0))"), "{tsx}");
        assert!(!tsx.contains("<ContentUnavailableView"), "{tsx}");
    }

    #[test]
    fn format_float_keeps_precision_and_non_finite_values() {
        use crate::expr::format_float;
        assert_eq!(format_float(3.14159), "3.14159");
        assert_eq!(format_float(2.0), "2");
        assert_eq!(format_float(0.1 + 0.2), "0.3");
        assert_eq!(format_float(f64::INFINITY), "Infinity");
        assert_eq!(format_float(f64::NEG_INFINITY), "-Infinity");
        assert_eq!(format_float(f64::NAN), "NaN");
    }

    #[test]
    fn canonicalizes_computed_routes_and_lowers_prop_backgrounds_and_hover() {
        let src = r#"
import SwiftUI

struct Lesson: Identifiable { let id: String; let route: String }

let lessons: [Lesson] = [Lesson(id: "01", route: "01_first"), Lesson(id: "02", route: "02_second")]

struct Tile<Content: View>: View {
    var backgroundColor: String = AetherTheme.colors.surface
    @ViewBuilder let content: () -> Content
    var body: some View {
        VStack { content() }.background(backgroundColor)
    }
}

struct Hub: View {
    @Environment(\.aetherRouter) private var router
    var body: some View {
        VStack {
            Tile { Text("intro") }
            ForEach(lessons) { lesson in
                Text(lesson.id)
                    .hoverEffect(.lift)
                    .onTapGesture { router.push(lesson.route) }
            }
        }
    }
}
"#;
        let dir = std::env::temp_dir().join(format!("swc_nav_{}", std::process::id()));
        let file = dir.join("swiftui").join("00_hub.swift");
        let opts = SwiftCompileOptions {
            profile: SwiftCompilerProfile::Strict,
            resolve_dir: Some(dir.clone()),
            ..Default::default()
        };
        let mut sink = SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(src, &file, &opts, &mut sink).unwrap().tsx_source;
        assert!(tsx.contains("backgroundColor: backgroundColor"), "{tsx}");
        assert!(tsx.contains("hoverStyle: {transform: 'translateY(-2px)'"), "{tsx}");
        let mut sink = SwiftDiagnosticSink::new();
        let bytes = compile_swift_str(src, &file, &opts, &mut sink)
            .unwrap_or_else(|e| panic!("must compile: {e:?}"));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/swiftui/01_first"), "relative route not canonicalized");
        assert!(text.contains("/swiftui/02_second"), "relative route not canonicalized");
    }

    #[test]
    fn lowers_idiomatic_swiftui_avplayer_focus_state_format_style_and_projected_handles() {
        let src = r#"
import AVKit
import SwiftUI

@Screen(title: "Idiomatic Synonyms")
struct IdiomaticScreen: View {
    @State private var query = ""
    @FocusState private var isQueryFocused: Bool
    @AetherEntity("product", id: "item_1") private var product: [String: String]
    @AetherEntitySet("catalog", fetchUrl: "/api/catalog", entityType: "product") private var items: [[String: String]]

    var body: some View {
        VStack(spacing: 12) {
            TextField("Search", text: $query)
                .focused($isQueryFocused)
            Button("Focus & Sync") {
                isQueryFocused = true
                $product.update(["price": "$49.00"], rollbackId: "r1")
                $items.reload(force: true)
                UIImpactFeedbackGenerator(style: .medium).impactOccurred()
                UINotificationFeedbackGenerator().notificationOccurred(.success)
            }
            VideoPlayer(player: AVPlayer(url: URL(string: "https://example.com/clip.mp4")!))
            WebView(html: "<p>Hello</p>")
            Text(1234567.891.formatted(.number))
            Text(1234567.formatted(.number.notation(.compactName)))
            Text(Date(timeIntervalSince1970: 1767225600).formatted(date: .long, time: .omitted))
            Text(Duration.days(-1).formatted(.relative(presentation: .named)))
            Text(["Ada", "Grace", "Linus"].formatted(.list(type: .and)))
        }
        .padding(16)
        .background(.surface, in: RoundedRectangle(cornerRadius: 12))
    }
}
"#;
        let opts =
            SwiftCompileOptions { profile: SwiftCompilerProfile::Strict, ..Default::default() };
        let mut sink = SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(src, Path::new("idiomatic.swift"), &opts, &mut sink)
            .unwrap()
            .tsx_source;
        assert!(sink.is_empty(), "diagnostics: {}", sink.to_text());
        assert!(tsx.contains("id=\"focus_isQueryFocused\""), "{tsx}");
        assert!(tsx.contains("Aether.focus('focus_isQueryFocused')"), "{tsx}");
        assert!(tsx.contains("updateProduct({price: '$49.00'}, {rollbackId: 'r1'})"), "{tsx}");
        assert!(tsx.contains("Aether.fetchResource('catalog', {force: true})"), "{tsx}");
        assert!(tsx.contains("Aether.haptic('medium')"), "{tsx}");
        assert!(tsx.contains("Aether.haptic('success')"), "{tsx}");
        assert!(
            tsx.contains("<video src=\"https://example.com/clip.mp4\" controls={true} />"),
            "{tsx}"
        );
        assert!(tsx.contains("<iframe srcDoc={'<p>Hello</p>'} />"), "{tsx}");
        assert!(tsx.contains("formatNumber(1234567.891)"), "{tsx}");
        assert!(tsx.contains("formatNumber(1234567, 'compact')"), "{tsx}");
        assert!(tsx.contains("formatDateTime(1767225600000, 'long')"), "{tsx}");
        assert!(tsx.contains("formatRelativeTime(-1, 'day', {numeric: 'auto'})"), "{tsx}");
        assert!(tsx.contains("formatList(['Ada', 'Grace', 'Linus'])"), "{tsx}");
        assert!(
            tsx.contains(
                "backgroundColor: 'var(--color-surface)', borderRadius: 12, overflow: 'hidden'"
            ),
            "{tsx}"
        );
    }

    #[test]
    fn lowers_enum_focus_state_sensory_feedback_uikit_import_and_format_style_chains() {
        let src = r#"
import SwiftUI
import UIKit

enum LoginField {
    case email
    case password
}

struct MetricRow: Identifiable {
    let id: String
    let region: String
}

@Screen(title: "Edge Cases")
struct EdgeCasesScreen: View {
    @State private var email = ""
    @State private var password = ""
    @State private var submitCount = 0
    @FocusState private var focusedField: LoginField?
    let rows = [MetricRow(id: "r1", region: "NA")]

    var body: some View {
        let launchDate = Date(timeIntervalSince1970: 1767225600)
        VStack(spacing: 12) {
            TextField("Email", text: $email)
                .focused($focusedField, equals: .email)
            SecureField("Password", text: $password)
                .focused($focusedField, equals: .password)
            Button("Next") {
                focusedField = .password
                UIPasteboard.general.string = email
            }
            Button("Done") {
                focusedField = nil
                submitCount += 1
            }
            AsyncImage(url: URL(string: "https://example.com/hero.jpg")!) { image in
                image.resizable().scaledToFill()
            } placeholder: {
                ProgressView("Loading...")
            }
            ProgressView("Loading...")
            Text(Date().formatted(date: .abbreviated, time: .omitted))
            Text(Date.now.formatted(date: .omitted, time: .shortened))
            Text(launchDate.formatted(.dateTime))
            Text(49.5.formatted(.currency(code: "EUR").precision(.fractionLength(2))))
            Text(0.42.formatted(.percent.precision(.fractionLength(1))))
            Table(rows) {
                TableColumn("Region", value: \.region)
                    .width(120)
            }
        }
        .sensoryFeedback(.impact(weight: .heavy), trigger: submitCount)
    }
}
"#;
        let opts =
            SwiftCompileOptions { profile: SwiftCompilerProfile::Strict, ..Default::default() };
        let mut sink = SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(src, Path::new("edge_cases.swift"), &opts, &mut sink)
            .unwrap()
            .tsx_source;
        assert!(sink.is_empty(), "diagnostics: {}", sink.to_text());
        assert!(tsx.contains("id=\"focus_focusedField_email\""), "{tsx}");
        assert!(tsx.contains("id=\"focus_focusedField_password\""), "{tsx}");
        assert!(tsx.contains("Aether.focus('focus_focusedField_password')"), "{tsx}");
        assert!(tsx.contains("Aether.blur('focus_focusedField_email')"), "{tsx}");
        assert!(tsx.contains("Aether.clipboard.writeText(email)"), "{tsx}");
        assert!(
            tsx.contains(
                "<img src=\"https://example.com/hero.jpg\" style={{objectFit: 'cover'}} />"
            ),
            "{tsx}"
        );
        assert!(tsx.contains("<ActivityIndicator />"), "{tsx}");
        assert!(tsx.contains("formatDateTime(Date.now(), 'abbreviated')"), "{tsx}");
        assert!(tsx.contains("formatDateTime(Date.now(), 'shortened')"), "{tsx}");
        assert!(tsx.contains("const launchDate = 1767225600000;"), "{tsx}");
        assert!(tsx.contains("formatDateTime(launchDate)"), "{tsx}");
        assert!(tsx.contains("formatNumber(49.5, 'currency:EUR')"), "{tsx}");
        assert!(tsx.contains("formatNumber(0.42, 'percent')"), "{tsx}");
        assert!(tsx.contains("<th>Region</th>"), "{tsx}");
        assert!(
            tsx.contains(
                "useEffect(() => { if (ocPrev0 === submitCount) return; setOcPrev0(submitCount); Aether.haptic('heavy'); }, [submitCount]);"
            ),
            "{tsx}"
        );
    }

    #[test]
    fn lowers_custom_button_labels_greedy_shapes_positioned_views_and_dynamic_icons() {
        let tsx = tsx_and_compile(
            r##"
import SwiftUI

struct QuizCard: View {
    @State private var selectedIndex: Int? = nil
    @State private var isPositive = true

    func optionBg(for idx: Int) -> Color {
        selectedIndex == idx ? Color(hex: "#0A84FF") : Color(hex: "#2C2C2E")
    }

    var body: some View {
        let cardW: CGFloat = 368
        ZStack {
            ZStack {
                RoundedRectangle(cornerRadius: 12)
                    .fill(Color(hex: "#1C1C1E"))
                Text("Prompt")
                    .foregroundColor(.white)
            }
            .frame(width: cardW, height: 76)
            .position(x: 195, y: 120)

            Button(action: { selectedIndex = 0 }) {
                HStack {
                    Image(systemName: isPositive ? "arrow.up.right" : "arrow.down.right")
                    Label("45m", systemImage: "clock")
                        .font(.system(size: 12, weight: .medium))
                }
                .frame(width: 368, height: 48)
                .background(optionBg(for: 0))
                .cornerRadius(10)
            }
            .position(x: 195, y: 220)

            Button(action: { selectedIndex = nil }) {
                Text("Restart")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundColor(.white)
                    .frame(width: 130, height: 46)
                    .background(Color(hex: "#0A84FF"))
                    .cornerRadius(23)
            }
            .position(x: 195, y: 315)
        }
        .frame(width: 390, height: 420)
    }
}
"##,
        );
        assert!(tsx.contains("const cardW = 368;"), "{tsx}");
        assert!(tsx.contains("width: '100%', height: '100%'"), "{tsx}");
        assert!(tsx.contains("<Box onClick="), "{tsx}");
        assert!(tsx.contains("role=\"button\""), "{tsx}");
        assert!(tsx.contains("(isPositive ? 'open_in_new' : 'arrow_down')"), "{tsx}");
        assert!(tsx.contains("<Icon name=\"schedule\" size={12} />"), "{tsx}");
        assert!(tsx.contains("backgroundColor: optionBg(0)"), "{tsx}");
        assert!(tsx.contains(">Restart</Button>"), "{tsx}");
    }

    #[test]
    fn lowers_uninitialized_let_switch_in_filter_closure_over_static_logs() {
        let swift_src = r##"
import SwiftUI

struct LogItem: Identifiable {
    let id: String
    let level: String
    let message: String
}

struct LogExplorerView: View {
    @State private var selectedFilter: String = "All"
    @State private var searchQuery: String = ""

    let allLogs: [LogItem] = [
        LogItem(id: "1", level: "ERROR", message: "Connection refused"),
        LogItem(id: "2", level: "WARN", message: "High latency"),
    ]

    var filteredLogs: [LogItem] {
        allLogs.filter { log in
            let levelMatch: Bool
            switch selectedFilter {
            case "All":
                levelMatch = true
            case "Errors":
                levelMatch = log.level == "ERROR"
            case "Warnings":
                levelMatch = log.level == "WARN"
            default:
                levelMatch = true
            }
            let searchMatch = searchQuery.isEmpty || log.message.localizedCaseInsensitiveContains(searchQuery)
            return levelMatch && searchMatch
        }
    }

    var body: some View {
        VStack {
            ForEach(filteredLogs) { log in
                HStack {
                    Text(log.level)
                    Text(log.message)
                }
            }
        }
    }
}
"##;
        let opts =
            SwiftCompileOptions { profile: SwiftCompilerProfile::Strict, ..Default::default() };
        let mut sink = SwiftDiagnosticSink::new();
        let bytes =
            compile_swift_str(swift_src, Path::new("LogExplorerView.swift"), &opts, &mut sink)
                .unwrap_or_else(|e| panic!("{e}: {:?}", sink.diagnostics()));
        assert!(sink.is_empty(), "unexpected diagnostics: {}", sink.to_text());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert_eq!(screen.root().children().len(), 2);
    }

    /// `.frame(width:height:alignment:)` on a stack places its content the way SwiftUI's frame
    /// does: the main axis takes the vertical part of the alignment on a `VStack` and the
    /// horizontal part on an `HStack`, and with no alignment a larger frame centers the content.
    #[test]
    fn frame_alignment_on_stacks_follows_the_stack_axis() {
        let style_of = |modifier: &str, stack: &str| {
            let tsx = tsx_and_compile(&format!(
                r#"
import SwiftUI

struct Framed: View {{
    var body: some View {{
        {stack} {{
            Text("TOP")
            Color.red.frame(width: 40, height: 40)
        }}
        {modifier}
    }}
}}
"#
            ));
            let start = tsx.find(&format!("<{stack}")).expect("stack element");
            tsx[start..start + tsx[start..].find('>').unwrap()].to_string()
        };
        let top = style_of(".frame(width: 200, height: 200, alignment: .top)", "VStack");
        assert!(top.contains("justifyContent: 'flex-start'"), "{top}");
        assert!(top.contains("alignItems: 'center'"), "{top}");
        let leading = style_of(".frame(width: 200, height: 200, alignment: .leading)", "VStack");
        assert!(leading.contains("justifyContent: 'center'"), "{leading}");
        assert!(leading.contains("alignItems: 'flex-start'"), "{leading}");
        let centered = style_of(".frame(width: 200, height: 200)", "VStack");
        assert!(centered.contains("justifyContent: 'center'"), "{centered}");
        let trailing =
            style_of(".frame(width: 200, height: 60, alignment: .bottomTrailing)", "HStack");
        assert!(trailing.contains("justifyContent: 'flex-end'"), "{trailing}");
        assert!(trailing.contains("alignItems: 'flex-end'"), "{trailing}");
    }

    #[test]
    fn fixed_frame_on_text_defaults_to_centered_flex() {
        let tsx = tsx_and_compile(
            r#"
import SwiftUI

struct Badge: View {
    var body: some View {
        Text("A")
            .frame(width: 40, height: 40)
    }
}
"#,
        );
        let start = tsx.find("<span").expect("text element");
        let tag = &tsx[start..start + tsx[start..].find('>').unwrap()];
        assert!(tag.contains("display: 'flex'"), "{tag}");
        assert!(tag.contains("justifyContent: 'center'"), "{tag}");
        assert!(tag.contains("alignItems: 'center'"), "{tag}");
        assert!(tag.contains("textAlign: 'center'"), "{tag}");
    }

    #[test]
    fn path_and_custom_shape_fill_proposed_parent_frame_without_overflowing() {
        let tsx = tsx_and_compile(
            r##"
import SwiftUI

struct Diamond: Shape {
    func path(in rect: CGRect) -> Path {
        var p = Path()
        p.move(to: CGPoint(x: rect.midX, y: rect.minY))
        p.addLine(to: CGPoint(x: rect.maxX, y: rect.midY))
        p.addLine(to: CGPoint(x: rect.midX, y: rect.maxY))
        p.addLine(to: CGPoint(x: rect.minX, y: rect.midY))
        p.closeSubpath()
        return p
    }
}

struct SubMark: View {
    let itemColor: Color
    var body: some View {
        Diamond()
            .fill(itemColor)
            .frame(width: 12, height: 12)
    }
}

struct BadgeMark: View {
    @State private var active = false
    var body: some View {
        let dynamicTint = active ? Color.orange : Color.green
        HStack(spacing: 8) {
            ZStack {
                Path { p in
                    p.move(to: CGPoint(x: 9, y: 1))
                    p.addLine(to: CGPoint(x: 1, y: 15))
                    p.addLine(to: CGPoint(x: 17, y: 15))
                    p.closeSubpath()
                }
                .fill(Color(red: 0.1, green: 0.2, blue: 0.3))
            }
            .frame(width: 18, height: 16)

            Diamond()
                .fill(Color.blue)
                .frame(width: 40, height: 30)

            ZStack {
                Diamond()
                    .foregroundColor(dynamicTint)
            }
            .frame(width: 24, height: 24)

            SubMark(itemColor: Color.purple)
        }
    }
}
"##,
        );
        assert!(
            !tsx.contains("width={200}") && !tsx.contains("height={100}"),
            "un-framed Path or Shape must not force a 200x100 layout box:\n{tsx}"
        );
        assert!(
            tsx.contains("width: '100%', height: '100%'"),
            "un-framed Path and Shape fill their proposed parent container:\n{tsx}"
        );
        assert!(
            tsx.contains("d=\"M 20 0 L 40 15 L 20 30 L 0 15 Z\""),
            "framed Shape evaluates path(in:) against its explicit 40x30 frame:\n{tsx}"
        );
        assert!(
            tsx.contains("preserveAspectRatio=\"none\""),
            "un-framed custom Shape stretches its viewBox to the parent frame:\n{tsx}"
        );
        assert!(
            tsx.contains("fill={(active ?") && tsx.contains("fill={itemColor}"),
            "dynamic and prop color expressions on Path/Shape must be bound as JSX expressions:\n{tsx}"
        );
    }

    #[test]
    fn inline_text_badges_lower_to_padded_pills() {
        // SwiftUI has no badge view, so a one-off badge is a padded `Text` on a capsule: the
        // spellings developers and LLMs use all lower to a content-sized pill.
        let tsx = tsx_and_compile(
            r#"
import SwiftUI

struct BadgeScreen: View {
  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      // 1. The common one-liner.
      Text("New")
        .font(.caption.bold())
        .padding(.horizontal, 8)
        .padding(.vertical, 2)
        .background(.blue, in: Capsule())
        .foregroundStyle(.white)
      // 2. background(Capsule().fill(...)).
      Text("Beta")
        .font(.caption2)
        .fontWeight(.semibold)
        .padding(.horizontal, 6)
        .padding(.vertical, 2)
        .foregroundColor(.white)
        .background(Capsule().fill(Color.red))
      // 3. Outline pill via overlay stroke.
      Text("Draft")
        .font(.caption)
        .padding(.horizontal, 8)
        .padding(.vertical, 2)
        .overlay(Capsule().stroke(Color.gray, lineWidth: 1))
      // 4. Clip shape.
      Text("3")
        .font(.caption2.monospacedDigit())
        .padding(4)
        .background(Color.accentColor)
        .clipShape(Capsule())
        .foregroundStyle(.white)
      // 5. Rounded rectangle tag with tint.
      Text("Sale")
        .font(.caption.weight(.medium))
        .padding(.horizontal, 6)
        .padding(.vertical, 3)
        .background(Color.green.opacity(0.15), in: RoundedRectangle(cornerRadius: 4))
        .foregroundStyle(.green)
    }
  }
}
"#,
        );
        let line = |needle: &str| {
            tsx.lines().find(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle}: {tsx}"))
        };
        let new = line(">New<");
        for part in [
            "paddingLeft: 8",
            "paddingTop: 2",
            "backgroundColor: '#3b82f6'",
            "borderRadius: 9999",
            "color: '#ffffff'",
        ] {
            assert!(new.contains(part), "{part}: {new}");
        }
        let beta = line(">Beta<");
        assert!(
            beta.contains("backgroundColor: '#ef4444'") && beta.contains("borderRadius: 9999"),
            "{beta}"
        );
        let draft = line(">Draft<");
        assert!(
            draft.contains("borderWidth: 1") && draft.contains("borderRadius: 9999"),
            "{draft}"
        );
        // `.monospacedDigit()` keeps the font and makes the digits fixed-width.
        let count = line(">3<");
        assert!(count.contains("fontVariantNumeric: 'tabular-nums'"), "{count}");
        assert!(!count.contains("monospace"), "{count}");
        assert!(line(">Sale<").contains("borderRadius: 4"), "{tsx}");
    }

    #[test]
    fn semantic_font_presets_lower_to_components_classes_while_numeric_fonts_stay_inline() {
        let tsx = tsx_and_compile(
            r#"
import SwiftUI

struct TypographyView: View {
    var body: some View {
        VStack {
            Text("Title").font(.title2).accessibilityHeading(.h2)
            Text("Chained").font(.headline.bold())
            Text("Explicit").font(.system(size: 20, weight: .semibold))
        }
    }
}
"#,
        );
        assert!(
            tsx.contains(r#"<h2 className="ae-font-title2" style={{margin: 0}}>Title</h2>"#),
            "expected .font(.title2) to lower to .ae-font-title2 class without inline fontSize:\n{tsx}"
        );
        assert!(
            tsx.contains(r#"<span className="ae-font-headline" style={{fontWeight: '700'}}>Chained</span>"#),
            "expected .font(.headline.bold()) to pair .ae-font-headline with inline fontWeight override:\n{tsx}"
        );
        assert!(
            tsx.contains(r#"<span style={{fontSize: 20, fontWeight: '600'}}>Explicit</span>"#),
            "expected .font(.system(size: 20, weight: .semibold)) to keep inline styles:\n{tsx}"
        );
    }

    #[test]
    fn test_struct_description_and_count_fields_not_clobbered() {
        let tsx = tsx_and_compile(
            r#"
import SwiftUI

struct TutorialItem: Identifiable {
    let id: Int
    let title: String
    let description: String
    let count: Int
}

struct CurriculumView: View {
    let items: [TutorialItem] = [
        TutorialItem(id: 1, title: "Hub", description: "Explore modules", count: 5)
    ]

    var body: some View {
        VStack {
            ForEach(items) { item in
                Text(item.description)
                Text("\(item.count) lessons")
            }
            Text(42.description)
        }
    }
}
"#,
        );
        assert!(
            tsx.contains("item.description") && !tsx.contains("String(item)"),
            "struct field .description must not be lowered to String(item):\n{tsx}"
        );
        assert!(
            tsx.contains("(item?.count ?? item.length)"),
            "struct field .count must prefer the .count property before falling back to .length:\n{tsx}"
        );
        assert!(
            tsx.contains("String(42)"),
            "primitive .description must still lower to String(42):\n{tsx}"
        );
    }

    /// iOS 26 WebKit: `WebView(page)` shows what `.onAppear { page.load(html:) }` loads, as
    /// `<iframe srcDoc>`; the page handle is not screen state and the load is not an effect.
    #[test]
    fn web_page_html_load_lowers_to_iframe_src_doc() {
        let tsx = compile_ok(
            r#"
import SwiftUI
import WebKit
struct Component: View {
    @State private var page = WebPage()
    var body: some View {
        WebView(page)
            .frame(height: 120)
            .onAppear {
                page.load(html: "<p>Hello</p>")
            }
    }
}
"#,
        );
        assert!(tsx.contains("<iframe srcDoc={'<p>Hello</p>'}"), "{tsx}");
        assert!(!tsx.contains("useState"), "WebPage is not state:\n{tsx}");
        assert!(!tsx.contains("useEffect"), "the load is the frame's content:\n{tsx}");
        assert!(!tsx.contains("page.load"), "{tsx}");
    }

    /// `page.load(URLRequest(url:))` in a `.task` -> `<iframe src>`; other statements in the
    /// closure still run as an effect.
    #[test]
    fn web_page_url_load_lowers_to_iframe_src_and_keeps_other_statements() {
        let tsx = compile_ok(
            r#"
import SwiftUI
import WebKit
struct Component: View {
    @State private var page = WebPage()
    @State private var loads = 0
    var body: some View {
        WebView(page)
            .task {
                page.load(URLRequest(url: URL(string: "https://example.com")!))
                loads += 1
            }
    }
}
"#,
        );
        assert!(tsx.contains("<iframe src=\"https://example.com\""), "{tsx}");
        assert!(tsx.contains("useEffect"), "`loads += 1` is still an effect:\n{tsx}");
        assert!(!tsx.contains("page.load"), "{tsx}");
    }

    /// Stock `AsyncImage(url: URL(string:)) { image in ... } placeholder: { ... }`: the content
    /// closure's modifiers style the image, and `.accessibilityLabel` is its `alt`, after `src`.
    #[test]
    fn stock_async_image_takes_alt_from_accessibility_label() {
        let tsx = compile_ok(
            r#"
import SwiftUI
struct Component: View {
    var body: some View {
        AsyncImage(url: URL(string: "/hero.png")) { image in
            image.resizable().scaledToFill()
        } placeholder: {
            Color.clear
        }
        .accessibilityLabel("Hero")
        .frame(height: 120)
    }
}
"#,
        );
        assert!(tsx.contains("<img src=\"/hero.png\" alt=\"Hero\""), "{tsx}");
        assert!(tsx.contains("objectFit: 'cover'"), "{tsx}");
    }

    /// A property wrapper argument can't read other properties in Swift, so a state-dependent
    /// entity id is a key path; a computed property's expression is inlined into the hook.
    #[test]
    fn entity_id_key_path_resolves_to_the_named_property() {
        let tsx = compile_ok(
            r#"
import SwiftUI
struct ProductScreen: View {
    @State private var selectedId = ""
    @AetherEntity("product", id: \ProductScreen.productId) private var product
    @AetherEntity("product", id: \ProductScreen.selectedId) private var raw
    var productId: String { selectedId.isEmpty ? "item_1" : selectedId }
    var body: some View {
        Text(product?.title ?? raw?.title ?? "")
    }
}
"#,
        );
        assert!(tsx.contains("useEntity('product', (selectedId || 'item_1'))"), "{tsx}");
        assert!(tsx.contains("useEntity('product', selectedId)"), "{tsx}");
    }

    /// `String(localized:values:)` passes named ICU arguments; `count:` stays the plural count.
    #[test]
    fn localized_values_dictionary_becomes_named_message_arguments() {
        let tsx = compile_ok(
            r#"
import SwiftUI
struct Component: View {
    @State private var n = 2
    var body: some View {
        VStack {
            Text(String(localized: "greeting", values: ["name": "Ada", "place": n]))
            Text(String(localized: "items", count: n, values: ["ordinal": true]))
        }
    }
}
"#,
        );
        assert!(tsx.contains("t('greeting', {name: 'Ada', place: n})"), "{tsx}");
        assert!(tsx.contains("t('items', {count: n, ordinal: true})"), "{tsx}");
    }

    /// Stock `Calendar.current.date(byAdding:value:to: .now)!.formatted(.relative(...))` is a
    /// relative time, like `Duration.days(-1)`.
    #[test]
    fn calendar_offset_from_now_formats_as_relative_time() {
        let tsx = compile_ok(
            r#"
import SwiftUI
struct Component: View {
    var body: some View {
        VStack {
            Text(Calendar.current.date(byAdding: .day, value: -1, to: .now)!.formatted(.relative(presentation: .named)))
            Text(Calendar.current.date(byAdding: .hour, value: 3, to: Date())!.formatted(.relative(presentation: .numeric)))
        }
    }
}
"#,
        );
        assert!(tsx.contains("formatRelativeTime(-1, 'day', {numeric: 'auto'})"), "{tsx}");
        assert!(tsx.contains("formatRelativeTime(3, 'hour')"), "{tsx}");
    }

    /// Aether's renamed views lower like the forms they replace: `ScriptCanvas` to `<canvas>`,
    /// `DataTable` / `DataTableRow` to `<table>` / `<tr>`, `Svg*` children to SVG elements.
    #[test]
    fn renamed_aether_views_lower_to_their_elements() {
        let tsx = compile_ok(
            r##"
import SwiftUI
struct Component: View {
    var body: some View {
        VStack {
            ScriptCanvas(width: 300, height: 120, animate: true, onDraw: "(ctx, frame) => { ctx.clearRect(0, 0, 1, 1); }")
            Svg(viewBox: "0 0 300 80") {
                SvgCircle(cx: 150, cy: 40, r: 8, fill: "#3b82f6") {
                    SvgAnimate(attributeName: "r", values: "8;22;8", dur: "1.5s", repeatCount: "indefinite")
                }
            }
            DataTable {
                TableBody {
                    DataTableRow {
                        TableHeader("us", scope: "row")
                        TableCell("99%")
                    }
                }
            }
        }
    }
}
"##,
        );
        assert!(tsx.contains("<canvas"), "{tsx}");
        assert!(tsx.contains("<circle cx={150}"), "{tsx}");
        assert!(tsx.contains("<animate attributeName=\"r\""), "{tsx}");
        assert!(
            tsx.contains("<table") && tsx.contains("<tr") && tsx.contains("<td>99%</td>"),
            "{tsx}"
        );
    }

    #[test]
    fn lowers_auth_notifications_media_session_lottie_and_timer_actions() {
        let tsx = compile_ok(
            r#"
import SwiftUI

@Screen(title: "Docs", lang: "es", dir: "ltr", revalidateSeconds: 60, channels: ["live"])
struct DocsScreen: View {
    @Environment(\.aetherAuth) private var auth
    @Environment(\.aetherNotifications) private var notifications
    @State private var status = ""
    let player = useVideo("watch")

    var body: some View {
        VStack {
            Text(auth.account.displayName)
            Text(notifications.permission)
            Video(
                id: "watch",
                url: "https://example.com/v.mp4",
                mediaSession: MediaSession(title: "Clip", artist: "Aether"),
                background: .audio,
                pip: .auto,
                remotePlayback: true
            )
            .onNextTrack { status = "next" }
            Lottie(url: "/anim.json") { Text("Fallback") }
            Button("Save") {
                Aether.delayed(500) { status = "saved" }
                player.enterPip()
            }
        }
        .onNotification { event in
            status = event.title
        }
    }
}
"#,
        );
        assert!(tsx.contains("useAuth()"), "{tsx}");
        assert!(tsx.contains("useNotifications()"), "{tsx}");
        assert!(tsx.contains("revalidateSeconds: 60"), "{tsx}");
        assert!(tsx.contains("channels: ['live']"), "{tsx}");
        assert!(tsx.contains("mediaSession={{ title: 'Clip', artist: 'Aether' }}"), "{tsx}");
        assert!(tsx.contains("<Lottie"), "{tsx}");
        // The trailing closure is `fallback` (native views take no children).
        assert!(tsx.contains("fallback={"), "{tsx}");
        assert!(!tsx.contains("</Lottie>"), "{tsx}");
        assert!(tsx.contains("Aether.delayed(500"), "{tsx}");
        assert!(tsx.contains("onNotification="), "{tsx}");
    }

    /// Camera commands on every node of `bytes`.
    fn scan_commands(src: &str) -> Vec<layout_rust_proto::Command> {
        let opts =
            SwiftCompileOptions { profile: SwiftCompilerProfile::Strict, ..Default::default() };
        let mut sink = SwiftDiagnosticSink::new();
        let bytes = compile_swift_str(src, Path::new("Scan.swift"), &opts, &mut sink)
            .unwrap_or_else(|e| panic!("must compile: {e:?} {}", sink.to_text()));
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        fn walk(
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
                walk(child, out);
            }
        }
        let mut out = Vec::new();
        walk(screen.root(), &mut out);
        out
    }

    /// A sheet presenting only `CodeScannerView` is the one-shot system scan: setting its
    /// `isPresented:` state lowers to one typed `SCAN_QR` command whose `on_success` runs the
    /// `.success` arm (`scan.string` is the payload) and whose `on_error` runs the `.failure`
    /// arms, never on a dismissal.
    #[test]
    fn code_scanner_view_sheet_lowers_to_one_shot_scan() {
        let src = r#"
import SwiftUI
import CodeScanner

struct Scan: View {
    @State private var isScanning = false
    @State private var scanned = ""
    @State private var showCameraFallback = false
    @State private var denied = false

    var body: some View {
        VStack {
            Button("Scan QR code") { isScanning = true }
            Text(scanned)
        }
        .sheet(isPresented: $isScanning) {
            CodeScannerView(codeTypes: [.qr], simulatedData: "https://example.com/welcome") { result in
                isScanning = false
                switch result {
                case .success(let scan):
                    scanned = scan.string
                case .failure(.permissionDenied):
                    denied = true
                case .failure:
                    showCameraFallback = true
                }
            }
        }
    }
}
"#;
        let tsx = tsx_and_compile(src);
        assert!(tsx.contains("Aether.camera.scanQrCode().then((scan: string) =>"), "{tsx}");
        assert!(tsx.contains("setScanned(scan)"), "{tsx}");
        assert!(tsx.contains("'PermissionDenied'"), "{tsx}");
        assert!(tsx.contains("!== 'Cancelled'"), "{tsx}");
        assert!(!tsx.contains("CodeScannerView"), "{tsx}");
        assert!(!tsx.contains("<BottomSheet"), "the system scanner replaces the sheet: {tsx}");
        let cmds = scan_commands(src);
        assert_eq!(cmds.len(), 1, "{cmds:?}");
        let cp = cmds[0].camera_params();
        assert_eq!(cp.action(), layout_rust_proto::camera_params::Action::ScanQr);
        assert!(!cp.on_success().is_empty() && !cp.on_error().is_empty(), "{cmds:?}");
    }

    /// The VisionKit `DataScannerViewController` wrapper presented in a sheet is the same scan:
    /// the coordinator's `parent.x = payload` writes become `on_success`, and the `else` of a
    /// `DataScannerViewController.isSupported && .isAvailable` check runs when no scanner exists.
    #[test]
    fn data_scanner_wrapper_sheet_lowers_to_one_shot_scan() {
        let src = r#"
import SwiftUI
import VisionKit

struct DataScannerView: UIViewControllerRepresentable {
    @Binding var scannedCode: String
    @Binding var isScanning: Bool

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let vc = DataScannerViewController(
            recognizedDataTypes: [.barcode(symbologies: [.qr])],
            qualityLevel: .balanced,
            recognizesMultipleItems: false,
            isHighFrameRateTrackingEnabled: true,
            isGuidanceEnabled: true,
            isHighlightingEnabled: true
        )
        vc.delegate = context.coordinator
        return vc
    }

    func updateUIViewController(_ vc: DataScannerViewController, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        let parent: DataScannerView
        init(parent: DataScannerView) { self.parent = parent }

        func dataScanner(_ scanner: DataScannerViewController, didAdd addedItems: [RecognizedItem], allItems: [RecognizedItem]) {
            if case .barcode(let barcode) = addedItems.first, let payload = barcode.payloadStringValue {
                parent.scannedCode = payload
                parent.isScanning = false
            }
        }
    }
}

struct Scan: View {
    @State private var isScanning = false
    @State private var code = ""
    @State private var message = ""

    var body: some View {
        VStack {
            Button("Scan") {
                if DataScannerViewController.isSupported && DataScannerViewController.isAvailable {
                    isScanning = true
                } else {
                    message = "Scanner unavailable"
                }
            }
            Text(code)
            Text(message)
        }
        .sheet(isPresented: $isScanning) {
            DataScannerView(scannedCode: $code, isScanning: $isScanning)
        }
    }
}
"#;
        let tsx = tsx_and_compile(src);
        assert!(tsx.contains("Aether.camera.scanQrCode().then((__aeScan: string) =>"), "{tsx}");
        assert!(tsx.contains("setCode(__aeScan)"), "{tsx}");
        assert!(tsx.contains("'CameraUnavailable'"), "{tsx}");
        assert!(tsx.contains("Scanner unavailable"), "{tsx}");
        assert!(!tsx.contains("DataScannerView"), "{tsx}");
        let cmds = scan_commands(src);
        assert_eq!(cmds.len(), 1, "{cmds:?}");
        assert!(!cmds[0].camera_params().on_success().is_empty(), "{cmds:?}");
    }

    /// A `CodeScannerView` in a layout is a live viewfinder running the success arm per code.
    #[test]
    fn code_scanner_view_in_layout_is_a_viewfinder() {
        let tsx = tsx_and_compile(
            r#"
import SwiftUI
import CodeScanner

struct Scan: View {
    @State private var scanned = ""

    var body: some View {
        VStack {
            CodeScannerView(codeTypes: [.qr], scanMode: .continuous) { result in
                if case .success(let scan) = result {
                    scanned = scan.string
                }
            }
            .frame(height: 240)
            Text(scanned)
        }
    }
}
"#,
        );
        assert!(tsx.contains("<CameraView"), "{tsx}");
        assert!(tsx.contains("onBarcodeScanned={(scan: any) =>"), "{tsx}");
        assert!(tsx.contains("setScanned(scan.data)"), "{tsx}");
    }
}
