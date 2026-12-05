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

//! D3 v7 conformance: the engine must expose real D3's whole API surface and produce the same
//! values for every differential case (`packages/d3-live/conformance/`, regenerated from real
//! D3 by `tools/gen_conformance.mjs`). The only tolerated gaps are listed, with reasons, in
//! `conformance/allowlist.json`; a listed gap that has been closed fails the test too, so the
//! allowlist only ever shrinks.

use d3_live::{D3Engine, EngineOptions, RunRequest};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const PROBE: &str = include_str!(env!("D3_CONFORMANCE_PROBE"));
const SURFACE: &str = include_str!(env!("D3_CONFORMANCE_SURFACE"));
const CASES: &str = include_str!(env!("D3_CONFORMANCE_CASES"));
const GOLDENS: &str = include_str!(env!("D3_CONFORMANCE_GOLDENS"));
const ALLOWLIST: &str = include_str!(env!("D3_CONFORMANCE_ALLOWLIST"));

/// Names the engine may add to `d3` beyond D3's own (plugins and fetch stand-ins).
fn allowlist() -> Value {
    serde_json::from_str(ALLOWLIST).expect("allowlist.json")
}

fn keys(v: &Value, k: &str) -> BTreeSet<String> {
    v[k].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default()
}

fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new().stack_size(32 << 20).spawn(f).unwrap().join().unwrap()
}

fn engine_surface() -> Value {
    let code = format!(
        "{PROBE}\nemit('probe', probe(d3, Object.getPrototypeOf(svg), Object.getPrototypeOf(svg.transition())));"
    );
    on_big_stack(move || {
        let out = d3_live::render(&RunRequest::new(code)).expect("probe runs");
        out.emitted.into_iter().find(|e| e.name == "probe").expect("probe emitted").payload
    })
}

#[test]
fn engine_exposes_the_d3_v7_surface() {
    let real: Value = serde_json::from_str(SURFACE).unwrap();
    let ours = engine_surface();
    let allow = allowlist();
    let allowed_exports = keys(&allow, "exports");
    let allowed_methods = keys(&allow, "methods");
    let extra_ok = keys(&allow, "extra_exports");

    let real_exports: BTreeSet<String> =
        real["exports"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    let our_exports: BTreeSet<String> =
        ours["exports"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();

    let mut problems = Vec::new();
    for e in real_exports.difference(&our_exports) {
        if !allowed_exports.contains(e) {
            problems.push(format!("missing export d3.{e}"));
        }
    }
    for e in &allowed_exports {
        if our_exports.contains(e) {
            problems.push(format!("allowlisted export d3.{e} now exists: remove it from allowlist.json"));
        }
    }
    for e in our_exports.difference(&real_exports) {
        if !extra_ok.contains(e) {
            problems.push(format!("d3.{e} is not part of D3 v7: hide it or add it to extra_exports"));
        }
    }

    let empty = serde_json::Map::new();
    let real_objects = real["objects"].as_object().unwrap();
    let our_objects = ours["objects"].as_object().unwrap_or(&empty);
    let mut total = 0usize;
    let mut have = 0usize;
    let mut missing_methods = BTreeSet::new();
    for (obj, methods) in real_objects {
        for m in methods.as_array().unwrap() {
            let m = m.as_str().unwrap();
            total += 1;
            let present = our_objects
                .get(obj)
                .and_then(Value::as_array)
                .is_some_and(|a| a.iter().any(|x| x == m));
            if present {
                have += 1;
            } else {
                missing_methods.insert(format!("{obj}.{m}"));
            }
        }
        if !our_objects.contains_key(obj) {
            missing_methods.insert(obj.clone());
        }
    }
    for m in &missing_methods {
        let obj = m.split('.').next().unwrap();
        if !allowed_methods.contains(m) && !allowed_methods.contains(obj) {
            problems.push(format!("missing {}", if m.contains('.') { format!("method {m}") } else { format!("object {m}") }));
        }
    }
    for m in &allowed_methods {
        if !missing_methods.contains(m) {
            problems.push(format!("allowlisted {m} now exists: remove it from allowlist.json"));
        }
    }
    eprintln!(
        "D3 v7 surface: exports {}/{}, methods {have}/{total}",
        real_exports.intersection(&our_exports).count(),
        real_exports.len()
    );
    assert!(problems.is_empty(), "{} surface problems:\n{}", problems.len(), problems.join("\n"));
}

// ------------------------------------------------------------------ differential cases

/// Splits a string into text runs and numbers so numbers can be compared with tolerance.
fn tokens(s: &str) -> Vec<Result<f64, String>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut text = String::new();
    while i < b.len() {
        let start = i;
        let mut j = i;
        if j < b.len() && (b[j] == b'-' || b[j] == b'+') && j + 1 < b.len() && (b[j + 1].is_ascii_digit() || b[j + 1] == b'.') {
            j += 1;
        }
        let digits_start = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j < b.len() && b[j] == b'.' {
            j += 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
        }
        let has_digits = b[digits_start..j].iter().any(u8::is_ascii_digit);
        if has_digits {
            if j < b.len() && (b[j] == b'e' || b[j] == b'E') {
                let mut k = j + 1;
                if k < b.len() && (b[k] == b'-' || b[k] == b'+') {
                    k += 1;
                }
                if k < b.len() && b[k].is_ascii_digit() {
                    while k < b.len() && b[k].is_ascii_digit() {
                        k += 1;
                    }
                    j = k;
                }
            }
            // A sign glued to a preceding identifier or digit is an operator, not a number sign.
            let prev_ok = start == 0 || !(b[start - 1].is_ascii_alphanumeric());
            if let (true, Ok(v)) = (prev_ok || b[start].is_ascii_digit() || b[start] == b'.', s[start..j].parse::<f64>()) {
                if !text.is_empty() {
                    out.push(Err(std::mem::take(&mut text)));
                }
                out.push(Ok(v));
                i = j;
                continue;
            }
        }
        text.push(b[i] as char);
        i += 1;
    }
    if !text.is_empty() {
        out.push(Err(text));
    }
    out
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 + 1e-6 * b.abs().max(a.abs())
}

fn strings_match(ours: &str, real: &str) -> bool {
    if ours == real {
        return true;
    }
    let (x, y) = (tokens(ours), tokens(real));
    x.len() == y.len()
        && x.iter().zip(&y).all(|(p, q)| match (p, q) {
            (Ok(a), Ok(b)) => close(*a, *b),
            (Err(a), Err(b)) => a == b,
            _ => false,
        })
}

/// The first difference between `ours` and `real`, as a path and description.
fn diff(ours: &Value, real: &Value, path: &str) -> Option<String> {
    match (ours, real) {
        (Value::Number(a), Value::Number(b)) => {
            (!close(a.as_f64().unwrap(), b.as_f64().unwrap())).then(|| format!("{path}: {a} != {b}"))
        }
        (Value::String(a), Value::String(b)) => (!strings_match(a, b)).then(|| format!("{path}: {a:?} != {b:?}")),
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{path}: length {} != {} ({} vs {})", a.len(), b.len(), short(ours), short(real)));
            }
            a.iter().zip(b).enumerate().find_map(|(i, (x, y))| diff(x, y, &format!("{path}[{i}]")))
        }
        (Value::Object(a), Value::Object(b)) => {
            let ka: BTreeSet<_> = a.keys().collect();
            let kb: BTreeSet<_> = b.keys().collect();
            if ka != kb {
                return Some(format!("{path}: keys {ka:?} != {kb:?}"));
            }
            a.iter().find_map(|(k, v)| diff(v, &b[k], &format!("{path}.{k}")))
        }
        _ => (ours != real).then(|| format!("{path}: {} != {}", short(ours), short(real))),
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 160 { format!("{}…", &s[..160]) } else { s }
}

fn run_case(harness: &str, case: &Value) -> Result<Vec<Value>, String> {
    let mut engine = D3Engine::new(EngineOptions::default()).map_err(|e| e.0)?;
    let id = case["id"].as_str().unwrap();
    let mut req = RunRequest::new(format!("{harness}\n{}", case["code"].as_str().unwrap()));
    req.scene_id = format!("conf_{id}");
    req.data = case["data"].clone();
    req.width = case["width"].as_u64().unwrap_or(300) as u32;
    req.height = case["height"].as_u64().unwrap_or(150) as u32;
    let out = engine.run(&req).map_err(|d| format!("{}: {}", d.code, d.message))?;
    let mut emitted: Vec<Value> = out.emitted.iter().map(|e| json!([e.name, e.payload])).collect();
    let advance = case["advance"].as_u64().unwrap_or(0);
    let mut t = 0;
    while t < advance {
        let patch = engine.step(&req.scene_id, 10.0).map_err(|d| format!("step: {}: {}", d.code, d.message))?;
        emitted.extend(patch.emitted.iter().map(|e| json!([e.name, e.payload])));
        t += 10;
    }
    Ok(emitted)
}

#[test]
fn engine_matches_real_d3_on_every_case() {
    let doc: Value = serde_json::from_str(CASES).unwrap();
    let goldens: Value = serde_json::from_str(GOLDENS).unwrap();
    let allowed = keys(&allowlist(), "cases");
    let harness = doc["harness"].as_str().unwrap().to_string();
    let cases = doc["cases"].as_array().unwrap().clone();
    let results: BTreeMap<String, Option<String>> = on_big_stack(move || {
        cases
            .iter()
            .map(|c| {
                let id = c["id"].as_str().unwrap().to_string();
                let real = goldens[&id].clone();
                let verdict = match run_case(&harness, c) {
                    Err(e) => Some(format!("error: {e}")),
                    Ok(ours) => diff(&Value::Array(ours), &real, "emitted"),
                };
                (id, verdict)
            })
            .collect()
    });
    let mut problems = Vec::new();
    let mut passing = 0;
    for (id, verdict) in &results {
        match (verdict, allowed.contains(id)) {
            (None, false) => passing += 1,
            (None, true) => problems.push(format!("{id}: passes now; remove it from allowlist.json cases")),
            (Some(d), false) => problems.push(format!("{id}: {d}")),
            (Some(_), true) => {}
        }
    }
    for id in &allowed {
        if !results.contains_key(id) {
            problems.push(format!("allowlisted case {id} does not exist"));
        }
    }
    eprintln!("D3 v7 differential cases: {passing}/{} match real D3", results.len());
    assert!(problems.is_empty(), "{} case problems:\n{}", problems.len(), problems.join("\n"));
}

#[test]
fn numeric_tokens_compare_with_tolerance() {
    assert!(strings_match("M0,0L10.0000001,5", "M0,0L10,5"));
    assert!(!strings_match("M0,0L10.1,5", "M0,0L10,5"));
    assert!(strings_match("translate(1e-7,2)", "translate(0,2)"));
    assert!(!strings_match("a1", "b1"));
    assert!(diff(&json!([1, "x", {"a": [2.0000000001]}]), &json!([1, "x", {"a": [2]}]), "v").is_none());
}
