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

//! Workspace symbol indexer and `VirtualTsxResolver` bridge for `aether_compose_compiler`.
//! Indexes shared `.kt` modules (`TutorialHeader.kt`, `lazy_feed_item.kt`,
//! `components/*.kt`, and arbitrary same-package `.kt` files) and resolves
//! virtual `.tsx` lowered modules alongside real disk assets (`global.css`,
//! `tokens.json`, `locales/*.json`, `.mock.json`).

use crate::ast::{CallArg, Expr, FunDecl, KotlinFile, Stmt, TopDecl};
use crate::diag::ComposeDiagnosticSink;
use crate::parser::parse_kotlin_file;
use aether_compiler::{DiskFileResolver, FileResolver};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Indexed metadata for a workspace `.kt` directory (`src/compose` or `src/`).
#[derive(Clone, Debug, Default)]
pub struct ComposeWorkspace {
    pub resolve_dir: Option<PathBuf>,
    /// Relative stylesheet path (`../styles/global.css` or `./styles/global.css`) if present.
    pub stylesheet_rel_path: Option<String>,
    /// Parsed helper/component `.kt` files keyed by relative path without `.kt`
    /// (e.g. `"TutorialHeader"`, `"lazy_feed_item"`, `"components/GreetingCard"`).
    pub modules: BTreeMap<String, KotlinFile>,
    /// Disk path and authored `.kt` source text for each entry in [`Self::modules`].
    pub module_sources: BTreeMap<String, (PathBuf, String)>,
    /// Maps exported `@Composable fun` name -> module key in `modules`.
    pub symbol_to_module: BTreeMap<String, String>,
    /// Maps `camelCase` modifier method name -> `kebab-case` CSS class from `global.css`.
    pub css_modifier_classes: BTreeMap<String, String>,
    /// Maps `fun Modifier.<name>` extension function name -> `FunDecl`.
    pub modifier_extensions: BTreeMap<String, FunDecl>,
    /// Known `ui://` MCP App URIs discovered across the workspace.
    pub known_mcp_app_uris: BTreeSet<String>,
    /// App `icons` configuration (`material` & `custom`).
    pub icons_config: aether_common::icons_config::IconsConfig,
}

impl ComposeWorkspace {
    pub fn from_entry(
        entry_path: &Path,
        entry_ast: &KotlinFile,
        resolve_dir: Option<&Path>,
    ) -> Self {
        let mut ws = Self { resolve_dir: resolve_dir.map(Path::to_path_buf), ..Default::default() };

        for decl in &entry_ast.declarations {
            if let TopDecl::Fun(f) = decl {
                if f.receiver_type.as_deref() == Some("Modifier") {
                    ws.modifier_extensions.insert(f.name.clone(), f.clone());
                }
            }
        }
        extract_mcp_app_uris_from_ast(entry_ast, &mut ws.known_mcp_app_uris);

        let Some(parent) = entry_path.parent() else {
            return ws;
        };

        // Detect `global.css` relative to `entry_path`
        let has_styles_import =
            entry_ast.imports.iter().any(|i| i.path.starts_with("com.google.aetherux.styles"));
        let mut css_disk_path: Option<PathBuf> = None;
        if parent.join("../styles/global.css").is_file() || has_styles_import {
            if parent.join("../styles/global.css").is_file() {
                ws.stylesheet_rel_path = Some("../styles/global.css".to_string());
                css_disk_path = Some(parent.join("../styles/global.css"));
            } else if parent.join("styles/global.css").is_file() {
                ws.stylesheet_rel_path = Some("./styles/global.css".to_string());
                css_disk_path = Some(parent.join("styles/global.css"));
            } else if has_styles_import {
                ws.stylesheet_rel_path = Some("../styles/global.css".to_string());
            }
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
                        break;
                    }
                }
            }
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

        // Collect candidate relative `.kt` module stems from explicit imports and called symbols
        let mut candidate_rel_stems: Vec<String> = Vec::new();
        for imp in &entry_ast.imports {
            if imp.path.starts_with("androidx.")
                || imp.path.starts_with("com.google.aetherux.")
                || imp.path.starts_with("kotlin.")
                || imp.path.starts_with("kotlinx.")
                || imp.path.starts_with("java.")
                || imp.path.starts_with("javax.")
                || imp.path.starts_with("android.")
            {
                continue;
            }
            if !imp.is_wildcard {
                let slash_path = imp.path.replace('.', "/");
                Self::push_unique(&mut candidate_rel_stems, slash_path);
                if let Some(last) = imp.path.rsplit('.').next() {
                    Self::push_unique(&mut candidate_rel_stems, last.to_string());
                    Self::push_unique(&mut candidate_rel_stems, camel_to_snake(last));
                }
            }
        }

        let mut referenced_calls = HashSet::new();
        collect_referenced_calls_in_file(entry_ast, &mut referenced_calls);
        for call_name in &referenced_calls {
            if is_builtin_compose_call_name(call_name) {
                continue;
            }
            let pascal = uppercase_first(call_name);
            let snake = camel_to_snake(call_name);
            Self::push_unique(&mut candidate_rel_stems, pascal.clone());
            Self::push_unique(&mut candidate_rel_stems, snake.clone());
            Self::push_unique(&mut candidate_rel_stems, format!("components/{pascal}"));
            Self::push_unique(&mut candidate_rel_stems, format!("components/{snake}"));
        }

        let mut uses_mcp_app = referenced_calls
            .iter()
            .any(|c| matches!(c.as_str(), "McpApp" | "mcpApp" | "rememberMcpApp" | "useMcpApp"))
            || !ws.known_mcp_app_uris.is_empty();

        let mut idx = 0usize;
        while idx < candidate_rel_stems.len() {
            let stem = candidate_rel_stems[idx].clone();
            idx += 1;
            if ws.modules.contains_key(&stem) {
                continue;
            }
            let kt_path = parent.join(format!("{stem}.kt"));
            if kt_path == entry_path || !kt_path.is_file() {
                continue;
            }
            if let Ok(src) = std::fs::read_to_string(&kt_path) {
                let mut sink = ComposeDiagnosticSink::new();
                let parsed = parse_kotlin_file(&src, &format!("{stem}.kt"), &mut sink);
                for decl in &parsed.declarations {
                    if let TopDecl::Fun(f) = decl {
                        if f.receiver_type.as_deref() == Some("Modifier") {
                            ws.modifier_extensions.insert(f.name.clone(), f.clone());
                        } else {
                            ws.symbol_to_module.insert(f.name.clone(), stem.clone());
                        }
                    }
                }
                let mut sub_calls = HashSet::new();
                collect_referenced_calls_in_file(&parsed, &mut sub_calls);
                if sub_calls.iter().any(|c| {
                    matches!(c.as_str(), "McpApp" | "mcpApp" | "rememberMcpApp" | "useMcpApp")
                }) {
                    uses_mcp_app = true;
                }
                for sc in sub_calls {
                    if is_builtin_compose_call_name(&sc) {
                        continue;
                    }
                    Self::push_unique(&mut candidate_rel_stems, uppercase_first(&sc));
                    Self::push_unique(&mut candidate_rel_stems, camel_to_snake(&sc));
                }
                extract_mcp_app_uris_from_ast(&parsed, &mut ws.known_mcp_app_uris);
                ws.module_sources.insert(stem.clone(), (kt_path, src));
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

    pub fn find_composable(&self, name: &str) -> Option<(&str, &FunDecl)> {
        if let Some(mod_key) = self.symbol_to_module.get(name) {
            if let Some(ast) = self.modules.get(mod_key) {
                for decl in &ast.declarations {
                    if let TopDecl::Fun(f) = decl {
                        if f.name == name {
                            return Some((mod_key.as_str(), f));
                        }
                    }
                }
            }
        }
        // Check PascalCase alias (e.g. `tutorialHeader` -> `TutorialHeader`)
        let pascal = uppercase_first(name);
        if pascal != name {
            if let Some(mod_key) = self.symbol_to_module.get(&pascal) {
                if let Some(ast) = self.modules.get(mod_key) {
                    for decl in &ast.declarations {
                        if let TopDecl::Fun(f) = decl {
                            if f.name == name || f.name == pascal {
                                return Some((mod_key.as_str(), f));
                            }
                        }
                    }
                }
            }
        }
        None
    }
}

fn is_builtin_compose_call_name(name: &str) -> bool {
    matches!(
        name,
        "Column"
            | "Row"
            | "Box"
            | "Text"
            | "Button"
            | "OutlinedButton"
            | "TextButton"
            | "FilledTonalButton"
            | "ElevatedButton"
            | "IconButton"
            | "FloatingActionButton"
            | "SmallFloatingActionButton"
            | "ExtendedFloatingActionButton"
            | "AlertDialog"
            | "Dialog"
            | "ModalBottomSheet"
            | "ModalNavigationDrawer"
            | "ModalDrawerSheet"
            | "DismissibleDrawerSheet"
            | "PermanentDrawerSheet"
            | "NavigationDrawerItem"
            | "TabRow"
            | "PrimaryTabRow"
            | "SecondaryTabRow"
            | "Tab"
            | "LeadingIconTab"
            | "SingleChoiceSegmentedButtonRow"
            | "SegmentedButton"
            | "ExposedDropdownMenuBox"
            | "ExposedDropdownMenu"
            | "DropdownMenuItem"
            | "rememberDrawerState"
            | "DrawerState"
            | "animateFloatAsState"
            | "animateDpAsState"
            | "animateIntAsState"
            | "animateColorAsState"
            | "animateSizeAsState"
            | "animateOffsetAsState"
            | "buildAnnotatedString"
            | "SpanStyle"
            | "Card"
            | "OutlinedCard"
            | "ElevatedCard"
            | "Surface"
            | "Spacer"
            | "HorizontalDivider"
            | "Divider"
            | "VerticalDivider"
            | "Icon"
            | "Image"
            | "Canvas"
            | "FocusRequester"
            | "AnchoredDraggableState"
            | "DraggableAnchors"
            | "Path"
            | "Offset"
            | "Size"
            | "CornerRadius"
            | "Stroke"
            | "Slider"
            | "Switch"
            | "Checkbox"
            | "RadioButton"
            | "TextField"
            | "OutlinedTextField"
            | "LazyColumn"
            | "LazyRow"
            | "FlowRow"
            | "FlowColumn"
            | "Scaffold"
            | "TopAppBar"
            | "CenterAlignedTopAppBar"
            | "MediumTopAppBar"
            | "LargeTopAppBar"
            | "NavHost"
            | "composable"
            | "rememberNavController"
            | "LinearProgressIndicator"
            | "CircularProgressIndicator"
            | "FilterChip"
            | "AssistChip"
            | "SuggestionChip"
            | "InputChip"
            | "Badge"
            | "BadgedBox"
            | "Color"
            | "RoundedCornerShape"
            | "CircleShape"
            | "AndroidView"
            | "WebView"
            | "PlayerSurface"
            | "PlayerView"
            | "StyledPlayerView"
            | "ExoPlayer"
            | "SimpleExoPlayer"
            | "MediaItem"
            | "MediaMetadata"
            | "PlaybackParameters"
            | "rememberWebViewState"
            | "rememberWebViewStateWithHTMLData"
            | "rememberInfiniteTransition"
            | "infiniteRepeatable"
            | "tween"
            | "keyframes"
            | "rememberTextMeasurer"
            | "LinkAnnotation"
            | "TextLinkStyles"
            | "LinkInteractionListener"
            | "withTransform"
            | "rotate"
            | "scale"
            | "translate"
            | "inset"
            | "TextStyle"
            | "PaddingValues"
            | "LaunchedEffect"
            | "DisposableEffect"
            | "SideEffect"
            | "remember"
            | "mutableStateOf"
            | "mutableIntStateOf"
            | "mutableLongStateOf"
            | "mutableFloatStateOf"
            | "mutableDoubleStateOf"
            | "mutableStateListOf"
            | "derivedStateOf"
            | "listOf"
            | "mutableListOf"
            | "arrayListOf"
            | "setOf"
            | "mutableSetOf"
            | "mapOf"
            | "mutableMapOf"
            | "ArrayDeque"
            | "HashSet"
            | "LinkedHashSet"
            | "HashMap"
            | "LinkedHashMap"
            | "IntArray"
            | "LongArray"
            | "FloatArray"
            | "DoubleArray"
            | "BooleanArray"
            | "delay"
            | "withFrameMillis"
            | "withFrameNanos"
    )
}

fn collect_referenced_calls_in_file(ast: &KotlinFile, out: &mut HashSet<String>) {
    for decl in &ast.declarations {
        match decl {
            TopDecl::Fun(f) => {
                for s in &f.body {
                    collect_referenced_calls_in_stmt(s, out);
                }
                if let Some(e) = &f.expr_body {
                    collect_referenced_calls_in_expr(e, out);
                }
            }
            TopDecl::Class(c) => {
                for m in &c.methods {
                    for s in &m.body {
                        collect_referenced_calls_in_stmt(s, out);
                    }
                }
            }
            TopDecl::Property(p) => {
                if let Some(e) = &p.init {
                    collect_referenced_calls_in_expr(e, out);
                }
            }
        }
    }
    for s in &ast.top_statements {
        collect_referenced_calls_in_stmt(s, out);
    }
}

fn collect_referenced_calls_in_stmt(stmt: &Stmt, out: &mut HashSet<String>) {
    match stmt {
        Stmt::Prop(p) => {
            if let Some(e) = &p.init {
                collect_referenced_calls_in_expr(e, out);
            }
        }
        Stmt::LocalFun(f) => {
            for s in &f.body {
                collect_referenced_calls_in_stmt(s, out);
            }
        }
        Stmt::Assign { target, value, .. } => {
            collect_referenced_calls_in_expr(target, out);
            collect_referenced_calls_in_expr(value, out);
        }
        Stmt::If { cond, then_branch, else_branch, .. } => {
            collect_referenced_calls_in_expr(cond, out);
            for s in then_branch {
                collect_referenced_calls_in_stmt(s, out);
            }
            for s in else_branch {
                collect_referenced_calls_in_stmt(s, out);
            }
        }
        Stmt::When { subject, branches, .. } => {
            if let Some(subj) = subject {
                collect_referenced_calls_in_expr(subj, out);
            }
            for b in branches {
                for s in &b.body {
                    collect_referenced_calls_in_stmt(s, out);
                }
            }
        }
        Stmt::For { iterable, body, .. } => {
            collect_referenced_calls_in_expr(iterable, out);
            for s in body {
                collect_referenced_calls_in_stmt(s, out);
            }
        }
        Stmt::While { cond, body, .. } => {
            collect_referenced_calls_in_expr(cond, out);
            for s in body {
                collect_referenced_calls_in_stmt(s, out);
            }
        }
        Stmt::Return { value, .. } => {
            if let Some(v) = value {
                collect_referenced_calls_in_expr(v, out);
            }
        }
        Stmt::Expr(e) => collect_referenced_calls_in_expr(e, out),
    }
}

fn collect_referenced_calls_in_expr(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Call { callee, args, trailing_lambda, .. } => {
            if let Expr::Ident(name, _) = callee.as_ref() {
                out.insert(name.clone());
            }
            collect_referenced_calls_in_expr(callee, out);
            for CallArg { value, .. } in args {
                collect_referenced_calls_in_expr(value, out);
            }
            if let Some(l) = trailing_lambda {
                for s in &l.body {
                    collect_referenced_calls_in_stmt(s, out);
                }
            }
        }
        Expr::Member { target, .. } => collect_referenced_calls_in_expr(target, out),
        Expr::Index { target, index, .. } => {
            collect_referenced_calls_in_expr(target, out);
            collect_referenced_calls_in_expr(index, out);
        }
        Expr::Unary { expr: inner, .. }
        | Expr::IsCheck { expr: inner, .. }
        | Expr::TypeCast { expr: inner, .. } => collect_referenced_calls_in_expr(inner, out),
        Expr::Binary { left, right, .. } => {
            collect_referenced_calls_in_expr(left, out);
            collect_referenced_calls_in_expr(right, out);
        }
        Expr::Lambda(l) => {
            for s in &l.body {
                collect_referenced_calls_in_stmt(s, out);
            }
        }
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            collect_referenced_calls_in_expr(cond, out);
            for s in then_branch {
                collect_referenced_calls_in_stmt(s, out);
            }
            for s in else_branch {
                collect_referenced_calls_in_stmt(s, out);
            }
        }
        Expr::WhenExpr { subject, branches, .. } => {
            if let Some(subj) = subject {
                collect_referenced_calls_in_expr(subj, out);
            }
            for b in branches {
                for s in &b.body {
                    collect_referenced_calls_in_stmt(s, out);
                }
            }
        }
        _ => {}
    }
}

fn uppercase_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

pub(crate) fn camel_to_snake(s: &str) -> String {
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

/// Virtual overlay `FileResolver` that serves lowered `.tsx` strings for `.kt`
/// routes and components while delegating CSS, JSON, and asset reads to disk.
/// Strictly forbids reading any `.tsx` or `.jsx` file from disk.
pub struct VirtualTsxResolver {
    virtual_files: HashMap<PathBuf, String>,
    known_mcp_app_uris: BTreeSet<String>,
    icons_config: Option<aether_common::icons_config::IconsConfig>,
}

impl VirtualTsxResolver {
    pub fn new(virtual_files: HashMap<PathBuf, String>) -> Self {
        Self { virtual_files, known_mcp_app_uris: BTreeSet::new(), icons_config: None }
    }

    pub fn with_known_mcp_app_uris(
        virtual_files: HashMap<PathBuf, String>,
        known_mcp_app_uris: BTreeSet<String>,
    ) -> Self {
        Self { virtual_files, known_mcp_app_uris, icons_config: None }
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
        DiskFileResolver.read_to_string(path)
    }

    fn is_known_mcp_app_uri(&self, uri: &str) -> bool {
        self.known_mcp_app_uris.contains(uri)
    }

    fn icons_config(&self) -> Option<&aether_common::icons_config::IconsConfig> {
        self.icons_config.as_ref()
    }
}

fn extract_mcp_app_uris_from_ast(ast: &KotlinFile, out: &mut BTreeSet<String>) {
    for ann in &ast.file_annotations {
        if matches!(ann.name.as_str(), "McpApp" | "McpAppMeta") {
            extract_uri_from_args(&ann.args, out);
        }
    }
    for decl in &ast.declarations {
        match decl {
            TopDecl::Fun(f) => {
                for ann in &f.annotations {
                    if matches!(ann.name.as_str(), "McpApp" | "McpAppMeta") {
                        extract_uri_from_args(&ann.args, out);
                    }
                }
            }
            TopDecl::Property(p) if matches!(p.name.as_str(), "mcpApp" | "mcpAppMeta") => {
                if let Some(init) = &p.init {
                    extract_uri_from_expr(init, out);
                }
            }
            _ => {}
        }
    }
}

fn extract_uri_from_args(args: &[CallArg], out: &mut BTreeSet<String>) {
    for (idx, arg) in args.iter().enumerate() {
        if matches!(arg.name.as_deref(), Some("uri")) || (idx == 0 && arg.name.is_none()) {
            if let Expr::StringLit(s, _) = &arg.value {
                if s.starts_with("ui://") {
                    out.insert(s.clone());
                }
            }
        }
    }
}

fn extract_uri_from_expr(expr: &Expr, out: &mut BTreeSet<String>) {
    if let Expr::Call { args, .. } = expr {
        extract_uri_from_args(args, out);
        for arg in args {
            if let Expr::Binary { op: crate::ast::BinOp::To, left, right, .. } = &arg.value {
                if matches!(left.as_ref(), Expr::StringLit(k, _) if k == "uri") {
                    if let Expr::StringLit(s, _) = right.as_ref() {
                        if s.starts_with("ui://") {
                            out.insert(s.clone());
                        }
                    }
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
        if !matches!(ext, "kt" | "kts" | "dart" | "tsx" | "jsx") {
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
