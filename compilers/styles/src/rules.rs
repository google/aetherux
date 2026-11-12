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

//! The rule index: every transcoded rule with its selector, layer and source order.

use std::collections::{BTreeSet, HashMap};

use layout_rust_proto::{Layer, StyleClass, StyleLayerView, StyleSheetView};
use protobuf::Serialize as _;

use crate::cascade::LinkOptions;
use crate::intent::StyleIntent;

/// The CSS transcoder names a compound selector `.b.a` `ae_compound_a_b` (parts sorted).
pub const COMPOUND_PREFIX: &str = "ae_compound_";

/// Tag selectors the CSS transcoder accepts (`css.rs` `map_allowed_tag_selector`). The
/// transcoder stores them in the same namespace as class names.
const TAG_SELECTORS: &[&str] = &[
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "p",
    "span",
    "strong",
    "b",
    "em",
    "i",
    "u",
    "s",
    "del",
    "code",
    "pre",
    "blockquote",
    "hr",
    "small",
    "sub",
    "sup",
    "mark",
    "kbd",
    "br",
    "div",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "nav",
    "aside",
    "address",
    "hgroup",
    "search",
    "a",
    "dialog",
    "details",
    "summary",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "button",
    "form",
    "input",
    "textarea",
    "select",
    "label",
    "fieldset",
    "legend",
    "optgroup",
    "option",
    "datalist",
    "output",
    "progress",
    "meter",
    "img",
    "video",
    "audio",
    "iframe",
    "canvas",
    "svg",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "th",
    "td",
    "caption",
    "colgroup",
    "col",
];

/// What a rule's (pseudo-class-free) selector matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selector {
    /// `.name`
    Class(String),
    /// `.a.b`, as the transcoder's sorted, underscore-joined part list.
    Compound(String),
    /// An allow-listed tag (`h1`, `button`, …).
    Tag(String),
}

impl Selector {
    fn from_transcoded_name(name: &str) -> Self {
        if let Some(parts) = name.strip_prefix(COMPOUND_PREFIX) {
            Selector::Compound(parts.to_string())
        } else if TAG_SELECTORS.contains(&name) {
            Selector::Tag(name.to_string())
        } else {
            Selector::Class(name.to_string())
        }
    }

    /// The name the transcoder stored, which is also what today's resolver looks up.
    pub fn transcoded_name(&self) -> String {
        match self {
            Selector::Class(n) | Selector::Tag(n) => n.clone(),
            Selector::Compound(p) => format!("{COMPOUND_PREFIX}{p}"),
        }
    }
}

impl std::fmt::Display for Selector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Selector::Class(n) => write!(f, ".{n}"),
            Selector::Compound(p) => write!(f, ".{}", p.replace('_', ".")),
            Selector::Tag(n) => write!(f, "{n}"),
        }
    }
}

/// CSS specificity for the supported subset (no ids): `(classes + pseudo-classes, tags)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Specificity {
    pub classes: u16,
    pub tags: u16,
}

impl Specificity {
    /// The same selector with one more pseudo-class (`:hover`, `:disabled`, …).
    pub fn with_pseudo(self) -> Self {
        Self {
            classes: self.classes + 1,
            ..self
        }
    }
}

/// One transcoded rule: a selector and its typed partials (base plus one per state).
#[derive(Clone, Debug)]
pub struct Rule {
    pub selector: Selector,
    pub layer: Layer,
    /// Position in the order rules were added, which is stylesheet source order.
    pub order: u32,
    pub class: StyleClass,
    /// Where the rule came from, for the dump.
    pub source: String,
    /// The media query of the `@media` block the rule is in (`StyleClass.media`): the rule
    /// matches only while the query holds ([`StyleIntent::active_media`]).
    pub media: Option<String>,
}

/// A rule that matches a node.
#[derive(Clone, Copy, Debug)]
pub struct RuleMatch<'a> {
    pub rule: &'a Rule,
    pub specificity: Specificity,
    /// Position of the matching class in the node's class list (today's resolver orders rules
    /// in the same layer by it). Tag matches sort before every class.
    pub class_position: usize,
}

/// All rules, indexed by the name they match on.
#[derive(Clone, Debug, Default)]
pub struct RuleIndex {
    rules: Vec<Rule>,
    by_name: HashMap<String, Vec<usize>>,
    /// The rules inside `@media` blocks, by name. Kept apart so that one never stands in for
    /// the unconditional definition of its name.
    media_by_name: HashMap<String, Vec<usize>>,
}

impl RuleIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.rules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// Every class name a rule can match on: class selectors, the parts of compound
    /// selectors and the tag-named entries (the transcoder stores `.header` as `header`).
    /// A compound's parts are split on `_`, which over-approximates a class name that
    /// itself contains `_`.
    pub fn class_names(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for rule in &self.rules {
            match &rule.selector {
                Selector::Class(n) | Selector::Tag(n) => {
                    out.insert(n.clone());
                }
                Selector::Compound(parts) => {
                    out.extend(parts.split('_').filter(|p| !p.is_empty()).map(str::to_string));
                }
            }
        }
        out
    }

    /// Adds a whole sheet in the order today's resolver ingests it: loose classes, then layers.
    pub fn add_sheet(&mut self, sheet: StyleSheetView<'_>, source: &str) {
        for cls in sheet.classes() {
            self.add_class(cls.to_owned(), Layer::Unspecified, source);
        }
        for layer in sheet.layers() {
            self.add_layer(layer, source);
        }
    }

    /// Adds one layer's classes in source order. A class without its own layer inherits the
    /// layer's.
    pub fn add_layer(&mut self, layer: StyleLayerView<'_>, source: &str) {
        let layer_enum = layer.layer();
        for cls in layer.classes() {
            self.add_class(cls.to_owned(), layer_enum, source);
        }
    }

    /// Adds one class. `fallback_layer` applies when the class names none.
    pub fn add_class(&mut self, class: StyleClass, fallback_layer: Layer, source: &str) {
        let name = class.class_name().to_str().unwrap_or_default().to_string();
        if name.is_empty() || name == ":root" {
            return;
        }
        let layer =
            if class.layer() == Layer::Unspecified { fallback_layer } else { class.layer() };
        let media = class.media().to_str().unwrap_or_default();
        let media = (!media.is_empty()).then(|| media.to_string());
        let by_name = if media.is_some() { &mut self.media_by_name } else { &mut self.by_name };
        // The bundler lists each class both loose and inside its layer; an identical
        // redefinition changes nothing, so keep the first (with the most specific layer).
        if let Some(existing) = by_name.get(&name) {
            let bytes = class.serialize().unwrap_or_default();
            if let Some(&i) = existing
                .iter()
                .find(|&&i| self.rules[i].class.serialize().unwrap_or_default() == bytes)
            {
                let r = &mut self.rules[i];
                if r.layer == Layer::Unspecified {
                    r.layer = layer;
                }
                if layer == Layer::Unspecified || r.layer == layer {
                    return;
                }
            }
        }
        let index = self.rules.len();
        by_name.entry(name.clone()).or_default().push(index);
        self.rules.push(Rule {
            selector: Selector::from_transcoded_name(&name),
            layer,
            order: index as u32,
            class,
            source: source.to_string(),
            media,
        });
    }

    /// Every media query a rule is conditioned on, in first-appearance (source) order.
    pub fn media_queries(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for q in self.rules.iter().filter_map(|r| r.media.as_deref()) {
            if !out.contains(&q) {
                out.push(q);
            }
        }
        out
    }

    /// The media queries of the `@media` rules whose selectors match `intent`: the queries
    /// that can change its style.
    pub fn media_candidates(&self, intent: &StyleIntent, opts: &LinkOptions) -> BTreeSet<String> {
        if self.media_by_name.is_empty() {
            return BTreeSet::new();
        }
        let mut all = intent.clone();
        all.active_media = self.media_queries().into_iter().map(str::to_string).collect();
        self.matching(&all, opts).into_iter().filter_map(|m| m.rule.media.clone()).collect()
    }

    /// The rules that match `intent`, in index order.
    pub fn matching<'a>(&'a self, intent: &StyleIntent, opts: &LinkOptions) -> Vec<RuleMatch<'a>> {
        let mut out: Vec<RuleMatch<'a>> = Vec::new();
        let class_set: BTreeSet<&str> = intent.static_classes.iter().map(String::as_str).collect();
        // A literal lookup by the transcoded name, the way today's resolver matches. Without
        // `per_layer_definitions` only the last definition of a name counts, as there.
        // A rule inside `@media` matches only while its query holds.
        let active =
            |rule: &Rule| rule.media.as_ref().is_none_or(|q| intent.active_media.contains(q));
        let literal = |out: &mut Vec<RuleMatch<'a>>, name: &str, position: usize| {
            let chosen: &[usize] = match self.by_name.get(name) {
                Some(indices) if opts.per_layer_definitions => indices,
                Some(indices) => &indices[indices.len() - 1..],
                None => &[],
            };
            let media = self.media_by_name.get(name).map(Vec::as_slice).unwrap_or_default();
            for &i in chosen.iter().chain(media).filter(|&&i| active(&self.rules[i])) {
                out.push(RuleMatch {
                    rule: &self.rules[i],
                    specificity: Specificity {
                        classes: 1,
                        tags: 0,
                    },
                    class_position: position + 1,
                });
            }
        };
        for (position, class) in intent.static_classes.iter().enumerate() {
            literal(&mut out, class, position);
        }
        // The transcoder stores `.header` and `header` under the same name, so a name in the tag
        // allow-list is ambiguous. A node that lists the class matched it as a class above; a
        // node whose tag is the name (and that does not list it) matches it as a tag.
        if opts.tag_selectors {
            if let Some(tag) = intent.tag_name().filter(|t| !class_set.contains(t)) {
                let plain = self.by_name.get(tag).map(Vec::as_slice).unwrap_or_default();
                let media = self.media_by_name.get(tag).map(Vec::as_slice).unwrap_or_default();
                for &i in plain.iter().chain(media) {
                    if matches!(self.rules[i].selector, Selector::Tag(_)) && active(&self.rules[i])
                    {
                        out.push(RuleMatch {
                            rule: &self.rules[i],
                            specificity: Specificity {
                                classes: 0,
                                tags: 1,
                            },
                            class_position: 0,
                        });
                    }
                }
            }
        }
        if opts.compound_selectors && class_set.len() > 1 {
            for rule in self.rules.iter().filter(|r| active(r)) {
                if let Selector::Compound(parts) = &rule.selector {
                    if let Some(n) = compound_part_count(parts, &class_set) {
                        let position = intent
                            .static_classes
                            .iter()
                            .rposition(|c| parts.contains(c.as_str()))
                            .unwrap_or(0);
                        out.push(RuleMatch {
                            rule,
                            specificity: Specificity {
                                classes: n as u16,
                                tags: 0,
                            },
                            class_position: position + 1,
                        });
                    }
                }
            }
        }
        out.sort_by_key(|m| m.rule.order);
        out
    }
}

/// If `parts` (sorted class names joined by `_`) is made entirely of distinct classes from
/// `classes`, the number of parts. Class names may themselves contain `_`, so this segments
/// against the node's classes rather than splitting.
fn compound_part_count(parts: &str, classes: &BTreeSet<&str>) -> Option<usize> {
    fn go(rest: &str, classes: &BTreeSet<&str>, after: Option<&str>) -> Option<usize> {
        if rest.is_empty() {
            return Some(0);
        }
        for &c in classes {
            if after.is_some_and(|a| c <= a) {
                continue;
            }
            if let Some(tail) = rest.strip_prefix(c) {
                // The part must end the list, or be followed by `_` and at least one more part.
                let next = if tail.is_empty() {
                    Some("")
                } else {
                    tail.strip_prefix('_').filter(|n| !n.is_empty())
                };
                if let Some(n) = next.and_then(|next| go(next, classes, Some(c))) {
                    return Some(n + 1);
                }
            }
        }
        None
    }
    go(parts, classes, None).filter(|&n| n >= 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set<'a>(v: &[&'a str]) -> BTreeSet<&'a str> {
        v.iter().copied().collect()
    }

    #[test]
    fn compound_parts_are_segmented_against_the_node_classes() {
        assert_eq!(
            compound_part_count("btn_primary", &set(&["primary", "btn"])),
            Some(2)
        );
        assert_eq!(compound_part_count("btn_primary", &set(&["btn"])), None);
        // A class name containing `_`.
        assert_eq!(
            compound_part_count("card_title_x", &set(&["card_title", "x"])),
            Some(2)
        );
        assert_eq!(
            compound_part_count("a_b_c", &set(&["a", "b", "c", "d"])),
            Some(3)
        );
        // A single part is a plain class, not a compound.
        assert_eq!(compound_part_count("a", &set(&["a"])), None);
        // A trailing separator is not a part.
        assert_eq!(compound_part_count("a_", &set(&["a"])), None);
    }

    #[test]
    fn transcoded_names_classify_selectors() {
        assert_eq!(
            Selector::from_transcoded_name("card"),
            Selector::Class("card".into())
        );
        assert_eq!(
            Selector::from_transcoded_name("h1"),
            Selector::Tag("h1".into())
        );
        assert_eq!(
            Selector::from_transcoded_name("ae_compound_a_b"),
            Selector::Compound("a_b".into())
        );
        assert_eq!(Selector::Compound("a_b".into()).to_string(), ".a.b");
    }
}
