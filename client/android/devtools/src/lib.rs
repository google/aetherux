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

//! `libaether_devtools.so`: build-time Aether tooling made callable from an Android test or
//! benchmark process. Never part of an app: the core library does not link it.
//!
//! Today it exposes the style linker for screens built by hand in Kotlin
//! ([`aether_styles::InlineLinker`]) to `com.google.aetherux.devtools.DevLinker`: a benchmark
//! links its fixtures once while it prewarms, then mounts the linked screens, so what it measures
//! is the client's real (linked) styling path.

use std::sync::Mutex;

use aether_styles::InlineLinker;
use jni::objects::{JByteArray, JClass};
use jni::sys::jbyteArray;
use jni::JNIEnv;

/// One table per process, grown by every screen linked in it.
static LINKER: Mutex<Option<InlineLinker>> = Mutex::new(None);

/// Links `screen` into the process table; the linked screen, or `None` when the bytes are not a
/// screen. Findings go to stderr (logcat on a device).
fn link_screen(screen: &[u8]) -> Option<Vec<u8>> {
    let (out, findings) = {
        let mut guard = LINKER.lock().unwrap_or_else(|e| e.into_inner());
        guard.get_or_insert_with(InlineLinker::new).link(screen)?
    };
    for f in findings {
        eprintln!("[DevLinker] {} #{}: {}", f.code, f.node_id, f.message);
    }
    Some(out)
}

/// The process table so far, serialized (empty before the first link).
fn table_bytes() -> Vec<u8> {
    LINKER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(InlineLinker::table_bytes)
        .unwrap_or_default()
}

fn to_java(env: &mut JNIEnv<'_>, bytes: &[u8]) -> jbyteArray {
    env.byte_array_from_slice(bytes).map_or(std::ptr::null_mut(), |a| a.into_raw())
}

/// Links a serialized hand-built `UIScreen`; the linked screen, or null when the bytes are not a
/// screen.
#[no_mangle]
pub extern "system" fn Java_com_google_aetherux_devtools_DevLinker_nativeLink<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    screen: JByteArray<'local>,
) -> jbyteArray {
    let Ok(bytes) = env.convert_byte_array(&screen) else {
        return std::ptr::null_mut();
    };
    match link_screen(&bytes) {
        Some(out) => to_java(&mut env, &out),
        None => std::ptr::null_mut(),
    }
}

/// The process's `StyleTable` so far, serialized (empty before the first link).
#[no_mangle]
pub extern "system" fn Java_com_google_aetherux_devtools_DevLinker_nativeTableBytes<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jbyteArray {
    to_java(&mut env, &table_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::{LayoutStyle, NodeType, StyleTable, UINode, UIScreen};
    use protobuf::Parse as _;

    fn screen(id: &str, argb: u32) -> Vec<u8> {
        let mut style = LayoutStyle::new();
        style.background_color_mut().set_argb(argb);
        let mut root = UINode::new();
        root.set_id(format!("{id}_root"));
        root.set_type(NodeType::Stack);
        root.set_layout_style(style);
        let mut s = UIScreen::new();
        s.set_screen_id(id);
        s.set_root(root);
        protobuf::Serialize::serialize(&s).unwrap().to_vec()
    }

    #[test]
    fn links_into_one_process_table() {
        assert!(link_screen(b"\xff\xff not a screen").is_none());
        let a = UIScreen::parse(&link_screen(&screen("a", 0xFF010203)).unwrap()).unwrap();
        let b = UIScreen::parse(&link_screen(&screen("b", 0xFF040506)).unwrap()).unwrap();
        assert!(!a.root().has_layout_style());
        assert_ne!(a.root().style(), 0);
        assert_ne!(a.root().style(), b.root().style());
        let table = StyleTable::parse(&table_bytes()).unwrap();
        assert_eq!(b.style_table_hash(), table.styles_hash());
        assert!(table.sets().len() >= 2, "one set per distinct style");
    }
}
