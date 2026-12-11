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

//! Top-level Dart-to-TSX route lowering orchestrator (`lower_dart_to_tsx`).
//! Coordinates `StateClassLowerer`, `ContextApiLowerer`, `WrapperChainFolder`,
//! `WidgetLowerer`, `IconLowerer`, `VectorCanvasLowerer`, and workspace module resolution.

pub mod actions;
pub mod canvas_js;
pub mod collapsing_header;
pub mod components;
pub mod context_api;
pub mod gestures;
pub mod icons;
pub mod motion;
pub mod native_views;
pub mod repeaters;
pub mod scroll_link;
pub mod state_class;
pub mod styles;
pub mod tables;
pub mod vector_canvas;
pub mod widgets;
pub mod wrapper_fold;

use crate::ast::{ClassKind, DartCode, DartFile, MethodDecl, UiExpr};
use crate::expr::lower_dart_expr;
use crate::lower::actions::{
    lower_dart_callback_to_tsx, lower_state_method_to_tsx, lower_top_function_to_tsx,
};
use crate::lower::state_class::{emit_state_hooks_tsx, extract_state_class_model, SetterContext};
use crate::lower::styles::{is_flutter_style_expr, unwrap_outer_parens};
use crate::lower::widgets::{
    expand_style_consts_in_ui, expand_ui_helper_calls, expand_ui_locals, lower_ui_expr_to_tsx,
    substitute_dart_identifiers, substitute_style_consts_in_expr, try_parse_ui_local_var,
};
use crate::syntax::{Edits, SourceFile};
use crate::workspace::{extract_mcp_app_uris_from_dart_source, DartWorkspace};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Output of lowering a `.dart` route file into canonical TSX for `aether_compiler`.
#[derive(Clone, Debug)]
pub struct LoweredTsx {
    pub tsx_source: String,
    pub virtual_tsx_path: PathBuf,
    pub virtual_files: HashMap<PathBuf, String>,
    /// `(virtual_tsx_path, authored_dart_path, authored_dart_source)` for imported workspace
    /// widgets.
    pub module_sources: Vec<(PathBuf, PathBuf, String)>,
    pub known_mcp_app_uris: HashSet<String>,
    pub screen_untrusted: bool,
}

/// Lowers a parsed and validated [`DartFile`] AST into a [`LoweredTsx`] bundle
/// purely from the Dart AST and imported `.dart` workspace modules.
pub fn lower_dart_to_tsx(
    file: &DartFile,
    raw_src: &str,
    entry_path: &Path,
    _resolve_dir: Option<&Path>,
    ws: &DartWorkspace,
) -> LoweredTsx {
    let mut virtual_files = HashMap::new();
    let mut module_sources = Vec::new();
    let virtual_tsx_path = compute_virtual_tsx_path(entry_path);
    let virtual_dir = virtual_tsx_path.parent().unwrap_or_else(|| Path::new(""));
    let entry_dir = entry_path.parent().unwrap_or_else(|| Path::new(""));

    for (imp_key, imp_ast) in &ws.modules {
        if imp_key == "global.dart" {
            continue;
        }
        if let Some((comp_name, rel_tsx_path)) = resolve_imported_dart_component(imp_key, imp_ast) {
            let imp_tsx = emit_tsx_from_dart_ast_inner(imp_ast, ws, true);
            let _ = comp_name;
            let vpath = virtual_dir.join(&rel_tsx_path);
            if let Some((mod_dart_path, mod_dart_src)) = ws.module_sources.get(imp_key) {
                module_sources.push((vpath.clone(), mod_dart_path.clone(), mod_dart_src.clone()));
            }
            virtual_files.insert(vpath, imp_tsx.clone());
            virtual_files.insert(entry_dir.join(&rel_tsx_path), imp_tsx);
        }
    }

    let tsx_source = emit_tsx_from_dart_ast_inner(file, ws, false);
    virtual_files.insert(virtual_tsx_path.clone(), tsx_source.clone());

    let mut known_mcp_app_uris = ws.known_mcp_app_uris.clone();
    extract_mcp_app_uris_from_dart_source(raw_src, &mut known_mcp_app_uris);
    let screen_untrusted = file.screen_annotation.as_ref().and_then(|a| a.trusted) == Some(false);

    LoweredTsx {
        tsx_source,
        virtual_tsx_path,
        virtual_files,
        module_sources,
        known_mcp_app_uris,
        screen_untrusted,
    }
}

fn resolve_imported_dart_component(imp_uri: &str, imp_ast: &DartFile) -> Option<(String, PathBuf)> {
    let widget_cls = imp_ast
        .classes
        .iter()
        .find(|c| matches!(c.kind, ClassKind::StatelessWidget | ClassKind::StatefulWidget))?;
    let comp_name = widget_cls.name.strip_suffix("Screen").unwrap_or(&widget_cls.name).to_string();
    let norm = imp_uri.trim_start_matches("./");
    let rel_parent = Path::new(norm).parent().unwrap_or_else(|| Path::new(""));
    let rel_tsx_path = rel_parent.join(format!("{comp_name}.tsx"));
    Some((comp_name, rel_tsx_path))
}

/// Computes the canonical virtual `.tsx` path for a `.dart` route without touching disk.
///
/// The virtual file sits next to the `.dart` source (`src/flutter/hub.dart` ->
/// `src/flutter/hub.tsx`), so the screen id the backend derives from it is the
/// route the `.dart` file is served at (`/flutter/hub`), and relative navigation
/// targets (`pushNamed('01_lesson')`) canonicalize to `/flutter/01_lesson`.
fn compute_virtual_tsx_path(entry_path: &Path) -> PathBuf {
    let parent = entry_path.parent().unwrap_or_else(|| Path::new(""));
    let stem = entry_path.file_stem().and_then(|s| s.to_str()).unwrap_or("screen");
    parent.join(format!("{stem}.tsx"))
}

/// Generates a complete Aether JSX (`.tsx`) module directly from a parsed [`DartFile`] AST.
pub fn emit_tsx_from_dart_ast(file: &DartFile, ws: &DartWorkspace) -> String {
    emit_tsx_from_dart_ast_inner(file, ws, false)
}

fn emit_tsx_from_dart_ast_inner(
    raw_file: &DartFile,
    ws: &DartWorkspace,
    as_imported_component: bool,
) -> String {
    let data_classes = collect_data_class_schemas(raw_file, ws);
    let mut normalized_file;
    let file: &DartFile = if data_classes.is_empty() {
        raw_file
    } else {
        normalized_file = raw_file.clone();
        rewrite_data_classes_in_dart_file(&mut normalized_file, &data_classes);
        &normalized_file
    };
    let mut out = String::new();

    // 1. Imports
    for imp in &file.imports {
        let norm_uri = imp.uri.trim_start_matches("./");
        if norm_uri == "global.dart" {
            continue;
        }
        if norm_uri == "lazy_feed_item.dart"
            && file.classes.iter().any(|c| {
                c.methods.iter().any(|m| {
                    let mut hit = false;
                    m.body_source.tree().walk(&mut |n| {
                        hit |= n.call_ident() == Some("FutureBuilder");
                    });
                    hit
                })
            })
        {
            continue;
        }
        if let Some(imp_ast) = ws.modules.get(norm_uri) {
            if let Some((comp_name, rel_tsx_path)) =
                resolve_imported_dart_component(norm_uri, imp_ast)
            {
                let stem_path = rel_tsx_path.with_extension("");
                let import_spec = format!("./{}", stem_path.to_string_lossy());
                out.push_str(&format!("import {{ {comp_name} }} from '{import_spec}';\n"));
                continue;
            }
        }
        if let Some(pkg) = crate::signatures::native_view_for_import(&imp.uri) {
            out.push_str(&format!("import {{ {} }} from '{}';\n", pkg.component(), pkg.name()));
        } else if imp.uri.contains("camera") || imp.uri.contains("mobile_scanner") {
            out.push_str("import {CameraView} from 'expo-camera';\n");
            out.push_str("import * as Clipboard from 'expo-clipboard';\n");
            out.push_str("import * as Haptics from 'expo-haptics';\n");
            out.push_str("import {Alert, Platform} from 'react-native';\n");
        }
    }
    // A call of a native view package's component (`Chart(...)`, `Chart.network(...)`) in a
    // method body.
    for pkg in aether_native_view_registry::builtin_packages() {
        let component = pkg.component();
        let uses_nv = |body: &crate::syntax::DartCode| {
            let mut hit = false;
            body.tree().walk(&mut |n| {
                if let Some((callee, _)) = n.call() {
                    hit |= callee.ident() == Some(component)
                        || callee.qualified().is_some_and(|(t, _)| t == component);
                }
            });
            hit
        };
        if file.classes.iter().any(|c| c.methods.iter().any(|m| uses_nv(&m.body_source)))
            && !out.contains(&format!("from '{}';", pkg.name()))
        {
            out.push_str(&format!("import {{ {component} }} from '{}';\n", pkg.name()));
        }
    }

    // 2. Top-level `loader` / `action` functions
    for func in &file.top_functions {
        if func.root_ui.is_some() {
            continue;
        }
        out.push_str(&lower_top_function_to_tsx(func));
        out.push('\n');
    }

    // 3. `@Screen(...)` metadata export (omitted when imported as a child component)
    if !as_imported_component {
        if let Some(ann) = &file.screen_annotation {
            let mut meta_fields = vec![format!("title: '{}'", ann.title.replace('\'', "\\'"))];
            if let Some(desc) = &ann.description {
                meta_fields.push(format!("description: '{}'", desc.replace('\'', "\\'")));
            }
            if let Some(lang) = &ann.lang {
                meta_fields.push(format!("lang: '{}'", lang.replace('\'', "\\'")));
            }
            if let Some(dir) = &ann.dir {
                meta_fields.push(format!("dir: '{}'", dir.replace('\'', "\\'")));
            }
            if let Some(rev) = ann.revalidate_seconds {
                meta_fields.push(format!("revalidateSeconds: {rev}"));
            }
            if !ann.channels.is_empty() {
                let chs: Vec<String> =
                    ann.channels.iter().map(|c| format!("'{}'", c.replace('\'', "\\'"))).collect();
                meta_fields.push(format!("channels: [{}]", chs.join(", ")));
            }
            if let Some(mode) = &ann.offline_mode {
                meta_fields.push(format!("offlineMode: '{mode}'"));
            }
            if let Some(off) = &ann.offline {
                meta_fields.push(format!("offline: '{off}'"));
            }
            out.push_str(&format!("export const metadata = {{ {} }};\n\n", meta_fields.join(", ")));
        }
        if let Some(raw_mcp_ann) = &file.mcp_app_annotation {
            let mcp_obj = lower_mcp_app_args_to_tsx_object(raw_mcp_ann);
            out.push_str(&format!("export const mcpApp = {mcp_obj};\n\n"));
        }
    }

    // 4. Top-level constants (`DEFAULT_TODOS`, etc.), class-level `static const` fields,
    // and workspace-shared Flutter style constants (`TextStyle`, `BoxDecoration`, `EdgeInsets`,
    // `BorderRadius`, `BoxConstraints`, `ButtonStyle`).
    let mut style_consts: BTreeMap<String, String> = BTreeMap::new();
    for imp_ast in ws.modules.values() {
        for (cname, cval) in &imp_ast.ordered_top_consts {
            let resolved = substitute_style_consts_in_expr(cval, &style_consts);
            if is_flutter_style_expr(&resolved, &style_consts) {
                style_consts.insert(cname.clone(), unwrap_outer_parens(&resolved).to_string());
            }
        }
        for cls in &imp_ast.classes {
            for f in &cls.fields {
                if f.is_static_const {
                    if let Some(init) = &f.initial_value {
                        let resolved =
                            substitute_style_consts_in_expr(init.as_str(), &style_consts);
                        if is_flutter_style_expr(&resolved, &style_consts) {
                            let clean = unwrap_outer_parens(&resolved).to_string();
                            style_consts.insert(format!("{}.{}", cls.name, f.name), clean.clone());
                            style_consts.insert(f.name.clone(), clean);
                        }
                    }
                }
            }
        }
    }

    let mut emitted_consts = std::collections::HashSet::new();
    if file.mcp_app_annotation.is_some() {
        emitted_consts.insert("mcpApp".to_string());
    }
    for (cname, cval) in &file.ordered_top_consts {
        if cname == "mcpApp" && !as_imported_component && !emitted_consts.contains("mcpApp") {
            emitted_consts.insert("mcpApp".to_string());
            let mcp_obj = lower_mcp_app_value_to_tsx(cval);
            out.push_str(&format!("export const mcpApp = {mcp_obj};\n\n"));
            continue;
        }
        let resolved = substitute_style_consts_in_expr(cval, &style_consts);
        if is_flutter_style_expr(&resolved, &style_consts) {
            style_consts.insert(cname.clone(), unwrap_outer_parens(&resolved).to_string());
            emitted_consts.insert(cname.clone());
            continue;
        }
        emitted_consts.insert(cname.clone());
        let lowered_val = lower_dart_expr(cval);
        out.push_str(&format!("const {cname} = {lowered_val};\n\n"));
    }
    for cls in &file.classes {
        for f in &cls.fields {
            if f.is_static_const && !emitted_consts.contains(&f.name) {
                if let Some(init) = &f.initial_value {
                    let resolved = substitute_style_consts_in_expr(init.as_str(), &style_consts);
                    if is_flutter_style_expr(&resolved, &style_consts) {
                        let clean = unwrap_outer_parens(&resolved).to_string();
                        style_consts.insert(format!("{}.{}", cls.name, f.name), clean.clone());
                        style_consts.insert(f.name.clone(), clean);
                        emitted_consts.insert(f.name.clone());
                        continue;
                    }
                    emitted_consts.insert(f.name.clone());
                    let lowered_val = crate::expr::lower_dart_code(init);
                    out.push_str(&format!("const {} = {lowered_val};\n\n", f.name));
                }
            }
        }
        // A static-only holder (`class I18nCatalog { static const data = {...}; }`): its
        // constants are hoisted above, and `I18nCatalog.data` reads them through a namespace
        // object of the same name.
        let is_static_holder = cls.superclass.is_none()
            && cls.methods.is_empty()
            && cls.getters.is_empty()
            && !cls.fields.is_empty()
            && cls.fields.iter().all(|f| f.is_static_const);
        if is_static_holder && !emitted_consts.contains(&cls.name) {
            let members: Vec<&str> = cls
                .fields
                .iter()
                .filter(|f| f.initial_value.is_some() && !style_consts.contains_key(&f.name))
                .map(|f| f.name.as_str())
                .collect();
            if !members.is_empty() {
                emitted_consts.insert(cls.name.clone());
                out.push_str(&format!("const {} = {{ {} }};\n\n", cls.name, members.join(", ")));
            }
        }
    }

    // Collect `ThemeExtension<T>` classes across the workspace and emit their default-field
    // objects so `MyExt.of(context).field` and `Theme.of(context).extension<MyExt>() ?? const MyExt()`
    // resolve to their default values in standalone previews.
    let mut theme_extensions: std::collections::BTreeSet<String> =
        std::collections::BTreeSet::new();
    for cls in file.classes.iter().chain(ws.modules.values().flat_map(|f| f.classes.iter())) {
        if cls.superclass.as_deref() == Some("ThemeExtension")
            && theme_extensions.insert(cls.name.clone())
        {
            let props: Vec<String> = cls
                .fields
                .iter()
                .filter(|f| !f.is_static_const)
                .filter_map(|f| {
                    let init = f.initial_value.as_ref()?;
                    let lowered = crate::expr::lower_dart_code(init);
                    Some(format!("{}: {lowered}", f.name))
                })
                .collect();
            out.push_str(&format!(
                "const __ae_theme_ext_{} = {{ {} }};\n\n",
                cls.name,
                props.join(", ")
            ));
        }
    }
    let _theme_ext_guard = crate::expr::methods::enter_theme_extensions(theme_extensions);

    let model = extract_state_class_model(file);
    let setter_ctx = SetterContext::from_model(&model, Some(file), Some(ws));

    let raw_fn_name = if model.widget_class_name.is_empty() {
        "ScreenComponent"
    } else {
        &model.widget_class_name
    };
    let fn_name = raw_fn_name.strip_suffix("Screen").unwrap_or(raw_fn_name);

    let widget_cls =
        file.classes.iter().find(|c| c.name == model.widget_class_name).or_else(|| {
            file.classes
                .iter()
                .find(|c| matches!(c.kind, ClassKind::StatefulWidget | ClassKind::StatelessWidget))
        });
    let active_cls = if let Some(state_name) = &model.state_class_name {
        file.classes.iter().find(|c| &c.name == state_name)
    } else {
        widget_cls
    };

    let is_reusable_component = as_imported_component
        || (file.screen_annotation.is_none()
            && widget_cls.is_some_and(|c| {
                c.kind == ClassKind::StatelessWidget
                    && c.name != "EvalComponent"
                    && c.fields.iter().any(|f| !f.is_static_const && !f.name.starts_with('_'))
            }));

    if is_reusable_component {
        let params = widget_cls
            .map(|cls| {
                cls.fields
                    .iter()
                    .filter(|f| !f.is_static_const && !f.name.starts_with('_'))
                    .map(|f| {
                        if let Some(def) = &f.initial_value {
                            format!("{} = {}", f.name, crate::expr::lower_dart_code(def))
                        } else if f.name == "child" {
                            "children: child".to_string()
                        } else {
                            f.name.clone()
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if params.is_empty() {
            out.push_str(&format!("export function {fn_name}(props: any) {{\n"));
        } else {
            out.push_str(&format!(
                "export function {fn_name}({{ {} }}: any) {{\n",
                params.join(", ")
            ));
        }
    } else {
        out.push_str(&format!("export default function {fn_name}(props: any) {{\n"));
    }
    let body_start = out.len();
    let mut screen_prop_fields: Vec<(String, String)> = Vec::new();
    if let Some(cls) = widget_cls {
        for f in &cls.fields {
            if !f.is_static_const && (!is_reusable_component || f.name.starts_with('_')) {
                let init_trimmed = f.initial_value.as_ref().map(|v| v.as_str().trim());
                if !is_reusable_component
                    && !f.name.starts_with('_')
                    && (init_trimmed.is_none() || matches!(init_trimmed, Some("const []" | "[]")))
                {
                    let key = camel_to_snake_case(&f.name);
                    let is_list = f.ty.trim_start().starts_with("List");
                    let val_js = if is_list {
                        format!("(props.{key} || [])")
                    } else {
                        format!("props.{key}")
                    };
                    screen_prop_fields.push((f.name.clone(), val_js.clone()));
                    if cls.kind == ClassKind::StatelessWidget {
                        out.push_str(&format!("  const {} = {val_js};\n", f.name));
                    }
                } else if cls.kind == ClassKind::StatelessWidget {
                    if let Some(init) = &f.initial_value {
                        let lowered_init = crate::expr::lower_dart_code(init);
                        out.push_str(&format!("  const {} = {lowered_init};\n", f.name));
                    }
                }
            }
        }
    }

    let build_method = active_cls.and_then(|c| c.build_method());

    let mut owned_class_helpers: Vec<MethodDecl> = Vec::new();
    let global_classes = ws.modules.get("global.dart").map(|m| m.classes.as_slice()).unwrap_or(&[]);
    for cls in global_classes.iter().chain(file.classes.iter()) {
        if cls.kind == ClassKind::StatelessWidget
            && Some(cls.name.as_str()) != widget_cls.map(|w| w.name.as_str())
        {
            if let Some(bm) = cls.build_method() {
                let param_parts: Vec<String> = cls
                    .fields
                    .iter()
                    .filter(|f| !f.is_static_const)
                    .map(|f| {
                        if let Some(def) = &f.initial_value {
                            format!("{} = {def}", f.name)
                        } else {
                            f.name.clone()
                        }
                    })
                    .collect();
                owned_class_helpers.push(MethodDecl {
                    name: cls.name.clone(),
                    params_source: format!("({{{}}})", param_parts.join(", ")),
                    body_source: bm.body_source.clone(),
                    is_async: false,
                    local_vars: bm.local_vars.clone(),
                    tool_calls: Vec::new(),
                    agent_tool_annotation: None,
                    root_widget: bm.root_widget.clone(),
                    root_ui: bm.root_ui.clone(),
                    return_expr_source: bm.return_expr_source.clone(),
                    set_state_blocks: Vec::new(),
                    span: cls.span,
                });
            }
        }
    }
    let mut ui_helpers: Vec<&MethodDecl> = Vec::new();
    for cls in &file.classes {
        for m in &cls.methods {
            if m.name != "build" && m.root_ui.is_some() {
                ui_helpers.push(m);
            }
        }
    }
    for func in &file.top_functions {
        if func.root_ui.is_some() {
            ui_helpers.push(func);
        }
    }
    for ch in &owned_class_helpers {
        ui_helpers.push(ch);
    }

    // Step A: Context hooks (`useRouter`, `useTheme`, `useTranslation`) and local style constants
    // from `build_method.local_vars`
    let mut derived_locals = Vec::new();
    let mut ui_locals = BTreeMap::new();
    let mut mcp_aliases: BTreeMap<String, String> = BTreeMap::new();
    let mut color_from_argb_locals: BTreeMap<String, String> = BTreeMap::new();
    let mut emitted_use_theme = false;
    if let Some(bm) = build_method {
        for (lname, lval) in &bm.local_vars {
            let mut lval_sub = substitute_dart_identifiers(lval.as_str(), &mcp_aliases);
            let lval_trim_raw = lval_sub.trim();
            if lval_trim_raw.starts_with("Color.fromARGB(")
                || lval_trim_raw.starts_with("const Color.fromARGB(")
            {
                color_from_argb_locals.insert(
                    lname.clone(),
                    lval_trim_raw.trim_start_matches("const ").trim().to_string(),
                );
            } else if !color_from_argb_locals.is_empty()
                && (lval_trim_raw.contains("HSLColor.fromColor(")
                    || lval_trim_raw.contains(".value")
                    || lval_trim_raw.contains(".computeLuminance()"))
            {
                lval_sub = substitute_dart_identifiers(&lval_sub, &color_from_argb_locals);
            }
            let lval_trim = lval_sub.trim();
            if lval_trim == "useMcpApp()" || lval_trim == "mcp" {
                mcp_aliases.insert(lname.clone(), "mcp".to_string());
                style_consts.insert(lname.clone(), "mcp".to_string());
                continue;
            }
            let resolved_lval = substitute_style_consts_in_expr(&lval_sub, &style_consts);
            if is_flutter_style_expr(&resolved_lval, &style_consts) {
                style_consts.insert(lname.clone(), unwrap_outer_parens(&resolved_lval).to_string());
                continue;
            }
            let mut lowered_rhs = lower_dart_expr(&lval_sub)
                .replace("props?.sys?.viewportWidth", "__ae_viewportWidth")
                .replace("props?.sys?.viewportHeight", "__ae_viewportHeight")
                .replace(crate::lower::wrapper_fold::LB_MAX_WIDTH, "__ae_viewportWidth")
                .replace(crate::lower::wrapper_fold::LB_MAX_HEIGHT, "__ae_viewportHeight");
            for (pf, val_js) in &screen_prop_fields {
                lowered_rhs = lowered_rhs.replace(&format!("props.{pf}"), val_js);
            }
            if lowered_rhs == "useRouter()"
                || lowered_rhs == "useTheme()"
                || lowered_rhs == "useWindowDimensions()"
            {
                if lowered_rhs == "useTheme()" && lname == "theme" {
                    emitted_use_theme = true;
                }
                out.push_str(&format!("  const {lname} = {lowered_rhs};\n"));
            } else if lowered_rhs == "useTranslation()" {
                out.push_str("  const {t, i18n} = useTranslation();\n");
            } else if let Some(ui_val) =
                try_parse_ui_local_var(lval, &lval_sub, &ui_helpers, &ui_locals)
            {
                ui_locals.insert(lname.clone(), expand_style_consts_in_ui(&ui_val, &style_consts));
            } else {
                derived_locals.push((lname.clone(), lowered_rhs));
            }
        }
    }

    let lowered_body_tsx = build_method.and_then(|m| m.root_ui.as_ref()).map(|root_ui| {
        let with_locals = expand_ui_locals(root_ui, &ui_locals);
        let expanded_ui = expand_ui_helper_calls(&with_locals, &ui_helpers, 0);
        let mut styled_ui = expand_style_consts_in_ui(&expanded_ui, &style_consts);
        if let Some(w_cls) = widget_cls.filter(|w| w.kind == ClassKind::StatefulWidget) {
            if !matches!(&styled_ui, UiExpr::Widget(w) if w.widget_type == "Scaffold") {
                for cls in &file.classes {
                    if cls.kind == ClassKind::StatelessWidget {
                        if let Some(outer_root) =
                            cls.build_method().and_then(|bm| bm.root_ui.as_ref())
                        {
                            let (sub_ui, matched) =
                                substitute_widget_call_in_ui(outer_root, &w_cls.name, &styled_ui);
                            if matched {
                                let exp_outer = expand_ui_helper_calls(&sub_ui, &ui_helpers, 0);
                                styled_ui = expand_style_consts_in_ui(&exp_outer, &style_consts);
                                break;
                            }
                        }
                    }
                }
            }
        }
        let mut body_str = lower_ui_expr_to_tsx(&styled_ui, ws, &setter_ctx, 2, false)
            .replace("props?.sys?.viewportWidth", "__ae_viewportWidth")
            .replace("props?.sys?.viewportHeight", "__ae_viewportHeight")
            .replace(crate::lower::wrapper_fold::LB_MAX_WIDTH, "__ae_viewportWidth")
            .replace(crate::lower::wrapper_fold::LB_MAX_HEIGHT, "__ae_viewportHeight");
        for (pf, val_js) in &screen_prop_fields {
            body_str = body_str.replace(&format!("props.{pf}"), val_js);
        }
        body_str
    });

    if !emitted_use_theme
        && !derived_locals.iter().any(|(n, _)| n == "theme")
        && lowered_body_tsx.as_ref().is_some_and(|b| {
            b.contains("theme.")
                || b.contains("theme ===")
                || b.contains("theme !==")
                || b.contains("theme ==")
        })
    {
        out.push_str("  const theme = useTheme();\n");
    }

    // Step B: State & resource hooks
    let state_hook_lines = emit_state_hooks_tsx(&model, &setter_ctx);
    let needs_vw = derived_locals.iter().any(|(_, r)| r.contains("__ae_viewportWidth"))
        || state_hook_lines.iter().any(|l| l.contains("__ae_viewportWidth"))
        || lowered_body_tsx.as_ref().is_some_and(|b| b.contains("__ae_viewportWidth"));
    let needs_vh = derived_locals.iter().any(|(_, r)| r.contains("__ae_viewportHeight"))
        || state_hook_lines.iter().any(|l| l.contains("__ae_viewportHeight"))
        || lowered_body_tsx.as_ref().is_some_and(|b| b.contains("__ae_viewportHeight"));
    if needs_vw && needs_vh {
        out.push_str(
            "  const { width: __ae_viewportWidth, height: __ae_viewportHeight } = useWindowDimensions();\n",
        );
    } else if needs_vw {
        out.push_str("  const { width: __ae_viewportWidth } = useWindowDimensions();\n");
    } else if needs_vh {
        out.push_str("  const { height: __ae_viewportHeight } = useWindowDimensions();\n");
    }
    for hook_line in state_hook_lines {
        out.push_str(
            &hook_line
                .replace("props?.sys?.viewportWidth", "__ae_viewportWidth")
                .replace("props?.sys?.viewportHeight", "__ae_viewportHeight")
                .replace(crate::lower::wrapper_fold::LB_MAX_WIDTH, "__ae_viewportWidth")
                .replace(crate::lower::wrapper_fold::LB_MAX_HEIGHT, "__ae_viewportHeight"),
        );
        out.push('\n');
    }

    // Step C: Derived local variables in `build`
    for (lname, lowered_rhs) in derived_locals {
        out.push_str(&format!("  const {lname} = {lowered_rhs};\n"));
    }

    // Step C2: WebMCP / native agent tools (`useTool(...)` calls in `initState` / `build` and
    // `@AgentTool(...)` methods on `State<T>` / `StatelessWidget`)
    for cls in [widget_cls, active_cls].into_iter().flatten() {
        for m in &cls.methods {
            for raw_tool in &m.tool_calls {
                if let Some(tool_tsx) = lower_use_tool_call_to_tsx(raw_tool, &setter_ctx) {
                    out.push_str(&format!("  {tool_tsx}\n"));
                }
            }
            if m.agent_tool_annotation.is_some() {
                if let Some(tool_tsx) = lower_agent_tool_method_to_tsx(m, &setter_ctx) {
                    out.push_str(&format!("  {tool_tsx}\n"));
                }
            }
        }
        if std::ptr::eq(cls, active_cls.unwrap_or(cls))
            && widget_cls.is_some_and(|w| std::ptr::eq(w, cls))
        {
            break;
        }
    }

    // Step D: Lifecycle & helper methods on `State<T>`
    if let Some(cls) = active_cls {
        for m in &cls.methods {
            if m.agent_tool_annotation.is_some() {
                continue;
            }
            if let Some(m_tsx) = lower_state_method_to_tsx(m, &setter_ctx) {
                out.push_str(&m_tsx);
                out.push('\n');
            }
        }
    }

    // Step E: Root UI expression
    if let Some(body_tsx) = lowered_body_tsx {
        out.push_str("  return (\n");
        out.push_str(&body_tsx);
        out.push_str("\n  );\n");
    } else {
        out.push_str("  return <main />;\n");
    }

    out.push_str("}\n");
    // `Navigator` calls lower to `router.*` wherever they appear (a method, a callback); the
    // component declares `router` once when its body uses it and no local or prop provides it.
    if uses_undeclared_router(&out[body_start..]) {
        out.insert_str(body_start, "  const router = useRouter();\n");
    }
    if is_reusable_component {
        out.push_str(&format!("export default {fn_name};\n"));
    }
    out
}

/// Whether `body` reads a bare `router.` (not `Aether.router.` or `x.router.`) without declaring
/// `router` (`const router =`, a `router` parameter, or a destructured `{ router }`).
fn uses_undeclared_router(body: &str) -> bool {
    let bytes = body.as_bytes();
    let uses = body.match_indices("router.").any(|(i, _)| {
        i == 0
            || !matches!(bytes[i - 1], b'.' | b'_' | b'$') && !bytes[i - 1].is_ascii_alphanumeric()
    });
    // A declaration or a parameter: `router` followed by `=`, `,`, `)`, `:` or `}` (a use is
    // always followed by `.`).
    let declared = ["const router", "let router", "var router"].iter().any(|d| body.contains(d))
        || body.match_indices("router").any(|(i, _)| {
            let before_ok = i == 0 || matches!(bytes[i - 1], b'(' | b',' | b'{' | b' ');
            let after = body[i + "router".len()..].trim_start();
            before_ok && after.starts_with([',', ')', ':', '}'])
        });
    uses && !declared
}

fn lower_mcp_app_value_to_tsx(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches("const ").trim();
    for prefix in ["McpApp(", "McpAppMeta("] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            if let Some(inner) = rest.strip_suffix(')') {
                return lower_mcp_app_args_to_tsx_object(inner);
            }
        }
    }
    let normalized = rewrite_mcp_app_nested_constructors(trimmed);
    lower_dart_expr(&normalized)
}

fn lower_mcp_app_args_to_tsx_object(raw_args: &str) -> String {
    let normalized = rewrite_mcp_app_nested_constructors(raw_args.trim());
    let code = DartCode::new(format!("__mcp({normalized})"));
    let mut fields = Vec::new();
    if let Some((_, args)) = code.expr().call() {
        for arg in args {
            if let Some((k, v)) = arg.named() {
                let val_src = code.text(&v.range).trim();
                let val_js = lower_dart_expr(val_src);
                fields.push(format!("{k}: {val_js}"));
            } else {
                let val_src = code.text(&arg.range).trim();
                if !val_src.is_empty() {
                    let val_js = lower_dart_expr(val_src);
                    fields.push(format!("uri: {val_js}"));
                }
            }
        }
    }
    format!("{{ {} }}", fields.join(", "))
}

fn rewrite_mcp_app_nested_constructors(input: &str) -> String {
    let mut cur = input.to_string();
    for _ in 0..4 {
        let file = SourceFile::new(&cur);
        let mut edits = Edits::default();
        file.root().walk(&mut |n| {
            let call_node = n.without_const();
            if let Some((callee, args)) = call_node.call() {
                if matches!(callee.ident(), Some("McpAppCsp" | "McpAppEntrypoint")) {
                    let inner = if let (Some(first), Some(last)) = (args.first(), args.last()) {
                        file.text(&(first.range.start..last.range.end)).trim()
                    } else {
                        ""
                    };
                    edits.replace(n.range.clone(), format!("{{{inner}}}"));
                }
            }
        });
        let Some(updated) = edits.apply(&cur) else {
            break;
        };
        cur = updated;
    }
    cur
}

struct DataClassSchema {
    fields: Vec<(String, Option<String>)>,
    getters: Vec<(String, String)>,
}

fn collect_data_class_schemas(
    file: &DartFile,
    ws: &DartWorkspace,
) -> BTreeMap<String, DataClassSchema> {
    let mut out = BTreeMap::new();
    for cls in file.classes.iter().chain(ws.modules.values().flat_map(|m| m.classes.iter())) {
        if cls.kind == ClassKind::DataClass {
            let fields: Vec<(String, Option<String>)> = cls
                .fields
                .iter()
                .filter(|f| !f.is_static_const)
                .map(|f| (f.name.clone(), f.initial_value.as_ref().map(|v| v.to_string())))
                .collect();
            let getters: Vec<(String, String)> =
                cls.getters.iter().map(|g| (g.name.clone(), g.expr_source.to_string())).collect();
            if !fields.is_empty() {
                out.insert(cls.name.clone(), DataClassSchema { fields, getters });
            }
        }
    }
    out
}

fn rewrite_data_classes_in_dart_file(
    file: &mut DartFile,
    schemas: &BTreeMap<String, DataClassSchema>,
) {
    for (_, val) in &mut file.ordered_top_consts {
        *val = rewrite_data_class_constructors(val, schemas);
    }
    for val in file.top_consts.values_mut() {
        *val = rewrite_data_class_constructors(val, schemas);
    }
    for cls in &mut file.classes {
        for f in &mut cls.fields {
            if let Some(init) = &mut f.initial_value {
                *init = rewrite_data_class_constructors_code(init, schemas);
            }
        }
        for g in &mut cls.getters {
            g.expr_source = rewrite_data_class_constructors_code(&g.expr_source, schemas);
        }
        for m in &mut cls.methods {
            for (_, lval) in &mut m.local_vars {
                *lval = rewrite_data_class_constructors_code(lval, schemas);
            }
            m.body_source = rewrite_data_class_constructors_code(&m.body_source, schemas);
        }
    }
}

fn rewrite_data_class_constructors_code(
    code: &DartCode,
    schemas: &BTreeMap<String, DataClassSchema>,
) -> DartCode {
    let s = code.as_str();
    if schemas.is_empty() || !schemas.keys().any(|k| s.contains(k.as_str())) {
        return code.clone();
    }
    let rewritten = rewrite_data_class_constructors(s, schemas);
    if rewritten == s {
        code.clone()
    } else {
        DartCode::new(rewritten)
    }
}

fn rewrite_data_class_constructors(
    input: &str,
    schemas: &BTreeMap<String, DataClassSchema>,
) -> String {
    if schemas.is_empty() || !schemas.keys().any(|k| input.contains(k.as_str())) {
        return input.to_string();
    }
    let file = SourceFile::new(input);
    let mut edits = Edits::default();
    file.root().walk(&mut |n| {
        let call_node = n.without_const();
        let Some((callee, args)) = call_node.call() else { return };
        let Some(cls_name) = callee.ident() else { return };
        let Some(schema) = schemas.get(cls_name) else { return };
        let fields = &schema.fields;
        let mut bound: BTreeMap<String, String> = BTreeMap::new();
        let mut pos_idx = 0usize;
        for arg in args {
            if let Some((k, v)) = arg.named() {
                let val_src = file.text(&v.range).trim();
                bound.insert(k.to_string(), rewrite_data_class_constructors(val_src, schemas));
            } else {
                let val_src = file.text(&arg.range).trim();
                if !val_src.is_empty() {
                    if let Some((fname, _)) = fields.get(pos_idx) {
                        bound.insert(
                            fname.clone(),
                            rewrite_data_class_constructors(val_src, schemas),
                        );
                    }
                    pos_idx += 1;
                }
            }
        }
        let mut obj_parts = Vec::new();
        let mut field_bindings: BTreeMap<String, String> = BTreeMap::new();
        for (fname, def_opt) in fields {
            if let Some(v) = bound.get(fname) {
                obj_parts.push(format!("{fname}: {v}"));
                field_bindings.insert(fname.clone(), format!("({v})"));
            } else if let Some(def) = def_opt {
                obj_parts.push(format!("{fname}: {def}"));
                field_bindings.insert(fname.clone(), format!("({def})"));
            }
        }
        for (gname, gexpr) in &schema.getters {
            if !bound.contains_key(gname) {
                let sub = substitute_dart_identifiers(gexpr, &field_bindings);
                obj_parts.push(format!("{gname}: {sub}"));
                field_bindings.insert(gname.clone(), format!("({sub})"));
            }
        }
        edits.replace(n.range.clone(), format!("{{ {} }}", obj_parts.join(", ")));
    });
    edits.apply(input).unwrap_or_else(|| input.to_string())
}

fn lower_use_tool_call_to_tsx(raw_args: &str, setter_ctx: &SetterContext) -> Option<String> {
    let trimmed = raw_args.trim();
    if trimmed.is_empty() {
        return None;
    }
    let code = DartCode::new(format!("__tool({trimmed})"));
    let (_, args) = code.expr().call()?;
    let mut name_js: Option<String> = None;
    let mut opt_fields: Vec<String> = Vec::new();

    for arg in args {
        if let Some((k, v)) = arg.named() {
            let val_src = code.text(&v.range).trim();
            if k == "name" && name_js.is_none() {
                name_js = Some(lower_dart_expr(val_src));
            } else if k == "parameters" {
                let params_js = lower_tool_parameters_expr(val_src);
                opt_fields.push(format!("parameters: {params_js}"));
            } else if k == "execute" {
                let cb_js = lower_dart_callback_to_tsx(val_src, setter_ctx);
                opt_fields.push(format!("execute: {cb_js}"));
            } else {
                let val_js = lower_dart_expr(val_src);
                opt_fields.push(format!("{k}: {val_js}"));
            }
        } else if name_js.is_none() {
            let val_src = code.text(&arg.range).trim();
            if !val_src.is_empty() {
                name_js = Some(lower_dart_expr(val_src));
            }
        }
    }

    let tool_name = name_js?;
    Some(format!("useTool({tool_name}, {{ {} }});", opt_fields.join(", ")))
}

fn lower_agent_tool_method_to_tsx(m: &MethodDecl, setter_ctx: &SetterContext) -> Option<String> {
    let raw_ann = m.agent_tool_annotation.as_deref()?;
    let code = DartCode::new(format!("__tool({raw_ann})"));
    let (_, args) = code.expr().call()?;
    let mut name_js: Option<String> = None;
    let mut opt_fields: Vec<String> = Vec::new();

    for arg in args {
        if let Some((k, v)) = arg.named() {
            let val_src = code.text(&v.range).trim();
            if k == "name" && name_js.is_none() {
                name_js = Some(lower_dart_expr(val_src));
            } else if k == "parameters" {
                let params_js = lower_tool_parameters_expr(val_src);
                opt_fields.push(format!("parameters: {params_js}"));
            } else {
                let val_js = lower_dart_expr(val_src);
                opt_fields.push(format!("{k}: {val_js}"));
            }
        } else if name_js.is_none() {
            let val_src = code.text(&arg.range).trim();
            if !val_src.is_empty() {
                name_js = Some(lower_dart_expr(val_src));
            }
        }
    }

    let body_trimmed = m.body_source.as_str().trim();
    if !body_trimmed.is_empty() && body_trimmed != "{}" {
        let closure_src = format!("{} {}", m.params_source, body_trimmed);
        let cb_js = lower_dart_callback_to_tsx(&closure_src, setter_ctx);
        opt_fields.push(format!("execute: {cb_js}"));
    }

    let tool_name = name_js?;
    Some(format!("useTool({tool_name}, {{ {} }});", opt_fields.join(", ")))
}

fn lower_tool_parameters_expr(raw_params: &str) -> String {
    let mut cur = raw_params.trim().to_string();
    for _ in 0..4 {
        let file = SourceFile::new(&cur);
        let mut edits = Edits::default();
        file.root().walk(&mut |n| {
            let call_node = n.without_const();
            if let Some((callee, args)) = call_node.call() {
                if callee.ident() == Some("ToolParam") {
                    let inner = if let (Some(first), Some(last)) = (args.first(), args.last()) {
                        file.text(&(first.range.start..last.range.end)).trim()
                    } else {
                        ""
                    };
                    edits.replace(n.range.clone(), format!("{{{inner}}}"));
                }
            }
        });
        let Some(updated) = edits.apply(&cur) else {
            break;
        };
        cur = updated;
    }
    let mut lowered = lower_dart_expr(&cur);
    lowered = lowered.replace("enumValues:", "enum:");
    unquote_bind_identifiers_in_tool_params(&lowered)
}

fn camel_to_snake_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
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

fn unquote_bind_identifiers_in_tool_params(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(idx) = rest.find("bind:") {
        out.push_str(&rest[..idx + "bind:".len()]);
        let after = &rest[idx + "bind:".len()..];
        let trimmed = after.trim_start();
        let ws_len = after.len() - trimmed.len();
        out.push_str(&after[..ws_len]);
        if let Some(q) = trimmed.chars().next().filter(|&c| c == '\'' || c == '"') {
            if let Some(end_q) = trimmed[1..].find(q) {
                let ident = &trimmed[1..1 + end_q];
                if !ident.is_empty() && ident.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    out.push_str(ident);
                    rest = &trimmed[1 + end_q + 1..];
                    continue;
                }
            }
        }
        rest = trimmed;
    }
    out.push_str(rest);
    out
}

fn substitute_widget_call_in_ui(
    ui: &UiExpr,
    target_widget_name: &str,
    replacement: &UiExpr,
) -> (UiExpr, bool) {
    match ui {
        UiExpr::Widget(w) if w.widget_type == target_widget_name => (replacement.clone(), true),
        UiExpr::Widget(w) => {
            let mut cloned = w.clone();
            let mut changed = false;
            if let Some(c_ui) = &w.child_ui {
                let (sub, c) = substitute_widget_call_in_ui(c_ui, target_widget_name, replacement);
                if c {
                    cloned.child_ui = Some(Box::new(sub));
                    changed = true;
                }
            }
            if !w.children_ui.is_empty() {
                let mut new_children = Vec::with_capacity(w.children_ui.len());
                for item in &w.children_ui {
                    let (sub, c) =
                        substitute_widget_call_in_ui(item, target_widget_name, replacement);
                    changed |= c;
                    new_children.push(sub);
                }
                if changed {
                    cloned.children_ui = new_children;
                }
            }
            for val in cloned.named_ui_args.values_mut() {
                let (sub, c) = substitute_widget_call_in_ui(val, target_widget_name, replacement);
                if c {
                    *val = sub;
                    changed = true;
                }
            }
            (UiExpr::Widget(cloned), changed)
        }
        UiExpr::Fragment(items) => {
            let mut changed = false;
            let out = items
                .iter()
                .map(|item| {
                    let (sub, c) =
                        substitute_widget_call_in_ui(item, target_widget_name, replacement);
                    changed |= c;
                    sub
                })
                .collect();
            (UiExpr::Fragment(out), changed)
        }
        UiExpr::If { cond, then_branch } => {
            let (sub, c) =
                substitute_widget_call_in_ui(then_branch, target_widget_name, replacement);
            (UiExpr::If { cond: cond.clone(), then_branch: Box::new(sub) }, c)
        }
        UiExpr::Ternary { cond, then_branch, else_branch } => {
            let (sub_t, ct) =
                substitute_widget_call_in_ui(then_branch, target_widget_name, replacement);
            let (sub_e, ce) =
                substitute_widget_call_in_ui(else_branch, target_widget_name, replacement);
            (
                UiExpr::Ternary {
                    cond: cond.clone(),
                    then_branch: Box::new(sub_t),
                    else_branch: Box::new(sub_e),
                },
                ct || ce,
            )
        }
        UiExpr::MapCall { receiver, params, local_vars, body } => {
            let (sub, c) = substitute_widget_call_in_ui(body, target_widget_name, replacement);
            (
                UiExpr::MapCall {
                    receiver: receiver.clone(),
                    params: params.clone(),
                    local_vars: local_vars.clone(),
                    body: Box::new(sub),
                },
                c,
            )
        }
        UiExpr::StringLit(_) | UiExpr::Expr(_) => (ui.clone(), false),
    }
}
