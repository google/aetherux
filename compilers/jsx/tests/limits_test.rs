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

//! Adversarial inputs for the JSX compiler.
//!
//! Every case here could once take the process down -- a stack overflow in
//! the parser or one of the recursive passes, an arithmetic overflow in a
//! constant folder, a substitution with no finite expansion -- or had simply
//! never been tried. The invariant each test asserts is the same: the compile
//! ends in bytes or in a diagnostic, in bounded time, with the process alive.
//! Where a limit is the intended outcome the test also pins which diagnostic
//! names it, and that an input one step inside the limit still compiles.
//!
//! Depths are chosen well inside what the compile thread's stack can take in
//! an instrumented (sanitizer) build, not at the edge of what a fastbuild
//! binary survives: the point is the diagnostic, not the crash threshold.
//! The inputs that would overflow inside `oxc_parser` itself -- parentheses
//! nested a hundred thousand deep, and the other shapes `prescan` measures
//! before the parse -- run in a child process, so that a regression there
//! fails one test instead of taking the whole binary down.

use std::ffi::{CStr, CString};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use aether_compiler::aether_web_ssr::DiagnosticCode;
use aether_compiler::limits::{
    MAX_ELEMENT_DEPTH, MAX_SCRIPT_NODES, MAX_SUBSTITUTION_NODES, MAX_SYNTAX_DEPTH,
};
use aether_compiler::{
    compile as compile_source, AetherDiagnostic, CompileOptions, CompilerProfile, DiagnosticSink,
    DiskFileResolver, Source, Trust,
};
use layout_rust_proto::{UINodeView, UIScreen};
use protobuf::Parse;

/// Upper bound for a compile that is expected to give up early. Generous on
/// purpose -- a sanitizer build is several times slower than fastbuild -- but
/// far below the test timeout, so a substitution that runs to completion
/// instead of being cut off fails here rather than by timing out.
const PROMPT: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// What one compile ended in.
struct Outcome {
    name: String,
    bytes: Option<Vec<u8>>,
    diagnostics: Vec<AetherDiagnostic>,
    elapsed: Duration,
}

impl Outcome {
    fn has(&self, code: DiagnosticCode) -> bool {
        self.diagnostics.iter().any(|d| d.code == code.as_str())
    }

    fn messages(&self, code: DiagnosticCode) -> Vec<&str> {
        self.diagnostics
            .iter()
            .filter(|d| d.code == code.as_str())
            .map(|d| d.message.as_str())
            .collect()
    }

    /// Every diagnostic on one line each, for assertion messages.
    fn summary(&self) -> String {
        let mut lines = vec![format!(
            "{}: {} in {:.2?}",
            self.name,
            if self.bytes.is_some() { "compiled" } else { "failed" },
            self.elapsed
        )];
        for d in &self.diagnostics {
            lines.push(format!("  {}[{}] {}: {}", d.severity.as_str(), d.code, d.title, d.message));
        }
        lines.join("\n")
    }

    fn assert_compiled(&self) -> &Self {
        assert!(self.bytes.is_some(), "expected a compiled screen\n{}", self.summary());
        self
    }

    /// The compile failed, `code` was reported, and one of its messages
    /// contains `needle`.
    fn assert_rejected(&self, code: DiagnosticCode, needle: &str) -> &Self {
        assert!(
            self.bytes.is_none(),
            "expected {} to reject the input\n{}",
            code.as_str(),
            self.summary()
        );
        let messages = self.messages(code);
        assert!(!messages.is_empty(), "expected {}\n{}", code.as_str(), self.summary());
        assert!(
            messages.iter().any(|m| m.contains(needle)),
            "no {} message contains {needle:?}\n{}",
            code.as_str(),
            self.summary()
        );
        self
    }

    fn assert_prompt(&self) -> &Self {
        assert!(
            self.elapsed < PROMPT,
            "took {:.2?}, expected under {PROMPT:?}\n{}",
            self.elapsed,
            self.summary()
        );
        self
    }

    fn screen(&self) -> UIScreen {
        let bytes =
            self.bytes.as_ref().unwrap_or_else(|| panic!("no bytes to parse\n{}", self.summary()));
        UIScreen::parse(bytes)
            .unwrap_or_else(|e| panic!("{}: screen does not parse: {e:?}", self.name))
    }

    /// `{:?}` of the parsed screen: field numbers rather than names under
    /// upb, but every string value is printed, which is what the tests look
    /// for.
    fn dump(&self) -> String {
        format!("{:?}", self.screen())
    }
}

/// Compiles `source` the way a trusted route is compiled -- the app's
/// `parity` profile, scripting on -- and checks the one invariant every case
/// shares: a compile that produced no bytes produced a diagnostic.
fn compile(name: &str, source: &str) -> Outcome {
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        ..CompileOptions::default()
    };
    let started = Instant::now();
    let result = compile_source(
        Source::Text { text: source, path: Path::new(name) },
        &DiskFileResolver,
        &opts,
        &mut sink,
    );
    let outcome = Outcome {
        name: name.to_owned(),
        bytes: result.ok(),
        diagnostics: sink.diagnostics,
        elapsed: started.elapsed(),
    };
    assert!(
        outcome.bytes.is_some() || !outcome.diagnostics.is_empty(),
        "{name}: compile failed without a diagnostic"
    );
    outcome
}

/// A screen whose component returns `jsx`, with `prelude` at module level
/// and `body` at the top of the component function. `n`/`setN` are always in
/// scope so expressions have a state variable to mention.
fn screen(prelude: &str, body: &str, jsx: &str) -> String {
    format!(
        "import Aether, {{ useState }} from 'aether';\n\
         {prelude}\n\
         export default function App() {{\n\
         \x20 const [n, setN] = useState(0);\n\
         {body}\n\
         \x20 return ({jsx});\n\
         }}\n"
    )
}

/// `<Text>{expr}</Text>`.
fn text_expr(expr: &str) -> String {
    format!("<Text>{{{expr}}}</Text>")
}

/// `open` × depth, `core`, `close` × depth.
fn nested(open: &str, close: &str, depth: usize, core: &str) -> String {
    let mut out = String::with_capacity(depth * (open.len() + close.len()) + core.len());
    for _ in 0..depth {
        out.push_str(open);
    }
    out.push_str(core);
    for _ in 0..depth {
        out.push_str(close);
    }
    out
}

/// `len` components, each rendering the previous one inside `wrap_open` /
/// `wrap_close`, with the screen rendering the last.
fn component_chain(len: usize, wrap_open: &str, wrap_close: &str) -> String {
    let mut prelude = String::from("function C0() { return <Text>leaf</Text>; }\n");
    for i in 1..=len {
        prelude.push_str(&format!(
            "function C{i}() {{ return {wrap_open}<C{prev} />{wrap_close}; }}\n",
            prev = i - 1
        ));
    }
    screen(&prelude, "", &format!("<C{len} />"))
}

/// Levels from `node` down its first children.
fn depth_of(node: UINodeView<'_>) -> usize {
    1 + node.children().get(0).map_or(0, depth_of)
}

// ---------------------------------------------------------------------------
// Element depth
// ---------------------------------------------------------------------------

#[test]
fn element_nesting_inside_the_limit_compiles() {
    // Well inside MAX_ELEMENT_DEPTH, and inside the wire format's own limit
    // once the screen wrapper and the leaf's style messages are counted.
    let depth = 80;
    let out = compile(
        "deep_ok.tsx",
        &screen("", "", &nested("<Box>", "</Box>", depth - 1, "<Text>x</Text>")),
    );
    out.assert_compiled();
    let screen = out.screen();
    assert_eq!(depth_of(screen.root()), depth, "{}", out.summary());
}

#[test]
fn element_nesting_at_the_limit_compiles() {
    // The limit is the wire format's 100 nested messages less the screen
    // that holds the tree, so a bare tree of exactly MAX_ELEMENT_DEPTH is
    // the deepest that every client can decode -- and it compiles.
    let depth = MAX_ELEMENT_DEPTH as usize;
    let out = compile(
        "deep_at_limit.tsx",
        &screen("", "", &nested("<Box>", "</Box>", depth - 1, "<Text>x</Text>")),
    );
    out.assert_compiled();
    assert_eq!(depth_of(out.screen().root()), depth, "{}", out.summary());
}

#[test]
fn what_hangs_off_the_deepest_node_shares_the_wire_budget() {
    // A bound text is three more messages under its node (the binding, its
    // expression, the identifier inside it), which only the encoder counts
    // today. Two levels above the limit it fits; one above it does not, and
    // the encoder's refusal must read as the nesting error it is, not as a
    // generic failure.
    let depth = MAX_ELEMENT_DEPTH as usize;
    let out = compile(
        "deep_bound_fits.tsx",
        &screen("", "", &nested("<Box>", "</Box>", depth - 3, "<Text>{n}</Text>")),
    );
    out.assert_compiled();
    assert_eq!(depth_of(out.screen().root()), depth - 2, "{}", out.summary());

    let out = compile(
        "deep_bound_over.tsx",
        &screen("", "", &nested("<Box>", "</Box>", depth - 2, "<Text>{n}</Text>")),
    );
    out.assert_rejected(DiagnosticCode::NestingLimitExceeded, "could not be serialized");
    assert!(!out.has(DiagnosticCode::CompilationFailure), "{}", out.summary());
}

#[test]
fn deep_inline_expression_serialization_limit_points_at_expression_span() {
    let inline_math = nested("Math.max(0, Math.min(1, ", "))", 30, "n");
    let source = format!(
        "import Aether, {{ useState }} from 'aether';\n\
         export default function App() {{\n\
           const [n, setN] = useState(0.5);\n\
           return (\n\
             <Box>\n\
               <Text>header</Text>\n\
               <Text id=\"deep\">{{{inline_math}}}</Text>\n\
             </Box>\n\
           );\n\
         }}\n"
    );
    let out = compile("deep_inline_expr.tsx", &source);
    out.assert_rejected(DiagnosticCode::NestingLimitExceeded, "could not be serialized");
    out.assert_rejected(
        DiagnosticCode::NestingLimitExceeded,
        "nested protobuf expression messages",
    );
    assert!(!out.has(DiagnosticCode::CompilationFailure), "{}", out.summary());
    let diag = out
        .diagnostics
        .iter()
        .find(|d| d.code == DiagnosticCode::NestingLimitExceeded.as_str())
        .expect("AE1056 diagnostic");
    assert_eq!(
        diag.span.line,
        7,
        "AE1056 span should point at the inline <Text> expression on line 7, got {:?}\n{}",
        diag.span,
        out.summary()
    );
}

#[test]
fn element_nesting_past_the_limit_is_rejected_before_lowering() {
    let depth = MAX_ELEMENT_DEPTH as usize + 1;
    let out = compile(
        "deep_101.tsx",
        &screen("", "", &nested("<Box>", "</Box>", depth - 1, "<Text>x</Text>")),
    );
    out.assert_rejected(
        DiagnosticCode::NestingLimitExceeded,
        &format!("JSX elements and fragments are nested {depth} levels deep"),
    );

    // Far past it: the same diagnostic, at the same depth (the check stops
    // descending at the first node over the limit), promptly.
    let out = compile(
        "deep_1500.tsx",
        &screen("", "", &nested("<Box>", "</Box>", 1500, "<Text>x</Text>")),
    );
    out.assert_rejected(
        DiagnosticCode::NestingLimitExceeded,
        &format!("nested {depth} levels deep"),
    )
    .assert_prompt();
}

#[test]
fn fragment_nesting_counts_as_element_nesting() {
    let out = compile(
        "fragments_1500.tsx",
        &screen("", "", &nested("<>", "</>", 1500, "<Text>x</Text>")),
    );
    out.assert_rejected(
        DiagnosticCode::NestingLimitExceeded,
        "JSX elements and fragments are nested",
    )
    .assert_prompt();
}

#[test]
fn wide_trees_are_not_limited() {
    let width = 20_000;
    let mut children = String::with_capacity(width * 32);
    for i in 0..width {
        children.push_str(&format!("<Text id=\"t{i}\">{i}</Text>"));
    }
    let out = compile("wide_20000.tsx", &screen("", "", &format!("<Box>{children}</Box>")));
    out.assert_compiled();
    let screen = out.screen();
    assert_eq!(screen.root().children().len(), width, "{}", out.summary());
}

// ---------------------------------------------------------------------------
// Syntax depth
// ---------------------------------------------------------------------------

#[test]
fn expression_nesting_inside_the_limit_compiles() {
    let out = compile("parens_200.tsx", &screen("", "", &text_expr(&nested("(", ")", 200, "n"))));
    out.assert_compiled();
    assert!(MAX_SYNTAX_DEPTH > 200, "test depth must sit inside the limit");
}

#[test]
fn every_kind_of_syntax_nesting_past_the_limit_is_rejected() {
    // One construct per grammar cycle the parser and the passes recurse
    // through. Each becomes the same diagnostic, before any pass runs. The
    // depths sit past MAX_SYNTAX_DEPTH and inside the pre-parse text limits,
    // so it is the tree measurement that answers, not the text one.
    let cases: Vec<(&str, String)> = vec![
        ("parens", screen("", "", &text_expr(&nested("(", ")", 800, "n")))),
        ("arrays", screen("", "", &text_expr(&nested("[", "]", 800, "1")))),
        ("objects", screen("", "", &text_expr(&format!("({}).a", nested("{a:", "}", 800, "1"))))),
        ("templates", screen("", "", &text_expr(&nested("`${", "}`", 800, "n")))),
        (
            "ts_types",
            screen(
                &format!("const t: {} = [];", nested("Array<", ">", 800, "number")),
                "",
                "<Text>t</Text>",
            ),
        ),
        ("ternary", screen("", "", &text_expr(&nested("n ? ", " : 0", 1500, "1")))),
        (
            "blocks",
            screen(
                &format!("function deep() {{ {} }}", nested("{", "}", 800, "")),
                "",
                "<Text>t</Text>",
            ),
        ),
        (
            "arrows",
            screen(
                "",
                "",
                &format!("<Button onTap={{{}}}>x</Button>", nested("() => ", "", 800, "setN(1)")),
            ),
        ),
        ("calls", screen("", "", &text_expr(&nested("f(", ")", 800, "1")))),
        ("members", screen("", "", &text_expr(&format!("n{}", ".a".repeat(4000))))),
        ("unary", screen("", "", &text_expr(&format!("{}n", "!".repeat(1500))))),
        (
            "patterns",
            screen("", &format!("  const {} = q;", nested("[", "]", 800, "p")), "<Text>t</Text>"),
        ),
        // The parser handles a left-associative chain iteratively, so this
        // one is deep for the passes only.
        ("binary_chain", screen("", "", &text_expr(&vec!["n"; 20_000].join(" + ")))),
    ];
    for (label, source) in cases {
        let out = compile(&format!("{label}.tsx"), &source);
        out.assert_rejected(
            DiagnosticCode::NestingLimitExceeded,
            "Expressions, statements, patterns and types are nested",
        )
        .assert_prompt();
    }
}

// ---------------------------------------------------------------------------
// Text deeper than the parser could survive
// ---------------------------------------------------------------------------

#[test]
fn text_past_the_pre_parse_limits_is_refused_before_parsing() {
    // Past every limit `prescan` measures and, by a wide margin, inside what
    // the parser survives -- so if the pre-scan ever stopped firing this would
    // fail as an assertion, not as a crash. Each is the same code as the
    // post-parse limit, worded for the raw text, and the only finding.
    let cases: Vec<(&str, String)> = vec![
        ("parens", screen("", "", &text_expr(&nested("(", ")", 1500, "n")))),
        ("elements", screen("", "", &nested("<Box>", "</Box>", 2500, "<Text>x</Text>"))),
        (
            "type_arguments",
            screen(
                &format!("const t: {} = [];", nested("Array<", ">", 1500, "number")),
                "",
                "<Text>t</Text>",
            ),
        ),
        ("unary", screen("", "", &text_expr(&format!("{}n", "!".repeat(5000))))),
        ("ternary", screen("", "", &text_expr(&nested("n ? ", " : 0", 5000, "1")))),
        (
            "arrows",
            screen(
                "",
                "",
                &format!("<Button onTap={{{}}}>x</Button>", nested("() => ", "", 3000, "setN(1)")),
            ),
        ),
        (
            "assignments",
            screen("", &format!("  let a; {}1;", "a = ".repeat(3000)), "<Text>t</Text>"),
        ),
        ("exponents", screen("", "", &text_expr(&format!("{}1", "2 ** ".repeat(3000))))),
        (
            "else_chain",
            screen(
                &format!(
                    "function f(n) {{ if (n) return 1; {} return 0; }}",
                    "else if (n) return 1; ".repeat(5000)
                ),
                "",
                "<Text>t</Text>",
            ),
        ),
        (
            "if_chain",
            screen(
                &format!("function f(n) {{ {} return 0; }}", "if (n) ".repeat(3000)),
                "",
                "<Text>t</Text>",
            ),
        ),
    ];
    for (label, source) in cases {
        let out = compile(&format!("{label}.tsx"), &source);
        out.assert_rejected(DiagnosticCode::NestingLimitExceeded, "before parsing").assert_prompt();
        assert_eq!(
            out.diagnostics.len(),
            1,
            "{label}: expected the one pre-parse finding\n{}",
            out.summary()
        );
    }
}

/// Names the case a child process compiles; unset in the parent.
const LETHAL_CASE_ENV: &str = "AETHER_LIMITS_LETHAL_CASE";
/// Prefixes the line a child prints its outcome on.
const LETHAL_OUTCOME_MARK: &str = "AETHER_LETHAL_OUTCOME:";

/// Inputs measured to overflow the 64 MiB compile thread inside `oxc_parser`
/// -- the shallowest of them at a small fraction of these depths, in the
/// optimised build as in the unoptimised one -- keyed by the name the child
/// is asked for.
fn lethal_cases() -> Vec<(&'static str, String)> {
    vec![
        ("parens", screen("", "", &text_expr(&nested("(", ")", 100_000, "n")))),
        ("arrays", screen("", "", &text_expr(&nested("[", "]", 100_000, "1")))),
        ("elements", screen("", "", &nested("<Box>", "</Box>", 100_000, "<Text>x</Text>"))),
        (
            "type_arguments",
            screen(
                &format!("const t: {} = [];", nested("Array<", ">", 50_000, "number")),
                "",
                "<Text>t</Text>",
            ),
        ),
        ("unary", screen("", "", &text_expr(&format!("{}n", "!".repeat(200_000))))),
        ("ternary", screen("", "", &text_expr(&nested("n ? ", " : 0", 100_000, "1")))),
        (
            "arrows",
            screen(
                "",
                "",
                &format!(
                    "<Button onTap={{{}}}>x</Button>",
                    nested("() => ", "", 100_000, "setN(1)")
                ),
            ),
        ),
        (
            "assignments",
            screen("", &format!("  let a; {}1;", "a = ".repeat(100_000)), "<Text>t</Text>"),
        ),
        (
            "else_chain",
            screen(
                &format!(
                    "function f(n) {{ if (n) return 1; {} return 0; }}",
                    "else if (n) return 1; ".repeat(100_000)
                ),
                "",
                "<Text>t</Text>",
            ),
        ),
        (
            "if_chain",
            screen(
                &format!("function f(n) {{ {} return 0; }}", "if (n) ".repeat(100_000)),
                "",
                "<Text>t</Text>",
            ),
        ),
    ]
}

/// The child half of [`lethal_nesting_is_a_diagnostic_not_a_crash`]: compiles
/// the case named by `$AETHER_LIMITS_LETHAL_CASE` and prints its outcome. A
/// no-op unless a parent asked for a case.
#[test]
fn child_compiles_one_lethal_case() {
    let Some(name) = std::env::var_os(LETHAL_CASE_ENV) else { return };
    let name = name.to_string_lossy().into_owned();
    let (_, source) = lethal_cases()
        .into_iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("unknown lethal case {name:?}"));
    let out = compile(&format!("{name}.tsx"), &source);
    println!("{LETHAL_OUTCOME_MARK} {}", out.summary().replace('\n', " | "));
}

#[test]
fn lethal_nesting_is_a_diagnostic_not_a_crash() {
    // A stack overflow is an abort, not a panic: nothing in-process can turn
    // it into a failed assertion. Each case therefore compiles in a child,
    // whose death names the case that took it down.
    for (name, _) in lethal_cases() {
        let started = Instant::now();
        let output = Command::new(std::env::current_exe().expect("test binary path"))
            .args(["--exact", "child_compiles_one_lethal_case", "--test-threads=1", "--nocapture"])
            .env(LETHAL_CASE_ENV, name)
            .output()
            .expect("child test process starts");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "{name}: the child process died ({}); did the parser overflow its stack?\n{stderr}",
            output.status
        );
        // The harness prints its own `test ... ` prefix on the same line.
        let outcome = stdout
            .lines()
            .find_map(|l| l.split_once(LETHAL_OUTCOME_MARK).map(|(_, rest)| rest))
            .unwrap_or_else(|| panic!("{name}: the child printed no outcome\n{stdout}\n{stderr}"));
        assert!(
            outcome.contains("failed"),
            "{name}: expected the compile to be refused: {outcome}"
        );
        assert!(
            outcome.contains(DiagnosticCode::NestingLimitExceeded.as_str())
                && outcome.contains("before parsing"),
            "{name}: expected the pre-parse AE1056: {outcome}"
        );
        assert!(started.elapsed() < PROMPT, "{name}: took {:.2?}", started.elapsed());
    }
}

// ---------------------------------------------------------------------------
// Component inlining
// ---------------------------------------------------------------------------

#[test]
fn recursive_component_is_reported() {
    let out = compile(
        "loop.tsx",
        &screen("function Loop() { return <Box><Loop /></Box>; }", "", "<Loop />"),
    );
    out.assert_rejected(DiagnosticCode::RecursiveComponent, "Loop \u{2192} Loop").assert_prompt();
}

#[test]
fn mutually_recursive_components_name_the_cycle() {
    let out = compile(
        "mutual.tsx",
        &screen(
            "function A() { return <Box><B /></Box>; }\nfunction B() { return <Box><A /></Box>; }",
            "",
            "<A />",
        ),
    );
    out.assert_rejected(DiagnosticCode::RecursiveComponent, "A \u{2192} B \u{2192} A")
        .assert_prompt();
}

#[test]
fn component_inlining_depth_is_limited() {
    let out = compile("chain_50.tsx", &component_chain(50, "", ""));
    out.assert_compiled();
    assert!(out.dump().contains("leaf"), "{}", out.summary());

    let out = compile("chain_150.tsx", &component_chain(150, "", ""));
    out.assert_rejected(
        DiagnosticCode::NestingLimitExceeded,
        &format!("Components are inlined {} levels deep", MAX_ELEMENT_DEPTH + 1),
    )
    .assert_prompt();
}

#[test]
fn inlined_output_depth_is_limited() {
    // Each component adds two host elements around the next; no single file
    // nests deeply, only the inlined result does.
    let out = compile("wrapped_chain_60.tsx", &component_chain(60, "<Box><Box>", "</Box></Box>"));
    out.assert_rejected(
        DiagnosticCode::NestingLimitExceeded,
        &format!(
            "Elements are nested {} levels deep here once components are inlined",
            MAX_ELEMENT_DEPTH + 1
        ),
    )
    .assert_prompt();
}

// ---------------------------------------------------------------------------
// Prop and constant substitution
// ---------------------------------------------------------------------------

#[test]
fn self_rooted_prop_mapping_resolves_in_the_callers_namespace() {
    // `item` inside Row is bound to `item.data` written outside Row. Resolving
    // that expression against Row's own bindings again used to recurse
    // forever; it must resolve against the caller's, to `item.data.title`.
    let out = compile(
        "self_rooted.tsx",
        &screen(
            "function Row({ item }) { return <Text>{item.title}</Text>; }",
            "  const [items, setItems] = useState([]);",
            "<Box>{items.map(item => <Row item={item.data} />)}</Box>",
        ),
    );
    out.assert_compiled();
    let dump = out.dump();
    assert!(dump.contains("item.data.title"), "{}\n{dump}", out.summary());
}

#[test]
fn module_constant_cycle_is_reported_not_followed_forever() {
    let out = compile("cycle.tsx", &screen("const a = b.x;\nconst b = a.y;", "", &text_expr("a")));
    out.assert_rejected(
        DiagnosticCode::NestingLimitExceeded,
        "once props and constants are substituted",
    )
    .assert_prompt();
}

#[test]
fn exponential_substitution_is_cut_off() {
    // c40 expands to 2^41 leaves if the substitution runs to completion.
    let mut prelude = String::from("const x = 1;\nconst c0 = x + x;\n");
    for i in 1..=40 {
        prelude.push_str(&format!("const c{i} = c{prev} + c{prev};\n", prev = i - 1));
    }
    let out = compile("doubling.tsx", &screen(&prelude, "", &text_expr("c40")));
    out.assert_rejected(
        DiagnosticCode::NestingLimitExceeded,
        "once props and constants are substituted",
    )
    .assert_prompt();
}

/// `depth` body constants, each rendering the previous one twice, and the
/// screen rendering the last: `m{depth}` expands to 2^(depth+1) - 1 nodes.
fn doubling_markup(depth: usize) -> String {
    let mut body = String::from("  const m0 = <Text>leaf</Text>;\n");
    for i in 1..=depth {
        body.push_str(&format!(
            "  const m{i} = <Box>{{m{prev}}}{{m{prev}}}</Box>;\n",
            prev = i - 1
        ));
    }
    screen("", &body, &format!("<Box>{{m{depth}}}</Box>"))
}

/// A screen whose component body chains `depth` constants, each using the
/// previous one twice, read by `handlers` script handlers (a
/// `while` loop, which has no typed form, keeps each off the typed tier).
fn doubling_script(depth: usize, handlers: usize) -> String {
    let mut body = String::from("  const s0 = n + 1;\n");
    for i in 1..=depth {
        body.push_str(&format!("  const s{i} = s{prev} + s{prev};\n", prev = i - 1));
    }
    let buttons: String = (0..handlers)
        .map(|h| format!("<Button id=\"b{h}\" onTap={{() => {{ while (false) {{}} const x = s{depth}; setN(x); }}}}>go</Button>"))
        .collect();
    screen("", &body, &format!("<Box>{buttons}</Box>"))
}

#[test]
fn exponential_markup_substitution_is_cut_off() {
    // Markup bound to a constant is copied into the tree at every use, as
    // an expression is: sixteen doublings are 131,071 elements -- twice
    // the budget -- from seventeen short lines nesting eighteen deep, and
    // a component rendering the previous one twice doubles the same way.
    let out = compile("doubling_markup_16.tsx", &doubling_markup(16));
    out.assert_rejected(
        DiagnosticCode::NestingLimitExceeded,
        &format!("expands to more than {MAX_SUBSTITUTION_NODES} elements"),
    )
    .assert_prompt();

    // Ten doublings -- 2,047 elements -- are well inside it.
    let out = compile("doubling_markup_10.tsx", &doubling_markup(10));
    out.assert_compiled();
    assert_eq!(depth_of(out.screen().root()), 12, "{}", out.summary());
}

#[test]
fn exponential_script_substitution_is_cut_off() {
    // A prop or constant named in a script is replaced by its expression at
    // every use, so the chain of constants that doubles the tree above
    // doubles a handler the same way: sixteen doublings visit 6 * 2^16
    // nodes on the way to 65,536 copies of `n + 1`, six times the budget,
    // and the fold stops at the first node past it.
    let out = compile("doubling_script_16.tsx", &doubling_script(16, 1));
    out.assert_rejected(
        DiagnosticCode::NestingLimitExceeded,
        &format!("more than {MAX_SCRIPT_NODES} nodes"),
    )
    .assert_prompt();

    // Ten doublings are inside it, and the payload is the expanded sum:
    // 1,024 store reads of `n`.
    let out = compile("doubling_script_10.tsx", &doubling_script(10, 1));
    out.assert_compiled();
    assert_eq!(out.dump().matches("Aether.read(").count(), 1024, "{}", out.summary());

    // The budget is the screen's, not each script's: thirteen doublings
    // visit 6 * 2^13 - 2 = 49,150 nodes, inside it once and over it twice.
    let out = compile("doubling_script_13_once.tsx", &doubling_script(13, 1));
    out.assert_compiled();
    let out = compile("doubling_script_13_twice.tsx", &doubling_script(13, 2));
    out.assert_rejected(DiagnosticCode::NestingLimitExceeded, "this script crossed the limit")
        .assert_prompt();
}

// ---------------------------------------------------------------------------
// Constant folding
// ---------------------------------------------------------------------------

#[test]
fn date_folding_survives_absurd_components() {
    // Both folders used to do plain i64 arithmetic on the components, which
    // overflows -- a panic in debug builds -- on a year like 1e300.
    let out = compile(
        "dates.tsx",
        &screen(
            "",
            "",
            &format!(
                "<Box>{}{}{}</Box>",
                text_expr("new Date(1e300, 0)"),
                text_expr("Date.UTC(1e300, 0)"),
                text_expr("new Date(2024, 0, 15)")
            ),
        ),
    );
    out.assert_compiled();
    let dump = out.dump();
    // The representable date still folds to its epoch milliseconds ...
    assert!(dump.contains("1705276800000"), "{}\n{dump}", out.summary());
    // ... and the unrepresentable ones are left to the runtime `date` call.
    assert!(dump.contains("\"date\""), "{}\n{dump}", out.summary());
}

// ---------------------------------------------------------------------------
// Hostile text
// ---------------------------------------------------------------------------

#[test]
fn hostile_strings_are_survivable() {
    let out = compile(
        "escapes.tsx",
        &screen(
            "const helper = () => '</script><script>alert(1)</script>' + '\\u2028' + \"\\0\" + '\\u{1F600}';\n\
             export const WEIRD = 'a\\'b\"c\\\\d\\ne';",
            "",
            "<Box><Button onTap={() => setN(helper())}>x</Button><Text>{WEIRD}</Text></Box>",
        ),
    );
    out.assert_compiled();

    // Raw (unescaped) control and separator characters in the source itself.
    let out = compile(
        "raw_controls.tsx",
        &screen("", "", "<Text id=\"a\u{0}b\">{'x\u{2028}y\u{2029}z\u{0}'}</Text>"),
    );
    out.assert_compiled();

    let out = compile(
        "unicode_idents.tsx",
        &screen("const ñame = '日本語';", "", "<Text id=\"ünïcödé\">{ñame}</Text>"),
    );
    out.assert_compiled();

    let out = compile(
        "huge_string.tsx",
        &screen("", "", &text_expr(&format!("'{}'", "A".repeat(1_000_000)))),
    );
    out.assert_compiled().assert_prompt();
}

#[test]
fn anonymous_state_without_bindings_is_survivable() {
    let out =
        compile("anonymous_state.tsx", &screen("", "  useState(0); useState(1);", &text_expr("n")));
    out.assert_compiled();
}

#[test]
fn syntax_errors_are_diagnostics_not_crashes() {
    let out =
        compile("unclosed.tsx", "export default function App() { return <Box><Text>x</Box>; }");
    out.assert_rejected(DiagnosticCode::JsxSyntaxError, "");

    let out = compile("garbage.tsx", "\u{fffd}\u{0}{{{{<<<<<");
    assert!(out.bytes.is_none(), "{}", out.summary());

    let out = compile("empty.tsx", "");
    assert!(out.bytes.is_none(), "{}", out.summary());
}

// ---------------------------------------------------------------------------
// C ABI
// ---------------------------------------------------------------------------

#[test]
fn ffi_entry_points_reject_garbage_without_crashing() {
    let mut size = 0usize;
    unsafe {
        // Null pointers.
        assert!(aether_compiler::aether_transcode_tsx_to_protobuf(std::ptr::null(), &mut size)
            .is_null());
        let ok = CString::new("export default function App() { return <Box />; }").unwrap();
        assert!(aether_compiler::aether_transcode_tsx_to_protobuf(
            ok.as_ptr(),
            std::ptr::null_mut()
        )
        .is_null());
        assert!(aether_compiler::aether_transcode_tsx_file_to_protobuf(
            std::ptr::null(),
            std::ptr::null(),
            &mut size
        )
        .is_null());
        aether_compiler::aether_transcode_free_buffer(std::ptr::null_mut(), 0);
        aether_compiler::aether_transcode_free_string(std::ptr::null_mut());

        // Not UTF-8, not TSX, empty.
        let garbage = CString::new(vec![0xffu8, 0xfe, b'<', b'<', 0xc0, b'{', 0x80]).unwrap();
        assert!(aether_compiler::aether_transcode_tsx_to_protobuf(garbage.as_ptr(), &mut size)
            .is_null());
        let empty = CString::new("").unwrap();
        assert!(
            aether_compiler::aether_transcode_tsx_to_protobuf(empty.as_ptr(), &mut size).is_null()
        );

        // A file that does not exist.
        let missing = CString::new("/nonexistent/aether/route.tsx").unwrap();
        assert!(aether_compiler::aether_transcode_tsx_file_to_protobuf(
            missing.as_ptr(),
            std::ptr::null(),
            &mut size
        )
        .is_null());

        // Deep nesting through the C ABI: the limits apply on this path too.
        let deep = CString::new(screen("", "", &text_expr(&nested("(", ")", 2000, "n")))).unwrap();
        assert!(
            aether_compiler::aether_transcode_tsx_to_protobuf(deep.as_ptr(), &mut size).is_null()
        );

        // HTML path with garbage in every argument that is not the source.
        let route = CString::new("").unwrap();
        let mut html_size = 0usize;
        let html = aether_compiler::aether_transcode_tsx_to_html(
            garbage.as_ptr(),
            route.as_ptr(),
            route.as_ptr(),
            &mut html_size,
        );
        assert!(html.is_null());

        // Positive control: the same entry points still work on a valid screen.
        let bytes = aether_compiler::aether_transcode_tsx_to_protobuf(ok.as_ptr(), &mut size);
        assert!(!bytes.is_null() && size > 0);
        aether_compiler::aether_transcode_free_buffer(bytes, size);
        let route = CString::new("/").unwrap();
        let css = CString::new("/_aether/styles/aether.css").unwrap();
        let html = aether_compiler::aether_transcode_tsx_to_html(
            ok.as_ptr(),
            route.as_ptr(),
            css.as_ptr(),
            &mut html_size,
        );
        assert!(!html.is_null());
        assert!(!CStr::from_ptr(html).to_bytes().is_empty());
        aether_compiler::aether_transcode_free_string(html);
    }
}

/// The README's *Limits* row for the pre-scan quotes the `prescan::MAX_*`
/// constants; a changed constant fails here until the row says so too.
#[test]
fn the_readme_quotes_the_prescan_limits() {
    use aether_compiler::prescan::*;
    const README: &str = include_str!("../README.md");
    let row = README
        .lines()
        .find(|l| l.starts_with("| Nesting in the raw text, before the parse |"))
        .unwrap_or_else(|| panic!("README.md has the *Limits* row for the pre-scan"));
    for (label, value) in [
        ("brackets", MAX_BRACKET_DEPTH),
        ("JSX elements", MAX_JSX_DEPTH),
        ("`<` after a name", MAX_ANGLE_DEPTH),
        ("prefix-operator runs", MAX_PREFIX_RUN),
        ("`?` chains", MAX_CONDITIONAL_CHAIN),
        ("`=>` chains", MAX_ARROW_CHAIN),
        ("`=` chains", MAX_ASSIGNMENT_CHAIN),
        ("`**` chains", MAX_EXPONENT_CHAIN),
        ("`else` chains", MAX_ELSE_CHAIN),
        ("`if`/`for`/`while` chains", MAX_STATEMENT_CHAIN),
    ] {
        let quoted = format!("{label} {value}");
        assert!(row.contains(&quoted), "README *Limits* row should say `{quoted}`: {row}");
    }
}
