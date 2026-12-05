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

//! The packages whose manifests declare `aot` are exactly the ones whose
//! compilers `native_views:aether_native_view_aot_registry` links.

#[test]
fn linked_compilers_match_the_manifests_aot_blocks() {
    let mut declared: Vec<&str> = aether_native_view_registry::builtin_packages()
        .iter()
        .filter(|p| p.aot().is_some())
        .map(|p| p.name())
        .collect();
    declared.sort_unstable();
    let mut linked = aether_native_view_aot_registry::PACKAGES.to_vec();
    linked.sort_unstable();
    assert_eq!(
        declared, linked,
        "manifests with `aot` vs native_views/BUILD NATIVE_VIEW_AOT_CRATES"
    );
    for name in linked {
        assert!(aether_native_view_aot_registry::lookup(name).is_some(), "{name}");
    }
    assert!(aether_native_view_aot_registry::lookup("@nobody/nothing").is_none());
}
