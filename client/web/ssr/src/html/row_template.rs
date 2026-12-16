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

use super::attrs::open_tag_end;
use super::attrs::push_item_attr;

// ----- repeater row templates ----------------------------------------------
//
// Every row of a repeater renders the same child node, so rendering each row
// through the full visitor redoes, per row, everything that does not depend on
// the item: style resolution, action compilation, manifest hashing. Instead a
// row is rendered once while its reads of the item are recorded, and the HTML
// becomes a template. Each later row only re-evaluates those reads: when every
// value that shapes the output matches a template's, the row is that
// template's HTML with the row's text values substituted.
//
// What a row reads from its item is exactly what flows through the visitor's
// scope: `eval_expr` and the text slot of a text node (the only places that
// hand the `ScopeContext` to the evaluator; the SVG paint path and nested
// repeaters make a row untemplatable). Rendering is a deterministic function
// of those reads, so a row whose reads all equal a template's renders to that
// template. A read's value is compared ("structural") unless it is the escaped
// body of a text slot, which is substituted ("transparent"); an empty text is
// structural too, since it changes the markup.
//
// Recording renders the row twice: once with each transparent value replaced
// by a sentinel that marks its position, and once with a probe value full of
// characters any further escaping or encoding would change. The template must
// reproduce the probe render exactly, or the repeater falls back to rendering
// every row normally.

/// Brackets a transparent slot's read index in the recorded HTML. Private-use
/// characters, which `escape_html` passes through and no page uses.
pub(in crate::html) const ROW_SLOT_OPEN: char = '\u{E000}';

pub(in crate::html) const ROW_SLOT_CLOSE: char = '\u{E001}';

/// The value the verification render puts in every transparent text slot.
pub(in crate::html) const ROW_SLOT_PROBE: &str = "<&\"'`\\/ =\u{2028}\u{E9}x>";

/// The probe for a URL slot: one the URL filters accept, so the probe render
/// still shows where (and how escaped) the value lands.
pub(in crate::html) const ROW_SLOT_URL_PROBE: &str = "/probe?a=1&b=<x>\"'\u{E9}";

/// Distinct templates one repeater may record before rendering the rest of its
/// rows normally (a row whose structural values are unique each time would
/// otherwise pay for recording on every row).
pub(in crate::html) const MAX_ROW_TEMPLATES: usize = 8;

// Debug builds (which tests use) count the rows rendered by replaying a
// template, so tests can check that templates are used at all.
#[cfg(debug_assertions)]
thread_local! {
    pub(in crate::html) static ROW_TEMPLATE_HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How a recording render fills transparent slots.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowSlotFill {
    Sentinel,
    Probe,
}

/// What one recording render of a repeater row read from its item.
#[derive(Debug)]
pub struct RowRecorder {
    pub(in crate::html) fill: RowSlotFill,
    pub(in crate::html) reads: Vec<RowRead>,
    /// The row read its item some way a template cannot replay.
    pub(in crate::html) untemplatable: bool,
}

impl RowRecorder {
    pub(in crate::html) fn new(fill: RowSlotFill) -> Self {
        Self { fill, reads: Vec::new(), untemplatable: false }
    }
}

/// One read of the item during a row's render.
#[derive(Debug)]
pub enum RowRead {
    /// An `eval_expr` call and its result. `slot` when the site wrote the
    /// value only as an escaped attribute value (see `slot_value`).
    Eval { expr: expr_rust_proto::Expr, value: Option<String>, slot: Option<SlotEscape> },
    /// A text node's slot (`extract_proto_text_slot_and_affixes_with_scope`).
    /// `transparent` when the value only appears as the escaped slot body.
    Text {
        bind: Option<expr_rust_proto::Expr>,
        /// What the extraction does that depends only on `bind`.
        plan: crate::expr::TextSlotPlan,
        raw: Option<String>,
        prefix: String,
        bind_key: Option<String>,
        value: String,
        suffix: String,
        transparent: bool,
    },
}

impl Clone for RowRead {
    fn clone(&self) -> Self {
        match self {
            RowRead::Eval { expr, value, slot } => {
                RowRead::Eval { expr: expr.as_view().to_owned(), value: value.clone(), slot: *slot }
            }
            RowRead::Text { bind, plan, raw, prefix, bind_key, value, suffix, transparent } => {
                RowRead::Text {
                    bind: bind.as_ref().map(|b| b.as_view().to_owned()),
                    plan: plan.clone(),
                    raw: raw.clone(),
                    prefix: prefix.clone(),
                    bind_key: bind_key.clone(),
                    value: value.clone(),
                    suffix: suffix.clone(),
                    transparent: *transparent,
                }
            }
        }
    }
}

impl PartialEq for RowRead {
    fn eq(&self, other: &Self) -> bool {
        let expr_eq = |a: &expr_rust_proto::Expr, b: &expr_rust_proto::Expr| {
            ::protobuf::Serialize::serialize(a).ok() == ::protobuf::Serialize::serialize(b).ok()
        };
        match (self, other) {
            (
                RowRead::Eval { expr: ea, value: va, slot: sa },
                RowRead::Eval { expr: eb, value: vb, slot: sb },
            ) => va == vb && sa == sb && expr_eq(ea, eb),
            (
                RowRead::Text {
                    bind: ba,
                    plan: pa,
                    raw: ra,
                    prefix: pra,
                    bind_key: bka,
                    value: va,
                    suffix: sua,
                    transparent: ta,
                },
                RowRead::Text {
                    bind: bb,
                    plan: pb,
                    raw: rb,
                    prefix: prb,
                    bind_key: bkb,
                    value: vb,
                    suffix: sub,
                    transparent: tb,
                },
            ) => {
                pa == pb
                    && ra == rb
                    && pra == prb
                    && bka == bkb
                    && va == vb
                    && sua == sub
                    && ta == tb
                    && match (ba, bb) {
                        (None, None) => true,
                        (Some(a), Some(b)) => expr_eq(a, b),
                        _ => false,
                    }
            }
            _ => false,
        }
    }
}

/// How a slot's value is written: what the site that produced it did to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlotEscape {
    /// `escape_html`: a text body or a plain attribute value.
    Html,
    /// `url_attr`'s value: `safe_url`, then `escape_html`.
    Url,
    /// `image_url_attr`'s value: `safe_image_url`, then `escape_html`.
    ImageUrl,
}

impl SlotEscape {
    fn write(self, out: &mut String, value: &str) {
        match self {
            SlotEscape::Html => crate::escape_html_into(out, value),
            SlotEscape::Url => crate::escape_html_into(out, &crate::safe_url(value)),
            SlotEscape::ImageUrl => {
                let safe = crate::safe_image_url(value);
                crate::escape_html_into(out, &crate::url_base::asset_url(&safe));
            }
        }
    }

    #[inline(always)]
    fn write_scalar(self, out: &mut String, val: &crate::expr::EvalScalar<'_>) {
        match val {
            crate::expr::EvalScalar::Int(n) => {
                let mut buf = [0u8; 24];
                out.push_str(crate::expr::fmt_i64_stack(*n, &mut buf));
            }
            crate::expr::EvalScalar::Uint(n) => {
                let mut buf = [0u8; 24];
                out.push_str(crate::expr::fmt_u64_stack(*n, &mut buf));
            }
            crate::expr::EvalScalar::Bool(b) => {
                out.push_str(if *b { "true" } else { "false" });
            }
            crate::expr::EvalScalar::Null => {
                out.push_str("null");
            }
            crate::expr::EvalScalar::Str(s) => {
                self.write(out, s.as_ref());
            }
        }
    }

    pub(in crate::html) fn apply(self, value: &str) -> String {
        let mut out = String::with_capacity(value.len());
        self.write(&mut out, value);
        out
    }

    pub(in crate::html) fn probe(self) -> &'static str {
        match self {
            SlotEscape::Html => ROW_SLOT_PROBE,
            SlotEscape::Url | SlotEscape::ImageUrl => ROW_SLOT_URL_PROBE,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowPart {
    Static(String),
    /// The row's ` ae-item` attribute (see [`push_item_attr`]), at the end of
    /// its opening tag.
    ItemIndex,
    /// The escaped value of the transparent read at this index.
    Slot(usize),
}

/// A recorded row: the reads it made and its HTML.
#[derive(Clone, Debug)]
pub struct RowTemplate {
    pub reads: Vec<RowRead>,
    pub parts: Vec<RowPart>,
    pub plan: crate::expr::CompiledRowPlan,
}

impl PartialEq for RowTemplate {
    fn eq(&self, other: &Self) -> bool {
        self.reads == other.reads && self.parts == other.parts
    }
}

impl RowRead {
    /// How this read's value is written when it is a slot, else `None`.
    pub(in crate::html) fn slot(&self) -> Option<SlotEscape> {
        match self {
            RowRead::Text { transparent: true, .. } => Some(SlotEscape::Html),
            RowRead::Eval { slot, .. } => *slot,
            _ => None,
        }
    }
}

impl RowTemplate {
    pub fn new(reads: Vec<RowRead>, parts: Vec<RowPart>) -> Self {
        let mut t = RowTemplate { reads, parts, plan: crate::expr::CompiledRowPlan::default() };
        t.rebuild_plan();
        t
    }

    fn rebuild_plan(&mut self) {
        let mut plan = crate::expr::CompiledRowPlan {
            paths: Vec::new(),
            exprs: Vec::with_capacity(self.reads.len()),
        };
        for read in &self.reads {
            match read {
                RowRead::Eval { expr, .. } => {
                    let ce = plan.compile_expr(&expr.as_view());
                    plan.exprs.push(Some(ce));
                }
                RowRead::Text { bind, plan: text_plan, .. } => {
                    if let (crate::expr::TextSlotPlan::Simple { .. }, Some(b)) = (text_plan, bind) {
                        let ce = plan.compile_expr(&b.as_view());
                        plan.exprs.push(Some(ce));
                    } else {
                        plan.exprs.push(None);
                    }
                }
            }
        }
        self.plan = plan;
    }

    /// Appends the row's HTML (tagged with `ae-item`, see [`push_item_attr`])
    /// to `out` and returns `true` when `scope` makes every compared read of
    /// the template come out the same and every slot read non-empty.
    /// `prev_item` is the index of the list's previous tagged row.
    pub fn render_if_matches(
        &self,
        state: Option<&serde_json::Value>,
        scope: &crate::expr::ScopeContext<'_>,
        index: usize,
        prev_item: &mut Option<usize>,
        out: &mut String,
    ) -> bool {
        let mut outer = Vec::new();
        self.plan.precompute_outer(state, &mut outer);
        self.render_if_matches_with_outer(state, scope, index, prev_item, &outer, out)
    }

    #[inline(always)]
    pub fn render_if_matches_with_outer<'a>(
        &'a self,
        state: Option<&'a serde_json::Value>,
        scope: &crate::expr::ScopeContext<'a>,
        index: usize,
        prev_item: &mut Option<usize>,
        precomputed_outer: &[Option<crate::expr::EvalScalar<'a>>],
        out: &mut String,
    ) -> bool {
        let mut stack_slots: [Option<crate::expr::EvalScalar<'a>>; 16] = Default::default();
        let mut heap_slots: Vec<Option<crate::expr::EvalScalar<'a>>>;
        let slots: &mut [Option<crate::expr::EvalScalar<'a>>] =
            if self.reads.len() <= stack_slots.len() {
                &mut stack_slots[..self.reads.len()]
            } else {
                heap_slots = vec![None; self.reads.len()];
                &mut heap_slots[..]
            };
        let mut stack_row_cache: [Option<Option<crate::expr::EvalScalar<'a>>>; 16] =
            Default::default();
        let mut heap_row_cache: Vec<Option<Option<crate::expr::EvalScalar<'a>>>>;
        let row_cache: &mut [Option<Option<crate::expr::EvalScalar<'a>>>] =
            if self.plan.paths.len() <= stack_row_cache.len() {
                &mut stack_row_cache[..self.plan.paths.len()]
            } else {
                heap_row_cache = vec![None; self.plan.paths.len()];
                &mut heap_row_cache[..]
            };
        for (i, read) in self.reads.iter().enumerate() {
            match read {
                RowRead::Eval { expr, value, slot } => {
                    let now = if let Some(Some(ce)) = self.plan.exprs.get(i) {
                        self.plan.eval_compiled(ce, state, scope, precomputed_outer, row_cache)
                    } else {
                        crate::expr::evaluate_proto_expr_scalar_with_scope(
                            &expr.as_view(),
                            state,
                            Some(scope),
                        )
                    };
                    if slot.is_some() {
                        // A slot was recorded from a non-empty value, and the
                        // site's markup differs for an empty or missing one.
                        match now {
                            Some(v) if !v.is_empty() => slots[i] = Some(v),
                            _ => return false,
                        }
                    } else if !crate::expr::EvalScalar::eq_option_str(
                        now.as_ref(),
                        value.as_deref(),
                    ) {
                        return false;
                    }
                }
                RowRead::Text { bind, plan, raw, prefix, bind_key, value, suffix, transparent } => {
                    let val = if let Some((k, v)) = self.plan.extract_text_scalar(
                        plan,
                        self.plan.exprs.get(i).and_then(|o| o.as_ref()),
                        raw.as_deref(),
                        state,
                        scope,
                        precomputed_outer,
                        row_cache,
                    ) {
                        if !prefix.is_empty() || !suffix.is_empty() || *k != *bind_key {
                            return false;
                        }
                        v
                    } else {
                        let bind_view = bind.as_ref().map(|b| b.as_view());
                        let (p, k, v, s) =
                            crate::expr::extract_proto_text_slot_and_affixes_with_scope(
                                bind_view.as_ref(),
                                raw.as_deref(),
                                state,
                                Some(scope),
                            );
                        if p != *prefix || k != *bind_key || s != *suffix {
                            return false;
                        }
                        crate::expr::EvalScalar::Str(std::borrow::Cow::Owned(v))
                    };
                    if *transparent {
                        if val.is_empty() {
                            return false;
                        }
                        slots[i] = Some(val);
                    } else if !val.eq_str(value) {
                        return false;
                    }
                }
            }
        }
        for part in &self.parts {
            match part {
                RowPart::Static(s) => out.push_str(s),
                RowPart::ItemIndex => push_item_attr(out, index, prev_item, true),
                RowPart::Slot(i) => {
                    let escape = self.reads[*i].slot().unwrap_or(SlotEscape::Html);
                    if let Some(val) = slots[*i].as_ref() {
                        escape.write_scalar(out, val);
                    }
                }
            }
        }
        true
    }

    /// The row's HTML with `values` in its slots, and `ae-item` when `item`
    /// is `Some((index, prev_item))` (see [`push_item_attr`]).
    pub(in crate::html) fn render(
        &self,
        values: &[String],
        mut item: Option<(usize, &mut Option<usize>)>,
        out: &mut String,
    ) {
        for part in &self.parts {
            match part {
                RowPart::Static(s) => out.push_str(s),
                RowPart::ItemIndex => {
                    if let Some((index, prev_item)) = item.as_mut() {
                        push_item_attr(out, *index, prev_item, true);
                    }
                }
                RowPart::Slot(i) => {
                    let escape = self.reads[*i].slot().unwrap_or(SlotEscape::Html);
                    escape.write(out, &values[*i]);
                }
            }
        }
    }

    /// The slot values the recorded row itself had.
    pub(in crate::html) fn recorded_values(&self) -> Vec<String> {
        self.reads
            .iter()
            .map(|r| match r {
                RowRead::Text { value, transparent: true, .. } => value.clone(),
                RowRead::Eval { value: Some(value), slot: Some(_), .. } => value.clone(),
                _ => String::new(),
            })
            .collect()
    }

    /// Drops compared `Eval` reads that repeat an earlier one (same
    /// expression, same value): a row evaluating its class expression for
    /// both its class binding and its class list need only compare it once.
    pub(in crate::html) fn dedupe_reads(&mut self) {
        let mut seen: std::collections::HashSet<(Vec<u8>, Option<String>)> =
            std::collections::HashSet::new();
        let mut new_index = Vec::with_capacity(self.reads.len());
        let mut kept = Vec::with_capacity(self.reads.len());
        for read in std::mem::take(&mut self.reads) {
            if let RowRead::Eval { expr, value, slot: None } = &read {
                let bytes = ::protobuf::Serialize::serialize(expr).unwrap_or_default();
                if !bytes.is_empty() && !seen.insert((bytes, value.clone())) {
                    new_index.push(usize::MAX);
                    continue;
                }
            }
            new_index.push(kept.len());
            kept.push(read);
        }
        self.reads = kept;
        for part in &mut self.parts {
            if let RowPart::Slot(i) = part {
                *i = new_index[*i];
            }
        }
        self.rebuild_plan();
    }
}

pub(in crate::html) fn push_row_template_parts(
    html: &str,
    reads: &[RowRead],
    parts: &mut Vec<RowPart>,
) -> Option<()> {
    let mut rest = html;
    while let Some(open) = rest.find(ROW_SLOT_OPEN) {
        if open > 0 {
            parts.push(RowPart::Static(rest[..open].to_string()));
        }
        let after = &rest[open + ROW_SLOT_OPEN.len_utf8()..];
        let close = after.find(ROW_SLOT_CLOSE)?;
        let index: usize = after[..close].parse().ok()?;
        if reads.get(index).and_then(RowRead::slot).is_none() {
            return None;
        }
        parts.push(RowPart::Slot(index));
        rest = &after[close + ROW_SLOT_CLOSE.len_utf8()..];
    }
    if rest.contains(ROW_SLOT_CLOSE) {
        return None;
    }
    if !rest.is_empty() {
        parts.push(RowPart::Static(rest.to_string()));
    }
    Some(())
}

/// Splits a sentinel render into template parts, splicing [`RowPart::ItemIndex`]
/// at the end of the row's opening tag. `None` if a sentinel is malformed or
/// names a read that is not transparent.
pub(in crate::html) fn row_template_parts(html: &str, reads: &[RowRead]) -> Option<Vec<RowPart>> {
    let mut parts = Vec::new();
    if let Some(pos) = open_tag_end(html) {
        push_row_template_parts(&html[..pos], reads, &mut parts)?;
        parts.push(RowPart::ItemIndex);
        push_row_template_parts(&html[pos..], reads, &mut parts)?;
    } else {
        push_row_template_parts(html, reads, &mut parts)?;
    }
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_url_slot_escape_applies_base_path_inside_scope() {
        assert_eq!(SlotEscape::ImageUrl.apply("/images/bath.png"), "/images/bath.png");
        crate::url_base::with_url_base("/apps/site", "html", || {
            assert_eq!(
                SlotEscape::ImageUrl.apply("/images/bath.png"),
                "/apps/site/images/bath.png"
            );
            assert_eq!(
                SlotEscape::ImageUrl.apply("/apps/site/images/bath.png"),
                "/apps/site/images/bath.png"
            );
            assert_eq!(
                SlotEscape::ImageUrl.apply("https://cdn.example/x.png"),
                "https://cdn.example/x.png"
            );
        });
    }
}
