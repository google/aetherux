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

//! Static AST validation enforcing Aether Compose sandbox guardrails
//! (`AE1011`, `AE1092`..`AE1096`, `AE2001`..`AE2005`, `AE2101`, `AE2102`).

use crate::ast::{
    Annotation, CallArg, ClassDecl, Expr, FunDecl, KotlinFile, LambdaExpr, Stmt, StringPart,
    TopDecl,
};
use crate::diag::{ComposeDiagnosticSink, Span};
use std::collections::HashSet;

const FORBIDDEN_IMPORT_PREFIXES: &[&str] = &[
    "android.",
    "androidx.compose.ui.viewinterop",
    "java.awt",
    "javax.swing",
    "java.io",
    "java.net",
    "java.nio.file",
    "kotlinx.coroutines.runBlocking",
];

const FORBIDDEN_COMPOSABLES: &[&str] = &["AndroidView", "ComposeView", "SwingPanel", "UIKitView"];

const BUILTIN_UPPERCASE_SYMBOLS: &[&str] = &[
    // Layout & containers
    "Box",
    "Column",
    "Row",
    "FlowRow",
    "FlowColumn",
    "ScrollView",
    "LazyColumn",
    "LazyRow",
    "LazyVerticalGrid",
    "LazyHorizontalGrid",
    "Spacer",
    "Divider",
    "HorizontalDivider",
    "VerticalDivider",
    "Surface",
    "Card",
    "ElevatedCard",
    "OutlinedCard",
    "VStack",
    "HStack",
    "ZStack",
    "Grid",
    "Container",
    "Section",
    "Article",
    "Header",
    "Footer",
    "Nav",
    "Aside",
    "Main",
    "Repeater",
    // Typography
    "Text",
    "Paragraph",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "P",
    "Span",
    "Code",
    "Pre",
    "Blockquote",
    "Strong",
    "Bold",
    "Em",
    "Emphasis",
    "Italic",
    "Underline",
    "Strikethrough",
    "Del",
    "Small",
    "Mark",
    "Kbd",
    "Time",
    "Output",
    "Badge",
    "Chip",
    "FilterChip",
    "AssistChip",
    "InputChip",
    "SuggestionChip",
    "Avatar",
    "Dropdown",
    "Meter",
    "Ul",
    "Ol",
    "Li",
    "Dl",
    "Dt",
    "Dd",
    "Fieldset",
    "Hr",
    "ElseIf",
    "When",
    "ForEach",
    "VectorCanvas",
    "SVG",
    "Group",
    "SvgLine",
    "SvgRect",
    "SvgCircle",
    "SvgEllipse",
    "SvgPath",
    "SvgPolygon",
    "SvgPolyline",
    "SvgText",
    "SvgGroup",
    "SvgDefs",
    "SvgLinearGradient",
    "SvgRadialGradient",
    "SvgStop",
    "NativeChart",
    "NativeVideoPlayer",
    "NativeMarkdown",
    "NativeWebView",
    // Controls & forms
    "Button",
    "IconButton",
    "TextButton",
    "OutlinedButton",
    "FilledTonalButton",
    "FloatingActionButton",
    "Input",
    "TextField",
    "OutlinedTextField",
    "TextArea",
    "Select",
    "Option",
    "OptGroup",
    "ChoicePicker",
    "Checkbox",
    "Radio",
    "RadioButton",
    "Switch",
    "Slider",
    "DatePicker",
    "DateTimeInput",
    "Form",
    "Label",
    "FieldSet",
    "Legend",
    "ProgressBar",
    "LinearProgressIndicator",
    "CircularProgressIndicator",
    // Media, icons & canvas
    "Image",
    "AsyncImage",
    "Video",
    "Audio",
    "Iframe",
    "Icon",
    "Canvas",
    "Svg",
    "Path",
    "Circle",
    "Rect",
    "Line",
    "Polygon",
    "Polyline",
    "G",
    "Defs",
    "LinearGradient",
    "RadialGradient",
    "Stop",
    // Overlays, disclosure & navigation
    "Dialog",
    "AlertDialog",
    "Modal",
    "Drawer",
    "ModalNavigationDrawer",
    "ModalDrawerSheet",
    "DismissibleDrawerSheet",
    "PermanentDrawerSheet",
    "NavigationDrawerItem",
    "DrawerValue",
    "DrawerDefaults",
    "BottomSheet",
    "ModalBottomSheet",
    "Details",
    "Summary",
    "Accordion",
    "Tabs",
    "TabRow",
    "PrimaryTabRow",
    "SecondaryTabRow",
    "ScrollableTabRow",
    "PrimaryScrollableTabRow",
    "SecondaryScrollableTabRow",
    "LeadingIconTab",
    "Tab",
    "Router",
    "NavHost",
    "Route",
    "Link",
    "A",
    "Suspense",
    "LazyView",
    "ErrorBoundary",
    // Tables
    "Table",
    "TableHead",
    "Thead",
    "TableBody",
    "Tbody",
    "TableFoot",
    "Tfoot",
    "TableRow",
    "Tr",
    "TableHeader",
    "Th",
    "TableCell",
    "Td",
    "TableCaption",
    "Caption",
    "ColGroup",
    "Col",
    // Native views & DSL helpers
    "NativeView",
    "NativeMapView",
    "CameraView",
    "ThreeLive",
    "Lottie",
    "MapMarker",
    "Screen",
    "Modifier",
    "AetherTheme",
    "MaterialTheme",
    "Color",
    "FontWeight",
    "FontStyle",
    "TextAlign",
    "TextDecoration",
    "TextOverflow",
    "Arrangement",
    "Alignment",
    "ContentScale",
    "RoundedCornerShape",
    "CircleShape",
    "RectangleShape",
    "Icons",
    "IconFill",
    "LocalAetherSys",
    "LocalClipboardManager",
    "LocalHapticFeedback",
    "LocalFocusManager",
    "LocalUriHandler",
    "HapticFeedbackType",
    "Aether",
    "Clipboard",
    "Camera",
    "Platform",
    "Regex",
    "NumberFormat",
    "DateFormat",
    "String",
    "Int",
    "Long",
    "Float",
    "Double",
    "Boolean",
    "Math",
    "LaunchedEffect",
    "DisposableEffect",
    "SideEffect",
    "ValidationRule",
    "Rule",
    "Fallback",
    "Gauge",
    "ActivityIndicator",
    "SegmentedControl",
    "Picker",
    "HTML",
    "Animate",
    "AnimateTransform",
    "SvgAnimate",
    "SvgAnimateTransform",
    "StringBuilder",
    "Exception",
    "RuntimeException",
    "IllegalArgumentException",
    "IllegalStateException",
    "Throwable",
    "LocalDate",
    "LocalTime",
    "LocalDateTime",
    "ZonedDateTime",
    "OffsetDateTime",
    "Instant",
    "TextStyle",
    "Locale",
    "DateUtils",
    "CompositionLocalProvider",
    "LocalLayoutDirection",
    "LayoutDirection",
    "MediaSession",
    "MediaBackground",
    "Pip",
    "HapticPattern",
    "MediaCommand",
    "System",
    "Pair",
    "Triple",
    "GridCells",
    "KeyboardOptions",
    "KeyboardType",
    "ImeAction",
    "VisualTransformation",
    "PasswordVisualTransformation",
    "ComponentVariant",
    "ComponentSize",
    "ButtonType",
    "ValidationTrigger",
    "ScrollBehavior",
    "ScrollAlignment",
    "CameraFacing",
    "FormEncType",
    "PrefetchStrategy",
    "ScreenTransition",
    "Alert",
    "Haptics",
    "Notifications",
    "Auth",
    "ClipPath",
    "Ellipse",
    "GoogleMapsViewport",
    "MediaPlayer",
    "SpanStyle",
    "AnnotatedString",
    "LinkAnnotation",
    "Role",
    "LiveRegionMode",
    "ToggleableState",
    "ProgressBarRangeInfo",
    "RelativeDateTimeFormatter",
    "ListFormatter",
    "RawIdentifier",
    "Literal",
    "ActionError",
    "SemanticTag",
    "ComponentVariant",
    "ComponentSize",
    "KeyboardType",
    "ImeAction",
    "PointerIcon",
    "Dp",
    "TextUnit",
    "Any",
    "Unit",
    "List",
    "Map",
    "Set",
    "Pair",
    "LocalAetherEnv",
    "AppCompatDelegate",
    "LocaleListCompat",
    "If",
    "Else",
    "McpApp",
    "McpAppMeta",
    "McpAppCsp",
    "McpAppEntrypoint",
    "McpAppFormat",
    "McpAppDisplayMode",
    "ToolParam",
    "ToolScope",
    "PaddingValues",
    "BorderStroke",
    "ButtonDefaults",
    "CardDefaults",
    "OutlinedTextFieldDefaults",
    "TextFieldDefaults",
    "SliderDefaults",
    "SwitchDefaults",
    "CheckboxDefaults",
    "FilterChipDefaults",
    "AssistChipDefaults",
    "InputChipDefaults",
    "SuggestionChipDefaults",
    "TopAppBar",
    "CenterAlignedTopAppBar",
    "TopAppBarDefaults",
    "Scaffold",
    "BoxWithConstraints",
    "SnackbarHost",
    "SnackbarHostState",
    "MutableInteractionSource",
    "FocusRequester",
    "Stroke",
    "Fill",
    "Path",
    "Center",
    "PathEffect",
    "Offset",
    "Size",
    "CornerRadius",
    "Brush",
    "Shadow",
    "FontFamily",
    "ElevatedButton",
    "SmallFloatingActionButton",
    "ExtendedFloatingActionButton",
    "MutableList",
    "ArrayDeque",
    "HashMap",
    "HashSet",
    "LinkedHashMap",
    "LinkedHashSet",
    "Array",
    "IntArray",
    "LongArray",
    "BooleanArray",
    "DoubleArray",
    "FloatArray",
    "OptIn",
    "Suppress",
    "ExperimentalLayoutApi",
    "ExperimentalMaterial3Api",
    "ExperimentalFoundationApi",
    "ExperimentalAnimationApi",
    "AnimatedVisibility",
];

const EVENT_HANDLER_NAMES: &[&str] = &[
    "onClick",
    "onTap",
    "onChange",
    "onValueChange",
    "onCheckedChange",
    "onSubmit",
    "onAppear",
    "onDisappear",
    "onLongPress",
    "onLongClick",
    "onDoubleTap",
    "onDoubleClick",
    "onDrag",
    "onEndReached",
    "onRefresh",
    "onFocus",
    "onBlur",
    "onKeyDown",
    "onClose",
    "onDismiss",
    "onDismissRequest",
    "onToolCall",
    "onMessage",
    "onContextUpdate",
    "onOpenLink",
    "onLoad",
    "onError",
    "execute",
];

const FORBIDDEN_IMPERATIVE_CALLS_IN_ACTIONS: &[&str] = &[
    "println",
    "print",
    "eval",
    "setTimeout",
    "setInterval",
    "System.exit",
    "Runtime.getRuntime",
    "ProcessBuilder",
    "File",
    "Thread",
];

const KNOWN_SEMANTIC_ICONS: &[&str] = &[
    "add",
    "arrow_back",
    "arrow_forward",
    "back",
    "bell",
    "bookmark",
    "calendar",
    "camera",
    "cart",
    "check",
    "check_circle",
    "chevron_down",
    "chevron_left",
    "chevron_right",
    "chevron_up",
    "clear",
    "close",
    "cloud",
    "cloud_done",
    "cloud_off",
    "code",
    "copy",
    "dark_mode",
    "delete",
    "done",
    "download",
    "edit",
    "email",
    "error",
    "expand_less",
    "expand_more",
    "EXT",
    "favorite",
    "favorite_border",
    "filter",
    "folder",
    "Forward",
    "globe",
    "heart",
    "help",
    "home",
    "image",
    "info",
    "language",
    "launch",
    "light_mode",
    "link",
    "list",
    "location",
    "location_on",
    "lock",
    "login",
    "logout",
    "mail",
    "map",
    "menu",
    "mic",
    "more_horiz",
    "more_vert",
    "notifications",
    "open_in_new",
    "palette",
    "pause",
    "person",
    "phone",
    "place",
    "play",
    "play_arrow",
    "plus",
    "refresh",
    "remove",
    "save",
    "schedule",
    "search",
    "send",
    "settings",
    "share",
    "shopping_cart",
    "SORT",
    "sparkle",
    "sparkles",
    "star",
    "star_border",
    "stop",
    "sync",
    "terminal",
    "thumb_up",
    "trash",
    "tune",
    "upload",
    "user",
    "Verified",
    "video",
    "visibility",
    "visibility_off",
    "volume_off",
    "volume_up",
    "warning",
    "wifi",
    "wifi_off",
];

/// Validate a parsed `KotlinFile` and emit diagnostics into `sink`.
pub fn validate_kotlin_file(
    ast: &KotlinFile,
    file: &str,
    known_workspace_components: &HashSet<String>,
    scripting_enabled: bool,
    sink: &mut ComposeDiagnosticSink,
) {
    // 1. Validate imports (`AE2002`, `AE2003`)
    let mut allowed_symbols: HashSet<String> =
        BUILTIN_UPPERCASE_SYMBOLS.iter().map(|s| (*s).to_string()).collect();
    for sym in known_workspace_components {
        allowed_symbols.insert(sym.clone());
    }

    for imp in &ast.imports {
        for forbidden in FORBIDDEN_IMPORT_PREFIXES {
            if imp.path.starts_with(forbidden) || imp.path == forbidden.trim_end_matches('.') {
                if imp.path.contains("runBlocking") {
                    sink.error(
                        "AE2003",
                        file,
                        imp.span,
                        format!("Forbidden blocking coroutine import `{}`.", imp.path),
                    );
                } else {
                    sink.error(
                        "AE2002",
                        file,
                        imp.span,
                        format!("Import `{}` is platform-specific and not allowed.", imp.path),
                    );
                }
            }
        }
        if let Some(alias) = &imp.alias {
            allowed_symbols.insert(alias.clone());
        } else if !imp.is_wildcard {
            if let Some(last) = imp.path.rsplit('.').next() {
                allowed_symbols.insert(last.to_string());
            }
        }
    }

    // Collect local declarations into `allowed_symbols`
    let mut has_entry_point = !ast.top_statements.is_empty();
    for decl in &ast.declarations {
        match decl {
            TopDecl::Fun(f) => {
                allowed_symbols.insert(f.name.clone());
                if f.is_composable() || f.screen_annotation().is_some() {
                    has_entry_point = true;
                }
            }
            TopDecl::Class(c) => {
                allowed_symbols.insert(c.name.clone());
                for m in &c.methods {
                    allowed_symbols.insert(m.name.clone());
                    if m.is_composable() || m.name == "Content" {
                        has_entry_point = true;
                    }
                }
                if c.screen_annotation().is_some() {
                    has_entry_point = true;
                }
            }
            TopDecl::Property(p) => {
                allowed_symbols.insert(p.name.clone());
            }
        }
    }

    if !has_entry_point && !sink.has_errors() {
        sink.error(
            "AE2001",
            file,
            Span::new(1, 1, 0, 1),
            "No `@Composable` function or `@Screen` class found in Kotlin layout file.",
        );
    }

    // 2. Validate `@file:Screen` and declaration `@Screen` annotations (`AE2102`)
    for ann in &ast.file_annotations {
        validate_screen_annotation(ann, file, scripting_enabled, sink);
    }

    for decl in &ast.declarations {
        match decl {
            TopDecl::Fun(f) => {
                for ann in &f.annotations {
                    validate_screen_annotation(ann, file, scripting_enabled, sink);
                }
                validate_fun_decl(f, file, &allowed_symbols, sink);
            }
            TopDecl::Class(c) => {
                for ann in &c.annotations {
                    validate_screen_annotation(ann, file, scripting_enabled, sink);
                }
                validate_class_decl(c, file, &allowed_symbols, sink);
            }
            TopDecl::Property(p) => {
                if let Some(init) = &p.init {
                    validate_expr(init, file, &allowed_symbols, false, false, sink);
                }
            }
        }
    }

    for stmt in &ast.top_statements {
        validate_stmt(stmt, file, &allowed_symbols, false, true, sink);
    }

    // 3. Validate empty `@Composable` functions (`AE1060`) and recursive `@Composable` calls
    //    (`AE1057`)
    validate_composable_graph(ast, file, sink);
}

fn validate_composable_graph(ast: &KotlinFile, file: &str, sink: &mut ComposeDiagnosticSink) {
    let mut composable_funs: std::collections::HashMap<String, &FunDecl> =
        std::collections::HashMap::new();
    for decl in &ast.declarations {
        match decl {
            TopDecl::Fun(f) if f.is_composable() || f.screen_annotation().is_some() => {
                composable_funs.insert(f.name.clone(), f);
            }
            TopDecl::Class(c) => {
                for m in &c.methods {
                    if m.is_composable() || m.name == "Content" {
                        composable_funs.insert(m.name.clone(), m);
                    }
                }
            }
            _ => {}
        }
    }

    // Check `AE1060`: every `@Composable` function must emit at least one UI statement/call.
    for f in composable_funs.values() {
        let emits_ui = f.expr_body.is_some() || stmts_emit_ui(&f.body);
        if !emits_ui && !sink.has_errors() {
            sink.error(
                "AE1060",
                file,
                f.span,
                format!(
                    "`@Composable fun {}()` emitted 0 UI nodes; emit at least one UI component (`Column`, `Row`, `Box`, `Text`, etc.).",
                    f.name
                ),
            );
        }
    }

    // Check `AE1057`: detect direct or mutual recursion among `@Composable` functions.
    let mut call_edges: std::collections::HashMap<String, Vec<(String, Span)>> =
        std::collections::HashMap::new();
    for (name, f) in &composable_funs {
        let mut edges = Vec::new();
        for s in &f.body {
            collect_callees_in_stmt(s, &composable_funs, &mut edges);
        }
        if let Some(eb) = &f.expr_body {
            collect_callees_in_expr(eb, &composable_funs, &mut edges);
        }
        call_edges.insert(name.clone(), edges);
    }

    let mut reported_cycles: HashSet<String> = HashSet::new();
    for start_name in composable_funs.keys() {
        let mut stack = vec![start_name.clone()];
        let mut visited = HashSet::new();
        if let Some((callee, span)) =
            find_cycle_from(start_name, &call_edges, &mut stack, &mut visited)
        {
            if reported_cycles.insert(callee.clone()) {
                sink.error(
                    "AE1057",
                    file,
                    span,
                    format!("`{callee}` calls itself recursively: {}.", stack.join(" -> ")),
                );
            }
        }
    }
}

fn find_cycle_from(
    curr: &str,
    call_edges: &std::collections::HashMap<String, Vec<(String, Span)>>,
    stack: &mut Vec<String>,
    visited: &mut HashSet<String>,
) -> Option<(String, Span)> {
    let edges = call_edges.get(curr)?;
    for (callee, span) in edges {
        if stack.contains(callee) {
            stack.push(callee.clone());
            return Some((callee.clone(), *span));
        }
        if visited.insert(callee.clone()) {
            stack.push(callee.clone());
            if let Some(found) = find_cycle_from(callee, call_edges, stack, visited) {
                return Some(found);
            }
            stack.pop();
        }
    }
    None
}

fn stmts_emit_ui(stmts: &[Stmt]) -> bool {
    stmts.iter().any(stmt_emits_ui)
}

fn stmt_emits_ui(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Expr(Expr::Call { callee, .. }) => {
            let name = expr_qualified_name(callee).unwrap_or_default();
            !matches!(
                name.as_str(),
                "remember"
                    | "rememberSaveable"
                    | "rememberState"
                    | "rememberSessionState"
                    | "rememberStorageState"
                    | "rememberSystemState"
                    | "rememberQuery"
                    | "rememberEntity"
                    | "rememberEntitySet"
                    | "rememberTool"
                    | "useTool"
                    | "rememberMcpApp"
                    | "useMcpApp"
                    | "LaunchedEffect"
                    | "DisposableEffect"
                    | "SideEffect"
            )
        }
        Stmt::If { then_branch, else_branch, .. } => {
            stmts_emit_ui(then_branch) || stmts_emit_ui(else_branch)
        }
        Stmt::When { branches, .. } => branches.iter().any(|b| stmts_emit_ui(&b.body)),
        Stmt::For { body, .. } => stmts_emit_ui(body),
        _ => false,
    }
}

fn collect_callees_in_stmt(
    stmt: &Stmt,
    composable_funs: &std::collections::HashMap<String, &FunDecl>,
    out: &mut Vec<(String, Span)>,
) {
    match stmt {
        Stmt::Prop(p) => {
            if let Some(init) = &p.init {
                collect_callees_in_expr(init, composable_funs, out);
            }
        }
        Stmt::Assign { target, value, .. } => {
            collect_callees_in_expr(target, composable_funs, out);
            collect_callees_in_expr(value, composable_funs, out);
        }
        Stmt::If { cond, then_branch, else_branch, .. } => {
            collect_callees_in_expr(cond, composable_funs, out);
            for s in then_branch {
                collect_callees_in_stmt(s, composable_funs, out);
            }
            for s in else_branch {
                collect_callees_in_stmt(s, composable_funs, out);
            }
        }
        Stmt::When { subject, branches, .. } => {
            if let Some(subj) = subject {
                collect_callees_in_expr(subj, composable_funs, out);
            }
            for b in branches {
                for s in &b.body {
                    collect_callees_in_stmt(s, composable_funs, out);
                }
            }
        }
        Stmt::For { iterable, body, .. } => {
            collect_callees_in_expr(iterable, composable_funs, out);
            for s in body {
                collect_callees_in_stmt(s, composable_funs, out);
            }
        }
        Stmt::While { cond, body, .. } => {
            collect_callees_in_expr(cond, composable_funs, out);
            for s in body {
                collect_callees_in_stmt(s, composable_funs, out);
            }
        }
        Stmt::Return { value: Some(v), .. } => collect_callees_in_expr(v, composable_funs, out),
        Stmt::Expr(e) => collect_callees_in_expr(e, composable_funs, out),
        _ => {}
    }
}

fn collect_callees_in_expr(
    expr: &Expr,
    composable_funs: &std::collections::HashMap<String, &FunDecl>,
    out: &mut Vec<(String, Span)>,
) {
    match expr {
        Expr::Call { callee, args, trailing_lambda, span, .. } => {
            if let Expr::Ident(name, _) = callee.as_ref() {
                if composable_funs.contains_key(name) {
                    out.push((name.clone(), *span));
                }
            }
            collect_callees_in_expr(callee, composable_funs, out);
            for arg in args {
                collect_callees_in_expr(&arg.value, composable_funs, out);
            }
            if let Some(lam) = trailing_lambda {
                for s in &lam.body {
                    collect_callees_in_stmt(s, composable_funs, out);
                }
            }
        }
        Expr::Lambda(lam) => {
            for s in &lam.body {
                collect_callees_in_stmt(s, composable_funs, out);
            }
        }
        Expr::Binary { left, right, .. } => {
            collect_callees_in_expr(left, composable_funs, out);
            collect_callees_in_expr(right, composable_funs, out);
        }
        Expr::Unary { expr: inner, .. }
        | Expr::IsCheck { expr: inner, .. }
        | Expr::TypeCast { expr: inner, .. }
        | Expr::Member { target: inner, .. } => {
            collect_callees_in_expr(inner, composable_funs, out);
        }
        Expr::Index { target, index, .. } => {
            collect_callees_in_expr(target, composable_funs, out);
            collect_callees_in_expr(index, composable_funs, out);
        }
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            collect_callees_in_expr(cond, composable_funs, out);
            for s in then_branch {
                collect_callees_in_stmt(s, composable_funs, out);
            }
            for s in else_branch {
                collect_callees_in_stmt(s, composable_funs, out);
            }
        }
        Expr::WhenExpr { subject, branches, .. } => {
            if let Some(subj) = subject {
                collect_callees_in_expr(subj, composable_funs, out);
            }
            for b in branches {
                for s in &b.body {
                    collect_callees_in_stmt(s, composable_funs, out);
                }
            }
        }
        _ => {}
    }
}

fn validate_screen_annotation(
    ann: &Annotation,
    file: &str,
    scripting_enabled: bool,
    sink: &mut ComposeDiagnosticSink,
) {
    if ann.name != "Screen" && !ann.name.ends_with(".Screen") {
        return;
    }
    if !scripting_enabled {
        for arg in &ann.args {
            if matches!(
                arg.name.as_deref(),
                Some("scriptModule") | Some("scriptUrls") | Some("script")
            ) {
                match &arg.value {
                    Expr::StringLit(s, _) if s.is_empty() => {}
                    Expr::NullLit(_) => {}
                    _ => {
                        sink.error(
                            "AE2102",
                            file,
                            arg.span,
                            "`@Screen(scriptModule = ...)` is not allowed because scripting is disabled.",
                        );
                    }
                }
            }
        }
    }
}

fn validate_fun_decl(
    f: &FunDecl,
    file: &str,
    allowed_symbols: &HashSet<String>,
    sink: &mut ComposeDiagnosticSink,
) {
    let in_composable = f.is_composable() || f.screen_annotation().is_some();
    let mut local_symbols = allowed_symbols.clone();
    for p in &f.params {
        local_symbols.insert(p.name.clone());
    }
    for stmt in &f.body {
        if let Stmt::LocalFun(lf) = stmt {
            local_symbols.insert(lf.name.clone());
        }
    }
    for stmt in &f.body {
        validate_stmt(stmt, file, &local_symbols, in_composable, false, sink);
    }
    if let Some(expr) = &f.expr_body {
        validate_expr(expr, file, &local_symbols, in_composable, false, sink);
    }
}

fn validate_class_decl(
    c: &ClassDecl,
    file: &str,
    allowed_symbols: &HashSet<String>,
    sink: &mut ComposeDiagnosticSink,
) {
    for p in &c.properties {
        if let Some(init) = &p.init {
            validate_expr(init, file, allowed_symbols, false, false, sink);
        }
    }
    for m in &c.methods {
        validate_fun_decl(m, file, allowed_symbols, sink);
    }
    if let Some(comp) = &c.companion {
        for p in &comp.properties {
            if let Some(init) = &p.init {
                validate_expr(init, file, allowed_symbols, false, false, sink);
            }
        }
        for m in &comp.methods {
            validate_fun_decl(m, file, allowed_symbols, sink);
        }
    }
}

fn validate_stmt(
    stmt: &Stmt,
    file: &str,
    allowed_symbols: &HashSet<String>,
    in_composable: bool,
    in_action_handler: bool,
    sink: &mut ComposeDiagnosticSink,
) {
    match stmt {
        Stmt::Prop(p) => {
            if let Some(init) = &p.init {
                validate_expr(init, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
        }
        Stmt::LocalFun(f) => validate_fun_decl(f, file, allowed_symbols, sink),
        Stmt::Assign { target, value, .. } => {
            validate_expr(target, file, allowed_symbols, in_composable, in_action_handler, sink);
            validate_expr(value, file, allowed_symbols, in_composable, in_action_handler, sink);
        }
        Stmt::If { cond, then_branch, else_branch, .. } => {
            validate_expr(cond, file, allowed_symbols, in_composable, in_action_handler, sink);
            for s in then_branch {
                validate_stmt(s, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
            for s in else_branch {
                validate_stmt(s, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
        }
        Stmt::When { subject, branches, .. } => {
            if let Some(subj) = subject {
                validate_expr(subj, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
            for b in branches {
                for s in &b.body {
                    validate_stmt(s, file, allowed_symbols, in_composable, in_action_handler, sink);
                }
            }
        }
        Stmt::For { iterable, body, .. } => {
            validate_expr(iterable, file, allowed_symbols, in_composable, in_action_handler, sink);
            for s in body {
                validate_stmt(s, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
        }
        Stmt::While { cond, body, span, .. } => {
            if in_action_handler {
                sink.error(
                    "AE2101",
                    file,
                    *span,
                    "`while` loops are not allowed in event handlers.",
                );
            } else if in_composable {
                sink.error(
                    "AE2004",
                    file,
                    *span,
                    "Imperative `while` loop inside a `@Composable` UI body is forbidden; use `LazyColumn { items(...) }` or `.forEach { ... }`.",
                );
            }
            validate_expr(cond, file, allowed_symbols, in_composable, in_action_handler, sink);
            for s in body {
                validate_stmt(s, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
        }
        Stmt::Return { value, .. } => {
            if let Some(v) = value {
                validate_expr(v, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
        }
        Stmt::Expr(e) => {
            validate_expr(e, file, allowed_symbols, in_composable, in_action_handler, sink)
        }
    }
}

fn validate_expr(
    expr: &Expr,
    file: &str,
    allowed_symbols: &HashSet<String>,
    in_composable: bool,
    in_action_handler: bool,
    sink: &mut ComposeDiagnosticSink,
) {
    match expr {
        Expr::StringTemplate(parts, _) => {
            for part in parts {
                if let StringPart::Interpolation(inner) = part {
                    validate_expr(
                        inner,
                        file,
                        allowed_symbols,
                        in_composable,
                        in_action_handler,
                        sink,
                    );
                }
            }
        }
        Expr::Unary { expr: inner, .. }
        | Expr::IsCheck { expr: inner, .. }
        | Expr::TypeCast { expr: inner, .. } => {
            validate_expr(inner, file, allowed_symbols, in_composable, in_action_handler, sink);
        }
        Expr::Binary { left, right, .. } => {
            validate_expr(left, file, allowed_symbols, in_composable, in_action_handler, sink);
            validate_expr(right, file, allowed_symbols, in_composable, in_action_handler, sink);
        }
        Expr::Member { target, .. } => {
            validate_expr(target, file, allowed_symbols, in_composable, in_action_handler, sink);
        }
        Expr::Index { target, index, .. } => {
            validate_expr(target, file, allowed_symbols, in_composable, in_action_handler, sink);
            validate_expr(index, file, allowed_symbols, in_composable, in_action_handler, sink);
        }
        Expr::Call { callee, args, trailing_lambda, span, .. } => {
            validate_call(
                callee,
                args,
                trailing_lambda.as_deref(),
                *span,
                file,
                allowed_symbols,
                in_composable,
                in_action_handler,
                sink,
            );
        }
        Expr::Lambda(l) => {
            for s in &l.body {
                validate_stmt(s, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
        }
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            validate_expr(cond, file, allowed_symbols, in_composable, in_action_handler, sink);
            for s in then_branch {
                validate_stmt(s, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
            for s in else_branch {
                validate_stmt(s, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
        }
        Expr::WhenExpr { subject, branches, .. } => {
            if let Some(subj) = subject {
                validate_expr(subj, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
            for b in branches {
                for s in &b.body {
                    validate_stmt(s, file, allowed_symbols, in_composable, in_action_handler, sink);
                }
            }
        }
        Expr::TryExpr { try_body, catch_body, .. } => {
            for s in try_body {
                validate_stmt(s, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
            for s in catch_body {
                validate_stmt(s, file, allowed_symbols, in_composable, in_action_handler, sink);
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_call(
    callee: &Expr,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    span: Span,
    file: &str,
    allowed_symbols: &HashSet<String>,
    in_composable: bool,
    in_action_handler: bool,
    sink: &mut ComposeDiagnosticSink,
) {
    let callee_name = expr_qualified_name(callee);

    // 1. Check blocking calls (`AE2003`)
    if matches!(callee_name.as_deref(), Some("sleep") | Some("Thread.sleep") | Some("runBlocking"))
    {
        sink.error(
            "AE2003",
            file,
            span,
            format!(
                "Forbidden blocking call `{}` inside a UI definition.",
                callee_name.as_deref().unwrap_or_default()
            ),
        );
    }

    // 2. Check forbidden platform bridge composables (`AE2002`) and side-effect hooks (`AE1002`)
    if let Some(name) = callee_name.as_deref() {
        if FORBIDDEN_COMPOSABLES.contains(&name) {
            sink.error(
                "AE2002",
                file,
                span,
                format!("Forbidden platform interop composable `{name}`."),
            );
        } else if in_composable && matches!(name, "DisposableEffect" | "SideEffect") {
            sink.error(
                "AE1002",
                file,
                span,
                format!(
                    "`{name}` is not supported in Aether Compose; use `LaunchedEffect(Unit) {{ ... }}` for mount-only initialization."
                ),
            );
        } else if in_composable && name == "LaunchedEffect" {
            let is_mount_only =
                !args.is_empty() && args.iter().all(|a| is_constant_effect_key(&a.value));
            let is_timer = trailing_lambda.is_some_and(|l| stmts_contain_delay(&l.body));
            if !is_mount_only && !is_timer {
                sink.error(
                    "AE1002",
                    file,
                    span,
                    "Reactive `LaunchedEffect` with dynamic keys is not supported; use `LaunchedEffect(Unit) { ... }` for mount-only initialization or trigger actions from event handlers.",
                );
            }
        } else if let Expr::Ident(ident, ident_span) = callee {
            if ident.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                && !allowed_symbols.contains(ident.as_str())
            {
                sink.error(
                    "AE2005",
                    file,
                    *ident_span,
                    format!(
                        "Unknown or unimported component `{ident}`. Import it explicitly or use a built-in Aether composable."
                    ),
                );
            }
        }
    }

    // 3. Check imperative calls in action handlers (`AE2101`)
    if in_action_handler {
        if let Some(name) = callee_name.as_deref() {
            if FORBIDDEN_IMPERATIVE_CALLS_IN_ACTIONS.contains(&name)
                || (name.starts_with("System.") && name != "System.currentTimeMillis")
                || name.starts_with("window.")
                || name.starts_with("document.")
                || name.starts_with("console.")
            {
                sink.error(
                    "AE2101",
                    file,
                    span,
                    format!("`{name}(...)` is not allowed in event handlers."),
                );
            }
        }
    }

    // 4. Check `Select(options = "...")` (`AE2004`, `AE2005`)
    if callee_name.as_deref() == Some("Select") {
        for arg in args {
            if arg.name.as_deref() == Some("options") {
                if let Expr::StringLit(s, arg_span) = &arg.value {
                    if s.contains(',') {
                        sink.warning(
                            "AE2004",
                            file,
                            *arg_span,
                            "Passing a comma-delimited string to `Select(options = ...)` is deprecated; use `listOf(...)` instead.",
                        );
                    } else {
                        sink.suggestion(
                            "AE2005",
                            file,
                            *arg_span,
                            "Passing a single string literal to `Select(options = ...)`; prefer `listOf(...)`.",
                        );
                    }
                }
            }
        }
    }

    // 5. Check `FilterChip` unsupported `leadingIcon` / `trailingIcon` (`AE2003`)
    if callee_name.as_deref() == Some("FilterChip") {
        for arg in args {
            if matches!(arg.name.as_deref(), Some("leadingIcon") | Some("trailingIcon")) {
                sink.warning(
                    "AE2003",
                    file,
                    arg.span,
                    format!(
                        "`FilterChip({})` is not supported and will be ignored.",
                        arg.name.as_deref().unwrap_or_default()
                    ),
                );
            }
        }
    }

    // 5b. Check 4-positional-argument `Modifier.padding(a, b, c, d)` (`AE2003`)
    if matches!(callee, Expr::Member { name, .. } if name == "padding")
        && args.len() == 4
        && args.iter().all(|a| a.name.is_none())
    {
        sink.warning(
            "AE2003",
            file,
            span,
            "4-positional-argument `Modifier.padding(a, b, c, d)` is ambiguous; use named arguments `Modifier.padding(start = ..., top = ..., end = ..., bottom = ...)`.",
        );
    }

    // 6. Check `Icon(...)` diagnostics (`AE1092`..`AE1096`)
    if callee_name.as_deref() == Some("Icon") {
        validate_icon_call(args, span, file, sink);
    }

    // 7. Check event handler arguments (`AE1011` if string literal, or recurse with
    //    `in_action_handler = true`)
    let is_modifier_event = matches!(
        callee,
        Expr::Member { name, .. }
            if matches!(
                name.as_str(),
                "clickable"
                    | "combinedClickable"
                    | "pointerInput"
                    | "onClick"
                    | "onTap"
                    | "onLongPress"
                    | "onDoubleTap"
                    | "onDrag"
                    | "onAppear"
                    | "onKeyDown"
            )
    );

    validate_expr(callee, file, allowed_symbols, in_composable, in_action_handler, sink);

    for arg in args {
        let is_event_arg = if is_modifier_event {
            (arg.name.is_none() && trailing_lambda.is_none())
                || arg.name.as_deref().is_some_and(|n| {
                    EVENT_HANDLER_NAMES.contains(&n) || n == "action" || n == "onClick"
                })
        } else {
            arg.name.as_deref().is_some_and(|n| EVENT_HANDLER_NAMES.contains(&n))
        };
        if is_event_arg {
            if matches!(arg.value, Expr::StringLit(_, _) | Expr::StringTemplate(_, _)) {
                sink.error(
                    "AE1011",
                    file,
                    arg.span,
                    "Event handler cannot be a string literal; pass a lambda `{ ... }`.",
                );
                continue;
            }
            validate_expr(&arg.value, file, allowed_symbols, in_composable, true, sink);
        } else {
            validate_expr(
                &arg.value,
                file,
                allowed_symbols,
                in_composable,
                in_action_handler,
                sink,
            );
        }
    }

    if let Some(lambda) = trailing_lambda {
        let is_launched_effect = callee_name.as_deref() == Some("LaunchedEffect");
        let child_in_composable = in_composable
            && !matches!(
                callee_name.as_deref(),
                Some(
                    "Canvas"
                        | "canvas"
                        | "remember"
                        | "rememberSaveable"
                        | "rememberDrawerState"
                        | "buildAnnotatedString"
                        | "semantics"
                        | "clearAndSetSemantics"
                        | "combinedClickable"
                        | "pointerInput"
                )
            );
        let lambda_is_event = is_modifier_event
            || matches!(
                callee_name.as_deref(),
                Some("clickable")
                    | Some("combinedClickable")
                    | Some("pointerInput")
                    | Some("onClick")
                    | Some("onTap")
                    | Some("LaunchedEffect")
                    | Some("rememberTool")
                    | Some("useTool")
            );
        for s in &lambda.body {
            if is_launched_effect {
                if let Stmt::While { cond, body, .. } = s {
                    if stmts_contain_delay(body) {
                        validate_expr(cond, file, allowed_symbols, child_in_composable, true, sink);
                        for inner in body {
                            validate_stmt(
                                inner,
                                file,
                                allowed_symbols,
                                child_in_composable,
                                true,
                                sink,
                            );
                        }
                        continue;
                    }
                }
                if let Stmt::If { cond, then_branch, else_branch, .. } = s {
                    if then_branch.iter().any(
                        |ts| matches!(ts, Stmt::While { body, .. } if stmts_contain_delay(body)),
                    ) {
                        validate_expr(cond, file, allowed_symbols, child_in_composable, true, sink);
                        for ts in then_branch {
                            if let Stmt::While { cond: wc, body: wb, .. } = ts {
                                validate_expr(
                                    wc,
                                    file,
                                    allowed_symbols,
                                    child_in_composable,
                                    true,
                                    sink,
                                );
                                for inner in wb {
                                    validate_stmt(
                                        inner,
                                        file,
                                        allowed_symbols,
                                        child_in_composable,
                                        true,
                                        sink,
                                    );
                                }
                            } else {
                                validate_stmt(
                                    ts,
                                    file,
                                    allowed_symbols,
                                    child_in_composable,
                                    true,
                                    sink,
                                );
                            }
                        }
                        for es in else_branch {
                            validate_stmt(
                                es,
                                file,
                                allowed_symbols,
                                child_in_composable,
                                true,
                                sink,
                            );
                        }
                        continue;
                    }
                }
            }
            validate_stmt(
                s,
                file,
                allowed_symbols,
                child_in_composable,
                in_action_handler || lambda_is_event,
                sink,
            );
        }
    }
}

fn is_delay_or_frame_callee(callee: &Expr) -> bool {
    expr_qualified_name(callee).is_some_and(|n| {
        matches!(n.as_str(), "delay" | "withFrameMillis" | "withFrameNanos")
            || n.ends_with(".delay")
            || n.ends_with(".withFrameMillis")
            || n.ends_with(".withFrameNanos")
    })
}

fn stmts_contain_delay(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Expr(Expr::Call { callee, .. }) => is_delay_or_frame_callee(callee),
        Stmt::Expr(Expr::TryExpr { try_body, catch_body, .. }) => {
            stmts_contain_delay(try_body) || stmts_contain_delay(catch_body)
        }
        Stmt::Prop(prop) => prop.init.as_ref().is_some_and(
            |init| matches!(init, Expr::Call { callee, .. } if is_delay_or_frame_callee(callee)),
        ),
        Stmt::If { then_branch, else_branch, .. } => {
            stmts_contain_delay(then_branch) || stmts_contain_delay(else_branch)
        }
        Stmt::When { branches, .. } => branches.iter().any(|b| stmts_contain_delay(&b.body)),
        Stmt::While { body, .. } | Stmt::For { body, .. } => stmts_contain_delay(body),
        _ => false,
    })
}

fn is_constant_effect_key(expr: &Expr) -> bool {
    match expr {
        Expr::Ident(id, _) => id == "Unit",
        Expr::BoolLit(_, _)
        | Expr::IntLit(_, _)
        | Expr::FloatLit(_, _)
        | Expr::StringLit(_, _)
        | Expr::NullLit(_) => true,
        _ => false,
    }
}

fn validate_icon_call(args: &[CallArg], span: Span, file: &str, sink: &mut ComposeDiagnosticSink) {
    for (idx, arg) in args.iter().enumerate() {
        let arg_name = arg.name.as_deref();
        if matches!(arg_name, Some("painter") | Some("bitmap")) {
            sink.error(
                "AE1095",
                file,
                arg.span,
                format!(
                    "`Icon({} = ...)` image icons are not supported; use a semantic icon name or `Icons.*`.",
                    arg_name.unwrap_or("painter")
                ),
            );
            return;
        }
        if arg_name == Some("fill") {
            let qname = expr_qualified_name(&arg.value).unwrap_or_default();
            if !matches!(
                qname.as_str(),
                "IconFill.Outline" | "IconFill.Filled" | "IconFill.Unspecified"
            ) {
                sink.error(
                    "AE1092",
                    file,
                    arg.span,
                    "`Icon(fill = ...)` must be a qualified `IconFill.Outline`, `IconFill.Filled`, or `IconFill.Unspecified`.",
                );
            }
        }
        if idx == 0 && matches!(arg_name, None | Some("name") | Some("imageVector")) {
            match &arg.value {
                Expr::IntLit(_, _)
                | Expr::FloatLit(_, _)
                | Expr::BoolLit(_, _)
                | Expr::NullLit(_) => {
                    sink.error(
                        "AE1096",
                        file,
                        arg.span,
                        "Icon reference must be a semantic icon name string or `Icons.*` property.",
                    );
                }
                Expr::StringLit(name, s) => {
                    if !name.starts_with("sf:")
                        && !name.starts_with("material:")
                        && !KNOWN_SEMANTIC_ICONS.iter().any(|k| k.eq_ignore_ascii_case(name))
                    {
                        sink.warning(
                            "AE1093",
                            file,
                            *s,
                            format!("Icon `{name}` is not in `core/styles/icons.json`."),
                        );
                    }
                }
                other => {
                    if let Some(qname) = expr_qualified_name(other) {
                        if qname.starts_with("Icons.Rounded.")
                            || qname.starts_with("Icons.Sharp.")
                            || qname.starts_with("Icons.TwoTone.")
                        {
                            sink.warning(
                                "AE1094",
                                file,
                                arg.span,
                                format!(
                                    "`{qname}` sets the icon style, which is set app-wide by the `icon-style.family` token."
                                ),
                            );
                        }
                        if qname.starts_with("Icons.") {
                            let icon_tail = qname.rsplit('.').next().unwrap_or_default();
                            let snake = camel_to_snake(icon_tail);
                            if !KNOWN_SEMANTIC_ICONS.iter().any(|k| {
                                k.eq_ignore_ascii_case(icon_tail) || k.eq_ignore_ascii_case(&snake)
                            }) {
                                sink.warning(
                                    "AE1093",
                                    file,
                                    arg.span,
                                    format!("Icon `{qname}` is not in `core/styles/icons.json`."),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    let _ = span;
}

fn expr_qualified_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ident(n, _) => Some(n.clone()),
        Expr::Member { target, name, .. } => {
            let mut prefix = expr_qualified_name(target)?;
            prefix.push('.');
            prefix.push_str(name);
            Some(prefix)
        }
        _ => None,
    }
}

fn camel_to_snake(s: &str) -> String {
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
