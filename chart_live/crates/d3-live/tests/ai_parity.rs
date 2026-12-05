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

//! The web AI bundle (`d3-live-ai`) and `chart-live-ai` select the same marks for every case
//! in `crates/chart-ai/testdata/select_cases.json`.

use boa_engine::{js_string, Context, JsValue, Source};
use serde_json::Value;

const AI_IIFE: &str = include_str!(env!("D3_LIVE_AI_IIFE"));
const CASES: &str = include_str!(env!("SELECT_CASES"));

#[test]
fn typescript_and_rust_talk_to_select_agree() {
    let mut ctx = Context::default();
    ctx.eval(Source::from_bytes(AI_IIFE)).expect("AI bundle loads");
    let fixture: Value = serde_json::from_str(CASES).unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let picks = &fixture["picks"][case["set"].as_str().unwrap()];
        let query = case["query"].as_str().unwrap();
        let js = JsValue::from_json(&serde_json::json!({"picks": picks, "query": query}), &mut ctx).unwrap();
        ctx.global_object().set(js_string!("__case"), js, false, &mut ctx).unwrap();
        let out = ctx
            .eval(Source::from_bytes("JSON.stringify(D3LiveAI.selectByText(__case.picks, __case.query))"))
            .expect("select runs");
        let ts: Value = serde_json::from_str(&out.to_string(&mut ctx).unwrap().to_std_string_escaped()).unwrap();
        let rust = chart_live_ai::select(picks.as_array().unwrap(), query).to_json();
        assert_eq!(ts["ids"], rust["ids"], "ids for {query}");
        assert_eq!(ts["mode"], rust["mode"], "mode for {query}");
        assert_eq!(ts["candidates"], rust["candidates"], "candidates for {query}");
        assert_eq!(ts["ids"], case["ids"], "expected ids for {query}");
    }
}
