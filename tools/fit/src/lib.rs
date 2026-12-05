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

//! `aether fit`: tunes a component's numeric style values against goldens.
//!
//! The author writes structure and behaviour; this searches the numbers. Every
//! numeric style literal -- font sizes, line heights, padding, margins, gaps,
//! insets, widths, heights, corner radii -- is a parameter (see [`params`]).
//! The caller supplies the scorer (render the candidate source, compare it
//! with the goldens, return a similarity percentage), so the same search
//! serves the eval harness, the `aether_fit` CLI and watch mode.
//!
//! The search is a multi-stage coordinate descent:
//! - Pass 0 aligns macro layout with coarse steps, moving spacing before typography, sizes and
//!   radii, and grouping up to four identical values within the same component scope;
//! - Pass 1+ refines every literal individually with fine steps (including post-spacing typography,
//!   bar-height and padding relaxation);
//! - a `fontSize` may also snap to a calibrated type style's size within its scale-proportional
//!   cap;
//! - no value moves further than a per-property cap from what was authored, so it corrects
//!   measurements rather than redesigning;
//! - it stops once the score clears the target by a margin (going further overfits to pixels),
//!   after a fine pass that finds nothing, or at its render and time budget.
//!
//! Structure, text, colours and logic are never touched: a draft whose layout
//! is wrong plateaus below the target, and the result says so.

pub mod native;
pub mod params;
pub mod pixel;
pub mod presets;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use params::{
    find_params, find_params_dart, find_params_kt, find_params_swift, format_number,
    is_dart_source, is_kotlin_source, is_swift_source, rewrite, Kind, Param,
};

/// How far and how long to search.
#[derive(Clone, Debug)]
pub struct FitOptions {
    /// The similarity to reach, in percent.
    pub target: f64,
    /// How far past `target` to keep going before stopping.
    pub margin: f64,
    /// The most candidate renders (cached repeats are free).
    pub max_renders: usize,
    /// The wall-time limit.
    pub max_time: Duration,
    /// Calibrated type-style font sizes a `fontSize` may snap to.
    pub snap_font_sizes: Vec<f64>,
    /// The smallest improvement that counts as a better candidate.
    pub min_gain: f64,
    /// The score of the unmodified source, if the caller already has it.
    pub start_score: Option<f64>,
    /// Keep font sizes on whole points (or a calibrated `snap_font_sizes` value): no `13.5`
    /// sizes tuned to the fast preview's glyph widths. For standalone code scored by Aether's
    /// renderer, whose text metrics only approximate SF Pro / Roboto.
    pub integer_font_sizes: bool,
    /// Called after every candidate render (MCP `notifications/progress`, CLI status lines).
    pub progress: Option<ProgressSink>,
    /// Set to stop the search after the current render ([`Stop::Cancelled`]).
    pub cancel: Option<Arc<AtomicBool>>,
}

/// What a fit reports after each candidate render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitProgress {
    /// Candidate renders so far in this pass.
    pub renders: usize,
    /// This pass's render budget.
    pub max_renders: usize,
    /// The best score seen so far in this pass.
    pub best: f64,
    /// Time spent in this pass.
    pub elapsed: Duration,
}

/// A [`FitOptions::progress`] callback.
#[derive(Clone)]
pub struct ProgressSink(pub Arc<dyn Fn(&FitProgress) + Send + Sync>);

impl ProgressSink {
    pub fn new(f: impl Fn(&FitProgress) + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }
}

impl std::fmt::Debug for ProgressSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ProgressSink")
    }
}

impl FitOptions {
    /// Whether [`Self::cancel`] is set.
    pub fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed))
    }
}

impl Default for FitOptions {
    fn default() -> Self {
        Self {
            target: 92.0,
            margin: 1.5,
            max_renders: 120,
            max_time: Duration::from_secs(20),
            snap_font_sizes: Vec::new(),
            min_gain: 0.05,
            start_score: None,
            integer_font_sizes: false,
            progress: None,
            cancel: None,
        }
    }
}

/// One literal the fit changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// 1-based source line.
    pub line: usize,
    /// The style property.
    pub key: String,
    /// The authored value.
    pub old: f64,
    /// The fitted value.
    pub new: f64,
}

/// Why the search stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The score cleared `target + margin` (or already did).
    Reached,
    /// A full pass found no better value.
    Plateaued,
    /// The render or time budget ran out.
    Budget,
    /// [`FitOptions::cancel`] was set.
    Cancelled,
}

/// The outcome of a fit.
#[derive(Clone, Debug)]
pub struct FitResult {
    /// The fitted source (identical to the input when nothing changed).
    pub source: String,
    /// Score of the input.
    pub start: f64,
    /// Score of `source`.
    pub best: f64,
    /// The literals that changed, in source order.
    pub changes: Vec<Change>,
    /// Candidate renders used (excluding the start score if supplied).
    pub renders: usize,
    /// Wall time spent.
    pub elapsed: Duration,
    /// How many numeric style literals were considered.
    pub considered: usize,
    /// Why the search stopped.
    pub stop: Stop,
}

impl FitResult {
    /// One `file:line: key old -> new` line per change.
    pub fn change_lines(&self, file: &str) -> Vec<String> {
        self.changes
            .iter()
            .map(|c| {
                format!(
                    "{file}:{}: {} {} -> {}",
                    c.line,
                    c.key,
                    format_number(c.old),
                    format_number(c.new)
                )
            })
            .collect()
    }

    /// Like [`FitResult::change_lines`], but identical moves share a line:
    /// `file:25,61,88: fontSize 12 -> 11.5`.
    pub fn grouped_change_lines(&self, file: &str) -> Vec<String> {
        let mut groups: Vec<(&Change, Vec<usize>)> = Vec::new();
        for c in &self.changes {
            match groups
                .iter_mut()
                .find(|(g, _)| g.key == c.key && g.old == c.old && g.new == c.new)
            {
                Some((_, lines)) => lines.push(c.line),
                None => groups.push((c, vec![c.line])),
            }
        }
        groups
            .into_iter()
            .map(|(c, lines)| {
                let lines: Vec<String> = lines.iter().map(usize::to_string).collect();
                format!(
                    "{file}:{}: {} {} -> {}",
                    lines.join(","),
                    c.key,
                    format_number(c.old),
                    format_number(c.new)
                )
            })
            .collect()
    }
}

/// Why a fit could not run.
#[derive(Clone, Debug, PartialEq)]
pub enum FitError {
    /// The source does not parse.
    Parse(String),
    /// The scorer could not score the unmodified source (it fails to compile
    /// or render).
    Unscorable,
    /// [`FitOptions::cancel`] was set before the start score (a render) was known.
    Cancelled,
}

impl std::fmt::Display for FitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FitError::Parse(e) => write!(f, "{e}"),
            FitError::Unscorable => write!(f, "the component does not compile or render"),
            FitError::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for FitError {}

/// Font sizes of the measured type styles in an `aether inspect`
/// `CALIBRATION.md` (lines like `` - `TS1`: `fontSize: 16`, ... ``).
pub fn calibrated_font_sizes(calibration_md: &str) -> Vec<f64> {
    let mut sizes: Vec<f64> = calibration_md
        .lines()
        .filter(|l| l.trim_start().starts_with("- `TS"))
        .filter_map(|l| {
            let rest = &l[l.find("`fontSize: ")? + "`fontSize: ".len()..];
            rest[..rest.find('`')?].trim().parse::<f64>().ok()
        })
        .collect();
    sizes.sort_by(|a, b| a.total_cmp(b));
    sizes.dedup();
    sizes
}

/// Tunes `src`'s numeric style literals to maximise `scorer`.
///
/// `scorer` renders a candidate source and returns its similarity in percent,
/// or `None` if the candidate fails to compile or render (such candidates are
/// skipped).
pub fn fit(
    src: &str,
    scorer: &mut dyn FnMut(&str) -> Option<f64>,
    opts: &FitOptions,
) -> Result<FitResult, FitError> {
    let began = Instant::now();
    let params = find_params(src).map_err(FitError::Parse)?;
    // Cancelled before the start score is known: scoring it would take a render.
    if opts.cancelled() && opts.start_score.is_none() {
        return Err(FitError::Cancelled);
    }
    let mut search = Search {
        scorer,
        cache: HashMap::new(),
        renders: 0,
        best_seen: opts.start_score.unwrap_or(f64::NEG_INFINITY),
        progress: opts.progress.clone(),
        max_renders: opts.max_renders,
        began,
    };
    let start = match opts.start_score {
        Some(s) => s,
        None => search.score(src).ok_or(FitError::Unscorable)?,
    };
    search.cache.insert(src.to_string(), Some(start));

    let mut values: Vec<f64> = params.iter().map(|p| p.value).collect();
    let mut best = start;
    let goal = opts.target + opts.margin;
    let out_of_budget =
        |renders: usize| renders >= opts.max_renders || began.elapsed() >= opts.max_time;

    let coarse_groups = coarse_moves(&params);
    let fine_groups = single_moves(&params);
    let mut stop = Stop::Reached;
    if best < goal {
        stop = Stop::Plateaued;
        let mut pass_idx = 0usize;
        let mut improved = true;
        'passes: while improved || pass_idx == 1 {
            improved = false;
            let is_coarse = pass_idx == 0;
            let active_moves = if is_coarse { &coarse_groups } else { &fine_groups };
            pass_idx += 1;

            for group in active_moves {
                if best >= goal {
                    stop = Stop::Reached;
                    break 'passes;
                }
                if opts.cancelled() {
                    stop = Stop::Cancelled;
                    break 'passes;
                }
                if out_of_budget(search.renders) {
                    stop = Stop::Budget;
                    break 'passes;
                }
                let lead = &params[group[0]];
                let current = values[group[0]];
                let mut deltas: Vec<f64> = if is_coarse {
                    lead.kind.coarse_deltas(current).to_vec()
                } else {
                    lead.kind.deltas().to_vec()
                };
                if lead.kind == Kind::FontSize {
                    if opts.integer_font_sizes {
                        // Whole-point targets only: `14.5 -> 14 / 15`, `14 -> 13 / 15 / 12 / 16`.
                        deltas.retain(|d| ((current + d) - (current + d).round()).abs() < 1e-9);
                        for target in [current.floor(), current.ceil()] {
                            let d = target - current;
                            if d.abs() > 1e-9 {
                                deltas.push(d);
                            }
                        }
                    }
                    let font_cap = lead.kind.cap(lead.value);
                    deltas.extend(
                        opts.snap_font_sizes
                            .iter()
                            .filter(|s| (**s - lead.value).abs() <= font_cap + 1e-9)
                            .map(|s| s - current)
                            .filter(|d| d.abs() > 1e-9),
                    );
                }
                if !is_coarse {
                    deltas.sort_by(|a, b| a.abs().total_cmp(&b.abs()).then(a.total_cmp(b)));
                }
                deltas.dedup_by(|a, b| (*a - *b).abs() < 1e-9);

                let mut chosen: Option<(f64, f64)> = None;
                for d in deltas {
                    let Some(cand) = shifted(&params, &values, group, d) else {
                        continue;
                    };
                    let sim = search.score(&rewrite(src, &params, &cand));
                    let bar = chosen.map_or(best, |(_, s)| s) + opts.min_gain;
                    if let Some(sim) = sim.filter(|s| *s > bar) {
                        chosen = Some((d, sim));
                    }
                    if out_of_budget(search.renders) || opts.cancelled() {
                        break;
                    }
                }
                if let Some((d, sim)) = chosen {
                    for &i in group {
                        values[i] += d;
                    }
                    best = sim;
                    improved = true;
                }
            }
            if best >= goal {
                stop = Stop::Reached;
                break 'passes;
            }
        }
        if opts.cancelled() {
            stop = Stop::Cancelled;
        }
    }

    let changes = params
        .iter()
        .zip(&values)
        .filter(|(p, v)| (p.value - **v).abs() > 1e-9)
        .map(|(p, v)| Change { line: p.line, key: p.key.clone(), old: p.value, new: *v })
        .collect();
    Ok(FitResult {
        source: rewrite(src, &params, &values),
        start,
        best,
        changes,
        renders: search.renders,
        elapsed: began.elapsed(),
        considered: params.len(),
        stop,
    })
}

/// Infers a deterministic mock export scale (`px` per `dp`) when the caller omitted `density`.
///
/// Uses only the mock filename, pixel dimensions, and any explicit root container width/height
/// in `params` — never reading external sidecar files — and returns `(density, source_label)`.
pub fn infer_mock_density(
    golden_path: &std::path::Path,
    width_px: u32,
    height_px: u32,
    params: &[Param],
) -> (f32, &'static str) {
    if let Some(stem) = golden_path.file_stem().and_then(|s| s.to_str()) {
        let lower = stem.to_ascii_lowercase();
        for (suffix, scale) in [
            ("@4x", 4.0_f32),
            ("_4x", 4.0),
            ("@3x", 3.0),
            ("_3x", 3.0),
            ("@2x", 2.0),
            ("_2x", 2.0),
            ("@1.5x", 1.5),
            ("_1.5x", 1.5),
            ("@1x", 1.0),
            ("_1x", 1.0),
        ] {
            if lower.ends_with(suffix) {
                return (scale, "filename_suffix");
            }
        }
    }

    if width_px > 0 && height_px > 0 {
        let first_w =
            params.iter().find(|p| p.key == "width" && p.value >= 180.0).map(|p| p.value as f32);
        let first_h =
            params.iter().find(|p| p.key == "height" && p.value >= 120.0).map(|p| p.value as f32);
        if let Some(w_dp) = first_w {
            let ratio = width_px as f32 / w_dp;
            for scale in [1.0_f32, 1.5, 2.0, 2.5, 3.0, 4.0] {
                if (ratio - scale).abs() <= 0.02 {
                    let h_ok = first_h.is_none_or(|h_dp| {
                        let hr = height_px as f32 / h_dp;
                        (hr - scale).abs() <= 0.03 || h_dp < 160.0
                    });
                    if h_ok {
                        return (scale, "source_viewport");
                    }
                }
            }
        }

        let portrait = height_px > width_px;
        if portrait && matches!(width_px, 1080 | 1170 | 1179 | 1206 | 1284 | 1290 | 1320) {
            return (3.0, "device_width");
        }
        if portrait && matches!(width_px, 720 | 750 | 780 | 828) {
            return (2.0, "device_width");
        }
        if matches!(width_px, 320 | 360 | 375 | 390 | 393 | 412 | 414 | 428 | 430) {
            return (1.0, "device_width");
        }
    }

    (1.5, "default")
}

/// Two-stage alignment-guided coordinate descent:
/// 1. **Stage A (Guidance Alignment, up to 70% of budget):** optimizes the shift- and mass-aware
///    guidance score (`eval(src).1`) across coarse groups and one fine pass so misplaced
///    containers, titles, hero numbers and bars move smoothly into the `±2px` pixel basin without
///    destructive pre-alignment shrinkage.
/// 2. **Stage B (Strict Pixel Polish, remaining budget):** polishes every individual literal
///    against the exact strict score (`eval(src).0`), returning the candidate with the highest
///    strict score seen across the entire run (`best >= start` guaranteed).
pub fn fit_guided(
    src: &str,
    eval: &mut dyn FnMut(&str) -> Option<(f64, f64)>,
    opts: &FitOptions,
) -> Result<FitResult, FitError> {
    let began = Instant::now();
    let params = find_params(src).map_err(FitError::Parse)?;
    if opts.cancelled() {
        return Err(FitError::Cancelled);
    }

    struct GuidedSearch<'f> {
        eval: &'f mut dyn FnMut(&str) -> Option<(f64, f64)>,
        cache: HashMap<String, Option<(f64, f64)>>,
        renders: usize,
        best_strict: f64,
        best_strict_values: Vec<f64>,
        progress: Option<ProgressSink>,
        max_renders: usize,
        began: Instant,
    }

    impl GuidedSearch<'_> {
        fn score(&mut self, candidate: &str, cand_vals: Option<&[f64]>) -> Option<(f64, f64)> {
            if let Some(hit) = self.cache.get(candidate) {
                return *hit;
            }
            let pair = (self.eval)(candidate);
            self.renders += 1;
            self.cache.insert(candidate.to_string(), pair);
            if let Some((s, _)) = pair {
                if s > self.best_strict + 1e-9 {
                    self.best_strict = s;
                    if let Some(cv) = cand_vals {
                        self.best_strict_values.clear();
                        self.best_strict_values.extend_from_slice(cv);
                    }
                }
            }
            if let Some(sink) = &self.progress {
                (sink.0)(&FitProgress {
                    renders: self.renders,
                    max_renders: self.max_renders,
                    best: self.best_strict,
                    elapsed: self.began.elapsed(),
                });
            }
            pair
        }
    }

    let mut values: Vec<f64> = params.iter().map(|p| p.value).collect();
    let mut gsearch = GuidedSearch {
        eval,
        cache: HashMap::new(),
        renders: 0,
        best_strict: f64::NEG_INFINITY,
        best_strict_values: values.clone(),
        progress: opts.progress.clone(),
        max_renders: opts.max_renders,
        began,
    };

    let (start_strict, start_guidance) = gsearch.score(src, None).ok_or(FitError::Unscorable)?;
    gsearch.best_strict = start_strict;

    let goal = opts.target + opts.margin;
    let out_of_budget = |r: usize| r >= opts.max_renders || began.elapsed() >= opts.max_time;
    let coarse_render_cap = ((opts.max_renders * 7) / 10).max(1);
    let guidance_min_gain = (opts.min_gain * 0.4).max(0.015);

    let coarse_groups = coarse_moves(&params);
    let fine_groups = single_moves(&params);
    let mut stop = Stop::Reached;

    if gsearch.best_strict < goal {
        stop = Stop::Plateaued;

        // Stage A: Guidance-scored macro alignment (Pass 0 coarse + Pass 1 fine singles).
        let mut cur_guidance = start_guidance;
        let mut cur_strict_at_guidance = start_strict;
        for stage_a_pass in 0..2usize {
            let is_coarse = stage_a_pass == 0;
            let groups = if is_coarse { &coarse_groups } else { &fine_groups };
            let mut pass_moved = false;
            for group in groups {
                if gsearch.best_strict >= goal {
                    stop = Stop::Reached;
                    break;
                }
                if opts.cancelled() {
                    stop = Stop::Cancelled;
                    break;
                }
                if out_of_budget(gsearch.renders) || gsearch.renders >= coarse_render_cap {
                    break;
                }
                let lead = &params[group[0]];
                let current = values[group[0]];
                let mut deltas: Vec<f64> = if is_coarse {
                    lead.kind.coarse_deltas(current).to_vec()
                } else {
                    lead.kind.deltas().to_vec()
                };
                if lead.kind == Kind::FontSize {
                    if opts.integer_font_sizes {
                        deltas.retain(|d| ((current + d) - (current + d).round()).abs() < 1e-9);
                        for target in [current.floor(), current.ceil()] {
                            let d = target - current;
                            if d.abs() > 1e-9 {
                                deltas.push(d);
                            }
                        }
                    }
                    let font_cap = lead.kind.cap(lead.value);
                    deltas.extend(
                        opts.snap_font_sizes
                            .iter()
                            .filter(|s| (**s - lead.value).abs() <= font_cap + 1e-9)
                            .map(|s| s - current)
                            .filter(|d| d.abs() > 1e-9),
                    );
                }
                if !is_coarse {
                    deltas.sort_by(|a, b| a.abs().total_cmp(&b.abs()).then(a.total_cmp(b)));
                }
                deltas.dedup_by(|a, b| (*a - *b).abs() < 1e-9);

                let mut chosen: Option<(f64, f64, f64)> = None;
                for d in deltas {
                    let Some(cand) = shifted(&params, &values, group, d) else {
                        continue;
                    };
                    if let Some((s, g)) = gsearch.score(&rewrite(src, &params, &cand), Some(&cand))
                    {
                        let bar = chosen.map_or(cur_guidance, |(_, _, cg)| cg) + guidance_min_gain;
                        if g > bar {
                            chosen = Some((d, s, g));
                        }
                    }
                    if out_of_budget(gsearch.renders)
                        || gsearch.renders >= coarse_render_cap
                        || opts.cancelled()
                    {
                        break;
                    }
                }
                if let Some((d, s, g)) = chosen {
                    for &i in group {
                        values[i] += d;
                    }
                    cur_guidance = g;
                    cur_strict_at_guidance = s;
                    pass_moved = true;
                }
            }
            if gsearch.best_strict >= goal
                || opts.cancelled()
                || out_of_budget(gsearch.renders)
                || gsearch.renders >= coarse_render_cap
                || !pass_moved
            {
                break;
            }
        }

        // Seed Stage B from Stage A's aligned state unless it regressed strict similarity markedly
        // relative to the best strict state seen so far.
        let mut cur_strict = if cur_strict_at_guidance + 1.5 >= gsearch.best_strict {
            cur_strict_at_guidance
        } else {
            values.clone_from(&gsearch.best_strict_values);
            gsearch.best_strict
        };

        // Stage B: Strict pixel polish over all individual parameters.
        let mut improved = true;
        'polish: while improved
            && gsearch.best_strict < goal
            && !opts.cancelled()
            && !out_of_budget(gsearch.renders)
        {
            improved = false;
            for group in &fine_groups {
                if gsearch.best_strict >= goal {
                    stop = Stop::Reached;
                    break 'polish;
                }
                if opts.cancelled() {
                    stop = Stop::Cancelled;
                    break 'polish;
                }
                if out_of_budget(gsearch.renders) {
                    stop = Stop::Budget;
                    break 'polish;
                }
                let lead = &params[group[0]];
                let current = values[group[0]];
                let mut deltas: Vec<f64> = lead.kind.deltas().to_vec();
                if lead.kind == Kind::FontSize {
                    if opts.integer_font_sizes {
                        deltas.retain(|d| ((current + d) - (current + d).round()).abs() < 1e-9);
                        for target in [current.floor(), current.ceil()] {
                            let d = target - current;
                            if d.abs() > 1e-9 {
                                deltas.push(d);
                            }
                        }
                    }
                    let font_cap = lead.kind.cap(lead.value);
                    deltas.extend(
                        opts.snap_font_sizes
                            .iter()
                            .filter(|s| (**s - lead.value).abs() <= font_cap + 1e-9)
                            .map(|s| s - current)
                            .filter(|d| d.abs() > 1e-9),
                    );
                }
                deltas.sort_by(|a, b| a.abs().total_cmp(&b.abs()).then(a.total_cmp(b)));
                deltas.dedup_by(|a, b| (*a - *b).abs() < 1e-9);

                let mut chosen: Option<(f64, f64)> = None;
                for d in deltas {
                    let Some(cand) = shifted(&params, &values, group, d) else {
                        continue;
                    };
                    if let Some((s, _)) = gsearch.score(&rewrite(src, &params, &cand), Some(&cand))
                    {
                        let bar = chosen.map_or(cur_strict, |(_, cs)| cs) + opts.min_gain;
                        if s > bar {
                            chosen = Some((d, s));
                        }
                    }
                    if out_of_budget(gsearch.renders) || opts.cancelled() {
                        break;
                    }
                }
                if let Some((d, s)) = chosen {
                    for &i in group {
                        values[i] += d;
                    }
                    cur_strict = s;
                    improved = true;
                }
            }

            if !improved
                && gsearch.best_strict < goal
                && !opts.cancelled()
                && !out_of_budget(gsearch.renders)
            {
                if let Some((cand, s)) = try_coupled_vertical_move(
                    src,
                    &params,
                    &values,
                    cur_strict,
                    opts,
                    &mut |c, cv| {
                        let st = gsearch.score(c, Some(cv)).map(|(s, _)| s);
                        let done = out_of_budget(gsearch.renders) || opts.cancelled();
                        (st, done)
                    },
                ) {
                    values = cand;
                    cur_strict = s;
                    improved = true;
                }
            }
        }

        if gsearch.best_strict >= goal {
            stop = Stop::Reached;
        } else if opts.cancelled() {
            stop = Stop::Cancelled;
        } else if out_of_budget(gsearch.renders) {
            stop = Stop::Budget;
        }
    }

    let changes = params
        .iter()
        .zip(&gsearch.best_strict_values)
        .filter(|(p, v)| (p.value - **v).abs() > 1e-9)
        .map(|(p, v)| Change { line: p.line, key: p.key.clone(), old: p.value, new: *v })
        .collect();
    Ok(FitResult {
        source: rewrite(src, &params, &gsearch.best_strict_values),
        start: start_strict,
        best: gsearch.best_strict,
        changes,
        renders: gsearch.renders,
        elapsed: began.elapsed(),
        considered: params.len(),
        stop,
    })
}

/// Unlocks coupled `(child size/fontSize, container vertical spacing)` local optima when
/// single-parameter coordinate descent plateaus: if Stage A expanded `gap` or vertical padding to
/// compensate for undersized text or bar heights, growing the text/bar alone pushes siblings below
/// it out of alignment unless `gap` or vertical padding steps back down simultaneously.
fn try_coupled_vertical_move(
    src: &str,
    params: &[Param],
    values: &[f64],
    cur_strict: f64,
    opts: &FitOptions,
    score_fn: &mut dyn FnMut(&str, &[f64]) -> (Option<f64>, bool),
) -> Option<(Vec<f64>, f64)> {
    let anchors: Vec<usize> = params
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            matches!(
                p.key.as_str(),
                "gap" | "paddingTop" | "paddingBottom" | "paddingVertical" | "padding"
            )
        })
        .map(|(i, _)| i)
        .take(4)
        .collect();
    if anchors.is_empty() {
        return None;
    }

    for (p_idx, p) in params.iter().enumerate() {
        let is_target = (p.kind == Kind::FontSize && p.value >= 14.0) || p.key == "height";
        if !is_target {
            continue;
        }
        let cur = values[p_idx];
        let mut deltas: Vec<f64> = vec![2.0, 4.0, -2.0, -4.0, 6.0];
        if p.kind == Kind::FontSize {
            let font_cap = p.kind.cap(p.value);
            deltas.extend(
                opts.snap_font_sizes
                    .iter()
                    .filter(|s| (**s - p.value).abs() <= font_cap + 1e-9)
                    .map(|s| *s - cur)
                    .filter(|d| d.abs() >= 1.5),
            );
            if opts.integer_font_sizes {
                deltas.retain(|d| ((cur + d) - (cur + d).round()).abs() < 1e-9);
            }
        }
        deltas.dedup_by(|a, b| (*a - *b).abs() < 1e-9);

        for d in deltas {
            let Some(step1) = shifted(params, values, &[p_idx], d) else {
                continue;
            };
            for &a_idx in &anchors {
                if a_idx == p_idx {
                    continue;
                }
                let a_key = params[a_idx].key.as_str();
                let comps: &[f64] = if a_key == "gap" {
                    if d > 0.0 {
                        &[-1.0, -2.0]
                    } else {
                        &[1.0, 2.0]
                    }
                } else if d > 0.0 {
                    &[-2.0, -4.0]
                } else {
                    &[2.0, 4.0]
                };
                for &comp in comps {
                    let Some(cand) = shifted(params, &step1, &[a_idx], comp) else {
                        continue;
                    };
                    let (sim, stop_now) = score_fn(&rewrite(src, params, &cand), &cand);
                    if let Some(s) = sim.filter(|s| *s > cur_strict + opts.min_gain) {
                        return Some((cand, s));
                    }
                    if stop_now {
                        return None;
                    }
                }
            }
        }
    }
    None
}

/// A two-speed fit ([`fit_hybrid`]): a coarse pass scored by Aether's fast renderer, then a
/// fine pass scored by the native renderer.
#[derive(Clone, Debug)]
pub struct HybridFit {
    /// The coarse pass, when one ran.
    pub coarse: Option<FitResult>,
    /// The fine pass, from the coarse result.
    pub fine: FitResult,
    /// Both passes as one result against the input: `start` is the fine scorer's score of the
    /// input, `best` its score of the final source, `changes` every literal that moved.
    pub combined: FitResult,
}

/// Fits `src` in two passes: `coarse` (Aether's renderer, ~1 ms a candidate) gets close, then
/// `fine` (a native renderer, ~0.1–1 s a candidate) polishes typography and control metrics with
/// a small budget. With no `coarse` pass this is [`fit`] with `fine`, plus the combined report.
pub fn fit_hybrid(
    src: &str,
    coarse: Option<(&mut dyn FnMut(&str) -> Option<f64>, &FitOptions)>,
    fine: &mut dyn FnMut(&str) -> Option<f64>,
    fine_opts: &FitOptions,
) -> Result<HybridFit, FitError> {
    let began = Instant::now();
    let native_start = fine(src).ok_or(FitError::Unscorable)?;
    let coarse_result = match coarse {
        Some((scorer, opts)) => Some(fit(src, scorer, opts)?),
        None => None,
    };
    let mid = coarse_result.as_ref().map_or(src, |r| r.source.as_str());
    let mut opts = fine_opts.clone();
    // Cancelled during the coarse pass: no more native renders (the fine pass then stops at
    // once, reporting [`Stop::Cancelled`]).
    let cancelled = fine_opts.cancelled();
    opts.start_score =
        Some(if !cancelled && coarse_result.as_ref().is_some_and(|r| r.source != src) {
            fine(mid).ok_or(FitError::Unscorable)?
        } else {
            native_start
        });
    let fine_result = fit(mid, fine, &opts)?;
    let params_before = find_params(src).map_err(FitError::Parse)?;
    let params_after = find_params(&fine_result.source).map_err(FitError::Parse)?;
    let changes = if params_before.len() == params_after.len() {
        params_before
            .iter()
            .zip(&params_after)
            .filter(|(a, b)| (a.value - b.value).abs() > 1e-9)
            .map(|(a, b)| Change { line: a.line, key: a.key.clone(), old: a.value, new: b.value })
            .collect()
    } else {
        coarse_result
            .iter()
            .flat_map(|r| r.changes.iter().cloned())
            .chain(fine_result.changes.iter().cloned())
            .collect()
    };
    let combined = FitResult {
        source: fine_result.source.clone(),
        start: native_start,
        best: fine_result.best,
        changes,
        renders: coarse_result.as_ref().map_or(0, |r| r.renders) + fine_result.renders + 1,
        elapsed: began.elapsed(),
        considered: params_before.len(),
        stop: fine_result.stop,
    };
    Ok(HybridFit { coarse: coarse_result, fine: fine_result, combined })
}

struct Search<'f> {
    scorer: &'f mut dyn FnMut(&str) -> Option<f64>,
    cache: HashMap<String, Option<f64>>,
    renders: usize,
    best_seen: f64,
    progress: Option<ProgressSink>,
    max_renders: usize,
    began: Instant,
}

impl Search<'_> {
    fn score(&mut self, candidate: &str) -> Option<f64> {
        if let Some(s) = self.cache.get(candidate) {
            return *s;
        }
        let s = (self.scorer)(candidate);
        self.renders += 1;
        self.cache.insert(candidate.to_string(), s);
        if let Some(v) = s {
            self.best_seen = self.best_seen.max(v);
        }
        if let Some(sink) = &self.progress {
            (sink.0)(&FitProgress {
                renders: self.renders,
                max_renders: self.max_renders,
                best: self.best_seen,
                elapsed: self.began.elapsed(),
            });
        }
        s
    }
}

/// Maximum size of a coupled shared-value group in the coarse pass: couples
/// genuinely repeated siblings (2–4 metric tiles or buttons in one component)
/// without locking 6–8 coincidental body labels across a whole screen together.
const MAX_COUPLED_GROUP_LEN: usize = 4;

/// Semantic pass ordering for a parameter:
/// 0. Macro container spacing (`>= 8dp`) aligns outer card padding and section gaps first.
/// 1. Display/title typography (`fontSize >= 14`) and control/bar sizes (`Size`) claim their
///    intrinsic row heights before micro chip paddings can steal vertical slack.
/// 2. Body/caption typography (`fontSize < 14`) and `LineHeight`.
/// 3. Micro insets/gaps (`< 8dp`).
/// 4. Corner radii (`Radius`).
fn param_stage_order(p: &Param) -> u8 {
    match p.kind {
        Kind::Spacing | Kind::TailwindSpacing if p.value.abs() >= 8.0 => 0,
        Kind::FontSize if p.value >= 14.0 => 1,
        Kind::Size | Kind::TailwindSize => 2,
        Kind::FontSize | Kind::LineHeight => 3,
        Kind::Spacing | Kind::TailwindSpacing => 4,
        Kind::Radius | Kind::TailwindRadius => 5,
    }
}

/// Coarse-pass move schedule: orders groups by [`param_stage_order`], moving same-scope
/// identical values (`2..=4` occurrences) together before singletons of the same tier.
fn coarse_moves(params: &[Param]) -> Vec<Vec<usize>> {
    let mut raw_groups: Vec<Vec<usize>> = Vec::new();
    for (i, p) in params.iter().enumerate() {
        match raw_groups.iter_mut().find(|g| {
            let q = &params[g[0]];
            q.scope == p.scope && q.key == p.key && (q.value - p.value).abs() < 1e-9
        }) {
            Some(g) => g.push(i),
            None => raw_groups.push(vec![i]),
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for g in raw_groups {
        if g.len() <= MAX_COUPLED_GROUP_LEN {
            groups.push(g);
        } else {
            // Too many coincidental matches: tune individually instead of coupling all at once.
            groups.extend(g.into_iter().map(|i| vec![i]));
        }
    }
    groups.sort_by_key(|g| {
        let lead = &params[g[0]];
        let is_single = usize::from(g.len() == 1);
        (param_stage_order(lead), is_single, usize::MAX - g.len(), g[0])
    });
    groups
}

/// Fine-pass move schedule: every literal on its own, ordered by [`param_stage_order`]
/// then source order.
fn single_moves(params: &[Param]) -> Vec<Vec<usize>> {
    let mut singles: Vec<Vec<usize>> = (0..params.len()).map(|i| vec![i]).collect();
    singles.sort_by_key(|g| (param_stage_order(&params[g[0]]), g[0]));
    singles
}

/// `values` with every literal in `group` moved by `d`, or `None` if that
/// breaks a cap, collapses readable text/bars, or flips a value's sign.
fn shifted(params: &[Param], values: &[f64], group: &[usize], d: f64) -> Option<Vec<f64>> {
    let mut cand = values.to_vec();
    for &i in group {
        let p = &params[i];
        let v = values[i] + d;
        if (p.value >= 0.0 && v < 0.0) || (v - p.value).abs() > p.kind.cap(p.value) + 1e-9 {
            return None;
        }
        match p.kind {
            Kind::FontSize if p.value >= 8.0 && v < 8.0 => return None,
            Kind::LineHeight if p.value >= 10.0 && v < 10.0 => return None,
            Kind::Size | Kind::TailwindSize if p.value >= 3.0 && v < 2.0 => return None,
            Kind::TailwindSpacing | Kind::TailwindSize => {
                if v > 96.0 || (v - v.round()).abs() > 1e-9 {
                    return None;
                }
            }
            Kind::TailwindRadius => {
                if params::tailwind_radius_class(v).is_none() {
                    return None;
                }
            }
            _ => {}
        }
        cand[i] = v;
    }
    Some(cand)
}

/// Host:port of the live `kotlin_daemon` (`AETHER_KOTLIN_DAEMON_URL`, or
/// `127.0.0.1:9090`).
pub fn kotlin_daemon_addr() -> String {
    let raw = std::env::var("AETHER_KOTLIN_DAEMON_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "127.0.0.1:9090".to_string());
    let without_scheme = raw
        .trim()
        .strip_prefix("http://")
        .or_else(|| raw.trim().strip_prefix("https://"))
        .unwrap_or(raw.trim());
    without_scheme.split('/').next().unwrap_or("127.0.0.1:9090").to_string()
}

/// Compiles an Aether Kotlin (`.kt`) source string to `UIScreen` protobuf
/// bytes in-process via `aether_compose_compiler` using the requested profile
/// (`"parity"`, `"strict"`, or `"permissive"`).
pub fn compile_kotlin_with_profile(
    src: &str,
    layout_path: &str,
    profile_name: &str,
) -> Result<Vec<u8>, String> {
    use aether_compose_compiler::diag::{ComposeCompilerProfile, ComposeDiagnosticSink};
    use aether_compose_compiler::{compile_compose_str, ComposeCompileOptions};
    use std::path::Path;

    let profile = match profile_name {
        "permissive" => ComposeCompilerProfile::Permissive,
        "parity" => ComposeCompilerProfile::Parity,
        _ => ComposeCompilerProfile::Strict,
    };
    let path = Path::new(layout_path);
    let resolve_dir =
        path.parent().filter(|p| !p.as_os_str().is_empty() && p.exists()).map(Path::to_path_buf);
    let opts =
        ComposeCompileOptions { profile, scripting: true, resolve_dir, ..Default::default() };
    let mut sink = ComposeDiagnosticSink::new();
    match compile_compose_str(src, path, &opts, &mut sink) {
        Ok(bytes) => Ok(bytes),
        Err(err) => {
            let text = sink.to_text();
            if !text.trim().is_empty() {
                Err(text.trim().to_string())
            } else {
                Err(err.to_string())
            }
        }
    }
}

/// Compiles an Aether Kotlin (`.kt`) source string to `UIScreen` protobuf
/// bytes in-process via `aether_compose_compiler`.
pub fn compile_kotlin_via_daemon(src: &str, layout_path: &str) -> Result<Vec<u8>, String> {
    compile_kotlin_with_profile(src, layout_path, "strict")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
export default function EvalComponent() {
  return (
    <Box style={{ gap: 6, padding: 12 }}>
      <Text style={{ fontSize: 18, lineHeight: 24 }}>Title</Text>
      <Text style={{ fontSize: 18 }}>Subtitle</Text>
      <Box style={{ width: 100, borderRadius: 8 }} />
    </Box>
  );
}
"#;

    /// The value of the `n`th literal for `key` in `src`.
    fn value(src: &str, key: &str, n: usize) -> f64 {
        find_params(src)
            .expect("parses")
            .into_iter()
            .filter(|p| p.key == key)
            .nth(n)
            .map_or(f64::NAN, |p| p.value)
    }

    /// A synthetic score with a known optimum: fontSize 16, gap 4, width 104.
    fn synthetic(src: &str) -> Option<f64> {
        let err = (value(src, "fontSize", 0) - 16.0).abs()
            + (value(src, "fontSize", 1) - 16.0).abs()
            + (value(src, "gap", 0) - 4.0).abs()
            + (value(src, "width", 0) - 104.0).abs() / 4.0;
        Some(100.0 - 2.0 * err)
    }

    fn unbounded() -> FitOptions {
        FitOptions {
            target: 100.0,
            margin: 0.0,
            max_renders: 10_000,
            max_time: Duration::from_secs(60),
            ..Default::default()
        }
    }

    #[test]
    fn finds_the_known_optimum() {
        let mut scorer = synthetic;
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        assert_eq!(value(&r.source, "fontSize", 0), 16.0);
        assert_eq!(value(&r.source, "fontSize", 1), 16.0);
        assert_eq!(value(&r.source, "gap", 0), 4.0);
        assert_eq!(value(&r.source, "width", 0), 104.0);
        assert!((r.best - 100.0).abs() < 1e-9);
        assert_eq!(r.stop, Stop::Reached);
        assert!(r.changes.iter().any(|c| c.key == "fontSize" && c.line == 5 && c.new == 16.0));
        // Nothing else moved.
        assert_eq!(value(&r.source, "padding", 0), 12.0);
        assert_eq!(value(&r.source, "lineHeight", 0), 24.0);
    }

    #[test]
    fn shared_values_move_together_first() {
        let mut calls: Vec<String> = Vec::new();
        let mut scorer = |s: &str| {
            calls.push(s.to_string());
            synthetic(s)
        };
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        // Macro spacing (`padding: 12`) runs before typography; then the first `fontSize`
        // candidate moves both `fontSize: 18`s together.
        assert!(
            value(&calls[1], "padding", 0) != 12.0 || value(&calls[1], "gap", 0) != 6.0,
            "spacing probes first"
        );
        assert_eq!(value(&calls[1], "fontSize", 0), 18.0);
        let first_fs =
            calls.iter().find(|c| value(c, "fontSize", 0) != 18.0).expect("probes fontSize");
        assert_eq!(value(first_fs, "fontSize", 0), value(first_fs, "fontSize", 1));
        assert!(r.renders < 60, "used {} renders", r.renders);
    }

    #[test]
    fn respects_caps() {
        // The optimum is far away; every value stays within its proportional cap.
        let mut scorer = |s: &str| {
            Some(
                100.0 - (value(s, "fontSize", 0) - 8.0).abs() - (value(s, "width", 0) - 10.0).abs(),
            )
        };
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        assert_eq!(value(&r.source, "fontSize", 0), 12.0); // 18 - cap(18)=6
        assert_eq!(value(&r.source, "width", 0), 80.0); // 100 - cap(100)=20
        assert_eq!(r.stop, Stop::Plateaued);
    }

    #[test]
    fn reports_progress_after_every_render() {
        use std::sync::Mutex;
        let seen: Arc<Mutex<Vec<FitProgress>>> = Arc::default();
        let sink_seen = seen.clone();
        let opts = FitOptions {
            progress: Some(ProgressSink::new(move |p| sink_seen.lock().unwrap().push(*p))),
            ..unbounded()
        };
        let mut scorer = synthetic;
        let r = fit(SRC, &mut scorer, &opts).expect("fits");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), r.renders, "one report per render");
        assert!(seen.windows(2).all(|w| w[1].renders == w[0].renders + 1));
        assert!(seen.windows(2).all(|w| w[1].best >= w[0].best), "best never drops");
        assert_eq!(seen.last().map(|p| p.best), Some(r.best));
        assert!(seen.iter().all(|p| p.max_renders == 10_000));
    }

    #[test]
    fn cancelling_stops_the_search_and_keeps_the_best_so_far() {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let mut calls = 0;
        let mut scorer = |s: &str| {
            calls += 1;
            if calls == 4 {
                flag.store(true, Ordering::Relaxed);
            }
            synthetic(s)
        };
        let opts = FitOptions { cancel: Some(cancel.clone()), ..unbounded() };
        let r = fit(SRC, &mut scorer, &opts).expect("fits");
        assert_eq!(r.stop, Stop::Cancelled);
        assert!(r.renders <= 4, "kept rendering after the cancel: {}", r.renders);
        assert!(r.best >= r.start);

        // Already cancelled: no render at all.
        let mut never = |_: &str| -> Option<f64> { panic!("rendered after a cancel") };
        assert_eq!(fit(SRC, &mut never, &opts).unwrap_err(), FitError::Cancelled);
        let with_start = FitOptions { start_score: Some(50.0), ..opts };
        let r = fit(SRC, &mut never, &with_start).expect("no render needed");
        assert_eq!((r.stop, r.renders, r.source.as_str()), (Stop::Cancelled, 0, SRC));
    }

    #[test]
    fn a_cancelled_hybrid_fit_skips_the_native_pass() {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let mut coarse = |s: &str| {
            flag.store(true, Ordering::Relaxed);
            synthetic(s)
        };
        let mut native_calls = 0;
        let mut fine = |s: &str| {
            native_calls += 1;
            synthetic(s)
        };
        let opts = FitOptions { cancel: Some(cancel), ..unbounded() };
        let coarse_opts = opts.clone();
        let r = fit_hybrid(SRC, Some((&mut coarse, &coarse_opts)), &mut fine, &opts).expect("fits");
        assert_eq!(r.combined.stop, Stop::Cancelled);
        assert_eq!(native_calls, 1, "only the native start score was rendered");
    }

    #[test]
    fn stops_at_target_plus_margin() {
        let mut scorer = synthetic;
        let opts = FitOptions { target: 92.0, margin: 1.5, ..unbounded() };
        let r = fit(SRC, &mut scorer, &opts).expect("fits");
        assert!(r.best >= 93.5);
        assert!(r.best < 100.0, "kept going past the margin: {}", r.best);
        assert_eq!(r.stop, Stop::Reached);
    }

    #[test]
    fn snaps_font_sizes_to_calibrated_styles() {
        // The measured size is 15.25, off the 0.5 step grid.
        let mut scorer = |s: &str| {
            Some(
                100.0
                    - (value(s, "fontSize", 0) - 15.25).abs()
                    - (value(s, "fontSize", 1) - 15.25).abs(),
            )
        };
        let src17 = SRC.replace("fontSize: 18", "fontSize: 17");
        let stepped = fit(&src17, &mut scorer, &unbounded()).expect("fits");
        assert_ne!(value(&stepped.source, "fontSize", 0), 15.25);
        let opts = FitOptions { snap_font_sizes: vec![15.25], ..unbounded() };
        let snapped = fit(&src17, &mut scorer, &opts).expect("fits");
        assert_eq!(value(&snapped.source, "fontSize", 0), 15.25);
        // Snapping reaches across the former 2sp wall (18 -> 15.25), but stays bounded by `cap(26)
        // = 9` (min 17).
        let medium = fit(SRC, &mut scorer, &opts).expect("fits");
        assert_eq!(value(&medium.source, "fontSize", 0), 15.25);
        let src26 = SRC.replace("fontSize: 18", "fontSize: 26");
        let far = fit(&src26, &mut scorer, &opts).expect("fits");
        assert_eq!(value(&far.source, "fontSize", 0), 17.0);
    }

    #[test]
    fn aligns_spacing_before_typography_to_avoid_destructive_shrinkage() {
        // Simulates EV Supercharger: when `padding` is far from 20, shrinking `fontSize` (30 -> 26)
        // spuriously scores higher because unaligned glyphs clash with the dark card; once
        // `padding` aligns near 20, the true hero `fontSize: 40` and bar `height: 14` score 100.
        let card = r#"
export default function EvCard() {
  return (
    <Box style={{ padding: 12, gap: 8 }}>
      <Text style={{ fontSize: 30 }}>82%</Text>
      <Box style={{ height: 8 }} />
    </Box>
  );
}
"#;
        let mut scorer = |s: &str| {
            let pad = value(s, "padding", 0);
            let gap = value(s, "gap", 0);
            let fs = value(s, "fontSize", 0);
            let h = value(s, "height", 0);
            let aligned = (pad - 20.0).abs() <= 2.0 && (gap - 14.0).abs() <= 2.0;
            if !aligned {
                // Before alignment: reward moving pad->20 and gap->14, but penalize larger
                // glyphs/bars!
                Some(
                    60.0 - (pad - 20.0).abs() * 1.5
                        - (gap - 14.0).abs() * 1.5
                        - (fs - 20.0).max(0.0) * 0.4
                        - (h - 4.0).max(0.0) * 0.4,
                )
            } else {
                Some(
                    100.0
                        - (pad - 20.0).abs() * 2.0
                        - (gap - 14.0).abs() * 2.0
                        - (fs - 40.0).abs() * 1.5
                        - (h - 14.0).abs() * 1.5,
                )
            }
        };
        let r = fit(card, &mut scorer, &unbounded()).expect("fits");
        assert_eq!(value(&r.source, "padding", 0), 20.0);
        assert_eq!(value(&r.source, "gap", 0), 14.0);
        assert_eq!(value(&r.source, "fontSize", 0), 40.0);
        assert_eq!(value(&r.source, "height", 0), 14.0);
    }

    #[test]
    fn integer_font_sizes_never_land_on_half_points() {
        // The preview's optimum is 16.5; standalone fitting stops at a whole size.
        let mut scorer = |s: &str| Some(100.0 - (value(s, "fontSize", 0) - 16.5).abs() * 4.0);
        let free = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        assert_eq!(value(&free.source, "fontSize", 0), 16.5);
        let opts = FitOptions { integer_font_sizes: true, ..unbounded() };
        let whole = fit(SRC, &mut scorer, &opts).expect("fits");
        let size = value(&whole.source, "fontSize", 0);
        assert_eq!(size.fract(), 0.0, "{size}");
        assert!(size == 16.0 || size == 17.0, "{size}");
    }

    #[test]
    fn hybrid_fit_coarse_then_fine() {
        // The coarse scorer is a proxy whose optimum is 15; the fine (native) scorer's is 16.
        let mut coarse = |s: &str| Some(100.0 - (value(s, "fontSize", 0) - 15.0).abs() * 4.0);
        let mut fine = |s: &str| Some(100.0 - (value(s, "fontSize", 0) - 16.0).abs() * 4.0);
        let src17 = SRC.replace("fontSize: 18", "fontSize: 17");
        let opts = unbounded();
        let r = fit_hybrid(&src17, Some((&mut coarse, &opts)), &mut fine, &opts).expect("fits");
        assert_eq!(value(&r.coarse.as_ref().expect("coarse").source, "fontSize", 0), 15.0);
        assert_eq!(value(&r.combined.source, "fontSize", 0), 16.0);
        assert!(r.combined.best >= r.combined.start);
        assert!(
            r.combined.changes.iter().all(|c| c.old == 17.0 && c.new == 16.0),
            "{:?}",
            r.combined.changes
        );
        let native_only = fit_hybrid(&src17, None, &mut fine, &opts).expect("fits");
        assert!(native_only.coarse.is_none());
        assert_eq!(value(&native_only.combined.source, "fontSize", 0), 16.0);
    }

    #[test]
    fn honours_the_render_budget() {
        let mut scorer = synthetic;
        let opts = FitOptions { max_renders: 5, ..unbounded() };
        let r = fit(SRC, &mut scorer, &opts).expect("fits");
        assert!(r.renders <= 5 + 1, "used {} renders", r.renders);
        assert_eq!(r.stop, Stop::Budget);
    }

    #[test]
    fn already_at_target_changes_nothing() {
        let mut scorer = |_: &str| Some(97.0);
        let r = fit(SRC, &mut scorer, &FitOptions::default()).expect("fits");
        assert_eq!(r.source, SRC);
        assert!(r.changes.is_empty());
        assert_eq!(r.renders, 1);
        assert_eq!(r.stop, Stop::Reached);
    }

    #[test]
    fn uses_a_supplied_start_score() {
        let mut scorer = |_: &str| Some(50.0);
        let opts = FitOptions { start_score: Some(95.0), ..Default::default() };
        let r = fit(SRC, &mut scorer, &opts).expect("fits");
        assert_eq!(r.renders, 0);
        assert_eq!(r.start, 95.0);
    }

    #[test]
    fn reports_unscorable_and_unparsable_sources() {
        let mut never = |_: &str| None;
        assert_eq!(fit(SRC, &mut never, &FitOptions::default()).err(), Some(FitError::Unscorable));
        let mut scorer = synthetic;
        assert!(matches!(
            fit("const x = {", &mut scorer, &FitOptions::default()),
            Err(FitError::Parse(_))
        ));
    }

    #[test]
    fn skips_candidates_that_fail_to_render() {
        let mut scorer = |s: &str| {
            if value(s, "gap", 0) < 6.0 {
                None
            } else {
                synthetic(s)
            }
        };
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        assert_eq!(value(&r.source, "gap", 0), 6.0);
        assert_eq!(value(&r.source, "fontSize", 0), 16.0);
    }

    #[test]
    fn formats_change_lines() {
        let mut scorer = synthetic;
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        let lines = r.change_lines("EvalComponent.tsx");
        assert!(lines.contains(&"EvalComponent.tsx:5: fontSize 18 -> 16".to_string()), "{lines:?}");
        assert!(lines.contains(&"EvalComponent.tsx:4: gap 6 -> 4".to_string()), "{lines:?}");
    }

    #[test]
    fn groups_identical_changes() {
        let mut scorer = synthetic;
        let r = fit(SRC, &mut scorer, &unbounded()).expect("fits");
        let lines = r.grouped_change_lines("A.tsx");
        assert!(lines.contains(&"A.tsx:5,6: fontSize 18 -> 16".to_string()), "{lines:?}");
        assert_eq!(lines.len(), r.changes.len() - 1);
    }

    #[test]
    fn parses_calibrated_font_sizes() {
        let md = "## Type Styles\n  - `TS1`: `fontSize: 16`, `fontWeight: 500` (title)\n  - `TS2`: `fontSize: 13.5`?, x\n  - `TS3`: `fontSize: 16`, y\nother `fontSize: 99`\n";
        assert_eq!(calibrated_font_sizes(md), vec![13.5, 16.0]);
    }

    #[test]
    fn fit_guided_escapes_flat_strict_basin_and_polishes_strict() {
        let card = r#"
export default function Card() {
  return (
    <Box style={{ padding: 12 }}>
      <Text style={{ fontSize: 30 }}>82%</Text>
    </Box>
  );
}
"#;
        // Strict similarity is completely flat (50%) when `padding` is >2dp from 20,
        // while `guidance` slopes smoothly toward `padding = 20, fontSize = 40`.
        // Strict optimum sits at `fontSize = 39.5` vs guidance `40.0`: Stage B polishes to `39.5`.
        let mut eval = |s: &str| {
            let pad = value(s, "padding", 0);
            let fs = value(s, "fontSize", 0);
            let strict = if (pad - 20.0).abs() <= 2.0 {
                100.0 - (pad - 20.0).abs() * 3.0 - (fs - 39.5).abs() * 2.0
            } else {
                50.0
            };
            let guidance = 95.0 - (pad - 20.0).abs() * 1.5 - (fs - 40.0).abs() * 0.8;
            Some((strict, guidance))
        };
        let r = fit_guided(card, &mut eval, &unbounded()).expect("guided fit");
        assert_eq!(value(&r.source, "padding", 0), 20.0);
        assert_eq!(value(&r.source, "fontSize", 0), 39.5);
        assert!((r.best - 100.0).abs() < 1e-9);
    }

    #[test]
    fn infers_density_from_suffix_viewport_and_device_width() {
        use std::path::Path;
        let params = find_params(
            "export default function C() { return <Box style={{ width: 380, height: 240 }} />; }",
        )
        .unwrap();
        assert_eq!(
            infer_mock_density(Path::new("card@2x.png"), 760, 480, &params),
            (2.0, "filename_suffix")
        );
        assert_eq!(
            infer_mock_density(Path::new("initial.png"), 570, 360, &params),
            (1.5, "source_viewport")
        );
        assert_eq!(
            infer_mock_density(Path::new("screen.png"), 1170, 2532, &[]),
            (3.0, "device_width")
        );
        assert_eq!(
            infer_mock_density(Path::new("lesson.png"), 390, 900, &[]),
            (1.0, "device_width")
        );
    }

    #[test]
    fn fit_guided_unlocks_coupled_size_and_gap_basin() {
        let card = r#"
export default function Card() {
  return (
    <Box style={{ gap: 16 }}>
      <Box style={{ height: 10 }} />
    </Box>
  );
}
"#;
        // Total vertical budget (`2 * gap + height`) must stay near 42 for bottom alignment,
        // while the bar height itself wants to be 14 (`gap = 14, height = 14`). Single-param
        // moves from `(gap=16, height=10)` increase `2*gap + height` away from 42 and lose score;
        // coupled `(height +4, gap -2)` unlocks `(14, 14)` in one step.
        let mut eval = |s: &str| {
            let g = value(s, "gap", 0);
            let h = value(s, "height", 0);
            let total_err = (2.0 * g + h - 42.0).abs();
            let strict = 100.0 - total_err * 4.0 - (h - 14.0).abs() * 1.5;
            Some((strict, strict))
        };
        let r = fit_guided(card, &mut eval, &unbounded()).expect("coupled guided fit");
        assert_eq!(value(&r.source, "gap", 0), 14.0);
        assert_eq!(value(&r.source, "height", 0), 14.0);
        assert!((r.best - 100.0).abs() < 1e-9);
    }
}
