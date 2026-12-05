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

//! Script-derived state pre-evaluated at build time (`crate::prerender`):
//! a `useMemo` over a pure helper imported from a local module is on the
//! server-rendered first paint, and one that is not certain stays null.
#![cfg(test)]

use super::*;
use crate::resolver::MemoryFileResolver;
use aether_web_ssr::{CompilerProfile, DiagnosticSink};

/// A helper CEL cannot express (a `while` loop), in its own module.
const SOLAR: &str = r#"
    export function formatSolarClock(hourOfDay: number, season: string): string {
        let hours = Math.floor(hourOfDay);
        let minutes = Math.round((hourOfDay - hours) * 60);
        while (minutes >= 60) {
            minutes -= 60;
            hours += 1;
        }
        let label = String(hours).padStart(2, "0") + ":" + String(minutes).padStart(2, "0");
        if (season) {
            label += " \u2022 " + season;
        }
        return label;
    }
"#;

fn compile_app(main: &str) -> Vec<u8> {
    let sources: HashMap<PathBuf, String> = [("/app/main.tsx", main), ("/app/solar.ts", SOLAR)]
        .iter()
        .map(|(path, source)| (PathBuf::from(*path), (*source).to_string()))
        .collect();
    let resolver = MemoryFileResolver::new(sources);
    let mut sink = DiagnosticSink::new();
    crate::lower::test_support::compile_tsx_file_with_sink_and_profile(
        "/app/main.tsx",
        Some("/app"),
        None,
        &resolver,
        CompilerProfile::Permissive,
        &mut sink,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()))
}

/// The script-derived keys of a compiled screen with their seeds, by key,
/// as the server-rendered page carries them (`dynamic_state`).
fn derived_seeds(pb: &[u8]) -> Vec<(String, serde_json::Value)> {
    let state = ssr_artifacts(pb, "/house").dynamic_state;
    let mut out: Vec<(String, serde_json::Value)> = state
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| k.starts_with("__ae_derived_") && !k.starts_with("__ae_derived_cel_"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn a_memo_over_an_imported_pure_helper_is_on_the_first_paint() {
    let pb = compile_app(
        r#"
        import { formatSolarClock } from './solar';
        export default function House() {
            const [house, setHouse] = useState({ sun: { hourOfDay: 14.5 }, season: "summer" });
            const clock = useMemo(() => formatSolarClock(house.sun.hourOfDay, house.season), [house]);
            return (
                <Box id="root">
                    <Text id="clock">{clock}</Text>
                    <Button id="later" onClick={() => setHouse({ sun: { hourOfDay: 9.25 }, season: "winter" })}>Later</Button>
                </Box>
            );
        }
    "#,
    );
    let seeds = derived_seeds(&pb);
    assert_eq!(seeds.len(), 1, "the memo derives through the script module: {seeds:?}");
    assert_eq!(seeds[0].1, serde_json::json!("14:30 \u{2022} summer"), "{seeds:?}");

    let artifacts = ssr_artifacts(&pb, "/house");
    assert_eq!(artifacts.dynamic_state[&seeds[0].0], seeds[0].1, "hydrates from the same value");
    let html = artifacts.render_shell_root_with_state(&artifacts.dynamic_state);
    assert!(html.contains("14:30 \u{2022} summer"), "the clock is on the first paint: {html}");
    // The module still derives it on load, so the client keeps it current.
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb).expect("parse");
    assert!(format!("{:?}", screen.script_module()).contains("__ae_derive"));
}

#[test]
fn derivations_that_are_not_certain_at_build_time_stay_null() {
    let pb = compile_app(
        r#"
        import { formatSolarClock } from './solar';
        export default function House() {
            const [house] = useState({ sun: { hourOfDay: 14.5 }, season: "summer" });
            const { data } = useQuery("forecast", "/api/forecast");
            const stamp = useMemo(() => formatSolarClock(Date.now() / 3600000, house.season), [house]);
            const sky = useMemo(() => formatSolarClock(house.sun.hourOfDay, data ? data.sky : ""), [house, data]);
            return (
                <Box id="root">
                    <Text id="stamp">{stamp}</Text>
                    <Text id="sky">{sky}</Text>
                </Box>
            );
        }
    "#,
    );
    let seeds = derived_seeds(&pb);
    assert!(!seeds.is_empty(), "both memos derive through the script module");
    for (key, seed) in &seeds {
        assert_eq!(*seed, serde_json::Value::Null, "`{key}` is not certain at build time");
    }
}

const HOUSE_APP: &str = r#"
    import { formatSolarClock } from './solar';
    export default function House() {
        const [house] = useState({ sun: { hourOfDay: 14.5 }, season: "summer" });
        const clock = useMemo(() => formatSolarClock(house.sun.hourOfDay, house.season), [house]);
        return <Box id="root"><Text id="clock">{clock}</Text></Box>;
    }
"#;

/// A seed is only right for the compiled state it was computed from: when a
/// request's state overrides an input (route data, mock data), the page
/// renders the key empty, as before pre-evaluation, and the client derives
/// it on load.
#[test]
fn a_seed_is_not_rendered_for_state_that_overrides_its_inputs() {
    let pb = compile_app(HOUSE_APP);
    let artifacts = ssr_artifacts(&pb, "/house");
    let compiled = artifacts.render_shell_root_with_state(&artifacts.dynamic_state);
    assert!(compiled.contains("14:30 \u{2022} summer"), "{compiled}");

    let mut request = artifacts.dynamic_state.clone();
    request["house"] = serde_json::json!({"sun": {"hourOfDay": 9.25}, "season": "winter"});
    let html = artifacts.render_shell_root_with_state(&request);
    assert!(!html.contains("14:30"), "a stale seed was rendered: {html}");

    // `sys` (viewport, theme) is never an input of a seed.
    let mut request = artifacts.dynamic_state.clone();
    request["sys"] = serde_json::json!({"viewportWidth": 1024});
    let html = artifacts.render_shell_root_with_state(&request);
    assert!(html.contains("14:30 \u{2022} summer"), "{html}");
}

/// The compiler never runs an untrusted route's code.
#[test]
fn an_untrusted_route_is_not_pre_evaluated() {
    let sources: HashMap<PathBuf, String> =
        [("/app/main.tsx", HOUSE_APP), ("/app/solar.ts", SOLAR)]
            .iter()
            .map(|(path, source)| (PathBuf::from(*path), (*source).to_string()))
            .collect();
    let resolver = MemoryFileResolver::new(sources);
    let opts = crate::CompileOptions {
        profile: CompilerProfile::Permissive,
        scripting: true,
        trust: crate::Trust::Untrusted,
        resolve_dir: Some(Path::new("/app")),
        initial_state: None,
        component_libraries: &[],
    };
    let mut sink = DiagnosticSink::new();
    let pb = crate::compile(
        crate::Source::File { path: Path::new("/app/main.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let seeds = derived_seeds(&pb);
    assert!(!seeds.is_empty());
    for (key, seed) in seeds {
        assert_eq!(seed, serde_json::Value::Null, "`{key}`");
    }
}
