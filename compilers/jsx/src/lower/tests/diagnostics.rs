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

//! Diagnostics: the identifier audit (`AE1050`/`AE1051`), the severity taxonomy per profile, the
//! catalog and abort invariants, the parse and entry-point failures, string handlers (`AE1011`),
//! salvage rules, component-name and node-id tags.
//!
//! Split out of `lower/tests.rs` (Stage 2.2); a child of that module, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_bare_legacy_global_emits_ae1050() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            export default function LegacyGlobals() {
                const onTap = () => {
                    haptic('success');
                    clipboard.writeText('hello');
                };
                return (
                    <Button onClick={onTap}>Tap</Button>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("legacy.tsx"), &mut sink);

    let haptic_diag = sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1050" && d.message.contains("haptic"))
        .expect("Missing AE1050 for bare 'haptic'");
    // Error, not Warning. It was a warning only while the prelude still
    // installed these names on `globalThis`; with the installs gone the
    // reference throws at run time, so anything softer than an error would
    // be telling the developer their broken screen is fine.
    assert_eq!(haptic_diag.severity, DiagnosticSeverity::Error);
    // The trailing 's' matters: asserting on "Aether.haptic" would pass on
    // the old singular spelling too, since it is a prefix of the new one.
    assert!(
        haptic_diag.message.contains("Aether.haptics"),
        "AE1050 must name the replacement, not just the problem: {}",
        haptic_diag.message
    );
    assert!(
        haptic_diag.suggested_fix.as_ref().unwrap().contains("Aether.haptics"),
        "AE1050 suggested fix must be actionable"
    );

    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE1050" && d.message.contains("clipboard")),
        "Missing AE1050 for bare 'clipboard'"
    );
}

#[test]
fn test_ae1050_is_silent_when_the_developer_declares_the_name() {
    // The entire point of retiring these ambient globals is that the names
    // become available to application developers. If AE1050 fired on a
    // developer's own `const camera`, the change would have made things
    // worse rather than better.
    let tsx = r#"
            export default function OwnNames() {
                const camera = { label: 'my own camera object' };
                const session = { id: 42 };
                const show = () => {
                    setStatus(camera.label + session.id);
                };
                return (
                    <Button onClick={show}>Show</Button>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("own_names.tsx"), &mut sink);

    let offenders: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1050")
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        offenders.is_empty(),
        "AE1050 fired on names the module declares itself: {:?}",
        offenders
    );
}

#[test]
fn test_unreachable_component_local_emits_ae1051() {
    use aether_web_ssr::DiagnosticSeverity;
    // The silent-empty bug, reduced. `measure()` is a call, so the
    // compiler cannot reach `width` without calling it a second time for
    // `height` -- which it refuses to do. The names stay unbound and the
    // lifted expression carries a reference that cannot resolve.
    //
    // Before AE1051 this compiled clean and rendered nothing at all: not
    // an error, not a warning, not a console message. Just a missing
    // number.
    let tsx = r#"
            export default function Sizes() {
                const { width, height } = measure();
                return (
                    <Box id="root">
                        <Text>{width}</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let result = compile_tsx_with_sink(tsx, Path::new("sizes.tsx"), &mut sink);

    let diag = sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1051" && d.message.contains("width"))
        .expect("Missing AE1051 for an unreachable component local");
    // Error, not Warning. There is no reading under which this code does
    // what the author meant, so letting the build pass would only defer
    // the discovery to whoever opens the screen.
    assert_eq!(diag.severity, DiagnosticSeverity::Error);
    // The message must name the *cause*. "'width' is declared inside the
    // component" is true of every working local too, and reads as though
    // the author wrote something invalid -- they wrote ordinary React.
    assert!(
        diag.message.contains("destructuring") && diag.message.contains("measure()"),
        "AE1051 must name the initializer it could not see through: {:?}",
        diag.message
    );
    // And it must show the spelling that does work, with the property the
    // author actually asked for.
    assert!(
        diag.suggested_fix.as_ref().map_or(false, |f| f.contains("{measure().width}")),
        "AE1051 must show the direct read that would work: {:?}",
        diag.suggested_fix
    );
    assert!(result.is_err(), "An unreachable expression must fail the build");
}

#[test]
fn test_locals_declared_inside_a_handler_are_not_ae1051() {
    // Regression: AE1051 used to fire on `next` here.
    //
    // `next` is block-scoped and not at module scope, which is exactly the
    // shape of the component-body local the diagnostic hunts for -- but it
    // is declared *inside* the expression, so it is lifted along with the
    // handler and resolves normally. This is ordinary React, and because
    // AE1051 is an Error it failed the whole build.
    //
    // It is also not a corner case: it broke 17 expressions across the
    // reference app's studio screen alone, which in turn made the screen
    // vanish from the conformance corpus.
    let tsx = r#"
            export default function Toggle() {
                const [theme, setTheme] = useState('light');
                return (
                    <Box id="root">
                        <Button onClick={() => {
                            const next = theme === 'light' ? 'dark' : 'light';
                            setTheme(next);
                        }}>Flip</Button>
                        <Box>{items.map((item, idx) => {
                            const label = idx + ': ' + item;
                            return <Text>{label}</Text>;
                        })}</Box>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("toggle.tsx"), &mut sink);

    let offenders: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1051")
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        offenders.is_empty(),
        "Locals declared inside a JSX expression must not be reported: {offenders:?}"
    );
}

#[test]
fn test_ae1051_still_explains_plain_unreachable_locals() {
    // The non-destructured half of AE1051, kept honest now that the
    // destructuring case has its own wording.
    //
    // A `let` with no initializer is the clearest remaining case: there is
    // no value to bind at build time, and assigning to it later happens
    // inside the component, which has already returned by the time the
    // expression runs. Everything the author could do about that is in the
    // generic fix text, so that text has to stay.
    let tsx = r#"
            export default function Report() {
                let total;
                return (
                    <Box id="root">
                        <Text>{total}</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("report.tsx"), &mut sink);

    let diag = sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1051" && d.message.contains("total"))
        .expect("Missing AE1051 for an uninitialized component local");
    assert!(
        diag.message.contains("declared inside the component"),
        "The generic AE1051 message must survive: {:?}",
        diag.message
    );
    assert!(
        diag.suggested_fix.as_ref().map_or(false, |f| f.contains("module scope")),
        "The generic AE1051 fix text must survive: {:?}",
        diag.suggested_fix
    );
}

#[test]
fn test_ae1051_is_silent_for_reachable_names() {
    // Four shapes that all look like component locals to scope analysis
    // and are all perfectly reachable in practice. Each one is a way this
    // diagnostic could have made working code uncompilable.
    let tsx = r#"
            const TAX = 0.08;
            function label(n) { return 'Total: ' + n; }

            export default function Cart() {
                const [price, setPrice] = useState(10);
                const subtitle = 'Your cart';
                return (
                    <Box id="root">
                        <Text>{subtitle}</Text>
                        <Text>{price * TAX}</Text>
                        <Text>{label(price)}</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("cart.tsx"), &mut sink);

    let offenders: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1051")
        .map(|d| d.message.as_str())
        .collect();
    assert!(offenders.is_empty(), "AE1051 fired on names that resolve fine: {:?}", offenders);
}

#[test]
fn test_forbidden_globals_document_and_window() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            export default function BadScreen() {
                const el = document.getElementById("bad");
                const win = window.location;
                return (
                    <Box id="box">
                        <Text>Hello</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("test.tsx"), &mut sink);
    assert!(sink.error_count() >= 2);
    let doc_diag = sink
        .diagnostics()
        .iter()
        .find(|d| d.message.contains("document"))
        .expect("Missing document diag");
    assert_eq!(doc_diag.code, "AE1003");
    assert_eq!(doc_diag.severity, DiagnosticSeverity::Error);
    assert!(doc_diag.suggested_fix.as_ref().unwrap().contains("Direct DOM/window manipulation"));

    let win_diag = sink
        .diagnostics()
        .iter()
        .find(|d| d.message.contains("window"))
        .expect("Missing window diag");
    assert_eq!(win_diag.code, "AE1003");
    assert_eq!(win_diag.severity, DiagnosticSeverity::Error);
}

#[test]
fn test_syntax_error_emits_fatal() {
    use aether_web_ssr::DiagnosticSeverity;
    let bad_tsx = "export default function Broken() { return <Box>Unclosed; }";
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let res = compile_tsx_with_sink(bad_tsx, Path::new("broken.tsx"), &mut sink);
    assert!(res.is_err());
    assert!(sink.has_fatal());
    assert_eq!(sink.fatal_count(), 1);
    let diag = &sink.diagnostics()[0];
    assert_eq!(diag.code, "AE1001");
    assert_eq!(diag.severity, DiagnosticSeverity::Fatal);
}

/// The string entry points parse by the path's extension, as the file
/// ones always did: `<number>x` is a type assertion in a `.ts` file and
/// an unclosed element in a `.tsx` one; a type annotation is TypeScript,
/// which a `.jsx` file does not have. They used to parse everything as
/// TSX whatever the path said.
#[test]
fn test_string_entry_points_parse_by_the_paths_extension() {
    let parse_errors = |source: &str, path: &str| {
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let _ = compile_tsx_with_sink(source, Path::new(path), &mut sink);
        sink.diagnostics()
            .iter()
            .filter(|d| d.code == "AE1001")
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
    };

    let assertion =
        "const n = <number>(1 as unknown);\nexport default function App() { return null; }\n";
    assert!(
        parse_errors(assertion, "screen.ts").is_empty(),
        "{:?}",
        parse_errors(assertion, "screen.ts")
    );
    assert!(!parse_errors(assertion, "screen.tsx").is_empty());

    let annotated =
        "export default function App() { const n: number = 1; return <Text>{n}</Text>; }\n";
    assert!(
        parse_errors(annotated, "screen.tsx").is_empty(),
        "{:?}",
        parse_errors(annotated, "screen.tsx")
    );
    assert!(!parse_errors(annotated, "screen.jsx").is_empty());
    // No extension to go by: TSX, as before.
    assert!(
        parse_errors(annotated, "screen").is_empty(),
        "{:?}",
        parse_errors(annotated, "screen")
    );
}

#[test]
fn test_missing_default_export_emits_fatal_ae1005() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            export function NonDefault() {
                return (
                    <Box id="main">
                        <Text>Hello</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let res = compile_tsx_with_sink(tsx, Path::new("test.tsx"), &mut sink);
    assert!(res.is_err());
    assert!(sink.has_fatal());
    let diag = sink.diagnostics().iter().find(|d| d.code == "AE1005").expect("Missing AE1005");
    assert_eq!(diag.severity, DiagnosticSeverity::Fatal);
    assert!(diag.message.contains("default"));
}

#[test]
fn test_error_taxonomy_rules() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            import lodash from 'lodash';
            import React, { useEffect } from 'react';

            export default function ErrorDemo() {
                const [count, setCount] = useState(0);
                useEffect(() => {
                    console.log("Count changed:", count);
                }, [count]);
                useLayoutEffect(() => {});
                ReactDOM.createPortal(null, null);
                indexedDB.open("testDB");

                return (
                    <Box id="root">
                        <Button onClick="alert('raw string')">Click</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("errors.tsx"), &mut sink);

    // Verify AE1004 (Unbundled module import)
    assert!(sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE1004" && d.severity == DiagnosticSeverity::Error));

    // Verify AE1002 (Unsupported React hooks / ReactDOM APIs)
    assert!(sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE1002" && d.message.contains("useLayoutEffect")));
    assert!(sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE1002" && d.message.contains("createPortal")));
    // The reactive effect, whose setup (a `console.log`) has no typed form, is
    // AE2107: it cannot become a lifecycle watcher.
    assert!(sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE2107" && d.message.contains("useEffect")));

    // Verify AE1003 (Forbidden global: indexedDB)
    assert!(sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE1003" && d.message.contains("indexedDB")));

    // Verify AE1011 (String-based event handler)
    assert!(sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE1011" && d.message.contains("alert('raw string')")));
}

#[test]
fn test_warn_taxonomy_rules() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            export default function WarnDemo() {
                return (
                    <Box
                        id="root"
                        contentEditable={true}
                        dangerouslySetInnerHTML={{ __html: "<b>hi</b>" }}
                        onMouseEnter={() => {}}
                        onWheel={() => {}}
                        style={{
                            cursor: "pointer",
                            userSelect: "none",
                            width: "50vw",
                            height: "100vh",
                        }}
                    >
                        <Text>Warn Content</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("warn.tsx"), &mut sink);

    // Verify AE1014 (Desktop-only pointer events ignored on mobile)
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1014"
        && d.severity == DiagnosticSeverity::Warning
        && d.message.contains("onMouseEnter")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1014"
        && d.severity == DiagnosticSeverity::Warning
        && d.message.contains("onWheel")));

    // Verify AE1020 (Web-only HTML attributes discarded)
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1020"
        && d.severity == DiagnosticSeverity::Warning
        && d.message.contains("contentEditable")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1020"
        && d.severity == DiagnosticSeverity::Warning
        && d.message.contains("dangerouslySetInnerHTML")));

    // Verify AE1024 (Tier 2B layout-divergent CSS properties trigger AE1024; Tier 2A Additive
    // properties like cursor/userSelect do not)
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1024" && d.message.contains("cursor")));
    assert!(!sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE1024" && d.message.contains("userSelect")));

    // Verify AE1025 no longer triggers because vw/vh are first-class typed DimensionValue variants
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1025"));
}

#[test]
fn test_suggest_taxonomy_rules() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r##"
            import { useState } from 'aether';
            import { Trans, useTranslation } from 'react-i18next';
            import { useNavigate } from 'react-router-dom';
            import { TouchableOpacity, StyleSheet, View } from 'react-native';

            export default function SuggestDemo() {
                const [query, setQuery] = useState("");
                const { t } = useTranslation();
                const items = ["Apple", "Banana"];
                const nav = useNavigate();

                useEffect(() => { console.log(query); }, []);

                window.alert("Welcome");
                window.scrollTo(0, 100);
                document.title = "New Title";
                localStorage.getItem("token");
                sessionStorage.setItem("key", "val");

                const onDevice = () => {
                    navigator.clipboard;
                    navigator.vibrate;
                    navigator.share;
                };

                return (
                    <Box
                        id="root"
                        align="center"
                        class="container-class"
                        onCopy={() => {}}
                        onPaste={() => {}}
                        style={{
                            display: "flex",
                            flexDirection: "row",
                            backgroundColor: "#ff5500",
                        }}
                    >
                        <hr size="2" />
                        <Button id="btn1" onclick={() => {}} onClick={() => Aether.navigate('/next')}>Next</Button>
                        <Text text="Direct Text Prop">Hello</Text>
                        <Input id="in1" value={query} onChange={(e) => setQuery(e.target.value)} />
                        <input type="checkbox" id="chk" />
                        <input type="date" id="dt" />
                        <select id="sel" />
                        <div style={{ overflow: "scroll" }}>
                            <Text>Scrollable</Text>
                        </div>
                        {items.map(item => (
                            <Text id={item}>{item}</Text>
                        ))}
                    </Box>
                );
            }
        "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("suggest.tsx"), &mut sink);

    // Verify AE1012 (Direct text prop on <Text> reclassified to suggestion)
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1012"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("text")));

    // Verify AE1027 (useEffect with empty deps reclassified to suggestion)
    assert!(sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE1027" && d.severity == DiagnosticSeverity::Suggestion));

    // Verify AE1028 (Browser device globals reclassified to suggestion)
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1028"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("navigator.clipboard")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1028"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("navigator.vibrate")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1028"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("navigator.share")));

    // Verify AE1030 (Hardcoded hex color)
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1030"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("#ff5500")));

    // AE1031 (Unnecessary Closure in Event Handler) is retired: arrow-wrapped
    // navigation is idiomatic React/TSX and must not emit a finding.
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1031"));

    // Verify AE1032 (Redundant ambient import from 'aether' / 'react-i18next')
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1032"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("useState")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1032"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("useTranslation")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1032"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("Trans")));

    // Verify AE1033 (Prefer HStack for row flex Box)
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1033"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("<HStack>")));

    // Verify AE1034 (Salvaged web global converted: alert, scrollTo, title, localStorage,
    // sessionStorage)
    assert!(sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE1034" && d.severity == DiagnosticSeverity::Suggestion));

    // Verify AE1035 (Web clipboard event converted)
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1035" && d.message.contains("onCopy")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1035" && d.message.contains("onPaste")));

    // Verify AE1036 (Deprecated web attributes auto-converted)
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1036" && d.message.contains("align")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1036" && d.message.contains("class")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1036" && d.message.contains("size")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1036" && d.message.contains("onclick")));

    // Verify AE1037 (Missing key in mapped loop)
    assert!(sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE1037" && d.severity == DiagnosticSeverity::Suggestion));

    // AE1038 (ManualInputSetter) is retired: controlled `value` + `onChange`
    // is standard React/TSX and lowers to `input_state_key` automatically.
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1038"));

    // Verify AE1039 (useRouter over useNavigate)
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1039"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("useRouter")));

    // Verify AE1053 (Prefer Aether idiomatic alternatives to React Native / Expo)
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1053"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("react-native")));

    // Verify AE1041 (Prefer native Aether primitives over verbose HTML: checkbox, date, select, div
    // scroll)
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1041"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("<Checkbox>")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1041"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("<DatePicker>")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1041"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("<Picker>")));
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1041"
        && d.severity == DiagnosticSeverity::Suggestion
        && d.message.contains("<ScrollView>")));
}

/// A `parity` compile that fails on one error while carrying earlier
/// suggestions must name the error first and tag every line with its
/// severity. The demo routes were misdiagnosed for exactly this reason:
/// the old summary listed the sink in emission order with no severity, so
/// the `react-native` import *suggestion* on line 16 read as the cause of a
/// failure that was really an unimported component on line 193.
#[test]
fn failure_summary_lists_errors_first_with_severity_tags() {
    let tsx = r#"
            import { TouchableOpacity } from 'react-native';
            export default function Screen() {
                return (
                    <Box id="root">
                        <NotImportedWidget />
                    </Box>
                );
            }
        "#;
    let err = compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Parity)
        .expect_err("an unimported uppercase tag is an error under parity");
    let lines: Vec<&str> = err.lines().collect();
    assert!(
        lines[0].starts_with("error[AE1047]: ") && lines[0].contains("NotImportedWidget"),
        "first line must be the aborting error, got: {}",
        lines[0]
    );
    assert!(
        lines.iter().any(|l| l.starts_with("suggestion[AE1053]: ")),
        "the react-native suggestion is still reported, after the error: {}",
        err
    );
    let first_suggestion = lines.iter().position(|l| l.starts_with("suggestion[")).unwrap();
    let last_error = lines.iter().rposition(|l| l.starts_with("error[")).unwrap();
    assert!(last_error < first_suggestion, "errors precede suggestions: {}", err);
    assert!(
        lines.iter().all(|l| l.starts_with("error[")
            || l.starts_with("suggestion[")
            || l.starts_with("warning[")
            || l.starts_with("fatal[")),
        "every line carries a severity tag: {}",
        err
    );
    // `permissive` keeps compiling: the same error is reported but does not abort.
    assert!(compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive).is_ok());
}

/// A component that renders nothing is AE1060 at the function, fatal in
/// every profile, with the catalog's title and page. It used to be a bare
/// `Err(String)` that surfaced as AE1000 "Compilation Failure".
#[test]
fn component_without_jsx_return_is_ae1060() {
    let cases = [
        "export default function App() {\n    const x = 1;\n}\n",
        "export default function App() {\n    return;\n}\n",
    ];
    for tsx in cases {
        for profile in
            [CompilerProfile::Permissive, CompilerProfile::Parity, CompilerProfile::Strict]
        {
            let mut sink = DiagnosticSink::new();
            let result =
                compile_tsx_with_sink_and_profile(tsx, Path::new("no_jsx.tsx"), &mut sink, profile);
            assert!(result.is_err(), "nothing to render under {profile:?}: {tsx}");
            let diag =
                sink.diagnostics().iter().find(|d| d.code == "AE1060").unwrap_or_else(|| {
                    panic!("AE1060 expected under {profile:?}, got:\n{}", sink.to_text())
                });
            assert_eq!(diag.severity, DiagnosticSeverity::Fatal);
            assert_eq!(diag.title, DiagnosticCode::ComponentReturnsNoJsx.default_title());
            assert_eq!(
                diag.doc_url.as_deref(),
                Some(DiagnosticCode::ComponentReturnsNoJsx.default_doc_url().as_str())
            );
            assert!(diag.message.contains("never returns a JSX expression"), "{}", diag.message);
            assert!(!diag.explanation.is_empty(), "the fatal explains what a component is");
            assert!(
                diag.span.line == 1 && diag.span.snippet.contains("function App()"),
                "spanned at the function, got {:?}",
                diag.span
            );
            assert!(
                sink.diagnostics().iter().all(|d| d.code != "AE1000"),
                "no stand-in:\n{}",
                sink.to_text()
            );
        }
    }
}

/// Legacy web constructs the compiler rewrites (`align`, `onCopy`) are
/// suggestions under `parity` and `permissive`, where the build succeeds,
/// and warnings under `strict`, where the same findings fail it. Before
/// 5.3 two lint paths fired for each: this one, and a second family that
/// said "disallowed in strict mode" at warning severity in every profile.
#[test]
fn legacy_web_attributes_escalate_only_in_strict() {
    let tsx = r#"
            export default function App() {
                const [copied, setCopied] = useState(false);
                return (
                    <Box>
                        <Text align="center" onCopy={() => setCopied(true)}>{copied ? 'copied' : 'copy me'}</Text>
                    </Box>
                );
            }
        "#;
    for (profile, severity, compiles) in [
        (CompilerProfile::Permissive, DiagnosticSeverity::Suggestion, true),
        (CompilerProfile::Parity, DiagnosticSeverity::Suggestion, true),
        (CompilerProfile::Strict, DiagnosticSeverity::Warning, false),
    ] {
        let mut sink = DiagnosticSink::new();
        let result =
            compile_tsx_with_sink_and_profile(tsx, Path::new("legacy.tsx"), &mut sink, profile);
        assert_eq!(result.is_ok(), compiles, "under {profile:?}:\n{}", sink.to_text());
        for (code, needle) in [("AE1036", "'align'"), ("AE1035", "'onCopy'")] {
            let found: Vec<_> = sink
                .diagnostics()
                .iter()
                .filter(|d| d.code == code && d.message.contains(needle))
                .collect();
            assert_eq!(
                found.len(),
                1,
                "exactly one {code} for {needle} under {profile:?}:\n{}",
                sink.to_text()
            );
            assert_eq!(found[0].severity, severity, "{code} under {profile:?}");
            assert!(
                found[0].span.snippet.contains(needle.trim_matches('\'')),
                "spanned at the attribute: {:?}",
                found[0].span
            );
        }
        assert!(
            sink.diagnostics().iter().all(|d| !d.message.contains("disallowed in strict mode")),
            "the duplicate lint family is gone:\n{}",
            sink.to_text()
        );
    }
}

/// AE1019 names the element and what it became, is spanned at the opening
/// tag, and is a warning in every profile: `parity` and `permissive`
/// still build the lowered layout, `strict` refuses it.
#[test]
fn non_standard_element_is_ae1019_with_span_and_replacement() {
    let tsx = "export default function App() {\n    return (\n        <Box>\n            <template id=\"t\">x</template>\n            <math>1 + 1</math>\n        </Box>\n    );\n}\n";
    for (profile, compiles) in [
        (CompilerProfile::Permissive, true),
        (CompilerProfile::Parity, true),
        (CompilerProfile::Strict, false),
    ] {
        let mut sink = DiagnosticSink::new();
        let result =
            compile_tsx_with_sink_and_profile(tsx, Path::new("elements.tsx"), &mut sink, profile);
        assert_eq!(result.is_ok(), compiles, "under {profile:?}:\n{}", sink.to_text());
        for (line, tag, replacement) in [(4, "template", "Box"), (5, "math", "Html")] {
            let diag = sink
                .diagnostics()
                .iter()
                .find(|d| d.code == "AE1019" && d.message.contains(&format!("<{tag}>")))
                .unwrap_or_else(|| {
                    panic!("AE1019 for <{tag}> under {profile:?}, got:\n{}", sink.to_text())
                });
            assert_eq!(diag.severity, DiagnosticSeverity::Warning, "<{tag}> under {profile:?}");
            assert_eq!(
                diag.message,
                format!("<{tag}> is not an Aether component; it was lowered to <{replacement}>.")
            );
            assert_eq!(
                diag.suggested_fix.as_deref(),
                Some(format!("Use <{replacement}> instead.").as_str())
            );
            assert_eq!(diag.title, DiagnosticCode::NonStandardElementLowered.default_title());
            assert_eq!(
                diag.span.line, line,
                "<{tag}> spanned at its opening tag, got {:?}",
                diag.span
            );
            assert!(diag.span.snippet.contains(&format!("<{tag}")), "{:?}", diag.span);
        }
    }
}

/// A spread child of `<Html>` is an AE1015 like any other non-string
/// child. It used to be rejected without a diagnostic, so `parity` failed
/// with nothing in the sink but the abort itself.
#[test]
fn html_spread_child_is_ae1015() {
    let tsx = "export default function App() {\n    const [parts] = useState(['<b>a</b>']);\n    return <Html>{...parts}</Html>;\n}\n";
    for (profile, compiles) in
        [(CompilerProfile::Permissive, true), (CompilerProfile::Parity, false)]
    {
        let mut sink = DiagnosticSink::new();
        let result =
            compile_tsx_with_sink_and_profile(tsx, Path::new("spread.tsx"), &mut sink, profile);
        assert_eq!(result.is_ok(), compiles, "under {profile:?}:\n{}", sink.to_text());
        let diag = sink
            .diagnostics()
            .iter()
            .find(|d| d.code == "AE1015")
            .unwrap_or_else(|| panic!("AE1015 under {profile:?}, got:\n{}", sink.to_text()));
        assert_eq!(diag.severity, DiagnosticSeverity::Error);
        assert!(
            diag.message.starts_with("Spread children are not supported inside <Html>"),
            "{}",
            diag.message
        );
        assert_eq!(diag.component_name.as_deref(), Some("Html"));
        assert_eq!(diag.span.line, 3, "{:?}", diag.span);
        assert!(diag.span.snippet.contains("{...parts}"), "{:?}", diag.span);
        assert!(
            sink.diagnostics().iter().all(|d| d.code != "AE1000"),
            "no stand-in:\n{}",
            sink.to_text()
        );
    }
}

/// Every abort is explained by a fatal or an error already in the sink.
/// The driver's AE1000 "stopped without reporting why" is reserved for
/// compiler bugs; none of the ordinary failure paths reach it.
#[test]
fn every_abort_is_explained_by_the_sink() {
    let cases = [
        ("export const answer = 42;\n", "AE1005"),
        ("export default function App() {\n    return <Box;\n}\n", "AE1001"),
        ("export default function App() {\n    const x = 1;\n}\n", "AE1060"),
        (
            "export default function App() {\n    return <Box><NotImportedWidget /></Box>;\n}\n",
            "AE1047",
        ),
        ("export default function App() {\n    return <Html>{...missing}</Html>;\n}\n", "AE1015"),
    ];
    for (tsx, code) in cases {
        let mut sink = DiagnosticSink::new();
        let result = compile_tsx_with_sink(tsx, Path::new("abort.tsx"), &mut sink);
        assert!(result.is_err(), "{tsx}");
        assert!(sink.has_fatal() || sink.error_count() > 0, "{tsx}\n{}", sink.to_text());
        assert!(
            sink.diagnostics().iter().any(|d| d.code == code),
            "{tsx}\nexpected {code}, got:\n{}",
            sink.to_text()
        );
        assert!(
            sink.diagnostics().iter().all(|d| d.code != "AE1000"),
            "{tsx}\nno stand-in:\n{}",
            sink.to_text()
        );
        assert!(
            sink.diagnostics().iter().all(|d| DiagnosticCode::from_str_opt(&d.code).is_some()),
            "{tsx}\nevery code is in the catalog:\n{}",
            sink.to_text()
        );
    }
}

/// The catalog is the one source of a finding's code, title and
/// documentation page. Across a compile that trips most of the lint
/// rules, every diagnostic is a catalog code, carries that code's title
/// (AE1047 alone names the component in its title) and links to
/// `DOCS_BASE_URL/<page>`; none carries a legacy `aether.dev` link.
#[test]
fn every_diagnostic_comes_from_the_catalog() {
    let tsx = r#"
            import { View } from 'react-native';
            export default function App() {
                const [items, setItems] = useState(['a', 'b']);
                return (
                    <Box style={{ color: '#ff5500' }}>
                        <template id="t">x</template>
                        <Text text="hello" align="center" popover="auto" onCopy={() => setItems([])} />
                        {items.map(item => <Text>{item}</Text>)}
                        <NotImportedWidget />
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("catalog.tsx"), &mut sink);
    let codes: std::collections::BTreeSet<&str> =
        sink.diagnostics().iter().map(|d| d.code.as_str()).collect();
    for expected in
        ["AE1012", "AE1019", "AE1020", "AE1030", "AE1035", "AE1036", "AE1037", "AE1047", "AE1053"]
    {
        assert!(
            codes.contains(expected),
            "{expected} fires on this source, got {codes:?}:\n{}",
            sink.to_text()
        );
    }
    for d in sink.diagnostics() {
        let code = DiagnosticCode::from_str_opt(&d.code)
            .unwrap_or_else(|| panic!("{} is not a catalog code", d.code));
        assert!(!d.title.is_empty(), "{}: empty title", d.code);
        if code != DiagnosticCode::UnresolvedImportedComponent {
            assert_eq!(d.title, code.default_title(), "{}", d.code);
        }
        assert_eq!(d.doc_url.as_deref(), Some(code.default_doc_url().as_str()), "{}", d.code);
        assert!(
            d.doc_url.as_deref().unwrap().starts_with(aether_web_ssr::DOCS_BASE_URL),
            "{}",
            d.code
        );
        assert!(!d.doc_url.as_deref().unwrap().contains("aether.dev/"), "{}: legacy link", d.code);
    }
}

/// `onClick="..."` is text, and text is never a handler: AE1011 and no
/// action -- not a script payload when the app scripts, not an AE2101
/// when it does not, trusted or untrusted. The strict profiles refuse
/// the compile; Permissive compiles through with the handler dropped.
#[test]
fn text_event_handlers_are_rejected_in_every_mode() {
    let tsx = r#"
            export default function App() {
                return <Button id="b" onClick="doSomething()">Go</Button>;
            }
        "#;
    for scripting in [true, false] {
        for trusted in [true, false] {
            let mut sink = DiagnosticSink::new();
            let bytes = compile_tsx_with_sink_profile_scripting_and_trust(
                tsx,
                Path::new("string_handler.tsx"),
                &mut sink,
                CompilerProfile::Permissive,
                scripting,
                trusted,
            )
            .expect("permissive compiles through errors");
            let screen = UIScreen::parse(&bytes).expect("parse UIScreen");
            let label = format!("scripting={scripting} trusted={trusted}");
            assert!(screen.root().actions().is_empty(), "{label}: {:?}", screen.root().actions());
            assert!(screen.script_module().is_empty(), "{label}");
            let ae1011: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1011").collect();
            assert_eq!(ae1011.len(), 1, "{label}: reported once: {}", sink.to_text());
            let d = ae1011[0];
            assert_eq!(d.severity, aether_web_ssr::DiagnosticSeverity::Error, "{label}");
            assert_eq!(d.title, DiagnosticCode::StringEventHandler.default_title(), "{label}");
            assert!(
                d.message.contains("'onClick' is the text 'doSomething()'")
                    && d.message.contains("dropped"),
                "{label}: {}",
                d.message
            );
            assert_eq!(d.span.line, 3, "{label}: {:?}", d.span);
            assert!(d.span.snippet.contains("onClick=\"doSomething()\""), "{label}: {:?}", d.span);
            assert!(
                d.suggested_fix.as_deref().unwrap_or("").contains("onTap={() =>"),
                "{label}: {d:?}"
            );
            assert!(
                !sink.diagnostics().iter().any(|d| d.code == "AE2101" || d.code == "AE2102"),
                "{label}: text never reaches the script tier: {}",
                sink.to_text()
            );
        }
    }
    for profile in [CompilerProfile::Parity, CompilerProfile::Strict] {
        let err = compile_tsx_to_protobuf_with_profile(tsx, profile)
            .expect_err("an error aborts the strict profiles");
        assert!(err.contains("error[AE1011]"), "{profile:?}: {err}");
    }
}

/// Every way text can reach a handler attribute is the one AE1011: a
/// `{"..."}` container, a constant that folds to a string, the
/// lowercase HTML spelling, the valueless form and a number. None of
/// them builds an action, a script payload or a gesture key, and none
/// is reported twice.
#[test]
fn every_text_form_of_a_handler_is_the_same_ae1011() {
    let tsx = r#"
            export default function App() {
                const SRC = "Aether.navigate('/x')";
                const [n, setN] = useState(0);
                return (
                    <Box id="root">
                        <Button id="a" onTap={"doA()"}>a</Button>
                        <Button id="b" onTap={SRC}>b</Button>
                        <Button id="c" onclick="doC()">c</Button>
                        <Button id="d" onTap>d</Button>
                        <Button id="e" onTap={1}>e</Button>
                        <Box id="f" onLongPress={() => setN(n + 1)} onDrag="dragX" />
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let bytes = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("text_forms.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .expect("permissive compiles through errors");
    let screen = UIScreen::parse(&bytes).expect("parse UIScreen");
    let root = screen.root();
    for i in 0..5 {
        let child = root.children().get(i).unwrap();
        assert!(child.actions().is_empty(), "child {i}: {:?}", child.actions());
    }
    let drag = root.children().get(5).unwrap();
    assert!(
        drag.actions().iter().all(|a| a.trigger().to_str().unwrap() != "onDrag"),
        "{:?}",
        drag.actions()
    );
    assert!(
        drag.gesture().drag_x_key().is_empty(),
        "text never becomes a drag key: {:?}",
        drag.gesture()
    );
    assert!(
        drag.gesture().on_long_press().is_empty(),
        "deprecated on_long_press string field must not be written: {:?}",
        drag.gesture()
    );
    assert!(
        drag.actions().iter().any(|a| a.trigger().to_str().unwrap() == "onLongPress"),
        "onLongPress action survives: {:?}",
        drag.actions()
    );
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(!module.contains("doA") && !module.contains("doC"), "{module}");

    let messages: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1011")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(messages.len(), 6, "one report per attribute: {}", sink.to_text());
    let expect = |needle: &str| {
        assert!(messages.iter().any(|m| m.contains(needle)), "missing {needle:?} in {messages:#?}");
    };
    expect("'onTap' is the text 'doA()'");
    expect("'onTap' is the text 'Aether.navigate('/x')'");
    expect("'onClick' is the text 'doC()'");
    expect("'onTap' has no value");
    expect("'onTap' is the text '1'");
    expect("'onDrag' is the text 'dragX'");
    let drag_fix = sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1011" && d.message.contains("'onDrag'"))
        .and_then(|d| d.suggested_fix.clone())
        .unwrap_or_default();
    assert!(drag_fix.contains("dragXKey"), "{drag_fix}");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE2101"), "{}", sink.to_text());
}

#[test]
fn test_salvaged_location_and_environment_checks() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            export default function LocationDemo() {
                const isWeb = typeof window !== 'undefined';
                const isNotWeb = typeof window === 'undefined';
                const hasDoc = typeof document !== 'undefined';
                const hasLoc = typeof location !== 'undefined';
                const path = window.location.pathname;
                const locPath = location.pathname;
                const href = location.href;
                const isStudio = location.pathname.includes('/studio');

                const handleReload = () => {
                    window.location.reload();
                };

                const handleDirectReload = () => {
                    location.reload();
                };

                return (
                    <Box id="root">
                        <Text>{path}</Text>
                        <Text>{locPath}</Text>
                        <Button id="btn1" onClick={() => window.location.reload()}>Reload</Button>
                        <Button id="btn2" onClick={() => location.reload()}>Direct Reload</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let wire_bytes = compile_tsx_with_sink(tsx, Path::new("location_demo.tsx"), &mut sink)
        .expect("compilation failed");
    let screen = layout_rust_proto::UIScreen::parse(&wire_bytes).expect("parse UIScreen failed");

    // Zero AE1003 errors:
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE1003"),
        "Expected no AE1003 errors, found: {:?}",
        sink.diagnostics().iter().filter(|d| d.code == "AE1003").collect::<Vec<_>>()
    );

    // AE1034 suggestions emitted:
    let ae1034s: Vec<_> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1034" && d.severity == DiagnosticSeverity::Suggestion)
        .collect();
    assert!(!ae1034s.is_empty(), "Expected AE1034 suggestions");

    // Verify specific suggestions:
    assert!(ae1034s
        .iter()
        .any(|d| d.message.contains("location.pathname") || d.message.contains("location")));
    assert!(ae1034s
        .iter()
        .any(|d| d.message.contains("typeof window") || d.message.contains("typeof")));
    assert!(ae1034s
        .iter()
        .any(|d| d.message.contains("native command") || d.message.contains("reload")));

    // Verify screen compilation:
    assert_eq!(screen.screen_id().to_str().unwrap(), "/location_demo");
}

#[test]
fn test_diagnostic_component_name_and_node_id_tags() {
    let tsx = r#"
            export default function TargetDemo() {
                return (
                    <Box id="root" style={{ float: "left" }}>
                        <Text text="Hello World" />
                        <Input value="test" onChange={() => {}} />
                        <Button onclick={() => Aether.navigate('/home')}>Click</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("target_demo.tsx"), &mut sink);

    let expected_id = |seq: usize| -> String {
        let mut buf = [0u8; 8];
        aether_common::base62::node_id_seq(b"/target_demo", seq, &mut buf).to_string()
    };

    // Verify AE1024 on Box
    let box_diag =
        sink.diagnostics().iter().find(|d| d.code == "AE1024").expect("AE1024 not found");
    assert_eq!(box_diag.component_name.as_deref(), Some("Box"));
    assert_eq!(box_diag.node_id.as_deref(), Some(expected_id(1).as_str()));

    // Verify AE1012 on Text
    let text_diag =
        sink.diagnostics().iter().find(|d| d.code == "AE1012").expect("AE1012 not found");
    assert_eq!(text_diag.component_name.as_deref(), Some("Text"));
    assert_eq!(text_diag.node_id.as_deref(), Some(expected_id(2).as_str()));

    // Verify retired AE1038 is not emitted on Input
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1038"));

    // Verify AE1036 on Button (and that retired AE1031 is not emitted)
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1031"));
    let btn_diag =
        sink.diagnostics().iter().find(|d| d.code == "AE1036").expect("AE1036 not found");
    assert_eq!(btn_diag.component_name.as_deref(), Some("Button"));
    assert_eq!(btn_diag.node_id.as_deref(), Some(expected_id(4).as_str()));

    // Verify Studio JSON serialization includes component_name and node_id
    let studio_json = sink.to_studio_diagnostics("target_demo.tsx");
    let box_json = studio_json.iter().find(|j| j["code"] == "AE1024").expect("box_json not found");
    assert_eq!(box_json["component_name"], "Box");
    assert_eq!(box_json["node_id"], expected_id(1));
}

#[test]
fn test_control_flow_at_the_top_of_a_component_body_is_reported() {
    // The body walk binds constants, hoists functions and lowers the
    // `return`; an `if`, a loop, a `try` or a block at the top level is
    // skipped. That used to pass without a finding, so `if (loading) return
    // <Spinner />` rendered the main tree unconditionally and nothing said
    // why. Each such statement is `AE1071` now, pointing at its keyword;
    // type-level declarations and `;` stay silent, and the first top-level
    // `return` is the one lowered (the last used to be), with a function
    // declared after it still hoisted.
    let tsx = r#"
            export default function App() {
                const [loading] = useState(false);
                type Shape = { n: number };
                ;
                if (loading) { later(); }
                for (const n of [1, 2]) { later(); }
                try { later(); } catch (e) {}
                { later(); }
                return <Box id="main"><Button id="b" onTap={() => later()}>go</Button></Box>;
                return <Text id="unreachable">never</Text>;
                function later() { return 1; }
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let permissive = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("flow.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    );
    assert!(permissive.is_ok(), "permissive ships the tree: {:?}", sink.diagnostics());
    let findings: Vec<(&str, usize, &str)> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1071")
        .map(|d| (d.message.as_str(), d.span.length, d.span.snippet.trim()))
        .collect();
    assert_eq!(findings.len(), 4, "{findings:#?}");
    let heads: Vec<(&str, usize)> = findings
        .iter()
        .map(|(message, length, _)| {
            let kind = message.trim_start_matches('`');
            (&kind[..kind.find('`').unwrap_or(kind.len())], *length)
        })
        .collect();
    assert_eq!(heads, vec![("if", 2), ("for", 3), ("try", 3), ("block", 1)]);
    for (message, _, snippet) in &findings {
        assert!(message.contains("at the top level of `App` is skipped"), "{message}");
        assert!(message.ends_with("runs or renders."), "{message}");
        assert!(
            snippet.starts_with("if")
                || snippet.starts_with("for")
                || snippet.starts_with("try")
                || snippet.starts_with('{'),
            "{snippet}"
        );
    }
    for d in sink.diagnostics().iter().filter(|d| d.code == "AE1071") {
        assert_eq!(d.severity, aether_web_ssr::DiagnosticSeverity::Error, "{d:?}");
    }

    // The first `return` is the tree, and `later`, declared after it, is
    // still a helper the handler reaches.
    let screen = UIScreen::parse(&permissive.unwrap_or_default()).expect("Protobuf parse failed");
    assert_eq!(screen.root().id(), "main", "{screen:?}");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(module.contains("later"), "{module}");

    // `parity` (the default) refuses an error.
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    assert!(compile_tsx_with_sink(tsx, Path::new("flow.tsx"), &mut sink).is_err());
}

/// AE1084: a style value, a style operand, a bound style prop or a class
/// list chosen by a ternary on the theme is one suggestion per attribute, at
/// the attribute's expression -- whichever way the theme is read
/// (`useTheme()`, `useColorScheme()`, a constant derived from either). The
/// value still lowers, so every profile compiles it.
#[test]
fn a_theme_ternary_in_a_style_is_one_ae1084_per_attribute() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            export default function App() {
                const theme = useTheme();
                const scheme = useColorScheme();
                const isDark = theme === 'dark';
                return (
                    <Box id="root">
                        <Box id="value" style={{ backgroundColor: theme === 'dark' ? '#111111' : '#ffffff', color: theme === 'dark' ? '#eeeeee' : '#222222', padding: 8 }} />
                        <Box id="operand" style={isDark ? { opacity: 0.5 } : { opacity: 1 }} />
                        <Box id="scheme" style={[{ padding: 4 }, scheme === 'dark' && { borderColor: '#333333' }]} />
                        <Box id="prop" backgroundColor={theme === 'dark' ? '#000000' : '#ffffff'} />
                        <Text id="cls" className={theme === 'dark' ? 'ink-dark' : 'ink-light'}>x</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("theme.tsx"), &mut sink);
    let findings: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1084").collect();
    let nodes: Vec<&str> = findings.iter().map(|d| d.node_id.as_deref().unwrap_or("")).collect();
    assert_eq!(nodes, ["value", "operand", "scheme", "prop", "cls"], "{}", sink.to_text());
    for d in &findings {
        assert_eq!(d.severity, DiagnosticSeverity::Suggestion, "{d:?}");
        assert_eq!(d.title, "Theme Ternary in Style");
        assert!(d.message.starts_with("`sys.theme` ternary in "), "{}", d.message);
        assert!(d.message.contains("`modes.dark`"), "{}", d.message);
        assert!(d.message.contains("`modes.highContrast`"), "{}", d.message);
        assert!(d.span.line > 0 && d.span.length > 0, "{d:?}");
    }
    assert!(findings[4].message.contains("ternary in `className`"), "{}", findings[4].message);
    assert!(findings[0].span.snippet.contains("backgroundColor"), "{:?}", findings[0].span);

    assert!(compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Parity).is_ok());
    assert!(compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Strict).is_ok());
}

/// A ternary on anything but the theme -- component state, a prop -- is
/// what `StyleSwitch` is for, and a theme read that chooses nothing (a
/// token reference, a static style) is not a ternary: neither is AE1084.
#[test]
fn a_style_ternary_on_other_state_is_not_ae1084() {
    let tsx = r#"
            export default function App() {
                const theme = useTheme();
                const [on, setOn] = useState(false);
                return (
                    <Box id="root" style={{ backgroundColor: 'var(--color-surface)' }}>
                        <Box id="state" style={{ opacity: on ? 1 : 0.5 }} onTap={() => setOn(!on)} />
                        <Text id="cls" className={on ? 'on' : 'off'}>x</Text>
                        <Text id="label">{theme === 'dark' ? 'Dark' : 'Light'}</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("state.tsx"), &mut sink);
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1084"), "{}", sink.to_text());
}

/// AE1086: a style value, a bound style prop or a class list that reads a
/// `useMedia` result is one suggestion per attribute: an `@media` rule does the
/// same with precomputed cases on mobile and native CSS on web. Behavior
/// (what renders) may branch on `useMedia` freely.
#[test]
fn a_use_media_result_in_a_style_is_one_ae1086_per_attribute() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            export default function App() {
                const wide = useMedia('(min-width: 600px)');
                return (
                    <Box id="root">
                        <Box id="value" style={{ padding: wide ? 24 : 8, margin: wide ? 8 : 0 }} />
                        <Box id="prop" backgroundColor={wide ? '#000000' : '#ffffff'} />
                        <Text id="cls" className={wide ? 'wide' : 'narrow'}>x</Text>
                        {wide && <Text id="behavior">Only on wide screens</Text>}
                        <Text id="label">{wide ? 'Wide' : 'Narrow'}</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("media.tsx"), &mut sink);
    let findings: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1086").collect();
    let nodes: Vec<&str> = findings.iter().map(|d| d.node_id.as_deref().unwrap_or("")).collect();
    assert_eq!(nodes, ["value", "prop", "cls"], "{}", sink.to_text());
    for d in &findings {
        assert_eq!(d.severity, DiagnosticSeverity::Suggestion, "{d:?}");
        assert_eq!(d.title, "Media Query in Style");
        assert!(d.message.starts_with("`useMedia` in "), "{}", d.message);
        assert!(d.message.contains("`@media`"), "{}", d.message);
        assert!(d.span.line > 0 && d.span.length > 0, "{d:?}");
    }
    assert!(findings[2].message.contains("in `className`"), "{}", findings[2].message);
    assert!(compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Strict).is_ok());
}
