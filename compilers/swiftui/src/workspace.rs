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

//! Workspace symbol indexer and `VirtualTsxResolver` bridge for `aether_swift_compiler`.
//! Discovers sibling `.swift` custom `View` structs and `@ViewBuilder func` declarations
//! (`TutorialHeader.swift`, `lazy_feed_item.swift`, `components/*.swift`), CSS classes
//! from `global.css`, `extension View` helpers, and `@McpApp` `ui://` URIs without reading
//! any `.tsx` or `.jsx` files from disk.

use crate::ast::{
    Attribute, CallArg, ConditionItem, Expr, FuncDecl, Stmt, StructDecl, SwiftFile, TopDecl,
};
use crate::diag::SwiftDiagnosticSink;
use crate::parser::parse_swift_file;
use aether_compiler::{DiskFileResolver, FileResolver};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Indexed metadata for a workspace `.swift` directory (`src/swiftui/` or `src/`).
#[derive(Clone, Debug, Default)]
pub struct SwiftWorkspace {
    pub resolve_dir: Option<PathBuf>,
    /// Relative stylesheet path (`../styles/global.css` or `./styles/global.css`) if present.
    pub stylesheet_rel_path: Option<String>,
    /// Parsed helper/component `.swift` files keyed by relative path without `.swift`
    /// (e.g. `"TutorialHeader"`, `"lazy_feed_item"`, `"components/GreetingCard"`).
    pub modules: BTreeMap<String, SwiftFile>,
    /// Disk path and authored `.swift` source text for each entry in [`Self::modules`].
    pub module_sources: BTreeMap<String, (PathBuf, String)>,
    /// Maps exported custom `View` struct or `@ViewBuilder func` name -> module key in `modules`.
    pub symbol_to_module: BTreeMap<String, String>,
    /// Maps `camelCase` modifier method name -> `kebab-case` CSS class from `global.css`.
    pub css_modifier_classes: BTreeMap<String, String>,
    /// Maps `extension View { func foo(...) }` helper name -> `FuncDecl`.
    pub view_extensions: BTreeMap<String, FuncDecl>,
    /// Known `ui://` MCP App URIs discovered across the workspace.
    pub known_mcp_app_uris: BTreeSet<String>,
    /// App vector icon configuration (`icons` in `aether_app_config.json`).
    pub icons_config: aether_common::icons_config::IconsConfig,
}

impl SwiftWorkspace {
    pub fn from_entry(
        entry_path: &Path,
        entry_ast: &SwiftFile,
        resolve_dir: Option<&Path>,
    ) -> Self {
        let mut ws = Self { resolve_dir: resolve_dir.map(Path::to_path_buf), ..Default::default() };

        for decl in &entry_ast.declarations {
            if let TopDecl::Extension(ext) = decl {
                if matches!(ext.target_type.as_str(), "View" | "SwiftUI.View") {
                    for m in &ext.methods {
                        ws.view_extensions.insert(m.name.clone(), m.clone());
                    }
                }
            }
        }
        extract_mcp_app_uris_from_ast(entry_ast, &mut ws.known_mcp_app_uris);

        let Some(parent) = entry_path.parent() else {
            return ws;
        };

        // Detect `global.css` relative to `entry_path`
        let mut css_disk_path: Option<PathBuf> = None;
        if parent.join("../styles/global.css").is_file() {
            ws.stylesheet_rel_path = Some("../styles/global.css".to_string());
            css_disk_path = Some(parent.join("../styles/global.css"));
        } else if parent.join("styles/global.css").is_file() {
            ws.stylesheet_rel_path = Some("./styles/global.css".to_string());
            css_disk_path = Some(parent.join("styles/global.css"));
        }
        if css_disk_path.is_none() {
            if let Some(rdir) = resolve_dir {
                for cand in [
                    rdir.join("styles/global.css"),
                    rdir.join("src/styles/global.css"),
                    rdir.join("../styles/global.css"),
                ] {
                    if cand.is_file() {
                        css_disk_path = Some(cand);
                        if ws.stylesheet_rel_path.is_none() {
                            ws.stylesheet_rel_path = Some("../styles/global.css".to_string());
                        }
                        break;
                    }
                }
            }
        }
        // The animation utilities every app gets from `core/styles/aether-components.css`
        // (`.animatePulse()` -> `animate-pulse`), declared in `lib/AetherSwiftDSL.swift`.
        for cls in ["animate-pulse", "animate-spin", "animate-ping", "animate-bounce"] {
            ws.css_modifier_classes.insert(kebab_to_camel(cls), cls.to_string());
        }
        if let Some(css_path) = css_disk_path {
            if let Ok(css_src) = std::fs::read_to_string(&css_path) {
                for cls in extract_css_class_selectors(&css_src) {
                    let camel = kebab_to_camel(&cls);
                    if !camel.is_empty() {
                        ws.css_modifier_classes.insert(camel, cls);
                    }
                }
            }
        }

        // Collect candidate relative `.swift` module stems from referenced uppercase View calls
        let mut candidate_rel_stems: Vec<String> = Vec::new();
        let mut referenced_calls = HashSet::new();
        collect_referenced_calls_in_file(entry_ast, &mut referenced_calls);
        for call_name in &referenced_calls {
            if is_builtin_swiftui_call_name(call_name) {
                continue;
            }
            let pascal = uppercase_first(call_name);
            let snake = camel_to_snake(call_name);
            Self::push_unique(&mut candidate_rel_stems, call_name.clone());
            Self::push_unique(&mut candidate_rel_stems, pascal.clone());
            Self::push_unique(&mut candidate_rel_stems, snake.clone());
            Self::push_unique(&mut candidate_rel_stems, format!("components/{pascal}"));
            Self::push_unique(&mut candidate_rel_stems, format!("components/{snake}"));
        }

        // Swift gives same-module visibility across sibling `.swift` helper files (such as
        // `TutorialCard` declared inside `TutorialHeader.swift` or shared `extension View`
        // files). Index non-`@Screen` `.swift` helper files in `parent` and `parent/components`.
        for (subdir, prefix) in
            [(parent.to_path_buf(), ""), (parent.join("components"), "components/")]
        {
            if let Ok(entries) = std::fs::read_dir(&subdir) {
                let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
                paths.sort();
                for path in paths {
                    if path == entry_path
                        || path.extension().and_then(|e| e.to_str()) != Some("swift")
                    {
                        continue;
                    }
                    let Some(file_stem) = path.file_stem().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    if let Ok(raw) = std::fs::read_to_string(&path) {
                        if !raw.contains("@Screen") {
                            Self::push_unique(
                                &mut candidate_rel_stems,
                                format!("{prefix}{file_stem}"),
                            );
                        }
                    }
                }
            }
        }

        let mut uses_mcp_app = referenced_calls
            .iter()
            .any(|c| matches!(c.as_str(), "McpApp" | "mcpApp" | "useMcpApp"))
            || !ws.known_mcp_app_uris.is_empty();

        let mut idx = 0usize;
        while idx < candidate_rel_stems.len() {
            let stem = candidate_rel_stems[idx].clone();
            idx += 1;
            if ws.modules.contains_key(&stem) {
                continue;
            }
            let swift_path = parent.join(format!("{stem}.swift"));
            if swift_path == entry_path || !swift_path.is_file() {
                continue;
            }
            if let Ok(src) = std::fs::read_to_string(&swift_path) {
                let mut sink = SwiftDiagnosticSink::new();
                let parsed = parse_swift_file(&src, &format!("{stem}.swift"), &mut sink);
                for decl in &parsed.declarations {
                    match decl {
                        TopDecl::Struct(s) if s.is_view() => {
                            ws.symbol_to_module.insert(s.name.clone(), stem.clone());
                        }
                        TopDecl::Func(f) if f.is_view_builder() => {
                            ws.symbol_to_module.insert(f.name.clone(), stem.clone());
                        }
                        TopDecl::Extension(ext)
                            if matches!(ext.target_type.as_str(), "View" | "SwiftUI.View") =>
                        {
                            for m in &ext.methods {
                                ws.view_extensions.insert(m.name.clone(), m.clone());
                            }
                        }
                        _ => {}
                    }
                }
                let mut sub_calls = HashSet::new();
                collect_referenced_calls_in_file(&parsed, &mut sub_calls);
                if sub_calls.iter().any(|c| matches!(c.as_str(), "McpApp" | "mcpApp" | "useMcpApp"))
                {
                    uses_mcp_app = true;
                }
                for sc in sub_calls {
                    if is_builtin_swiftui_call_name(&sc) {
                        continue;
                    }
                    let p = uppercase_first(&sc);
                    let sn = camel_to_snake(&sc);
                    Self::push_unique(&mut candidate_rel_stems, p.clone());
                    Self::push_unique(&mut candidate_rel_stems, sn.clone());
                    Self::push_unique(&mut candidate_rel_stems, format!("components/{p}"));
                    Self::push_unique(&mut candidate_rel_stems, format!("components/{sn}"));
                }
                extract_mcp_app_uris_from_ast(&parsed, &mut ws.known_mcp_app_uris);
                ws.module_sources.insert(stem.clone(), (swift_path, src));
                ws.modules.insert(stem, parsed);
            }
        }

        if uses_mcp_app {
            scan_dir_for_mcp_app_uris(parent, &mut ws.known_mcp_app_uris);
            if let Some(rdir) = resolve_dir {
                if rdir != parent {
                    scan_dir_for_mcp_app_uris(rdir, &mut ws.known_mcp_app_uris);
                }
            }
        }

        ws
    }

    fn push_unique(vec: &mut Vec<String>, item: String) {
        if !item.is_empty() && !vec.contains(&item) {
            vec.push(item);
        }
    }

    pub fn known_component_names(&self) -> HashSet<String> {
        self.symbol_to_module.keys().cloned().collect()
    }

    pub fn find_view_struct(&self, name: &str) -> Option<(&str, &StructDecl)> {
        let mod_key = self.symbol_to_module.get(name)?;
        let ast = self.modules.get(mod_key)?;
        for decl in &ast.declarations {
            if let TopDecl::Struct(s) = decl {
                if s.name == name && s.is_view() {
                    return Some((mod_key.as_str(), s));
                }
            }
        }
        None
    }

    pub fn find_view_func(&self, name: &str) -> Option<(&str, &FuncDecl)> {
        let mod_key = self.symbol_to_module.get(name)?;
        let ast = self.modules.get(mod_key)?;
        for decl in &ast.declarations {
            if let TopDecl::Func(f) = decl {
                if f.name == name && f.is_view_builder() {
                    return Some((mod_key.as_str(), f));
                }
            }
        }
        None
    }
}

fn is_builtin_swiftui_call_name(name: &str) -> bool {
    crate::lower::tables::resolve_table_or_list_tag(name).is_some()
        // `Svg*` children of an `Svg` (`SvgCircle`, `SvgAnimate`, ...).
        || (name.len() > 3 && name.starts_with("Svg"))
        || matches!(
            name,
            "VStack"
                | "HStack"
                | "ZStack"
                | "LazyVStack"
                | "LazyHStack"
                | "LazyVGrid"
                | "LazyHGrid"
                | "Grid"
                | "GridRow"
                | "GridItem"
                | "ScrollView"
                | "ScrollViewReader"
                | "List"
                | "Form"
                | "Section"
                | "Group"
                | "GroupBox"
                | "DisclosureGroup"
                | "NavigationStack"
                | "NavigationView"
                | "NavigationLink"
                | "TabView"
                | "Spacer"
                | "Divider"
                | "FlowLayout"
                | "GeometryReader"
                | "EmptyView"
                | "AnyView"
                | "ForEach"
                | "TimelineView"
                | "Text"
                | "Label"
                | "Link"
                | "Button"
                | "TextField"
                | "SecureField"
                | "TextEditor"
                | "Toggle"
                | "Slider"
                | "Stepper"
                | "Picker"
                | "DatePicker"
                | "ProgressView"
                | "Gauge"
                | "Menu"
                | "LabeledContent"
                | "Circle"
                | "Ellipse"
                | "Rectangle"
                | "RoundedRectangle"
                | "UnevenRoundedRectangle"
                | "Capsule"
                | "Path"
                | "Canvas"
                | "ScriptCanvas"
                | "DataTable"
                | "DataTableRow"
                | "WebView"
                | "WebPage"
                | "URLRequest"
                | "Image"
                | "AsyncImage"
                | "VideoPlayer"
                | "Table"
                | "TableColumn"
                | "TableRow"
                | "Color"
                | "LinearGradient"
                | "RadialGradient"
                | "AngularGradient"
                | "Gradient"
                | "Font"
                | "EdgeInsets"
                | "CGSize"
                | "CGPoint"
                | "CGRect"
                | "CGFloat"
                | "StrokeStyle"
                | "String"
                | "Int"
                | "Double"
                | "Float"
                | "Bool"
                | "Array"
                | "Dictionary"
                | "Set"
                | "URL"
                | "UUID"
                | "Date"
                | "Box"
                | "Card"
                | "Badge"
                | "Chip"
                | "Avatar"
                | "Dialog"
                | "Drawer"
                | "SegmentedControl"
                | "Input"
                | "Select"
                | "Option"
                | "Switch"
                | "Checkbox"
                | "Radio"
                | "ActivityIndicator"
                | "Html"
                | "HTML"
                | "Iframe"
                | "Video"
                | "Audio"
                | "Icon"
                | "Svg"
                | "SVG"
                | "Animate"
                | "AetherTrans"
                | "AnimateTransform"
                | "ThreeLive"
                | "Lottie"
                | "MermaidLive"
                | "NativeMapView"
                | "Map"
                | "CameraView"
                | "LazyView"
                | "Suspense"
                | "ErrorBoundary"
        )
}

fn collect_referenced_calls_in_file(ast: &SwiftFile, out: &mut HashSet<String>) {
    for decl in &ast.declarations {
        match decl {
            TopDecl::Struct(s) => {
                for p in &s.properties {
                    if let Some(init) = &p.init {
                        collect_referenced_calls_in_expr(init, out);
                    }
                    if let Some(getter) = &p.getter {
                        for st in getter {
                            collect_referenced_calls_in_stmt(st, out);
                        }
                    }
                }
                for m in &s.methods {
                    for st in &m.body {
                        collect_referenced_calls_in_stmt(st, out);
                    }
                }
            }
            TopDecl::Func(f) => {
                for st in &f.body {
                    collect_referenced_calls_in_stmt(st, out);
                }
            }
            TopDecl::Extension(ext) => {
                for m in &ext.methods {
                    for st in &m.body {
                        collect_referenced_calls_in_stmt(st, out);
                    }
                }
            }
            TopDecl::Prop(p) => {
                if let Some(init) = &p.init {
                    collect_referenced_calls_in_expr(init, out);
                }
            }
            _ => {}
        }
    }
}

fn collect_referenced_calls_in_stmt(stmt: &Stmt, out: &mut HashSet<String>) {
    match stmt {
        Stmt::Prop(p) => {
            if let Some(init) = &p.init {
                collect_referenced_calls_in_expr(init, out);
            }
            if let Some(getter) = &p.getter {
                for st in getter {
                    collect_referenced_calls_in_stmt(st, out);
                }
            }
        }
        Stmt::LocalFunc(f) => {
            for st in &f.body {
                collect_referenced_calls_in_stmt(st, out);
            }
        }
        Stmt::Assign { target, value, .. } => {
            collect_referenced_calls_in_expr(target, out);
            collect_referenced_calls_in_expr(value, out);
        }
        Stmt::If { conditions, then_branch, else_branch, .. } => {
            for c in conditions {
                if let ConditionItem::Bool(e)
                | ConditionItem::Let { value: Some(e), .. }
                | ConditionItem::Case { value: e, .. } = c
                {
                    collect_referenced_calls_in_expr(e, out);
                }
            }
            for st in then_branch {
                collect_referenced_calls_in_stmt(st, out);
            }
            for st in else_branch {
                collect_referenced_calls_in_stmt(st, out);
            }
        }
        Stmt::Guard { conditions, else_branch, .. } => {
            for c in conditions {
                if let ConditionItem::Bool(e)
                | ConditionItem::Let { value: Some(e), .. }
                | ConditionItem::Case { value: e, .. } = c
                {
                    collect_referenced_calls_in_expr(e, out);
                }
            }
            for st in else_branch {
                collect_referenced_calls_in_stmt(st, out);
            }
        }
        Stmt::Switch { subject, cases, .. } => {
            collect_referenced_calls_in_expr(subject, out);
            for c in cases {
                for st in &c.body {
                    collect_referenced_calls_in_stmt(st, out);
                }
            }
        }
        Stmt::For { iterable, body, .. } => {
            collect_referenced_calls_in_expr(iterable, out);
            for st in body {
                collect_referenced_calls_in_stmt(st, out);
            }
        }
        Stmt::While { body, .. } | Stmt::RepeatWhile { body, .. } | Stmt::Defer { body, .. } => {
            for st in body {
                collect_referenced_calls_in_stmt(st, out);
            }
        }
        Stmt::DoCatch { do_body, catch_clauses, .. } => {
            for st in do_body {
                collect_referenced_calls_in_stmt(st, out);
            }
            for (_, cb) in catch_clauses {
                for st in cb {
                    collect_referenced_calls_in_stmt(st, out);
                }
            }
        }
        Stmt::Return { value: Some(v), .. } | Stmt::Expr(v) => {
            collect_referenced_calls_in_expr(v, out);
        }
        _ => {}
    }
}

fn collect_referenced_calls_in_expr(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Call { callee, args, trailing_closure, additional_trailing_closures, .. } => {
            if let Expr::Ident(name, _) = callee.as_ref() {
                out.insert(name.clone());
            }
            collect_referenced_calls_in_expr(callee, out);
            for CallArg { value, .. } in args {
                collect_referenced_calls_in_expr(value, out);
            }
            if let Some(tc) = trailing_closure {
                for st in &tc.body {
                    collect_referenced_calls_in_stmt(st, out);
                }
            }
            for (_, add_tc) in additional_trailing_closures {
                for st in &add_tc.body {
                    collect_referenced_calls_in_stmt(st, out);
                }
            }
        }
        Expr::Member { target, .. } => collect_referenced_calls_in_expr(target, out),
        Expr::Subscript { target, args, .. } => {
            collect_referenced_calls_in_expr(target, out);
            for a in args {
                collect_referenced_calls_in_expr(&a.value, out);
            }
        }
        Expr::Binding { target, .. }
        | Expr::Unary { expr: target, .. }
        | Expr::IsType { expr: target, .. }
        | Expr::TypeCast { expr: target, .. }
        | Expr::Try { expr: target, .. }
        | Expr::Await { expr: target, .. } => collect_referenced_calls_in_expr(target, out),
        Expr::Binary { left, right, .. } => {
            collect_referenced_calls_in_expr(left, out);
            collect_referenced_calls_in_expr(right, out);
        }
        Expr::Ternary { cond, then_expr, else_expr, .. } => {
            collect_referenced_calls_in_expr(cond, out);
            collect_referenced_calls_in_expr(then_expr, out);
            collect_referenced_calls_in_expr(else_expr, out);
        }
        Expr::ArrayLit(items, _) => {
            for it in items {
                collect_referenced_calls_in_expr(it, out);
            }
        }
        Expr::DictLit(pairs, _) => {
            for (k, v) in pairs {
                collect_referenced_calls_in_expr(k, out);
                collect_referenced_calls_in_expr(v, out);
            }
        }
        Expr::Tuple(elems, _) => {
            for (_, v) in elems {
                collect_referenced_calls_in_expr(v, out);
            }
        }
        Expr::Closure(c) => {
            for st in &c.body {
                collect_referenced_calls_in_stmt(st, out);
            }
        }
        Expr::IfExpr { then_branch, else_branch, .. } => {
            for st in then_branch {
                collect_referenced_calls_in_stmt(st, out);
            }
            for st in else_branch {
                collect_referenced_calls_in_stmt(st, out);
            }
        }
        Expr::SwitchExpr { subject, cases, .. } => {
            collect_referenced_calls_in_expr(subject, out);
            for c in cases {
                for st in &c.body {
                    collect_referenced_calls_in_stmt(st, out);
                }
            }
        }
        _ => {}
    }
}

pub fn uppercase_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

pub fn camel_to_snake(s: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn camel_to_kebab(s: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn kebab_to_camel(s: &str) -> String {
    let parts: Vec<&str> = s.split(['-', '_']).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return s.to_string();
    }
    let mut out = String::from(parts[0]);
    for part in &parts[1..] {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

fn extract_css_class_selectors(raw_css: &str) -> Vec<String> {
    let mut cleaned = String::with_capacity(raw_css.len());
    let bytes = raw_css.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        if idx + 1 < bytes.len() && bytes[idx] == b'/' && bytes[idx + 1] == b'*' {
            idx += 2;
            while idx + 1 < bytes.len() && !(bytes[idx] == b'*' && bytes[idx + 1] == b'/') {
                idx += 1;
            }
            idx = (idx + 2).min(bytes.len());
        } else {
            cleaned.push(bytes[idx] as char);
            idx += 1;
        }
    }

    let mut classes = Vec::new();
    let mut in_decl_block = false;
    let mut token_buf = String::new();
    let chars: Vec<char> = cleaned.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        match ch {
            '@' => {
                while i < chars.len() && chars[i] != '{' && chars[i] != ';' {
                    i += 1;
                }
            }
            '{' => {
                extract_classes_from_selector(&token_buf, &mut classes);
                token_buf.clear();
                in_decl_block = true;
            }
            '}' => {
                token_buf.clear();
                in_decl_block = false;
            }
            _ if !in_decl_block => {
                token_buf.push(ch);
            }
            _ => {}
        }
        i += 1;
    }
    classes
}

fn extract_classes_from_selector(selector: &str, out: &mut Vec<String>) {
    let chars: Vec<char> = selector.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '.'
            && i + 1 < chars.len()
            && (chars[i + 1].is_ascii_alphabetic() || chars[i + 1] == '_')
        {
            i += 1;
            let mut cls = String::new();
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '-')
            {
                cls.push(chars[i]);
                i += 1;
            }
            if !cls.is_empty() && !out.contains(&cls) {
                out.push(cls);
            }
        } else {
            i += 1;
        }
    }
}

/// Virtual overlay `FileResolver` that serves lowered `.tsx` strings for `.swift`
/// routes and components while delegating CSS, JSON, and asset reads to disk.
/// Strictly forbids reading any `.tsx` or `.jsx` file from disk.
pub struct VirtualTsxResolver {
    virtual_files: HashMap<PathBuf, String>,
    known_mcp_app_uris: BTreeSet<String>,
    entry_dir: Option<PathBuf>,
    icons_config: Option<aether_common::icons_config::IconsConfig>,
}

impl VirtualTsxResolver {
    pub fn new(virtual_files: HashMap<PathBuf, String>) -> Self {
        Self {
            virtual_files,
            known_mcp_app_uris: BTreeSet::new(),
            entry_dir: None,
            icons_config: None,
        }
    }

    pub fn with_known_mcp_app_uris(
        virtual_files: HashMap<PathBuf, String>,
        known_mcp_app_uris: BTreeSet<String>,
        entry_dir: Option<PathBuf>,
    ) -> Self {
        Self { virtual_files, known_mcp_app_uris, entry_dir, icons_config: None }
    }

    pub fn with_icons_config(
        mut self,
        icons_config: aether_common::icons_config::IconsConfig,
    ) -> Self {
        self.icons_config = Some(icons_config);
        self
    }
}

impl FileResolver for VirtualTsxResolver {
    fn read_to_string(&self, path: &Path) -> Result<String, std::io::Error> {
        if let Some(content) = self.virtual_files.get(path) {
            return Ok(content.clone());
        }
        if matches!(path.extension().and_then(|e| e.to_str()), Some("tsx" | "jsx")) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!(
                    "VirtualTsxResolver forbids reading disk .tsx/.jsx file: {}",
                    path.display()
                ),
            ));
        }
        match DiskFileResolver.read_to_string(path) {
            Ok(s) => Ok(s),
            Err(err) => {
                // Fallback for `.mock.json` sidecars when virtual path differs from `entry_dir`
                if let (Some(edir), Some(fname)) = (&self.entry_dir, path.file_name()) {
                    if fname.to_string_lossy().ends_with(".mock.json") {
                        let cand = edir.join(fname);
                        if cand.is_file() {
                            return DiskFileResolver.read_to_string(&cand);
                        }
                    }
                }
                Err(err)
            }
        }
    }

    fn is_known_mcp_app_uri(&self, uri: &str) -> bool {
        self.known_mcp_app_uris.contains(uri)
    }

    fn icons_config(&self) -> Option<&aether_common::icons_config::IconsConfig> {
        self.icons_config.as_ref()
    }
}

fn extract_mcp_app_uris_from_ast(ast: &SwiftFile, out: &mut BTreeSet<String>) {
    for attr in &ast.file_attributes {
        extract_uri_from_attr(attr, out);
    }
    for decl in &ast.declarations {
        match decl {
            TopDecl::Struct(s) => {
                for attr in &s.attributes {
                    extract_uri_from_attr(attr, out);
                }
            }
            TopDecl::Func(f) => {
                for attr in &f.attributes {
                    extract_uri_from_attr(attr, out);
                }
            }
            TopDecl::Prop(p) if matches!(p.name.as_str(), "mcpApp" | "mcpAppMeta") => {
                if let Some(Expr::Call { args, .. }) = &p.init {
                    extract_uri_from_args(args, out);
                }
            }
            _ => {}
        }
    }
}

fn extract_uri_from_attr(attr: &Attribute, out: &mut BTreeSet<String>) {
    if matches!(attr.name.as_str(), "McpApp" | "McpAppMeta")
        || attr.name.ends_with(".McpApp")
        || attr.name.ends_with(".McpAppMeta")
    {
        extract_uri_from_args(&attr.args, out);
    }
}

fn extract_uri_from_args(args: &[CallArg], out: &mut BTreeSet<String>) {
    for (idx, arg) in args.iter().enumerate() {
        if matches!(arg.label.as_deref(), Some("uri")) || (idx == 0 && arg.label.is_none()) {
            if let Expr::StringLit(s, _) = &arg.value {
                if s.starts_with("ui://") {
                    out.insert(s.clone());
                }
            }
        }
    }
}

fn scan_dir_for_mcp_app_uris(dir: &Path, out: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.starts_with('.') && name != "node_modules" && name != "build" {
                scan_dir_for_mcp_app_uris(&path, out);
            }
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !matches!(ext, "swift" | "kt" | "kts" | "dart" | "tsx" | "jsx") {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(&path) else {
            continue;
        };
        if !src.contains("McpApp") && !src.contains("mcpApp") {
            continue;
        }
        extract_ui_uris_from_source(&src, out);
    }
}

pub fn extract_ui_uris_from_source(src: &str, out: &mut BTreeSet<String>) {
    let mut rest = src;
    while let Some(pos) = rest.find("ui://") {
        let after = &rest[pos..];
        let end = after
            .find(|c: char| matches!(c, '"' | '\'' | '`' | ')' | ',' | ' ' | '\n' | '\r' | '}'))
            .unwrap_or(after.len());
        let candidate = &after[..end];
        if candidate.len() > "ui://".len() {
            out.insert(candidate.to_string());
        }
        rest = &after[end..];
    }
}
