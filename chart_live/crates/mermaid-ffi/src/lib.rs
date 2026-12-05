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

//! Mermaid-Live's foreign-function interface: a C ABI (`include/mermaid_live.h`) that
//! Swift, Kotlin/Native and C hosts call, the same functions exported from the `wasm32`
//! build for the web, and JNI entry points for Android (feature `jni`).
//!
//! Every entry point catches panics: a bug in the compiler returns null (or throws on the
//! JVM) instead of taking the host app down. Release builds must keep `panic = "unwind"`.
//!
//! ```c
//! MermaidLiveResult *r = mermaid_live_render(code, len, MERMAID_LIVE_THEME_DARK);
//! size_t n = 0;
//! const uint8_t *svg = mermaid_live_result_data(r, MERMAID_LIVE_OUTPUT_SVG, &n);
//! mermaid_live_result_free(r);
//! ```

#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::OnceCell;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[cfg(not(feature = "svg-only"))]
use mermaid_live::{render, Rendered};
#[cfg(feature = "svg-only")]
use mermaid_live::{render_svg, SvgRendered};
use mermaid_live::{Options, Theme};

#[cfg(feature = "jni")]
mod jni;

/// Flags: the low two bits pick the theme.
pub const THEME_LIGHT: u32 = 0;
pub const THEME_DARK: u32 = 1;
pub const THEME_CSS_VARS: u32 = 2;
/// Flag: the source is a streaming prefix.
pub const FLAG_STREAMING: u32 = 1 << 4;
/// Report edges as hit targets too (`MERMAID_LIVE_EDGE_HITS`).
pub const FLAG_EDGE_HITS: u32 = 1 << 5;

/// Outputs [`mermaid_live_result_data`] returns.
pub const OUTPUT_SVG: u32 = 0;
pub const OUTPUT_CL2D: u32 = 1;
pub const OUTPUT_AE2D: u32 = 2;
pub const OUTPUT_REPORT_JSON: u32 = 3;

/// A rendered diagram and its outputs, each encoded on first request.
pub struct MermaidLiveResult {
    #[cfg(not(feature = "svg-only"))]
    rendered: Rendered,
    #[cfg(feature = "svg-only")]
    rendered: SvgRendered,
    svg: OnceCell<Vec<u8>>,
    #[cfg(not(feature = "svg-only"))]
    cl2d: OnceCell<Vec<u8>>,
    #[cfg(not(feature = "svg-only"))]
    ae2d: OnceCell<Vec<u8>>,
    report: OnceCell<Vec<u8>>,
}

impl MermaidLiveResult {
    /// The bytes for `output`, or `None` for an unknown output.
    pub fn data(&self, output: u32) -> Option<&[u8]> {
        let r = &self.rendered;
        Some(match output {
            OUTPUT_SVG => self.svg.get_or_init(|| r.svg().into_bytes()),
            #[cfg(not(feature = "svg-only"))]
            OUTPUT_CL2D => self.cl2d.get_or_init(|| r.cl2d()),
            #[cfg(not(feature = "svg-only"))]
            OUTPUT_AE2D => self.ae2d.get_or_init(|| r.ae2d()),
            OUTPUT_REPORT_JSON => self.report.get_or_init(|| r.report_json().into_bytes()),
            _ => return None,
        })
    }

    /// Whether the diagram was drawn.
    pub fn drawn(&self) -> bool {
        self.rendered.report.drawn
    }
}

/// The options `flags` encode.
pub fn options_from_flags(flags: u32) -> Options {
    let theme = match flags & 0b11 {
        THEME_DARK => Theme::Dark,
        THEME_CSS_VARS => Theme::CssVars,
        _ => Theme::Light,
    };
    Options {
        theme,
        streaming: flags & FLAG_STREAMING != 0,
        edge_hits: flags & FLAG_EDGE_HITS != 0,
        ..Options::default()
    }
}

/// Renders UTF-8 `code` (invalid sequences become U+FFFD) with `flags`.
pub fn render_bytes(code: &[u8], flags: u32) -> MermaidLiveResult {
    let code = String::from_utf8_lossy(code);
    let options = options_from_flags(flags);
    MermaidLiveResult {
        #[cfg(not(feature = "svg-only"))]
        rendered: render(&code, &options),
        #[cfg(feature = "svg-only")]
        rendered: render_svg(&code, &options),
        svg: OnceCell::new(),
        #[cfg(not(feature = "svg-only"))]
        cl2d: OnceCell::new(),
        #[cfg(not(feature = "svg-only"))]
        ae2d: OnceCell::new(),
        report: OnceCell::new(),
    }
}

/// Renders `len` bytes of UTF-8 Mermaid source at `code`. Returns null if `code` is null
/// with a nonzero `len`, or on an internal error. Free the result with
/// [`mermaid_live_result_free`].
///
/// # Safety
///
/// `code` must point to `len` readable bytes (it may be null when `len` is 0).
#[no_mangle]
pub unsafe extern "C" fn mermaid_live_render(
    code: *const u8,
    len: usize,
    flags: u32,
) -> *mut MermaidLiveResult {
    if code.is_null() && len != 0 {
        return std::ptr::null_mut();
    }
    let bytes: &[u8] = if len == 0 {
        &[]
    } else {
        // SAFETY: the caller guarantees `code` points to `len` readable bytes.
        unsafe { std::slice::from_raw_parts(code, len) }
    };
    catch_unwind(|| Box::into_raw(Box::new(render_bytes(bytes, flags))))
        .unwrap_or(std::ptr::null_mut())
}

/// 1 if the diagram was drawn, 0 if not (see the report), -1 for a null result.
///
/// # Safety
///
/// `result` must be null or a pointer [`mermaid_live_render`] returned and not yet freed.
#[no_mangle]
pub unsafe extern "C" fn mermaid_live_result_drawn(result: *const MermaidLiveResult) -> i32 {
    // SAFETY: the caller guarantees `result` is null or live.
    match unsafe { result.as_ref() } {
        Some(r) => i32::from(r.drawn()),
        None => -1,
    }
}

/// The bytes of `output` (`MERMAID_LIVE_OUTPUT_*`), valid until the result is freed, with
/// their length in `*out_len`. Null (and length 0) for a null result, an unknown output or
/// an internal error. SVG and JSON are UTF-8 and not NUL-terminated.
///
/// # Safety
///
/// `result` must be null or live; `out_len` must be null or writable.
#[no_mangle]
pub unsafe extern "C" fn mermaid_live_result_data(
    result: *const MermaidLiveResult,
    output: u32,
    out_len: *mut usize,
) -> *const u8 {
    // SAFETY: the caller guarantees `result` is null or live.
    let data = unsafe { result.as_ref() }
        .and_then(|r| catch_unwind(AssertUnwindSafe(|| r.data(output))).ok().flatten());
    let (ptr, len) = data.map_or((std::ptr::null(), 0), |d| (d.as_ptr(), d.len()));
    if !out_len.is_null() {
        // SAFETY: the caller guarantees `out_len` is writable.
        unsafe { *out_len = len };
    }
    ptr
}

/// Frees a result. Null is ignored.
///
/// # Safety
///
/// `result` must be null or a pointer [`mermaid_live_render`] returned, freed only once.
#[no_mangle]
pub unsafe extern "C" fn mermaid_live_result_free(result: *mut MermaidLiveResult) {
    if !result.is_null() {
        // SAFETY: the caller guarantees `result` came from `Box::into_raw` in
        // `mermaid_live_render` and is freed once.
        drop(unsafe { Box::from_raw(result) });
    }
}

/// The library version as a NUL-terminated string.
#[no_mangle]
pub extern "C" fn mermaid_live_version() -> *const u8 {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr()
}

/// Allocates `len` bytes for the host to write source into (the web build, where the host
/// cannot hand Rust a pointer of its own). Free with [`mermaid_live_dealloc`].
#[no_mangle]
pub extern "C" fn mermaid_live_alloc(len: usize) -> *mut u8 {
    // A length past `isize::MAX` would panic in `with_capacity`: return null instead.
    catch_unwind(|| {
        let mut buf = Vec::<u8>::with_capacity(len.max(1));
        let ptr = buf.as_mut_ptr();
        std::mem::forget(buf);
        ptr
    })
    .unwrap_or(std::ptr::null_mut())
}

/// Frees memory from [`mermaid_live_alloc`].
///
/// # Safety
///
/// `ptr` and `len` must be exactly what one [`mermaid_live_alloc`] call used.
#[no_mangle]
pub unsafe extern "C" fn mermaid_live_dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: the caller guarantees `ptr` came from `mermaid_live_alloc(len)`, whose
        // vector had capacity `len.max(1)` and length 0.
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOW: &str = "flowchart LR\n  A[Client] --> B[API]\n";

    fn data(r: *const MermaidLiveResult, output: u32) -> Vec<u8> {
        let mut len = usize::MAX;
        // SAFETY: `r` is live and `len` is writable.
        let ptr = unsafe { mermaid_live_result_data(r, output, &mut len) };
        if ptr.is_null() {
            assert_eq!(len, 0);
            return Vec::new();
        }
        // SAFETY: the result owns `len` bytes at `ptr` until it is freed.
        unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec()
    }

    #[test]
    fn the_c_abi_renders_every_output_and_frees() {
        // SAFETY: `FLOW` is a live byte slice.
        let r = unsafe { mermaid_live_render(FLOW.as_ptr(), FLOW.len(), THEME_DARK) };
        assert!(!r.is_null());
        // SAFETY: `r` is live.
        assert_eq!(unsafe { mermaid_live_result_drawn(r) }, 1);
        let svg = String::from_utf8(data(r, OUTPUT_SVG)).unwrap();
        assert_eq!(svg, api_svg(FLOW, Theme::Dark), "the FFI's SVG is the API's");
        #[cfg(not(feature = "svg-only"))]
        {
            assert_eq!(&data(r, OUTPUT_CL2D)[..4], b"CL2D");
            assert_eq!(&data(r, OUTPUT_AE2D)[..4], b"AE2D");
        }
        #[cfg(feature = "svg-only")]
        {
            assert!(data(r, OUTPUT_CL2D).is_empty());
            assert!(data(r, OUTPUT_AE2D).is_empty());
        }
        let json = String::from_utf8(data(r, OUTPUT_REPORT_JSON)).unwrap();
        assert!(json.contains("\"drawn\":true"), "{json}");
        assert!(data(r, 99).is_empty(), "unknown output");
        // The same output twice is the same buffer.
        let mut n = 0;
        // SAFETY: `r` is live.
        let (p1, p2) = unsafe {
            (
                mermaid_live_result_data(r, OUTPUT_SVG, &mut n),
                mermaid_live_result_data(r, OUTPUT_SVG, &mut n),
            )
        };
        assert_eq!(p1, p2);
        // SAFETY: `r` came from `mermaid_live_render` and is freed once.
        unsafe { mermaid_live_result_free(r) };
    }

    fn api_svg(code: &str, theme: Theme) -> String {
        mermaid_live::render_svg(code, &Options { theme, ..Options::default() }).svg()
    }

    #[test]
    fn null_and_invalid_input_is_handled() {
        // SAFETY: null with a nonzero length is rejected before any read.
        assert!(unsafe { mermaid_live_render(std::ptr::null(), 5, 0) }.is_null());
        // SAFETY: null with zero length is the empty source.
        let r = unsafe { mermaid_live_render(std::ptr::null(), 0, 0) };
        assert!(!r.is_null());
        // SAFETY: `r` is live.
        assert_eq!(unsafe { mermaid_live_result_drawn(r) }, 0);
        assert!(String::from_utf8(data(r, OUTPUT_REPORT_JSON)).unwrap().contains("ML101"));
        // SAFETY: `r` is freed once; null is ignored; a null result reads as -1 / null.
        unsafe {
            mermaid_live_result_free(r);
            mermaid_live_result_free(std::ptr::null_mut());
            assert_eq!(mermaid_live_result_drawn(std::ptr::null()), -1);
            assert!(mermaid_live_result_data(std::ptr::null(), 0, std::ptr::null_mut()).is_null());
        }
        // Invalid UTF-8 is read lossily, not rejected.
        let bad = b"flowchart TD\n  A[\xff] --> B\n";
        // SAFETY: `bad` is a live byte slice.
        let r = unsafe { mermaid_live_render(bad.as_ptr(), bad.len(), 0) };
        // SAFETY: `r` is live, then freed once.
        unsafe {
            assert_eq!(mermaid_live_result_drawn(r), 1);
            mermaid_live_result_free(r);
        }
    }

    #[test]
    fn flags_pick_the_theme_and_streaming() {
        assert_eq!(options_from_flags(THEME_CSS_VARS | FLAG_STREAMING).theme, Theme::CssVars);
        assert!(options_from_flags(FLAG_STREAMING).streaming);
        assert!(options_from_flags(FLAG_EDGE_HITS).edge_hits);
        assert!(!options_from_flags(FLAG_STREAMING).edge_hits);
        assert!(!options_from_flags(THEME_DARK).streaming);
        // A streaming prefix draws.
        let r = render_bytes(b"flowchart TD\n  A --> B\n  B --> C[Unfin", FLAG_STREAMING);
        assert!(r.drawn());
    }

    #[test]
    fn version_and_alloc_round_trip() {
        let v = mermaid_live_version();
        // SAFETY: the version is a static NUL-terminated string.
        let s = unsafe { std::ffi::CStr::from_ptr(v.cast()) };
        assert_eq!(s.to_str().unwrap(), env!("CARGO_PKG_VERSION"));
        let p = mermaid_live_alloc(16);
        assert!(!p.is_null());
        assert!(
            mermaid_live_alloc(usize::MAX).is_null(),
            "an impossible size is null, not a panic"
        );
        // SAFETY: `p` came from `mermaid_live_alloc(16)`.
        unsafe { mermaid_live_dealloc(p, 16) };
    }
}
