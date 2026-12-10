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

//! Dart AST extractor reading the lossless syntax tree (`crate::syntax`) to produce
//! imports, `@Screen` annotations, `StatelessWidget` / `StatefulWidget` / `State<T>` /
//! `CustomPainter` classes, fields, getters, methods, `setState` mutations, and nested
//! `UiExpr` / `WidgetNode` trees.

use crate::ast::{
    ClassDecl, ClassKind, DartCode, DartFile, FieldDecl, GetterDecl, ImportDecl, MethodDecl,
    ScreenAnnotation, SetStateBlock, StateFieldKind, UiExpr, WidgetNode,
};
use crate::diag::DartDiagnosticSink;
use crate::syntax::{Edits, Kind, Node, SourceFile};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

/// Authored code, with the expression idioms lowered (`idioms::exprs`).
fn code(src: impl Into<String>) -> DartCode {
    DartCode::authored(src)
}

/// Parses a [`SourceFile`] into a [`DartFile`] AST, reporting syntax errors (`AE2001`).
pub fn parse_source_file(
    file: &Arc<SourceFile>,
    file_name: &str,
    sink: &mut DartDiagnosticSink,
) -> DartFile {
    let mut out = DartFile { file_name: file_name.to_string(), ..Default::default() };

    if file.report_syntax_errors(file_name, sink) {
        return out;
    }

    let root = file.root();
    let top_items: &[Node] = match &root.kind {
        Kind::Group { tag: "code", children } => children,
        _ => std::slice::from_ref(root),
    };

    let mut pending_screen: Option<ScreenAnnotation> = None;
    let mut pending_stylesheet: Option<String> = None;

    for node in top_items {
        match &node.kind {
            Kind::Group { tag: tag @ ("import" | "export"), children } => {
                let is_export = *tag == "export";
                let start_span = file.span(&(node.range.start..node.range.start + tag.len()));
                if let Some(Node { kind: Kind::Str(uri, _), .. }) = children.first() {
                    if children.len() < 2 {
                        sink.error(
                            "AE2001",
                            file_name,
                            start_span,
                            "Expected ';' after import/export directive",
                        );
                    }
                    out.imports.push(ImportDecl { uri: uri.clone(), is_export, span: start_span });
                } else {
                    sink.error(
                        "AE2001",
                        file_name,
                        start_span,
                        "Expected string literal URI after import/export",
                    );
                }
            }
            Kind::Annotation { name, args } if name == "Screen" => {
                let ann = parse_screen_annotation_node(node, args, file);
                out.screen_annotation = Some(ann.clone());
                pending_screen = Some(ann);
            }
            Kind::Annotation { name, .. } if name == "McpApp" || name == "McpAppMeta" => {
                out.mcp_app_annotation = extract_annotation_args_text(file, node);
            }
            Kind::Annotation { name, args } if name == "StyleSheet" => {
                if let Some(Node { kind: Kind::Str(path, _), .. }) = args.first() {
                    out.style_sheet = Some(path.clone());
                    pending_stylesheet = Some(path.clone());
                }
            }
            Kind::Class { name, body } => {
                let decl_kw = leading_decl_keyword(file.text(&node.range));
                if decl_kw == "enum" {
                    parse_enum_decl(name, body, file, &mut out);
                } else if decl_kw == "class" {
                    if let Some(cls) = parse_class_decl_node(
                        node,
                        name,
                        body,
                        file,
                        pending_stylesheet.is_some(),
                        file_name,
                        sink,
                    ) {
                        let _ = pending_screen.take();
                        let _ = pending_stylesheet.take();
                        out.classes.push(cls);
                    }
                }
            }
            Kind::VarDecl(vars) => {
                let header = file.text(&node.range).trim_start();
                if strip_keyword_prefix(header, "const").is_some()
                    || strip_keyword_prefix(header, "final").is_some()
                {
                    for v in vars {
                        if let Kind::Variable { name, init: Some(init_node), .. } = &v.kind {
                            let val_str = file.text(&init_node.range).trim().to_string();
                            out.top_consts.insert(name.clone(), val_str.clone());
                            out.ordered_top_consts.push((name.clone(), val_str));
                        }
                    }
                }
            }
            Kind::Function { name, params, body, getter: false }
                if name == "loader" || name == "action" =>
            {
                let m = parse_method_decl_node(name, params, body, &node.range, file);
                out.top_functions.push(m);
            }
            _ => {}
        }
    }

    out
}

fn leading_decl_keyword<'a>(text: &'a str) -> &'a str {
    let mut rest = text.trim_start();
    while let Some(after) = strip_keyword_prefix(rest, "abstract")
        .or_else(|| strip_keyword_prefix(rest, "base"))
        .or_else(|| strip_keyword_prefix(rest, "final"))
        .or_else(|| strip_keyword_prefix(rest, "sealed"))
        .or_else(|| strip_keyword_prefix(rest, "interface"))
    {
        rest = after.trim_start();
    }
    rest.split(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or("")
}

fn strip_keyword_prefix<'a>(s: &'a str, kw: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(kw)?;
    if rest.chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some(rest)
}

fn parse_screen_annotation_node(node: &Node, args: &[Node], file: &SourceFile) -> ScreenAnnotation {
    let mut ann = ScreenAnnotation { span: file.span(&node.range), ..Default::default() };
    for arg in args {
        let Kind::Named { name: key_name, value } = &arg.kind else { continue };
        if key_name == "revalidateSeconds" {
            // `60` (seconds), `0` (never, the default), or `-1` (always).
            let raw: String =
                file.text(&value.range).chars().filter(|c| !c.is_whitespace()).collect();
            if let Ok(n) = raw.parse::<i64>() {
                ann.revalidate_seconds = Some(n);
            }
            continue;
        }
        match &value.without_const().kind {
            Kind::Str(val, _) => match key_name.as_str() {
                "title" => ann.title = val.clone(),
                "description" => ann.description = Some(val.clone()),
                "lang" => ann.lang = Some(val.clone()),
                "dir" => ann.dir = Some(val.clone()),
                "offline" => ann.offline = Some(val.clone()),
                "offlineMode" => ann.offline_mode = Some(val.clone()),
                "scriptModule" => ann.script_module = Some(val.clone()),
                "mockFile" => ann.mock_file = Some(val.clone()),
                _ => {}
            },
            Kind::List(items) if key_name == "channels" => {
                for item in items {
                    if let Kind::Str(ch, _) = &item.kind {
                        ann.channels.push(ch.clone());
                    }
                }
            }
            Kind::Lit => {
                let raw = file.text(&value.range).trim();
                if key_name == "trusted" && (raw == "true" || raw == "false") {
                    ann.trusted = Some(raw == "true");
                }
            }
            _ => {}
        }
    }
    ann
}

fn extract_annotation_args_text(file: &SourceFile, node: &Node) -> Option<String> {
    let raw = file.text(&node.range);
    let open = raw.find('(')?;
    let close = raw.rfind(')')?;
    (close >= open + 1).then(|| raw[open + 1..close].trim().to_string())
}

fn parse_enum_decl(name: &str, body: &Node, file: &SourceFile, out: &mut DartFile) {
    if name.is_empty() {
        return;
    }
    let Kind::Block(stmts) = &body.kind else { return };
    let body_text = file.text(&body.range);
    let semi_cutoff = body_text.find(';').map(|rel| body.range.start + rel).unwrap_or(usize::MAX);
    let mut variants = Vec::new();
    for stmt in stmts {
        if stmt.range.start >= semi_cutoff {
            break;
        }
        if let Kind::Ident(v) = &stmt.kind {
            variants.push(format!("{v}: '{v}'"));
        } else if let Kind::Call { callee, .. } = &stmt.kind {
            if let Some(v) = callee.ident() {
                variants.push(format!("{v}: '{v}'"));
            }
        }
    }
    if !variants.is_empty() {
        let obj_expr = format!("{{ {} }}", variants.join(", "));
        out.top_consts.insert(name.to_string(), obj_expr.clone());
        out.ordered_top_consts.push((name.to_string(), obj_expr));
    }
}

fn parse_class_decl_node(
    node: &Node,
    name: &str,
    body: &Node,
    file: &Arc<SourceFile>,
    has_stylesheet_ann: bool,
    file_name: &str,
    sink: &mut DartDiagnosticSink,
) -> Option<ClassDecl> {
    let class_span = file.span(&(node.range.start..node.range.start + 5));
    if name.is_empty() {
        sink.error("AE2001", file_name, class_span, "Expected class name after 'class'");
        return None;
    }
    if matches!(body.kind, Kind::Raw) {
        sink.error(
            "AE2001",
            file_name,
            class_span,
            format!("Expected '{{' to open class body for '{name}'"),
        );
        return None;
    }
    let Kind::Block(member_nodes) = &body.kind else {
        return None;
    };

    let header_text = file.text(&(node.range.start..body.range.start));
    let (superclass, state_widget_target) = parse_class_header_extends(header_text);

    let kind = match superclass.as_deref() {
        Some("StatelessWidget") => ClassKind::StatelessWidget,
        Some("StatefulWidget") => ClassKind::StatefulWidget,
        Some("State") => ClassKind::StateClass,
        Some("CustomPainter") => ClassKind::CustomPainter,
        _ if has_stylesheet_ann => ClassKind::StyleClass,
        _ => ClassKind::DataClass,
    };

    let mut fields = Vec::new();
    let mut getters = Vec::new();
    let mut methods = Vec::new();

    parse_class_members_from_nodes(
        member_nodes,
        file,
        name,
        kind,
        &mut fields,
        &mut getters,
        &mut methods,
    );

    Some(ClassDecl {
        name: name.to_string(),
        superclass,
        state_widget_target,
        kind,
        fields,
        getters,
        methods,
        span: class_span,
    })
}

fn parse_class_header_extends(header: &str) -> (Option<String>, Option<String>) {
    let bytes = header.as_bytes();
    let mut i = 0usize;
    while i + 7 <= bytes.len() {
        if &bytes[i..i + 7] == b"extends" {
            let prev_ok = i == 0 || (!bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_');
            let next_ok = i + 7 == bytes.len()
                || (!bytes[i + 7].is_ascii_alphanumeric() && bytes[i + 7] != b'_');
            if prev_ok && next_ok {
                let after = header[i + 7..].trim_start();
                let sup_len =
                    after.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count();
                if sup_len > 0 {
                    let sup = after[..sup_len].to_string();
                    let rest = after[sup_len..].trim_start();
                    let target = if let Some(inside) = rest.strip_prefix('<') {
                        let inside = inside.trim_start();
                        let t_len = inside
                            .bytes()
                            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                            .count();
                        (t_len > 0).then(|| inside[..t_len].to_string())
                    } else {
                        None
                    };
                    return (Some(sup), target);
                }
            }
        }
        i += 1;
    }
    (None, None)
}

fn parse_class_members_from_nodes(
    member_nodes: &[Node],
    file: &Arc<SourceFile>,
    class_name: &str,
    class_kind: ClassKind,
    fields: &mut Vec<FieldDecl>,
    getters: &mut Vec<GetterDecl>,
    methods: &mut Vec<MethodDecl>,
) {
    let mut pending_field_kind: Option<StateFieldKind> = None;
    let mut pending_agent_tool: Option<String> = None;
    let mut ctor_defaults: BTreeMap<String, DartCode> = BTreeMap::new();

    for member in member_nodes {
        match &member.kind {
            Kind::Annotation { name: ann_name, args } => {
                if ann_name == "AgentTool" {
                    pending_agent_tool = extract_annotation_args_text(file, member);
                } else if let Some(fk) = parse_field_annotation_node(ann_name, args, file) {
                    pending_field_kind = Some(fk);
                }
                continue;
            }
            Kind::Function { name, params, body, getter } => {
                if name == class_name {
                    let params_code = DartCode::from_range(Arc::clone(file), params.clone());
                    extract_ctor_defaults_from_node(params_code.tree(), file, &mut ctor_defaults);
                    pending_field_kind = None;
                    continue;
                }
                if *getter {
                    let expr_source = if let Kind::Block(stmts) = &body.kind {
                        fold_block_getter_body_stmts(stmts, body, file)
                    } else {
                        DartCode::authored_from_range(file, body.range.clone())
                    };
                    getters.push(GetterDecl {
                        name: name.clone(),
                        return_type: "dynamic".to_string(),
                        expr_source,
                        span: file.span(&member.range),
                    });
                    pending_field_kind = None;
                    continue;
                }
                let mut m = parse_method_decl_node(name, params, body, &member.range, file);
                m.agent_tool_annotation = pending_agent_tool.take();
                methods.push(m);
                pending_field_kind = None;
            }
            Kind::VarDecl(vars) => {
                let Some(first_var) = vars.first() else {
                    pending_field_kind = None;
                    continue;
                };
                let Kind::Variable { name_range: first_name_range, .. } = &first_var.kind else {
                    pending_field_kind = None;
                    continue;
                };
                let raw_prefix = file.text(&(member.range.start..first_name_range.start)).trim();
                let (is_static, is_const, is_final, clean_ty) =
                    parse_field_modifiers_and_type(raw_prefix);
                for var_node in vars {
                    let Kind::Variable { name: f_name, init, .. } = &var_node.kind else {
                        continue;
                    };
                    let initial_value =
                        init.as_ref().map(|n| DartCode::authored_from_range(file, n.range.clone()));
                    let default_kind = if class_kind == ClassKind::StatelessWidget
                        || class_kind == ClassKind::StatefulWidget
                    {
                        StateFieldKind::PropField
                    } else if clean_ty == "FocusNode"
                        || initial_value
                            .as_ref()
                            .is_some_and(|v| v.expr().call_ident() == Some("FocusNode"))
                    {
                        StateFieldKind::RefField
                    } else {
                        StateFieldKind::LocalState
                    };
                    fields.push(FieldDecl {
                        name: f_name.clone(),
                        ty: clean_ty.clone(),
                        is_final,
                        is_static_const: is_static && (is_const || is_final),
                        initial_value,
                        kind: pending_field_kind.take().unwrap_or(default_kind),
                        span: file.span(&member.range),
                    });
                }
            }
            _ => {
                let inner = member.without_const();
                if let Kind::Call { callee, .. } = &inner.kind {
                    let is_ctor = callee.ident() == Some(class_name)
                        || callee.qualified().is_some_and(|(t, _)| t == class_name);
                    if is_ctor {
                        extract_ctor_defaults_from_node(inner, file, &mut ctor_defaults);
                        pending_field_kind = None;
                        continue;
                    }
                }
                pending_field_kind = None;
            }
        }
    }

    for f in fields.iter_mut() {
        if f.initial_value.is_none() {
            if let Some(def) = ctor_defaults.get(&f.name) {
                f.initial_value = Some(def.clone());
            }
        }
    }

    if class_kind == ClassKind::StatelessWidget {
        if let Some(build_m) = methods.iter_mut().find(|m| m.name == "build") {
            for f in fields.iter_mut() {
                if f.initial_value.is_none() && !f.is_static_const && f.name != "child" {
                    if let Some((full_match, fallback_expr)) =
                        extract_null_coalesce_fallback(&build_m.body_source, &f.name)
                    {
                        f.initial_value = Some(fallback_expr);
                        build_m.body_source =
                            replace_str_in_dart_code(&build_m.body_source, &full_match, &f.name);
                        if let Some(ret_src) = &mut build_m.return_expr_source {
                            *ret_src = replace_str_in_dart_code(ret_src, &full_match, &f.name);
                        }
                        if let Some(root_ui) = &mut build_m.root_ui {
                            replace_str_in_ui_expr(root_ui, &full_match, &f.name);
                        }
                        if let Some(root_w) = &mut build_m.root_widget {
                            replace_str_in_widget_node(root_w, &full_match, &f.name);
                        }
                    }
                }
            }
        }
    }

    if class_kind == ClassKind::StateClass && fields.iter().any(|f| f.initial_value.is_none()) {
        let mut remove_empty_init_state = false;
        if let Some(init_m) = methods.iter_mut().find(|m| m.name == "initState") {
            if let Some(empty) = extract_init_state_field_assignments(init_m, fields) {
                remove_empty_init_state = empty;
            }
        }
        if remove_empty_init_state {
            methods.retain(|m| m.name != "initState");
        }
    }
}

fn parse_field_modifiers_and_type(raw_prefix: &str) -> (bool, bool, bool, String) {
    let mut is_static = false;
    let mut is_const = false;
    let mut is_final = false;
    let mut rest = raw_prefix.trim();
    loop {
        if let Some(after) = strip_keyword_prefix(rest, "static") {
            is_static = true;
            rest = after.trim_start();
        } else if let Some(after) = strip_keyword_prefix(rest, "const") {
            is_const = true;
            rest = after.trim_start();
        } else if let Some(after) = strip_keyword_prefix(rest, "final") {
            is_final = true;
            rest = after.trim_start();
        } else if let Some(after) = strip_keyword_prefix(rest, "late")
            .or_else(|| strip_keyword_prefix(rest, "covariant"))
            .or_else(|| strip_keyword_prefix(rest, "external"))
        {
            rest = after.trim_start();
        } else {
            break;
        }
    }
    (is_static, is_const, is_final, rest.trim().to_string())
}

fn extract_ctor_defaults_from_node(
    node: &Node,
    file: &Arc<SourceFile>,
    ctor_defaults: &mut BTreeMap<String, DartCode>,
) {
    node.walk(&mut |n| {
        if let Kind::Group { tag: "assign", children } = &n.kind {
            if children.len() == 2 {
                if let Some(("this", field_name)) = children[0].qualified() {
                    if file.text(&(children[0].range.end..children[1].range.start)).trim() == "=" {
                        let def_code =
                            DartCode::authored_from_range(file, children[1].range.clone());
                        ctor_defaults.insert(field_name.to_string(), def_code);
                    }
                }
            }
        }
    });
}

fn extract_null_coalesce_fallback(
    body_code: &DartCode,
    field_name: &str,
) -> Option<(String, DartCode)> {
    let mut found: Option<(String, DartCode)> = None;
    body_code.tree().walk(&mut |n| {
        if found.is_some() {
            return;
        }
        if let Kind::Group { tag: "binary", children } = &n.kind {
            if children.len() == 2 && children[0].ident() == Some(field_name) {
                let op = body_code.text(&(children[0].range.end..children[1].range.start)).trim();
                if op == "??" {
                    let full_match = body_code.text(&n.range).to_string();
                    let fallback =
                        DartCode::authored_from_range(body_code.file(), children[1].range.clone());
                    found = Some((full_match, fallback));
                }
            }
        }
    });
    found
}

fn replace_str_in_dart_code(code: &DartCode, needle: &str, replacement: &str) -> DartCode {
    if !code.as_str().contains(needle) {
        return code.clone();
    }
    let replaced = code.as_str().replace(needle, replacement);
    DartCode::from_file(code.file().rewrite_slice(code.range(), replaced))
}

fn replace_str_in_ui_expr(ui: &mut UiExpr, needle: &str, replacement: &str) {
    match ui {
        UiExpr::Widget(w) => replace_str_in_widget_node(w, needle, replacement),
        UiExpr::Fragment(items) => {
            for item in items {
                replace_str_in_ui_expr(item, needle, replacement);
            }
        }
        UiExpr::If { cond, then_branch } => {
            *cond = replace_str_in_dart_code(cond, needle, replacement);
            replace_str_in_ui_expr(then_branch, needle, replacement);
        }
        UiExpr::Ternary { cond, then_branch, else_branch } => {
            *cond = replace_str_in_dart_code(cond, needle, replacement);
            replace_str_in_ui_expr(then_branch, needle, replacement);
            replace_str_in_ui_expr(else_branch, needle, replacement);
        }
        UiExpr::MapCall { receiver, local_vars, body, .. } => {
            *receiver = replace_str_in_dart_code(receiver, needle, replacement);
            for (_, lval) in local_vars {
                *lval = replace_str_in_dart_code(lval, needle, replacement);
            }
            replace_str_in_ui_expr(body, needle, replacement);
        }
        UiExpr::StringLit(s) | UiExpr::Expr(s) => {
            *s = replace_str_in_dart_code(s, needle, replacement);
        }
    }
}

fn replace_str_in_widget_node(w: &mut WidgetNode, needle: &str, replacement: &str) {
    for a in &mut w.positional_args {
        *a = replace_str_in_dart_code(a, needle, replacement);
    }
    for v in w.named_args.values_mut() {
        *v = replace_str_in_dart_code(v, needle, replacement);
    }
    for (_, v) in &mut w.ordered_named_args {
        *v = replace_str_in_dart_code(v, needle, replacement);
    }
    for v in w.named_ui_args.values_mut() {
        replace_str_in_ui_expr(v, needle, replacement);
    }
    if let Some(c_ui) = &mut w.child_ui {
        replace_str_in_ui_expr(c_ui, needle, replacement);
    }
    for c_ui in &mut w.children_ui {
        replace_str_in_ui_expr(c_ui, needle, replacement);
    }
    w.raw_source = replace_str_in_dart_code(&w.raw_source, needle, replacement);
}

fn extract_init_state_field_assignments(
    init_m: &mut MethodDecl,
    fields: &mut [FieldDecl],
) -> Option<bool> {
    let body_code = init_m.body_source.clone();
    let file = body_code.file();
    let block_node = body_code.expr();
    let Kind::Block(stmts) = &block_node.kind else {
        return None;
    };

    let mut edits = Edits::default();
    let mut extracted_indices = Vec::new();

    for f in fields.iter_mut() {
        if f.initial_value.is_some() {
            continue;
        }
        for (idx, stmt) in stmts.iter().enumerate() {
            if extracted_indices.contains(&idx) {
                continue;
            }
            if let Kind::Group { tag: "assign", children } = &stmt.kind {
                if children.len() == 2 && children[0].ident() == Some(f.name.as_str()) {
                    let op = file.text(&(children[0].range.end..children[1].range.start)).trim();
                    if op == "=" {
                        f.initial_value =
                            Some(DartCode::authored_from_range(file, children[1].range.clone()));
                        let mut rm_end = stmt.range.end;
                        let tail = file.text(&(rm_end..block_node.range.end));
                        if let Some(semi_rel) = tail.find(';') {
                            if tail[..semi_rel].trim().is_empty() {
                                rm_end += semi_rel + 1;
                            }
                        }
                        edits.replace(stmt.range.start..rm_end, "");
                        extracted_indices.push(idx);
                        break;
                    }
                }
            }
        }
    }

    if extracted_indices.is_empty() {
        return Some(false);
    }

    if let Some(rewritten) = body_code.apply(edits) {
        init_m.body_source = code(rewritten);
    }

    let only_super_remains = stmts.iter().enumerate().all(|(idx, stmt)| {
        if extracted_indices.contains(&idx) {
            return true;
        }
        matches!(
            &stmt.kind,
            Kind::Call { callee, args }
                if callee.qualified() == Some(("super", "initState")) && args.is_empty()
        )
    });

    Some(only_super_remains && init_m.tool_calls.is_empty())
}

fn parse_field_annotation_node(
    ann_name: &str,
    args: &[Node],
    file: &SourceFile,
) -> Option<StateFieldKind> {
    let mut pos_str: Option<String> = None;
    let mut named_strs: BTreeMap<String, String> = BTreeMap::new();
    let mut named_ints: BTreeMap<String, i64> = BTreeMap::new();

    for arg in args {
        match &arg.kind {
            Kind::Str(s, _) if pos_str.is_none() => {
                pos_str = Some(s.clone());
            }
            Kind::Named { name: key, value } => match &value.kind {
                Kind::Str(v, _) => {
                    named_strs.insert(key.clone(), v.clone());
                }
                Kind::Lit => {
                    let raw = file.text(&value.range).trim();
                    if let Ok(n) = raw.parse::<i64>() {
                        named_ints.insert(key.clone(), n);
                    } else {
                        named_strs.insert(key.clone(), raw.to_string());
                    }
                }
                _ => {
                    named_strs.insert(key.clone(), file.text(&value.range).trim().to_string());
                }
            },
            _ => {}
        }
    }

    match ann_name {
        "SessionState" => Some(StateFieldKind::SessionState { key: pos_str.unwrap_or_default() }),
        "PersistentState" | "Persisted" => {
            Some(StateFieldKind::PersistentState { key: pos_str.unwrap_or_default() })
        }
        "Experiment" => Some(StateFieldKind::Experiment { flag: pos_str.unwrap_or_default() }),
        "QueryResource" | "Query" => Some(StateFieldKind::QueryResource {
            id: named_strs.get("id").cloned().or(pos_str).unwrap_or_default(),
            url: named_strs.get("url").cloned().unwrap_or_default(),
            stale_time_ms: named_ints.get("staleTimeMs").copied(),
            max_retries: named_ints.get("maxRetries").copied(),
            retry_backoff_ms: named_ints.get("retryBackoffMs").copied(),
        }),
        "EntityResource" | "Entity" => Some(StateFieldKind::EntityResource {
            entity_type: named_strs.get("entityType").cloned().or(pos_str).unwrap_or_default(),
            key: named_strs.get("key").cloned().unwrap_or_default(),
            key_getter: named_strs.get("keyGetter").cloned(),
            updater: named_strs.get("updater").cloned(),
            remover: named_strs.get("remover").cloned(),
        }),
        "EntitySetResource" | "EntitySet" => {
            let has_fetch_url = named_strs.contains_key("fetchUrl");
            let stale_time_ms = named_ints.get("staleTimeMs").copied();
            let url = named_strs
                .get("fetchUrl")
                .or_else(|| named_strs.get("url"))
                .cloned()
                .unwrap_or_default();
            Some(StateFieldKind::EntitySetResource {
                id: named_strs.get("id").cloned().or(pos_str).unwrap_or_default(),
                url,
                entity_type: named_strs.get("entityType").cloned().unwrap_or_default(),
                key_field: named_strs.get("keyField").cloned(),
                items_path: named_strs.get("itemsPath").cloned(),
                stale_time_ms,
                destructured_status: has_fetch_url || stale_time_ms.is_some(),
            })
        }
        _ => None,
    }
}

fn parse_method_decl_node(
    name: &str,
    params: &Range<usize>,
    body: &Node,
    member_range: &Range<usize>,
    file: &Arc<SourceFile>,
) -> MethodDecl {
    let start_span = file.span(member_range);
    let params_source = {
        let s = file.text(params);
        if s.is_empty() {
            "()".to_string()
        } else {
            s.to_string()
        }
    };
    let between = file.text(&(params.end..body.range.start));
    let is_async = between.split_whitespace().any(|w| w == "async");
    // `Widget _card({required Widget child})`: a method declared to return a widget is UI even
    // when it returns another helper's result (`return _card(child: ...)`) rather than a widget
    // constructor, so it is inlined like any UI helper instead of lowered as script.
    let head = file.text(&(member_range.start.min(params.start)..params.start));
    let returns_widget = head
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .take_while(|w| *w != name)
        .any(|w| matches!(w, "Widget" | "PreferredSizeWidget"));

    if let Kind::Block(stmts) = &body.kind {
        let body_code = DartCode::authored_from_range(file, body.range.clone());
        let tool_calls = extract_use_tool_calls_from_stmts(stmts, file);
        let (cand_locals, cand_ui, cand_ret_src) =
            extract_build_locals_and_return_ui_from_stmts(stmts, file);
        let is_ui_method = name == "build"
            || cand_ui.as_ref().is_some_and(ui_expr_contains_widget)
            || (returns_widget && cand_ui.is_some());
        let (local_vars, root_ui, return_expr_source) = if is_ui_method {
            (cand_locals, cand_ui, cand_ret_src)
        } else {
            (Vec::new(), None, None)
        };
        let root_widget = match &root_ui {
            Some(UiExpr::Widget(w)) => Some(w.clone()),
            _ => None,
        };
        let set_state_blocks = extract_set_state_blocks_from_node(body, file);
        MethodDecl {
            name: name.to_string(),
            params_source,
            body_source: body_code,
            is_async,
            local_vars,
            tool_calls,
            agent_tool_annotation: None,
            root_widget,
            root_ui,
            return_expr_source,
            set_state_blocks,
            span: start_span,
        }
    } else {
        let body_code = DartCode::authored_from_range(file, body.range.clone());
        let candidate_ui = parse_ui_expr(&body_code);
        let is_ui_method = name == "build"
            || candidate_ui.as_ref().is_some_and(ui_expr_contains_widget)
            || (returns_widget && candidate_ui.is_some());
        let root_ui = if is_ui_method { candidate_ui } else { None };
        let return_expr_source = if root_ui.is_some() { Some(body_code.clone()) } else { None };
        let root_widget = match &root_ui {
            Some(UiExpr::Widget(w)) => Some(w.clone()),
            _ => None,
        };
        let set_state_blocks = extract_set_state_blocks_from_node(body, file);
        MethodDecl {
            name: name.to_string(),
            params_source,
            body_source: body_code,
            is_async,
            local_vars: Vec::new(),
            tool_calls: Vec::new(),
            agent_tool_annotation: None,
            root_widget,
            root_ui,
            return_expr_source,
            set_state_blocks,
            span: start_span,
        }
    }
}

fn extract_use_tool_calls_from_stmts(stmts: &[Node], file: &SourceFile) -> Vec<String> {
    fn visit(node: &Node, file: &SourceFile, out: &mut Vec<String>) {
        match &node.kind {
            Kind::Call { callee, args } if callee.ident() == Some("useTool") => {
                if let (Some(first), Some(last)) = (args.first(), args.last()) {
                    out.push(file.text(&(first.range.start..last.range.end)).trim().to_string());
                } else {
                    out.push(String::new());
                }
            }
            Kind::VarDecl(vars) => {
                for v in vars {
                    visit(v, file, out);
                }
            }
            Kind::Variable { init: Some(init_node), .. } => visit(init_node, file, out),
            Kind::Prefix { operand, .. } => visit(operand, file, out),
            Kind::Group { tag: "assign" | "return" | "binary" | "expr", children } => {
                for c in children {
                    visit(c, file, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for stmt in stmts {
        visit(stmt, file, &mut out);
    }
    out
}

pub fn ui_expr_contains_widget(ui: &UiExpr) -> bool {
    match ui {
        UiExpr::Widget(_) => true,
        UiExpr::Fragment(items) => items.iter().any(ui_expr_contains_widget),
        UiExpr::If { then_branch, .. } | UiExpr::MapCall { body: then_branch, .. } => {
            ui_expr_contains_widget(then_branch)
        }
        UiExpr::Ternary { then_branch, else_branch, .. } => {
            ui_expr_contains_widget(then_branch) || ui_expr_contains_widget(else_branch)
        }
        UiExpr::StringLit(_) | UiExpr::Expr(_) => false,
    }
}

fn extract_build_locals_and_return_ui_from_stmts(
    stmts: &[Node],
    file: &Arc<SourceFile>,
) -> (Vec<(String, DartCode)>, Option<UiExpr>, Option<DartCode>) {
    extract_locals_and_return_from_stmts(stmts, file, false)
}

/// [`extract_build_locals_and_return_ui_from_stmts`]. `strict`: a statement that changes a local
/// in a way the fold cannot express (`list.add(x)`, `list.shuffle()`) ends the fold with no
/// return, so the caller runs the body as written (a getter, [`fold_block_getter_body_stmts`])
/// instead of folding without it. A `build` method has no such fallback and keeps ignoring it.
fn extract_locals_and_return_from_stmts(
    stmts: &[Node],
    file: &Arc<SourceFile>,
    strict: bool,
) -> (Vec<(String, DartCode)>, Option<UiExpr>, Option<DartCode>) {
    let mut locals: Vec<(String, DartCode)> = Vec::new();
    let mut local_fn_decls: Vec<MethodDecl> = Vec::new();
    let mut early_returns: Vec<(String, String)> = Vec::new();

    let expand_local_fns = |u: Option<UiExpr>, fns: &[MethodDecl]| -> Option<UiExpr> {
        u.map(|expr| {
            if fns.is_empty() {
                expr
            } else {
                let refs: Vec<&MethodDecl> = fns.iter().collect();
                crate::lower::widgets::expand_ui_helper_calls(&expr, &refs, 0)
            }
        })
    };

    for stmt in stmts {
        match &stmt.kind {
            Kind::Group { tag: "if", children } if children.len() >= 2 => {
                let cond_src = file.text(&children[0].range).trim().to_string();
                if let Some(ret_expr_src) = try_extract_if_branch_return_node(&children[1], file) {
                    if children.len() >= 3 {
                        if let Some(else_ret_src) =
                            try_extract_if_branch_return_node(&children[2], file)
                        {
                            let combined =
                                format!("(({cond_src}) ? ({ret_expr_src}) : ({else_ret_src}))");
                            let full_ret = fold_early_returns(&early_returns, &combined);
                            let full_code = code(full_ret);
                            let ui = expand_local_fns(parse_ui_expr(&full_code), &local_fn_decls);
                            return (locals, ui, Some(full_code));
                        }
                    }
                    early_returns.push((cond_src, ret_expr_src));
                    continue;
                }
                let mut str_locals: Vec<(String, String)> =
                    locals.iter().map(|(k, v)| (k.clone(), v.as_str().to_string())).collect();
                if try_extract_if_else_assignments_node(stmt, file, &mut str_locals) {
                    locals = str_locals.into_iter().map(|(k, v)| (k, code(v))).collect();
                    continue;
                }
                // An `if` that changes a local in a way the fold cannot follow: never drop it
                // (the caller falls back to running the body as written).
                if strict && mutates_any_local(stmt, file, &locals) {
                    return (locals, None, None);
                }
            }
            Kind::Group { tag: "assign", .. }
            | Kind::Call { .. }
            | Kind::Group { tag: "expr", .. }
            | Kind::Group { tag: "postfix", .. }
            | Kind::Prefix { .. }
                if mutates_any_local(stmt, file, &locals) =>
            {
                // `list = list.where(...).toList();`, `list.sort(...)`: the local's new value.
                let update = local_update_of_stmt(stmt, file).and_then(|(var_name, rhs_src)| {
                    let pos = locals.iter().rposition(|(k, _)| *k == var_name)?;
                    Some((pos, var_name, rhs_src))
                });
                let Some((pos, var_name, rhs_src)) = update else {
                    if strict {
                        return (locals, None, None);
                    }
                    continue;
                };
                let existing = &mut locals[pos];
                let prev = BTreeMap::from([(var_name, format!("({})", existing.1.as_str()))]);
                existing.1 =
                    code(crate::lower::widgets::substitute_dart_identifiers(&rhs_src, &prev));
            }
            Kind::Function { name, params, body, getter: false } => {
                let m = parse_method_decl_node(name, params, body, &stmt.range, file);
                local_fn_decls.push(m);
            }
            Kind::VarDecl(vars) => {
                for v in vars {
                    if let Kind::Variable { name, init: Some(init_node), .. } = &v.kind {
                        locals.push((
                            name.clone(),
                            DartCode::authored_from_range(file, init_node.range.clone()),
                        ));
                    }
                }
            }
            // `switch (x) { case a: return A; ... default: return D; }` as the method's result:
            // the same conditional chain as `if (x == a) return A; ... return D;`.
            Kind::Group { tag: "switch", children } if children.len() == 2 => {
                let subject = file.text(&children[0].range).trim();
                let subject =
                    subject.strip_prefix('(').and_then(|r| r.strip_suffix(')')).unwrap_or(subject);
                let body = file.text(&children[1].range);
                if let Some(folded) = fold_switch_returns(subject, body) {
                    let full_code = code(fold_early_returns(&early_returns, &folded));
                    let ui = expand_local_fns(parse_ui_expr(&full_code), &local_fn_decls);
                    return (locals, ui, Some(full_code));
                }
                if strict {
                    return (locals, None, None);
                }
            }
            Kind::Group { tag: "return", children } => {
                let Some(ret_node) = children.first() else {
                    return (locals, None, None);
                };
                if early_returns.is_empty() {
                    let ret_code = DartCode::authored_from_range(file, ret_node.range.clone());
                    let ui = expand_local_fns(parse_ui_expr(&ret_code), &local_fn_decls);
                    return (locals, ui, Some(ret_code));
                }
                let raw_ret_src = file.text(&ret_node.range).trim();
                let full_ret = fold_early_returns(&early_returns, raw_ret_src);
                let full_code = code(full_ret);
                let ui = expand_local_fns(parse_ui_expr(&full_code), &local_fn_decls);
                return (locals, ui, Some(full_code));
            }
            _ => {}
        }
    }

    (locals, None, None)
}

/// A classic `switch` statement whose every case returns (`case a: case b: return X;`,
/// `default: return D;`, `case a || b:`) as a conditional expression over `subject`. `None` when
/// a case does anything but return (or `break` after returning), so the caller keeps the body as
/// written. A switch without `default` yields `null` when nothing matches.
fn fold_switch_returns(subject: &str, body: &str) -> Option<String> {
    let inner = body.trim().strip_prefix('{')?.strip_suffix('}')?;
    // Split at top-level `case` / `default` keywords.
    let bytes = inner.as_bytes();
    let (mut depth, mut quote) = (0i32, None::<u8>);
    let mut starts = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(q) = quote {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
        } else {
            match c {
                b'\'' | b'"' => quote = Some(c),
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth -= 1,
                _ if depth == 0 => {
                    let at_word =
                        i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                    let rest = &inner[i..];
                    let kw = ["case", "default"].into_iter().find(|k| {
                        rest.starts_with(k)
                            && !rest[k.len()..]
                                .starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_')
                    });
                    if at_word && kw.is_some() {
                        starts.push(i);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    if starts.is_empty() || !inner[..starts[0]].trim().is_empty() {
        return None;
    }
    let mut arms: Vec<(Vec<String>, String)> = Vec::new(); // (conditions, result); empty = default
    let mut pending: Vec<String> = Vec::new();
    let mut default: Option<String> = None;
    let mut pending_default = false;
    for (k, &st) in starts.iter().enumerate() {
        let seg = &inner[st..starts.get(k + 1).copied().unwrap_or(inner.len())];
        let (label, stmts) = if let Some(r) = seg.strip_prefix("default") {
            (None, r.trim_start().strip_prefix(':')?)
        } else {
            let r = seg.strip_prefix("case")?;
            let colon = find_top_level_char(r, b':')?;
            let label = r[..colon].trim();
            // A Dart 3 pattern guard (`case x when c:`) or binding pattern isn't an equality test.
            if label.contains(" when ") || label.starts_with("final ") || label.starts_with("var ")
            {
                return None;
            }
            (Some(label.to_string()), &r[colon + 1..])
        };
        match label {
            Some(l) => {
                pending.extend(l.split("||").map(|p| format!("({subject}) == ({})", p.trim())))
            }
            None => pending_default = true,
        }
        let stmts = stmts.trim();
        if stmts.is_empty() {
            continue; // falls through to the next label
        }
        let ret = stmts.strip_prefix("return")?.trim_start();
        // `return X;` optionally followed by an unreachable `break;`; anything else isn't a fold.
        let ret = match ret.split_once(';') {
            Some((r, after)) if after.trim().is_empty() || after.trim() == "break;" => r,
            Some(_) => return None,
            None => ret,
        };
        if ret.trim().is_empty() {
            return None;
        }
        let ret = ret.trim().to_string();
        if pending_default {
            default = Some(ret);
            pending.clear();
            pending_default = false;
        } else {
            arms.push((std::mem::take(&mut pending), ret));
        }
    }
    let mut acc = default.unwrap_or_else(|| "null".to_string());
    for (conds, ret) in arms.into_iter().rev() {
        acc = format!("(({}) ? ({ret}) : ({acc}))", conds.join(" || "));
    }
    Some(acc)
}

/// Index of the first top-level `ch` in `s` (outside strings and brackets).
fn find_top_level_char(s: &str, ch: u8) -> Option<usize> {
    let (mut depth, mut quote) = (0i32, None::<u8>);
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(q) = quote {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
        } else if c == b'\'' || c == b'"' {
            quote = Some(c);
        } else if matches!(c, b'(' | b'[' | b'{') {
            depth += 1;
        } else if matches!(c, b')' | b']' | b'}') {
            depth -= 1;
        } else if c == ch && depth == 0 {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn try_extract_if_branch_return_node(branch: &Node, file: &SourceFile) -> Option<String> {
    match &branch.kind {
        Kind::Group { tag: "return", children } => {
            let ret_node = children.first()?;
            Some(file.text(&ret_node.range).trim().to_string())
        }
        Kind::Block(stmts) if stmts.len() == 1 => {
            if let Kind::Group { tag: "return", children } = &stmts[0].kind {
                let ret_node = children.first()?;
                return Some(file.text(&ret_node.range).trim().to_string());
            }
            None
        }
        _ => None,
    }
}

fn fold_early_returns(early_returns: &[(String, String)], final_ret: &str) -> String {
    let mut acc = final_ret.to_string();
    for (cond, ret_expr) in early_returns.iter().rev() {
        acc = format!("(({cond}) ? ({ret_expr}) : ({acc}))");
    }
    acc
}

/// Folds an `if (cond1) { x = a; } else if (cond2) { x = b; } else { x = c; }` statement node
/// in `build()` into ternary assignments in `locals`.
fn try_extract_if_else_assignments_node(
    if_node: &Node,
    file: &SourceFile,
    locals: &mut Vec<(String, String)>,
) -> bool {
    let mut cond_branches: Vec<(String, BTreeMap<String, String>)> = Vec::new();
    let mut else_branch: Option<BTreeMap<String, String>> = None;
    let mut assigned_vars: Vec<String> = Vec::new();

    let mut cur = if_node;
    loop {
        let Kind::Group { tag: "if", children } = &cur.kind else {
            return false;
        };
        if children.len() < 2 {
            return false;
        }
        let cond_src = file.text(&children[0].range).trim().to_string();
        let Some(assigns) = extract_branch_assignments_node(&children[1], file, locals) else {
            return false;
        };
        for k in assigns.keys() {
            if !assigned_vars.contains(k) {
                assigned_vars.push(k.clone());
            }
        }
        cond_branches.push((cond_src, assigns));

        if children.len() >= 3 {
            let else_node = &children[2];
            if matches!(&else_node.kind, Kind::Group { tag: "if", .. }) {
                cur = else_node;
                continue;
            }
            let Some(else_assigns) = extract_branch_assignments_node(else_node, file, locals)
            else {
                return false;
            };
            for k in else_assigns.keys() {
                if !assigned_vars.contains(k) {
                    assigned_vars.push(k.clone());
                }
            }
            else_branch = Some(else_assigns);
        }
        break;
    }

    if assigned_vars.is_empty() {
        return false;
    }

    for var_name in assigned_vars {
        let fallback = locals
            .iter()
            .rev()
            .find(|(k, _)| k == &var_name)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| "null".to_string());
        if else_branch.is_none() && cond_branches.len() == 1 {
            let (cond, map) = &cond_branches[0];
            if let Some(then_val) = map.get(&var_name) {
                if let Some(folded_where) =
                    try_fold_conditional_where_reassignment(&var_name, cond, then_val, &fallback)
                {
                    if let Some(existing) = locals.iter_mut().rev().find(|(k, _)| k == &var_name) {
                        existing.1 = folded_where;
                    } else {
                        locals.push((var_name, folded_where));
                    }
                    continue;
                }
            }
        }
        let self_binding = BTreeMap::from([(var_name.clone(), format!("({fallback})"))]);
        let mut acc = else_branch
            .as_ref()
            .and_then(|m| m.get(&var_name))
            .map(|v| crate::lower::widgets::substitute_dart_identifiers(v, &self_binding))
            .unwrap_or_else(|| fallback.clone());
        for (cond, map) in cond_branches.iter().rev() {
            let then_val = map
                .get(&var_name)
                .map(|v| crate::lower::widgets::substitute_dart_identifiers(v, &self_binding))
                .unwrap_or_else(|| fallback.clone());
            acc = format!("(({cond}) ? ({then_val}) : ({acc}))");
        }
        if let Some(existing) = locals.iter_mut().rev().find(|(k, _)| k == &var_name) {
            existing.1 = acc;
        } else {
            locals.push((var_name, acc));
        }
    }

    true
}

fn try_fold_conditional_where_reassignment(
    var_name: &str,
    cond: &str,
    rhs: &str,
    prev_val: &str,
) -> Option<String> {
    let trimmed = rhs.trim();
    let without_to_list = trimmed.strip_suffix(".toList()").unwrap_or(trimmed).trim();
    let prefix = format!("{var_name}.where(");
    if !without_to_list.starts_with(&prefix) || !without_to_list.ends_with(')') {
        return None;
    }
    let inner = without_to_list[prefix.len()..without_to_list.len() - 1].trim();
    let (params, body) = inner.split_once("=>")?;
    let body_trimmed = body.trim();
    if body_trimmed.is_empty() || body_trimmed.starts_with('{') {
        return None;
    }
    Some(format!("({prev_val}).where({} => !({cond}) || ({body_trimmed})).toList()", params.trim()))
}

fn extract_branch_assignments_node(
    branch: &Node,
    file: &SourceFile,
    base_locals: &[(String, String)],
) -> Option<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    match &branch.kind {
        Kind::Block(stmts) => {
            let mut branch_locals: Vec<(String, String)> = base_locals.to_vec();
            for stmt in stmts {
                match &stmt.kind {
                    Kind::Group { tag: "if", .. } => {
                        if !try_extract_if_else_assignments_node(stmt, file, &mut branch_locals) {
                            return None;
                        }
                        for (k, v) in &branch_locals {
                            let unchanged = base_locals
                                .iter()
                                .rev()
                                .find(|(bk, _)| bk == k)
                                .is_some_and(|(_, bv)| bv == v);
                            if !unchanged {
                                map.insert(k.clone(), v.clone());
                            }
                        }
                    }
                    _ if local_update_of_stmt(stmt, file).is_some() => {
                        // `x = rhs;`, `x.sort(cmp);`, `x.removeWhere(p);`: rhs reads the value
                        // `x` had before this statement.
                        let (var_name, raw_rhs) = local_update_of_stmt(stmt, file)?;
                        let rhs_src = match branch_locals.iter().rev().find(|(k, _)| *k == var_name)
                        {
                            Some((_, v)) if map.contains_key(&var_name) => {
                                let prev = BTreeMap::from([(var_name.clone(), format!("({v})"))]);
                                crate::lower::widgets::substitute_dart_identifiers(&raw_rhs, &prev)
                            }
                            _ => raw_rhs,
                        };
                        map.insert(var_name.clone(), rhs_src.clone());
                        if let Some(existing) =
                            branch_locals.iter_mut().rev().find(|(k, _)| k == &var_name)
                        {
                            existing.1 = rhs_src;
                        } else {
                            branch_locals.push((var_name, rhs_src));
                        }
                    }
                    _ => return None,
                }
            }
            Some(map)
        }
        _ => {
            let (var_name, rhs_src) = local_update_of_stmt(branch, file)?;
            map.insert(var_name, rhs_src);
            Some(map)
        }
    }
}

/// List methods that change the list they are called on.
const MUTATING_LIST_METHODS: &[&str] = &[
    "add",
    "addAll",
    "insert",
    "insertAll",
    "remove",
    "removeAt",
    "removeLast",
    "removeRange",
    "removeWhere",
    "retainWhere",
    "clear",
    "sort",
    "shuffle",
    "setAll",
    "setRange",
    "fillRange",
    "replaceRange",
    "putIfAbsent",
    "update",
    "updateAll",
    "addEntries",
];

fn unwrap_stmt(mut node: &Node) -> &Node {
    while let Kind::Group { tag: "expr" | "code" | "paren", children } = &node.kind {
        if children.len() != 1 {
            break;
        }
        node = &children[0];
    }
    node
}

/// The local `stmt` updates and the Dart expression for its new value, written over the local's
/// previous value (by its name): `x = rhs` (`rhs`), `x += e` (`x + (e)`, likewise `-=`, `*=`,
/// `/=`), and the in-place list updates a fold can express as a new list -- `x.sort(cmp)`
/// (`[...(x)].sort(cmp)`; with no comparator, Dart's `Comparable.compare` order), `x.removeWhere(
/// (e) => c)` (`x.where((e) => !(c)).toList()`) and `x.retainWhere(p)` (`x.where(p).toList()`).
/// `None` for anything else.
fn local_update_of_stmt(stmt: &Node, file: &SourceFile) -> Option<(String, String)> {
    let stmt = unwrap_stmt(stmt);
    match &stmt.kind {
        Kind::Group { tag: "assign", children } if children.len() == 2 => {
            let var_name = unwrap_stmt(&children[0]).ident()?.to_string();
            let op = file.text(&(children[0].range.end..children[1].range.start)).trim();
            let rhs = file.text(&children[1].range).trim();
            let value = match op {
                "=" => rhs.to_string(),
                "+=" | "-=" | "*=" | "/=" => format!("{var_name} {} ({rhs})", &op[..1]),
                _ => return None,
            };
            Some((var_name, value))
        }
        Kind::Call { callee, args } => {
            let Kind::Member { target, name, null_safe: false } = &unwrap_stmt(callee).kind else {
                return None;
            };
            let var_name = unwrap_stmt(target).ident()?.to_string();
            let positional: Vec<&Node> = args.iter().filter(|a| a.named().is_none()).collect();
            let arg_src = |n: &Node| file.text(&n.range).trim().to_string();
            let value = match (name.as_str(), positional.as_slice()) {
                // `[...(x)]`: a spread `...x` would hide `x` from the substitution of its
                // previous value (a name after a `.` reads as a member).
                ("sort", []) => {
                    format!("[...({var_name})].sort((__a, __b) => __a.compareTo(__b))")
                }
                ("sort", [cmp]) => format!("[...({var_name})].sort({})", arg_src(cmp)),
                // A `Map`'s `removeWhere` / `retainWhere` take `(key, value)`: only a list's
                // one-parameter predicate folds.
                ("retainWhere", [p]) if is_one_param_closure(p, file) => {
                    format!("{var_name}.where({}).toList()", arg_src(p))
                }
                ("removeWhere", [p]) if is_one_param_closure(p, file) => {
                    let Kind::Closure { params, body } = &unwrap_stmt(p).kind else { return None };
                    if matches!(body.kind, Kind::Block(_)) {
                        return None;
                    }
                    format!(
                        "{var_name}.where({} => !({})).toList()",
                        file.text(params).trim(),
                        file.text(&body.range).trim()
                    )
                }
                _ => return None,
            };
            Some((var_name, value))
        }
        _ => None,
    }
}

/// Whether `node` is a closure with exactly one parameter (`(e) => ...`, `(Item e) { ... }`).
fn is_one_param_closure(node: &Node, file: &SourceFile) -> bool {
    let Kind::Closure { params, .. } = &unwrap_stmt(node).kind else { return false };
    let inner = file.text(params).trim().trim_start_matches('(').trim_end_matches(')').trim();
    !inner.is_empty() && !inner.contains(',')
}

/// Whether `stmt` (or a statement nested in it) assigns, increments or mutates in place (a
/// [`MUTATING_LIST_METHODS`] call) one of `locals`.
fn mutates_any_local(stmt: &Node, file: &SourceFile, locals: &[(String, DartCode)]) -> bool {
    let is_local =
        |n: &Node| unwrap_stmt(n).ident().is_some_and(|id| locals.iter().any(|(k, _)| k == id));
    let mut found = false;
    stmt.walk(&mut |n| {
        if found {
            return;
        }
        match &n.kind {
            Kind::Group { tag: "assign", children } if !children.is_empty() => {
                found = is_local(&children[0]);
            }
            Kind::Group { tag: "postfix", children } if !children.is_empty() => {
                found = is_local(&children[0]);
            }
            Kind::Prefix { op, operand } if op == "++" || op == "--" => found = is_local(operand),
            Kind::Call { callee, .. } => {
                if let Kind::Member { target, name, .. } = &unwrap_stmt(callee).kind {
                    found = MUTATING_LIST_METHODS.contains(&name.as_str()) && is_local(target);
                }
            }
            _ => {}
        }
    });
    found
}

/// Parses a UI node or expression (`WidgetNode`, `if (...)`, `for (...)`, `cond ? a : b`,
/// `...list.map(...)`, `[...]`, string literal, or general expression) from a [`DartCode`].
pub fn parse_ui_expr(code: &DartCode) -> Option<UiExpr> {
    parse_ui_expr_from_node(code.expr(), code.file())
}

fn unwrap_single_brace_node(node: &Node) -> &Node {
    match &node.kind {
        Kind::Block(stmts) if stmts.len() == 1 => &stmts[0],
        Kind::Group { tag: "map", children } if children.len() == 1 => &children[0],
        _ => node,
    }
}

fn parse_ui_expr_from_node(raw_node: &Node, file: &Arc<SourceFile>) -> Option<UiExpr> {
    let mut node = raw_node;
    if let Kind::Group { tag: "code", children } = &node.kind {
        if children.is_empty() {
            return None;
        }
        if children.len() == 1 {
            node = &children[0];
        }
    }
    if node.range.is_empty() || file.text(&node.range).trim().is_empty() {
        return None;
    }

    // Strip leading collection spread `...` or `...?`
    while let Kind::Prefix { op, operand } = &node.kind {
        if op == "..." || op == "...?" {
            node = operand;
        } else {
            break;
        }
    }

    // Unwrap redundant outer parentheses `(Widget(...))`
    while let Kind::Group { tag: "paren", children } = &node.kind {
        if children.len() == 1 {
            node = &children[0];
        } else if children.is_empty() {
            return None;
        } else {
            break;
        }
    }

    // Case 0: Bracketed list / spread fragment `[w1, w2]` or `<Widget>[w1, w2]`
    if let Kind::List(items) = &node.without_const().kind {
        let parsed: Vec<UiExpr> =
            items.iter().filter_map(|item| parse_ui_expr_from_node(item, file)).collect();
        if parsed.len() == 1 {
            return parsed.into_iter().next();
        }
        return Some(UiExpr::Fragment(parsed));
    }

    // Case 1: Collection `if (cond) then_branch [else else_branch]`
    if let Kind::Group { tag: "if", children } = &node.kind {
        if children.len() == 3 {
            let cond = DartCode::authored_from_range(file, children[0].range.clone());
            let then_node = unwrap_single_brace_node(&children[1]);
            let else_node = unwrap_single_brace_node(&children[2]);
            if let (Some(then_ui), Some(else_ui)) =
                (parse_ui_expr_from_node(then_node, file), parse_ui_expr_from_node(else_node, file))
            {
                return Some(UiExpr::Ternary {
                    cond,
                    then_branch: Box::new(then_ui),
                    else_branch: Box::new(else_ui),
                });
            }
        } else if children.len() == 2 {
            let cond = DartCode::authored_from_range(file, children[0].range.clone());
            let then_node = unwrap_single_brace_node(&children[1]);
            if let Some(then_ui) = parse_ui_expr_from_node(then_node, file) {
                return Some(UiExpr::If { cond, then_branch: Box::new(then_ui) });
            }
        }
    }

    // Case 1b: Collection `for (final x in list) body` or `for (var i = 0; i < N; i++) body`
    if let Kind::Group { tag: "for", children } = &node.kind {
        if children.len() == 2 {
            let header_node = &children[0];
            let body_node = unwrap_single_brace_node(&children[1]);
            if let Some(for_map) = try_parse_collection_for_node(header_node, body_node, file) {
                return Some(for_map);
            }
        }
    }

    // Case 2: Top-level ternary `cond ? then_branch : else_branch`
    if let Kind::Ternary { cond, then, els } = &node.kind {
        let cond_code = DartCode::authored_from_range(file, cond.range.clone());
        if let (Some(then_ui), Some(else_ui)) =
            (parse_ui_expr_from_node(then, file), parse_ui_expr_from_node(els, file))
        {
            return Some(UiExpr::Ternary {
                cond: cond_code,
                then_branch: Box::new(then_ui),
                else_branch: Box::new(else_ui),
            });
        }
    }

    // Case 2b: Top-level null-coalescing `lhs ?? rhs` when either side is a Widget
    if let Kind::Group { tag: "binary", children } = &node.kind {
        if children.len() == 2 {
            let lhs = &children[0];
            let rhs = &children[1];
            let op = file.text(&(lhs.range.end..rhs.range.start)).trim();
            if op == "??" {
                let lhs_src = file.text(&lhs.range).trim();
                if lhs_src == "null" {
                    return parse_ui_expr_from_node(rhs, file);
                }
                if let (Some(lhs_ui), Some(rhs_ui)) =
                    (parse_ui_expr_from_node(lhs, file), parse_ui_expr_from_node(rhs, file))
                {
                    if ui_expr_contains_widget(&lhs_ui) || ui_expr_contains_widget(&rhs_ui) {
                        return Some(UiExpr::Ternary {
                            cond: code(format!("({lhs_src}) != null")),
                            then_branch: Box::new(lhs_ui),
                            else_branch: Box::new(rhs_ui),
                        });
                    }
                }
            }
        }
    }

    // Case 3: Top-level `.map((params) => body)`, `List.generate(n, (i) => body)`
    if let Some(map_expr) = try_parse_map_call_node(node, file) {
        return Some(map_expr);
    }

    // Case 4: Widget constructor call `WidgetName(...)`
    if let Some(widget) = parse_widget_from_node(node, file) {
        return Some(UiExpr::Widget(widget));
    }

    // Case 5: Single string literal
    if matches!(node.kind, Kind::Str(..)) {
        return Some(UiExpr::StringLit(DartCode::authored_from_range(file, node.range.clone())));
    }

    // Case 6: General expression
    Some(UiExpr::Expr(DartCode::authored_from_range(file, node.range.clone())))
}

fn fold_block_getter_body_stmts(
    stmts: &[Node],
    block_node: &Node,
    file: &Arc<SourceFile>,
) -> DartCode {
    if stmts.len() == 1 {
        if let Kind::Group { tag: "return", children } = &stmts[0].kind {
            if let Some(ret_node) = children.first() {
                return DartCode::authored_from_range(file, ret_node.range.clone());
            }
        }
    }
    let has_imperative_loop = stmts.iter().any(|s| {
        let mut found = false;
        s.walk(&mut |n| {
            if matches!(&n.kind, Kind::Group { tag: "for" | "while" | "do" | "switch", .. }) {
                found = true;
            }
        });
        found
    });
    if !has_imperative_loop {
        let (locals, _, ret_opt) = extract_locals_and_return_from_stmts(stmts, file, true);
        if let Some(full_ret) = ret_opt {
            let mut bindings: BTreeMap<String, String> = BTreeMap::new();
            for (lname, lval) in locals {
                let sub_val =
                    crate::lower::widgets::substitute_dart_identifiers(lval.as_str(), &bindings);
                bindings.insert(lname, format!("({sub_val})"));
            }
            return code(crate::lower::widgets::substitute_dart_identifiers(
                full_ret.as_str(),
                &bindings,
            ));
        }
    }
    if let Some(folded_reduce) = try_fold_accumulator_for_in_getter_stmts(stmts, file) {
        return code(folded_reduce);
    }
    let lowered_block = crate::expr::lower_dart_node(block_node, file);
    code(format!("(() => {lowered_block})()"))
}

fn try_fold_accumulator_for_in_getter_stmts(stmts: &[Node], file: &SourceFile) -> Option<String> {
    if stmts.len() != 3 {
        return None;
    }
    let Kind::VarDecl(vars) = &stmts[0].kind else { return None };
    if vars.len() != 1 {
        return None;
    }
    let Kind::Variable { name: acc_var, init: Some(init_node), .. } = &vars[0].kind else {
        return None;
    };
    let init_val = file.text(&init_node.range).trim();

    let Kind::Group { tag: "for", children: for_children } = &stmts[1].kind else {
        return None;
    };
    if for_children.len() != 2 {
        return None;
    }
    let Kind::Group { tag: "paren", children: hdr_children } = &for_children[0].kind else {
        return None;
    };
    let in_pos = hdr_children.iter().position(|c| c.ident() == Some("in"))?;
    if in_pos == 0 || in_pos + 1 >= hdr_children.len() {
        return None;
    }
    let item_var = match &hdr_children[in_pos - 1].kind {
        Kind::VarDecl(v) => match &v.first()?.kind {
            Kind::Variable { name, .. } => name.as_str(),
            _ => return None,
        },
        Kind::Ident(name) => name.as_str(),
        _ => return None,
    };
    let coll_expr = file.text(&hdr_children[in_pos + 1].range).trim();

    let loop_stmt = unwrap_single_brace_node(&for_children[1]);
    let Kind::Group { tag: "assign", children: assign_children } = &loop_stmt.kind else {
        return None;
    };
    if assign_children.len() != 2 || assign_children[0].ident() != Some(acc_var.as_str()) {
        return None;
    }
    if file.text(&(assign_children[0].range.end..assign_children[1].range.start)).trim() != "+=" {
        return None;
    }
    let step_rhs = file.text(&assign_children[1].range).trim();

    let Kind::Group { tag: "return", children: ret_children } = &stmts[2].kind else {
        return None;
    };
    if ret_children.first()?.ident() != Some(acc_var.as_str()) {
        return None;
    }

    Some(format!(
        "(({coll_expr}).reduce(({acc_var}, {item_var}) => ({acc_var}) + ({step_rhs}), {init_val}))"
    ))
}

fn contains_standalone_ident(code: &str, ident: &str) -> bool {
    let bytes = code.as_bytes();
    let nb = ident.as_bytes();
    let nlen = nb.len();
    if nlen == 0 || bytes.len() < nlen {
        return false;
    }
    let mut i = 0usize;
    while i + nlen <= bytes.len() {
        if &bytes[i..i + nlen] == nb {
            let prev_ok = i == 0
                || (!bytes[i - 1].is_ascii_alphanumeric()
                    && bytes[i - 1] != b'_'
                    && bytes[i - 1] != b'.');
            let next_ok = i + nlen == bytes.len()
                || (!bytes[i + nlen].is_ascii_alphanumeric() && bytes[i + nlen] != b'_');
            if prev_ok && next_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// A counted loop over a `Map`'s entries, `for (int i = 0; i < m.length; i++)` whose body reads
/// `m.keys.elementAt(i)` / `m.values.elementAt(i)` (which only a `Map` has, so no type is
/// needed): a map over `Object.entries(m)`, each entry's key and value read as `[0]` / `[1]`.
/// Mapping `m` itself would call `.map` on an object, and `Object.values(m)[i]` in each row is
/// not a binding (`AE1058`).
fn try_parse_counted_map_for(
    coll: &str,
    var_name: &str,
    body_node: &Node,
    file: &Arc<SourceFile>,
) -> Option<UiExpr> {
    let raw_body_src = file.text(&body_node.range);
    let keys_pat = format!("{coll}.keys.elementAt({var_name})");
    let values_pat = format!("{coll}.values.elementAt({var_name})");
    if !raw_body_src.contains(&keys_pat) && !raw_body_src.contains(&values_pat) {
        return None;
    }
    let entry_var = format!("__entry_{var_name}");
    let key_ref = format!("{entry_var}[0]");
    let value_ref = format!("{entry_var}[1]");
    let rewritten_body = raw_body_src
        .replace(&format!("{coll}[{keys_pat}]"), &value_ref)
        .replace(&keys_pat, &key_ref)
        .replace(&values_pat, &value_ref);
    let rewritten_code =
        DartCode::from_file(file.rewrite_slice(&body_node.range, rewritten_body.clone()));
    let rewritten_ui = parse_ui_expr(&rewritten_code)?;
    let params = if contains_standalone_ident(&rewritten_body, var_name) {
        format!("({entry_var}, {var_name})")
    } else {
        format!("({entry_var})")
    };
    Some(UiExpr::MapCall {
        receiver: code(format!("Object.entries({coll})")),
        params,
        local_vars: Vec::new(),
        body: Box::new(rewritten_ui),
    })
}

fn try_parse_collection_for_node(
    header_node: &Node,
    body_node: &Node,
    file: &Arc<SourceFile>,
) -> Option<UiExpr> {
    let body_ui = parse_ui_expr_from_node(body_node, file)?;
    let Kind::Group { tag: "paren", children: hdr_children } = &header_node.kind else {
        return None;
    };

    // 1. `for (final x in list)` / `for (var x in list)` / `for (Type x in list)` or Dart 3 record
    //    destructuring `for (final (idx, x) in list.indexed)`
    if let Some(in_idx) = hdr_children.iter().position(|c| c.ident() == Some("in")) {
        if in_idx >= 1 && in_idx + 1 < hdr_children.len() {
            let recv_node = &hdr_children[in_idx + 1];
            if let Kind::Group { tag: "paren", children: tuple_vars } =
                &hdr_children[in_idx - 1].kind
            {
                if tuple_vars.len() == 2 {
                    if let (Some(idx_var), Some(val_var)) =
                        (tuple_vars[0].ident(), tuple_vars[1].ident())
                    {
                        let receiver = match &recv_node.kind {
                            Kind::Member { target, name, null_safe: false }
                                if name == "indexed" =>
                            {
                                DartCode::authored_from_range(file, target.range.clone())
                            }
                            _ => DartCode::authored_from_range(file, recv_node.range.clone()),
                        };
                        return Some(UiExpr::MapCall {
                            receiver,
                            params: format!("({val_var}, {idx_var})"),
                            local_vars: Vec::new(),
                            body: Box::new(body_ui),
                        });
                    }
                }
            }
            let var_name = match &hdr_children[in_idx - 1].kind {
                Kind::VarDecl(vars) => match &vars.first()?.kind {
                    Kind::Variable { name, .. } => Some(name.as_str()),
                    _ => None,
                },
                Kind::Ident(name) => Some(name.as_str()),
                _ => None,
            };
            if let Some(var_name) = var_name {
                let receiver = DartCode::authored_from_range(file, recv_node.range.clone());
                return Some(UiExpr::MapCall {
                    receiver,
                    params: format!("({var_name})"),
                    local_vars: Vec::new(),
                    body: Box::new(body_ui),
                });
            }
        }
    }

    // 2. C-style `for (int i = 0; i < N; i++)`
    if hdr_children.len() >= 2 {
        let (var_name, start_src) = match &hdr_children[0].kind {
            Kind::VarDecl(vars) => match &vars.first()?.kind {
                Kind::Variable { name, init: Some(init_node), .. } => {
                    (name.as_str(), file.text(&init_node.range).trim())
                }
                _ => return None,
            },
            Kind::Group { tag: "assign", children } if children.len() == 2 => {
                (children[0].ident()?, file.text(&children[1].range).trim())
            }
            _ => return None,
        };
        let Kind::Group { tag: "binary", children: cmp_children } = &hdr_children[1].kind else {
            return None;
        };
        if cmp_children.len() != 2 {
            return None;
        }
        let cmp_op = file.text(&(cmp_children[0].range.end..cmp_children[1].range.start)).trim();
        // Compound upper-bound: `i < list.length && i < 5` (or `i < 5 && i < list.length`)
        if cmp_op == "&&" {
            let mut length_coll: Option<&str> = None;
            let mut cap_bound: Option<&str> = None;
            for side in [&cmp_children[0], &cmp_children[1]] {
                if let Kind::Group { tag: "binary", children: sc } = &side.kind {
                    if sc.len() == 2
                        && sc[0].ident() == Some(var_name)
                        && file.text(&(sc[0].range.end..sc[1].range.start)).trim() == "<"
                    {
                        let rhs = file.text(&sc[1].range).trim();
                        if let Some(coll_raw) = rhs.strip_suffix(".length") {
                            let coll = coll_raw.trim();
                            if !coll.is_empty() && length_coll.is_none() {
                                length_coll = Some(coll);
                                continue;
                            }
                        }
                        if cap_bound.is_none() {
                            cap_bound = Some(rhs);
                        }
                    }
                }
            }
            if let (Some(coll), Some(cap)) = (length_coll, cap_bound) {
                if start_src == "0" {
                    let item_var = format!("__item_{var_name}");
                    let raw_body_src = file.text(&body_node.range);
                    let indexed_pat = format!("{coll}[{var_name}]");
                    let rewritten_body = raw_body_src.replace(&indexed_pat, &item_var);
                    let rewritten_code = DartCode::from_file(
                        file.rewrite_slice(&body_node.range, rewritten_body.clone()),
                    );
                    if let Some(rewritten_ui) = parse_ui_expr(&rewritten_code) {
                        let params = if contains_standalone_ident(&rewritten_body, var_name) {
                            format!("({item_var}, {var_name})")
                        } else {
                            format!("({item_var})")
                        };
                        return Some(UiExpr::MapCall {
                            receiver: code(format!("({coll}).slice(0, {cap})")),
                            params,
                            local_vars: Vec::new(),
                            body: Box::new(rewritten_ui),
                        });
                    }
                }
            }
        }
        if !matches!(cmp_op, "<" | "<=" | ">" | ">=") {
            return None;
        }
        let is_descending = matches!(cmp_op, ">" | ">=");
        let inclusive = matches!(cmp_op, "<=" | ">=");
        let bound_src = file.text(&cmp_children[1].range).trim();

        if !is_descending && !inclusive && start_src == "0" {
            if let Some(coll_raw) = bound_src.strip_suffix(".length") {
                let coll = coll_raw.trim();
                if !coll.is_empty()
                    && !coll.starts_with('\'')
                    && !coll.starts_with('"')
                    && !coll.starts_with('[')
                    && !coll.as_bytes()[0].is_ascii_digit()
                {
                    if let Some(map_loop) =
                        try_parse_counted_map_for(coll, var_name, body_node, file)
                    {
                        return Some(map_loop);
                    }
                    let item_var = format!("__item_{var_name}");
                    let raw_body_src = file.text(&body_node.range);
                    let indexed_pat = format!("{coll}[{var_name}]");
                    let rewritten_body = raw_body_src.replace(&indexed_pat, &item_var);
                    let rewritten_code = DartCode::from_file(
                        file.rewrite_slice(&body_node.range, rewritten_body.clone()),
                    );
                    if let Some(rewritten_ui) = parse_ui_expr(&rewritten_code) {
                        let params = if contains_standalone_ident(&rewritten_body, var_name) {
                            format!("({item_var}, {var_name})")
                        } else {
                            format!("({item_var})")
                        };
                        return Some(UiExpr::MapCall {
                            receiver: code(coll),
                            params,
                            local_vars: Vec::new(),
                            body: Box::new(rewritten_ui),
                        });
                    }
                }
            }
        }
        let receiver = if is_descending {
            if let (Ok(s_val), Ok(b_val)) = (start_src.parse::<i64>(), bound_src.parse::<i64>()) {
                let end_val = if inclusive { b_val - 1 } else { b_val };
                let count = (s_val - end_val).clamp(0, 64);
                let elems: Vec<String> = (0..count).map(|k| (s_val - k).to_string()).collect();
                format!("[{}]", elems.join(", "))
            } else {
                let len_expr = if inclusive {
                    format!("({start_src}) - ({bound_src}) + 1")
                } else {
                    format!("({start_src}) - ({bound_src})")
                };
                format!("Array.from({{length: {len_expr}}}, (_, __i) => ({start_src}) - __i)")
            }
        } else if let (Ok(s_val), Ok(b_val)) = (start_src.parse::<i64>(), bound_src.parse::<i64>())
        {
            let end_val = if inclusive { b_val + 1 } else { b_val };
            let count = (end_val - s_val).clamp(0, 64);
            let elems: Vec<String> = (0..count).map(|k| (s_val + k).to_string()).collect();
            format!("[{}]", elems.join(", "))
        } else {
            let len_expr = if inclusive {
                format!("({bound_src}) - ({start_src}) + 1")
            } else {
                format!("({bound_src}) - ({start_src})")
            };
            format!("Array.from({{length: {len_expr}}}, (_, __i) => __i + ({start_src}))")
        };
        return Some(UiExpr::MapCall {
            receiver: code(receiver),
            params: format!("({var_name})"),
            local_vars: Vec::new(),
            body: Box::new(body_ui),
        });
    }
    None
}

/// Parses a Flutter widget constructor call (`Padding(...)`, `Column(...)`, `Image.network(...)`)
/// from a [`DartCode`] into a recursive [`WidgetNode`] tree.
pub fn parse_widget(code: &DartCode) -> Option<WidgetNode> {
    parse_widget_from_node(code.expr(), code.file())
}

fn parse_widget_from_node(node: &Node, file: &Arc<SourceFile>) -> Option<WidgetNode> {
    let w = parse_widget_node_from_syntax(node, file)?;
    Some(crate::idioms::widgets::lower_parsed_widget(w))
}

/// Parses the widget constructor call at `code` without lowering it through the widget idioms
/// (its arguments are lowered as they are parsed).
pub(crate) fn parse_widget_node(code: &DartCode) -> Option<WidgetNode> {
    parse_widget_node_from_syntax(code.expr(), code.file())
}

fn parse_widget_node_from_syntax(raw_node: &Node, file: &Arc<SourceFile>) -> Option<WidgetNode> {
    let mut node = raw_node;
    if let Kind::Group { tag: "code", children } = &node.kind {
        if children.len() == 1 {
            node = &children[0];
        } else {
            return None;
        }
    }
    let call_node = node.without_const();
    let Kind::Call { callee, args } = &call_node.kind else {
        return None;
    };

    let (first_ident, ctor_opt) = match &callee.kind {
        Kind::Ident(id) => (id.as_str(), None),
        Kind::Member { target, name, null_safe: false } => (target.ident()?, Some(name.as_str())),
        _ => return None,
    };

    // Widget constructors either start with an uppercase letter (`Column`, `Text`, `SvgRect`)
    // or `_` followed by an uppercase letter (`_MetricCard`); exclude keywords, `List.generate`,
    // and non-widget value/style constructors (`Color`, `TextStyle`, `BoxDecoration`, etc.).
    if matches!(
        first_ident,
        "if" | "for"
            | "while"
            | "return"
            | "true"
            | "false"
            | "null"
            | "List"
            | "Color"
            | "Colors"
            | "TextStyle"
            | "BoxDecoration"
            | "BorderRadius"
            | "EdgeInsets"
            | "Border"
            | "LinearGradient"
            | "RadialGradient"
            | "BoxShadow"
    ) {
        return None;
    }
    let first_ch = first_ident.chars().next()?;
    let is_private_upper =
        first_ch == '_' && first_ident.chars().nth(1).is_some_and(|c| c.is_ascii_uppercase());
    let is_l10n_rich = first_ident == "l10n" && ctor_opt == Some("rich");
    if !first_ch.is_ascii_uppercase() && !is_private_upper && !is_l10n_rich {
        return None;
    }

    let widget_type = match ctor_opt {
        Some(_) if is_l10n_rich => "Trans".to_string(),
        Some(ctor) => format!("{first_ident}.{ctor}"),
        None => first_ident.to_string(),
    };

    let raw_source = DartCode::from_range(Arc::clone(file), call_node.range.clone());
    let span = file.span(&(call_node.range.start..call_node.range.start + first_ident.len()));

    let mut positional_args = Vec::new();
    let mut named_args = BTreeMap::new();
    let mut ordered_named_args = Vec::new();
    let mut named_ui_args = BTreeMap::new();
    let mut child_ui: Option<Box<UiExpr>> = None;
    let mut children_ui: Vec<UiExpr> = Vec::new();
    let mut item_builder_node: Option<&Node> = None;
    let mut layout_builder_node: Option<&Node> = None;
    let mut scaffold_app_bar_ui: Option<UiExpr> = None;
    let mut scaffold_bottom_nav_ui: Option<UiExpr> = None;
    let mut scaffold_fab_ui: Option<UiExpr> = None;
    let mut app_bar_leading_ui: Option<UiExpr> = None;
    let mut app_bar_title_ui: Option<UiExpr> = None;
    let mut app_bar_actions_ui: Vec<UiExpr> = Vec::new();

    for arg in args {
        if let Kind::Named { name: arg_name, value: val_node } = &arg.kind {
            if val_node.range.is_empty() || file.text(&val_node.range).trim().is_empty() {
                continue;
            }
            if arg_name == "child"
                || arg_name == "body"
                || (arg_name == "home"
                    && matches!(
                        widget_type.as_str(),
                        "MaterialApp" | "CupertinoApp" | "WidgetsApp"
                    ))
            {
                if let Some(ui) = parse_ui_expr_from_node(val_node, file) {
                    child_ui = Some(Box::new(ui));
                }
            } else if arg_name == "children"
                || (arg_name == "slivers" && widget_type == "CustomScrollView")
                || (arg_name == "items" && widget_type.starts_with("DropdownButton"))
            {
                children_ui = parse_ui_expr_list_from_node(val_node, file);
            } else if arg_name == "itemBuilder"
                && matches!(
                    widget_type.as_str(),
                    "ListView.builder"
                        | "ListView.separated"
                        | "ReorderableListView.builder"
                        | "GridView.builder"
                )
            {
                item_builder_node = Some(val_node);
            } else if arg_name == "builder"
                && matches!(
                    widget_type.as_str(),
                    "LayoutBuilder" | "Builder" | "FutureBuilder" | "StreamBuilder" | "DragTarget"
                )
            {
                layout_builder_node = Some(val_node);
            } else if widget_type == "Scaffold"
                && matches!(
                    arg_name.as_str(),
                    "appBar" | "bottomNavigationBar" | "floatingActionButton"
                )
            {
                if let Some(ui) = parse_ui_expr_from_node(val_node, file) {
                    if !matches!(&ui, UiExpr::Expr(s) if s == "null") {
                        match arg_name.as_str() {
                            "appBar" => scaffold_app_bar_ui = Some(ui),
                            "bottomNavigationBar" => scaffold_bottom_nav_ui = Some(ui),
                            "floatingActionButton" => scaffold_fab_ui = Some(ui),
                            _ => {}
                        }
                    }
                }
            } else if (widget_type == "AppBar" || widget_type.starts_with("SliverAppBar"))
                && matches!(arg_name.as_str(), "leading" | "title" | "actions")
            {
                if arg_name == "actions" {
                    app_bar_actions_ui = parse_ui_expr_list_from_node(val_node, file);
                } else if let Some(ui) = parse_ui_expr_from_node(val_node, file) {
                    if !matches!(&ui, UiExpr::Expr(s) if s == "null") {
                        if arg_name == "leading" {
                            app_bar_leading_ui = Some(ui);
                        } else {
                            app_bar_title_ui = Some(ui);
                        }
                    }
                }
            } else if matches!(arg_name.as_str(), "fallback" | "summary" | "header") {
                if let Some(ui) = parse_ui_expr_from_node(val_node, file) {
                    if matches!(ui, UiExpr::Widget(_)) {
                        named_ui_args.insert(arg_name.clone(), ui);
                    }
                }
            }
            let val_code = DartCode::authored_from_range(file, val_node.range.clone());
            named_args.insert(arg_name.clone(), val_code.clone());
            ordered_named_args.push((arg_name.clone(), val_code));
        } else {
            let val_code = DartCode::authored_from_range(file, arg.range.clone());
            positional_args.push(val_code);
        }
    }

    if let Some(ib_node) = item_builder_node {
        let count_trimmed = named_args.get("itemCount").map(|s| s.as_str().trim()).unwrap_or("");
        let (receiver, list_source_expr) = if count_trimmed.is_empty() {
            ("[0, 1, 2]".to_string(), None)
        } else if let Ok(n) = count_trimmed.parse::<usize>() {
            let capped = n.min(64);
            let elems: Vec<String> = (0..capped).map(|k| k.to_string()).collect();
            (format!("[{}]", elems.join(", ")), None)
        } else if let Some(list_expr) = count_trimmed.strip_suffix(".length") {
            let list_trimmed = list_expr.trim();
            (list_trimmed.to_string(), Some(list_trimmed.to_string()))
        } else {
            (format!("Array.from({{length: {count_trimmed}}}, (_, __i) => __i)"), None)
        };
        let mut ib_override_file: Option<Arc<SourceFile>> = None;
        if let (Some(list_src), Kind::Closure { params: p_range, .. }) =
            (&list_source_expr, &ib_node.kind)
        {
            let raw_params = strip_dart_param_types(file.text(p_range));
            if let Some((_, second)) =
                raw_params.trim().trim_start_matches('(').trim_end_matches(')').split_once(',')
            {
                let idx_param = second.trim();
                let raw_closure_src = file.text(&ib_node.range);
                let idx_lookup = format!("{list_src}[{idx_param}]");
                if raw_closure_src.contains(&idx_lookup) {
                    let replaced_src = raw_closure_src.replace(&idx_lookup, "__ae_lv_item");
                    ib_override_file = Some(file.rewrite_slice(&ib_node.range, replaced_src));
                }
            }
        }
        let parsed_map = if let Some(ref ov_file) = ib_override_file {
            parse_map_closure_node(receiver, ov_file.root(), ov_file)
        } else {
            parse_map_closure_node(receiver, ib_node, file)
        };
        if let Some(UiExpr::MapCall { receiver, params, mut local_vars, body }) = parsed_map {
            let norm_params = if let Some((_, second)) =
                params.trim().trim_start_matches('(').trim_end_matches(')').split_once(',')
            {
                let idx_param = second.trim();
                if let Some(ref list_src) = list_source_expr {
                    let idx_lookup = format!("{list_src}[{idx_param}]");
                    for (_, lval) in &mut local_vars {
                        if lval.as_str().trim() == idx_lookup {
                            *lval = "__ae_lv_item".into();
                        }
                    }
                    format!("(__ae_lv_item, {idx_param})")
                } else {
                    format!("({idx_param})")
                }
            } else {
                params
            };
            let map_ui = UiExpr::MapCall { receiver, params: norm_params, local_vars, body };
            child_ui = Some(Box::new(map_ui));
        }
    }

    if let Some(lb_node) = layout_builder_node {
        if let Some(lb_ui) = parse_layout_builder_closure_node(lb_node, file) {
            child_ui = Some(Box::new(lb_ui));
        }
    }

    let mut scaffold_body_index = None;
    if widget_type == "Scaffold"
        && (scaffold_app_bar_ui.is_some()
            || scaffold_bottom_nav_ui.is_some()
            || scaffold_fab_ui.is_some())
    {
        let mut combined = Vec::new();
        if let Some(ab) = scaffold_app_bar_ui {
            combined.push(ab);
        }
        if let Some(body) = child_ui.take() {
            scaffold_body_index = Some(combined.len());
            combined.push(*body);
        }
        if let Some(fab) = scaffold_fab_ui {
            combined.push(fab);
        }
        if let Some(bn) = scaffold_bottom_nav_ui {
            combined.push(bn);
        }
        children_ui = combined;
    }

    if widget_type == "AppBar" || widget_type.starts_with("SliverAppBar") {
        let mut combined = Vec::new();
        if let Some(ld) = app_bar_leading_ui {
            combined.push(ld);
        }
        if let Some(ti) = app_bar_title_ui {
            combined.push(ti);
        }
        combined.extend(app_bar_actions_ui);
        if !combined.is_empty() {
            children_ui = combined;
        }
    }

    if matches!(widget_type.as_str(), "Row" | "Column" | "Wrap" | "Stack") && children_ui.is_empty()
    {
        if let Some(ch) = child_ui.take() {
            children_ui.push(*ch);
        }
    }

    if widget_type == "Trans" && !named_args.contains_key("i18nKey") {
        if let Some(first_pos) = positional_args.first().cloned() {
            named_args.insert("i18nKey".to_string(), first_pos.clone());
            ordered_named_args.insert(0, ("i18nKey".to_string(), first_pos));
            positional_args.clear();
        }
    }

    if matches!(widget_type.as_str(), "MaterialApp" | "CupertinoApp" | "WidgetsApp") {
        if let Some(UiExpr::Widget(home_node)) = child_ui.as_deref() {
            return Some(home_node.clone());
        }
    }

    Some(WidgetNode {
        widget_type,
        positional_args,
        named_args,
        ordered_named_args,
        named_ui_args,
        child_ui,
        children_ui,
        scaffold_body_index,
        raw_source,
        span,
    })
}

/// Parses a list of `UiExpr` items from `[...]` or `<Widget>[...]` (or a single `UiExpr`).
pub fn parse_ui_expr_list(code: &DartCode) -> Vec<UiExpr> {
    parse_ui_expr_list_from_node(code.expr(), code.file())
}

fn parse_ui_expr_list_from_node(node: &Node, file: &Arc<SourceFile>) -> Vec<UiExpr> {
    let inner = node.without_const();
    if let Kind::List(items) = &inner.kind {
        return items.iter().filter_map(|item| parse_ui_expr_from_node(item, file)).collect();
    }
    parse_ui_expr_from_node(node, file).into_iter().collect()
}

fn try_parse_map_call_node(raw_node: &Node, file: &Arc<SourceFile>) -> Option<UiExpr> {
    let mut cur = raw_node;
    // Strip optional trailing `.toList()` and identity `.expand((x) => x)` chains
    loop {
        if let Kind::Call { callee, args } = &cur.kind {
            if let Kind::Member { target, name, null_safe: false } = &callee.kind {
                if name == "toList" && args.is_empty() {
                    cur = target;
                    continue;
                }
                if name == "expand" && args.len() == 1 {
                    if let Kind::Closure { params, body } = &args[0].kind {
                        let p_str = file
                            .text(params)
                            .trim()
                            .trim_start_matches('(')
                            .trim_end_matches(')')
                            .trim();
                        if !p_str.is_empty() && body.ident() == Some(p_str) {
                            cur = target;
                            continue;
                        }
                    }
                }
            }
        }
        break;
    }

    let Kind::Call { callee, args } = &cur.kind else {
        return None;
    };

    // Check for `List.generate(count, (idx) => ...)` or `List<Widget>.generate(count, (idx) =>
    // ...)`
    if callee.qualified() == Some(("List", "generate")) && args.len() >= 2 {
        let count_src = file.text(&args[0].range).trim();
        let closure_node = &args[1];
        if let Some(coll_raw) = count_src.strip_suffix(".length") {
            let coll = coll_raw.trim();
            if let Kind::Closure { params, .. } = &closure_node.kind {
                let idx_param = strip_dart_param_types(file.text(params))
                    .trim()
                    .trim_start_matches('(')
                    .trim_end_matches(')')
                    .trim()
                    .to_string();
                if !idx_param.is_empty() {
                    let raw_closure_src = file.text(&closure_node.range);
                    let idx_lookup = format!("{coll}[{idx_param}]");
                    let replaced_src = raw_closure_src.replace(&idx_lookup, "__ae_gen_item");
                    let replaced_file = file.rewrite_slice(&closure_node.range, replaced_src);
                    if let Some(UiExpr::MapCall { receiver, local_vars, body, .. }) =
                        parse_map_closure_node(
                            coll.to_string(),
                            replaced_file.root(),
                            &replaced_file,
                        )
                    {
                        return Some(UiExpr::MapCall {
                            receiver,
                            params: format!("(__ae_gen_item, {idx_param})"),
                            local_vars,
                            body,
                        });
                    }
                }
            }
        }
        let receiver = if let Ok(n) = count_src.parse::<usize>() {
            let capped = n.min(64);
            let elems: Vec<String> = (0..capped).map(|k| k.to_string()).collect();
            format!("[{}]", elems.join(", "))
        } else {
            format!("Array.from({{length: {count_src}}}, (_, __i) => __i)")
        };
        return parse_map_closure_node(receiver, closure_node, file);
    }

    // Check for `.map(...)` or `.map<Widget>(...)`
    let Kind::Member { target, name, null_safe } = &callee.kind else {
        return None;
    };
    if (name != "map" && name != "expand") || args.is_empty() {
        return None;
    }

    let base_receiver = file.text(&target.range).trim();
    let receiver = if *null_safe { format!("{base_receiver}?") } else { base_receiver.to_string() };
    parse_map_closure_node(receiver, &args[0], file)
}

fn parse_map_closure_node(
    receiver: String,
    raw_closure: &Node,
    file: &Arc<SourceFile>,
) -> Option<UiExpr> {
    let mut closure = raw_closure;
    if let Kind::Group { tag: "code", children } = &closure.kind {
        if children.len() == 1 {
            closure = &children[0];
        }
    }
    let Kind::Closure { params: params_range, body } = &closure.kind else {
        return None;
    };
    let raw_params = file.text(params_range).trim();
    let params = if raw_params.starts_with('(') {
        strip_dart_param_types(raw_params)
    } else {
        format!("({raw_params})")
    };

    if let Kind::Block(stmts) = &body.kind {
        let (local_vars, body_ui, _) = extract_build_locals_and_return_ui_from_stmts(stmts, file);
        return Some(UiExpr::MapCall {
            receiver: code(receiver),
            params,
            local_vars,
            body: Box::new(body_ui?),
        });
    }

    let body_ui = parse_ui_expr_from_node(body, file)?;
    Some(UiExpr::MapCall {
        receiver: code(receiver),
        params,
        local_vars: Vec::new(),
        body: Box::new(body_ui),
    })
}

fn parse_layout_builder_closure_node(closure: &Node, file: &Arc<SourceFile>) -> Option<UiExpr> {
    let Kind::Closure { params: params_range, body } = &closure.kind else {
        return None;
    };
    let raw_params = file.text(params_range).trim();
    let params = if raw_params.starts_with('(') {
        strip_dart_param_types(raw_params)
    } else {
        format!("({raw_params})")
    };
    let constraints_param = params
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .split_once(',')
        .map(|(_, second)| second.trim().to_string())
        .unwrap_or_else(|| "constraints".to_string());

    let raw_ret_expr = if let Kind::Block(stmts) = &body.kind {
        fold_block_getter_body_stmts(stmts, body, file).into_string()
    } else {
        file.text(&body.range).trim().to_string()
    };

    let substituted = raw_ret_expr
        // The parent's size: a percentage where it sizes a box, else the viewport's
        // (`wrapper_fold::normalize_axis_dimension_code`).
        .replace(&format!("{constraints_param}.maxWidth"), crate::lower::wrapper_fold::LB_MAX_WIDTH)
        .replace(
            &format!("{constraints_param}.maxHeight"),
            crate::lower::wrapper_fold::LB_MAX_HEIGHT,
        )
        .replace(&format!("{constraints_param}.minWidth"), "0.0")
        .replace(&format!("{constraints_param}.minHeight"), "0.0");
    let sub_code = DartCode::from_file(file.rewrite_slice(&body.range, substituted));
    parse_ui_expr(&sub_code)
}

pub fn strip_dart_param_types(raw_params: &str) -> String {
    let trimmed = raw_params.trim();
    let Some(inner) = trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
        return trimmed.to_string();
    };
    let names = split_top_level_param_strings(inner)
        .into_iter()
        .filter_map(|p| {
            let clean = p
                .trim()
                .trim_start_matches('{')
                .trim_start_matches('[')
                .trim_end_matches('}')
                .trim_end_matches(']')
                .trim();
            if clean.is_empty() {
                None
            } else {
                let before_eq = clean.split('=').next().unwrap_or(clean).trim();
                let without_req =
                    before_eq.strip_prefix("required ").map(str::trim).unwrap_or(before_eq);
                without_req
                    .trim_start_matches("this.")
                    .trim_start_matches("super.")
                    .split_whitespace()
                    .last()
                    .map(ToString::to_string)
            }
        })
        .collect::<Vec<_>>();
    format!("({})", names.join(", "))
}

pub fn split_top_level_param_strings(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, ch) in s.char_indices() {
        match ch {
            '<' | '(' => depth += 1,
            '>' | ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < s.len() {
        parts.push(&s[start..]);
    }
    parts
}

fn extract_set_state_blocks_from_node(body: &Node, file: &Arc<SourceFile>) -> Vec<SetStateBlock> {
    let mut blocks = Vec::new();
    body.walk(&mut |n| {
        if let Kind::Call { callee, args } = &n.kind {
            if callee.ident() == Some("setState")
                || callee.qualified() == Some(("this", "setState"))
            {
                let span = file.span(&callee.range);
                let raw_body = if let (Some(first), Some(last)) = (args.first(), args.last()) {
                    file.text(&(first.range.start..last.range.end)).trim().to_string()
                } else {
                    String::new()
                };
                let assignments = if let Some(first_arg) = args.first() {
                    extract_assignments_from_set_state_arg(first_arg, file)
                } else {
                    Vec::new()
                };
                blocks.push(SetStateBlock { assignments, raw_body: code(raw_body), span });
            }
        }
    });
    blocks
}

fn extract_assignments_from_set_state_arg(
    arg: &Node,
    file: &Arc<SourceFile>,
) -> Vec<(String, DartCode)> {
    let mut out = Vec::new();
    arg.walk(&mut |stmt| {
        if let Kind::Group { tag: "assign", children } = &stmt.kind {
            if children.len() == 2 {
                let lhs = file.text(&children[0].range).trim().to_string();
                let rhs_str = file.text(&children[1].range).trim();
                let op = file.text(&(children[0].range.end..children[1].range.start)).trim();
                match op {
                    "+=" => out.push((lhs.clone(), code(format!("{lhs} + ({rhs_str})")))),
                    "-=" => out.push((lhs.clone(), code(format!("{lhs} - ({rhs_str})")))),
                    "=" => out.push((
                        lhs,
                        DartCode::authored_from_range(file, children[1].range.clone()),
                    )),
                    _ => {}
                }
            }
        }
    });
    out
}
