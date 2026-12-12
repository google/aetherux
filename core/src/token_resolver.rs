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

// core/src/token_resolver.rs
// Rust Core Token Resolver for AetherUX

use std::collections::HashMap;

use crate::layout_rust_proto as proto;
use aether_common::icons;
use protobuf::{Parse as _, Serialize as _};

/// Canonical key of the `icon-style.family` token (Material icon corner style).
pub(crate) const ICON_FAMILY_TOKEN_KEY: &str = "icon-style-family";

/// `outlined` / `rounded` / `sharp`, the values of the `icon-style.family` token.
pub(crate) fn parse_icon_family_keyword(s: &str) -> Option<proto::IconFamily> {
    match s.trim().to_ascii_lowercase().as_str() {
        "outlined" => Some(proto::IconFamily::Outlined),
        "rounded" => Some(proto::IconFamily::Rounded),
        "sharp" => Some(proto::IconFamily::Sharp),
        _ => None,
    }
}

pub(crate) static GLOBAL_TOKEN_GENERATION: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

#[derive(Default)]
pub struct CoreTokenResolver {
    pub(crate) color_map: HashMap<String, u32>,
    pub(crate) dimension_map: HashMap<String, f32>,
    pub(crate) material_map: HashMap<String, proto::SurfaceMaterial>,
    pub(crate) string_map: HashMap<String, String>,
    /// `shadow` tokens (`--shadow-1: 0 1px 3px rgba(...)`), parsed into their layers. Keys keep a
    /// mode suffix (`shadow-1.dark`), as colors do.
    pub(crate) shadow_map: HashMap<String, Vec<proto::BoxShadowInfo>>,
    /// The `icon-style.family` token, parsed at ingest; `None` when absent or not a family
    /// keyword.
    pub(crate) icon_family: Option<proto::IconFamily>,
    /// The `sys.icon.<name>` string tokens, keyed by `<name>` in canonical (`-` for `.`) form.
    pub(crate) icon_overrides: HashMap<String, String>,
    pub(crate) loaded_hashes: std::collections::HashSet<String>,
    pub(crate) last_loaded_bytes: Vec<u8>,
    /// Advances on every load and clear. A host that derives a theme from the
    /// token maps keys that derivation on this value instead of re-reading
    /// the layout envelope to learn whether tokens changed.
    pub(crate) generation: u64,
}

impl CoreTokenResolver {
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of loads and clears so far; `0` until the first bundle lands.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Forgets every token.
    pub fn clear(&mut self) {
        self.color_map.clear();
        self.dimension_map.clear();
        self.material_map.clear();
        self.string_map.clear();
        self.shadow_map.clear();
        self.icon_family = None;
        self.icon_overrides.clear();
        self.loaded_hashes.clear();
        self.last_loaded_bytes.clear();
        crate::app_fonts::clear();
        self.generation += 1;
        GLOBAL_TOKEN_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Release);
    }

    pub fn is_hash_loaded(&self, hash: &str) -> bool {
        !hash.is_empty() && self.loaded_hashes.contains(hash)
    }

    pub fn is_bytes_loaded(&self, bytes: &[u8]) -> bool {
        !bytes.is_empty() && self.last_loaded_bytes == bytes
    }

    pub(crate) fn canonical_color_key(raw_key: &str) -> Option<String> {
        if raw_key.is_empty() {
            return None;
        }
        // A mode token (`<key>.dark`, `<key>.hc`, `<key>.hc.dark`: the bundler's spelling of a
        // token's `modes`) keeps its suffix on the canonical hyphenated base key.
        let (base, suffix) = MODE_SUFFIXES
            .iter()
            .find_map(|s| raw_key.strip_suffix(s).map(|b| (b, *s)))
            .unwrap_or((raw_key, ""));
        let clean = base.strip_prefix("--").unwrap_or(base);
        let hyphenated = clean.replace('.', "-");
        Some(if suffix.is_empty() { hyphenated } else { format!("{hyphenated}{suffix}") })
    }

    pub(crate) fn canonical_token_key(raw_key: &str) -> std::borrow::Cow<'_, str> {
        let clean = raw_key.strip_prefix("--").unwrap_or(raw_key);
        if clean.contains('.') {
            std::borrow::Cow::Owned(clean.replace('.', "-"))
        } else {
            std::borrow::Cow::Borrowed(clean)
        }
    }

    pub(crate) fn insert_color_aliases(&mut self, raw_key: &str, argb: u32) {
        if let Some(canonical) = Self::canonical_color_key(raw_key) {
            self.color_map.insert(canonical, argb);
        }
    }

    pub(crate) fn insert_dimension_aliases(&mut self, raw_key: &str, dp: f32) {
        if !raw_key.is_empty() {
            self.dimension_map.insert(Self::canonical_token_key(raw_key).into_owned(), dp);
        }
    }

    pub(crate) fn insert_material_aliases(
        &mut self,
        raw_key: &str,
        material: proto::SurfaceMaterial,
    ) {
        if !raw_key.is_empty() {
            self.material_map.insert(Self::canonical_token_key(raw_key).into_owned(), material);
        }
    }

    pub(crate) fn insert_string_aliases(&mut self, raw_key: &str, val: &str) {
        if !raw_key.is_empty() {
            let canonical = Self::canonical_token_key(raw_key);
            if let Some(name) = canonical.strip_prefix("sys-icon-") {
                if !val.trim().is_empty() {
                    self.icon_overrides.insert(name.to_string(), val.trim().to_string());
                }
            }
            self.string_map.insert(canonical.into_owned(), val.to_string());
        }
    }

    pub(crate) fn ingest_tokens<'a>(
        &mut self,
        tokens: impl IntoIterator<Item = proto::DesignTokenView<'a>>,
    ) {
        for token in tokens {
            let key = token.key().to_str().unwrap_or_default();
            if key.is_empty() {
                continue;
            }
            match token.r#type().to_str().unwrap_or_default() {
                "color" => {
                    let hex = token.string_val().to_str().unwrap_or_default();
                    if let Ok(argb) = parse_hex_color(hex) {
                        self.insert_color_aliases(key, argb);
                    }
                }
                "dimension" | "number" => {
                    let mut dp = token.float_val();
                    if dp == 0.0 {
                        let s = token.string_val().to_str().unwrap_or_default();
                        if let Some(parsed) = parse_dimension_token_str(s) {
                            dp = parsed;
                        }
                    }
                    self.insert_dimension_aliases(key, dp);
                }
                "shadow" | "boxShadow" => {
                    let s = token.string_val().to_str().unwrap_or_default();
                    if let (Some(canonical), Some(layers)) =
                        (Self::canonical_color_key(key), parse_shadow_token_layers(s))
                    {
                        self.shadow_map.insert(canonical, layers);
                    }
                }
                "surfaceMaterial" | "material" | "string" | "fontFamily" => {
                    let s = token.string_val().to_str().unwrap_or_default();
                    if !s.is_empty() {
                        self.insert_string_aliases(key, s);
                        // A font family list is never a material, whatever its families are called.
                        let is_font = token.r#type().to_str().unwrap_or_default() == "fontFamily";
                        if let Some(mat) =
                            aether_style_kv::parse_surface_material_keyword(s).filter(|_| !is_font)
                        {
                            self.insert_material_aliases(key, mat);
                        }
                        if Self::canonical_token_key(key) == ICON_FAMILY_TOKEN_KEY {
                            self.icon_family = parse_icon_family_keyword(s);
                        }
                    }
                }
                _ => {}
            }
        }
        self.generation += 1;
        GLOBAL_TOKEN_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Release);
    }

    pub fn load_bundle<'a>(
        &mut self,
        tokens: impl IntoIterator<Item = proto::DesignTokenView<'a>>,
    ) {
        self.last_loaded_bytes.clear();
        self.ingest_tokens(tokens);
    }

    pub fn resolve_color(&self, val: &proto::ColorValue) -> u32 {
        if !val.token_key().is_empty() {
            if let Some(argb) =
                self.resolve_color_by_key(val.token_key().to_str().unwrap_or_default())
            {
                return argb;
            }
        }
        val.argb()
    }

    pub fn resolve_dimension(&self, val: &proto::DimensionValue) -> f32 {
        if !val.token_key().is_empty() {
            if let Some(dp) =
                self.resolve_dimension_by_key(val.token_key().to_str().unwrap_or_default())
            {
                return dp;
            }
        }
        val.dp()
    }

    pub fn load_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            self.clear();
            return Ok(());
        }
        if self.is_bytes_loaded(bytes) {
            return Ok(());
        }
        let bundle = proto::DesignTokens::parse(bytes)
            .map_err(|e| format!("Failed to parse DesignTokens: {:?}", e))?;
        let hash = bundle.token_hash().to_str().unwrap_or_default();
        if !hash.is_empty() && self.loaded_hashes.contains(hash) {
            self.last_loaded_bytes = bytes.to_vec();
            return Ok(());
        }
        self.loaded_hashes.clear();
        if !hash.is_empty() {
            self.loaded_hashes.insert(hash.to_string());
        }
        self.last_loaded_bytes = bytes.to_vec();
        self.ingest_tokens(bundle.tokens());
        crate::app_fonts::set_from_bundle(bundle.as_view());
        Ok(())
    }

    pub fn resolve_color_by_key(&self, key: &str) -> Option<u32> {
        let canonical = Self::canonical_token_key(key);
        self.color_map.get(canonical.as_ref()).copied()
    }

    pub fn resolve_dimension_by_key(&self, key: &str) -> Option<f32> {
        let canonical = Self::canonical_token_key(key);
        self.dimension_map.get(canonical.as_ref()).copied()
    }

    pub fn resolve_material_by_key(&self, key: &str) -> Option<proto::SurfaceMaterial> {
        let canonical = Self::canonical_token_key(key);
        self.material_map.get(canonical.as_ref()).copied()
    }

    pub fn resolve_string_by_key(&self, key: &str) -> Option<&str> {
        let trimmed = key.trim();
        let inner = trimmed
            .strip_prefix("var(")
            .and_then(|s| s.strip_suffix(')'))
            .map(|s| s.split(',').next().unwrap_or(s).trim())
            .or_else(|| trimmed.strip_prefix('$'))
            .unwrap_or(trimmed);
        let canonical = Self::canonical_token_key(inner);
        self.string_map.get(canonical.as_ref()).map(String::as_str)
    }

    /// The app's Material icon corner style (`icon-style.family`); UNSPECIFIED when the token is
    /// absent or holds something other than `outlined`, `rounded` or `sharp`.
    pub fn resolve_icon_family(&self) -> proto::IconFamily {
        self.icon_family.unwrap_or(proto::IconFamily::Unspecified)
    }

    /// The bare icon name `raw` refers to: a token reference (`$sys.icon.back`,
    /// `var(--sys-icon-back)`, `sys.icon.back`) resolves through the string tokens, and a bare
    /// name (`back`) is replaced by its `sys.icon.<name>` token when the app (or the platform's
    /// token file) defines one. The result is a key into [`aether_common::icons`].
    pub fn icon_key<'a>(&'a self, raw: &'a str) -> &'a str {
        let trimmed = raw.trim();
        let is_token_ref = trimmed.starts_with('$')
            || trimmed.starts_with("var(")
            || trimmed.starts_with("--")
            || trimmed.starts_with("sys.icon.")
            || trimmed.starts_with("sys-icon-");
        if is_token_ref {
            if let Some(v) = self.resolve_string_by_key(trimmed).filter(|v| !v.trim().is_empty()) {
                return v.trim();
            }
        }
        let key = icons::semantic_key(trimmed);
        if key.is_empty() || key.contains(':') || self.icon_overrides.is_empty() {
            return key;
        }
        let override_for = |name: &str| -> Option<&'a str> {
            let canonical: std::borrow::Cow<'_, str> = if name.contains('.') {
                std::borrow::Cow::Owned(name.replace('.', "-"))
            } else {
                std::borrow::Cow::Borrowed(name)
            };
            self.icon_overrides.get(canonical.as_ref()).map(String::as_str)
        };
        // The name as written, then the semantic name it is an alias of (`overflow` picks up
        // `sys.icon.more`).
        override_for(key)
            .or_else(|| {
                icons::table()
                    .find(key)
                    .filter(|m| m.name != key)
                    .and_then(|m| override_for(m.name))
            })
            .unwrap_or(key)
    }

    pub fn resolve_material(&self, val: &proto::SurfaceMaterialValue) -> proto::SurfaceMaterial {
        if !val.token_key().is_empty() {
            if let Some(m) =
                self.resolve_material_by_key(val.token_key().to_str().unwrap_or_default())
            {
                return m;
            }
        }
        val.material()
    }

    /// `key`'s dark-scheme value: its `<key>.dark` token (the bundler's spelling of a token's
    /// `modes.dark`).
    pub fn resolve_dark_color_by_key(&self, key: &str) -> Option<u32> {
        self.resolve_mode_color_by_key(key, DARK_SUFFIX)
    }

    /// `key`'s `<key><suffix>` mode token (`.dark`, `.hc`, `.hc.dark`) under its canonical key.
    pub(crate) fn resolve_mode_color_by_key(&self, key: &str, suffix: &str) -> Option<u32> {
        let canonical = Self::canonical_token_key(key);
        self.color_map.get(&format!("{canonical}{suffix}")).copied()
    }

    /// `key`'s value in every [`TokenTheme`] (indexed by [`TokenTheme::index`]), or `None` when
    /// the base token is unknown. See [`TokenTheme`] for the fallback chain.
    pub fn resolve_color_themes(&self, key: &str) -> Option<[u32; TokenTheme::COUNT]> {
        let base = self.resolve_color_by_key(key)?;
        let dark = self.resolve_mode_color_by_key(key, DARK_SUFFIX);
        let hc = self.resolve_mode_color_by_key(key, HC_SUFFIX);
        let hc_dark = self.resolve_mode_color_by_key(key, HC_DARK_SUFFIX);
        let mut out = [base; TokenTheme::COUNT];
        for theme in TokenTheme::ALL {
            out[theme.index()] = match (theme.dark, theme.high_contrast) {
                (false, false) => base,
                (true, false) => dark.unwrap_or(base),
                (false, true) => hc.unwrap_or(base),
                // A light high-contrast value only carries into dark mode for a token the dark
                // scheme leaves alone; otherwise the dark value wins over it.
                (true, true) => {
                    hc_dark.or(if dark.is_none() { hc } else { None }).or(dark).unwrap_or(base)
                }
            };
        }
        Some(out)
    }

    /// A `shadow` token's layers in every [`TokenTheme`], with the color fallback chain
    /// ([`Self::resolve_color_themes`]); `None` when the base token is unknown. `none` is no
    /// layers.
    pub fn resolve_shadow_themes(
        &self,
        key: &str,
    ) -> Option<[&[proto::BoxShadowInfo]; TokenTheme::COUNT]> {
        let canonical = Self::canonical_token_key(key);
        let get =
            |suffix: &str| self.shadow_map.get(&format!("{canonical}{suffix}")).map(Vec::as_slice);
        let base = get("")?;
        let dark = get(DARK_SUFFIX);
        let hc = get(HC_SUFFIX);
        let hc_dark = get(HC_DARK_SUFFIX);
        let mut out = [base; TokenTheme::COUNT];
        for theme in TokenTheme::ALL {
            out[theme.index()] = match (theme.dark, theme.high_contrast) {
                (false, false) => base,
                (true, false) => dark.unwrap_or(base),
                (false, true) => hc.unwrap_or(base),
                (true, true) => {
                    hc_dark.or(if dark.is_none() { hc } else { None }).or(dark).unwrap_or(base)
                }
            };
        }
        Some(out)
    }

    /// `key`'s value in `theme` ([`Self::resolve_color_themes`]).
    pub fn resolve_color_for(&self, key: &str, theme: TokenTheme) -> Option<u32> {
        self.resolve_color_themes(key).map(|v| v[theme.index()])
    }
}

/// The suffix of a token's `modes.dark` value (`<key>.dark`).
pub const DARK_SUFFIX: &str = ".dark";
/// The suffix of a token's `modes.highContrast` value (`<key>.hc`).
pub const HC_SUFFIX: &str = ".hc";
/// The suffix of a token's `modes.highContrastDark` value (`<key>.hc.dark`).
pub const HC_DARK_SUFFIX: &str = ".hc.dark";
/// Every mode suffix, longest first so `.hc.dark` is not read as `.dark`.
pub(crate) const MODE_SUFFIXES: [&str; 3] = [HC_DARK_SUFFIX, HC_SUFFIX, DARK_SUFFIX];

/// The token theme a color resolves for: color scheme x contrast. Both axes are late-bound: a
/// switch re-resolves shared styles (one paint pass) and refetches nothing.
///
/// A color token's value per theme:
/// - light: `<key>`
/// - dark: `<key>.dark`, else `<key>`
/// - light high contrast: `<key>.hc`, else `<key>`
/// - dark high contrast: `<key>.hc.dark`, else `<key>.hc` when the token has no `.dark` (a
///   scheme-invariant token), else `<key>.dark`, else `<key>`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TokenTheme {
    pub dark: bool,
    pub high_contrast: bool,
}

impl TokenTheme {
    pub const COUNT: usize = 4;
    pub const LIGHT: Self = Self { dark: false, high_contrast: false };
    pub const DARK: Self = Self { dark: true, high_contrast: false };
    pub const LIGHT_HC: Self = Self { dark: false, high_contrast: true };
    pub const DARK_HC: Self = Self { dark: true, high_contrast: true };
    pub const ALL: [Self; Self::COUNT] = [Self::LIGHT, Self::DARK, Self::LIGHT_HC, Self::DARK_HC];

    /// `0..COUNT`: bit 0 is dark, bit 1 high contrast.
    pub const fn index(self) -> usize {
        (self.dark as usize) | ((self.high_contrast as usize) << 1)
    }

    pub(crate) const fn from_index(i: usize) -> Self {
        Self { dark: i & 1 != 0, high_contrast: i & 2 != 0 }
    }
}

/// The app's `StyleTable` (Aether v2): every node's fully resolved style, precompiled by the
/// style linker (`compilers/styles`) and interned as layout / text / paint facets.
///
/// There is no cascade on the client. A node names its `StyleSet` (`UINode.style`), or a
/// `StyleSwitch` picks one from its live class list and semantic flags; the core writes the pick
/// to `UINode.style`. Nodes carry no style of their own: every reader resolves the node's set
/// through [`resolved_style`] (or the render tree's per-slot pointer), which hands out one shared,
/// token-resolved `LayoutStyle` per (set, combo). Only a node whose reactive attributes write
/// style keys (a bound `style={...}`) keeps a merged copy in its own `layout_style`.
///
/// A screen's route table (`UIScreen.route_styles`, the styles its route uses that the app table
/// lacks) is appended to the app table when the screen is parsed ([`Self::overlay_route_styles`]),
/// and the screen's ids are rewritten to the appended positions, so every id resolves with one
/// bounds check whatever route it came from.
#[derive(Default)]
pub struct CoreStyleTable {
    pub(crate) table: proto::StyleTable,
    pub(crate) loaded_hash: String,
    pub(crate) last_loaded_bytes: Vec<u8>,
    /// Fast direct-indexed cache for base combos (`combo == 0`), indexed by `id as usize`.
    pub(crate) base_cache: RwLock<Vec<CachedCombo>>,
    /// Materialized combos, keyed by (set id, combo index).
    pub(crate) cache: RwLock<HashMap<(u32, u32), CachedCombo>>,
    pub(crate) generation: u64,
    /// The route tables appended to `table`, by `styles_hash`.
    pub(crate) routes: HashMap<String, RouteSlot>,
    /// `table.tokens`: the design token names facets reference by `token_id` (id `n` names
    /// `tokens[n - 1]`), route tables' names appended.
    pub(crate) tokens: Vec<String>,
}

/// One materialized (set, combo): the shared style per token theme, stamped with the token
/// generation it resolved against. A style that references no theme-varying token is the same in
/// every theme and is kept once, in the light slot.
#[derive(Clone, Default)]
pub(crate) struct CachedCombo {
    pub(crate) token_gen: u64,
    pub(crate) themed: bool,
    pub(crate) styles: [Option<std::sync::Arc<proto::LayoutStyle>>; TokenTheme::COUNT],
}

impl CachedCombo {
    pub(crate) fn slot(themed: bool, theme: TokenTheme) -> usize {
        if themed {
            theme.index()
        } else {
            TokenTheme::LIGHT.index()
        }
    }

    pub(crate) fn get(
        &self,
        token_gen: u64,
        theme: TokenTheme,
    ) -> Option<std::sync::Arc<proto::LayoutStyle>> {
        if self.token_gen != token_gen {
            return None;
        }
        self.styles[Self::slot(self.themed, theme)].clone()
    }

    pub(crate) fn put(
        &mut self,
        token_gen: u64,
        theme: TokenTheme,
        themed: bool,
        style: std::sync::Arc<proto::LayoutStyle>,
    ) {
        if self.token_gen != token_gen {
            *self = CachedCombo { token_gen, ..Default::default() };
        }
        self.themed = themed;
        self.styles[Self::slot(themed, theme)] = Some(style);
    }
}

/// Where a route table's entries landed in [`CoreStyleTable`]: per kind (layout, text, paint,
/// set, token), the route's base and the table's entry count before the append.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RouteSlot {
    pub(crate) base: [u32; 5],
    pub(crate) start: [u32; 5],
}

impl RouteSlot {
    pub(crate) const LAYOUT: usize = 0;
    pub(crate) const TEXT: usize = 1;
    pub(crate) const PAINT: usize = 2;
    pub(crate) const SET: usize = 3;
    pub(crate) const TOKEN: usize = 4;

    /// The table id of route id `id` of `kind`: an app id up to the base, else appended.
    pub(crate) fn map(&self, kind: usize, id: u32) -> u32 {
        if id <= self.base[kind] {
            id
        } else {
            self.start[kind] + (id - self.base[kind])
        }
    }
}

/// Rewrites every style id of `n` and its descendants (`UINode.style`, `StyleCase.style`,
/// `StyledRun.style`) through `f`; 0 stays 0.
pub(crate) fn remap_node_style_ids(mut n: proto::UINodeMut<'_>, f: &dyn Fn(u32) -> u32) {
    if n.style() != 0 {
        let id = f(n.style());
        n.set_style(id);
    }
    if n.has_style_switch() {
        for i in 0..n.style_switch().cases().len() {
            let mut sw = n.style_switch_mut();
            let mut cases = sw.cases_mut();
            if let Some(mut case) = cases.get_mut(i) {
                if case.style() != 0 {
                    let id = f(case.style());
                    case.set_style(id);
                }
            }
        }
    }
    for i in 0..n.styled_runs().len() {
        let mut runs = n.styled_runs_mut();
        if let Some(mut run) = runs.get_mut(i) {
            if run.style() != 0 {
                let id = f(run.style());
                run.set_style(id);
            }
        }
    }
    for i in 0..n.children().len() {
        if let Some(child) = n.children_mut().get_mut(i) {
            remap_node_style_ids(child, f);
        }
    }
}

/// Rewrites every style id of `screen` the style linker writes (`UINode.style`, `StyleCase.style`,
/// `StyledRun.style`, on the root and its `children`) through `f`; 0 stays 0. Mirrors
/// `aether_styles::remap_style_ids`.
pub(crate) fn remap_screen_style_ids(screen: &mut proto::UIScreen, f: &dyn Fn(u32) -> u32) {
    if screen.has_root() {
        remap_node_style_ids(screen.root_mut(), f);
    }
}

/// `facet` (a `LayoutFacet` / `TextFacet` / `PaintFacet`, whose field numbers are
/// `LayoutStyle`'s) with every `token_id` rewritten through `map`.
pub(crate) fn remap_facet_token_ids<F>(facet: F, map: &dyn Fn(u32) -> u32) -> F
where
    F: protobuf::Parse + protobuf::Serialize,
{
    use aether_style_kv::{for_each_token_value, TokenValue};
    let Ok(bytes) = facet.serialize() else {
        return facet;
    };
    let Ok(mut ls) = proto::LayoutStyle::parse(&bytes) else {
        return facet;
    };
    for_each_token_value(ls.as_mut(), &mut |v| match v {
        TokenValue::Color(mut c) => {
            if c.has_token_id() {
                let id = map(c.token_id());
                c.set_token_id(id);
            }
        }
        TokenValue::Dimension(mut d) | TokenValue::LineHeight(mut d) => {
            if d.has_token_id() {
                let id = map(d.token_id());
                d.set_token_id(id);
            }
        }
        TokenValue::SurfaceMaterial(mut m) => {
            if m.has_token_id() {
                let id = map(m.token_id());
                m.set_token_id(id);
            }
        }
    });
    ls.serialize().ok().and_then(|b| F::parse(&b).ok()).unwrap_or(facet)
}

/// `StyleSet.interaction_states` bits, in the priority order the linker emits combos in
/// (`focus < focus-visible < hover < pressed`). An *active mask* is any OR of them: the states a
/// host currently sees on a node, several at once (hovered and pressed, focused and hovered).
pub const STYLE_STATE_FOCUS: u32 = 1;
pub const STYLE_STATE_FOCUS_VISIBLE: u32 = 2;
pub const STYLE_STATE_HOVER: u32 = 4;
pub const STYLE_STATE_PRESSED: u32 = 8;
/// Every interaction state bit.
pub const STYLE_STATE_ALL: u32 =
    STYLE_STATE_FOCUS | STYLE_STATE_FOCUS_VISIBLE | STYLE_STATE_HOVER | STYLE_STATE_PRESSED;

/// Dirty phases: which renderer passes a node edit invalidates. A style change is diffed facet by
/// facet ([`CoreStyleTable::phase_diff`]): a changed `LayoutFacet` is `LAYOUT`, a changed
/// `TextFacet` (font, size, line height: text measurement) is `TEXT`, a changed `PaintFacet`
/// (colors, radius, shadows, opacity, transforms) is `PAINT`. Any other edit is `ALL`.
pub const STYLE_PHASE_LAYOUT: u8 = 1;
pub const STYLE_PHASE_TEXT: u8 = 2;
pub const STYLE_PHASE_PAINT: u8 = 4;
pub const STYLE_PHASE_ALL: u8 = STYLE_PHASE_LAYOUT | STYLE_PHASE_TEXT | STYLE_PHASE_PAINT;

/// The facet id [`crate::upb_node_tree::UpbNodeTree::style_ref`] reports for a facet an override
/// node's own style replaces (see [`own_style_phases`]): no table facet names it, so a host must
/// not key a cache by it. -1 over JNI.
pub const STYLE_FACET_OWN: u32 = u32::MAX;

/// The `STYLE_PHASE_*` facets in which `node`'s own `layout_style` differs from its set's style:
/// the facets of its `applied_style_overrides` (`aether_style_kv::style_field_spec`); 0 for a node
/// without an own style. Only the core writes a node's own style (its `StyleOverride`s, and its
/// direction: [`set_core_layout_direction`]), always naming what it wrote, so an own style is
/// never opaque: authored inline styles are stripped at ingest
/// ([`crate::upb_node_tree::strip_unlinked_styles`]).
pub fn own_style_phases(node: proto::UINodeView<'_>) -> u8 {
    if !node.has_layout_style() {
        return 0;
    }
    let applied = node.applied_style_overrides();
    if applied.is_empty() {
        // Unreachable for core-written styles; a style no list describes may differ anywhere.
        return STYLE_PHASE_ALL;
    }
    applied.iter().fold(0, |phases, field| {
        phases | aether_style_kv::style_field_spec(field).map_or(STYLE_PHASE_ALL, |s| s.phases)
    })
}

/// `shared`, a style of `owner`'s set (a hover / pressed / focus combo), with `owner`'s applied
/// style overrides laid over it: an override beats `:hover` the way an inline style does on web.
/// `shared` itself for a node without applied overrides.
pub fn with_applied_overrides(
    owner: proto::UINodeView<'_>,
    shared: std::sync::Arc<proto::LayoutStyle>,
) -> std::sync::Arc<proto::LayoutStyle> {
    let applied = owner.applied_style_overrides();
    if applied.is_empty() || !owner.has_layout_style() {
        return shared;
    }
    let mut style = (*shared).clone();
    aether_style_kv::overlay_style_fields(&mut style, owner.layout_style(), applied.iter());
    // An override's own value may name a theme-varying color token: bake it like the set's.
    if style_has_color_token_key(protobuf::AsView::as_view(&style)) {
        resolve_style_tokens(
            protobuf::AsMut::as_mut(&mut style),
            &[],
            ThemeBake::Theme(active_token_theme()),
        );
    }
    std::sync::Arc::new(style)
}

/// Built-in classes the style linker (`aether_styles::StyleIntent::with_builtin_classes`) injects
/// into `StyleSwitch` case keys (a static `<prefix>-<size>` class) that are not stored in
/// `UINode.class_selectors`. Web's base `ae-input` / `ae-select` is not one: an unsized field is
/// the platform's own.
fn builtin_switch_classes(node: proto::UINodeView<'_>) -> ([&'static str; 2], usize) {
    let mut out = [""; 2];
    let mut len = 0;
    let has_size_binding = node
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_field(b) == Some(proto::BindingField::Size));
    if !has_size_binding {
        let has_class = |name: &str| {
            node.class_selectors()
                .iter()
                .flat_map(|c| c.to_str().unwrap_or_default().split_whitespace())
                .any(|c| c.strip_prefix('.').unwrap_or(c) == name)
        };
        let size_cls = match (node.r#type(), node.size()) {
            (proto::NodeType::Button, s) if !has_class("ae-chip") => match s {
                proto::ComponentSize::Xs => Some("ae-button-xs"),
                proto::ComponentSize::Sm => Some("ae-button-sm"),
                proto::ComponentSize::Md => Some("ae-button-md"),
                proto::ComponentSize::Lg => Some("ae-button-lg"),
                proto::ComponentSize::Xl => Some("ae-button-xl"),
                _ => None,
            },
            (proto::NodeType::Switch, s) => match s {
                proto::ComponentSize::Xs => Some("ae-switch-xs"),
                proto::ComponentSize::Sm => Some("ae-switch-sm"),
                proto::ComponentSize::Md => Some("ae-switch-md"),
                proto::ComponentSize::Lg => Some("ae-switch-lg"),
                proto::ComponentSize::Xl => Some("ae-switch-xl"),
                _ => None,
            },
            (proto::NodeType::Checkbox, s) => match s {
                proto::ComponentSize::Xs => Some("ae-checkbox-xs"),
                proto::ComponentSize::Sm => Some("ae-checkbox-sm"),
                proto::ComponentSize::Md => Some("ae-checkbox-md"),
                proto::ComponentSize::Lg => Some("ae-checkbox-lg"),
                proto::ComponentSize::Xl => Some("ae-checkbox-xl"),
                _ => None,
            },
            (proto::NodeType::RadioButton, s) => match s {
                proto::ComponentSize::Xs => Some("ae-radio-xs"),
                proto::ComponentSize::Sm => Some("ae-radio-sm"),
                proto::ComponentSize::Md => Some("ae-radio-md"),
                proto::ComponentSize::Lg => Some("ae-radio-lg"),
                proto::ComponentSize::Xl => Some("ae-radio-xl"),
                _ => None,
            },
            (proto::NodeType::Slider, s) => match s {
                proto::ComponentSize::Xs => Some("ae-slider-xs"),
                proto::ComponentSize::Sm => Some("ae-slider-sm"),
                proto::ComponentSize::Md => Some("ae-slider-md"),
                proto::ComponentSize::Lg => Some("ae-slider-lg"),
                proto::ComponentSize::Xl => Some("ae-slider-xl"),
                _ => None,
            },
            (proto::NodeType::Picker, s) => match s {
                proto::ComponentSize::Xs => Some("ae-select-xs"),
                proto::ComponentSize::Sm => Some("ae-select-sm"),
                proto::ComponentSize::Md => Some("ae-select-md"),
                proto::ComponentSize::Lg => Some("ae-select-lg"),
                proto::ComponentSize::Xl => Some("ae-select-xl"),
                _ => None,
            },
            (proto::NodeType::Input | proto::NodeType::DatePicker, s) => match s {
                proto::ComponentSize::Xs => Some("ae-input-xs"),
                proto::ComponentSize::Sm => Some("ae-input-sm"),
                proto::ComponentSize::Md => Some("ae-input-md"),
                proto::ComponentSize::Lg => Some("ae-input-lg"),
                proto::ComponentSize::Xl => Some("ae-input-xl"),
                _ => None,
            },
            (proto::NodeType::Text, s) if has_class("ae-badge") => match s {
                proto::ComponentSize::Xs => Some("ae-badge-xs"),
                proto::ComponentSize::Sm => Some("ae-badge-sm"),
                proto::ComponentSize::Md => Some("ae-badge-md"),
                proto::ComponentSize::Lg => Some("ae-badge-lg"),
                proto::ComponentSize::Xl => Some("ae-badge-xl"),
                _ => None,
            },
            _ => None,
        };
        if let Some(sc) = size_cls {
            out[len] = sc;
            len += 1;
        }
    }
    (out, len)
}

/// The `StyleCase.key` a node selects: its normalized class list (split on whitespace, leading
/// dots dropped, deduplicated, sorted), then `|`, then its active semantic flags in the fixed
/// order `disabled checked selected invalid`. Must match `aether_styles::link::style_switch_key`.
pub fn style_switch_key<'a>(
    classes: impl IntoIterator<Item = &'a str>,
    disabled: bool,
    checked: bool,
    selected: bool,
    invalid: bool,
) -> String {
    let mut names: Vec<&str> = classes
        .into_iter()
        .flat_map(str::split_whitespace)
        .map(|c| c.strip_prefix('.').unwrap_or(c))
        .filter(|c| !c.is_empty())
        .collect();
    names.sort_unstable();
    names.dedup();
    let mut key = names.join(" ");
    key.push('|');
    let flags = [
        (disabled, "disabled"),
        (checked, "checked"),
        (selected, "selected"),
        (invalid, "invalid"),
    ];
    let active: Vec<&str> = flags.iter().filter(|(on, _)| *on).map(|(_, n)| *n).collect();
    key.push_str(&active.join(" "));
    key
}

/// The `ListMarkerStyle` the renderers draw for a resolved `list-style-type`, or `None` when the
/// style does not set one. Renderers read the marker from `UINode.list_marker.style` (on the item,
/// then its list), so mapping it here gives Android and iOS the CSS value without new draw code.
pub(crate) fn list_marker_for(t: proto::ListStyleType) -> Option<proto::ListMarkerStyle> {
    use proto::{ListMarkerStyle as M, ListStyleType as T};
    Some(match t {
        T::None => M::None,
        T::Disc => M::Disc,
        T::Circle => M::Circle,
        T::Square => M::Square,
        T::Decimal => M::Decimal,
        T::LowerAlpha => M::LowerAlpha,
        T::UpperAlpha => M::UpperAlpha,
        T::LowerRoman => M::LowerRoman,
        T::UpperRoman => M::UpperRoman,
        _ => return None,
    })
}

/// A length in dp, `Some(0.0)` when unset, `None` when it is not a plain dp length (a token, a
/// percentage, a viewport unit), which only layout time can resolve.
pub(crate) fn dp_or_zero(has: bool, d: proto::DimensionValueView<'_>) -> Option<f32> {
    if !has {
        return Some(0.0);
    }
    d.has_dp().then(|| d.dp())
}

/// A border side's used width in dp, mirroring the layout adapter (`computed.rs`): no style, no
/// width or a percentage means no declaration. `Err` for a width only layout time can resolve.
pub(crate) fn border_side_dp(side: proto::BorderSideView<'_>) -> Result<Option<f32>, ()> {
    if side.style() == proto::BorderStyle::None {
        return Ok(None);
    }
    let w = if side.has_width_dim() {
        let d = side.width_dim();
        if d.has_dp() {
            d.dp()
        } else if d.has_percentage() {
            return Ok(None);
        } else {
            return Err(());
        }
    } else {
        side.width()
    };
    Ok((w.is_finite() && w > 0.0).then_some(w))
}

/// `(horizontal, vertical)` padding plus border of `ls` in dp, or `None` when any part needs
/// layout-time resolution or depends on the writing direction (logical `start` / `end` edges).
pub(crate) fn content_box_extras(ls: proto::LayoutStyleView<'_>) -> Option<(f32, f32)> {
    let p = ls.padding();
    if ls.has_padding() && (p.has_start() || p.has_end()) {
        return None;
    }
    let b = ls.border_sides();
    if ls.has_border_sides() && (b.has_start() || b.has_end()) {
        return None;
    }
    let pad = |has_edge: bool, d: proto::DimensionValueView<'_>| {
        if ls.has_padding() {
            dp_or_zero(has_edge, d)
        } else {
            Some(0.0)
        }
    };
    let border = |has_side: bool, side: proto::BorderSideView<'_>| -> Option<f32> {
        let own = if ls.has_border_sides() && has_side { border_side_dp(side).ok()? } else { None };
        let all = if ls.has_border() { border_side_dp(ls.border()).ok()? } else { None };
        Some(own.or(all).unwrap_or(0.0))
    };
    let h = pad(p.has_left(), p.left())?
        + pad(p.has_right(), p.right())?
        + border(b.has_left(), b.left())?
        + border(b.has_right(), b.right())?;
    let v = pad(p.has_top(), p.top())?
        + pad(p.has_bottom(), p.bottom())?
        + border(b.has_top(), b.top())?
        + border(b.has_bottom(), b.bottom())?;
    Some((h, v))
}

/// Expands a `TextStyle.token_key` typography token into the text properties it names, for the
/// ones `ls` does not set itself. A typography token is a W3C DTCG composite (`fontFamily`,
/// `fontSize`, `fontWeight`, `lineHeight`, `letterSpacing`); bundles flatten it into one token
/// per property under the typography key (`<key>.font-size`, spelled `<key>-font-size` once
/// canonical, as every token key is). Dimension properties are written as their sub-token's
/// `token_key`, which [`resolve_style_tokens`] then resolves like any authored one; weight and
/// family have no token form and are resolved here. A property whose sub-token is not loaded
/// stays unset, so it still inherits (a typography token is a shorthand for its longhands, and
/// an unknown one sets nothing).
pub(crate) fn expand_typography_token(mut ls: proto::LayoutStyleMut<'_>) {
    if !ls.has_text_style() {
        return;
    }
    let key = ls.text_style().token_key().to_str().unwrap_or_default().trim().to_string();
    if key.is_empty() {
        return;
    }
    let base = CoreTokenResolver::canonical_token_key(&key).into_owned();
    let sub = |prop: &str| format!("{base}-{prop}");
    let resolves = |k: &str| resolve_dimension_token_or_builtin(k).is_some();
    let (weight, family) = match GLOBAL_TOKEN_RESOLVER.read() {
        Ok(r) => (
            r.resolve_dimension_by_key(&sub("font-weight")),
            r.resolve_string_by_key(&sub("font-family")).map(str::to_string),
        ),
        Err(_) => (None, None),
    };
    let size_key = sub("font-size");
    let line_key = sub("line-height");
    let spacing_key = sub("letter-spacing");
    let has_size = resolves(&size_key);
    let has_line = resolves(&line_key);
    let has_spacing = resolves(&spacing_key);
    let mut ts = ls.text_style_mut();
    if !ts.has_font_size() && has_size {
        ts.font_size_mut().set_token_key(size_key);
    }
    if !ts.has_line_height() && has_line {
        ts.line_height_mut().set_token_key(line_key);
    }
    if !ts.has_letter_spacing() && has_spacing {
        ts.letter_spacing_mut().set_token_key(spacing_key);
    }
    if ts.font_weight() == 0 {
        if let Some(w) = weight.filter(|w| w.is_finite() && *w >= 1.0) {
            ts.set_font_weight((w.round() as u32).clamp(1, 1000));
        }
    }
    if ts.font_family().is_empty() {
        if let Some(f) = family.filter(|f| !f.trim().is_empty()) {
            ts.set_font_family(f.trim());
        }
    }
}

/// Rewrites a `box-sizing: content-box` style into the equivalent border-box one when that is
/// exact: every authored size, padding and border is a plain dp length and there is no aspect
/// ratio (which CSS applies to the content box). The native renderers size every box as
/// border-box, so this is what makes `content-box` render the same as on the web for the common
/// case. Anything else stays `content-box`; the shared layout solver handles it at layout time.
pub(crate) fn fold_content_box(ls: &mut proto::LayoutStyle) {
    use protobuf::AsView as _;
    if ls.box_sizing() != proto::BoxSizing::ContentBox || ls.aspect_ratio() > 0.0 {
        return;
    }
    let Some((h, v)) = content_box_extras(ls.as_view()) else {
        return;
    };
    let sizes = [
        (ls.has_width(), ls.width()),
        (ls.has_min_width(), ls.min_width()),
        (ls.has_max_width(), ls.max_width()),
        (ls.has_height(), ls.height()),
        (ls.has_min_height(), ls.min_height()),
        (ls.has_max_height(), ls.max_height()),
    ];
    if sizes.iter().any(|(has, d)| *has && !d.has_dp() && !d.has_auto()) {
        return;
    }
    if ls.has_width() && ls.width().has_dp() {
        let w = ls.width().dp();
        ls.width_mut().set_dp(w + h);
    }
    if ls.has_min_width() && ls.min_width().has_dp() {
        let w = ls.min_width().dp();
        ls.min_width_mut().set_dp(w + h);
    }
    if ls.has_max_width() && ls.max_width().has_dp() {
        let w = ls.max_width().dp();
        ls.max_width_mut().set_dp(w + h);
    }
    if ls.has_height() && ls.height().has_dp() {
        let x = ls.height().dp();
        ls.height_mut().set_dp(x + v);
    }
    if ls.has_min_height() && ls.min_height().has_dp() {
        let x = ls.min_height().dp();
        ls.min_height_mut().set_dp(x + v);
    }
    if ls.has_max_height() && ls.max_height().has_dp() {
        let x = ls.max_height().dp();
        ls.max_height_mut().set_dp(x + v);
    }
    ls.set_box_sizing(proto::BoxSizing::BorderBox);
}

/// `StyleCase.key` of the case the core adds to a node's switch to remember its static set once
/// `UINode.style` names a selected case. Never a real key: those always contain `|`.
pub(crate) const STATIC_STYLE_CASE_KEY: &str = "*";

/// The combo index of `state` alone in a set whose states are `states`: bit `i` of a combo index
/// is the set's `i`-th state in bit order. `None` if the set does not define `state`.
pub(crate) fn combo_index_of(states: u32, state: u32) -> Option<u32> {
    if states & state == 0 {
        return None;
    }
    Some(combo_index_for_mask(states, state))
}

/// The combo index of active mask `mask` in a set whose states are `states`: the bits of `mask`
/// the set defines, compacted to the set's state order (a bit extract). States the set does not
/// define are ignored, so a hovered-and-pressed node of a set that styles only `:hover` gets the
/// hover combo, and a mask with no defined state gets the base combo (0).
pub fn combo_index_for_mask(states: u32, mask: u32) -> u32 {
    let mut index = 0;
    let mut out_bit = 0;
    let mut rest = states;
    while rest != 0 {
        let bit = rest & rest.wrapping_neg();
        if mask & bit != 0 {
            index |= 1 << out_bit;
        }
        out_bit += 1;
        rest &= rest - 1;
    }
    index
}

impl CoreStyleTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn clear(&mut self) {
        self.table = proto::StyleTable::new();
        self.loaded_hash.clear();
        self.last_loaded_bytes.clear();
        self.routes.clear();
        self.tokens.clear();
        if let Ok(mut base) = self.base_cache.write() {
            base.clear();
        }
        if let Ok(mut cache) = self.cache.write() {
            cache.clear();
        }
        self.generation = self.generation.wrapping_add(1);
    }

    /// Replaces the table, unless one with the same `styles_hash` is already loaded. Route tables
    /// appended to the old one are dropped with it (the generation bump invalidates everything
    /// built from their ids).
    pub fn load_table(&mut self, table: proto::StyleTable) {
        let hash = table.styles_hash().to_str().unwrap_or_default().to_string();
        if !hash.is_empty() && hash == self.loaded_hash {
            return;
        }
        self.tokens =
            table.tokens().iter().map(|t| t.to_str().unwrap_or_default().to_string()).collect();
        self.table = table;
        self.loaded_hash = hash;
        self.routes.clear();
        if let Ok(mut base) = self.base_cache.write() {
            base.clear();
        }
        if let Ok(mut cache) = self.cache.write() {
            cache.clear();
        }
        self.generation = self.generation.wrapping_add(1);
    }

    pub(crate) fn register_route_table(&mut self, route: proto::StyleTableView<'_>) -> RouteSlot {
        let hash = route.styles_hash().to_str().unwrap_or_default().to_string();
        if !hash.is_empty() {
            if let Some(slot) = self.routes.get(&hash) {
                return *slot;
            }
        }
        let app_hash = route.app_table_hash().to_str().unwrap_or_default();
        if !app_hash.is_empty() && app_hash != self.loaded_hash {
            aether_warn!(
                "Route style table {hash} extends app table {app_hash}, but {} is loaded",
                self.loaded_hash
            );
        }
        let slot = RouteSlot {
            base: [
                route.layout_base(),
                route.text_base(),
                route.paint_base(),
                route.set_base(),
                route.token_base(),
            ],
            start: [
                self.table.layouts().len() as u32,
                self.table.texts().len() as u32,
                self.table.paints().len() as u32,
                self.table.sets().len() as u32,
                self.tokens.len() as u32,
            ],
        };
        for t in route.tokens() {
            let name = t.to_str().unwrap_or_default();
            self.table.tokens_mut().push(name);
            self.tokens.push(name.to_string());
        }
        // Token ids above the route's base index its own names, which landed after
        // whatever earlier routes appended; rewrite them only when that shifted them.
        let shift = slot.base[RouteSlot::TOKEN] != slot.start[RouteSlot::TOKEN];
        let tok = |id: u32| slot.map(RouteSlot::TOKEN, id);
        for f in route.layouts() {
            let f = f.to_owned();
            let f = if shift { remap_facet_token_ids(f, &tok) } else { f };
            self.table.layouts_mut().push(f);
        }
        for f in route.texts() {
            let f = f.to_owned();
            let f = if shift { remap_facet_token_ids(f, &tok) } else { f };
            self.table.texts_mut().push(f);
        }
        for f in route.paints() {
            let f = f.to_owned();
            let f = if shift { remap_facet_token_ids(f, &tok) } else { f };
            self.table.paints_mut().push(f);
        }
        for s in route.sets() {
            let mut set = s.to_owned();
            for i in 0..set.combos().len() {
                let mut combos = set.combos_mut();
                if let Some(mut r) = combos.get_mut(i) {
                    let (l, t, p) = (r.layout(), r.text(), r.paint());
                    if l != 0 {
                        r.set_layout(slot.map(RouteSlot::LAYOUT, l));
                    }
                    if t != 0 {
                        r.set_text(slot.map(RouteSlot::TEXT, t));
                    }
                    if p != 0 {
                        r.set_paint(slot.map(RouteSlot::PAINT, p));
                    }
                }
            }
            self.table.sets_mut().push(set);
        }
        if !hash.is_empty() {
            self.routes.insert(hash, slot);
        }
        slot
    }

    /// Appends `screen`'s route table to the loaded app table (once per route table hash) and
    /// rewrites the screen's style ids to index the result, then drops `route_styles` from the
    /// screen, so a second call is a no-op. Ids already in the table keep their meaning, so this
    /// does not bump the generation. Returns whether the screen had a route table.
    ///
    /// A route table over another app table than the loaded one (a race with an asset update) is
    /// appended anyway, with a warning: its own styles resolve, ids it shares with its app table
    /// may not.
    pub fn overlay_route_styles(&mut self, screen: &mut proto::UIScreen) -> bool {
        if !screen.has_route_styles() {
            return false;
        }
        let slot = self.register_route_table(screen.route_styles());
        remap_screen_style_ids(screen, &|id| slot.map(RouteSlot::SET, id));
        screen.clear_route_styles();
        true
    }

    /// Appends `route` to the loaded app table (once per route table hash) and rewrites all style
    /// ids inside `patches`'s inserted/updated `UINode`s to index the combined table.
    pub fn overlay_tree_patches_route_styles(
        &mut self,
        route: proto::StyleTableView<'_>,
        patches: &mut proto::TreePatches,
    ) {
        let slot = self.register_route_table(route);
        let map_set = |id: u32| slot.map(RouteSlot::SET, id);
        for i in 0..patches.patches().len() {
            if let Some(mut patch) = patches.patches_mut().get_mut(i) {
                if patch.has_insert() && patch.insert().has_node() {
                    remap_node_style_ids(patch.insert_mut().node_mut(), &map_set);
                } else if patch.has_update() && patch.update().has_node() {
                    remap_node_style_ids(patch.update_mut().node_mut(), &map_set);
                }
            }
        }
    }

    /// How many route tables have been appended to the loaded app table.
    pub fn route_table_count(&self) -> usize {
        self.routes.len()
    }

    pub fn load_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.is_bytes_loaded(bytes) {
            return Ok(());
        }
        let table = proto::StyleTable::parse(bytes)
            .map_err(|e| format!("Failed to parse StyleTable: {:?}", e))?;
        self.last_loaded_bytes = bytes.to_vec();
        self.load_table(table);
        Ok(())
    }

    pub fn is_hash_loaded(&self, hash: &str) -> bool {
        !hash.is_empty() && self.loaded_hash == hash
    }

    pub fn is_bytes_loaded(&self, bytes: &[u8]) -> bool {
        !bytes.is_empty() && self.last_loaded_bytes == bytes
    }

    pub fn set_count(&self) -> usize {
        self.table.sets().len()
    }

    pub(crate) fn set(&self, id: u32) -> Option<proto::StyleSetView<'_>> {
        if id == 0 {
            return None;
        }
        self.table.sets().get(id as usize - 1)
    }

    /// Whether set `id` has an animation attached (`StyleSet.has_animation`).
    pub fn set_has_animation(&self, id: u32) -> bool {
        self.set(id).is_some_and(|set| set.has_animation())
    }

    /// The full style of set `id` with combo `combo` active in the active token theme
    /// ([`active_token_theme`]); see [`Self::materialize_in`].
    pub fn materialize(&self, id: u32, combo: u32) -> Option<std::sync::Arc<proto::LayoutStyle>> {
        self.materialize_in(id, combo, active_token_theme())
    }

    /// The full style of set `id` with combo `combo` active, its tokens resolved for `theme`
    /// (color scheme x contrast): its facets concatenated and parsed as one `LayoutStyle` (facet
    /// field numbers are `LayoutStyle`'s, so this is a proto merge). Shared: one `Arc` per (set,
    /// combo, theme), and a style that uses no theme-varying token is the same `Arc` in every
    /// theme, which is how a theme switch finds the nodes it repaints (their style pointer
    /// moves). `None` for set 0 or an id / combo / facet outside the table.
    pub fn materialize_in(
        &self,
        id: u32,
        combo: u32,
        theme: TokenTheme,
    ) -> Option<std::sync::Arc<proto::LayoutStyle>> {
        if id == 0 {
            return None;
        }
        let token_gen = GLOBAL_TOKEN_GENERATION.load(std::sync::atomic::Ordering::Acquire);
        if combo == 0 && (id as usize) < 4096 {
            if let Some(hit) = self
                .base_cache
                .read()
                .ok()
                .and_then(|c| c.get(id as usize).and_then(|e| e.get(token_gen, theme)))
            {
                return Some(hit);
            }
            let (style, themed) = self.build(id, combo, ThemeBake::Theme(theme))?;
            let style = std::sync::Arc::new(style);
            if let Ok(mut c) = self.base_cache.write() {
                if c.len() <= id as usize {
                    c.resize_with(id as usize + 1, CachedCombo::default);
                }
                c[id as usize].put(token_gen, theme, themed, std::sync::Arc::clone(&style));
            }
            if let Ok(mut c) = self.cache.write() {
                if c.len() >= 4096 {
                    c.clear();
                }
                c.entry((id, combo)).or_default().put(
                    token_gen,
                    theme,
                    themed,
                    std::sync::Arc::clone(&style),
                );
            }
            return Some(style);
        }
        if let Some(hit) = self
            .cache
            .read()
            .ok()
            .and_then(|c| c.get(&(id, combo)).and_then(|e| e.get(token_gen, theme)))
        {
            return Some(hit);
        }
        // Shared styles are what renderers read, so tokens are baked here once per set rather than
        // per node. A token reload bumps the generation and re-resolves on the next read.
        let (style, themed) = self.build(id, combo, ThemeBake::Theme(theme))?;
        let style = std::sync::Arc::new(style);
        if let Ok(mut c) = self.cache.write() {
            if c.len() >= 4096 {
                c.clear();
            }
            c.entry((id, combo)).or_default().put(
                token_gen,
                theme,
                themed,
                std::sync::Arc::clone(&style),
            );
        }
        Some(style)
    }

    /// An owned copy of set `id`'s combo `combo` for a node to write its own style into (its
    /// `StyleOverride`s, a resolved `dir`):
    /// tokens resolved, except colors that differ between token themes (scheme or contrast),
    /// which stay `token_key`s: the node's own style is the theme-independent source, and the
    /// render tree bakes the active theme into the copy it hands renderers ([`bake_own_style`]).
    pub fn materialize_owned(&self, id: u32, combo: u32) -> Option<proto::LayoutStyle> {
        if id == 0 {
            return None;
        }
        let token_gen = GLOBAL_TOKEN_GENERATION.load(std::sync::atomic::Ordering::Acquire);
        if combo == 0 && (id as usize) < 4096 {
            if let Ok(c) = self.base_cache.read() {
                if let Some(entry) = c.get(id as usize) {
                    if entry.token_gen == token_gen && !entry.themed {
                        if let Some(ref s) = entry.styles[TokenTheme::LIGHT.index()] {
                            return Some((**s).clone());
                        }
                    }
                }
            }
        } else if let Ok(c) = self.cache.read() {
            if let Some(entry) = c.get(&(id, combo)) {
                if entry.token_gen == token_gen && !entry.themed {
                    if let Some(ref s) = entry.styles[TokenTheme::LIGHT.index()] {
                        return Some((**s).clone());
                    }
                }
            }
        }
        let (style, themed) = self.build(id, combo, ThemeBake::KeepThemed)?;
        if !themed {
            if combo == 0 && (id as usize) < 4096 {
                if let Ok(mut c) = self.base_cache.write() {
                    if c.len() <= id as usize {
                        c.resize_with(id as usize + 1, CachedCombo::default);
                    }
                    c[id as usize].put(
                        token_gen,
                        TokenTheme::LIGHT,
                        false,
                        std::sync::Arc::new(style.clone()),
                    );
                }
            } else if let Ok(mut c) = self.cache.write() {
                if c.len() >= 4096 {
                    c.clear();
                }
                c.entry((id, combo)).or_default().put(
                    token_gen,
                    TokenTheme::LIGHT,
                    false,
                    std::sync::Arc::new(style.clone()),
                );
            }
        }
        Some(style)
    }

    /// Whether set `id`'s combo `combo` references a token whose color differs between themes.
    pub fn is_themed(&self, id: u32, combo: u32) -> bool {
        self.build(id, combo, ThemeBake::Theme(TokenTheme::LIGHT)).is_some_and(|(_, themed)| themed)
    }

    pub(crate) fn build(
        &self,
        id: u32,
        combo: u32,
        bake: ThemeBake,
    ) -> Option<(proto::LayoutStyle, bool)> {
        let set = self.set(id)?;
        let r = set.combos().get(combo as usize)?;
        let mut bytes = Vec::new();
        if r.layout() != 0 {
            let f = self.table.layouts().get(r.layout() as usize - 1)?;
            bytes.extend_from_slice(&f.serialize().ok()?);
        }
        if r.text() != 0 {
            let f = self.table.texts().get(r.text() as usize - 1)?;
            bytes.extend_from_slice(&f.serialize().ok()?);
        }
        if r.paint() != 0 {
            let f = self.table.paints().get(r.paint() as usize - 1)?;
            bytes.extend_from_slice(&f.serialize().ok()?);
        }
        let mut style = proto::LayoutStyle::parse(&bytes).ok()?;
        let themed = resolve_style_tokens(style.as_mut(), &self.tokens, bake);
        fold_content_box(&mut style);
        Some((style, themed))
    }

    /// The set `node` resolves to now: the `StyleSwitch` case matching its live class list and
    /// semantic flags, else its static `style`.
    pub fn select_set(&self, node: proto::UINodeView<'_>) -> u32 {
        if node.has_style_switch() {
            let disabled = node.disabled() || node.a11y_disabled();
            let checked = node.checked() || node.a11y_checked();
            let selected = node.is_selected() || node.a11y_selected();
            let invalid = node.a11y_invalid();
            let (builtins, builtin_len) = builtin_switch_classes(node);
            let has_any_class = builtin_len > 0
                || node
                    .class_selectors()
                    .iter()
                    .any(|s| s.to_str().is_ok_and(|s| !s.trim().is_empty()));
            let key_buf: String;
            let key: &str = if !has_any_class && !disabled && !checked && !selected && !invalid {
                "|"
            } else {
                // Only classes some case lists take part: a class the linker did not enumerate
                // (one no rule names, e.g. `btn-unknown` from `"btn-" + variant`) styles like no
                // class, so it must not hide the case of the others. Matches
                // `aether_styles::known_switch_classes`.
                let cases = node.style_switch().cases();
                let known: std::collections::BTreeSet<&str> = if has_any_class {
                    cases
                        .iter()
                        .filter_map(|c| c.key().to_str().ok())
                        .filter_map(|k| k.split_once('|').map(|(classes, _)| classes))
                        .flat_map(str::split_whitespace)
                        .collect()
                } else {
                    std::collections::BTreeSet::new()
                };
                let live: Vec<&str> = if has_any_class {
                    node.class_selectors()
                        .iter()
                        .flat_map(|s| s.to_str().unwrap_or_default().split_whitespace())
                        .chain(builtins[..builtin_len].iter().copied())
                        .filter(|c| known.contains(c.strip_prefix('.').unwrap_or(c)))
                        .collect()
                } else {
                    Vec::new()
                };
                key_buf = style_switch_key(live, disabled, checked, selected, invalid);
                key_buf.as_str()
            };
            let mut fallback = None;
            for case in node.style_switch().cases() {
                let case_key = case.key().to_str().unwrap_or_default();
                if case_key == key {
                    return case.style();
                }
                if case_key == STATIC_STYLE_CASE_KEY {
                    fallback = Some(case.style());
                }
            }
            if let Some(id) = fallback {
                return id;
            }
        }
        node.style()
    }

    /// Selects the node's set and records it in `UINode.style` (the switch stays, for the next
    /// reselection), then drops any style the node carried: renderers resolve the set through the
    /// shared table instead. Also applies the set's `animation` when the node has none, and its
    /// `list-style-type` as the list marker. Returns `false` (and leaves the node alone) for set 0.
    pub fn apply_style_to_node(&self, node: proto::UINodeMut<'_>) -> bool {
        self.apply_style_to_node_with_base(node).0
    }

    /// Like [`Self::apply_style_to_node`], also returning the materialized base `LayoutStyle` for
    /// the selected set so callers during mount can reuse it without re-querying the style table.
    pub fn apply_style_to_node_with_base(
        &self,
        mut node: proto::UINodeMut<'_>,
    ) -> (bool, Option<std::sync::Arc<proto::LayoutStyle>>) {
        use protobuf::AsView as _;
        let id = self.select_set(node.as_view());
        let Some(set) = self.set(id) else {
            return (false, None);
        };
        let animation = set.has_animation().then(|| set.animation().to_owned());
        // The animation the node took from the set it had before (a class switch), which the new
        // set's replaces: never one of the node's own.
        let previous_set_animation = (node.style() != id)
            .then(|| self.set(node.style()))
            .flatten()
            .filter(|s| s.has_animation())
            .map(|s| s.animation().to_owned());
        let base_style = self.materialize(id, 0);
        let list_style_type = base_style
            .as_ref()
            .map(|s| s.list_style_type())
            .unwrap_or(proto::ListStyleType::Unspecified);
        if id != node.style() && node.has_style_switch() {
            // `style` now names the selected case; remember the static set for a later class
            // list no case matches.
            let has_fallback = node
                .style_switch()
                .cases()
                .iter()
                .any(|c| c.key().to_str().unwrap_or_default() == STATIC_STYLE_CASE_KEY);
            if !has_fallback {
                let mut case = proto::StyleCase::new();
                case.set_key(STATIC_STYLE_CASE_KEY);
                case.set_style(node.style());
                node.style_switch_mut().cases_mut().push(case);
            }
        }
        if node.style() != id {
            node.set_style(id);
        }
        if node.has_layout_style() {
            node.clear_layout_style();
        }
        if !node.applied_style_overrides().is_empty() {
            node.applied_style_overrides_mut().clear();
        }
        if let Some(marker) = list_marker_for(list_style_type) {
            // CSS `list-style-type` beats the `<ol type>` / `<ul type>` attribute.
            node.list_marker_mut().set_style(marker);
        }
        let from_previous_set = node.has_animation()
            && previous_set_animation.is_some_and(|prev| {
                use protobuf::Serialize as _;
                prev.serialize().ok() == node.animation().to_owned().serialize().ok()
            });
        match animation {
            Some(anim) if !node.has_animation() || from_previous_set => node.set_animation(anim),
            None if from_previous_set => node.clear_animation(),
            _ => {}
        }
        (true, base_style)
    }

    /// Whether set `id` defines `state` (`STYLE_STATE_HOVER` / `STYLE_STATE_PRESSED`).
    pub fn defines_state(&self, id: u32, state: u32) -> bool {
        self.set(id).is_some_and(|set| set.interaction_states() & state != 0)
    }

    /// The full style of set `id` with only `state` active, if the set defines it.
    pub fn materialize_state(
        &self,
        id: u32,
        state: u32,
    ) -> Option<std::sync::Arc<proto::LayoutStyle>> {
        let set = self.set(id)?;
        let combo = combo_index_of(set.interaction_states(), state)?;
        self.materialize(id, combo)
    }

    /// The `STYLE_STATE_*` bits set `id` defines (0 for set 0 or an id outside the table).
    pub fn interaction_states(&self, id: u32) -> u32 {
        self.set(id).map_or(0, |set| set.interaction_states())
    }

    /// The facet ids `[layout, text, paint]` of set `id` with active mask `mask` (any OR of
    /// `STYLE_STATE_*`; states the set does not define are ignored). Id 0 is "no facet". A facet
    /// id names the same facet bytes for as long as the table is loaded, so a host can key the
    /// objects it derives from a facet (brushes, shapes, text styles) by it. `None` for set 0 or
    /// an id outside the table.
    pub fn style_ref(&self, id: u32, mask: u32) -> Option<[u32; 3]> {
        let set = self.set(id)?;
        let combo = combo_index_for_mask(set.interaction_states(), mask);
        let r = set.combos().get(combo as usize)?;
        Some([r.layout(), r.text(), r.paint()])
    }

    /// The full style of set `id` with active mask `mask` (see [`Self::style_ref`]): one shared
    /// style per combo, so hovered-and-pressed, or focused-and-hovered, is the cascade's own
    /// cumulative result rather than one state's style laid over another's.
    pub fn materialize_mask(
        &self,
        id: u32,
        mask: u32,
    ) -> Option<std::sync::Arc<proto::LayoutStyle>> {
        let set = self.set(id)?;
        self.materialize(id, combo_index_for_mask(set.interaction_states(), mask))
    }

    /// Which `STYLE_PHASE_*` passes switching a node from set `old` to set `new` invalidates:
    /// for every active mask over the states either set defines, the facets whose ids differ.
    /// Both sets come from the same table, where equal facet bytes intern to one id, so equal ids
    /// mean an equal resolved facet. `STYLE_PHASE_ALL` when either id is outside the table (or
    /// one of them is 0 and the other is not, which only a node without a set can hit).
    pub fn phase_diff(&self, old: u32, new: u32) -> u8 {
        if old == new {
            return 0;
        }
        let (Some(a), Some(b)) = (self.set(old), self.set(new)) else {
            return STYLE_PHASE_ALL;
        };
        if a.has_animation() != b.has_animation() {
            return STYLE_PHASE_ALL;
        }
        let states = a.interaction_states() | b.interaction_states();
        let mut phases = 0;
        // Every subset of `states`, the empty one (the base combo) included.
        let mut mask = states;
        loop {
            let ra = a.combos().get(combo_index_for_mask(a.interaction_states(), mask) as usize);
            let rb = b.combos().get(combo_index_for_mask(b.interaction_states(), mask) as usize);
            let (Some(ra), Some(rb)) = (ra, rb) else {
                return STYLE_PHASE_ALL;
            };
            if ra.layout() != rb.layout() {
                phases |= STYLE_PHASE_LAYOUT;
            }
            if ra.text() != rb.text() {
                phases |= STYLE_PHASE_TEXT;
            }
            if ra.paint() != rb.paint() {
                phases |= STYLE_PHASE_PAINT;
            }
            if phases == STYLE_PHASE_ALL || mask == 0 {
                return phases;
            }
            mask = (mask - 1) & states;
        }
    }
}

/// A node's resolved style: its own `layout_style` when it has one (an override node, or a screen
/// that was never linked), else the shared style of its `StyleSet`.
pub enum ResolvedStyle<'a> {
    None,
    Node(proto::LayoutStyleView<'a>),
    Shared(std::sync::Arc<proto::LayoutStyle>),
}

impl ResolvedStyle<'_> {
    /// Whether the node has any style. `false` reads as the default `LayoutStyle`.
    pub fn is_set(&self) -> bool {
        !matches!(self, ResolvedStyle::None)
    }

    /// The style, or the default `LayoutStyle` when there is none.
    pub fn view(&self) -> proto::LayoutStyleView<'_> {
        match self {
            ResolvedStyle::None => proto::LayoutStyleView::default(),
            ResolvedStyle::Node(v) => *v,
            ResolvedStyle::Shared(arc) => arc.as_view(),
        }
    }

    /// `Some(view)` when the node has a style.
    pub fn get(&self) -> Option<proto::LayoutStyleView<'_>> {
        self.is_set().then(|| self.view())
    }
}

/// `node`'s base style. See [`ResolvedStyle`].
pub fn resolved_style(node: proto::UINodeView<'_>) -> ResolvedStyle<'_> {
    if node.has_layout_style() {
        return ResolvedStyle::Node(node.layout_style());
    }
    if node.style() == 0 {
        return ResolvedStyle::None;
    }
    GLOBAL_STYLE_TABLE
        .read()
        .ok()
        .and_then(|t| t.materialize(node.style(), 0))
        .map_or(ResolvedStyle::None, ResolvedStyle::Shared)
}

/// `node`'s style with only `state` active (`STYLE_STATE_HOVER` / `STYLE_STATE_PRESSED`): its set's
/// combo for `state`.
pub fn resolved_state_style(node: proto::UINodeView<'_>, state: u32) -> ResolvedStyle<'_> {
    if node.style() == 0 {
        return ResolvedStyle::None;
    }
    GLOBAL_STYLE_TABLE
        .read()
        .ok()
        .and_then(|t| t.materialize_state(node.style(), state))
        .map_or(ResolvedStyle::None, ResolvedStyle::Shared)
}

/// Whether `node` has an interaction-state style: a set that defines any `STYLE_STATE_*` (focus
/// and focus-visible included).
pub fn has_state_styles(node: proto::UINodeView<'_>) -> bool {
    node.style() != 0
        && GLOBAL_STYLE_TABLE
            .read()
            .is_ok_and(|t| t.interaction_states(node.style()) & STYLE_STATE_ALL != 0)
}

/// Writes `dir` as `node`'s layout direction (`dir="auto"` resolution, a bound `dir` attribute):
/// the one style write the core makes besides the authored `StyleOverride`s, typed like one. It
/// lands on the node's own style (its set's base style, copied, when it has none yet) and is
/// recorded in `applied_style_overrides` as `STYLE_FIELD_LAYOUT_DIRECTION`, so the own style
/// stays the set's with named differences ([`own_style_phases`]).
pub fn set_core_layout_direction(node: &mut proto::UINodeMut<'_>, dir: proto::LayoutDirection) {
    if !node.has_layout_style() {
        let base = (node.style() != 0)
            .then(|| GLOBAL_STYLE_TABLE.read().ok()?.materialize_owned(node.style(), 0))
            .flatten();
        node.set_layout_style(base.unwrap_or_default());
    }
    node.layout_style_mut().set_layout_direction(dir);
    let field = proto::StyleField::LayoutDirection;
    if !node.applied_style_overrides().iter().any(|f| f == field) {
        node.applied_style_overrides_mut().push(field);
    }
}

use lazy_static::lazy_static;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::RwLock;

/// The active token theme ([`TokenTheme::index`]). Shared styles resolve theme-varying color
/// tokens for it ([`CoreStyleTable::materialize`]), as does every other core-side token lookup.
pub(crate) static TOKEN_THEME: AtomicU8 = AtomicU8::new(0);

pub(crate) const THEME_DARK_BIT: u8 = 1;
pub(crate) const THEME_HC_BIT: u8 = 2;

/// The active token theme (color scheme x contrast).
pub fn active_token_theme() -> TokenTheme {
    TokenTheme::from_index(TOKEN_THEME.load(Ordering::Relaxed) as usize)
}

/// Whether the dark color scheme is active.
pub fn color_scheme_is_dark() -> bool {
    TOKEN_THEME.load(Ordering::Relaxed) & THEME_DARK_BIT != 0
}

/// Whether high contrast is active.
pub fn high_contrast_is_on() -> bool {
    TOKEN_THEME.load(Ordering::Relaxed) & THEME_HC_BIT != 0
}

/// Sets or clears `bit` of the active theme; returns whether that changed it.
pub(crate) fn set_theme_bit(bit: u8, on: bool) -> bool {
    let prev = if on {
        TOKEN_THEME.fetch_or(bit, Ordering::Relaxed)
    } else {
        TOKEN_THEME.fetch_and(!bit, Ordering::Relaxed)
    };
    (prev & bit != 0) != on
}

/// Makes `dark` the active color scheme; returns whether that changed it. Mounted trees keep
/// the styles they resolved until restyled (`AetherHostState::apply_color_scheme`).
pub fn set_color_scheme_dark(dark: bool) -> bool {
    set_theme_bit(THEME_DARK_BIT, dark)
}

/// Turns high contrast on or off; returns whether that changed it. Mounted trees keep the
/// styles they resolved until restyled (`AetherHostState::apply_contrast`).
pub fn set_high_contrast(on: bool) -> bool {
    set_theme_bit(THEME_HC_BIT, on)
}

/// The read guard a thread holds on one [`ReentrantRwLock`], with how many
/// [`ReentrantReadGuard`]s share it.
pub struct HeldRead<T: 'static> {
    guard: std::sync::RwLockReadGuard<'static, T>,
    depth: usize,
}

/// The thread-local slot a [`ReentrantRwLock`] parks its read guard in.
pub type HeldReadSlot<T> = std::thread::LocalKey<std::cell::RefCell<Option<HeldRead<T>>>>;

thread_local! {
    static HELD_TOKEN_READ: std::cell::RefCell<Option<HeldRead<CoreTokenResolver>>> =
        const { std::cell::RefCell::new(None) };
    static HELD_STYLE_READ: std::cell::RefCell<Option<HeldRead<CoreStyleTable>>> =
        const { std::cell::RefCell::new(None) };
}

/// An `RwLock` whose read side a thread may re-enter, for the styling globals.
///
/// Styling reads them re-entrantly: a flat scene build or a tree mount holds a guard for its whole
/// pass, and the styling under it reads the same global again (`resolved_style`, and a shared
/// style's tokens baked on first use, `resolve_style_tokens`). A second `RwLock::read` on the
/// same thread blocks behind any writer queued in between (a token load, a route's style table, a
/// developer-host session swap on another thread), and that writer waits for the first guard: a
/// deadlock. So the first read on a thread takes the lock and parks its guard in a thread-local;
/// reads made while it is parked share it, and the lock is released when the last of them is
/// dropped. Writing while this thread holds a read guard still deadlocks, as with any `RwLock`.
pub struct ReentrantRwLock<T: 'static> {
    inner: std::sync::RwLock<T>,
    held: &'static HeldReadSlot<T>,
}

/// A read guard of [`ReentrantRwLock`]. Not `Send`: the lock it shares is this thread's.
pub struct ReentrantReadGuard<T: 'static> {
    value: *const T,
    held: &'static HeldReadSlot<T>,
}

impl<T> std::ops::Deref for ReentrantReadGuard<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: `value` points into the read guard parked in `held`, which stays parked (the
        // lock held) until every guard sharing it, this one included, is dropped.
        unsafe { &*self.value }
    }
}

impl<T> Drop for ReentrantReadGuard<T> {
    fn drop(&mut self) {
        let released = self.held.with(|held| {
            let mut held = held.borrow_mut();
            let last = held.as_mut().is_some_and(|h| {
                h.depth -= 1;
                h.depth == 0
            });
            if last {
                held.take()
            } else {
                None
            }
        });
        // Unlocks outside the `RefCell` borrow.
        drop(released);
    }
}

impl<T> ReentrantRwLock<T> {
    fn new(value: T, held: &'static HeldReadSlot<T>) -> Self {
        Self { inner: std::sync::RwLock::new(value), held }
    }

    /// [`std::sync::RwLock::read`], re-entrant on one thread (see [`ReentrantRwLock`]).
    pub fn read(&'static self) -> std::sync::LockResult<ReentrantReadGuard<T>> {
        let held = self.held;
        let shared = held.with(|slot| {
            slot.borrow_mut().as_mut().map(|h| {
                h.depth += 1;
                &*h.guard as *const T
            })
        });
        if let Some(value) = shared {
            return Ok(ReentrantReadGuard { value, held });
        }
        let (guard, poisoned) = match self.inner.read() {
            Ok(guard) => (guard, false),
            Err(err) => (err.into_inner(), true),
        };
        let value = &*guard as *const T;
        held.with(|slot| *slot.borrow_mut() = Some(HeldRead { guard, depth: 1 }));
        let guard = ReentrantReadGuard { value, held };
        if poisoned {
            Err(std::sync::PoisonError::new(guard))
        } else {
            Ok(guard)
        }
    }

    /// [`std::sync::RwLock::write`].
    pub fn write(&self) -> std::sync::LockResult<std::sync::RwLockWriteGuard<'_, T>> {
        self.inner.write()
    }
}

/// The lock around [`GLOBAL_TOKEN_RESOLVER`].
pub type TokenResolverLock = ReentrantRwLock<CoreTokenResolver>;
/// A read guard of [`GLOBAL_TOKEN_RESOLVER`].
pub type TokenResolverReadGuard = ReentrantReadGuard<CoreTokenResolver>;

/// The lock around [`GLOBAL_STYLE_TABLE`]: a [`ReentrantRwLock`] whose guards first take a
/// resolver read guard. Materializing a shared style bakes its tokens, so a style table reader may
/// go on to read [`GLOBAL_TOKEN_RESOLVER`], while a flat scene build holds the resolver and then
/// reads the style table. Two threads taking the pair in opposite orders deadlock as soon as a
/// writer queues on each (a route's style overlay, a token load). Taking the resolver first, and
/// keeping it until the table guard is gone, makes the order always resolver, then table.
pub struct StyleTableLock {
    inner: ReentrantRwLock<CoreStyleTable>,
}

/// A read guard of [`StyleTableLock`].
pub struct StyleTableReadGuard {
    // Fields drop in declaration order: the table is released before the resolver.
    table: ReentrantReadGuard<CoreStyleTable>,
    _tokens: TokenResolverReadGuard,
}

/// A write guard of [`StyleTableLock`].
pub struct StyleTableWriteGuard {
    table: std::sync::RwLockWriteGuard<'static, CoreStyleTable>,
    _tokens: TokenResolverReadGuard,
}

impl std::ops::Deref for StyleTableReadGuard {
    type Target = CoreStyleTable;
    fn deref(&self) -> &CoreStyleTable {
        &self.table
    }
}

impl std::ops::Deref for StyleTableWriteGuard {
    type Target = CoreStyleTable;
    fn deref(&self) -> &CoreStyleTable {
        &self.table
    }
}

impl std::ops::DerefMut for StyleTableWriteGuard {
    fn deref_mut(&mut self) -> &mut CoreStyleTable {
        &mut self.table
    }
}

impl StyleTableLock {
    fn new(table: CoreStyleTable) -> Self {
        Self { inner: ReentrantRwLock::new(table, &HELD_STYLE_READ) }
    }

    /// [`ReentrantRwLock::read`], after a resolver read guard (see [`StyleTableLock`]).
    pub fn read(&'static self) -> std::sync::LockResult<StyleTableReadGuard> {
        let tokens =
            GLOBAL_TOKEN_RESOLVER.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        match self.inner.read() {
            Ok(table) => Ok(StyleTableReadGuard { table, _tokens: tokens }),
            Err(err) => Err(std::sync::PoisonError::new(StyleTableReadGuard {
                table: err.into_inner(),
                _tokens: tokens,
            })),
        }
    }

    /// [`std::sync::RwLock::write`], after a resolver read guard (see [`StyleTableLock`]).
    pub fn write(&'static self) -> std::sync::LockResult<StyleTableWriteGuard> {
        let tokens =
            GLOBAL_TOKEN_RESOLVER.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        match self.inner.write() {
            Ok(table) => Ok(StyleTableWriteGuard { table, _tokens: tokens }),
            Err(err) => Err(std::sync::PoisonError::new(StyleTableWriteGuard {
                table: err.into_inner(),
                _tokens: tokens,
            })),
        }
    }
}

lazy_static! {
    pub static ref GLOBAL_TOKEN_RESOLVER: TokenResolverLock =
        TokenResolverLock::new(CoreTokenResolver::new(), &HELD_TOKEN_READ);
    pub static ref GLOBAL_STYLE_TABLE: StyleTableLock = StyleTableLock::new(CoreStyleTable::new());
    pub static ref GLOBAL_ICON_BUNDLE: RwLock<CoreIconBundle> = RwLock::new(CoreIconBundle::new());
}

/// One vector path inside a [`ResolvedIconGlyph`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
pub struct ResolvedIconPath {
    pub d: String,
    pub even_odd: bool,
    pub argb: u32,
    pub opacity: f32,
}

/// One resolved vector icon glyph from [`CoreIconBundle`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
pub struct ResolvedIconGlyph {
    pub view_box: String,
    pub mirror_rtl: bool,
    pub paths: Vec<ResolvedIconPath>,
}

#[derive(Debug, Clone)]
struct StoredIconGlyph {
    fill: proto::IconFill,
    weight: i32,
    platforms: Vec<i32>,
    resolved: ResolvedIconGlyph,
    wire_bytes: Vec<u8>,
}

/// Process-global vector icon bundle (`IconBundle` from `NativeAssetSeed` or OTA `LayoutResponse`).
#[derive(Debug, Default)]
pub struct CoreIconBundle {
    loaded_hash: String,
    generation: u64,
    overrides_by_name: HashMap<String, Vec<StoredIconGlyph>>,
    glyphs_by_name: HashMap<String, Vec<StoredIconGlyph>>,
}

impl CoreIconBundle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn loaded_hash(&self) -> &str {
        &self.loaded_hash
    }

    pub fn is_empty(&self) -> bool {
        self.glyphs_by_name.is_empty() && self.overrides_by_name.is_empty()
    }

    pub fn is_bytes_loaded(&self, bytes: &[u8]) -> bool {
        !self.loaded_hash.is_empty()
            && proto::IconBundle::parse(bytes)
                .ok()
                .and_then(|b| b.bundle_hash().to_str().ok().map(|s| s == self.loaded_hash))
                .unwrap_or(false)
    }

    pub fn clear(&mut self) {
        self.loaded_hash.clear();
        self.overrides_by_name.clear();
        self.glyphs_by_name.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn load_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let bundle = proto::IconBundle::parse(bytes)
            .map_err(|e| format!("failed to parse IconBundle: {e:?}"))?;
        let hash = bundle.bundle_hash().to_str().unwrap_or("").to_string();
        let mut overrides_by_name: HashMap<String, Vec<StoredIconGlyph>> = HashMap::new();
        let mut glyphs_by_name: HashMap<String, Vec<StoredIconGlyph>> = HashMap::new();

        for g in bundle.glyphs().iter() {
            let name = g.name().to_str().unwrap_or("").trim().to_string();
            if name.is_empty() || g.paths().is_empty() {
                continue;
            }
            let vb_raw = g.view_box().to_str().unwrap_or("").trim();
            let view_box =
                if vb_raw.is_empty() { "0 0 24 24".to_string() } else { vb_raw.to_string() };
            let mut paths = Vec::with_capacity(g.paths().len());
            for p in g.paths().iter() {
                let d = p.d().to_str().unwrap_or("").to_string();
                if d.is_empty() {
                    continue;
                }
                paths.push(ResolvedIconPath {
                    d,
                    even_odd: p.even_odd(),
                    argb: p.argb(),
                    opacity: if p.opacity() > 0.0 { p.opacity() } else { 1.0 },
                });
            }
            if paths.is_empty() {
                continue;
            }
            let platforms: Vec<i32> = g.platforms().iter().map(i32::from).collect();
            let wire_bytes = g.to_owned().serialize().map(|b| b.to_vec()).unwrap_or_default();
            let stored = StoredIconGlyph {
                fill: g.fill(),
                weight: g.weight(),
                platforms,
                resolved: ResolvedIconGlyph { view_box, mirror_rtl: g.mirror_rtl(), paths },
                wire_bytes,
            };
            if stored.platforms.is_empty() {
                glyphs_by_name.entry(name).or_default().push(stored);
            } else {
                overrides_by_name.entry(name).or_default().push(stored);
            }
        }

        self.loaded_hash = hash;
        self.overrides_by_name = overrides_by_name;
        self.glyphs_by_name = glyphs_by_name;
        self.generation = self.generation.wrapping_add(1);
        Ok(())
    }

    fn pick_variant(
        candidates: &[StoredIconGlyph],
        want_outline: bool,
        snapped_weight: i32,
    ) -> Option<&StoredIconGlyph> {
        let want_fill =
            if want_outline { proto::IconFill::Outline } else { proto::IconFill::Filled };
        // 1. Exact fill + exact weight.
        if snapped_weight > 0 {
            if let Some(hit) =
                candidates.iter().find(|g| g.fill == want_fill && g.weight == snapped_weight)
            {
                return Some(hit);
            }
            // 2. Unspecified fill (stroke-deduplicated glyph) + exact weight.
            if let Some(hit) = candidates
                .iter()
                .find(|g| g.fill == proto::IconFill::Unspecified && g.weight == snapped_weight)
            {
                return Some(hit);
            }
        }
        // 3. Exact fill + default weight (0).
        if let Some(hit) = candidates.iter().find(|g| g.fill == want_fill && g.weight == 0) {
            return Some(hit);
        }
        // 4. Unspecified fill + default weight (0).
        if let Some(hit) =
            candidates.iter().find(|g| g.fill == proto::IconFill::Unspecified && g.weight == 0)
        {
            return Some(hit);
        }
        // 5. Any variant of the same fill, then first candidate.
        candidates.iter().find(|g| g.fill == want_fill).or_else(|| candidates.first())
    }

    /// Resolves `effective_key` (already passed through `CoreTokenResolver::icon_key`) for
    /// `(fill, weight, platform)`.
    pub fn resolve(
        &self,
        effective_key: &str,
        fill: i32,
        weight: i32,
        platform: i32,
    ) -> Option<&StoredIconGlyph> {
        let trimmed = effective_key.trim();
        if trimmed.is_empty() || trimmed.starts_with(icons::SF_PREFIX) {
            return None;
        }
        let snapped_weight =
            if weight > 0 { aether_common::icons_config::snap_icon_weight(weight) } else { 0 };
        let is_explicit_material = trimmed.starts_with(icons::MATERIAL_PREFIX);
        let is_explicit_app = trimmed.starts_with(icons::APP_PREFIX);
        let is_apple_sf_platform = platform == i32::from(proto::Platform::Ios)
            || platform == i32::from(proto::Platform::Macos);

        // 1 & 2. Catalog icons (unless explicitly `material:` or `app:` prefixed).
        if !is_explicit_material && !is_explicit_app {
            if let Some(cat) = icons::table().find(trimmed) {
                // 1. Custom catalog override matching `platform` (Decision 4: iOS overrides only
                //    apply when `platforms` explicitly includes `Platform::Ios`).
                if let Some(ovs) = self.overrides_by_name.get(cat.name) {
                    if let Some(ov) = ovs.iter().find(|g| g.platforms.contains(&platform)) {
                        return Some(ov);
                    }
                }
                // 2. On iOS/macOS without a platform override, return `None` so native SF Symbols
                //    render; on Android, Flutter, Web, Linux, and Windows, return the styled
                //    catalog glyph from `IconBundle`.
                if is_apple_sf_platform {
                    return None;
                }
                let want_outline = fill == i32::from(proto::IconFill::Outline)
                    || (fill == i32::from(proto::IconFill::Unspecified) && cat.implies_outline);
                if let Some(list) = self.glyphs_by_name.get(cat.name) {
                    if let Some(hit) = Self::pick_variant(list, want_outline, snapped_weight) {
                        return Some(hit);
                    }
                }
            }
        }

        // 3. Custom SVG icon (`brand_mark` or `app:brand_mark`) — draws on ALL platforms.
        if !is_explicit_material {
            let bare_custom = trimmed.strip_prefix(icons::APP_PREFIX).unwrap_or(trimmed);
            if let Some(list) = self.glyphs_by_name.get(bare_custom) {
                let want_outline = fill == i32::from(proto::IconFill::Outline);
                return Self::pick_variant(list, want_outline, snapped_weight);
            }
            if is_explicit_app {
                return None;
            }
        }

        // 4. `material:<name>` (draws on ALL platforms, including iOS!) or bare runtime name from
        //    `icons.material.include`.
        let mat_bare = trimmed.strip_prefix(icons::MATERIAL_PREFIX).unwrap_or(trimmed).trim();
        if mat_bare.is_empty() {
            return None;
        }
        let implies_outline = icons::table().find(mat_bare).is_some_and(|m| m.implies_outline);
        let want_outline = fill == i32::from(proto::IconFill::Outline)
            || (fill == i32::from(proto::IconFill::Unspecified) && implies_outline);
        let prefixed_key = format!("{}{mat_bare}", icons::MATERIAL_PREFIX);
        if let Some(list) = self.glyphs_by_name.get(&prefixed_key) {
            if let Some(hit) = Self::pick_variant(list, want_outline, snapped_weight) {
                return Some(hit);
            }
        }
        // Fallback when `material:<catalog_name>` (e.g. `material:home`) is explicitly authored on
        // iOS: all catalog icons are in `glyphs_by_name` under their semantic name!
        if is_explicit_material {
            if let Some(cat) = icons::table().find(mat_bare) {
                if let Some(list) = self.glyphs_by_name.get(cat.name) {
                    return Self::pick_variant(list, want_outline, snapped_weight);
                }
            }
        }

        None
    }
}

/// [`CoreStyleTable::overlay_route_styles`] on the active table: call on every screen as it is
/// parsed, before any of its nodes are styled.
pub fn overlay_screen_route_styles(screen: &mut proto::UIScreen) {
    if !screen.has_route_styles() {
        return;
    }
    if let Ok(mut table) = GLOBAL_STYLE_TABLE.write() {
        table.overlay_route_styles(screen);
    }
}

/// [`CoreStyleTable::overlay_tree_patches_route_styles`] on the active table: call before mounting
/// any `TreePatches` whose envelope carries a `route_styles` extension table.
pub fn overlay_tree_patches_route_styles(
    route: proto::StyleTableView<'_>,
    patches: &mut proto::TreePatches,
) {
    if let Ok(mut table) = GLOBAL_STYLE_TABLE.write() {
        table.overlay_tree_patches_route_styles(route, patches);
    }
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_load_tokens_bytes(bytes: Vec<u8>) -> bool {
    if let Ok(resolver) = GLOBAL_TOKEN_RESOLVER.read() {
        if resolver.is_bytes_loaded(&bytes) {
            return true;
        }
    }
    if let Ok(mut resolver) = GLOBAL_TOKEN_RESOLVER.write() {
        return resolver.load_bytes(&bytes).is_ok();
    }
    false
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_resolve_color_token_key(key: String) -> i64 {
    if let Ok(resolver) = GLOBAL_TOKEN_RESOLVER.read() {
        if let Some(argb) = resolver.resolve_color_by_key(&key) {
            return argb as i64;
        }
    }
    -1
}

/// `key`'s color for an explicit theme through the [`TokenTheme`] fallback chain, or -1 when the
/// base token is unknown. For host-level colors (a platform color scheme, SVG `var()` paints):
/// node styles reach renderers baked for the active theme, so renderers keep no chain of their own.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_resolve_color_for_theme(key: String, dark: bool, high_contrast: bool) -> i64 {
    GLOBAL_TOKEN_RESOLVER
        .read()
        .ok()
        .and_then(|r| r.resolve_color_for(&key, TokenTheme { dark, high_contrast }))
        .map_or(-1, i64::from)
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_resolve_dimension_token_key(key: String) -> f64 {
    if let Ok(resolver) = GLOBAL_TOKEN_RESOLVER.read() {
        if let Some(dp) = resolver.resolve_dimension_by_key(&key) {
            return dp as f64;
        }
    }
    -1.0
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_resolve_material_token_key(key: String) -> i32 {
    if let Ok(resolver) = GLOBAL_TOKEN_RESOLVER.read() {
        if let Some(m) = resolver.resolve_material_by_key(&key) {
            return i32::from(m);
        }
    }
    0
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_resolve_string_token_key(key: String) -> String {
    if let Ok(resolver) = GLOBAL_TOKEN_RESOLVER.read() {
        if let Some(s) = resolver.resolve_string_by_key(&key) {
            return s.to_string();
        }
    }
    String::new()
}

/// The glyph an ICON node's name draws with in `set`, after `sys.icon.*` token overrides.
pub fn resolve_icon_glyph(name: &str, set: icons::IconSet) -> String {
    let table = icons::table();
    match GLOBAL_TOKEN_RESOLVER.read() {
        Ok(resolver) => table.resolve(resolver.icon_key(name), set).to_string(),
        Err(_) => table.resolve(icons::semantic_key(name), set).to_string(),
    }
}

/// The SF Symbol an ICON node's name (semantic name, alias, glyph name or token reference) draws
/// with on iOS. Empty for a `material:` name; an unknown name comes back as written.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_resolve_sf_symbol(name: String) -> String {
    resolve_icon_glyph(&name, icons::IconSet::SfSymbols)
}

/// The Material Symbols name an ICON node's name draws with on Android. Empty for an `sf:` name;
/// an unknown name comes back as written.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_resolve_material_icon(name: String) -> String {
    resolve_icon_glyph(&name, icons::IconSet::Material)
}

/// An ICON node's name's flags, after `sys.icon.*` token overrides: bit 1
/// (`aether_common::icons::FLAG_MIRROR_RTL`) flips the Material glyph in right-to-left layouts,
/// bit 2 (`FLAG_IMPLIES_OUTLINE`) draws the outline when the node's `icon_fill` is unspecified.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_icon_flags(name: String) -> i32 {
    let table = icons::table();
    match GLOBAL_TOKEN_RESOLVER.read() {
        Ok(resolver) => table.flags(resolver.icon_key(&name)),
        Err(_) => table.flags(icons::semantic_key(&name)),
    }
}

/// The app's Material icon corner style (`icon-style.family`), as an `IconFamily` number.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_resolve_icon_family() -> i32 {
    GLOBAL_TOKEN_RESOLVER.read().map(|r| i32::from(r.resolve_icon_family())).unwrap_or(0)
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_load_style_table_bytes(bytes: Vec<u8>) -> bool {
    if let Ok(table) = GLOBAL_STYLE_TABLE.read() {
        if table.is_bytes_loaded(&bytes) {
            return true;
        }
    }
    if let Ok(mut table) = GLOBAL_STYLE_TABLE.write() {
        return table.load_bytes(&bytes).is_ok();
    }
    false
}

/// Loads a serialized `IconBundle` into [`GLOBAL_ICON_BUNDLE`].
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_load_icon_bundle_bytes(bytes: Vec<u8>) -> bool {
    if let Ok(bundle) = GLOBAL_ICON_BUNDLE.read() {
        if bundle.is_bytes_loaded(&bytes) {
            return true;
        }
    }
    if let Ok(mut bundle) = GLOBAL_ICON_BUNDLE.write() {
        if bundle.load_bytes(&bytes).is_ok() {
            NATIVE_ASSETS_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Release);
            return true;
        }
    }
    false
}

/// Clears [`GLOBAL_ICON_BUNDLE`] (for tests).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_clear_icon_bundle() {
    if let Ok(mut bundle) = GLOBAL_ICON_BUNDLE.write() {
        bundle.clear();
        NATIVE_ASSETS_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Release);
    }
}

/// Generation counter of [`GLOBAL_ICON_BUNDLE`], bumped on every load and clear.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_icon_bundle_generation() -> u64 {
    GLOBAL_ICON_BUNDLE.read().map(|b| b.generation()).unwrap_or(0)
}

fn effective_icon_key_owned(raw_name: &str) -> String {
    match GLOBAL_TOKEN_RESOLVER.read() {
        Ok(resolver) => resolver.icon_key(raw_name).to_string(),
        Err(_) => icons::semantic_key(raw_name).to_string(),
    }
}

/// Resolves `name` (`fill`, `weight`, `platform`) from [`GLOBAL_ICON_BUNDLE`] as serialized
/// `IconGlyph` protobuf bytes, or empty `Vec` when the client should use its platform fallback
/// (SF Symbols on iOS, compiled-in baseline catalog when no bundle is loaded, or text).
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_icon_glyph(name: String, fill: i32, weight: i32, platform: i32) -> Vec<u8> {
    let effective = effective_icon_key_owned(&name);
    GLOBAL_ICON_BUNDLE
        .read()
        .ok()
        .and_then(|b| b.resolve(&effective, fill, weight, platform).map(|g| g.wire_bytes.clone()))
        .unwrap_or_default()
}

/// Typed [`ResolvedIconGlyph`] view of [`aether_icon_glyph`] for UniFFI clients (iOS/macOS) that do
/// not link a Swift protobuf runtime.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aether_resolve_icon_glyph(
    name: String,
    fill: i32,
    weight: i32,
    platform: i32,
) -> Option<ResolvedIconGlyph> {
    let effective = effective_icon_key_owned(&name);
    GLOBAL_ICON_BUNDLE
        .read()
        .ok()
        .and_then(|b| b.resolve(&effective, fill, weight, platform).map(|g| g.resolved.clone()))
}

/// Whether `raw_name` resolves to a square vector glyph from [`GLOBAL_ICON_BUNDLE`] on iOS
/// (`material:*`, custom SVGs, or `ios`-overridden catalog icons) rather than an SF Symbol.
pub(crate) fn has_ios_vector_icon_glyph(raw_name: &str) -> bool {
    let effective = effective_icon_key_owned(raw_name);
    GLOBAL_ICON_BUNDLE
        .read()
        .ok()
        .and_then(|b| b.resolve(&effective, 0, 0, i32::from(proto::Platform::Ios)).map(|_| true))
        .unwrap_or(false)
}

#[path = "token_native_assets.rs"]
mod token_native_assets;
#[cfg(test)]
#[path = "token_resolver_tests.rs"]
pub(crate) mod token_resolver_tests;
#[cfg(test)]
pub(crate) use token_resolver_tests::style_table_tests;

pub use token_native_assets::*;
