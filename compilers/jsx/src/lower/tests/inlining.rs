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

//! Component inlining: arrow and function-expression components, early-return guards, a
//! `switch` on a prop, hooks after a guard, components passed as props.
//!
//! Split out of `lower/tests/element.rs`; a child of `lower/tests.rs`, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_top_level_arrow_and_function_expression_components_inline() {
    let lib = r#"
        export const Chip = ({ label }) => <Text id="chip">{label}</Text>;
        export default ({ title }) => <Text id="banner">{title}</Text>;
    "#;
    let main = r#"
        import Banner, { Chip } from './lib';
        const Badge = ({ tone = 'info', children }) => (
            <Box id="badge" className={tone}>{children}</Box>
        );
        const Card = function({ heading }) {
            const prefix = 'Card: ';
            return <Text id="card">{prefix + heading}</Text>;
        };
        export default function App() {
            return (
                <VStack id="root">
                    <Badge><Text id="btxt">New</Text></Badge>
                    <Card heading="Stats" />
                    <Chip label="Tag" />
                    <Banner title="Welcome" />
                </VStack>
            );
        }
    "#;
    let files = [("/app/main.tsx", main), ("/app/lib.tsx", lib)];
    let (pb, diagnostics) = super::modules::compile_app(&files, CompilerProfile::Strict);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 4);
    assert_eq!(root.children().get(0).unwrap().id().to_str().unwrap(), "badge");
    assert_eq!(root.children().get(1).unwrap().id().to_str().unwrap(), "card");
    assert_eq!(root.children().get(2).unwrap().id().to_str().unwrap(), "chip");
    assert_eq!(root.children().get(3).unwrap().id().to_str().unwrap(), "banner");
}

#[test]
fn test_early_return_guards_in_component_body_desugar_to_conditional_branches() {
    let tsx = r#"
        function StatusCard({ error, ready }) {
            if (error) return null;
            if (!ready) {
                const msg = 'Loading...';
                return <Text id="loading">{msg}</Text>;
            }
            const label = 'Ready!';
            return <Text id="ready">{label}</Text>;
        }
        export default function App() {
            const [err] = useState(false);
            const [rdy] = useState(true);
            return (
                <Box id="root">
                    <StatusCard error={err} ready={rdy} />
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("early_return.tsx"),
        &mut sink,
        CompilerProfile::Strict,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    // `if (error) return null;` produces no branch node, `!ready` produces
    // `#loading`, and the main return produces `#ready`, both gated by `conditional_render`.
    assert_eq!(root.children().len(), 2);
    let loading = root.children().get(0).unwrap();
    let ready = root.children().get(1).unwrap();
    assert_eq!(loading.id().to_str().unwrap(), "loading");
    assert_eq!(ready.id().to_str().unwrap(), "ready");
    assert!(loading
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER));
    assert!(ready
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == SPEC_CONDITIONAL_RENDER));
}

/// Compiles `tsx` (permissive, scripting on): the screen, when the compile
/// produced one, and every finding.
fn compile_permissive(tsx: &str) -> (Option<UIScreen>, Vec<AetherDiagnostic>) {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_scripting_and_trust(
        tsx,
        Path::new("components.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
        true,
        false,
    );
    let screen = pb.ok().map(|pb| UIScreen::parse(&pb).expect("Protobuf parse failed"));
    (screen, sink.diagnostics().to_vec())
}

/// Every node under (and including) `node`, depth first.
fn all_nodes<'v>(
    node: layout_rust_proto::UINodeView<'v>,
    out: &mut Vec<layout_rust_proto::UINodeView<'v>>,
) {
    out.push(node);
    for child in node.children().iter() {
        all_nodes(child, out);
    }
}

#[test]
fn test_switch_on_a_prop_passed_under_its_own_name_compiles() {
    // M2 audit: `<Switchy mode={mode} />` with `switch (mode)` in Switchy
    // resolved `mode` to the prop, whose value is the caller's `mode`,
    // which it resolved in Switchy's scope again -- a stack overflow.
    let tsx = r#"
        function Switchy({ mode }) {
            switch (mode) {
                case 'a': return <Text id="a">A</Text>;
                default: return <Text id="d">D</Text>;
            }
        }
        export default function App() {
            const [mode] = useState('a');
            return <Box id="root"><Switchy mode={mode} /><Switchy mode="a" /></Box>;
        }
    "#;
    let (screen, diagnostics) = compile_permissive(tsx);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let screen = screen.expect("compiles");
    let root = screen.root();
    let ids: Vec<String> =
        root.children().iter().map(|c| c.id().to_str().unwrap().to_string()).collect();
    // The state-driven instance keeps both cases, guarded; the static one
    // folds to its `case 'a'` alone.
    assert_eq!(ids.len(), 3, "{ids:?}");
    assert!(is_guarded(&root.children().get(0).unwrap()));
    assert!(is_guarded(&root.children().get(1).unwrap()));
    assert!(!is_guarded(&root.children().get(2).unwrap()), "{:?}", root.children().get(2));
}

#[test]
fn test_locals_of_components_that_are_never_rendered_are_not_reported() {
    // M2 audit: AE1051 fired for the locals (including branch-local
    // `const`s) of a component that is declared but never rendered: the
    // identifier audit saw a body the walk never lowered.
    let tsx = r#"
        function Unused({ items }) {
            const count = items.length;
            return <Text id="count">{count}</Text>;
        }
        function Branchy({ cond }) {
            if (cond) {
                const label = 'A';
                return <Text id="ba">{label}</Text>;
            }
            const other = 'B';
            return <Text id="bb">{other}</Text>;
        }
        export default function App() {
            const [cond] = useState(true);
            return <Box id="root"><Branchy cond={cond} /></Box>;
        }
    "#;
    let (_, diagnostics) = compile_permissive(tsx);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn test_hooks_after_a_guard_warn_and_hooks_in_a_branch_are_errors() {
    // M2: guards made it possible to write a hook after an early return
    // (a warning: it runs, but React would not run it on every render) or
    // inside a returning branch (an error: the branch has no state of its
    // own).
    let tsx = r#"
        function Late({ error }) {
            if (error) return <Text id="e">{error}</Text>;
            const [n] = useState(0);
            return <Text id="n">{n}</Text>;
        }
        function InBranch({ flag }) {
            if (flag) {
                const [m] = useState(1);
                return <Text id="m">{m}</Text>;
            }
            return <Text id="z">z</Text>;
        }
        export default function App() {
            const [error] = useState('');
            const [flag] = useState(true);
            return <Box id="root"><Late error={error} /><InBranch flag={flag} /></Box>;
        }
    "#;
    let (_, diagnostics) = compile_permissive(tsx);
    let hooks: Vec<&AetherDiagnostic> = diagnostics
        .iter()
        .filter(|d| d.code == "AE1071" && d.message.contains("useState"))
        .collect();
    assert_eq!(hooks.len(), 2, "{diagnostics:?}");
    assert_eq!(hooks[0].severity, aether_web_ssr::DiagnosticSeverity::Warning, "{:?}", hooks[0]);
    assert!(hooks[0].message.contains("after an early `return`"), "{:?}", hooks[0]);
    assert_eq!(hooks[1].severity, aether_web_ssr::DiagnosticSeverity::Error, "{:?}", hooks[1]);
}

#[test]
fn test_component_passed_as_a_prop_renders_at_the_tag() {
    // M4: `<Icon />` where `Icon` is a prop: passed directly, forwarded two
    // levels, defaulted in the destructuring, chosen by a ternary in the
    // caller, and chosen by a local `const`.
    let tsx = r#"
        function StarIcon({ size }) { return <Text id="star">{`star ${size}`}</Text>; }
        function CheckIcon({ size }) { return <Text id="check">{`check ${size}`}</Text>; }
        function PlusIcon({ size }) { return <Text id="plus">{`plus ${size}`}</Text>; }
        function ActionButton({ icon: Icon = PlusIcon, label }) {
            return <Button id={`btn_${label}`}><Icon size={16} /><Text>{label}</Text></Button>;
        }
        function Middle({ icon }) { return <ActionButton icon={icon} label="mid" />; }
        function Outer({ icon }) { return <Middle icon={icon} />; }
        export default function App() {
            const [saved] = useState(false);
            const Icon = saved ? CheckIcon : PlusIcon;
            return (
                <Box id="root">
                    <ActionButton icon={StarIcon} label="star" />
                    <Outer icon={StarIcon} />
                    <ActionButton label="default" />
                    <ActionButton icon={saved ? CheckIcon : PlusIcon} label="ternary" />
                    <Icon size={12} />
                </Box>
            );
        }
    "#;
    let (screen, diagnostics) = compile_permissive(tsx);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let screen = screen.expect("compiles");
    let root = screen.root();
    // The icon ids each instance renders, with whether each is guarded.
    let icons_under = |node: layout_rust_proto::UINodeView<'_>| -> Vec<(String, bool)> {
        let mut nodes = Vec::new();
        all_nodes(node, &mut nodes);
        nodes
            .iter()
            .filter_map(|n| {
                let id = n.id().to_str().unwrap();
                ["star", "check", "plus"]
                    .iter()
                    .find(|icon| {
                        id == **icon
                            || id.ends_with(&format!("_{icon}"))
                            || id.ends_with(&format!("/{icon}"))
                    })
                    .map(|icon| (icon.to_string(), is_guarded(n)))
            })
            .collect()
    };
    let children: Vec<_> = root.children().iter().collect();
    assert_eq!(children.len(), 6, "{root:?}");
    assert_eq!(icons_under(children[0]), vec![("star".to_string(), false)]);
    assert_eq!(icons_under(children[1]), vec![("star".to_string(), false)]);
    assert_eq!(icons_under(children[2]), vec![("plus".to_string(), false)]);
    assert_eq!(
        icons_under(children[3]),
        vec![("check".to_string(), true), ("plus".to_string(), true)]
    );
    // `const Icon = saved ? CheckIcon : PlusIcon` at the root: both,
    // guarded, as siblings.
    assert_eq!(icons_under(children[4]), vec![("check".to_string(), true)]);
    assert_eq!(icons_under(children[5]), vec![("plus".to_string(), true)]);
}
