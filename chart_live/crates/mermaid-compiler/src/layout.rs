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

//! Cycle-safe topological Sugiyama-lite layered graph layout and edge routing (`C-6`).

use std::collections::HashMap;

use crate::hit::{ClickDirective, CompileNote, HitKind, HitTarget, Outline};
use crate::numfmt::{round_half_away, F0};
use crate::palette::MermaidPalette;
use crate::svg_primitives::{
    node_hit_outline, push_flowchart_node_shape, push_svg_arrow_path,
    push_svg_orthogonal_edge_path, push_svg_rect, push_svg_text, ArrowDir, FlowchartNode,
    FlowchartShape, SvgSink,
};

#[derive(Debug, Clone)]
pub(crate) struct ParsedEdge {
    pub from_idx: usize,
    pub to_idx: usize,
    pub edge_label: String,
    pub dashed: bool,
    pub thick: bool,
    pub has_arrow_start: bool,
    pub has_arrow_end: bool,
    pub invisible: bool,
    pub custom_stroke: Option<String>,
    pub custom_stroke_width: Option<f64>,
    /// The id the author gave the edge (`e1` in `A e1@--> B`).
    pub id: Option<String>,
}

/// Assigns cycle-safe topological ranks (`0..max_rank`) to `nodes` based on `edges` (`C-6`).
pub(crate) fn assign_topological_ranks(node_count: usize, edges: &[ParsedEdge]) -> Vec<usize> {
    if node_count == 0 {
        return Vec::new();
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    let mut in_degree: Vec<usize> = vec![0; node_count];

    for edge in edges {
        let (u, v) = if edge.has_arrow_start && edge.has_arrow_end && edge.from_idx > edge.to_idx {
            (edge.to_idx, edge.from_idx)
        } else {
            (edge.from_idx, edge.to_idx)
        };
        if u != v && !adj[u].contains(&v) {
            adj[u].push(v);
            preds[v].push(u);
            in_degree[v] += 1;
        }
    }

    let mut ranks = vec![0usize; node_count];
    let mut visited = vec![false; node_count];
    let mut queue = std::collections::VecDeque::new();

    for (u, &deg) in in_degree.iter().enumerate() {
        if deg == 0 {
            queue.push_back(u);
        }
    }

    let mut processed = 0usize;
    while processed < node_count {
        if let Some(u) = queue.pop_front() {
            if visited[u] {
                continue;
            }
            visited[u] = true;
            processed += 1;
            for &v in &adj[u] {
                if !visited[v] {
                    ranks[v] = ranks[v].max(ranks[u] + 1);
                    in_degree[v] = in_degree[v].saturating_sub(1);
                    if in_degree[v] == 0 {
                        queue.push_back(v);
                    }
                }
            }
        } else if let Some(cycle_entry) = (0..node_count).find(|&i| !visited[i]) {
            let max_pred_rank = preds[cycle_entry]
                .iter()
                .filter(|&&p| visited[p])
                .map(|&p| ranks[p] + 1)
                .max()
                .unwrap_or(0);
            ranks[cycle_entry] = ranks[cycle_entry].max(max_pred_rank);
            queue.push_back(cycle_entry);
        } else {
            break;
        }
    }

    ranks
}

/// Assigns cycle-safe topological ranks (`0..max_rank`) to `nodes` based on `edges`, partitioning
/// `subgraph` clusters into disjoint contiguous rank bands so different subgraphs never share a
/// layer or overlap bounding boxes (`C-6`).
pub(crate) fn assign_subgraph_aware_ranks(
    node_count: usize,
    node_subgraphs: &[Option<&str>],
    edges: &[ParsedEdge],
) -> Vec<usize> {
    if node_count == 0 || node_subgraphs.iter().all(|s| s.is_none()) {
        return assign_topological_ranks(node_count, edges);
    }

    struct Cluster<'a> {
        sg_name: Option<&'a str>,
        members: Vec<usize>,
        first_node_idx: usize,
    }

    let mut clusters: Vec<Cluster<'_>> = Vec::new();
    let mut node_to_cluster = vec![0usize; node_count];

    for (u, &sg_opt) in node_subgraphs.iter().enumerate().take(node_count) {
        if let Some(sg) = sg_opt {
            if let Some(existing_idx) = clusters.iter().position(|c| c.sg_name == Some(sg)) {
                clusters[existing_idx].members.push(u);
                node_to_cluster[u] = existing_idx;
            } else {
                let c_idx = clusters.len();
                clusters.push(Cluster { sg_name: Some(sg), members: vec![u], first_node_idx: u });
                node_to_cluster[u] = c_idx;
            }
        } else {
            let c_idx = clusters.len();
            clusters.push(Cluster { sg_name: None, members: vec![u], first_node_idx: u });
            node_to_cluster[u] = c_idx;
        }
    }

    let mut cluster_edges: Vec<ParsedEdge> = Vec::new();
    for edge in edges {
        let cu = node_to_cluster[edge.from_idx];
        let cv = node_to_cluster[edge.to_idx];
        if cu != cv {
            cluster_edges.push(ParsedEdge {
                from_idx: cu,
                to_idx: cv,
                edge_label: String::new(),
                dashed: false,
                thick: false,
                has_arrow_start: edge.has_arrow_start,
                has_arrow_end: edge.has_arrow_end,
                invisible: false,
                custom_stroke: None,
                custom_stroke_width: None,
                id: None,
            });
        }
    }

    let cluster_ranks = assign_topological_ranks(clusters.len(), &cluster_edges);
    let max_cluster_rank = cluster_ranks.iter().copied().max().unwrap_or(0);

    let mut ranks = vec![0usize; node_count];
    let mut global_rank_offset = 0usize;

    for cr in 0..=max_cluster_rank {
        let mut cr_clusters: Vec<usize> =
            (0..clusters.len()).filter(|&c_idx| cluster_ranks[c_idx] == cr).collect();
        cr_clusters.sort_by_key(|&c_idx| clusters[c_idx].first_node_idx);

        let mut ungrouped_assigned_rank: Option<usize> = None;
        for c_idx in cr_clusters {
            let cluster = &clusters[c_idx];
            if cluster.sg_name.is_none() {
                let r = *ungrouped_assigned_rank.get_or_insert_with(|| {
                    let assigned = global_rank_offset;
                    global_rank_offset += 1;
                    assigned
                });
                for &u in &cluster.members {
                    ranks[u] = r;
                }
            } else if cluster.members.len() == 1 {
                ranks[cluster.members[0]] = global_rank_offset;
                global_rank_offset += 1;
            } else {
                let mut local_edges: Vec<ParsedEdge> = Vec::new();
                for edge in edges {
                    if node_to_cluster[edge.from_idx] == c_idx
                        && node_to_cluster[edge.to_idx] == c_idx
                    {
                        if let (Some(lu), Some(lv)) = (
                            cluster.members.iter().position(|&m| m == edge.from_idx),
                            cluster.members.iter().position(|&m| m == edge.to_idx),
                        ) {
                            local_edges.push(ParsedEdge {
                                from_idx: lu,
                                to_idx: lv,
                                edge_label: String::new(),
                                dashed: false,
                                thick: false,
                                has_arrow_start: edge.has_arrow_start,
                                has_arrow_end: edge.has_arrow_end,
                                invisible: false,
                                custom_stroke: None,
                                custom_stroke_width: None,
                                id: None,
                            });
                        }
                    }
                }
                let local_ranks = assign_topological_ranks(cluster.members.len(), &local_edges);
                let local_max = local_ranks.iter().copied().max().unwrap_or(0);
                for (lu, &u) in cluster.members.iter().enumerate() {
                    ranks[u] = global_rank_offset + local_ranks[lu];
                }
                global_rank_offset += local_max + 1;
            }
        }
    }

    ranks
}

/// Aligns nodes in `layer` along the cross-axis toward the barycenter of their connected upstream
/// parent nodes (`ranks[p] < r` when `!is_reversed`, or `ranks[p] > r` when `is_reversed`), while
/// preserving non-overlapping `gap` separation and clamping within `[margin, span_limit - margin]`.
///
/// When `compact_subgraph` is `true` (matching `beautiful-mermaid`'s
/// `LEFT_RIGHT_CONSTRAINT_LOCKING` subgraph compaction), all nodes in the layer stay packed with
/// `gap` spacing and shift together as a single rigid unit so their connected centroids align with
/// upstream parent centroids.
#[allow(clippy::too_many_arguments)]
fn align_layer_to_parent_centers(
    layer: &[usize],
    r: usize,
    ranks: &[usize],
    edges: &[ParsedEdge],
    node_coords: &mut [(f64, f64)],
    node_dims: &[(f64, f64)],
    is_horizontal: bool,
    is_reversed: bool,
    compact_subgraph: bool,
    span_limit: f64,
    gap: f64,
    margin: f64,
) {
    let n = layer.len();
    if n == 0 {
        return;
    }

    let is_upstream = |p_rank: usize| -> bool {
        if is_reversed {
            p_rank > r
        } else {
            p_rank < r
        }
    };

    let mut targets: Vec<Option<f64>> = Vec::with_capacity(n);
    let mut parent_min_edge = f64::INFINITY;
    let mut parent_max_edge = f64::NEG_INFINITY;
    for &u in layer {
        let mut parent_centers: Vec<f64> = Vec::new();
        for edge in edges {
            let p_opt = if edge.to_idx == u && is_upstream(ranks[edge.from_idx]) {
                Some(edge.from_idx)
            } else if edge.from_idx == u && is_upstream(ranks[edge.to_idx]) {
                Some(edge.to_idx)
            } else {
                None
            };
            if let Some(p) = p_opt {
                let (p_lo, p_hi) = if is_horizontal {
                    (node_coords[p].1, node_coords[p].1 + node_dims[p].1)
                } else {
                    (node_coords[p].0, node_coords[p].0 + node_dims[p].0)
                };
                parent_min_edge = parent_min_edge.min(p_lo);
                parent_max_edge = parent_max_edge.max(p_hi);
                let c = (p_lo + p_hi) / 2.0;
                if !parent_centers.iter().any(|&existing| (existing - c).abs() < 0.5) {
                    parent_centers.push(c);
                }
            }
        }
        if parent_centers.is_empty() {
            targets.push(None);
        } else {
            parent_centers.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let mean = parent_centers.iter().sum::<f64>() / (parent_centers.len() as f64);
            let median = parent_centers[parent_centers.len() / 2];
            let target_c = if parent_centers.len() % 2 == 1 && (median - mean).abs() <= 12.0 {
                median
            } else {
                mean
            };
            targets.push(Some(target_c));
        }
    }

    if targets.iter().all(Option::is_none) {
        return;
    }

    let sizes: Vec<f64> = layer
        .iter()
        .map(|&idx| if is_horizontal { node_dims[idx].1 } else { node_dims[idx].0 })
        .collect();

    if compact_subgraph {
        let mut rel_pos: Vec<f64> = Vec::with_capacity(n);
        let mut cursor = 0.0_f64;
        for &sz in &sizes {
            rel_pos.push(cursor);
            cursor += sz + gap;
        }
        let total_span = (cursor - gap).max(0.0);
        let mut delta_sum = 0.0_f64;
        let mut delta_count = 0usize;
        for k in 0..n {
            if let Some(tc) = targets[k] {
                let rel_cx = rel_pos[k] + sizes[k] / 2.0;
                delta_sum += tc - rel_cx;
                delta_count += 1;
            }
        }
        if delta_count > 0 {
            let parent_span = (parent_max_edge - parent_min_edge).max(0.0);
            let raw_start = if parent_min_edge.is_finite() && total_span >= parent_span {
                let parent_center = (parent_min_edge + parent_max_edge) / 2.0;
                parent_center - total_span / 2.0
            } else {
                delta_sum / (delta_count as f64)
            };
            let start_pos = raw_start.max(margin);
            for (k, &idx) in layer.iter().enumerate() {
                let pos = start_pos + rel_pos[k];
                if is_horizontal {
                    node_coords[idx].1 = pos;
                } else {
                    node_coords[idx].0 = pos;
                }
            }
        }
        return;
    }

    let mut desired_pos: Vec<f64> = layer
        .iter()
        .map(|&idx| if is_horizontal { node_coords[idx].1 } else { node_coords[idx].0 })
        .collect();

    let mut i = 0;
    while i < n {
        if let Some(tc) = targets[i] {
            let mut j = i + 1;
            while j < n {
                if let Some(next_tc) = targets[j] {
                    if (next_tc - tc).abs() <= 1.0 {
                        j += 1;
                        continue;
                    }
                }
                break;
            }
            let group_span: f64 =
                sizes[i..j].iter().sum::<f64>() + ((j - i).saturating_sub(1) as f64) * gap;
            let mut cursor = tc - group_span / 2.0;
            for k in i..j {
                desired_pos[k] = cursor;
                cursor += sizes[k] + gap;
            }
            i = j;
        } else {
            i += 1;
        }
    }

    // Forward pass: enforce left/top margin and minimum gap.
    desired_pos[0] = desired_pos[0].max(margin);
    for k in 1..n {
        desired_pos[k] = desired_pos[k].max(desired_pos[k - 1] + sizes[k - 1] + gap);
    }

    // Backward pass: enforce right/bottom margin and push left/up if needed.
    let max_bound = span_limit - margin;
    if desired_pos[n - 1] + sizes[n - 1] > max_bound {
        desired_pos[n - 1] = (max_bound - sizes[n - 1]).max(margin);
    }
    for k in (0..n.saturating_sub(1)).rev() {
        if desired_pos[k] + sizes[k] + gap > desired_pos[k + 1] {
            desired_pos[k] = desired_pos[k + 1] - gap - sizes[k];
        }
    }

    // Final safety clamp if the row is wider than the available span.
    if desired_pos[0] < margin {
        desired_pos[0] = margin;
        for k in 1..n {
            desired_pos[k] = desired_pos[k].max(desired_pos[k - 1] + sizes[k - 1] + gap);
        }
    }

    for (k, &idx) in layer.iter().enumerate() {
        if is_horizontal {
            node_coords[idx].1 = desired_pos[k];
        } else {
            node_coords[idx].0 = desired_pos[k];
        }
    }
}

/// Computes layered `(node_coords, view_width, y_cursor)` for a directed graph using
/// `assign_subgraph_aware_ranks` (`C-6`).
#[allow(dead_code)]
pub(crate) fn layout_layered_nodes(
    node_dims: &[(f64, f64)],
    node_subgraphs: &[Option<&str>],
    edges: &[ParsedEdge],
    is_horizontal: bool,
    is_reversed: bool,
    has_subgraphs: bool,
) -> (Vec<(f64, f64)>, f64, f64) {
    let (col_gap, row_gap) = if is_horizontal { (68.0, 28.0) } else { (28.0, 48.0) };
    layout_layered_nodes_with_gaps(
        node_dims,
        node_subgraphs,
        &[],
        edges,
        is_horizontal,
        is_reversed,
        has_subgraphs,
        col_gap,
        row_gap,
    )
}

/// Computes layered `(node_coords, view_width, y_cursor)` with configurable `col_gap` / `row_gap`
/// and nested subgraph ancestor chains.
#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_layered_nodes_with_gaps(
    node_dims: &[(f64, f64)],
    node_subgraphs: &[Option<&str>],
    node_subgraph_ancestors: &[&[String]],
    edges: &[ParsedEdge],
    is_horizontal: bool,
    is_reversed: bool,
    has_subgraphs: bool,
    col_gap: f64,
    row_gap: f64,
) -> (Vec<(f64, f64)>, f64, f64) {
    let node_count = node_dims.len();
    let mut ranks = assign_subgraph_aware_ranks(node_count, node_subgraphs, edges);
    let max_rank = ranks.iter().copied().max().unwrap_or(0);
    if is_reversed && max_rank > 0 {
        for r in &mut ranks {
            *r = max_rank - *r;
        }
    }
    let num_layers = if node_count == 0 { 0 } else { max_rank + 1 };
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); num_layers];
    for (idx, &r) in ranks.iter().enumerate() {
        layers[r].push(idx);
    }

    let anc_depth = |idx: usize| -> usize {
        if let Some(anc) = node_subgraph_ancestors.get(idx) {
            anc.len()
        } else if node_subgraphs.get(idx).copied().flatten().is_some() {
            1
        } else {
            0
        }
    };
    let mut sg_min_layer: HashMap<&str, usize> = HashMap::new();
    let mut sg_max_layer: HashMap<&str, usize> = HashMap::new();
    if has_subgraphs {
        for (r, layer) in layers.iter().enumerate() {
            for &idx in layer {
                if let Some(anc) = node_subgraph_ancestors.get(idx) {
                    for sg in *anc {
                        let s = sg.as_str();
                        sg_min_layer.entry(s).and_modify(|m| *m = (*m).min(r)).or_insert(r);
                        sg_max_layer.entry(s).and_modify(|m| *m = (*m).max(r)).or_insert(r);
                    }
                } else if let Some(Some(s)) = node_subgraphs.get(idx).copied() {
                    sg_min_layer.entry(s).and_modify(|m| *m = (*m).min(r)).or_insert(r);
                    sg_max_layer.entry(s).and_modify(|m| *m = (*m).max(r)).or_insert(r);
                }
            }
        }
    }
    let entered_at = |r: usize| -> usize {
        if !has_subgraphs {
            return 0;
        }
        layers
            .get(r)
            .map(|layer| {
                layer
                    .iter()
                    .map(|&idx| {
                        if let Some(anc) = node_subgraph_ancestors.get(idx) {
                            anc.iter()
                                .filter(|sg| sg_min_layer.get(sg.as_str()) == Some(&r))
                                .count()
                        } else if let Some(Some(s)) = node_subgraphs.get(idx).copied() {
                            usize::from(sg_min_layer.get(s) == Some(&r))
                        } else {
                            0
                        }
                    })
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    };
    let exited_after = |r: usize| -> usize {
        if !has_subgraphs {
            return 0;
        }
        layers
            .get(r)
            .map(|layer| {
                layer
                    .iter()
                    .map(|&idx| {
                        if let Some(anc) = node_subgraph_ancestors.get(idx) {
                            anc.iter()
                                .filter(|sg| sg_max_layer.get(sg.as_str()) == Some(&r))
                                .count()
                        } else if let Some(Some(s)) = node_subgraphs.get(idx).copied() {
                            usize::from(sg_max_layer.get(s) == Some(&r))
                        } else {
                            0
                        }
                    })
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    };

    let mut node_coords: Vec<(f64, f64)> = vec![(0.0, 0.0); node_count];
    let mut view_width = 580.0_f64;
    let mut y_cursor = 40.0_f64;

    if node_count > 0 {
        let max_sg_depth =
            if has_subgraphs { (0..node_count).map(anc_depth).max().unwrap_or(1) } else { 0 };
        let side_margin = if max_sg_depth > 0 { 40.0 + (max_sg_depth as f64) * 16.0 } else { 40.0 };
        let max_sg_title_w = node_subgraphs
            .iter()
            .copied()
            .flatten()
            .chain(node_subgraph_ancestors.iter().flat_map(|anc| anc.iter().map(String::as_str)))
            .map(|sg| measure_proportional_text_width(sg, 12.0, 600) + 32.0 + side_margin * 2.0)
            .fold(0.0_f64, f64::max);
        if is_horizontal {
            let mut col_widths = Vec::with_capacity(num_layers);
            let mut col_heights = Vec::with_capacity(num_layers);
            let mut sg_transitions = 0usize;
            for (r, layer) in layers.iter().enumerate() {
                if has_subgraphs && r > 0 {
                    let exited = exited_after(r - 1);
                    let entered = entered_at(r);
                    sg_transitions += exited.max(entered);
                }
                let cw = layer.iter().map(|&idx| node_dims[idx].0).fold(100.0_f64, f64::max);
                let ch: f64 = layer.iter().map(|&idx| node_dims[idx].1).sum::<f64>()
                    + (layer.len().saturating_sub(1) as f64) * row_gap;
                col_widths.push(cw);
                col_heights.push(ch);
            }
            let total_cols_w: f64 = col_widths.iter().sum::<f64>()
                + (num_layers.saturating_sub(1) as f64) * col_gap
                + (sg_transitions as f64) * 32.0;
            view_width = (total_cols_w + side_margin * 2.0).max(max_sg_title_w).max(580.0);
            let max_col_h = col_heights.iter().copied().fold(48.0_f64, f64::max);
            let top_pad = 40.0 + (max_sg_depth as f64) * 44.0;

            let mut x_cursor = ((view_width - total_cols_w) / 2.0).max(side_margin);
            for (r, layer) in layers.iter().enumerate() {
                if has_subgraphs && r > 0 {
                    let steps = exited_after(r - 1).max(entered_at(r));
                    if steps > 0 {
                        x_cursor += (steps as f64) * 32.0;
                    }
                }
                let cw = col_widths[r];
                let ch = col_heights[r];
                let mut y_node = top_pad + (max_col_h - ch) / 2.0;
                for &idx in layer {
                    let (w, h) = node_dims[idx];
                    let x_node = x_cursor + (cw - w) / 2.0;
                    node_coords[idx] = (x_node, y_node);
                    y_node += h + row_gap;
                }
                x_cursor += cw + col_gap;
            }
            if is_reversed {
                for r in (0..num_layers.saturating_sub(1)).rev() {
                    let compact_sg =
                        layers[r].first().and_then(|&idx| node_subgraphs[idx]).is_some_and(|sg| {
                            layers[r].iter().all(|&idx| node_subgraphs[idx] == Some(sg))
                        });
                    align_layer_to_parent_centers(
                        &layers[r],
                        r,
                        &ranks,
                        edges,
                        &mut node_coords,
                        node_dims,
                        true,
                        true,
                        compact_sg,
                        top_pad + max_col_h + top_pad,
                        row_gap,
                        top_pad,
                    );
                }
            } else {
                for (r, layer) in layers.iter().enumerate().skip(1) {
                    let compact_sg = layer
                        .first()
                        .and_then(|&idx| node_subgraphs[idx])
                        .is_some_and(|sg| layer.iter().all(|&idx| node_subgraphs[idx] == Some(sg)));
                    align_layer_to_parent_centers(
                        layer,
                        r,
                        &ranks,
                        edges,
                        &mut node_coords,
                        node_dims,
                        true,
                        false,
                        compact_sg,
                        top_pad + max_col_h + top_pad,
                        row_gap,
                        top_pad,
                    );
                }
            }
            let max_placed_right =
                (0..node_count).map(|i| node_coords[i].0 + node_dims[i].0).fold(0.0_f64, f64::max);
            view_width = view_width.max(max_placed_right + side_margin);
            let max_placed_bottom =
                (0..node_count).map(|i| node_coords[i].1 + node_dims[i].1).fold(0.0_f64, f64::max);
            y_cursor = (top_pad + max_col_h + 40.0 + (max_sg_depth as f64) * 16.0)
                .max(max_placed_bottom + 40.0 + (max_sg_depth as f64) * 16.0);
        } else {
            let mut row_widths = Vec::with_capacity(num_layers);
            let mut row_heights = Vec::with_capacity(num_layers);
            for layer in &layers {
                let rw: f64 = layer.iter().map(|&idx| node_dims[idx].0).sum::<f64>()
                    + (layer.len().saturating_sub(1) as f64) * col_gap;
                let rh = layer.iter().map(|&idx| node_dims[idx].1).fold(36.0_f64, f64::max);
                row_widths.push(rw);
                row_heights.push(rh);
            }
            let max_row_w = row_widths.iter().copied().fold(200.0_f64, f64::max);
            let has_multi_rank_or_loop = edges
                .iter()
                .any(|e| e.from_idx == e.to_idx || ranks[e.from_idx].abs_diff(ranks[e.to_idx]) > 1);
            let horiz_pad = if max_sg_depth > 0 {
                side_margin * 2.0
            } else if has_multi_rank_or_loop {
                96.0
            } else {
                80.0
            };
            view_width = (max_row_w + horiz_pad).max(max_sg_title_w).max(580.0);
            let first_depth = entered_at(0);
            y_cursor = 40.0 + (first_depth as f64) * 44.0;

            for (r, layer) in layers.iter().enumerate() {
                if r > 0 {
                    let exited = exited_after(r - 1);
                    let entered = entered_at(r);
                    if exited > 0 || entered > 0 {
                        // Exiting k subgraphs adds k*16px bottom pad + 12px routing channel;
                        // entering m subgraphs adds m*44px top pad (28px header + 16px gap).
                        let exit_pad = if exited > 0 { 12.0 + (exited as f64) * 16.0 } else { 6.0 };
                        let enter_pad = if entered > 0 { (entered as f64) * 44.0 } else { 6.0 };
                        y_cursor += exit_pad + enter_pad;
                    }
                }

                let rw = row_widths[r];
                let rh = row_heights[r];
                let mut x_node = ((view_width - rw) / 2.0).max(side_margin);
                for &idx in layer {
                    let (w, h) = node_dims[idx];
                    let y_node = y_cursor + (rh - h) / 2.0;
                    node_coords[idx] = (x_node, y_node);
                    x_node += w + col_gap;
                }
                y_cursor += rh + row_gap;
            }
            if is_reversed {
                for r in (0..num_layers.saturating_sub(1)).rev() {
                    let compact_sg =
                        layers[r].first().and_then(|&idx| node_subgraphs[idx]).is_some_and(|sg| {
                            layers[r].iter().all(|&idx| node_subgraphs[idx] == Some(sg))
                        });
                    align_layer_to_parent_centers(
                        &layers[r],
                        r,
                        &ranks,
                        edges,
                        &mut node_coords,
                        node_dims,
                        false,
                        true,
                        compact_sg,
                        view_width,
                        col_gap,
                        side_margin,
                    );
                }
            } else {
                for (r, layer) in layers.iter().enumerate().skip(1) {
                    let compact_sg = layer
                        .first()
                        .and_then(|&idx| node_subgraphs[idx])
                        .is_some_and(|sg| layer.iter().all(|&idx| node_subgraphs[idx] == Some(sg)));
                    align_layer_to_parent_centers(
                        layer,
                        r,
                        &ranks,
                        edges,
                        &mut node_coords,
                        node_dims,
                        false,
                        false,
                        compact_sg,
                        view_width,
                        col_gap,
                        side_margin,
                    );
                }
            }
            let max_placed_right =
                (0..node_count).map(|i| node_coords[i].0 + node_dims[i].0).fold(0.0_f64, f64::max);
            view_width = view_width.max(max_placed_right + side_margin);
            let last_depth = exited_after(num_layers.saturating_sub(1));
            y_cursor = y_cursor - row_gap + 40.0 + (last_depth as f64) * 16.0;
        }
    }

    (node_coords, view_width, y_cursor)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PortSide {
    Top = 0,
    Bottom = 1,
    Left = 2,
    Right = 3,
}

/// Detects whether routing `from_idx -> to_idx` directly through the inter-layer corridor would
/// pass through an intermediate node box (`m != from_idx && m != to_idx`), returning the side
/// (`Right`, `Left`, or `Bottom`) on which the edge should U-turn around the intermediate layer(s).
fn detect_obstructed_edge_bypass(
    from_idx: usize,
    to_idx: usize,
    node_coords: &[(f64, f64)],
    node_dims: &[(f64, f64)],
    is_horizontal: bool,
) -> Option<PortSide> {
    if from_idx == to_idx {
        return None;
    }
    let (fx, fy) = node_coords[from_idx];
    let (fw, fh) = node_dims[from_idx];
    let (tx, ty) = node_coords[to_idx];
    let (tw, th) = node_dims[to_idx];
    let f_cx = fx + fw / 2.0;
    let f_cy = fy + fh / 2.0;
    let t_cx = tx + tw / 2.0;
    let t_cy = ty + th / 2.0;

    if is_horizontal {
        let x_lo = (fx + fw).min(tx + tw);
        let x_hi = fx.max(tx);
        if x_hi - x_lo <= 16.0 {
            return None;
        }
        let y_span_lo = f_cy.min(t_cy) - 8.0;
        let y_span_hi = f_cy.max(t_cy) + 8.0;
        for (m, &(mx, my)) in node_coords.iter().enumerate() {
            if m == from_idx || m == to_idx {
                continue;
            }
            let (mw, mh) = node_dims[m];
            let strictly_between_x = mx + mw > x_lo + 4.0
                && mx < x_hi - 4.0
                && (mx - fx).abs() > 8.0
                && (mx - tx).abs() > 8.0;
            if !strictly_between_x {
                continue;
            }
            let hits_stem = (f_cy >= my - 8.0 && f_cy <= my + mh + 8.0)
                || (t_cy >= my - 8.0 && t_cy <= my + mh + 8.0)
                || (t_cx < f_cx && y_span_hi >= my - 6.0 && y_span_lo <= my + mh + 6.0);
            if hits_stem {
                return Some(PortSide::Bottom);
            }
        }
        None
    } else {
        let y_lo = (fy + fh).min(ty + th);
        let y_hi = fy.max(ty);
        if y_hi - y_lo <= 16.0 {
            return None;
        }
        let x_span_lo = f_cx.min(t_cx) - 8.0;
        let x_span_hi = f_cx.max(t_cx) + 8.0;
        let mut obstructed = false;
        let mut min_mid_x = fx.min(tx);
        let mut max_mid_x = (fx + fw).max(tx + tw);
        for (m, &(mx, my)) in node_coords.iter().enumerate() {
            if m == from_idx || m == to_idx {
                continue;
            }
            let (mw, mh) = node_dims[m];
            let strictly_between_y = my + mh > y_lo + 4.0
                && my < y_hi - 4.0
                && (my - fy).abs() > 8.0
                && (my - ty).abs() > 8.0;
            if !strictly_between_y {
                continue;
            }
            min_mid_x = min_mid_x.min(mx);
            max_mid_x = max_mid_x.max(mx + mw);
            let hits_stem = (f_cx >= mx - 8.0 && f_cx <= mx + mw + 8.0)
                || (t_cx >= mx - 8.0 && t_cx <= mx + mw + 8.0)
                || (t_cy < f_cy && x_span_hi >= mx - 6.0 && x_span_lo <= mx + mw + 6.0);
            if hits_stem {
                obstructed = true;
            }
        }
        if obstructed {
            let mid_x = (min_mid_x + max_mid_x) / 2.0;
            if f_cx < mid_x - 20.0 && t_cx < mid_x - 20.0 {
                Some(PortSide::Left)
            } else {
                Some(PortSide::Right)
            }
        } else {
            None
        }
    }
}

/// Precomputed orthogonal route for a single directed/undirected edge, shared across flowcharts,
/// state diagrams, class diagrams, and ER diagrams.
#[derive(Debug, Clone)]
pub(crate) struct ComputedEdgeRoute {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub jog: f64,
    pub horizontal_first: bool,
    pub start_arrow: (f64, f64, ArrowDir),
    pub end_arrow: (f64, f64, ArrowDir),
}

impl ComputedEdgeRoute {
    /// Returns the orthogonal polyline waypoints from `(x1, y1)` to `(x2, y2)`.
    pub fn waypoints(&self) -> Vec<(f64, f64)> {
        if self.horizontal_first {
            if (self.y2 - self.y1).abs() < 0.5 {
                vec![(self.x1, self.y1), (self.x2, self.y2)]
            } else {
                vec![
                    (self.x1, self.y1),
                    (self.jog, self.y1),
                    (self.jog, self.y2),
                    (self.x2, self.y2),
                ]
            }
        } else if (self.x2 - self.x1).abs() < 0.5 {
            vec![(self.x1, self.y1), (self.x2, self.y2)]
        } else {
            vec![(self.x1, self.y1), (self.x1, self.jog), (self.x2, self.jog), (self.x2, self.y2)]
        }
    }
}

/// Computes the exact 50% Euclidean arc-length midpoint along a polyline.
pub(crate) fn polyline_arc_midpoint(pts: &[(f64, f64)]) -> (f64, f64) {
    if pts.is_empty() {
        return (0.0, 0.0);
    }
    if pts.len() == 1 {
        return pts[0];
    }
    let mut total_len = 0.0_f64;
    for seg in pts.windows(2) {
        let dx = seg[1].0 - seg[0].0;
        let dy = seg[1].1 - seg[0].1;
        total_len += (dx * dx + dy * dy).sqrt();
    }
    if total_len < 1e-6 {
        return pts[0];
    }
    let half = total_len * 0.5;
    let mut accum = 0.0_f64;
    for seg in pts.windows(2) {
        let dx = seg[1].0 - seg[0].0;
        let dy = seg[1].1 - seg[0].1;
        let seg_len = (dx * dx + dy * dy).sqrt();
        if accum + seg_len >= half && seg_len > 1e-6 {
            let t = ((half - accum) / seg_len).clamp(0.0, 1.0);
            return (seg[0].0 + dx * t, seg[0].1 + dy * t);
        }
        accum += seg_len;
    }
    *pts.last().unwrap()
}

/// Renders a `beautiful-mermaid` (`rx = 2`, `1px` `--_inner-stroke` border) multi-line edge label
/// pill centered at `(lbl_x, lbl_y)`.
const EDGE_LABEL_LINE_H: f64 = 14.3;

fn normalize_edge_label(raw_label: &str) -> String {
    raw_label
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("\\n", "\n")
}

/// The size of the pill [`push_edge_label_pill`] draws for `lines`, or `None` for no text.
fn edge_label_pill_size(lines: &[&str]) -> Option<(f64, f64)> {
    if lines.is_empty() {
        return None;
    }
    let max_line_w =
        lines.iter().map(|s| measure_proportional_text_width(s, 11.0, 400)).fold(0.0_f64, f64::max);
    Some(((max_line_w + 16.0).max(22.0), (lines.len() as f64) * EDGE_LABEL_LINE_H + 6.0))
}

/// Where an edge's label pill is centered: above a self-loop, else halfway along the route.
pub(crate) fn edge_label_anchor(edge: &ParsedEdge, r: &ComputedEdgeRoute) -> (f64, f64) {
    if edge.from_idx == edge.to_idx {
        (r.jog, r.y1 - 7.0)
    } else {
        polyline_arc_midpoint(&r.waypoints())
    }
}

pub(crate) fn push_edge_label_pill<S: SvgSink>(
    root_svg: &mut S,
    prefix: &str,
    idx: usize,
    lbl_x: f64,
    lbl_y: f64,
    raw_label: &str,
    palette: &MermaidPalette,
) {
    let normalized = normalize_edge_label(raw_label);
    let lines: Vec<&str> =
        normalized.split('\n').map(str::trim).filter(|s| !s.is_empty()).collect();
    let Some((pill_w, pill_h)) = edge_label_pill_size(&lines) else {
        return;
    };
    let line_h = EDGE_LABEL_LINE_H;
    push_svg_rect(
        root_svg,
        &format!("{prefix}_edge_lbl_bg_{idx}"),
        lbl_x - pill_w / 2.0,
        lbl_y - pill_h / 2.0,
        pill_w,
        pill_h,
        2.0,
        palette.card_bg,
        palette.inner_stroke,
        1.0,
    );
    let total_text_h = (lines.len().saturating_sub(1) as f64) * line_h;
    let start_y = lbl_y - total_text_h / 2.0 + 0.5;
    for (l_i, line_str) in lines.iter().enumerate() {
        let id = if l_i == 0 {
            format!("{prefix}_edge_lbl_{idx}")
        } else {
            format!("{prefix}_edge_lbl_{idx}_{l_i}")
        };
        push_svg_text(
            root_svg,
            &id,
            lbl_x,
            start_y + (l_i as f64) * line_h,
            line_str,
            "middle",
            palette.edge_label_text,
            "11",
            "400",
            "'Inter', system-ui, -apple-system, sans-serif",
        );
    }
}

/// Computes orthogonal edge routes, fan-out/fan-in trunk bundling, and parallel track separation
/// for `edges`. `retract_pairs` optionally overrides `(start_retract, end_retract)` per edge.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_orthogonal_edge_routes(
    node_coords: &[(f64, f64)],
    node_dims: &[(f64, f64)],
    node_subgraphs: &[Option<&str>],
    node_subgraph_ancestors: &[&[String]],
    subgraph_boxes: &[(&str, f64, f64, f64, f64)],
    edges: &[ParsedEdge],
    retract_pairs: Option<&[(f64, f64)]>,
    is_horizontal: bool,
    is_reversed: bool,
) -> Vec<ComputedEdgeRoute> {
    let node_count = node_coords.len();
    let edge_count = edges.len();
    if edge_count == 0 || node_count == 0 {
        return Vec::new();
    }

    // 1. Detect obstructed bypass routes and only spread port offsets when multiple parallel edges
    //    connect the exact same pair of nodes (or use side bypasses). Forward fan-out and fan-in
    //    edges share the center port (`offset = 0.0`) so their trunks merge cleanly like
    //    `beautiful-mermaid`'s `bundleEdgePaths`.
    let mut from_offsets = vec![0.0_f64; edge_count];
    let mut to_offsets = vec![0.0_f64; edge_count];
    let mut bypass_sides: Vec<Option<PortSide>> = vec![None; edge_count];
    let mut side_buckets: Vec<Vec<(usize, bool, f64)>> = vec![Vec::new(); node_count * 4];

    for (idx, edge) in edges.iter().enumerate() {
        if edge.invisible || edge.from_idx == edge.to_idx {
            continue;
        }
        let (fx, fy) = node_coords[edge.from_idx];
        let (fw, fh) = node_dims[edge.from_idx];
        let (tx, ty) = node_coords[edge.to_idx];
        let (tw, th) = node_dims[edge.to_idx];
        let f_cx = fx + fw / 2.0;
        let f_cy = fy + fh / 2.0;
        let t_cx = tx + tw / 2.0;
        let t_cy = ty + th / 2.0;

        let bypass = detect_obstructed_edge_bypass(
            edge.from_idx,
            edge.to_idx,
            node_coords,
            node_dims,
            is_horizontal,
        );
        bypass_sides[idx] = bypass;

        let pair_key = (edge.from_idx.min(edge.to_idx), edge.from_idx.max(edge.to_idx));
        let same_pair_count = edges
            .iter()
            .filter(|other| {
                !other.invisible
                    && other.from_idx != other.to_idx
                    && (other.from_idx.min(other.to_idx), other.from_idx.max(other.to_idx))
                        == pair_key
            })
            .count();

        if same_pair_count <= 1 && bypass.is_none() {
            continue;
        }

        let (exit_side, entry_side, from_sort_c, to_sort_c) = if let Some(b_side) = bypass {
            let sort_pair = if matches!(b_side, PortSide::Left | PortSide::Right) {
                (t_cy, f_cy)
            } else {
                (t_cx, f_cx)
            };
            (b_side, b_side, sort_pair.0, sort_pair.1)
        } else if is_horizontal {
            if t_cx >= f_cx {
                (PortSide::Right, PortSide::Left, t_cy, f_cy)
            } else {
                (PortSide::Left, PortSide::Right, t_cy, f_cy)
            }
        } else if (t_cy - f_cy).abs() > 8.0 {
            if t_cy >= f_cy {
                (PortSide::Bottom, PortSide::Top, t_cx, f_cx)
            } else {
                (PortSide::Top, PortSide::Bottom, t_cx, f_cx)
            }
        } else if t_cx >= f_cx {
            (PortSide::Right, PortSide::Left, t_cy, f_cy)
        } else {
            (PortSide::Left, PortSide::Right, t_cy, f_cy)
        };

        side_buckets[edge.from_idx * 4 + (exit_side as usize)].push((idx, true, from_sort_c));
        side_buckets[edge.to_idx * 4 + (entry_side as usize)].push((idx, false, to_sort_c));
    }

    for (bucket_idx, bucket) in side_buckets.iter_mut().enumerate() {
        if bucket.len() <= 1 {
            continue;
        }
        let node_idx = bucket_idx / 4;
        let side_code = bucket_idx % 4;
        let span_dim =
            if side_code == (PortSide::Top as usize) || side_code == (PortSide::Bottom as usize) {
                node_dims[node_idx].0
            } else {
                node_dims[node_idx].1
            };
        bucket.sort_by(|a, b| {
            a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.0.cmp(&b.0))
        });
        let k = bucket.len();
        let step = ((span_dim * 0.55).min(72.0) / (k as f64)).clamp(8.0, 20.0);
        for (j, &(edge_idx, is_from, _)) in bucket.iter().enumerate() {
            let offset = ((j as f64) - ((k - 1) as f64) / 2.0) * step;
            if is_from {
                from_offsets[edge_idx] = offset;
            } else {
                to_offsets[edge_idx] = offset;
            }
        }
    }

    // 2. Compute `beautiful-mermaid` shared trunk junctions (`bundleEdgePaths` +
    //    `adjustJunctionForGroups`) for fan-out and fan-in groups of forward edges.
    let is_forward_edge = |idx: usize| -> bool {
        let e = &edges[idx];
        if e.invisible || e.from_idx == e.to_idx || bypass_sides[idx].is_some() {
            return false;
        }
        let (fx, fy) = node_coords[e.from_idx];
        let (fw, fh) = node_dims[e.from_idx];
        let (tx, ty) = node_coords[e.to_idx];
        let (tw, th) = node_dims[e.to_idx];
        let f_cx = fx + fw / 2.0;
        let f_cy = fy + fh / 2.0;
        let t_cx = tx + tw / 2.0;
        let t_cy = ty + th / 2.0;
        if is_horizontal {
            if is_reversed {
                f_cx - t_cx > 8.0
            } else {
                t_cx - f_cx > 8.0
            }
        } else if is_reversed {
            f_cy - t_cy > 8.0
        } else {
            t_cy - f_cy > 8.0
        }
    };

    let node_in_sg = |u: usize, sg_name: &str| -> bool {
        if let Some(anc) = node_subgraph_ancestors.get(u) {
            anc.iter().any(|a| a == sg_name)
        } else {
            node_subgraphs.get(u).copied().flatten() == Some(sg_name)
        }
    };

    const GROUP_BORDER_CLEARANCE: f64 = 16.0;
    let adjust_junction_nodes = |mut junction: f64, nodes_in_edge: &[usize]| -> f64 {
        for &(sg_name, gx, gy, gw, gh) in subgraph_boxes {
            if !nodes_in_edge.is_empty() && nodes_in_edge.iter().all(|&u| node_in_sg(u, sg_name)) {
                continue;
            }
            if is_horizontal {
                if junction >= gx - GROUP_BORDER_CLEARANCE
                    && junction <= gx + gw + GROUP_BORDER_CLEARANCE
                {
                    junction = if is_reversed {
                        gx + gw + GROUP_BORDER_CLEARANCE
                    } else {
                        gx - GROUP_BORDER_CLEARANCE
                    };
                }
            } else if junction >= gy - GROUP_BORDER_CLEARANCE
                && junction <= gy + gh + GROUP_BORDER_CLEARANCE
            {
                junction = if is_reversed {
                    gy + gh + GROUP_BORDER_CLEARANCE
                } else {
                    gy - GROUP_BORDER_CLEARANCE
                };
            }
        }
        junction
    };

    let mut bundled_jog: Vec<Option<f64>> = vec![None; edge_count];
    // Pass 1: Fan-out groups (2+ unlabeled forward edges from the same source node).
    for src_idx in 0..node_count {
        let group: Vec<usize> = (0..edge_count)
            .filter(|&i| {
                edges[i].from_idx == src_idx && edges[i].edge_label.is_empty() && is_forward_edge(i)
            })
            .collect();
        if group.len() < 2 {
            continue;
        }
        let (fx, fy) = node_coords[src_idx];
        let (fw, fh) = node_dims[src_idx];
        let raw_junction = if is_horizontal {
            if is_reversed {
                let src_left = fx;
                let max_tgt_right = group
                    .iter()
                    .map(|&i| node_coords[edges[i].to_idx].0 + node_dims[edges[i].to_idx].0)
                    .fold(f64::NEG_INFINITY, f64::max);
                (src_left + max_tgt_right) / 2.0
            } else {
                let src_right = fx + fw;
                let min_tgt_left = group
                    .iter()
                    .map(|&i| node_coords[edges[i].to_idx].0)
                    .fold(f64::INFINITY, f64::min);
                (src_right + min_tgt_left) / 2.0
            }
        } else if is_reversed {
            let src_top = fy;
            let max_tgt_bot = group
                .iter()
                .map(|&i| node_coords[edges[i].to_idx].1 + node_dims[edges[i].to_idx].1)
                .fold(f64::NEG_INFINITY, f64::max);
            (src_top + max_tgt_bot) / 2.0
        } else {
            let src_bot = fy + fh;
            let min_tgt_top =
                group.iter().map(|&i| node_coords[edges[i].to_idx].1).fold(f64::INFINITY, f64::min);
            (src_bot + min_tgt_top) / 2.0
        };
        let mut participants = vec![src_idx];
        for &i in &group {
            participants.push(edges[i].to_idx);
        }
        let junction = adjust_junction_nodes(raw_junction, &participants);
        for &i in &group {
            bundled_jog[i] = Some(junction);
        }
    }

    // Pass 2: Fan-in groups (2+ remaining unlabeled forward edges to the same target node).
    for tgt_idx in 0..node_count {
        let group: Vec<usize> = (0..edge_count)
            .filter(|&i| {
                bundled_jog[i].is_none()
                    && edges[i].to_idx == tgt_idx
                    && edges[i].edge_label.is_empty()
                    && is_forward_edge(i)
            })
            .collect();
        if group.len() < 2 {
            continue;
        }
        let (tx, ty) = node_coords[tgt_idx];
        let (tw, th) = node_dims[tgt_idx];
        let raw_junction = if is_horizontal {
            if is_reversed {
                let tgt_right = tx + tw;
                let min_src_left = group
                    .iter()
                    .map(|&i| node_coords[edges[i].from_idx].0)
                    .fold(f64::INFINITY, f64::min);
                let gap = (min_src_left - tgt_right).max(0.0);
                tgt_right + (gap * 0.4).min(20.0)
            } else {
                let tgt_left = tx;
                let max_src_right = group
                    .iter()
                    .map(|&i| node_coords[edges[i].from_idx].0 + node_dims[edges[i].from_idx].0)
                    .fold(f64::NEG_INFINITY, f64::max);
                let gap = (tgt_left - max_src_right).max(0.0);
                tgt_left - (gap * 0.4).min(20.0)
            }
        } else if is_reversed {
            let tgt_bot = ty + th;
            let min_src_top = group
                .iter()
                .map(|&i| node_coords[edges[i].from_idx].1)
                .fold(f64::INFINITY, f64::min);
            let gap = (min_src_top - tgt_bot).max(0.0);
            tgt_bot + (gap * 0.4).min(20.0)
        } else {
            let tgt_top = ty;
            let max_src_bot = group
                .iter()
                .map(|&i| node_coords[edges[i].from_idx].1 + node_dims[edges[i].from_idx].1)
                .fold(f64::NEG_INFINITY, f64::max);
            let gap = (tgt_top - max_src_bot).max(0.0);
            tgt_top - (gap * 0.4).min(20.0)
        };
        let mut participants = vec![tgt_idx];
        for &i in &group {
            participants.push(edges[i].from_idx);
        }
        let junction = adjust_junction_nodes(raw_junction, &participants);
        for &i in &group {
            bundled_jog[i] = Some(junction);
        }
    }

    // 3. Precompute geometry for each edge.
    struct EdgeRoute {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        base_jog: f64,
        horizontal_first: bool,
        gap_key: (i64, i64, bool),
        start_arrow: (f64, f64, ArrowDir),
        end_arrow: (f64, f64, ArrowDir),
    }

    let mut routes: Vec<EdgeRoute> = Vec::with_capacity(edge_count);
    for (idx, edge) in edges.iter().enumerate() {
        let (fx, fy) = node_coords[edge.from_idx];
        let (fw, fh) = node_dims[edge.from_idx];
        let (tx, ty) = node_coords[edge.to_idx];
        let (tw, th) = node_dims[edge.to_idx];

        let f_cx = fx + fw / 2.0;
        let f_cy = fy + fh / 2.0;
        let t_cx = tx + tw / 2.0;
        let t_cy = ty + th / 2.0;

        let f_off = from_offsets[idx];
        let t_off = to_offsets[idx];
        let (start_retract, end_retract) =
            retract_pairs.and_then(|rp| rp.get(idx).copied()).unwrap_or_else(|| {
                (
                    if edge.has_arrow_start { 6.0 } else { 0.0 },
                    if edge.has_arrow_end { 6.0 } else { 0.0 },
                )
            });

        let route = if edge.from_idx == edge.to_idx {
            let start_x = fx + fw + start_retract;
            let end_x = fx + fw + end_retract;
            let y1 = f_cy - 7.0;
            let y2 = f_cy + 7.0;
            EdgeRoute {
                x1: start_x,
                y1,
                x2: end_x,
                y2,
                base_jog: fx + fw + 22.0,
                horizontal_first: true,
                gap_key: (idx as i64, idx as i64, true),
                start_arrow: (fx + fw + 0.5, y1, ArrowDir::Left),
                end_arrow: (fx + fw + 0.5, y2, ArrowDir::Left),
            }
        } else if let Some(b_side) = bypass_sides[idx] {
            match b_side {
                PortSide::Right => {
                    let y_lo = fy.min(ty) - 4.0;
                    let y_hi = (fy + fh).max(ty + th) + 4.0;
                    let mut span_max_x = (fx + fw).max(tx + tw);
                    for (m, &(mx, my)) in node_coords.iter().enumerate() {
                        let (mw, mh) = node_dims[m];
                        if my + mh >= y_lo && my <= y_hi {
                            span_max_x = span_max_x.max(mx + mw);
                        }
                    }
                    let start_x = fx + fw + start_retract;
                    let end_x = tx + tw + end_retract;
                    let y1 = f_cy + f_off;
                    let y2 = t_cy + t_off;
                    let base_jog = span_max_x + 26.0;
                    EdgeRoute {
                        x1: start_x,
                        y1,
                        x2: end_x,
                        y2,
                        base_jog,
                        horizontal_first: true,
                        gap_key: (900_001, round_half_away(base_jog / 20.0) as i64, true),
                        start_arrow: (fx + fw + 0.5, y1, ArrowDir::Left),
                        end_arrow: (tx + tw + 0.5, y2, ArrowDir::Left),
                    }
                }
                PortSide::Left => {
                    let y_lo = fy.min(ty) - 4.0;
                    let y_hi = (fy + fh).max(ty + th) + 4.0;
                    let mut span_min_x = fx.min(tx);
                    for (m, &(mx, my)) in node_coords.iter().enumerate() {
                        let (_, mh) = node_dims[m];
                        if my + mh >= y_lo && my <= y_hi {
                            span_min_x = span_min_x.min(mx);
                        }
                    }
                    let start_x = fx - start_retract;
                    let end_x = tx - end_retract;
                    let y1 = f_cy + f_off;
                    let y2 = t_cy + t_off;
                    let base_jog = (span_min_x - 26.0).max(10.0);
                    EdgeRoute {
                        x1: start_x,
                        y1,
                        x2: end_x,
                        y2,
                        base_jog,
                        horizontal_first: true,
                        gap_key: (-900_001, round_half_away(base_jog / 20.0) as i64, true),
                        start_arrow: (fx - 0.5, y1, ArrowDir::Right),
                        end_arrow: (tx - 0.5, y2, ArrowDir::Right),
                    }
                }
                _ => {
                    let x_lo = fx.min(tx) - 4.0;
                    let x_hi = (fx + fw).max(tx + tw) + 4.0;
                    let mut span_max_y = (fy + fh).max(ty + th);
                    for (m, &(mx, my)) in node_coords.iter().enumerate() {
                        let (mw, mh) = node_dims[m];
                        if mx + mw >= x_lo && mx <= x_hi {
                            span_max_y = span_max_y.max(my + mh);
                        }
                    }
                    let start_y = fy + fh + start_retract;
                    let end_y = ty + th + end_retract;
                    let x1 = f_cx + f_off;
                    let x2 = t_cx + t_off;
                    let base_jog = span_max_y + 22.0;
                    EdgeRoute {
                        x1,
                        y1: start_y,
                        x2,
                        y2: end_y,
                        base_jog,
                        horizontal_first: false,
                        gap_key: (900_002, round_half_away(base_jog / 20.0) as i64, false),
                        start_arrow: (x1, fy + fh + 0.5, ArrowDir::Up),
                        end_arrow: (x2, ty + th + 0.5, ArrowDir::Up),
                    }
                }
            }
        } else if is_horizontal {
            if t_cx >= f_cx {
                let start_x = fx + fw + start_retract;
                let end_x = tx - end_retract;
                let y1 = f_cy + f_off;
                let y2 = t_cy + t_off;
                let gap_l = fx + fw;
                let gap_r = tx;
                let default_jog =
                    adjust_junction_nodes((gap_l + gap_r) / 2.0, &[edge.from_idx, edge.to_idx]);
                let base_jog = bundled_jog[idx].unwrap_or(default_jog);
                EdgeRoute {
                    x1: start_x,
                    y1,
                    x2: end_x,
                    y2,
                    base_jog,
                    horizontal_first: true,
                    gap_key: (
                        round_half_away(gap_l / 10.0) as i64,
                        round_half_away(gap_r / 10.0) as i64,
                        true,
                    ),
                    start_arrow: (fx + fw + 0.5, y1, ArrowDir::Left),
                    end_arrow: (tx - 0.5, y2, ArrowDir::Right),
                }
            } else {
                let start_x = fx - start_retract;
                let end_x = tx + tw + end_retract;
                let y1 = f_cy + f_off;
                let y2 = t_cy + t_off;
                let gap_r = fx;
                let gap_l = tx + tw;
                let default_jog =
                    adjust_junction_nodes((gap_l + gap_r) / 2.0, &[edge.from_idx, edge.to_idx]);
                let base_jog = bundled_jog[idx].unwrap_or(default_jog);
                EdgeRoute {
                    x1: start_x,
                    y1,
                    x2: end_x,
                    y2,
                    base_jog,
                    horizontal_first: true,
                    gap_key: (
                        round_half_away(gap_r / 10.0) as i64,
                        round_half_away(gap_l / 10.0) as i64,
                        true,
                    ),
                    start_arrow: (fx - 0.5, y1, ArrowDir::Right),
                    end_arrow: (tx + tw + 0.5, y2, ArrowDir::Left),
                }
            }
        } else if (t_cy - f_cy).abs() > 8.0 {
            if t_cy >= f_cy {
                let start_y = fy + fh + start_retract;
                let end_y = ty - end_retract;
                let x1 = f_cx + f_off;
                let x2 = t_cx + t_off;
                let gap_top = fy + fh;
                let gap_bot = ty;
                let default_jog =
                    adjust_junction_nodes((gap_top + gap_bot) / 2.0, &[edge.from_idx, edge.to_idx]);
                let base_jog = bundled_jog[idx].unwrap_or(default_jog);
                EdgeRoute {
                    x1,
                    y1: start_y,
                    x2,
                    y2: end_y,
                    base_jog,
                    horizontal_first: false,
                    gap_key: (
                        round_half_away(gap_top / 10.0) as i64,
                        round_half_away(gap_bot / 10.0) as i64,
                        false,
                    ),
                    start_arrow: (x1, fy + fh + 0.5, ArrowDir::Up),
                    end_arrow: (x2, ty - 0.5, ArrowDir::Down),
                }
            } else {
                let start_y = fy - start_retract;
                let end_y = ty + th + end_retract;
                let x1 = f_cx + f_off;
                let x2 = t_cx + t_off;
                let gap_bot = fy;
                let gap_top = ty + th;
                let default_jog =
                    adjust_junction_nodes((gap_top + gap_bot) / 2.0, &[edge.from_idx, edge.to_idx]);
                let base_jog = bundled_jog[idx].unwrap_or(default_jog);
                EdgeRoute {
                    x1,
                    y1: start_y,
                    x2,
                    y2: end_y,
                    base_jog,
                    horizontal_first: false,
                    gap_key: (
                        round_half_away(gap_bot / 10.0) as i64,
                        round_half_away(gap_top / 10.0) as i64,
                        false,
                    ),
                    start_arrow: (x1, fy - 0.5, ArrowDir::Down),
                    end_arrow: (x2, ty + th + 0.5, ArrowDir::Up),
                }
            }
        } else if t_cx >= f_cx {
            let start_x = fx + fw + start_retract;
            let end_x = tx - end_retract;
            let y1 = f_cy + f_off;
            let y2 = t_cy + t_off;
            EdgeRoute {
                x1: start_x,
                y1,
                x2: end_x,
                y2,
                base_jog: (start_x + end_x) / 2.0,
                horizontal_first: true,
                gap_key: (idx as i64, idx as i64, true),
                start_arrow: (fx + fw + 0.5, y1, ArrowDir::Left),
                end_arrow: (tx - 0.5, y2, ArrowDir::Right),
            }
        } else {
            let start_x = fx - start_retract;
            let end_x = tx + tw + end_retract;
            let y1 = f_cy + f_off;
            let y2 = t_cy + t_off;
            EdgeRoute {
                x1: start_x,
                y1,
                x2: end_x,
                y2,
                base_jog: (start_x + end_x) / 2.0,
                horizontal_first: true,
                gap_key: (idx as i64, idx as i64, true),
                start_arrow: (fx - 0.5, y1, ArrowDir::Right),
                end_arrow: (tx + tw + 0.5, y2, ArrowDir::Left),
            }
        };
        routes.push(route);
    }

    // 4. For unbundled edges that share the same gap_key, assign non-overlapping parallel tracks
    //    when their horizontal/vertical jog intervals overlap. Bundled edges
    //    (`bundled_jog.is_some()`) intentionally share the exact same trunk/bus coordinate
    //    (`base_jog`).
    let edge_stem_coords = |e_idx: usize| -> (f64, f64, f64, f64) {
        let r = &routes[e_idx];
        let (c1, c2, is_bwd) =
            if r.horizontal_first { (r.y1, r.y2, r.x2 < r.x1) } else { (r.x1, r.x2, r.y2 < r.y1) };
        let (early_c, late_c) = if is_bwd { (c2, c1) } else { (c1, c2) };
        (c1.min(c2), c1.max(c2), early_c, late_c)
    };
    let crossings_if_before = |a: usize, b: usize| -> i32 {
        let (lo_a, hi_a, _, late_a) = edge_stem_coords(a);
        let (lo_b, hi_b, early_b, _) = edge_stem_coords(b);
        i32::from(lo_a + 0.5 < early_b && early_b < hi_a - 0.5)
            + i32::from(lo_b + 0.5 < late_a && late_a < hi_b - 0.5)
    };

    let mut jog_coords: Vec<f64> = routes.iter().map(|r| r.base_jog).collect();
    let mut visited_edge = vec![false; edge_count];
    for i in 0..edge_count {
        if edges[i].invisible || visited_edge[i] || bundled_jog[i].is_some() {
            continue;
        }
        let key = routes[i].gap_key;
        let mut group: Vec<usize> = Vec::new();
        for j in i..edge_count {
            if !edges[j].invisible && bundled_jog[j].is_none() && routes[j].gap_key == key {
                visited_edge[j] = true;
                let span = if routes[j].horizontal_first {
                    (routes[j].y2 - routes[j].y1).abs()
                } else {
                    (routes[j].x2 - routes[j].x1).abs()
                };
                if span >= 1.0 {
                    group.push(j);
                }
            }
        }
        if group.len() <= 1 {
            continue;
        }
        let group_snapshot = group.clone();
        group.sort_by(|&a, &b| {
            let score_a: i32 = group_snapshot
                .iter()
                .map(|&other| crossings_if_before(a, other) - crossings_if_before(other, a))
                .sum();
            let score_b: i32 = group_snapshot
                .iter()
                .map(|&other| crossings_if_before(b, other) - crossings_if_before(other, b))
                .sum();
            score_a.cmp(&score_b).then_with(|| a.cmp(&b))
        });

        let mut tracks: Vec<Vec<(f64, f64)>> = Vec::new();
        let mut assigned_track: Vec<(usize, usize)> = Vec::with_capacity(group.len());
        for &e_idx in &group {
            let (raw_lo, raw_hi, _, _) = edge_stem_coords(e_idx);
            let lo = raw_lo - 2.0;
            let hi = raw_hi + 2.0;
            let min_track = assigned_track
                .iter()
                .filter(|&&(prev_idx, _)| {
                    crossings_if_before(prev_idx, e_idx) < crossings_if_before(e_idx, prev_idx)
                })
                .map(|&(_, prev_t)| prev_t)
                .max()
                .unwrap_or(0);
            let mut placed = None;
            for (t_idx, intervals) in tracks.iter_mut().enumerate().skip(min_track) {
                if intervals.iter().all(|&(a, b)| hi < a || lo > b) {
                    intervals.push((lo, hi));
                    placed = Some(t_idx);
                    break;
                }
            }
            let t_idx = placed.unwrap_or_else(|| {
                tracks.push(vec![(lo, hi)]);
                tracks.len() - 1
            });
            assigned_track.push((e_idx, t_idx));
        }
        let total_tracks = tracks.len();
        if total_tracks > 1 {
            for (e_idx, t_idx) in assigned_track {
                let offset = ((t_idx as f64) - ((total_tracks - 1) as f64) / 2.0) * 5.0;
                jog_coords[e_idx] = routes[e_idx].base_jog + offset;
            }
        }
    }

    routes
        .into_iter()
        .enumerate()
        .map(|(idx, r)| ComputedEdgeRoute {
            x1: r.x1,
            y1: r.y1,
            x2: r.x2,
            y2: r.y2,
            jog: jog_coords[idx],
            horizontal_first: r.horizontal_first,
            start_arrow: r.start_arrow,
            end_arrow: r.end_arrow,
        })
        .collect()
}

/// Renders directed/undirected/bidirectional edges and edge labels between layered node boxes
/// using `beautiful-mermaid` orthogonal `<path>` routing, shared fan-out/fan-in trunk bundling,
/// and subgraph header clearance (`C-6`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_layered_edges<S: SvgSink>(
    root_svg: &mut S,
    prefix: &str,
    node_coords: &[(f64, f64)],
    node_dims: &[(f64, f64)],
    node_subgraphs: &[Option<&str>],
    node_subgraph_ancestors: &[&[String]],
    subgraph_boxes: &[(&str, f64, f64, f64, f64)],
    edges: &[ParsedEdge],
    is_horizontal: bool,
    is_reversed: bool,
    palette: &MermaidPalette,
) -> Vec<ComputedEdgeRoute> {
    let routes = compute_orthogonal_edge_routes(
        node_coords,
        node_dims,
        node_subgraphs,
        node_subgraph_ancestors,
        subgraph_boxes,
        edges,
        None,
        is_horizontal,
        is_reversed,
    );
    if routes.is_empty() {
        return routes;
    }

    // Emit SVG edge paths, arrowheads, and labels (`beautiful-mermaid` 1px connector stroke, `4
    // 4` dash pattern, and `palette.header_text` arrowheads).
    for (idx, edge) in edges.iter().enumerate() {
        if edge.invisible {
            continue;
        }
        let r = &routes[idx];
        let stroke_color = edge.custom_stroke.as_deref().unwrap_or(palette.edge_stroke);
        let arrow_color = edge.custom_stroke.as_deref().unwrap_or(palette.header_text);
        let stroke_w = edge.custom_stroke_width.unwrap_or(if edge.thick { 2.0 } else { 1.0 });
        push_svg_orthogonal_edge_path(
            root_svg,
            &format!("{prefix}_edge_line_{idx}"),
            r.x1,
            r.y1,
            r.x2,
            r.y2,
            r.jog,
            r.horizontal_first,
            stroke_color,
            stroke_w,
            if edge.dashed { Some("4 4") } else { None },
        );
        if edge.has_arrow_start {
            push_svg_arrow_path(
                root_svg,
                &format!("{prefix}_edge_arr_start_{idx}"),
                r.start_arrow.0,
                r.start_arrow.1,
                r.start_arrow.2,
                arrow_color,
            );
        }
        if edge.has_arrow_end {
            push_svg_arrow_path(
                root_svg,
                &format!("{prefix}_edge_arr_{idx}"),
                r.end_arrow.0,
                r.end_arrow.1,
                r.end_arrow.2,
                arrow_color,
            );
        }
        if !edge.edge_label.is_empty() {
            let (lbl_x, lbl_y) = edge_label_anchor(edge, r);
            push_edge_label_pill(root_svg, prefix, idx, lbl_x, lbl_y, &edge.edge_label, palette);
        }
    }
    routes
}

/// How far from an edge's line a tap still hits it, in diagram units.
pub(crate) const EDGE_HIT_SLOP: f64 = 6.0;

/// Most rows an edge's hit line sweeps across its label pill (taller pills keep the middle).
const MAX_LABEL_ROWS: usize = 6;

/// Makes an edge's label pill tappable as part of the edge: from the route point nearest the
/// label, the hit line sweeps across the pill in rows [`EDGE_HIT_SLOP`] apart and returns.
fn add_label_detour(points: &mut Vec<(f64, f64)>, edge: &ParsedEdge, route: &ComputedEdgeRoute) {
    let normalized = normalize_edge_label(&edge.edge_label);
    let lines: Vec<&str> =
        normalized.split('\n').map(str::trim).filter(|s| !s.is_empty()).collect();
    let Some((w, h)) = edge_label_pill_size(&lines) else {
        return;
    };
    let (ax, ay) = edge_label_anchor(edge, route);
    let s = EDGE_HIT_SLOP;
    // Rows run edge to edge, so the slop reaches the pill's corners too.
    let (left, right) = (ax - w / 2.0, ax + w / 2.0);
    let rows = ((h / (2.0 * s)).ceil() as usize).clamp(1, MAX_LABEL_ROWS);
    let row_y = |r: usize| ay - (rows as f64 - 1.0) * s + 2.0 * s * r as f64;
    // Insert after the start of the route segment nearest the label.
    let nearest = (0..points.len().saturating_sub(1))
        .min_by(|&a, &b| {
            let d = |i: usize| segment_distance2(points[i], points[i + 1], (ax, ay));
            d(a).partial_cmp(&d(b)).unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(0);
    let mut detour = vec![(ax, ay)];
    for r in 0..rows {
        let y = row_y(r);
        if r % 2 == 0 {
            detour.extend([(left, y), (right, y)]);
        } else {
            detour.extend([(right, y), (left, y)]);
        }
    }
    detour.push((ax, ay));
    let at = (nearest + 1).min(points.len());
    points.splice(at..at, detour);
}

/// The squared distance from `p` to the segment `a`-`b`.
fn segment_distance2(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qy) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
    qx * qx + qy * qy
}

/// Records a [`HitKind::Edge`] target for every drawn edge: its route (from arrow tip to
/// arrow tip) as an open polyline that hits within [`EDGE_HIT_SLOP`], its label, and its
/// endpoints' ids (`node_ids`, by node
/// index). The id is the author's (`e1` in `A e1@--> B`), else `edge-N` (the edge's
/// `linkStyle` index). [`crate::compile`] keeps them only with `edge_hits`.
pub(crate) fn record_edge_targets<S: SvgSink>(
    root_svg: &mut S,
    edges: &[ParsedEdge],
    routes: &[ComputedEdgeRoute],
    node_ids: &[&str],
) {
    for (idx, (edge, route)) in edges.iter().zip(routes).enumerate() {
        let (Some(&from), Some(&to)) = (node_ids.get(edge.from_idx), node_ids.get(edge.to_idx))
        else {
            continue;
        };
        if edge.invisible {
            continue;
        }
        // The route stops short of each node for the arrowhead or marker; the hit line runs
        // on to the tips at the node borders, so the whole drawn edge is tappable.
        let mut points = route.waypoints();
        let (sx, sy, _) = route.start_arrow;
        let (ex, ey, _) = route.end_arrow;
        if points.first() != Some(&(sx, sy)) {
            points.insert(0, (sx, sy));
        }
        if points.last() != Some(&(ex, ey)) {
            points.push((ex, ey));
        }
        add_label_detour(&mut points, edge, route);
        let outline = Outline::from_points(&points);
        let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
        let (mut x1, mut y1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for &(x, y) in &points {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
            continue;
        }
        let fallback;
        let id = match edge.id.as_deref() {
            Some(id) => id,
            None => {
                fallback = format!("edge-{idx}");
                &fallback
            }
        };
        let s = EDGE_HIT_SLOP;
        root_svg.record_hit_target(
            &HitTarget::new(
                HitKind::Edge,
                id,
                &edge.edge_label,
                x0 - s,
                y0 - s,
                x1 - x0 + 2.0 * s,
                y1 - y0 + 2.0 * s,
            )
            .with_polyline(outline.as_slice(), s)
            .with_endpoints(from, to),
        );
    }
}

/// Estimates the display column width of a single Unicode scalar value without external crates:
/// - Combining marks, zero-width format characters, and control characters count as `0`.
/// - East Asian Wide and Fullwidth characters count as `2`.
/// - Everything else counts as `1`.
pub(crate) fn char_display_width(ch: char) -> usize {
    let u = ch as u32;
    match u {
        // Control characters, soft hyphen, zero-width spaces/joiners/marks, bidi isolates, BOM,
        // and variation selectors.
        0x0000..=0x001F
        | 0x007F..=0x009F
        | 0x00AD
        | 0x200B..=0x200F
        | 0x202A..=0x202E
        | 0x2060..=0x206F
        | 0xFE00..=0xFE0F
        | 0xFEFF
        | 0xE0100..=0xE01EF => 0,
        // Combining diacritical marks across Latin, Cyrillic, Hebrew, Arabic (harakat/tashkil),
        // Syriac, Thaana, NKo, Devanagari, Thai, CJK voiced marks, and half marks.
        0x0300..=0x036F
        | 0x0483..=0x0489
        | 0x0591..=0x05BD
        | 0x05BF
        | 0x05C1..=0x05C2
        | 0x05C4..=0x05C5
        | 0x05C7
        | 0x0610..=0x061A
        | 0x064B..=0x065F
        | 0x0670
        | 0x06D6..=0x06DC
        | 0x06DF..=0x06E4
        | 0x06E7..=0x06E8
        | 0x06EA..=0x06ED
        | 0x0711
        | 0x0730..=0x074A
        | 0x07A6..=0x07B0
        | 0x07EB..=0x07F3
        | 0x0816..=0x0819
        | 0x081B..=0x0823
        | 0x0825..=0x0827
        | 0x0829..=0x082D
        | 0x08D3..=0x0902
        | 0x093A
        | 0x093C
        | 0x0941..=0x0948
        | 0x094D
        | 0x0951..=0x0957
        | 0x0962..=0x0963
        | 0x0E31
        | 0x0E34..=0x0E3A
        | 0x0E47..=0x0E4E
        | 0x1AB0..=0x1AFF
        | 0x1DC0..=0x1DFF
        | 0x20D0..=0x20FF
        | 0x3099..=0x309A
        | 0xFE20..=0xFE2F => 0,
        // East Asian Wide & Fullwidth ranges (Hangul Jamo, CJK Radicals/Symbols, Hiragana,
        // Katakana, Bopomofo, CJK Unified Ideographs, Yi, Hangul Syllables, CJK Compatibility,
        // Fullwidth forms, Emoji, and Supplementary Ideographs).
        0x1100..=0x115F
        | 0x2329..=0x232A
        | 0x2E80..=0x303E
        | 0x3040..=0x3098
        | 0x309B..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0xA4CF
        | 0xA960..=0xA97F
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE10..=0xFE19
        | 0xFE30..=0xFE6F
        | 0xFF01..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F000..=0x1FAFF
        | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
}

/// Estimates the display column width of `s` by summing [`char_display_width`].
pub(crate) fn estimate_text_display_width(s: &str) -> usize {
    s.chars().map(char_display_width).sum()
}

/// Per-character proportional width ratio (relative to `1em`) matching `beautiful-mermaid`'s
/// Inter font metrics (beautiful-mermaid's `src/text-metrics.ts`).
fn estimate_char_width_ratio(ch: char) -> f64 {
    let w = char_display_width(ch);
    if w == 0 {
        return 0.0;
    }
    if w == 2 {
        return 1.0;
    }
    match ch {
        'i' | 'l' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' | '`' => 0.28,
        'j' | 'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '/' | '\\' | '-' => 0.36,
        ' ' => 0.30,
        's' | 'c' | 'z' | 'v' | 'x' | 'k' | 'y' | 'J' | 'I' | '1' | '?' | '*' | '+' | '=' | '<'
        | '>' | '~' | '^' => 0.48,
        'a' | 'b' | 'd' | 'e' | 'g' | 'h' | 'n' | 'o' | 'p' | 'q' | 'u' | '0' | '2' | '3' | '4'
        | '5' | '6' | '7' | '8' | '9' | '$' | '#' | '&' => 0.56,
        'F' | 'L' | 'P' | 'S' | 'T' | 'E' | 'Z' | 'B' | 'C' | 'K' | 'R' | 'X' | 'Y' | '_' => 0.62,
        'A' | 'D' | 'G' | 'H' | 'N' | 'O' | 'Q' | 'U' | 'V' => 0.68,
        'w' | 'm' | 'M' | 'W' | '@' | '%' => 0.80,
        _ => 0.56,
    }
}

/// Measures proportional text width in pixels matching `beautiful-mermaid`'s `measureTextWidth`.
pub(crate) fn measure_proportional_text_width(text: &str, font_size: f64, font_weight: u16) -> f64 {
    let base_width: f64 = text.chars().map(estimate_char_width_ratio).sum::<f64>() * font_size;
    let weight_factor = if font_weight >= 600 {
        1.05
    } else if font_weight >= 500 {
        1.02
    } else {
        1.0
    };
    let padding_scale = (text.len() as f64 / 8.0).min(1.0);
    base_width * weight_factor + 3.0 * padding_scale
}

/// Renders a parsed `flowchart` or `stateDiagram` into `root_svg` using the `beautiful-mermaid`
/// topological layout and styling engine.
#[allow(clippy::too_many_arguments)]
/// How [`render_layered_flowchart_svg`] reports hit targets: flowcharts report nodes and
/// subgraphs, state diagrams states and composite states, each with its `click` metadata.
pub(crate) struct HitStyle<'a> {
    pub node_kind: HitKind,
    pub group_kind: HitKind,
    /// `click` directives by node id (flowcharts).
    pub clicks: &'a HashMap<String, ClickDirective>,
    /// `subgraph ID["Title"]` aliases, title to id, so a subgraph's target uses its id.
    pub group_ids: &'a [(String, String)],
}

impl<'a> HitStyle<'a> {
    fn group_id<'s>(&'s self, title: &'s str) -> &'s str {
        self.group_ids
            .iter()
            .find(|(id, t)| t == title && !id.is_empty())
            .map_or(title, |(id, _)| id.as_str())
    }

    fn target<'s>(
        &'s self,
        kind: HitKind,
        id: &'s str,
        label: &'s str,
        (x, y, width, height): (f64, f64, f64, f64),
    ) -> HitTarget<'s> {
        let click = self.clicks.get(id);
        HitTarget {
            kind,
            id,
            label,
            x,
            y,
            width,
            height,
            callback: click.and_then(|c| c.callback.as_deref()),
            tooltip: click.and_then(|c| c.tooltip.as_deref()),
            polygon: &[],
            stroke_slop: 0.0,
            from: None,
            to: None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_layered_flowchart_svg<S: SvgSink>(
    root_svg: &mut S,
    prefix: &str,
    _diagram_header: &str,
    dir_word: &str,
    nodes: &[FlowchartNode],
    edges: &[ParsedEdge],
    subgraph_order: &[String],
    subgraph_parents: &HashMap<String, Option<String>>,
    fallback_items: &[String],
    palette: &MermaidPalette,
    hits: &HitStyle<'_>,
) -> (f32, f32) {
    let is_horizontal = matches!(dir_word, "LR" | "RL");
    let is_reversed = matches!(dir_word, "RL" | "BT");

    let mut node_dims: Vec<(f64, f64)> = Vec::with_capacity(nodes.len());
    let mut node_subgraphs: Vec<Option<&str>> = Vec::with_capacity(nodes.len());
    let mut node_ancestors: Vec<&[String]> = Vec::with_capacity(nodes.len());
    for node in nodes {
        node_subgraphs.push(node.subgraph.as_deref());
        node_ancestors.push(node.subgraph_ancestors.as_slice());
        if matches!(node.shape, FlowchartShape::StartCircle | FlowchartShape::EndBullseye) {
            node_dims.push((28.0, 28.0));
            continue;
        }
        let max_line_w = node
            .lines
            .iter()
            .map(|s| measure_proportional_text_width(s, 13.0, 500))
            .fold(0.0_f64, f64::max);
        let base_w = (max_line_w + 40.0).clamp(60.0, 440.0);
        let base_h = ((node.lines.len().max(1) as f64) * 16.9 + 20.0).max(36.0);
        let (w, h) = match node.shape {
            FlowchartShape::Circle => {
                let d = base_w.max(base_h);
                (d, d)
            }
            FlowchartShape::DoubleCircle => {
                let d = base_w.max(base_h) + 12.0;
                (d, d)
            }
            FlowchartShape::Cylinder => (base_w, base_h + 14.0),
            FlowchartShape::Subroutine => (base_w + 16.0, base_h),
            FlowchartShape::Diamond | FlowchartShape::Hexagon => (base_w + 16.0, base_h + 12.0),
            FlowchartShape::Asymmetric
            | FlowchartShape::Trapezoid
            | FlowchartShape::TrapezoidAlt => (base_w + 12.0, base_h),
            _ => (base_w, base_h),
        };
        node_dims.push((w, h));
    }

    let (col_gap, row_gap) = if is_horizontal { (68.0, 28.0) } else { (28.0, 48.0) };
    let (node_coords, view_width, y_cursor) = layout_layered_nodes_with_gaps(
        &node_dims,
        &node_subgraphs,
        &node_ancestors,
        edges,
        is_horizontal,
        is_reversed,
        !subgraph_order.is_empty(),
        col_gap,
        row_gap,
    );

    let fallback_start_y = y_cursor;
    let view_height = (fallback_start_y + (fallback_items.len() as f64) * 26.0).max(128.0);

    root_svg.init_root_svg(
        &format!("{prefix}_svg"),
        &format!("0 0 {} {}", F0(view_width), F0(view_height)),
        "xMidYMid meet",
    );

    // 1. Canvas background (borderless `beautiful-mermaid` surface backdrop)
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

    // 2. Precompute Subgraph / composite state bounding boxes bottom-up (innermost first so outer
    //    subgraphs wrap nested child subgraphs cleanly), then render top-down (`subgraph_order`,
    //    outermost first) with a 28px header band matching `beautiful-mermaid`.
    let sg_depth = |sg_name: &str| -> usize {
        let mut depth = 0usize;
        let mut cur = sg_name;
        while let Some(Some(parent)) = subgraph_parents.get(cur) {
            depth += 1;
            if depth > subgraph_order.len() {
                break;
            }
            cur = parent.as_str();
        }
        depth
    };
    let mut bottom_up_indices: Vec<usize> = (0..subgraph_order.len()).collect();
    bottom_up_indices.sort_by_key(|&i| std::cmp::Reverse(sg_depth(&subgraph_order[i])));

    let mut computed_sg_boxes: Vec<Option<(f64, f64, f64, f64)>> = vec![None; subgraph_order.len()];
    for &sg_idx in &bottom_up_indices {
        let sg_title = &subgraph_order[sg_idx];
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for (idx, node) in nodes.iter().enumerate() {
            if node.subgraph.as_deref() == Some(sg_title.as_str()) {
                let (nx, ny) = node_coords[idx];
                let (nw, nh) = node_dims[idx];
                min_x = min_x.min(nx);
                min_y = min_y.min(ny);
                max_x = max_x.max(nx + nw);
                max_y = max_y.max(ny + nh);
            }
        }
        for (child_idx, child_title) in subgraph_order.iter().enumerate() {
            if subgraph_parents.get(child_title).and_then(|p| p.as_deref())
                == Some(sg_title.as_str())
            {
                if let Some((cx, cy, cw, ch)) = computed_sg_boxes[child_idx] {
                    min_x = min_x.min(cx);
                    min_y = min_y.min(cy);
                    max_x = max_x.max(cx + cw);
                    max_y = max_y.max(cy + ch);
                }
            }
        }
        if min_x.is_finite() {
            let title_min_w = measure_proportional_text_width(sg_title, 12.0, 600) + 32.0;
            let raw_w = (max_x - min_x + 32.0).max(title_min_w);
            let center_x = (min_x + max_x) / 2.0;
            let box_x =
                (center_x - raw_w / 2.0).max(14.0).min((view_width - raw_w - 14.0).max(14.0));
            let box_y = (min_y - 44.0).max(8.0);
            let box_w = raw_w.min(view_width - box_x - 14.0);
            let box_h = max_y - box_y + 16.0;
            computed_sg_boxes[sg_idx] = Some((box_x, box_y, box_w, box_h));
        }
    }

    let mut subgraph_boxes: Vec<(&str, f64, f64, f64, f64)> =
        Vec::with_capacity(subgraph_order.len());
    for (sg_idx, sg_title) in subgraph_order.iter().enumerate() {
        if let Some((box_x, box_y, box_w, box_h)) = computed_sg_boxes[sg_idx] {
            let header_h = 28.0_f64.min(box_h);
            subgraph_boxes.push((sg_title.as_str(), box_x, box_y, box_w, box_h));
            push_svg_rect(
                root_svg,
                &format!("{prefix}_sg_bg_{sg_idx}"),
                box_x,
                box_y,
                box_w,
                box_h,
                0.0,
                palette.card_bg,
                palette.subgraph_border,
                1.0,
            );
            push_svg_rect(
                root_svg,
                &format!("{prefix}_sg_hdr_{sg_idx}"),
                box_x,
                box_y,
                box_w,
                header_h,
                0.0,
                palette.subgraph_bg,
                palette.subgraph_border,
                1.0,
            );
            push_svg_text(
                root_svg,
                &format!("{prefix}_sg_txt_{sg_idx}"),
                box_x + 12.0,
                box_y + 15.0,
                sg_title,
                "start",
                palette.subgraph_text,
                "12",
                "600",
                "'Inter', system-ui, -apple-system, sans-serif",
            );
            root_svg.record_hit_target(&hits.target(
                hits.group_kind,
                hits.group_id(sg_title),
                sg_title,
                (box_x, box_y, box_w, box_h),
            ));
        }
    }

    // 3. Edges & arrowheads (`C-6`)
    let routes = push_layered_edges(
        root_svg,
        prefix,
        &node_coords,
        &node_dims,
        &node_subgraphs,
        &node_ancestors,
        &subgraph_boxes,
        edges,
        is_horizontal,
        is_reversed,
        palette,
    );

    // 4. Deduplicated Flowchart / State Nodes (`C-6` / `C-8`)
    for (idx, node) in nodes.iter().enumerate() {
        let (nx, ny) = node_coords[idx];
        let (nw, nh) = node_dims[idx];
        push_flowchart_node_shape(root_svg, prefix, idx, node, nx, ny, nw, nh, palette);
        // `[*]` pseudostates have generated ids: nothing for a host to act on.
        if matches!(node.shape, FlowchartShape::StartCircle | FlowchartShape::EndBullseye) {
            continue;
        }
        let label = node.lines.join(" ");
        let outline = node_hit_outline(node.shape, nx, ny, nw, nh);
        root_svg.record_hit_target(
            &hits
                .target(hits.node_kind, &node.id, &label, (nx, ny, nw, nh))
                .with_polygon(outline.as_slice()),
        );
    }

    // Edges after nodes, so keyboard navigation reaches every node first.
    let node_ids: Vec<&str> = nodes
        .iter()
        .map(|n| match n.shape {
            FlowchartShape::StartCircle | FlowchartShape::EndBullseye => "[*]",
            _ => n.id.as_str(),
        })
        .collect();
    record_edge_targets(root_svg, edges, &routes, &node_ids);

    // 5. Fallback items
    let mut fb_y = fallback_start_y;
    for (f_idx, item) in fallback_items.iter().enumerate() {
        root_svg.record_note(CompileNote::UnreadStatement(item));
        push_svg_text(
            root_svg,
            &format!("{prefix}_item_{f_idx}"),
            34.0,
            fb_y + 10.0,
            item,
            "start",
            palette.fallback_text,
            "12",
            "400",
            "monospace",
        );
        fb_y += 26.0;
    }

    (view_width as f32, view_height as f32)
}
