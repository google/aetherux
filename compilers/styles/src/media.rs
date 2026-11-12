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

//! `@media` rules (design doc §14 Q2).
//!
//! A rule inside `@media (min-width: 600px) { … }` (`StyleClass.media`) matches a node only
//! while its query holds. The queries whose rules match a node become **media inputs**:
//! synthetic classes `__ae_m<n>` that a `class=__ae_m<n>` binding on the query's state key
//! (`sys.media.<hash>`, the key `useMedia` reads) turns on. The node's `StyleSwitch` gets one
//! case per reachable combination of answers, so a rotation or resize is a case swap like any
//! class change: an id swap with dirty phases from the facet diff. The core needs nothing new:
//! it already evaluates every `UIScreen.media_queries` fallback on each environment change
//! (`publish_media_query_state`) and re-selects the cases of the bindings that read a changed
//! key.
//!
//! Which combinations are reachable is decided by sampling: a query's answer only changes at
//! its own thresholds, so evaluating every query at a sample per threshold region
//! ([`aether_style_kv::media::media_environments`]) and deduplicating the answer vectors gives
//! exactly the reachable ones -- `k + 1` cases for `k` nested `min-width` breakpoints, with no
//! breakpoint vocabulary assumed. A query that answers the same everywhere on mobile is not an
//! input: always true, its rules apply unconditionally; always false (a web-only feature such
//! as `hover` or `print`), they do not apply on Android and iOS. Web renders all of them as
//! real `@media` rules and ignores the synthetic classes.

use std::collections::{BTreeMap, BTreeSet};

use aether_style_kv::media::{
    compile_media_query, media_environments, media_query_state_key, CompiledMediaQuery,
};
use expr_rust_proto::Expr;
use layout_rust_proto::{MediaQuery, StateBinding, UINodeMut, UINodeView, UIScreen};
use protobuf::AsView as _;

use crate::cascade::LinkOptions;
use crate::intent::StyleIntent;
use crate::link::CLASS_BINDING_PREFIX;
use crate::rules::RuleIndex;

/// The prefix of the synthetic classes that stand for a node's media inputs.
pub const MEDIA_INPUT_PREFIX: &str = "__ae_m";

/// Whether `name` (with or without a leading dot) is a synthetic media-input class.
pub fn is_media_input_class(name: &str) -> bool {
    name.strip_prefix('.').unwrap_or(name).starts_with(MEDIA_INPUT_PREFIX)
}

/// The media queries that can change one node's style on Android and iOS.
#[derive(Clone, Debug, Default)]
pub struct MediaInputs {
    /// The queries whose answer varies, sorted; input `i` is class `__ae_m<i>`.
    queries: Vec<String>,
    /// The queries that hold in every environment.
    always: Vec<String>,
    /// Every reachable assignment of `queries`, all off first.
    assignments: Vec<Vec<bool>>,
}

impl MediaInputs {
    /// The inputs of a node whose cases resolve `intents`: the queries of the `@media` rules
    /// whose selectors match any of them.
    pub fn collect<'a>(
        intents: impl IntoIterator<Item = &'a StyleIntent>,
        index: &RuleIndex,
        opts: &LinkOptions,
    ) -> Self {
        let mut queries = BTreeSet::new();
        for intent in intents {
            queries.extend(index.media_candidates(intent, opts));
        }
        Self::for_queries(queries)
    }

    /// The inputs for `queries`, classified by sampling (see the module docs).
    pub fn for_queries(queries: impl IntoIterator<Item = String>) -> Self {
        // A query that is not a media query on mobile at all (`print`) never holds there.
        let compiled: Vec<(String, CompiledMediaQuery)> =
            queries.into_iter().filter_map(|q| compile_media_query(&q).map(|c| (q, c))).collect();
        if compiled.is_empty() {
            return Self::default();
        }
        let answers: BTreeSet<Vec<bool>> = media_environments(compiled.iter().map(|(_, c)| c))
            .iter()
            .map(|env| compiled.iter().map(|(_, c)| c.matches(env)).collect())
            .collect();
        let mut out = Self::default();
        let mut varying = Vec::new();
        for (j, (query, _)) in compiled.iter().enumerate() {
            if answers.iter().all(|a| a[j]) {
                out.always.push(query.clone());
            } else if answers.iter().any(|a| a[j]) {
                out.queries.push(query.clone());
                varying.push(j);
            }
        }
        let assignments: BTreeSet<Vec<bool>> =
            answers.iter().map(|a| varying.iter().map(|&j| a[j]).collect()).collect();
        out.assignments =
            if out.queries.is_empty() { Vec::new() } else { assignments.into_iter().collect() };
        out
    }

    /// Whether no query's answer varies.
    pub fn is_empty(&self) -> bool {
        self.queries.is_empty()
    }

    /// The number of reachable assignments (1 when there are no inputs).
    pub fn combinations(&self) -> usize {
        self.assignments.len().max(1)
    }

    /// Every reachable assignment, all off first; one empty assignment when there are no inputs.
    pub fn assignments(&self) -> Vec<Vec<bool>> {
        if self.assignments.is_empty() {
            vec![Vec::new()]
        } else {
            self.assignments.clone()
        }
    }

    /// The queries that hold under `on`: the always-true ones and the inputs that are on.
    pub fn active(&self, on: &[bool]) -> BTreeSet<String> {
        let varying = self.queries.iter().zip(on).filter(|(_, &is_on)| is_on).map(|(q, _)| q);
        self.always.iter().chain(varying).cloned().collect()
    }

    /// The queries that hold in every environment.
    pub fn always(&self) -> &[String] {
        &self.always
    }

    /// The queries whose answer varies.
    pub fn queries(&self) -> &[String] {
        &self.queries
    }

    /// The synthetic classes that are on under `on`.
    pub fn classes(&self, on: &[bool]) -> Vec<String> {
        (0..self.queries.len()).filter(|&i| on[i]).map(input_class).collect()
    }

    /// Stops enumerating the varying queries (their rules then do not apply on Android and
    /// iOS); the always-true ones still do.
    pub fn drop_inputs(&mut self) {
        self.queries.clear();
        self.assignments.clear();
    }

    /// Writes the inputs' `class=__ae_m<n>` bindings onto `node`, once their cases are in the
    /// node's `StyleSwitch`. [`crate::inputs::reset`] undoes it.
    pub fn write(&self, node: &mut UINodeMut<'_>) {
        for (i, query) in self.queries.iter().enumerate() {
            let mut b = StateBinding::new();
            b.set_key(format!("{CLASS_BINDING_PREFIX}{}", input_class(i)));
            let mut ast = Expr::new();
            ast.ident_expr_mut().set_name(media_query_state_key(query));
            b.set_ast(ast);
            node.state_bindings_mut().push(b);
        }
    }
}

fn input_class(i: usize) -> String {
    format!("{MEDIA_INPUT_PREFIX}{i}")
}

/// Adds to `screen.media_queries` an entry for every query a media input of its tree reads
/// (`index` maps the state keys back to query text), so that the core publishes their state
/// keys before the first frame. Entries already there (`useMedia`) are kept as they are.
pub fn register_media_queries(screen: &mut UIScreen, index: &RuleIndex) {
    fn used_keys(node: UINodeView<'_>, out: &mut BTreeSet<String>) {
        for b in node.state_bindings() {
            let key = b.key().to_str().unwrap_or_default();
            if key.strip_prefix(CLASS_BINDING_PREFIX).is_some_and(is_media_input_class) {
                out.insert(b.ast().ident_expr().name().to_str().unwrap_or_default().to_string());
            }
        }
        for child in node.children() {
            used_keys(child, out);
        }
    }
    if !screen.has_root() {
        return;
    }
    let mut used = BTreeSet::new();
    used_keys(screen.root().as_view(), &mut used);
    if used.is_empty() {
        return;
    }
    let by_key: BTreeMap<String, &str> =
        index.media_queries().into_iter().map(|q| (media_query_state_key(q), q)).collect();
    let registered: BTreeSet<String> = screen
        .media_queries()
        .iter()
        .map(|m| m.key().to_str().unwrap_or_default().to_string())
        .collect();
    for key in used.difference(&registered) {
        let Some(query) = by_key.get(key) else { continue };
        let Some(compiled) = compile_media_query(query) else { continue };
        let mut mq = MediaQuery::new();
        mq.set_key(key.clone());
        mq.set_query(query.to_string());
        mq.set_fallback(compiled.fallback_cel());
        screen.media_queries_mut().push(mq);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(queries: &[&str]) -> MediaInputs {
        MediaInputs::for_queries(queries.iter().map(|q| q.to_string()))
    }

    #[test]
    fn nested_breakpoints_cost_one_case_each() {
        let m = inputs(&["(min-width:600px)", "(min-width:900px)"]);
        assert_eq!(m.queries(), ["(min-width:600px)", "(min-width:900px)"]);
        assert_eq!(m.assignments(), vec![vec![false, false], vec![true, false], vec![true, true]]);
        assert_eq!(m.classes(&[true, false]), vec!["__ae_m0".to_string()]);
        assert_eq!(m.active(&[true, false]), BTreeSet::from(["(min-width:600px)".to_string()]));
    }

    #[test]
    fn constant_queries_are_not_inputs() {
        // `hover` is false on mobile, `min-width: 0` always holds, `print` is web-only.
        let m = inputs(&["(hover:hover)", "(min-width:0)", "print", "(orientation:landscape)"]);
        assert_eq!(m.queries(), ["(orientation:landscape)"]);
        assert_eq!(m.always(), ["(min-width:0)"]);
        assert_eq!(m.combinations(), 2);
        assert!(inputs(&["print"]).is_empty());
        assert_eq!(inputs(&[]).assignments(), vec![Vec::<bool>::new()]);
    }

    #[test]
    fn media_input_classes_are_recognized() {
        assert!(is_media_input_class(".__ae_m0") && !is_media_input_class("__ae_v0"));
    }
}
