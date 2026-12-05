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

//! Every Material icon, read at runtime from the Material Icons font itself (Apache 2.0; the font
//! Flutter's `Icons.*` draw from). Each icon is a ligature of its name, so the name ->
//! glyph table comes from the font's GSUB ligatures: no hand-maintained list, and every
//! name the font draws is known.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub mod catalog_tables;
pub mod custom_svg;
pub mod material_symbols;

pub use custom_svg::{normalize_custom_svg, NormalizedSvgGlyph, NormalizedSvgPath};
pub use material_symbols::{
    draw_material_symbol_path, is_material_symbol, material_symbol_count, suggest_material_symbol,
    MaterialSymbolsFamily,
};

/// The font's path relative to the repository root (the `data` dependency, //fonts).
const MATERIAL_ICONS_REL: &str = "fonts/MaterialIcons-Extended.ttf";

/// The Material Icons font, read once at runtime: `AETHER_MATERIAL_ICONS_TTF` if set, else the
/// `data` dependency in runfiles, else an ancestor of the executable or working directory (a
/// workspace checkout). `None` when the font is not available (no icon names are then known,
/// and icons draw nothing), so builds without it still work.
fn material_icons_ttf() -> Option<&'static [u8]> {
    static TTF: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    TTF.get_or_init(|| locate_font().and_then(|p| std::fs::read(p).ok())).as_deref()
}

fn locate_font() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("AETHER_MATERIAL_ICONS_TTF").map(std::path::PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    find_font_file(MATERIAL_ICONS_REL)
}

/// The file at `rel` (relative to the repository root) in the Bazel runfiles, or under an
/// ancestor of the executable or working directory (a checkout).
pub(crate) fn find_font_file(rel: &str) -> Option<std::path::PathBuf> {
    use std::path::{Path, PathBuf};
    let in_dir = |dir: &Path| -> Option<PathBuf> {
        let direct = dir.join(rel);
        if direct.is_file() {
            return Some(direct);
        }
        // A runfiles tree holds one directory per workspace, with the repository's files
        // where the runfiles manifest says.
        std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|e| e.path().join(rel))
            .find(|p| p.is_file())
            .or_else(|| runfiles_manifest_file(dir, rel))
    };
    if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
        let srcdir = Path::new(&srcdir);
        if let Ok(ws) = std::env::var("TEST_WORKSPACE") {
            if let Some(p) = in_dir(&srcdir.join(&ws)) {
                return Some(p);
            }
            // The project's directory in the workspace (this file's path from the workspace
            // root, less its path in the project), for a runfiles tree without a manifest.
            if let Some(project) = file!().strip_suffix("common/material_icons/src/lib.rs") {
                let p = srcdir.join(&ws).join(project).join(rel);
                if !project.is_empty() && p.is_file() {
                    return Some(p);
                }
            }
        }
        if let Some(p) = in_dir(srcdir) {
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

/// The runfile ending in `rel`, from the runfiles manifest in `runfiles`.
fn runfiles_manifest_file(runfiles: &std::path::Path, rel: &str) -> Option<std::path::PathBuf> {
    let manifest = std::fs::read_to_string(runfiles.join("MANIFEST")).ok()?;
    let slashed = format!("/{rel}");
    manifest.lines().find_map(|line| {
        let (key, target) = line.split_once(' ').unwrap_or((line, ""));
        if key != rel && !key.ends_with(&slashed) {
            return None;
        }
        let in_tree = runfiles.join(key);
        Some(if in_tree.is_file() { in_tree } else { std::path::PathBuf::from(target) })
    })
}

/// Characters icon names are spelled with.
const NAME_CHARS: &str = "abcdefghijklmnopqrstuvwxyz0123456789_";

/// `icon name -> glyph id`.
fn glyphs() -> &'static HashMap<String, u16> {
    static MAP: OnceLock<HashMap<String, u16>> = OnceLock::new();
    MAP.get_or_init(|| material_icons_ttf().and_then(read_ligature_names).unwrap_or_default())
}

/// Reads `name -> glyph id` from the ligature lookups of an icon font whose ligatures
/// spell icon names.
pub fn read_ligature_names(ttf: &[u8]) -> Option<HashMap<String, u16>> {
    use ttf_parser::gsub::SubstitutionSubtable;
    let face = ttf_parser::Face::parse(ttf, 0).ok()?;
    let char_of: HashMap<u16, char> =
        NAME_CHARS.chars().filter_map(|c| Some((face.glyph_index(c)?.0, c))).collect();
    let gsub = face.tables().gsub?;
    let mut names = HashMap::new();
    for lookup in gsub.lookups {
        for sub in lookup.subtables.into_iter::<SubstitutionSubtable>() {
            let SubstitutionSubtable::Ligature(lig_sub) = sub else { continue };
            for (&first_gid, &first) in &char_of {
                let Some(idx) = lig_sub.coverage.get(ttf_parser::GlyphId(first_gid)) else {
                    continue;
                };
                let Some(set) = lig_sub.ligature_sets.get(idx) else { continue };
                for lig in set {
                    let mut name = String::from(first);
                    let spelled = lig.components.into_iter().all(|g| match char_of.get(&g.0) {
                        Some(&c) => {
                            name.push(c);
                            true
                        }
                        None => false,
                    });
                    if spelled {
                        names.entry(name).or_insert(lig.glyph.0);
                    }
                }
            }
        }
    }
    Some(names)
}

/// Whether `name` (snake_case, e.g. `touch_app`) is a Material icon.
pub fn is_material_icon(name: &str) -> bool {
    glyphs().contains_key(name)
}

/// Number of Material icon names.
pub fn material_icon_count() -> usize {
    glyphs().len()
}

pub(crate) fn classic_material_icon_names() -> impl Iterator<Item = &'static String> {
    glyphs().keys()
}

/// Converts a glyph outline to SVG path data in a 24x24 box (y down).
struct SvgPathBuilder {
    d: String,
    scale: f32,
    baseline: f32,
}

impl SvgPathBuilder {
    fn pt(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.scale, (self.baseline - y) * self.scale)
    }
}

impl ttf_parser::OutlineBuilder for SvgPathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.pt(x, y);
        self.d.push_str(&format!("M{x} {y}"));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.pt(x, y);
        self.d.push_str(&format!("L{x} {y}"));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1, y1) = self.pt(x1, y1);
        let (x, y) = self.pt(x, y);
        self.d.push_str(&format!("Q{x1} {y1} {x} {y}"));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x1, y1) = self.pt(x1, y1);
        let (x2, y2) = self.pt(x2, y2);
        let (x, y) = self.pt(x, y);
        self.d.push_str(&format!("C{x1} {y1} {x2} {y2} {x} {y}"));
    }
    fn close(&mut self) {
        self.d.push('Z');
    }
}

fn glyph_svg_path(gid: u16) -> Option<String> {
    let face = ttf_parser::Face::parse(material_icons_ttf()?, 0).ok()?;
    // Material Icons sit on the em square with the baseline at its bottom, so the em maps
    // onto the 24x24 icon box.
    let upm = f32::from(face.units_per_em());
    let mut b = SvgPathBuilder { d: String::new(), scale: 24.0 / upm, baseline: upm };
    face.outline_glyph(ttf_parser::GlyphId(gid), &mut b)?;
    (!b.d.is_empty()).then_some(b.d)
}

/// The 24x24 SVG `d` path of a Material icon, or `None` for an unknown name.
pub fn material_svg_path(name: &str) -> Option<&'static str> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<&'static str>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache.lock().ok()?.get(name) {
        return *hit;
    }
    let path = glyphs()
        .get(name)
        .and_then(|&gid| glyph_svg_path(gid))
        .map(|d| &*Box::leak(d.into_boxed_str()));
    cache.lock().ok()?.insert(name.to_string(), path);
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_full_material_set_from_the_font() {
        assert!(material_icon_count() > 2000, "{}", material_icon_count());
        for name in ["videocam", "touch_app", "pan_tool", "devices", "list", "check_box", "10k"] {
            assert!(is_material_icon(name), "{name}");
            let d = material_svg_path(name).unwrap_or_else(|| panic!("{name} should draw"));
            assert!(d.starts_with('M') && d.contains('Z'), "{name}: {d}");
        }
        assert!(!is_material_icon("not_a_material_icon"));
        assert!(!is_material_icon("chec"), "a prefix of a name is not a name");
        assert!(material_svg_path("not_a_material_icon").is_none());
        assert_ne!(material_svg_path("check_box"), material_svg_path("check_box_outline_blank"));
    }

    #[test]
    fn outlines_stay_inside_the_24dp_box() {
        let d = material_svg_path("home").expect("home");
        for n in d
            .split(|c: char| c.is_ascii_alphabetic() || c == ' ')
            .filter(|s| !s.is_empty())
            .map(|s| s.parse::<f32>().expect("number"))
        {
            assert!((-0.5..=24.5).contains(&n), "{n} outside the icon box in {d}");
        }
    }
}
