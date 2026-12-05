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

//! Typed Dart / Flutter Abstract Syntax Tree (`DartFile`, `ImportDecl`,
//! `ScreenAnnotation`, `ClassDecl`, `FieldDecl`, `GetterDecl`, `MethodDecl`,
//! `UiExpr`, `WidgetNode`, and `SetStateBlock`). Code below the widget level (argument
//! values, conditions, getters, method bodies) is a [`DartCode`]: the source as written plus
//! its lossless syntax tree (`crate::syntax`).

use crate::diag::Span;
pub use crate::syntax::DartCode;
use std::collections::BTreeMap;

/// Parsed `.dart` compilation unit.
#[derive(Clone, Debug, Default)]
pub struct DartFile {
    pub file_name: String,
    pub imports: Vec<ImportDecl>,
    pub screen_annotation: Option<ScreenAnnotation>,
    pub mcp_app_annotation: Option<String>,
    pub style_sheet: Option<String>,
    pub classes: Vec<ClassDecl>,
    pub top_consts: BTreeMap<String, String>,
    pub ordered_top_consts: Vec<(String, String)>,
    pub top_functions: Vec<MethodDecl>,
}

/// An `import '...';` or `export '...';` directive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportDecl {
    pub uri: String,
    pub is_export: bool,
    pub span: Span,
}

/// Metadata extracted from `@Screen(...)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScreenAnnotation {
    pub title: String,
    pub description: Option<String>,
    pub lang: Option<String>,
    pub dir: Option<String>,
    pub revalidate_seconds: Option<i64>,
    pub channels: Vec<String>,
    pub offline: Option<String>,
    pub offline_mode: Option<String>,
    pub script_module: Option<String>,
    pub mock_file: Option<String>,
    pub trusted: Option<bool>,
    pub span: Span,
}

/// Classification of a Dart class declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassKind {
    StatelessWidget,
    StatefulWidget,
    StateClass,
    CustomPainter,
    StyleClass,
    DataClass,
}

/// State scope or async resource binding annotation on a `State<T>` field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateFieldKind {
    LocalState,
    PropField,
    RefField,
    SessionState {
        key: String,
    },
    PersistentState {
        key: String,
    },
    Experiment {
        flag: String,
    },
    QueryResource {
        id: String,
        url: String,
        stale_time_ms: Option<i64>,
        max_retries: Option<i64>,
        retry_backoff_ms: Option<i64>,
    },
    EntityResource {
        entity_type: String,
        key: String,
        /// `keyGetter: 'productId'`: the state getter (or field) whose value is the entity key,
        /// for keys computed from state (annotation arguments must be constants).
        key_getter: Option<String>,
        updater: Option<String>,
        remover: Option<String>,
    },
    EntitySetResource {
        id: String,
        url: String,
        entity_type: String,
        key_field: Option<String>,
        items_path: Option<String>,
        stale_time_ms: Option<i64>,
        destructured_status: bool,
    },
}

/// A field declaration on a `StatelessWidget`, `State<T>`, or data class.
#[derive(Clone, Debug)]
pub struct FieldDecl {
    pub name: String,
    pub ty: String,
    pub is_final: bool,
    pub is_static_const: bool,
    pub initial_value: Option<DartCode>,
    pub kind: StateFieldKind,
    pub span: Span,
}

/// A computed getter (`Type get name => expr;`) on `State<T>`.
#[derive(Clone, Debug)]
pub struct GetterDecl {
    pub name: String,
    pub return_type: String,
    pub expr_source: DartCode,
    pub span: Span,
}

/// A method or top-level function declaration (`build(BuildContext context)`,
/// `initState()`, `loader()`, `action(request)`, or event helper).
#[derive(Clone, Debug)]
pub struct MethodDecl {
    pub name: String,
    pub params_source: String,
    pub body_source: DartCode,
    pub is_async: bool,
    pub local_vars: Vec<(String, DartCode)>,
    pub tool_calls: Vec<String>,
    pub agent_tool_annotation: Option<String>,
    pub root_widget: Option<WidgetNode>,
    pub root_ui: Option<UiExpr>,
    pub return_expr_source: Option<DartCode>,
    pub set_state_blocks: Vec<SetStateBlock>,
    pub span: Span,
}

/// A `setState(() { ... })` mutation block inside a method or event callback.
#[derive(Clone, Debug)]
pub struct SetStateBlock {
    pub assignments: Vec<(String, DartCode)>,
    pub raw_body: DartCode,
    pub span: Span,
}

/// A node or expression in a Flutter widget tree (`children: [...]` or `child: ...`).
#[derive(Clone, Debug)]
pub enum UiExpr {
    /// A widget constructor call (`Column(...)`, `Text(...)`, `Image.asset(...)`).
    Widget(WidgetNode),
    /// A list/spread of multiple UI expressions (`...[Widget1(...), Widget2(...)]`).
    Fragment(Vec<UiExpr>),
    /// A conditional collection element (`if (cond) widget` or `cond && widget`).
    If { cond: DartCode, then_branch: Box<UiExpr> },
    /// A ternary or if-else widget (`cond ? then_widget : else_widget` or `if (cond) a else b`).
    Ternary { cond: DartCode, then_branch: Box<UiExpr>, else_branch: Box<UiExpr> },
    /// A mapped collection (`...items.map((item, idx) => Widget(...))` or block body).
    MapCall {
        receiver: DartCode,
        params: String,
        local_vars: Vec<(String, DartCode)>,
        body: Box<UiExpr>,
    },
    /// A plain or interpolated string literal (`'Hello $name'`).
    StringLit(DartCode),
    /// An inline expression (`l10n.translate('key')`, `formatNumber(...)`, etc.).
    Expr(DartCode),
}

/// A parsed Flutter widget constructor call inside `build(BuildContext context)`.
#[derive(Clone, Debug)]
pub struct WidgetNode {
    pub widget_type: String,
    pub positional_args: Vec<DartCode>,
    pub named_args: BTreeMap<String, DartCode>,
    pub ordered_named_args: Vec<(String, DartCode)>,
    pub named_ui_args: BTreeMap<String, UiExpr>,
    /// `child:` / `body:` (and a builder's result). [`WidgetNode::child`] is the widget when it
    /// is one.
    pub child_ui: Option<Box<UiExpr>>,
    /// `children:` (and the Scaffold / AppBar slots, in render order).
    pub children_ui: Vec<UiExpr>,
    /// When `widget_type == "Scaffold"` and `children_ui` holds multiple slots (`appBar`, `body`,
    /// `floatingActionButton`, `bottomNavigationBar`), the index of the `body` slot.
    pub scaffold_body_index: Option<usize>,
    pub raw_source: DartCode,
    pub span: Span,
}

impl WidgetNode {
    /// The `child:` widget, when the child is a widget (not a conditional or a list).
    pub fn child(&self) -> Option<&WidgetNode> {
        match self.child_ui.as_deref() {
            Some(UiExpr::Widget(w)) => Some(w),
            _ => None,
        }
    }

    pub fn child_mut(&mut self) -> Option<&mut WidgetNode> {
        match self.child_ui.as_deref_mut() {
            Some(UiExpr::Widget(w)) => Some(w),
            _ => None,
        }
    }

    /// The widgets this node renders as children: those of a non-widget `child:`, of
    /// `children:`, and of the named widget slots. Each subtree is stored once, in the
    /// `*_ui` fields; this is a view over them.
    pub fn children(&self) -> Vec<&WidgetNode> {
        let mut out = Vec::new();
        if let Some(ui) = self.child_ui.as_deref() {
            if !matches!(ui, UiExpr::Widget(_)) {
                ui.collect_widgets(&mut out);
            }
        }
        for ui in &self.children_ui {
            ui.collect_widgets(&mut out);
        }
        for ui in self.named_ui_args.values() {
            ui.collect_widgets(&mut out);
        }
        out
    }
}

impl UiExpr {
    /// The widgets this expression renders, through fragments, conditions, and maps.
    pub fn collect_widgets<'a>(&'a self, out: &mut Vec<&'a WidgetNode>) {
        match self {
            UiExpr::Widget(w) => out.push(w),
            UiExpr::Fragment(items) => {
                for item in items {
                    item.collect_widgets(out);
                }
            }
            UiExpr::If { then_branch, .. } | UiExpr::MapCall { body: then_branch, .. } => {
                then_branch.collect_widgets(out);
            }
            UiExpr::Ternary { then_branch, else_branch, .. } => {
                then_branch.collect_widgets(out);
                else_branch.collect_widgets(out);
            }
            UiExpr::StringLit(_) | UiExpr::Expr(_) => {}
        }
    }
}

/// A Dart class declaration.
#[derive(Clone, Debug)]
pub struct ClassDecl {
    pub name: String,
    pub superclass: Option<String>,
    pub state_widget_target: Option<String>,
    pub kind: ClassKind,
    pub fields: Vec<FieldDecl>,
    pub getters: Vec<GetterDecl>,
    pub methods: Vec<MethodDecl>,
    pub span: Span,
}

impl ClassDecl {
    pub fn build_method(&self) -> Option<&MethodDecl> {
        self.methods.iter().find(|m| m.name == "build")
    }
}
