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

//! `CanonicalLayoutArtifacts`: the per-layout render artifacts and their cache.

use super::*;

#[derive(Default, Clone, Debug)]
pub struct ArtifactsRenderCache {
    pub feature_mask: std::sync::OnceLock<u16>,
    /// `(raw_default_json, dev_clean_escaped_json, prod_clean_escaped_json)`
    pub default_state_strs: std::sync::OnceLock<(String, String, String)>,
    /// `(inline_tag, csp_hash)`
    pub inline_route_script: std::sync::OnceLock<(String, String)>,
    pub external_route_script: std::sync::OnceLock<String>,
    /// `(script_tag, csp_hash)`
    pub media_query_script: std::sync::OnceLock<(String, Option<String>)>,
}

#[derive(Debug, Clone, Default)]
pub struct CanonicalLayoutArtifacts {
    pub route: String,
    pub lfh: String,
    pub page_title: String,
    pub shell_root_html: String,
    /// Preallocated byte-offset slots within `shell_root_html` for single-pass
    /// state splicing without re-walking UPB or scanning HTML.
    pub state_slots: Vec<HtmlSlot>,
    /// Preallocated byte-offset repeater slots within `shell_root_html` for
    /// Phase 2 repeater row stamping without re-walking UPB.
    pub repeater_slots: Vec<RepeaterSlot>,
    pub offline_tag: String,
    pub resources_tag: String,
    pub lfh_manifest_tag: String,
    /// The route's code as the files it ships in (`routes/<route>.<hash>.js`
    /// and, on an untrusted route with script, `.sandbox.js`).
    pub route_scripts: crate::html::route_scripts::RouteScripts,
    pub deferred_fragments: Vec<SlotFragment>,
    pub dynamic_state: serde_json::Value,
    pub style_url: String,
    pub style_hash: Option<String>,
    pub route_style_urls: Vec<String>,
    pub description: Option<String>,
    pub og_image: Option<String>,
    pub canonical: Option<String>,
    pub script_urls: Option<Vec<String>>,
    pub embedded: bool,
    pub is_trusted: bool,
    pub allowed_rpcs: Vec<String>,
    pub prefetch: Option<String>,
    /// Pinned screen language tag (`UIScreen.language_tag`, field 21), if set.
    pub language_tag: Option<String>,
    /// Pinned screen layout direction (`UIScreen.layout_direction`, field 22: `"ltr"` or `"rtl"`),
    /// if set.
    pub layout_direction: Option<String>,
    /// Serialized JSON map of screen message ASTs (`UIScreen.messages`, field 23), if non-empty.
    pub messages_json: Option<String>,
    pub atomic_rules: Vec<crate::css::AtomicRule>,
    pub inlined_css: String,
    pub react_native_views: Vec<String>,
    pub required_plugins: std::collections::HashSet<String>,
    pub required_components: Vec<String>,
    pub required_assets: Vec<String>,
    /// `useMedia` queries on this page, as (derived state key, query text).
    ///
    /// Carried so the head script can register a `matchMedia` listener per
    /// query. Empty on most pages, and an empty vector is what keeps the
    /// script off them: this is the gate, not a config flag.
    pub media_queries: Vec<(String, String)>,
    /// Whether anything on this page reads a live viewport dimension.
    ///
    /// Independent of `media_queries`: `useWindowDimensions` needs the numbers
    /// on a page with no media query, and a media query needs no numbers.
    pub needs_viewport: bool,
    /// Authoritative `UINode` count in the compiled `UIScreen` protobuf.
    pub node_count: u32,
    /// Maximum nesting depth of the `UIScreen` root hierarchy (`root` = 1).
    pub tree_depth: u32,
    /// Lazy per-artifact render cache for zero-rescan HTML page assembly.
    pub render_cache: ArtifactsRenderCache,
}

impl CanonicalLayoutArtifacts {
    /// Returns `true` if any [`RepeaterSlot`] references `sys` or `sys.*` state.
    #[inline]
    pub fn has_sys_repeater_slot(&self) -> bool {
        self.repeater_slots.iter().any(RepeaterSlot::references_sys_state)
    }

    /// Fast path for [`Self::render_shell_root_with_state`] when every non-`sys`
    /// key in `state` is already verified equal to `self.dynamic_state`: skips
    /// re-evaluating non-`sys` state slots and repeater slots that do not
    /// reference `sys`.
    #[inline]
    pub fn render_shell_root_with_default_clean_state<'a>(
        &'a self,
        state: &serde_json::Value,
    ) -> std::borrow::Cow<'a, str> {
        let has_sys_state_slot = self
            .state_slots
            .iter()
            .any(|s| s.state_key == "sys" || s.state_key.starts_with("sys."));
        let has_sys_repeater_slot = self.has_sys_repeater_slot();
        if !has_sys_state_slot && !has_sys_repeater_slot {
            return std::borrow::Cow::Borrowed(&self.shell_root_html);
        }
        if !has_sys_repeater_slot {
            let html = self.shell_root_html.as_str();
            let mut out: Option<String> = None;
            let mut cursor = 0usize;
            for slot in &self.state_slots {
                if !(slot.state_key == "sys" || slot.state_key.starts_with("sys.")) {
                    continue;
                }
                if slot.start < cursor || slot.end > html.len() || slot.start > slot.end {
                    continue;
                }
                if let Some(replacement) =
                    slot.evaluate(state).or_else(|| slot.evaluate(&self.dynamic_state))
                {
                    let current_slice = &html[slot.start..slot.end];
                    if replacement.as_ref() != current_slice {
                        let buf = out.get_or_insert_with(|| String::with_capacity(html.len() + 64));
                        buf.push_str(&html[cursor..slot.start]);
                        buf.push_str(&replacement);
                        cursor = slot.end;
                    }
                }
            }
            return if let Some(mut buf) = out {
                buf.push_str(&html[cursor..]);
                std::borrow::Cow::Owned(buf)
            } else {
                std::borrow::Cow::Borrowed(html)
            };
        }
        self.render_shell_root_with_state(state)
    }

    /// `state` without the build-time seeds of script-derived keys
    /// (`__ae_derived_*`, pre-evaluated by the compiler from the compiled
    /// state) when `state` overrides any compiled key with another value
    /// (route data, mock data, a request's state): such a seed was computed
    /// from inputs this page no longer has, so it renders empty, as it did
    /// before pre-evaluation, and the client derives the key on load. `sys`
    /// keys are never inputs of a seed and are not compared.
    fn without_stale_derived_seeds<'s>(
        &self,
        state: &'s serde_json::Value,
    ) -> std::borrow::Cow<'s, serde_json::Value> {
        let (Some(compiled), Some(live)) = (self.dynamic_state.as_object(), state.as_object())
        else {
            return std::borrow::Cow::Borrowed(state);
        };
        let is_seed = |k: &str, v: &serde_json::Value| {
            k.starts_with("__ae_derived_") && !k.starts_with("__ae_derived_cel_") && !v.is_null()
        };
        if !compiled.iter().any(|(k, v)| is_seed(k, v)) {
            return std::borrow::Cow::Borrowed(state);
        }
        let overridden = compiled.iter().any(|(k, v)| {
            !k.starts_with("__ae_derived_")
                && k != "sys"
                && !k.starts_with("sys.")
                && live.get(k).is_some_and(|now| now != v)
        });
        if !overridden {
            return std::borrow::Cow::Borrowed(state);
        }
        let mut owned = live.clone();
        for (k, v) in compiled {
            if is_seed(k, v) && owned.get(k).is_none_or(|now| now == v) {
                owned.insert(k.clone(), serde_json::Value::String(String::new()));
            }
        }
        std::borrow::Cow::Owned(serde_json::Value::Object(owned))
    }

    /// Applies `state` to the preallocated `state_slots` and `repeater_slots`
    /// in `self.shell_root_html` in a single linear pass, returning
    /// `Cow::Borrowed(&self.shell_root_html)` when no slot changes (zero
    /// allocation, zero copy).
    pub fn render_shell_root_with_state<'a>(
        &'a self,
        state: &serde_json::Value,
    ) -> std::borrow::Cow<'a, str> {
        let state = self.without_stale_derived_seeds(state);
        let state = state.as_ref();
        if self.state_slots.is_empty() && self.repeater_slots.is_empty() {
            return std::borrow::Cow::Borrowed(&self.shell_root_html);
        }
        let html = self.shell_root_html.as_str();
        if self.repeater_slots.is_empty() {
            let mut out: Option<String> = None;
            let mut cursor = 0usize;
            for slot in &self.state_slots {
                if slot.start < cursor || slot.end > html.len() || slot.start > slot.end {
                    continue;
                }
                if let Some(replacement) = slot.evaluate(state) {
                    let current_slice = &html[slot.start..slot.end];
                    if replacement.as_ref() != current_slice {
                        let buf = out.get_or_insert_with(|| String::with_capacity(html.len() + 64));
                        buf.push_str(&html[cursor..slot.start]);
                        buf.push_str(&replacement);
                        cursor = slot.end;
                    }
                }
            }
            return if let Some(mut buf) = out {
                buf.push_str(&html[cursor..]);
                std::borrow::Cow::Owned(buf)
            } else {
                std::borrow::Cow::Borrowed(html)
            };
        }

        if self.state_slots.is_empty() && self.repeater_slots.len() == 1 {
            let rep = &self.repeater_slots[0];
            if rep.templates.is_empty()
                || rep.rows_start > rep.rows_end
                || rep.rows_end > html.len()
            {
                return std::borrow::Cow::Borrowed(html);
            }
            let Some(items) =
                crate::html::proto_util::lookup_state_key(state, &rep.items_state_key)
                    .and_then(|v| v.as_array())
            else {
                return std::borrow::Cow::Borrowed(html);
            };
            let mut stack_outer: [Vec<Option<crate::expr::EvalScalar<'_>>>; 4] = Default::default();
            let mut heap_outer: Vec<Vec<Option<crate::expr::EvalScalar<'_>>>>;
            let outer_cache: &mut [Vec<Option<crate::expr::EvalScalar<'_>>>] =
                if rep.templates.len() <= stack_outer.len() {
                    &mut stack_outer[..rep.templates.len()]
                } else {
                    heap_outer = vec![Vec::new(); rep.templates.len()];
                    &mut heap_outer[..]
                };
            for (t, outer) in rep.templates.iter().zip(outer_cache.iter_mut()) {
                t.plan.precompute_outer(Some(state), outer);
            }
            if rep.is_unchanged_from_default(state, &self.dynamic_state, outer_cache) {
                return std::borrow::Cow::Borrowed(html);
            }
            let filtered_visible = if rep.filter_spec.is_some() {
                let query =
                    crate::lazy_scroll::active_filter_query(rep.filter_spec.as_ref(), state);
                Some(crate::lazy_scroll::visible_items(items, rep.filter_spec.as_ref(), &query))
            } else {
                None
            };
            let total_visible = filtered_visible.as_ref().map_or(items.len(), Vec::len);
            let active_window = rep.window.filter(|w| w.virtualized || total_visible > w.window);
            let rows = active_window.map_or(total_visible, |w| w.window.min(total_visible));
            if rows == 0
                && rep.rows_start == rep.rows_end
                && rep.total_attr_span.is_none_or(|(ts, te)| ts == te && active_window.is_none())
            {
                return std::borrow::Cow::Borrowed(html);
            }
            let mut out = String::with_capacity(html.len() + rows.saturating_mul(280) + 64);
            if let Some((ts, te)) = rep.total_attr_span {
                if ts <= te && te <= rep.rows_start {
                    out.push_str(&html[..ts]);
                    match active_window {
                        Some(w) if w.virtualized => {
                            use std::fmt::Write as _;
                            let _ = write!(
                                out,
                                " {}=\"{}\" {}=\"{}\"",
                                ATTR_TOTAL, total_visible, ATTR_ITEM_WEIGHT, w.item_weight
                            );
                        }
                        Some(w) => {
                            use std::fmt::Write as _;
                            let _ = write!(
                                out,
                                " {}=\"{}\" {}=\"{}\" {}=\"{}\"",
                                ATTR_WINDOW,
                                w.window,
                                ATTR_TOTAL,
                                total_visible,
                                ATTR_ITEM_WEIGHT,
                                w.item_weight
                            );
                        }
                        None => {}
                    }
                    out.push_str(&html[te..rep.rows_start]);
                } else {
                    out.push_str(&html[..rep.rows_start]);
                }
            } else {
                out.push_str(&html[..rep.rows_start]);
            }
            let mut all_matched = true;
            let mut prev_item: Option<usize> = None;
            if let Some(ref visible) = filtered_visible {
                for (idx, &item_val) in visible.iter().take(rows).enumerate() {
                    let scope = crate::expr::ScopeContext {
                        item_val,
                        item_var_name: &rep.item_var_name,
                        index: idx,
                        index_var_name: &rep.index_var_name,
                    };
                    if !rep.templates.iter().zip(outer_cache.iter()).any(|(t, outer)| {
                        t.render_if_matches_with_outer(
                            Some(state),
                            &scope,
                            idx,
                            &mut prev_item,
                            outer,
                            &mut out,
                        )
                    }) {
                        all_matched = false;
                        break;
                    }
                }
            } else {
                for (idx, item_val) in items.iter().take(rows).enumerate() {
                    let scope = crate::expr::ScopeContext {
                        item_val,
                        item_var_name: &rep.item_var_name,
                        index: idx,
                        index_var_name: &rep.index_var_name,
                    };
                    if !rep.templates.iter().zip(outer_cache.iter()).any(|(t, outer)| {
                        t.render_if_matches_with_outer(
                            Some(state),
                            &scope,
                            idx,
                            &mut prev_item,
                            outer,
                            &mut out,
                        )
                    }) {
                        all_matched = false;
                        break;
                    }
                }
            }
            if !all_matched {
                return std::borrow::Cow::Borrowed(html);
            }
            out.push_str(&html[rep.rows_end..]);
            return if out == html {
                std::borrow::Cow::Borrowed(html)
            } else {
                std::borrow::Cow::Owned(out)
            };
        }

        let mut splices: Vec<(usize, usize, std::borrow::Cow<'_, str>)> =
            Vec::with_capacity(self.state_slots.len() + self.repeater_slots.len() * 2);
        for slot in &self.state_slots {
            if let Some(replacement) = slot.evaluate(state) {
                splices.push((slot.start, slot.end, replacement));
            }
        }
        for rep in &self.repeater_slots {
            if rep.templates.is_empty() {
                continue;
            }
            let Some(items) =
                crate::html::proto_util::lookup_state_key(state, &rep.items_state_key)
                    .and_then(|v| v.as_array())
            else {
                continue;
            };
            let mut stack_outer: [Vec<Option<crate::expr::EvalScalar<'_>>>; 4] = Default::default();
            let mut heap_outer: Vec<Vec<Option<crate::expr::EvalScalar<'_>>>>;
            let outer_cache: &mut [Vec<Option<crate::expr::EvalScalar<'_>>>] =
                if rep.templates.len() <= stack_outer.len() {
                    &mut stack_outer[..rep.templates.len()]
                } else {
                    heap_outer = vec![Vec::new(); rep.templates.len()];
                    &mut heap_outer[..]
                };
            for (t, outer) in rep.templates.iter().zip(outer_cache.iter_mut()) {
                t.plan.precompute_outer(Some(state), outer);
            }
            if rep.is_unchanged_from_default(state, &self.dynamic_state, outer_cache) {
                continue;
            }
            let filtered_visible = if rep.filter_spec.is_some() {
                let query =
                    crate::lazy_scroll::active_filter_query(rep.filter_spec.as_ref(), state);
                Some(crate::lazy_scroll::visible_items(items, rep.filter_spec.as_ref(), &query))
            } else {
                None
            };
            let total_visible = filtered_visible.as_ref().map_or(items.len(), Vec::len);
            let active_window = rep.window.filter(|w| w.virtualized || total_visible > w.window);
            let rows = active_window.map_or(total_visible, |w| w.window.min(total_visible));
            let mut rows_html = String::with_capacity(rows.saturating_mul(256));
            let mut all_matched = true;
            let mut prev_item: Option<usize> = None;
            if let Some(ref visible) = filtered_visible {
                for (idx, &item_val) in visible.iter().take(rows).enumerate() {
                    let scope = crate::expr::ScopeContext {
                        item_val,
                        item_var_name: &rep.item_var_name,
                        index: idx,
                        index_var_name: &rep.index_var_name,
                    };
                    if !rep.templates.iter().zip(outer_cache.iter()).any(|(t, outer)| {
                        t.render_if_matches_with_outer(
                            Some(state),
                            &scope,
                            idx,
                            &mut prev_item,
                            outer,
                            &mut rows_html,
                        )
                    }) {
                        all_matched = false;
                        break;
                    }
                }
            } else {
                for (idx, item_val) in items.iter().take(rows).enumerate() {
                    let scope = crate::expr::ScopeContext {
                        item_val,
                        item_var_name: &rep.item_var_name,
                        index: idx,
                        index_var_name: &rep.index_var_name,
                    };
                    if !rep.templates.iter().zip(outer_cache.iter()).any(|(t, outer)| {
                        t.render_if_matches_with_outer(
                            Some(state),
                            &scope,
                            idx,
                            &mut prev_item,
                            outer,
                            &mut rows_html,
                        )
                    }) {
                        all_matched = false;
                        break;
                    }
                }
            }
            if !all_matched {
                continue;
            }
            if let Some((ts, te)) = rep.total_attr_span {
                let attr_str = match active_window {
                    Some(w) if w.virtualized => {
                        format!(
                            " {}=\"{}\" {}=\"{}\"",
                            ATTR_TOTAL, total_visible, ATTR_ITEM_WEIGHT, w.item_weight
                        )
                    }
                    Some(w) => {
                        format!(
                            " {}=\"{}\" {}=\"{}\" {}=\"{}\"",
                            ATTR_WINDOW,
                            w.window,
                            ATTR_TOTAL,
                            total_visible,
                            ATTR_ITEM_WEIGHT,
                            w.item_weight
                        )
                    }
                    None => String::new(),
                };
                splices.push((ts, te, std::borrow::Cow::Owned(attr_str)));
            }
            splices.push((rep.rows_start, rep.rows_end, std::borrow::Cow::Owned(rows_html)));
        }
        splices.sort_by_key(|(s, e, _)| (*s, *e));
        let mut out: Option<String> = None;
        let mut cursor = 0usize;
        for (start, end, replacement) in splices {
            if start < cursor || end > html.len() || start > end {
                continue;
            }
            let current_slice = &html[start..end];
            if replacement.as_ref() != current_slice {
                let buf = out.get_or_insert_with(|| {
                    String::with_capacity(html.len() + replacement.len() + 64)
                });
                buf.push_str(&html[cursor..start]);
                buf.push_str(&replacement);
                cursor = end;
            }
        }
        if let Some(mut buf) = out {
            buf.push_str(&html[cursor..]);
            std::borrow::Cow::Owned(buf)
        } else {
            std::borrow::Cow::Borrowed(html)
        }
    }

    #[inline]
    pub fn default_state_strings(&self) -> &(String, String, String) {
        self.render_cache.default_state_strs.get_or_init(|| {
            let Some(obj) = self.dynamic_state.as_object() else {
                return ("{}".to_string(), "{}".to_string(), "{}".to_string());
            };
            if obj.is_empty() {
                return ("{}".to_string(), "{}".to_string(), "{}".to_string());
            }
            let raw =
                serde_json::to_string(&self.dynamic_state).unwrap_or_else(|_| "{}".to_string());
            let has_sys_to_strip = obj.get("sys").is_some_and(|sys_val| {
                sys_val.is_object()
                    && (sys_val.get("theme").is_some()
                        || sys_val.get("platform").is_some()
                        || sys_val.get("os").is_some()
                        || sys_val.get("locale").is_some()
                        || sys_val.get("dir").is_some())
            });
            let needs_dev_strip = has_sys_to_strip
                || obj.contains_key("__i18n_messages")
                || obj.contains_key("__i18n_screen_locale");
            let has_diag = obj.contains_key("diagnostics");
            if !needs_dev_strip && !has_diag {
                let escaped = crate::js::json_in_script(&raw);
                return (raw, escaped.clone(), escaped);
            }
            let mut clean_val = self.dynamic_state.clone();
            if let Some(clean_obj) = clean_val.as_object_mut() {
                if has_sys_to_strip {
                    clean_obj.remove("sys");
                }
                clean_obj.remove("__i18n_messages");
                clean_obj.remove("__i18n_screen_locale");
            }
            let dev_clean_raw = if needs_dev_strip {
                serde_json::to_string(&clean_val).unwrap_or_else(|_| raw.clone())
            } else {
                raw.clone()
            };
            let dev_clean_escaped = crate::js::json_in_script(&dev_clean_raw);
            let prod_clean_escaped = if has_diag {
                if let Some(clean_obj) = clean_val.as_object_mut() {
                    clean_obj.remove("diagnostics");
                }
                let prod_clean_raw =
                    serde_json::to_string(&clean_val).unwrap_or_else(|_| dev_clean_raw.clone());
                crate::js::json_in_script(&prod_clean_raw)
            } else {
                dev_clean_escaped.clone()
            };
            (raw, dev_clean_escaped, prod_clean_escaped)
        })
    }

    #[inline]
    pub fn default_clean_state_escaped(&self, is_development: bool) -> &str {
        let (_, dev_clean, prod_clean) = self.default_state_strings();
        if is_development {
            dev_clean.as_str()
        } else {
            prod_clean.as_str()
        }
    }

    #[inline(always)]
    pub fn has_feature(&self, plugin_name: &str) -> bool {
        let bit = match plugin_name {
            "react_bridge" => 1u16 << 0,
            "media" => 1u16 << 1,
            "gestures" => 1u16 << 2,
            "virtual_list" => 1u16 << 3,
            "iframe" => 1u16 << 4,
            "sandbox" => 1u16 << 5,
            "canvas2d" => 1u16 << 6,
            "svg_motion" => 1u16 << 7,
            "i18n" => 1u16 << 8,
            "transitions" => 1u16 << 9,
            "rich_text" => 1u16 << 10,
            "system" => 1u16 << 11,
            "rate_limit" => 1u16 << 12,
            "style_switch" => 1u16 << 13,
            "notifications" => 1u16 << 14,
            "device" => 1u16 << 15,
            _ => return self.required_plugins.contains(plugin_name),
        };
        let mask = *self.render_cache.feature_mask.get_or_init(|| {
            let mut m = 0u16;
            if self.required_plugins.contains("react_bridge")
                || !self.react_native_views.is_empty()
                || self.shell_root_html.contains("ae-native-view")
            {
                m |= 1u16 << 0;
            }
            if self.required_plugins.contains("media") || self.shell_root_html.contains("ae-media")
            {
                m |= 1u16 << 1;
            }
            if self.required_plugins.contains("gestures")
                || self.shell_root_html.contains("ae-drag")
                || self.shell_root_html.contains("ae-gesture")
                || self.shell_root_html.contains("ae-press")
                || self.shell_root_html.contains(ATTR_END_REACHED)
                || self.shell_root_html.contains(ATTR_ON_REFRESH)
            {
                m |= 1u16 << 2;
            }
            if self.required_plugins.contains("virtual_list")
                || self.shell_root_html.contains("ae-virtual")
                || self.shell_root_html.contains(ATTR_WINDOW)
            {
                m |= 1u16 << 3;
            }
            if self.required_plugins.contains("iframe")
                || self.shell_root_html.contains("ae-params")
                || self.shell_root_html.contains("ae-message")
                || self.shell_root_html.contains(ATTR_IMAGE_LONG_PRESS)
                || self.shell_root_html.contains("<iframe")
            {
                m |= 1u16 << 4;
            }
            if !self.is_trusted || self.required_plugins.contains("sandbox") {
                m |= 1u16 << 5;
            }
            if self.required_plugins.contains("canvas2d")
                || self.shell_root_html.contains(ATTR_DRAW_FN)
                || self.shell_root_html.contains("ae-animate=\"true\"")
            {
                m |= 1u16 << 6;
            }
            if self.required_plugins.contains("svg_motion")
                || self.shell_root_html.contains("ae-smil=\"true\"")
            {
                m |= 1u16 << 7;
            }
            if self.required_plugins.contains("i18n")
                || self.messages_json.is_some()
                || self.shell_root_html.contains("ae-format=")
                || self.shell_root_html.contains("ae-rich=")
            {
                m |= 1u16 << 8;
            }
            // Mount / unmount / layout transitions and their completion triggers.
            if self.required_plugins.contains("transitions")
                || self.shell_root_html.contains("ae-tx=\"")
                || self.shell_root_html.contains("ae-tx-complete=\"")
            {
                m |= 1u16 << 9;
            }
            // Text the runtime re-renders: bound styled runs, attributed strings
            // (and their taps), a truncation indicator's bound text.
            let html = &self.shell_root_html;
            if self.required_plugins.contains("rich_text")
                || html.contains("ae-runs")
                || html.contains("data-ae-run")
                || html.contains("ae-attributed")
                || html.contains("ae-cmdref")
                || html.contains(":fit-i:")
                || html.contains(":attributed:")
            {
                m |= 1u16 << 10;
            }
            // The reactive host system keys, read by a binding or a handler.
            let js = &self.route_scripts.page_js;
            if self.required_plugins.contains("system")
                || ["sys.theme", "sys.os", "sys.contrast"]
                    .iter()
                    .any(|k| html.contains(k) || js.contains(k))
            {
                m |= 1u16 << 11;
            }
            // `ae-debounce` / `ae-throttle` on an element.
            if self.required_plugins.contains("rate_limit")
                || html.contains("ae-debounce=")
                || html.contains("ae-throttle=")
                || html.contains("data-debounce=")
                || html.contains("data-throttle=")
            {
                m |= 1u16 << 12;
            }
            // Style cases (`ae-sw`).
            if self.required_plugins.contains("style_switch") || html.contains("ae-sw=") {
                m |= 1u16 << 13;
            }
            // Push notifications (`ae-on-notification`, `sys.notifications.*`,
            // `Aether.notifications`).
            if self.required_plugins.contains("notifications")
                || html.contains(ATTR_ON_NOTIFICATION)
                || html.contains("sys.notifications.")
                || js.contains("sys.notifications.")
                || js.contains("Aether.notifications")
                || js.contains("Aether?.notifications")
                || js.contains("useNotifications")
            {
                m |= 1u16 << 14;
            }
            // Device APIs (haptics, clipboard, share, alert/confirm dialogs,
            // camera, file picker) — from rendered commands/nodes or scripts.
            // Detected here rather than in `required_plugins` so minimal apps
            // (e.g. Markdown docs sites using browser clipboard fallback) are not
            // forced to enable `web.plugins.device`, while apps with `"device": "lazy"`
            // preload `device.<hash>.js` on every route that touches a device API.
            let sb = self.route_scripts.sandbox_js.as_deref().unwrap_or("");
            if self.required_plugins.contains("device")
                || html.contains(ATTR_CAMERA)
                || html.contains(CLASS_CAMERA_VIEWFINDER)
                || [
                    "Aether.share",
                    "Aether?.share",
                    "Aether.clipboard",
                    "Aether?.clipboard",
                    "Aether.haptics",
                    "Aether?.haptics",
                    "Aether.dialog",
                    "Aether?.dialog",
                    "Aether.camera",
                    "Aether?.camera",
                    "Aether.device",
                    "Aether?.device",
                    "COMMAND_TYPE_SHARE",
                    "COMMAND_TYPE_CAMERA",
                    "COMMAND_TYPE_CLIPBOARD",
                    "COMMAND_TYPE_HAPTIC",
                    "COMMAND_TYPE_DIALOG",
                ]
                .iter()
                .any(|tok| js.contains(tok) || sb.contains(tok) || html.contains(tok))
                || [
                    "Alert.alert",
                    "useDialog",
                    "Aether.overlay.",
                    "Aether.overlay?",
                    "Aether?.overlay.",
                    "Aether?.overlay?",
                    "useCameraPermissions",
                    "Camera.",
                    "CameraView.",
                    "Haptics.",
                    "impactAsync",
                    "notificationAsync",
                    "selectionAsync",
                    "Clipboard.",
                    "setStringAsync",
                    "getStringAsync",
                ]
                .iter()
                .any(|tok| js.contains(tok) || sb.contains(tok))
            {
                m |= 1u16 << 15;
            }
            m
        });
        (mask & bit) != 0
    }

    pub fn get_react_native_views(&self) -> Vec<String> {
        let mut views = Vec::new();
        if self.has_feature("react_bridge") {
            for comp in &self.required_components {
                if !views.contains(comp) {
                    views.push(comp.clone());
                }
            }
        }
        for v in &self.react_native_views {
            if !views.contains(v) {
                views.push(v.clone());
            }
        }
        let markers = ["ae-component=\"", "data-component=\""];
        for marker in &markers {
            let mut search_from = 0;
            while let Some(pos) = self.shell_root_html[search_from..].find(marker) {
                let start = search_from + pos + marker.len();
                if let Some(end) = self.shell_root_html[start..].find('"') {
                    let name = &self.shell_root_html[start..start + end];
                    if !name.is_empty() && !views.iter().any(|v| v == name) {
                        views.push(name.to_string());
                    }
                    search_from = start + end + 1;
                } else {
                    break;
                }
            }
        }
        views
    }

    pub fn to_proto_web_template(&self) -> ProtoWebLayoutTemplate {
        let mut tmpl = ProtoWebLayoutTemplate::new();
        tmpl.set_lfh(self.lfh.clone());
        if let Some(ref sh) = self.style_hash {
            tmpl.set_style_hash(sh.clone());
        }
        tmpl.set_page_title(self.page_title.clone());
        tmpl.set_shell_root_html(self.shell_root_html.clone());
        tmpl.set_offline_tag(self.offline_tag.clone());
        tmpl.set_resources_tag(self.resources_tag.clone());
        tmpl.set_lfh_manifest_tag(self.lfh_manifest_tag.clone());
        if let Some(json_start) = self.lfh_manifest_tag.find('{') {
            if let Some(json_end) = self.lfh_manifest_tag.rfind('}') {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(
                    &self.lfh_manifest_tag[json_start..=json_end],
                ) {
                    if let Some(ih) = val.get("icon_bundle_hash").and_then(|v| v.as_str()) {
                        if !ih.is_empty() {
                            tmpl.set_icon_bundle_hash(ih);
                        }
                    }
                }
            }
        }
        tmpl.set_route_script_js(self.route_scripts.page_js.clone());
        tmpl.set_route_script_hash(self.route_scripts.page_hash.clone());
        if let (Some(js), Some(hash)) =
            (&self.route_scripts.sandbox_js, &self.route_scripts.sandbox_hash)
        {
            tmpl.set_sandbox_script_js(js.clone());
            tmpl.set_sandbox_script_hash(hash.clone());
        }
        tmpl.set_is_trusted(self.is_trusted);
        for rpc in &self.allowed_rpcs {
            tmpl.allowed_rpcs_mut().push(rpc.clone());
        }
        if let Ok(state_bytes) = serde_json::to_vec(&self.dynamic_state) {
            tmpl.set_default_state_json(state_bytes);
        }

        for frag in &self.deferred_fragments {
            let mut f_proto = ProtoWebSlotFragment::new();
            f_proto.set_slot_id(frag.slot_id.clone());
            f_proto.set_html_content(frag.html_content.clone());
            if let Some(ref rep) = frag.repeater_key {
                f_proto.set_repeater_key(rep.clone());
            }
            tmpl.deferred_fragments_mut().push(f_proto);
        }
        // `required_plugins` is a set; the repeated field keeps whatever order
        // it is pushed in, and that order is part of the bundle's bytes.
        let mut plugins: Vec<&String> = self.required_plugins.iter().collect();
        plugins.sort();
        for plugin in plugins {
            tmpl.required_plugins_mut().push(plugin.clone());
        }
        for comp in &self.required_components {
            tmpl.required_components_mut().push(comp.clone());
        }
        for asset in &self.required_assets {
            tmpl.required_assets_mut().push(asset.clone());
        }
        // Parallel arrays, written together so the pairing survives.
        for (key, query) in &self.media_queries {
            tmpl.media_query_keys_mut().push(key.clone());
            tmpl.media_query_texts_mut().push(query.clone());
        }
        tmpl.set_needs_viewport(self.needs_viewport);
        tmpl.set_node_count(self.node_count);
        tmpl.set_tree_depth(self.tree_depth);

        for url in &self.route_style_urls {
            tmpl.route_style_urls_mut().push(url.clone());
        }
        if let Some(ref desc) = self.description {
            tmpl.set_description(desc.clone());
        }
        if let Some(ref og) = self.og_image {
            tmpl.set_og_image(og.clone());
        }
        if let Some(ref canon) = self.canonical {
            tmpl.set_canonical(canon.clone());
        }
        if let Some(ref urls) = self.script_urls {
            for url in urls {
                tmpl.script_urls_mut().push(url.clone());
            }
        }
        tmpl.set_embedded(self.embedded);
        if let Some(ref pref) = self.prefetch {
            tmpl.set_prefetch(pref.clone());
        }
        if let Some(ref lang) = self.language_tag {
            tmpl.set_language_tag(lang.clone());
        }
        if let Some(ref dir) = self.layout_direction {
            tmpl.set_layout_direction(dir.clone());
        }
        if let Some(ref msgs) = self.messages_json {
            tmpl.set_messages_json(msgs.clone());
        }
        for slot in &self.state_slots {
            tmpl.state_slots_mut().push(slot.to_proto());
        }
        for rslot in &self.repeater_slots {
            tmpl.repeater_slots_mut().push(rslot.to_proto());
        }
        tmpl
    }

    pub fn from_proto_web_template_view(
        tmpl: ProtoWebLayoutTemplateView<'_>,
        route_opt: Option<&str>,
    ) -> Self {
        let style_hash_str = tmpl.style_hash().to_string();
        let style_hash = if style_hash_str.is_empty() { None } else { Some(style_hash_str) };
        let default_state_bytes = tmpl.default_state_json();
        let dynamic_state = if default_state_bytes.is_empty() || default_state_bytes == b"{}" {
            serde_json::Value::Object(serde_json::Map::new())
        } else {
            serde_json::from_slice(default_state_bytes)
                .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::new()))
        };
        let mut deferred_fragments = Vec::new();
        for frag in tmpl.deferred_fragments().iter() {
            let rep_str = frag.repeater_key().to_string();
            deferred_fragments.push(SlotFragment {
                slot_id: frag.slot_id().to_string(),
                html_content: frag.html_content().to_string(),
                timing: Some(FragmentTiming::Deferred),
                repeater_key: if rep_str.is_empty() { None } else { Some(rep_str) },
            });
        }

        let style_url =
            if let Some(ref sh) = style_hash { format_styles_url(sh) } else { String::new() };

        let route_style_urls: Vec<String> =
            tmpl.route_style_urls().iter().map(|s| s.to_string()).collect();
        let description = Some(tmpl.description().to_string()).filter(|s| !s.is_empty());
        let og_image = Some(tmpl.og_image().to_string()).filter(|s| !s.is_empty());
        let canonical = Some(tmpl.canonical().to_string()).filter(|s| !s.is_empty());
        let script_urls_vec: Vec<String> =
            tmpl.script_urls().iter().map(|s| s.to_string()).collect();
        let script_urls = if script_urls_vec.is_empty() { None } else { Some(script_urls_vec) };
        let embedded = tmpl.embedded();
        let prefetch = Some(tmpl.prefetch().to_string()).filter(|s| !s.is_empty());
        let language_tag = Some(tmpl.language_tag().to_string()).filter(|s| !s.is_empty());
        let layout_direction = Some(tmpl.layout_direction().to_string()).filter(|s| !s.is_empty());
        let messages_json = Some(tmpl.messages_json().to_string()).filter(|s| !s.is_empty());
        let is_trusted = tmpl.is_trusted();
        let allowed_rpcs: Vec<String> = tmpl.allowed_rpcs().iter().map(|s| s.to_string()).collect();

        let mut shell_root_html = tmpl.shell_root_html().to_string();
        let mut state_slots: Vec<HtmlSlot> =
            tmpl.state_slots().iter().map(HtmlSlot::from_proto_view).collect();
        let mut repeater_slots: Vec<RepeaterSlot> =
            tmpl.repeater_slots().iter().map(RepeaterSlot::from_proto_view).collect();
        if is_trusted {
            const TRUSTED_SEARCH: &str = "ae-trusted=";
            const ID_ROOT_DQ: &str = "id=\"ae-root\"";
            const ID_ROOT_SQ: &str = "id='ae-root'";
            const TRUSTED_ATTR_STR: &str = " ae-trusted=\"true\"";
            let first_tag_end = shell_root_html.find('>').unwrap_or(shell_root_html.len());
            let first_tag = &shell_root_html[..first_tag_end];
            if !first_tag.contains(TRUSTED_SEARCH) {
                if let Some(idx) = first_tag.find(ID_ROOT_DQ) {
                    let insert_at = idx + ID_ROOT_DQ.len();
                    shell_root_html.insert_str(insert_at, TRUSTED_ATTR_STR);
                    shift_slots_after(&mut state_slots, insert_at, TRUSTED_ATTR_STR.len() as isize);
                    shift_repeater_slots_after(
                        &mut repeater_slots,
                        insert_at,
                        TRUSTED_ATTR_STR.len() as isize,
                    );
                } else if let Some(idx) = first_tag.find(ID_ROOT_SQ) {
                    let insert_at = idx + ID_ROOT_SQ.len();
                    shell_root_html.insert_str(insert_at, TRUSTED_ATTR_STR);
                    shift_slots_after(&mut state_slots, insert_at, TRUSTED_ATTR_STR.len() as isize);
                    shift_repeater_slots_after(
                        &mut repeater_slots,
                        insert_at,
                        TRUSTED_ATTR_STR.len() as isize,
                    );
                }
            }
        }

        let required_plugins: std::collections::HashSet<String> =
            tmpl.required_plugins().iter().map(|s| s.to_string()).collect();
        let required_components: Vec<String> =
            tmpl.required_components().iter().map(|s| s.to_string()).collect();
        let required_assets: Vec<String> =
            tmpl.required_assets().iter().map(|s| s.to_string()).collect();
        // Zipped, so a bundle written by an older compiler -- keys but no
        // texts, or neither -- yields no queries rather than a mispaired one.
        let media_queries: Vec<(String, String)> = tmpl
            .media_query_keys()
            .iter()
            .zip(tmpl.media_query_texts().iter())
            .map(|(k, q)| (k.to_string(), q.to_string()))
            .collect();

        CanonicalLayoutArtifacts {
            route: route_opt.unwrap_or("").to_string(),
            lfh: tmpl.lfh().to_string(),
            page_title: tmpl.page_title().to_string(),
            shell_root_html,
            state_slots,
            repeater_slots,
            offline_tag: tmpl.offline_tag().to_string(),
            resources_tag: tmpl.resources_tag().to_string(),
            lfh_manifest_tag: {
                let mut tag = tmpl.lfh_manifest_tag().to_string();
                let ih = tmpl.icon_bundle_hash().to_str().unwrap_or("");
                if !ih.is_empty() && !tag.contains("\"icon_bundle_hash\"") {
                    if let (Some(js), Some(je)) = (tag.find('{'), tag.rfind('}')) {
                        if let Ok(mut map) = serde_json::from_str::<
                            serde_json::Map<String, serde_json::Value>,
                        >(&tag[js..=je])
                        {
                            map.insert(
                                "icon_bundle_hash".to_string(),
                                serde_json::Value::String(ih.to_string()),
                            );
                            if let Ok(re_json) = serde_json::to_string(&map) {
                                tag = format!(
                                    "{}{}{}",
                                    &tag[..js],
                                    crate::js::json_in_script(&re_json),
                                    &tag[je + 1..]
                                );
                            }
                        }
                    }
                }
                tag
            },
            route_scripts: crate::html::route_scripts::RouteScripts {
                page_js: tmpl.route_script_js().to_string(),
                page_hash: tmpl.route_script_hash().to_string(),
                sandbox_js: Some(tmpl.sandbox_script_js().to_string()).filter(|s| !s.is_empty()),
                sandbox_hash: Some(tmpl.sandbox_script_hash().to_string())
                    .filter(|s| !s.is_empty()),
            },
            deferred_fragments,
            dynamic_state,
            style_url,
            style_hash,
            route_style_urls,
            embedded,
            is_trusted,
            allowed_rpcs,
            prefetch,
            language_tag,
            layout_direction,
            messages_json,
            description,
            og_image,
            canonical,
            script_urls,
            atomic_rules: Vec::new(),
            inlined_css: String::new(),
            react_native_views: Vec::new(),
            required_plugins,
            required_components,
            required_assets,
            media_queries,
            needs_viewport: tmpl.needs_viewport(),
            node_count: tmpl.node_count(),
            tree_depth: tmpl.tree_depth(),
            render_cache: ArtifactsRenderCache::default(),
        }
    }

    pub fn from_proto_web_template(tmpl: &ProtoWebLayoutTemplate, route_opt: Option<&str>) -> Self {
        Self::from_proto_web_template_view(tmpl.as_view(), route_opt)
    }
}
