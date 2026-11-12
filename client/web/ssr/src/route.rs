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

//! route.rs — Re-exports canonical route normalization, mount resolution, and trust helpers
//! from `aether_common::route`.

pub use aether_common::route::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Walks `tools/testing/testdata/route_trust_vectors.json`, the corpus
    /// shared with the runtime mirror in `common.ts`. Every disagreement is
    /// reported, not just the first, so a drift between the two sides is
    /// diagnosable from one run.
    #[test]
    fn route_trust_vectors_agree() {
        let path = crate::locate_shared_testdata("route_trust_vectors.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("Failed to read {:?}: {}", path, e));
        let doc: Value =
            serde_json::from_str(&raw).expect("route_trust_vectors.json is not valid JSON");
        let as_strings = |v: &Value| -> Vec<String> {
            v.as_array()
                .expect("pattern list")
                .iter()
                .map(|p| p.as_str().expect("pattern").to_string())
                .collect()
        };
        let patterns = as_strings(&doc["patterns"]);
        let mut failures: Vec<String> = Vec::new();

        let keys = doc["keys"].as_array().expect("keys");
        assert!(keys.len() >= 40, "keys section is unexpectedly small");
        for case in keys {
            let route = case["route"].as_str().expect("keys[].route");
            let expected = case["key"].as_str().map(str::to_string);
            let actual = route_trust_key(route);
            if actual != expected {
                failures.push(format!("key {route:?}: expected {expected:?}, got {actual:?}"));
            }
        }

        let trust = doc["trust"].as_array().expect("trust");
        assert!(trust.len() >= 40, "trust section is unexpectedly small");
        for case in trust {
            let route = case["route"].as_str().expect("trust[].route");
            let expected = case["trusted"].as_bool().expect("trust[].trusted");
            let actual = is_route_trusted(route, &patterns);
            if actual != expected {
                failures.push(format!("trust {route:?}: expected {expected}, got {actual}"));
            }
        }

        let wildcards = doc["wildcards"].as_array().expect("wildcards");
        assert!(wildcards.len() >= 10, "wildcards section is unexpectedly small");
        for case in wildcards {
            let case_patterns = as_strings(&case["patterns"]);
            let route = case["route"].as_str().expect("wildcards[].route");
            let expected = case["trusted"].as_bool().expect("wildcards[].trusted");
            let actual = is_route_trusted(route, &case_patterns);
            if actual != expected {
                failures.push(format!(
                    "wildcards {route:?} against {case_patterns:?}: expected {expected}, got {actual}"
                ));
            }
        }

        assert!(failures.is_empty(), "route trust vectors disagree:\n  {}", failures.join("\n  "));
    }
}
