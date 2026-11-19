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

//! Typed Swift / SwiftUI AST produced by `parser.rs` and consumed by
//! `validate.rs`, `lower/*`, and `expr/*`.

use crate::diag::Span;

/// A parsed `.swift` source file.
#[derive(Clone, Debug, Default)]
pub struct SwiftFile {
    pub file_attributes: Vec<Attribute>,
    pub imports: Vec<ImportDecl>,
    pub declarations: Vec<TopDecl>,
    /// Optional `#Preview` declarations ignored during screen lowering.
    pub previews: Vec<PreviewDecl>,
}

/// An `import` declaration (`import SwiftUI`, `import struct Foo.Bar`).
#[derive(Clone, Debug)]
pub struct ImportDecl {
    pub attributes: Vec<Attribute>,
    pub kind: Option<String>,
    pub path: String,
    pub span: Span,
}

/// A Swift `@Attribute` or property wrapper (`@State`, `@AppStorage("theme")`, `@Screen(title:
/// "...")`).
#[derive(Clone, Debug)]
pub struct Attribute {
    pub name: String,
    pub args: Vec<CallArg>,
    pub span: Span,
}

/// A `#Preview("Dark") { ... }` block.
#[derive(Clone, Debug)]
pub struct PreviewDecl {
    pub name: Option<String>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// Top-level declaration in a `.swift` file.
#[derive(Clone, Debug)]
pub enum TopDecl {
    Struct(StructDecl),
    Enum(EnumDecl),
    Extension(ExtensionDecl),
    Func(FuncDecl),
    Prop(PropDecl),
    TypeAlias(TypeAliasDecl),
}

/// Distinction between `struct`, `class`, `actor`, and `protocol` type declarations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeDeclKind {
    Struct,
    Class,
    Actor,
    Protocol,
}

/// A `struct` (or `class` / `actor` / `protocol`) declaration, such as `struct CounterScreen:
/// View`.
#[derive(Clone, Debug)]
pub struct StructDecl {
    pub attributes: Vec<Attribute>,
    pub kind: TypeDeclKind,
    pub visibility: Option<String>,
    pub name: String,
    pub generic_params: Vec<String>,
    pub conformances: Vec<String>,
    pub properties: Vec<PropDecl>,
    pub methods: Vec<FuncDecl>,
    pub nested_types: Vec<TopDecl>,
    pub span: Span,
}

impl StructDecl {
    /// Returns `true` if this declaration conforms to `View` (or `SwiftUI.View` / `AetherView`).
    pub fn is_view(&self) -> bool {
        self.kind == TypeDeclKind::Struct
            && self.conformances.iter().any(|c| {
                let base = c.split('<').next().unwrap_or(c).trim();
                matches!(base, "View" | "SwiftUI.View" | "AetherView")
            })
    }

    /// Returns `true` if this declaration conforms to `Shape` (or `SwiftUI.Shape` /
    /// `InsettableShape`).
    pub fn is_shape(&self) -> bool {
        self.kind == TypeDeclKind::Struct
            && self.conformances.iter().any(|c| {
                let base = c.split('<').next().unwrap_or(c).trim();
                matches!(base, "Shape" | "SwiftUI.Shape" | "InsettableShape")
            })
    }

    /// Returns the `@Screen(...)` attribute if attached to this declaration.
    pub fn screen_attribute(&self) -> Option<&Attribute> {
        self.attributes.iter().find(|a| a.name == "Screen" || a.name.ends_with(".Screen"))
    }

    /// Returns the `@McpApp(...)` attribute if attached to this declaration.
    pub fn mcp_app_attribute(&self) -> Option<&Attribute> {
        self.attributes.iter().find(|a| a.name == "McpApp" || a.name.ends_with(".McpApp"))
    }

    /// Returns the `var body: some View` computed property if present.
    pub fn body_property(&self) -> Option<&PropDecl> {
        self.properties.iter().find(|p| p.name == "body" && p.getter.is_some())
    }
}

/// An `enum` declaration (`enum Filter: String, CaseIterable { case all = "All"; ... }`).
#[derive(Clone, Debug)]
pub struct EnumDecl {
    pub attributes: Vec<Attribute>,
    pub visibility: Option<String>,
    pub name: String,
    pub generic_params: Vec<String>,
    pub conformances: Vec<String>,
    pub cases: Vec<EnumCaseDecl>,
    pub properties: Vec<PropDecl>,
    pub methods: Vec<FuncDecl>,
    pub nested_types: Vec<TopDecl>,
    pub span: Span,
}

/// One `case` entry inside an `enum` declaration.
#[derive(Clone, Debug)]
pub struct EnumCaseDecl {
    pub name: String,
    pub associated_params: Vec<ParamDecl>,
    pub raw_value: Option<Expr>,
    pub span: Span,
}

/// An `extension TypeName: Protocol { ... }` declaration.
#[derive(Clone, Debug)]
pub struct ExtensionDecl {
    pub attributes: Vec<Attribute>,
    pub target_type: String,
    pub conformances: Vec<String>,
    pub properties: Vec<PropDecl>,
    pub methods: Vec<FuncDecl>,
    pub nested_types: Vec<TopDecl>,
    pub span: Span,
}

/// A `typealias Alias = ExistingType` declaration.
#[derive(Clone, Debug)]
pub struct TypeAliasDecl {
    pub name: String,
    pub target_type: String,
    pub span: Span,
}

/// A `func` or `init` declaration.
#[derive(Clone, Debug)]
pub struct FuncDecl {
    pub attributes: Vec<Attribute>,
    pub visibility: Option<String>,
    pub is_static: bool,
    pub is_mutating: bool,
    pub is_async: bool,
    pub is_throws: bool,
    pub is_init: bool,
    pub name: String,
    pub generic_params: Vec<String>,
    pub params: Vec<ParamDecl>,
    pub return_type: Option<String>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

impl FuncDecl {
    pub fn is_view_builder(&self) -> bool {
        if self
            .attributes
            .iter()
            .any(|a| a.name == "ViewBuilder" || a.name.ends_with(".ViewBuilder"))
        {
            return true;
        }
        self.return_type.as_deref().is_some_and(|rt| {
            let t = rt.trim();
            t == "some View" || t == "some SwiftUI.View" || t == "View"
        })
    }

    pub fn screen_attribute(&self) -> Option<&Attribute> {
        self.attributes.iter().find(|a| a.name == "Screen" || a.name.ends_with(".Screen"))
    }
}

/// A `let` or `var` property declaration (stored, property-wrapped, or computed).
#[derive(Clone, Debug)]
pub struct PropDecl {
    pub attributes: Vec<Attribute>,
    pub visibility: Option<String>,
    pub is_static: bool,
    pub is_var: bool,
    pub name: String,
    /// Optional tuple destructuring names (`let (a, b) = ...`).
    pub destructured_names: Vec<String>,
    pub type_ann: Option<String>,
    pub init: Option<Expr>,
    /// Computed getter statements (`var body: some View { ... }` or `get { ... }`).
    pub getter: Option<Vec<Stmt>>,
    /// Optional computed setter `(param_name, body)` (`set(newValue) { ... }`).
    pub setter: Option<(Option<String>, Vec<Stmt>)>,
    /// Optional `didSet` observer body.
    pub did_set: Option<(Option<String>, Vec<Stmt>)>,
    /// Optional `willSet` observer body.
    pub will_set: Option<(Option<String>, Vec<Stmt>)>,
    pub span: Span,
}

impl PropDecl {
    pub fn has_attribute(&self, name: &str) -> bool {
        self.attributes.iter().any(|a| a.name == name || a.name.ends_with(&format!(".{name}")))
    }

    pub fn find_attribute(&self, name: &str) -> Option<&Attribute> {
        self.attributes.iter().find(|a| a.name == name || a.name.ends_with(&format!(".{name}")))
    }
}

/// A function, initializer, or enum case parameter (`externalLabel internalName: Type = default`).
#[derive(Clone, Debug)]
pub struct ParamDecl {
    pub attributes: Vec<Attribute>,
    /// `None` when no separate external label was written (`foo: Int` -> label `"foo"`),
    /// `Some("_")` when unlabeled (`_ foo: Int`), or `Some("for")` (`for item: Item`).
    pub external_label: Option<String>,
    pub name: String,
    pub is_inout: bool,
    pub is_escaping: bool,
    pub type_ann: Option<String>,
    pub default_value: Option<Expr>,
    pub span: Span,
}

impl ParamDecl {
    /// Effective call-site argument label (`None` if unlabeled `_`).
    pub fn call_label(&self) -> Option<&str> {
        match self.external_label.as_deref() {
            Some("_") => None,
            Some(lbl) => Some(lbl),
            None => Some(self.name.as_str()),
        }
    }
}

/// Matches call-site arguments to declared parameters the way Swift does: arguments appear in
/// parameter order, each carries its parameter's external label (none for `_`), and parameters
/// with default values may be skipped. Returns, for each parameter, the argument bound to it.
///
/// Unlabeled parameters consume the next unused unlabeled argument in order, so
/// `func row(_ title: String, _ value: Int)` called as `row("a", 1)` binds `title` to `"a"` and
/// `value` to `1` (a naive "first argument whose label matches" lookup binds both to `"a"`).
pub fn match_call_args<'a>(params: &[ParamDecl], args: &'a [CallArg]) -> Vec<Option<&'a CallArg>> {
    let mut used = vec![false; args.len()];
    let mut cursor = 0usize;
    let mut out = Vec::with_capacity(params.len());
    for param in params {
        let want = param.call_label();
        while cursor < args.len() && used[cursor] {
            cursor += 1;
        }
        let at_cursor = cursor < args.len() && args[cursor].label.as_deref() == want;
        let idx = if at_cursor {
            Some(cursor)
        } else if want.is_some() {
            // Tolerate out-of-order labeled arguments.
            (0..args.len()).find(|&i| !used[i] && args[i].label.as_deref() == want)
        } else {
            None
        };
        if let Some(i) = idx {
            used[i] = true;
            if i == cursor {
                cursor += 1;
            }
            out.push(Some(&args[i]));
        } else {
            out.push(None);
        }
    }
    out
}

impl ParamDecl {
    pub fn is_view_builder_slot(&self) -> bool {
        if self
            .attributes
            .iter()
            .any(|a| a.name == "ViewBuilder" || a.name.ends_with(".ViewBuilder"))
        {
            return true;
        }
        self.type_ann.as_deref().is_some_and(|t| t.contains("->") && t.contains("View"))
    }
}

/// Condition item inside a Swift `if`, `else if`, `guard`, or `while` clause.
#[derive(Clone, Debug)]
pub enum ConditionItem {
    Bool(Expr),
    Let {
        is_var: bool,
        name: String,
        type_ann: Option<String>,
        /// `None` for Swift 5.7 shorthand `if let foo` (equivalent to `if let foo = foo`).
        value: Option<Expr>,
        span: Span,
    },
    Case {
        pattern: SwitchPattern,
        value: Expr,
        span: Span,
    },
    Available {
        raw_spec: String,
        span: Span,
    },
}

/// Pattern in a `for ... in` loop (`for item in items` or `for (idx, item) in items.enumerated()`).
#[derive(Clone, Debug)]
pub enum ForPattern {
    Single(String),
    Tuple(Vec<String>),
}

/// Pattern in a `switch` `case` arm or `if case`.
#[derive(Clone, Debug)]
pub enum SwitchPattern {
    Wildcard(Span),
    Expr(Expr),
    EnumCase {
        type_prefix: Option<String>,
        case_name: String,
        bindings: Vec<(bool, String)>,
        span: Span,
    },
    ValueBinding {
        is_var: bool,
        inner: Box<SwitchPattern>,
        span: Span,
    },
    IsType {
        type_name: String,
        span: Span,
    },
}

/// One `case ...:` or `default:` arm inside a `switch` statement/expression.
#[derive(Clone, Debug)]
pub struct SwitchCase {
    /// `(pattern, optional_where_guard)` pairs for `case p1, p2 where g:`.
    pub items: Vec<(SwitchPattern, Option<Expr>)>,
    pub is_default: bool,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// Statement inside a function, computed property, `@ViewBuilder`, or closure body.
#[derive(Clone, Debug)]
pub enum Stmt {
    Prop(PropDecl),
    LocalFunc(FuncDecl),
    Assign {
        target: Expr,
        op: AssignOp,
        value: Expr,
        span: Span,
    },
    If {
        conditions: Vec<ConditionItem>,
        then_branch: Vec<Stmt>,
        else_branch: Vec<Stmt>,
        span: Span,
    },
    Guard {
        conditions: Vec<ConditionItem>,
        else_branch: Vec<Stmt>,
        span: Span,
    },
    Switch {
        subject: Expr,
        cases: Vec<SwitchCase>,
        span: Span,
    },
    For {
        is_case: bool,
        pattern: ForPattern,
        iterable: Expr,
        where_clause: Option<Expr>,
        body: Vec<Stmt>,
        span: Span,
    },
    While {
        conditions: Vec<ConditionItem>,
        body: Vec<Stmt>,
        span: Span,
    },
    RepeatWhile {
        body: Vec<Stmt>,
        cond: Expr,
        span: Span,
    },
    DoCatch {
        do_body: Vec<Stmt>,
        catch_clauses: Vec<(Option<String>, Vec<Stmt>)>,
        span: Span,
    },
    Defer {
        body: Vec<Stmt>,
        span: Span,
    },
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Break(Span),
    Continue(Span),
    Fallthrough(Span),
    Expr(Expr),
}

/// Assignment operator (`=`, `+=`, `-=`, `*=`, `/=`, `%=`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
    RemAssign,
}

/// A labeled or unlabeled call argument (`title: "Hi"` or `"Hi"`).
#[derive(Clone, Debug)]
pub struct CallArg {
    pub label: Option<String>,
    pub value: Expr,
    pub span: Span,
}

/// Closure parameter (`item` or `(a, b)`).
#[derive(Clone, Debug)]
pub enum ClosureParam {
    Single { name: String, type_ann: Option<String> },
    Tuple(Vec<String>),
}

/// A Swift closure expression (`{ a, b in ... }` or `{ $0 + 1 }`).
#[derive(Clone, Debug)]
pub struct ClosureExpr {
    pub captures: Vec<String>,
    pub params: Vec<ClosureParam>,
    pub return_type: Option<String>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// Part of a Swift interpolated string (`"Count: \(count + 1)"`).
#[derive(Clone, Debug)]
pub enum StringPart {
    Literal(String),
    Interpolation(Expr),
}

/// `try`, `try?`, or `try!` flavor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TryKind {
    Normal,
    Optional,
    Force,
}

/// `as`, `as?`, or `as!` cast flavor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastKind {
    Normal,
    Conditional,
    Force,
}

/// Binary operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    NotEq,
    RefEq,
    RefNotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    And,
    Or,
    NilCoalesce,
    ClosedRange,
    HalfOpenRange,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

/// Unary operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Pos,
    Not,
    BitNot,
    InOut,
    ForceUnwrap,
    OptionalChain,
    PrefixRangeTo,
    PrefixRangeUntil,
    PostfixRangeFrom,
}

/// A Swift expression.
#[derive(Clone, Debug)]
pub enum Expr {
    IntLit(i64, Span),
    FloatLit(f64, Span),
    BoolLit(bool, Span),
    NilLit(Span),
    StringLit(String, Span),
    StringTemplate(Vec<StringPart>, Span),
    ArrayLit(Vec<Expr>, Span),
    DictLit(Vec<(Expr, Expr)>, Span),
    Tuple(Vec<(Option<String>, Expr)>, Span),
    Ident(String, Span),
    SelfRef(Span),
    /// Two-way binding projection (`$query`, `$todo.completed`).
    Binding {
        target: Box<Expr>,
        span: Span,
    },
    /// Shorthand closure argument (`$0`, `$1`, ...).
    ClosureShorthand(usize, Span),
    /// Type-inferred leading-dot member (`.leading`, `.infinity`, `.white`).
    LeadingDot {
        name: String,
        span: Span,
    },
    /// Swift key-path expression (`\.self`, `\.id`, `\.colorScheme`, `\Todo.title`).
    KeyPath {
        root: Option<String>,
        path: Vec<String>,
        span: Span,
    },
    /// Compiler literal expression (`#colorLiteral(red: ..., green: ..., blue: ..., alpha: ...)`).
    MacroCall {
        name: String,
        args: Vec<CallArg>,
        span: Span,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
        span: Span,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
        span: Span,
    },
    Ternary {
        cond: Box<Expr>,
        then_expr: Box<Expr>,
        else_expr: Box<Expr>,
        span: Span,
    },
    IsType {
        expr: Box<Expr>,
        type_name: String,
        span: Span,
    },
    TypeCast {
        expr: Box<Expr>,
        kind: CastKind,
        type_name: String,
        span: Span,
    },
    Try {
        kind: TryKind,
        expr: Box<Expr>,
        span: Span,
    },
    Await {
        expr: Box<Expr>,
        span: Span,
    },
    Member {
        target: Box<Expr>,
        optional_chain: bool,
        name: String,
        span: Span,
    },
    Subscript {
        target: Box<Expr>,
        optional_chain: bool,
        args: Vec<CallArg>,
        span: Span,
    },
    Call {
        callee: Box<Expr>,
        type_args: Vec<String>,
        args: Vec<CallArg>,
        trailing_closure: Option<Box<ClosureExpr>>,
        additional_trailing_closures: Vec<(String, ClosureExpr)>,
        span: Span,
    },
    Closure(ClosureExpr),
    IfExpr {
        conditions: Vec<ConditionItem>,
        then_branch: Vec<Stmt>,
        else_branch: Vec<Stmt>,
        span: Span,
    },
    SwitchExpr {
        subject: Box<Expr>,
        cases: Vec<SwitchCase>,
        span: Span,
    },
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Self::IntLit(_, s)
            | Self::FloatLit(_, s)
            | Self::BoolLit(_, s)
            | Self::NilLit(s)
            | Self::StringLit(_, s)
            | Self::StringTemplate(_, s)
            | Self::ArrayLit(_, s)
            | Self::DictLit(_, s)
            | Self::Tuple(_, s)
            | Self::Ident(_, s)
            | Self::SelfRef(s)
            | Self::ClosureShorthand(_, s) => *s,
            Self::Binding { span, .. }
            | Self::LeadingDot { span, .. }
            | Self::KeyPath { span, .. }
            | Self::MacroCall { span, .. }
            | Self::Unary { span, .. }
            | Self::Binary { span, .. }
            | Self::Ternary { span, .. }
            | Self::IsType { span, .. }
            | Self::TypeCast { span, .. }
            | Self::Try { span, .. }
            | Self::Await { span, .. }
            | Self::Member { span, .. }
            | Self::Subscript { span, .. }
            | Self::Call { span, .. }
            | Self::IfExpr { span, .. }
            | Self::SwitchExpr { span, .. } => *span,
            Self::Closure(c) => c.span,
        }
    }
}
