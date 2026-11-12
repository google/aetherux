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

//! Microbenchmark and tests for objects in state: what a dotted read of one
//! field costs, and how many bindings a change to one field wakes.
//!
//! Run (ignored by default, so it never slows the suite):
//!
//! ```text
//! bazel test -c opt //core:aether_core_test \
//!   --test_output=streamed --test_arg=--ignored --test_arg=structured_state_bench
//! ```
//!
//! A binding "wakes" when a key it read is among the keys the store published
//! for the write, which is how `UIViewportState::reconcile_changed_keys` picks
//! the bindings to re-evaluate.

use crate::ast_evaluator::{json_to_proto_ast, AstEvaluator, EvaluatedValue};
use crate::StateStore;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

/// Fields of the benchmark object (`form.f0` .. `form.f{FIELDS-1}`).
pub(crate) const FIELDS: usize = 200;

fn ident(name: &str) -> crate::ProtoExpr {
    json_to_proto_ast(&serde_json::json!({"identExpr": {"name": name}}))
}

/// `{f0: {v: 0, label: "field 0"}, ...}`, with `f{bump}.v` set to `-1`.
pub(crate) fn form(bump: Option<usize>) -> EvaluatedValue {
    let mut fields = HashMap::with_capacity(FIELDS);
    for i in 0..FIELDS {
        let v = if Some(i) == bump { -1.0 } else { i as f64 };
        let mut inner = HashMap::new();
        inner.insert("v".to_string(), EvaluatedValue::Number(v));
        inner.insert("label".to_string(), EvaluatedValue::String(format!("field {i}")));
        fields.insert(format!("f{i}"), EvaluatedValue::Object(inner));
    }
    EvaluatedValue::Object(fields)
}

/// The keys each of `FIELDS` bindings (`form.f{i}.v`) reads, and the number of
/// those bindings a write that changes only `form.f7.v` wakes.
pub(crate) fn bindings_woken_by_one_field_change(store: &Arc<StateStore>) -> usize {
    store.set_evaluated_state("form".to_string(), form(None));
    let mut evaluator = AstEvaluator::new(Arc::clone(store));
    let mut reads: Vec<HashSet<String>> = Vec::with_capacity(FIELDS);
    for i in 0..FIELDS {
        let value = evaluator.evaluate(&ident(&format!("form.f{i}.v"))).unwrap();
        assert_eq!(value, EvaluatedValue::Number(i as f64));
        reads.push(evaluator.last_read_keys().iter().cloned().collect());
    }
    store.poll_state_changes();
    store.set_evaluated_state("form".to_string(), form(Some(7)));
    let published: HashSet<String> =
        store.poll_state_changes().into_iter().map(|c| c.key).collect();
    reads.iter().filter(|keys| !keys.is_disjoint(&published)).count()
}

#[test]
#[ignore]
fn structured_state_bench() {
    const READS: usize = 20_000;
    let store = Arc::new(StateStore::new());
    store.set_evaluated_state("form".to_string(), form(None));
    let time_reads = |name: &str, reads: usize| {
        let expr = ident(name);
        let mut evaluator = AstEvaluator::new(Arc::clone(&store));
        // Warm up (caches, branch predictors, lazy registrations) untimed.
        for _ in 0..reads.min(1000) {
            std::hint::black_box(evaluator.evaluate(&expr).unwrap());
        }
        let start = Instant::now();
        let mut last = None;
        for _ in 0..reads {
            last = Some(std::hint::black_box(evaluator.evaluate(&expr).unwrap()));
        }
        (start.elapsed().as_nanos() as f64 / reads as f64, last.unwrap_or(EvaluatedValue::Null))
    };
    // Root key holds the object.
    let (read_ns, _) = time_reads("form.f150.v", READS);
    // A dotted key holds the object (`page.form`), so the read walks from a
    // longer prefix than the first segment.
    store.set_evaluated_state("page.form".to_string(), form(None));
    let (prefix_read_ns, _) = time_reads("page.form.f150.v", READS / 10);
    // A list element by index, in a list of `FIELDS` objects (a read that
    // copies the whole list is slow, so fewer iterations).
    store.set_evaluated_state(
        "rows".to_string(),
        EvaluatedValue::Array((0..FIELDS).map(|i| form(Some(i))).collect()),
    );
    let (index_read_ns, index_value) = time_reads("rows.3.f3.v", 20);
    let index_ok = index_value == EvaluatedValue::Number(-1.0);
    // The same root read with the watch registry full (whole-key fallback).
    let watched_before = store.watched_path_count.load(std::sync::atomic::Ordering::Relaxed);
    store
        .watched_path_count
        .store(crate::constants::MAX_WATCHED_STATE_PATHS, std::sync::atomic::Ordering::Relaxed);
    let (unwatched_read_ns, _) = time_reads("form.f149.v", READS);
    store.watched_path_count.store(watched_before, std::sync::atomic::Ordering::Relaxed);

    let woken = bindings_woken_by_one_field_change(&store);

    const WRITES: usize = 200;
    let objects: Vec<EvaluatedValue> = (0..WRITES).map(|i| form(Some(i % FIELDS))).collect();
    let start = Instant::now();
    for obj in objects {
        store.set_evaluated_state("form".to_string(), obj);
    }
    let write_us = start.elapsed().as_micros() as f64 / WRITES as f64;
    store.poll_state_changes();

    println!(
        "structured_state_bench ({FIELDS}-field objects):\n  \
         read form.f150.v = {read_ns:.0} ns\n  \
         read form.f149.v, watch registry full = {unwatched_read_ns:.0} ns\n  \
         read page.form.f150.v (dotted-key prefix) = {prefix_read_ns:.0} ns\n  \
         read rows.3.f3.v (list index) = {index_read_ns:.0} ns, resolves: {index_ok}\n  \
         one-field change wakes {woken}/{FIELDS} bindings\n  \
         object replace with {FIELDS} watched fields = {write_us:.1} us"
    );
}

fn obj(entries: &[(&str, EvaluatedValue)]) -> EvaluatedValue {
    EvaluatedValue::Object(entries.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

fn num(n: f64) -> EvaluatedValue {
    EvaluatedValue::Number(n)
}

fn eval(store: &Arc<StateStore>, name: &str) -> EvaluatedValue {
    AstEvaluator::new(Arc::clone(store)).evaluate(&ident(name)).unwrap()
}

#[test]
fn dotted_reads_index_lists_and_keep_bracketed_segments_whole() {
    let store = Arc::new(StateStore::new());
    let rows = EvaluatedValue::Array(vec![obj(&[("v", num(10.0))]), obj(&[("v", num(11.0))])]);
    let ext = obj(&[("[pkg.ext]", obj(&[("x", num(5.0))])), ("0", num(7.0))]);
    store.set_evaluated_state("rows".to_string(), rows.clone());
    store.set_evaluated_state("ent".to_string(), ext.clone());
    // Through a dotted key, so the read walks from a longer prefix.
    store.set_evaluated_state("page.rows".to_string(), rows);
    store.set_evaluated_state("page.ent".to_string(), ext);

    assert_eq!(eval(&store, "rows.1.v"), num(11.0));
    assert_eq!(eval(&store, "page.rows.1.v"), num(11.0));
    assert_eq!(eval(&store, "ent.[pkg.ext].x"), num(5.0));
    assert_eq!(eval(&store, "page.ent.[pkg.ext].x"), num(5.0));
    assert_eq!(eval(&store, "ent.0"), num(7.0), "an object key that looks like an index");
    for missing in
        ["rows.2.v", "rows.x.v", "rows.-1.v", "rows.1.v.w", "page.rows.9", "ent.[pkg.ext].y"]
    {
        assert_eq!(eval(&store, missing), EvaluatedValue::Null, "{missing}");
    }
}

#[test]
fn dotted_reads_of_locals_index_lists() {
    let store = Arc::new(StateStore::new());
    let mut evaluator = AstEvaluator::new(Arc::clone(&store));
    evaluator.set_local_variable(
        "item".to_string(),
        obj(&[(
            "tags",
            EvaluatedValue::Array(vec![
                EvaluatedValue::String("a".into()),
                EvaluatedValue::String("b".into()),
            ]),
        )]),
    );
    assert_eq!(
        evaluator.evaluate(&ident("item.tags.1")).unwrap(),
        EvaluatedValue::String("b".into())
    );
}

#[test]
fn path_segments_split_on_dots_outside_brackets() {
    use crate::ast_evaluator::{path_segments, path_separator_offsets};
    assert_eq!(path_segments("a.[p.q].b").collect::<Vec<_>>(), vec!["a", "[p.q]", "b"]);
    assert_eq!(path_separator_offsets("a.[p.q].b"), vec![1, 7]);
    assert_eq!(path_segments("a").collect::<Vec<_>>(), vec!["a"]);
}

// --- Per-field invalidation (watched paths). ---

/// The keys a write to `key` publishes, after `reads` were evaluated.
fn published_by(store: &Arc<StateStore>, key: &str, value: EvaluatedValue) -> HashSet<String> {
    store.poll_state_changes();
    store.set_evaluated_state(key.to_string(), value);
    store.poll_state_changes().into_iter().map(|c| c.key).collect()
}

fn read_keys(store: &Arc<StateStore>, name: &str) -> HashSet<String> {
    let mut evaluator = AstEvaluator::new(Arc::clone(store));
    evaluator.evaluate(&ident(name)).unwrap();
    evaluator.last_read_keys().iter().cloned().collect()
}

#[test]
fn a_one_field_change_wakes_only_the_binding_that_read_it() {
    let store = Arc::new(StateStore::new());
    assert_eq!(bindings_woken_by_one_field_change(&store), 1);
}

#[test]
fn a_dotted_read_watches_its_path_instead_of_the_whole_key() {
    let store = Arc::new(StateStore::new());
    store.set_evaluated_state("form".to_string(), obj(&[("a", num(1.0)), ("b", num(2.0))]));
    assert_eq!(read_keys(&store, "form.a"), HashSet::from(["form.a".to_string()]));

    let published = published_by(&store, "form", obj(&[("a", num(1.0)), ("b", num(3.0))]));
    assert!(published.contains("form") && !published.contains("form.a"), "{published:?}");

    let published = published_by(&store, "form", obj(&[("a", num(5.0)), ("b", num(3.0))]));
    assert!(published.contains("form.a"), "{published:?}");

    // Removing the object, or replacing it with something that is not one,
    // changes the field too.
    let published = published_by(&store, "form", num(0.0));
    assert!(published.contains("form.a"), "{published:?}");
    store.poll_state_changes();
    store.remove_state("form".to_string());
    store.set_evaluated_state("form".to_string(), obj(&[("a", num(5.0))]));
    let published: HashSet<String> =
        store.poll_state_changes().into_iter().map(|c| c.key).collect();
    assert!(published.contains("form.a"), "{published:?}");
}

#[test]
fn a_read_through_a_dotted_key_watches_its_full_path() {
    let store = Arc::new(StateStore::new());
    store.set_evaluated_state("page.form".to_string(), obj(&[("a", num(1.0)), ("b", num(2.0))]));
    assert_eq!(read_keys(&store, "page.form.a"), HashSet::from(["page.form.a".to_string()]));
    let published = published_by(&store, "page.form", obj(&[("a", num(1.0)), ("b", num(9.0))]));
    assert!(!published.contains("page.form.a"), "{published:?}");
    let published = published_by(&store, "page.form", obj(&[("a", num(7.0)), ("b", num(9.0))]));
    assert!(published.contains("page.form.a"), "{published:?}");
}

#[test]
fn a_full_registry_falls_back_to_subscribing_to_the_whole_key() {
    let store = Arc::new(StateStore::new());
    store
        .watched_path_count
        .store(crate::constants::MAX_WATCHED_STATE_PATHS, std::sync::atomic::Ordering::Relaxed);
    store.set_evaluated_state("form".to_string(), obj(&[("a", num(1.0))]));
    let keys = read_keys(&store, "form.a");
    assert!(keys.contains("form") && keys.contains("form.a"), "{keys:?}");
    store.set_evaluated_state("page.form".to_string(), obj(&[("a", num(1.0))]));
    let keys = read_keys(&store, "page.form.a");
    assert!(keys.contains("page.form") && keys.contains("page"), "{keys:?}");
}

#[test]
fn a_mounted_text_binding_repaints_only_when_its_field_changes() {
    use crate::{ClientNodeType, UIViewportState};
    let viewport = Arc::new(UIViewportState::new());
    let store = Arc::new(StateStore::new());
    viewport.set_state_store(Arc::clone(&store));
    store.set_evaluated_state(
        "form".to_string(),
        obj(&[
            ("a", EvaluatedValue::String("A".into())),
            ("b", EvaluatedValue::String("B".into())),
        ]),
    );
    let insert = |parent: &str, id: &str, binding: Option<&str>| {
        viewport.apply_patch_instruction(
            0,
            parent.to_string(),
            id.to_string(),
            ClientNodeType::Text as i32,
            HashMap::from([("value".to_string(), String::new())]),
            HashMap::new(),
            binding
                .map(|b| HashMap::from([("value".to_string(), b.to_string())]))
                .unwrap_or_default(),
        );
    };
    insert("", "root", None);
    insert("root", "a", Some("form.a"));
    insert("root", "b", Some("form.b"));
    let tree = viewport.render_tree.load_full().unwrap();
    let (a, b) = (tree.find_by_id("a"), tree.find_by_id("b"));
    drop(tree);
    store.poll_state_changes();

    let write = |value: EvaluatedValue| {
        store.set_evaluated_state("form".to_string(), value);
        let keys: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
        viewport.apply_changed_keys_outcome(keys).unwrap().delta.changed_handles
    };
    let changed = write(obj(&[
        ("a", EvaluatedValue::String("A2".into())),
        ("b", EvaluatedValue::String("B".into())),
    ]));
    assert_eq!(changed, vec![a]);
    let tree = viewport.render_tree.load_full().unwrap();
    assert_eq!(tree.node(a).unwrap().text_value().to_str().unwrap(), "A2");
    drop(tree);

    let changed = write(num(0.0));
    assert!(changed.len() == 2 && changed.contains(&a) && changed.contains(&b), "{changed:?}");
}

#[test]
fn resetting_the_route_stops_watching_its_paths() {
    let store = Arc::new(StateStore::new());
    store.set_evaluated_state("form".to_string(), obj(&[("a", num(1.0))]));
    read_keys(&store, "form.a");
    assert_eq!(store.watched_path_count.load(std::sync::atomic::Ordering::Relaxed), 1);
    store.reset_route_state();
    assert_eq!(store.watched_path_count.load(std::sync::atomic::Ordering::Relaxed), 0);
    assert!(store.watched_paths.read().unwrap().is_empty());
}

#[test]
fn watched_paths_republish_exactly_when_the_value_a_read_sees_changes() {
    let store = Arc::new(StateStore::new());
    store.set_evaluated_state("page".to_string(), obj(&[("form", obj(&[("a", num(1.0))]))]));
    store.set_evaluated_state("page.form".to_string(), obj(&[("a", num(2.0))]));
    // A dotted read walks from its first-segment key when that key exists.
    assert_eq!(eval(&store, "page.form.a"), num(1.0));
    // So a write to `page.form` does not change what the read sees...
    let published = published_by(&store, "page.form", obj(&[("a", num(3.0))]));
    assert!(!published.contains("page.form.a"), "{published:?}");
    // ...and a write to `page` does.
    let published = published_by(&store, "page", obj(&[("form", obj(&[("a", num(9.0))]))]));
    assert!(published.contains("page.form.a"), "{published:?}");
    assert_eq!(eval(&store, "page.form.a"), num(9.0));
}
