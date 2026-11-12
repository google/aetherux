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

//! Build-time Aether tooling made callable from Swift tests and benchmarks: the iOS twin of
//! `client/android/devtools`. Never part of an app: the core library does not link it.
//!
//! Today it exposes the style linker for screens built by hand in Swift
//! ([`aether_styles::InlineLinker`]): a test links each screen it assembles and mounts the
//! result, so it exercises the client's real (linked) styling path. Fixtures built from attribute
//! maps lower their style attributes here first ([`aether_dev_lower_style_attributes`]).

uniffi::setup_scaffolding!("aether_devtools");

use std::collections::HashMap;
use std::sync::Mutex;

use aether_styles::InlineLinker;
use layout_rust_proto::{LayoutDirection, UINode};
use protobuf::{Parse as _, Serialize as _};

/// One table per process, grown by every screen linked in it, so screens linked one after the
/// other share ids and loading the latest table never invalidates an earlier screen.
static LINKER: Mutex<Option<InlineLinker>> = Mutex::new(None);

/// Links the serialized hand-built `UIScreen` `screen` into the process table and returns the
/// linked screen, or `None` when the bytes are not a screen. Load
/// [`aether_dev_style_table_bytes`] into the client before mounting it. Findings go to stderr.
#[uniffi::export]
pub fn aether_dev_link(screen: Vec<u8>) -> Option<Vec<u8>> {
    let (out, findings) = {
        let mut guard = LINKER.lock().unwrap_or_else(|e| e.into_inner());
        guard.get_or_insert_with(InlineLinker::new).link(&screen)?
    };
    for f in findings {
        eprintln!("[DevLinker] {} #{}: {}", f.code, f.node_id, f.message);
    }
    Some(out)
}

/// The process's `StyleTable` so far, serialized (empty before the first link).
#[uniffi::export]
pub fn aether_dev_style_table_bytes() -> Vec<u8> {
    LINKER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(InlineLinker::table_bytes)
        .unwrap_or_default()
}

/// The serialized `UINode` `node` with the style attributes of `attributes` (a fixture's attribute
/// map: `{"padding": "8px", "value": "Hi"}`) lowered into its static `layout_style`, as
/// `aether_style_kv::fixture_attrs::apply_static_style_attributes` lowers them, plus an explicit
/// `dir="ltr"` / `"rtl"` as its layout direction (`dir="auto"` is the core's to resolve). Other
/// node keys are skipped. Link the result before mounting it. `None` when the bytes are not a
/// node.
#[uniffi::export]
pub fn aether_dev_lower_style_attributes(
    node: Vec<u8>,
    attributes: HashMap<String, String>,
) -> Option<Vec<u8>> {
    let mut node = UINode::parse(&node).ok()?;
    aether_style_kv::fixture_attrs::apply_static_style_attributes(node.as_mut(), &attributes);
    let dir = ["dir", "layoutDirection", "layout_direction"]
        .iter()
        .find_map(|k| attributes.get(*k))
        .map(|v| v.trim().to_ascii_lowercase());
    match dir.as_deref() {
        Some("ltr") => node.layout_style_mut().set_layout_direction(LayoutDirection::Ltr),
        Some("rtl") => node.layout_style_mut().set_layout_direction(LayoutDirection::Rtl),
        _ => {}
    }
    node.serialize().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::UIScreen;

    #[test]
    fn lowers_style_attributes_and_links_them_into_a_set() {
        let mut node = UINode::new();
        node.set_id("n");
        let attributes: HashMap<String, String> =
            [("padding", "8px"), ("backgroundColor", "#ff0000"), ("value", "Hi"), ("dir", "rtl")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
        let lowered = aether_dev_lower_style_attributes(node.serialize().unwrap(), attributes)
            .expect("a node");
        let lowered = UINode::parse(&lowered).unwrap();
        assert!(lowered.layout_style().has_background_color());
        assert!(lowered.layout_style().has_padding());
        assert_eq!(lowered.layout_style().layout_direction(), LayoutDirection::Rtl);
        assert!(lowered.component_props().get("value").is_none(), "a node key is not a style");

        let mut screen = UIScreen::new();
        screen.set_root(lowered);
        let linked =
            UIScreen::parse(&aether_dev_link(screen.serialize().unwrap()).unwrap()).unwrap();
        assert!(!linked.root().has_layout_style());
        assert_ne!(linked.root().style(), 0);
        assert!(!aether_dev_style_table_bytes().is_empty());
        assert!(aether_dev_lower_style_attributes(b"\xff\xff".to_vec(), HashMap::new()).is_none());
    }
}
