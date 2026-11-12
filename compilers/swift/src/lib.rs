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
use crate::validate::validate_swift_file;
use crate::workspace::{SwiftWorkspace, VirtualTsxResolver};
use aether_compiler::{CompileOptions, DiagnosticSeverity, DiagnosticSink, Source, Trust};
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
        }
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
    validate_swift_file(&ast, &file_label, known_workspace_components, opts.scripting, sink);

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
    let lowered = transpile_swift_str_to_tsx(src, path, opts, sink)?;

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
        lowered.virtual_files,
        known_uris,
        path.parent().map(Path::to_path_buf),
    );
    let compile_res = aether_compiler::compile(
        Source::Text { text: &lowered.tsx_source, path: &lowered.virtual_tsx_path },
        &resolver,
        &jsx_opts,
        &mut jsx_sink,
    );

    let file_label = path.to_string_lossy().into_owned();
    for d in jsx_sink.diagnostics() {
        let code_static: Option<&'static str> = match d.code.as_str() {
            "AE1098" => Some("AE1098"),
            "AE1099" => Some("AE1099"),
            "AE1100" => Some("AE1100"),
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
                sink.report(
                    code,
                    sev,
                    file_label.clone(),
                    Span::new(d.span.line as usize, d.span.column as usize, 0, 1),
                    d.message.clone(),
                    d.suggested_fix.clone(),
                );
            }
        }
    }

    if opts.profile.should_abort(sink) {
        return Err(SwiftCompileError::Diagnostics(sink.diagnostics().to_vec()));
    }

    compile_res.map_err(|e| {
        SwiftCompileError::BackendError(describe_backend_errors(&jsx_sink, || {
            e.describe(&jsx_sink)
        }))
    })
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
/// for deterministic `aether_swift_migrate` (`swc --emit-tsx`) workflows.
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
    let ws = SwiftWorkspace::from_entry(path, &ast, opts.resolve_dir.as_deref());
    let known_components = ws.known_component_names();
    validate_swift_file(&ast, &file_label, &known_components, opts.scripting, sink);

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
}
