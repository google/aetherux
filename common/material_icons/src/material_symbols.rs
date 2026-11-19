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

//! Material Symbols variable-font instancing (`Outlined`, `Rounded`, `Sharp`)
//! across `FILL` (`0` / `1`), `wght` (`100`..`700`), `GRAD` (`-25`..`200`), and
//! `opsz` (`24`), plus symbol validation and edit-distance suggestions (`AE1102`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use aether_common::icons;
use aether_common::icons_config::snap_icon_weight;
use kurbo::{Affine, BezPath, PathEl};
use skrifa::instance::Size;
use skrifa::outline::{pen::PathStyle, DrawSettings};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, MetadataProvider};
use sleipnir::iconid::IconIdentifier;
use sleipnir::pens::SvgPathPen;

use crate::catalog_tables::compact_path;

const OUTLINED_REL: &str =
    "third_party/googlefonts/api/apache/materialsymbolsoutlined/MaterialSymbolsOutlined[FILL,GRAD,opsz,wght].ttf";
const ROUNDED_REL: &str =
    "third_party/googlefonts/api/apache/materialsymbolsrounded/MaterialSymbolsRounded[FILL,GRAD,opsz,wght].ttf";
const SHARP_REL: &str =
    "third_party/googlefonts/api/apache/materialsymbolssharp/MaterialSymbolsSharp[FILL,GRAD,opsz,wght].ttf";

const OUTLINED_FILENAME: &str = "MaterialSymbolsOutlined[FILL,GRAD,opsz,wght].ttf";
const ROUNDED_FILENAME: &str = "MaterialSymbolsRounded[FILL,GRAD,opsz,wght].ttf";
const SHARP_FILENAME: &str = "MaterialSymbolsSharp[FILL,GRAD,opsz,wght].ttf";

/// Corner style family of Material Symbols (`icon-style.family` design token).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaterialSymbolsFamily {
    #[default]
    Outlined,
    Rounded,
    Sharp
}

impl MaterialSymbolsFamily {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Outlined => "outlined",
            Self::Rounded => "rounded",
            Self::Sharp => "sharp"
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rounded" | "round" => Self::Rounded,
            "sharp" => Self::Sharp,
            _ => Self::Outlined
        }
    }

    fn env_var(self) -> &'static str {
        match self {
            Self::Outlined => "AETHER_MATERIAL_SYMBOLS_OUTLINED_TTF",
            Self::Rounded => "AETHER_MATERIAL_SYMBOLS_ROUNDED_TTF",
            Self::Sharp => "AETHER_MATERIAL_SYMBOLS_SHARP_TTF"
        }
    }

    fn rel_path(self) -> &'static str {
        match self {
            Self::Outlined => OUTLINED_REL,
            Self::Rounded => ROUNDED_REL,
            Self::Sharp => SHARP_REL
        }
    }

    fn file_name(self) -> &'static str {
        match self {
            Self::Outlined => OUTLINED_FILENAME,
            Self::Rounded => ROUNDED_FILENAME,
            Self::Sharp => SHARP_FILENAME
        }
    }
}

fn locate_family_font(family: MaterialSymbolsFamily) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(family.env_var()).map(PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(dir) = std::env::var_os("AETHER_MATERIAL_SYMBOLS_DIR").map(PathBuf::from) {
        let candidate = dir.join(family.file_name());
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let rel = family.rel_path();
    let in_dir = |dir: &Path| -> Option<PathBuf> {
        let direct = dir.join(rel);
        if direct.is_file() {
            return Some(direct);
        }
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path().join(rel)).find(|p| p.is_file())
    };
    if let (Ok(srcdir), Ok(ws)) = (std::env::var("TEST_SRCDIR"), std::env::var("TEST_WORKSPACE")) {
        if let Some(p) = in_dir(&Path::new(&srcdir).join(ws)) {
            return Some(p);
        }
    }
    if let Ok(runfiles) = std::env::var("RUNFILES_DIR") {
        if let Some(p) = in_dir(Path::new(&runfiles)) {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut runfiles = exe.as_os_str().to_os_string();
        runfiles.push(".runfiles");
        if let Some(p) = in_dir(Path::new(&runfiles)) {
            return Some(p);
        }
        if let Some(p) = exe.ancestors().map(|a| a.join(rel)).find(|p| p.is_file()) {
            return Some(p);
        }
    }
    let cwd = std::env::current_dir().ok()?;
    cwd.ancestors().map(|a| a.join(rel)).find(|p| p.is_file())
}

fn family_font_bytes(family: MaterialSymbolsFamily) -> Option<&'static [u8]> {
    static OUTLINED: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static ROUNDED: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static SHARP: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let slot = match family {
        MaterialSymbolsFamily::Outlined => &OUTLINED,
        MaterialSymbolsFamily::Rounded => &ROUNDED,
        MaterialSymbolsFamily::Sharp => &SHARP
    };
    slot.get_or_init(|| locate_family_font(family).and_then(|p| std::fs::read(p).ok())).as_deref()
}

struct SymbolIndex {
    set: HashSet<String>,
    sorted: Vec<String>
}

fn symbol_index() -> &'static SymbolIndex {
    static INDEX: OnceLock<SymbolIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut set: HashSet<String> = if let Some(bytes) =
            family_font_bytes(MaterialSymbolsFamily::Outlined)
        {
            crate::read_ligature_names(bytes).map(|m| m.into_keys().collect()).unwrap_or_default()
        } else {
            HashSet::new()
        };
        // Merge classic Material Icons names so offline checkouts without the variable font
        // (and legacy aliases like `favorite_border`) remain recognized.
        for name in crate::classic_material_icon_names() {
            set.insert(name.clone());
        }
        let mut sorted: Vec<String> = set.iter().cloned().collect();
        sorted.sort();
        SymbolIndex { set, sorted }
    })
}

/// Whether `name` (`snake_case`, e.g. `trending_up` or `rocket_launch`) exists in
/// Material Symbols (or the fallback Material Icons font).
pub fn is_material_symbol(name: &str) -> bool {
    let bare = name.trim().strip_prefix(icons::MATERIAL_PREFIX).unwrap_or(name.trim());
    symbol_index().set.contains(bare)
}

/// Total number of Material Symbol names indexed.
pub fn material_symbol_count() -> usize {
    symbol_index().sorted.len()
}

/// Suggests the closest valid Material Symbol name for a misspelled identifier
/// (`rocket_lanch` -> `Some("rocket_launch")`), within edit distance `<= 3`.
pub fn suggest_material_symbol(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim().strip_prefix(icons::MATERIAL_PREFIX).unwrap_or(raw.trim());
    if trimmed.is_empty() || !trimmed.is_ascii() {
        return None;
    }
    let query = icons::pascal_to_snake(trimmed);
    let idx = symbol_index();
    if let Some(exact) = idx.sorted.binary_search(&query).ok() {
        return Some(idx.sorted[exact].as_str());
    }
    let max_dist = if query.len() <= 4 { 2 } else { 3 };
    let q_first = query.chars().next();
    let mut best: Option<(usize, bool, usize, &'static str)> = None;

    for cand in &idx.sorted {
        let len_diff = cand.len().abs_diff(query.len());
        if len_diff > max_dist {
            continue;
        }
        let Some(dist) = bounded_osa_distance(&query, cand, max_dist) else {
            continue;
        };
        let same_first = cand.chars().next() == q_first;
        let replace = match best {
            None => true,
            Some((b_dist, b_first, b_len_diff, _)) => {
                (dist, !same_first, len_diff) < (b_dist, !b_first, b_len_diff)
            }
        };
        if replace {
            best = Some((dist, same_first, len_diff, cand.as_str()));
        }
    }
    best.map(|(_, _, _, s)| s)
}

/// Optimal String Alignment distance (insert, delete, substitute, or adjacent transposition),
/// returning `None` when distance exceeds `max_dist`.
fn bounded_osa_distance(a: &str, b: &str, max_dist: usize) -> Option<usize> {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    let m = a_bytes.len();
    let n = b_bytes.len();
    if m.abs_diff(n) > max_dist {
        return None;
    }
    let mut prev2 = vec![0usize; n + 1];
    let mut prev = (0..=n).collect::<Vec<usize>>();
    let mut curr = vec![0usize; n + 1];

    for i in 1..=m {
        curr[0] = i;
        let mut row_min = curr[0];
        for j in 1..=n {
            let cost = usize::from(a_bytes[i - 1] != b_bytes[j - 1]);
            let mut val = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1
                && j > 1
                && a_bytes[i - 1] == b_bytes[j - 2]
                && a_bytes[i - 2] == b_bytes[j - 1]
            {
                val = val.min(prev2[j - 2] + 1);
            }
            curr[j] = val;
            row_min = row_min.min(val);
        }
        if row_min > max_dist {
            return None;
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut curr);
    }
    (prev[n] <= max_dist).then_some(prev[n])
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    name: String,
    family: MaterialSymbolsFamily,
    filled: bool,
    weight: i32,
    grade: i32
}

/// Draws a Material Symbol at `{family, filled, weight, grade, opsz=24}` into a
/// compact `0 0 24 24` SVG path string (`M...Z`).
///
/// If `name` is an outline-only alias (e.g. `favorite_border`) not present in the
/// Material Symbols variable font (where outline vs. filled is controlled by the
/// `FILL` axis on `favorite`), automatically maps catalog outline aliases to their
/// base Material name with `FILL=0`.
pub fn draw_material_symbol_path(
    name: &str,
    family: MaterialSymbolsFamily,
    filled: bool,
    weight: i32,
    grade: i32,
) -> Result<String, String> {
    let raw = name.trim().strip_prefix(icons::MATERIAL_PREFIX).unwrap_or(name.trim());
    if raw.is_empty() {
        return Err("Material icon name must not be empty".to_string());
    }
    let eff_weight = if weight <= 0 { 400 } else { snap_icon_weight(weight) };
    let eff_grade = grade.clamp(-25, 200);

    // Map legacy `_border` / `_outline` catalog aliases (such as `favorite_border` -> `favorite`
    // with `filled = false`) when instancing from the Material Symbols variable font.
    let (target_name, eff_filled) = match icons::table().find(raw) {
        Some(m) if m.implies_outline && raw != m.entry.material => {
            (m.entry.material.as_str(), false)
        }
        _ => (raw, filled)
    };

    static CACHE: OnceLock<Mutex<HashMap<CacheKey, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = CacheKey {
        name: target_name.to_string(),
        family,
        filled: eff_filled,
        weight: eff_weight,
        grade: eff_grade
    };
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return Ok(hit.clone());
        }
    }

    let drawn = if let Some(ttf) =
        family_font_bytes(family).or_else(|| family_font_bytes(MaterialSymbolsFamily::Outlined))
    {
        draw_from_variable_font(ttf, target_name, eff_filled, eff_weight, eff_grade).or_else(
            |e| {
                // Fallback for legacy Material Icons names retired from Material Symbols
                // (drawn from MaterialIcons-Extended.ttf when present).
                crate::material_svg_path(raw).map(compact_path).ok_or(e)
            },
        )?
    } else {
        crate::material_svg_path(raw)
            .map(compact_path)
            .ok_or_else(|| format!("Material Symbols font is unavailable and `{raw}` is unknown"))?
    };

    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, drawn.clone());
    }
    Ok(drawn)
}

fn draw_from_variable_font(
    ttf: &[u8],
    name: &str,
    filled: bool,
    weight: i32,
    grade: i32,
) -> Result<String, String> {
    let font =
        FontRef::new(ttf).map_err(|e| format!("failed to parse Material Symbols font: {e}"))?;
    let fill_val = if filled { 1.0f32 } else { 0.0f32 };
    let loc = font.axes().location([
        ("FILL", fill_val),
        ("wght", weight as f32),
        ("GRAD", grade as f32),
        ("opsz", 24.0f32)
    ]);
    let ident = IconIdentifier::Name(name.into());
    let gid = ident.resolve(&font, &loc).map_err(|_| {
        let hint = suggest_material_symbol(name)
            .filter(|s| *s != name)
            .map(|s| format!(" (did you mean `{s}`?)"))
            .unwrap_or_default();
        format!("unknown Material Symbol `{name}`{hint}")
    })?;
    let upem = font.head().map_err(|e| format!("failed to read `head` table: {e}"))?.units_per_em();
    let outline = font
        .outline_glyphs()
        .get(gid)
        .ok_or_else(|| format!("Material Symbol `{name}` has no vector outline"))?;

    let scale = 24.0 / f64::from(upem);
    let mut pen = SvgPathPen::new_with_transform(Affine::new([scale, 0.0, 0.0, -scale, 0.0, 24.0]));
    outline
        .draw(
            DrawSettings::unhinted(Size::unscaled(), &loc).with_path_style(PathStyle::HarfBuzz),
            &mut pen,
        )
        .map_err(|e| format!("failed to draw Material Symbol `{name}`: {e}"))?;

    let raw_d = bezpath_to_svg_d(&pen.into_inner());
    let compacted = compact_path(&raw_d);
    if compacted.is_empty() {
        return Err(format!("Material Symbol `{name}` produced an empty outline"));
    }
    Ok(compacted)
}

fn bezpath_to_svg_d(path: &BezPath) -> String {
    let mut out = String::new();
    let mut sub: Vec<PathEl> = Vec::new();
    let flush_subpath = |sub: &mut Vec<PathEl>, out: &mut String| {
        if sub.is_empty() {
            return;
        }
        // Filter out collapsed `gvar` phantom contours (interpolation masters that collapse unused
        // cutouts to a single point or collinear 1D seam with zero filled area).
        let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut visit = |p: kurbo::Point| {
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
            min_y = min_y.min(p.y);
            max_y = max_y.max(p.y);
        };
        for el in sub.iter() {
            match *el {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => visit(p),
                PathEl::QuadTo(c, p) => {
                    visit(c);
                    visit(p);
                }
                PathEl::CurveTo(c1, c2, p) => {
                    visit(c1);
                    visit(c2);
                    visit(p);
                }
                PathEl::ClosePath => {}
            }
        }
        if (max_x - min_x) < 1e-3 || (max_y - min_y) < 1e-3 {
            sub.clear();
            return;
        }
        let mut curr = kurbo::Point::ZERO;
        let near = |a: kurbo::Point, b: kurbo::Point| -> bool {
            (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4
        };
        for el in sub.drain(..) {
            match el {
                PathEl::MoveTo(p) => {
                    curr = p;
                    out.push_str(&format!("M{} {}", p.x, p.y));
                }
                PathEl::LineTo(p) => {
                    if near(curr, p) {
                        continue;
                    }
                    curr = p;
                    out.push_str(&format!("L{} {}", p.x, p.y));
                }
                PathEl::QuadTo(c, p) => {
                    if near(curr, c) && near(curr, p) {
                        continue;
                    }
                    curr = p;
                    out.push_str(&format!("Q{} {} {} {}", c.x, c.y, p.x, p.y));
                }
                PathEl::CurveTo(c1, c2, p) => {
                    if near(curr, c1) && near(curr, c2) && near(curr, p) {
                        continue;
                    }
                    curr = p;
                    out.push_str(&format!("C{} {} {} {} {} {}", c1.x, c1.y, c2.x, c2.y, p.x, p.y));
                }
                PathEl::ClosePath => out.push('Z')
            }
        }
    };

    for el in path.elements() {
        if matches!(el, PathEl::MoveTo(_)) {
            flush_subpath(&mut sub, &mut out);
        }
        sub.push(*el);
    }
    flush_subpath(&mut sub, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instances_material_symbols_across_families_fills_and_weights() {
        assert!(material_symbol_count() > 2500, "count={}", material_symbol_count());
        assert!(is_material_symbol("rocket_launch"));
        assert!(is_material_symbol("trending_up"));
        assert!(is_material_symbol("material:rocket_launch"));
        assert!(!is_material_symbol("rocket_lanch"));

        for family in [
            MaterialSymbolsFamily::Outlined,
            MaterialSymbolsFamily::Rounded,
            MaterialSymbolsFamily::Sharp
        ] {
            assert!(
                family_font_bytes(family).is_some(),
                "Material Symbols font bytes missing for {family:?}"
            );
            for icon in ["home", "trending_up", "arrow_back", "rocket_launch", "folder"] {
                let outline_400 =
                    draw_material_symbol_path(icon, family, false, 400, 0).expect(icon);
                let filled_400 = draw_material_symbol_path(icon, family, true, 400, 0).expect(icon);
                assert!(outline_400.starts_with('M') && outline_400.ends_with('Z'));
                assert!(filled_400.starts_with('M') && filled_400.ends_with('Z'));
                // Verify coordinates stay within the 24x24 viewBox (with minor overshoot margin).
                for num in outline_400
                    .split(|c: char| c.is_ascii_alphabetic() || c == ' ')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.parse::<f32>().expect("coord"))
                {
                    assert!(
                        (-1.0..=25.0).contains(&num),
                        "{family:?} {icon}: coord {num} outside 24x24 in {outline_400}"
                    );
                }
            }
        }

        // Verify FILL=0 vs FILL=1, wght=400 vs wght=700, Outlined vs Rounded, and Outlined vs
        // Sharp produce distinct outlines, with collapsed gvar phantom contours stripped.
        let home_out =
            draw_material_symbol_path("home", MaterialSymbolsFamily::Outlined, false, 400, 0)
                .unwrap();
        let home_fill =
            draw_material_symbol_path("home", MaterialSymbolsFamily::Outlined, true, 400, 0)
                .unwrap();
        let home_bold =
            draw_material_symbol_path("home", MaterialSymbolsFamily::Outlined, false, 700, 0)
                .unwrap();
        let home_rounded =
            draw_material_symbol_path("home", MaterialSymbolsFamily::Rounded, false, 400, 0)
                .unwrap();
        assert!(!home_out.contains("M12 12.25"), "collapsed gvar contour remained in {home_out}");
        assert_ne!(home_out, home_fill, "FILL=0 and FILL=1 must differ on `home`");
        assert_ne!(home_out, home_bold, "wght=400 and wght=700 must differ on `home`");
        assert_ne!(home_out, home_rounded, "Outlined and Rounded families must differ on `home`");

        let folder_out =
            draw_material_symbol_path("folder", MaterialSymbolsFamily::Outlined, false, 400, 0)
                .unwrap();
        let folder_sharp =
            draw_material_symbol_path("folder", MaterialSymbolsFamily::Sharp, false, 400, 0)
                .unwrap();
        assert_ne!(folder_out, folder_sharp, "Outlined and Sharp families must differ on `folder`");
    }

    #[test]
    fn suggests_close_matches_for_misspelled_material_symbols() {
        assert_eq!(suggest_material_symbol("rocket_lanch"), Some("rocket_launch"));
        assert_eq!(suggest_material_symbol("material:trendng_up"), Some("trending_up"));
        assert_eq!(suggest_material_symbol("ArrowBck"), Some("arrow_back"));
        assert_eq!(suggest_material_symbol("zzzz_completely_unrelated_symbol_name"), None);
    }
}
