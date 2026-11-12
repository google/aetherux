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

use crate::aether_log;
use crate::state::ServerState;
use aether_core::ActiveStudy;
use std::collections::HashMap;

pub fn merge_experiments_to_state(
    live_user_data_json: &str,
    active_studies: &[ActiveStudy],
) -> serde_json::Value {
    let mut state_val: serde_json::Value =
        serde_json::from_str(live_user_data_json).unwrap_or_else(|_| serde_json::json!({}));

    if !state_val.is_object() {
        state_val = serde_json::json!({ "value": state_val });
    }

    if let Some(obj) = state_val.as_object_mut() {
        apply_experiments_to_state(obj, active_studies);
    }
    state_val
}

/// Writes every active study's flags (as strings) into the state map `obj`
/// under `sys.experiments.<flag>`, the key `useExperiment` /
/// `rememberExperiment` read, studies in `study_id` order so a later study
/// wins a shared flag, and records the studies as `_active_studies`
/// (`"<study>:<arm>,..."`). No studies leaves `obj` unchanged.
pub fn apply_experiments_to_state(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    active_studies: &[ActiveStudy],
) {
    let mut sorted_studies = active_studies.to_vec();
    sorted_studies.sort_by(|a, b| a.study_id.cmp(&b.study_id));

    let mut active_study_pairs = Vec::new();
    for study in &sorted_studies {
        active_study_pairs.push(format!("{}:{}", study.study_id, study.arm));
        let mut flags: Vec<(&String, &String)> = study.flags.iter().collect();
        flags.sort();
        for (k, v) in flags {
            obj.insert(
                aether_literal_json::experiment_flag_key(k),
                serde_json::Value::String(v.clone()),
            );
        }
    }

    if !active_study_pairs.is_empty() {
        obj.insert(
            "_active_studies".to_string(),
            serde_json::Value::String(active_study_pairs.join(",")),
        );
    }
}

#[derive(Clone, Debug)]
pub struct MockDataEntry {
    pub value: serde_json::Value,
    pub raw_json: String,
}

pub static MOCK_DATA_CACHE: std::sync::RwLock<Option<HashMap<String, MockDataEntry>>> =
    std::sync::RwLock::new(None);

pub fn preload_mock_data(project_root: &std::path::Path, src_dir_rel: &str) {
    let src_dir = project_root.join(src_dir_rel);
    if !src_dir.exists() || !src_dir.is_dir() {
        return;
    }

    let mut map = HashMap::new();
    collect_mock_files_recursive(&src_dir, &src_dir, &mut map);

    let count = map.len();
    if let Ok(mut lock) = MOCK_DATA_CACHE.write() {
        *lock = Some(map);
    }
    println!(
        "💾 [Mock Data Cache] Preloaded {} dynamic state mock files from '{}' into RAM.",
        count,
        src_dir.display()
    );
}

fn collect_mock_files_recursive(
    current_dir: &std::path::Path,
    base_dir: &std::path::Path,
    map: &mut HashMap<String, MockDataEntry>,
) {
    if let Ok(entries) = std::fs::read_dir(current_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_mock_files_recursive(&path, base_dir, map);
            } else if path.is_file() {
                let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if name.ends_with(".mock.json") {
                    if let Ok(content) = std::fs::read_to_string(&path) {
                        if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&content) {
                            let raw_json =
                                serde_json::to_string(&val).unwrap_or_else(|_| content.clone());
                            let entry = MockDataEntry { value: val, raw_json };
                            let stem = name.trim_end_matches(".mock.json");
                            if let Ok(rel) = path.strip_prefix(base_dir) {
                                let rel_str = rel.to_string_lossy();
                                let route_key = rel_str.trim_end_matches(".mock.json");
                                map.insert(route_key.to_string(), entry.clone());
                                map.insert(format!("/{}", route_key), entry.clone());
                            }
                            map.insert(stem.to_string(), entry.clone());
                            map.insert(format!("/{}", stem), entry);
                        }
                    }
                }
            }
        }
    }
}

pub fn load_mock_data_for_route_entry(
    state: &ServerState,
    route: &str,
) -> (serde_json::Value, String) {
    let clean_route = crate::config::strip_base_path(route).trim_start_matches('/');
    let mut clean_stem = clean_route;
    for ext in &[".html", ".json", ".pb", ".tsx", ".jsx", ".kt", ".kts", ".swift", ".dart"] {
        if let Some(stripped) = clean_stem.strip_suffix(ext) {
            clean_stem = stripped;
        }
    }

    if state.mode == "development" {
        if let Ok(guard) = MOCK_DATA_CACHE.read() {
            if let Some(ref map) = *guard {
                if let Some(entry) =
                    map.get(clean_stem).or_else(|| map.get(clean_route)).or_else(|| map.get(route))
                {
                    return (entry.value.clone(), entry.raw_json.clone());
                }
            }
        }
    }

    let default_val = serde_json::json!({});
    let default_json = "{}".to_string();
    (default_val, default_json)
}

pub fn load_mock_data_for_route_value(state: &ServerState, route: &str) -> serde_json::Value {
    load_mock_data_for_route_entry(state, route).0
}

pub fn load_mock_data_for_route(state: &ServerState, route: &str) -> String {
    let val = load_mock_data_for_route_value(state, route);
    serde_json::to_string(&val).unwrap_or_else(|_| "{}".to_string())
}

pub fn prune_empty_json_fields(val: &mut serde_json::Value) {
    match val {
        serde_json::Value::Object(map) => {
            for (_k, v) in map.iter_mut() {
                prune_empty_json_fields(v);
            }
            map.retain(|k, v| {
                if k == "id" || k == "type" || k == "screenId" || k == "mode" || k == "layout" {
                    return true;
                }
                match v {
                    serde_json::Value::Null => false,
                    serde_json::Value::Array(arr) => !arr.is_empty(),
                    serde_json::Value::Object(obj) => !obj.is_empty(),
                    serde_json::Value::String(s) => s != "null" && s != "\"null\"",
                    _ => true,
                }
            });
        }
        serde_json::Value::Array(arr) => {
            for item in arr.iter_mut() {
                prune_empty_json_fields(item);
            }
        }
        serde_json::Value::String(s) => {
            if (s.starts_with('{') || s.starts_with('[')) && !s.contains("function") {
                if let Ok(mut inner_val) = serde_json::from_str::<serde_json::Value>(s) {
                    prune_empty_json_fields(&mut inner_val);
                    if let Ok(re_encoded) = serde_json::to_string(&inner_val) {
                        *s = re_encoded;
                    }
                }
            }
        }
        _ => {}
    }
}

pub fn parse_dynamic_state_value(v: &str) -> serde_json::Value {
    if let Ok(n) = v.parse::<i64>() {
        serde_json::Value::Number(n.into())
    } else if let Ok(f) = v.parse::<f64>() {
        if let Some(num) = serde_json::Number::from_f64(f) {
            serde_json::Value::Number(num)
        } else {
            serde_json::Value::String(v.to_string())
        }
    } else if let Ok(b) = v.parse::<bool>() {
        serde_json::Value::Bool(b)
    } else if v.starts_with('{') || v.starts_with('[') {
        serde_json::from_str(v).unwrap_or_else(|_| serde_json::Value::String(v.to_string()))
    } else {
        serde_json::Value::String(v.to_string())
    }
}
