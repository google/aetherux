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

//! The symbol table (3.2): what each binding of each module is classified
//! as, read back through `Lowerer::symbol_censuses` -- hooks, module
//! bindings, imports, props, body constants, refs, and the same name
//! classified differently per declaration. Then (3.3) the consumers
//! reading it: each of those compiled to the wrong answer while the name
//! maps were the source of truth, because a name bound in one component
//! was "known" in every other.
//!
//! A child of `lower/tests.rs`, so `use super::*` sees the compiler's
//! private items and the shared helpers.
#![cfg(test)]

use super::*;

/// Compiles `/app/main.tsx` out of `files` (permissive, scripting on) and
/// returns every module's `(path, census)` in graph order, with the
/// diagnostics.
fn censuses_of(files: &[(&str, &str)]) -> (Vec<(String, Vec<String>)>, Vec<AetherDiagnostic>) {
    let sources: HashMap<PathBuf, String> =
        files.iter().map(|(path, source)| (PathBuf::from(*path), (*source).to_string())).collect();
    let route = sources.get(Path::new("/app/main.tsx")).expect("/app/main.tsx in files").clone();
    let resolver = MemoryFileResolver::new(sources);
    let allocator = Allocator::default();
    let path = Path::new("/app/main.tsx");
    let parsed =
        Parser::new(&allocator, &route, SourceType::from_path(path).expect("a .tsx path")).parse();
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let program = allocator.alloc(parsed.program);
    let opts = CompileOptions {
        profile: CompilerProfile::Permissive,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: Some(Path::new("/app")),
        initial_state: None,
        component_libraries: &[],
    };
    let mut sink = DiagnosticSink::new();
    let censuses = {
        let mut lowerer = Lowerer::new(&allocator, &resolver, path, &route, &opts, &mut sink);
        let compiled = lowerer.compile_program(program);
        let censuses = lowerer.symbol_censuses();
        assert!(compiled.is_ok(), "{:?}", sink.diagnostics());
        censuses
    };
    (censuses, sink.diagnostics().to_vec())
}

/// The route's census alone.
fn route_census(source: &str) -> Vec<String> {
    let (mut censuses, _) = censuses_of(&[("/app/main.tsx", source)]);
    assert_eq!(censuses.len(), 1);
    censuses.remove(0).1
}

fn lines(census: &[String]) -> Vec<&str> {
    census.iter().map(String::as_str).collect()
}

#[test]
fn test_hooks_classify_the_bindings_they_declare() {
    let main = r#"
            export default function App() {
                const [count, setCount] = useState(0);
                const [token, setToken] = useSession('');
                const [draft, setDraft] = useStorage('');
                const [state, submit, pending] = useActionState(async () => {}, null);
                const flag = useExperiment('new_header', false);
                const [status, request] = useCameraPermissions();
                const [rows, { loading, error, refetch }] = useQuery('orders', '/api/orders');
                const [user, updateUser, removeUser] = useEntity('users', 'u_1');
                const router = useRouter();
                const nav = useNavigate();
                const box = useRef();
                const player = useAudio('song');
                const clip = useVideo('trailer');
                const wide = useMedia('(min-width: 600px)');
                const modal = useDialog('confirm');
                const { theme, setTheme } = useTheme();
                return <VStack id="root">
                    <Text>{count}{token}{draft}{state}{pending}{flag}{status}{rows}{user}{wide}{theme}</Text>
                    <Button onTap={() => setCount(count + 1)}>+</Button>
                    <Button onTap={() => setTheme('dark')}>theme</Button>
                </VStack>;
            }
        "#;
    let census = route_census(main);
    assert_eq!(
        lines(&census),
        vec![
            "App: Component(fn App, module 0)",
            "box: Ref()",
            "clip: Media(trailer)",
            "count: StateValue(count)",
            "draft: StateValue(storage.draft)",
            "error: StateValue(orders_error)",
            "flag: StateValue(sys.experiments.new_header)",
            "loading: StateValue(orders_loading)",
            "modal: Dialog(confirm)",
            "nav: Router(Navigate)",
            "pending: StateValue(_ae_state_pending)",
            "player: Media(song)",
            "refetch: ResourceRefetch(orders)",
            "removeUser: EntityRemover(users)",
            "request: CameraPermissionRequest(Some(\"status\"))",
            "router: Router(Router)",
            "rows: StateValue(orders)",
            "setCount: StateSetter(count)",
            "setDraft: StateSetter(storage.draft)",
            "setTheme: StateSetter(sys.theme)",
            "setToken: StateSetter(session.token)",
            "state: StateValue(_ae_state)",
            "status: StateValue(status)",
            "submit: StateSetter(_ae_state)",
            "theme: StateValue(sys.theme)",
            "token: StateValue(session.token)",
            "updateUser: EntityUpdater(users)",
            "user: StateValue(entities.users)",
            "wide: StateValue(sys.media.8bff1e05)",
        ]
    );
}

#[test]
fn test_module_bindings_are_classified_by_what_they_are() {
    // Every top-level shape the route's statement pass sorts: the screen,
    // sibling components (declared and expression-bound), helpers of both
    // shapes, a module value and a stylesheet.
    let main = r#"
            import { StyleSheet } from 'react-native';
            const TAX = 0.08;
            const styles = StyleSheet.create({ card: { padding: 8 }, title: { fontSize: 20 } });
            const Badge = () => <Text id="badge">new</Text>;
            const money = (n) => n.toFixed(2);
            function pct(n) { return n * 100; }
            export function Card({ price }) { return <Text style={styles.card}>{money(price * TAX)}</Text>; }
            export function label(n) { return pct(n) + '%'; }
            export default function App() {
                return <VStack id="root"><Card price={10} /><Badge /></VStack>;
            }
        "#;
    let census = route_census(main);
    assert_eq!(
        lines(&census),
        vec![
            "App: Component(fn App, module 0)",
            "Badge: Component(fn Badge, module 0)",
            "Card: Component(fn Card, module 0)",
            "StyleSheet: Import(react-native)",
            "TAX: ModuleValue(init)",
            "label: Helper",
            "money: Helper",
            "pct: Helper",
            "price: Prop",
            "styles: StyleSheet(2 styles)",
        ]
    );
}

#[test]
fn test_the_same_name_is_classified_per_declaration() {
    // `label` is a state value in one component and a plain constant in
    // another; the name maps had one slot for the name, so the second
    // component's `label` read as state. The table has one entry per
    // declaration.
    let main = r#"
            function Counter() {
                const [label, setLabel] = useState('a');
                return <Button onTap={() => setLabel('b')}>{label}</Button>;
            }
            function Caption() {
                const label = 'fixed';
                return <Text>{label}</Text>;
            }
            export default function App() {
                return <VStack id="root"><Counter /><Caption /></VStack>;
            }
        "#;
    let census = route_census(main);
    assert_eq!(
        lines(&census),
        vec![
            "App: Component(fn App, module 0)",
            "Caption: Component(fn Caption, module 0)",
            "Counter: Component(fn Counter, module 0)",
            "label: BodyConst",
            "label: StateValue(Counter_0__label)",
            "setLabel: StateSetter(Counter_0__label)",
        ]
    );
}

#[test]
fn test_body_declarations_are_classified_in_their_component() {
    // Constants of every literal shape, a destructured constant that binds,
    // one that does not (left unclassified, and AE1051 says why), a nested
    // component, a helper of each shape, and a body stylesheet.
    let main = r#"
            import { StyleSheet } from 'react-native';
            export default function App({ user }) {
                const greeting = 'hi';
                const limit = 3;
                const on = true;
                const nothing = null;
                const header = <Text id="hdr">{greeting}</Text>;
                const { name } = user;
                const { width } = measure();
                const styles = StyleSheet.create({ row: { gap: 4 } });
                const Inner = () => <Text>inner</Text>;
                const twice = (n) => n * 2;
                function thrice(n) { return n * 3; }
                return <VStack id="root" style={styles.row}>{header}<Text>{name}{limit}{on}{nothing}{twice(1)}{thrice(1)}</Text><Inner /></VStack>;
            }
        "#;
    let census = route_census(main);
    assert_eq!(
        lines(&census),
        vec![
            "App: Component(fn App, module 0)",
            "Inner: Component(fn Inner, module 0)",
            "StyleSheet: Import(react-native)",
            "greeting: BodyConst",
            "header: BodyConst",
            "limit: BodyConst",
            "name: BodyConst",
            "nothing: BodyConst",
            "on: BodyConst",
            "styles: StyleSheet(1 styles)",
            "thrice: Helper",
            "twice: Helper",
        ]
    );
}

#[test]
fn test_imports_are_classified_in_the_importing_module() {
    let lib = r#"
            function Logo() { return <Text id="logo">A</Text>; }
            export const Chip = () => <Box id="chip" />;
            export function Header() { return <HStack id="hdr"><Logo /></HStack>; }
            export function money(n) { return n.toFixed(2); }
            export function Spacer() { return null; }
            export default function Footer() { return <Text id="ftr">f</Text>; }
        "#;
    let main = r#"
            import Footer, { Header, Chip, Missing, money, Spacer } from './lib';
            import * as ui from './lib';
            import logo from './logo.png';
            import { useState } from 'react';
            import settings from './settings.json';
            export default function App() {
                return <VStack id="root"><Header /><Footer /><Spacer /><Image src={logo} /><Text>{settings}{money(2)}</Text></VStack>;
            }
        "#;
    let files = [
        ("/app/main.tsx", main),
        ("/app/lib.tsx", lib),
        ("/app/settings.json", r#"{"dark": true}"#),
    ];
    let (censuses, diagnostics) = censuses_of(&files);
    assert_eq!(censuses.len(), 2, "{censuses:?}");
    assert_eq!(censuses[0].0, "/app/main.tsx");
    assert_eq!(
        lines(&censuses[0].1),
        vec![
            "App: Component(fn App, module 0)",
            "Chip: Component(fn Chip, module 1)",
            "Footer: Component(fn Footer, module 1)",
            "Header: Component(fn Header, module 1)",
            "Missing: Import(./lib)",
            // `Spacer` is a helper by the module's own rule (no JSX, and no
            // tag of `lib` names it), and a component to the file that
            // writes `<Spacer />`; `money` is a helper to both.
            "Spacer: Component(fn Spacer, module 1)",
            "logo: ImageAsset(/logo.png)",
            "money: Helper",
            "settings: StateValue(settings)",
            "ui: ModuleNamespace(./lib, module 1)",
            "useState: Import(react)",
        ]
    );
    // The module's own functions, private ones included, are sorted by the
    // module's own tags and bodies (1.14); its plain constants are module
    // values; its expression-bound export, function-valued, is not
    // classified by the import pass (Stage 4's module-level pass owns the
    // module's function-valued variables).
    assert_eq!(censuses[1].0, "/app/lib.tsx");
    assert_eq!(
        lines(&censuses[1].1),
        vec![
            "Chip: Component(fn Chip, module 1)",
            "Footer: Component(fn Footer, module 1)",
            "Header: Component(fn Header, module 1)",
            "Logo: Component(fn Logo, module 1)",
            "Spacer: Helper",
            "money: Helper",
        ]
    );
    assert!(diagnostics.iter().all(|d| d.code != "AE1047"), "{diagnostics:?}");
}

#[test]
fn test_props_are_classified_in_the_component_module() {
    // `title` and `props` are parameters of components in Card.tsx, bound
    // when the route inlines them: classified as props of *their* module,
    // not the route's, and the caller's `title` constant stays a body
    // constant of the route.
    let card = r#"
            export function Plain(props) { return <Text>{props.title}</Text>; }
            export default function Card({ title, size = 'm' }) { return <Text id={size}>{title}</Text>; }
        "#;
    let main = r#"
            import Card, { Plain } from './Card';
            export default function App() {
                const title = 'hello';
                return <VStack id="root"><Card title={title} /><Plain title="p" /></VStack>;
            }
        "#;
    let (censuses, _) = censuses_of(&[("/app/main.tsx", main), ("/app/Card.tsx", card)]);
    assert_eq!(
        lines(&censuses[0].1),
        vec![
            "App: Component(fn App, module 0)",
            "Card: Component(fn Card, module 1)",
            "Plain: Component(fn Plain, module 1)",
            "title: BodyConst",
        ]
    );
    assert_eq!(
        lines(&censuses[1].1),
        vec![
            "Card: Component(fn Card, module 1)",
            "Plain: Component(fn Plain, module 1)",
            "props: Prop",
            "size: Prop",
            "title: Prop",
        ]
    );
}

#[test]
fn test_refs_record_the_node_they_are_attached_to() {
    // `ref={box}` before `id="box"`: the ref is attached to the synthesized
    // id first and re-pointed when the author's id is read. A string ref
    // resolves by name through the body being lowered. A ref never attached
    // keeps an empty target.
    let main = r#"
            export default function App() {
                const box = useRef();
                const field = useRef();
                const loose = useRef();
                return <VStack id="root">
                    <Box ref={box} id="box" />
                    <Input ref="field" id="field" />
                    <Button onTap={() => focus(field)}>go</Button>
                </VStack>;
            }
        "#;
    let census = route_census(main);
    assert_eq!(
        lines(&census),
        vec![
            "App: Component(fn App, module 0)",
            "box: Ref(box)",
            "field: Ref(field)",
            "loose: Ref()",
        ]
    );
}

#[test]
fn test_a_ref_passed_as_a_prop_marks_the_prop_and_the_callers_ref() {
    // Inside `Field`, `inputRef` is the prop the ref arrived through, and
    // the table marks it as the ref. The prop was bound to the name `r` at
    // the call site, so `r` -- the caller's `useRef` -- is attached to the
    // same node (3.4): the caller's `Aether.focus(r)` reaches the input
    // inside the component.
    let field = r#"
            export default function Field({ inputRef }) { return <Input ref={inputRef} id="in" />; }
        "#;
    let main = r#"
            import Field from './Field';
            export default function App() {
                const r = useRef();
                return <VStack id="root"><Field inputRef={r} /></VStack>;
            }
        "#;
    let (censuses, _) = censuses_of(&[("/app/main.tsx", main), ("/app/Field.tsx", field)]);
    assert_eq!(
        lines(&censuses[0].1),
        vec![
            "App: Component(fn App, module 0)",
            "Field: Component(fn Field, module 1)",
            "r: Ref(in)"
        ]
    );
    assert_eq!(
        lines(&censuses[1].1),
        vec!["Field: Component(fn Field, module 1)", "inputRef: Ref(in)"]
    );
}

#[test]
fn test_a_component_inlined_twice_keeps_its_last_inlining() {
    // Hooks run once per inlining and the entries are rewritten each time,
    // exactly as the name maps were: after the compile, `label` is the
    // second `<Item>`'s.
    let main = r#"
            function Item({ id }) {
                const box = useRef();
                return <Box ref={box} id={id} />;
            }
            export default function App() {
                return <VStack id="root"><Item id="first" /><Item id="second" /></VStack>;
            }
        "#;
    let census = route_census(main);
    assert_eq!(
        lines(&census),
        vec![
            "App: Component(fn App, module 0)",
            "Item: Component(fn Item, module 0)",
            "box: Ref(second)",
            "id: Prop",
        ]
    );
}

// 3.3: the consumers read the table.

/// Compiles `/app/main.tsx` out of `files` (permissive, scripting on) and
/// returns the bytes, with the diagnostics.
fn compile_files(files: &[(&str, &str)]) -> (Result<Vec<u8>, ()>, Vec<AetherDiagnostic>) {
    let sources: HashMap<PathBuf, String> =
        files.iter().map(|(path, source)| (PathBuf::from(*path), (*source).to_string())).collect();
    let resolver = MemoryFileResolver::new(sources);
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_file_with_sink_and_profile(
        "/app/main.tsx",
        Some("/app"),
        None,
        &resolver,
        CompilerProfile::Permissive,
        &mut sink,
    );
    (pb, sink.diagnostics().to_vec())
}

/// [`compile_files`], parsed; panics if the compile fails.
fn screen_of(files: &[(&str, &str)]) -> UIScreen {
    let (pb, diagnostics) = compile_files(files);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    UIScreen::parse(&pb).expect("Protobuf parse failed")
}

/// The store key the only action on `node` writes.
fn written_key(node: &layout_rust_proto::UINodeView<'_>) -> String {
    let actions = node.actions();
    assert_eq!(actions.len(), 1, "{node:?}");
    let cmd = actions.get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::SetState, "{cmd:?}");
    cmd.set_state_params().key().to_str().unwrap().to_string()
}

/// The node the only action on `node` focuses.
fn focused_node(node: &layout_rust_proto::UINodeView<'_>) -> String {
    let actions = node.actions();
    assert_eq!(actions.len(), 1, "{node:?}");
    let cmd = actions.get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::FocusNode, "{cmd:?}");
    cmd.focus_node_params().target_node_id().to_str().unwrap().to_string()
}

#[test]
fn test_an_inlined_component_does_not_rebind_the_callers_names() {
    // `Header` binds `title` / `setTitle` to the state key `title`; the
    // route binds the same names to `session.title`. Header's hooks run
    // when it is inlined, after the route's, and the name maps kept one
    // entry per name -- so everything the route wrote *after* `<Header />`
    // read and wrote Header's key. Each body resolves its own names now:
    // the expression lowerer through `Resolve`, the setter call through
    // `setter_key_named`.
    let header = r#"
            export default function Header() {
                const [title, setTitle] = useState('h');
                return <HStack id="hdr"><Text id="hdr_title">{title}</Text><Button id="hdr_set" onTap={() => setTitle('x')}>set</Button></HStack>;
            }
        "#;
    let main = r#"
            import Header from './Header';
            export default function App() {
                const [title, setTitle] = useSession('');
                return <VStack id="root"><Header /><Text id="own">{title}</Text><Button id="set" onTap={() => setTitle('y')}>set</Button></VStack>;
            }
        "#;
    let screen = screen_of(&[("/app/main.tsx", main), ("/app/Header.tsx", header)]);
    let root = screen.root();
    let hdr = root.children().get(0).unwrap();
    assert_eq!(binding_atoms(&hdr.children().get(0).unwrap(), "value"), vec!["id:Header_0__title"]);
    assert_eq!(written_key(&hdr.children().get(1).unwrap()), "Header_0__title");
    assert_eq!(binding_atoms(&root.children().get(1).unwrap(), "value"), vec!["id:session.title"]);
    assert_eq!(written_key(&root.children().get(2).unwrap()), "session.title");
}

#[test]
fn test_refs_of_the_same_name_are_attached_within_their_own_component() {
    // Two `box` refs: the route's on its root, `Field`'s on its input. The
    // ref map held the last `ref={box}` read -- Field's -- so the route's
    // `Aether.focus(box)` focused the input.
    let tsx = r#"
            function Field() {
                const box = useRef();
                return <HStack id="field"><Input ref={box} id="input" /><Button id="focus_input" onTap={() => Aether.focus(box)}>f</Button></HStack>;
            }
            export default function App() {
                const box = useRef();
                return <VStack id="root" ref={box}><Field /><Button id="focus_root" onTap={() => Aether.focus(box)}>f</Button></VStack>;
            }
        "#;
    let screen = screen_of(&[("/app/main.tsx", tsx)]);
    let root = screen.root();
    let field = root.children().get(0).unwrap();
    assert_eq!(focused_node(&field.children().get(1).unwrap()), "input");
    assert_eq!(focused_node(&root.children().get(1).unwrap()), "root");
}

#[test]
fn test_a_sibling_components_state_does_not_excuse_an_unreachable_local() {
    // `Stats` binds `total` to a state value. The route's `total` is a
    // `let` with no initializer -- the local AE1051 exists for -- and used
    // to pass the audit, which skipped every name any name map had seen:
    // the sibling's state value vouched for a local it had nothing to do
    // with. The audit asks the symbol now.
    let tsx = r#"
            function Stats() {
                const [total, setTotal] = useState(0);
                return <Text id="stats">{total}</Text>;
            }
            export default function App() {
                let total;
                return <VStack id="root"><Stats /><Text id="own">{total}</Text></VStack>;
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let result = compile_tsx_with_sink(tsx, Path::new("sibling.tsx"), &mut sink);
    let findings: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1051")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(findings, vec!["'total' is declared inside the component and is not available inside a JSX expression."]);
    assert!(result.is_err());
}

#[test]
fn test_imported_and_route_components_have_no_value() {
    // 1.14 refused a value reference to a component the route declares;
    // the lowerer asked a name set that held only those. Through the
    // table an imported component and the screen function itself are
    // components too.
    let header = r#"export default function Header() { return <Text id="hdr">h</Text>; }"#;
    let main = r#"
            import Header from './Header';
            export default function App() {
                return <VStack id="root"><Header /><Text>{Header}</Text><Text>{App}</Text></VStack>;
            }
        "#;
    let (_, diagnostics) = compile_files(&[("/app/main.tsx", main), ("/app/Header.tsx", header)]);
    let refused: Vec<&str> =
        diagnostics.iter().filter(|d| d.code == "AE1058").map(|d| d.message.as_str()).collect();
    assert_eq!(
        refused,
        vec![
            "Bindings cannot use a reference to the component `Header`.",
            "Bindings cannot use a reference to the component `App`.",
        ]
    );
}

#[test]
fn test_a_module_constant_does_not_leak_into_an_imported_component() {
    // Both files declare `LIMIT`. The route's was substituted into Card's
    // `{LIMIT}`: the module-value map had one entry per name, and only the
    // route's constants were ever in it. Resolution stops at the first
    // body that binds the name, so Card's `LIMIT` is Card.tsx's 7 -- its
    // initializer, lowered in Card.tsx's scope -- and not the route's 3.
    // (Between the two, Card's constants went unclassified and `{LIMIT}`
    // lowered as the bare identifier, a read of state nobody wrote.)
    let card = r#"
            const LIMIT = 7;
            const LABEL = "hi";
            export default function Card() {
                return <HStack id="card"><Text id="limit">{LIMIT}</Text><Text id="label" style={{ padding: LIMIT }}>{LABEL}</Text></HStack>;
            }
        "#;
    let main = r#"
            import Card from './Card';
            const LIMIT = 3;
            export default function App() { return <VStack id="root"><Card /><Text id="own">{LIMIT}</Text></VStack>; }
        "#;
    let screen = screen_of(&[("/app/main.tsx", main), ("/app/Card.tsx", card)]);
    let root = screen.root();
    let card = root.children().get(0).unwrap();
    assert_eq!(binding_atoms(&card.children().get(0).unwrap(), "value"), vec!["str:7"]);
    let label = card.children().get(1).unwrap();
    assert_eq!(binding_atoms(&label, "value"), vec!["str:hi"], "{label:?}");
    assert_eq!(binding_atoms(&label, "padding"), vec!["int:7"], "{label:?}");
    assert_eq!(binding_atoms(&root.children().get(1).unwrap(), "value"), vec!["str:3"]);
}

#[test]
fn test_a_value_written_at_the_call_site_resolves_in_the_caller() {
    // `title={title}` and `limit={LIMIT}` are written in the route: the
    // session value `session.title` and the route's constant 3. Inside
    // `Card` the first is also the name of the parameter it arrives
    // through, and the second is also the name of a constant of Card.tsx.
    // A value substituted from the call site resolves through the caller's
    // bodies -- one fewer than the callee's own expressions see -- so
    // neither same-named binding of the callee captures it. (Resolved from
    // inside Card, `title` was the parameter -- a prop, lowered as the bare
    // name -- and `LIMIT` was Card.tsx's 7.)
    let card = r#"
            const LIMIT = 7;
            export default function Card({ title, limit }) {
                return <HStack id="card"><Text id="t">{title}</Text><Text id="l">{limit}</Text></HStack>;
            }
        "#;
    let main = r#"
            import Card from './Card';
            const LIMIT = 3;
            export default function App() {
                const [title, setTitle] = useSession('');
                return <VStack id="root"><Card title={title} limit={LIMIT} /></VStack>;
            }
        "#;
    let screen = screen_of(&[("/app/main.tsx", main), ("/app/Card.tsx", card)]);
    let card = screen.root().children().get(0).unwrap();
    assert_eq!(binding_atoms(&card.children().get(0).unwrap(), "value"), vec!["id:session.title"]);
    assert_eq!(binding_atoms(&card.children().get(1).unwrap(), "value"), vec!["str:3"]);
}

#[test]
fn test_a_setter_arriving_through_a_prop_is_the_callers_setter() {
    // The callee's handlers name their own parameters; the parameters are
    // bound, at the call site, to the caller's setters. Whether the names
    // coincide or not, the binding that results is the caller's.
    let tsx = r#"
            function Field({ draft, setDraft, onSave }) {
                return <HStack id="field">
                    <input id="same" value={draft} onChange={(e) => setDraft(e.target.value)} />
                    <input id="other" value={draft} onChange={(e) => onSave(e.target.value)} />
                    <Button id="save" onTap={() => onSave('done')}>save</Button>
                </HStack>;
            }
            export default function App() {
                const [draft, setDraft] = useStorage('');
                return <VStack id="root"><Field draft={draft} setDraft={setDraft} onSave={setDraft} /></VStack>;
            }
        "#;
    let screen = screen_of(&[("/app/main.tsx", tsx)]);
    let field = screen.root().children().get(0).unwrap();
    let key_and_actions = |i: usize| {
        let node = field.children().get(i).unwrap();
        (node.input_state_key().to_str().unwrap().to_string(), node.actions().len())
    };
    assert_eq!(key_and_actions(0), ("storage.draft".to_string(), 0));
    assert_eq!(key_and_actions(1), ("storage.draft".to_string(), 0));
    assert_eq!(written_key(&field.children().get(2).unwrap()), "storage.draft");
}

// 3.4: a value carries the view it was written in.

#[test]
fn test_a_tag_inside_markup_passed_as_a_prop_resolves_in_the_callers_module() {
    // The route imports `Badge` and passes `<Badge />` into `Card`, whose
    // module imports nothing. The markup was written in the route, so its
    // tag resolves against the route's imports, though it is rendered inside
    // Card's tree with Card's module entered (3.2's hole (g): it was AE1047).
    let badge = r#"export default function Badge() { return <Text id="badge">new</Text>; }"#;
    let card =
        r#"export default function Card({ slot }) { return <HStack id="card">{slot}</HStack>; }"#;
    let main = r#"
            import Badge from './Badge';
            import Card from './Card';
            export default function App() {
                return <VStack id="root"><Card slot={<Badge />} /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Card.tsx", card), ("/app/Badge.tsx", badge)];
    let (_, diagnostics) = compile_files(&files);
    assert!(!diagnostics.iter().any(|d| d.code == "AE1047"), "{diagnostics:?}");
    let screen = screen_of(&files);
    let card = screen.root().children().get(0).unwrap();
    assert_eq!(card.children().get(0).unwrap().text_value().to_str().unwrap(), "new");
}

#[test]
fn test_a_ref_passed_as_a_prop_is_the_callers_ref() {
    // `ref={inputRef}` inside Field attaches the *caller's* `useRef` to the
    // input, so the route's `Aether.focus(box)` focuses it; 3.3 marked the
    // prop and left the route's ref unattached.
    let tsx = r#"
            function Field({ inputRef }) { return <Input ref={inputRef} id="inner" />; }
            export default function App() {
                const box = useRef();
                return <VStack id="root"><Field inputRef={box} /><Button id="focus" onTap={() => Aether.focus(box)}>f</Button></VStack>;
            }
        "#;
    let screen = screen_of(&[("/app/main.tsx", tsx)]);
    assert_eq!(focused_node(&screen.root().children().get(1).unwrap()), "inner");
}

#[test]
fn test_a_broken_local_is_reported_once_per_symbol() {
    // Two components each declare a `let total;` and read it twice. The
    // audit reported by name -- once for both components, on the first read
    // -- and reports by symbol now: once per declaration, on its first read.
    let tsx = r#"
            function Stats() {
                let total;
                return <HStack id="stats"><Text>{total}</Text><Text>{total}</Text></HStack>;
            }
            export default function App() {
                let total;
                return <VStack id="root"><Stats /><Text>{total}</Text><Text>{total}</Text></VStack>;
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let result = compile_tsx_with_sink(tsx, Path::new("twice.tsx"), &mut sink);
    let lines: Vec<usize> =
        sink.diagnostics().iter().filter(|d| d.code == "AE1051").map(|d| d.span.line).collect();
    assert_eq!(lines.len(), 2, "{:?}", sink.diagnostics());
    assert_ne!(lines[0], lines[1], "{:?}", sink.diagnostics());
    assert!(result.is_err());
}

#[test]
fn test_a_component_does_not_see_its_callers_state_by_name() {
    // `Card` reads `total`, which it neither declares nor is passed; the
    // route's state `total` lives under the key `session.total`. React
    // throws a ReferenceError; the compiler used to bind Card's text to the
    // route's key, because the by-name walk continued into the caller's
    // body. It lowers the name as written now, as for any undeclared name.
    let tsx = r#"
            function Card() { return <Text id="card">{total}</Text>; }
            export default function App() {
                const [total, setTotal] = useSession(0);
                return <VStack id="root"><Card /><Text id="own">{total}</Text></VStack>;
            }
        "#;
    let screen = screen_of(&[("/app/main.tsx", tsx)]);
    let root = screen.root();
    assert_eq!(binding_atoms(&root.children().get(0).unwrap(), "value"), vec!["id:total"]);
    assert_eq!(binding_atoms(&root.children().get(1).unwrap(), "value"), vec!["id:session.total"]);
}

// Inlined helpers are lowered where they were defined, not where they are
// called.

/// The `Debug` text of the one typed command on `node`'s one action.
fn only_command_text(node: &layout_rust_proto::UINodeView<'_>) -> String {
    let actions = node.actions();
    assert_eq!(actions.len(), 1, "{node:?}");
    let commands = actions.get(0).unwrap().commands();
    assert_eq!(commands.len(), 1, "{node:?}");
    format!("{:?}", commands.get(0).unwrap())
}

#[test]
fn test_a_module_helper_does_not_see_the_callers_locals() {
    // `k` at the top level is 1; the component's own `k` is 100. A helper
    // declared at the top level reads the top level's `k`, whether it is
    // called by name, through an object holding it, or is an object member
    // itself. Its parameter is named like the caller's setter: the body was
    // lowered in the caller's view, where `setX` and `k` both resolved to
    // the caller's bindings, and the typed command wrote `1 + 100`. Lowered
    // where it was defined, `setX` is only a parameter holding a function,
    // which typed commands cannot call, so the handler runs as script --
    // where JS scoping gives `1 + 1`.
    let tsx = r#"
            const k = 1;
            const save = (v, setX) => setX(v + k);
            const api = { save };
            const inline = { save: (v, setX) => setX(v + k) };
            export default function App() {
                const [x, setX] = useState(0);
                const k = 100;
                return <VStack id="root">
                    <Text id="t">{k}</Text>
                    <Button id="by_name" onTap={() => save(1, setX)}>a</Button>
                    <Button id="by_member" onTap={() => api.save(1, setX)}>b</Button>
                    <Button id="inline_member" onTap={() => inline.save(1, setX)}>c</Button>
                </VStack>;
            }
        "#;
    let screen = screen_of(&[("/app/main.tsx", tsx)]);
    let root = screen.root();
    for i in 1..=3 {
        let node = root.children().get(i).unwrap();
        assert_eq!(node.actions().len(), 1, "{node:?}");
        for cmd in node.actions().get(0).unwrap().commands().iter() {
            let text = format!("{cmd:?}");
            assert!(!text.contains("100"), "the caller's `k` leaked into the helper: {text}");
        }
    }
}

#[test]
fn test_a_body_helper_passed_through_a_prop_writes_its_own_components_state() {
    // `bump` is App's helper; Child calls it through the `actions` prop.
    // Both components declare `n`. The helper body is App's code and
    // writes App's `n` -- it used to be lowered in Child's view and wrote
    // Child's.
    let tsx = r#"
            function Child({ actions }) {
                const [n, setN] = useState(1000);
                return <Button id="bump" onTap={() => actions.bump()}>b</Button>;
            }
            export default function App() {
                const [n, setN] = useState(0);
                const bump = () => setN(n + 7);
                return <VStack id="root"><Text id="t">{n}</Text><Child actions={{ bump }} /></VStack>;
            }
        "#;
    let screen = screen_of(&[("/app/main.tsx", tsx)]);
    let child = screen.root().children().get(1).unwrap();
    assert_eq!(written_key(&child), "n", "{child:?}");
    let cmd = only_command_text(&child);
    assert!(!cmd.contains("Child_0__n"), "the child's state leaked into the helper: {cmd}");
}

#[test]
fn test_same_named_body_helpers_resolve_to_their_own_component() {
    // Two components each declare a hoisted (non-capturing) `go`. Each
    // button runs its own component's helper: the lookup is by the symbol
    // the name resolves to, not the newest hoisted helper of that name.
    let tsx = r#"
            function First() {
                const go = () => navigate('/first');
                return <Button id="first" onTap={() => go()}>1</Button>;
            }
            function Second() {
                const go = () => navigate('/second');
                return <Button id="second" onTap={() => go()}>2</Button>;
            }
            export default function App() {
                return <VStack id="root"><First /><Second /></VStack>;
            }
        "#;
    let screen = screen_of(&[("/app/main.tsx", tsx)]);
    let root = screen.root();
    let first = only_command_text(&root.children().get(0).unwrap());
    let second = only_command_text(&root.children().get(1).unwrap());
    assert!(first.contains("/first") && !first.contains("/second"), "{first}");
    assert!(second.contains("/second") && !second.contains("/first"), "{second}");
}

#[test]
fn test_an_imported_body_helper_passed_through_a_prop_never_writes_the_childs_state() {
    // Child lives in its own module. Whatever lowering the call gets, it
    // must not write Child's own `n`.
    let child = r#"
            export default function Child({ actions }) {
                const [n, setN] = useState(1000);
                return <Button id="bump" onTap={() => actions.bump()}>b</Button>;
            }
        "#;
    let main = r#"
            import Child from './Child';
            export default function App() {
                const [n, setN] = useState(0);
                const bump = () => setN(n + 7);
                return <VStack id="root"><Text id="t">{n}</Text><Child actions={{ bump }} /></VStack>;
            }
        "#;
    let screen = screen_of(&[("/app/main.tsx", main), ("/app/Child.tsx", child)]);
    let child = screen.root().children().get(1).unwrap();
    for action in child.actions().iter() {
        for cmd in action.commands().iter() {
            let text = format!("{cmd:?}");
            assert!(!text.contains("Child_0__n"), "wrote the child's state: {text}");
        }
    }
}
