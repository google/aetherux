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

//! Persistent storage, environment state and the Boa polyfills (fetch, timers, globals).

use super::*;

#[test]
fn test_developer_namespaced_storage() {
    let provider = std::sync::Arc::new(InMemoryStorageProvider::default());
    let cache = super::LayoutCache::new();
    // Initialize cache with small limits for verification (Namespace cap = 1KB, Global cap =
    // 2KB)
    cache.initialize_internal(provider, Some(2048), Some(1024), None).unwrap();

    // 1. Basic Set/Get
    cache.db_set_item("ns1".to_string(), "k1".to_string(), "val1".to_string(), None).unwrap();
    assert_eq!(cache.db_get_item("ns1".to_string(), "k1".to_string()), Some("val1".to_string()));

    // 2. Namespace Separation
    cache.db_set_item("ns2".to_string(), "k1".to_string(), "val2".to_string(), None).unwrap();
    assert_eq!(cache.db_get_item("ns1".to_string(), "k1".to_string()), Some("val1".to_string()));
    assert_eq!(cache.db_get_item("ns2".to_string(), "k1".to_string()), Some("val2".to_string()));

    // 3. TTL Expiration Validation
    // Set with TTL = 1 second
    cache
        .db_set_item("ns1".to_string(), "k_ttl".to_string(), "val_ttl".to_string(), Some(1))
        .unwrap();
    assert_eq!(
        cache.db_get_item("ns1".to_string(), "k_ttl".to_string()),
        Some("val_ttl".to_string())
    );

    // Wait 2 seconds
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert_eq!(cache.db_get_item("ns1".to_string(), "k_ttl".to_string()), None);

    // 4. Per-Namespace Size Quota Check
    // Set large payload (1000 bytes) in ns1 - should pass
    let large_payload = "a".repeat(1000);
    cache.db_set_item("ns1".to_string(), "large".to_string(), large_payload.clone(), None).unwrap();

    // Try setting another 100 bytes - should exceed namespace limit of 1024 bytes
    let err = cache.db_set_item("ns1".to_string(), "extra".to_string(), "b".repeat(100), None);
    assert!(matches!(err, Err(super::AetherError::QuotaExceededError { .. })));

    // Try setting in ns2 (ns2 is empty so far except for k1 which is 4 bytes)
    // 1000 bytes in ns2 - should pass
    cache.db_set_item("ns2".to_string(), "large".to_string(), large_payload.clone(), None).unwrap();

    // 5. Global Size Quota Check
    // Global limit is 2048 bytes.
    // ns1 contains: k1 (4 bytes) + large (1000 bytes) = 1004 bytes.
    // ns2 contains: k1 (4 bytes) + large (1000 bytes) = 1004 bytes.
    // Total global size = 2008 bytes.
    // Try setting another 50 bytes in ns2 - should exceed global limit (2008 + 50 = 2058 >
    // 2048)
    let glob_err =
        cache.db_set_item("ns2".to_string(), "extra_glob".to_string(), "c".repeat(50), None);
    assert!(matches!(glob_err, Err(super::AetherError::QuotaExceededError { .. })));

    // 6. Clear and Remove Validation
    cache.db_remove_item("ns1".to_string(), "k1".to_string()).unwrap();
    assert_eq!(cache.db_get_item("ns1".to_string(), "k1".to_string()), None);

    cache.db_clear_namespace("ns2".to_string()).unwrap();
    assert_eq!(cache.db_get_item("ns2".to_string(), "large".to_string()), None);
}

/// An unset `storage.*` key is looked up in the platform database once,
/// not on every read; a write, a delete and a rebind keep that right.
#[test]
fn test_persistent_storage_remembers_misses() {
    #[derive(Debug, Default)]
    struct CountingProvider {
        inner: InMemoryStorageProvider,
        gets: std::sync::atomic::AtomicUsize,
    }
    impl AetherStorageProvider for CountingProvider {
        fn get_item(&self, n: String, k: String) -> Result<Option<Vec<u8>>, StorageError> {
            self.gets.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.inner.get_item(n, k)
        }
        fn set_item(&self, n: String, k: String, v: Vec<u8>, ttl: i32) -> Result<(), StorageError> {
            self.inner.set_item(n, k, v, ttl)
        }
        fn remove_item(&self, n: String, k: String) -> Result<(), StorageError> {
            self.inner.remove_item(n, k)
        }
        fn clear_namespace(&self, n: String) -> Result<(), StorageError> {
            self.inner.clear_namespace(n)
        }
    }
    let provider = std::sync::Arc::new(CountingProvider::default());
    let gets = || provider.gets.load(std::sync::atomic::Ordering::SeqCst);
    let cache = std::sync::Arc::new(super::LayoutCache::new());
    cache.initialize_internal(provider.clone(), None, None, None).unwrap();
    let store = StateStore::new();
    store.bind_persistent_storage(Some(cache.clone()), "origin:http://10.0.0.5:3000".into());

    for _ in 0..5 {
        assert_eq!(store.get_state("storage.unset".to_string()), None);
        assert!(store.get_evaluated_state("storage.unset").is_none());
    }
    assert_eq!(gets(), 1, "a missing key is looked up once");

    store.set_state("storage.unset".to_string(), "now".to_string());
    assert_eq!(store.get_state("storage.unset".to_string()).as_deref(), Some("now"));
    store.remove_state("storage.unset".to_string());
    assert_eq!(store.get_state("storage.unset".to_string()), None);
    assert_eq!(gets(), 1, "writes and deletes keep the record without a lookup");

    // Another store wrote the key meanwhile; a rebind forgets what was missing.
    let other = StateStore::new();
    other.bind_persistent_storage(Some(cache.clone()), "origin:http://10.0.0.5:3000".into());
    other.set_state("storage.unset".to_string(), "elsewhere".to_string());
    store.bind_persistent_storage(Some(cache), "origin:http://10.0.0.5:3000".into());
    assert_eq!(store.get_state("storage.unset".to_string()).as_deref(), Some("elsewhere"));
}

#[test]
fn test_unbound_storage_write_warns_once_for_trusted_routes() {
    use std::sync::atomic::Ordering;

    let store = StateStore::new();
    assert!(!store.warned_unbound_storage.load(Ordering::Relaxed));

    // Non-storage writes, removals, and untrusted routes do not emit the warning.
    store.set_state("count".to_string(), "1".to_string());
    store.remove_state("storage.theme".to_string());
    assert!(!store.warned_unbound_storage.load(Ordering::Relaxed));

    store.set_route_trusted(false);
    store.set_state("storage.theme".to_string(), "dark".to_string());
    assert!(!store.warned_unbound_storage.load(Ordering::Relaxed));

    // First trusted `storage.<key>` write on an unbound store triggers the one-time warning.
    store.set_route_trusted(true);
    store.set_state("storage.theme".to_string(), "light".to_string());
    assert!(store.warned_unbound_storage.load(Ordering::Relaxed));
    store.set_state("storage.locale".to_string(), "en".to_string());
    assert!(store.warned_unbound_storage.load(Ordering::Relaxed));

    // A store with persistent storage bound never sets the unbound warning flag.
    let provider = std::sync::Arc::new(InMemoryStorageProvider::default());
    let cache = std::sync::Arc::new(super::LayoutCache::new());
    cache.initialize_internal(provider, None, None, None).unwrap();
    let bound = StateStore::new();
    bound.bind_persistent_storage(Some(cache), "default".to_string());
    bound.set_state("storage.theme".to_string(), "light".to_string());
    bound.set_evaluated_state(
        "storage.items".to_string(),
        crate::ast_evaluator::EvaluatedValue::Array(vec![
            crate::ast_evaluator::EvaluatedValue::String("a".to_string()),
        ]),
    );
    bound.append_evaluated_state(
        "storage.items".to_string(),
        crate::ast_evaluator::EvaluatedValue::String("b".to_string()),
    );
    let mut bound_obj = std::collections::HashMap::new();
    bound_obj.insert(
        "k".to_string(),
        crate::ast_evaluator::EvaluatedValue::String("v".to_string()),
    );
    bound.set_evaluated_state(
        "storage.prefs".to_string(),
        crate::ast_evaluator::EvaluatedValue::Object(bound_obj),
    );
    assert!(!bound.warned_unbound_storage.load(Ordering::Relaxed));
}

#[test]
fn test_unbound_storage_warning_triggers_for_structured_writes() {
    use crate::ast_evaluator::EvaluatedValue;
    use std::collections::HashMap;
    use std::sync::atomic::Ordering;

    // 1. Array write on trusted unbound store warns once (untrusted does not).
    let arr_store = StateStore::new();
    arr_store.set_route_trusted(false);
    arr_store.set_evaluated_state(
        "storage.items".to_string(),
        EvaluatedValue::Array(vec![EvaluatedValue::String("one".to_string())]),
    );
    assert!(!arr_store.warned_unbound_storage.load(Ordering::Relaxed));

    arr_store.set_route_trusted(true);
    arr_store.set_evaluated_state(
        "storage.items".to_string(),
        EvaluatedValue::Array(vec![EvaluatedValue::String("two".to_string())]),
    );
    assert!(arr_store.warned_unbound_storage.load(Ordering::Relaxed));

    // 2. Direct EvaluatedValue::Object write on trusted unbound store warns once.
    let direct_obj_store = StateStore::new();
    let mut map_untrusted = HashMap::new();
    map_untrusted.insert("theme".to_string(), EvaluatedValue::String("dark".to_string()));
    direct_obj_store.set_route_trusted(false);
    direct_obj_store.set_evaluated_state(
        "storage.prefs".to_string(),
        EvaluatedValue::Object(map_untrusted),
    );
    assert!(!direct_obj_store.warned_unbound_storage.load(Ordering::Relaxed));

    let mut map_trusted = HashMap::new();
    map_trusted.insert("theme".to_string(), EvaluatedValue::String("light".to_string()));
    direct_obj_store.set_route_trusted(true);
    direct_obj_store.set_evaluated_state(
        "storage.prefs".to_string(),
        EvaluatedValue::Object(map_trusted),
    );
    assert!(direct_obj_store.warned_unbound_storage.load(Ordering::Relaxed));

    // 3. Object write via write_gated_typed_state(as_json = true) warns on trusted unbound store.
    let obj_store = StateStore::new();
    obj_store.set_route_trusted(false);
    assert_eq!(
        obj_store.write_gated_typed_state(
            "storage.prefs".to_string(),
            r#"{"theme":"dark"}"#.to_string(),
            true,
            crate::StateWriteSource::LayoutCommand,
            false,
        ),
        Some("sandbox.storage.prefs".to_string())
    );
    assert!(!obj_store.warned_unbound_storage.load(Ordering::Relaxed));

    obj_store.set_route_trusted(true);
    assert_eq!(
        obj_store.write_gated_typed_state(
            "storage.prefs".to_string(),
            r#"{"theme":"light"}"#.to_string(),
            true,
            crate::StateWriteSource::LayoutCommand,
            true,
        ),
        Some("storage.prefs".to_string())
    );
    assert!(obj_store.warned_unbound_storage.load(Ordering::Relaxed));

    // 4. append_evaluated_state warns on trusted unbound store.
    let append_store = StateStore::new();
    append_store.set_route_trusted(false);
    append_store.append_evaluated_state(
        "storage.log".to_string(),
        EvaluatedValue::String("entry0".to_string()),
    );
    assert!(!append_store.warned_unbound_storage.load(Ordering::Relaxed));

    append_store.set_route_trusted(true);
    append_store.append_evaluated_state(
        "storage.log".to_string(),
        EvaluatedValue::String("entry1".to_string()),
    );
    assert!(append_store.warned_unbound_storage.load(Ordering::Relaxed));
}

#[test]
fn test_persistent_storage_per_origin_and_seed_batch() {
    let provider = std::sync::Arc::new(InMemoryStorageProvider::default());
    let cache = std::sync::Arc::new(super::LayoutCache::new());
    cache.initialize_internal(provider, None, None, None).unwrap();

    // Session 1 for origin A writes `storage.theme` and `session.token` + untrusted sandbox.
    let session_a1 = StateStore::new();
    session_a1.bind_persistent_storage(
        Some(cache.clone()),
        "origin:http://192.168.1.20:8080".to_string(),
    );
    session_a1.set_state("storage.theme".to_string(), "dark".to_string());
    session_a1.set_state("session.token".to_string(), "ephemeral".to_string());
    let _ = session_a1.write_gated_state(
        "storage.theme".to_string(),
        "untrusted-write".to_string(),
        super::StateWriteSource::LayoutCommand,
        false,
    );

    // Host store and Origin B store do not see Origin A's `storage.theme`.
    let host_store = StateStore::new();
    host_store.bind_persistent_storage(Some(cache.clone()), "default".to_string());
    assert_eq!(host_store.get_state("storage.theme".to_string()), None);

    let session_b = StateStore::new();
    session_b.bind_persistent_storage(
        Some(cache.clone()),
        "origin:http://192.168.1.99:8080".to_string(),
    );
    assert_eq!(session_b.get_state("storage.theme".to_string()), None);

    // Reopening Origin A in a fresh `StateStore` restores `storage.theme`
    // both via direct `get_state` and when `seed_initial_state_batch` runs
    // (compiled initial defaults do not overwrite it), while `session.token`
    // is not persisted.
    let session_a_direct = StateStore::new();
    session_a_direct.bind_persistent_storage(
        Some(cache.clone()),
        "origin:http://192.168.1.20:8080".to_string(),
    );
    assert_eq!(session_a_direct.get_state("storage.theme".to_string()).as_deref(), Some("dark"));
    assert_eq!(session_a_direct.get_state("session.token".to_string()), None);

    let session_a2 = StateStore::new();
    session_a2.bind_persistent_storage(
        Some(cache.clone()),
        "origin:http://192.168.1.20:8080".to_string(),
    );
    session_a2.seed_initial_state_batch(&[
        (
            "storage.theme".to_string(),
            "light".to_string(),
            std::sync::Arc::new(super::ast_evaluator::EvaluatedValue::String("light".to_string())),
            false,
        ),
        (
            "session.token".to_string(),
            "default-tok".to_string(),
            std::sync::Arc::new(super::ast_evaluator::EvaluatedValue::String(
                "default-tok".to_string(),
            )),
            false,
        ),
    ]);
    assert_eq!(session_a2.get_state("storage.theme".to_string()).as_deref(), Some("dark"));
    assert_eq!(session_a2.get_state("session.token".to_string()).as_deref(), Some("default-tok"));

    // Clearing the origin namespace ("Forget opened apps") wipes persisted storage.
    cache.db_clear_namespace("origin:http://192.168.1.20:8080".to_string()).unwrap();
    let session_a3 = StateStore::new();
    session_a3.bind_persistent_storage(Some(cache), "origin:http://192.168.1.20:8080".to_string());
    assert_eq!(session_a3.get_state("storage.theme".to_string()), None);
}

#[test]
fn invalidation_patterns_are_anchored_literal_globs_over_ids_and_tags() {
    use super::invalidation_glob_matches as glob;
    assert!(glob("users_list", "users_list"));
    assert!(!glob("users", "users_list"), "anchored at the end");
    assert!(!glob("list", "users_list"), "anchored at the start");
    assert!(glob("users_*", "users_list"));
    assert!(glob("*_list", "users_list"));
    assert!(glob("u*s*t", "users_list"));
    assert!(glob("*", ""));
    assert!(!glob("a*b*c", "abc_b"));
    assert!(glob("a*b*c", "a_b_c"));
    assert!(!glob("users_.*", "users_list"), "no regex: '.' is literal");
    assert!(glob("users_.*", "users_.x"));
    assert!(!glob("^users", "users"));
    assert!(!glob("a*a", "a"), "the runs may not overlap");

    let store = StateStore::new();
    let mut spec = ResourceSpec::default();
    spec.id = "feed".to_string();
    spec.fetch_url = "https://example.com/api/feed".to_string();
    spec.tags = vec!["home_feed".to_string(), "posts".to_string()];
    store.register_resource_spec(spec);
    let covers = |p: &str, id: &str| store.invalidation_matches_resource(p.into(), id.into());
    assert!(covers("feed", "feed"));
    assert!(covers("home_*", "feed"), "by tag");
    assert!(covers("posts", "feed"));
    assert!(!covers("post", "feed"));
    assert!(covers("other_*", "other_list"), "an id with no spec still matches by id");
    assert!(!covers("", "feed"), "an empty pattern matches nothing");
    assert_eq!(store.matched_registered_resource_ids("home_*".into()), vec!["feed"]);
    assert!(store.matched_registered_resource_ids("post".into()).is_empty());
    assert_eq!(
        store.resolve_registered_resource_url("feed".into()).as_deref(),
        Some("https://example.com/api/feed")
    );
    assert_eq!(store.resolve_registered_resource_url("unknown".into()), None);
}

/// A JSON array is not a script: nothing executes it as a command. (The
/// interpreter that once ran JSON-encoded action payloads is gone.)
#[test]
fn test_json_array_script_is_rejected_as_unsupported() {
    let _worker = crate::boa_runtime::script_worker_guard();
    let state_store = std::sync::Arc::new(StateStore::new());
    let payload = r#"[{"command":"setState","key":"my_key","value":"hello"}]"#;
    // `AotEngine::evaluate_script` hands it to the optional JS runtime,
    // which sees a plain array literal, or reports scripting disabled.
    let engine = AotEngine::new(state_store.clone(), None);
    let _ = engine.evaluate_script(payload.to_string(), "ns".to_string());
    assert_eq!(state_store.get_state("my_key".to_string()), None);
}

/// `prefers-color-scheme` answers from the scheme `update_environment` writes, right
/// before it re-answers the queries. It used to read `sys.theme`, which the Android and
/// iOS hosts write on their own schedule (iOS after `update_environment`), so a scheme
/// change re-answered every query against the previous scheme.
#[test]
fn test_prefers_color_scheme_follows_update_environment() {
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);
    // The host has not caught up yet: its `sys.theme` still says light.
    store.set_state("sys.theme".to_string(), "light".to_string());
    let dark = aether_style_kv::media::compile_media_query("(prefers-color-scheme: dark)")
        .unwrap()
        .fallback_cel();
    let answer = |store: &std::sync::Arc<StateStore>| {
        ast_evaluator::AstEvaluator::new(store.clone())
            .evaluate_view(dark.as_view())
            .map(|v| v.is_truthy())
            .unwrap()
    };

    engine.update_environment("dark".to_string(), 1.0, 390.0, 844.0, "ios".to_string());
    assert!(answer(&store));
    engine.update_environment("light".to_string(), 1.0, 390.0, 844.0, "ios".to_string());
    store.set_state("sys.theme".to_string(), "dark".to_string());
    assert!(!answer(&store));
}

#[test]
fn test_environment_state_evaluation() {
    let _worker = crate::boa_runtime::script_worker_guard();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);

    // 1. Update environment state using UniFFI exported method
    engine.update_environment("dark".to_string(), 1.25, 390.0, 844.0, "android".to_string());

    // Verify state store fields are set with correct keys
    assert_eq!(store.get_state("sys.colorScheme".to_string()), Some("dark".to_string()));
    assert_eq!(store.get_state("sys.fontScale".to_string()), Some("1.25".to_string()));
    assert_eq!(store.get_state("sys.viewportWidth".to_string()), Some("390".to_string()));

    // 2. Expressions read the environment through `Aether.sys` and `sys`.
    let read = |name: &str| engine.evaluate_ast(ident_expr(name).serialize().unwrap(), Vec::new());
    assert_eq!(read("Aether.sys.colorScheme"), "dark");
    assert_eq!(read("Aether.sys.fontScale"), "1.25");

    // 3. Test Boa execution evaluation of environment variables
    #[cfg(feature = "boa_scripting")]
    {
        let script = r#"
                const scheme = Aether.sys.colorScheme;
                const scale = Aether.sys.fontScale;
                const platform = Aether.sys.platform;
                return `${scheme}:${scale}:${platform}`;
            "#;
        let result = engine.evaluate_script(script.to_string(), "system".to_string());
        let response = layout_proto::ScriptExecutionResponse::parse(&result).unwrap();
        assert_eq!(response.result(), "dark:1.25:android");
    }
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_fetch_polyfill_queues_http_plugin() {
    let _worker = crate::boa_runtime::script_worker_guard();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);

    let script = r#"
            fetch('https://api.example.com/data', { method: 'POST', body: '{"key":"val"}' });
        "#;

    let result_bytes = engine.evaluate_script(script.to_string(), "system".to_string());
    let response = layout_proto::ScriptExecutionResponse::parse(&result_bytes).unwrap();
    let plugin_calls = response.plugin_calls();
    assert_eq!(plugin_calls.len(), 1);

    let call = plugin_calls.get(0).unwrap();
    let layout_proto::plugin_call::RequestOneof::HttpFetch(http) = call.request() else {
        panic!("expected HttpFetch request oneof");
    };
    assert_eq!(http.url(), "https://api.example.com/data");
    assert_eq!(http.method(), "POST");
    assert_eq!(http.body(), "{\"key\":\"val\"}");
    assert!(call.callback_id().starts_with("fetch_"));
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_set_timeout_polyfill_queues_timer_plugin() {
    let _worker = crate::boa_runtime::script_worker_guard();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);

    let script = r#"
            setTimeout(() => {
                Aether.write("timer_fired", "true");
            }, 500);
        "#;

    let result_bytes = engine.evaluate_script(script.to_string(), "system".to_string());
    let response = layout_proto::ScriptExecutionResponse::parse(&result_bytes).unwrap();
    let plugin_calls = response.plugin_calls();
    assert_eq!(plugin_calls.len(), 1);

    let call = plugin_calls.get(0).unwrap();
    let layout_proto::plugin_call::RequestOneof::TimerSet(timer) = call.request() else {
        panic!("expected TimerSet request oneof");
    };
    assert_eq!(timer.delay_ms(), 500);
    assert!(call.callback_id().starts_with("timer_"));
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_set_timeout_callback_execution() {
    let _worker = crate::boa_runtime::script_worker_guard();
    BoaRuntime::reset_context();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);

    let script = r#"
            setTimeout(() => {
                Aether.write("timer_executed", "yes");
            }, 100);
        "#;

    let result_bytes = engine.evaluate_script(script.to_string(), "system".to_string());
    let response = layout_proto::ScriptExecutionResponse::parse(&result_bytes).unwrap();
    let plugin_calls = response.plugin_calls();
    assert_eq!(plugin_calls.len(), 1);
    let callback_id = plugin_calls.get(0).unwrap().callback_id().to_string();

    assert_eq!(store.get_state("timer_executed".to_string()), None);

    let mut plugin_res = layout_proto::PluginResult::new();
    plugin_res.set_callback_id(callback_id);
    plugin_res.set_timer_fired(layout_proto::TimerFired::new());
    engine.resolve_plugin_result(plugin_res.serialize().unwrap());

    assert_eq!(store.get_state("timer_executed".to_string()), Some("yes".to_string()));
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_fetch_callback_execution() {
    let _worker = crate::boa_runtime::script_worker_guard();
    BoaRuntime::reset_context();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);

    let script = r#"
            fetch('https://api.example.com/test')
                .then(res => res.json())
                .then(data => {
                    Aether.write("fetched_value", data.value);
                })
                .catch(err => {
                    Aether.write("fetch_error", err.message);
                });
        "#;

    let result_bytes = engine.evaluate_script(script.to_string(), "system".to_string());
    let response = layout_proto::ScriptExecutionResponse::parse(&result_bytes).unwrap();
    let plugin_calls = response.plugin_calls();
    assert_eq!(plugin_calls.len(), 1);
    let callback_id = plugin_calls.get(0).unwrap().callback_id().to_string();

    let mut http_resp = layout_proto::HttpFetchResponse::new();
    http_resp.set_status(200);
    http_resp.set_body("{\"value\":\"hello_world\"}");
    let mut plugin_res = layout_proto::PluginResult::new();
    plugin_res.set_callback_id(callback_id);
    plugin_res.set_http(http_resp);
    engine.resolve_plugin_result(plugin_res.serialize().unwrap());

    assert_eq!(store.get_state("fetched_value".to_string()), Some("hello_world".to_string()));
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_sse_subscribe_and_unsubscribe_lifecycle() {
    let _worker = crate::boa_runtime::script_worker_guard();
    BoaRuntime::reset_context();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);

    let script = r#"
        globalThis.__events = [];
        globalThis.__unsub = Aether.subscribe(['studio', 'dev'], {
            endpoint: '/api/events',
            onConnected: (info) => { Aether.write('sse_connected', String(info.ok || info.transport)); },
            onEvent: (ev) => { globalThis.__events.push(ev.event); Aether.write('sse_events', globalThis.__events.join(',')); },
            onStateDelta: (d) => { Aether.write('sse_delta', String(d.count || '')); },
            onError: (err) => { Aether.write('sse_err', err.message); },
        });
    "#;

    let bytes = engine.evaluate_script(script.to_string(), "system".to_string());
    let resp = layout_proto::ScriptExecutionResponse::parse(&bytes).unwrap();
    let calls = resp.plugin_calls();
    assert_eq!(calls.len(), 1);
    let call = calls.get(0).unwrap();
    assert_eq!(crate::boa_runtime::plugin_call_capability(&call.to_owned()), ("sse", "subscribe"));
    let cb_id = call.callback_id().to_string();
    assert!(cb_id.starts_with("sse_"));
    assert!(call.has_sse_subscribe());
    let sub = call.sse_subscribe();
    assert_eq!(sub.subscription_id(), cb_id.as_str());
    assert_eq!(sub.endpoint(), "/api/events");
    let chs: Vec<&str> = sub.channels().iter().map(|c| c.to_str().unwrap_or("")).collect();
    assert_eq!(chs, vec!["studio", "dev"]);

    let deliver = |body: &str| {
        let mut http = layout_proto::HttpFetchResponse::new();
        http.set_status(200);
        http.set_body(body);
        let mut pr = layout_proto::PluginResult::new();
        pr.set_callback_id(cb_id.clone());
        pr.set_http(http);
        engine.resolve_plugin_result(pr.serialize().unwrap());
    };

    // Callback must persist across multiple SSE frames.
    deliver(r#"{"kind":"event","event":"connected","data":"{\"ok\":true}"}"#);
    deliver(
        r#"{"kind":"event","event":"state_delta","data":"{\"dynamic_state\":{\"count\":42}}"}"#,
    );
    deliver(r#"{"kind":"error","error":"boom"}"#);
    assert_eq!(store.get_state("sse_connected".to_string()), Some("true".to_string()));
    assert_eq!(
        store.get_state("sse_events".to_string()),
        Some("connected,state_delta".to_string())
    );
    assert_eq!(store.get_state("sse_delta".to_string()), Some("42".to_string()));
    assert_eq!(store.get_state("sse_err".to_string()), Some("boom".to_string()));

    // Unsubscribe emits SseUnsubscribe and suppresses subsequent frames.
    let unsub_bytes =
        engine.evaluate_script("globalThis.__unsub();".to_string(), "system".to_string());
    let unsub_resp = layout_proto::ScriptExecutionResponse::parse(&unsub_bytes).unwrap();
    assert_eq!(unsub_resp.plugin_calls().len(), 1);
    let ucall = unsub_resp.plugin_calls().get(0).unwrap();
    assert_eq!(
        crate::boa_runtime::plugin_call_capability(&ucall.to_owned()),
        ("sse", "unsubscribe")
    );
    assert_eq!(ucall.sse_unsubscribe().subscription_id(), cb_id.as_str());

    deliver(r#"{"kind":"event","event":"late","data":"{}"}"#);
    assert_eq!(
        store.get_state("sse_events".to_string()),
        Some("connected,state_delta".to_string())
    );

    // Unsubscribe by channel key & unsubscribeAll.
    let bytes2 = engine.evaluate_script(
        "Aether.subscribe(['b', 'a']); Aether.subscribe('c'); Aether.unsubscribe('a,b'); Aether.unsubscribeAll();".to_string(),
        "system".to_string(),
    );
    let resp2 = layout_proto::ScriptExecutionResponse::parse(&bytes2).unwrap();
    assert_eq!(resp2.plugin_calls().len(), 4);
    assert!(resp2.plugin_calls().get(0).unwrap().has_sse_subscribe());
    assert!(resp2.plugin_calls().get(1).unwrap().has_sse_subscribe());
    assert!(resp2.plugin_calls().get(2).unwrap().has_sse_unsubscribe());
    assert!(resp2.plugin_calls().get(3).unwrap().has_sse_unsubscribe());

    // Untrusted route without `sse` in allowed_rpc drops `sse.subscribe`.
    let (_, denied_calls) = BoaRuntime::execute_sandboxed_collect(
        "Aether.subscribe('secret'); 'ok'",
        store.clone(),
        None,
        "sse-untrusted".to_string(),
        false,
        &[],
    )
    .expect("untrusted sse script");
    assert!(denied_calls.is_empty());

    // Untrusted route WITH `sse.subscribe` in allowed_rpc can subscribe and unsubscribe.
    let (_, allowed_calls) = BoaRuntime::execute_sandboxed_collect(
        "const u = Aether.subscribe('public'); u(); 'ok'",
        store,
        None,
        "sse-untrusted-allowed".to_string(),
        false,
        &["sse.subscribe".to_string()],
    )
    .expect("untrusted allowed sse script");
    assert_eq!(allowed_calls.len(), 2);
    assert!(allowed_calls[0].has_sse_subscribe());
    assert!(allowed_calls[1].has_sse_unsubscribe());

    // Explicit endpoint with empty/omitted channels (`[]`, `null`, options-first),
    // `reconnect: false`, custom named events, `closed` cleanup, and empty+empty no-op.
    let exp_store = std::sync::Arc::new(StateStore::new());
    let exp_engine = AotEngine::new(exp_store.clone(), None);
    let exp_bytes = exp_engine.evaluate_script(
        r#"
        globalThis.__expEvs = [];
        globalThis.__noop1 = Aether.subscribe([]);
        globalThis.__noop2 = Aether.subscribe(null, {});
        globalThis.__noop3 = Aether.subscribe({});
        globalThis.__u1 = Aether.subscribe([], {
            endpoint: 'http://127.0.0.1:4311/events',
            reconnect: false,
            onEvent: (ev) => {
                globalThis.__expEvs.push(ev.event + ':' + ev.data);
                Aether.write('exp_evs', globalThis.__expEvs.join('|'));
            },
            onClose: () => { Aether.write('exp_closed', 'yes'); },
        });
        globalThis.__u2 = Aether.subscribe(null, { endpoint: 'https://example.com/a' });
        globalThis.__u3 = Aether.subscribe({ endpoint: 'https://example.com/b', reconnect: true });
        "#
        .to_string(),
        "system".to_string(),
    );
    let exp_resp = layout_proto::ScriptExecutionResponse::parse(&exp_bytes).unwrap();
    let exp_calls = exp_resp.plugin_calls();
    assert_eq!(exp_calls.len(), 3);
    let s1 = exp_calls.get(0).unwrap().sse_subscribe();
    assert!(s1.channels().is_empty());
    assert_eq!(s1.endpoint(), "http://127.0.0.1:4311/events");
    assert!(s1.no_reconnect());
    let s2 = exp_calls.get(1).unwrap().sse_subscribe();
    assert!(s2.channels().is_empty());
    assert_eq!(s2.endpoint(), "https://example.com/a");
    assert!(!s2.no_reconnect());
    let s3 = exp_calls.get(2).unwrap().sse_subscribe();
    assert!(s3.channels().is_empty());
    assert_eq!(s3.endpoint(), "https://example.com/b");
    assert!(!s3.no_reconnect());

    let id1 = s1.subscription_id().to_string();
    let deliver1 = |body: &str| {
        let mut http = layout_proto::HttpFetchResponse::new();
        http.set_status(200);
        http.set_body(body);
        let mut pr = layout_proto::PluginResult::new();
        pr.set_callback_id(id1.clone());
        pr.set_http(http);
        exp_engine.resolve_plugin_result(pr.serialize().unwrap());
    };
    deliver1(r#"{"kind":"event","event":"step","data":"{\"pct\":50}"}"#);
    deliver1(r#"{"kind":"event","event":"done","data":"ok"}"#);
    deliver1(r#"{"kind":"closed"}"#);
    deliver1(r#"{"kind":"event","event":"after_close","data":"nope"}"#);
    assert_eq!(
        exp_store.get_state("exp_evs".to_string()).as_deref(),
        Some("step:{\"pct\":50}|done:ok")
    );
    assert_eq!(exp_store.get_state("exp_closed".to_string()).as_deref(), Some("yes"));

    // Unsubscribing by endpoint string closes the matching explicit-endpoint subscription,
    // and calling __u1() after `closed` is a no-op.
    let u_bytes = exp_engine.evaluate_script(
        "globalThis.__u1(); Aether.unsubscribe('https://example.com/a'); globalThis.__u3();"
            .to_string(),
        "system".to_string(),
    );
    let u_resp = layout_proto::ScriptExecutionResponse::parse(&u_bytes).unwrap();
    assert_eq!(u_resp.plugin_calls().len(), 2);

    // Endpoint keys are not comma-sorted on unsubscribe, and options-first ignores a 2nd arg.
    let c_bytes = exp_engine.evaluate_script(
        "Aether.subscribe({ endpoint: 'https://example.com/q?x=2,1' }); \
         Aether.subscribe({ endpoint: 'https://example.com/c' }, { endpoint: 'https://example.com/ignored' }); \
         Aether.unsubscribe('https://example.com/q?x=1,2');"
            .to_string(),
        "system".to_string(),
    );
    let c_resp = layout_proto::ScriptExecutionResponse::parse(&c_bytes).unwrap();
    let c_calls = c_resp.plugin_calls();
    assert_eq!(c_calls.len(), 2);
    assert!(c_calls.get(0).unwrap().has_sse_subscribe());
    assert_eq!(c_calls.get(0).unwrap().sse_subscribe().endpoint(), "https://example.com/q?x=2,1");
    assert!(c_calls.get(1).unwrap().has_sse_subscribe());
    assert_eq!(c_calls.get(1).unwrap().sse_subscribe().endpoint(), "https://example.com/c");
    let c_unsub = exp_engine.evaluate_script(
        "Aether.unsubscribe('https://example.com/q?x=2,1'); Aether.unsubscribeAll();".to_string(),
        "system".to_string(),
    );
    assert_eq!(
        layout_proto::ScriptExecutionResponse::parse(&c_unsub).unwrap().plugin_calls().len(),
        2
    );
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_boa_global_persistence() {
    let _worker = crate::boa_runtime::script_worker_guard();
    BoaRuntime::reset_context();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);

    // Call 1: Set global variable
    let script1 = "globalThis.my_test_global = 'hello'; return 'ok';";
    let res1 = engine.evaluate_script(script1.to_string(), "system".to_string());
    let response1 = layout_proto::ScriptExecutionResponse::parse(&res1).unwrap();
    println!("PERSISTENCE CALL 1: {}", response1.result());

    // Call 2: Read global variable
    let script2 = "return globalThis.my_test_global;";
    let res2 = engine.evaluate_script(script2.to_string(), "system".to_string());
    let response2 = layout_proto::ScriptExecutionResponse::parse(&res2).unwrap();
    println!("PERSISTENCE CALL 2: {}", response2.result());

    assert_eq!(response2.result(), "hello");
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_shared_library_package_loading_and_execution() {
    let _worker = crate::boa_runtime::script_worker_guard();
    BoaRuntime::reset_context();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);

    let mock_lodash = r#"
            globalThis._ = {
                map: function(arr, fn) { return arr.map(fn); }
            };
        "#;

    engine.load_js_bundle(mock_lodash.to_string()).unwrap();

    let script = r#"
            const res = globalThis._.map([1, 2, 3], function(x) { return x * 2; });
            Aether.write("mapped_values", JSON.stringify(res));
            return "ok";
        "#;

    let res_bytes = engine.evaluate_script(script.to_string(), "system".to_string());
    let response = layout_proto::ScriptExecutionResponse::parse(&res_bytes).unwrap();
    assert_eq!(response.result(), "ok");

    assert_eq!(store.get_state("mapped_values".to_string()), Some("[2,4,6]".to_string()));
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_lesson_navigation_script() {
    let _worker = crate::boa_runtime::script_worker_guard();
    BoaRuntime::reset_context();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);

    // Load JS bundle at runtime. Supports both Bazel runfiles and Cargo local paths!
    let bundle_path = [
        "src/shared_bundle.js",
        "core/src/shared_bundle.js",
        "../core/src/shared_bundle.js",
        "../../core/src/shared_bundle.js",
        "../../../core/src/shared_bundle.js",
    ]
    .iter()
    .find_map(|p| if std::path::Path::new(p).exists() { Some(p.to_string()) } else { None })
    .or_else(|| {
        if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
            fn find_file_recursive(
                dir: &std::path::Path,
                target: &str,
            ) -> Option<std::path::PathBuf> {
                if let Ok(entries) = std::fs::read_dir(dir) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path.is_dir() {
                            if let Some(found) = find_file_recursive(&path, target) {
                                return Some(found);
                            }
                        } else if path.file_name().and_then(|n| n.to_str()) == Some(target) {
                            return Some(path);
                        }
                    }
                }
                None
            }
            if let Some(found_path) =
                find_file_recursive(std::path::Path::new(&srcdir), "shared_bundle.js")
            {
                return Some(found_path.to_string_lossy().to_string());
            }
        }
        None
    })
    .unwrap_or_else(|| "src/shared_bundle.js".to_string());

    let bundle_js = std::fs::read_to_string(&bundle_path)
        .unwrap_or_else(|e| panic!("Failed to read JS bundle at {}: {}", bundle_path, e));
    engine.load_js_bundle(bundle_js).unwrap();

    let action_script = r#"
            Aether.http.get("/api/set-active-file?path=demo/01_layout_fundamentals.tsx");
            Aether.router.push("demo/01_layout_fundamentals.tsx");
        "#;

    let result_bytes = engine.evaluate_script(action_script.to_string(), "system".to_string());
    let response = layout_proto::ScriptExecutionResponse::parse(&result_bytes).unwrap();
    println!("DEBUG: result = {}", response.result());
    let calls = response.plugin_calls();
    assert_eq!(calls.len(), 2);

    let http_call = calls.get(0).unwrap();
    let layout_proto::plugin_call::RequestOneof::HttpFetch(http_req) = http_call.request() else {
        panic!("expected HttpFetch request oneof");
    };
    assert_eq!(http_req.url(), "/api/set-active-file?path=demo/01_layout_fundamentals.tsx");

    let router_call = calls.get(1).unwrap();
    let layout_proto::plugin_call::RequestOneof::RouterPush(router_req) = router_call.request()
    else {
        panic!("expected RouterPush request oneof");
    };
    assert_eq!(router_req.path(), "demo/01_layout_fundamentals.tsx");
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_router_replace_and_same_route_location_in_boa() {
    let _worker = crate::boa_runtime::script_worker_guard();
    BoaRuntime::reset_context();
    let store = std::sync::Arc::new(StateStore::new());
    store.set_state("sys.active_route".to_string(), "/viewer?keep=1&drop=2#init".to_string());
    let engine = AotEngine::new(store.clone(), None);

    // 1. Seeded from sys.active_route, merges query, dedups reordered state keys,
    //    preserves state on replaceLocation, rejects pathname/oversized payloads, and
    //    disallows `rloc_` callbackId on http.fetch.
    let bytes = engine.evaluate_script(
        r#"
        const init = Aether.router.location();
        Aether.write('init', init.pathname + '|' + init.search + '|' + init.hash);
        globalThis.__events = [];
        const unsub = Aether.router.onLocationChange(function(loc, info) {
            globalThis.__events.push(info.source + ':' + loc.search + loc.hash + ':' + JSON.stringify(loc.state));
        });
        Aether.router.pushLocation({ query: { drop: null, m: 'a b' }, hash: 's=1', state: { b: 2, a: 1 }, title: 'T1' });
        Aether.router.pushLocation({ state: { a: 1, b: 2 } }); // duplicate
        Aether.router.replaceLocation({ hash: '' }); // preserves state
        Aether.router.replace('/next', { transition: 'fade' });
        let errs = [];
        try { Aether.router.pushLocation({ pathname: '/evil' }); } catch (e) { errs.push(e.message.indexOf('SecurityError') >= 0 ? 'path' : 'bad'); }
        try { Aether.router.pushLocation({ state: { x: 'a'.repeat(270000) } }); } catch (e) { errs.push(e.name); }
        try { Aether.router.pushLocation({ state: { x: 'é'.repeat(200000) } }); } catch (e) { errs.push(e.name); }
        try { Aether.router.pushLocation({ title: 't'.repeat(5000) }); } catch (e) { errs.push(e.name); }
        globalThis._aether_callbacks['rloc_spoof'] = function(ok, res) { Aether.write('spoof', ok ? 'ok' : String(res.error)); };
        globalThis._aether_plugin_queue.push({ plugin: 'http', method: 'fetch', callbackId: 'rloc_spoof', params: { url: 'https://example.com' } });
        globalThis._aether_callbacks['rloc_sse_spoof'] = function(ok, res) { Aether.write('sse_spoof', ok ? 'ok' : String(res.error)); };
        globalThis._aether_plugin_queue.push({ plugin: 'sse', method: 'subscribe', callbackId: 'rloc_sse_spoof', params: { subscriptionId: 's1', endpoint: 'https://example.com/ev' } });
        const circ = {};
        circ.self = circ;
        try { Aether.router.pushLocation({ state: circ }); } catch (e) { errs.push(e.name); }
        Aether.write('errs', errs.join(','));
        Aether.write('evs', globalThis.__events.join('|'));
        globalThis.__unsub = unsub;
        "#
        .to_string(),
        "system".to_string(),
    );
    let resp = layout_proto::ScriptExecutionResponse::parse(&bytes).unwrap();
    assert!(resp.error().is_empty(), "unexpected error: {}", resp.error());
    assert_eq!(store.get_state("init".to_string()).as_deref(), Some("/viewer|?keep=1&drop=2|#init"));
    assert_eq!(store.get_state("errs".to_string()).as_deref(), Some("path,RangeError,RangeError,RangeError,TypeError"));
    assert!(store.get_state("spoof".to_string()).unwrap_or_default().contains("SecurityError"));
    assert!(store.get_state("sse_spoof".to_string()).unwrap_or_default().contains("SecurityError"));
    assert_eq!(
        store.get_state("evs".to_string()).as_deref(),
        Some("push:?keep=1&m=a+b#s=1:{\"a\":1,\"b\":2}|replace:?keep=1&m=a+b:{\"a\":1,\"b\":2}")
    );
    // Plugin calls: LocationSubscribe, UpdateLocation(push), UpdateLocation(replace), RouterReplace.
    let calls = resp.plugin_calls();
    assert_eq!(calls.len(), 4);
    let sub_cb = calls.get(0).unwrap().callback_id().to_string();
    assert!(sub_cb.starts_with("rloc_"));
    assert_eq!(calls.get(1).unwrap().router_update_location().search(), "?keep=1&m=a+b");
    assert_eq!(calls.get(1).unwrap().router_update_location().hash(), "#s=1");
    assert!(!calls.get(1).unwrap().router_update_location().replace());
    assert!(calls.get(2).unwrap().router_update_location().replace());
    assert_eq!(calls.get(2).unwrap().router_update_location().hash(), "");
    assert_eq!(calls.get(3).unwrap().router_replace().path(), "/next");

    // 2. Delivering a pop envelope updates cached location() and notifies listener.
    let mut http = layout_proto::HttpFetchResponse::new();
    http.set_status(200);
    http.set_body(r##"{"kind":"pop","pathname":"/viewer","search":"?keep=1&drop=2","hash":"#init","stateJson":"null","hasTitle":false,"title":"","source":"pop","depth":1}"##);
    let mut pr = layout_proto::PluginResult::new();
    pr.set_callback_id(sub_cb.clone());
    pr.set_http(http);
    engine.resolve_plugin_result(pr.serialize().unwrap());
    let after = engine.evaluate_script(
        "Aether.write('cur', Aether.router.location().search + Aether.router.location().hash); Aether.write('evs2', globalThis.__events.join('|'));".to_string(),
        "system".to_string(),
    );
    let _ = after;
    assert_eq!(store.get_state("cur".to_string()).as_deref(), Some("?keep=1&drop=2#init"));
    assert!(store.get_state("evs2".to_string()).unwrap_or_default().ends_with("pop:?keep=1&drop=2#init:null"));

    // 2b. Near-max JSON-escaped pop envelope (quotes/control chars) is NOT dropped.
    let big_state = serde_json::json!({ "s": "\"".repeat(100_000) }).to_string();
    let big_hash = format!("#{}", "\u{0001}".repeat(50_000));
    let big_env = serde_json::json!({
        "kind": "pop",
        "pathname": "/viewer",
        "search": "?k=1",
        "hash": big_hash,
        "stateJson": big_state,
        "hasTitle": true,
        "title": "Big",
        "source": "pop",
        "depth": 1,
    })
    .to_string();
    let mut big_http = layout_proto::HttpFetchResponse::new();
    big_http.set_status(200);
    big_http.set_body(big_env);
    let mut big_pr = layout_proto::PluginResult::new();
    big_pr.set_callback_id(sub_cb);
    big_pr.set_http(big_http);
    engine.resolve_plugin_result(big_pr.serialize().unwrap());
    let big_after = engine.evaluate_script(
        "Aether.write('big_ok', String(Aether.router.location().hash.length)); globalThis.__unsub();".to_string(),
        "system".to_string(),
    );
    let big_after_resp = layout_proto::ScriptExecutionResponse::parse(&big_after).unwrap();
    assert_eq!(store.get_state("big_ok".to_string()).as_deref(), Some("50001"));
    assert_eq!(big_after_resp.plugin_calls().len(), 1);
    assert!(big_after_resp.plugin_calls().get(0).unwrap().has_router_location_unsubscribe());

    // 2c. Rejected multi-byte pushLocation without listener does NOT leak locationSubscribe.
    let rej_bytes = engine.evaluate_script(
        "let r = ''; try { Aether.router.pushLocation({ hash: '#' + 'é'.repeat(40000) }); } catch (e) { r = e.name; } Aether.write('mb_rej', r);".to_string(),
        "system".to_string(),
    );
    let rej_resp = layout_proto::ScriptExecutionResponse::parse(&rej_bytes).unwrap();
    assert_eq!(store.get_state("mb_rej".to_string()).as_deref(), Some("RangeError"));
    assert!(rej_resp.plugin_calls().is_empty());

    // 2d. Multi-store isolation in the shared trusted realm + reset_route_state epoch bump.
    let store2 = std::sync::Arc::new(StateStore::new());
    store2.set_state("_aether_loc_route".to_string(), "/other?x=9".to_string());
    let engine2 = AotEngine::new(store2.clone(), None);
    let _ = engine2.evaluate_script(
        "Aether.write('s2', Aether.router.location().pathname + Aether.router.location().search);".to_string(),
        "system".to_string(),
    );
    assert_eq!(store2.get_state("s2".to_string()).as_deref(), Some("/other?x=9"));
    assert_eq!(store.get_state("cur".to_string()).as_deref(), Some("?keep=1&drop=2#init"));
    store.reset_route_state();
    let _ = engine.evaluate_script(
        "Aether.write('after_reset', Aether.router.location().search + Aether.router.location().hash);".to_string(),
        "system".to_string(),
    );
    assert_eq!(store.get_state("after_reset".to_string()).as_deref(), Some("?keep=1&drop=2#init"));

    // 2e. Canonical JSON serialization handles >10k keys in Rust without hitting Boa's 10k loop cap.
    let many_keys_json = format!(
        "{{{}}}",
        (0..10_500).rev().map(|i| format!("\"k{i:05}\":1")).collect::<Vec<_>>().join(",")
    );
    let many_script = format!(
        "const obj = {many_keys_json}; Aether.router.pushLocation({{ hash: '#many', state: obj }});"
    );
    let many_bytes = engine.evaluate_script(many_script, "system".to_string());
    let many_resp = layout_proto::ScriptExecutionResponse::parse(&many_bytes).unwrap();
    assert!(many_resp.error().is_empty(), "many keys failed: {}", many_resp.error());
    assert!(
        many_resp
            .plugin_calls()
            .get(0)
            .unwrap()
            .router_update_location()
            .state_json()
            .as_bytes()
            .starts_with(b"{\"k00000\":1")
    );

    // 2f. `toJSON()` cycle detection & sibling refs (matching Web `router_location.ts`).
    let tj_bytes = engine.evaluate_script(
        r#"
        let tjErrs = [];
        const selfTj = { ok: 1 };
        selfTj.toJSON = function() { return selfTj; };
        try { Aether.router.pushLocation({ hash: '#tj1', state: selfTj }); } catch (e) { tjErrs.push(e.name); }
        const wrapTj = {};
        wrapTj.toJSON = function() { return { self: wrapTj }; };
        try { Aether.router.pushLocation({ hash: '#tj2', state: wrapTj }); } catch (e) { tjErrs.push(e.name); }
        const shared = { v: 7 };
        Aether.router.pushLocation({ hash: '#tj3', state: { b: shared, a: shared, d: new Date(0) } });
        Aether.write('tj_state', tjErrs.join(',') + '|' + JSON.stringify(Aether.router.location().state));
        "#
        .to_string(),
        "system".to_string(),
    );
    let tj_resp = layout_proto::ScriptExecutionResponse::parse(&tj_bytes).unwrap();
    assert!(tj_resp.error().is_empty(), "toJSON script failed: {}", tj_resp.error());
    assert_eq!(
        store.get_state("tj_state".to_string()).as_deref(),
        Some("TypeError,TypeError|{\"a\":{\"v\":7},\"b\":{\"v\":7},\"d\":\"1970-01-01T00:00:00.000Z\"}")
    );

    // 2g. Host deep-link query survives initial `<Router initial="/home">` mount (even when the
    //     initial pathname differs); subsequent in-page `sys.active_route` switch updates
    //     `location()` without queueing plugin calls (safe in read-only CanvasDraw) and flushes
    //     `locationUnsubscribe` on the next mutable call. Also verify `_aether_loc_*` writes from
    //     scripts are rejected and native writes stay quiet (no pending state changes).
    let store3 = std::sync::Arc::new(StateStore::new());
    let _ = store3.poll_state_changes();
    store3.set_state("_aether_loc_route".to_string(), "/app?foo=1".to_string());
    store3.set_state("_aether_loc_epoch".to_string(), "1".to_string());
    assert!(!store3.has_pending_state_changes());
    let engine3 = AotEngine::new(store3.clone(), None);
    let _ = engine3.evaluate_script(
        "Aether.router.onLocationChange(function() {}); Aether.write('_aether_loc_route', '/evil'); Aether.write('_aether_loc_epoch', '999'); Aether.write('s3_0', Aether.router.location().search);".to_string(),
        "system".to_string(),
    );
    assert_eq!(store3.get_state("_aether_loc_route".to_string()).as_deref(), Some("/app?foo=1"));
    assert_eq!(store3.get_state("_aether_loc_epoch".to_string()).as_deref(), Some("1"));
    assert_eq!(store3.get_state("s3_0".to_string()).as_deref(), Some("?foo=1"));
    // Initial `<Router initial="/home">` mount (`"" -> "/home"`) preserves `?foo=1`.
    store3.set_state("sys.active_route".to_string(), "/home".to_string());
    let _ = engine3.evaluate_script(
        "Aether.write('s3_1', Aether.router.location().pathname + Aether.router.location().search);".to_string(),
        "system".to_string(),
    );
    assert_eq!(store3.get_state("s3_1".to_string()).as_deref(), Some("/app?foo=1"));
    // Subsequent switch `"/home" -> "/tab2"`: read-only `location()` queues zero plugin calls.
    store3.set_state("sys.active_route".to_string(), "/tab2".to_string());
    let s3_ro = engine3.evaluate_script(
        "Aether.write('s3_2', Aether.router.location().pathname + Aether.router.location().search);".to_string(),
        "system".to_string(),
    );
    let s3_ro_resp = layout_proto::ScriptExecutionResponse::parse(&s3_ro).unwrap();
    assert_eq!(store3.get_state("s3_2".to_string()).as_deref(), Some("/tab2"));
    assert!(s3_ro_resp.plugin_calls().is_empty());
    // Next mutable call flushes the deferred `locationUnsubscribe`.
    let s3_mut = engine3.evaluate_script(
        "Aether.router.replaceLocation({ hash: '#x' });".to_string(),
        "system".to_string(),
    );
    let s3_mut_resp = layout_proto::ScriptExecutionResponse::parse(&s3_mut).unwrap();
    assert!(s3_mut_resp.plugin_calls().iter().any(|c| c.has_router_location_unsubscribe()));

    // 2h. Many large `undefined`-valued keys and huge string keys/values reject cleanly with RangeError.
    let oom_bytes = engine3.evaluate_script(
        r#"
        let errs = [];
        const bigKey = {};
        const pad = 'k'.repeat(200000);
        for (let i = 0; i < 8; i++) bigKey[pad + i] = undefined;
        try { Aether.router.pushLocation({ state: bigKey }); } catch (e) { errs.push(e.name); }
        const hugeStr = 's'.repeat(300000);
        try { Aether.router.pushLocation({ state: hugeStr }); } catch (e) { errs.push(e.name); }
        const hugeOneKey = {};
        hugeOneKey['x'.repeat(300000)] = undefined;
        try { Aether.router.pushLocation({ state: hugeOneKey }); } catch (e) { errs.push(e.name); }
        Aether.write('oom_errs', errs.join(','));
        "#
        .to_string(),
        "system".to_string(),
    );
    let oom_resp = layout_proto::ScriptExecutionResponse::parse(&oom_bytes).unwrap();
    assert!(oom_resp.error().is_empty(), "oom script failed: {}", oom_resp.error());
    assert_eq!(
        store3.get_state("oom_errs".to_string()).as_deref(),
        Some("RangeError,RangeError,RangeError")
    );

    // 3. Untrusted route allows updateLocation (same-route) without allowedRpc, but drops router.replace.
    let u_bytes = engine.evaluate_script_sandboxed(
        "Aether.router.pushLocation({ hash: '#u' }); Aether.router.replace('/secret');".to_string(),
        "/untrusted".to_string(),
        false,
        vec![],
    );
    let u_resp = layout_proto::ScriptExecutionResponse::parse(&u_bytes).unwrap();
    assert!(u_resp.plugin_calls().iter().any(|c| c.has_router_update_location()));
    assert!(!u_resp.plugin_calls().iter().any(|c| c.has_router_replace()));
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_secure_storage_and_secret_headers_in_boa() {
    let _worker = crate::boa_runtime::script_worker_guard();
    BoaRuntime::reset_context();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);
    let secret = "sk-super-secret-value-9999";

    // 1. Trusted route: write-only API (no `get`), set/has/remove + secretHeaders round-trip,
    //    host normalization (case + [::1] -> ::1 + dedup), colliding script header stripped,
    //    and validation errors never leak `secret`.
    let bytes = engine.evaluate_script(
        format!(
            r#"
            Aether.write('has_get', String(typeof Aether.secureStorage.get));
            Aether.secureStorage.set('openai.key', '{secret}', {{ allowedHosts: ['API.OpenAI.COM', '[::1]', 'api.openai.com'] }})
                .then(function() {{ Aether.write('set_ok', '1'); }})
                .catch(function(e) {{ Aether.write('set_err', String(e.message)); }});
            Aether.secureStorage.has('openai.key')
                .then(function(v) {{ Aether.write('has_val', String(v)); }});
            Aether.secureStorage.remove('openai.key')
                .then(function() {{ Aether.write('rm_ok', '1'); }});
            fetch('https://api.openai.com/v1/models', {{
                headers: {{ 'X-Api-Key': 'spoof', 'Accept': 'application/json' }},
                secretHeaders: [
                    {{ headerName: 'Authorization', secretKey: 'openai.key', prefix: 'Bearer ' }},
                    {{ headerName: 'x-api-key', secretKey: 'openai.key' }}
                ]
            }});
            const bad = [];
            function rec(label, p) {{
                p.then(function() {{ bad.push(label + ':ok'); }})
                 .catch(function(e) {{
                    const msg = String(e && e.message || e);
                    if (msg.indexOf('{secret}') >= 0) bad.push(label + ':LEAK');
                    else bad.push(label + ':' + (e && e.name || 'Error'));
                 }});
            }}
            rec('wc', Aether.secureStorage.set('k1', '{secret}', {{ allowedHosts: ['*.openai.com'] }}));
            rec('port', Aether.secureStorage.set('k1', '{secret}', {{ allowedHosts: ['api.openai.com:443'] }}));
            rec('crlf', Aether.secureStorage.set('k1', '{secret}\r\nX: 1', {{ allowedHosts: ['api.openai.com'] }}));
            rec('empty', Aether.secureStorage.set('k1', '', {{ allowedHosts: ['api.openai.com'] }}));
            rec('big', Aether.secureStorage.set('k1', 'a'.repeat(20000), {{ allowedHosts: ['api.openai.com'] }}));
            rec('key', Aether.secureStorage.set('bad/key', '{secret}', {{ allowedHosts: ['api.openai.com'] }}));
            rec('cookie', fetch('https://api.openai.com', {{ secretHeaders: [{{ headerName: 'Cookie', secretKey: 'openai.key' }}] }}));
            rec('setcookie2', fetch('https://api.openai.com', {{ secretHeaders: [{{ headerName: 'Set-Cookie2', secretKey: 'openai.key' }}] }}));
            rec('sec_hdr', fetch('https://api.openai.com', {{ secretHeaders: [{{ headerName: 'Sec-Fetch-Mode', secretKey: 'openai.key' }}] }}));
            rec('host', fetch('https://api.openai.com', {{ secretHeaders: [{{ headerName: 'Host', secretKey: 'openai.key' }}] }}));
            rec('proxy', fetch('https://api.openai.com', {{ secretHeaders: [{{ headerName: 'Proxy-Authorization', secretKey: 'openai.key' }}] }}));
            rec('dup', fetch('https://api.openai.com', {{ secretHeaders: [
                {{ headerName: 'X-Key', secretKey: 'openai.key' }},
                {{ headerName: 'x-key', secretKey: 'openai.key' }}
            ] }}));
            rec('pfx_nl', fetch('https://api.openai.com', {{ secretHeaders: [{{ headerName: 'X-Key', secretKey: 'openai.key', prefix: 'a\nb' }}] }}));
            rec('pfx_vt', fetch('https://api.openai.com', {{ secretHeaders: [{{ headerName: 'X-Key', secretKey: 'openai.key', prefix: 'a\x0bb' }}] }}));
            rec('pfx_del', fetch('https://api.openai.com', {{ secretHeaders: [{{ headerName: 'X-Key', secretKey: 'openai.key', prefix: 'a\x7fb' }}] }}));
            rec('pfx_nonascii', fetch('https://api.openai.com', {{ secretHeaders: [{{ headerName: 'X-Key', secretKey: 'openai.key', prefix: 'caf\u00e9' }}] }}));
            rec('pfx_big', fetch('https://api.openai.com', {{ secretHeaders: [{{ headerName: 'X-Key', secretKey: 'openai.key', prefix: 'a'.repeat(129) }}] }}));
            rec('val_vt', Aether.secureStorage.set('k1', '{secret}\x0b', {{ allowedHosts: ['api.openai.com'] }}));
            rec('val_del', Aether.secureStorage.set('k1', '{secret}\x7f', {{ allowedHosts: ['api.openai.com'] }}));
            rec('val_nonascii', Aether.secureStorage.set('k1', '{secret}\u00e9', {{ allowedHosts: ['api.openai.com'] }}));
            rec('val_16k1', Aether.secureStorage.set('k1', 'a'.repeat(16385), {{ allowedHosts: ['api.openai.com'] }}));
            rec('hosts_0', Aether.secureStorage.set('k1', '{secret}', {{ allowedHosts: [] }}));
            const hosts33 = [];
            for (let i = 0; i < 33; i++) hosts33.push('h' + i + '.example.com');
            rec('hosts_33', Aether.secureStorage.set('k1', '{secret}', {{ allowedHosts: hosts33 }}));
            const sh17 = [];
            for (let i = 0; i < 17; i++) sh17.push({{ headerName: 'X-H-' + i, secretKey: 'openai.key' }});
            rec('sh_17', fetch('https://api.openai.com', {{ secretHeaders: sh17 }}));
            globalThis._aether_callbacks['sec_spoof'] = function(ok, res) {{ Aether.write('sec_spoof', ok ? 'ok' : String(res.error)); }};
            globalThis._aether_plugin_queue.push({{ plugin: 'http', method: 'fetch', callbackId: 'sec_spoof', params: {{ url: 'https://example.com' }} }});
            globalThis._aether_callbacks['rloc_spoof'] = function(ok, res) {{ Aether.write('rloc_spoof', ok ? 'ok' : String(res.error)); }};
            globalThis._aether_plugin_queue.push({{ plugin: 'secureStorage', method: 'has', callbackId: 'rloc_spoof', params: {{ key: 'k' }} }});
            globalThis._aether_callbacks['sse_spoof'] = function(ok, res) {{ Aether.write('sse_spoof', ok ? 'ok' : String(res.error)); }};
            globalThis._aether_plugin_queue.push({{ plugin: 'secureStorage', method: 'has', callbackId: 'sse_spoof', params: {{ key: 'k' }} }});
            globalThis.__bad = bad;
            "#
        ),
        "system".to_string(),
    );
    let resp = layout_proto::ScriptExecutionResponse::parse(&bytes).unwrap();
    assert!(resp.error().is_empty(), "unexpected error: {}", resp.error());
    assert_eq!(store.get_state("has_get".to_string()).as_deref(), Some("undefined"));
    assert!(store.get_state("sec_spoof".to_string()).unwrap_or_default().contains("SecurityError"));
    assert!(store.get_state("rloc_spoof".to_string()).unwrap_or_default().contains("SecurityError"));
    assert!(store.get_state("sse_spoof".to_string()).unwrap_or_default().contains("SecurityError"));

    let calls = resp.plugin_calls();
    assert_eq!(calls.len(), 4);
    let set_call = calls.get(0).unwrap();
    assert!(set_call.callback_id().to_str().unwrap().starts_with("sec_"));
    let set_req = set_call.secure_storage_set();
    assert_eq!(set_req.key(), "openai.key");
    assert_eq!(set_req.value(), secret);
    let hosts: Vec<&str> = set_req.allowed_hosts().iter().map(|h| h.to_str().unwrap()).collect();
    assert_eq!(hosts, vec!["api.openai.com", "::1"]);

    let has_call = calls.get(1).unwrap();
    assert_eq!(has_call.secure_storage_has().key(), "openai.key");
    let rm_call = calls.get(2).unwrap();
    assert_eq!(rm_call.secure_storage_remove().key(), "openai.key");

    let fetch_call = calls.get(3).unwrap();
    let hf = fetch_call.http_fetch();
    assert_eq!(hf.headers().len(), 1);
    assert!(hf.headers().get("Accept").is_some());
    assert_eq!(hf.secret_headers().len(), 2);
    assert_eq!(hf.secret_headers().get(0).unwrap().header_name(), "Authorization");
    assert_eq!(hf.secret_headers().get(0).unwrap().prefix(), "Bearer ");
    assert_eq!(hf.secret_headers().get(1).unwrap().header_name(), "x-api-key");

    // Resolve set/has/remove and verify microtasks ran.
    for (cb, body) in [
        (set_call.callback_id().to_string(), ""),
        (has_call.callback_id().to_string(), "true"),
        (rm_call.callback_id().to_string(), ""),
    ] {
        let mut h = layout_proto::HttpFetchResponse::new();
        h.set_status(200);
        h.set_body(body);
        let mut pr = layout_proto::PluginResult::new();
        pr.set_callback_id(cb);
        pr.set_http(h);
        engine.resolve_plugin_result(pr.serialize().unwrap());
    }
    let _ = engine.evaluate_script(
        "Aether.write('bad_summary', globalThis.__bad.join(','));".to_string(),
        "system".to_string(),
    );
    assert_eq!(store.get_state("set_ok".to_string()).as_deref(), Some("1"));
    assert_eq!(store.get_state("has_val".to_string()).as_deref(), Some("true"));
    assert_eq!(store.get_state("rm_ok".to_string()).as_deref(), Some("1"));
    let summary = store.get_state("bad_summary".to_string()).unwrap_or_default();
    assert!(!summary.contains("LEAK") && !summary.contains(":ok"), "bad_summary: {summary}");
    assert!(summary.contains("cookie:SecurityError"), "bad_summary: {summary}");
    assert!(summary.contains("setcookie2:SecurityError"), "bad_summary: {summary}");
    assert!(summary.contains("sec_hdr:SecurityError"), "bad_summary: {summary}");
    assert!(summary.contains("host:SecurityError"), "bad_summary: {summary}");
    assert!(summary.contains("proxy:SecurityError"), "bad_summary: {summary}");
    for lbl in [
        "pfx_vt:", "pfx_del:", "pfx_nonascii:", "pfx_big:",
        "val_vt:", "val_del:", "val_nonascii:", "val_16k1:",
        "hosts_0:", "hosts_33:", "sh_17:",
    ] {
        assert!(summary.contains(lbl), "missing {lbl} in bad_summary: {summary}");
    }

    // cursor_codec round-trip for tags 29, 30, 31, and 12 (with secret_headers).
    let mut cursor_buf = Vec::new();
    crate::cursor_codec::write_script_execution_response(&mut cursor_buf, resp.as_view());
    let mut pos = 0usize;
    let read_u8 = |b: &[u8], p: &mut usize| -> u8 {
        let v = b[*p];
        *p += 1;
        v
    };
    let read_i32 = |b: &[u8], p: &mut usize| -> i32 {
        let v = i32::from_le_bytes(b[*p..*p + 4].try_into().unwrap());
        *p += 4;
        v
    };
    let read_str = |b: &[u8], p: &mut usize| -> String {
        let len = i32::from_le_bytes(b[*p..*p + 4].try_into().unwrap()) as usize;
        *p += 4;
        let s = std::str::from_utf8(&b[*p..*p + len]).unwrap().to_string();
        *p += len;
        s
    };
    let _res_str = read_str(&cursor_buf, &mut pos);
    let _err_str = read_str(&cursor_buf, &mut pos);
    assert_eq!(read_i32(&cursor_buf, &mut pos), 4);
    assert!(read_str(&cursor_buf, &mut pos).starts_with("sec_"));
    assert_eq!(read_u8(&cursor_buf, &mut pos), 29);
    assert_eq!(read_str(&cursor_buf, &mut pos), "openai.key");
    assert_eq!(read_str(&cursor_buf, &mut pos), secret);
    assert_eq!(read_i32(&cursor_buf, &mut pos), 2);
    assert_eq!(read_str(&cursor_buf, &mut pos), "api.openai.com");
    assert_eq!(read_str(&cursor_buf, &mut pos), "::1");
    let _cb2 = read_str(&cursor_buf, &mut pos);
    assert_eq!(read_u8(&cursor_buf, &mut pos), 30);
    assert_eq!(read_str(&cursor_buf, &mut pos), "openai.key");
    let _cb3 = read_str(&cursor_buf, &mut pos);
    assert_eq!(read_u8(&cursor_buf, &mut pos), 31);
    assert_eq!(read_str(&cursor_buf, &mut pos), "openai.key");
    let _cb4 = read_str(&cursor_buf, &mut pos);
    assert_eq!(read_u8(&cursor_buf, &mut pos), 12);
    assert_eq!(read_str(&cursor_buf, &mut pos), "https://api.openai.com/v1/models");
    let _method = read_str(&cursor_buf, &mut pos);
    let h_count = read_i32(&cursor_buf, &mut pos);
    assert_eq!(h_count, 1);
    assert_eq!(read_str(&cursor_buf, &mut pos), "Accept");
    assert_eq!(read_str(&cursor_buf, &mut pos), "application/json");
    let _body = read_str(&cursor_buf, &mut pos);
    let _timeout = read_i32(&cursor_buf, &mut pos);
    let _max_bytes = read_i32(&cursor_buf, &mut pos);
    let _req_id = read_str(&cursor_buf, &mut pos);
    let _cache = read_str(&cursor_buf, &mut pos);
    assert_eq!(read_i32(&cursor_buf, &mut pos), 2);
    assert_eq!(read_str(&cursor_buf, &mut pos), "Authorization");
    assert_eq!(read_str(&cursor_buf, &mut pos), "openai.key");
    assert_eq!(read_str(&cursor_buf, &mut pos), "Bearer ");
    assert_eq!(read_str(&cursor_buf, &mut pos), "x-api-key");
    assert_eq!(read_str(&cursor_buf, &mut pos), "openai.key");
    assert_eq!(read_str(&cursor_buf, &mut pos), "");
    assert_eq!(read_str(&cursor_buf, &mut pos), ""); // response_type
    assert_eq!(read_str(&cursor_buf, &mut pos), ""); // body_blob_id
    assert_eq!(read_i32(&cursor_buf, &mut pos), 0); // body_multipart
    assert_eq!(read_i32(&cursor_buf, &mut pos), 0); // body_blob_substitutions
    assert_eq!(pos, cursor_buf.len());

    // 1b. Exact 16 KiB boundary value is accepted.
    let exact_bytes = engine.evaluate_script(
        "Aether.secureStorage.set('k_max', 'a'.repeat(16384), { allowedHosts: ['api.openai.com'] });"
            .to_string(),
        "system".to_string(),
    );
    let exact_resp = layout_proto::ScriptExecutionResponse::parse(&exact_bytes).unwrap();
    assert_eq!(exact_resp.plugin_calls().len(), 1);

    // 2. Untrusted route: rejected with SecurityError (even when allowedRpc allows the URL and
    //    even via direct `_aether_plugin_queue.push` with `options: {}` + `secretHeaders`).
    let u_bytes = engine.evaluate_script_sandboxed(
        r#"
        Aether.secureStorage.set('k', 'v', { allowedHosts: ['api.openai.com'] })
            .catch(function(e) { Aether.write('sandbox.u_set', e.name); });
        Aether.secureStorage.has('k')
            .catch(function(e) { Aether.write('sandbox.u_has', e.name); });
        Aether.secureStorage.remove('k')
            .catch(function(e) { Aether.write('sandbox.u_rm', e.name); });
        fetch('https://api.openai.com/v1/models', { secretHeaders: [{ headerName: 'Authorization', secretKey: 'k' }] })
            .catch(function(e) { Aether.write('sandbox.u_fetch', e.name); });
        globalThis._aether_callbacks['raw_sh'] = function(ok, res) { Aether.write('sandbox.u_raw', ok ? 'ok' : String(res.error)); };
        globalThis._aether_plugin_queue.push({ plugin: 'http', method: 'fetch', callbackId: 'raw_sh', params: { url: 'https://api.openai.com/v1/models', options: {}, secretHeaders: [{ headerName: 'X-Key', secretKey: 'k' }] } });
        "#
        .to_string(),
        "/untrusted-sec".to_string(),
        false,
        vec!["https://api.openai.com/*".to_string(), "http.fetch".to_string()],
    );
    let u_resp = layout_proto::ScriptExecutionResponse::parse(&u_bytes).unwrap();
    assert!(u_resp.plugin_calls().is_empty(), "untrusted emitted plugin calls: {}", u_resp.plugin_calls().len());
    assert_eq!(store.get_state("sandbox.u_set".to_string()).as_deref(), Some("SecurityError"));
    assert_eq!(store.get_state("sandbox.u_has".to_string()).as_deref(), Some("SecurityError"));
    assert_eq!(store.get_state("sandbox.u_rm".to_string()).as_deref(), Some("SecurityError"));
    assert_eq!(store.get_state("sandbox.u_fetch".to_string()).as_deref(), Some("SecurityError"));
    assert!(store.get_state("sandbox.u_raw".to_string()).unwrap_or_default().contains("SecurityError"));

    // 3. Trusted-route MCP App guest is still blocked from secureStorage and secretHeaders.
    let guest_store = std::sync::Arc::new(StateStore::new());
    guest_store.set_route_trusted(true);
    *guest_store.mcp_app_guest.lock().unwrap() = Some(crate::mcp_apps::McpAppGuestContext {
        embed_id: "embed_sec".to_string(),
        namespace: "mcp:sec".to_string(),
        trusted: true,
        connect_domains: vec!["https://api.openai.com".to_string()],
        pending_requests: Vec::new(),
    });
    let guest_engine = AotEngine::new(guest_store.clone(), None);
    let g_bytes = guest_engine.evaluate_script_sandboxed(
        r#"
        Aether.secureStorage.set('k', 'v', { allowedHosts: ['api.openai.com'] })
            .catch(function(e) { Aether.write('g_set', e.name); });
        Aether.secureStorage.has('k')
            .catch(function(e) { Aether.write('g_has', e.name); });
        fetch('https://api.openai.com/v1', { secretHeaders: [{ headerName: 'X-Key', secretKey: 'k' }] })
            .catch(function(e) { Aether.write('g_fetch', e.name); });
        "#
        .to_string(),
        "mcp:sec".to_string(),
        true,
        vec!["https://api.openai.com/*".to_string()],
    );
    let g_resp = layout_proto::ScriptExecutionResponse::parse(&g_bytes).unwrap();
    assert!(g_resp.plugin_calls().is_empty());
    assert_eq!(guest_store.get_state("g_set".to_string()).as_deref(), Some("SecurityError"));
    assert_eq!(guest_store.get_state("g_has".to_string()).as_deref(), Some("SecurityError"));
    assert_eq!(guest_store.get_state("g_fetch".to_string()).as_deref(), Some("SecurityError"));
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_set_interval_and_clear_interval_in_boa_runtime() {
    let _worker = crate::boa_runtime::script_worker_guard();
    BoaRuntime::reset_context();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);

    let setup_script = r#"
        clearInterval(null);
        clearInterval(undefined);
        clearTimeout(null);
        Aether.write("ticks", "0");
        globalThis.__test_interval_id = setInterval(function() {
            const cur = Number(Aether.read("ticks") || "0");
            Aether.write("ticks", String(cur + 1));
        }, 250);
        return globalThis.__test_interval_id;
    "#;
    let res_bytes = engine.evaluate_script(setup_script.to_string(), "system".to_string());
    let response = layout_proto::ScriptExecutionResponse::parse(&res_bytes).unwrap();
    let interval_id = response.result().to_str().unwrap().to_string();
    assert!(interval_id.starts_with("interval_"), "unexpected interval id: {interval_id}");
    assert_eq!(response.plugin_calls().len(), 1);
    let call_1 = response.plugin_calls().get(0).unwrap();
    let timer_1_id = call_1.callback_id().to_string();
    assert!(timer_1_id.starts_with("timer_"), "unexpected timer id: {timer_1_id}");
    let layout_proto::plugin_call::RequestOneof::TimerSet(ts1) = call_1.request() else {
        panic!("expected TimerSet request");
    };
    assert_eq!(ts1.delay_ms(), 250);

    // Tick 1 executes the interval callback and reschedules a fresh timer.
    let mut pr1 = layout_proto::PluginResult::new();
    pr1.set_callback_id(timer_1_id.clone());
    pr1.set_timer_fired(layout_proto::TimerFired::new());
    let flush_1 = layout_proto::ScriptExecutionResponse::parse(
        &engine.resolve_plugin_result_and_flush(pr1.serialize().unwrap().to_vec()),
    )
    .unwrap();
    assert_eq!(store.get_state("ticks".to_string()), Some("1".to_string()));
    assert_eq!(flush_1.plugin_calls().len(), 1);
    let timer_2_id = flush_1.plugin_calls().get(0).unwrap().callback_id().to_string();
    assert_ne!(timer_2_id, timer_1_id);

    // Tick 2 executes again and reschedules a third timer.
    let mut pr2 = layout_proto::PluginResult::new();
    pr2.set_callback_id(timer_2_id.clone());
    pr2.set_timer_fired(layout_proto::TimerFired::new());
    let flush_2 = layout_proto::ScriptExecutionResponse::parse(
        &engine.resolve_plugin_result_and_flush(pr2.serialize().unwrap().to_vec()),
    )
    .unwrap();
    assert_eq!(store.get_state("ticks".to_string()), Some("2".to_string()));
    assert_eq!(flush_2.plugin_calls().len(), 1);
    let timer_3_id = flush_2.plugin_calls().get(0).unwrap().callback_id().to_string();

    // clearInterval cancels the active timer via timer.clearTimeout and stops rescheduling.
    let clear_script = format!("clearInterval({interval_id:?}); return 'cleared';");
    let clear_res = layout_proto::ScriptExecutionResponse::parse(
        &engine.evaluate_script(clear_script, "system".to_string()),
    )
    .unwrap();
    assert_eq!(clear_res.plugin_calls().len(), 1);
    let layout_proto::plugin_call::RequestOneof::TimerClear(tc) =
        clear_res.plugin_calls().get(0).unwrap().request()
    else {
        panic!("expected TimerClear request");
    };
    assert_eq!(tc.timer_id(), timer_3_id.as_str());

    let mut stale_pr = layout_proto::PluginResult::new();
    stale_pr.set_callback_id(timer_3_id);
    stale_pr.set_timer_fired(layout_proto::TimerFired::new());
    let stale_flush = layout_proto::ScriptExecutionResponse::parse(
        &engine.resolve_plugin_result_and_flush(stale_pr.serialize().unwrap().to_vec()),
    )
    .unwrap();
    assert!(stale_flush.plugin_calls().is_empty());
    assert_eq!(store.get_state("ticks".to_string()), Some("2".to_string()));

    // Untrusted intervals are clamped to SECURITY_MIN_DELAY_MS_UNTRUSTED.
    let untrusted_store = std::sync::Arc::new(StateStore::new());
    untrusted_store.set_route_trusted(false);
    let untrusted_engine = AotEngine::new(untrusted_store, None);
    let untrusted_res =
        layout_proto::ScriptExecutionResponse::parse(&untrusted_engine.evaluate_script_sandboxed(
            "const id = setInterval(function() { clearInterval(id); }, 1); return id;".to_string(),
            "/guest/timer".to_string(),
            false,
            vec![],
        ))
        .unwrap();
    assert_eq!(untrusted_res.plugin_calls().len(), 1);
    let u_call = untrusted_res.plugin_calls().get(0).unwrap();
    let layout_proto::plugin_call::RequestOneof::TimerSet(u_ts) = u_call.request() else {
        panic!("expected TimerSet");
    };
    assert_eq!(u_ts.delay_ms(), aether_common::constants::SECURITY_MIN_DELAY_MS_UNTRUSTED as i64);

    // Self-cancelling callback must not schedule another TimerSet.
    let mut u_pr = layout_proto::PluginResult::new();
    u_pr.set_callback_id(u_call.callback_id());
    u_pr.set_timer_fired(layout_proto::TimerFired::new());
    let u_flush = layout_proto::ScriptExecutionResponse::parse(
        &untrusted_engine.resolve_plugin_result_and_flush(u_pr.serialize().unwrap().to_vec()),
    )
    .unwrap();
    assert!(u_flush.plugin_calls().is_empty());
}

#[test]
fn test_opaque_blob_handles_and_fetch_in_boa() {
    let _worker = crate::boa_runtime::script_worker_guard();
    BoaRuntime::reset_context();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);
    let bid = "blob_11111111-2222-4333-8444-555555555555";
    let bid2 = "blob_aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";

    // 1. Trusted route: stat/url/release, fetch responseType:'blob' (> 256 KiB maxBytes allowed),
    //    bodyBlobId, bodyMultipart, bodyBlobSubstitutions (base64 + utf8), showFilePicker(returnHandles),
    //    share({ blobId }), prefix spoofing, and validation rejections.
    let bytes = engine.evaluate_script(
        format!(
            r#"
            Aether.blobs.stat('{bid}').then(function(h) {{ Aether.write('st', JSON.stringify(h)); }});
            Aether.blobs.stat('{bid2}').then(function(h) {{ Aether.write('st_null', String(h)); }});
            Aether.blobs.url('{bid}').then(function(u) {{ Aether.write('u', String(u)); }});
            Aether.blobs.release('{bid}').then(function() {{ Aether.write('rel', '1'); }});
            fetch('https://api.example.com/img', {{ responseType: 'blob', maxBytes: 4 * 1024 * 1024 }})
                .then(function(r) {{ Aether.write('fr', r.status + ':' + r.blob.blobId + ':' + r.blob.byteLength); }});
            fetch('https://api.example.com/raw', {{ method: 'PUT', bodyBlobId: '{bid}' }});
            fetch('https://api.example.com/mp', {{
                method: 'POST',
                bodyMultipart: [
                    {{ name: 'prompt', value: 'hi' }},
                    {{ name: 'file', blobId: '{bid}', filename: '../a.png' }}
                ]
            }});
            fetch('https://api.example.com/sub', {{
                method: 'POST',
                body: '{{"a":"__B0__","b":"__B1__"}}',
                bodyBlobSubstitutions: {{
                    '__B0__': {{ blobId: '{bid}', encoding: 'base64' }},
                    '__B1__': {{ blobId: '{bid2}', encoding: 'utf8' }}
                }}
            }});
            Aether.device.showFilePicker({{ mimeTypes: ['image/png'], multiple: true, returnHandles: true }})
                .then(function(list) {{ Aether.write('fp', String(list.length) + ':' + list[0].blobId); }});
            Aether.share({{ title: 't', blobId: '{bid}' }});

            const bad = [];
            function rec(label, p) {{
                p.then(function() {{ bad.push(label + ':ok'); }})
                 .catch(function(e) {{ bad.push(label + ':' + (e && e.name || 'Error')); }});
            }}
            rec('bad_id', Aether.blobs.stat('not-a-blob'));
            rec('mutex1', fetch('https://api.example.com/x', {{ method: 'POST', bodyBlobId: '{bid}', body: 'hi' }}));
            rec('mutex2', fetch('https://api.example.com/x', {{ method: 'POST', bodyBlobId: '{bid}', bodyMultipart: [{{ name: 'a', value: '1' }}] }}));
            rec('sub_empty_body', fetch('https://api.example.com/x', {{ method: 'POST', bodyBlobSubstitutions: {{ '__B__': {{ blobId: '{bid}', encoding: 'base64' }} }} }}));
            rec('get_body', fetch('https://api.example.com/x', {{ method: 'GET', bodyBlobId: '{bid}' }}));
            rec('head_body', fetch('https://api.example.com/x', {{ method: 'HEAD', bodyBlobId: '{bid}' }}));
            rec('bad_rt', fetch('https://api.example.com/x', {{ responseType: 'arraybuffer' }}));
            rec('bad_enc', fetch('https://api.example.com/x', {{ method: 'POST', body: '__B__', bodyBlobSubstitutions: {{ '__B__': {{ blobId: '{bid}', encoding: 'hex' }} }} }}));
            rec('occ_65', fetch('https://api.example.com/x', {{ method: 'POST', body: 'X'.repeat(65), bodyBlobSubstitutions: {{ 'X': {{ blobId: '{bid}', encoding: 'utf8' }} }} }}));
            const subs17 = {{}};
            for (let i = 0; i < 17; i++) subs17['__K' + i + '__'] = {{ blobId: '{bid}', encoding: 'utf8' }};
            rec('sub_17', fetch('https://api.example.com/x', {{ method: 'POST', body: 'x', bodyBlobSubstitutions: subs17 }}));
            const mp65 = [];
            for (let i = 0; i < 65; i++) mp65.push({{ name: 'p' + i, value: 'v' }});
            rec('mp_65', fetch('https://api.example.com/x', {{ method: 'POST', bodyMultipart: mp65 }}));
            globalThis._aether_callbacks['blob_spoof'] = function(ok, res) {{ Aether.write('blob_spoof', ok ? 'ok' : String(res.error)); }};
            globalThis._aether_plugin_queue.push({{ plugin: 'http', method: 'fetch', callbackId: 'blob_spoof', params: {{ url: 'https://example.com' }} }});
            globalThis._aether_callbacks['sec_on_blob'] = function(ok, res) {{ Aether.write('sec_on_blob', ok ? 'ok' : String(res.error)); }};
            globalThis._aether_plugin_queue.push({{ plugin: 'blobs', method: 'stat', callbackId: 'sec_on_blob', params: {{ blobId: '{bid}' }} }});
            globalThis.__bad = bad;
            "#
        ),
        "system".to_string(),
    );
    let resp = layout_proto::ScriptExecutionResponse::parse(&bytes).unwrap();
    assert!(resp.error().is_empty(), "unexpected error: {}", resp.error());
    assert!(store.get_state("blob_spoof".to_string()).unwrap_or_default().contains("SecurityError"));
    assert!(store.get_state("sec_on_blob".to_string()).unwrap_or_default().contains("SecurityError"));

    let calls = resp.plugin_calls();
    assert_eq!(calls.len(), 10, "expected 10 calls, got {}", calls.len());
    assert!(calls.get(0).unwrap().callback_id().to_str().unwrap().starts_with("blob_"));
    assert_eq!(calls.get(0).unwrap().blob_stat().blob_id(), bid);
    assert_eq!(calls.get(2).unwrap().blob_url().blob_id(), bid);
    assert_eq!(calls.get(3).unwrap().blob_release().blob_id(), bid);
    let f_blob = calls.get(4).unwrap().http_fetch();
    assert_eq!(f_blob.response_type(), "blob");
    assert_eq!(f_blob.max_bytes(), 4 * 1024 * 1024);
    assert_eq!(calls.get(5).unwrap().http_fetch().body_blob_id(), bid);
    let f_mp = calls.get(6).unwrap().http_fetch();
    assert_eq!(f_mp.body_multipart().len(), 2);
    assert_eq!(f_mp.body_multipart().get(1).unwrap().blob_id(), bid);
    let f_sub = calls.get(7).unwrap().http_fetch();
    assert_eq!(f_sub.body_blob_substitutions().len(), 2);
    assert!(calls.get(8).unwrap().file_picker().return_handles());
    assert_eq!(calls.get(9).unwrap().share().blob_id(), bid);

    // Resolve replies and confirm Boa parses metadata handles.
    let resolve_http = |cb: &str, body: &str| {
        let mut h = layout_proto::HttpFetchResponse::new();
        h.set_status(200);
        h.set_body(body);
        let mut pr = layout_proto::PluginResult::new();
        pr.set_callback_id(cb);
        pr.set_http(h);
        engine.resolve_plugin_result(pr.serialize().unwrap());
    };
    resolve_http(
        calls.get(0).unwrap().callback_id().to_str().unwrap(),
        &format!(r#"{{"blobId":"{bid}","mimeType":"image/png","byteLength":123}}"#),
    );
    resolve_http(calls.get(1).unwrap().callback_id().to_str().unwrap(), "null");
    resolve_http(
        calls.get(2).unwrap().callback_id().to_str().unwrap(),
        &format!("aether-blob://{bid}"),
    );
    resolve_http(calls.get(3).unwrap().callback_id().to_str().unwrap(), "");
    resolve_http(
        calls.get(4).unwrap().callback_id().to_str().unwrap(),
        &format!(r#"{{"blobId":"{bid2}","mimeType":"image/png","byteLength":999999}}"#),
    );
    resolve_http(
        calls.get(8).unwrap().callback_id().to_str().unwrap(),
        &format!(r#"[{{"blobId":"{bid}","mimeType":"image/png","byteLength":42,"name":"a.png"}}]"#),
    );
    let _ = engine.evaluate_script(
        "Aether.write('bad_summary', globalThis.__bad.join(','));".to_string(),
        "system".to_string(),
    );
    assert!(store.get_state("st".to_string()).unwrap_or_default().contains(bid));
    assert_eq!(store.get_state("st_null".to_string()).as_deref(), Some("null"));
    assert_eq!(store.get_state("u".to_string()).as_deref(), Some(&format!("aether-blob://{bid}") as &str));
    assert_eq!(store.get_state("rel".to_string()).as_deref(), Some("1"));
    assert_eq!(store.get_state("fr".to_string()).as_deref(), Some(&format!("200:{bid2}:999999") as &str));
    assert_eq!(store.get_state("fp".to_string()).as_deref(), Some(&format!("1:{bid}") as &str));
    let summary = store.get_state("bad_summary".to_string()).unwrap_or_default();
    assert!(!summary.contains(":ok"), "bad_summary: {summary}");
    for lbl in ["bad_id:", "mutex1:", "mutex2:", "sub_empty_body:", "get_body:", "head_body:", "bad_rt:", "bad_enc:", "occ_65:", "sub_17:", "mp_65:"] {
        assert!(summary.contains(lbl), "missing {lbl} in {summary}");
    }

    // 2. cursor_codec round-trip for tags 32, 33, 34, 12, 18, and 16 (ShareParams.blob_id).
    let mut cursor_buf = Vec::new();
    crate::cursor_codec::write_script_execution_response(&mut cursor_buf, resp.as_view());
    assert!(cursor_buf.len() > 200);
    let mut pos = 0usize;
    let read_u8 = |b: &[u8], p: &mut usize| -> u8 { let v = b[*p]; *p += 1; v };
    let read_i32 = |b: &[u8], p: &mut usize| -> i32 {
        let v = i32::from_le_bytes(b[*p..*p + 4].try_into().unwrap());
        *p += 4;
        v
    };
    let read_str = |b: &[u8], p: &mut usize| -> String {
        let len = i32::from_le_bytes(b[*p..*p + 4].try_into().unwrap()) as usize;
        *p += 4;
        let s = std::str::from_utf8(&b[*p..*p + len]).unwrap().to_string();
        *p += len;
        s
    };
    let _ = read_str(&cursor_buf, &mut pos);
    let _ = read_str(&cursor_buf, &mut pos);
    assert_eq!(read_i32(&cursor_buf, &mut pos), 10);
    let _ = read_str(&cursor_buf, &mut pos);
    assert_eq!(read_u8(&cursor_buf, &mut pos), 32); // BlobStat
    assert_eq!(read_str(&cursor_buf, &mut pos), bid);
    let _ = read_str(&cursor_buf, &mut pos);
    assert_eq!(read_u8(&cursor_buf, &mut pos), 32);
    assert_eq!(read_str(&cursor_buf, &mut pos), bid2);
    let _ = read_str(&cursor_buf, &mut pos);
    assert_eq!(read_u8(&cursor_buf, &mut pos), 34); // BlobUrl
    assert_eq!(read_str(&cursor_buf, &mut pos), bid);
    let _ = read_str(&cursor_buf, &mut pos);
    assert_eq!(read_u8(&cursor_buf, &mut pos), 33); // BlobRelease
    assert_eq!(read_str(&cursor_buf, &mut pos), bid);

    // 3. Untrusted route & trusted-route MCP App guest are both blocked.
    let u_bytes = engine.evaluate_script_sandboxed(
        format!(
            r#"
            Aether.blobs.stat('{bid}').catch(function(e) {{ Aether.write('sandbox.ub', e.name); }});
            fetch('https://api.example.com/img', {{ responseType: 'blob' }}).catch(function(e) {{ Aether.write('sandbox.uf', e.name); }});
            globalThis._aether_callbacks['u_raw'] = function(ok, res) {{ Aether.write('sandbox.ur', ok ? 'ok' : String(res.error)); }};
            globalThis._aether_plugin_queue.push({{ plugin: 'http', method: 'fetch', callbackId: 'u_raw', params: {{ url: 'https://api.example.com/x', bodyBlobId: '{bid}' }} }});
            Aether.share({{ blobId: '{bid}' }});
            Aether.device.showFilePicker({{ returnHandles: true }}).catch(function(e) {{ Aether.write('sandbox.up', e.name); }});
            "#
        ),
        "/untrusted-blob".to_string(),
        false,
        vec!["https://api.example.com/*".to_string(), "http.fetch".to_string()],
    );
    let u_resp = layout_proto::ScriptExecutionResponse::parse(&u_bytes).unwrap();
    assert!(u_resp.plugin_calls().is_empty(), "untrusted emitted {} calls", u_resp.plugin_calls().len());
    assert_eq!(store.get_state("sandbox.ub".to_string()).as_deref(), Some("SecurityError"));
    assert_eq!(store.get_state("sandbox.uf".to_string()).as_deref(), Some("SecurityError"));
    assert!(store.get_state("sandbox.ur".to_string()).unwrap_or_default().contains("SecurityError"));

    let guest_store = std::sync::Arc::new(StateStore::new());
    guest_store.set_route_trusted(true);
    *guest_store.mcp_app_guest.lock().unwrap() = Some(crate::mcp_apps::McpAppGuestContext {
        embed_id: "embed_blob".to_string(),
        namespace: "mcp:blob".to_string(),
        trusted: true,
        connect_domains: vec!["https://api.example.com".to_string()],
        pending_requests: Vec::new(),
    });
    let guest_engine = AotEngine::new(guest_store.clone(), None);
    let g_bytes = guest_engine.evaluate_script(
        format!(
            r#"
            Aether.blobs.stat('{bid}').catch(function(e) {{ Aether.write('gb', e.name); }});
            fetch('https://api.example.com/img', {{ responseType: 'blob' }}).catch(function(e) {{ Aether.write('gf', e.name); }});
            Aether.share({{ blobId: '{bid}' }});
            "#
        ),
        "mcp:blob".to_string(),
    );
    let g_resp = layout_proto::ScriptExecutionResponse::parse(&g_bytes).unwrap();
    assert!(g_resp.plugin_calls().is_empty(), "guest emitted {} calls", g_resp.plugin_calls().len());
    assert_eq!(guest_store.get_state("gb".to_string()).as_deref(), Some("SecurityError"));
    assert_eq!(guest_store.get_state("gf".to_string()).as_deref(), Some("SecurityError"));
}
