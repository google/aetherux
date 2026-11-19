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

//! Build-time vector icon bundling (`IconBundle`): scans compiled `UIScreen`s for
//! static, conditional, map-lookup, repeater, and token-referenced icon names,
//! instances Material Symbols glyphs at the app's `icon-style.family`, weight,
//! and grade, normalizes custom SVG icons via `usvg`, caches drawn glyphs across
//! incremental builds, and writes `_aether/icons/icons.<hash>.{pb,json}`.

use super::*;
use aether_common::icons;
use aether_common::icons_config::{
    snap_icon_weight, IconOverridePlatform, IconTintMode, IconsConfig, DEFAULT_MATERIAL_GRADE,
    DEFAULT_MATERIAL_WEIGHT,
};
use aether_common::native_assets::{
    icons_bundle_file_name, icons_json_file_name, ICONS_DIR, LATEST,
};
use aether_material_icons::{
    draw_material_symbol_path, is_material_symbol, normalize_custom_svg, suggest_material_symbol,
    MaterialSymbolsFamily, NormalizedSvgGlyph, NormalizedSvgPath,
};
use layout_rust_proto::{
    BindingField, DesignTokens, IconBundle, IconFill, IconGlyph, IconPath, NodeType, Platform,
    StyleField, StyleTable, UINodeView, UIScreen, UIScreenView,
};
use serde::{Deserialize, Serialize as SerdeSerialize};
use std::collections::{BTreeMap, BTreeSet};

const ICON_CACHE_FILE: &str = ".aether_icon_cache.json";
const ICON_CACHE_SCHEMA: u32 = 1;

/// Build output of [`build_and_write_icon_bundle`].
#[derive(Clone, Debug)]
pub(super) struct BuiltIconBundle {
    pub(super) bundle_hash: String,
    pub(super) proto: IconBundle,
    pub(super) pb_bytes: Vec<u8>,
    pub(super) json_url: String,
}

#[derive(Clone, Debug, Default, SerdeSerialize, Deserialize)]
pub(super) struct PersistedIconCache {
    schema: u32,
    material: BTreeMap<String, String>,
    svg: BTreeMap<String, CachedSvgEntry>,
}

#[derive(Clone, Debug, SerdeSerialize, Deserialize)]
struct CachedSvgEntry {
    view_box: String,
    paths: Vec<CachedSvgPath>,
    warnings: Vec<String>,
}

#[derive(Clone, Debug, SerdeSerialize, Deserialize)]
struct CachedSvgPath {
    d: String,
    #[serde(default)]
    even_odd: bool,
    #[serde(default)]
    argb: u32,
    #[serde(default)]
    opacity: f32,
}

impl From<&NormalizedSvgGlyph> for CachedSvgEntry {
    fn from(g: &NormalizedSvgGlyph) -> Self {
        Self {
            view_box: g.view_box.clone(),
            paths: g
                .paths
                .iter()
                .map(|p| CachedSvgPath {
                    d: p.d.clone(),
                    even_odd: p.even_odd,
                    argb: p.argb,
                    opacity: p.opacity,
                })
                .collect(),
            warnings: g.warnings.clone(),
        }
    }
}

impl From<CachedSvgEntry> for NormalizedSvgGlyph {
    fn from(c: CachedSvgEntry) -> Self {
        Self {
            view_box: c.view_box,
            paths: c
                .paths
                .into_iter()
                .map(|p| NormalizedSvgPath {
                    d: p.d,
                    even_odd: p.even_odd,
                    argb: p.argb,
                    opacity: p.opacity,
                })
                .collect(),
            warnings: c.warnings,
        }
    }
}

#[derive(Clone, Debug)]
struct TokenIconSettings {
    family: MaterialSymbolsFamily,
    default_weight: i32,
    default_grade: i32,
    sys_icons: BTreeMap<String, String>,
}

/// Requested `(weight, needs_outline, needs_filled)` variants for one icon key.
/// `weight == 0` denotes the app's default weight.
#[derive(Clone, Debug, Default)]
struct VariantRequests {
    by_weight: BTreeMap<i32, (bool, bool)>,
}

impl VariantRequests {
    fn add(&mut self, weight: i32, outline: bool, filled: bool) {
        let entry = self.by_weight.entry(weight).or_insert((false, false));
        entry.0 |= outline;
        entry.1 |= filled;
    }
}

/// Validates `app_config.icons_config` against `core/styles/icons.json` and the
/// Material Symbols glyph index (`is_material_symbol`).
pub(super) fn validate_bundler_icons_config(
    app_config: &AppConfigSettings,
) -> Result<IconsConfig, String> {
    let icons = app_config.icons_config.as_ref().map_err(Clone::clone)?;
    icons.validate_against_material_font(is_material_symbol, suggest_material_symbol)?;
    Ok(icons.clone())
}

/// Builds the app's [`IconBundle`] from its config, design tokens, and compiled
/// screens, writes `_aether/icons/icons.<hash>.{pb,json}` (plus `icons.latest.*`
/// and optional `bundles_dist_dir/aether_icons.pb`), and updates the incremental
/// icon glyph cache.
pub(super) fn build_and_write_icon_bundle(
    src_root_dir: &Path,
    dist_path: &Path,
    bundles_dist_dir: &Path,
    icons_config: &IconsConfig,
    default_tokens: Option<&DesignTokens>,
    app_style_table: Option<&StyleTable>,
    screen_payloads: &[(&[u8], Option<&str>)],
    write_bundle_copy: bool,
) -> Result<BuiltIconBundle, String> {
    let app_dir = src_root_dir.parent().unwrap_or(src_root_dir);
    let token_settings = extract_token_icon_settings(icons_config, default_tokens);

    let mut cache = load_icon_cache(dist_path);
    let mut cache_dirty = false;

    let mut catalog_requests: BTreeMap<String, VariantRequests> = BTreeMap::new();
    let mut material_requests: BTreeMap<String, VariantRequests> = BTreeMap::new();

    // 1. Decision 3: All catalog icons ship in the bundle (both outline & filled at default
    //    weight `0`, styled by `icon-style.family`, weight, and grade).
    for (sem_name, _) in icons::table().entries() {
        catalog_requests.entry(sem_name.to_string()).or_default().add(0, true, true);
    }

    // 2. `icons.material.include` ships both outline & filled at default weight `0`.
    for inc in &icons_config.material.include {
        material_requests.entry(inc.clone()).or_default().add(0, true, true);
    }

    // 3. `sys.icon.*` token values.
    for val in token_settings.sys_icons.values() {
        record_icon_name_usage(
            val,
            &[0],
            None,
            &token_settings,
            icons_config,
            &mut catalog_requests,
            &mut material_requests,
        );
    }

    // 4. Walk every compiled UIScreen (nodes, CEL bindings, initial_state, mock_state).
    for (pb_bytes, mock_json) in screen_payloads {
        if let Ok(screen) = UIScreen::parse(pb_bytes) {
            scan_screen_icon_usages(
                screen.as_view(),
                app_style_table,
                &token_settings,
                icons_config,
                &mut catalog_requests,
                &mut material_requests,
            );
        }
        if let Some(mock_str) = mock_json {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(mock_str) {
                scan_json_icon_fields(
                    &val,
                    &token_settings,
                    icons_config,
                    &mut catalog_requests,
                    &mut material_requests,
                );
            }
        }
    }

    let mut bundle = IconBundle::new();

    // A. Custom catalog overrides (`icons.custom.overrides`, Decision 4).
    for (sem_name, ov) in &icons_config.custom.overrides {
        let svg_path = resolve_app_or_src_svg(app_dir, src_root_dir, &ov.src);
        let svg_bytes = fs::read(&svg_path).map_err(|e| {
            format!(
                "failed to read `icons.custom.overrides.{sem_name}` SVG `{}`: {e}",
                svg_path.display()
            )
        })?;
        let norm = normalize_svg_cached(
            &svg_bytes,
            ov.tint,
            ov.view_box.as_deref(),
            &format!("icons.custom.overrides.{sem_name}"),
            &mut cache,
            &mut cache_dirty,
        )?;
        for w in &norm.warnings {
            eprintln!("⚠️  [Icons] override `{sem_name}` ({}): {w}", ov.src);
        }
        let mirror_rtl = ov.mirror_rtl.unwrap_or_else(|| icons::table().mirrors_in_rtl(sem_name));
        let mut glyph = build_svg_glyph(sem_name, &norm, mirror_rtl);
        for plat in &ov.platforms {
            glyph.platforms_mut().push(map_override_platform(*plat));
        }
        bundle.glyphs_mut().push(glyph);
    }

    // B. Catalog icons (`core/styles/icons.json`, Decision 3).
    for (sem_name, reqs) in &catalog_requests {
        let Some((_, entry)) = icons::table().lookup(sem_name) else {
            continue;
        };
        append_material_variants_to_bundle(
            &mut bundle,
            sem_name,
            &entry.material,
            entry.mirror_rtl,
            reqs,
            &token_settings,
            &mut cache,
            &mut cache_dirty,
        )?;
    }

    // C. Custom app SVG icons (`icons.custom.entries`).
    for (custom_name, entry) in &icons_config.custom.entries {
        let svg_path = resolve_app_or_src_svg(app_dir, src_root_dir, &entry.src);
        let svg_bytes = fs::read(&svg_path).map_err(|e| {
            format!(
                "failed to read `icons.custom.entries.{custom_name}` SVG `{}`: {e}",
                svg_path.display()
            )
        })?;
        let norm = normalize_svg_cached(
            &svg_bytes,
            entry.tint,
            entry.view_box.as_deref(),
            &format!("icons.custom.entries.{custom_name}"),
            &mut cache,
            &mut cache_dirty,
        )?;
        for w in &norm.warnings {
            eprintln!("⚠️  [Icons] custom icon `{custom_name}` ({}): {w}", entry.src);
        }
        let glyph = build_svg_glyph(custom_name, &norm, entry.mirror_rtl);
        bundle.glyphs_mut().push(glyph);
    }

    // D. `material:<name>` icons outside (or explicitly requested with `material:`) the catalog.
    for (mat_bare, reqs) in &material_requests {
        let full_name = format!("{}{mat_bare}", icons::MATERIAL_PREFIX);
        let mirror_rtl = icons::table().mirrors_in_rtl(mat_bare);
        append_material_variants_to_bundle(
            &mut bundle,
            &full_name,
            mat_bare,
            mirror_rtl,
            reqs,
            &token_settings,
            &mut cache,
            &mut cache_dirty,
        )?;
    }

    // Compute deterministic content hash over canonical unhashed IconBundle bytes.
    let unhashed_bytes = serialize_icon_bundle(&bundle)?;
    let bundle_hash = aether_common::fnv1a_32_hex(&unhashed_bytes);
    bundle.set_bundle_hash(bundle_hash.as_str());
    let pb_bytes = serialize_icon_bundle(&bundle)?;
    let json_text = build_web_icon_bundle_json(&bundle, &bundle_hash);

    let icons_dist_dir = dist_path.join(ICONS_DIR);
    fs::create_dir_all(&icons_dist_dir)
        .map_err(|e| format!("failed to create `{}`: {e}", icons_dist_dir.display()))?;

    let hashed_pb_name = icons_bundle_file_name(&bundle_hash);
    let latest_pb_name = icons_bundle_file_name(LATEST);
    let hashed_json_name = icons_json_file_name(&bundle_hash);
    let latest_json_name = icons_json_file_name(LATEST);

    // Prune stale `icons.<old_hash>.{pb,json}` files from previous builds.
    if let Ok(entries) = fs::read_dir(&icons_dist_dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_string();
            let keep = fname == hashed_pb_name
                || fname == latest_pb_name
                || fname == hashed_json_name
                || fname == latest_json_name;
            if !keep && fname.starts_with("icons.") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    fs::write(icons_dist_dir.join(&hashed_pb_name), &pb_bytes)
        .map_err(|e| format!("failed to write `{hashed_pb_name}`: {e}"))?;
    fs::write(icons_dist_dir.join(&latest_pb_name), &pb_bytes)
        .map_err(|e| format!("failed to write `{latest_pb_name}`: {e}"))?;
    fs::write(icons_dist_dir.join(&hashed_json_name), json_text.as_bytes())
        .map_err(|e| format!("failed to write `{hashed_json_name}`: {e}"))?;
    fs::write(icons_dist_dir.join(&latest_json_name), json_text.as_bytes())
        .map_err(|e| format!("failed to write `{latest_json_name}`: {e}"))?;

    if write_bundle_copy {
        let _ = fs::create_dir_all(bundles_dist_dir);
        let _ = fs::write(bundles_dist_dir.join("aether_icons.pb"), &pb_bytes);
    }

    if cache_dirty {
        save_icon_cache(dist_path, &cache);
    }

    println!(
        "🎯 [Icons] Built IconBundle {bundle_hash}: {} glyphs ({} custom, {} overrides, {} extra material, family={})",
        bundle.glyphs().len(),
        icons_config.custom.entries.len(),
        icons_config.custom.overrides.len(),
        material_requests.len(),
        token_settings.family.as_str(),
    );

    Ok(BuiltIconBundle {
        json_url: format!("/{ICONS_DIR}/{hashed_json_name}"),
        bundle_hash,
        proto: bundle,
        pb_bytes,
    })
}

/// Stamps `icon_bundle_hash` into a serialized `LayoutResponse` `.pb` file on disk.
pub(super) fn stamp_layout_response_icon_hash(target_pb: &Path, icon_bundle_hash: &str) {
    if icon_bundle_hash.is_empty() {
        return;
    }
    let Ok(raw) = fs::read(target_pb) else {
        return;
    };
    let Ok(mut resp) = LayoutResponse::parse(&raw) else {
        return;
    };
    resp.set_icon_bundle_hash(icon_bundle_hash);
    if let Ok(out) = resp.serialize() {
        let _ = fs::write(target_pb, &*out);
    }
}

/// Stamps `icon_bundle_hash` into `<script id="__AE_MANIFEST__" type="application/json">` inside
/// a prerendered `dist/<route>.html` document so static pages fetch the immutable
/// `_aether/icons/icons.<hash>.json` bundle on dynamic icon fallbacks.
pub(super) fn stamp_html_manifest_icon_hash(target_html: &Path, icon_bundle_hash: &str) {
    if icon_bundle_hash.is_empty() {
        return;
    }
    let Ok(html) = fs::read_to_string(target_html) else {
        return;
    };
    let marker = "id=\"__AE_MANIFEST__\" type=\"application/json\">";
    let Some(m_pos) = html.find(marker) else {
        return;
    };
    let json_start = m_pos + marker.len();
    let Some(rel_end) = html[json_start..].find("</script>") else {
        return;
    };
    let json_end = json_start + rel_end;
    let slice = &html[json_start..json_end];
    if slice.contains("\"icon_bundle_hash\"") {
        return;
    }
    let Ok(mut map) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(slice)
    else {
        return;
    };
    map.insert(
        "icon_bundle_hash".to_string(),
        serde_json::Value::String(icon_bundle_hash.to_string()),
    );
    let Ok(new_json) = serde_json::to_string(&map) else {
        return;
    };
    let mut updated = String::with_capacity(html.len() + 48);
    updated.push_str(&html[..json_start]);
    updated.push_str(&aether_web_ssr::js::json_in_script(&new_json));
    updated.push_str(&html[json_end..]);
    let _ = fs::write(target_html, updated);
}

/// Builds a lightweight route-scoped [`IconBundle`] for SSR during `compile_single_layout` so
/// prerendered HTML pages inline exact `<symbol>` sprites for custom SVGs, `Platform::Web`
/// overrides, styled `icon-style` catalog icons, and `material:<name>` glyphs. Shares
/// `shared_cache` across parallel route workers so glyphs are never drawn twice.
pub(super) fn build_route_ssr_icon_bundle(
    src_root_dir: &Path,
    icons_config: &IconsConfig,
    default_tokens: Option<&DesignTokens>,
    screen: UIScreenView<'_>,
    mock_json: Option<&str>,
    shared_cache: &std::sync::Mutex<(PersistedIconCache, bool)>,
) -> Option<IconBundle> {
    let app_dir = src_root_dir.parent().unwrap_or(src_root_dir);
    let token_settings = extract_token_icon_settings(icons_config, default_tokens);
    let mut catalog_requests: BTreeMap<String, VariantRequests> = BTreeMap::new();
    let mut material_requests: BTreeMap<String, VariantRequests> = BTreeMap::new();

    scan_screen_icon_usages(
        screen,
        None,
        &token_settings,
        icons_config,
        &mut catalog_requests,
        &mut material_requests,
    );
    if let Some(ms) = mock_json {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(ms) {
            scan_json_icon_fields(
                &val,
                &token_settings,
                icons_config,
                &mut catalog_requests,
                &mut material_requests,
            );
        }
    }

    if catalog_requests.is_empty()
        && material_requests.is_empty()
        && icons_config.custom.entries.is_empty()
        && icons_config.custom.overrides.is_empty()
    {
        return None;
    }

    let Ok(mut guard) = shared_cache.lock() else {
        return None;
    };
    let (ref mut cache, ref mut dirty) = *guard;
    let mut bundle = IconBundle::new();

    for (sem_name, ov) in &icons_config.custom.overrides {
        let svg_path = resolve_app_or_src_svg(app_dir, src_root_dir, &ov.src);
        let Ok(svg_bytes) = fs::read(&svg_path) else {
            continue;
        };
        let Ok(norm) = normalize_svg_cached(
            &svg_bytes,
            ov.tint,
            ov.view_box.as_deref(),
            &format!("icons.custom.overrides.{sem_name}"),
            cache,
            dirty,
        ) else {
            continue;
        };
        let mirror_rtl = ov.mirror_rtl.unwrap_or_else(|| icons::table().mirrors_in_rtl(sem_name));
        let mut glyph = build_svg_glyph(sem_name, &norm, mirror_rtl);
        for plat in &ov.platforms {
            glyph.platforms_mut().push(map_override_platform(*plat));
        }
        bundle.glyphs_mut().push(glyph);
    }

    for (sem_name, reqs) in &catalog_requests {
        let Some((_, entry)) = icons::table().lookup(sem_name) else {
            continue;
        };
        let _ = append_material_variants_to_bundle(
            &mut bundle,
            sem_name,
            &entry.material,
            entry.mirror_rtl,
            reqs,
            &token_settings,
            cache,
            dirty,
        );
    }

    for (custom_name, entry) in &icons_config.custom.entries {
        let svg_path = resolve_app_or_src_svg(app_dir, src_root_dir, &entry.src);
        let Ok(svg_bytes) = fs::read(&svg_path) else {
            continue;
        };
        let Ok(norm) = normalize_svg_cached(
            &svg_bytes,
            entry.tint,
            entry.view_box.as_deref(),
            &format!("icons.custom.entries.{custom_name}"),
            cache,
            dirty,
        ) else {
            continue;
        };
        bundle.glyphs_mut().push(build_svg_glyph(custom_name, &norm, entry.mirror_rtl));
    }

    for (mat_bare, reqs) in &material_requests {
        let full_name = format!("{}{mat_bare}", icons::MATERIAL_PREFIX);
        let mirror_rtl = icons::table().mirrors_in_rtl(mat_bare);
        let _ = append_material_variants_to_bundle(
            &mut bundle,
            &full_name,
            mat_bare,
            mirror_rtl,
            reqs,
            &token_settings,
            cache,
            dirty,
        );
    }

    Some(bundle)
}

fn serialize_icon_bundle(bundle: &IconBundle) -> Result<Vec<u8>, String> {
    bundle
        .serialize()
        .map(|b| b.to_vec())
        .map_err(|e| format!("failed to serialize IconBundle: {e:?}"))
}

fn resolve_app_or_src_svg(app_dir: &Path, src_root_dir: &Path, rel: &str) -> PathBuf {
    let trimmed = rel.trim().trim_start_matches('/');
    let cand_src = src_root_dir.join(trimmed);
    if cand_src.is_file() {
        return cand_src;
    }
    IconsConfig::resolve_svg_path(app_dir, trimmed)
}

fn map_override_platform(plat: IconOverridePlatform) -> Platform {
    match plat {
        IconOverridePlatform::Android => Platform::Android,
        IconOverridePlatform::Ios => Platform::Ios,
        IconOverridePlatform::Web => Platform::Web,
        IconOverridePlatform::Flutter => Platform::Flutter,
        IconOverridePlatform::Macos => Platform::Macos,
        IconOverridePlatform::Linux => Platform::Linux,
        IconOverridePlatform::Windows => Platform::Windows,
    }
}

fn build_svg_glyph(name: &str, norm: &NormalizedSvgGlyph, mirror_rtl: bool) -> IconGlyph {
    let mut glyph = IconGlyph::new();
    glyph.set_name(name);
    glyph.set_fill(IconFill::Unspecified);
    glyph.set_weight(0);
    if norm.view_box != "0 0 24 24" {
        glyph.set_view_box(norm.view_box.as_str());
    }
    glyph.set_mirror_rtl(mirror_rtl);
    for p in &norm.paths {
        let mut ip = IconPath::new();
        ip.set_d(p.d.as_str());
        if p.even_odd {
            ip.set_even_odd(true);
        }
        if p.argb != 0 {
            ip.set_argb(p.argb);
        }
        if p.opacity > 0.0 {
            ip.set_opacity(p.opacity);
        }
        glyph.paths_mut().push(ip);
    }
    glyph
}

#[allow(clippy::too_many_arguments)]
fn append_material_variants_to_bundle(
    bundle: &mut IconBundle,
    glyph_name: &str,
    material_ligature: &str,
    mirror_rtl: bool,
    reqs: &VariantRequests,
    settings: &TokenIconSettings,
    cache: &mut PersistedIconCache,
    cache_dirty: &mut bool,
) -> Result<(), String> {
    for (&weight_slot, &(want_outline, want_filled)) in &reqs.by_weight {
        let eff_weight = if weight_slot <= 0 { settings.default_weight } else { weight_slot };
        if want_outline && want_filled {
            let d_out = draw_material_cached(
                material_ligature,
                settings.family,
                false,
                eff_weight,
                settings.default_grade,
                cache,
                cache_dirty,
            )?;
            let d_fill = draw_material_cached(
                material_ligature,
                settings.family,
                true,
                eff_weight,
                settings.default_grade,
                cache,
                cache_dirty,
            )?;
            if d_out == d_fill {
                bundle.glyphs_mut().push(single_path_glyph(
                    glyph_name,
                    IconFill::Unspecified,
                    weight_slot,
                    &d_out,
                    mirror_rtl,
                ));
            } else {
                bundle.glyphs_mut().push(single_path_glyph(
                    glyph_name,
                    IconFill::Outline,
                    weight_slot,
                    &d_out,
                    mirror_rtl,
                ));
                bundle.glyphs_mut().push(single_path_glyph(
                    glyph_name,
                    IconFill::Filled,
                    weight_slot,
                    &d_fill,
                    mirror_rtl,
                ));
            }
        } else if want_outline || want_filled {
            let filled = want_filled;
            let d = draw_material_cached(
                material_ligature,
                settings.family,
                filled,
                eff_weight,
                settings.default_grade,
                cache,
                cache_dirty,
            )?;
            let fill_enum = if filled { IconFill::Filled } else { IconFill::Outline };
            bundle.glyphs_mut().push(single_path_glyph(
                glyph_name,
                fill_enum,
                weight_slot,
                &d,
                mirror_rtl,
            ));
        }
    }
    Ok(())
}

fn single_path_glyph(
    name: &str,
    fill: IconFill,
    weight: i32,
    d: &str,
    mirror_rtl: bool,
) -> IconGlyph {
    let mut glyph = IconGlyph::new();
    glyph.set_name(name);
    glyph.set_fill(fill);
    if weight > 0 {
        glyph.set_weight(weight);
    }
    if mirror_rtl {
        glyph.set_mirror_rtl(true);
    }
    let mut path = IconPath::new();
    path.set_d(d);
    glyph.paths_mut().push(path);
    glyph
}

fn draw_material_cached(
    material_name: &str,
    family: MaterialSymbolsFamily,
    filled: bool,
    weight: i32,
    grade: i32,
    cache: &mut PersistedIconCache,
    cache_dirty: &mut bool,
) -> Result<String, String> {
    let key = format!(
        "{}:{}:{}:{}:{}",
        family.as_str(),
        material_name,
        if filled { 1 } else { 0 },
        weight,
        grade
    );
    if let Some(hit) = cache.material.get(&key) {
        return Ok(hit.clone());
    }
    let drawn = draw_material_symbol_path(material_name, family, filled, weight, grade)?;
    cache.material.insert(key, drawn.clone());
    *cache_dirty = true;
    Ok(drawn)
}

fn normalize_svg_cached(
    svg_bytes: &[u8],
    tint: IconTintMode,
    override_view_box: Option<&str>,
    label: &str,
    cache: &mut PersistedIconCache,
    cache_dirty: &mut bool,
) -> Result<NormalizedSvgGlyph, String> {
    let svg_hash = aether_common::fnv1a_32_hex(svg_bytes);
    let key = format!("{svg_hash}:{}:{}", tint.as_str(), override_view_box.unwrap_or(""));
    if let Some(hit) = cache.svg.get(&key) {
        return Ok(NormalizedSvgGlyph::from(hit.clone()));
    }
    let svg_text = std::str::from_utf8(svg_bytes)
        .map_err(|e| format!("`{label}` is not valid UTF-8 SVG text: {e}"))?;
    let norm = normalize_custom_svg(svg_text, tint, override_view_box)
        .map_err(|e| format!("`{label}` failed SVG normalization: {e}"))?;
    cache.svg.insert(key, CachedSvgEntry::from(&norm));
    *cache_dirty = true;
    Ok(norm)
}

fn extract_token_icon_settings(
    icons_config: &IconsConfig,
    default_tokens: Option<&DesignTokens>,
) -> TokenIconSettings {
    let mut family = MaterialSymbolsFamily::Outlined;
    let mut default_weight = icons_config.material.weight;
    let mut default_grade = icons_config.material.grade;
    let mut sys_icons = BTreeMap::new();

    if let Some(dt) = default_tokens {
        for tok in dt.tokens().iter() {
            let key = tok.key().to_str().unwrap_or("");
            match key {
                "icon-style-family" | "icon-style.family" => {
                    if let Ok(s) = tok.string_val().to_str() {
                        if !s.trim().is_empty() {
                            family = MaterialSymbolsFamily::parse(s);
                        }
                    }
                }
                "icon-style-weight" | "icon-style.weight" => {
                    let w = if tok.float_val() > 0.0 {
                        tok.float_val().round() as i32
                    } else {
                        tok.string_val()
                            .to_str()
                            .ok()
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(0)
                    };
                    if (100..=700).contains(&w) {
                        default_weight = snap_icon_weight(w);
                    }
                }
                "icon-style-grade" | "icon-style.grade" => {
                    if let Ok(s) = tok.string_val().to_str() {
                        if let Ok(g) = s.trim().parse::<i32>() {
                            default_grade = g.clamp(-25, 200);
                        }
                    } else if tok.float_val() != 0.0 {
                        default_grade = (tok.float_val().round() as i32).clamp(-25, 200);
                    }
                }
                _ => {
                    if let Some(sem) =
                        key.strip_prefix("sys-icon-").or_else(|| key.strip_prefix("sys.icon."))
                    {
                        if !sem.contains('.') {
                            if let Ok(s) = tok.string_val().to_str() {
                                if !s.trim().is_empty() {
                                    sys_icons.insert(sem.to_string(), s.trim().to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if default_weight <= 0 {
        default_weight = DEFAULT_MATERIAL_WEIGHT;
    }
    default_grade = default_grade.clamp(-25, 200);
    let _ = DEFAULT_MATERIAL_GRADE;

    TokenIconSettings { family, default_weight, default_grade, sys_icons }
}

fn scan_screen_icon_usages(
    screen: UIScreenView<'_>,
    app_style_table: Option<&StyleTable>,
    token_settings: &TokenIconSettings,
    icons_config: &IconsConfig,
    catalog_requests: &mut BTreeMap<String, VariantRequests>,
    material_requests: &mut BTreeMap<String, VariantRequests>,
) {
    if screen.has_root() {
        scan_node_icon_usages(
            screen.root(),
            screen,
            app_style_table,
            token_settings,
            icons_config,
            catalog_requests,
            material_requests,
        );
    }
    for db in screen.derived_bindings().iter() {
        if db.has_expr() {
            let mut derived_names = Vec::new();
            collect_cel_icon_literals(&db.expr(), &mut derived_names);
            for raw in derived_names {
                record_icon_name_usage(
                    &raw,
                    &[0],
                    None,
                    token_settings,
                    icons_config,
                    catalog_requests,
                    material_requests,
                );
            }
        }
    }
    for (_, v) in screen.initial_state() {
        let json_v = aether_literal_json::literal_value_to_json(&v);
        scan_json_icon_fields(
            &json_v,
            token_settings,
            icons_config,
            catalog_requests,
            material_requests,
        );
    }
}

fn scan_node_icon_usages(
    node: UINodeView<'_>,
    screen: UIScreenView<'_>,
    app_style_table: Option<&StyleTable>,
    token_settings: &TokenIconSettings,
    icons_config: &IconsConfig,
    catalog_requests: &mut BTreeMap<String, VariantRequests>,
    material_requests: &mut BTreeMap<String, VariantRequests>,
) {
    if node.r#type() == NodeType::Icon {
        let weights = collect_node_weight_slots(node, screen, app_style_table, token_settings);
        let fill_bound = node
            .state_bindings()
            .iter()
            .any(|b| matches!(b.key().to_str().unwrap_or(""), "icon_fill" | "fill" | "filled"));
        let explicit_fill = if fill_bound {
            Some((true, true))
        } else {
            match node.icon_fill() {
                IconFill::Outline => Some((true, false)),
                IconFill::Filled => Some((false, true)),
                IconFill::Unspecified | _ => None,
            }
        };

        let mut names = Vec::new();
        if let Ok(tv) = node.text_value().to_str() {
            if !tv.trim().is_empty() {
                names.push(tv.trim().to_string());
            }
        }
        if let Ok(fn_val) = node.form_field_name().to_str() {
            if !fn_val.trim().is_empty() {
                names.push(fn_val.trim().to_string());
            }
        }
        if let Some(cp) = node.component_props().get("name") {
            if cp.has_string_value() {
                if let Ok(s) = cp.string_value().to_str() {
                    if !s.trim().is_empty() {
                        names.push(s.trim().to_string());
                    }
                }
            }
        }
        for b in node.state_bindings().iter() {
            let is_icon_name_binding =
                matches!(b.field(), BindingField::Value | BindingField::FormFieldName)
                    || matches!(b.key().to_str().unwrap_or(""), "name" | "text" | "value");
            if is_icon_name_binding && b.has_ast() {
                collect_cel_icon_literals(&b.ast(), &mut names);
            }
        }

        for raw in names {
            record_icon_name_usage(
                &raw,
                &weights,
                explicit_fill,
                token_settings,
                icons_config,
                catalog_requests,
                material_requests,
            );
        }
    }

    for child in node.children().iter() {
        scan_node_icon_usages(
            child,
            screen,
            app_style_table,
            token_settings,
            icons_config,
            catalog_requests,
            material_requests,
        );
    }
}

fn collect_node_weight_slots(
    node: UINodeView<'_>,
    screen: UIScreenView<'_>,
    app_style_table: Option<&StyleTable>,
    token_settings: &TokenIconSettings,
) -> Vec<i32> {
    let mut slots = BTreeSet::new();
    let mut record = |raw_w: u32| {
        if raw_w > 0 {
            let snapped = snap_icon_weight(raw_w as i32);
            if snapped <= 0 || snapped == token_settings.default_weight {
                slots.insert(0);
            } else {
                slots.insert(snapped);
            }
        }
    };

    if node.has_layout_style() && node.layout_style().has_text_style() {
        record(node.layout_style().text_style().font_weight());
    }
    for ov in node.style_overrides().iter() {
        if ov.field() == StyleField::FontWeight && ov.has_value() {
            let mut raw_lits = Vec::new();
            collect_cel_weight_literals(&ov.value(), &mut raw_lits);
            for w in raw_lits {
                record(w);
            }
        }
    }

    let mut set_ids = Vec::new();
    if node.style() > 0 {
        set_ids.push(node.style());
    }
    if node.has_style_switch() {
        for c in node.style_switch().cases().iter() {
            if c.style() > 0 {
                set_ids.push(c.style());
            }
        }
    }

    for set_id in set_ids {
        for text_id in lookup_style_set_text_ids(set_id, screen, app_style_table) {
            if let Some(fw) = lookup_text_facet_weight(text_id, screen, app_style_table) {
                record(fw);
            }
        }
    }

    if slots.is_empty() {
        slots.insert(0);
    }
    slots.into_iter().collect()
}

fn lookup_style_set_text_ids(
    set_id: u32,
    screen: UIScreenView<'_>,
    app_style_table: Option<&StyleTable>,
) -> Vec<u32> {
    if set_id == 0 {
        return Vec::new();
    }
    if let Some(app_tbl) = app_style_table {
        let idx = (set_id - 1) as usize;
        if let Some(set) = app_tbl.sets().get(idx) {
            return set.combos().iter().map(|c| c.text()).filter(|&t| t > 0).collect();
        }
    }
    if screen.has_route_styles() {
        let rt = screen.route_styles();
        if set_id > rt.set_base() {
            let idx = (set_id - rt.set_base() - 1) as usize;
            if let Some(set) = rt.sets().get(idx) {
                return set.combos().iter().map(|c| c.text()).filter(|&t| t > 0).collect();
            }
        }
    }
    Vec::new()
}

fn lookup_text_facet_weight(
    text_id: u32,
    screen: UIScreenView<'_>,
    app_style_table: Option<&StyleTable>,
) -> Option<u32> {
    if text_id == 0 {
        return None;
    }
    if let Some(app_tbl) = app_style_table {
        let idx = (text_id - 1) as usize;
        if let Some(tf) = app_tbl.texts().get(idx) {
            let fw = tf.text_style().font_weight();
            return (fw > 0).then_some(fw);
        }
    }
    if screen.has_route_styles() {
        let rt = screen.route_styles();
        if text_id > rt.text_base() {
            let idx = (text_id - rt.text_base() - 1) as usize;
            if let Some(tf) = rt.texts().get(idx) {
                let fw = tf.text_style().font_weight();
                return (fw > 0).then_some(fw);
            }
        }
    }
    None
}

fn collect_cel_weight_literals(
    expr: &aether_web_ssr::expr_rust_proto::ExprView<'_>,
    out: &mut Vec<u32>,
) {
    if expr.has_const_expr() {
        let c = expr.const_expr();
        if c.has_int64_value() && c.int64_value() > 0 {
            out.push(c.int64_value() as u32);
        } else if c.has_uint64_value() && c.uint64_value() > 0 {
            out.push(c.uint64_value() as u32);
        } else if c.has_double_value() && c.double_value() > 0.0 {
            out.push(c.double_value().round() as u32);
        } else if c.has_string_value() {
            if let Ok(s) = c.string_value().to_str() {
                if let Ok(n) = s.trim().parse::<u32>() {
                    out.push(n);
                }
            }
        }
        return;
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let fn_name = call.function().to_str().unwrap_or("");
        if matches!(fn_name, "_?_:_" | "_?:_") && call.args().len() == 3 {
            if let Some(a1) = call.args().get(1) {
                collect_cel_weight_literals(&a1, out);
            }
            if let Some(a2) = call.args().get(2) {
                collect_cel_weight_literals(&a2, out);
            }
            return;
        }
        for arg in call.args().iter() {
            collect_cel_weight_literals(&arg, out);
        }
    }
}

fn collect_cel_icon_literals(
    expr: &aether_web_ssr::expr_rust_proto::ExprView<'_>,
    out: &mut Vec<String>,
) {
    if expr.has_const_expr() {
        if expr.const_expr().has_string_value() {
            if let Ok(s) = expr.const_expr().string_value().to_str() {
                if !s.trim().is_empty() {
                    out.push(s.trim().to_string());
                }
            }
        }
        return;
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let fn_name = call.function().to_str().unwrap_or("");
        if matches!(fn_name, "_?_:_" | "_?:_") && call.args().len() == 3 {
            if let Some(a1) = call.args().get(1) {
                collect_cel_icon_literals(&a1, out);
            }
            if let Some(a2) = call.args().get(2) {
                collect_cel_icon_literals(&a2, out);
            }
            return;
        }
        for arg in call.args().iter() {
            collect_cel_icon_literals(&arg, out);
        }
        return;
    }
    if expr.has_struct_expr() {
        for entry in expr.struct_expr().entries() {
            if entry.has_value() {
                collect_cel_icon_literals(&entry.value(), out);
            }
        }
    } else if expr.has_list_expr() {
        for elem in expr.list_expr().elements() {
            collect_cel_icon_literals(&elem, out);
        }
    }
}

fn scan_json_icon_fields(
    val: &serde_json::Value,
    token_settings: &TokenIconSettings,
    icons_config: &IconsConfig,
    catalog_requests: &mut BTreeMap<String, VariantRequests>,
    material_requests: &mut BTreeMap<String, VariantRequests>,
) {
    match val {
        serde_json::Value::Array(items) => {
            for item in items {
                scan_json_icon_fields(
                    item,
                    token_settings,
                    icons_config,
                    catalog_requests,
                    material_requests,
                );
            }
        }
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                if matches!(
                    k.as_str(),
                    "icon"
                        | "iconName"
                        | "icon_name"
                        | "systemImage"
                        | "leadingIcon"
                        | "trailingIcon"
                ) {
                    if let Some(s) = v.as_str() {
                        record_icon_name_usage(
                            s,
                            &[0],
                            None,
                            token_settings,
                            icons_config,
                            catalog_requests,
                            material_requests,
                        );
                    }
                }
                scan_json_icon_fields(
                    v,
                    token_settings,
                    icons_config,
                    catalog_requests,
                    material_requests,
                );
            }
        }
        _ => {}
    }
}

fn record_icon_name_usage(
    raw: &str,
    weights: &[i32],
    explicit_fill: Option<(bool, bool)>,
    token_settings: &TokenIconSettings,
    icons_config: &IconsConfig,
    catalog_requests: &mut BTreeMap<String, VariantRequests>,
    material_requests: &mut BTreeMap<String, VariantRequests>,
) {
    let stripped = icons::semantic_key(raw);
    if stripped.is_empty() || stripped.starts_with(icons::SF_PREFIX) {
        return;
    }
    let effective = if stripped != raw {
        token_settings.sys_icons.get(stripped).map(String::as_str).unwrap_or(stripped)
    } else {
        stripped
    };
    if icons_config.has_custom_icon(effective) {
        return;
    }
    if let Some(mat_bare) = effective.strip_prefix(icons::MATERIAL_PREFIX) {
        let mat_bare = mat_bare.trim();
        if is_material_symbol(mat_bare) {
            let implies_outline = icons::table().find(mat_bare).is_some_and(|m| m.implies_outline);
            let (out, fill) = explicit_fill.unwrap_or((implies_outline, !implies_outline));
            let entry = material_requests.entry(mat_bare.to_string()).or_default();
            for &w in weights {
                entry.add(w, out, fill);
            }
        }
        return;
    }
    if let Some(cat_match) = icons::find_identifier(effective) {
        let (out, fill) =
            explicit_fill.unwrap_or((cat_match.implies_outline, !cat_match.implies_outline));
        let entry = catalog_requests.entry(cat_match.name.to_string()).or_default();
        for &w in weights {
            entry.add(w, out, fill);
        }
        return;
    }
    let snake = icons::pascal_to_snake(effective);
    if is_material_symbol(&snake) {
        let (out, fill) = explicit_fill.unwrap_or((false, true));
        let entry = material_requests.entry(snake).or_default();
        for &w in weights {
            entry.add(w, out, fill);
        }
    }
}

/// Builds the compact immutable JSON fallback (`/ _aether/icons/icons.<hash>.json`)
/// consumed by the web client on SPA navigations and dynamic `icons.material.include`
/// state updates.
fn build_web_icon_bundle_json(bundle: &IconBundle, bundle_hash: &str) -> String {
    let mut glyphs_map = serde_json::Map::new();
    for g in bundle.glyphs().iter() {
        // Skip overrides that explicitly exclude Web (`platforms` non-empty and missing
        // `Platform::Web`).
        if !g.platforms().is_empty() && !g.platforms().iter().any(|p| p == Platform::Web) {
            continue;
        }
        let name = g.name().to_str().unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let fill_tag = match g.fill() {
            IconFill::Outline => "o",
            IconFill::Filled => "f",
            IconFill::Unspecified | _ => "*",
        };
        let key = if g.weight() > 0 {
            format!("{name}|{fill_tag}|{}", g.weight())
        } else if fill_tag != "*" {
            format!("{name}|{fill_tag}")
        } else {
            name.to_string()
        };

        let mut paths_arr = Vec::with_capacity(g.paths().len());
        for p in g.paths().iter() {
            let mut po = serde_json::Map::new();
            po.insert("d".to_string(), serde_json::json!(p.d().to_str().unwrap_or("")));
            if p.even_odd() {
                po.insert("eo".to_string(), serde_json::json!(true));
            }
            if p.argb() != 0 {
                po.insert("c".to_string(), serde_json::json!(format_argb_css_hex(p.argb())));
            }
            if p.opacity() > 0.0 && (p.opacity() - 1.0).abs() > 1e-4 {
                po.insert(
                    "o".to_string(),
                    serde_json::json!(((p.opacity() as f64) * 1000.0).round() / 1000.0),
                );
            }
            paths_arr.push(serde_json::Value::Object(po));
        }

        let mut go = serde_json::Map::new();
        let vb = g.view_box().to_str().unwrap_or("");
        if !vb.is_empty() && vb != "0 0 24 24" {
            go.insert("vb".to_string(), serde_json::json!(vb));
        }
        if g.mirror_rtl() {
            go.insert("rtl".to_string(), serde_json::json!(true));
        }
        go.insert("paths".to_string(), serde_json::Value::Array(paths_arr));
        glyphs_map.insert(key, serde_json::Value::Object(go));
    }

    serde_json::to_string(&serde_json::json!({
        "hash": bundle_hash,
        "glyphs": glyphs_map,
    }))
    .unwrap_or_else(|_| "{}".to_string())
}

fn format_argb_css_hex(argb: u32) -> String {
    let a = (argb >> 24) & 0xFF;
    let r = (argb >> 16) & 0xFF;
    let g = (argb >> 8) & 0xFF;
    let b = argb & 0xFF;
    if a == 0xFF || a == 0 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}

pub(super) fn load_icon_cache(dist_path: &Path) -> PersistedIconCache {
    let path = dist_path.join(ICON_CACHE_FILE);
    let Ok(text) = fs::read_to_string(path) else {
        return PersistedIconCache { schema: ICON_CACHE_SCHEMA, ..Default::default() };
    };
    match serde_json::from_str::<PersistedIconCache>(&text) {
        Ok(c) if c.schema == ICON_CACHE_SCHEMA => c,
        _ => PersistedIconCache { schema: ICON_CACHE_SCHEMA, ..Default::default() },
    }
}

pub(super) fn save_icon_cache(dist_path: &Path, cache: &PersistedIconCache) {
    let path = dist_path.join(ICON_CACHE_FILE);
    if let Ok(json) = serde_json::to_string(cache) {
        let _ = fs::write(path, json);
    }
}
