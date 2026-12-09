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

// compilers/md/src/compiler.rs
// Pure Protobuf Markdown-to-UIScreen Compiler and Docs Generator for AetherUX.
// Lowers CommonMark/GFM AST events directly into cross-platform Aether component trees
// with zero `html_passthrough` and zero `html_source`.

use std::borrow::Cow;
use std::collections::HashMap;

use layout_rust_proto::{
    BorderRadiusInfoMut, BorderSideMut, BorderStyle, ComponentVariant,
    EdgeInsetsMut, FontStyle, LayoutDirection, ListMarkerStyle, LoadingStrategy, NodeType,
    SemanticTag, TableHeaderScope, TargetContext, TextDecoration, UINode, UINodeMut, UIScreen,
};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::doc_shell::{
    create_semantic_node, dp, init_button_base, init_copy_icon_button, init_node,
    init_semantic_node, init_semantic_text_node, init_text_node, push_state_eq_binding,
    push_state_ternary_style_override, push_tap_navigate, push_tap_scroll_into_view,
    push_tap_set_string_state, with_prefixed_id, with_prefixed_id2,
};
#[cfg(test)]
use aether_common::constants::{CLASS_BADGE, CLASS_BUTTON, CLASS_INPUT, CLASS_STACK, ID_ROOT};
use aether_common::constants::{CLASS_BOX, CLASS_DOC_TABS, CLASS_SEGMENT, CLASS_TABPANEL};
use aether_common::{AetherDiagnostic, DiagnosticSink, LineIndex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeadingInfo {
    pub level: u8,
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DocItemManifest {
    pub file: String,
    pub slug: String,
    pub route: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub headings: Vec<HeadingInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DocCategoryManifest {
    pub category: String,
    pub items: Vec<DocItemManifest>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SearchIndexItem {
    pub route: String,
    pub title: String,
    pub category: String,
    pub description: String,
    pub keywords: String,
    #[serde(default)]
    pub parent_title: String,
    #[serde(default)]
    pub is_section: bool,
    /// The title as a search result shows it, section marker and all.
    #[serde(default)]
    pub display_title: String,
    /// The breadcrumb a search result shows beneath the title.
    #[serde(default)]
    pub display_category: String,
}

impl SearchIndexItem {
    /// Fills in the display strings from the raw fields.
    pub fn with_display_fields(mut self) -> Self {
        self.display_title =
            if self.is_section { format!("§ {}", self.title) } else { self.title.clone() };
        self.display_category = if self.is_section && !self.parent_title.is_empty() {
            format!("{} > {}", self.category, self.parent_title)
        } else {
            self.category.clone()
        };
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DocsManifest {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub mount_route: String,
    #[serde(default)]
    pub home_route: String,
    #[serde(default)]
    pub product_name: String,
    #[serde(default)]
    pub docs_label: String,
    #[serde(default)]
    pub docs_title: String,
    #[serde(default)]
    pub logo_light: String,
    #[serde(default)]
    pub logo_dark: String,
    #[serde(default)]
    pub logo_width: f32,
    #[serde(default)]
    pub logo_height: f32,
    #[serde(default)]
    pub exit_label: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub categories: Vec<DocCategoryManifest>,
    #[serde(default)]
    pub search_index: Vec<SearchIndexItem>,
}

/// Copies the top-level `"app_icon"` (or deprecated `"icon"`) or `"logo"` configuration from
/// `aether_app_config.json` into any `markdown_mounts` entry that does not already define its own
/// `"icon"` or `"logo"`.
pub fn apply_default_logo_to_mounts(mounts: &mut [Value], default_logo: Option<&Value>) {
    let Some(logo) = default_logo.filter(|v| !v.is_null()) else {
        return;
    };
    for mount in mounts {
        if let Some(obj) = mount.as_object_mut() {
            if !obj.contains_key("icon") && !obj.contains_key("logo") {
                obj.insert("logo".to_string(), logo.clone());
            }
        }
    }
}

/// Parses an `"icon"` or `"logo"` field from a markdown mount JSON object.
/// Supports either `"/path/to/icon.svg"` or
/// `{ "light": "...", "dark": "...", "width": 24, "height": 24 }`.
pub(crate) fn parse_mount_logo(mount: &Value) -> Option<(String, String, f32, f32)> {
    let logo_val = mount.get("icon").or_else(|| mount.get("logo"))?;
    if let Some(s) = logo_val.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return None;
        }
        return Some((trimmed.to_string(), String::new(), 24.0, 24.0));
    }
    if let Some(obj) = logo_val.as_object() {
        let light = obj
            .get("light")
            .or_else(|| obj.get("src"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let dark =
            obj.get("dark").and_then(|v| v.as_str()).map(str::trim).unwrap_or("").to_string();
        if light.is_empty() && dark.is_empty() {
            return None;
        }
        let height = obj
            .get("height")
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .filter(|&h| h > 0.0)
            .unwrap_or(24.0);
        let width = obj
            .get("width")
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .filter(|&w| w > 0.0)
            .unwrap_or(height);
        return Some((light, dark, width, height));
    }
    None
}

/// Catch-all category for `.md` files present in the mount but absent from the
/// configured navigation.
pub const ADDITIONAL_RESOURCES_CATEGORY: &str = "Additional Resources";

/// Marker `extract_markdown_tab_blocks` substitutes for a `=== "Tab"` group so
/// the block survives CommonMark parsing as a single paragraph, to be swapped
/// back for the real tab component in the lowering walk.
///
/// It leads with U+0001 (START OF HEADING) precisely because no author can type
/// it: an in-band sentinel made of ordinary letters means any document that
/// happens to begin a paragraph with `AE_TAB_GROUP_BLOCK_0` gets a tab group
/// spliced into it, and a document *about* this compiler would.
const TAB_GROUP_SENTINEL_PREFIX: &str = "\u{1}AE_TAB_GROUP_BLOCK_";

/// The deepest container nesting this compiler will lower.
///
/// Markdown makes unbounded nesting a one-character-per-level exercise
/// (`>>>>>…`, or indented lists), and nothing downstream is iterative:
/// [`ensure_all_node_ids`] recurses, both mobile renderers recurse, and the
/// lowering walk itself grows `node_stack` without limit. A document is
/// untrusted input, so the ceiling is enforced here rather than discovered as
/// a stack overflow in a client. The sibling JSX compiler has enforced
/// `MAX_ELEMENT_DEPTH` for the same reason.
///
/// 64 is far beyond anything legible -- the deepest construct in a real docs
/// corpus is a list inside a table cell inside a callout, about six.
pub const MAX_NESTING_DEPTH: usize = 64;

/// Whether a tag opens a node the lowering walk pushes onto `node_stack`.
///
/// Inline emphasis tags are deliberately absent: they push onto
/// `inline_formatting_stack`, which is bounded by the same document nesting
/// and does not deepen the emitted tree.
fn opens_container(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading(..)
            | Tag::BlockQuote
            | Tag::List(_)
            | Tag::Item
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::FootnoteDefinition(_)
    )
}

/// One open blockquote, and whether its callout marker has been looked for.
///
/// `[!NOTE]` can only be recognised once the blockquote's first text arrives,
/// which is after the container itself exists. Recording the container's slot
/// in `open_path` lets the header be pushed as its first child at that
/// moment, so the callout is assembled in document order.
struct BlockquoteFrame {
    stack_index: usize,
    marker_resolved: bool,
}

pub(crate) struct NodeIdSeq<'a> {
    screen_id: &'a [u8],
    seq: usize,
}

impl<'a> NodeIdSeq<'a> {
    #[inline]
    pub const fn new(screen_id: &'a [u8]) -> Self {
        Self { screen_id, seq: 0 }
    }

    #[inline]
    pub fn reserve(&mut self) -> usize {
        self.seq += 1;
        self.seq
    }

    #[inline]
    pub fn with_reserved<R>(&self, reserved_seq: usize, f: impl FnOnce(&str) -> R) -> R {
        let mut buf = [0u8; 8];
        let id = aether_common::base62::node_id_seq(self.screen_id, reserved_seq, &mut buf);
        f(id)
    }

    #[inline]
    pub fn next<R>(&mut self, f: impl FnOnce(&str) -> R) -> R {
        let seq = self.reserve();
        self.with_reserved(seq, f)
    }
}

#[inline]
fn next_md_id<R>(seq: &mut NodeIdSeq<'_>, f: impl FnOnce(&str) -> R) -> R {
    seq.next(f)
}

fn truncate_search_snippet(text: &str, max_chars: usize) -> String {
    let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned = [
        "[!NOTE]",
        "[!TIP]",
        "[!IMPORTANT]",
        "[!WARNING]",
        "[!CAUTION]",
        "[ !NOTE ]",
        "[ !TIP ]",
        "[ !IMPORTANT ]",
        "[ !WARNING ]",
        "[ !CAUTION ]",
    ]
    .iter()
    .fold(cleaned.as_str(), |acc, tag| acc.strip_prefix(tag).map(str::trim_start).unwrap_or(acc));
    let char_count = cleaned.chars().count();
    if char_count <= max_chars {
        return cleaned.to_string();
    }
    let mut end_byte = cleaned.len();
    for (i, (byte_idx, _)) in cleaned.char_indices().enumerate() {
        if i == max_chars {
            end_byte = byte_idx;
            break;
        }
    }
    let slice = &cleaned[..end_byte];
    let trimmed = if let Some(last_space) = slice.rfind(' ') {
        if last_space > end_byte / 2 {
            &slice[..last_space]
        } else {
            slice
        }
    } else {
        slice
    };
    let mut out = trimmed.trim_end_matches(['.', ',', ';', ':', '-', ' ']).to_string();
    // A cut inside a code span closes its isolate, so the ellipsis follows the
    // surrounding text rather than the code.
    if out.matches(LRI).count() > out.matches(PDI).count() {
        out.push(PDI);
    }
    out.push('…');
    out
}

/// Appends one document's rows to the search index: the page itself, plus a row
/// per heading so that deep links are findable.
fn push_search_rows(
    search_index: &mut Vec<SearchIndexItem>,
    meta: &DocMetadata,
    route: &str,
    category: &str,
) {
    let heading_texts: Vec<String> = meta.headings.iter().map(|h| h.text.clone()).collect();
    let keywords = strip_bidi_isolates(&format!(
        "{} {} {} {} {} {}",
        meta.title,
        meta.description,
        meta.tags.join(" "),
        heading_texts.join(" "),
        category,
        meta.body_text
    ))
    .to_lowercase();

    let page_description = if !meta.description.is_empty() {
        truncate_search_snippet(&meta.description, 120)
    } else {
        truncate_search_snippet(&meta.body_text, 120)
    };

    search_index.push(
        SearchIndexItem {
            route: route.to_string(),
            title: meta.title.clone(),
            category: category.to_string(),
            parent_title: meta.title.clone(),
            is_section: false,
            description: page_description,
            keywords,
            ..Default::default()
        }
        .with_display_fields(),
    );

    for (idx, heading) in meta.headings.iter().enumerate() {
        let (sec_snippet, sec_keywords) = meta
            .section_snippets
            .get(idx)
            .map(|(s, k)| (s.as_str(), k.as_str()))
            .unwrap_or(("", ""));
        let section_keywords = strip_bidi_isolates(&format!(
            "{} {} {} {} {} {}",
            heading.text,
            meta.title,
            category,
            meta.tags.join(" "),
            meta.description,
            sec_keywords
        ))
        .to_lowercase();

        let description = if !sec_snippet.is_empty() {
            sec_snippet.to_string()
        } else if !meta.description.is_empty() {
            truncate_search_snippet(&meta.description, 120)
        } else {
            format!("{} > {}", meta.title, heading.text)
        };

        search_index.push(
            SearchIndexItem {
                route: format!("{}#{}", route, heading.id),
                title: heading.text.clone(),
                category: category.to_string(),
                parent_title: meta.title.clone(),
                is_section: true,
                description,
                keywords: section_keywords,
                ..Default::default()
            }
            .with_display_fields(),
        );
    }
}

fn doc_item_manifest(fname: &str, route: &str, meta: &DocMetadata) -> DocItemManifest {
    DocItemManifest {
        file: fname.to_string(),
        slug: fname.trim_end_matches(".md").to_string(),
        route: route.to_string(),
        title: meta.title.clone(),
        description: meta.description.clone(),
        tags: meta.tags.clone(),
        headings: meta.headings.clone(),
    }
}

/// Builds the navigation tree and search index for a single markdown mount.
pub fn build_docs_manifest_for_mount(
    mount: &Value,
    mount_src_dir: &std::path::Path,
    app_name: &str,
) -> DocsManifest {
    build_docs_manifest_for_locale(mount, mount_src_dir, app_name, None)
}

/// The translated copy of `fname` for `locale` (`<mount>/<locale>/<fname>`),
/// when one exists. Locale tags are restricted to `[A-Za-z0-9-]` so a
/// request-supplied tag can never escape the mount directory.
pub fn localized_doc_path(
    mount_src_dir: &std::path::Path,
    locale: &str,
    fname: &str,
) -> Option<std::path::PathBuf> {
    let locale = locale.trim();
    if locale.is_empty()
        || !locale.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || fname.contains("..")
    {
        return None;
    }
    let candidate = mount_src_dir.join(locale).join(fname);
    candidate.is_file().then_some(candidate)
}

/// Like [`build_docs_manifest_for_mount`], but titles, descriptions, headings
/// and search rows come from `<mount>/<locale>/<file>` where a translation
/// exists (the default-locale file otherwise). Routes are unchanged.
pub fn build_docs_manifest_for_locale(
    mount: &Value,
    mount_src_dir: &std::path::Path,
    app_name: &str,
    locale: Option<&str>,
) -> DocsManifest {
    build_docs_manifest_localized(mount, mount_src_dir, app_name, locale, &|_| None)
}

/// The catalog-key prefix of a mount's labels: its `id`, else its `dir`, else
/// `docs` (so the default `docs` mount's keys are `docs.title`, `docs.nav.*`, ...).
fn mount_label_prefix(mount: &Value) -> String {
    let raw = mount
        .get("id")
        .or_else(|| mount.get("dir"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("docs");
    let cleaned: String =
        raw.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    let cleaned = cleaned.trim_matches('_');
    if cleaned.is_empty() {
        "docs".to_string()
    } else {
        cleaned.to_string()
    }
}

/// The catalog key for one of a mount's labels: `explicit_field` when the
/// mount sets it (`"title_key": "docs.title"`), else `<prefix>.<default_suffix>`.
fn mount_label_key(mount: &Value, explicit_field: &str, default_suffix: &str) -> String {
    mount
        .get(explicit_field)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}.{default_suffix}", mount_label_prefix(mount)))
}

/// The catalog key for a navigation category: its `key` when set, else
/// `<prefix>.nav.<slug of the configured title>` (`docs.nav.getting_started`).
/// An explicit `key` keeps translations attached when the default-locale title
/// is reworded.
fn nav_category_key(mount: &Value, cat: &Value, cat_title: &str) -> String {
    cat.get("key")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            format!("{}.nav.{}", mount_label_prefix(mount), slugify(cat_title).replace('-', "_"))
        })
}

/// The catalog keys of every translatable label of `mount`, with the
/// configured default-locale text: the docs title and label, the exit label,
/// and each navigation category (plus the catch-all category). Hosts use it
/// to fingerprint the resolved labels and to report missing translations.
pub fn docs_mount_label_keys(mount: &Value) -> Vec<(String, String)> {
    let str_field = |k: &str| mount.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let title = mount
        .get("title")
        .or_else(|| mount.get("docs_title"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut out = vec![
        (mount_label_key(mount, "title_key", "title"), title),
        (mount_label_key(mount, "docs_label_key", "label"), str_field("docs_label")),
        (mount_label_key(mount, "exit_label_key", "exit_label"), str_field("exit_label")),
    ];
    if let Some(nav_arr) = mount.get("navigation").and_then(|n| n.as_array()) {
        for cat in nav_arr {
            let cat_title = cat.get("category").and_then(|c| c.as_str()).unwrap_or("General");
            out.push((nav_category_key(mount, cat, cat_title), cat_title.to_string()));
        }
    }
    out.push((
        format!("{}.nav.additional_resources", mount_label_prefix(mount)),
        ADDITIONAL_RESOURCES_CATEGORY.to_string(),
    ));
    out
}

/// [`build_docs_manifest_for_locale`] with the mount's own labels (docs title,
/// docs label, exit label, navigation categories) localized: `label(key)`
/// answers a catalog key in the requested locale, and a label with no answer
/// keeps its configured text. Keys come from [`docs_mount_label_keys`].
pub fn build_docs_manifest_localized(
    mount: &Value,
    mount_src_dir: &std::path::Path,
    app_name: &str,
    locale: Option<&str>,
    label: &dyn Fn(&str) -> Option<String>,
) -> DocsManifest {
    let localized = |key: &str, configured: &str| -> String {
        label(key).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| configured.to_string())
    };
    let read_doc = |fname: &str| -> String {
        let path = locale
            .and_then(|l| {
                localized_doc_path(mount_src_dir, l, fname).or_else(|| {
                    l.split_once(['-', '_'])
                        .and_then(|(primary, _)| localized_doc_path(mount_src_dir, primary, fname))
                })
            })
            .unwrap_or_else(|| mount_src_dir.join(fname));
        std::fs::read_to_string(path).unwrap_or_default()
    };
    let mount_route = mount.get("route").and_then(|r| r.as_str()).unwrap_or("/docs");
    let mounts = std::slice::from_ref(mount);

    let mut categories: Vec<DocCategoryManifest> = Vec::new();
    let mut search_index: Vec<SearchIndexItem> = Vec::new();
    let mut processed_files = std::collections::HashSet::new();

    if let Some(nav_arr) = mount.get("navigation").and_then(|n| n.as_array()) {
        for cat in nav_arr {
            let configured_title =
                cat.get("category").and_then(|c| c.as_str()).unwrap_or("General");
            let cat_title_owned =
                localized(&nav_category_key(mount, cat, configured_title), configured_title);
            let cat_title = cat_title_owned.as_str();
            let mut items = Vec::new();
            if let Some(item_arr) = cat.get("items").and_then(|i| i.as_array()) {
                for item in item_arr {
                    let Some(fname) = item.as_str() else { continue };
                    let file_content = read_doc(fname);
                    let (meta, _) = extract_markdown_metadata(&file_content);
                    let route = resolve_mount_route(fname, mounts);

                    processed_files.insert(fname.to_string());
                    push_search_rows(&mut search_index, &meta, &route, cat_title);
                    items.push(doc_item_manifest(fname, &route, &meta));
                }
            }
            if !items.is_empty() {
                categories.push(DocCategoryManifest { category: cat_title.to_string(), items });
            }
        }
    }

    // Documents that exist in the mount but were never listed in the navigation
    // still get indexed, so search can reach them.
    if mount_src_dir.is_dir() {
        if let Ok(entries) = std::fs::read_dir(mount_src_dir) {
            let mut paths: Vec<std::path::PathBuf> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();

            let additional_resources = localized(
                &format!("{}.nav.additional_resources", mount_label_prefix(mount)),
                ADDITIONAL_RESOURCES_CATEGORY,
            );
            let mut unlisted = Vec::new();
            for path in paths {
                if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("md") {
                    continue;
                }
                let Some(fname) = path.file_name().and_then(|s| s.to_str()) else { continue };
                if processed_files.contains(fname) {
                    continue;
                }

                let file_content = read_doc(fname);
                let (meta, _) = extract_markdown_metadata(&file_content);
                let route = format!(
                    "{}/{}",
                    mount_route.trim_end_matches('/'),
                    fname.trim_end_matches(".md")
                );

                push_search_rows(&mut search_index, &meta, &route, &additional_resources);
                unlisted.push(doc_item_manifest(fname, &route, &meta));
            }

            if !unlisted.is_empty() {
                categories
                    .push(DocCategoryManifest { category: additional_resources, items: unlisted });
            }
        }
    }

    let product_name =
        mount.get("product_name").and_then(|r| r.as_str()).unwrap_or(app_name).to_string();
    let configured_docs_title = mount
        .get("title")
        .or_else(|| mount.get("docs_title"))
        .and_then(|r| r.as_str())
        .map(str::trim)
        .unwrap_or("");
    let docs_title = if configured_docs_title.is_empty() {
        String::new()
    } else {
        localized(&mount_label_key(mount, "title_key", "title"), configured_docs_title)
    };
    let (logo_light, logo_dark, logo_width, logo_height) =
        parse_mount_logo(mount).unwrap_or_default();
    let title = if docs_title.is_empty() {
        format!("{} Documentation", app_name)
    } else {
        format!("{} {}", product_name, docs_title)
    };

    DocsManifest {
        version: "1.0".to_string(),
        app_name: app_name.to_string(),
        mount_route: mount_route.to_string(),
        home_route: mount.get("home_route").and_then(|r| r.as_str()).unwrap_or("/").to_string(),
        docs_label: localized(
            &mount_label_key(mount, "docs_label_key", "label"),
            mount.get("docs_label").and_then(|r| r.as_str()).unwrap_or("Docs"),
        ),
        docs_title,
        logo_light,
        logo_dark,
        logo_width,
        logo_height,
        exit_label: label(&mount_label_key(mount, "exit_label_key", "exit_label"))
            .filter(|s| !s.trim().is_empty())
            .or_else(|| mount.get("exit_label").and_then(|r| r.as_str()).map(|s| s.to_string()))
            .unwrap_or_else(|| format!("Back to {}", product_name)),
        product_name,
        title,
        categories,
        search_index,
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DocMetadata {
    pub title: String,
    pub sidebar_title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub layout: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lang: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dir: String,
    pub headings: Vec<HeadingInfo>,
    pub body_text: String,
    #[serde(skip)]
    pub section_snippets: Vec<(String, String)>,
    #[serde(skip)]
    pub initial_state: Vec<(String, String)>,
    /// Frontmatter `state.<key>:` seeds written as an unquoted JSON array or
    /// object (`state.items: [1, 2]`). They go on the wire as native
    /// `list_value` / `struct_value`, never as JSON text in `string_value`.
    #[serde(skip)]
    pub structured_state: Vec<(String, Value)>,
}

pub fn slugify(text: &str) -> String {
    let mut slug = String::new();
    let mut last_was_dash = false;
    for c in text.chars() {
        if c.is_alphanumeric() {
            slug.extend(c.to_lowercase());
            last_was_dash = false;
        } else if (c == ' ' || c == '-' || c == '_' || c == '.')
            && !last_was_dash
            && !slug.is_empty()
        {
            slug.push('-');
            last_was_dash = true;
        }
    }
    slug.trim_end_matches('-').to_string()
}

/// LEFT-TO-RIGHT ISOLATE (U+2066).
const LRI: char = '\u{2066}';
/// POP DIRECTIONAL ISOLATE (U+2069).
const PDI: char = '\u{2069}';

/// Appends an inline code span to plain text that is shown as is: the table of
/// contents and the search results, which carry no `<code>` element for the
/// stylesheet to isolate. Code reads left to right in every locale, so the span
/// is wrapped in LRI ... PDI; without them, an Arabic heading ending in
/// ``(`"scripting": "disabled"`)`` has the quotes and colon of its code
/// reordered by the surrounding right-to-left text. The isolates draw nothing,
/// and in left-to-right text they change nothing.
pub(crate) fn push_isolated_code(out: &mut String, code: &str) {
    out.push(LRI);
    out.push_str(code);
    out.push(PDI);
}

/// Removes the isolates [`push_isolated_code`] adds, for text that is matched
/// or shown outside the page (search keywords, the page title).
pub(crate) fn strip_bidi_isolates(text: &str) -> String {
    text.chars().filter(|c| *c != LRI && *c != PDI).collect()
}

/// The one allocator that turns a heading into its document-unique anchor id.
///
/// Anchors must agree between the table of contents (which links to `#id`) and
/// the rendered heading node (whose `UINode.id` *is* that anchor). Two separate
/// counters computed by two separate walks is how deep links silently rot, so
/// there is exactly one implementation and every caller threads one instance
/// through one document.
#[derive(Debug, Default)]
pub struct SlugAllocator {
    counts: HashMap<String, usize>,
}

impl SlugAllocator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolves a heading to its final anchor.
    ///
    /// `explicit_id` is the `{#custom-id}` attribute when the author supplied a
    /// non-empty one; otherwise the slug is derived from the heading's plain
    /// text. Repeats of the same base get a `-1`, `-2`, … suffix in document
    /// order, and an empty base degrades to `section`.
    pub fn allocate(&mut self, explicit_id: Option<&str>, heading_text: &str) -> String {
        let base = match explicit_id {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => slugify(heading_text),
        };
        let clean = if base.is_empty() { "section".to_string() } else { base };
        let count = self.counts.entry(clean.clone()).or_insert(0);
        let slug = if *count == 0 { clean } else { format!("{clean}-{count}") };
        *count += 1;
        slug
    }

    /// Claims a compiler-generated anchor, such as the footnote section's.
    ///
    /// These ids are not author-supplied, but they live in the same namespace
    /// the headings do: `## Footnotes` slugs to `footnotes`, which is exactly
    /// the id the generated footnote section wanted. Two nodes sharing an id
    /// makes `ScrollToNode` pick whichever the runtime's tree walk reaches
    /// first, so the generated ones go through the same counter and take a
    /// `-1` suffix when the author got there first.
    pub fn reserve(&mut self, id: &str) -> String {
        self.allocate(Some(id), "")
    }
}

/// The one `pulldown_cmark` configuration this compiler parses with.
///
/// Every walk over a document must use these exact options. A walk that (for
/// example) omits `ENABLE_TASKLISTS` sees `- [x] Ship it` as literal text
/// rather than a task item, which changes the text a heading slug is derived
/// from and desynchronises anchors from the table of contents.
fn markdown_options() -> Options {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_HEADING_ATTRIBUTES);
    options
}

/// `SemanticTag` for a 1-6 heading level; anything out of range is an H6.
fn heading_semantic_tag(level: u8) -> SemanticTag {
    match level {
        1 => SemanticTag::H1,
        2 => SemanticTag::H2,
        3 => SemanticTag::H3,
        4 => SemanticTag::H4,
        5 => SemanticTag::H5,
        _ => SemanticTag::H6,
    }
}

use aether_common::route::{resolve_canonical_url, resolve_mount_route};

/// Lowers CommonMark / GFM Markdown into a vector of standard Aether UINode trees.
pub fn convert_markdown_to_uinodes(md_content: &str, mount_route: &str) -> Vec<UINode> {
    let (mut meta, body) = extract_frontmatter_zero_copy(md_content);
    convert_markdown_to_uinodes_single_pass(body, mount_route, &mut meta)
}

/// Lowers CommonMark / GFM Markdown into a vector of standard Aether UINode trees with diagnostics.
pub fn convert_markdown_to_uinodes_with_sink(
    md_content: &str,
    mount_route: &str,
    file_path: &str,
    sink: &mut DiagnosticSink,
) -> Vec<UINode> {
    let (mut meta, body) = extract_frontmatter_with_sink(md_content, file_path, sink);
    convert_markdown_to_uinodes_single_pass_with_sink(body, mount_route, file_path, &mut meta, sink)
}

#[path = "compiler_code_blocks.rs"]
mod compiler_code_blocks;
#[path = "compiler_inline_html.rs"]
mod compiler_inline_html;
#[path = "compiler_lower.rs"]
mod compiler_lower;
#[path = "compiler_metadata.rs"]
mod compiler_metadata;
#[path = "compiler_props.rs"]
mod compiler_props;
#[path = "compiler_screen.rs"]
mod compiler_screen;
#[path = "compiler_style.rs"]
mod compiler_style;
#[path = "compiler_syntax.rs"]
mod compiler_syntax;
#[path = "compiler_tabs.rs"]
mod compiler_tabs;
#[cfg(test)]
#[path = "compiler_tests.rs"]
mod tests;

pub use compiler_code_blocks::*;
use compiler_inline_html::*;
pub use compiler_lower::*;
pub use compiler_metadata::*;
pub use compiler_props::*;
pub use compiler_screen::*;
pub use compiler_style::*;
use compiler_syntax::*;
pub use compiler_tabs::*;
