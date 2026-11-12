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

//! The C ABI: how a host without Rust -- an Android or iOS shell, a server
//! in another language -- compiles a route.
//!
//! The entry points are `aether_compile_tsx` for text and
//! `aether_compile_tsx_file` for a file with imports; both take the profile,
//! the trust and the scripting setting explicitly (the `AETHER_*` constants
//! below). The older `aether_transcode_*` names remain, with the options
//! their callers have always had.
//!
//! **Failure.** An entry point that returns a pointer returns null on
//! failure and leaves the reason with [`aether_compile_last_report`], per
//! thread, the way `errno` works: read it on the thread that made the call,
//! before the next one. A compile that succeeded with findings the profile
//! tolerated leaves those the same way. Nothing crosses the boundary as a
//! panic -- unwinding into C is undefined behaviour -- so a panic anywhere
//! inside is caught and reported as an internal error. (The compile runs on
//! its own thread and re-raises that thread's panics on the caller's, so
//! they land here too.)
//!
//! **Ownership.** A returned buffer belongs to the caller: bytes go back
//! through [`aether_compile_free_buffer`], strings through
//! [`aether_compile_free_string`].
//!
//! The crate is built as an `rlib` by the BUILD graph; the `cdylib` in
//! `Cargo.toml` is for a host that links the C ABI as a shared library, and
//! no BUILD target does that yet.

use crate::driver::{self, CompileError, CompileOptions, Source, Trust};
use crate::resolver::{DiskFileResolver, MemoryFileResolver};
use aether_web_ssr::{self, CompilerProfile, DiagnosticSink};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

/// `profile`: aborts on fatal findings only.
pub const AETHER_PROFILE_PERMISSIVE: u32 = 0;
/// `profile`: aborts on errors (the default everywhere else).
pub const AETHER_PROFILE_PARITY: u32 = 1;
/// `profile`: aborts on warnings.
pub const AETHER_PROFILE_STRICT: u32 = 2;
/// `trust`: code that is not the app's own.
pub const AETHER_TRUST_UNTRUSTED: u32 = 0;
/// `trust`: the app's own code.
pub const AETHER_TRUST_TRUSTED: u32 = 1;
/// `scripting`: handlers and helpers with no declarative form are findings.
pub const AETHER_SCRIPTING_OFF: u32 = 0;
/// `scripting`: they ship as script.
pub const AETHER_SCRIPTING_ON: u32 = 1;

thread_local! {
    /// What the last call on this thread had to say. See
    /// [`aether_compile_last_report`].
    static LAST_REPORT: RefCell<Option<CString>> = const { RefCell::new(None) };
}

fn set_report(text: Option<String>) {
    let text = text.filter(|t| !t.is_empty()).map(|t| {
        // A finding can quote source text, and source text can hold a NUL.
        CString::new(t.replace('\0', "\u{FFFD}")).unwrap_or_default()
    });
    LAST_REPORT.with(|r| *r.borrow_mut() = text);
}

/// Runs `body` with every failure -- an `Err`, or a panic anywhere inside --
/// turned into `None` and a report, so that nothing unwinds into the caller.
/// A body that succeeds returns its value and what it has to report, which
/// may be nothing.
fn guarded<T>(body: impl FnOnce() -> Result<(T, String), String>) -> Option<T> {
    set_report(None);
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(Ok((value, report))) => {
            set_report(Some(report));
            Some(value)
        }
        Ok(Err(report)) => {
            set_report(Some(report));
            None
        }
        Err(payload) => {
            let what = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no message".to_owned());
            set_report(Some(format!("internal error: {what}")));
            None
        }
    }
}

/// The text at `ptr`, which must be null or a valid NUL-terminated string.
///
/// # Safety
/// `ptr` is null or points to a NUL-terminated string that outlives `'a`.
unsafe fn text_at<'a>(ptr: *const c_char, what: &str) -> Result<&'a str, String> {
    if ptr.is_null() {
        return Err(format!("{what} is null"));
    }
    // A source that is not UTF-8 is refused rather than repaired: a lossy
    // conversion would compile a program the author did not write.
    CStr::from_ptr(ptr).to_str().map_err(|_| format!("{what} is not valid UTF-8"))
}

fn options<'a>(
    profile: u32,
    trust: u32,
    scripting: u32,
    resolve_dir: Option<&'a str>,
) -> Result<CompileOptions<'a>, String> {
    let profile = match profile {
        AETHER_PROFILE_PERMISSIVE => CompilerProfile::Permissive,
        AETHER_PROFILE_PARITY => CompilerProfile::Parity,
        AETHER_PROFILE_STRICT => CompilerProfile::Strict,
        other => {
            return Err(format!(
                "profile must be 0 (permissive), 1 (parity) or 2 (strict), not {other}"
            ))
        }
    };
    let trust = match trust {
        AETHER_TRUST_UNTRUSTED => Trust::Untrusted,
        AETHER_TRUST_TRUSTED => Trust::Trusted,
        other => return Err(format!("trust must be 0 (untrusted) or 1 (trusted), not {other}")),
    };
    let scripting = match scripting {
        AETHER_SCRIPTING_OFF => false,
        AETHER_SCRIPTING_ON => true,
        other => return Err(format!("scripting must be 0 (off) or 1 (on), not {other}")),
    };
    Ok(CompileOptions {
        profile,
        scripting,
        trust,
        resolve_dir: resolve_dir.map(Path::new),
        initial_state: None,
        component_libraries: &[],
    })
}

/// The bytes and the findings, or the reason there are no bytes.
fn finish(
    result: Result<Vec<u8>, CompileError>,
    sink: &DiagnosticSink,
) -> Result<(Vec<u8>, String), String> {
    match result {
        Ok(bytes) => Ok((bytes, sink.to_text())),
        Err(error) => Err(error.describe(sink)),
    }
}

/// Text compiled as `in_memory.tsx` with no directory: a `./` import
/// resolves to nothing (AE1062) and a `../` import leaves the empty root
/// (AE1061) -- never to whatever the process's working directory holds.
fn compile_text(text: &str, opts: &CompileOptions<'_>) -> Result<(Vec<u8>, String), String> {
    let mut sink = DiagnosticSink::new();
    let nothing = MemoryFileResolver::new(HashMap::new());
    let result = driver::compile(
        Source::Text { text, path: Path::new("in_memory.tsx") },
        &nothing,
        opts,
        &mut sink,
    );
    finish(result, &sink)
}

fn compile_file(path: &Path, opts: &CompileOptions<'_>) -> Result<(Vec<u8>, String), String> {
    let mut sink = DiagnosticSink::new();
    let result = driver::compile(Source::File { path }, &DiskFileResolver, opts, &mut sink);
    finish(result, &sink)
}

/// Hands `bytes` to the caller: the buffer's pointer, its length in
/// `*out_size`.
///
/// # Safety
/// `out_size` is valid for writes.
unsafe fn into_raw_buffer(bytes: Vec<u8>, out_size: *mut usize) -> *mut u8 {
    *out_size = bytes.len();
    let mut boxed = bytes.into_boxed_slice();
    let ptr = boxed.as_mut_ptr();
    std::mem::forget(boxed);
    ptr
}

/// Compiles TSX text to serialized `UIScreen` bytes.
///
/// `profile`, `trust` and `scripting` take the `AETHER_PROFILE_*`,
/// `AETHER_TRUST_*` and `AETHER_SCRIPTING_*` values. The text is compiled as
/// `in_memory.tsx` with no directory, so its relative imports resolve to
/// nothing. Returns the bytes with their length in `*out_size`, or null
/// with `*out_size` zero; [`aether_compile_last_report`] has the findings
/// either way.
///
/// # Safety
/// * `tsx_src` is null or a valid NUL-terminated string.
/// * `out_size` is a valid pointer to a writable `usize`.
/// * The returned buffer is freed with [`aether_compile_free_buffer`].
#[no_mangle]
pub unsafe extern "C" fn aether_compile_tsx(
    tsx_src: *const c_char,
    profile: u32,
    trust: u32,
    scripting: u32,
    out_size: *mut usize,
) -> *mut u8 {
    if out_size.is_null() {
        set_report(Some("out_size is null".to_owned()));
        return std::ptr::null_mut();
    }
    *out_size = 0;
    let bytes = guarded(|| {
        let text = unsafe { text_at(tsx_src, "tsx_src") }?;
        let opts = options(profile, trust, scripting, None)?;
        compile_text(text, &opts)
    });
    match bytes {
        Some(bytes) => into_raw_buffer(bytes, out_size),
        None => std::ptr::null_mut(),
    }
}

/// Compiles a TSX file from disk, with its imports, to serialized
/// `UIScreen` bytes.
///
/// `resolve_dir` is the project's source root: the file's relative imports
/// may not resolve outside it (AE1061). Null means the file's own directory.
/// The other arguments and the result are as for [`aether_compile_tsx`].
///
/// # Safety
/// * `file_path` is null or a valid NUL-terminated string.
/// * `resolve_dir` is null or a valid NUL-terminated string.
/// * `out_size` is a valid pointer to a writable `usize`.
/// * The returned buffer is freed with [`aether_compile_free_buffer`].
#[no_mangle]
pub unsafe extern "C" fn aether_compile_tsx_file(
    file_path: *const c_char,
    resolve_dir: *const c_char,
    profile: u32,
    trust: u32,
    scripting: u32,
    out_size: *mut usize,
) -> *mut u8 {
    if out_size.is_null() {
        set_report(Some("out_size is null".to_owned()));
        return std::ptr::null_mut();
    }
    *out_size = 0;
    let bytes = guarded(|| {
        let path = unsafe { text_at(file_path, "file_path") }?;
        let resolve_dir = if resolve_dir.is_null() {
            None
        } else {
            Some(unsafe { text_at(resolve_dir, "resolve_dir") }?)
        };
        let opts = options(profile, trust, scripting, resolve_dir)?;
        compile_file(Path::new(path), &opts)
    });
    match bytes {
        Some(bytes) => into_raw_buffer(bytes, out_size),
        None => std::ptr::null_mut(),
    }
}

/// What the last compile on this thread had to say: its findings, and the
/// reason it failed if it did. Null when it succeeded without a finding.
/// Each call to a compile entry point replaces it. The string is a copy
/// that belongs to the caller; free it with [`aether_compile_free_string`].
#[no_mangle]
pub extern "C" fn aether_compile_last_report() -> *mut c_char {
    LAST_REPORT.with(|r| match &*r.borrow() {
        Some(text) => text.clone().into_raw(),
        None => std::ptr::null_mut(),
    })
}

/// Frees a buffer returned by a compile entry point. Null is ignored.
///
/// # Safety
/// `ptr` is null or a pointer returned by this crate's compile entry points,
/// not yet freed, and `size` is the length that came with it.
#[no_mangle]
pub unsafe extern "C" fn aether_compile_free_buffer(ptr: *mut u8, size: usize) {
    if !ptr.is_null() {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, size)));
    }
}

/// Frees a string returned by [`aether_compile_last_report`] or
/// [`aether_transcode_tsx_to_html`]. Null is ignored.
///
/// # Safety
/// `ptr` is null or a pointer returned by this crate's string-returning
/// entry points, not yet freed.
#[no_mangle]
pub unsafe extern "C" fn aether_compile_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(CString::from_raw(ptr));
    }
}

// ---------------------------------------------------------------------------
// The original entry points, kept for their callers
// ---------------------------------------------------------------------------

/// [`aether_compile_tsx`] with the options this entry point has always
/// used: `parity`, trusted, scripting on.
///
/// # Safety
/// As for [`aether_compile_tsx`]; free the buffer with
/// [`aether_transcode_free_buffer`].
#[no_mangle]
pub unsafe extern "C" fn aether_transcode_tsx_to_protobuf(
    tsx_src: *const c_char,
    out_size: *mut usize,
) -> *mut u8 {
    aether_compile_tsx(
        tsx_src,
        AETHER_PROFILE_PARITY,
        AETHER_TRUST_TRUSTED,
        AETHER_SCRIPTING_ON,
        out_size,
    )
}

/// [`aether_compile_tsx_file`] with the options this entry point has always
/// used: `parity`, trusted, scripting on.
///
/// # Safety
/// As for [`aether_compile_tsx_file`]; free the buffer with
/// [`aether_transcode_free_buffer`].
#[no_mangle]
pub unsafe extern "C" fn aether_transcode_tsx_file_to_protobuf(
    file_path: *const c_char,
    resolve_dir: *const c_char,
    out_size: *mut usize,
) -> *mut u8 {
    aether_compile_tsx_file(
        file_path,
        resolve_dir,
        AETHER_PROFILE_PARITY,
        AETHER_TRUST_TRUSTED,
        AETHER_SCRIPTING_ON,
        out_size,
    )
}

/// TSX text, compiled as [`aether_transcode_tsx_to_protobuf`] compiles it,
/// rendered to the route's first HTML chunk by the single-pass server
/// renderer. Returns the HTML as a NUL-terminated string with its length in
/// `*out_size`, or null with `*out_size` zero and the reason in
/// [`aether_compile_last_report`].
///
/// # Safety
/// * `tsx_src`, `route_path` (e.g. `"/"`) and `style_css_url` (e.g. `"/_aether/styles/aether.css"`)
///   are null or valid NUL-terminated strings.
/// * `out_size` is a valid pointer to a writable `usize`.
/// * The returned string is freed with [`aether_transcode_free_string`].
#[no_mangle]
pub unsafe extern "C" fn aether_transcode_tsx_to_html(
    tsx_src: *const c_char,
    route_path: *const c_char,
    style_css_url: *const c_char,
    out_size: *mut usize,
) -> *mut c_char {
    if out_size.is_null() {
        set_report(Some("out_size is null".to_owned()));
        return std::ptr::null_mut();
    }
    *out_size = 0;
    let html = guarded(|| {
        let text = unsafe { text_at(tsx_src, "tsx_src") }?;
        let route = unsafe { text_at(route_path, "route_path") }?;
        let style_url = unsafe { text_at(style_css_url, "style_css_url") }?;
        let opts = options(AETHER_PROFILE_PARITY, AETHER_TRUST_TRUSTED, AETHER_SCRIPTING_ON, None)?;
        let (bytes, report) = compile_text(text, &opts)?;
        let registry = aether_web_ssr::css::AtomicStyleRegistry::new(
            aether_web_ssr::css::CompilationMode::Production,
        )
        .freeze();
        let artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass(
            &bytes, route, style_url, "h", "{}", true, &registry,
        )
        .map_err(|e| format!("single-pass SSR HTML generation failed: {e:?}"))?;
        let html = CString::new(artifacts.shell_root_html)
            .map_err(|_| "the rendered HTML contains a NUL byte".to_owned())?;
        Ok((html, report))
    });
    match html {
        Some(html) => {
            *out_size = html.as_bytes().len();
            html.into_raw()
        }
        None => std::ptr::null_mut(),
    }
}

/// [`aether_compile_free_buffer`].
///
/// # Safety
/// As for [`aether_compile_free_buffer`].
#[no_mangle]
pub unsafe extern "C" fn aether_transcode_free_buffer(ptr: *mut u8, size: usize) {
    aether_compile_free_buffer(ptr, size)
}

/// [`aether_compile_free_string`].
///
/// # Safety
/// As for [`aether_compile_free_string`].
#[no_mangle]
pub unsafe extern "C" fn aether_transcode_free_string(ptr: *mut c_char) {
    aether_compile_free_string(ptr)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The current report as a Rust string, freed on the way.
    fn report() -> Option<String> {
        let ptr = aether_compile_last_report();
        if ptr.is_null() {
            return None;
        }
        let text = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
        unsafe { aether_compile_free_string(ptr) };
        Some(text)
    }

    /// Compiles `src` through the C ABI; the bytes, or the report of why not.
    fn compile(src: &str, profile: u32, trust: u32, scripting: u32) -> Result<Vec<u8>, String> {
        let c_src = CString::new(src).unwrap();
        let mut size = 0usize;
        let ptr =
            unsafe { aether_compile_tsx(c_src.as_ptr(), profile, trust, scripting, &mut size) };
        if ptr.is_null() {
            assert_eq!(size, 0, "a failed compile must report a zero length");
            return Err(report().unwrap_or_else(|| "(no report)".to_owned()));
        }
        assert!(size > 0);
        let bytes = unsafe { std::slice::from_raw_parts(ptr, size) }.to_vec();
        unsafe { aether_compile_free_buffer(ptr, size) };
        Ok(bytes)
    }

    const PLAIN: &str =
        "export default function App() { return <Box id=\"root\"><Text>hi</Text></Box>; }";

    /// A handler with no declarative form: script when scripting is on, an
    /// AE2101 error when it is off.
    const NEEDS_SCRIPT: &str = "export default function App() {
  const [count, setCount] = useState(0);
  return (
    <Box id=\"root\">
      <Button id=\"b\" onTap={() => { while (false) {} const next = count * 2 + 1; setCount(next); }}>script</Button>
      <Text id=\"t\">{count}</Text>
    </Box>
  );
}";

    #[test]
    fn a_panic_inside_is_a_null_result_and_an_internal_error_report() {
        let value: Option<()> = guarded(|| panic!("boom"));
        assert!(value.is_none());
        assert_eq!(report().as_deref(), Some("internal error: boom"));
        let value: Option<()> = guarded(|| panic!("{} {}", "formatted", 1));
        assert!(value.is_none());
        assert_eq!(report().as_deref(), Some("internal error: formatted 1"));
    }

    #[test]
    fn an_error_is_reported_and_a_clean_success_clears_the_report() {
        assert_eq!(guarded::<()>(|| Err("no good".to_owned())), None);
        assert_eq!(report().as_deref(), Some("no good"));
        assert_eq!(guarded(|| Ok((7, String::new()))), Some(7));
        assert_eq!(report(), None, "a clean success leaves nothing to report");
        assert_eq!(guarded(|| Ok((8, "one warning".to_owned()))), Some(8));
        assert_eq!(report().as_deref(), Some("one warning"));
        // The report is a copy each time, not consumed by reading it.
        assert_eq!(report().as_deref(), Some("one warning"));
    }

    #[test]
    fn a_report_with_a_nul_byte_survives_as_a_c_string() {
        assert_eq!(guarded::<()>(|| Err("a\0b".to_owned())), None);
        assert_eq!(report().as_deref(), Some("a\u{FFFD}b"));
    }

    #[test]
    fn null_and_malformed_arguments_are_reported_not_crashed() {
        let mut size = 1usize;
        unsafe {
            assert!(aether_compile_tsx(std::ptr::null(), 1, 1, 1, &mut size).is_null());
            assert_eq!(size, 0);
            assert_eq!(report().as_deref(), Some("tsx_src is null"));

            let not_utf8 = CString::new(vec![0xffu8, b'<', 0xc0]).unwrap();
            assert!(aether_compile_tsx(not_utf8.as_ptr(), 1, 1, 1, &mut size).is_null());
            assert_eq!(report().as_deref(), Some("tsx_src is not valid UTF-8"));

            let ok = CString::new(PLAIN).unwrap();
            assert!(aether_compile_tsx(ok.as_ptr(), 1, 1, 1, std::ptr::null_mut()).is_null());
            assert_eq!(report().as_deref(), Some("out_size is null"));

            assert!(aether_compile_tsx_file(
                std::ptr::null(),
                std::ptr::null(),
                1,
                1,
                1,
                &mut size
            )
            .is_null());
            assert_eq!(report().as_deref(), Some("file_path is null"));

            // The report of a failed compile is its diagnostics.
            let broken = CString::new("export default function App() { return <Box; }").unwrap();
            assert!(aether_compile_tsx(broken.as_ptr(), 1, 1, 1, &mut size).is_null());
            let text = report().expect("a syntax error is reported");
            assert!(text.contains("AE1001"), "{text}");

            // Freeing null is a no-op on every path.
            aether_compile_free_buffer(std::ptr::null_mut(), 0);
            aether_compile_free_string(std::ptr::null_mut());
        }
    }

    #[test]
    fn the_option_codes_are_validated_before_anything_is_compiled() {
        let err = compile(PLAIN, 3, 1, 1).unwrap_err();
        assert!(err.contains("profile") && err.contains("not 3"), "{err}");
        let err = compile(PLAIN, 1, 2, 1).unwrap_err();
        assert!(err.contains("trust") && err.contains("not 2"), "{err}");
        let err = compile(PLAIN, 1, 1, 9).unwrap_err();
        assert!(err.contains("scripting") && err.contains("not 9"), "{err}");
    }

    #[test]
    fn the_profile_and_the_scripting_setting_decide_what_compiles() {
        // Scripting on: the handler ships as script, nothing to report.
        assert!(compile(
            NEEDS_SCRIPT,
            AETHER_PROFILE_PARITY,
            AETHER_TRUST_TRUSTED,
            AETHER_SCRIPTING_ON
        )
        .is_ok());
        assert_eq!(report(), None);
        // Scripting off: an AE2101 error, which parity refuses ...
        let err = compile(
            NEEDS_SCRIPT,
            AETHER_PROFILE_PARITY,
            AETHER_TRUST_TRUSTED,
            AETHER_SCRIPTING_OFF,
        )
        .unwrap_err();
        assert!(err.contains("AE2101"), "{err}");
        // ... and permissive ships without the handler, reporting the finding.
        assert!(compile(
            NEEDS_SCRIPT,
            AETHER_PROFILE_PERMISSIVE,
            AETHER_TRUST_TRUSTED,
            AETHER_SCRIPTING_OFF
        )
        .is_ok());
        let text = report().expect("the tolerated finding is reported");
        assert!(text.contains("AE2101"), "{text}");
        // Trust is passed through: untrusted code compiles the same way.
        assert!(compile(
            PLAIN,
            AETHER_PROFILE_STRICT,
            AETHER_TRUST_UNTRUSTED,
            AETHER_SCRIPTING_OFF
        )
        .is_ok());
    }

    #[test]
    fn the_original_entry_point_is_parity_trusted_scripting_on() {
        let c_src = CString::new(NEEDS_SCRIPT).unwrap();
        let mut size = 0usize;
        let ptr = unsafe { aether_transcode_tsx_to_protobuf(c_src.as_ptr(), &mut size) };
        assert!(!ptr.is_null());
        let legacy = unsafe { std::slice::from_raw_parts(ptr, size) }.to_vec();
        unsafe { aether_transcode_free_buffer(ptr, size) };
        let explicit =
            compile(NEEDS_SCRIPT, AETHER_PROFILE_PARITY, AETHER_TRUST_TRUSTED, AETHER_SCRIPTING_ON)
                .unwrap();
        assert_eq!(legacy, explicit);
    }

    #[test]
    fn the_html_entry_point_reports_through_the_same_channel() {
        let bad = CString::new("not tsx at all <<<").unwrap();
        let route = CString::new("/").unwrap();
        let css = CString::new("/_aether/styles/aether.css").unwrap();
        let mut size = 5usize;
        unsafe {
            assert!(aether_transcode_tsx_to_html(
                bad.as_ptr(),
                route.as_ptr(),
                css.as_ptr(),
                &mut size
            )
            .is_null());
            assert_eq!(size, 0);
            assert!(report().is_some_and(|t| t.contains("AE1001")));
            assert!(aether_transcode_tsx_to_html(
                bad.as_ptr(),
                std::ptr::null(),
                css.as_ptr(),
                &mut size
            )
            .is_null());
            assert_eq!(report().as_deref(), Some("route_path is null"));
            let ok = CString::new(PLAIN).unwrap();
            let html =
                aether_transcode_tsx_to_html(ok.as_ptr(), route.as_ptr(), css.as_ptr(), &mut size);
            assert!(!html.is_null() && size > 0);
            assert_eq!(CStr::from_ptr(html).to_bytes().len(), size);
            aether_transcode_free_string(html);
            assert_eq!(report(), None);
        }
    }
}
