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

//! Talk-to-select without a model: turns "select Q3 and Q4", "the top 3 bars", "edges from
//! API", "points above 50", "the leftmost bar", "deselect Q1" or "clear" into hit ids, using
//! each pick's id, label, kind, edge endpoints, position and bound datum.
//!
//! Low-confidence or empty results carry candidate ids, so a host can show choices or fall back
//! to a model ([`crate::edit::select_messages`]).

use serde_json::{json, Value};

/// What a selection query does to the current selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectMode {
    Replace,
    Add,
    Remove,
    Toggle,
    Clear,
}

impl SelectMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Replace => "replace",
            Self::Add => "add",
            Self::Remove => "remove",
            Self::Toggle => "toggle",
            Self::Clear => "clear",
        }
    }
}

/// The result of [`select`].
#[derive(Debug, Clone, PartialEq)]
pub struct Selection {
    pub ids: Vec<String>,
    pub mode: SelectMode,
    /// 1.0 for exact or structural matches, lower for fuzzy ones, 0 for none.
    pub confidence: f64,
    /// Close alternatives when the query was ambiguous or matched nothing.
    pub candidates: Vec<String>,
    /// How the query was read (for logs and UI).
    pub reason: String,
}

impl Selection {
    pub fn to_json(&self) -> Value {
        json!({
            "ids": self.ids,
            "mode": self.mode.as_str(),
            "confidence": self.confidence,
            "candidates": self.candidates,
            "reason": self.reason,
        })
    }
}

/// A hit target as seen by selection.
#[derive(Debug, Clone)]
struct Pick {
    id: String,
    kind: String,
    label: String,
    from: String,
    to: String,
    cx: f64,
    cy: f64,
    datum: Value,
}

impl Pick {
    fn from_json(v: &Value) -> Option<Self> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let n = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        let id = s("id");
        if id.is_empty() {
            return None;
        }
        Some(Self {
            label: s("label"),
            kind: if s("kind").is_empty() { "mark".into() } else { s("kind") },
            from: s("from"),
            to: s("to"),
            cx: n("x") + n("width") / 2.0,
            cy: n("y") + n("height") / 2.0,
            datum: v.get("datum").cloned().unwrap_or(Value::Null),
            id,
        })
    }

    fn is_edge(&self) -> bool {
        self.kind == "edge"
    }

    fn names(&self) -> Vec<String> {
        let mut v = vec![self.id.to_lowercase()];
        if !self.label.is_empty() {
            v.push(self.label.to_lowercase());
        }
        v
    }

    fn number(&self, field: &str) -> Option<f64> {
        match &self.datum {
            Value::Number(n) if field.is_empty() => n.as_f64(),
            Value::Object(o) => o.get(field).and_then(|x| x.as_f64().or_else(|| x.as_str()?.trim().parse().ok())),
            _ => None,
        }
    }
}

const VALUE_FIELDS: &[&str] = &["value", "v", "total", "count", "amount", "y", "size", "revenue", "sales", "score"];

/// The numeric datum field to rank by: one the query names, else a value-like one, else the
/// first numeric field.
fn pick_field(picks: &[&Pick], query: &str) -> Option<String> {
    let mut fields: Vec<String> = Vec::new();
    for p in picks {
        match &p.datum {
            Value::Number(_) => return Some(String::new()),
            Value::Object(o) => {
                for (k, v) in o {
                    let numeric = v.is_number() || v.as_str().is_some_and(|s| s.trim().parse::<f64>().is_ok());
                    if numeric && !fields.contains(k) {
                        fields.push(k.clone());
                    }
                }
            }
            _ => {}
        }
    }
    let q = query.to_lowercase();
    fields
        .iter()
        .find(|f| q.split(|c: char| !c.is_alphanumeric()).any(|w| w == f.to_lowercase()))
        .or_else(|| VALUE_FIELDS.iter().find_map(|v| fields.iter().find(|f| f.eq_ignore_ascii_case(v))))
        .or_else(|| fields.iter().find(|f| !matches!(f.as_str(), "x" | "index" | "i" | "id")))
        .cloned()
}

fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = cur;
    }
    prev[b.len()]
}

fn strip_prefixes<'a>(mut s: &'a str, words: &[&str]) -> (&'a str, bool) {
    let mut hit = false;
    loop {
        let before = s;
        for w in words {
            if let Some(rest) = s.strip_prefix(w) {
                if rest.is_empty() || rest.starts_with(' ') {
                    s = rest.trim_start();
                    hit = true;
                }
            }
        }
        if s == before {
            return (s, hit);
        }
    }
}

fn number_after(s: &str, keys: &[&str]) -> Option<f64> {
    for k in keys {
        if let Some(i) = s.find(k) {
            let rest = s[i + k.len()..].trim_start();
            let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | ',')).filter(|c| *c != ',').collect();
            if let Ok(n) = num.parse() {
                return Some(n);
            }
        }
    }
    None
}

fn count_word(s: &str) -> Option<usize> {
    for w in s.split_whitespace() {
        if let Ok(n) = w.parse::<usize>() {
            return Some(n);
        }
        let n = match w {
            "two" => 2,
            "three" => 3,
            "four" => 4,
            "five" => 5,
            "ten" => 10,
            _ => continue,
        };
        return Some(n);
    }
    None
}

/// Finds the picks whose id or label matches `name` (exact, then substring, then fuzzy).
fn match_name<'a>(picks: &[&'a Pick], name: &str) -> (Vec<&'a Pick>, f64) {
    let n = name.trim().trim_matches(|c| c == '"' || c == '\'').to_lowercase();
    if n.is_empty() {
        return (vec![], 0.0);
    }
    let exact: Vec<&Pick> = picks.iter().copied().filter(|p| p.names().iter().any(|x| *x == n)).collect();
    if !exact.is_empty() {
        return (exact, 1.0);
    }
    // "<field> <value>": `region EU`.
    if let Some((field, value)) = n.split_once(' ') {
        let by_field: Vec<&Pick> = picks
            .iter()
            .copied()
            .filter(|p| {
                p.datum.as_object().is_some_and(|o| {
                    o.iter().any(|(k, v)| {
                        k.eq_ignore_ascii_case(field)
                            && (v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(value.trim())) || v.to_string() == value.trim())
                    })
                })
            })
            .collect();
        if !by_field.is_empty() {
            return (by_field, 1.0);
        }
    }
    // Datum values (category names, labels) and `bar-Q3`-style ids.
    let datum: Vec<&Pick> = picks
        .iter()
        .copied()
        .filter(|p| {
            p.datum.as_object().is_some_and(|o| o.values().any(|v| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(&n))))
                || p.id.to_lowercase().split(['-', '_', ':', ' ', '/']).any(|t| t == n)
        })
        .collect();
    if !datum.is_empty() {
        return (datum, 0.95);
    }
    let sub: Vec<&Pick> = picks.iter().copied().filter(|p| n.len() >= 2 && p.names().iter().any(|x| x.contains(&n))).collect();
    if !sub.is_empty() {
        return (sub.clone(), if sub.len() == 1 { 0.85 } else { 0.6 });
    }
    if n.len() >= 4 {
        let max = if n.len() >= 5 { 2 } else { 1 };
        let fuzzy: Vec<&Pick> = picks.iter().copied().filter(|p| p.names().iter().any(|x| edit_distance(x, &n) <= max)).collect();
        if !fuzzy.is_empty() {
            return (fuzzy, 0.75);
        }
    }
    (vec![], 0.0)
}

fn candidates(picks: &[&Pick], query: &str, k: usize) -> Vec<String> {
    let q = query.to_lowercase();
    let mut scored: Vec<(usize, &Pick)> = picks.iter().map(|p| (p.names().iter().map(|n| edit_distance(n, &q)).min().unwrap_or(99), *p)).collect();
    scored.sort_by_key(|(d, _)| *d);
    scored.into_iter().take(k).map(|(_, p)| p.id.clone()).collect()
}

/// Reads `query` against `picks` (JSON hit targets: `id`, `kind`, `label`, `from`, `to`, `x`,
/// `y`, `width`, `height`, `datum`).
pub fn select(picks_json: &[Value], query: &str) -> Selection {
    let all: Vec<Pick> = picks_json.iter().filter_map(Pick::from_json).collect();
    let refs: Vec<&Pick> = all.iter().collect();
    let q0 = query.trim().to_lowercase();
    let q0 = q0.trim_end_matches(['.', '!', '?']);
    let done = |ids: Vec<&Pick>, mode, confidence, reason: &str| Selection {
        ids: ids.iter().map(|p| p.id.clone()).collect(),
        mode,
        confidence,
        candidates: vec![],
        reason: reason.to_string(),
    };

    // Mode.
    if matches!(q0, "clear" | "none" | "nothing" | "deselect all" | "unselect all" | "clear selection" | "select none") {
        return done(vec![], SelectMode::Clear, 1.0, "clear");
    }
    let (q1, removing) = strip_prefixes(q0, &["deselect", "unselect", "remove", "drop", "exclude"]);
    let (q2, adding) = strip_prefixes(q1, &["also", "add", "plus", "and"]);
    let (q3, toggling) = strip_prefixes(q2, &["toggle"]);
    let (q, _) = strip_prefixes(q3, &["please", "select", "highlight", "show", "pick", "choose", "focus on", "focus", "find", "me", "also", "the"]);
    let mode = if removing {
        SelectMode::Remove
    } else if adding {
        SelectMode::Add
    } else if toggling {
        SelectMode::Toggle
    } else {
        SelectMode::Replace
    };
    if q == "invert" || q == "invert selection" || q == "everything else" {
        return done(refs, SelectMode::Toggle, 1.0, "invert");
    }

    // Kind filter.
    let edge_words = ["edge", "edges", "link", "links", "connection", "connections", "arrow", "arrows", "flow", "flows"];
    let mark_words = ["bar", "bars", "point", "points", "node", "nodes", "mark", "marks", "slice", "slices", "dot", "dots", "circle", "circles", "segment", "segments"];
    let words: Vec<&str> = q.split_whitespace().collect();
    let wants_edges = words.iter().any(|w| edge_words.contains(w));
    let wants_marks = words.iter().any(|w| mark_words.contains(w));
    let pool: Vec<&Pick> = refs
        .iter()
        .copied()
        .filter(|p| if wants_edges { p.is_edge() } else if wants_marks { !p.is_edge() && p.kind != "subgraph" } else { true })
        .collect();

    // Edge structure.
    let endpoint = |keys: &[&str]| -> Option<String> {
        keys.iter().find_map(|k| q.split_once(k).map(|(_, rest)| rest.trim().trim_start_matches("the ").to_string())).filter(|s| !s.is_empty())
    };
    if let Some(rest) = endpoint(&["between "]) {
        if let Some((a, b)) = rest.split_once(" and ") {
            let (a, b) = (a.trim().to_lowercase(), b.trim().to_lowercase());
            let ids: Vec<&Pick> = refs
                .iter()
                .copied()
                .filter(|p| p.is_edge() && ((p.from.to_lowercase() == a && p.to.to_lowercase() == b) || (p.from.to_lowercase() == b && p.to.to_lowercase() == a)))
                .collect();
            if !ids.is_empty() {
                return done(ids, mode, 1.0, "edges between");
            }
        }
    }
    let out_of = endpoint(&[" from ", " out of ", " leaving "]);
    let into = endpoint(&[" to ", " into ", " entering "]);
    if wants_edges && (out_of.is_some() || into.is_some()) {
        let norm = |s: &Option<String>| s.as_ref().map(|x| x.split(" to ").next().unwrap_or(x).trim().to_lowercase());
        let (f, t) = (norm(&out_of), into.as_ref().map(|x| x.trim().to_lowercase()));
        let ids: Vec<&Pick> = refs
            .iter()
            .copied()
            .filter(|p| p.is_edge())
            .filter(|p| f.as_ref().is_none_or(|f| p.from.to_lowercase() == *f))
            .filter(|p| t.as_ref().is_none_or(|t| p.to.to_lowercase() == *t))
            .collect();
        return done(ids, mode, 1.0, "edges by endpoint");
    }
    if let Some(n) = endpoint(&["connected to ", "neighbors of ", "neighbours of ", "adjacent to ", "linked to "]) {
        let n = n.to_lowercase();
        let mut names: Vec<String> = Vec::new();
        for e in refs.iter().filter(|p| p.is_edge()) {
            if e.from.to_lowercase() == n {
                names.push(e.to.to_lowercase());
            } else if e.to.to_lowercase() == n {
                names.push(e.from.to_lowercase());
            }
        }
        let ids: Vec<&Pick> = refs.iter().copied().filter(|p| !p.is_edge() && p.names().iter().any(|x| names.contains(x))).collect();
        return done(ids, mode, 1.0, "neighbors");
    }

    // Everything of a kind.
    if words.first().is_some_and(|w| matches!(*w, "all" | "every" | "everything")) && words.len() <= 2 {
        return done(pool, mode, 1.0, "all");
    }

    // Rankings.
    let field = pick_field(&pool, &q);
    let top = ["highest", "largest", "biggest", "top", "max", "maximum", "tallest", "most", "best"];
    let bottom = ["lowest", "smallest", "bottom", "min", "minimum", "shortest", "least", "worst"];
    let is_top = words.iter().any(|w| top.contains(w));
    let is_bottom = words.iter().any(|w| bottom.contains(w));
    if let Some(f) = field.as_ref().filter(|_| is_top || is_bottom) {
        let mut ranked: Vec<(&Pick, f64)> = pool.iter().filter_map(|p| p.number(f).map(|v| (*p, v))).collect();
        ranked.sort_by(|a, b| if is_top { b.1.total_cmp(&a.1) } else { a.1.total_cmp(&b.1) });
        let k = count_word(&q).unwrap_or(1).max(1);
        return done(ranked.into_iter().take(k).map(|(p, _)| p).collect(), mode, 1.0, "ranked");
    }
    if let Some(f) = &field {
        let above = number_after(&q, &["above ", "over ", "greater than ", "more than ", "higher than ", "> ", ">"]);
        let below = number_after(&q, &["below ", "under ", "less than ", "lower than ", "< ", "<"]);
        let range = q.split_once("between ").and_then(|(_, r)| {
            let (a, b) = r.split_once(" and ")?;
            Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))
        });
        let negative = words.contains(&"negative");
        let positive = words.contains(&"positive");
        if above.is_some() || below.is_some() || range.is_some() || negative || positive {
            let ids: Vec<&Pick> = pool
                .iter()
                .copied()
                .filter(|p| {
                    let Some(v) = p.number(f) else { return false };
                    above.is_none_or(|a| v > a)
                        && below.is_none_or(|b| v < b)
                        && range.is_none_or(|(a, b)| v >= a.min(b) && v <= a.max(b))
                        && (!negative || v < 0.0)
                        && (!positive || v > 0.0)
                })
                .collect();
            return done(ids, mode, 1.0, "threshold");
        }
    }

    // Space.
    let (minx, maxx, miny, maxy) = pool.iter().fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |(a, b, c, d), p| (a.min(p.cx), b.max(p.cx), c.min(p.cy), d.max(p.cy)));
    let extreme = |key: fn(&Pick) -> f64, max: bool| -> Vec<&Pick> {
        let k = count_word(&q).unwrap_or(1).max(1);
        let mut v = pool.clone();
        v.sort_by(|a, b| if max { key(b).total_cmp(&key(a)) } else { key(a).total_cmp(&key(b)) });
        v.into_iter().take(k).collect()
    };
    for (w, key, max) in [
        ("leftmost", (|p: &Pick| p.cx) as fn(&Pick) -> f64, false),
        ("rightmost", |p: &Pick| p.cx, true),
        ("topmost", |p: &Pick| p.cy, false),
        ("bottommost", |p: &Pick| p.cy, true),
        ("first", |p: &Pick| p.cx, false),
        ("last", |p: &Pick| p.cx, true),
    ] {
        if words.contains(&w) {
            return done(extreme(key, max), mode, 1.0, w);
        }
    }
    let side = |name: &str| words.iter().any(|x| *x == name) && (q.contains("on the ") || q.contains("in the ") || q.contains(" side"));
    let (l, r, t, b) = (side("left"), side("right"), side("top") || side("upper"), side("bottom") || side("lower"));
    if l || r || t || b {
        let (mx, my) = ((minx + maxx) / 2.0, (miny + maxy) / 2.0);
        let ids: Vec<&Pick> = pool
            .iter()
            .copied()
            .filter(|p| (!l || p.cx < mx) && (!r || p.cx > mx) && (!t || p.cy < my) && (!b || p.cy > my))
            .collect();
        return done(ids, mode, 0.9, "region");
    }

    // Names: "Q3 and Q4", "API, DB".
    let strip_kind = |s: &str| -> String {
        s.split_whitespace().filter(|w| !edge_words.contains(w) && !mark_words.contains(w) && !matches!(*w, "category" | "the" | "series")).collect::<Vec<_>>().join(" ")
    };
    let mut ids: Vec<&Pick> = Vec::new();
    let mut conf: f64 = 1.0;
    let mut ambiguous = false;
    let whole = strip_kind(q);
    let (direct, c) = match_name(&pool, &whole);
    if !direct.is_empty() {
        ids = direct;
        conf = c;
        ambiguous = c < 0.7;
    } else {
        for part in q.split([',', ';']).flat_map(|s| s.split(" and ")).flat_map(|s| s.split(" or ")) {
            let (m, c) = match_name(&pool, &strip_kind(part));
            if m.is_empty() {
                continue;
            }
            conf = conf.min(c);
            ambiguous |= c < 0.7;
            for p in m {
                if !ids.iter().any(|x| x.id == p.id) {
                    ids.push(p);
                }
            }
        }
    }
    if ids.is_empty() {
        return Selection { ids: vec![], mode, confidence: 0.0, candidates: candidates(&pool, &whole, 3), reason: "no match".into() };
    }
    let cands = if ambiguous { ids.iter().map(|p| p.id.clone()).collect() } else { vec![] };
    Selection { ids: ids.iter().map(|p| p.id.clone()).collect(), mode, confidence: conf, candidates: cands, reason: "name".into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bars() -> Vec<Value> {
        ["Q1", "Q2", "Q3", "Q4"]
            .iter()
            .zip([40.0, 90.0, 65.0, -5.0])
            .enumerate()
            .map(|(i, (q, v))| json!({"id": format!("bar-{q}"), "kind": "mark", "label": format!("{q}: {v}"), "x": 20.0 + 60.0 * i as f64, "y": 100.0 - v, "width": 40, "height": v, "datum": {"quarter": q, "revenue": v, "region": if i % 2 == 0 { "US" } else { "EU" }}}))
            .collect()
    }

    fn graph() -> Vec<Value> {
        vec![
            json!({"id": "API", "kind": "mark", "x": 0, "y": 0, "width": 10, "height": 10}),
            json!({"id": "DB", "kind": "mark", "x": 100, "y": 0, "width": 10, "height": 10}),
            json!({"id": "Cache", "kind": "mark", "x": 100, "y": 50, "width": 10, "height": 10}),
            json!({"id": "API->DB", "kind": "edge", "from": "API", "to": "DB", "x": 0, "y": 0, "width": 100, "height": 10}),
            json!({"id": "API->Cache", "kind": "edge", "from": "API", "to": "Cache", "x": 0, "y": 0, "width": 100, "height": 50}),
        ]
    }

    fn ids(p: &[Value], q: &str) -> Vec<String> {
        select(p, q).ids
    }

    #[test]
    fn names_datum_values_and_lists() {
        assert_eq!(ids(&bars(), "select Q3"), ["bar-Q3"]);
        assert_eq!(ids(&bars(), "highlight Q3 and Q4"), ["bar-Q3", "bar-Q4"]);
        assert_eq!(ids(&bars(), "select region EU"), ["bar-Q2", "bar-Q4"]);
        let s = select(&bars(), "select Q9");
        assert!(s.ids.is_empty() && s.confidence == 0.0 && !s.candidates.is_empty());
    }

    #[test]
    fn rankings_thresholds_and_space() {
        assert_eq!(ids(&bars(), "the highest bar"), ["bar-Q2"]);
        assert_eq!(ids(&bars(), "top 2 bars"), ["bar-Q2", "bar-Q3"]);
        assert_eq!(ids(&bars(), "lowest revenue"), ["bar-Q4"]);
        assert_eq!(ids(&bars(), "bars above 50"), ["bar-Q2", "bar-Q3"]);
        assert_eq!(ids(&bars(), "negative values"), ["bar-Q4"]);
        assert_eq!(ids(&bars(), "between 30 and 70"), ["bar-Q1", "bar-Q3"]);
        assert_eq!(ids(&bars(), "the leftmost bar"), ["bar-Q1"]);
        assert_eq!(ids(&bars(), "bars on the right"), ["bar-Q3", "bar-Q4"]);
    }

    #[test]
    fn graph_structure() {
        assert_eq!(ids(&graph(), "all edges"), ["API->DB", "API->Cache"]);
        assert_eq!(ids(&graph(), "edges from API"), ["API->DB", "API->Cache"]);
        assert_eq!(ids(&graph(), "edges into Cache"), ["API->Cache"]);
        assert_eq!(ids(&graph(), "the edge between DB and API"), ["API->DB"]);
        assert_eq!(ids(&graph(), "nodes connected to API"), ["DB", "Cache"]);
    }

    #[test]
    fn modes() {
        assert_eq!(select(&bars(), "also Q1").mode, SelectMode::Add);
        assert_eq!(select(&bars(), "add Q1").ids, ["bar-Q1"]);
        assert_eq!(select(&bars(), "deselect Q2").mode, SelectMode::Remove);
        assert_eq!(select(&bars(), "clear").mode, SelectMode::Clear);
        assert_eq!(select(&bars(), "invert selection").mode, SelectMode::Toggle);
        assert_eq!(select(&bars(), "invert selection").ids.len(), 4);
    }

    #[test]
    fn fuzzy_and_ambiguous_matches() {
        let s = select(&graph(), "select cahce");
        assert_eq!(s.ids, ["Cache"]);
        assert!(s.confidence < 1.0);
        let p = vec![json!({"id": "US-East", "x": 0, "y": 0}), json!({"id": "US-West", "x": 10, "y": 0})];
        let s = select(&p, "select us-");
        assert_eq!(s.ids.len(), 2);
        assert_eq!(s.candidates.len(), 2);
    }

    /// The cases the TypeScript port (`packages/d3-live/src/ai.ts`) must answer identically.
    #[test]
    fn shared_cases_match() {
        let fixture: Value = serde_json::from_str(include_str!("../testdata/select_cases.json")).unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let picks = fixture["picks"][case["set"].as_str().unwrap()].as_array().unwrap();
            let s = select(picks, case["query"].as_str().unwrap());
            assert_eq!(json!(s.ids), case["ids"], "{case}");
            assert_eq!(s.mode.as_str(), case["mode"], "{case}");
        }
    }
}
