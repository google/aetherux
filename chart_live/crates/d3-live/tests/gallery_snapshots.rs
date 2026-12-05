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

//! End-to-end gallery compatibility, interaction, diagnostic, and bundle-budget tests for
//! `d3-live`.

use std::time::Instant;

use chart_live_scene::ChartScene;
use d3_live::{D3Engine, EngineOptions, InputEvent, RunRequest, ENGINE_BUNDLE_JS, ENGINE_CHUNKS};
use miniz_oxide::deflate::compress_to_vec_zlib;
use serde_json::json;

const CORE_BUNDLE_JS: &str = include_str!(env!("D3_LIVE_CORE_BUNDLE"));
const SAMPLE_CHART_BUNDLE_JS: &str = include_str!(env!("D3_LIVE_SAMPLE_CHART_BUNDLE"));

#[test]
fn bundle_sizes_stay_within_clean_room_budgets() {
    let full_min = ENGINE_BUNDLE_JS.len();
    let full_gz = compress_to_vec_zlib(ENGINE_BUNDLE_JS.as_bytes(), 9).len();
    let core_min = CORE_BUNDLE_JS.len();
    let core_gz = compress_to_vec_zlib(CORE_BUNDLE_JS.as_bytes(), 9).len();
    let chart_min = SAMPLE_CHART_BUNDLE_JS.len();
    let chart_gz = compress_to_vec_zlib(SAMPLE_CHART_BUNDLE_JS.as_bytes(), 9).len();

    eprintln!(
        "d3-live bundle sizes: engine={full_min} B min / {full_gz} B gz; core={core_min} B min / {core_gz} B gz; per-chart={chart_min} B min / {chart_gz} B gz"
    );
    let mut chunk_sizes = Vec::new();
    for &(id, src) in ENGINE_CHUNKS {
        let c_min = src.len();
        let c_gz = compress_to_vec_zlib(src.as_bytes(), 9).len();
        eprintln!("  chunk {id:10}: {c_min:6} B min / {c_gz:6} B gz");
        chunk_sizes.push((id, c_gz));
    }
    // Hybrid Core engine (`d3-live-engine.min.js`) and Web Core ESM (`d3-live-core.min.mjs`) stay
    // well below monolithic D3 v7 + DOM/sandbox shim (~108 KiB gz), with headroom for Closure-
    // compiled external module wrappers.
    assert!(full_gz < 76 * 1024, "engine gz size {full_gz} B exceeded 76 KiB budget");
    assert!(core_gz < 76 * 1024, "core gz size {core_gz} B exceeded 76 KiB budget");
    assert!(chart_gz < 46 * 1024, "per-chart gz size {chart_gz} B exceeded 46 KiB budget");
    for (id, c_gz) in chunk_sizes {
        assert!(c_gz < 20 * 1024, "chunk {id} gz size {c_gz} B exceeded 20 KiB budget");
    }
}

#[test]
fn renders_all_21_d3_v7_gallery_chart_families_deterministically() {
    let gallery: &[(&str, serde_json::Value, &str)] = &[
        (
            "01_bar_chart",
            json!([{"m": "Jan", "v": 32}, {"m": "Feb", "v": 58}, {"m": "Mar", "v": 45}, {"m": "Apr", "v": 76}]),
            r#"
            const x = d3.scaleBand().domain(data.map(d => d.m)).range([36, width - 12]).padding(0.2);
            const y = d3.scaleLinear().domain([0, d3.max(data, d => d.v)]).nice().range([height - 24, 12]);
            svg.append("g").attr("transform", `translate(0,${height - 24})`).call(d3.axisBottom(x));
            svg.append("g").attr("transform", "translate(36,0)").call(d3.axisLeft(y).ticks(5));
            svg.selectAll("rect.bar").data(data).join("rect")
              .attr("class", "bar").attr("id", d => `bar-${d.m}`)
              .attr("x", d => x(d.m)).attr("y", d => y(d.v))
              .attr("width", x.bandwidth()).attr("height", d => y(0) - y(d.v))
              .attr("fill", "steelblue");
            "#,
        ),
        (
            "02_stacked_bar",
            json!([{"q": "Q1", "a": 20, "b": 30}, {"q": "Q2", "a": 35, "b": 25}, {"q": "Q3", "a": 40, "b": 45}]),
            r#"
            const series = d3.stack().keys(["a", "b"])(data);
            const x = d3.scaleBand().domain(data.map(d => d.q)).range([36, width - 12]).padding(0.25);
            const y = d3.scaleLinear().domain([0, 90]).range([height - 24, 12]);
            const color = d3.scaleOrdinal().domain(["a", "b"]).range(d3.schemeTableau10);
            svg.selectAll("g.layer").data(series).join("g")
              .attr("class", "layer").attr("fill", d => color(d.key))
              .selectAll("rect").data(d => d).join("rect")
              .attr("x", d => x(d.data.q)).attr("y", d => y(d[1]))
              .attr("height", d => y(d[0]) - y(d[1])).attr("width", x.bandwidth());
            "#,
        ),
        (
            "03_streamgraph_wiggle",
            json!([
                {"t": 0, "a": 12, "b": 18, "c": 9},
                {"t": 1, "a": 24, "b": 14, "c": 20},
                {"t": 2, "a": 16, "b": 28, "c": 15},
                {"t": 3, "a": 30, "b": 19, "c": 22}
            ]),
            r#"
            const series = d3.stack().keys(["a", "b", "c"]).offset(d3.stackOffsetWiggle).order(d3.stackOrderInsideOut)(data);
            const x = d3.scaleLinear().domain([0, 3]).range([16, width - 16]);
            const y = d3.scaleLinear()
              .domain([d3.min(series, s => d3.min(s, d => d[0])), d3.max(series, s => d3.max(s, d => d[1]))])
              .range([height - 16, 16]);
            const areaGen = d3.area().x(d => x(d.data.t)).y0(d => y(d[0])).y1(d => y(d[1])).curve(d3.curveBasis);
            svg.selectAll("path").data(series).join("path")
              .attr("d", areaGen).attr("fill", (_, i) => d3.schemeObservable10[i]);
            "#,
        ),
        (
            "04_multiline_utc",
            json!([
                {"s": "web", "d": "2026-01-01", "v": 10}, {"s": "web", "d": "2026-02-01", "v": 28}, {"s": "web", "d": "2026-03-01", "v": 22},
                {"s": "ios", "d": "2026-01-01", "v": 14}, {"s": "ios", "d": "2026-02-01", "v": 19}, {"s": "ios", "d": "2026-03-01", "v": 34}
            ]),
            r##"
            const parse = d3.utcParse("%Y-%m-%d");
            const rows = data.map(r => ({...r, dt: parse(r.d)}));
            const x = d3.scaleUtc().domain(d3.extent(rows, r => r.dt)).range([36, width - 12]);
            const y = d3.scaleLinear().domain([0, 40]).range([height - 24, 12]);
            const ln = d3.line().x(r => x(r.dt)).y(r => y(r.v)).curve(d3.curveMonotoneX);
            svg.append("g").attr("transform", `translate(0,${height - 24})`).call(d3.axisBottom(x).ticks(3));
            for (const [key, pts] of d3.group(rows, r => r.s)) {
              svg.append("path").datum(pts).attr("fill", "none").attr("stroke", key === "web" ? "#2563eb" : "#16a34a").attr("stroke-width", 2).attr("d", ln);
            }
            "##,
        ),
        (
            "05_donut_pie",
            json!([{"label": "Compute", "value": 45}, {"label": "Storage", "value": 30}, {"label": "Network", "value": 25}]),
            r#"
            const g = svg.append("g").attr("transform", `translate(${width / 2},${height / 2})`);
            const arcs = d3.pie().value(d => d.value).padAngle(0.03)(data);
            const arcGen = d3.arc().innerRadius(42).outerRadius(90).cornerRadius(4);
            g.selectAll("path").data(arcs).join("path")
              .attr("id", d => `slice-${d.data.label}`)
              .attr("d", arcGen)
              .attr("fill", (_, i) => d3.schemeTableau10[i]);
            g.selectAll("text").data(arcs).join("text")
              .attr("transform", d => `translate(${arcGen.centroid(d)})`)
              .attr("text-anchor", "middle").attr("dy", "0.32em").text(d => d.data.label);
            "#,
        ),
        (
            "06_scatter_symbols",
            json!([[10, 20], [40, 80], [65, 45], [90, 70]]),
            r#"
            const x = d3.scaleLinear().domain([0, 100]).range([32, width - 16]);
            const y = d3.scaleLinear().domain([0, 100]).range([height - 24, 16]);
            const sym = d3.symbol().type((_, i) => d3.symbols[i % d3.symbols.length]).size(80);
            svg.selectAll("path.pt").data(data).join("path")
              .attr("class", "pt")
              .attr("transform", d => `translate(${x(d[0])},${y(d[1])})`)
              .attr("d", sym).attr("fill", "crimson");
            "#,
        ),
        (
            "07_treemap",
            json!({"name": "root", "children": [{"name": "A", "v": 40}, {"name": "B", "v": 25}, {"name": "C", "v": 15}]}),
            r#"
            const root = d3.hierarchy(data).sum(d => d.v || 0).sort((a, b) => b.value - a.value);
            d3.treemap().size([width, height]).padding(3)(root);
            svg.selectAll("rect").data(root.leaves()).join("rect")
              .attr("id", d => `cell-${d.data.name}`)
              .attr("x", d => d.x0).attr("y", d => d.y0)
              .attr("width", d => d.x1 - d.x0).attr("height", d => d.y1 - d.y0)
              .attr("fill", (_, i) => d3.schemeSet2[i]);
            "#,
        ),
        (
            "08_circle_pack",
            json!({"name": "root", "children": [{"name": "X", "v": 30}, {"name": "Y", "v": 50}, {"name": "Z", "v": 20}]}),
            r##"
            const root = d3.hierarchy(data).sum(d => d.v || 0);
            d3.pack().size([width, height]).padding(4)(root);
            svg.selectAll("circle").data(root.descendants()).join("circle")
              .attr("cx", d => d.x).attr("cy", d => d.y).attr("r", d => d.r)
              .attr("fill", d => d.children ? "none" : "#0ea5e9").attr("stroke", "#334155");
            "##,
        ),
        (
            "09_sunburst_partition",
            json!({"name": "root", "children": [{"name": "P1", "v": 60}, {"name": "P2", "v": 40}]}),
            r#"
            const root = d3.hierarchy(data).sum(d => d.v || 0);
            d3.partition().size([Math.PI * 2, 100])(root);
            const arcGen = d3.arc().startAngle(d => d.x0).endAngle(d => d.x1).innerRadius(d => d.y0).outerRadius(d => d.y1);
            svg.append("g").attr("transform", `translate(${width / 2},${height / 2})`)
              .selectAll("path").data(root.descendants().filter(d => d.depth > 0)).join("path")
              .attr("d", arcGen).attr("fill", (_, i) => d3.schemeTableau10[i]);
            "#,
        ),
        (
            "10_tidy_tree_links",
            json!({"name": "R", "children": [{"name": "L1", "children": [{"name": "L1a"}, {"name": "L1b"}]}, {"name": "L2"}]}),
            r##"
            const root = d3.hierarchy(data);
            d3.tree().size([height - 24, width - 64])(root);
            const g = svg.append("g").attr("transform", "translate(32,12)");
            g.selectAll("path").data(root.links()).join("path")
              .attr("fill", "none").attr("stroke", "#94a3b8")
              .attr("d", d3.linkHorizontal().x(d => d.y).y(d => d.x));
            g.selectAll("circle").data(root.descendants()).join("circle")
              .attr("cx", d => d.y).attr("cy", d => d.x).attr("r", 4).attr("fill", "#1e293b");
            "##,
        ),
        (
            "11_radial_cluster",
            json!({"name": "R", "children": [{"name": "A"}, {"name": "B"}, {"name": "C"}]}),
            r##"
            const root = d3.hierarchy(data);
            d3.cluster().size([Math.PI * 2, 80])(root);
            const g = svg.append("g").attr("transform", `translate(${width / 2},${height / 2})`);
            g.selectAll("path").data(root.links()).join("path")
              .attr("fill", "none").attr("stroke", "#64748b")
              .attr("d", d3.linkRadial().angle(d => d.x).radius(d => d.y));
            "##,
        ),
        (
            "12_chord_ribbon",
            json!([[0, 12, 8], [12, 0, 15], [8, 15, 0]]),
            r##"
            const chords = d3.chord().padAngle(0.05)(data);
            const g = svg.append("g").attr("transform", `translate(${width / 2},${height / 2})`);
            g.selectAll("path.group").data(chords.groups).join("path")
              .attr("class", "group").attr("d", d3.arc().innerRadius(80).outerRadius(90)).attr("fill", "#334155");
            g.selectAll("path.ribbon").data(chords).join("path")
              .attr("class", "ribbon").attr("d", d3.ribbon().radius(80)).attr("fill", "#3b82f6").attr("fill-opacity", 0.7);
            "##,
        ),
        (
            "13_sankey_flow",
            json!({
                "nodes": [{"id": "Src"}, {"id": "Mid"}, {"id": "Out"}],
                "links": [{"source": "Src", "target": "Mid", "value": 30}, {"source": "Mid", "target": "Out", "value": 30}]
            }),
            r##"
            const sk = d3.sankey().nodeId(d => d.id).nodeWidth(16).nodePadding(12).extent([[16, 16], [width - 16, height - 16]]);
            const {nodes, links} = sk(data);
            svg.selectAll("path.link").data(links).join("path")
              .attr("class", "link").attr("d", d3.sankeyLinkHorizontal()).attr("fill", "none")
              .attr("stroke", "#60a5fa").attr("stroke-width", d => Math.max(1, d.width));
            svg.selectAll("rect.node").data(nodes).join("rect")
              .attr("class", "node").attr("x", d => d.x0).attr("y", d => d.y0)
              .attr("width", d => d.x1 - d.x0).attr("height", d => d.y1 - d.y0).attr("fill", "#1d4ed8");
            "##,
        ),
        (
            "14_force_graph_kernel",
            json!({
                "nodes": [{"id": "n0"}, {"id": "n1"}, {"id": "n2"}, {"id": "n3"}],
                "links": [{"source": "n0", "target": "n1"}, {"source": "n1", "target": "n2"}, {"source": "n2", "target": "n3"}, {"source": "n3", "target": "n0"}]
            }),
            r##"
            const nodes = data.nodes.map(d => ({...d}));
            const links = data.links.map(d => ({...d}));
            d3.forceSimulation(nodes)
              .force("link", d3.forceLink(links).id(d => d.id).distance(40))
              .force("charge", d3.forceManyBody().strength(-80))
              .force("center", d3.forceCenter(width / 2, height / 2))
              .force("collide", d3.forceCollide(8))
              .tick(80);
            svg.selectAll("line").data(links).join("line")
              .attr("x1", d => d.source.x).attr("y1", d => d.source.y)
              .attr("x2", d => d.target.x).attr("y2", d => d.target.y).attr("stroke", "#94a3b8");
            svg.selectAll("circle").data(nodes).join("circle")
              .attr("cx", d => d.x).attr("cy", d => d.y).attr("r", 6).attr("fill", "#ef4444");
            "##,
        ),
        (
            "15_contours_kernel",
            json!([]),
            r##"
            const gw = 24, gh = 16;
            const grid = new Float64Array(gw * gh);
            for (let y = 0; y < gh; y++) {
              for (let x = 0; x < gw; x++) {
                grid[y * gw + x] = Math.exp(-((x - 12) ** 2 + (y - 8) ** 2) / 24);
              }
            }
            const bands = d3.contours().size([gw, gh]).thresholds([0.2, 0.5, 0.8])(grid);
            const pathGen = d3.geoPath(d3.geoIdentity().scale(width / gw));
            svg.selectAll("path").data(bands).join("path")
              .attr("d", pathGen).attr("fill", d => d3.interpolateViridis(d.value)).attr("stroke", "#0f172a");
            "##,
        ),
        (
            "16_delaunay_voronoi_kernel",
            json!([[60, 50], [180, 70], [290, 60], [120, 170], [240, 180]]),
            r##"
            const del = d3.Delaunay.from(data);
            const vor = del.voronoi([8, 8, width - 8, height - 8]);
            svg.append("path").attr("d", vor.render()).attr("fill", "none").attr("stroke", "#64748b");
            svg.append("path").attr("d", del.renderHull()).attr("fill", "none").attr("stroke", "#2563eb").attr("stroke-width", 2);
            "##,
        ),
        (
            "17_geo_projection_graticule",
            json!({
                "type": "Feature",
                "geometry": {"type": "Polygon", "coordinates": [[[-10, 35], [30, 35], [30, 60], [-10, 60], [-10, 35]]]}
            }),
            r##"
            const proj = d3.geoNaturalEarth1().fitExtent([[12, 12], [width - 12, height - 12]], {type: "Sphere"});
            const gp = d3.geoPath(proj);
            svg.append("path").datum({type: "Sphere"}).attr("d", gp).attr("fill", "#e0f2fe");
            svg.append("path").datum(d3.geoGraticule10()).attr("d", gp).attr("fill", "none").attr("stroke", "#bae6fd");
            svg.append("path").datum(data).attr("d", gp).attr("fill", "#0284c7");
            "##,
        ),
        (
            "18_heatmap_titles",
            json!([{"x": "Mon", "y": "AM", "v": 0.2}, {"x": "Mon", "y": "PM", "v": 0.8}, {"x": "Tue", "y": "AM", "v": 0.6}, {"x": "Tue", "y": "PM", "v": 0.9}]),
            r##"
            const xs = d3.scaleBand().domain(["Mon", "Tue"]).range([40, width - 16]).padding(0.1);
            const ys = d3.scaleBand().domain(["AM", "PM"]).range([16, height - 24]).padding(0.1);
            const color = d3.scaleSequential(d3.interpolateInferno).domain([0, 1]);
            const cells = svg.selectAll("rect").data(data).join("rect")
              .attr("id", d => `${d.x}-${d.y}`)
              .attr("x", d => xs(d.x)).attr("y", d => ys(d.y))
              .attr("width", xs.bandwidth()).attr("height", ys.bandwidth())
              .attr("fill", d => color(d.v));
            cells.append("title").text(d => `${d.x} ${d.y}: ${d3.format(".0%")(d.v)}`);
            "##,
        ),
        (
            "19_histogram_bin",
            json!([]),
            r##"
            const norm = d3.randomNormal(50, 12);
            const samples = d3.range(200).map(() => norm());
            const x = d3.scaleLinear().domain([0, 100]).range([32, width - 12]);
            const bins = d3.bin().domain(x.domain()).thresholds(x.ticks(12))(samples);
            const y = d3.scaleLinear().domain([0, d3.max(bins, b => b.length)]).nice().range([height - 24, 12]);
            svg.selectAll("rect").data(bins).join("rect")
              .attr("x", b => x(b.x0) + 1).attr("y", b => y(b.length))
              .attr("width", b => Math.max(0, x(b.x1) - x(b.x0) - 1))
              .attr("height", b => y(0) - y(b.length)).attr("fill", "#8b5cf6");
            "##,
        ),
        (
            "20_box_whisker_stats",
            json!([12, 18, 22, 25, 29, 31, 35, 42, 58]),
            r##"
            const q1 = d3.quantile(data, 0.25);
            const med = d3.median(data);
            const q3 = d3.quantile(data, 0.75);
            const [lo, hi] = d3.extent(data);
            const y = d3.scaleLinear().domain([0, 65]).range([height - 20, 20]);
            const cx = width / 2;
            svg.append("line").attr("x1", cx).attr("x2", cx).attr("y1", y(lo)).attr("y2", y(hi)).attr("stroke", "#334155");
            svg.append("rect").attr("x", cx - 24).attr("y", y(q3)).attr("width", 48).attr("height", y(q1) - y(q3)).attr("fill", "#93c5fd").attr("stroke", "#1d4ed8");
            svg.append("line").attr("x1", cx - 24).attr("x2", cx + 24).attr("y1", y(med)).attr("y2", y(med)).attr("stroke", "#1e3a8a").attr("stroke-width", 2);
            "##,
        ),
        (
            "21_radial_area_chart",
            json!([0, 1, 2, 3, 4, 5]),
            r#"
            const ang = d3.scaleLinear().domain([0, 6]).range([0, Math.PI * 2]);
            const rad = d3.scaleRadial().domain([0, 100]).range([20, 95]);
            const gen = d3.areaRadial().angle(d => ang(d)).innerRadius(rad(20)).outerRadius(d => rad(40 + d * 10)).curve(d3.curveLinearClosed);
            svg.append("g").attr("transform", `translate(${width / 2},${height / 2})`)
              .append("path").datum(data).attr("d", gen).attr("fill", "teal").attr("fill-opacity", 0.6);
            "#,
        ),
    ];

    let cold_start = Instant::now();
    let mut engine_a = D3Engine::new(EngineOptions::default()).expect("engine A");
    let cold_ms = cold_start.elapsed().as_secs_f64() * 1000.0;
    let mut engine_b = D3Engine::new(EngineOptions::default()).expect("engine B");
    eprintln!("D3Engine Boa cold load: {cold_ms:.2} ms");

    for &(name, ref data, code) in gallery {
        let req =
            RunRequest::new(code).with_scene_id(name).with_data(data.clone()).with_size(360, 240);
        let t0 = Instant::now();
        let out_a = engine_a.run(&req).unwrap_or_else(|e| panic!("{name} failed: {e:?}"));
        let warm_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let out_b = engine_b.run(&req).unwrap_or_else(|e| panic!("{name} run B failed: {e:?}"));

        // Byte-for-byte determinism across independent engine instances.
        assert_eq!(out_a.svg(), out_b.svg(), "{name}: SVG output was non-deterministic");
        assert_eq!(out_a.cl2d(), out_b.cl2d(), "{name}: CL2D output was non-deterministic");
        assert!(!out_a.scene.items.is_empty(), "{name}: produced 0 ChartScene items");
        assert!(out_a.ae2d().starts_with(b"AE2D"), "{name}: invalid AE2D header");

        // Verify roundtrip CL2D decode.
        let decoded = ChartScene::from_cl2d(&out_a.cl2d()).expect("roundtrip CL2D");
        assert_eq!(decoded.items.len(), out_a.scene.items.len(), "{name}: CL2D item mismatch");

        if name == "18_heatmap_titles" {
            let mon_pm = out_a.scene.hit("Mon-PM").expect("Mon-PM hit");
            assert_eq!(mon_pm.tooltip.as_deref(), Some("Mon PM: 80%"));
        }
        if name == "05_donut_pie" {
            // Center hole `(180, 120)` and 12-o'clock `padAngle(0.03)` gap `(180, 55)` must NOT hit
            // any wedge!
            assert!(
                out_a.scene.hit_test(180.0, 120.0).is_none(),
                "donut center hole must not hit a wedge"
            );
            assert!(
                out_a.scene.hit_test(180.0, 55.0).is_none(),
                "donut 12-o'clock padAngle gap must not hit a wedge"
            );
            // Outer ring inside first wedge `(210, 63)` MUST hit `slice-Compute`!
            let hit = out_a.scene.hit_test(210.0, 63.0).expect("donut top-right wedge hit");
            assert_eq!(hit.id, "slice-Compute");
        }
        eprintln!(
            "  [{name}] {} items, {} hits in {warm_ms:.2} ms",
            out_a.scene.items.len(),
            out_a.scene.hits.len()
        );
    }
}

#[test]
fn dispatches_pointer_bubbling_zoom_brush_transitions_and_tooltips() {
    let mut engine = D3Engine::new(EngineOptions::default()).unwrap();

    // 1. Bubbling `.on("click")`, `d3.pointer()`, and `.tooltip` div capture.
    let interactive = engine
        .run(
            &RunRequest::new(
                r##"
                const tip = d3.select("body").append("div").attr("class", "tooltip").style("opacity", 0);
                const g = svg.append("g").attr("transform", "translate(20, 30)")
                  .on("click", function(event) {
                    const [lx, ly] = d3.pointer(event, this);
                    emit("groupClick", {lx: Math.round(lx), ly: Math.round(ly)});
                  });
                g.append("rect")
                  .attr("id", "btn")
                  .attr("x", 10).attr("y", 15).attr("width", 80).attr("height", 40)
                  .attr("fill", "#2563eb")
                  .on("click", function(_ev) {
                    d3.select(this).attr("fill", "#16a34a");
                    tip.style("opacity", 1).style("left", "50px").style("top", "40px").html("<b>Clicked!</b>");
                    emit("rectClick", "btn");
                  });
                "##,
            )
            .with_scene_id("ui"),
        )
        .unwrap();
    assert!(!interactive.is_static_eligible);
    assert_eq!(interactive.d3_scene.picks.len(), 2);

    // Click at world (50, 60) -> local to `g` is (30, 30), inside rect `[10..90, 15..55]`.
    let patch = engine.dispatch("ui", &InputEvent::click(50.0, 60.0)).unwrap();
    assert_eq!(patch.hit.as_ref().map(|h| h.id.as_str()), Some("btn"));
    assert_eq!(patch.emitted.len(), 2, "both rect and ancestor group handlers fired");
    assert_eq!(patch.emitted[0].name, "rectClick");
    assert_eq!(patch.emitted[1].name, "groupClick");
    assert_eq!(patch.emitted[1].payload["lx"].as_f64(), Some(30.0));
    assert_eq!(patch.emitted[1].payload["ly"].as_f64(), Some(30.0));
    assert_eq!(
        patch.d3_scene.tooltip.as_ref().map(|t| (t.visible, t.text.as_str())),
        Some((true, "Clicked!"))
    );

    // 2. Zoom behavior + rescaleX.
    engine
        .run(
            &RunRequest::new(
                r#"
                const plot = svg.append("g").attr("id", "plot");
                plot.append("circle").attr("cx", 100).attr("cy", 100).attr("r", 10);
                const zm = d3.zoom().scaleExtent([0.5, 4]).on("zoom", (ev) => {
                  plot.attr("transform", ev.transform.toString());
                  emit("zoomed", ev.transform.k);
                });
                svg.call(zm);
                "#,
            )
            .with_scene_id("zoom_scene"),
        )
        .unwrap();
    let z_patch =
        engine.dispatch("zoom_scene", &InputEvent::zoom_wheel(180.0, 120.0, 2.0)).unwrap();
    assert_eq!(z_patch.emitted[0].name, "zoomed");
    assert_eq!(z_patch.emitted[0].payload, json!(2.0));

    // 3. BrushX selection dispatch.
    engine
        .run(
            &RunRequest::new(
                r#"
                const bx = d3.brushX().extent([[20, 20], [340, 80]]).on("end", (ev) => {
                  emit("brushed", ev.selection);
                });
                svg.append("g").attr("class", "brush").call(bx);
                "#,
            )
            .with_scene_id("brush_scene"),
        )
        .unwrap();
    let b_patch = engine.dispatch("brush_scene", &InputEvent::brush(json!([60, 180]))).unwrap();
    assert_eq!(b_patch.emitted.last().unwrap().payload, json!([60, 180]));

    // 4. Declarative transition stepping.
    let anim = engine
        .run(
            &RunRequest::new(
                r#"
                svg.append("rect").attr("id", "bar").attr("x", 0).attr("y", 10).attr("width", 20).attr("height", 20)
                  .transition().duration(200).ease(d3.easeLinear).attr("width", 120)
                  .on("end", () => emit("done", true));
                "#,
            )
            .with_scene_id("tween_scene"),
        )
        .unwrap();
    // One live transition is declared, so hosts keep stepping; values resolve when it starts.
    assert_eq!(anim.d3_scene.tweens.len(), 1);
    let mid = engine.step("tween_scene", 100.0).unwrap();
    assert!(mid.mutated);
    let fin = engine.step("tween_scene", 120.0).unwrap();
    assert_eq!(fin.emitted.len(), 1, "unexpected fin.emitted: {:?}", fin.emitted);
    assert_eq!(fin.emitted[0].name, "done");
}

#[test]
fn enforces_security_sandbox_and_reports_dl_diagnostics() {
    let mut engine = D3Engine::new(EngineOptions::default()).unwrap();

    // Network fetch -> DL301 (AE3003)
    let r1 = engine.validate(&RunRequest::new(r#"d3.csv("https://evil.example/x.csv");"#));
    assert!(!r1.ok);
    assert_eq!(r1.diagnostics[0].code, "DL301");
    assert_eq!(r1.diagnostics[0].aether_code(), "AE3003");

    // Raw HTML injection on SVG -> DL302 (AE3003)
    let r2 = engine.validate(&RunRequest::new(r#"svg.html("<script>alert(1)</script>");"#));
    assert!(!r2.ok);
    assert_eq!(r2.diagnostics[0].code, "DL302");

    // Disallowed foreignObject -> DL303 (AE3003)
    let r3 = engine.validate(&RunRequest::new(r#"svg.append("foreignObject");"#));
    assert!(!r3.ok);
    assert_eq!(r3.diagnostics[0].code, "DL303");

    // Node cap -> DL201 (AE3002)
    let mut capped_req =
        RunRequest::new(r#"svg.selectAll("circle").data(d3.range(50)).join("circle");"#);
    capped_req.max_nodes = 10;
    let r4 = engine.validate(&capped_req);
    assert!(!r4.ok);
    assert_eq!(r4.diagnostics[0].code, "DL201");
    assert_eq!(r4.diagnostics[0].aether_code(), "AE3002");

    // Dynamic code constructors (`eval`, `Function`) locked down in hardened sandbox.
    let r5 = engine.validate(&RunRequest::new(r#"eval("1 + 1");"#));
    assert!(!r5.ok);
    let r6 = engine.validate(&RunRequest::new(r#"(function(){}).constructor("return 1")();"#));
    assert!(!r6.ok);
}

#[test]
fn lazy_chunks_stay_unloaded_for_core_charts_and_accelerate_heavy_kernels_in_boa() {
    let t_cold = Instant::now();
    let mut engine = D3Engine::new(EngineOptions::default()).unwrap();
    eprintln!(
        "D3Engine Hybrid Core Boa cold load: {:.2} ms",
        t_cold.elapsed().as_secs_f64() * 1000.0
    );
    assert!(
        engine.loaded_chunks().unwrap().is_empty(),
        "cold realm must load zero specialist chunks"
    );

    // 1. Standard Cartesian bar + line + transition chart touches ONLY Core -> 0 chunks loaded.
    engine
        .run(&RunRequest::new(
            r#"
            const x = d3.scaleBand().domain(["A", "B", "C"]).range([30, width - 10]).padding(0.2);
            const y = d3.scaleLinear().domain([0, 100]).range([height - 20, 10]);
            svg.append("g").attr("transform", `translate(0,${height - 20})`).call(d3.axisBottom(x));
            svg.selectAll("rect").data([20, 60, 80]).join("rect")
              .attr("x", (_, i) => x(["A", "B", "C"][i]))
              .attr("y", d => y(d))
              .attr("width", x.bandwidth())
              .attr("height", d => y(0) - y(d))
              .attr("fill", d3.schemeTableau10[0]);
            "#,
        ))
        .unwrap();
    assert_eq!(engine.loaded_chunks().unwrap(), Vec::<String>::new());

    // 2. Destructuring `geoPath` + `geoNaturalEarth1` loads ONLY `geo`.
    engine
        .run(&RunRequest::new(
            r##"
            const {geoNaturalEarth1, geoPath, geoGraticule10} = d3;
            const path = geoPath(geoNaturalEarth1().scale(80).translate([180, 120]));
            svg.append("path").attr("d", path(geoGraticule10())).attr("fill", "none").attr("stroke", "#64748b");
            "##,
        ))
        .unwrap();
    assert_eq!(engine.loaded_chunks().unwrap(), vec!["geo".to_string()]);

    // 3. Heavy `forceSimulation` (200 nodes x 300 ticks), `contours` (120x120 x 12), and `Delaunay`
    // (600 points + Voronoi) complete well inside the 200 ms / 250k-loop Boa ceiling via the native
    // kernels (`__d3_live_force__`, `__d3_live_contours__`, `__d3_live_delaunay__`).
    let t_force = Instant::now();
    let f_out = engine
        .run(&RunRequest::new(
            r#"
            const nodes = Array.from({length: 200}, (_, i) => ({id: i}));
            const links = Array.from({length: 300}, (_, i) => ({source: i % 200, target: (i * 7 + 3) % 200}));
            const sim = d3.forceSimulation(nodes)
              .force("charge", d3.forceManyBody().strength(-30))
              .force("link", d3.forceLink(links).distance(25))
              .force("center", d3.forceCenter(180, 120))
              .stop();
            sim.tick(300);
            emit("alpha", +sim.alpha().toFixed(4));
            svg.append("circle").attr("cx", nodes[0].x).attr("cy", nodes[0].y).attr("r", 3);
            "#,
        ))
        .expect("200n x 300t forceSimulation must succeed via the native force kernel");
    eprintln!(
        "200n x 300t forceSimulation in Boa: {:.2} ms",
        t_force.elapsed().as_secs_f64() * 1000.0
    );
    assert!(f_out.emitted[0].payload.as_f64().unwrap() < 0.01);

    let t_spatial = Instant::now();
    let s_out = engine
        .run(&RunRequest::new(
            r##"
            const vals = new Float64Array(120 * 120);
            for (let y = 0; y < 120; y++) {
              for (let x = 0; x < 120; x++) vals[y * 120 + x] = Math.sin(x / 10) * Math.cos(y / 10);
            }
            const bands = d3.contours().size([120, 120]).thresholds(12)(vals);
            const rng = d3.randomLcg(42);
            const pts = Array.from({length: 600}, () => [rng() * 360, rng() * 240]);
            const del = d3.Delaunay.from(pts);
            const vor = del.voronoi([0, 0, 360, 240]);
            emit("counts", [bands.length, del.triangles.length > 1000, vor.cellPolygon(0).length >= 3]);
            svg.append("path").attr("d", vor.renderCell(0)).attr("fill", "#2563eb");
            "##,
        ))
        .expect("120x120x12 contours + 600pt Voronoi must succeed via Rust kernels");
    eprintln!(
        "120x120x12 contours + 600pt Voronoi in Boa: {:.2} ms",
        t_spatial.elapsed().as_secs_f64() * 1000.0
    );
    assert_eq!(s_out.emitted[0].payload, json!([10, true, true]));

    // 4. Aliasing `d3` (`const lib = d3; lib["csv" + "Parse"]`) hides which members are used, so
    // `requiredChunks` loads every chunk before the script runs and the lookup succeeds.
    let dyn_out = engine
        .run(&RunRequest::new(
            r##"
            const lib = d3;
            const fnName = "csv" + "Parse";
            const rows = lib[fnName]("a,b\n1,2\n3,4");
            const arr = [1, 2, 3, 4, 5, 6];
            d3.shuffle(arr);
            emit("dyn", {rows: rows.length, shuffled: arr});
            svg.append("rect").attr("width", 10).attr("height", 10);
            "##,
        ))
        .expect("dynamic aliased chunk access + seeded shuffle must succeed in Boa");
    assert_eq!(dyn_out.emitted[0].payload["rows"], json!(2));
    // Re-running with the same default seed produces identical `d3.shuffle` order.
    let dyn_out2 = engine
        .run(&RunRequest::new(
            r##"
            const arr = [1, 2, 3, 4, 5, 6];
            d3.shuffle(arr);
            emit("shuffled", arr);
            svg.append("rect").attr("width", 10).attr("height", 10);
            "##,
        ))
        .expect("second seeded shuffle");
    assert_eq!(dyn_out.emitted[0].payload["shuffled"], dyn_out2.emitted[0].payload);
    assert!(engine.loaded_chunks().unwrap().contains(&"data".to_string()));
}

/// Shared summary helpers mirroring the script that produced the real-D3 goldens below.
const PARITY_HELPERS: &str = r##"
function summarizeBands(bands) {
  return bands.map((b) => {
    let rings = 0, verts = 0, signed = 0, outer = 0;
    for (const poly of b.coordinates) {
      poly.forEach((ring, i) => {
        rings++;
        verts += ring.length;
        const a = d3.polygonArea(ring);
        signed += a;
        if (i === 0) outer += a;
      });
    }
    return [+b.value, b.coordinates.length, rings, verts, +signed.toFixed(4), +outer.toFixed(4)];
  });
}
function normTris(tris) {
  const list = [];
  for (let i = 0; i < tris.length; i += 3) {
    const t = [tris[i], tris[i + 1], tris[i + 2]];
    const m = t.indexOf(Math.min(...t));
    list.push([t[m], t[(m + 1) % 3], t[(m + 2) % 3]].join(','));
  }
  list.sort();
  let hsh = 2166136261;
  const s = list.join(';');
  for (let i = 0; i < s.length; i++) { hsh ^= s.charCodeAt(i); hsh = Math.imul(hsh, 16777619) >>> 0; }
  return hsh;
}
function normHull(hull) {
  const a = Array.from(hull);
  const m = a.indexOf(Math.min(...a));
  return a.slice(m).concat(a.slice(0, m));
}
"##;

#[test]
fn native_boa_fast_paths_match_real_d3_v7_goldens() {
    // Goldens come from real D3 v7.9.0 (`d3.contours`, `d3.Delaunay`) on the same inputs. In Boa
    // these inputs take the native Rust paths (`>= 16k` contour cell-thresholds, `>= 256` points),
    // so this pins the fast paths to upstream geometry, ring orientation, boundary handling,
    // saddle resolution, NaN / ±Infinity samples, and Voronoi hull orientation.
    let mut engine = D3Engine::new(EngineOptions {
        execution_ceiling: std::time::Duration::from_secs(5),
        ..EngineOptions::default()
    })
    .unwrap();
    let code = format!(
        r##"{PARITY_HELPERS}
        const g1 = new Float64Array(140 * 120);
        for (let y = 0; y < 120; y++) for (let x = 0; x < 140; x++) {{
          g1[y * 140 + x] = Math.sin(x / 9) * Math.cos(y / 11) + 0.3 * Math.sin((x + y) / 7);
        }}
        const g2 = new Float64Array(130 * 130);
        for (let y = 0; y < 130; y++) for (let x = 0; x < 130; x++) {{
          g2[y * 130 + x] = (Math.floor(x / 13) + Math.floor(y / 13)) % 5;
        }}
        for (let i = 0; i < 40; i++) g2[(i * 37 + 11) % (130 * 130)] = NaN;
        for (let i = 0; i < 20; i++) g2[(i * 53 + 7) % (130 * 130)] = Infinity;
        for (let i = 0; i < 20; i++) g2[(i * 61 + 3) % (130 * 130)] = -Infinity;
        emit("grid1", summarizeBands(d3.contours().size([140, 120]).thresholds([-0.6, -0.2, 0.2, 0.6])(g1)));
        emit("grid2", summarizeBands(d3.contours().size([130, 130]).thresholds([1, 2, 3])(g2)));

        const rng = d3.randomLcg(42);
        const pts = Array.from({{length: 600}}, () => [rng() * 360, rng() * 240]);
        const del = d3.Delaunay.from(pts);
        const vor = del.voronoi([0, 0, 360, 240]);
        let cellArea = 0;
        for (let i = 0; i < pts.length; i++) cellArea += Math.abs(d3.polygonArea(vor.cellPolygon(i)));
        emit("delaunay", {{
          triangles: del.triangles.length,
          triHash: normTris(del.triangles),
          hull: normHull(del.hull),
          find: [del.find(100, 100), del.find(5, 230), del.find(355, 3)],
          neighbors0: Array.from(del.neighbors(0)).sort((a, b) => a - b),
          cellArea: +cellArea.toFixed(3),
        }});
        svg.append("rect").attr("width", 10).attr("height", 10);
        "##
    );
    let out = engine.run(&RunRequest::new(&code)).expect("parity script runs");
    // Boa reports integral numbers as floats; compare every number as f64.
    fn norm(v: &serde_json::Value) -> serde_json::Value {
        match v {
            serde_json::Value::Number(n) => json!(n.as_f64().unwrap()),
            serde_json::Value::Array(a) => serde_json::Value::Array(a.iter().map(norm).collect()),
            serde_json::Value::Object(o) => {
                serde_json::Value::Object(o.iter().map(|(k, v)| (k.clone(), norm(v))).collect())
            }
            other => other.clone(),
        }
    }
    let get = |name: &str| norm(&out.emitted.iter().find(|e| e.name == name).unwrap().payload);
    assert_eq!(
        get("grid1"),
        norm(&json!([
            [-0.6, 1, 9, 1227, 14154.3966, 16555.0293],
            [-0.2, 1, 2, 1440, 10560.3199, 11331.6635],
            [0.2, 10, 10, 1220, 6036.8104, 6036.8104],
            [0.6, 10, 10, 734, 2480.8957, 2480.8957]
        ]))
    );
    assert_eq!(
        get("grid2"),
        norm(&json!([
            [1, 7, 45, 1583, 13320.6563, 13402.6563],
            [2, 11, 38, 1442, 9857.625, 9917.625],
            [3, 14, 31, 1299, 6396.5313, 6434.5313]
        ]))
    );
    assert_eq!(
        get("delaunay"),
        norm(&json!({
            "triangles": 3546,
            "triHash": 2868465700u64,
            "hull": [71, 553, 262, 351, 470, 513, 174, 388, 532, 390, 581, 164, 273, 79, 488, 256],
            "find": [507, 390, 71],
            "neighbors0": [129, 239, 268, 291, 384, 393, 425, 470, 508],
            "cellArea": 86400
        }))
    );
}

#[test]
fn chunk_access_the_host_cannot_see_fails_cleanly_and_later_charts_still_load_chunks() {
    let mut engine = D3Engine::new(EngineOptions::default()).unwrap();
    // A regex literal with a quote hides the rest of its line from `requiredChunks`' masking, so
    // `geo` is not loaded up front. The `d3` getter must then fail with DL305 (never evaluate
    // chunk code inside the running script), and the engine must stay healthy.
    let err = engine
        .run(&RunRequest::new(
            r##"
            const re = /'/; const lib = d3; const path = lib["geo" + "Path"]();
            svg.append("rect").attr("width", 10).attr("height", 10);
            "##,
        ))
        .unwrap_err();
    assert_eq!(err.code, "DL305", "{err:?}");
    assert!(!engine.loaded_chunks().unwrap().contains(&"geo".to_string()));

    // Author scripts see a lexical `globalThis` shim: the chunk hub stays out of reach.
    let out = engine
        .run(&RunRequest::new(
            r##"
            emit("hub", typeof globalThis[Symbol.for("d3_live.chunk_hub")]);
            let evalBlocked = false;
            try { eval("1"); } catch (e) { evalBlocked = true; }
            emit("eval", evalBlocked);
            svg.append("rect").attr("width", 10).attr("height", 10);
            "##,
        ))
        .expect("runs");
    let get = |name: &str| out.emitted.iter().find(|e| e.name == name).unwrap().payload.clone();
    assert_eq!(get("hub"), json!("undefined"));
    assert_eq!(get("eval"), json!(true));

    // A visible reference loads the genuine chunk before the script runs.
    let out = engine
        .run(&RunRequest::new(
            r##"
            const p = d3.geoPath(d3.geoEquirectangular().scale(50).translate([100, 60]));
            emit("ok", typeof p({type: "Sphere"}) === "string");
            svg.append("rect").attr("width", 10).attr("height", 10);
            "##,
        ))
        .expect("runs");
    assert_eq!(out.emitted[0].payload, json!(true));
    assert_eq!(engine.loaded_chunks().unwrap(), vec!["geo".to_string()]);
}

#[test]
fn required_chunks_detects_dynamic_d3_use_but_ignores_prose() {
    let mut engine = D3Engine::new(EngineOptions::default()).unwrap();
    let out = engine
        .run(&RunRequest::new(
            r##"
            const D = D3LiveEngine;
            const all = D.CHUNK_IDS.length;
            const n = (src) => D.requiredChunks(src).length;
            emit("cases", {
              core: n("svg.append('rect').attr('class', 'd3-legend'); // a d3 chart\n/* uses d3 */"),
              member: n("d3.scaleLinear(); d3?.geoPath; d3\n  .interpolateViridis(0.5)"),
              template: n("const s = `d3 ${d3.max([1])}`;"),
              alias: n("const lib = d3; lib.scaleLinear();") === all,
              optionalIndex: n("d3?.['geoPath']") === all,
              assign: n("Object.assign({}, d3)") === all,
              shorthand: n("const o = {d3};") === all,
              inTemplateExpr: n("const s = `${lib(d3)}`;") === all,
              destructure: D.requiredChunks("const {geoPath, geoMercator: m, scaleLinear} = d3;"),
              destructureRest: n("const {geoPath, ...rest} = d3;") === all,
              compare: n("if (x == d3) {}") === all,
            });
            svg.append("rect").attr("width", 10).attr("height", 10);
            "##,
        ))
        .expect("runs");
    assert_eq!(
        out.emitted[0].payload,
        json!({
            "core": 0,
            "member": 2,
            "template": 0,
            "alias": true,
            "optionalIndex": true,
            "assign": true,
            "shorthand": true,
            "inTemplateExpr": true,
            "destructure": ["geo"],
            "destructureRest": true,
            "compare": true
        })
    );
}

#[test]
fn native_force_kernel_matches_upstream_d3_force_bit_for_bit() {
    // The first simulation runs in the native force kernel; the second adds a no-op custom force,
    // so upstream `d3-force` runs it in JS. Both must match real D3 v7.9.0 (node) bit for bit:
    // many-body with per-node strengths and theta, link with ids, center, two-iteration collision
    // with coincident nodes, x, radial, a pinned node, alphaTarget, velocityDecay and a fractional
    // `tick(2.5)`. Initial positions avoid `Math.cos` / `Math.sin`, whose last bit may differ
    // between JS engines.
    let mut engine = D3Engine::new(EngineOptions {
        execution_ceiling: std::time::Duration::from_secs(20),
        ..EngineOptions::default()
    })
    .unwrap();
    let code = r##"
function hex(v) {
  const b = new DataView(new ArrayBuffer(8));
  b.setFloat64(0, v);
  return b.getUint32(0).toString(16).padStart(8, '0') + b.getUint32(4).toString(16).padStart(8, '0');
}
function digest(sim, nodes) {
  let h = 2166136261;
  const s = [sim.alpha(), ...nodes.flatMap((d) => [d.x, d.y, d.vx, d.vy])].map(hex).join('');
  for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619) >>> 0; }
  return {alpha: hex(sim.alpha()), x0: hex(nodes[0].x), y5: hex(nodes[5].y), digest: h};
}
function run(withNoop) {
  const nodes = Array.from({length: 40}, (_, i) => ({id: i, r: 3 + (i % 5), x: (i * 37) % 200, y: (i * 53) % 150}));
  nodes[3].x = nodes[4].x; nodes[3].y = nodes[4].y;
  nodes[0].fx = 90; nodes[0].fy = 60;
  const links = Array.from({length: 60}, (_, i) => ({source: i % 40, target: (i * 7 + 3) % 40}));
  const sim = d3.forceSimulation(nodes)
    .force('charge', d3.forceManyBody().strength((d) => -10 - d.r).theta(0.7))
    .force('link', d3.forceLink(links).id((d) => d.id).distance(25))
    .force('center', d3.forceCenter(180, 120))
    .force('collide', d3.forceCollide((d) => d.r).iterations(2))
    .force('x', d3.forceX(100).strength(0.02))
    .force('radial', d3.forceRadial(80, 180, 120).strength((d, i) => (i % 2 ? 0.01 : 0)))
    .alphaTarget(0.05)
    .velocityDecay(0.3)
    .stop();
  if (withNoop) sim.force('noop', () => {});
  sim.tick(150);
  sim.tick(2.5);
  return digest(sim, nodes);
}
emit('native', run(false));
emit('upstream', run(true));
svg.append("rect").attr("width", 10).attr("height", 10);
"##;
    let out = engine.run(&RunRequest::new(code)).expect("force parity script runs");
    let golden = json!({
        "alpha": "3fb3fa33025da2a1",
        "x0": "4056800000000000",
        "y5": "404b9746f0b5510f",
        "digest": 2238079307u64
    });
    for name in ["native", "upstream"] {
        let mut got = out.emitted.iter().find(|e| e.name == name).unwrap().payload.clone();
        got["digest"] = json!(got["digest"].as_f64().unwrap() as u64);
        assert_eq!(got, golden, "{name}");
    }
}
