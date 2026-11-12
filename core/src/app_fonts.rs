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

//! The fonts an app bundles: its stylesheets' `@font-face` rules, which the build ships with
//! every client and lists in the design tokens (`DesignTokens.font_faces`).
//!
//! When a token bundle loads, the core records the faces and the app's default families: the
//! first family the `font.sans` / `font.mono` tokens name, when the app bundles it (as on the
//! web, where `html, body { font-family: var(--font-sans) }`). The host resolves each face's
//! `src` to a font file (an Android asset, an iOS bundle resource, a test runfile), registers it
//! with its platform text stack, and hands the file to FastText ([`register_app_font_face`]),
//! which draws the default families with the app's faces in place of the system ones.
//! [`aether_render_flags::set_app_font_families`] makes text that names a bundled family resolve
//! to it.

use crate::layout_rust_proto as proto;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;

/// One bundled face (`FontFace`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFontFace {
    pub family: String,
    pub weight: u16,
    /// A variable face's upper weight bound; `0` for a static face.
    pub max_weight: u16,
    pub italic: bool,
    pub src: String,
}

/// The app's bundled faces and default families.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppFonts {
    pub faces: Vec<AppFontFace>,
    /// The bundled family the `font.sans` token names first (its spelling in the faces).
    pub default_sans: Option<String>,
    /// The bundled family the `font.mono` token names first.
    pub default_mono: Option<String>,
}

static APP_FONTS: RwLock<AppFonts> =
    RwLock::new(AppFonts { faces: Vec::new(), default_sans: None, default_mono: None });
static APP_FONTS_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The design token keys whose first bundled family is the app's default sans / mono family.
const SANS_TOKEN_KEYS: [&str; 2] = ["font.sans", "font-sans"];
const MONO_TOKEN_KEYS: [&str; 2] = ["font.mono", "font-mono"];

/// The first entry of the CSS `font-family` list `css` when it names a family in `faces` (its
/// spelling there); `None` when the list starts with a generic family or another name.
fn first_bundled_family(css: &str, faces: &[AppFontFace]) -> Option<String> {
    let first = css.split(',').next()?.trim().trim_matches(|c| c == '"' || c == '\'').trim();
    if first.is_empty() {
        return None;
    }
    faces.iter().find(|f| f.family.eq_ignore_ascii_case(first)).map(|f| f.family.clone())
}

/// Records the faces and default families of `bundle`; a no-op when they did not change.
pub fn set_from_bundle(bundle: proto::DesignTokensView<'_>) {
    set(fonts_from_bundle(bundle));
}

/// The faces and default families `bundle` lists.
pub fn fonts_from_bundle(bundle: proto::DesignTokensView<'_>) -> AppFonts {
    let faces: Vec<AppFontFace> = bundle
        .font_faces()
        .iter()
        .filter_map(|f| {
            let family = f.family().to_str().unwrap_or_default().trim().to_string();
            let src = f.src().to_str().unwrap_or_default().trim().to_string();
            if family.is_empty() || src.is_empty() {
                return None;
            }
            let weight = if f.weight() > 0 { f.weight().clamp(1, 1000) as u16 } else { 400 };
            let max_weight = if f.max_weight() > i32::from(weight) {
                f.max_weight().clamp(1, 1000) as u16
            } else {
                0
            };
            Some(AppFontFace { family, weight, max_weight, italic: f.italic(), src })
        })
        .collect();
    let token_value = |keys: &[&str]| {
        bundle.tokens().iter().find_map(|t| {
            let key = t.key().to_str().unwrap_or_default();
            keys.contains(&key).then(|| t.string_val().to_str().unwrap_or_default().to_string())
        })
    };
    let default_sans =
        token_value(&SANS_TOKEN_KEYS).and_then(|css| first_bundled_family(&css, &faces));
    let default_mono =
        token_value(&MONO_TOKEN_KEYS).and_then(|css| first_bundled_family(&css, &faces));
    AppFonts { faces, default_sans, default_mono }
}

/// Replaces the app's fonts (tests, and [`set_from_bundle`]); a no-op when unchanged.
pub fn set(fonts: AppFonts) {
    let Ok(mut slot) = APP_FONTS.write() else { return };
    if *slot == fonts {
        return;
    }
    let mut families: Vec<String> = Vec::new();
    for f in &fonts.faces {
        if !families.iter().any(|n| n.eq_ignore_ascii_case(&f.family)) {
            families.push(f.family.clone());
        }
    }
    aether_render_flags::set_app_font_families(
        &families,
        fonts.default_sans.as_deref(),
        fonts.default_mono.as_deref(),
    );
    *slot = fonts;
    APP_FONTS_GENERATION.fetch_add(1, Ordering::AcqRel);
    drop(slot);
    // The previous faces no longer draw; the host registers the new ones on its next sync.
    crate::fast_text::retire_app_fonts();
}

/// Forgets the app's fonts.
pub fn clear() {
    set(AppFonts::default());
}

/// A snapshot of the app's fonts.
pub fn get() -> AppFonts {
    APP_FONTS.read().map(|f| f.clone()).unwrap_or_default()
}

/// Advances on every change of the app's fonts, so a host re-syncs only then.
pub fn generation() -> u64 {
    APP_FONTS_GENERATION.load(Ordering::Acquire)
}

/// The app's fonts as the hosts read them: one line per entry, fields tab-separated:
/// `D\tsans\t<family>` / `D\tmono\t<family>` for the default families, then
/// `F\t<family>\t<weight>\t<max weight>\t<0|1 italic>\t<src>` per face. Tabs and newlines in a
/// field are replaced by spaces.
pub fn encoded() -> String {
    encode(&get())
}

/// [`encoded`] of `fonts`.
pub fn encode(fonts: &AppFonts) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let mut out = String::new();
    if let Some(sans) = &fonts.default_sans {
        out.push_str(&format!("D\tsans\t{}\n", clean(sans)));
    }
    if let Some(mono) = &fonts.default_mono {
        out.push_str(&format!("D\tmono\t{}\n", clean(mono)));
    }
    for f in &fonts.faces {
        out.push_str(&format!(
            "F\t{}\t{}\t{}\t{}\t{}\n",
            clean(&f.family),
            f.weight,
            f.max_weight,
            u8::from(f.italic),
            clean(&f.src)
        ));
    }
    out
}

/// The generic family FastText draws bundled `family` as: `1` for the default sans family, `3`
/// for the default mono family, `None` for another family.
pub fn fast_text_family_code(fonts: &AppFonts, family: &str) -> Option<u8> {
    if fonts.default_sans.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(family)) {
        Some(1)
    } else if fonts.default_mono.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(family)) {
        Some(3)
    } else {
        None
    }
}

/// Hands FastText the font file at `path` for a face of `family`: a default family's faces
/// replace the system faces FastText draws that generic family with (`1` sans, `3` mono). A
/// variable face is registered at every hundred of its weight range. Returns the first font id,
/// `-2` for a family FastText does not draw (another bundled family: the platform text stack
/// draws it), or `-1` when the file does not load.
pub fn register_app_font_face(
    path: &str,
    family: &str,
    weight: u16,
    max_weight: u16,
    italic: bool,
) -> i32 {
    let Some(family_code) = fast_text_family_code(&get(), family) else {
        return -2;
    };
    let weight = weight.clamp(1, 1000);
    let mut weights = vec![weight];
    if max_weight > weight {
        let mut w = (weight / 100 + 1) * 100;
        while w <= max_weight.min(1000) {
            weights.push(w);
            w += 100;
        }
    }
    let mut first = -1;
    for w in weights {
        let id = crate::fast_text::register_app_font(path, family_code, w, italic);
        if first < 0 {
            first = id;
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    use protobuf::{Parse, Serialize};

    fn bundle(
        sans: &str,
        mono: &str,
        faces: &[(&str, i32, i32, bool, &str)],
    ) -> proto::DesignTokens {
        let mut bundle = proto::DesignTokens::new();
        for (key, value) in [("font.sans", sans), ("font.mono", mono)] {
            let mut t = proto::DesignToken::new();
            t.set_key(key);
            t.set_type("fontFamily");
            t.set_string_val(value);
            bundle.tokens_mut().push(t);
        }
        for &(family, weight, max_weight, italic, src) in faces {
            let mut f = proto::FontFace::new();
            f.set_family(family);
            f.set_weight(weight);
            f.set_max_weight(max_weight);
            f.set_italic(italic);
            f.set_src(src);
            bundle.font_faces_mut().push(f);
        }
        // Through the wire format, as a client receives it.
        let bytes = bundle.serialize().expect("serialize").to_vec();
        proto::DesignTokens::parse(&bytes).expect("parse")
    }

    #[test]
    fn reads_faces_and_the_default_families_the_font_tokens_name_first() {
        let b = bundle(
            "'brand sans', system-ui, sans-serif",
            "ui-monospace, 'Brand Mono'",
            &[
                ("Brand Sans", 400, 0, false, "fonts/BrandSans-Regular.ttf"),
                ("Brand Sans", 100, 900, true, "fonts/BrandSans-Italic[wght].ttf"),
                ("Brand Mono", 400, 0, false, "fonts/BrandMono.ttf"),
                ("", 400, 0, false, "fonts/Nameless.ttf"),
                ("Brand Sans", 0, 300, false, "fonts/Defaults.ttf"),
            ],
        );
        let fonts = fonts_from_bundle(b.as_view());
        assert_eq!(fonts.default_sans.as_deref(), Some("Brand Sans"));
        // The mono token starts with a generic family: no bundled default.
        assert_eq!(fonts.default_mono, None);
        assert_eq!(fonts.faces.len(), 4, "a face without a family is skipped");
        assert_eq!(fonts.faces[1].max_weight, 900);
        // Weight 0 reads as 400, and a range below it as a static face.
        assert_eq!((fonts.faces[3].weight, fonts.faces[3].max_weight), (400, 0));
        assert_eq!(
            encode(&fonts),
            "D\tsans\tBrand Sans\n\
             F\tBrand Sans\t400\t0\t0\tfonts/BrandSans-Regular.ttf\n\
             F\tBrand Sans\t100\t900\t1\tfonts/BrandSans-Italic[wght].ttf\n\
             F\tBrand Mono\t400\t0\t0\tfonts/BrandMono.ttf\n\
             F\tBrand Sans\t400\t0\t0\tfonts/Defaults.ttf\n"
        );
        assert_eq!(fast_text_family_code(&fonts, "BRAND SANS"), Some(1));
        assert_eq!(fast_text_family_code(&fonts, "Brand Mono"), None);
    }
}
