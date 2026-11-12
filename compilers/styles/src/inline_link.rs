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

//! Linking screens that were built by hand rather than compiled.
//!
//! The mobile core styles nodes only through the linked `StyleTable`: the bundler and the server
//! run [`crate::link_tree`] over every screen they ship. A screen assembled in code (a benchmark
//! fixture, a test) carries its styles inline instead, as `layout_style` / `hover_style` /
//! `active_style` on each node. [`InlineLinker`] turns such screens into what the bundler would
//! have produced: each node's inline styles interned as a `StyleSet`, the node left with only its
//! set id, and one table that grows as more screens are linked, so screens linked one after the
//! other in a process share ids and the client can keep a single table loaded.
//!
//! It never ships in a client: the core does not depend on this crate. Benchmarks reach it through
//! the dev JNI library (`client/android/devtools`), tests directly.

use layout_rust_proto::StyleTable;

use crate::{native_wire_bytes, overlay, LinkFinding, RuleIndex, ScreenBytes, TableBuilder};

/// Links hand-built screens into one growing `StyleTable`.
pub struct InlineLinker {
    rules: RuleIndex,
    table: Option<StyleTable>,
}

impl Default for InlineLinker {
    fn default() -> Self {
        Self::with_rules(RuleIndex::new())
    }
}

impl InlineLinker {
    /// A linker for screens that only carry inline styles.
    pub fn new() -> Self {
        Self::default()
    }

    /// A linker that also resolves each node's `class_selectors` against `rules`, as the bundler
    /// does with the app's stylesheet: for compiled screens linked outside the bundler (the route
    /// goldens the client tests mount).
    pub fn with_rules(rules: RuleIndex) -> Self {
        Self { rules, table: None }
    }

    /// Links the serialized `UIScreen` `screen` (a dev-marked one too): every node's inline
    /// styles become sets of [`Self::table`], which grows by the styles no earlier screen
    /// interned. Returns the screen as native clients receive it (stripped for the wire, naming
    /// the table by hash) and the linker's findings, or `None` when `screen` is not a screen.
    pub fn link(&mut self, screen: &[u8]) -> Option<(Vec<u8>, Vec<LinkFinding>)> {
        let mut parsed = ScreenBytes::parse(screen)?;
        let mut builder = match &self.table {
            Some(app) => TableBuilder::extending(app),
            None => TableBuilder::new(),
        };
        let findings = parsed.link(&self.rules, &mut builder);
        let built = builder.finish();
        let table = match self.table.take() {
            // `built` extends `app`, so the overlay always applies; the fallback only guards
            // against a table that was replaced underneath.
            Some(app) => overlay(&app, &built).unwrap_or(app),
            None => built,
        };
        let hash = table.styles_hash().to_str().unwrap_or_default().to_string();
        self.table = Some(table);
        Some((native_wire_bytes(&parsed.finish(&hash)), findings))
    }

    /// Every style linked so far: load it into the client (`aether_load_style_table_bytes`)
    /// before mounting any screen [`Self::link`] returned. `None` before the first link.
    pub fn table(&self) -> Option<&StyleTable> {
        self.table.as_ref()
    }

    /// [`Self::table`] serialized; empty before the first link.
    pub fn table_bytes(&self) -> Vec<u8> {
        self.table
            .as_ref()
            .and_then(|t| protobuf::Serialize::serialize(t).ok())
            .map(|b| b.to_vec())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::{LayoutStyle, NodeType, UINode, UIScreen};
    use protobuf::Parse as _;

    fn screen(id: &str, bg: u32, pad: f32) -> Vec<u8> {
        let mut style = LayoutStyle::new();
        style.background_color_mut().set_argb(bg);
        style.set_flex_grow(pad);
        let mut child = UINode::new();
        child.set_id(format!("{id}_child"));
        child.set_type(NodeType::Text);
        child.set_layout_style(style.clone());
        let mut root = UINode::new();
        root.set_id(format!("{id}_root"));
        root.set_type(NodeType::Stack);
        root.set_layout_style(style);
        root.children_mut().push(child);
        let mut s = UIScreen::new();
        s.set_screen_id(id);
        s.set_root(root);
        protobuf::Serialize::serialize(&s).unwrap().to_vec()
    }

    fn parse(bytes: &[u8]) -> UIScreen {
        UIScreen::parse(bytes).expect("screen")
    }

    #[test]
    fn inline_styles_become_shared_sets_in_one_growing_table() {
        let mut linker = InlineLinker::new();
        assert!(linker.table().is_none());
        assert!(linker.table_bytes().is_empty());

        let (a, findings) = linker.link(&screen("a", 0xFF112233, 4.0)).unwrap();
        assert!(findings.is_empty());
        let a = parse(&a);
        let root = a.root();
        assert!(!root.has_layout_style(), "the inline style moved into the table");
        assert_ne!(root.style(), 0);
        assert_eq!(root.children().get(0).unwrap().style(), root.style(), "equal styles share");
        let sets_after_a = linker.table().unwrap().sets().len();
        assert_eq!(a.style_table_hash(), linker.table().unwrap().styles_hash());

        // A second screen with one new style and one already interned: ids stay stable and the
        // table grows by the new style only.
        let (b, _) = linker.link(&screen("b", 0xFF445566, 4.0)).unwrap();
        let b = parse(&b);
        let table = linker.table().unwrap();
        assert_eq!(table.sets().len(), sets_after_a + 1);
        assert_ne!(b.root().style(), root.style());
        let (again, _) = linker.link(&screen("c", 0xFF112233, 4.0)).unwrap();
        assert_eq!(parse(&again).root().style(), root.style());
        assert_eq!(linker.table().unwrap().sets().len(), sets_after_a + 1);
        let bg = crate::materialize(linker.table().unwrap(), b.root().style(), 0).unwrap();
        assert_eq!(bg.background_color().argb(), 0xFF445566);
        assert!(!linker.table_bytes().is_empty());
    }

    #[test]
    fn with_rules_resolves_class_selectors_like_the_bundler() {
        let mut card = layout_rust_proto::StyleClass::new();
        card.set_class_name("card");
        let mut base = LayoutStyle::new();
        base.background_color_mut().set_argb(0xFF0A0B0C);
        card.set_base_style(base);
        let mut sheet = layout_rust_proto::StyleSheet::new();
        sheet.classes_mut().push(card);
        let mut rules = RuleIndex::new();
        rules.add_sheet(protobuf::AsView::as_view(&sheet), "app");

        let mut root = UINode::new();
        root.set_id("root");
        root.set_type(NodeType::Stack);
        root.class_selectors_mut().push("card");
        let mut s = UIScreen::new();
        s.set_root(root);
        let bytes = protobuf::Serialize::serialize(&s).unwrap().to_vec();

        let mut linker = InlineLinker::with_rules(rules);
        let (linked, findings) = linker.link(&bytes).unwrap();
        assert!(findings.is_empty(), "{findings:?}");
        let linked = parse(&linked);
        assert!(linked.root().class_selectors().is_empty(), "stripped for the native wire");
        let style = crate::materialize(linker.table().unwrap(), linked.root().style(), 0).unwrap();
        assert_eq!(style.background_color().argb(), 0xFF0A0B0C);
        // Without the rules the class means nothing to the linker.
        let (plain, _) = InlineLinker::new().link(&bytes).unwrap();
        assert_eq!(parse(&plain).root().style(), 0);
    }

    #[test]
    fn rejects_bytes_that_are_not_a_screen() {
        assert!(InlineLinker::new().link(&[0xFF, 0xFF, 0xFF]).is_none());
    }
}
