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

//! `sequenceDiagram` parser and `beautiful-mermaid`-parity SVG renderer (`C-7`).

use std::collections::HashMap;

use crate::flowchart::strip_statement_semicolon;
use crate::hit::{CompileNote, HitKind, HitTarget};
use crate::layout::measure_proportional_text_width;
use crate::numfmt::{F0, F1};
use crate::palette::MermaidPalette;
use crate::svg_primitives::{
    decode_mermaid_entities, push_svg_arrow_path, push_svg_line, push_svg_rect, push_svg_text,
    ArrowDir, SvgSink,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SequenceArrowHead {
    Filled,
    Open,
    Cross,
}

#[derive(Debug, Clone)]
struct SequenceParticipant {
    id: String,
    label: String,
    is_actor: bool,
}

#[derive(Debug, Clone)]
enum SequenceStep {
    Message {
        from_i: usize,
        to_i: usize,
        text: String,
        dashed: bool,
        has_arrow_start: bool,
        end_head: SequenceArrowHead,
        seq_num: Option<usize>,
    },
    Note {
        start_i: usize,
        end_i: usize,
        placement: NotePlacement,
        lines: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotePlacement {
    LeftOf,
    RightOf,
    Over,
}

#[derive(Debug, Clone)]
struct SequenceFrame {
    kind: String,
    label: String,
    start_step: usize,
    end_step: usize,
    nesting_depth: usize,
    dividers: Vec<(usize, String, String)>,
}

fn split_note_lines(raw: &str) -> Vec<String> {
    let normalized = raw
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("\\n", "\n");
    let lines: Vec<String> = normalized
        .split('\n')
        .map(|s| decode_mermaid_entities(s.trim()))
        .filter(|s| !s.is_empty())
        .collect();
    if lines.is_empty() {
        vec![String::new()]
    } else {
        lines
    }
}

fn find_sequence_message_arrow(search_head: &str) -> Option<(usize, &'static str)> {
    const NON_X_ARROWS: &[&str] =
        &["<<-->>", "<<->>", "-->>", "->>", "--)", "-)", "-->", "->", "--x"];
    const X_ARROWS: &[&str] = &["-x"];

    let scan_outside_quotes = |arrows: &[&'static str], check_after_x: bool| {
        let bytes = search_head.as_bytes();
        let mut in_quote = false;
        let mut best: Option<(usize, &'static str)> = None;
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'"' {
                in_quote = !in_quote;
                i += 1;
                continue;
            }
            if !in_quote {
                for &arr in arrows {
                    let ab = arr.as_bytes();
                    if i + ab.len() <= bytes.len() && &bytes[i..i + ab.len()] == ab {
                        if check_after_x {
                            let next_b = bytes.get(i + ab.len()).copied();
                            if next_b.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_') {
                                continue;
                            }
                        }
                        if best.is_none_or(|(bp, ba)| i < bp || (i == bp && arr.len() > ba.len())) {
                            best = Some((i, arr));
                        }
                    }
                }
            }
            i += 1;
        }
        best
    };

    scan_outside_quotes(NON_X_ARROWS, false).or_else(|| scan_outside_quotes(X_ARROWS, true))
}

#[allow(clippy::too_many_arguments)]
fn push_sequence_end_marker<S: SvgSink>(
    root_svg: &mut S,
    id: &str,
    tip_x: f64,
    tip_y: f64,
    dir: ArrowDir,
    head: SequenceArrowHead,
    palette: &MermaidPalette,
) {
    match head {
        SequenceArrowHead::Filled => {
            push_svg_arrow_path(root_svg, id, tip_x, tip_y, dir, palette.header_text);
        }
        SequenceArrowHead::Open => {
            let dx = match dir {
                ArrowDir::Right => -7.5,
                ArrowDir::Left => 7.5,
                _ => -7.5,
            };
            let d = format!(
                "M {} {} L {} {} L {} {}",
                F1(tip_x + dx),
                F1(tip_y - 3.2),
                F1(tip_x),
                F1(tip_y),
                F1(tip_x + dx),
                F1(tip_y + 3.2)
            );
            root_svg.push_path(id, &d, "none", Some((palette.header_text, 1.25)), true, true);
        }
        SequenceArrowHead::Cross => {
            let d = format!(
                "M {} {} L {} {} M {} {} L {} {}",
                F1(tip_x - 4.0),
                F1(tip_y - 4.0),
                F1(tip_x + 4.0),
                F1(tip_y + 4.0),
                F1(tip_x - 4.0),
                F1(tip_y + 4.0),
                F1(tip_x + 4.0),
                F1(tip_y - 4.0)
            );
            root_svg.push_path(id, &d, "none", Some((palette.header_text, 1.5)), true, false);
        }
    }
}

/// Compiles a `sequenceDiagram` in-place into `root_svg` and returns `(width, height)` (`C-7`).
/// Matches `beautiful-mermaid` sequence layout and visual styling: borderless canvas, adaptive
/// pairwise actor column spacing, `actor` person icons vs `participant` boxes, open vs filled vs
/// cross arrowheads, circular `autonumber` badges, tight interaction block frames with mitered
/// corner tabs, dog-ear folded notes, and automatic left-margin `shiftX`.
pub(crate) fn compile_sequence_diagram_into_svg<S: SvgSink>(
    root_svg: &mut S,
    prefix: &str,
    lines: &[&str],
    palette: &MermaidPalette,
) -> (f32, f32) {
    let mut participants: Vec<SequenceParticipant> = Vec::new();
    let mut participant_idx: HashMap<String, usize> = HashMap::new();
    let mut steps: Vec<SequenceStep> = Vec::new();
    let mut frames: Vec<SequenceFrame> = Vec::new();
    let mut open_frames: Vec<(String, String, usize, usize, Vec<(usize, String, String)>)> =
        Vec::new();
    let mut active_starts: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    let mut activations: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut autonumber = false;
    let mut next_seq = 1usize;
    let mut seq_step = 1usize;

    let ensure_participant = |id: &str,
                              label: Option<&str>,
                              is_actor_decl: Option<bool>,
                              participants: &mut Vec<SequenceParticipant>,
                              map: &mut HashMap<String, usize>|
     -> usize {
        let clean_id = id.trim().trim_matches('"').to_string();
        if let Some(&idx) = map.get(&clean_id) {
            if let Some(lbl) = label {
                participants[idx].label = decode_mermaid_entities(lbl.trim().trim_matches('"'));
            }
            if let Some(actor_flag) = is_actor_decl {
                participants[idx].is_actor = actor_flag;
            }
            return idx;
        }
        let idx = participants.len();
        let display = decode_mermaid_entities(label.unwrap_or(&clean_id).trim().trim_matches('"'));
        participants.push(SequenceParticipant {
            id: clean_id.clone(),
            label: display,
            is_actor: is_actor_decl.unwrap_or(false),
        });
        map.insert(clean_id, idx);
        idx
    };

    for &line in lines.iter().skip(1) {
        let t = strip_statement_semicolon(line);
        if t.is_empty() || t.starts_with("%%") {
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if lower == "autonumber" || lower.starts_with("autonumber ") {
            let rest = t[10..].trim();
            if rest.eq_ignore_ascii_case("off") {
                autonumber = false;
            } else {
                autonumber = true;
                let mut nums = rest.split_whitespace().filter_map(|tok| tok.parse::<usize>().ok());
                if let Some(start) = nums.next() {
                    next_seq = start;
                }
                if let Some(step_v) = nums.next() {
                    seq_step = step_v.max(1);
                }
            }
            continue;
        }
        if lower.starts_with("title ") || lower.starts_with("title:") {
            continue;
        }
        if lower.starts_with("box ") || lower == "box" {
            continue;
        }
        if let Some((is_actor, rest)) = t
            .strip_prefix("actor ")
            .map(|r| (true, r))
            .or_else(|| t.strip_prefix("participant ").map(|r| (false, r)))
        {
            if let Some(as_pos) = rest.find(" as ") {
                let id = &rest[..as_pos];
                let lbl = &rest[as_pos + 4..];
                ensure_participant(
                    id,
                    Some(lbl),
                    Some(is_actor),
                    &mut participants,
                    &mut participant_idx,
                );
            } else {
                ensure_participant(
                    rest,
                    None,
                    Some(is_actor),
                    &mut participants,
                    &mut participant_idx,
                );
            }
            continue;
        }

        if lower.starts_with("activate ") {
            let target = t[9..].trim();
            if !target.is_empty() {
                let p_idx =
                    ensure_participant(target, None, None, &mut participants, &mut participant_idx);
                let stack = active_starts.entry(p_idx).or_default();
                let depth = stack.len();
                stack.push((steps.len(), depth));
            }
            continue;
        }
        if lower.starts_with("deactivate ") {
            let target = t[11..].trim();
            if !target.is_empty() {
                let p_idx =
                    ensure_participant(target, None, None, &mut participants, &mut participant_idx);
                if let Some((start_s, depth)) = active_starts.get_mut(&p_idx).and_then(|v| v.pop())
                {
                    let end_s = steps.len().saturating_sub(1).max(start_s);
                    activations.push((p_idx, start_s, end_s, depth));
                }
            }
            continue;
        }

        if lower.starts_with("loop ")
            || lower == "loop"
            || lower.starts_with("alt ")
            || lower == "alt"
            || lower.starts_with("opt ")
            || lower == "opt"
            || lower.starts_with("par ")
            || lower == "par"
            || lower.starts_with("critical ")
            || lower == "critical"
            || lower.starts_with("break ")
            || lower == "break"
            || lower.starts_with("rect ")
            || lower == "rect"
        {
            let (kw, lbl) = match t.split_once(char::is_whitespace) {
                Some((k, l)) => (k.trim().to_ascii_lowercase(), decode_mermaid_entities(l.trim())),
                None => (t.to_ascii_lowercase(), String::new()),
            };
            let depth = open_frames.len();
            open_frames.push((kw, lbl, steps.len(), depth, Vec::new()));
            continue;
        }
        if lower.starts_with("else ")
            || lower == "else"
            || lower.starts_with("and ")
            || lower == "and"
            || lower.starts_with("option ")
            || lower == "option"
        {
            if let Some((_, _, _, _, ref mut dividers)) = open_frames.last_mut() {
                let (kw, lbl) = match t.split_once(char::is_whitespace) {
                    Some((k, l)) => {
                        (k.trim().to_ascii_lowercase(), decode_mermaid_entities(l.trim()))
                    }
                    None => (t.to_ascii_lowercase(), String::new()),
                };
                dividers.push((steps.len(), kw, lbl));
            }
            continue;
        }
        if lower == "end" {
            if let Some((kind, label, start_step, nesting_depth, dividers)) = open_frames.pop() {
                if steps.len() > start_step {
                    frames.push(SequenceFrame {
                        kind,
                        label,
                        start_step,
                        end_step: steps.len() - 1,
                        nesting_depth,
                        dividers,
                    });
                }
            }
            continue;
        }

        if lower.starts_with("note ") {
            let after_note = t[5..].trim();
            let after_lower = after_note.to_ascii_lowercase();
            let (placement, target_and_text) = if after_lower.starts_with("left of ") {
                (Some(NotePlacement::LeftOf), after_note[8..].trim())
            } else if after_lower.starts_with("right of ") {
                (Some(NotePlacement::RightOf), after_note[9..].trim())
            } else if after_lower.starts_with("over ") {
                (Some(NotePlacement::Over), after_note[5..].trim())
            } else {
                (None, "")
            };
            if let Some(placement) = placement {
                if let Some((targets, note_text)) = target_and_text.split_once(':') {
                    let mut target_parts = targets.split(',');
                    let first_target = target_parts.next().unwrap_or("").trim();
                    let second_target = target_parts.next().map(str::trim);
                    if !first_target.is_empty() {
                        let start_i = ensure_participant(
                            first_target,
                            None,
                            None,
                            &mut participants,
                            &mut participant_idx,
                        );
                        let end_i = match second_target {
                            Some(sec) if !sec.is_empty() => ensure_participant(
                                sec,
                                None,
                                None,
                                &mut participants,
                                &mut participant_idx,
                            ),
                            _ => start_i,
                        };
                        steps.push(SequenceStep::Note {
                            start_i: start_i.min(end_i),
                            end_i: start_i.max(end_i),
                            placement,
                            lines: split_note_lines(note_text),
                        });
                        continue;
                    }
                }
            }
        }

        let search_head = t.split_once(':').map_or(t, |(before, _)| before);
        if let Some((arrow_pos, arrow)) = find_sequence_message_arrow(search_head) {
            let left = t[..arrow_pos].trim();
            let right_and_msg = t[arrow_pos + arrow.len()..].trim();
            let (raw_right, msg_text) = if let Some(colon_pos) = right_and_msg.find(':') {
                (right_and_msg[..colon_pos].trim(), right_and_msg[colon_pos + 1..].trim())
            } else {
                (right_and_msg, "")
            };
            let activate_target = raw_right.starts_with('+') || raw_right.ends_with('+');
            let deactivate_step = raw_right.starts_with('-') || raw_right.ends_with('-');
            let right = raw_right.trim_matches(['+', '-']).trim();
            if left.is_empty() || right.is_empty() {
                root_svg.record_note(CompileNote::UnreadStatement(t));
                continue;
            }

            let from_i =
                ensure_participant(left, None, None, &mut participants, &mut participant_idx);
            let to_i =
                ensure_participant(right, None, None, &mut participants, &mut participant_idx);
            let dashed = arrow.contains("--");
            let has_arrow_start = arrow.starts_with("<<");
            let end_head = if arrow.ends_with('x') {
                SequenceArrowHead::Cross
            } else if arrow.ends_with(">>") {
                SequenceArrowHead::Filled
            } else {
                SequenceArrowHead::Open
            };
            let cur_step = steps.len();
            let seq_num = if autonumber {
                let s = next_seq;
                next_seq += seq_step;
                Some(s)
            } else {
                None
            };
            steps.push(SequenceStep::Message {
                from_i,
                to_i,
                text: decode_mermaid_entities(msg_text),
                dashed,
                has_arrow_start,
                end_head,
                seq_num,
            });
            if activate_target {
                let stack = active_starts.entry(to_i).or_default();
                let depth = stack.len();
                stack.push((cur_step, depth));
            }
            if deactivate_step {
                if let Some((start_s, depth)) = active_starts.get_mut(&from_i).and_then(|v| v.pop())
                {
                    activations.push((from_i, start_s, cur_step.max(start_s), depth));
                } else if let Some((start_s, depth)) =
                    active_starts.get_mut(&to_i).and_then(|v| v.pop())
                {
                    activations.push((to_i, start_s, cur_step.max(start_s), depth));
                }
            }
        } else {
            root_svg.record_note(CompileNote::UnreadStatement(t));
        }
    }

    while let Some((kind, label, start_step, nesting_depth, dividers)) = open_frames.pop() {
        if steps.len() > start_step {
            frames.push(SequenceFrame {
                kind,
                label,
                start_step,
                end_step: steps.len() - 1,
                nesting_depth,
                dividers,
            });
        }
    }
    let last_step = steps.len().saturating_sub(1);
    for (p_idx, starts) in active_starts {
        for (start_s, depth) in starts {
            activations.push((p_idx, start_s, last_step.max(start_s), depth));
        }
    }

    if participants.is_empty() {
        participants.push(SequenceParticipant {
            id: "Client".to_string(),
            label: "Client".to_string(),
            is_actor: false,
        });
        participants.push(SequenceParticipant {
            id: "Server".to_string(),
            label: "Server".to_string(),
            is_actor: false,
        });
    }

    // Sort frames outermost-first (`nesting_depth` ascending) so outer backgrounds draw first.
    frames.sort_by_key(|f| (f.nesting_depth, f.start_step));

    let n = participants.len();
    let box_w: Vec<f64> = participants
        .iter()
        .map(|p| (measure_proportional_text_width(&p.label, 13.0, 500) + 32.0).max(84.0))
        .collect();

    // Adaptive pairwise column gaps (`sequence/layout.ts`).
    let mut gaps: Vec<f64> = (0..n.saturating_sub(1))
        .map(|i| (box_w[i] / 2.0 + box_w[i + 1] / 2.0 + 28.0).max(140.0))
        .collect();

    for step in &steps {
        match step {
            SequenceStep::Message { from_i, to_i, text, seq_num, .. } if from_i != to_i => {
                let lo = (*from_i).min(*to_i);
                let hi = (*from_i).max(*to_i);
                let lbl_w = if text.is_empty() {
                    0.0
                } else {
                    measure_proportional_text_width(text, 12.0, 400) + 16.0
                };
                let badge_pad = if seq_num.is_some() { 50.0 } else { 32.0 };
                let req = (lbl_w + badge_pad).max(110.0);
                let cur: f64 = gaps[lo..hi].iter().sum();
                if cur < req {
                    let add = (req - cur) / ((hi - lo) as f64);
                    for g in &mut gaps[lo..hi] {
                        *g += add;
                    }
                }
            }
            SequenceStep::Message { from_i, to_i, text, .. }
                if from_i == to_i && *from_i + 1 < n =>
            {
                let lbl_w = if text.is_empty() {
                    0.0
                } else {
                    measure_proportional_text_width(text, 12.0, 400) + 16.0
                };
                let req = (38.0 + lbl_w + box_w[*from_i + 1] / 2.0 + 16.0).max(140.0);
                gaps[*from_i] = gaps[*from_i].max(req);
            }
            _ => {}
        }
    }

    let mut cx: Vec<f64> = Vec::with_capacity(n);
    cx.push(30.0 + box_w[0] / 2.0);
    for i in 0..gaps.len() {
        cx.push(cx[i] + gaps[i]);
    }

    // Precompute note rectangles and tight interaction frame horizontal bounds before `shiftX`.
    let mut note_rects: Vec<Option<(f64, f64, f64)>> = vec![None; steps.len()];
    for (s_idx, step) in steps.iter().enumerate() {
        if let SequenceStep::Note { start_i, end_i, placement, lines } = step {
            let max_line_w = lines
                .iter()
                .map(|l| measure_proportional_text_width(l, 11.0, 400))
                .fold(0.0_f64, f64::max);
            let base_w = (max_line_w + 24.0).max(80.0);
            let h = (lines.len() as f64 * 14.5 + 12.0).max(26.0);
            let (nx, nw) = match placement {
                NotePlacement::LeftOf => {
                    let right_edge = cx[*start_i] - 12.0;
                    (right_edge - base_w, base_w)
                }
                NotePlacement::RightOf => (cx[*end_i] + 12.0, base_w),
                NotePlacement::Over => {
                    let span = (cx[*end_i] - cx[*start_i]).abs();
                    let w = base_w.max(span + 60.0).max(100.0);
                    let mid = (cx[*start_i] + cx[*end_i]) / 2.0;
                    (mid - w / 2.0, w)
                }
            };
            note_rects[s_idx] = Some((nx, nw, h));
        }
    }

    let mut frame_h_bounds: Vec<(f64, f64)> = Vec::with_capacity(frames.len());
    for frame in &frames {
        let max_inner_depth = frames
            .iter()
            .filter(|other| {
                other.nesting_depth > frame.nesting_depth
                    && other.start_step >= frame.start_step
                    && other.end_step <= frame.end_step
            })
            .map(|other| other.nesting_depth)
            .max()
            .unwrap_or(frame.nesting_depth);
        let mut min_a = n.saturating_sub(1);
        let mut max_a = 0usize;
        let mut found = false;
        for step in steps.iter().take(frame.end_step + 1).skip(frame.start_step) {
            match step {
                SequenceStep::Message { from_i, to_i, .. } => {
                    min_a = min_a.min(*from_i).min(*to_i);
                    max_a = max_a.max(*from_i).max(*to_i);
                    found = true;
                }
                SequenceStep::Note { start_i, end_i, .. } => {
                    min_a = min_a.min(*start_i);
                    max_a = max_a.max(*end_i);
                    found = true;
                }
            }
        }
        if !found {
            min_a = 0;
            max_a = n.saturating_sub(1);
        }
        let outer_pad = ((max_inner_depth.saturating_sub(frame.nesting_depth)) as f64) * 8.0;
        let left = cx[min_a] - box_w[min_a] / 2.0 - 14.0 - outer_pad;
        let mut right = cx[max_a] + box_w[max_a] / 2.0 + 14.0 + outer_pad;
        for s_idx in frame.start_step..=frame.end_step {
            if let Some(SequenceStep::Message { from_i, to_i, text, .. }) = steps.get(s_idx) {
                if from_i == to_i {
                    let self_lbl_w = if text.is_empty() {
                        0.0
                    } else {
                        measure_proportional_text_width(text, 12.0, 400) + 12.0
                    };
                    right = right.max(cx[*from_i] + 38.0 + self_lbl_w + 10.0 + outer_pad);
                }
            }
        }
        let tab_w = (measure_proportional_text_width(&frame.kind, 11.0, 600) + 20.0).max(42.0);
        let guard_w = if frame.label.is_empty() {
            0.0
        } else {
            measure_proportional_text_width(&format!("[{}]", frame.label), 11.0, 400) + 20.0
        };
        right = right.max(left + tab_w + guard_w + 16.0);
        frame_h_bounds.push((left, right));
    }

    // Global `shiftX` so `Note left of` and outer frames never clip or overlap actor 0.
    let mut min_x = cx[0] - box_w[0] / 2.0;
    for nr in note_rects.iter().flatten() {
        min_x = min_x.min(nr.0);
    }
    for &(fl, _) in &frame_h_bounds {
        min_x = min_x.min(fl);
    }
    let shift_x = if min_x < 30.0 { 30.0 - min_x } else { 0.0 };
    if shift_x > 0.0 {
        for x in &mut cx {
            *x += shift_x;
        }
        for nr in note_rects.iter_mut().flatten() {
            nr.0 += shift_x;
        }
        for (fl, fr) in &mut frame_h_bounds {
            *fl += shift_x;
            *fr += shift_x;
        }
    }

    let mut max_right = cx[n - 1] + box_w[n - 1] / 2.0;
    for nr in note_rects.iter().flatten() {
        max_right = max_right.max(nr.0 + nr.1);
    }
    for &(_, fr) in &frame_h_bounds {
        max_right = max_right.max(fr);
    }
    for step in &steps {
        if let SequenceStep::Message { from_i, to_i, text, .. } = step {
            if from_i == to_i {
                let lbl_w = if text.is_empty() {
                    0.0
                } else {
                    measure_proportional_text_width(text, 12.0, 400) + 16.0
                };
                max_right = max_right.max(cx[*from_i] + 38.0 + lbl_w);
            }
        }
    }
    let view_width = (max_right + 30.0).max(280.0);

    // Vertical layout
    let header_y = 28.0_f64;
    let has_any_actor = participants.iter().any(|p| p.is_actor);
    let actor_header_h = if has_any_actor { 52.0 } else { 36.0 };
    let msg_start_y = header_y + actor_header_h + 36.0;
    let base_step_h = 44.0_f64;

    let mut extra_before = vec![0.0_f64; steps.len()];
    let mut extra_after = vec![0.0_f64; steps.len()];
    for frame in &frames {
        if frame.start_step < extra_before.len() {
            extra_before[frame.start_step] += 28.0;
        }
        for &(div_step, _, _) in &frame.dividers {
            if div_step < extra_before.len() {
                extra_before[div_step] = extra_before[div_step].max(26.0);
            }
        }
        if frame.end_step < extra_after.len() {
            extra_after[frame.end_step] += 12.0;
        }
    }

    let mut step_y = Vec::with_capacity(steps.len());
    let mut cur_y = msg_start_y;
    for s_idx in 0..steps.len() {
        cur_y += extra_before[s_idx];
        let note_extra = note_rects[s_idx].map_or(0.0, |(_, _, nh)| (nh - 26.0).max(0.0));
        cur_y += note_extra * 0.5;
        step_y.push(cur_y);
        let self_extra = match &steps[s_idx] {
            SequenceStep::Message { from_i, to_i, .. } if from_i == to_i => 10.0,
            _ => 0.0,
        };
        cur_y += base_step_h + note_extra * 0.5 + self_extra + extra_after[s_idx];
    }

    let lifeline_start_y = header_y + actor_header_h;
    let lifeline_end_y = if step_y.is_empty() { msg_start_y + base_step_h } else { cur_y - 12.0 };
    let view_height = (lifeline_end_y + 28.0).max(160.0);

    root_svg.init_root_svg(
        &format!("{prefix}_svg"),
        &format!("0 0 {} {}", F0(view_width), F0(view_height)),
        "xMidYMid meet",
    );

    // 1. Borderless canvas surface (`beautiful-mermaid` parity)
    push_svg_rect(
        root_svg,
        &format!("{prefix}_bg"),
        0.0,
        0.0,
        view_width,
        view_height,
        0.0,
        palette.card_bg,
        "",
        0.0,
    );

    // 2. Lifelines (rendered behind frames, activations, messages, and notes)
    for idx in 0..n {
        push_svg_line(
            root_svg,
            &format!("{prefix}_life_{idx}"),
            cx[idx],
            lifeline_start_y,
            cx[idx],
            lifeline_end_y,
            palette.lifeline,
            0.75,
            Some("6 4"),
        );
    }

    // 3. Tight interaction frames (`loop`, `alt`, `opt`, `par`, `critical`, `break`, `rect`)
    for (f_idx, frame) in frames.iter().enumerate() {
        let (frame_left, frame_right) = frame_h_bounds[f_idx];
        let frame_w = (frame_right - frame_left).max(80.0);
        let same_start_outer_rank = frames
            .iter()
            .filter(|other| {
                other.nesting_depth > frame.nesting_depth
                    && other.start_step == frame.start_step
                    && other.end_step <= frame.end_step
            })
            .map(|other| other.nesting_depth - frame.nesting_depth)
            .max()
            .unwrap_or(0);
        let same_end_outer_rank = frames
            .iter()
            .filter(|other| {
                other.nesting_depth > frame.nesting_depth
                    && other.start_step >= frame.start_step
                    && other.end_step == frame.end_step
            })
            .map(|other| other.nesting_depth - frame.nesting_depth)
            .max()
            .unwrap_or(0);
        let start_y = step_y.get(frame.start_step).copied().unwrap_or(msg_start_y);
        let end_y = step_y.get(frame.end_step).copied().unwrap_or(start_y);
        let top_y = start_y - 30.0 - (same_start_outer_rank as f64) * 26.0;
        let bot_y = end_y + 20.0 + (same_end_outer_rank as f64) * 10.0;
        let frame_fill = if frame.kind == "rect" { palette.subgraph_bg } else { "none" };

        push_svg_rect(
            root_svg,
            &format!("{prefix}_frame_bg_{f_idx}"),
            frame_left,
            top_y,
            frame_w,
            (bot_y - top_y).max(36.0),
            0.0,
            frame_fill,
            palette.node_border,
            1.0,
        );

        if frame.kind != "rect" {
            let tab_w = (measure_proportional_text_width(&frame.kind, 11.0, 600) + 20.0).max(42.0);
            let tab_h = 20.0_f64;
            let miter = 6.0_f64;
            let tab_d = format!(
                "M {} {} L {} {} L {} {} L {} {} L {} {} Z",
                F1(frame_left),
                F1(top_y),
                F1(frame_left + tab_w),
                F1(top_y),
                F1(frame_left + tab_w),
                F1(top_y + tab_h - miter),
                F1(frame_left + tab_w - miter),
                F1(top_y + tab_h),
                F1(frame_left),
                F1(top_y + tab_h)
            );
            root_svg.push_path(
                &format!("{prefix}_frame_tab_{f_idx}"),
                &tab_d,
                palette.subgraph_bg,
                Some((palette.node_border, 1.0)),
                false,
                false,
            );
            push_svg_text(
                root_svg,
                &format!("{prefix}_frame_kw_{f_idx}"),
                frame_left + (tab_w - 2.0) / 2.0,
                top_y + tab_h / 2.0 + 0.5,
                &frame.kind,
                "middle",
                palette.subgraph_text,
                "11",
                "600",
                "'Inter', system-ui, -apple-system, sans-serif",
            );
            if !frame.label.is_empty() {
                push_svg_text(
                    root_svg,
                    &format!("{prefix}_frame_lbl_{f_idx}"),
                    frame_left + tab_w + 8.0,
                    top_y + tab_h / 2.0 + 0.5,
                    &format!("[{}]", frame.label),
                    "start",
                    palette.edge_label_text,
                    "11",
                    "400",
                    "'Inter', system-ui, -apple-system, sans-serif",
                );
            }
        }

        for (d_idx, (div_step, div_kw, div_lbl)) in frame.dividers.iter().enumerate() {
            let div_step_y = step_y.get(*div_step).copied().unwrap_or(start_y);
            let div_y = div_step_y - 22.0;
            push_svg_line(
                root_svg,
                &format!("{prefix}_frame_div_{f_idx}_{d_idx}"),
                frame_left,
                div_y,
                frame_left + frame_w,
                div_y,
                palette.node_border,
                0.75,
                Some("4 4"),
            );
            let banner = if div_lbl.is_empty() {
                format!("[{div_kw}]")
            } else {
                format!("[{div_kw} {div_lbl}]")
            };
            let banner_w = measure_proportional_text_width(&banner, 11.0, 500) + 8.0;
            push_svg_rect(
                root_svg,
                &format!("{prefix}_frame_div_bg_{f_idx}_{d_idx}"),
                frame_left + 8.0,
                div_y + 3.0,
                banner_w,
                15.0,
                2.0,
                palette.card_bg,
                "",
                0.0,
            );
            push_svg_text(
                root_svg,
                &format!("{prefix}_frame_div_lbl_{f_idx}_{d_idx}"),
                frame_left + 12.0,
                div_y + 11.0,
                &banner,
                "start",
                palette.subgraph_text,
                "11",
                "500",
                "'Inter', system-ui, -apple-system, sans-serif",
            );
        }
    }

    // 4. Top Actors & Participants
    for (idx, p) in participants.iter().enumerate() {
        let x = cx[idx];
        let w = box_w[idx];
        if p.is_actor {
            // `beautiful-mermaid` circle-person icon (`r = 14`, head `r = 4.5`, shoulders arc)
            let icon_cy = header_y + 15.0;
            root_svg.push_circle(
                &format!("{prefix}_actor_circle_{idx}"),
                x,
                icon_cy,
                14.0,
                palette.card_bg,
                Some((palette.edge_stroke, 1.25)),
            );
            root_svg.push_circle(
                &format!("{prefix}_actor_head_{idx}"),
                x,
                icon_cy - 3.5,
                4.5,
                "none",
                Some((palette.edge_stroke, 1.25)),
            );
            let shoulders_d = format!(
                "M {} {} C {} {} {} {} {} {}",
                F1(x - 8.0),
                F1(icon_cy + 9.0),
                F1(x - 8.0),
                F1(icon_cy + 3.5),
                F1(x + 8.0),
                F1(icon_cy + 3.5),
                F1(x + 8.0),
                F1(icon_cy + 9.0)
            );
            root_svg.push_path(
                &format!("{prefix}_actor_body_{idx}"),
                &shoulders_d,
                "none",
                Some((palette.edge_stroke, 1.25)),
                true,
                true,
            );
            push_svg_text(
                root_svg,
                &format!("{prefix}_part_txt_{idx}"),
                x,
                header_y + 42.0,
                &p.label,
                "middle",
                palette.node_text,
                "13",
                "500",
                "'Inter', system-ui, -apple-system, sans-serif",
            );
            root_svg.record_hit_target(&HitTarget::new(
                HitKind::Participant,
                &p.id,
                &p.label,
                x - w.max(28.0) / 2.0,
                header_y,
                w.max(28.0),
                actor_header_h,
            ));
        } else {
            let bh = 36.0_f64;
            let by = header_y + (actor_header_h - bh) / 2.0;
            push_svg_rect(
                root_svg,
                &format!("{prefix}_part_box_{idx}"),
                x - w / 2.0,
                by,
                w,
                bh,
                4.0,
                palette.node_bg,
                palette.node_border,
                1.0,
            );
            push_svg_text(
                root_svg,
                &format!("{prefix}_part_txt_{idx}"),
                x,
                by + bh / 2.0 + 0.5,
                &p.label,
                "middle",
                palette.node_text,
                "13",
                "500",
                "'Inter', system-ui, -apple-system, sans-serif",
            );
            root_svg.record_hit_target(&HitTarget::new(
                HitKind::Participant,
                &p.id,
                &p.label,
                x - w / 2.0,
                by,
                w,
                bh,
            ));
        }
    }

    // 5. Activation bars (`10px` wide, `rx = 0`, `+4px` nested depth offset)
    for (a_idx, &(p_idx, start_s, end_s, depth)) in activations.iter().enumerate() {
        let ax = cx[p_idx] + (depth as f64) * 4.0;
        let y_top = step_y.get(start_s).copied().unwrap_or(msg_start_y) - 6.0;
        let y_bot = step_y.get(end_s).copied().unwrap_or(y_top + 12.0) + 8.0;
        push_svg_rect(
            root_svg,
            &format!("{prefix}_act_{a_idx}"),
            ax - 5.0,
            y_top,
            10.0,
            (y_bot - y_top).max(14.0),
            0.0,
            palette.node_bg,
            palette.node_border,
            0.75,
        );
    }

    // 6. Messages & Dog-ear Notes
    let mut message_count = 0usize;
    for (s_idx, step) in steps.iter().enumerate() {
        let y = step_y.get(s_idx).copied().unwrap_or(msg_start_y + (s_idx as f64) * base_step_h);
        match step {
            SequenceStep::Message {
                from_i,
                to_i,
                text,
                dashed,
                has_arrow_start,
                end_head,
                seq_num,
            } => {
                let x1 = cx[*from_i];
                let x2 = cx[*to_i];
                message_count += 1;
                let message_id = format!("message-{message_count}");
                let (hit_x, hit_w, hit_y, hit_h) = if from_i == to_i {
                    (x1, 30.0, y - 12.0, 32.0)
                } else {
                    (x1.min(x2), (x2 - x1).abs(), y - 12.0, 24.0)
                };
                root_svg.record_hit_target(&HitTarget::new(
                    HitKind::Message,
                    &message_id,
                    text,
                    hit_x,
                    hit_y,
                    hit_w,
                    hit_h,
                ));

                if from_i == to_i {
                    let loop_w = 30.0_f64;
                    let loop_h = 20.0_f64;
                    let end_retract = match end_head {
                        SequenceArrowHead::Filled => 6.0,
                        SequenceArrowHead::Open => 1.0,
                        SequenceArrowHead::Cross => 0.0,
                    };
                    let d = format!(
                        "M {} {} L {} {} L {} {} L {} {}",
                        F1(x1),
                        F1(y - 6.0),
                        F1(x1 + loop_w),
                        F1(y - 6.0),
                        F1(x1 + loop_w),
                        F1(y - 6.0 + loop_h),
                        F1(x1 + end_retract),
                        F1(y - 6.0 + loop_h)
                    );
                    root_svg.push_dashed_path(
                        &format!("{prefix}_msg_self_{s_idx}"),
                        &d,
                        "none",
                        Some((palette.edge_stroke, 1.0)),
                        if *dashed { Some("6 4") } else { None },
                        false,
                        false,
                    );
                    push_sequence_end_marker(
                        root_svg,
                        &format!("{prefix}_msg_arr_{s_idx}"),
                        x1,
                        y - 6.0 + loop_h,
                        ArrowDir::Left,
                        *end_head,
                        palette,
                    );
                    if let Some(n_seq) = seq_num {
                        root_svg.push_circle(
                            &format!("{prefix}_msg_seq_bg_{s_idx}"),
                            x1,
                            y - 6.0,
                            8.5,
                            palette.header_text,
                            None,
                        );
                        push_svg_text(
                            root_svg,
                            &format!("{prefix}_msg_seq_txt_{s_idx}"),
                            x1,
                            y - 5.5,
                            &n_seq.to_string(),
                            "middle",
                            palette.card_bg,
                            "9",
                            "600",
                            "'Inter', system-ui, -apple-system, sans-serif",
                        );
                    }
                    if !text.is_empty() {
                        let lbl_w = measure_proportional_text_width(text, 12.0, 400) + 8.0;
                        push_svg_rect(
                            root_svg,
                            &format!("{prefix}_msg_lbl_bg_{s_idx}"),
                            x1 + loop_w + 4.0,
                            y - 4.0,
                            lbl_w,
                            16.0,
                            2.0,
                            palette.card_bg,
                            "",
                            0.0,
                        );
                        push_svg_text(
                            root_svg,
                            &format!("{prefix}_msg_lbl_{s_idx}"),
                            x1 + loop_w + 8.0,
                            y + 4.0,
                            text,
                            "start",
                            palette.message_label_text,
                            "12",
                            "400",
                            "'Inter', system-ui, -apple-system, sans-serif",
                        );
                    }
                } else {
                    let dir = if x2 >= x1 { ArrowDir::Right } else { ArrowDir::Left };
                    let start_dir = if x2 >= x1 { ArrowDir::Left } else { ArrowDir::Right };
                    let dir_sign = if x2 >= x1 { 1.0 } else { -1.0 };
                    let start_retract = if *has_arrow_start { 6.0 } else { 0.0 };
                    let end_retract = match end_head {
                        SequenceArrowHead::Filled => 6.0,
                        SequenceArrowHead::Open => 1.0,
                        SequenceArrowHead::Cross => 0.0,
                    };
                    let line_start_x = x1 + dir_sign * start_retract;
                    let line_end_x = x2 - dir_sign * end_retract;
                    push_svg_line(
                        root_svg,
                        &format!("{prefix}_msg_line_{s_idx}"),
                        line_start_x,
                        y,
                        line_end_x,
                        y,
                        palette.edge_stroke,
                        1.0,
                        if *dashed { Some("6 4") } else { None },
                    );
                    if *has_arrow_start {
                        push_svg_arrow_path(
                            root_svg,
                            &format!("{prefix}_msg_arr_start_{s_idx}"),
                            x1,
                            y,
                            start_dir,
                            palette.header_text,
                        );
                    }
                    push_sequence_end_marker(
                        root_svg,
                        &format!("{prefix}_msg_arr_{s_idx}"),
                        x2,
                        y,
                        dir,
                        *end_head,
                        palette,
                    );
                    if let Some(n_seq) = seq_num {
                        let badge_offset = if *has_arrow_start { 16.0 } else { 14.0 };
                        let badge_cx = x1 + dir_sign * badge_offset;
                        root_svg.push_circle(
                            &format!("{prefix}_msg_seq_bg_{s_idx}"),
                            badge_cx,
                            y,
                            8.5,
                            palette.header_text,
                            None,
                        );
                        push_svg_text(
                            root_svg,
                            &format!("{prefix}_msg_seq_txt_{s_idx}"),
                            badge_cx,
                            y + 0.5,
                            &n_seq.to_string(),
                            "middle",
                            palette.card_bg,
                            "9",
                            "600",
                            "'Inter', system-ui, -apple-system, sans-serif",
                        );
                    }
                    if !text.is_empty() {
                        let mid_x = (x1 + x2) / 2.0;
                        let lbl_w = measure_proportional_text_width(text, 12.0, 400) + 10.0;
                        push_svg_rect(
                            root_svg,
                            &format!("{prefix}_msg_lbl_bg_{s_idx}"),
                            mid_x - lbl_w / 2.0,
                            y - 19.0,
                            lbl_w,
                            15.0,
                            2.0,
                            palette.card_bg,
                            "",
                            0.0,
                        );
                        push_svg_text(
                            root_svg,
                            &format!("{prefix}_msg_lbl_{s_idx}"),
                            mid_x,
                            y - 11.0,
                            text,
                            "middle",
                            palette.message_label_text,
                            "12",
                            "400",
                            "'Inter', system-ui, -apple-system, sans-serif",
                        );
                    }
                }
            }
            SequenceStep::Note { lines, .. } => {
                if let Some((note_x, note_w, note_h)) = note_rects[s_idx] {
                    let note_y = y - note_h / 2.0;
                    let fold = 8.0_f64;
                    let body_d = format!(
                        "M {} {} L {} {} L {} {} L {} {} L {} {} Z",
                        F1(note_x),
                        F1(note_y),
                        F1(note_x + note_w - fold),
                        F1(note_y),
                        F1(note_x + note_w),
                        F1(note_y + fold),
                        F1(note_x + note_w),
                        F1(note_y + note_h),
                        F1(note_x),
                        F1(note_y + note_h)
                    );
                    root_svg.push_path(
                        &format!("{prefix}_note_box_{s_idx}"),
                        &body_d,
                        palette.card_bg,
                        Some((palette.node_border, 0.75)),
                        false,
                        false,
                    );
                    let fold_d = format!(
                        "M {} {} L {} {} L {} {} Z",
                        F1(note_x + note_w - fold),
                        F1(note_y),
                        F1(note_x + note_w - fold),
                        F1(note_y + fold),
                        F1(note_x + note_w),
                        F1(note_y + fold)
                    );
                    root_svg.push_path(
                        &format!("{prefix}_note_fold_{s_idx}"),
                        &fold_d,
                        palette.subgraph_bg,
                        Some((palette.node_border, 0.75)),
                        false,
                        true,
                    );

                    let line_h = 14.5_f64;
                    let total_txt_h = (lines.len().saturating_sub(1) as f64) * line_h;
                    let txt_start_y = y - total_txt_h / 2.0 + 0.5;
                    for (l_i, line_str) in lines.iter().enumerate() {
                        let id = if l_i == 0 {
                            format!("{prefix}_note_txt_{s_idx}")
                        } else {
                            format!("{prefix}_note_txt_{s_idx}_{l_i}")
                        };
                        push_svg_text(
                            root_svg,
                            &id,
                            note_x + note_w / 2.0,
                            txt_start_y + (l_i as f64) * line_h,
                            line_str,
                            "middle",
                            palette.subgraph_text,
                            "11",
                            "400",
                            "'Inter', system-ui, -apple-system, sans-serif",
                        );
                    }
                }
            }
        }
    }

    (view_width as f32, view_height as f32)
}
