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

//! Platform font fallback matchers (`AFontMatcher` on Android, CoreText on Apple).

#[allow(unused_imports)]
use super::*;

/// Installs the platform's [`FontFallbackResolver`] if there is one and none is installed:
/// `AFontMatcher` on Android 10+, CoreText `CTFontCreateForString` on Apple platforms. `false`
/// when there is none (other platforms, older Android).
pub fn install_platform_font_fallback_resolver() -> bool {
    #[cfg(target_os = "android")]
    {
        if android_font_matcher::available() {
            if !FONT_FALLBACK_RESOLVER_INSTALLED.load(Ordering::Acquire) {
                set_font_fallback_resolver(Some(Box::new(
                    android_font_matcher::AndroidFontMatcher,
                )));
            }
            return true;
        }
    }
    #[cfg(target_vendor = "apple")]
    {
        if apple_font_matcher::available() {
            if !FONT_FALLBACK_RESOLVER_INSTALLED.load(Ordering::Acquire) {
                set_font_fallback_resolver(Some(Box::new(apple_font_matcher::AppleFontMatcher)));
            }
            return true;
        }
    }
    false
}

/// [`FontFallbackResolver`] over CoreText (`CTFontCreateForString` + `kCTFontURLAttribute` +
/// `CTFontCopyPostScriptName`) on iOS and macOS: resolves the exact system cascade font file and
/// collection index that CoreText selects for a grapheme cluster.
#[cfg(target_vendor = "apple")]
pub(crate) mod apple_font_matcher {
    use super::{
        face_postscript_name, font_epoch, is_default_ignorable, map_font_file_cached,
        resolve_ttc_index_with_text, FallbackRequest, FontFallbackResolver, HermeticResolver,
        LoadedFont, ResolvedFace,
    };
    use std::collections::HashMap;
    use std::ffi::{c_char, c_void, CStr};
    use std::sync::{Mutex, OnceLock};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CFRange {
        location: isize,
        length: isize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_CT_FONT_UI_FONT_USER_FIXED_PITCH: u32 = 1;
    const K_CT_FONT_UI_FONT_SYSTEM: u32 = 2;
    const K_CT_FONT_UI_FONT_EMPHASIZED_SYSTEM: u32 = 3;
    const K_CT_FONT_ITALIC_TRAIT: u32 = 1 << 0;
    const K_CT_FONT_BOLD_TRAIT: u32 = 1 << 1;
    const K_CT_FONT_ORIENTATION_HORIZONTAL: u32 = 1;

    type CFStringCreateWithBytesFn =
        unsafe extern "C" fn(*const c_void, *const u8, isize, u32, u8) -> *const c_void;
    type CFStringGetLengthFn = unsafe extern "C" fn(*const c_void) -> isize;
    type CFStringGetCStringFn = unsafe extern "C" fn(*const c_void, *mut c_char, isize, u32) -> u8;
    type CFURLGetFileSystemRepresentationFn =
        unsafe extern "C" fn(*const c_void, u8, *mut u8, isize) -> u8;
    type CFReleaseFn = unsafe extern "C" fn(*const c_void);
    type CTFontCreateUIFontForLanguageFn =
        unsafe extern "C" fn(u32, f64, *const c_void) -> *const c_void;
    type CTFontCreateWithNameFn =
        unsafe extern "C" fn(*const c_void, f64, *const c_void) -> *const c_void;
    type CTFontCreateCopyWithSymbolicTraitsFn =
        unsafe extern "C" fn(*const c_void, f64, *const c_void, u32, u32) -> *const c_void;
    type CTFontCreateForStringFn =
        unsafe extern "C" fn(*const c_void, *const c_void, CFRange) -> *const c_void;
    type CTFontCopyAttributeFn =
        unsafe extern "C" fn(*const c_void, *const c_void) -> *const c_void;
    type CTFontCopyPostScriptNameFn = unsafe extern "C" fn(*const c_void) -> *const c_void;
    type CTFontGetAdvancesForGlyphsFn =
        unsafe extern "C" fn(*const c_void, u32, *const u16, *mut CGSize, isize) -> f64;

    struct Api {
        cf_string_create_with_bytes: CFStringCreateWithBytesFn,
        cf_string_get_length: CFStringGetLengthFn,
        cf_string_get_c_string: CFStringGetCStringFn,
        cf_url_get_fs_rep: CFURLGetFileSystemRepresentationFn,
        cf_release: CFReleaseFn,
        ct_font_create_ui_font: CTFontCreateUIFontForLanguageFn,
        ct_font_create_with_name: CTFontCreateWithNameFn,
        ct_font_copy_with_traits: CTFontCreateCopyWithSymbolicTraitsFn,
        ct_font_create_for_string: CTFontCreateForStringFn,
        ct_font_copy_attribute: CTFontCopyAttributeFn,
        ct_font_copy_ps_name: CTFontCopyPostScriptNameFn,
        ct_font_get_advances_for_glyphs: Option<CTFontGetAdvancesForGlyphsFn>,
        k_ct_font_url_attribute: *const c_void,
    }

    // SAFETY: `Api` holds only immutable C function pointers and a process-constant `CFStringRef`.
    unsafe impl Send for Api {}
    unsafe impl Sync for Api {}

    fn api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| unsafe {
            let cf_lib = libc::dlopen(
                c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation".as_ptr(),
                libc::RTLD_LAZY | libc::RTLD_LOCAL,
            );
            let ct_lib = libc::dlopen(
                c"/System/Library/Frameworks/CoreText.framework/CoreText".as_ptr(),
                libc::RTLD_LAZY | libc::RTLD_LOCAL,
            );
            let sym = |lib: *mut c_void, name: &CStr| -> Option<*mut c_void> {
                let p = if !lib.is_null() {
                    libc::dlsym(lib, name.as_ptr())
                } else {
                    std::ptr::null_mut()
                };
                let p = if p.is_null() { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) } else { p };
                (!p.is_null()).then_some(p)
            };
            let url_attr_sym = sym(ct_lib, c"kCTFontURLAttribute")? as *const *const c_void;
            let k_ct_font_url_attribute = *url_attr_sym;
            if k_ct_font_url_attribute.is_null() {
                return None;
            }
            Some(Api {
                cf_string_create_with_bytes: std::mem::transmute::<
                    *mut c_void,
                    CFStringCreateWithBytesFn,
                >(sym(cf_lib, c"CFStringCreateWithBytes")?),
                cf_string_get_length: std::mem::transmute::<*mut c_void, CFStringGetLengthFn>(
                    sym(cf_lib, c"CFStringGetLength")?,
                ),
                cf_string_get_c_string: std::mem::transmute::<*mut c_void, CFStringGetCStringFn>(
                    sym(cf_lib, c"CFStringGetCString")?,
                ),
                cf_url_get_fs_rep: std::mem::transmute::<
                    *mut c_void,
                    CFURLGetFileSystemRepresentationFn,
                >(sym(cf_lib, c"CFURLGetFileSystemRepresentation")?),
                cf_release: std::mem::transmute::<*mut c_void, CFReleaseFn>(sym(
                    cf_lib,
                    c"CFRelease",
                )?),
                ct_font_create_ui_font: std::mem::transmute::<
                    *mut c_void,
                    CTFontCreateUIFontForLanguageFn,
                >(sym(
                    ct_lib,
                    c"CTFontCreateUIFontForLanguage",
                )?),
                ct_font_create_with_name: std::mem::transmute::<
                    *mut c_void,
                    CTFontCreateWithNameFn,
                >(sym(ct_lib, c"CTFontCreateWithName")?),
                ct_font_copy_with_traits: std::mem::transmute::<
                    *mut c_void,
                    CTFontCreateCopyWithSymbolicTraitsFn,
                >(sym(
                    ct_lib,
                    c"CTFontCreateCopyWithSymbolicTraits",
                )?),
                ct_font_create_for_string: std::mem::transmute::<
                    *mut c_void,
                    CTFontCreateForStringFn,
                >(sym(ct_lib, c"CTFontCreateForString")?),
                ct_font_copy_attribute: std::mem::transmute::<*mut c_void, CTFontCopyAttributeFn>(
                    sym(ct_lib, c"CTFontCopyAttribute")?,
                ),
                ct_font_copy_ps_name: std::mem::transmute::<
                    *mut c_void,
                    CTFontCopyPostScriptNameFn,
                >(sym(ct_lib, c"CTFontCopyPostScriptName")?),
                ct_font_get_advances_for_glyphs: sym(ct_lib, c"CTFontGetAdvancesForGlyphs").map(
                    |p| unsafe { std::mem::transmute::<*mut c_void, CTFontGetAdvancesForGlyphsFn>(p) },
                ),
                k_ct_font_url_attribute,
            })
        })
        .as_ref()
    }

    pub(super) fn available() -> bool {
        api().is_some()
    }

    unsafe fn make_cf_string(api: &Api, s: &str) -> *const c_void {
        (api.cf_string_create_with_bytes)(
            std::ptr::null(),
            s.as_ptr(),
            s.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
            0,
        )
    }

    unsafe fn create_named_font(api: &Api, name: &str, size: f64) -> *const c_void {
        let cf_name = make_cf_string(api, name);
        if cf_name.is_null() {
            return std::ptr::null();
        }
        let font = (api.ct_font_create_with_name)(cf_name, size, std::ptr::null());
        (api.cf_release)(cf_name);
        font
    }

    unsafe fn copy_ps_name(api: &Api, ct_font: *const c_void) -> String {
        let mut ps_name = String::new();
        if ct_font.is_null() {
            return ps_name;
        }
        let ps_cf = (api.ct_font_copy_ps_name)(ct_font);
        if !ps_cf.is_null() {
            let mut ps_buf = [0 as c_char; 256];
            if (api.cf_string_get_c_string)(
                ps_cf,
                ps_buf.as_mut_ptr(),
                ps_buf.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
            ) != 0
            {
                ps_name = CStr::from_ptr(ps_buf.as_ptr()).to_string_lossy().into_owned();
            }
            (api.cf_release)(ps_cf);
        }
        ps_name
    }

    #[derive(Default)]
    struct SbixAdvanceCache {
        epoch: u64,
        fonts: HashMap<(i32, u32), Option<usize>>,
        advances: HashMap<(i32, u32, u16), f32>,
    }

    /// Queries CoreText (`CTFontGetAdvancesForGlyphs`) for the horizontal advance of `glyph_id` in
    /// an Apple `sbix` color font (`AppleColorEmoji` / `.AppleColorEmojiUI`), matching CoreText's
    /// non-linear bitmap strike advance scaling.
    pub(crate) fn sbix_glyph_advance_px(
        font: &LoadedFont,
        size_px: f32,
        glyph_id: u16,
    ) -> Option<f32> {
        let api = api()?;
        let get_advances = api.ct_font_get_advances_for_glyphs?;
        let face = font.face.as_ref()?;
        static CACHE: OnceLock<Mutex<SbixAdvanceCache>> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(SbixAdvanceCache::default()));
        let size_bits = size_px.to_bits();
        let cur_epoch = font_epoch();
        let mut guard = cache.lock().ok()?;
        if guard.epoch != cur_epoch {
            for (_, ptr_opt) in guard.fonts.drain() {
                if let Some(ptr) = ptr_opt {
                    unsafe {
                        (api.cf_release)(ptr as *const c_void);
                    }
                }
            }
            guard.advances.clear();
            guard.epoch = cur_epoch;
        }
        if let Some(&adv) = guard.advances.get(&(font.font_id, size_bits, glyph_id)) {
            return Some(adv);
        }
        let ct_font_ptr = match guard.fonts.get(&(font.font_id, size_bits)).copied() {
            Some(cached) => cached,
            None => {
                let ps_name = face_postscript_name(face.as_ref()).unwrap_or_default();
                let created: Option<usize> = unsafe {
                    if ps_name.is_empty() {
                        None
                    } else if ps_name.starts_with('.') {
                        let ui_base = (api.ct_font_create_ui_font)(
                            K_CT_FONT_UI_FONT_SYSTEM,
                            size_px as f64,
                            std::ptr::null(),
                        );
                        let mut matched_font: *const c_void = std::ptr::null();
                        if !ui_base.is_null() {
                            let probe = make_cf_string(api, "\u{1F3E0}");
                            if !probe.is_null() {
                                let probe_len = (api.cf_string_get_length)(probe);
                                matched_font = (api.ct_font_create_for_string)(
                                    ui_base,
                                    probe,
                                    CFRange { location: 0, length: probe_len },
                                );
                                (api.cf_release)(probe);
                            }
                            (api.cf_release)(ui_base);
                        }
                        if !matched_font.is_null() {
                            if copy_ps_name(api, matched_font) == ps_name {
                                Some(matched_font as usize)
                            } else {
                                (api.cf_release)(matched_font);
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        let candidate = create_named_font(api, &ps_name, size_px as f64);
                        if !candidate.is_null() {
                            if copy_ps_name(api, candidate) == ps_name {
                                Some(candidate as usize)
                            } else {
                                (api.cf_release)(candidate);
                                None
                            }
                        } else {
                            None
                        }
                    }
                };
                guard.fonts.insert((font.font_id, size_bits), created);
                created
            }
        }?;
        let adv = unsafe {
            let mut size_out = CGSize { width: 0.0, height: 0.0 };
            let sum = get_advances(
                ct_font_ptr as *const c_void,
                K_CT_FONT_ORIENTATION_HORIZONTAL,
                &glyph_id,
                &mut size_out,
                1,
            );
            let w = if size_out.width > 0.0 { size_out.width } else { sum };
            (w > 0.0 && w.is_finite()).then_some(w as f32)
        }?;
        guard.advances.insert((font.font_id, size_bits, glyph_id), adv);
        Some(adv)
    }

    unsafe fn extract_resolved_face(
        api: &Api,
        ct_font: *const c_void,
        text: &str,
    ) -> Option<ResolvedFace> {
        if ct_font.is_null() {
            return None;
        }
        let url = (api.ct_font_copy_attribute)(ct_font, api.k_ct_font_url_attribute);
        if url.is_null() {
            return None;
        }
        let mut path_buf = [0u8; 1024];
        let ok =
            (api.cf_url_get_fs_rep)(url, 1, path_buf.as_mut_ptr(), (path_buf.len() - 1) as isize);
        (api.cf_release)(url);
        if ok == 0 {
            return None;
        }
        let path =
            CStr::from_ptr(path_buf.as_ptr() as *const c_char).to_string_lossy().into_owned();
        if path.is_empty() {
            return None;
        }
        let ps_name = copy_ps_name(api, ct_font);
        if ps_name.contains("LastResort") || path.contains("LastResort") {
            return None;
        }
        let ttc_index = resolve_ttc_index_with_text(&path, &ps_name, text);
        if !text.is_empty() {
            let slice = map_font_file_cached(&path)?;
            let parsed = rustybuzz::ttf_parser::Face::parse(slice, ttc_index).ok()?;
            if !crate::fast_text::shaper_face_covers_text(&parsed, text) {
                return None;
            }
        }
        Some(ResolvedFace { path, ttc_index })
    }

    fn is_resolved_emoji_face(face: &ResolvedFace) -> bool {
        let Some(slice) = map_font_file_cached(&face.path) else {
            return false;
        };
        let Ok(parsed) = rustybuzz::ttf_parser::Face::parse(slice, face.ttc_index) else {
            return false;
        };
        HermeticResolver::is_emoji_face(&face.path, &parsed)
    }

    pub(crate) struct AppleFontMatcher;

    impl FontFallbackResolver for AppleFontMatcher {
        fn resolve(&self, request: &FallbackRequest<'_>) -> Option<ResolvedFace> {
            let api = api()?;
            if request.text.is_empty() {
                return None;
            }
            unsafe {
                let cf_text = make_cf_string(api, request.text);
                if cf_text.is_null() {
                    return None;
                }
                let utf16_len = (api.cf_string_get_length)(cf_text);
                if utf16_len <= 0 {
                    (api.cf_release)(cf_text);
                    return None;
                }

                let first_locale = request.locale.split(',').next().unwrap_or("").trim();
                let cf_locale = if first_locale.is_empty() {
                    std::ptr::null()
                } else {
                    make_cf_string(api, first_locale)
                };

                let base_font = match request.family_code {
                    2 => {
                        let f = create_named_font(api, "TimesNewRomanPSMT", 16.0);
                        if !f.is_null() {
                            f
                        } else {
                            (api.ct_font_create_ui_font)(K_CT_FONT_UI_FONT_SYSTEM, 16.0, cf_locale)
                        }
                    }
                    3 => {
                        let f = create_named_font(api, "Menlo-Regular", 16.0);
                        if !f.is_null() {
                            f
                        } else {
                            (api.ct_font_create_ui_font)(
                                K_CT_FONT_UI_FONT_USER_FIXED_PITCH,
                                16.0,
                                cf_locale,
                            )
                        }
                    }
                    4 => {
                        let f = create_named_font(api, "SnellRoundhand", 16.0);
                        if !f.is_null() {
                            f
                        } else {
                            (api.ct_font_create_ui_font)(K_CT_FONT_UI_FONT_SYSTEM, 16.0, cf_locale)
                        }
                    }
                    _ => {
                        let ui_type = if request.weight >= 600 {
                            K_CT_FONT_UI_FONT_EMPHASIZED_SYSTEM
                        } else {
                            K_CT_FONT_UI_FONT_SYSTEM
                        };
                        (api.ct_font_create_ui_font)(ui_type, 16.0, cf_locale)
                    }
                };
                if !cf_locale.is_null() {
                    (api.cf_release)(cf_locale);
                }
                if base_font.is_null() {
                    (api.cf_release)(cf_text);
                    return None;
                }

                let mut trait_mask = 0u32;
                if request.italic {
                    trait_mask |= K_CT_FONT_ITALIC_TRAIT;
                }
                if request.weight >= 600 {
                    trait_mask |= K_CT_FONT_BOLD_TRAIT;
                }
                let styled_font = if trait_mask != 0 {
                    let copied = (api.ct_font_copy_with_traits)(
                        base_font,
                        16.0,
                        std::ptr::null(),
                        trait_mask,
                        trait_mask,
                    );
                    if !copied.is_null() {
                        (api.cf_release)(base_font);
                        copied
                    } else {
                        base_font
                    }
                } else {
                    base_font
                };

                let matched = (api.ct_font_create_for_string)(
                    styled_font,
                    cf_text,
                    CFRange { location: 0, length: utf16_len },
                );
                let mut result = if !matched.is_null() {
                    let face = extract_resolved_face(api, matched, request.text);
                    (api.cf_release)(matched);
                    face
                } else {
                    extract_resolved_face(api, styled_font, request.text)
                };
                (api.cf_release)(styled_font);
                (api.cf_release)(cf_text);

                // When emoji presentation is requested (e.g. VS16 on a base character covered by a
                // text font) and CoreText's cascade did not land on a color emoji face, resolve
                // `.AppleColorEmojiUI` for UI families or `AppleColorEmoji` otherwise.
                if request.prefer_emoji
                    && !request.text_presentation
                    && !result.as_ref().is_some_and(is_resolved_emoji_face)
                {
                    if matches!(request.family_code, 0 | 1) {
                        let ui_base = (api.ct_font_create_ui_font)(
                            K_CT_FONT_UI_FONT_SYSTEM,
                            16.0,
                            std::ptr::null(),
                        );
                        if !ui_base.is_null() {
                            let probe = make_cf_string(api, "\u{1F3E0}");
                            if !probe.is_null() {
                                let probe_len = (api.cf_string_get_length)(probe);
                                let ui_emoji = (api.ct_font_create_for_string)(
                                    ui_base,
                                    probe,
                                    CFRange { location: 0, length: probe_len },
                                );
                                (api.cf_release)(probe);
                                if !ui_emoji.is_null() {
                                    if let Some(face) =
                                        extract_resolved_face(api, ui_emoji, request.text)
                                    {
                                        if is_resolved_emoji_face(&face) {
                                            (api.cf_release)(ui_emoji);
                                            (api.cf_release)(ui_base);
                                            return Some(face);
                                        }
                                    }
                                    (api.cf_release)(ui_emoji);
                                }
                            }
                            (api.cf_release)(ui_base);
                        }
                    }
                    let emoji_font = create_named_font(api, "AppleColorEmoji", 16.0);
                    if !emoji_font.is_null() {
                        let face = extract_resolved_face(api, emoji_font, request.text);
                        (api.cf_release)(emoji_font);
                        if face.as_ref().is_some_and(is_resolved_emoji_face) {
                            result = face;
                        }
                    }
                }
                result
            }
        }
    }
}

/// [`FontFallbackResolver`] over the NDK font matcher (`AFontMatcher`, API 29+): the face Minikin
/// would draw a cluster with, for the run's family, style and locales. Loaded with `dlopen`, so the
/// library still loads on older devices (which keep the platform fallback).
#[cfg(target_os = "android")]
pub(super) mod android_font_matcher {
    use super::{FallbackRequest, FontFallbackResolver, ResolvedFace};
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::sync::OnceLock;

    type CreateFn = unsafe extern "C" fn() -> *mut c_void;
    type DestroyFn = unsafe extern "C" fn(*mut c_void);
    type SetStyleFn = unsafe extern "C" fn(*mut c_void, u16, bool);
    type SetLocalesFn = unsafe extern "C" fn(*mut c_void, *const c_char);
    type MatchFn = unsafe extern "C" fn(
        *const c_void,
        *const c_char,
        *const u16,
        u32,
        *mut u32,
    ) -> *mut c_void;
    type CloseFn = unsafe extern "C" fn(*mut c_void);
    type GetPathFn = unsafe extern "C" fn(*const c_void) -> *const c_char;
    type GetCollectionIndexFn = unsafe extern "C" fn(*const c_void) -> usize;

    struct Api {
        create: CreateFn,
        destroy: DestroyFn,
        set_style: SetStyleFn,
        /// Optional: without it the matcher uses the system locales.
        set_locales: Option<SetLocalesFn>,
        match_text: MatchFn,
        close: CloseFn,
        get_path: GetPathFn,
        get_collection_index: GetCollectionIndexFn,
    }

    fn api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| {
            // SAFETY: `dlopen` / `dlsym` with NUL-terminated names; each symbol is transmuted to
            // its NDK signature (`android/font_matcher.h`, `android/font.h`).
            unsafe {
                let lib =
                    libc::dlopen(c"libandroid.so".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
                if lib.is_null() {
                    return None;
                }
                let sym = |name: &CStr| {
                    let p = libc::dlsym(lib, name.as_ptr());
                    (!p.is_null()).then_some(p)
                };
                Some(Api {
                    create: std::mem::transmute::<*mut c_void, CreateFn>(sym(
                        c"AFontMatcher_create",
                    )?),
                    destroy: std::mem::transmute::<*mut c_void, DestroyFn>(sym(
                        c"AFontMatcher_destroy",
                    )?),
                    set_style: std::mem::transmute::<*mut c_void, SetStyleFn>(sym(
                        c"AFontMatcher_setStyle",
                    )?),
                    set_locales: sym(c"AFontMatcher_setLocales")
                        .map(|p| std::mem::transmute::<*mut c_void, SetLocalesFn>(p)),
                    match_text: std::mem::transmute::<*mut c_void, MatchFn>(sym(
                        c"AFontMatcher_match",
                    )?),
                    close: std::mem::transmute::<*mut c_void, CloseFn>(sym(c"AFont_close")?),
                    get_path: std::mem::transmute::<*mut c_void, GetPathFn>(sym(
                        c"AFont_getFontFilePath",
                    )?),
                    get_collection_index: std::mem::transmute::<*mut c_void, GetCollectionIndexFn>(
                        sym(c"AFont_getCollectionIndex")?,
                    ),
                })
            }
        })
        .as_ref()
    }

    pub(super) fn available() -> bool {
        api().is_some()
    }

    /// The generic family `AFontMatcher_match` is asked for, per FastText family code.
    fn family_name(family_code: u8) -> &'static CStr {
        match family_code {
            2 => c"serif",
            3 => c"monospace",
            4 => c"cursive",
            _ => c"sans-serif",
        }
    }

    pub(crate) struct AndroidFontMatcher;

    impl FontFallbackResolver for AndroidFontMatcher {
        fn resolve(&self, request: &FallbackRequest<'_>) -> Option<ResolvedFace> {
            let api = api()?;
            let text: Vec<u16> = request.text.encode_utf16().collect();
            if text.is_empty() {
                return None;
            }
            let locales = CString::new(request.locale).ok().filter(|l| !l.is_empty());
            // SAFETY: the matcher and font are used only between their create / match and
            // destroy / close calls; `text`, `locales` and the family name outlive the calls, and
            // the font's path is copied before the font is closed.
            unsafe {
                let matcher = (api.create)();
                if matcher.is_null() {
                    return None;
                }
                (api.set_style)(matcher, request.weight, request.italic);
                if let (Some(set_locales), Some(locales)) = (api.set_locales, &locales) {
                    set_locales(matcher, locales.as_ptr());
                }
                let mut run_length = 0u32;
                let font = (api.match_text)(
                    matcher,
                    family_name(request.family_code).as_ptr(),
                    text.as_ptr(),
                    text.len() as u32,
                    &mut run_length,
                );
                let face = if font.is_null() {
                    None
                } else {
                    let path = (api.get_path)(font);
                    let face = (!path.is_null()).then(|| ResolvedFace {
                        path: CStr::from_ptr(path).to_string_lossy().into_owned(),
                        ttc_index: (api.get_collection_index)(font) as u32,
                    });
                    (api.close)(font);
                    face
                };
                (api.destroy)(matcher);
                face
            }
        }
    }
}
