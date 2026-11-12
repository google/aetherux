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

//! `<BottomSheet>` (a dialog presented as a sheet) and the tabs family
//! (`lower/tabs.rs`).
#![cfg(test)]

use super::*;
use layout_rust_proto::{DialogPresentation, UINodeView};

fn compile_root(tsx: &str) -> UIScreen {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("tabs.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    UIScreen::parse(&pb).expect("parse")
}

fn binding_keys(node: &UINodeView<'_>) -> Vec<String> {
    node.state_bindings()
        .iter()
        .map(|b| aether_style_kv::effective_binding_key(b).to_string())
        .collect()
}

/// Every node under `node`, depth first, `node` included.
fn walk<'v>(node: UINodeView<'v>, out: &mut Vec<UINodeView<'v>>) {
    out.push(node);
    for child in node.children().iter() {
        walk(child, out);
    }
}

fn with_role<'v>(root: UINodeView<'v>, role: &str) -> Vec<UINodeView<'v>> {
    let mut all = Vec::new();
    walk(root, &mut all);
    all.into_iter().filter(|n| n.a11y_role().to_str().unwrap_or("") == role).collect()
}

#[test]
fn test_bottom_sheet_is_a_dialog_presented_as_a_sheet() {
    let screen = compile_root(
        r#"
        export default function Demo() {
            const [showFilters, setShowFilters] = useState(false);
            return (
                <Box id="root">
                    <Button onClick={() => setShowFilters(true)}>Filters</Button>
                    <BottomSheet id="sheet" open={showFilters} peekFraction={0.5} scrimOpacity={0.4} dismissible autoDismissMs={4000}>
                        <Text>Filter options</Text>
                        <Button onClick={() => setShowFilters(false)}>Apply</Button>
                    </BottomSheet>
                </Box>
            );
        }
        "#,
    );
    let sheet = screen.root().children().get(1).unwrap();
    assert_eq!(sheet.r#type(), NodeType::Dialog);
    assert_eq!(sheet.dialog_presentation(), DialogPresentation::BottomSheet);
    assert_eq!(sheet.dialog_visible_key().to_str().unwrap(), "showFilters");
    assert!(sheet.dialog_modal());
    assert!(sheet.dialog_dismissible());
    assert_eq!(sheet.dialog_sheet_peek_fraction(), 0.5);
    assert!((sheet.dialog_scrim_opacity() - 0.4).abs() < 1e-6);
    assert_eq!(sheet.dialog_auto_dismiss_ms(), 4000);
    assert!(sheet.drawer_visible_key().is_empty());
}

#[test]
fn test_bottom_sheet_visible_key_names_the_state_key() {
    let screen = compile_root(
        r#"
        export default function Demo() {
            const [showFilterSheet, setShowFilterSheet] = useState(false);
            return (
                <Box id="root">
                    <BottomSheet visibleKey="showFilterSheet" modal dismissible>
                        <Text>Filter options</Text>
                    </BottomSheet>
                </Box>
            );
        }
        "#,
    );
    let sheet = screen.root().children().get(0).unwrap();
    assert_eq!(sheet.dialog_presentation(), DialogPresentation::BottomSheet);
    assert_eq!(sheet.dialog_visible_key().to_str().unwrap(), "showFilterSheet");
}

const TABS: &str = r#"
    export default function Demo() {
        const [tab, setTab] = useState('overview');
        return (
            <Box id="root">
                <Tabs value={tab} onChange={setTab} style={{gap: 8}}>
                    <TabList>
                        <Tab value="overview">Overview</Tab>
                        <Tab value="specs">Specs</Tab>
                    </TabList>
                    <TabPanel value="overview"><Text>Overview body</Text></TabPanel>
                    <TabPanel value="specs"><Text>Specs body</Text></TabPanel>
                </Tabs>
            </Box>
        );
    }
"#;

#[test]
fn test_tabs_lower_to_the_aria_tabs_pattern() {
    let screen = compile_root(TABS);
    let root = screen.root();
    let tabs = root.children().get(0).unwrap();
    assert_eq!(tabs.r#type(), NodeType::Stack);

    let lists = with_role(root, "tablist");
    assert_eq!(lists.len(), 1);
    let buttons = with_role(root, "tab");
    assert_eq!(buttons.len(), 2);
    for b in &buttons {
        assert_eq!(b.r#type(), NodeType::Button);
        assert!(
            binding_keys(b).iter().any(|k| k.to_ascii_lowercase().contains("selected")),
            "tab must bind its selection: {:?}",
            binding_keys(b)
        );
        assert!(!b.actions().is_empty(), "tab must select itself when pressed");
    }
    let panels = with_role(root, "tabpanel");
    assert_eq!(panels.len(), 2);
    for p in &panels {
        assert!(
            binding_keys(p).iter().any(|k| k == SPEC_CONDITIONAL_RENDER),
            "a panel renders only while its tab is selected: {:?}",
            binding_keys(p)
        );
    }
}

#[test]
fn test_tabs_without_values_use_their_index() {
    let screen = compile_root(
        r#"
        export default function Demo() {
            const [index, setIndex] = useState(0);
            return (
                <Box id="root">
                    <Tabs value={index} onChange={(i) => setIndex(i)}>
                        <TabList>
                            <Tab>One</Tab>
                            <Tab>Two</Tab>
                        </TabList>
                        <TabPanel><Text>First</Text></TabPanel>
                        <TabPanel><Text>Second</Text></TabPanel>
                    </Tabs>
                </Box>
            );
        }
        "#,
    );
    let root = screen.root();
    assert_eq!(with_role(root, "tab").len(), 2);
    assert_eq!(with_role(root, "tabpanel").len(), 2);
    for b in with_role(root, "tab") {
        assert!(!b.actions().is_empty());
    }
}

#[test]
fn test_a_tab_outside_tabs_takes_selected_and_on_click() {
    // Compose's `TabRow { Tab(selected = ..., onClick = ...) }` lowers here.
    let screen = compile_root(
        r#"
        export default function Demo() {
            const [index, setIndex] = useState(0);
            return (
                <Box id="root">
                    <TabList>
                        <Tab selected={index === 0} onClick={() => setIndex(0)}>One</Tab>
                        <Tab selected={index === 1} onClick={() => setIndex(1)}>Two</Tab>
                    </TabList>
                    <TabPanel selected={index === 0}><Text>First</Text></TabPanel>
                </Box>
            );
        }
        "#,
    );
    let root = screen.root();
    let tabs = with_role(root, "tab");
    assert_eq!(tabs.len(), 2);
    assert!(tabs.iter().all(|t| !t.actions().is_empty()));
    let panels = with_role(root, "tabpanel");
    assert_eq!(panels.len(), 1);
    assert!(binding_keys(&panels[0]).iter().any(|k| k == SPEC_CONDITIONAL_RENDER));
}

#[test]
fn test_tabs_without_value_is_an_error() {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let result = compile_tsx_with_sink(
        r#"
        export default function Demo() {
            return (
                <Box id="root">
                    <Tabs><TabList><Tab>One</Tab></TabList></Tabs>
                </Box>
            );
        }
        "#,
        Path::new("tabs.tsx"),
        &mut sink,
    );
    assert!(result.is_err() || sink.to_text().contains("`<Tabs>` needs a `value`"));
    assert!(sink.to_text().contains("`<Tabs>` needs a `value`"), "{}", sink.to_text());
}
