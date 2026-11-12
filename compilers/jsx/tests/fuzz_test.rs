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

//! Fuzzing (`REFACTOR_PLAN.md` item 6.7): the compiler as a process, fed
//! inputs it was never written for, held to two promises and nothing else:
//!
//! * it does not crash -- every run exits 0 (compiled) or 1 (refused),
//!   never by a panic (101), a signal, or a hang; and
//! * it is a function of its input (I1) -- run twice on the same bytes it
//!   writes the same bytes and says the same things.
//!
//! Three kinds of input, all from a seeded generator, so a failure is
//! reproducible from the case's name:
//!
//! 1. **Mutants** of every fixture under `testdata/fixtures/`: truncated,
//!    spliced, with the tokens the grammar turns on inserted at random
//!    (`{`, `</`, `${`, a BOM, a NUL, bytes that are not UTF-8). Each group
//!    is copied first, so a mutant's imports still resolve.
//! 2. **Grammar-guided screens**: bindings composed from the vocabulary
//!    table's own case sources (`vocab::all_cases`) under random operators,
//!    templates, callbacks and conditionals, over `useState` seeds, inside
//!    randomly nested elements with handlers.
//! 3. **Shaped inputs**: nesting past every limit, a ten-thousand-operator
//!    chain, a megabyte literal, brackets that never close, a file that
//!    imports itself, the empty file -- the shapes that find recursion and
//!    quadratic corners.
//!
//! What a case *should* compile to is not asked here; that is the goldens',
//! the conformance corpus's and the catalog's job. A failure names the case's
//! file, which stays under the test's temp dir.

mod support;

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use aether_compiler::expr::vocab;
use support::{all_fixtures, cli_path, crate_dir, scratch_dir, Fixture};

/// The generator's seed; change it and every case changes.
const SEED: u64 = 0x2026_0921_0607;
/// Byte-level mutants per fixture.
const MUTANTS_PER_FIXTURE: usize = 2;
/// Grammar-guided screens.
const GRAMMAR_CASES: usize = 120;
/// A run that has not finished by then is a hang.
const BUDGET: Duration = Duration::from_secs(30);

/// xorshift64*: small, deterministic, and no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

// ---------------------------------------------------------------------------
// Running the compiler.
// ---------------------------------------------------------------------------

/// One run of the CLI.
struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
    output: Option<Vec<u8>>,
    elapsed: Duration,
    timed_out: bool,
}

impl Run {
    /// stdout without the line that differs between two identical runs.
    fn stable_stdout(&self) -> String {
        self.stdout
            .lines()
            .filter(|l| !l.contains("Compile latency"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Runs the CLI on `input` with `profile`, killing it past `BUDGET`.
fn run(input: &Path, resolve_dir: &Path, profile: &str, out: &Path) -> Run {
    let _ = std::fs::remove_file(out);
    let started = Instant::now();
    let mut child = Command::new(cli_path())
        .arg("--input")
        .arg(input)
        .arg("--output")
        .arg(out)
        .arg("--profile")
        .arg(profile)
        .arg("--resolve-dir")
        .arg(resolve_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the CLI starts");
    let mut stdout_pipe = child.stdout.take().expect("stdout is piped");
    let mut stderr_pipe = child.stderr.take().expect("stderr is piped");
    let stdout_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut bytes);
        bytes
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut bytes);
        bytes
    });
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait().expect("the child can be polled") {
            break status;
        }
        if started.elapsed() > BUDGET {
            timed_out = true;
            let _ = child.kill();
            break child.wait().expect("the killed child can be reaped");
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let elapsed = started.elapsed();
    let stdout =
        String::from_utf8_lossy(&stdout_reader.join().expect("stdout reader")).into_owned();
    let stderr =
        String::from_utf8_lossy(&stderr_reader.join().expect("stderr reader")).into_owned();
    Run { code: status.code(), stdout, stderr, output: std::fs::read(out).ok(), elapsed, timed_out }
}

/// Why a run is unacceptable, if it is. Exit 0 is a compile, exit 1 a
/// refusal; anything else is a crash.
fn objection(run: &Run) -> Option<String> {
    if run.timed_out {
        return Some(format!("did not finish within {BUDGET:?}"));
    }
    match run.code {
        Some(0) | Some(1) => {}
        Some(code) => return Some(format!("exit code {code}")),
        None => return Some("killed by a signal".to_string()),
    }
    for mark in ["panicked at", "RUST_BACKTRACE", "stack overflow", "memory allocation of"] {
        if run.stderr.contains(mark) {
            return Some(format!("stderr says `{mark}`"));
        }
    }
    if run.code == Some(0) && run.output.as_ref().map_or(true, |b| b.is_empty()) {
        return Some("exit 0 but no output file".to_string());
    }
    None
}

/// How two runs of the same input differ, if they do.
fn difference(a: &Run, b: &Run) -> Option<String> {
    if a.code != b.code {
        return Some(format!("exit {:?} then {:?}", a.code, b.code));
    }
    if a.output != b.output {
        let (x, y) = (a.output.clone().unwrap_or_default(), b.output.clone().unwrap_or_default());
        return Some(format!(
            "output differs at byte {} ({} then {} bytes)",
            support::first_byte_difference(&x, &y),
            x.len(),
            y.len()
        ));
    }
    if a.stderr != b.stderr {
        return Some("diagnostics differ between runs".to_string());
    }
    if a.stable_stdout() != b.stable_stdout() {
        return Some("stdout differs between runs".to_string());
    }
    None
}

// ---------------------------------------------------------------------------
// The cases.
// ---------------------------------------------------------------------------

/// One input to try: its file, the root its imports resolve against, and
/// the profiles to run it under.
struct FuzzCase {
    name: String,
    input: PathBuf,
    resolve_dir: PathBuf,
    profiles: Vec<&'static str>,
}

/// The tokens the grammar turns on, plus bytes that are not UTF-8.
const INTERESTING: &[&[u8]] = &[
    b"{",
    b"}",
    b"(",
    b")",
    b"[",
    b"]",
    b"<",
    b">",
    b"</",
    b"/>",
    b"<>",
    b"</>",
    b"=>",
    b"${",
    b"`",
    b"\"",
    b"'",
    b";",
    b",",
    b".",
    b"?.",
    b"??",
    b"...",
    b"/*",
    b"*/",
    b"//",
    b"\n",
    b"\r",
    b"\t",
    b"\0",
    b"\xEF\xBB\xBF",
    b"\xF0\x9F\x98\x80",
    b"\xFF",
    b"\x80",
    b"\xC0\x80",
    b"useState(",
    b"return",
    b"import x from '../",
    b"<Text>",
    b"</Text>",
    b"{xs.map(x => ",
    b"1e999",
    b"0x",
    b"\\u{",
    b"NaN",
    b"export default ",
    b"function ",
    b"onTap={() => ",
    b"style={{",
    b"key=",
];

/// Applies one to three random edits to `bytes`.
fn mutate(rng: &mut Rng, bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    for _ in 0..1 + rng.below(3) {
        let len = out.len();
        match rng.below(6) {
            0 => out.truncate(rng.below(len + 1)),
            1 => {
                let start = rng.below(len + 1);
                let end = (start + 1 + rng.below(64)).min(len);
                out.drain(start..end);
            }
            2 => {
                let start = rng.below(len + 1);
                let end = (start + 1 + rng.below(64)).min(len);
                let piece = out[start..end].to_vec();
                let at = rng.below(out.len() + 1);
                out.splice(at..at, piece);
            }
            3 => {
                let token = *rng.pick(INTERESTING);
                let at = rng.below(len + 1);
                out.splice(at..at, token.iter().copied());
            }
            4 if len > 0 => {
                let at = rng.below(len);
                out[at] = *rng.pick(&[
                    b'{', b'}', b'<', b'>', b'(', b')', b'`', b'"', b'\'', 0, 0xFF, 0x80, b'\n',
                ]);
            }
            _ => {
                let (a, b) = (rng.below(len + 1), rng.below(len + 1));
                let (a, b) = (a.min(b), a.max(b));
                let mid = a + rng.below(b - a + 1);
                out[a..b].rotate_left(mid - a);
            }
        }
    }
    out
}

/// A copy of every fixture group under `dir/fixtures/`, so a mutant can sit
/// next to its original and import what it imports.
fn copy_fixture_groups(dir: &Path) -> PathBuf {
    let from = crate_dir().join("testdata/fixtures");
    let to = dir.join("fixtures");
    copy_tree(&from, &to);
    to
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("the copy's directory is creatable");
    for entry in std::fs::read_dir(from).expect("the fixture tree is listable").flatten() {
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if src.is_dir() {
            copy_tree(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).expect("a fixture file copies");
        }
    }
}

/// Mutants of every fixture, in the copied tree.
fn mutant_cases(rng: &mut Rng, dir: &Path) -> Vec<FuzzCase> {
    let original_root = crate_dir().join("testdata/fixtures");
    let copied_root = copy_fixture_groups(dir);
    let relocate = |p: &Path| -> PathBuf {
        copied_root
            .join(p.strip_prefix(&original_root).expect("a fixture lives under testdata/fixtures"))
    };
    let mut out = Vec::new();
    for fixture in all_fixtures() {
        let Fixture { label, path, root, text, .. } = fixture;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        for n in 0..MUTANTS_PER_FIXTURE {
            let bytes = mutate(rng, text.as_bytes());
            let input = relocate(&path).with_file_name(format!("{stem}.fuzz{n}.tsx"));
            std::fs::write(&input, &bytes).expect("a mutant is writable");
            out.push(FuzzCase {
                name: format!("mutant {label}#{n}"),
                input,
                resolve_dir: relocate(&root),
                profiles: vec!["strict"],
            });
        }
    }
    out
}

/// The identifier of a state key's setter: `a` -> `setA`.
fn setter(key: &str) -> String {
    let mut chars = key.chars();
    match chars.next() {
        Some(first) => format!("set{}{}", first.to_uppercase(), chars.as_str()),
        None => "set".to_string(),
    }
}

/// A screen whose bindings are the table's case sources under random
/// composition, over the union of the cases' states.
fn grammar_screen(rng: &mut Rng, cases: &[(&'static str, &'static vocab::Case)]) -> String {
    let mut state: BTreeMap<String, String> = BTreeMap::new();
    let mut sources = Vec::new();
    for _ in 0..1 + rng.below(4) {
        let (_, case) = rng.pick(cases);
        if let Ok(serde_json::Value::Object(map)) =
            serde_json::from_str::<serde_json::Value>(case.state)
        {
            for (k, v) in map {
                state.entry(k).or_insert_with(|| v.to_string());
            }
        }
        sources.push(case.source.to_string());
    }
    let keys: Vec<String> = state.keys().cloned().collect();
    let key = |rng: &mut Rng| -> String {
        if keys.is_empty() {
            "a".to_string()
        } else {
            rng.pick(&keys).clone()
        }
    };
    let atom = |rng: &mut Rng, sources: &[String]| -> String {
        if rng.chance(70) {
            rng.pick(sources).clone()
        } else {
            (*rng.pick(&[
                "1",
                "\"x\"",
                "true",
                "null",
                "0.5",
                "[1, 2]",
                "({ a: 1 })",
                "`t`",
                "-0",
                "1e21",
            ]))
            .to_string()
        }
    };
    let mut binding = |rng: &mut Rng| -> String {
        let (x, y, z) = (atom(rng, &sources), atom(rng, &sources), atom(rng, &sources));
        match rng.below(16) {
            0 => x,
            1 => format!("!({x})"),
            2 => format!("-({x})"),
            3 => format!("({x}) + ({y})"),
            4 => format!("({x}) === ({y})"),
            5 => format!("({x}) ? ({y}) : ({z})"),
            6 => format!("`${{{x}}}-${{{y}}}`"),
            7 => format!("[{x}, {y}].length"),
            8 => format!("String({x})"),
            9 => format!("Math.max({x}, {y})"),
            10 => format!("({x}) ?? ({y})"),
            11 => format!("[{x}, {y}].map(x => ({z}))"),
            12 => format!("[{x}, {y}].filter(x => ({z}))"),
            13 => format!("[{x}, {y}].reduce((acc, x) => acc + ({z}), 0)"),
            14 => format!("({x}) && ({y}) || ({z})"),
            _ => format!("({x}).toString().length > ({y})"),
        }
    };
    let mut hooks = String::new();
    for (k, v) in &state {
        hooks.push_str(&format!("  const [{k}, {}] = useState({v});\n", setter(k)));
    }
    if rng.chance(30) {
        hooks.push_str("  useEffect(() => { console.log('mounted'); }, []);\n");
    }
    let mut counter = 0usize;
    fn element(
        rng: &mut Rng,
        depth: usize,
        counter: &mut usize,
        binding: &mut dyn FnMut(&mut Rng) -> String,
        key: &dyn Fn(&mut Rng) -> String,
        indent: &str,
    ) -> String {
        *counter += 1;
        let id = *counter;
        let inner = format!("{indent}  ");
        match rng.below(if depth < 4 { 8 } else { 5 }) {
            0 => format!("{indent}<Text id=\"t{id}\">{{{}}}</Text>\n", binding(rng)),
            1 => {
                let k = key(rng);
                format!(
                    "{indent}<Button id=\"b{id}\" onTap={{() => {}({k} + 1)}}>go {{{}}}</Button>\n",
                    setter(&k),
                    binding(rng)
                )
            }
            2 => format!("{indent}{{({}) && <Text id=\"c{id}\">yes</Text>}}\n", binding(rng)),
            3 => format!(
                "{indent}{{[{}, {}].map((x, i) => <Text key={{i}} id=\"m{id}\">{{x}}</Text>)}}\n",
                binding(rng),
                binding(rng)
            ),
            4 => format!("{indent}<Text id=\"s{id}\" style={{{{ color: '#336699', padding: {} }}}}>{{{}}}</Text>\n", rng.below(40), binding(rng)),
            _ => {
                let mut children = String::new();
                for _ in 0..1 + rng.below(3) {
                    children.push_str(&element(rng, depth + 1, counter, binding, key, &inner));
                }
                let tag = *rng.pick(&["Box", "Box", "View", "Row", "Column", "Stack", "ScrollView"]);
                format!("{indent}<{tag} id=\"n{id}\">\n{children}{indent}</{tag}>\n")
            }
        }
    }
    let body = element(rng, 0, &mut counter, &mut binding, &key, "      ");
    format!("export default function App() {{\n{hooks}  return (\n    <Box id=\"root\">\n{body}    </Box>\n  );\n}}\n")
}

/// The grammar-guided screens.
fn grammar_cases(rng: &mut Rng, dir: &Path) -> Vec<FuzzCase> {
    let cases = vocab::all_cases();
    assert!(cases.len() > 100, "the vocabulary table has collapsed");
    let root = dir.join("grammar");
    std::fs::create_dir_all(&root).expect("the grammar directory is creatable");
    (0..GRAMMAR_CASES)
        .map(|n| {
            let input = root.join(format!("g{n:03}.tsx"));
            std::fs::write(&input, grammar_screen(rng, &cases)).expect("a screen is writable");
            let profiles =
                if n % 3 == 0 { vec!["strict", "permissive", "parity"] } else { vec!["strict"] };
            FuzzCase {
                name: format!("grammar g{n:03}"),
                input,
                resolve_dir: root.clone(),
                profiles,
            }
        })
        .collect()
}

/// A screen around one binding expression.
fn screen(binding: &str) -> String {
    format!(
        "export default function App() {{\n  const [a, setA] = useState(1);\n  const [xs, setXs] = useState([1, 2, 3]);\n  return (\n    <Box id=\"root\">\n      <Text id=\"t\">{{{binding}}}</Text>\n    </Box>\n  );\n}}\n"
    )
}

/// The shaped inputs: each a name and its bytes.
fn shaped_inputs() -> Vec<(&'static str, Vec<u8>)> {
    let nest = |open: &str, close: &str, n: usize, core: &str| {
        format!("{}{core}{}", open.repeat(n), close.repeat(n))
    };
    let mut out: Vec<(&'static str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("whitespace", b"  \n\t\r\n".to_vec()),
        ("bom_only", "\u{FEFF}".as_bytes().to_vec()),
        ("export_default_only", b"export default".to_vec()),
        ("parens_300_deep", screen(&nest("(", ")", 300, "a")).into_bytes()),
        ("parens_5000_deep", screen(&nest("(", ")", 5000, "a")).into_bytes()),
        ("arrays_2000_deep", screen(&nest("[", "]", 2000, "a")).into_bytes()),
        ("objects_1000_deep", screen(&nest("({ k: ", " })", 1000, "a")).into_bytes()),
        ("plus_chain_10000", screen(&vec!["a"; 10_000].join(" + ")).into_bytes()),
        ("and_chain_10000", screen(&vec!["a"; 10_000].join(" && ")).into_bytes()),
        ("ternary_chain_2000", screen(&format!("{}a{}", "a ? ".repeat(2000), " : a".repeat(2000))).into_bytes()),
        ("map_50_deep", screen(&format!("xs{}", ".map(x => x".repeat(50) + &")".repeat(50))).into_bytes()),
        ("member_chain_5000", screen(&format!("a{}", ".b".repeat(5000))).into_bytes()),
        ("optional_chain_5000", screen(&format!("a{}", "?.b".repeat(5000))).into_bytes()),
        ("call_chain_2000", screen(&format!("a{}", ".trim()".repeat(2000))).into_bytes()),
        ("template_5000_parts", screen(&format!("`{}`", "${a}".repeat(5000))).into_bytes()),
        ("identifier_100kb", screen(&"a".repeat(100_000)).into_bytes()),
        ("string_1mb", screen(&format!("\"{}\"", "x".repeat(1 << 20))).into_bytes()),
        ("number_edges", screen("[1e999, -0, 0.1e-400, 1_000_000, 0b1012, 08, .5., 1n, Infinity, 0x, 1e, NaN]").into_bytes()),
        ("unbalanced_open_braces", format!("export default function App() {{ return (<Box>{}", "{".repeat(1000)).into_bytes()),
        ("unbalanced_close_braces", format!("export default function App() {{ return (<Box></Box>); }}{}", "}".repeat(1000)).into_bytes()),
        ("unclosed_element", b"export default function App() { return (<Box><Text>x".to_vec()),
        ("stray_closers", format!("export default function App() {{ return (<Box>{}</Box>); }}", "</Box>".repeat(100)).into_bytes()),
        ("elements_3000_deep", format!(
            "export default function App() {{ return ({}x{}); }}",
            "<Box>".repeat(3000),
            "</Box>".repeat(3000)
        ).into_bytes()),
        ("children_20000", format!(
            "export default function App() {{ return (<Box>{}</Box>); }}",
            "<Text>x</Text>".repeat(20_000)
        ).into_bytes()),
        ("attributes_5000", format!(
            "export default function App() {{ return (<Box {}/>); }}",
            (0..5000).map(|i| format!("a{i}=\"v\"")).collect::<Vec<_>>().join(" ")
        ).into_bytes()),
        ("use_state_1000", format!(
            "export default function App() {{\n{}  return (<Box id=\"r\"><Text>{{s0}}</Text></Box>);\n}}",
            (0..1000).map(|i| format!("  const [s{i}, setS{i}] = useState({i});\n")).collect::<String>()
        ).into_bytes()),
        ("use_state_shapes", b"export default function App() {\n  const [a] = useState();\n  const [b, setB] = useState(undefined);\n  const [c, setC] = useState(() => 1);\n  const [d, setD] = useState(new Date());\n  const [e, setE] = useState(Symbol());\n  const [f, setF] = useState(1n);\n  const [g, setG] = useState(a ?? b);\n  const [[h], setH] = useState([1]);\n  return (<Box><Text>{a}{b}{c}{d}{e}{f}{g}{h}</Text></Box>);\n}\n".to_vec()),
        ("imports_itself", b"import Self from './imports_itself.tsx';\nexport default function App() { return (<Box><Self /></Box>); }\n".to_vec()),
        ("imports_outside", b"import X from '../../../../../../etc/passwd';\nimport Y from 'https://example.com/x.tsx';\nimport Z from '';\nimport * as W from './';\nexport default function App() { return (<Box><X /><Y /><Z /></Box>); }\n".to_vec()),
        ("recursive_component", b"function A() { return (<Box><A /></Box>); }\nexport default function App() { return (<A />); }\n".to_vec()),
        ("mutually_recursive_components", b"function A() { return (<B />); }\nfunction B() { return (<A />); }\nexport default function App() { return (<A />); }\n".to_vec()),
        ("unicode_identifiers", "export default function App() {\n  const [caf\u{e9}, setCaf\u{e9}] = useState(1);\n  const [\u{5909}\u{6570}, set\u{5909}\u{6570}] = useState('\u{2028}\u{2029}');\n  const [a\u{200d}b, setAb] = useState(0);\n  return (<Box id=\"r\"><Text id=\"t\">{caf\u{e9} + \u{5909}\u{6570}}\u{202e}reversed\u{202c}{'\\u{1F600}'}</Text></Box>);\n}\n".as_bytes().to_vec()),
        ("comments_everywhere", b"/* a */ export /* b */ default /* c */ function /* d */ App /* e */ ( /* f */ ) /* g */ {\n  const /* h */ [ /* i */ a /* j */ , /* k */ setA /* l */ ] = useState( /* m */ 1 /* n */ );\n  return ( // o\n    <Box /* p */ id=\"r\" /* q */>{/* r */}<Text id=\"t\">{ /* s */ a /* t */ }</Text>{/* u */}</Box>\n  ); /* v */\n} // w\n".to_vec()),
        ("handler_shapes", b"export default function App() {\n  const [a, setA] = useState(0);\n  return (<Box>\n    <Button onTap={setA}>1</Button>\n    <Button onTap={() => setA}>2</Button>\n    <Button onTap={() => { setA(a + 1); setA(a + 2); return a; }}>3</Button>\n    <Button onTap={async () => setA(await a)}>4</Button>\n    <Button onTap={function () { setA(this); }}>5</Button>\n    <Button onTap={() => setA(a => a + 1)}>6</Button>\n    <Button onTap={() => setA(...[1])}>7</Button>\n    <Button onTap={() => (setA(1), setA(2))}>8</Button>\n    <Button onTap={\"setA(1)\"}>9</Button>\n    <Button onTap={() => eval('1')}>10</Button>\n  </Box>);\n}\n".to_vec()),
        ("regex_shapes", screen("[/a/.test(a), /[/.test(a), /(?<n>a)\\k<n>/u.test(a), /a{99999}/.test(a), /(a+)+$/.test(a), new RegExp(a).test(a)]").into_bytes()),
        ("date_shapes", screen("[new Date(a).getUTCFullYear(), new Date(1e21).getUTCMonth(), Date.UTC(275760, 8, 13, 0, 0, 0, 1), new Date(NaN).toISOString(), Date.parse(a)]").into_bytes()),
    ];
    // Every element name the lowering knows, wrapped around itself.
    let tags = [
        "Box",
        "Text",
        "Button",
        "Input",
        "Image",
        "Link",
        "View",
        "ScrollView",
        "List",
        "Row",
        "Column",
        "Stack",
        "div",
        "span",
        "p",
        "template",
        "slot",
        "select",
        "option",
        "table",
        "tr",
        "td",
        "th",
        "a",
        "img",
        "input",
        "button",
        "textarea",
        "form",
        "label",
        "svg",
        "path",
        "video",
        "canvas",
        "iframe",
        "script",
        "style",
    ];
    let mut soup = String::from("export default function App() {\n  const [a, setA] = useState(1);\n  return (<Box id=\"r\">\n");
    for (i, tag) in tags.iter().enumerate() {
        soup.push_str(&format!("    <{tag} id=\"e{i}\" value={{a}} onChange={{() => setA(a)}} onTap={{() => setA(a)}} key={{a}} className=\"c\" style={{{{ display: 'flex' }}}}>{{a}}<{tag} /></{tag}>\n"));
    }
    soup.push_str("  </Box>);\n}\n");
    out.push(("element_soup", soup.into_bytes()));
    out
}

/// The shaped inputs, as files.
fn shaped_cases(dir: &Path) -> Vec<FuzzCase> {
    let root = dir.join("shaped");
    std::fs::create_dir_all(&root).expect("the shaped directory is creatable");
    shaped_inputs()
        .into_iter()
        .map(|(name, bytes)| {
            let input = root.join(format!("{name}.tsx"));
            std::fs::write(&input, bytes).expect("a shaped input is writable");
            FuzzCase {
                name: format!("shaped {name}"),
                input,
                resolve_dir: root.clone(),
                profiles: vec!["strict"],
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// The test.
// ---------------------------------------------------------------------------

#[test]
fn the_compiler_neither_crashes_nor_wavers_on_hostile_input() {
    let dir = scratch_dir("fuzz");
    let mut rng = Rng(SEED);
    let mut cases = mutant_cases(&mut rng, &dir);
    cases.extend(grammar_cases(&mut rng, &dir));
    cases.extend(shaped_cases(&dir));
    assert!(cases.len() > 250, "only {} fuzz cases", cases.len());

    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).expect("the output directory is creatable");
    let mut problems = Vec::new();
    let (mut runs, mut compiled, mut refused) = (0usize, 0usize, 0usize);
    let mut slowest: (Duration, String) = (Duration::ZERO, String::new());
    for (n, case) in cases.iter().enumerate() {
        for profile in &case.profiles {
            // One output path for both runs: the CLI names it on stdout, and
            // `run` keeps the bytes, so the second run may overwrite it.
            let out = out_dir.join(format!("{n}.{profile}.pb"));
            let first = run(&case.input, &case.resolve_dir, profile, &out);
            let second = run(&case.input, &case.resolve_dir, profile, &out);
            runs += 2;
            for r in [&first, &second] {
                if r.elapsed > slowest.0 {
                    slowest = (r.elapsed, format!("{} ({profile})", case.name));
                }
            }
            match first.code {
                Some(0) => compiled += 1,
                Some(1) => refused += 1,
                _ => {}
            }
            if let Some(why) = objection(&first).or_else(|| objection(&second)) {
                problems.push(format!(
                    "{} under {profile}: {why}\n  input: {}\n  stderr: {}",
                    case.name,
                    case.input.display(),
                    first.stderr.lines().take(6).collect::<Vec<_>>().join("\n          ")
                ));
                continue;
            }
            if let Some(why) = difference(&first, &second) {
                problems.push(format!(
                    "{} under {profile}: not a function of its input -- {why}\n  input: {}",
                    case.name,
                    case.input.display()
                ));
            }
        }
    }
    eprintln!(
        "fuzz: {} cases, {runs} runs, {compiled} compiled, {refused} refused; slowest {:?} ({})",
        cases.len(),
        slowest.0,
        slowest.1
    );
    assert!(
        problems.is_empty(),
        "{} problem(s) over {} fuzz cases:\n{}",
        problems.len(),
        cases.len(),
        problems.join("\n")
    );
    // Something must have compiled, or the generator is producing only junk.
    assert!(
        compiled >= 10,
        "only {compiled} of {} cases compiled; the generator has drifted",
        cases.len()
    );
}

/// The generator is deterministic: the same seed writes the same bytes.
#[test]
fn the_generator_is_deterministic() {
    let cases = vocab::all_cases();
    let a: Vec<String> = {
        let mut rng = Rng(SEED);
        (0..8).map(|_| grammar_screen(&mut rng, &cases)).collect()
    };
    let b: Vec<String> = {
        let mut rng = Rng(SEED);
        (0..8).map(|_| grammar_screen(&mut rng, &cases)).collect()
    };
    assert_eq!(a, b);
    let mut rng = Rng(SEED);
    let x = mutate(&mut rng, b"export default function App() { return (<Box/>); }");
    let mut rng = Rng(SEED);
    let y = mutate(&mut rng, b"export default function App() { return (<Box/>); }");
    assert_eq!(x, y);
}
