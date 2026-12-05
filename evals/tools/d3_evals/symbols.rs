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

//! D3 symbol telemetry: which `d3.*` members generated code calls, and which of those the
//! clean-room engine does not provide. The ranked misses are the engine's completeness roadmap.

use std::collections::{BTreeMap, BTreeSet};

/// `d3.<name>` member names referenced in `code` (one entry per occurrence). Skips `d3` that is
/// part of a longer identifier (`myd3.x`, `d3x.y`) and members of other objects (`a.d3.x`).
pub fn d3_members(code: &str) -> Vec<String> {
    let b = code.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$';
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 < b.len() {
        if &b[i..i + 3] == b"d3." && (i == 0 || (!ident(b[i - 1]) && b[i - 1] != b'.')) {
            let start = i + 3;
            let mut end = start;
            while end < b.len() && ident(b[end]) {
                end += 1;
            }
            if end > start && !b[start].is_ascii_digit() {
                out.push(code[start..end].to_string());
            }
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// The members of the engine's `d3` namespace.
pub fn engine_namespace() -> BTreeSet<String> {
    let req = ::d3_live::RunRequest::new("emit('ns', Object.keys(d3));");
    match crate::runner::on_big_stack(move || ::d3_live::render(&req)) {
        Ok(out) => out
            .emitted
            .iter()
            .find(|e| e.name == "ns")
            .and_then(|e| e.payload.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        Err(_) => BTreeSet::new(),
    }
}

/// Usage counts of every referenced member, and the ones missing from `namespace`, both ranked
/// by count (then name).
pub fn coverage<'a>(
    codes: impl IntoIterator<Item = &'a str>,
    namespace: &BTreeSet<String>,
) -> (Vec<(String, usize)>, Vec<(String, usize)>) {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for code in codes {
        for m in d3_members(code) {
            *counts.entry(m).or_default() += 1;
        }
    }
    let mut used: Vec<(String, usize)> = counts.into_iter().collect();
    used.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let missing = used.iter().filter(|(n, _)| !namespace.contains(n)).cloned().collect();
    (used, missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_d3_members_but_not_lookalikes() {
        let code = "const x = d3.scaleLinear(); d3.axisBottom(x); myd3.foo; a.d3.bar; d3x.y; d3.scaleLinear";
        assert_eq!(d3_members(code), ["scaleLinear", "axisBottom", "scaleLinear"]);
    }

    #[test]
    fn engine_namespace_has_core_members_and_coverage_ranks_misses() {
        let ns = engine_namespace();
        for m in ["select", "scaleLinear", "axisBottom", "forceSimulation", "brushX", "zoom"] {
            assert!(ns.contains(m), "missing {m}");
        }
        let (used, missing) = coverage(
            ["d3.scaleLinear(); d3.notARealApi(); d3.notARealApi();", "d3.scaleLinear(); d3.zoom();"],
            &ns,
        );
        assert_eq!(used[0], ("notARealApi".to_string(), 2));
        assert_eq!(missing, [("notARealApi".to_string(), 2)]);
    }
}
