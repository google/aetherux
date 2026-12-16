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

//! Unit tests for `entity_arena` and wire codecs.

use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn json_response_merges_a_plain_object() {
        let updates = json_response_state_updates(
            r#"{"name":"Ada","count":3,"ratio":0.5,"ok":true,"gone":null,"tags":["a","b"],"user":{"id":7}}"#,
        )
        .expect("valid JSON");
        let map: std::collections::HashMap<_, _> = updates.into_iter().collect();
        assert_eq!(map["name"], "Ada");
        assert_eq!(map["count"], "3");
        assert_eq!(map["ratio"], "0.5");
        assert_eq!(map["ok"], "true");
        assert_eq!(map["gone"], "");
        assert_eq!(map["tags"], r#"["a","b"]"#);
        assert_eq!(map["user"], r#"{"id":7}"#);
    }

    #[test]
    fn json_response_prefers_state_delta_map() {
        let updates =
            json_response_state_updates(r#"{"state_delta":{"saved":true},"echo":"ignored"}"#)
                .expect("valid JSON");
        assert_eq!(updates, vec![("saved".to_string(), "true".to_string())]);

        let camel =
            json_response_state_updates(r#"{"stateDelta":{"saved":"yes"}}"#).expect("valid JSON");
        assert_eq!(camel, vec![("saved".to_string(), "yes".to_string())]);
    }

    #[test]
    fn json_response_applies_replace_operations_only() {
        let updates = json_response_state_updates(
            r#"{"state_delta":{"operations":[
                {"op":"replace","path":"/state.status","value":"done"},
                {"state_path":"count","value":2},
                {"op":"add","path":"/items","value":"x"},
                {"op":"replace","entity_id":"post:1","value":"skip"},
                {"op":"replace","path":"/","value":"no key"}
            ]}}"#,
        )
        .expect("valid JSON");
        assert_eq!(
            updates,
            vec![
                ("status".to_string(), "done".to_string()),
                ("count".to_string(), "2".to_string()),
            ]
        );

        let bare = json_response_state_updates(r#"[{"op":"replace","path":"/a","value":1}]"#)
            .expect("valid JSON");
        assert_eq!(bare, vec![("a".to_string(), "1".to_string())]);
    }

    #[test]
    fn json_response_rejects_non_json_and_scalars() {
        assert!(json_response_state_updates("not json").is_err());
        assert!(json_response_state_updates("\"just a string\"").is_err());
        assert!(json_response_state_updates("42").is_err());
    }

    /// Applies `delta` the way a native client does: each `REPLACE`
    /// operation's `state_path` (leading `/` stripped, empty keys skipped) with
    /// its value's string form.
    fn applied(delta: &proto::StateDelta) -> Vec<(String, String)> {
        delta
            .operations()
            .iter()
            .filter_map(|op| {
                assert_eq!(op.op(), proto::PatchOpType::PatchOpReplace);
                let key =
                    op.state_path().to_str().unwrap_or("").trim_start_matches('/').to_string();
                (!key.is_empty()).then(|| (key, patch_op_value_to_string(&op)))
            })
            .collect()
    }

    #[test]
    fn json_response_state_delta_lands_what_the_json_reader_lands() {
        // Every shape the JSON reader accepts, with the numbers whose spelling
        // depends on the type chosen for them (`2.0` -> "2", `-0.0` -> "0",
        // `1e21` -> "1e+21", beyond i64 -> a JS double) and a leading-`/` key.
        for body in [
            r#"{"name":"Ada","count":3,"ratio":0.5,"ok":true,"gone":null,"tags":["a","b"],"user":{"id":7},
                "whole":2.0,"negzero":-0.0,"big":1e21,"huge":12345678901234567890,"neg":-3,"tenth":0.1,
                "/leading":4,"/":"dropped"}"#,
            r#"{"state_delta":{"saved":true,"/slashed":"v"},"echo":"ignored"}"#,
            r#"{"stateDelta":{"saved":"yes"}}"#,
            r#"{"state_delta":{"operations":[
                {"op":"replace","path":"/state.status","value":"done"},
                {"state_path":"count","value":2},
                {"op":"replace","path":"/cleared"},
                {"op":"add","path":"/items","value":"x"},
                {"op":"remove","path":"/status"},
                {"op":"replace","entity_id":"post:1","value":"skip"},
                {"op":"replace","path":"/","value":"no key"}
            ]}}"#,
            r#"[{"op":"replace","path":"/a","value":1}]"#,
        ] {
            let expected = json_response_state_updates(body).expect("valid JSON");
            assert!(!expected.is_empty(), "{body}");
            let delta = json_response_state_delta(body).expect("valid JSON");
            assert_eq!(applied(&delta), expected, "{body}");

            // And after a trip through the gRPC `ActionResponse` a native client receives.
            let mut response = proto::ActionResponse::new();
            response.set_state_delta(delta);
            let bytes = response.serialize().expect("serializes");
            let decoded = proto::ActionResponse::parse(&bytes).expect("parses");
            assert!(decoded.has_state_delta());
            assert_eq!(applied(&decoded.state_delta().to_owned()), expected, "{body}");
        }
        assert!(json_response_state_delta("not json").is_err());
        assert!(json_response_state_delta("42").is_err());
    }

    #[test]
    fn json_response_state_delta_types_values() {
        let delta = json_response_state_delta(
            r#"{"b":true,"i":3,"d":1.5,"whole":2.0,"s":"text","n":null,"a":[1],"o":{"k":"v"}}"#,
        )
        .expect("valid JSON");
        let ops: std::collections::HashMap<String, proto::LiteralValue> = delta
            .operations()
            .iter()
            .map(|op| (op.state_path().to_str().unwrap().to_string(), op.value().to_owned()))
            .collect();
        assert!(ops["b"].has_bool_value() && ops["b"].bool_value());
        assert!(ops["i"].has_int_value() && ops["i"].int_value() == 3);
        assert!(ops["d"].has_double_value() && ops["d"].double_value() == 1.5);
        assert!(ops["whole"].has_double_value() && ops["whole"].double_value() == 2.0);
        assert!(ops["s"].has_string_value() && ops["s"].string_value() == "text");
        // JSON null is an unset LiteralValue (no kind), never an empty string.
        assert!(
            !ops["n"].has_string_value()
                && !ops["n"].has_bool_value()
                && !ops["n"].has_int_value()
                && !ops["n"].has_double_value()
                && !ops["n"].has_list_value()
                && !ops["n"].has_struct_value()
        );
        assert_eq!(
            literal_value_to_evaluated(&ops["n"].as_view()),
            crate::ast_evaluator::EvaluatedValue::Null
        );
        assert!(ops["a"].has_list_value() && !ops["a"].has_string_value());
        assert_eq!(ops["a"].list_value().items().len(), 1);
        assert_eq!(ops["a"].list_value().items().get(0).unwrap().int_value(), 1);
        assert!(ops["o"].has_struct_value() && !ops["o"].has_string_value());
        assert_eq!(ops["o"].struct_value().fields().get("k").unwrap().string_value(), "v");
    }

    #[test]
    fn push_message_reads_operation_arrays_and_dynamic_state() {
        let updates = push_message_state_updates(
            r#"{"state_delta":[
                {"op":"replace","path":"/state.status","value":"done"},
                {"state_path":"count","value":2},
                {"op":"remove","path":"/items"},
                {"op":"replace","entity_id":"post:1","value":"skip"}
            ],"dynamic_state":{"name":"Ada","ok":true,"gone":null}}"#,
        )
        .expect("valid JSON");
        assert_eq!(
            updates,
            vec![
                ("status".to_string(), "done".to_string()),
                ("count".to_string(), "2".to_string()),
                ("name".to_string(), "Ada".to_string()),
                ("ok".to_string(), "true".to_string()),
                ("gone".to_string(), String::new()),
            ]
        );

        // `patch` and `operations` are accepted spellings of the same array.
        for key in ["patch", "operations"] {
            let body = format!(r#"{{"{key}":[{{"op":"replace","path":"/a","value":1}}]}}"#);
            assert_eq!(
                push_message_state_updates(&body).expect("valid JSON"),
                vec![("a".to_string(), "1".to_string())],
                "{key}"
            );
        }
    }

    #[test]
    fn push_message_never_merges_the_envelope_itself() {
        // The server's signals carry no state; none of their keys may land in the store.
        for body in [
            r#"{"channel":"development","route":"/index","platform":"ios","client_version":"v2"}"#,
            r#"{"reload":true,"path":"/index","reason":"file_changed","timestamp":1}"#,
            r#"{"missed":3}"#,
            r#"{"retry_after_ms":500}"#,
            r#"{"state_delta":{"saved":true}}"#,
            r#"{"dynamic_state":"not an object"}"#,
        ] {
            assert_eq!(push_message_state_updates(body).expect("valid JSON"), vec![], "{body}");
        }
        assert!(push_message_state_updates("not json").is_err());
        assert!(push_message_state_updates(r#"[{"op":"replace","path":"/a","value":1}]"#).is_err());
    }

    #[test]
    fn patch_set_remove_drops_every_occurrence_and_updates_the_index() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut arena = EntityArena::new();
        arena.patch_set_add("set:rows", ids(&["r:1", "r:2", "r:3", "r:2", "r:4", "r:5"]), false);
        arena.patch_set_add("set:other", ids(&["r:3"]), false);
        let version = arena.get_set("set:rows").unwrap().version;

        arena.patch_set_remove("set:rows", &ids(&["r:2"]));
        assert_eq!(arena.get_set_items("set:rows"), ids(&["r:1", "r:3", "r:4", "r:5"]));
        assert!(arena.sets_containing("r:2").is_empty());
        assert_eq!(arena.get_set("set:rows").unwrap().version, version + 1);

        arena.patch_set_remove("set:rows", &ids(&["r:3", "r:5", "missing"]));
        assert_eq!(arena.get_set_items("set:rows"), ids(&["r:1", "r:4"]));
        assert!(arena.sets_containing("r:5").is_empty());
        assert_eq!(arena.sets_containing("r:3"), ids(&["set:other"]), "other sets keep it");
        assert_eq!(arena.sets_containing("r:4"), ids(&["set:rows"]));
    }

    #[test]
    fn test_pinned_descriptor_slab_and_collision_probing() {
        let mut arena = EntityArena::new();
        let initial_ptr = arena.get_descriptor_buffer_ptr();
        assert_ne!(initial_ptr, 0);

        // Reinit slab multiple times across capacities; pointer address must never change.
        arena.reinit_slab(512);
        assert_eq!(arena.get_descriptor_buffer_ptr(), initial_ptr);
        arena.reinit_slab(4096);
        assert_eq!(arena.get_descriptor_buffer_ptr(), initial_ptr);

        // Insert 100 entities into a 256-slot slab and verify zero descriptor overwrites.
        arena.reinit_slab(256);
        assert_eq!(arena.get_descriptor_buffer_ptr(), initial_ptr);
        for i in 0..100 {
            let key = format!("item:{}", i);
            arena.set_entity_field(&key, "idx", &i.to_string());
        }
        for i in 0..100 {
            let key = format!("item:{}", i);
            let hash = fnv1a_hash_64(&key);
            let slot = *arena.key_to_descriptor_idx.get(&key).expect("missing slot");
            assert_eq!(arena.descriptors[slot].key_hash, hash);
        }
    }

    #[test]
    fn test_binary_proto_ingestion_and_slab_descriptor_version() {
        let mut arena = EntityArena::new();
        let raw_proto =
            vec![0x08, 0x96, 0x01, 0x12, 0x07, b't', b'e', b's', b't', b'i', b'n', b'g'];
        let rec = arena.set_entity_proto("media:101", raw_proto.clone());
        assert_eq!(rec.version, 2);
        assert_eq!(arena.get_entity_proto("media:101"), Some(raw_proto.as_slice()));

        // Verify zero-copy CEntityDescriptor slab slot updated
        let hash = fnv1a_hash_64("media:101");
        let slot = (hash as usize) % arena.get_slab_capacity();
        assert_eq!(arena.descriptors[slot].key_hash, hash);
        assert_eq!(arena.descriptors[slot].version, 2);
    }

    #[test]
    fn test_host_adapter_callbacks_on_optimistic_mutation_and_rollback() {
        let mut arena = EntityArena::new();
        let captured_deltas: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
        let captured_finalizes: Arc<Mutex<Vec<(String, bool)>>> = Arc::new(Mutex::new(Vec::new()));

        let deltas_clone = Arc::clone(&captured_deltas);
        arena.set_host_delta_callback(Box::new(move |bytes| {
            deltas_clone.lock().unwrap().push(bytes.to_vec());
        }));

        let finalizes_clone = Arc::clone(&captured_finalizes);
        arena.set_host_finalize_callback(Box::new(move |rollback_id, commit| {
            finalizes_clone.lock().unwrap().push((rollback_id.to_string(), commit));
        }));

        // Initial state
        arena.set_entity_proto("media:101", vec![0x01, 0x02]);

        // Create a StateDelta with entity_proto update
        let mut delta = proto::StateDelta::new();
        let mut op = proto::StatePatchOperation::new();
        op.set_op(proto::PatchOpType::PatchOpReplace);
        op.set_entity_type("media");
        op.set_entity_id("101");
        op.set_entity_proto(b"updated_proto_payload");
        delta.operations_mut().push(op);

        arena.apply_optimistic_mutation("rb_tx_01", &delta).expect("Optimistic mutation failed");
        assert_eq!(arena.get_entity_proto("media:101"), Some(&b"updated_proto_payload"[..]));
        assert_eq!(captured_deltas.lock().unwrap().len(), 1);

        // Rollback
        assert!(arena.rollback_mutation("rb_tx_01"));
        assert_eq!(arena.get_entity_proto("media:101"), Some(&[0x01, 0x02][..]));
        let finalizes = captured_finalizes.lock().unwrap();
        assert_eq!(finalizes.len(), 1);
        assert_eq!(finalizes[0], ("rb_tx_01".to_string(), false));
    }

    /// STATE_SEMANTICS §4: entities are addressed by explicit (type, id) and
    /// no type is inferred.
    #[test]
    fn entity_ops_require_an_explicit_type_and_a_bare_id() {
        let entity_op = |entity_type: &str, id: &str| {
            let mut op = proto::StatePatchOperation::new();
            op.set_op(proto::PatchOpType::PatchOpReplace);
            if !entity_type.is_empty() {
                op.set_entity_type(entity_type);
            }
            if !id.is_empty() {
                op.set_entity_id(id);
            }
            let mut v = ::layout_rust_proto::LiteralValue::new();
            v.set_string_value("$1");
            op.entity_properties_mut().insert("price", v);
            op
        };
        let apply = |arena: &mut EntityArena, op: proto::StatePatchOperation| {
            let mut delta = proto::StateDelta::new();
            delta.operations_mut().push(op);
            arena.apply_state_delta_proto(&delta)
        };
        let mut arena = EntityArena::new();

        let ok = entity_op("product", "item_1");
        apply(&mut arena, ok).expect("typed op applies");
        assert_eq!(arena.get_entity_field("product:item_1", "price").as_deref(), Some("$1"));

        for (entity_type, id) in
            [("", "item_2"), ("product", ""), ("product", "x:item_2"), ("a:b", "item_2")]
        {
            let op = entity_op(entity_type, id);
            assert!(apply(&mut arena, op).is_err(), "({entity_type:?}, {id:?}) must be rejected");
        }
        assert!(!arena.has_entity("entity:item_2"), "no inferred `entity` type");
        assert!(!arena.has_entity("item_2"));

        // Set members are canonical keys: a bare id is refused.
        let mut set_op = proto::StatePatchOperation::new();
        set_op.set_op(proto::PatchOpType::PatchOpAdd);
        set_op.set_set_id("cart");
        set_op.entity_ids_mut().push("item_1");
        assert!(apply(&mut arena, set_op).is_err());
        assert!(arena.get_set_items("cart").is_empty());

        let mut set_op = proto::StatePatchOperation::new();
        set_op.set_op(proto::PatchOpType::PatchOpAdd);
        set_op.set_set_id("cart");
        set_op.entity_ids_mut().push("product:item_1");
        apply(&mut arena, set_op).expect("typed set op applies");
        assert_eq!(arena.sets_containing("product:item_1"), vec!["cart".to_string()]);
        assert!(arena.sets_containing("item_1").is_empty(), "no bare-id probe");
    }

    #[test]
    fn test_literal_value_coercion_and_patch_op_scopes() {
        let mut arena = EntityArena::new();
        let mut delta = proto::StateDelta::new();

        // 1. Entity with int, double, bool, and string properties
        let mut op_ent = proto::StatePatchOperation::new();
        op_ent.set_op(proto::PatchOpType::PatchOpReplace);
        op_ent.set_entity_type("user");
        op_ent.set_entity_id("42");
        let mut iv = ::layout_rust_proto::LiteralValue::new();
        iv.set_int_value(99);
        op_ent.entity_properties_mut().insert("score", iv);
        let mut bv = ::layout_rust_proto::LiteralValue::new();
        bv.set_bool_value(true);
        op_ent.entity_properties_mut().insert("verified", bv);
        let mut dv = ::layout_rust_proto::LiteralValue::new();
        dv.set_double_value(4.5);
        op_ent.entity_properties_mut().insert("rating", dv);
        delta.operations_mut().push(op_ent);

        // 2. session_path with int value
        let mut op_sess = proto::StatePatchOperation::new();
        op_sess.set_op(proto::PatchOpType::PatchOpReplace);
        op_sess.set_session_path("/auth_token");
        let mut sv = ::layout_rust_proto::LiteralValue::new();
        sv.set_string_value("tok_123");
        op_sess.set_value(sv);
        delta.operations_mut().push(op_sess);

        // 3. storage_path with raw_value_json fallback
        let mut op_store = proto::StatePatchOperation::new();
        op_store.set_op(proto::PatchOpType::PatchOpReplace);
        op_store.set_storage_path("/prefs");
        op_store.set_raw_value_json(b"{\"theme\":\"dark\"}");
        delta.operations_mut().push(op_store);

        arena.apply_state_delta_proto(&delta).expect("Delta apply failed");
        assert_eq!(arena.get_entity_field("user:42", "score"), Some("99".to_string()));
        assert_eq!(arena.get_entity_field("user:42", "verified"), Some("true".to_string()));
        assert_eq!(arena.get_entity_field("user:42", "rating"), Some("4.5".to_string()));
        assert_eq!(arena.get_entity_field("session", "auth_token"), Some("tok_123".to_string()));
        assert_eq!(
            arena.get_entity_field("storage", "prefs"),
            Some("{\"theme\":\"dark\"}".to_string())
        );
    }

    // =========================================================================
    // Descriptor seqlock
    //
    // The host reader (`EntityDescriptor.kt` on Android, the Swift mirror on
    // iOS) is correct only if four things hold on the writer side. Each has
    // its own test below, because each fails differently and silently:
    // a slot left odd wedges the reader into always retrying, a counter that
    // does not move lets a torn read pass validation, and a counter that
    // resets lets a *stale* read pass validation.
    // =========================================================================

    /// Offsets are a cross-language contract; a silent change corrupts hosts.
    #[test]
    fn test_descriptor_abi_layout_is_frozen() {
        assert_eq!(std::mem::size_of::<CEntityDescriptor>(), 32);
        let d = CEntityDescriptor::default();
        let base = &d as *const CEntityDescriptor as usize;
        let offset_of = |field: usize| field - base;
        assert_eq!(offset_of(&d.key_hash as *const u64 as usize), 0);
        assert_eq!(offset_of(&d.version as *const u32 as usize), 8);
        assert_eq!(offset_of(&d.flags as *const u32 as usize), 12);
        assert_eq!(offset_of(&d.field_count as *const u32 as usize), 16);
        assert_eq!(offset_of(&d.seq as *const u32 as usize), 20);
        assert_eq!(offset_of(&d.updated_at_ms as *const u64 as usize), 24);
    }

    /// The zero-allocated slab spans the full maximum capacity and reads as
    /// empty descriptors everywhere, so growth never has to move it.
    #[test]
    fn test_descriptor_slab_is_zeroed_at_max_capacity() {
        let arena = EntityArena::new();
        assert_eq!(arena.descriptors.len(), MAX_SLAB_CAPACITY);
        assert!(arena.descriptors.iter().all(|d| d.key_hash == 0
            && d.version == 0
            && d.flags == 0
            && d.field_count == 0
            && d.seq == 0
            && d.updated_at_ms == 0));
    }

    /// Every slot must be left with an even counter once a write completes,
    /// otherwise a reader spins out its retry budget and reports "unavailable"
    /// forever.
    #[test]
    fn test_descriptor_seq_is_even_at_rest() {
        let mut arena = EntityArena::new();
        for slot in 0..arena.get_slab_capacity() {
            assert_eq!(arena.descriptors[slot].seq % 2, 0, "fresh slot {slot} is odd");
        }

        for i in 0..64 {
            arena.set_entity_field(&format!("item:{i}"), "idx", &i.to_string());
        }
        arena.set_entity_proto("media:101", vec![0x01, 0x02]);
        arena.delete_entity("item:7");

        for slot in 0..arena.get_slab_capacity() {
            assert_eq!(arena.descriptors[slot].seq % 2, 0, "slot {slot} left mid-write");
        }
    }

    /// A reader compares two samples of `seq` for equality, so the counter may
    /// never go backwards -- that would let a later read look identical to an
    /// earlier one.
    #[test]
    fn test_descriptor_seq_is_monotonically_non_decreasing() {
        let mut arena = EntityArena::new();
        let cap = arena.get_slab_capacity();
        for i in 0..32 {
            arena.set_entity_field(&format!("item:{i}"), "idx", &i.to_string());
        }

        let mut previous: Vec<u32> = (0..cap).map(|s| arena.descriptors[s].seq).collect();
        for round in 0..8 {
            for i in 0..32 {
                arena.set_entity_field(&format!("item:{i}"), "round", &round.to_string());
            }
            arena.delete_entity("item:3");
            arena.set_entity_proto("media:101", vec![round as u8]);

            for slot in 0..cap {
                let now = arena.descriptors[slot].seq;
                assert!(
                    now >= previous[slot],
                    "slot {slot} went backwards: {} -> {now}",
                    previous[slot]
                );
                previous[slot] = now;
            }
        }
    }

    /// The counter has to actually move, or the protocol degenerates into the
    /// unsynchronized read it was meant to replace.
    #[test]
    fn test_descriptor_seq_changes_across_an_update() {
        let mut arena = EntityArena::new();
        arena.set_entity_field("media:101", "title", "before");
        let slot = *arena.key_to_descriptor_idx.get("media:101").expect("descriptor slot missing");
        let before = arena.descriptors[slot].seq;

        arena.set_entity_field("media:101", "title", "after");
        let after = arena.descriptors[slot].seq;

        assert_ne!(before, after, "payload changed but seq did not");
        // One complete transaction: odd, then even again.
        assert_eq!(after, before + 2);
        assert_eq!(after % 2, 0);

        // A no-op-looking rewrite still counts as a write, because the reader
        // cannot tell that the bytes happened to be identical.
        arena.set_entity_field("media:101", "title", "after");
        assert_eq!(arena.descriptors[slot].seq, after + 2);
    }

    /// `reinit_slab` clears the payload but must carry the counters forward:
    /// a reader holding a pre-reinit sample has to see a difference.
    #[test]
    fn test_reinit_slab_does_not_reset_seq() {
        let mut arena = EntityArena::new();
        arena.reinit_slab(256);
        for i in 0..16 {
            arena.set_entity_field(&format!("item:{i}"), "idx", &i.to_string());
        }

        let cap = arena.get_slab_capacity();
        let before: Vec<u32> = (0..cap).map(|s| arena.descriptors[s].seq).collect();
        let touched = before.iter().filter(|&&s| s > 0).count();
        assert!(touched > 0, "fixture never wrote a descriptor");

        arena.reinit_slab(256);

        for slot in 0..cap {
            let now = arena.descriptors[slot].seq;
            assert!(
                now > before[slot],
                "slot {slot} not bumped by reinit: {} -> {now}",
                before[slot]
            );
            assert_eq!(now % 2, 0, "slot {slot} left mid-write by reinit");
        }

        // The payload really was rebuilt, so the bump is not a no-op write.
        for i in 0..16 {
            let key = format!("item:{i}");
            let slot = *arena.key_to_descriptor_idx.get(&key).expect("missing slot");
            assert_eq!(arena.descriptors[slot].key_hash, fnv1a_hash_64(&key));
        }
    }

    /// Growing the slab must not resurrect stale counters either.
    #[test]
    fn test_reinit_slab_to_larger_capacity_keeps_seq_monotonic() {
        let mut arena = EntityArena::new();
        arena.reinit_slab(256);
        arena.set_entity_field("media:101", "title", "v1");
        let before: Vec<u32> = (0..256).map(|s| arena.descriptors[s].seq).collect();

        arena.reinit_slab(1024);

        for slot in 0..256 {
            assert!(arena.descriptors[slot].seq > before[slot]);
        }
        for slot in 0..1024 {
            assert_eq!(arena.descriptors[slot].seq % 2, 0);
        }
    }
    /// Deleting a probed-away entity must not flag whoever owns its home slot.
    ///
    /// `delete_entity` used to index the slab at `hash % slab_capacity`, which
    /// only names the right descriptor when the home slot happened to be free.
    /// A small slab makes a collision certain, so this finds a key that was
    /// probed away from its home slot, deletes it, and checks both halves of
    /// the old bug: that the victim at the home slot is untouched, and that the
    /// key actually deleted is the one now flagged.
    #[test]
    fn test_delete_entity_uses_probed_slot_not_home_slot() {
        let mut arena = EntityArena::new();
        arena.reinit_slab(MIN_SLAB_CAPACITY);
        let cap = arena.get_slab_capacity();

        // Half-fill the slab. Collisions are effectively certain at this load
        // factor, while staying under the 0.75 load factor at which the slab
        // would be compacted or grown -- which moves every descriptor and
        // would muddy the assertion below.
        let occupancy = cap / 2;
        for i in 0..occupancy {
            arena.set_entity_field(&format!("item:{}", i), "idx", &i.to_string());
        }

        // Find a key whose assigned slot is not its home slot, and the key that
        // owns the home slot it was displaced from.
        let mut displaced = None;
        for i in 0..occupancy {
            let key = format!("item:{}", i);
            let hash = fnv1a_hash_64(&key);
            let home = (hash as usize) % cap;
            let Some(&slot) = arena.key_to_descriptor_idx.get(&key) else {
                continue;
            };
            if slot != home {
                displaced = Some((key, hash, slot, home));
                break;
            }
        }
        let Some((key, hash, slot, home)) = displaced else {
            // Nothing probed, so this configuration cannot exercise the bug.
            return;
        };

        let home_hash_before = arena.descriptors[home].key_hash;
        let home_flags_before = arena.descriptors[home].flags;
        assert_ne!(
            home_hash_before, hash,
            "home slot should belong to a different key for this to be a collision"
        );

        arena.delete_entity(&key);

        assert_eq!(
            arena.descriptors[home].key_hash, home_hash_before,
            "delete must not touch the unrelated entity occupying the home slot"
        );
        assert_eq!(
            arena.descriptors[home].flags, home_flags_before,
            "delete flagged the wrong descriptor: the home slot's entity is still live"
        );
        assert_eq!(
            arena.descriptors[slot].flags & DESCRIPTOR_FLAG_DELETED,
            DESCRIPTOR_FLAG_DELETED,
            "the deleted key's own descriptor was never flagged"
        );
    }

    /// Checks every slab invariant the hosts and the arena rely on:
    ///
    /// * each indexed key's slot carries its own hash, is live, and holds the record's version and
    ///   field count;
    /// * replaying the probe from the key's home slot finds that same slot;
    /// * the live/tombstone counters match the slab, and the index covers every live slot;
    /// * no two slots carry the same `key_hash`.
    fn assert_slab_consistent(arena: &EntityArena) {
        let cap = arena.get_slab_capacity();
        for (key, &slot) in &arena.key_to_descriptor_idx {
            let hash = fnv1a_hash_64(key);
            let desc = arena.descriptors[slot];
            assert!(slot < cap, "{key}: slot {slot} outside capacity {cap}");
            assert_eq!(desc.key_hash, hash, "{key}: slot {slot} holds another key's descriptor");
            assert_eq!(desc.flags & DESCRIPTOR_FLAG_DELETED, 0, "{key}: live key tombstoned");
            let record = arena.records.get(key).expect("indexed key has no record");
            assert_eq!(desc.version, record.version as u32, "{key}: stale version");
            assert_eq!(desc.field_count, record.field_count() as u32, "{key}: stale field_count");
            assert_eq!(arena.probe_live_slot(hash), Some(slot), "{key}: unreachable by probe");
        }
        let mut live = 0;
        let mut tombstones = 0;
        let mut seen = HashSet::new();
        for slot in 0..cap {
            let desc = arena.descriptors[slot];
            if desc.key_hash == 0 {
                continue;
            }
            assert!(seen.insert(desc.key_hash), "two slots carry hash {:#x}", desc.key_hash);
            if desc.flags & DESCRIPTOR_FLAG_DELETED != 0 {
                tombstones += 1;
            } else {
                live += 1;
            }
        }
        assert_eq!(live, arena.slab_live, "live counter drifted");
        assert_eq!(tombstones, arena.slab_tombstones, "tombstone counter drifted");
        assert_eq!(
            live,
            arena.key_to_descriptor_idx.len(),
            "a live slot is missing from the index"
        );
        assert!(live + tombstones < cap || cap == MAX_SLAB_CAPACITY, "no empty slot left");
    }

    /// 20 generations of 1,000 fresh keys, fully deleted in between. Before
    /// tombstones were reusable, every fresh key consumed a slot for good: the
    /// slab filled in four generations, probes degenerated into full scans,
    /// and new keys overwrote live descriptors.
    #[test]
    fn descriptor_slab_churn_reuses_tombstones_and_never_overwrites() {
        let mut arena = EntityArena::new();
        arena.reinit_slab(4096);
        let cap = arena.get_slab_capacity();
        for generation in 0..20 {
            arena.max_probe_len = 0;
            for i in 0..1000 {
                let key = format!("row:g{generation}_{i}");
                arena.set_entity_field(&key, "title", "x");
                arena.set_entity_field(&key, "subtitle", &i.to_string());
            }
            assert_eq!(arena.key_to_descriptor_idx.len(), 1000, "generation {generation}");
            assert_slab_consistent(&arena);
            // Load never exceeds 0.75, where linear probing stays short.
            assert!(
                arena.max_probe_len <= 128,
                "generation {generation}: probe of {} slots",
                arena.max_probe_len
            );
            for i in 0..1000 {
                assert!(arena.delete_entity(&format!("row:g{generation}_{i}")).is_some());
            }
            assert_eq!(arena.slab_live, 0);
            assert_slab_consistent(&arena);
        }
        // 1,000 live keys never justify growing a 4,096-slot slab: tombstones
        // were compacted instead.
        assert_eq!(arena.get_slab_capacity(), cap);
        assert_eq!(arena.descriptor_overflow_count(), 0);
    }

    /// A slab full at the 65,536 maximum skips new descriptors instead of
    /// overwriting live ones, and takes them back once room frees up.
    #[test]
    fn full_slab_at_max_capacity_never_overwrites() {
        let mut arena = EntityArena::new();
        arena.reinit_slab(MAX_SLAB_CAPACITY);
        let extra = 50;
        for i in 0..MAX_SLAB_CAPACITY + extra {
            arena.set_entity_field(&format!("row:{i}"), "idx", "v");
        }
        assert_eq!(arena.get_slab_capacity(), MAX_SLAB_CAPACITY);
        assert_eq!(arena.slab_live, MAX_SLAB_CAPACITY);
        assert_eq!(arena.descriptor_overflow_count(), extra as u64);
        assert_eq!(arena.entity_count(), MAX_SLAB_CAPACITY + extra, "records outlive descriptors");
        assert_slab_consistent(&arena);

        // A key without a descriptor gets one after a delete frees a slot.
        let skipped = (0..MAX_SLAB_CAPACITY + extra)
            .map(|i| format!("row:{i}"))
            .find(|k| !arena.key_to_descriptor_idx.contains_key(k))
            .expect("some key was skipped");
        let victim = arena.key_to_descriptor_idx.keys().next().cloned().expect("a live key");
        arena.delete_entity(&victim);
        arena.set_entity_field(&skipped, "idx", "w");
        assert!(arena.key_to_descriptor_idx.contains_key(&skipped));
        assert_slab_consistent(&arena);
    }

    /// Re-inserting a deleted key revives its own tombstone, so hosts never
    /// see a stale tombstone and a live slot for the same key.
    #[test]
    fn delete_then_reinsert_revives_the_same_slot() {
        let mut arena = EntityArena::new();
        arena.reinit_slab(MIN_SLAB_CAPACITY);
        for i in 0..64 {
            arena.set_entity_field(&format!("item:{i}"), "idx", "v");
        }
        let key = "item:17";
        let slot = arena.key_to_descriptor_idx[key];
        let seq_before = arena.descriptors[slot].seq;

        arena.delete_entity(key);
        assert_eq!(arena.descriptors[slot].key_hash, fnv1a_hash_64(key), "tombstone keeps hash");
        assert_eq!(
            arena.descriptors[slot].flags & DESCRIPTOR_FLAG_DELETED,
            DESCRIPTOR_FLAG_DELETED
        );
        assert_eq!(arena.slab_tombstones, 1);
        assert_slab_consistent(&arena);

        arena.set_entity_field(key, "idx", "again");
        assert_eq!(arena.key_to_descriptor_idx[key], slot);
        assert_eq!(arena.descriptors[slot].flags & DESCRIPTOR_FLAG_DELETED, 0);
        assert_eq!(
            arena.descriptors[slot].version,
            arena.get_entity(key).expect("recreated").version as u32,
            "the revived slot carries the recreated record's version"
        );
        assert!(arena.descriptors[slot].seq > seq_before);
        assert_eq!(arena.slab_tombstones, 0);
        assert_slab_consistent(&arena);
    }

    /// A different key may take over a tombstone; its hash replaces the old
    /// one, so a host that cached the slot sees a different `key_hash`.
    #[test]
    fn tombstone_reused_by_another_key_changes_key_hash_and_seq() {
        let mut arena = EntityArena::new();
        arena.reinit_slab(MIN_SLAB_CAPACITY);
        arena.set_entity_field("item:old", "idx", "v");
        let slot = arena.key_to_descriptor_idx["item:old"];
        arena.delete_entity("item:old");
        let seq_after_delete = arena.descriptors[slot].seq;

        // Find a key whose probe path crosses the tombstone before an empty slot:
        // with a single occupied slot, that is a key whose home slot is `slot`.
        let cap = arena.get_slab_capacity();
        let other = (0..100_000)
            .map(|i| format!("item:{i}"))
            .find(|k| (fnv1a_hash_64(k) as usize) % cap == slot)
            .expect("a key homed at the tombstone");
        arena.set_entity_field(&other, "idx", "v");
        assert_eq!(arena.key_to_descriptor_idx[&other], slot);
        assert_eq!(arena.descriptors[slot].key_hash, fnv1a_hash_64(&other));
        assert!(arena.descriptors[slot].seq > seq_after_delete);
        assert_slab_consistent(&arena);
    }

    /// Growth and compaction keep every live entry findable, and both bump
    /// the generation hosts watch. Evictions tombstone their descriptors.
    #[test]
    fn slab_growth_and_compaction_bump_generation_and_keep_entries() {
        let mut arena = EntityArena::new();
        arena.reinit_slab(MIN_SLAB_CAPACITY);
        let ptr = arena.get_descriptor_buffer_ptr();

        // Growth: past half of 256 live, the slab doubles.
        let g0 = arena.get_slab_generation();
        for i in 0..200 {
            arena.set_entity_field(&format!("item:{i}"), "idx", &i.to_string());
        }
        assert!(arena.get_slab_capacity() > MIN_SLAB_CAPACITY, "slab did not grow");
        assert_ne!(arena.get_slab_generation(), g0, "growth must bump the generation");
        assert_eq!(arena.get_descriptor_buffer_ptr(), ptr, "growth must not move the buffer");
        assert_eq!(
            arena.get_descriptor_buffer_len(),
            (arena.get_slab_capacity() * std::mem::size_of::<CEntityDescriptor>()) as u64
        );
        assert_eq!(arena.key_to_descriptor_idx.len(), 200);
        assert_slab_consistent(&arena);

        // Compaction: delete most entries, then churn fresh keys until the
        // tombstones push the load past 0.75 and are rehashed away in place.
        let cap = arena.get_slab_capacity();
        for i in 20..200 {
            arena.delete_entity(&format!("item:{i}"));
        }
        let g1 = arena.get_slab_generation();
        let mut fresh = 0;
        while arena.get_slab_generation() == g1 {
            let key = format!("fresh:{fresh}");
            arena.set_entity_field(&key, "idx", "v");
            arena.delete_entity(&key);
            fresh += 1;
            assert!(fresh < 10 * cap, "tombstones were never compacted");
        }
        assert_eq!(arena.get_slab_capacity(), cap, "compaction must not grow the slab");
        assert!(arena.slab_tombstones <= 1);
        for i in 0..20 {
            assert!(arena.key_to_descriptor_idx.contains_key(&format!("item:{i}")));
        }
        assert_slab_consistent(&arena);

        // Eviction: the evicted entities' descriptors become tombstones.
        arena.evict_unpinned_entities();
        assert_eq!(arena.slab_live, 0);
        assert!(arena.slab_tombstones >= 20);
        assert_slab_consistent(&arena);
    }

    /// Ingest must spell a double the way every other producer spells it.
    ///
    /// Each row is a value where at least one of the four producers used to
    /// disagree. They are asserted twice over: once against the literal
    /// expected text, so the table itself is reviewable, and once against
    /// `js_number_to_string`, so the two cannot drift apart again without a
    /// failure. `1e21` is the row that mattered: on the Kotlin path
    /// `1e21 % 1.0 == 0.0` is true and `Double.toLong()` saturates, so it
    /// produced `9223372036854775807` -- a wrong value, not a wrong format.
    #[test]
    fn ingested_doubles_use_the_canonical_javascript_spelling() {
        let cases: &[(f64, &str)] = &[
            (3.0, "3"),
            (-0.0, "0"),
            (0.5, "0.5"),
            (1e21, "1e+21"),
            (1e16, "10000000000000000"),
            (1e-7, "1e-7"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "Infinity"),
            (0.1 + 0.2, "0.30000000000000004"),
        ];
        for (value, expected) in cases {
            let mut lv = ::layout_rust_proto::LiteralValue::new();
            lv.set_double_value(*value);
            let ingested = literal_value_to_string(&lv.as_view());
            assert_eq!(
                ingested, *expected,
                "ingest formatted {value:?} as {ingested:?}, not {expected:?}"
            );
            assert_eq!(
                ingested,
                crate::ast_evaluator::js_number_to_string(*value),
                "ingest and the canonical formatter disagree on {value:?}"
            );
        }
    }

    #[test]
    fn grpc_frame_round_trips_and_rejects_malformed_bodies() {
        let frame = encode_grpc_frame(b"hello").expect("frames");
        assert_eq!(frame, [0, 0, 0, 0, 5, b'h', b'e', b'l', b'l', b'o']);
        let decoded = decode_grpc_response_body(&frame).expect("decodes");
        assert_eq!(decoded.message.as_deref(), Some(&b"hello"[..]));
        assert_eq!(decoded.status, None);

        // An empty message is still a message; an empty body carries none.
        let empty =
            decode_grpc_response_body(&encode_grpc_frame(b"").expect("frames")).expect("decodes");
        assert_eq!(empty.message.as_deref(), Some(&b""[..]));
        assert_eq!(decode_grpc_response_body(b"").expect("decodes"), GrpcResponseBody::default());

        assert!(decode_grpc_response_body(&[0, 0, 0]).is_err(), "truncated header");
        assert!(decode_grpc_response_body(&[0, 0, 0, 0, 4, 1, 2]).is_err(), "truncated payload");
        assert!(decode_grpc_response_body(&[1, 0, 0, 0, 1, 7]).is_err(), "compressed");
        let mut two = frame.clone();
        two.extend_from_slice(&frame);
        assert!(decode_grpc_response_body(&two).is_err(), "two messages in a unary response");
        let mut after = grpc_web_trailer("grpc-status: 0\r\n");
        after.extend_from_slice(&frame);
        assert!(decode_grpc_response_body(&after).is_err(), "data after the trailers");
    }

    /// A gRPC-Web trailer frame carrying `lines`.
    fn grpc_web_trailer(lines: &str) -> Vec<u8> {
        let mut out = vec![0x80];
        out.extend_from_slice(&u32::try_from(lines.len()).expect("small").to_be_bytes());
        out.extend_from_slice(lines.as_bytes());
        out
    }

    #[test]
    fn grpc_web_trailers_carry_status_and_percent_decoded_message() {
        let mut body = encode_grpc_frame(b"m").expect("frames");
        body.extend(grpc_web_trailer("grpc-status: 0\r\ngrpc-message: \r\n"));
        let ok = decode_grpc_response_body(&body).expect("decodes");
        assert_eq!(ok.message.as_deref(), Some(&b"m"[..]));
        assert_eq!(ok.status, Some(0));
        assert_eq!(ok.status_message, "");

        let err = decode_grpc_response_body(&grpc_web_trailer(
            "Grpc-Status: 7\r\ngrpc-message: caf%C3%A9 100%25 %zz\r\n",
        ))
        .expect("decodes");
        assert_eq!(err.message, None);
        assert_eq!(err.status, Some(7));
        assert_eq!(err.status_message, "café 100% %zz");

        assert!(decode_grpc_response_body(&grpc_web_trailer("grpc-status: nope\r\n")).is_err());
    }

    #[test]
    fn prepare_server_action_request_honors_the_form_encoding() {
        use crate::{aether_prepare_server_action_request_with_encoding, StateChange};

        let params = vec![
            StateChange { key: "q".to_string(), value: "a b&c/é".to_string() },
            StateChange { key: "n".to_string(), value: "1".to_string() },
        ];
        let prepare = |enc: proto::FormEncType| {
            aether_prepare_server_action_request_with_encoding(
                i32::from(proto::ActionTransport::HttpJson),
                i32::from(enc),
                "/api/save".to_string(),
                String::new(),
                params.clone(),
            )
        };

        let json = prepare(proto::FormEncType::Json).expect("JSON");
        assert_eq!(json.content_type, SERVER_ACTION_JSON_REQUEST_CONTENT_TYPE);
        assert_eq!(json.body, r#"{"n":"1","q":"a b&c/é"}"#.as_bytes());
        assert_eq!(prepare(proto::FormEncType::Unspecified).unwrap().body, json.body);

        let urlencoded = prepare(proto::FormEncType::UrlEncoded).expect("urlencoded");
        assert_eq!(urlencoded.content_type, "application/x-www-form-urlencoded; charset=utf-8");
        assert_eq!(urlencoded.body, b"n=1&q=a+b%26c%2F%C3%A9");
        assert_eq!(urlencoded.accept, "application/json");

        let multipart = prepare(proto::FormEncType::Multipart).expect("multipart");
        let boundary = crate::MULTIPART_FORM_BOUNDARY;
        assert_eq!(multipart.content_type, format!("multipart/form-data; boundary={boundary}"));
        assert_eq!(
            String::from_utf8(multipart.body).unwrap(),
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"n\"\r\n\r\n1\r\n\
                 --{boundary}\r\nContent-Disposition: form-data; name=\"q\"\r\n\r\na b&c/é\r\n\
                 --{boundary}--\r\n"
            )
        );

        let text = prepare(proto::FormEncType::TextPlain).expect("text/plain");
        assert_eq!(text.content_type, "text/plain; charset=utf-8");
        assert_eq!(text.body, "n=1\r\nq=a b&c/é\r\n".as_bytes());

        assert!(aether_prepare_server_action_request_with_encoding(
            1,
            99,
            String::new(),
            String::new(),
            vec![]
        )
        .is_err());
        // gRPC always sends its `FormData`, whatever the form's encoding.
        let grpc = aether_prepare_server_action_request_with_encoding(
            i32::from(proto::ActionTransport::Grpc),
            i32::from(proto::FormEncType::UrlEncoded),
            "/api/save".to_string(),
            String::new(),
            params.clone(),
        )
        .expect("gRPC");
        assert_eq!(grpc.content_type, GRPC_CONTENT_TYPE);
    }

    #[test]
    fn prepare_server_action_request_per_transport() {
        use crate::{aether_prepare_server_action_request, StateChange};

        let params = vec![
            StateChange { key: "b".to_string(), value: "2".to_string() },
            StateChange { key: "a".to_string(), value: "1".to_string() },
        ];
        let prepare = |transport: proto::ActionTransport| {
            aether_prepare_server_action_request(
                i32::from(transport),
                "/api/save".to_string(),
                "r1".to_string(),
                params.clone(),
            )
        };

        // Unset and HTTP_JSON: a sorted JSON object, JSON back.
        for transport in [proto::ActionTransport::Unspecified, proto::ActionTransport::HttpJson] {
            let req = prepare(transport).expect("prepare JSON request");
            assert_eq!(req.content_type, SERVER_ACTION_JSON_REQUEST_CONTENT_TYPE);
            assert_eq!(req.accept, "application/json");
            assert_eq!(req.body, br#"{"a":"1","b":"2"}"#);
        }

        // gRPC: one framed `FormData` with the action and rollback ID.
        let req = prepare(proto::ActionTransport::Grpc).expect("prepare gRPC request");
        assert_eq!(req.content_type, GRPC_CONTENT_TYPE);
        assert_eq!(req.accept, GRPC_CONTENT_TYPE);
        let message =
            decode_grpc_response_body(&req.body).expect("one frame").message.expect("a message");
        let form = proto::FormData::parse(&message).expect("a FormData");
        assert_eq!(form.action().to_str().unwrap(), "/api/save");
        assert_eq!(form.rollback_id().to_str().unwrap(), "r1");
        assert_eq!(form.fields().get("a").unwrap().string_value().to_str().unwrap(), "1");
        assert_eq!(form.fields().get("b").unwrap().string_value().to_str().unwrap(), "2");

        // An unknown transport is an error, not a silent JSON fallback.
        assert!(aether_prepare_server_action_request(
            99,
            String::new(),
            String::new(),
            params.clone()
        )
        .is_err());
    }

    fn grpc_body(response: &proto::ActionResponse) -> Vec<u8> {
        encode_grpc_frame(&response.serialize().expect("serializes")).expect("frames")
    }

    fn action_response(state_delta_json: &str) -> proto::ActionResponse {
        let mut response = proto::ActionResponse::new();
        response.set_state_delta(json_response_state_delta(state_delta_json).expect("valid JSON"));
        response
    }

    fn apply_grpc(
        store: &crate::StateStore,
        content_type: &str,
        body: Vec<u8>,
        grpc_status: Option<&str>,
        grpc_message: Option<&str>,
    ) -> Result<crate::ActionResponseOutcome, crate::AetherError> {
        store.apply_grpc_action_response(
            Some(content_type.to_string()),
            body,
            grpc_status.map(str::to_string),
            grpc_message.map(str::to_string),
            None,
            None,
            true,
        )
    }

    #[test]
    fn grpc_action_response_lands_what_the_json_body_lands() {
        // The JSON body shapes a server-action endpoint answers, as the typed
        // `ActionResponse.state_delta` a gRPC endpoint answers instead.
        for body in [
            r#"{"name":"Ada","count":3,"ratio":0.5,"ok":true,"gone":null,"tags":["a","b"],"user":{"id":7},
                "whole":2.0,"big":1e21,"neg":-3,"tenth":0.1}"#,
            r#"{"state_delta":{"saved":true},"echo":"ignored"}"#,
            r#"{"stateDelta":{"saved":"yes"}}"#,
            r#"{"state_delta":{"operations":[
                {"op":"replace","path":"/state.status","value":"done"},
                {"state_path":"count","value":2},
                {"op":"add","path":"/items","value":"x"}
            ]}}"#,
            r#"[{"op":"replace","path":"/a","value":1}]"#,
        ] {
            let expected = json_response_state_updates(body).expect("valid JSON");
            assert!(!expected.is_empty(), "{body}");

            let json_store = crate::StateStore::new();
            json_store
                .apply_server_action_response(
                    Some("application/json".to_string()),
                    body.as_bytes().to_vec(),
                    None,
                    None,
                    true,
                )
                .expect("applies JSON");

            let grpc_store = crate::StateStore::new();
            let outcome = apply_grpc(
                &grpc_store,
                GRPC_CONTENT_TYPE,
                grpc_body(&action_response(body)),
                Some("0"),
                None,
            )
            .expect("applies gRPC");
            assert_eq!(outcome.grpc_status, GRPC_STATUS_OK, "{body}");
            assert_eq!(outcome.applied_keys as usize, expected.len(), "{body}");

            for (key, value) in &expected {
                assert_eq!(
                    grpc_store.get_state(key.clone()),
                    json_store.get_state(key.clone()),
                    "{body}: {key}"
                );
                assert_eq!(
                    grpc_store.get_state(key.clone()).as_ref(),
                    Some(value),
                    "{body}: {key}"
                );
            }
        }
    }

    #[test]
    fn grpc_action_response_result_goes_to_the_target_and_entities_apply() {
        let store = crate::StateStore::new();
        let mut response = action_response(r#"{"saved":true}"#);
        response.set_entities(json_response_state_delta(r#"{"post.title":"Hi"}"#).expect("valid"));
        let mut result = proto::LiteralValue::new();
        result.set_string_value("TRANSLATED");
        response.set_result(result);

        let outcome = store
            .apply_grpc_action_response(
                Some("application/grpc".to_string()),
                grpc_body(&response),
                Some("0".to_string()),
                None,
                Some("translated".to_string()),
                Some("card_text".to_string()),
                true,
            )
            .expect("applies");
        assert_eq!(outcome.grpc_status, GRPC_STATUS_OK);
        assert_eq!(outcome.result_text, "TRANSLATED");
        assert_eq!(outcome.applied_keys, 4);
        assert_eq!(store.get_state("translated".to_string()).as_deref(), Some("TRANSLATED"));
        let binding = outcome.effective_target_binding.expect("binding written");
        assert_eq!(store.get_state(binding).as_deref(), Some("TRANSLATED"));
        assert_eq!(store.get_state("saved".to_string()).as_deref(), Some("true"));
        assert_eq!(store.get_state("post.title".to_string()).as_deref(), Some("Hi"));

        // A structured result is stored as JSON text, like a JSON body would be.
        let store = crate::StateStore::new();
        let mut response = proto::ActionResponse::new();
        response.set_result(json_value_to_literal_value(&serde_json::json!({"id": 7})));
        let outcome = store
            .apply_action_response(
                response.serialize().expect("serializes"),
                Some("out".to_string()),
                None,
                true,
            )
            .expect("applies");
        assert_eq!(outcome.result_text, r#"{"id":7}"#);
        assert_eq!(store.get_state("out".to_string()).as_deref(), Some(r#"{"id":7}"#));
    }

    #[test]
    fn grpc_action_response_status_decides_whether_anything_applies() {
        let store = crate::StateStore::new();
        let body = grpc_body(&action_response(r#"{"x":"1"}"#));

        // A non-OK status in the headers: nothing applied, the status returned.
        let outcome =
            apply_grpc(&store, GRPC_CONTENT_TYPE, body.clone(), Some("5"), Some("not%20found"))
                .expect("a gRPC response");
        assert_eq!((outcome.grpc_status, outcome.grpc_message.as_str()), (5, "not found"));
        assert_eq!(outcome.applied_keys, 0);
        assert_eq!(store.get_state("x".to_string()), None);

        // A gRPC-Web trailers-only error.
        let outcome = apply_grpc(
            &store,
            "application/grpc-web+proto",
            grpc_web_trailer("grpc-status: 16\r\ngrpc-message: sign in\r\n"),
            None,
            None,
        )
        .expect("a gRPC response");
        assert_eq!((outcome.grpc_status, outcome.grpc_message.as_str()), (16, "sign in"));

        // A non-OK status without a message gets a generic one.
        let outcome = apply_grpc(&store, GRPC_CONTENT_TYPE, body.clone(), Some("3"), None)
            .expect("a gRPC response");
        assert_eq!((outcome.grpc_status, outcome.grpc_message.as_str()), (3, "gRPC error 3"));

        // No status anywhere is UNKNOWN; OK with no message is INTERNAL.
        let outcome = apply_grpc(&store, GRPC_CONTENT_TYPE, body.clone(), None, None)
            .expect("a gRPC response");
        assert_eq!(outcome.grpc_status, GRPC_STATUS_UNKNOWN);
        let outcome = apply_grpc(&store, GRPC_CONTENT_TYPE, Vec::new(), Some("0"), None)
            .expect("a gRPC response");
        assert_eq!(outcome.grpc_status, GRPC_STATUS_INTERNAL);
        assert_eq!(store.get_state("x".to_string()), None);

        // OK in a gRPC-Web trailer frame applies the message.
        let mut web = body.clone();
        web.extend(grpc_web_trailer("grpc-status: 0\r\n"));
        let outcome = apply_grpc(&store, "application/grpc-web", web, None, None).expect("applies");
        assert_eq!(outcome.grpc_status, GRPC_STATUS_OK);
        assert_eq!(store.get_state("x".to_string()).as_deref(), Some("1"));

        // Bodies that are not gRPC at all are errors.
        assert!(apply_grpc(&store, "application/json", body.clone(), Some("0"), None).is_err());
        assert!(
            apply_grpc(&store, "application/grpc-web-text", body.clone(), Some("0"), None).is_err()
        );
        assert!(
            apply_grpc(&store, GRPC_CONTENT_TYPE, vec![1, 0, 0, 0, 1, 0], Some("0"), None).is_err()
        );
        assert!(apply_grpc(&store, GRPC_CONTENT_TYPE, body.clone(), Some("ok"), None).is_err());
        assert!(apply_grpc(
            &store,
            GRPC_CONTENT_TYPE,
            encode_grpc_frame(&[0xFF, 0xFF]).expect("frames"),
            Some("0"),
            None
        )
        .is_err());
    }

    #[test]
    fn http_server_action_envelope_applies_its_delta_and_binds_its_result() {
        let apply = |body: &str, target_key: Option<&str>, target_binding: Option<&str>| {
            let store = crate::StateStore::new();
            let outcome = store
                .apply_server_action_response(
                    Some("application/json".to_string()),
                    body.as_bytes().to_vec(),
                    target_key.map(str::to_string),
                    target_binding.map(str::to_string),
                    true,
                )
                .expect("applies JSON");
            (store, outcome)
        };

        // A target no longer swallows the envelope: the delta applies (as
        // gRPC's `state_delta` does) and the target receives `result`.
        let (store, outcome) = apply(
            r#"{"state_delta":{"saved":true,"out":"from delta"},"result":{"id":7}}"#,
            Some("out"),
            Some("bound"),
        );
        assert_eq!(store.get_state("saved".to_string()).as_deref(), Some("true"));
        assert_eq!(store.get_state("out".to_string()).as_deref(), Some(r#"{"id":7}"#));
        let binding = outcome.effective_target_binding.expect("binding written");
        assert_eq!(store.get_state(binding).as_deref(), Some(r#"{"id":7}"#));
        assert_eq!(outcome.applied_keys, 4);

        // An envelope without `result` binds the whole body.
        let body = r#"{"stateDelta":{"operations":[{"op":"replace","path":"/n","value":2}]}}"#;
        let (store, _) = apply(body, Some("out"), None);
        assert_eq!(store.get_state("n".to_string()).as_deref(), Some("2"));
        assert_eq!(store.get_state("out".to_string()).as_deref(), Some(body));

        // A plain body with a target is only the target's value; without one
        // it merges, and an envelope's `result` is not state.
        let (store, _) = apply(r#"{"name":"Ada","result":1}"#, Some("out"), None);
        assert_eq!(store.get_state("name".to_string()), None);
        assert_eq!(
            store.get_state("out".to_string()).as_deref(),
            Some(r#"{"name":"Ada","result":1}"#)
        );
        let (store, _) = apply(r#"{"state_delta":{"saved":true},"result":"r"}"#, None, None);
        assert_eq!(store.get_state("saved".to_string()).as_deref(), Some("true"));
        assert_eq!(store.get_state("result".to_string()), None);

        // `state_delta` that is not an object or array is no envelope.
        let (store, _) = apply(r#"{"state_delta":"x","result":"r"}"#, Some("out"), None);
        assert_eq!(
            store.get_state("out".to_string()).as_deref(),
            Some(r#"{"state_delta":"x","result":"r"}"#)
        );
    }

    #[test]
    fn http_server_action_response_refuses_binary_bodies() {
        let store = crate::StateStore::new();
        let mut layout = proto::LayoutResponse::new();
        layout.set_state_delta(json_response_state_delta(r#"{"x":"1"}"#).expect("valid"));
        let bytes = layout.serialize().expect("serializes");
        for content_type in [
            "application/x-protobuf",
            "application/octet-stream; x=y",
            "application/grpc+proto",
            "Application/gRPC-Web",
        ] {
            for target_key in [None, Some("raw".to_string())] {
                assert!(
                    store
                        .apply_server_action_response(
                            Some(content_type.to_string()),
                            bytes.clone(),
                            target_key,
                            None,
                            true,
                        )
                        .is_err(),
                    "{content_type}"
                );
            }
        }
        assert_eq!(store.get_state("x".to_string()), None);
        assert_eq!(store.get_state("raw".to_string()), None);
    }

    #[test]
    fn server_action_responses_on_untrusted_routes_stay_in_the_sandbox() {
        use crate::{StateStore, StateWriteSource};

        let body = r#"{"leak":"no","sandbox.allowed":"yes","sys.active_route":"/evil"}"#;
        let json_store = StateStore::new();
        let outcome = json_store
            .apply_server_action_response(
                Some("application/json".to_string()),
                body.as_bytes().to_vec(),
                None,
                None,
                false, // untrusted route
            )
            .expect("apply untrusted JSON response");
        assert_eq!(outcome.applied_keys, 1);

        let store = StateStore::new();
        let outcome = store
            .apply_grpc_action_response(
                Some(GRPC_CONTENT_TYPE.to_string()),
                grpc_body(&action_response(body)),
                Some("0".to_string()),
                None,
                None,
                None,
                false, // untrusted route
            )
            .expect("apply untrusted gRPC response");
        assert_eq!(outcome.applied_keys, 1);
        for s in [&json_store, &store] {
            assert_eq!(s.get_state("leak".to_string()), None);
            assert_eq!(s.get_state("sys.active_route".to_string()), None);
            assert_eq!(s.get_state("sandbox.allowed".to_string()), Some("yes".to_string()));
        }

        // Untrusted LayoutCommand / ServerAction sandboxes storage.* and session.* and records them
        // for eviction.
        assert_eq!(
            store.write_gated_state(
                "storage.token".to_string(),
                "secret".to_string(),
                StateWriteSource::LayoutCommand,
                false,
            ),
            Some("sandbox.storage.token".to_string())
        );
        assert_eq!(
            store.get_state("sandbox.storage.token".to_string()),
            Some("secret".to_string())
        );
        assert_eq!(store.get_sandbox_keys().len(), 2);
        store.purge_sandbox_state();
        assert!(store.get_sandbox_keys().is_empty());
        assert_eq!(store.get_state("sandbox.allowed".to_string()), Some(String::new()));
        assert_eq!(store.get_state("sandbox.storage.token".to_string()), Some(String::new()));
    }

    #[test]
    fn apply_entity_patches_merges_deletes_rolls_back_and_blocks_untrusted() {
        use crate::{EntityBindingSpec, StateStore};

        let store = StateStore::new();
        // Register an entity binding so `entities.product.*` mirrors `product:item_1`.
        let mut id_expr = expr_rust_proto::Expr::new();
        id_expr.const_expr_mut().set_string_value("item_1");
        store.register_entity_binding(EntityBindingSpec {
            state_key: "entities.product".to_string(),
            entity_type: "product".to_string(),
            entity_id_expr: id_expr,
        });

        // Seed initial entity via a merge patch without rollback_id.
        let make_merge_patch = |price: &str, title: Option<&str>, rb: &str| {
            let mut params = proto::PatchEntitiesParams::new();
            let mut patch = proto::EntityPatch::new();
            patch.set_kind(proto::entity_patch::Kind::Merge);
            patch.set_entity_type("product");
            let mut e = expr_rust_proto::Expr::new();
            e.const_expr_mut().set_string_value("item_1");
            patch.set_entity_id_expr(e);
            if !rb.is_empty() {
                patch.set_rollback_id(rb);
            }
            let mut f_price = proto::EntityField::new();
            f_price.set_name("price");
            let mut pe = expr_rust_proto::Expr::new();
            pe.const_expr_mut().set_string_value(price);
            f_price.set_value_expr(pe);
            patch.fields_mut().push(f_price);
            if let Some(t) = title {
                let mut f_title = proto::EntityField::new();
                f_title.set_name("title");
                let mut te = expr_rust_proto::Expr::new();
                te.const_expr_mut().set_string_value(t);
                f_title.set_value_expr(te);
                patch.fields_mut().push(f_title);
            }
            params.patches_mut().push(patch);
            params.serialize().unwrap()
        };

        let applied =
            store.apply_entity_patches(make_merge_patch("$79.99", Some("Coffee Maker"), ""), true);
        assert_eq!(applied, 1);
        assert_eq!(
            store.get_state("entities.product.price".to_string()).as_deref(),
            Some("$79.99")
        );
        assert_eq!(
            store.get_state("entities.product.title".to_string()).as_deref(),
            Some("Coffee Maker")
        );

        // Untrusted routes must not mutate the global EntityArena.
        let untrusted = store.apply_entity_patches(make_merge_patch("$0.01", None, ""), false);
        assert_eq!(untrusted, 0);
        assert_eq!(
            store.get_state("entities.product.price".to_string()).as_deref(),
            Some("$79.99")
        );

        // Optimistic merge with rollback_id "rb_1", then rollback restores "$79.99" and keeps
        // title.
        assert_eq!(store.apply_entity_patches(make_merge_patch("$999.00", None, "rb_1"), true), 1);
        assert_eq!(
            store.get_state("entities.product.price".to_string()).as_deref(),
            Some("$999.00")
        );
        assert_eq!(
            store.get_state("entities.product.title".to_string()).as_deref(),
            Some("Coffee Maker")
        );
        assert!(store.rollback_entity_mutation("rb_1".to_string()));
        assert_eq!(
            store.get_state("entities.product.price".to_string()).as_deref(),
            Some("$79.99")
        );

        // Optimistic delete with rollback_id "rb_del", then rollback restores the record.
        let mut del_params = proto::PatchEntitiesParams::new();
        let mut del_patch = proto::EntityPatch::new();
        del_patch.set_kind(proto::entity_patch::Kind::Delete);
        del_patch.set_entity_type("product");
        let mut de = expr_rust_proto::Expr::new();
        de.const_expr_mut().set_string_value("item_1");
        del_patch.set_entity_id_expr(de);
        del_patch.set_rollback_id("rb_del");
        del_params.patches_mut().push(del_patch);
        assert_eq!(store.apply_entity_patches(del_params.serialize().unwrap(), true), 1);
        assert!(store.rollback_entity_mutation("rb_del".to_string()));
        assert_eq!(
            store.get_state("entities.product.price".to_string()).as_deref(),
            Some("$79.99")
        );

        // Two separate dispatches sharing rollback_id "rb_2" merge into one frame; rolling back
        // restores the state from before the *first* one, and the frame is consumed exactly once.
        assert_eq!(store.apply_entity_patches(make_merge_patch("$1.00", None, "rb_2"), true), 1);
        assert_eq!(store.apply_entity_patches(make_merge_patch("$2.00", None, "rb_2"), true), 1);
        assert_eq!(store.get_state("entities.product.price".to_string()).as_deref(), Some("$2.00"));
        assert!(store.rollback_entity_mutation("rb_2".to_string()));
        assert_eq!(
            store.get_state("entities.product.price".to_string()).as_deref(),
            Some("$79.99")
        );
        assert!(!store.rollback_entity_mutation("rb_2".to_string()));
    }

    #[test]
    fn rollback_stack_merges_frames_keeping_earliest_snapshot() {
        let mut stack = RollbackStack::new();
        let rec = |v: &str| {
            let mut r = EntityRecord::new("product".to_string(), "item_1".to_string());
            r.fields.insert("price".to_string(), v.to_string());
            r
        };
        stack.push_frame(
            "rb".to_string(),
            vec![RollbackEntry::EntityPrevious {
                key: "product:item_1".into(),
                previous: Some(rec("a")),
            }],
        );
        stack.push_frame(
            "rb".to_string(),
            vec![
                RollbackEntry::EntityPrevious {
                    key: "product:item_1".into(),
                    previous: Some(rec("b")),
                },
                RollbackEntry::EntityPrevious { key: "product:item_2".into(), previous: None },
            ],
        );
        let frame = stack.pop_frame("rb").expect("frame");
        assert_eq!(frame.entries.len(), 2);
        match &frame.entries[0] {
            RollbackEntry::EntityPrevious { previous: Some(p), .. } => {
                assert_eq!(p.fields.get("price").map(String::as_str), Some("a"));
            }
            other => panic!("unexpected entry {other:?}"),
        }
        assert!(stack.pop_frame("rb").is_none());
    }

    /// The offline queue renames a frame to one unique to the queued request (§6a): the
    /// compiled id is free for the next dispatch, the renamed frame keeps its place, and the
    /// depth bound never evicts it.
    #[test]
    fn rollback_stack_renames_and_retains_queued_frames() {
        let mut stack = RollbackStack::new();
        let entry = |k: &str| RollbackEntry::StatePrevious { key: k.to_string(), previous: None };
        stack.push_frame("save".to_string(), vec![entry("a")]);
        assert!(stack.rename_frame("save", "save#1"));
        assert!(!stack.rename_frame("save", "save#2"), "no frame left under the old id");
        stack.push_frame("save".to_string(), vec![entry("b")]);
        assert!(!stack.rename_frame("save", "save#1"), "never onto an existing frame");
        assert!(!stack.rename_frame("save", ""));
        assert_eq!(stack.order, vec!["save#1".to_string(), "save".to_string()]);

        // Far more frames than the bound: ordinary ones are evicted, the queued one stays.
        for i in 0..(crate::constants::MAX_ENTITY_ROLLBACK_FRAMES * 2) {
            stack.push_frame(format!("tap{i}"), vec![entry("c")]);
        }
        assert!(stack.frames.contains_key("save#1"));
        assert!(!stack.frames.contains_key("save"));
        // Ordinary frames keep their 16 slots; the queued frame is on top of them.
        assert_eq!(stack.len(), crate::constants::MAX_ENTITY_ROLLBACK_FRAMES + 1);

        let frame = stack.pop_frame("save#1").expect("queued frame");
        assert_eq!(frame.rollback_id, "save#1");
        assert!(stack.retained.is_empty());
    }

    #[test]
    fn state_store_rename_entity_mutation_settles_only_the_renamed_frame() {
        let store = crate::state_store::StateStore::new();
        assert!(!store.rename_entity_mutation("missing".into(), "missing#1".into()));
        assert!(!store.rename_entity_mutation(String::new(), "x".into()));
        {
            let mut arena = GLOBAL_ENTITY_ARENA.write().unwrap_or_else(|e| e.into_inner());
            arena.rollback_stack.push_frame("offline_rename_test".to_string(), Vec::new());
        }
        assert!(store
            .rename_entity_mutation("offline_rename_test".into(), "offline_rename_test#q".into()));
        assert!(!store.commit_entity_mutation("offline_rename_test".into()));
        assert!(store.commit_entity_mutation("offline_rename_test#q".into()));
    }

    #[test]
    fn merge_entity_patch_and_delete_bump_mutation_epoch() {
        use crate::ast_evaluator::EvaluatedValue;
        let mut arena = EntityArena::new();
        let e0 = arena.mutation_epoch();
        let fields = |v: &str| {
            let mut m = HashMap::new();
            m.insert("price".to_string(), EvaluatedValue::String(v.to_string()));
            m
        };
        assert!(arena.merge_entity_patch("product", "item_1", fields("a"), &[]));
        let e1 = arena.mutation_epoch();
        assert_ne!(e0, e1, "creating merge must bump mutation_epoch");
        assert!(!arena.merge_entity_patch("product", "item_1", fields("a"), &[]));
        assert_eq!(arena.mutation_epoch(), e1, "no-op merge must not bump mutation_epoch");
        assert!(arena.merge_entity_patch("product", "item_1", fields("b"), &[]));
        let e2 = arena.mutation_epoch();
        assert_ne!(e1, e2, "changing merge must bump mutation_epoch");
        assert!(arena.delete_entity(&EntityArena::format_key("product", "item_1")).is_some());
        assert_ne!(arena.mutation_epoch(), e2, "delete must bump mutation_epoch");
    }

    fn string_fields(
        pairs: &[(&str, &str)],
    ) -> HashMap<String, crate::ast_evaluator::EvaluatedValue> {
        pairs
            .iter()
            .map(|(k, v)| {
                (k.to_string(), crate::ast_evaluator::EvaluatedValue::String(v.to_string()))
            })
            .collect()
    }

    /// A pending optimistic edit of `key` the way `PatchEntities` records one:
    /// the snapshot first, then the merge.
    fn optimistic_edit(arena: &mut EntityArena, rollback_id: &str, pairs: &[(&str, &str)]) {
        let key = EntityArena::format_key("product", "item_1");
        let previous = arena.get_entity(&key).cloned();
        arena.push_rollback_entries(
            rollback_id.to_string(),
            vec![RollbackEntry::EntityPrevious { key, previous }],
        );
        arena.merge_entity_patch("product", "item_1", string_fields(pairs), &[]);
    }

    fn field(arena: &EntityArena, name: &str) -> Option<String> {
        arena.get_entity_field(&EntityArena::format_key("product", "item_1"), name)
    }

    #[test]
    fn server_writes_rebase_under_pending_optimistic_edits() {
        let mut arena = EntityArena::new();
        arena.set_entity_typed(
            "product",
            "item_1",
            string_fields(&[("price", "$79.99"), ("status", "In Stock"), ("title", "Coffee")]),
        );
        optimistic_edit(&mut arena, "rb_price", &[("price", "$89.99")]);

        // A refetch lands while the edit is in flight: the edited field keeps the
        // pending value, every other field takes the server's.
        arena.set_entity_typed(
            "product",
            "item_1",
            string_fields(&[("price", "$79.99"), ("status", "Low Stock"), ("title", "Coffee v2")]),
        );
        assert_eq!(field(&arena, "price").as_deref(), Some("$89.99"));
        assert_eq!(field(&arena, "status").as_deref(), Some("Low Stock"));
        assert_eq!(field(&arena, "title").as_deref(), Some("Coffee v2"));

        // A rollback restores the server's current data, not the pre-edit snapshot.
        assert!(arena.rollback_mutation("rb_price"));
        assert_eq!(field(&arena, "price").as_deref(), Some("$79.99"));
        assert_eq!(field(&arena, "status").as_deref(), Some("Low Stock"));
        assert_eq!(field(&arena, "title").as_deref(), Some("Coffee v2"));

        // Committed, the edit is plain data again: the next server write replaces it.
        optimistic_edit(&mut arena, "rb_commit", &[("price", "$99.99")]);
        assert!(arena.commit_mutation("rb_commit"));
        arena.set_entity_typed("product", "item_1", string_fields(&[("price", "$79.99")]));
        assert_eq!(field(&arena, "price").as_deref(), Some("$79.99"));
    }

    #[test]
    fn a_server_write_rebases_a_pending_edit_that_created_the_record() {
        let mut arena = EntityArena::new();
        optimistic_edit(&mut arena, "rb_new", &[("price", "$5.00")]);
        arena.set_entity_typed(
            "product",
            "item_1",
            string_fields(&[("price", "$6.00"), ("title", "From server")]),
        );
        assert_eq!(field(&arena, "price").as_deref(), Some("$5.00"));
        assert_eq!(field(&arena, "title").as_deref(), Some("From server"));
        // The record exists on the server now, so a rollback keeps it.
        assert!(arena.rollback_mutation("rb_new"));
        assert_eq!(field(&arena, "price").as_deref(), Some("$6.00"));
        assert_eq!(field(&arena, "title").as_deref(), Some("From server"));
    }

    #[test]
    fn an_optimistic_delta_is_not_rebased_as_server_data() {
        let mut arena = EntityArena::new();
        arena.set_entity_typed("product", "item_1", string_fields(&[("price", "$79.99")]));
        let mut op = proto::StatePatchOperation::new();
        op.set_op(proto::PatchOpType::PatchOpReplace);
        op.set_entity_type("product");
        op.set_entity_id("item_1");
        op.entity_properties_mut()
            .insert("price", json_value_to_literal_value(&serde_json::json!("$1.00")));
        let mut delta = proto::StateDelta::new();
        delta.operations_mut().push(op);
        arena.apply_optimistic_mutation("rb_delta", &delta).expect("applies");
        assert_eq!(field(&arena, "price").as_deref(), Some("$1.00"));
        assert!(arena.rollback_mutation("rb_delta"));
        assert_eq!(field(&arena, "price").as_deref(), Some("$79.99"));
    }

    /// Micro-benchmark of descriptor churn: 20 generations of 1,000 fresh keys,
    /// fully deleted between generations, at a 4,096-slot slab. Prints the
    /// elapsed time so a before/after comparison can be read off the test log;
    /// it asserts nothing about time, which would be flaky.
    #[test]
    fn descriptor_slab_churn_timing() {
        let mut arena = EntityArena::new();
        arena.reinit_slab(4096);
        let start = std::time::Instant::now();
        for generation in 0..20 {
            for i in 0..1000 {
                let key = format!("row:g{generation}_{i}");
                arena.set_entity_field(&key, "title", "x");
                arena.set_entity_field(&key, "subtitle", "y");
            }
            for i in 0..1000 {
                arena.delete_entity(&format!("row:g{generation}_{i}"));
            }
        }
        eprintln!("descriptor_slab_churn_timing: 20 x 1000 keys took {:?}", start.elapsed());
    }

    #[test]
    fn small_set_ids_inline_and_spill_transitions() {
        let mut s = SmallSetIds::default();
        assert!(s.is_empty());
        assert!(!s.remove(SetId(0)));

        assert!(s.insert(SetId(10)));
        assert!(!s.insert(SetId(10)));
        assert_eq!(s, SmallSetIds::One(SetId(10)));

        assert!(s.insert(SetId(20)));
        assert!(!s.insert(SetId(20)));
        assert_eq!(s, SmallSetIds::Two(SetId(10), SetId(20)));

        assert!(s.insert(SetId(30)));
        assert!(!s.insert(SetId(30)));
        assert!(matches!(s, SmallSetIds::Many(_)));

        let mut collected = Vec::new();
        s.for_each(|id| collected.push(id.0));
        assert_eq!(collected, vec![10, 20, 30]);

        assert!(s.remove(SetId(20)));
        assert_eq!(s, SmallSetIds::Two(SetId(10), SetId(30)));

        assert!(s.remove(SetId(10)));
        assert_eq!(s, SmallSetIds::One(SetId(30)));

        assert!(s.remove(SetId(30)));
        assert!(s.is_empty());
    }

    #[test]
    fn patch_set_replace_in_place_preserves_multi_set_membership_and_cleans_up_evicted() {
        let mut arena = EntityArena::new();
        arena.patch_set_replace("set:a", vec!["row:1".to_string(), "row:2".to_string()]);
        arena.patch_set_replace("set:b", vec!["row:2".to_string(), "row:3".to_string()]);

        assert_eq!(arena.sets_containing("row:1"), vec!["set:a".to_string()]);
        let mut r2 = arena.sets_containing("row:2");
        r2.sort();
        assert_eq!(r2, vec!["set:a".to_string(), "set:b".to_string()]);

        // Reorder set:a -> membership unchanged
        arena.patch_set_replace("set:a", vec!["row:2".to_string(), "row:1".to_string()]);
        assert_eq!(arena.sets_containing("row:1"), vec!["set:a".to_string()]);

        // Replace set:a with [row:3, row:4] -> row:1 is removed from entity_to_sets, row:2 stays in
        // set:b
        arena.patch_set_replace("set:a", vec!["row:3".to_string(), "row:4".to_string()]);
        assert!(arena.sets_containing_ids("row:1").is_none());
        assert_eq!(arena.sets_containing("row:2"), vec!["set:b".to_string()]);
        let mut r3 = arena.sets_containing("row:3");
        r3.sort();
        assert_eq!(r3, vec!["set:a".to_string(), "set:b".to_string()]);
        assert_eq!(arena.sets_containing("row:4"), vec!["set:a".to_string()]);

        // Repeated 1,000-element reorders must not over-reserve or grow entity_to_sets capacity.
        let mut rows: Vec<String> = (0..1000).map(|i| format!("row:{i}")).collect();
        arena.patch_set_replace("set:rows", rows.clone());
        let cap_after_init = arena.entity_to_sets.capacity();
        rows.reverse();
        arena.patch_set_replace("set:rows", rows);
        assert_eq!(arena.entity_to_sets.capacity(), cap_after_init);
    }

    #[test]
    fn push_message_state_ops_parses_and_coalesces_append_text_fifo() {
        let body = r#"{
            "state_delta": [
                {"op": "append_text", "path": "/state.reply", "value": "Hello"},
                {"op": "patch_op_append_text", "state_path": "/reply", "value": " "},
                {"op": "append_text", "path": "/reply", "value": ""},
                {"op": "append_text", "path": "/reply", "value": "world!"},
                {"op": "append_text", "entity_id": "e1", "path": "/reply", "value": "skip"},
                {"op": "replace", "path": "/code", "value": "4"},
                {"op": "append_text", "path": "/code", "value": "2"},
                {"op": "append_text", "path": "/reset", "value": "stale"},
                {"op": "replace", "path": "/reset", "value": "fresh"}
            ]
        }"#;
        let ops = push_message_state_ops(body).expect("valid push payload");
        let coalesced = coalesce_push_state_ops(ops);
        assert_eq!(
            coalesced,
            vec![
                PushStateOp::AppendText("reply".to_string(), "Hello world!".to_string()),
                PushStateOp::ReplaceText("code".to_string(), "42".to_string()),
                PushStateOp::Replace("reset".to_string(), "fresh".to_string()),
            ]
        );
        // Existing `push_message_state_updates` stays replace-only for backwards compatibility.
        let legacy = push_message_state_updates(body).expect("valid push payload");
        assert_eq!(
            legacy,
            vec![("code".to_string(), "4".to_string()), ("reset".to_string(), "fresh".to_string()),]
        );
    }
}
