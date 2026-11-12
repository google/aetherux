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

//! Typed Kotlin / Jetpack Compose AST produced by `parser.rs` and consumed by
//! `validate.rs`, `lower/*`, and `expr/*`.

use crate::diag::Span;

/// A parsed `.kt` or `.kts` source file.
#[derive(Clone, Debug, Default)]
pub struct KotlinFile {
    pub package_name: Option<String>,
    pub file_annotations: Vec<Annotation>,
    pub imports: Vec<ImportDecl>,
    pub declarations: Vec<TopDecl>,
    /// Top-level statements for `.kts` script-style layouts (if any).
    pub top_statements: Vec<Stmt>,
}

/// An `import` directive (`import a.b.c`, `import a.b.*`, `import a.b.c as d`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportDecl {
    pub path: String,
    pub is_wildcard: bool,
    pub alias: Option<String>,
    pub span: Span,
}

/// An annotation (`@Composable`, `@Screen(title = "...")`, `@file:Screen(...)`).
#[derive(Clone, Debug)]
pub struct Annotation {
    pub target: Option<String>,
    pub name: String,
    pub args: Vec<CallArg>,
    pub span: Span,
}

/// A top-level declaration in a `.kt` file.
#[derive(Clone, Debug)]
pub enum TopDecl {
    Fun(FunDecl),
    Class(ClassDecl),
    Property(PropDecl),
}

/// A `fun` declaration (`@Composable fun Name(...) { ... }` or `fun Modifier.ext(...) = ...`).
#[derive(Clone, Debug)]
pub struct FunDecl {
    pub annotations: Vec<Annotation>,
    pub receiver_type: Option<String>,
    pub name: String,
    pub params: Vec<ParamDecl>,
    pub return_type: Option<String>,
    pub body: Vec<Stmt>,
    pub expr_body: Option<Expr>,
    pub span: Span,
}

impl FunDecl {
    pub fn is_composable(&self) -> bool {
        self.annotations.iter().any(|a| a.name == "Composable" || a.name.ends_with(".Composable"))
    }

    pub fn screen_annotation(&self) -> Option<&Annotation> {
        self.annotations.iter().find(|a| a.name == "Screen" || a.name.ends_with(".Screen"))
    }
}

/// A `class`, `data class`, `enum class`, or `object` declaration.
#[derive(Clone, Debug)]
pub struct ClassDecl {
    pub annotations: Vec<Annotation>,
    pub is_data: bool,
    pub is_enum: bool,
    pub is_object: bool,
    pub name: String,
    pub primary_params: Vec<ParamDecl>,
    pub supertypes: Vec<String>,
    pub properties: Vec<PropDecl>,
    pub methods: Vec<FunDecl>,
    pub companion: Option<Box<CompanionDecl>>,
    pub enum_entries: Vec<String>,
    pub enum_entry_args: Vec<Vec<CallArg>>,
    pub span: Span,
}

impl ClassDecl {
    pub fn screen_annotation(&self) -> Option<&Annotation> {
        self.annotations.iter().find(|a| a.name == "Screen" || a.name.ends_with(".Screen"))
    }
}

/// A `companion object { ... }` inside a class.
#[derive(Clone, Debug, Default)]
pub struct CompanionDecl {
    pub properties: Vec<PropDecl>,
    pub methods: Vec<FunDecl>,
    pub span: Span,
}

/// A `val` or `var` property declaration (top-level or class member).
#[derive(Clone, Debug)]
pub struct PropDecl {
    pub annotations: Vec<Annotation>,
    pub is_var: bool,
    pub is_by_delegate: bool,
    pub name: String,
    /// Optional destructuring names (`val (a, b) = ...`).
    pub destructured_names: Vec<String>,
    pub type_ann: Option<String>,
    pub init: Option<Expr>,
    pub span: Span,
}

/// A function or constructor parameter (`name: Type = default`).
#[derive(Clone, Debug)]
pub struct ParamDecl {
    pub annotations: Vec<Annotation>,
    pub is_val: bool,
    pub is_var: bool,
    pub name: String,
    pub type_ann: Option<String>,
    pub default_value: Option<Expr>,
    pub span: Span,
}

impl ParamDecl {
    pub fn is_composable_slot(&self) -> bool {
        if self
            .annotations
            .iter()
            .any(|a| a.name == "Composable" || a.name.ends_with(".Composable"))
        {
            return true;
        }
        if let Some(t) = &self.type_ann {
            return t.contains("->") || t.contains("@Composable");
        }
        false
    }
}

/// A statement inside a function or lambda body.
#[derive(Clone, Debug)]
pub enum Stmt {
    Prop(PropDecl),
    LocalFun(FunDecl),
    Assign { target: Expr, op: AssignOp, value: Expr, span: Span },
    If { cond: Expr, then_branch: Vec<Stmt>, else_branch: Vec<Stmt>, span: Span },
    When { subject: Option<Expr>, branches: Vec<WhenBranch>, span: Span },
    For { vars: Vec<String>, iterable: Expr, body: Vec<Stmt>, span: Span },
    While { cond: Expr, body: Vec<Stmt>, span: Span },
    Return { label: Option<String>, value: Option<Expr>, span: Span },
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

/// One branch of a `when` statement or expression (`cond1, cond2 -> body` or `else -> body`).
#[derive(Clone, Debug)]
pub struct WhenBranch {
    /// Empty `conditions` when `is_else` is true.
    pub conditions: Vec<WhenCond>,
    pub is_else: bool,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// A condition in a `when` branch (`expr`, `in expr`, `is Type`).
#[derive(Clone, Debug)]
pub enum WhenCond {
    Expr(Expr),
    In { negated: bool, expr: Expr },
    Is { negated: bool, type_name: String },
}

/// A call argument (`expr` or `name = expr`).
#[derive(Clone, Debug)]
pub struct CallArg {
    pub name: Option<String>,
    pub value: Expr,
    pub span: Span,
}

/// A lambda expression (`{ a, b -> ... }` or `{ (k, v) -> ... }` or `{ ... }`).
#[derive(Clone, Debug)]
pub struct LambdaExpr {
    pub params: Vec<LambdaParam>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// A lambda parameter (either a single identifier `item` or destructured `(a, b)`).
#[derive(Clone, Debug)]
pub enum LambdaParam {
    Single(String),
    Destructured(Vec<String>),
}

/// Part of an interpolated string template (`"Hello $name, ${count + 1}"`).
#[derive(Clone, Debug)]
pub enum StringPart {
    Literal(String),
    Interpolation(Expr),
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
    Elvis,
    Range,
    RangeUntil,
    In,
    NotIn,
    To,
}

/// Unary operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Pos,
    Not,
    PreInc,
    PreDec,
    PostInc,
    PostDec,
    NotNullAssert,
}

/// A Kotlin expression.
#[derive(Clone, Debug)]
pub enum Expr {
    IntLit(i64, Span),
    FloatLit(f64, Span),
    BoolLit(bool, Span),
    NullLit(Span),
    StringLit(String, Span),
    StringTemplate(Vec<StringPart>, Span),
    Ident(String, Span),
    This(Span),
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
    IsCheck {
        expr: Box<Expr>,
        negated: bool,
        type_name: String,
        span: Span,
    },
    TypeCast {
        expr: Box<Expr>,
        safe: bool,
        type_name: String,
        span: Span,
    },
    Member {
        target: Box<Expr>,
        null_safe: bool,
        name: String,
        span: Span,
    },
    Index {
        target: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    Call {
        callee: Box<Expr>,
        type_args: Vec<String>,
        args: Vec<CallArg>,
        trailing_lambda: Option<Box<LambdaExpr>>,
        span: Span,
    },
    Lambda(LambdaExpr),
    IfExpr {
        cond: Box<Expr>,
        then_branch: Vec<Stmt>,
        else_branch: Vec<Stmt>,
        span: Span,
    },
    WhenExpr {
        subject: Option<Box<Expr>>,
        branches: Vec<WhenBranch>,
        span: Span,
    },
    TryExpr {
        try_body: Vec<Stmt>,
        catch_body: Vec<Stmt>,
        span: Span,
    },
    ObjectLiteral {
        supertypes: Vec<String>,
        properties: Vec<PropDecl>,
        methods: Vec<FunDecl>,
        span: Span,
    },
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Self::IntLit(_, s)
            | Self::FloatLit(_, s)
            | Self::BoolLit(_, s)
            | Self::NullLit(s)
            | Self::StringLit(_, s)
            | Self::StringTemplate(_, s)
            | Self::Ident(_, s)
            | Self::This(s) => *s,
            Self::Unary { span, .. }
            | Self::Binary { span, .. }
            | Self::IsCheck { span, .. }
            | Self::TypeCast { span, .. }
            | Self::Member { span, .. }
            | Self::Index { span, .. }
            | Self::Call { span, .. }
            | Self::IfExpr { span, .. }
            | Self::WhenExpr { span, .. }
            | Self::TryExpr { span, .. }
            | Self::ObjectLiteral { span, .. } => *span,
            Self::Lambda(l) => l.span,
        }
    }
}
