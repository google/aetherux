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

//! Statements at the top level of a module that declare nothing
//! (`lower/top_level.rs`): they run when the script module loads, in the
//! order JavaScript evaluates modules, or are reported (AE1113).

#![cfg(test)]

use super::hooks::StrictScriptVm;
use super::*;
use aether_web_ssr::ProtoParse as _;
use serde_json::json;

struct Compiled {
    pb: Vec<u8>,
    diags: Vec<AetherDiagnostic>,
}

impl Compiled {
    fn codes(&self, code: &str) -> usize {
        self.diags.iter().filter(|d| d.code == code).count()
    }

    fn screen(&self) -> aether_web_ssr::UIScreen {
        aether_web_ssr::UIScreen::parse(&self.pb).expect("parse pb")
    }

    fn module(&self) -> String {
        self.screen().script_module().to_str().unwrap().to_owned()
    }

    /// Runs the script module and then the handler of the root's `idx`th child.
    fn tap(&self, idx: usize) -> StrictScriptVm {
        let screen = self.screen();
        let payload = screen
            .root()
            .children()
            .get(idx)
            .and_then(|c| c.actions().get(0).map(|a| a.script_payload().to_string()))
            .unwrap_or_else(|| panic!("no action on child {idx}"));
        let mut vm = StrictScriptVm::from_screen(&screen);
        vm.run_handler(&payload);
        vm
    }
}

fn compile_with(files: &[(&str, &str)], libraries: &[&str], scripting: bool) -> Compiled {
    let page = files.iter().find(|(p, _)| *p == "/app/index.tsx").expect("page").1;
    let map: HashMap<PathBuf, String> =
        files.iter().map(|(p, t)| (PathBuf::from(p), (*t).to_owned())).collect();
    let libraries: Vec<String> = libraries.iter().map(|s| (*s).to_owned()).collect();
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting,
        trust: Trust::Trusted,
        resolve_dir: Some(Path::new("/app")),
        initial_state: None,
        component_libraries: &libraries,
    };
    let mut sink = DiagnosticSink::new();
    let pb = compile(
        Source::Text { text: page, path: Path::new("/app/index.tsx") },
        &MemoryFileResolver::new(map),
        &opts,
        &mut sink,
    )
    .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    Compiled { pb, diags: sink.diagnostics().to_vec() }
}

fn compile_files(files: &[(&str, &str)]) -> Compiled {
    compile_with(files, &[], true)
}

const TAP_PAGE_TAIL: &str = r#"
    export default function App() {
        const [out, setOut] = useState("");
        return (
            <VStack>
                <Button onClick={() => { while (false) {} setOut(read()); }}>Go</Button>
                <Text>{out}</Text>
            </VStack>
        );
    }
"#;

#[test]
fn route_and_imported_statements_run_in_evaluation_order() {
    let page = format!(
        r#"
        import {{ registry }} from "./registry";
        import "./setup";
        registry.log.push("route");
        const seen = registry.log.join(",");
        registry.log.push("late");
        function read() {{ return seen + "|" + registry.log.join(",") + "|" + registry.foo(); }}
        {TAP_PAGE_TAIL}"#
    );
    let c = compile_files(&[
        ("/app/index.tsx", &page),
        (
            "/app/registry.ts",
            r#"export const registry: any = { log: [] };
               Object.assign(registry, { foo: () => "FOO" });
               registry.log.push("registry");"#,
        ),
        (
            "/app/setup.ts",
            r#"import { registry } from "./registry";
               const label = "setup";
               for (const n of [1, 2]) { registry.log.push(label + n); }
               if (registry.log.length > 2) { registry.log.push("if"); }"#,
        ),
    ]);
    assert_eq!(c.codes("AE1113"), 0, "{:?}", c.diags);
    let mut vm = c.tap(0);
    assert_eq!(
        vm.read_json("Aether.read('out')"),
        json!("registry,setup1,setup2,if,route|registry,setup1,setup2,if,route,late|FOO")
    );
}

#[test]
fn colliding_names_and_mutable_bindings_reach_their_own_module() {
    let page = format!(
        r#"
        import {{ value }} from "./other";
        let count = 100;
        count += 1;
        function read() {{ return count + "/" + value(); }}
        {TAP_PAGE_TAIL}"#
    );
    let c = compile_files(&[
        ("/app/index.tsx", &page),
        ("/app/other.ts", "let count = 1;\ncount++;\nexport function value() { return count; }"),
    ]);
    let mut vm = c.tap(0);
    assert_eq!(vm.read_json("Aether.read('out')"), json!("101/2"));
}

#[test]
fn a_statement_that_throws_does_not_take_the_screen_down() {
    let page = format!(
        r#"
        const state = {{ ready: "no" }};
        notDefinedOnThisClient.start();
        state.ready = "yes";
        function read() {{ return state.ready; }}
        {TAP_PAGE_TAIL}"#
    );
    let c = compile_files(&[("/app/index.tsx", &page)]);
    let mut vm = c.tap(0);
    assert_eq!(vm.read_json("Aether.read('out')"), json!("yes"));
}

/// What the script module derives for the screen's bindings, by key.
fn derived_values(c: &Compiled) -> Vec<serde_json::Value> {
    let screen = c.screen();
    let mut keys: Vec<String> = screen
        .initial_state()
        .iter()
        .map(|(k, _)| k.to_string())
        .filter(|k| k.starts_with("__ae_derived_"))
        .collect();
    keys.sort();
    let mut vm = StrictScriptVm::from_screen(&screen);
    keys.iter().map(|k| vm.read_json(&format!("Aether.read('{k}')"))).collect()
}

fn html_of(c: &Compiled) -> String {
    ssr_artifacts(&c.pb, "/x").shell_root_html
}

#[test]
fn a_constant_changed_by_a_statement_shows_its_changed_value() {
    let c = compile_files(&[(
        "/app/index.tsx",
        r#"
        const LABELS: any = { title: "before" };
        LABELS.title = "after";
        const FIXED = { title: "fixed" };
        export default function App() {
            return (<VStack><Text>{LABELS.title}</Text><Text>{FIXED.title}</Text></VStack>);
        }"#,
    )]);
    let html = html_of(&c);
    assert!(!html.contains("before"), "{html}");
    assert!(html.contains("fixed"), "{html}");
    assert_eq!(derived_values(&c), vec![json!({ "title": "after" })]);
    assert_eq!(c.diags.len(), 0, "{:?}", c.diags);
}

/// Mounts the screen: loads the module, then renders with what it wrote.
fn mounted_html(c: &Compiled) -> String {
    let screen = c.screen();
    let mut vm = StrictScriptVm::from_screen(&screen);
    let mut state = serde_json::Map::new();
    for (key, _) in screen.initial_state().iter() {
        let key = key.to_string();
        let value = vm.read_json(&format!("Aether.read({}) ?? null", json!(key)));
        state.insert(key, value);
    }
    let registry =
        aether_web_ssr::AtomicStyleRegistry::new(aether_web_ssr::CompilationMode::Production)
            .freeze();
    aether_web_ssr::transcode_protobuf_direct_single_pass(
        &c.pb,
        "/x",
        "/_aether/styles/aether.css",
        "testhash",
        &serde_json::Value::Object(state).to_string(),
        false,
        &registry,
    )
    .expect("SSR transcode failed")
    .shell_root_html
    .split("<!--")
    .map(|part| part.split_once("-->").map_or(part, |(_, text)| text))
    .collect()
}

#[test]
fn a_changed_constant_reads_right_wherever_a_binding_uses_it() {
    let c = compile_files(&[(
        "/app/index.tsx",
        r#"
        const C: any = { n: 1, m: { a: "before" }, list: [1, 2], size: 11 };
        C.n = 2; C.m.a = "after"; C.list.push(3); C.size = 33;
        let base = 100;
        if (C.n === 2) { base = 200; }
        function shout() { return C.m.a + "?"; }
        function Tag({ label }: any) { return <Text>{"tag-" + label}</Text>; }
        export default function App() {
            const deep = C.m;
            const { a } = C.m;
            const [seed, setSeed] = useState(C.m.a);
            return (
                <VStack>
                    <Text>{"direct-" + C.m.a}</Text>
                    <Text>{"alias-" + deep.a}</Text>
                    <Text>{"destructured-" + a}</Text>
                    <Text>{"helper-" + shout()}</Text>
                    <Tag label={C.m.a} />
                    {C.m.a === "after" ? <Text>shown</Text> : <Text>hidden</Text>}
                    {C.list.map((x: number, i: number) => <Text key={i}>{"row-" + (x + C.n)}</Text>)}
                    <Text style={{ fontSize: C.size }}>sized</Text>
                    <Text>{"base-" + base}</Text>
                    <Text>{"seed-" + seed}</Text>
                </VStack>
            );
        }"#,
    )]);
    assert_eq!(c.diags.len(), 0, "{:?}", c.diags);
    let screen = c.screen();
    let mut vm = StrictScriptVm::from_screen(&screen);
    assert_eq!(vm.read_json("Aether.read('seed')"), json!("after"));
    let html = mounted_html(&c);
    assert!(!html.contains("before"), "{html}");
    for text in [
        "direct-after",
        "alias-after",
        "destructured-after",
        "helper-after?",
        "tag-after",
        "shown",
        "row-3",
        "row-4",
        "row-5",
        "33px",
        "base-200",
        "seed-after",
    ] {
        assert!(html.contains(text), "{text} is missing: {html}");
    }
}

#[test]
fn every_way_a_statement_changes_a_constant_is_seen() {
    for change in [
        "ITEMS[0].label = 'after';",
        "ITEMS.splice(0, 1, { label: 'after' });",
        "Object.assign(ITEMS[0], { label: 'after' });",
        "for (const it of ITEMS) { it.label = 'after'; }",
        "ITEMS.forEach((it) => { it.label = 'after'; });",
        "{ const first = ITEMS[0]; first.label = 'after'; }",
        "[ITEMS[0].label] = ['after'];",
        "for (var i = 0; i < ITEMS.length; i++) { ITEMS[i].label = 'after'; }",
    ] {
        let page = format!(
            "import {{ ITEMS }} from './items';\n{change}\nexport default function App() {{ return <Text>{{ITEMS[0].label}}</Text>; }}"
        );
        let c = compile_files(&[
            ("/app/index.tsx", &page),
            ("/app/items.ts", "export const ITEMS: any[] = [{ label: 'before' }];"),
        ]);
        assert!(!html_of(&c).contains("before"), "{change}");
        assert_eq!(
            derived_values(&c),
            vec![json!([{ "label": "after" }])],
            "{change}: {:?}",
            c.diags
        );
    }
}

#[test]
fn reading_a_constant_in_a_statement_leaves_it_folded() {
    let c = compile_files(&[(
        "/app/index.tsx",
        r#"
        const TITLE = "Hello title";
        const TABS = [{ id: "a", view: <Text>Alpha</Text> }, { id: "b", view: <Text>Beta</Text> }];
        const SIZES = { big: 24 };
        console.log(TITLE, TABS.length, SIZES);
        export default function App() {
            return (<VStack><Text style={{ fontSize: SIZES.big }}>{TITLE}</Text>{TABS.map((t) => <Box key={t.id}>{t.view}</Box>)}</VStack>);
        }"#,
    )]);
    let html = html_of(&c);
    for text in ["Hello title", "Alpha", "Beta", "24px"] {
        assert!(html.contains(text), "{text}: {html}");
    }
    assert_eq!(derived_values(&c).len(), 0);
}

#[test]
fn changed_rows_with_functions_are_left_as_written_and_reported() {
    let list = r#"[{ label: "Zed", go: () => 1 }, { label: "Abe", go: () => 2 }]"#;
    let named = r#"[{ label: "Zed", go: go1 }, { label: "Abe", go: go1 }]"#;
    let table = r#"{ z: { label: "Zed", go: go1 }, a: { label: "Abe", go: () => 2 } }"#;
    for (init, change, rows) in [
        (list, "MENU.reverse();", "MENU"),
        (list, "MENU.push({ label: 'New', go: () => 3 });", "MENU"),
        (named, "MENU.reverse();", "MENU"),
        (list, "MENU.push(extra);", "MENU"),
        ("[extra, extra2]", "MENU.reverse();", "MENU"),
        (table, "MENU.n = { label: 'New', go: go1 };", "Object.values(MENU)"),
    ] {
        let page = format!(
            r#"
            function go1() {{ while (false) {{}} return 1; }}
            const extra = {{ label: "Zed", go: go1 }};
            const extra2 = {{ label: "Abe", go: () => 2 }};
            const MENU: any = {init};
            {change}
            export default function App() {{
                const [v, setV] = useState(0);
                return <VStack>{{{rows}.map((m: any) => <Button key={{m.label}} onClick={{() => setV(m.go())}}>{{m.label}}</Button>)}}</VStack>;
            }}"#
        );
        let c = compile_files(&[("/app/index.tsx", &page)]);
        assert_eq!(c.codes("AE1113"), 1, "{change}: {:?}", c.diags);
        let html = html_of(&c);
        assert!(html.contains("Zed") && html.contains("Abe"), "{change}: {html}");
    }
}

#[test]
fn a_table_a_statement_reads_goes_back_after_what_it_names() {
    let page = format!(
        r#"
        const go1 = () => {{ while (false) {{}} return "went"; }};
        const size = {{ w: 10 }};
        const MAP: any = {{ a: go1 }};
        const TABS = [{{ id: "a", dim: size, view: <Text>Alpha</Text> }}];
        const seen: any = {{}};
        console.log(MAP);
        seen.width = TABS[0].dim.w;
        function read() {{ return go1() + seen.width; }}
        {TAP_PAGE_TAIL}"#
    );
    let c = compile_files(&[("/app/index.tsx", &page)]);
    let mut vm = c.tap(0);
    assert_eq!(vm.read_json("Aether.read('out')"), json!("went10"));
}

#[test]
fn registries_and_listener_lists_still_run() {
    let page = format!(
        r#"
        function named() {{ return "named"; }}
        const registry: any = {{ log: [], own: () => "own" }};
        const listeners: any[] = [];
        Object.assign(registry, {{ foo: () => "foo", bar: named }});
        registry.log.push("x");
        listeners.push(() => "heard");
        listeners.push(named);
        function read() {{
            return [registry.own(), registry.foo(), registry.bar(), registry.log.length, ...listeners.map((l) => l())].join();
        }}
        {TAP_PAGE_TAIL}"#
    );
    let c = compile_files(&[("/app/index.tsx", &page)]);
    assert_eq!(c.codes("AE1113"), 0, "{:?}", c.diags);
    let mut vm = c.tap(0);
    assert_eq!(vm.read_json("Aether.read('out')"), json!("own,foo,named,1,heard,named"));
}

#[test]
fn a_new_that_is_not_stored_leaves_data() {
    let c = compile_files(&[(
        "/app/index.tsx",
        "const C: any = { n: 1 };\nC.year = new Date(0).getUTCFullYear();\nexport default function App() { const [xs] = useState([1, 2]); return <VStack>{xs.map((x) => <Text key={x}>{x + C.year}</Text>)}</VStack>; }",
    )]);
    assert_eq!(c.diags.len(), 0, "{:?}", c.diags);
    assert_eq!(derived_values(&c), vec![json!({ "n": 1, "year": 1970 })]);
}

#[test]
fn a_changed_constant_state_cannot_hold_is_read_in_the_module() {
    for change in [
        "C.self = C;",
        "C.when = new Date(0);",
        "C.on = () => 1;",
        "C.child = { parent: C };",
        "Object.assign(C, { fmt: (x) => x });",
        "C.other = 5; C.self = C;",
    ] {
        let page = format!(
            "const C: any = {{ n: 1 }};\nC.n = 2;\n{change}\nexport default function App() {{ return <Text>{{C.n}}</Text>; }}"
        );
        let c = compile_files(&[("/app/index.tsx", &page)]);
        assert_eq!(c.diags.len(), 0, "{change}: {:?}", c.diags);
        assert_eq!(derived_values(&c), vec![json!(2)], "{change}: {}", c.module());
    }
    // A callback is not stored, so the list stays data.
    let c = compile_files(&[(
        "/app/index.tsx",
        "const L = [3, 1, 2];\nL.sort((a, b) => a - b);\nexport default function App() { return <Text>{L.length}</Text>; }",
    )]);
    assert_eq!(derived_values(&c), vec![json!([1, 2, 3])]);
}

#[test]
fn a_changed_constant_that_holds_markup_is_reported() {
    let c = compile_files(&[(
        "/app/index.tsx",
        r#"
        const TABS: any[] = [{ id: "a", view: <Text>Alpha</Text> }];
        TABS.reverse();
        export default function App() { return <VStack>{TABS.map((t) => <Box key={t.id}>{t.view}</Box>)}</VStack>; }"#,
    )]);
    assert_eq!(c.codes("AE1113"), 1, "{:?}", c.diags);
    assert!(html_of(&c).contains("Alpha"));
}

#[test]
fn a_declaration_a_statement_reads_may_throw_too() {
    let page = format!(
        r#"
        import "./channel";
        const missing = notDefinedOnThisClient.value;
        const ready = "yes";
        console.log(missing);
        function read() {{ return ready; }}
        {TAP_PAGE_TAIL}"#
    );
    let c = compile_files(&[
        ("/app/index.tsx", &page),
        ("/app/channel.ts", "const bc = new NotOnThisClient('x');\nbc.onmessage = () => {};"),
    ]);
    let mut vm = c.tap(0);
    assert_eq!(vm.read_json("Aether.read('out')"), json!("yes"));
}

#[test]
fn a_guarded_declaration_keeps_its_scope_and_stays_live() {
    // `g` is a name of the module's own prelude, and `n` changes after load.
    let page = format!(
        r#"
        const g = String("G");
        let n = Number("1");
        class Missing extends NotOnThisClient {{}}
        console.log(g);
        function bump() {{ n += 1; return n; }}
        function read() {{ bump(); return g + n + typeof Missing; }}
        {TAP_PAGE_TAIL}"#
    );
    let c = compile_files(&[("/app/index.tsx", &page)]);
    let mut vm = c.tap(0);
    assert_eq!(vm.read_json("Aether.read('out')"), json!("G2undefined"));
    assert_eq!(vm.read_json("Aether.helpers.n ?? 2"), json!(2));
}

#[test]
fn a_var_in_a_statement_stays_inside_it() {
    let page = format!(
        r#"
        import {{ total }} from "./sum";
        const i = "route";
        function read() {{ return i + total.n; }}
        {TAP_PAGE_TAIL}"#
    );
    let c = compile_files(&[
        ("/app/index.tsx", &page),
        (
            "/app/sum.ts",
            r#"export const total = { n: 0 };
               for (var i = 0; i < 3; i++) { total.n += i; }
               for (var i = 0; i < 2; i++) { total.n += 10; }"#,
        ),
    ]);
    assert_eq!(c.codes("AE1113"), 0, "{:?}", c.diags);
    let mut vm = c.tap(0);
    assert_eq!(vm.read_json("Aether.read('out')"), json!("route23"));

    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink(
        "if (Date.now() > 0) { var mode = 'a'; }\nexport default function App() { return <Button onClick={() => { while (false) {} console.log(mode); }}>x</Button>; }",
        Path::new("x.tsx"),
        &mut sink,
    );
    assert!(sink.to_text().contains("AE1113"), "{}", sink.to_text());
}

#[test]
fn a_screen_with_only_a_statement_gets_a_script_module() {
    let c = compile_files(&[(
        "/app/index.tsx",
        "console.log('LOADED');\nexport default function App() { return <Text>Hi</Text>; }",
    )]);
    assert!(c.module().contains("LOADED"), "{}", c.module());
}

#[test]
fn statements_that_cannot_run_are_reported() {
    for (what, stmt) in [
        ("component", "const r: any = {};\nr.card = Card;"),
        ("jsx", "const r: any = {};\nr.icon = <Text>x</Text>;"),
        ("package", "import { start } from 'some-pkg';\nstart();"),
        ("import.meta", "if (import.meta.hot) { import.meta.hot.accept(); }"),
        ("await", "await fetch('/x');"),
        ("defaultProps", "Card.defaultProps = { a: 1 };"),
    ] {
        let page = format!(
            "{stmt}\nfunction Card() {{ return <Text>c</Text>; }}\nexport default function App() {{ return <Card />; }}"
        );
        let mut sink = DiagnosticSink::new();
        let _ = compile_tsx_with_sink(&page, Path::new("x.tsx"), &mut sink);
        assert_eq!(
            sink.diagnostics().iter().filter(|d| d.code == "AE1113").count(),
            1,
            "{what}: {}",
            sink.to_text()
        );
    }
}

#[test]
fn statements_with_nothing_to_do_are_left_out_quietly() {
    let c = compile_files(&[(
        "/app/index.tsx",
        r#"
        import i18n from "i18next";
        import { initReactI18next } from "react-i18next";
        "use client";
        i18n.use(initReactI18next).init({ lng: "en" });
        function Card() { return <Text>c</Text>; }
        Card.displayName = "Card";
        export default function App() { return <Card />; }"#,
    )]);
    assert_eq!(c.codes("AE1113"), 0, "{:?}", c.diags);
    assert!(c.module().is_empty(), "{}", c.module());
}

#[test]
fn with_scripting_off_every_statement_is_reported() {
    let c = compile_with(
        &[(
            "/app/index.tsx",
            "const a: any = {};\na.b = 1;\nexport default function App() { return <Text>Hi</Text>; }",
        )],
        &[],
        false,
    );
    assert_eq!(c.codes("AE1113"), 1, "{:?}", c.diags);
    assert!(c.module().is_empty());
}

#[test]
fn a_component_library_runs_its_statements_only_when_used() {
    let lib = "console.log('LIB_LOADED');\nexport function Fancy() { return <Text>F</Text>; }";
    let page = |body: &str| format!("export default function App() {{ return {body}; }}");
    let used = page("<Fancy />");
    let unused = page("<Text>Hi</Text>");
    let compiled = |page: &str| {
        compile_with(&[("/app/index.tsx", page), ("/app/ui.tsx", lib)], &["./ui"], true).module()
    };
    assert!(compiled(&used).contains("LIB_LOADED"));
    assert!(!compiled(&unused).contains("LIB_LOADED"));
    let imported = format!("import {{ Fancy }} from './ui';\n{used}");
    assert!(compiled(&imported).contains("LIB_LOADED"));
}

#[test]
fn a_used_component_library_runs_what_it_imports() {
    let c = compile_with(
        &[
            ("/app/index.tsx", "export default function App() { return <Fancy />; }"),
            (
                "/app/ui.tsx",
                "import './setup';\nimport { THEME } from './theme';\nTHEME.name = 'dark';\nexport function Fancy() { return <Text>{THEME.name}</Text>; }",
            ),
            ("/app/theme.ts", "export const THEME = { name: 'light' };"),
            ("/app/setup.ts", "console.log('SETUP');"),
        ],
        &["./ui"],
        true,
    );
    assert!(c.module().contains("SETUP"), "{}", c.module());
    assert!(!html_of(&c).contains("light"));
    assert_eq!(derived_values(&c), vec![json!({ "name": "dark" })]);
}

#[test]
fn an_import_hidden_by_a_hook_warns_only_when_it_is_unused() {
    let api = ("/app/api.ts", "export function setMode(m: string) { console.log(m); }");
    let page = |extra: &str| {
        format!(
            r#"import {{ setMode }} from "./api";
            {extra}
            export default function App() {{
                const [mode, setMode] = useState("a");
                return <Button onClick={{() => setMode("b")}}>{{mode}}</Button>;
            }}"#
        )
    };
    let hidden = compile_files(&[("/app/index.tsx", &page("")), api]);
    assert_eq!(hidden.codes("AE1114"), 1, "{:?}", hidden.diags);
    let used = page("function other() { setMode('c'); }");
    assert_eq!(compile_files(&[("/app/index.tsx", &used), api]).codes("AE1114"), 0);
}
