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

//! Canonical wire encoding for the Aether protocol messages.
//!
//! `Serialize::serialize` is not a function of the message alone: the protobuf
//! runtimes write the entries of a `map<>` field in the order of their hash
//! table, which follows the insertion sequence (upb) or a per-process seed
//! (C++). Two equal messages can therefore serialize to different bytes, and
//! so can one compiler across versions, because reordering two inserts is
//! enough to reshuffle every map on the wire. Everything downstream that hashes
//! the compiled bytes -- the layout fingerprint clients cache on, bundle ids,
//! the document hash the server derives -- inherits that instability.
//!
//! [`Canonical::serialize_canonical`] fixes the order: it serializes as usual,
//! then hands the bytes to a small C shim ([canonical.c](../canonical.c)) that
//! decodes them with upb's generated mini tables for the same schema and
//! encodes them again with `kUpb_EncodeOption_Deterministic`, which sorts map
//! entries by key and otherwise writes what upb's encoder always writes: the
//! fields of every message in number order. Under the upb kernel that is
//! byte-for-byte the runtime's own output for a map-free message; the C++
//! kernel writes the fields of some messages back to front, and the canonical
//! bytes are upb's order under either kernel. The shim works on wire bytes
//! only, so it makes no assumption about how the Rust kernel lays messages out
//! in memory and is the same code path under either kernel.
//!
//! # Guarantee
//!
//! For one build of a binary, equal messages (in the sense of
//! `protobuf::message_eq`) produce equal bytes, from any process, however the
//! maps were filled. That is upb's own promise for its deterministic mode. It
//! is *not* a canonical form across toolchain versions: a new upb could encode
//! a field differently, and goldens stored in this form would then change.
//!
//! # Cost
//!
//! One decode and one encode of the message, both in upb, a few tens of
//! microseconds for a typical screen. The per-route compile it follows takes
//! about a millisecond.

use std::ffi::{c_char, c_int, c_void};
use std::fmt;

use layout_rust_proto::{UIScreen, UIScreenView};
use protobuf::{AsView, MessageViewInterop, Serialize, SerializeError};
use repository_bundle_rust_proto::{ProtoRepositoryBundle, ProtoRepositoryBundleView};

/// True when `protobuf` is compiled with the `upb` kernel (`OwnedMessageInner`
/// holds `(MessagePtr, Arena)`, two pointers) rather than the `cpp` kernel
/// (`#[repr(transparent)] RawMessage`, one pointer). Evaluated at compile time.
const IS_UPB_KERNEL: bool =
    std::mem::size_of::<UIScreen>() == 2 * std::mem::size_of::<*const c_void>();

/// Why a message could not be put into canonical form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanonicalizeError {
    /// The runtime refused to serialize the message in the first place. In
    /// practice that means it nests deeper than the wire format's limit of 100
    /// messages, and only the upb kernel refuses that itself: the C++ kernel
    /// serializes any depth and the shim refuses instead, as `Decode(3)` or
    /// `Encode(3)`. Callers should test [`is_nesting_limit`] rather than match
    /// on one variant.
    ///
    /// [`is_nesting_limit`]: Self::is_nesting_limit
    Serialize,
    /// The shim could not allocate.
    OutOfMemory,
    /// upb could not decode the bytes against the message's schema; carries
    /// upb's `upb_DecodeStatus`. Apart from the depth limit (status 3), not
    /// expected for bytes the runtime produced for the same message type: it
    /// means a bug, or bytes of another type.
    Decode(i32),
    /// upb could not re-encode the decoded message; carries upb's
    /// `upb_EncodeStatus`. Apart from the depth limit (status 3), not expected
    /// for bytes that decoded.
    Encode(i32),
}

/// upb's `kUpb_ErrorCode_MaxDepthExceeded`, the value both `upb_DecodeStatus`
/// and `upb_EncodeStatus` use for a message nested deeper than the limit.
const UPB_MAX_DEPTH_EXCEEDED: i32 = 3;

impl CanonicalizeError {
    /// True when the message nests deeper than the wire format's limit of 100
    /// messages, whichever stage noticed: the upb kernel's `serialize`
    /// ([`Serialize`](Self::Serialize)), or the shim's decoder or encoder after
    /// the C++ kernel serialized the message without a depth limit
    /// (`Decode(3)`, `Encode(3)`).
    pub fn is_nesting_limit(&self) -> bool {
        matches!(
            self,
            CanonicalizeError::Serialize
                | CanonicalizeError::Decode(UPB_MAX_DEPTH_EXCEEDED)
                | CanonicalizeError::Encode(UPB_MAX_DEPTH_EXCEEDED)
        )
    }
}

impl From<SerializeError> for CanonicalizeError {
    fn from(_: SerializeError) -> Self {
        CanonicalizeError::Serialize
    }
}

impl fmt::Display for CanonicalizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CanonicalizeError::Serialize => {
                write!(f, "the message could not be serialized (nested deeper than 100 messages?)")
            }
            CanonicalizeError::OutOfMemory => {
                write!(f, "out of memory while re-encoding the message")
            }
            CanonicalizeError::Decode(status) => {
                let name = match *status {
                    2 => "malformed",
                    UPB_MAX_DEPTH_EXCEEDED => "nested deeper than the decoder's limit",
                    10 => "a string field is not valid UTF-8",
                    11 => "a required field is missing",
                    _ => "unknown status",
                };
                write!(f, "upb could not decode the serialized message ({name}, upb_DecodeStatus {status})")
            }
            CanonicalizeError::Encode(status) => {
                let name = match *status {
                    UPB_MAX_DEPTH_EXCEEDED => "nested deeper than the encoder's limit",
                    10 => "a required field is missing",
                    11 => "larger than 2 GiB",
                    _ => "unknown status",
                };
                write!(f, "upb could not re-encode the message ({name}, upb_EncodeStatus {status})")
            }
        }
    }
}

impl std::error::Error for CanonicalizeError {}

/// Receives the shim's output; see `aether_wire_sink` in canonical.c.
type Sink = unsafe extern "C" fn(ctx: *mut c_void, data: *const c_char, len: usize);

/// One `aether_wire_canonicalize_*` entry point: the schema is fixed per
/// function, so a message type can only ever meet its own mini table.
type Canonicalizer =
    unsafe extern "C" fn(input: *const c_char, len: usize, sink: Sink, ctx: *mut c_void) -> c_int;

/// One `aether_wire_encode_*` entry point: encodes an in-memory `const
/// upb_Message*` directly with `kUpb_EncodeOption_Deterministic`.
type DirectEncoder =
    unsafe extern "C" fn(msg: *const c_void, sink: Sink, ctx: *mut c_void) -> c_int;

extern "C" {
    fn aether_wire_canonicalize_ui_screen(
        input: *const c_char,
        len: usize,
        sink: Sink,
        ctx: *mut c_void,
    ) -> c_int;
    fn aether_wire_canonicalize_repository_bundle(
        input: *const c_char,
        len: usize,
        sink: Sink,
        ctx: *mut c_void,
    ) -> c_int;
    fn aether_wire_encode_ui_screen(msg: *const c_void, sink: Sink, ctx: *mut c_void) -> c_int;
    fn aether_wire_encode_repository_bundle(
        msg: *const c_void,
        sink: Sink,
        ctx: *mut c_void,
    ) -> c_int;
}

// Return-code layout shared with canonical.c.
const RC_OK: c_int = 0;
const RC_OUT_OF_MEMORY: c_int = 1;
const RC_DECODE_FAILED: c_int = 0x100;
const RC_ENCODE_FAILED: c_int = 0x200;

unsafe extern "C" fn append_to_vec(ctx: *mut c_void, data: *const c_char, len: usize) {
    // SAFETY: `ctx` is the `*mut Vec<u8>` that `canonicalize_with` passed to
    // the shim, which calls this at most once, synchronously, while that Vec
    // is exclusively borrowed by the call; `data..data + len` is upb's output
    // buffer, alive until the shim returns.
    let out = unsafe { &mut *ctx.cast::<Vec<u8>>() };
    if len > 0 {
        out.extend_from_slice(unsafe { std::slice::from_raw_parts(data.cast::<u8>(), len) });
    }
}

fn decode_rc(rc: c_int, out: Vec<u8>) -> Result<Vec<u8>, CanonicalizeError> {
    match rc {
        RC_OK => Ok(out),
        RC_OUT_OF_MEMORY => Err(CanonicalizeError::OutOfMemory),
        rc if rc & RC_DECODE_FAILED != 0 => Err(CanonicalizeError::Decode(rc & 0xff)),
        rc if rc & RC_ENCODE_FAILED != 0 => Err(CanonicalizeError::Encode(rc & 0xff)),
        other => Err(CanonicalizeError::Encode(other)),
    }
}

fn canonicalize_with(shim: Canonicalizer, wire: &[u8]) -> Result<Vec<u8>, CanonicalizeError> {
    let mut out: Vec<u8> = Vec::with_capacity(wire.len());
    // SAFETY: `wire` is a live slice for the duration of the call; the shim
    // reads it and calls `append_to_vec` with `out` (see above) before it
    // returns, and retains neither.
    let rc = unsafe {
        shim(
            wire.as_ptr().cast::<c_char>(),
            wire.len(),
            append_to_vec,
            (&mut out as *mut Vec<u8>).cast::<c_void>(),
        )
    };
    decode_rc(rc, out)
}

/// Encodes a live `const upb_Message*` directly with
/// `kUpb_EncodeOption_Deterministic`, skipping the intermediate non-deterministic
/// `Serialize::serialize` and `upb_Decode` passes.
///
/// # Safety
/// `raw_upb_msg` must point to a valid `upb_Message` matching `encoder`'s mini
/// table and remain alive for the duration of the call.
unsafe fn encode_upb_with(
    encoder: DirectEncoder,
    raw_upb_msg: *const c_void,
) -> Result<Vec<u8>, CanonicalizeError> {
    let mut out: Vec<u8> = Vec::new();
    let rc =
        unsafe { encoder(raw_upb_msg, append_to_vec, (&mut out as *mut Vec<u8>).cast::<c_void>()) };
    decode_rc(rc, out)
}

/// A message type this crate can put into canonical form.
///
/// Implemented for the owned message and its view of every type the shim
/// knows: [`UIScreen`] (a compiled screen) and [`ProtoRepositoryBundle`] (the
/// bundler's output, whose id is a hash of its bytes).
pub trait Canonical: Serialize {
    /// Re-encodes `wire`, the serialization of a message of this type, in
    /// canonical form. Bytes of another message type are an error at best.
    fn canonicalize_bytes(wire: &[u8]) -> Result<Vec<u8>, CanonicalizeError>;

    /// Serializes `self` in canonical form: under the `upb` kernel, encodes
    /// the in-memory `upb_Message` directly with
    /// `kUpb_EncodeOption_Deterministic`; under the `cpp` kernel, runs
    /// [`Serialize::serialize`] followed by [`Canonical::canonicalize_bytes`].
    fn serialize_canonical(&self) -> Result<Vec<u8>, CanonicalizeError> {
        let wire = self.serialize()?;
        Self::canonicalize_bytes(&wire)
    }
}

impl Canonical for UIScreen {
    fn canonicalize_bytes(wire: &[u8]) -> Result<Vec<u8>, CanonicalizeError> {
        canonicalize_with(aether_wire_canonicalize_ui_screen, wire)
    }

    fn serialize_canonical(&self) -> Result<Vec<u8>, CanonicalizeError> {
        if IS_UPB_KERNEL {
            // SAFETY: under the upb kernel, `__unstable_as_raw_message` returns
            // the `const upb_Message*` for `UIScreen`, valid while `self` is borrowed.
            unsafe {
                encode_upb_with(
                    aether_wire_encode_ui_screen,
                    self.as_view().__unstable_as_raw_message(),
                )
            }
        } else {
            let wire = self.serialize()?;
            Self::canonicalize_bytes(&wire)
        }
    }
}

impl Canonical for UIScreenView<'_> {
    fn canonicalize_bytes(wire: &[u8]) -> Result<Vec<u8>, CanonicalizeError> {
        canonicalize_with(aether_wire_canonicalize_ui_screen, wire)
    }

    fn serialize_canonical(&self) -> Result<Vec<u8>, CanonicalizeError> {
        if IS_UPB_KERNEL {
            // SAFETY: under the upb kernel, `__unstable_as_raw_message` returns
            // the `const upb_Message*` for `UIScreen`, valid while `self` is borrowed.
            unsafe {
                encode_upb_with(aether_wire_encode_ui_screen, self.__unstable_as_raw_message())
            }
        } else {
            let wire = self.serialize()?;
            Self::canonicalize_bytes(&wire)
        }
    }
}

impl Canonical for ProtoRepositoryBundle {
    fn canonicalize_bytes(wire: &[u8]) -> Result<Vec<u8>, CanonicalizeError> {
        canonicalize_with(aether_wire_canonicalize_repository_bundle, wire)
    }

    fn serialize_canonical(&self) -> Result<Vec<u8>, CanonicalizeError> {
        if IS_UPB_KERNEL {
            // SAFETY: under the upb kernel, `__unstable_as_raw_message` returns
            // the `const upb_Message*` for `ProtoRepositoryBundle`.
            unsafe {
                encode_upb_with(
                    aether_wire_encode_repository_bundle,
                    self.as_view().__unstable_as_raw_message(),
                )
            }
        } else {
            let wire = self.serialize()?;
            Self::canonicalize_bytes(&wire)
        }
    }
}

impl Canonical for ProtoRepositoryBundleView<'_> {
    fn canonicalize_bytes(wire: &[u8]) -> Result<Vec<u8>, CanonicalizeError> {
        canonicalize_with(aether_wire_canonicalize_repository_bundle, wire)
    }

    fn serialize_canonical(&self) -> Result<Vec<u8>, CanonicalizeError> {
        if IS_UPB_KERNEL {
            // SAFETY: under the upb kernel, `__unstable_as_raw_message` returns
            // the `const upb_Message*` for `ProtoRepositoryBundle`.
            unsafe {
                encode_upb_with(
                    aether_wire_encode_repository_bundle,
                    self.__unstable_as_raw_message(),
                )
            }
        } else {
            let wire = self.serialize()?;
            Self::canonicalize_bytes(&wire)
        }
    }
}

extern "C" {
    fn aether_wire_arena_decode_ui_screen(input: *const c_char, len: usize) -> *mut c_void;
    fn aether_wire_arena_ui_screen_msg(handle: *const c_void) -> *const c_void;
    fn aether_wire_arena_free_ui_screen(handle: *mut c_void);
}

/// Zero-copy 256 KiB thread-local `upb_Arena` decode handle for `UIScreen`.
pub struct UpbScreenArena<'a> {
    handle: *mut c_void,
    msg_ptr: *const c_void,
    fallback_owned: Option<UIScreen>,
    _marker: std::marker::PhantomData<&'a [u8]>,
}

impl<'a> UpbScreenArena<'a> {
    /// Decodes `wire` in-place on the 256 KiB thread-local `upb_Arena` using
    /// `kUpb_DecodeOption_AliasString`.
    pub fn decode_in_place(wire: &'a [u8]) -> Option<Self> {
        if IS_UPB_KERNEL {
            let handle = unsafe {
                aether_wire_arena_decode_ui_screen(wire.as_ptr().cast::<c_char>(), wire.len())
            };
            if handle.is_null() {
                None
            } else {
                let msg_ptr = unsafe { aether_wire_arena_ui_screen_msg(handle) };
                if msg_ptr.is_null() {
                    unsafe { aether_wire_arena_free_ui_screen(handle) };
                    None
                } else {
                    Some(Self {
                        handle,
                        msg_ptr,
                        fallback_owned: None,
                        _marker: std::marker::PhantomData,
                    })
                }
            }
        } else {
            use protobuf::Parse;
            let screen = UIScreen::parse(wire).ok()?;
            Some(Self {
                handle: std::ptr::null_mut(),
                msg_ptr: std::ptr::null(),
                fallback_owned: Some(screen),
                _marker: std::marker::PhantomData,
            })
        }
    }

    /// Returns a zero-copy `UIScreenView` borrowing from this arena and the
    /// underlying `wire` byte slice.
    pub fn view(&self) -> UIScreenView<'_> {
        if let Some(ref owned) = self.fallback_owned {
            owned.as_view()
        } else {
            // SAFETY: under `IS_UPB_KERNEL`, `self.msg_ptr` points to a valid
            // `upb_Message` for `UIScreen` allocated on `self.handle`'s arena,
            // with strings aliased into `'a`, both alive for the borrow of `self`.
            unsafe { UIScreenView::__unstable_wrap_raw_message(&self.msg_ptr) }
        }
    }

    pub fn as_raw_ptr(&self) -> *mut c_void {
        self.handle
    }
}

impl Drop for UpbScreenArena<'_> {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { aether_wire_arena_free_ui_screen(self.handle) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::{DesignTokens, DimensionValue, LiteralValue, UINode};
    use protobuf::{message_eq, Parse};

    fn literal(text: &str) -> LiteralValue {
        let mut value = LiteralValue::new();
        value.set_string_value(text);
        value
    }

    /// A screen whose maps are filled in the given key order, with a nested
    /// map two levels down so sorting is checked below the root as well.
    fn screen_with_maps(order: &[&str]) -> UIScreen {
        let mut screen = UIScreen::new();
        screen.set_screen_id("/wire/test");
        screen.set_title("maps");
        for key in order {
            screen.initial_state_mut().insert(*key, literal(&format!("state {key}")));
            screen.component_dependencies_mut().insert(*key, "custom");
        }
        let mut child = UINode::new();
        child.set_id("child");
        for key in order {
            child.data_attributes_mut().insert(*key, format!("attr {key}").as_str());
        }
        let mut root = UINode::new();
        root.set_id("root");
        root.children_mut().push(child);
        screen.set_root(root);
        screen
    }

    /// A screen touching the field classes upb encodes differently from each
    /// other -- strings, a zigzag sint, bools, floats, a oneof, explicit
    /// presence, repeated strings, nested messages -- and no map at all.
    fn screen_without_maps() -> UIScreen {
        let mut screen = UIScreen::new();
        screen.set_screen_id("/wire/no-maps");
        screen.set_title("field classes");
        screen.set_revalidate_seconds(-3);
        screen.set_embedded(true);
        screen.script_urls_mut().push("/a.js");
        screen.script_urls_mut().push("/b.js");
        screen.set_script_module("export const x = 1;\n");

        let mut width = DimensionValue::new();
        width.set_dp(1.5);
        let mut leaf = UINode::new();
        leaf.set_id("leaf");
        leaf.set_text_value("héllo wörld \u{1F600}");
        leaf.layout_style_mut().set_width(width);
        leaf.layout_style_mut().set_aspect_ratio(0.75);
        leaf.layout_style_mut().set_flex_wrap(true);
        let mut root = UINode::new();
        root.set_id("root");
        root.set_lfh("lfh-1");
        root.children_mut().push(leaf);
        root.children_mut().push(UINode::new());
        screen.set_root(root);
        screen
    }

    fn position(haystack: &[u8], needle: &str) -> usize {
        haystack
            .windows(needle.len())
            .position(|w| w == needle.as_bytes())
            .unwrap_or_else(|| panic!("{needle:?} not found in the encoded bytes"))
    }

    #[test]
    fn canonical_bytes_do_not_depend_on_map_insertion_order() {
        let forward = screen_with_maps(&["alpha", "mid", "zulu"]);
        let backward = screen_with_maps(&["zulu", "mid", "alpha"]);
        let shuffled = screen_with_maps(&["mid", "zulu", "alpha"]);

        let a = forward.serialize_canonical().expect("canonical");
        let b = backward.serialize_canonical().expect("canonical");
        let c = shuffled.serialize_canonical().expect("canonical");
        assert_eq!(a, b, "insertion order leaked into the canonical bytes");
        assert_eq!(a, c, "insertion order leaked into the canonical bytes");

        // Sorted by key at every level, not merely stable.
        assert!(position(&a, "state alpha") < position(&a, "state mid"));
        assert!(position(&a, "state mid") < position(&a, "state zulu"));
        assert!(position(&a, "attr alpha") < position(&a, "attr mid"));
        assert!(position(&a, "attr mid") < position(&a, "attr zulu"));

        let parsed = UIScreen::parse(&a).expect("canonical bytes parse");
        assert!(message_eq(&parsed, &forward), "canonical bytes decode to a different message");
    }

    #[test]
    fn canonical_form_is_a_fixed_point() {
        let screen = screen_with_maps(&["b", "a"]);
        let once = screen.serialize_canonical().expect("canonical");
        let twice = UIScreen::canonicalize_bytes(&once).expect("canonical again");
        assert_eq!(once, twice);
    }

    #[test]
    fn without_maps_the_canonical_bytes_keep_every_field_as_the_runtime_wrote_it() {
        // The shim must change nothing but order: for a map-free message its
        // output holds the same fields with the same encodings as the runtime
        // produced, so it is exactly as long, is its own canonical form, and
        // the runtime reads it back as the same message and writes the same
        // plain bytes from it. This is the test that would catch a mini table
        // disagreeing with the runtime about a field's encoding.
        //
        // Byte identity with `serialize()` is deliberately not asserted. Field
        // order inside a message is the runtime's choice: the upb kernel writes
        // fields in number order, as the canonical form does, but the C++
        // kernel writes `LayoutStyle` here back to front (fields 14, 7, 1), so
        // only the canonical bytes are the same under both kernels.
        let screen = screen_without_maps();
        let plain = screen.serialize().expect("serialize");
        let canonical = screen.serialize_canonical().expect("canonical");
        assert_eq!(
            canonical.len(),
            plain.len(),
            "a field changed encoding, went missing or was duplicated"
        );
        assert_eq!(UIScreen::canonicalize_bytes(&canonical).expect("canonical again"), canonical);
        let parsed = UIScreen::parse(&canonical).expect("parse");
        assert!(message_eq(&parsed, &screen));
        assert_eq!(parsed.serialize().expect("serialize again"), plain);
    }

    #[test]
    fn nesting_past_the_limit_is_a_nesting_error_under_either_kernel() {
        // 110 nested nodes under the screen, well past the wire format's limit
        // of 100 messages. The upb kernel's `serialize` refuses this itself;
        // the C++ kernel serializes it and the shim's decoder or encoder
        // refuses. `is_nesting_limit` names all three the same way.
        let mut node = UINode::new();
        node.set_id("leaf");
        for _ in 0..110 {
            let mut parent = UINode::new();
            parent.children_mut().push(node);
            node = parent;
        }
        let mut screen = UIScreen::new();
        screen.set_root(node);
        let err = screen.serialize_canonical().expect_err("nested past the limit");
        assert!(err.is_nesting_limit(), "{err:?}: {err}");
        assert!(!CanonicalizeError::Decode(2).is_nesting_limit());
        assert!(!CanonicalizeError::OutOfMemory.is_nesting_limit());
    }

    #[test]
    fn explicit_presence_and_defaults_survive() {
        // `LiteralValue` fields are `optional`: a bool set to `false` is on the
        // wire and must still be after the round trip, while an unset one
        // must not appear.
        let mut set_false = LiteralValue::new();
        set_false.set_bool_value(false);
        let mut screen = UIScreen::new();
        screen.initial_state_mut().insert("flag", set_false);
        screen.initial_state_mut().insert("empty", LiteralValue::new());

        let canonical = screen.serialize_canonical().expect("canonical");
        let parsed = UIScreen::parse(&canonical).expect("parse");
        let state = parsed.initial_state();
        assert!(state.get("flag").expect("flag entry").has_bool_value());
        assert!(!state.get("empty").expect("empty entry").has_bool_value());
        assert!(message_eq(&parsed, &screen));
    }

    #[test]
    fn views_canonicalize_like_owned_messages() {
        let screen = screen_with_maps(&["y", "x"]);
        let owned = screen.serialize_canonical().expect("owned");
        let view = screen.as_view().serialize_canonical().expect("view");
        assert_eq!(owned, view);
    }

    #[test]
    fn repository_bundles_are_canonical_too() {
        fn bundle(order: &[&str]) -> ProtoRepositoryBundle {
            let mut bundle = ProtoRepositoryBundle::new();
            for key in order {
                bundle.tokens_mut().insert(*key, DesignTokens::new());
            }
            bundle
        }
        let a = bundle(&["t1", "t2", "t3"]).serialize_canonical().expect("canonical");
        let b = bundle(&["t3", "t1", "t2"]).serialize_canonical().expect("canonical");
        assert_eq!(a, b);
        assert!(position(&a, "t1") < position(&a, "t2") && position(&a, "t2") < position(&a, "t3"));
    }

    #[test]
    fn empty_bytes_are_the_empty_message() {
        assert_eq!(UIScreen::canonicalize_bytes(&[]).expect("empty"), Vec::<u8>::new());
        assert_eq!(UIScreen::new().serialize_canonical().expect("empty screen"), Vec::<u8>::new());
    }

    #[test]
    fn malformed_bytes_are_reported_not_repaired() {
        // A length-delimited tag (field 1, wire type 2) promising 200 bytes
        // that never come.
        let truncated = [0x0a, 0xc8, 0x01, b'x'];
        assert_eq!(UIScreen::canonicalize_bytes(&truncated), Err(CanonicalizeError::Decode(2)));
        assert_eq!(
            CanonicalizeError::Decode(2).to_string(),
            "upb could not decode the serialized message (malformed, upb_DecodeStatus 2)"
        );
    }

    #[test]
    fn upb_screen_arena_decodes_zero_copy_view_and_supports_reentrancy() {
        let screen = screen_with_maps(&["beta", "alpha"]);
        let wire = screen.serialize_canonical().expect("canonical");
        let arena1 = UpbScreenArena::decode_in_place(&wire).expect("decode arena1");
        let view1 = arena1.view();
        assert_eq!(view1.screen_id().to_str().unwrap(), "/wire/test");
        assert_eq!(view1.title().to_str().unwrap(), "maps");
        assert_eq!(view1.root().id().to_str().unwrap(), "root");
        // Reentrant decode and canonicalize while `arena1` holds the TLS slab:
        let arena2 = UpbScreenArena::decode_in_place(&wire).expect("decode arena2");
        assert_eq!(arena2.view().screen_id().to_str().unwrap(), "/wire/test");
        assert_eq!(view1.serialize_canonical().expect("re-encode"), wire);
        drop(arena2);
        assert_eq!(view1.root().children().get(0).unwrap().id().to_str().unwrap(), "child");
    }
}
