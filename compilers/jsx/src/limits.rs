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

//! Structural limits, checked on every parsed program before any other pass
//! looks at it.
//!
//! Every pass after the parser recurses over the syntax tree: the name
//! collectors, `oxc_semantic`, the lint walker, the CEL and script lowerers,
//! `oxc_codegen`. Their stack use grows with how deeply the source nests, and
//! none of them counts. Rather than thread a counter through six recursive
//! families, one visitor measures the tree once -- with the smallest frames in
//! the crate, and without descending past a limit -- and rejects anything
//! deeper with a single diagnostic. Everything downstream then runs against a
//! proven bound, and the compile thread's stack only has to cover the parser,
//! which has no limit of its own.
//!
//! Two limits, because two different things are being protected:
//!
//! * [`MAX_ELEMENT_DEPTH`] bounds JSX element and fragment nesting. The wire
//!   format's default decoders (upb, C++, Java, Swift) refuse messages nested
//!   more than 100 deep; the screen is the first of those and every element
//!   and fragment becomes a `UINode` nested inside it, so elements may nest
//!   99 deep and a deeper tree could not be read by any client even if it
//!   compiled. This pass measures one file; the compiler measures the output
//!   tree again against the same number once components are inlined, and
//!   caps how deeply components may be inlined into one another. What hangs
//!   off the deepest node -- a bound text is three more messages, a style one --
//!   shares the budget and is counted only by the encoder today (§5).
//! * [`MAX_SYNTAX_DEPTH`] bounds everything else that nests: expressions,
//!   statements, binding and assignment patterns, TypeScript types and
//!   qualified names, JSX member names and namespaces. Hand-written code stays
//!   in the low tens.
//!
//! A third bound lives here so that every structural limit of the compiler
//! is read in one place, but is enforced by the compiler as it builds the
//! output tree, not by this visitor: [`MAX_SUBSTITUTION_NODES`] caps how
//! many elements and fragments a screen may expand to once components are
//! inlined and markup bound to constants and props is copied to where it
//! is rendered. Substitution copies markup at every use, so a chain of
//! constants that each render the previous one twice grows exponentially
//! from source that is short and shallow by the two measures above; this
//! is the counterpart, for the node tree, of the expression lowerer's
//! `MAX_LOWER_NODES`.
//!
//! The visitor only intercepts the enum dispatch points every grammar cycle
//! passes through, so a chain of any one construct is measured once per level
//! (`a + b + c` is one level per `+`; `() => () => x` is two, arrow plus
//! expression statement).

use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};

/// Deepest JSX element nesting a program may contain, and the deepest chain of
/// component inlining the compiler will follow: the wire format's 100 nested
/// messages, less the screen that holds the tree.
pub const MAX_ELEMENT_DEPTH: u32 = 99;

/// Deepest nesting of any other syntax a program may contain.
pub const MAX_SYNTAX_DEPTH: u32 = 256;

/// Most elements and fragments a screen may expand to once components,
/// props and markup constants are substituted. The wire format has no such
/// limit; this one bounds compile time and output size against markup
/// copied at every use. The largest real screen (the studio) is under 300
/// nodes, and a screen a client could usefully lay out is under a few
/// thousand. Checked by the compiler as each node is built.
pub const MAX_SUBSTITUTION_NODES: u32 = 1 << 16;

/// Most AST nodes the script tier may visit for one screen's scripts --
/// handler payloads and the module together -- once props and constants
/// are substituted. Substitution copies a prop's expression at every use,
/// so the same chain of constants that [`MAX_SUBSTITUTION_NODES`] bounds in
/// markup grows a script the same way. Checked by the script fold as it
/// walks; crossing it is fatal (AE1056).
pub const MAX_SCRIPT_NODES: u32 = 1 << 16;

/// Which limit a program crossed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKind {
    /// JSX elements and fragments nested inside one another.
    Element,
    /// Expressions, statements, patterns, types and the other recursive syntax.
    Syntax,
}

impl LimitKind {
    /// The depth this kind may reach.
    pub fn limit(self) -> u32 {
        match self {
            Self::Element => MAX_ELEMENT_DEPTH,
            Self::Syntax => MAX_SYNTAX_DEPTH,
        }
    }

    fn describe(self) -> &'static str {
        match self {
            Self::Element => "JSX elements and fragments",
            Self::Syntax => "Expressions, statements, patterns and types",
        }
    }

    /// Why the limit exists, for a diagnostic's explanation.
    pub fn explanation(self) -> &'static str {
        match self {
            Self::Element => {
                "Compiled UI trees are limited to 99 nested elements to fit within the wire format's 100-message recursion limit. Flatten the layout or extract deeply nested sections."
            }
            Self::Syntax => {
                "Syntax tree depth is bounded to prevent call-stack overflow during compilation. Split deeply nested expressions or statements into smaller helper functions."
            }
        }
    }
}

/// The first node at which a program crossed a limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitViolation {
    pub kind: LimitKind,
    /// Nesting depth of the node at `span`; always `kind.limit() + 1`.
    pub depth: u32,
    pub span: Span,
}

impl LimitViolation {
    /// The one-line message for the diagnostic.
    pub fn message(&self) -> String {
        format!(
            "{} are nested {} levels deep here; the compiler accepts at most {}.",
            self.kind.describe(),
            self.depth,
            self.kind.limit()
        )
    }

    /// Why the limit exists, for the diagnostic's explanation.
    pub fn explanation(&self) -> &'static str {
        self.kind.explanation()
    }
}

/// Measures `program` against the limits; `Err` names the first node past one.
pub fn check_program(program: &Program<'_>) -> Result<(), LimitViolation> {
    let mut visitor = DepthVisitor::default();
    visitor.visit_program(program);
    match visitor.violation {
        Some(violation) => Err(violation),
        None => Ok(()),
    }
}

#[derive(Default)]
struct DepthVisitor {
    element_depth: u32,
    syntax_depth: u32,
    violation: Option<LimitViolation>,
}

impl DepthVisitor {
    fn counter(&mut self, kind: LimitKind) -> &mut u32 {
        match kind {
            LimitKind::Element => &mut self.element_depth,
            LimitKind::Syntax => &mut self.syntax_depth,
        }
    }

    /// Enters one level of `kind` around `walk`. Past the limit the node is
    /// recorded and its children are not visited, which is what keeps this
    /// visitor's own recursion bounded on the inputs it exists to reject.
    fn nested(&mut self, kind: LimitKind, span: Span, walk: impl FnOnce(&mut Self)) {
        let counter = self.counter(kind);
        *counter += 1;
        let depth = *counter;
        if depth > kind.limit() {
            if self.violation.is_none() {
                self.violation = Some(LimitViolation { kind, depth, span });
            }
        } else {
            walk(self);
        }
        *self.counter(kind) -= 1;
    }
}

impl<'a> Visit<'a> for DepthVisitor {
    fn visit_jsx_element(&mut self, it: &JSXElement<'a>) {
        self.nested(LimitKind::Element, it.span, |v| walk::walk_jsx_element(v, it));
    }

    /// A fragment lowers to a node like an element does, and nests through
    /// `JSXChild::Fragment` without passing any other dispatch point.
    fn visit_jsx_fragment(&mut self, it: &JSXFragment<'a>) {
        self.nested(LimitKind::Element, it.span, |v| walk::walk_jsx_fragment(v, it));
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        self.nested(LimitKind::Syntax, it.span(), |v| walk::walk_expression(v, it));
    }

    fn visit_statement(&mut self, it: &Statement<'a>) {
        self.nested(LimitKind::Syntax, it.span(), |v| walk::walk_statement(v, it));
    }

    fn visit_binding_pattern(&mut self, it: &BindingPattern<'a>) {
        self.nested(LimitKind::Syntax, it.span(), |v| walk::walk_binding_pattern(v, it));
    }

    fn visit_assignment_target(&mut self, it: &AssignmentTarget<'a>) {
        self.nested(LimitKind::Syntax, it.span(), |v| walk::walk_assignment_target(v, it));
    }

    fn visit_ts_type(&mut self, it: &TSType<'a>) {
        self.nested(LimitKind::Syntax, it.span(), |v| walk::walk_ts_type(v, it));
    }

    fn visit_ts_type_name(&mut self, it: &TSTypeName<'a>) {
        self.nested(LimitKind::Syntax, it.span(), |v| walk::walk_ts_type_name(v, it));
    }

    fn visit_jsx_member_expression(&mut self, it: &JSXMemberExpression<'a>) {
        self.nested(LimitKind::Syntax, it.span, |v| walk::walk_jsx_member_expression(v, it));
    }

    fn visit_ts_namespace_declaration(&mut self, it: &TSNamespaceDeclaration<'a>) {
        self.nested(LimitKind::Syntax, it.span, |v| walk::walk_ts_namespace_declaration(v, it));
    }

    /// `import("./m").a.b.c` nests through its own qualifier type, which is
    /// neither a `TSType` nor a `TSTypeName`.
    fn visit_ts_import_type_qualified_name(&mut self, it: &TSImportTypeQualifiedName<'a>) {
        self.nested(LimitKind::Syntax, it.span, |v| {
            walk::walk_ts_import_type_qualified_name(v, it)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxc_allocator::Allocator;
    use oxc_parser::Parser;
    use oxc_span::SourceType;

    fn check(source: &str) -> Result<(), LimitViolation> {
        let allocator = Allocator::default();
        let source_type = SourceType::default().with_jsx(true).with_typescript(true);
        let parsed = Parser::new(&allocator, source, source_type).parse();
        assert!(parsed.diagnostics.is_empty(), "test input must parse: {:?}", parsed.diagnostics);
        check_program(&parsed.program)
    }

    /// `depth` nested elements: `depth - 1` boxes around one `<Text>`.
    fn elements(depth: usize) -> String {
        format!(
            "export default function App() {{ return ({}<Text>x</Text>{}); }}",
            "<Box>".repeat(depth - 1),
            "</Box>".repeat(depth - 1)
        )
    }

    #[test]
    fn element_depth_at_the_limit_passes_and_one_more_does_not() {
        assert_eq!(check(&elements(MAX_ELEMENT_DEPTH as usize)), Ok(()));
        let err = check(&elements(MAX_ELEMENT_DEPTH as usize + 1)).unwrap_err();
        assert_eq!(err.kind, LimitKind::Element);
        assert_eq!(err.depth, MAX_ELEMENT_DEPTH + 1);
        assert!(
            err.message().contains(&format!("{} levels deep", MAX_ELEMENT_DEPTH + 1)),
            "{}",
            err.message()
        );
        assert!(
            err.message().contains(&format!("at most {MAX_ELEMENT_DEPTH}")),
            "{}",
            err.message()
        );
    }

    #[test]
    fn the_reported_span_is_the_element_that_crossed_the_limit() {
        let source = elements(MAX_ELEMENT_DEPTH as usize + 1);
        let err = check(&source).unwrap_err();
        let at = &source[err.span.start as usize..err.span.end as usize];
        assert_eq!(at, "<Text>x</Text>", "span should sit on the innermost element");
    }

    #[test]
    fn syntax_depth_boundary_is_exact() {
        // `const x = n + ... + n;` with k terms is a `const` statement (level 1)
        // holding a left spine of k - 1 binary expressions, so the innermost
        // operand sits at level k + 1.
        let chain = |terms: usize| format!("const x = {};", vec!["n"; terms].join(" + "));
        assert_eq!(check(&chain(MAX_SYNTAX_DEPTH as usize - 1)), Ok(()));
        let err = check(&chain(MAX_SYNTAX_DEPTH as usize)).unwrap_err();
        assert_eq!(err.kind, LimitKind::Syntax);
        assert_eq!(err.depth, MAX_SYNTAX_DEPTH + 1);
    }

    #[test]
    fn every_recursive_family_is_measured() {
        let too_deep = MAX_SYNTAX_DEPTH as usize + 1;
        let cases = [
            (
                "parentheses",
                format!("const x = {}n{};", "(".repeat(too_deep), ")".repeat(too_deep)),
            ),
            (
                "ternaries",
                format!("const x = {}1{};", "n ? ".repeat(too_deep), " : 0".repeat(too_deep)),
            ),
            ("arrows", format!("const x = {}1;", "() => ".repeat(too_deep))),
            ("blocks", format!("{}{}", "{".repeat(too_deep), "}".repeat(too_deep))),
            (
                "array patterns",
                format!("const {}a{} = x;", "[".repeat(too_deep), "]".repeat(too_deep)),
            ),
            (
                "assignment patterns",
                format!("{}a{} = x;", "[".repeat(too_deep), "]".repeat(too_deep)),
            ),
            (
                "array types",
                format!("type T = {}number{};", "Array<".repeat(too_deep), ">".repeat(too_deep)),
            ),
            ("qualified type names", format!("type T = a{};", ".b".repeat(too_deep))),
            ("jsx member names", format!("const x = <a{} />;", ".b".repeat(too_deep))),
            ("namespaces", format!("namespace a{} {{}}", ".b".repeat(too_deep))),
            (
                "import type qualifiers",
                format!("type T = import(\"./m\").a{};", ".b".repeat(too_deep)),
            ),
        ];
        for (name, source) in cases {
            let err = check(&source).expect_err(&format!("{name}: should exceed the syntax limit"));
            assert_eq!(err.kind, LimitKind::Syntax, "{name}");
        }
    }

    #[test]
    fn fragments_count_as_elements() {
        let depth = MAX_ELEMENT_DEPTH as usize + 1;
        let source = format!(
            "export default function App() {{ return ({}x{}); }}",
            "<>".repeat(depth),
            "</>".repeat(depth)
        );
        let err = check(&source).unwrap_err();
        assert_eq!(err.kind, LimitKind::Element);
        assert_eq!(err.depth, MAX_ELEMENT_DEPTH + 1);
    }

    #[test]
    fn width_is_not_depth() {
        let siblings: String = (0..2_000).map(|i| format!("<Text>{i}</Text>")).collect();
        let source = format!("export default function App() {{ return <Box>{siblings}</Box>; }}");
        assert_eq!(check(&source), Ok(()));
    }
}
