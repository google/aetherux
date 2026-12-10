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

//! Static AST validation enforcing Aether SwiftUI sandbox, concurrency, and
//! Zero-JS guardrails (`AE1002`, `AE1011`, `AE1057`, `AE1060`,
//! `AE1092`..`AE1100`, `AE2001`..`AE2005`, `AE2101`, `AE2102`).

use crate::ast::{
    Attribute, BinOp, CallArg, ClosureExpr, ConditionItem, Expr, FuncDecl, PropDecl, Stmt,
    StringPart, StructDecl, SwiftFile, TopDecl, TypeDeclKind,
};
use crate::diag::{Span, SwiftDiagnosticSink};
use std::collections::{HashMap, HashSet};

const FORBIDDEN_IMPORTS: &[&str] = &[
    "UIKit",
    "AppKit",
    "WatchKit",
    "WebKit",
    "Combine",
    "CoreData",
    "SwiftData",
    "Darwin",
    "POSIX",
    "Glibc",
    "Network",
    "Security",
    "Metal",
    "MetalKit",
    "SceneKit",
    "SpriteKit",
    "ARKit",
    "RealityKit",
];

const FORBIDDEN_INTEROP_TYPES: &[&str] = &[
    "UIViewRepresentable",
    "UIViewControllerRepresentable",
    "NSViewRepresentable",
    "NSViewControllerRepresentable",
    "UIHostingController",
    "NSHostingView",
    "UIView",
    "UIViewController",
    "NSView",
    "NSViewController",
    "WKWebView",
];

const FOREIGN_DIALECT_CALLS: &[&str] = &[
    "useState",
    "useEffect",
    "useStorage",
    "useSession",
    "remember",
    "mutableStateOf",
    "mutableStateListOf",
    "StatelessWidget",
    "StatefulWidget",
];

const FORBIDDEN_OS_SINGLETONS: &[&str] =
    &["URLSession", "FileManager", "UserDefaults", "NotificationCenter", "Process"];

const FORBIDDEN_IMPERATIVE_ACTION_CALLS: &[&str] = &[
    "print",
    "debugPrint",
    "NSLog",
    "dump",
    "eval",
    "URLSession",
    "FileManager",
    "Process",
    "exit",
    "abort",
];

const ACTION_MODIFIER_OR_PARAM_NAMES: &[&str] = &[
    "action",
    "onTapGesture",
    "onLongPressGesture",
    "onSubmit",
    "onEditingChanged",
    "onCommit",
    "onAppear",
    "onDisappear",
    "onChange",
    "onDrag",
    "onDrop",
    "onRefresh",
    "onDelete",
    "onMove",
    "onOpenURL",
    "onTap",
    "onClick",
    "onNextTrack",
    "onPreviousTrack",
    "onNotification",
];

const BUILTIN_SWIFTUI_SYMBOLS: &[&str] = &[
    // Layout & containers
    "VStack",
    "HStack",
    "ZStack",
    "LazyVStack",
    "LazyHStack",
    "LazyVGrid",
    "LazyHGrid",
    "Grid",
    "GridRow",
    "GridItem",
    "ScrollView",
    "ScrollViewReader",
    "List",
    "Form",
    "Section",
    "Group",
    "GroupBox",
    "DisclosureGroup",
    "OutlineGroup",
    "NavigationStack",
    "NavigationView",
    "NavigationSplitView",
    "NavigationLink",
    "TabView",
    "Tab",
    "Spacer",
    "Divider",
    "FlowLayout",
    "GeometryReader",
    "ViewThatFits",
    "EmptyView",
    "AnyView",
    "TupleView",
    "ForEach",
    "TimelineView",
    "ToolbarItem",
    "ToolbarItemGroup",
    "ContentUnavailableView",
    // Typography & rich text
    "Text",
    "Label",
    "Link",
    "AttributedString",
    "LocalizedStringKey",
    // Controls & inputs
    "Button",
    "EditButton",
    "PasteButton",
    "ShareLink",
    "TextField",
    "SecureField",
    "TextEditor",
    "Toggle",
    "Slider",
    "Stepper",
    "Picker",
    "DatePicker",
    "ColorPicker",
    "ProgressView",
    "Gauge",
    "Menu",
    "ControlGroup",
    "LabeledContent",
    // Shapes, graphics, media & tables
    "Circle",
    "Ellipse",
    "Rectangle",
    "RoundedRectangle",
    "UnevenRoundedRectangle",
    "Capsule",
    "ContainerRelativeShape",
    "AnyShape",
    "Path",
    "Canvas",
    "Image",
    "AsyncImage",
    "VideoPlayer",
    "AVPlayer",
    "Table",
    "TableColumn",
    "TableRow",
    "TableHeaderRow",
    "TableSection",
    // Styling, colors, fonts & geometry types
    "Color",
    "LinearGradient",
    "RadialGradient",
    "AngularGradient",
    "EllipticalGradient",
    "Gradient",
    "AnyGradient",
    "Material",
    "Font",
    "Alignment",
    "HorizontalAlignment",
    "VerticalAlignment",
    "Edge",
    "EdgeInsets",
    "UnitPoint",
    "Angle",
    "CGSize",
    "CGPoint",
    "CGRect",
    "CGFloat",
    "StrokeStyle",
    "FillStyle",
    "ShadowStyle",
    "ContentMode",
    "Axis",
    "Visibility",
    "SubmitLabel",
    "KeyboardType",
    "TextAlignment",
    "Animation",
    "AnyTransition",
    "Transaction",
    "ColorScheme",
    "Locale",
    "Namespace",
    "PreviewProvider",
    "NavigationPath",
    "DismissAction",
    "OpenURLAction",
    "ToolbarPlacement",
    "ToolbarItemPlacement",
    "ScrollViewProxy",
    "GraphicsContext",
    "TimelineSchedule",
    // Swift standard & Foundation value types
    "String",
    "Substring",
    "Character",
    "Int",
    "Int8",
    "Int16",
    "Int32",
    "Int64",
    "UInt",
    "Double",
    "Float",
    "Bool",
    "Array",
    "Dictionary",
    "Set",
    "Optional",
    "Result",
    "Range",
    "ClosedRange",
    "UUID",
    "URL",
    "Date",
    "Decimal",
    "NumberFormatter",
    "DateFormatter",
    "RelativeDateTimeFormatter",
    "ListFormatter",
    "Task",
    "Duration",
    "DispatchQueue",
    // Aether cross-platform semantic & native view extensions
    "Screen",
    "Box",
    "Card",
    "Badge",
    "Chip",
    "Avatar",
    "Dialog",
    "Drawer",
    "SegmentedControl",
    "Input",
    "Select",
    "Option",
    "Switch",
    "Checkbox",
    "Radio",
    "ActivityIndicator",
    "Html",
    "HTML",
    "Iframe",
    "Video",
    "Audio",
    "MediaSession",
    "MediaBackground",
    "Pip",
    "Icon",
    "IconFill",
    "Svg",
    "SVG",
    "Animate",
    "AetherTrans",
    "AnimateTransform",
    "NativeView",
    "NativeChart",
    "NativeVideoPlayer",
    "NativeMarkdown",
    "NativeWebView",
    "MapMarker",
    "CameraView",
    // System QR / barcode scanner (twostraws/CodeScanner API and VisionKit).
    "CodeScannerView",
    "ScanResult",
    "ScanError",
    "ScanMode",
    "DataScannerViewController",
    "DataScannerViewControllerDelegate",
    "RecognizedItem",
    "AVMetadataObject",
    "LazyView",
    "Suspense",
    "ErrorBoundary",
    "DragGesture",
    "TapGesture",
    "LongPressGesture",
    "MagnificationGesture",
    "RotationGesture",
    "CharacterSet",
    "FocusState",
    "SensoryFeedback",
    "UIPasteboard",
    "UIImpactFeedbackGenerator",
    "UINotificationFeedbackGenerator",
    "UISelectionFeedbackGenerator",
    "WebView",
    // iOS 26 WebKit for SwiftUI (`WebView(page)` + `page.load(html:)`).
    "WebPage",
    "URLRequest",
    "ScriptCanvas",
    "DataTable",
    "DataTableRow",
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
    "SvgAnimate",
    "SvgAnimateTransform",
    "Aether",
    "AetherTheme",
    "McpApp",
    "AetherTool",
];

struct ValidateCtx<'a> {
    file: &'a str,
    allowed_symbols: &'a HashSet<String>,
    icons_config: &'a aether_common::icons_config::IconsConfig,
    state_vars: HashSet<String>,
    scripting_enabled: bool,
    screen_untrusted: bool,
    in_view_builder: bool,
    in_action_closure: bool,
    /// iOS 26 WebKit `@State private var page = WebPage()` handles in the enclosing view.
    web_pages: HashSet<String>,
    /// Inside a `.onAppear` / `.task` closure, where `page.load(...)` sets what `WebView(page)`
    /// shows.
    in_lifecycle_closure: bool,
}

/// Validates a parsed [`SwiftFile`] AST and emits diagnostics into `sink`.
pub fn validate_swift_file(
    ast: &SwiftFile,
    file: &str,
    known_workspace_components: &HashSet<String>,
    scripting_enabled: bool,
    sink: &mut SwiftDiagnosticSink,
) {
    validate_swift_file_with_icons(
        ast,
        file,
        known_workspace_components,
        scripting_enabled,
        &aether_common::icons_config::IconsConfig::default(),
        sink,
    );
}

/// Validates a parsed [`SwiftFile`] AST with app [`aether_common::icons_config::IconsConfig`]
/// and emits diagnostics into `sink`.
pub fn validate_swift_file_with_icons(
    ast: &SwiftFile,
    file: &str,
    known_workspace_components: &HashSet<String>,
    scripting_enabled: bool,
    icons_config: &aether_common::icons_config::IconsConfig,
    sink: &mut SwiftDiagnosticSink,
) {
    let mut allowed_symbols: HashSet<String> =
        BUILTIN_SWIFTUI_SYMBOLS.iter().map(|s| (*s).to_string()).collect();
    for sym in known_workspace_components {
        allowed_symbols.insert(sym.clone());
    }
    for pkg in aether_native_view_registry::builtin_packages() {
        allowed_symbols.insert(pkg.component().to_string());
        allowed_symbols.extend(pkg.aliases("swiftui").map(str::to_string));
    }

    // 1. Validate imports (`AE2002`). Allow `import UIKit` when the file uses one of the supported
    //    UIKit clipboard/haptic shims (`UIPasteboard`, `UIImpactFeedbackGenerator`, etc.).
    let uses_uikit_shim = [
        "UIPasteboard",
        "UIImpactFeedbackGenerator",
        "UINotificationFeedbackGenerator",
        "UISelectionFeedbackGenerator",
    ]
    .iter()
    .any(|sym| crate::lower::file_references_ident(ast, sym));
    // `import WebKit` is allowed for its declarative SwiftUI views (iOS 26 `WebView` / `WebPage`).
    let uses_webkit_swiftui =
        ["WebView", "WebPage"].iter().any(|sym| crate::lower::file_references_ident(ast, sym));
    for imp in &ast.imports {
        let root_mod = imp.path.split('.').next().unwrap_or(imp.path.as_str());
        let allowed_shim = (root_mod == "UIKit" && uses_uikit_shim)
            || (root_mod == "WebKit" && uses_webkit_swiftui);
        if FORBIDDEN_IMPORTS.contains(&root_mod) && !allowed_shim {
            sink.error(
                "AE2002",
                file,
                imp.span,
                format!(
                    "Import `{}` is platform-specific and not allowed in Aether SwiftUI screens.",
                    imp.path
                ),
            );
        }
        if let Some(last) = imp.path.rsplit('.').next() {
            allowed_symbols.insert(last.to_string());
        }
    }

    // 2. Collect local declarations into `allowed_symbols` and check entry-point presence
    //    (`AE2001`)
    let mut has_entry_point = false;
    let mut screen_untrusted = false;

    for decl in &ast.declarations {
        collect_declared_symbols(
            decl,
            &mut allowed_symbols,
            &mut has_entry_point,
            &mut screen_untrusted,
        );
    }

    if !has_entry_point && !sink.has_errors() {
        sink.error(
            "AE2001",
            file,
            Span::new(1, 1, 0, 1),
            "No `struct Name: View` or `@ViewBuilder func` found in Swift layout file.",
        );
    }

    // 3. Validate attributes, types, functions, and top-level properties
    for decl in &ast.declarations {
        validate_top_decl(
            decl,
            file,
            &allowed_symbols,
            icons_config,
            scripting_enabled,
            screen_untrusted,
            sink,
        );
    }

    // 4. Validate empty `body` / `@ViewBuilder` (`AE1060`) and direct/mutual View recursion
    //    (`AE1057`)
    validate_view_graph(ast, file, sink);
}

fn collect_declared_symbols(
    decl: &TopDecl,
    allowed_symbols: &mut HashSet<String>,
    has_entry_point: &mut bool,
    screen_untrusted: &mut bool,
) {
    match decl {
        TopDecl::Struct(s) => {
            allowed_symbols.insert(s.name.clone());
            if s.is_view() || s.screen_attribute().is_some() || s.mcp_app_attribute().is_some() {
                *has_entry_point = true;
            }
            if let Some(scr) = s.screen_attribute() {
                if is_screen_attr_untrusted(scr) {
                    *screen_untrusted = true;
                }
            }
            for nested in &s.nested_types {
                collect_declared_symbols(
                    nested,
                    allowed_symbols,
                    has_entry_point,
                    screen_untrusted,
                );
            }
        }
        TopDecl::Enum(e) => {
            allowed_symbols.insert(e.name.clone());
            for nested in &e.nested_types {
                collect_declared_symbols(
                    nested,
                    allowed_symbols,
                    has_entry_point,
                    screen_untrusted,
                );
            }
        }
        TopDecl::Extension(ext) => {
            for m in &ext.methods {
                allowed_symbols.insert(m.name.clone());
            }
            for nested in &ext.nested_types {
                collect_declared_symbols(
                    nested,
                    allowed_symbols,
                    has_entry_point,
                    screen_untrusted,
                );
            }
        }
        TopDecl::Func(f) => {
            allowed_symbols.insert(f.name.clone());
            if f.is_view_builder() || f.screen_attribute().is_some() {
                *has_entry_point = true;
            }
            if let Some(scr) = f.screen_attribute() {
                if is_screen_attr_untrusted(scr) {
                    *screen_untrusted = true;
                }
            }
        }
        TopDecl::Prop(p) => {
            allowed_symbols.insert(p.name.clone());
        }
        TopDecl::TypeAlias(ta) => {
            allowed_symbols.insert(ta.name.clone());
        }
    }
}

fn is_screen_attr_untrusted(attr: &Attribute) -> bool {
    attr.args.iter().any(|a| {
        a.label.as_deref() == Some("trusted") && matches!(a.value, Expr::BoolLit(false, _))
    })
}

fn validate_screen_and_mcp_attributes(
    attrs: &[Attribute],
    file: &str,
    scripting_enabled: bool,
    sink: &mut SwiftDiagnosticSink,
) {
    for attr in attrs {
        if attr.name == "Screen" || attr.name.ends_with(".Screen") {
            if !scripting_enabled
                && attr.args.iter().any(|a| a.label.as_deref() == Some("scriptModule"))
            {
                sink.error(
                    "AE2102",
                    file,
                    attr.span,
                    "`@Screen(scriptModule: ...)` is not allowed when scripting is disabled.",
                );
            }
        }
        if attr.name == "McpApp" || attr.name.ends_with(".McpApp") {
            let uri_arg =
                attr.args.iter().find(|a| a.label.as_deref() == Some("uri") || a.label.is_none());
            if let Some(arg) = uri_arg {
                if let Expr::StringLit(uri, _) = &arg.value {
                    if !uri.starts_with("ui://") {
                        sink.error(
                            "AE1100",
                            file,
                            arg.span,
                            format!("Invalid `@McpApp` URI `{uri}`; URI scheme must be `ui://`."),
                        );
                    }
                }
            }
        }
    }
}

fn validate_top_decl(
    decl: &TopDecl,
    file: &str,
    allowed_symbols: &HashSet<String>,
    icons_config: &aether_common::icons_config::IconsConfig,
    scripting_enabled: bool,
    screen_untrusted: bool,
    sink: &mut SwiftDiagnosticSink,
) {
    match decl {
        TopDecl::Struct(s) => validate_struct_decl(
            s,
            file,
            allowed_symbols,
            icons_config,
            scripting_enabled,
            screen_untrusted,
            sink,
        ),
        TopDecl::Enum(e) => {
            validate_screen_and_mcp_attributes(&e.attributes, file, scripting_enabled, sink);
            // Enums lower to their raw values (strings / numbers), so payload-carrying cases
            // like `case loaded(Int)` cannot be represented or pattern-matched faithfully.
            for c in e.cases.iter().filter(|c| !c.associated_params.is_empty()) {
                sink.error(
                    "AE2002",
                    file,
                    c.span,
                    format!(
                        "Enum case `{}.{}` has associated values, which are not supported in Aether SwiftUI screens; use a plain case plus a separate `@State` (or a `struct`) for the payload.",
                        e.name, c.name
                    ),
                );
            }
            let ctx = ValidateCtx {
                file,
                allowed_symbols,
                icons_config,
                state_vars: HashSet::new(),
                scripting_enabled,
                screen_untrusted,
                in_view_builder: false,
                in_action_closure: false,
                web_pages: HashSet::new(),
                in_lifecycle_closure: false,
            };
            for p in &e.properties {
                validate_prop_decl(p, &ctx, sink);
            }
            for m in &e.methods {
                validate_func_decl(m, &ctx, sink);
            }
            for n in &e.nested_types {
                validate_top_decl(
                    n,
                    file,
                    allowed_symbols,
                    icons_config,
                    scripting_enabled,
                    screen_untrusted,
                    sink,
                );
            }
        }
        TopDecl::Extension(ext) => {
            if FORBIDDEN_INTEROP_TYPES.iter().any(|f| ext.conformances.iter().any(|c| c == f)) {
                sink.error(
                    "AE2002",
                    file,
                    ext.span,
                    format!(
                        "Extension on `{}` conforms to a platform interop protocol, which is not supported.",
                        ext.target_type
                    ),
                );
            }
            let ctx = ValidateCtx {
                file,
                allowed_symbols,
                icons_config,
                state_vars: HashSet::new(),
                scripting_enabled,
                screen_untrusted,
                in_view_builder: false,
                in_action_closure: false,
                web_pages: HashSet::new(),
                in_lifecycle_closure: false,
            };
            for p in &ext.properties {
                validate_prop_decl(p, &ctx, sink);
            }
            for m in &ext.methods {
                validate_func_decl(m, &ctx, sink);
            }
            for n in &ext.nested_types {
                validate_top_decl(
                    n,
                    file,
                    allowed_symbols,
                    icons_config,
                    scripting_enabled,
                    screen_untrusted,
                    sink,
                );
            }
        }
        TopDecl::Func(f) => {
            validate_screen_and_mcp_attributes(&f.attributes, file, scripting_enabled, sink);
            let ctx = ValidateCtx {
                file,
                allowed_symbols,
                icons_config,
                state_vars: HashSet::new(),
                scripting_enabled,
                screen_untrusted,
                in_view_builder: f.is_view_builder(),
                in_action_closure: false,
                web_pages: HashSet::new(),
                in_lifecycle_closure: false,
            };
            validate_func_decl(f, &ctx, sink);
        }
        TopDecl::Prop(p) => {
            let ctx = ValidateCtx {
                file,
                allowed_symbols,
                icons_config,
                state_vars: HashSet::new(),
                scripting_enabled,
                screen_untrusted,
                in_view_builder: false,
                in_action_closure: false,
                web_pages: HashSet::new(),
                in_lifecycle_closure: false,
            };
            validate_prop_decl(p, &ctx, sink);
        }
        TopDecl::TypeAlias(_) => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_struct_decl(
    s: &StructDecl,
    file: &str,
    allowed_symbols: &HashSet<String>,
    icons_config: &aether_common::icons_config::IconsConfig,
    scripting_enabled: bool,
    parent_untrusted: bool,
    sink: &mut SwiftDiagnosticSink,
) {
    validate_screen_and_mcp_attributes(&s.attributes, file, scripting_enabled, sink);

    let local_untrusted =
        parent_untrusted || s.screen_attribute().is_some_and(is_screen_attr_untrusted);

    // Forbid `UIViewRepresentable`, `UIViewController`, etc. (`AE2002`). A representable
    // wrapping VisionKit's `DataScannerViewController` lowers to the system scanner.
    let is_scanner_wrapper = crate::lower::code_scanner::is_data_scanner_wrapper(s);
    for conf in s.conformances.iter().filter(|_| !is_scanner_wrapper) {
        let base = conf.split('<').next().unwrap_or(conf).trim();
        if FORBIDDEN_INTEROP_TYPES.contains(&base) {
            sink.error(
                "AE2002",
                file,
                s.span,
                format!(
                    "`{}` conforms to/inherits from platform interop type `{base}`; use pure SwiftUI `View`s or registered Aether Native Views.",
                    s.name
                ),
            );
        }
    }
    if s.kind == TypeDeclKind::Class
        && s.conformances.iter().any(|c| c == "View" || c == "SwiftUI.View")
    {
        sink.error(
            "AE2001",
            file,
            s.span,
            format!("SwiftUI `View` `{}` must be declared as a `struct`, not a `class`.", s.name),
        );
    }

    if s.is_view() && s.body_property().is_none() {
        sink.error(
            "AE2001",
            file,
            s.span,
            format!("SwiftUI `View` struct `{}` is missing `var body: some View`.", s.name),
        );
    }

    let mut state_vars = HashSet::new();
    let mut web_pages_or_empty: HashSet<String> = HashSet::new();
    for prop in &s.properties {
        if prop.has_attribute("State")
            && matches!(&prop.init, Some(Expr::Call { callee, .. })
                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "WebPage"))
        {
            web_pages_or_empty.insert(prop.name.clone());
        }
        if prop.has_attribute("State")
            || prop.has_attribute("Binding")
            || prop.has_attribute("AppStorage")
            || prop.has_attribute("SceneStorage")
            || prop.has_attribute("FocusState")
        {
            state_vars.insert(prop.name.clone());
        }
        if prop.has_attribute("AetherTool") {
            validate_tool_args(&prop.attributes[0].args, prop.span, file, local_untrusted, sink);
        }
    }

    // Extend allowed symbols with helper methods on `self`
    let mut struct_allowed = allowed_symbols.clone();
    for m in &s.methods {
        struct_allowed.insert(m.name.clone());
    }

    for prop in &s.properties {
        let is_body = s.is_view() && prop.name == "body" && prop.getter.is_some();
        let is_vb_prop = is_body
            || prop.has_attribute("ViewBuilder")
            || prop.type_ann.as_deref().is_some_and(|t| t == "some View");
        let ctx = ValidateCtx {
            file,
            allowed_symbols: &struct_allowed,
            icons_config,
            state_vars: state_vars.clone(),
            scripting_enabled,
            screen_untrusted: local_untrusted,
            in_view_builder: is_vb_prop,
            in_action_closure: false,
            web_pages: web_pages_or_empty.clone(),
            in_lifecycle_closure: false,
        };
        validate_prop_decl(prop, &ctx, sink);
    }

    for m in &s.methods {
        let ctx = ValidateCtx {
            file,
            allowed_symbols: &struct_allowed,
            icons_config,
            state_vars: state_vars.clone(),
            scripting_enabled,
            screen_untrusted: local_untrusted,
            in_view_builder: m.is_view_builder(),
            in_action_closure: false,
            web_pages: web_pages_or_empty.clone(),
            in_lifecycle_closure: false,
        };
        validate_func_decl(m, &ctx, sink);
    }

    for nested in &s.nested_types {
        validate_top_decl(
            nested,
            file,
            &struct_allowed,
            icons_config,
            scripting_enabled,
            local_untrusted,
            sink,
        );
    }
}

fn validate_prop_decl(prop: &PropDecl, ctx: &ValidateCtx<'_>, sink: &mut SwiftDiagnosticSink) {
    for attr in &prop.attributes {
        for arg in &attr.args {
            validate_expr(&arg.value, ctx, sink);
        }
    }
    if let Some(init) = &prop.init {
        let mut init_ctx = ValidateCtx {
            in_view_builder: false,
            state_vars: ctx.state_vars.clone(),
            web_pages: ctx.web_pages.clone(),
            ..*ctx
        };
        init_ctx.in_action_closure = ctx.in_action_closure;
        validate_expr(init, &init_ctx, sink);
    }
    if let Some(getter) = &prop.getter {
        for stmt in getter {
            validate_stmt(stmt, ctx, sink);
        }
    }
    if let Some((_, setter_body)) = &prop.setter {
        let setter_ctx = ValidateCtx {
            in_view_builder: false,
            state_vars: ctx.state_vars.clone(),
            web_pages: ctx.web_pages.clone(),
            ..*ctx
        };
        for stmt in setter_body {
            validate_stmt(stmt, &setter_ctx, sink);
        }
    }
    if let Some((_, did_set_body)) = &prop.did_set {
        let obs_ctx = ValidateCtx {
            in_view_builder: false,
            state_vars: ctx.state_vars.clone(),
            web_pages: ctx.web_pages.clone(),
            ..*ctx
        };
        for stmt in did_set_body {
            validate_stmt(stmt, &obs_ctx, sink);
        }
    }
}

fn validate_func_decl(func: &FuncDecl, ctx: &ValidateCtx<'_>, sink: &mut SwiftDiagnosticSink) {
    let fn_ctx = ValidateCtx {
        in_view_builder: func.is_view_builder(),
        state_vars: ctx.state_vars.clone(),
        web_pages: ctx.web_pages.clone(),
        ..*ctx
    };
    for p in &func.params {
        if let Some(def) = &p.default_value {
            validate_expr(def, &fn_ctx, sink);
        }
    }
    for stmt in &func.body {
        validate_stmt(stmt, &fn_ctx, sink);
    }
}

fn validate_stmt(stmt: &Stmt, ctx: &ValidateCtx<'_>, sink: &mut SwiftDiagnosticSink) {
    match stmt {
        Stmt::Prop(p) => validate_prop_decl(p, ctx, sink),
        Stmt::LocalFunc(f) => validate_func_decl(f, ctx, sink),
        Stmt::Assign { target, value, .. } => {
            validate_expr(target, ctx, sink);
            validate_expr(value, ctx, sink);
        }
        Stmt::If { conditions, then_branch, else_branch, .. } => {
            for c in conditions {
                validate_condition_item(c, ctx, sink);
            }
            for s in then_branch {
                validate_stmt(s, ctx, sink);
            }
            for s in else_branch {
                validate_stmt(s, ctx, sink);
            }
        }
        Stmt::Guard { conditions, else_branch, .. } => {
            for c in conditions {
                validate_condition_item(c, ctx, sink);
            }
            for s in else_branch {
                validate_stmt(s, ctx, sink);
            }
        }
        Stmt::Switch { subject, cases, .. } => {
            validate_expr(subject, ctx, sink);
            for c in cases {
                for (_, guard) in &c.items {
                    if let Some(g) = guard {
                        validate_expr(g, ctx, sink);
                    }
                }
                for s in &c.body {
                    validate_stmt(s, ctx, sink);
                }
            }
        }
        Stmt::For { iterable, where_clause, body, span, .. } => {
            if ctx.in_view_builder {
                sink.error(
                    "AE2004",
                    ctx.file,
                    *span,
                    "Imperative `for ... in` loop is not allowed directly inside `@ViewBuilder`; use `ForEach(items) { item in ... }`.",
                );
            }
            validate_expr(iterable, ctx, sink);
            if let Some(w) = where_clause {
                validate_expr(w, ctx, sink);
            }
            for s in body {
                validate_stmt(s, ctx, sink);
            }
        }
        Stmt::While { conditions, body, span } => {
            if ctx.in_view_builder {
                sink.error(
                    "AE2004",
                    ctx.file,
                    *span,
                    "Imperative `while` loop is not allowed inside `@ViewBuilder`; use `ForEach(items) { ... }`.",
                );
            }
            for c in conditions {
                validate_condition_item(c, ctx, sink);
            }
            for s in body {
                validate_stmt(s, ctx, sink);
            }
        }
        Stmt::RepeatWhile { body, cond, span } => {
            if ctx.in_view_builder {
                sink.error(
                    "AE2004",
                    ctx.file,
                    *span,
                    "Imperative `repeat { ... } while` loop is not allowed inside `@ViewBuilder`; use `ForEach(items) { ... }`.",
                );
            }
            for s in body {
                validate_stmt(s, ctx, sink);
            }
            validate_expr(cond, ctx, sink);
        }
        Stmt::DoCatch { do_body, catch_clauses, .. } => {
            for s in do_body {
                validate_stmt(s, ctx, sink);
            }
            for (_, cb) in catch_clauses {
                for s in cb {
                    validate_stmt(s, ctx, sink);
                }
            }
        }
        Stmt::Defer { body, .. } => {
            for s in body {
                validate_stmt(s, ctx, sink);
            }
        }
        Stmt::Return { value: Some(v), .. } => validate_expr(v, ctx, sink),
        Stmt::Return { value: None, .. }
        | Stmt::Break(_)
        | Stmt::Continue(_)
        | Stmt::Fallthrough(_) => {}
        Stmt::Expr(e) => validate_expr(e, ctx, sink),
    }
}

fn validate_condition_item(
    item: &ConditionItem,
    ctx: &ValidateCtx<'_>,
    sink: &mut SwiftDiagnosticSink,
) {
    let cond_ctx = ValidateCtx {
        in_view_builder: false,
        state_vars: ctx.state_vars.clone(),
        web_pages: ctx.web_pages.clone(),
        ..*ctx
    };
    match item {
        ConditionItem::Bool(e) => validate_expr(e, &cond_ctx, sink),
        ConditionItem::Let { value: Some(v), .. } => validate_expr(v, &cond_ctx, sink),
        ConditionItem::Case { value, .. } => validate_expr(value, &cond_ctx, sink),
        ConditionItem::Let { value: None, .. } | ConditionItem::Available { .. } => {}
    }
}

fn validate_expr(expr: &Expr, ctx: &ValidateCtx<'_>, sink: &mut SwiftDiagnosticSink) {
    match expr {
        Expr::StringTemplate(parts, _) => {
            let sub_ctx = ValidateCtx {
                in_view_builder: false,
                state_vars: ctx.state_vars.clone(),
                web_pages: ctx.web_pages.clone(),
                ..*ctx
            };
            for part in parts {
                if let StringPart::Interpolation(sub) = part {
                    validate_expr(sub, &sub_ctx, sink);
                }
            }
        }
        Expr::ArrayLit(items, _) => {
            let sub_ctx = ValidateCtx {
                in_view_builder: false,
                state_vars: ctx.state_vars.clone(),
                web_pages: ctx.web_pages.clone(),
                ..*ctx
            };
            for it in items {
                validate_expr(it, &sub_ctx, sink);
            }
        }
        Expr::DictLit(pairs, _) => {
            let sub_ctx = ValidateCtx {
                in_view_builder: false,
                state_vars: ctx.state_vars.clone(),
                web_pages: ctx.web_pages.clone(),
                ..*ctx
            };
            for (k, v) in pairs {
                validate_expr(k, &sub_ctx, sink);
                validate_expr(v, &sub_ctx, sink);
            }
        }
        Expr::Tuple(elems, _) => {
            for (_, v) in elems {
                validate_expr(v, ctx, sink);
            }
        }
        Expr::Ident(name, span) => {
            if name == "Modifier" {
                sink.error(
                    "AE2002",
                    ctx.file,
                    *span,
                    "Compose `Modifier` is not supported in SwiftUI; chain SwiftUI view modifiers (`.padding(...)`, `.frame(...)`, `.background(...)`).",
                );
            } else if FORBIDDEN_OS_SINGLETONS.contains(&name.as_str()) {
                sink.error(
                    "AE2002",
                    ctx.file,
                    *span,
                    format!(
                        "Imperative OS API `{name}` is not allowed in Aether SwiftUI screens; use `@AetherQuery`, `@AppStorage`, or `Aether.host(...)`."
                    ),
                );
            } else if name == "DispatchSemaphore" {
                sink.error(
                    "AE2003",
                    ctx.file,
                    *span,
                    "Forbidden blocking primitive `DispatchSemaphore` in Aether SwiftUI screen.",
                );
            }
        }
        Expr::Binding { target, .. }
        | Expr::Unary { expr: target, .. }
        | Expr::IsType { expr: target, .. }
        | Expr::TypeCast { expr: target, .. }
        | Expr::Try { expr: target, .. }
        | Expr::Await { expr: target, .. } => {
            validate_expr(target, ctx, sink);
        }
        Expr::Binary { left, right, .. } => {
            validate_expr(left, ctx, sink);
            validate_expr(right, ctx, sink);
        }
        Expr::Ternary { cond, then_expr, else_expr, .. } => {
            let cond_ctx = ValidateCtx {
                in_view_builder: false,
                state_vars: ctx.state_vars.clone(),
                web_pages: ctx.web_pages.clone(),
                ..*ctx
            };
            validate_expr(cond, &cond_ctx, sink);
            validate_expr(then_expr, ctx, sink);
            validate_expr(else_expr, ctx, sink);
        }
        Expr::Member { target, name, span, .. } => {
            if let Expr::Ident(base, _) = target.as_ref() {
                if base == "Thread" && name == "sleep" {
                    sink.error(
                        "AE2003",
                        ctx.file,
                        *span,
                        "Forbidden synchronous blocking call `Thread.sleep` inside SwiftUI screen.",
                    );
                }
            }
            validate_expr(target, ctx, sink);
        }
        Expr::Subscript { target, args, .. } => {
            validate_expr(target, ctx, sink);
            let sub_ctx = ValidateCtx {
                in_view_builder: false,
                state_vars: ctx.state_vars.clone(),
                web_pages: ctx.web_pages.clone(),
                ..*ctx
            };
            for a in args {
                validate_expr(&a.value, &sub_ctx, sink);
            }
        }
        Expr::Call {
            callee, args, trailing_closure, additional_trailing_closures, span, ..
        } => {
            if let Some(message) = crate::lower::motion::unsupported_animation(callee, args) {
                sink.warning("AE2002", ctx.file, *span, message);
            }
            if let Expr::Member { name, .. } = callee.as_ref() {
                if name == "scrollTransition" {
                    validate_scroll_transition(args, trailing_closure.as_deref(), *span, ctx, sink);
                }
            }
            validate_call_expr(
                callee,
                args,
                trailing_closure.as_deref(),
                additional_trailing_closures,
                *span,
                ctx,
                sink,
            );
        }
        Expr::Closure(closure) => {
            for s in &closure.body {
                validate_stmt(s, ctx, sink);
            }
        }
        Expr::IfExpr { conditions, then_branch, else_branch, .. } => {
            for c in conditions {
                validate_condition_item(c, ctx, sink);
            }
            for s in then_branch {
                validate_stmt(s, ctx, sink);
            }
            for s in else_branch {
                validate_stmt(s, ctx, sink);
            }
        }
        Expr::SwitchExpr { subject, cases, .. } => {
            validate_expr(subject, ctx, sink);
            for c in cases {
                for s in &c.body {
                    validate_stmt(s, ctx, sink);
                }
            }
        }
        Expr::MacroCall { args, .. } => {
            for a in args {
                validate_expr(&a.value, ctx, sink);
            }
        }
        Expr::IntLit(_, _)
        | Expr::FloatLit(_, _)
        | Expr::BoolLit(_, _)
        | Expr::NilLit(_)
        | Expr::StringLit(_, _)
        | Expr::SelfRef(_)
        | Expr::ClosureShorthand(_, _)
        | Expr::LeadingDot { .. }
        | Expr::KeyPath { .. } => {}
    }
}

fn validate_call_expr(
    callee: &Expr,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    additional_trailing_closures: &[(String, ClosureExpr)],
    span: Span,
    ctx: &ValidateCtx<'_>,
    sink: &mut SwiftDiagnosticSink,
) {
    // Extract simple/member callee name
    let (base_ident, call_name) = match callee {
        Expr::Ident(n, _) => (None, n.as_str()),
        Expr::Member { target, name, .. } => {
            let base =
                if let Expr::Ident(b, _) = target.as_ref() { Some(b.as_str()) } else { None };
            (base, name.as_str())
        }
        Expr::LeadingDot { name, .. } => (None, name.as_str()),
        _ => (None, ""),
    };

    // 1. Foreign dialect / interop checks (`AE2002`)
    if base_ident.is_none() && FOREIGN_DIALECT_CALLS.contains(&call_name) {
        sink.error(
            "AE2002",
            ctx.file,
            span,
            format!(
                "Foreign non-SwiftUI construct `{call_name}(...)` is not supported; use SwiftUI `@State`, `@AppStorage`, and `struct ...: View`."
            ),
        );
    }
    if base_ident.is_none() && FORBIDDEN_INTEROP_TYPES.contains(&call_name) {
        sink.error(
            "AE2002",
            ctx.file,
            span,
            format!(
                "Platform interop view `{call_name}` is not supported in Aether SwiftUI screens."
            ),
        );
    }

    // Views with no faithful web lowering (`AE2002`).
    if base_ident.is_none() && call_name == "ColorPicker" {
        sink.error(
            "AE2002",
            ctx.file,
            span,
            "`ColorPicker` is not supported in Aether SwiftUI screens; offer a `Picker` over a fixed palette of `Color` values instead.".to_string(),
        );
    }

    // `NavigationLink(destination: DetailView())` / `NavigationLink { DetailView() } label: { ..
    // }`: Aether navigation is route-based, so an inline View destination cannot be honoured.
    if base_ident.is_none() && call_name == "NavigationLink" {
        let is_view_expr = |e: &Expr| match e {
            Expr::Closure(_) => true,
            Expr::Call { callee, .. } => matches!(
                callee.as_ref(),
                Expr::Ident(n, _) if n.starts_with(|c: char| c.is_ascii_uppercase())
                    && !matches!(n.as_str(), "String" | "URL")
            ),
            _ => false,
        };
        let dest_is_view = args
            .iter()
            .any(|a| a.label.as_deref() == Some("destination") && is_view_expr(&a.value))
            || (trailing_closure.is_some()
                && additional_trailing_closures.iter().any(|(l, _)| l == "label"));
        if dest_is_view {
            sink.error(
                "AE2002",
                ctx.file,
                span,
                "`NavigationLink` with a View destination is not supported; navigate by route with `NavigationLink(\"Title\", destination: \"/route\")` or `Aether.navigate(\"/route\")`, and make the destination its own screen.".to_string(),
            );
        }
    }

    // `page.load(...)` sets what `WebView(page)` shows, so it is static content: only directly in
    // `.onAppear` / `.task` (`AE2002`), not in an event handler or a computed value.
    if call_name == "load"
        && base_ident.is_some_and(|b| ctx.web_pages.contains(b))
        && !ctx.in_lifecycle_closure
    {
        sink.error(
            "AE2002",
            ctx.file,
            span,
            "`WebPage.load(...)` is supported only in `.onAppear { ... }` / `.task { ... }` on the screen, where it sets what `WebView(page)` shows; to switch content, render a different `WebView`.".to_string(),
        );
    }

    // 2. Blocking calls (`AE2003`)
    if (base_ident == Some("Thread") && call_name == "sleep")
        || (base_ident.is_none() && matches!(call_name, "sleep" | "usleep" | "nanosleep"))
    {
        sink.error(
            "AE2003",
            ctx.file,
            span,
            format!(
                "Forbidden synchronous blocking call `{}` inside SwiftUI screen; use `.task {{ try? await Task.sleep(...) }}`.",
                if base_ident == Some("Thread") { "Thread.sleep" } else { call_name }
            ),
        );
    }
    if matches!(base_ident, None)
        && matches!(call_name, "Data" | "String")
        && args.iter().any(|a| matches!(a.label.as_deref(), Some("contentsOf" | "contentsOfFile")))
    {
        sink.error(
            "AE2003",
            ctx.file,
            span,
            format!("Forbidden synchronous I/O `{call_name}(contentsOf:)` in SwiftUI screen."),
        );
    }

    // 3. Zero-JS imperative side effects inside action closures (`AE2101`)
    if ctx.in_action_closure && !ctx.scripting_enabled && base_ident.is_none() {
        if FORBIDDEN_IMPERATIVE_ACTION_CALLS.contains(&call_name) {
            sink.error(
                "AE2101",
                ctx.file,
                span,
                format!(
                    "`{call_name}(...)` is not allowed inside an event closure when scripting is disabled."
                ),
            );
        }
    }

    // 4. Unresolved uppercase View component (`AE2005`)
    if ctx.in_view_builder
        && base_ident.is_none()
        && !matches!(callee, Expr::Member { .. } | Expr::LeadingDot { .. })
        && call_name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && !ctx.allowed_symbols.contains(call_name)
        && crate::lower::tables::resolve_table_or_list_tag(call_name).is_none()
    {
        sink.error(
            "AE2005",
            ctx.file,
            span,
            format!("Unresolved SwiftUI View or type `{call_name}`."),
        );
    }

    // 5. String-literal event handler check (`AE1011`)
    for arg in args {
        if let Some(lbl) = arg.label.as_deref() {
            if ACTION_MODIFIER_OR_PARAM_NAMES.contains(&lbl)
                && matches!(arg.value, Expr::StringLit(_, _) | Expr::StringTemplate(_, _))
            {
                sink.error(
                    "AE1011",
                    ctx.file,
                    arg.span,
                    format!(
                        "Event handler `{lbl}:` on `{call_name}` cannot be a string literal; pass a Swift closure."
                    ),
                );
            }
        }
    }
    if matches!(callee, Expr::Member { .. })
        && ACTION_MODIFIER_OR_PARAM_NAMES.contains(&call_name)
        && args.len() == 1
        && args[0].label.is_none()
        && matches!(args[0].value, Expr::StringLit(_, _) | Expr::StringTemplate(_, _))
    {
        sink.error(
            "AE1011",
            ctx.file,
            args[0].span,
            format!(
                "Modifier `.{call_name}(...)` cannot take a string literal handler; pass a Swift closure."
            ),
        );
    }

    // 6. Icon / SF Symbol / Image diagnostics (`AE1092`..`AE1095`)
    validate_icon_and_image_call(base_ident, call_name, args, span, ctx, sink);

    // 7. Agent tool registration checks (`AE1098`, `AE1099`)
    if base_ident.is_none() && matches!(call_name, "AetherTool" | "useTool" | "rememberTool") {
        validate_tool_args(args, span, ctx.file, ctx.screen_untrusted, sink);
    }

    // 8. Reactive `.onChange(of: x) { x = ... }` self-mutation loop (`AE1002`)
    if matches!(callee, Expr::Member { .. }) && call_name == "onChange" {
        if let Some(of_arg) =
            args.iter().find(|a| a.label.as_deref() == Some("of") || a.label.is_none())
        {
            if let Expr::Ident(dep_name, _) = &of_arg.value {
                if ctx.state_vars.contains(dep_name) {
                    if let Some(tc) = trailing_closure {
                        if closure_unconditionally_assigns(&tc.body, dep_name) {
                            sink.error(
                                "AE1002",
                                ctx.file,
                                span,
                                format!(
                                    "`.onChange(of: {dep_name})` unconditionally mutates `{dep_name}`, causing an infinite reactive loop."
                                ),
                            );
                        }
                    }
                }
            }
        }
    }

    // Validate receiver (`callee`) if it is a postfix chain (`.padding(...)` on a `View`)
    if let Expr::Member { target, .. } = callee {
        validate_expr(target, ctx, sink);
    } else if !matches!(callee, Expr::Ident(_, _) | Expr::LeadingDot { .. }) {
        validate_expr(callee, ctx, sink);
    }

    // Validate call arguments (arguments themselves are value expressions, unless closure-typed)
    for arg in args {
        let is_action_arg =
            arg.label.as_deref().is_some_and(|l| ACTION_MODIFIER_OR_PARAM_NAMES.contains(&l));
        let arg_ctx = ValidateCtx {
            in_view_builder: false,
            in_action_closure: ctx.in_action_closure || is_action_arg,
            state_vars: ctx.state_vars.clone(),
            web_pages: ctx.web_pages.clone(),
            in_lifecycle_closure: false,
            ..*ctx
        };
        validate_expr(&arg.value, &arg_ctx, sink);
    }

    // Determine whether the primary trailing closure is an action closure vs. a `@ViewBuilder`
    // closure!
    if let Some(tc) = trailing_closure {
        let is_action_trailing = is_primary_trailing_closure_action(
            callee,
            call_name,
            args,
            !additional_trailing_closures.is_empty(),
        );
        let is_lifecycle_or_canvas = matches!(
            call_name,
            "task"
                | "onAppear"
                | "onDisappear"
                | "onChange"
                | "sensoryFeedback"
                | "Canvas"
                | "Path"
        );
        let tc_ctx = ValidateCtx {
            in_view_builder: !is_action_trailing
                && !is_lifecycle_or_canvas
                && is_view_container_or_modifier(callee, call_name, ctx.in_view_builder),
            in_action_closure: ctx.in_action_closure || is_action_trailing,
            state_vars: ctx.state_vars.clone(),
            web_pages: ctx.web_pages.clone(),
            in_lifecycle_closure: matches!(callee, Expr::Member { .. })
                && matches!(call_name, "onAppear" | "task"),
            ..*ctx
        };
        for s in &tc.body {
            validate_stmt(s, &tc_ctx, sink);
        }
    }

    for (lbl, add_tc) in additional_trailing_closures {
        let is_action_lbl = ACTION_MODIFIER_OR_PARAM_NAMES.contains(&lbl.as_str());
        let add_ctx = ValidateCtx {
            in_view_builder: !is_action_lbl,
            in_action_closure: ctx.in_action_closure || is_action_lbl,
            state_vars: ctx.state_vars.clone(),
            web_pages: ctx.web_pages.clone(),
            in_lifecycle_closure: false,
            ..*ctx
        };
        for s in &add_tc.body {
            validate_stmt(s, &add_ctx, sink);
        }
    }
}

fn is_primary_trailing_closure_action(
    callee: &Expr,
    call_name: &str,
    args: &[CallArg],
    has_additional_closures: bool,
) -> bool {
    if call_name == "Button" {
        // `Button("Tap") { action }` or `Button(role: .destructive) { action } label: { ... }`
        // vs `Button(action: { ... }) { label }`!
        let has_explicit_action_arg = args.iter().any(|a| a.label.as_deref() == Some("action"));
        return !has_explicit_action_arg || has_additional_closures;
    }
    if matches!(callee, Expr::Member { .. })
        && matches!(
            call_name,
            "onTapGesture"
                | "onLongPressGesture"
                | "onSubmit"
                | "refreshable"
                | "onDelete"
                | "onMove"
                | "onOpenURL"
                | "onNextTrack"
                | "onPreviousTrack"
                | "onNotification"
        )
    {
        return true;
    }
    false
}

fn is_view_container_or_modifier(callee: &Expr, call_name: &str, parent_in_vb: bool) -> bool {
    if matches!(callee, Expr::Member { .. }) {
        return matches!(
            call_name,
            "overlay"
                | "background"
                | "sheet"
                | "fullScreenCover"
                | "popover"
                | "safeAreaInset"
                | "toolbar"
                | "contextMenu"
                | "swipeActions"
                | "alert"
                | "confirmationDialog"
        );
    }
    parent_in_vb || call_name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

fn closure_unconditionally_assigns(stmts: &[Stmt], var_name: &str) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Assign { target: Expr::Ident(lhs, _), .. } => lhs == var_name,
        Stmt::Assign { target: Expr::Member { target, name, .. }, .. }
            if matches!(target.as_ref(), Expr::SelfRef(_)) =>
        {
            name == var_name
        }
        _ => false,
    })
}

fn validate_icon_and_image_call(
    base_ident: Option<&str>,
    call_name: &str,
    args: &[CallArg],
    _span: Span,
    ctx: &ValidateCtx<'_>,
    sink: &mut SwiftDiagnosticSink,
) {
    if base_ident.is_none() && call_name == "Image" {
        for arg in args {
            if matches!(arg.label.as_deref(), Some("uiImage" | "nsImage")) {
                sink.error(
                    "AE1095",
                    ctx.file,
                    arg.span,
                    "`Image(uiImage:)` / `Image(nsImage:)` bitmap instances are not supported; use `Image(\"asset\")`, `AsyncImage(url:)`, or `Image(systemName:)`.",
                );
            }
            if matches!(arg.label.as_deref(), Some("systemName" | "aetherIcon")) {
                if let Expr::StringLit(sym, s_span) = &arg.value {
                    check_icon_name(sym, *s_span, ctx.file, ctx.icons_config, sink);
                }
            } else if arg.label.is_none() || arg.label.as_deref() == Some("name") {
                if let Expr::StringLit(sym, s_span) = &arg.value {
                    if sym.starts_with(aether_common::icons::APP_PREFIX) {
                        check_icon_name(sym, *s_span, ctx.file, ctx.icons_config, sink);
                    }
                }
            }
        }
    } else if base_ident.is_none() && call_name == "Label" {
        for arg in args {
            if arg.label.as_deref() == Some("systemImage") {
                if let Expr::StringLit(sym, s_span) = &arg.value {
                    check_icon_name(sym, *s_span, ctx.file, ctx.icons_config, sink);
                }
            } else if arg.label.as_deref() == Some("image") {
                if let Expr::StringLit(sym, s_span) = &arg.value {
                    if sym.starts_with(aether_common::icons::MATERIAL_PREFIX)
                        || sym.starts_with(aether_common::icons::APP_PREFIX)
                    {
                        check_icon_name(sym, *s_span, ctx.file, ctx.icons_config, sink);
                    }
                }
            }
        }
    } else if base_ident.is_none() && call_name == "Icon" {
        if let Some(first) =
            args.iter().find(|a| a.label.is_none() || a.label.as_deref() == Some("name"))
        {
            if let Expr::StringLit(sym, s_span) = &first.value {
                check_icon_name(sym, *s_span, ctx.file, ctx.icons_config, sink);
            }
        }
        if let Some(fill_arg) = args.iter().find(|a| a.label.as_deref() == Some("fill")) {
            let valid_fill = match &fill_arg.value {
                Expr::LeadingDot { name, .. } => matches!(name.as_str(), "outline" | "filled"),
                Expr::Member { target, name, .. } if matches!(target.as_ref(), Expr::Ident(b, _) if b == "IconFill") =>
                {
                    matches!(name.as_str(), "outline" | "filled" | "Outline" | "Filled")
                }
                Expr::FloatLit(v, _) => *v == 0.0 || *v == 1.0,
                Expr::IntLit(v, _) => *v == 0 || *v == 1,
                _ => false,
            };
            if !valid_fill {
                sink.error(
                    "AE1092",
                    ctx.file,
                    fill_arg.span,
                    "`Icon(fill:)` must be `.outline`, `.filled`, `0.0`, or `1.0`.",
                );
            }
        }
    }
}

fn check_icon_name(
    sym: &str,
    span: Span,
    file: &str,
    icons_config: &aether_common::icons_config::IconsConfig,
    sink: &mut SwiftDiagnosticSink,
) {
    if let Some(mat_name) = sym.strip_prefix(aether_common::icons::MATERIAL_PREFIX) {
        if !aether_material_icons::is_material_symbol(mat_name) {
            let suggestion = aether_material_icons::suggest_material_symbol(mat_name)
                .map(|best| format!("Did you mean `material:{best}`?"));
            sink.report(
                "AE1102",
                crate::diag::Severity::Error,
                file,
                span,
                format!("`material:{mat_name}` is not a known Material Symbols icon."),
                suggestion,
            );
        }
        return;
    }
    if icons_config.has_custom_icon(sym) {
        return;
    }
    if let Some(app_name) = sym.strip_prefix(aether_common::icons::APP_PREFIX) {
        sink.warning(
            "AE1093",
            file,
            span,
            format!(
                "Custom icon `app:{app_name}` is not declared under `icons.custom` in `aether_app_config.json`."
            ),
        );
        return;
    }
    if sym.starts_with("rounded_") || sym.starts_with("sharp_") || sym.starts_with("twotone_") {
        sink.warning(
            "AE1094",
            file,
            span,
            format!(
                "Icon `{sym}` bakes in an icon family prefix, which is controlled app-wide by the `icon-style.family` design token."
            ),
        );
    } else if aether_common::icons::find_identifier(sym).is_none()
        && aether_common::icons::find_identifier(crate::lower::styles::normalize_sf_symbol_name(
            sym,
        ))
        .is_none()
    {
        // The clients draw every name in `core/styles/icons.json` (a semantic name, its SF
        // Symbol or Material name, or an alias), as written or as `Image(systemName:)` lowers
        // it; any other name reaches each platform as written and draws only where that
        // platform's glyph set knows it.
        sink.warning(
            "AE1093",
            file,
            span,
            format!("Icon `{sym}` is not in the Aether SF Symbols / Material icon catalog."),
        );
    }
}

fn validate_tool_args(
    args: &[CallArg],
    span: Span,
    file: &str,
    screen_untrusted: bool,
    sink: &mut SwiftDiagnosticSink,
) {
    let name_arg = args.iter().find(|a| a.label.as_deref() == Some("name") || a.label.is_none());
    let desc_arg = args.iter().find(|a| a.label.as_deref() == Some("description"));
    let conseq_arg = args.iter().find(|a| a.label.as_deref() == Some("consequential"));

    if let Some(na) = name_arg {
        if let Expr::StringLit(n, _) = &na.value {
            if n.is_empty() || n.len() > 30 {
                sink.warning(
                    "AE1098",
                    file,
                    na.span,
                    format!("Agent tool wire name `{n}` must be 1..=30 characters."),
                );
            }
        }
    }
    if let Some(da) = desc_arg {
        if let Expr::StringLit(d, _) = &da.value {
            if d.trim().is_empty() {
                sink.warning(
                    "AE1098",
                    file,
                    da.span,
                    "Agent tool `description` must not be empty.",
                );
            }
        }
    }
    if screen_untrusted {
        if let Some(ca) = conseq_arg {
            if matches!(ca.value, Expr::BoolLit(true, _)) {
                sink.error(
                    "AE1099",
                    file,
                    span,
                    "Untrusted `@Screen(trusted: false)` cannot declare a `consequential: true` agent tool.",
                );
            }
        }
    }
}

fn validate_view_graph(ast: &SwiftFile, file: &str, sink: &mut SwiftDiagnosticSink) {
    // Map view node name (`TodoScreen`, `CommentRow`, `headerView`) -> `(span, &Vec<Stmt>)`
    let mut view_nodes: HashMap<String, (Span, &Vec<Stmt>)> = HashMap::new();

    for decl in &ast.declarations {
        match decl {
            TopDecl::Struct(s) if s.is_view() => {
                if let Some(body) = s.body_property() {
                    if let Some(stmts) = &body.getter {
                        view_nodes.insert(s.name.clone(), (body.span, stmts));
                    }
                }
                for p in &s.properties {
                    if p.name != "body"
                        && p.getter.is_some()
                        && (p.has_attribute("ViewBuilder")
                            || p.type_ann.as_deref().is_some_and(|t| t == "some View"))
                    {
                        if let Some(stmts) = &p.getter {
                            view_nodes.insert(format!("{}.{}", s.name, p.name), (p.span, stmts));
                            view_nodes.entry(p.name.clone()).or_insert((p.span, stmts));
                        }
                    }
                }
                for m in &s.methods {
                    if m.is_view_builder() {
                        view_nodes.insert(format!("{}.{}", s.name, m.name), (m.span, &m.body));
                        view_nodes.entry(m.name.clone()).or_insert((m.span, &m.body));
                    }
                }
            }
            TopDecl::Func(f) if f.is_view_builder() => {
                view_nodes.insert(f.name.clone(), (f.span, &f.body));
            }
            _ => {}
        }
    }

    // 1. Check `AE1060`: every `body` / `@ViewBuilder func` must emit at least one UI view.
    for (name, (span, stmts)) in &view_nodes {
        if name.contains('.') {
            continue;
        }
        if !stmts_emit_ui(stmts) && !sink.has_errors() {
            sink.error(
                "AE1060",
                file,
                *span,
                format!(
                    "`{name}` emitted 0 SwiftUI views; emit at least one `View` (`VStack`, `HStack`, `Text`, etc.)."
                ),
            );
        }
    }

    // 2. Check `AE1057`: detect direct or mutual recursion among `View` structs and `@ViewBuilder`
    //    funcs.
    let mut call_edges: HashMap<String, Vec<(String, Span)>> = HashMap::new();
    for (name, (_, stmts)) in &view_nodes {
        if name.contains('.') {
            continue;
        }
        let mut edges = Vec::new();
        for s in *stmts {
            collect_view_callees_in_stmt(s, &view_nodes, &mut edges);
        }
        call_edges.insert(name.clone(), edges);
    }

    let mut reported: HashSet<String> = HashSet::new();
    for start in call_edges.keys() {
        let mut stack = vec![start.clone()];
        let mut visited = HashSet::new();
        if let Some((callee, span)) = find_cycle(start, &call_edges, &mut stack, &mut visited) {
            if reported.insert(callee.clone()) {
                sink.error(
                    "AE1057",
                    file,
                    span,
                    format!("`{callee}` instantiates itself recursively: {}.", stack.join(" -> ")),
                );
            }
        }
    }
}

fn find_cycle(
    curr: &str,
    edges: &HashMap<String, Vec<(String, Span)>>,
    stack: &mut Vec<String>,
    visited: &mut HashSet<String>,
) -> Option<(String, Span)> {
    let list = edges.get(curr)?;
    for (callee, span) in list {
        if stack.contains(callee) {
            stack.push(callee.clone());
            return Some((callee.clone(), *span));
        }
        if visited.insert(callee.clone()) {
            stack.push(callee.clone());
            if let Some(found) = find_cycle(callee, edges, stack, visited) {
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
        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => expr_emits_ui(e),
        Stmt::If { then_branch, else_branch, .. } => {
            stmts_emit_ui(then_branch) || stmts_emit_ui(else_branch)
        }
        Stmt::Switch { cases, .. } => cases.iter().any(|c| stmts_emit_ui(&c.body)),
        _ => false,
    }
}

fn expr_emits_ui(expr: &Expr) -> bool {
    match expr {
        Expr::Call { .. } | Expr::Ident(_, _) | Expr::IfExpr { .. } | Expr::SwitchExpr { .. } => {
            true
        }
        Expr::Member { target, .. } => expr_emits_ui(target),
        // `Text("a") + Text("b")` concatenation and `cond ? Text("a") : Text("b")`.
        Expr::Binary { op: BinOp::Add, left, right, .. } => {
            expr_emits_ui(left) && expr_emits_ui(right)
        }
        Expr::Ternary { then_expr, else_expr, .. } => {
            expr_emits_ui(then_expr) || expr_emits_ui(else_expr)
        }
        _ => false,
    }
}

fn collect_view_callees_in_stmt<V>(
    stmt: &Stmt,
    view_nodes: &HashMap<String, V>,
    out: &mut Vec<(String, Span)>,
) {
    match stmt {
        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
            collect_view_callees_in_expr(e, view_nodes, out);
        }
        Stmt::If { then_branch, else_branch, .. } => {
            for s in then_branch {
                collect_view_callees_in_stmt(s, view_nodes, out);
            }
            for s in else_branch {
                collect_view_callees_in_stmt(s, view_nodes, out);
            }
        }
        Stmt::Switch { cases, .. } => {
            for c in cases {
                for s in &c.body {
                    collect_view_callees_in_stmt(s, view_nodes, out);
                }
            }
        }
        _ => {}
    }
}

fn collect_view_callees_in_expr<V>(
    expr: &Expr,
    view_nodes: &HashMap<String, V>,
    out: &mut Vec<(String, Span)>,
) {
    match expr {
        Expr::Call {
            callee, args, trailing_closure, additional_trailing_closures, span, ..
        } => {
            match callee.as_ref() {
                Expr::Ident(name, _) if view_nodes.contains_key(name) => {
                    out.push((name.clone(), *span));
                }
                Expr::Member { target, name, .. } => {
                    if matches!(target.as_ref(), Expr::SelfRef(_)) && view_nodes.contains_key(name)
                    {
                        out.push((name.clone(), *span));
                    } else {
                        collect_view_callees_in_expr(target, view_nodes, out);
                    }
                }
                _ => collect_view_callees_in_expr(callee, view_nodes, out),
            }
            for a in args {
                collect_view_callees_in_expr(&a.value, view_nodes, out);
            }
            if let Some(tc) = trailing_closure {
                for s in &tc.body {
                    collect_view_callees_in_stmt(s, view_nodes, out);
                }
            }
            for (_, add_tc) in additional_trailing_closures {
                for s in &add_tc.body {
                    collect_view_callees_in_stmt(s, view_nodes, out);
                }
            }
        }
        Expr::Ident(name, span) if view_nodes.contains_key(name) => {
            out.push((name.clone(), *span));
        }
        Expr::Member { target, name, span, .. } => {
            if matches!(target.as_ref(), Expr::SelfRef(_)) && view_nodes.contains_key(name) {
                out.push((name.clone(), *span));
            } else {
                collect_view_callees_in_expr(target, view_nodes, out);
            }
        }
        Expr::Ternary { then_expr, else_expr, .. } => {
            collect_view_callees_in_expr(then_expr, view_nodes, out);
            collect_view_callees_in_expr(else_expr, view_nodes, out);
        }
        Expr::IfExpr { then_branch, else_branch, .. } => {
            for s in then_branch {
                collect_view_callees_in_stmt(s, view_nodes, out);
            }
            for s in else_branch {
                collect_view_callees_in_stmt(s, view_nodes, out);
            }
        }
        Expr::SwitchExpr { cases, .. } => {
            for c in cases {
                for s in &c.body {
                    collect_view_callees_in_stmt(s, view_nodes, out);
                }
            }
        }
        _ => {}
    }
}

/// `AE1109` for a `.scrollTransition` whose closure is outside the supported forms
/// (STATE_SEMANTICS.md §13), and `AE2002` for the `.animated` configuration, which lowers as the
/// interactive one.
fn validate_scroll_transition(
    args: &[CallArg],
    trailing: Option<&ClosureExpr>,
    span: Span,
    ctx: &ValidateCtx<'_>,
    sink: &mut SwiftDiagnosticSink,
) {
    if let Err(problem) = crate::lower::scroll_transition::scroll_transition_effects(args, trailing)
    {
        sink.error(
            "AE1109",
            ctx.file,
            span,
            format!(
                "This `.scrollTransition` is dropped: {problem}. Write `content.opacity(phase.isIdentity ? 1 : 0.3).scaleEffect(phase.isIdentity ? 1 : 0.75)` or `content.offset(y: phase.value * 20)`."
            ),
        );
    } else if crate::lower::scroll_transition::is_animated_configuration(args) {
        sink.warning(
            "AE2002",
            ctx.file,
            span,
            "`.scrollTransition(.animated)` lowers as `.interactive`: every client tracks the scroll position instead of animating to each phase.",
        );
    }
}
