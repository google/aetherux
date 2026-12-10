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

//! AE1081: a fixed `itemHeight` on a ScrollView that a row's own main-axis size overrides.
#![cfg(test)]

use super::*;

/// Compiles `tsx` under Parity and returns its AE1081 findings.
fn scroll_item_size_findings(tsx: &str) -> Vec<AetherDiagnostic> {
    let mut sink = DiagnosticSink::new();
    let result = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("scroll.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    );
    assert!(result.is_ok(), "a warning does not fail the compile:\n{}", sink.to_text());
    sink.diagnostics().iter().filter(|d| d.code == "AE1081").cloned().collect()
}

/// AE1081: `itemHeight` is a fixed row height on a vertical ScrollView, and
/// a row's own `height` -- inline style, a layout attribute, or on a
/// `.map()` template's root -- wins over it. Reported once for the
/// ScrollView, naming those rows; not a row with only a width (the cross
/// axis), no size, a height equal to `itemHeight`, or out of flow.
#[test]
fn test_scroll_item_height_overridden_by_row_height_is_reported() {
    let tsx = r#"
            export default function Demo() {
                const [items, setItems] = useState(["a", "b"]);
                return (
                    <ScrollView id="list" itemHeight={56}>
                        <Box id="tall" style={{ height: 80 }} />
                        <Box id="plain" />
                        <Box id="wide" style={{ width: 200 }} />
                        <Box id="same" style={{ height: 56 }} />
                        <Box id="overlay" style={{ position: "absolute", height: 10 }} />
                        {items.map(item => <Box key={item} id="mapped" height={72} />)}
                    </ScrollView>
                );
            }
        "#;
    let found = scroll_item_size_findings(tsx);
    assert_eq!(found.len(), 1, "{found:#?}");
    let d = &found[0];
    assert_eq!(d.severity, aether_web_ssr::DiagnosticSeverity::Warning);
    assert_eq!(d.title, DiagnosticCode::ScrollItemSizeOverridden.default_title());
    assert!(d.message.contains("'tall'") && d.message.contains("'mapped'"), "{}", d.message);
    for quiet in ["'plain'", "'wide'", "'same'", "'overlay'"] {
        assert!(!d.message.contains(quiet), "{quiet}: {}", d.message);
    }
    assert!(d.message.contains("itemHeight={56}"), "{}", d.message);
    assert!(d.message.contains("vertical") && d.message.contains("height"), "{}", d.message);
    assert!(d.span.snippet.contains("itemHeight={56}"), "{:?}", d.span);
    let fix = d.suggested_fix.as_deref().unwrap_or("");
    assert!(fix.contains("Remove the height") && fix.contains("remove `itemHeight`"), "{fix}");
}

/// AE1081 on a horizontal ScrollView: the row size is a width, so a row's
/// own `width` is reported and its `height` (the cross axis) is not. The
/// axis is `layout_style.direction`, as the layout solver reads it, set by
/// the `direction` prop or an inline `flexDirection`.
#[test]
fn test_scroll_item_height_overridden_by_row_width_on_a_row_scroll() {
    for axis in [r#"direction="horizontal""#, r#"style={{ flexDirection: "row" }}"#] {
        let tsx = format!(
            r#"
            export default function Demo() {{
                return (
                    <ScrollView id="carousel" itemHeight={{120}} {axis}>
                        <Box id="card" style={{{{ width: 200 }}}} />
                        <Box id="tallcard" style={{{{ height: 300 }}}} />
                    </ScrollView>
                );
            }}
        "#
        );
        let found = scroll_item_size_findings(&tsx);
        assert_eq!(found.len(), 1, "{axis}: {found:#?}");
        let message = &found[0].message;
        assert!(message.contains("row 'card' "), "{axis}: {message}");
        assert!(!message.contains("'tallcard'"), "{axis}: {message}");
        assert!(
            message.contains("horizontal") && message.contains("own width"),
            "{axis}: {message}"
        );
    }
}

/// No AE1081 without `itemHeight`, nor when no row sets a main-axis size
/// (a vertical ScrollView whose rows set only widths, or nothing).
#[test]
fn test_scroll_item_height_not_reported_without_a_conflict() {
    let without_item_height = r#"
            export default function Demo() {
                return (
                    <ScrollView id="list">
                        <Box id="tall" style={{ height: 80 }} />
                    </ScrollView>
                );
            }
        "#;
    assert!(scroll_item_size_findings(without_item_height).is_empty());
    let no_main_size = r#"
            export default function Demo() {
                return (
                    <ScrollView id="list" itemHeight={56}>
                        <Box id="wide" style={{ width: 200 }} />
                        <Text>row</Text>
                        <Box id="plain" />
                    </ScrollView>
                );
            }
        "#;
    assert!(scroll_item_size_findings(no_main_size).is_empty());
}
