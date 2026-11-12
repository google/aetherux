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

//! Tests for `proto_schema` and `proto_wire`, and for wire-backed entities and
//! state ops built on them.
//!
//! The schema registry is process-global, so every test registers messages
//! under its own `test.<name>.` prefix.

use super::*;
use crate::entity_arena::EntityArena;
use crate::layout_rust_proto as proto;
use protobuf::{Parse as _, Serialize as _};

type V = EvaluatedValue;

// --- Hand encoders, independent of the codec under test. ---

fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn tag(out: &mut Vec<u8>, number: u32, wire_type: u8) {
    varint(out, (u64::from(number) << 3) | u64::from(wire_type));
}

fn f_varint(out: &mut Vec<u8>, number: u32, v: u64) {
    tag(out, number, WIRE_VARINT);
    varint(out, v);
}

fn f_len(out: &mut Vec<u8>, number: u32, payload: &[u8]) {
    tag(out, number, WIRE_LEN);
    varint(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

fn f_fixed32(out: &mut Vec<u8>, number: u32, v: u32) {
    tag(out, number, WIRE_FIXED32);
    out.extend_from_slice(&v.to_le_bytes());
}

fn f_fixed64(out: &mut Vec<u8>, number: u32, v: u64) {
    tag(out, number, WIRE_FIXED64);
    out.extend_from_slice(&v.to_le_bytes());
}

// --- Schema builders. ---

fn spec(name: &str, number: u32, kind: proto::ProtoWireKind) -> proto::ProtoFieldSpec {
    let mut s = proto::ProtoFieldSpec::new();
    s.set_name(name);
    s.set_field_number(number);
    s.set_kind(kind);
    s
}

fn msg_spec(name: &str, number: u32, message_type: &str) -> proto::ProtoFieldSpec {
    let mut s = spec(name, number, proto::ProtoWireKind::Message);
    s.set_message_type(message_type);
    s
}

fn message(full_name: &str, fields: Vec<proto::ProtoFieldSpec>) -> proto::ProtoMessageSchema {
    let mut m = proto::ProtoMessageSchema::new();
    m.set_full_name(full_name);
    for f in fields {
        m.fields_mut().push(f);
    }
    m
}

fn register(messages: Vec<proto::ProtoMessageSchema>) {
    let mut table = proto::ProtoSchemaTable::new();
    let count = messages.len();
    for m in messages {
        table.messages_mut().push(m);
    }
    assert_eq!(proto_schema::register_table(table.as_view()), count);
}

fn schema(full_name: &str) -> Arc<MessageSchema> {
    proto_schema::message(full_name).expect("registered")
}

fn obj(entries: &[(&str, V)]) -> HashMap<String, V> {
    entries.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

fn s(v: &str) -> V {
    V::String(v.to_string())
}

fn n(v: f64) -> V {
    V::Number(v)
}

/// `test.<p>.Avatar {url = 1; w = 2}` and `test.<p>.Video {title = 1; views =
/// 2 (int64); owner = 3 (Avatar); tags = 4 (repeated string); scores = 5
/// (repeated packed int32); live = 6 (bool, presence); counts = 7 (map<int64,
/// int32>)}`.
fn register_video(p: &str) -> (String, String) {
    let avatar = format!("test.{p}.Avatar");
    let video = format!("test.{p}.Video");
    let mut tags = spec("tags", 4, proto::ProtoWireKind::String);
    tags.set_is_repeated(true);
    let mut scores = spec("scores", 5, proto::ProtoWireKind::Int32);
    scores.set_is_repeated(true);
    scores.set_is_packed(true);
    let mut live = spec("live", 6, proto::ProtoWireKind::Bool);
    live.set_has_presence(true);
    let mut counts = proto::ProtoFieldSpec::new();
    counts.set_name("counts");
    counts.set_field_number(7);
    counts.set_is_map(true);
    counts.set_map_key_kind(proto::ProtoWireKind::Int64);
    counts.set_map_value_kind(proto::ProtoWireKind::Int32);
    let mut views = spec("views", 2, proto::ProtoWireKind::Int64);
    views.set_json_name("viewCount");
    register(vec![
        message(
            &avatar,
            vec![
                spec("url", 1, proto::ProtoWireKind::String),
                spec("w", 2, proto::ProtoWireKind::Int32),
            ],
        ),
        message(
            &video,
            vec![
                spec("title", 1, proto::ProtoWireKind::String),
                views,
                msg_spec("owner", 3, &avatar),
                tags,
                scores,
                live,
                counts,
            ],
        ),
    ]);
    (avatar, video)
}

// --- Schema compilation. ---

#[test]
fn compile_rejects_invalid_messages() {
    let dup = message(
        "test.compile.Dup",
        vec![spec("a", 1, proto::ProtoWireKind::Int32), spec("b", 1, proto::ProtoWireKind::Int32)],
    );
    assert!(MessageSchema::compile(dup.as_view()).is_err());
    let no_kind =
        message("test.compile.NoKind", vec![spec("a", 1, proto::ProtoWireKind::Unspecified)]);
    assert!(MessageSchema::compile(no_kind.as_view()).is_err());
    let no_type = message("test.compile.NoType", vec![spec("a", 1, proto::ProtoWireKind::Message)]);
    assert!(MessageSchema::compile(no_type.as_view()).is_err());
    let zero = message("test.compile.Zero", vec![spec("a", 0, proto::ProtoWireKind::Int32)]);
    assert!(MessageSchema::compile(zero.as_view()).is_err());
    let mut bad_map = proto::ProtoFieldSpec::new();
    bad_map.set_name("m");
    bad_map.set_field_number(1);
    bad_map.set_is_map(true);
    bad_map.set_map_key_kind(proto::ProtoWireKind::Double);
    bad_map.set_map_value_kind(proto::ProtoWireKind::Int32);
    assert!(MessageSchema::compile(message("test.compile.Map", vec![bad_map]).as_view()).is_err());
    assert!(MessageSchema::compile(message("", vec![]).as_view()).is_err());
}

#[test]
fn register_skips_invalid_messages_and_keeps_the_rest() {
    let mut table = proto::ProtoSchemaTable::new();
    table
        .messages_mut()
        .push(message("test.skip.Good", vec![spec("a", 1, proto::ProtoWireKind::Int32)]));
    table
        .messages_mut()
        .push(message("test.skip.Bad", vec![spec("a", 0, proto::ProtoWireKind::Int32)]));
    table.entity_type_messages_mut().insert("test_skip_entity", "test.skip.Good");
    assert_eq!(proto_schema::register_table(table.as_view()), 1);
    assert!(proto_schema::message("test.skip.Good").is_some());
    assert!(proto_schema::message("test.skip.Bad").is_none());
    assert_eq!(
        proto_schema::entity_type_message("test_skip_entity").as_deref(),
        Some("test.skip.Good")
    );
    assert!(proto_schema::load_table_bytes(&table.serialize().unwrap()));
    assert!(!proto_schema::load_table_bytes(&[0xff, 0xff]));
}

#[test]
fn name_lookup_prefers_a_fields_own_name_over_another_fields_json_name() {
    let mut a = spec("a", 1, proto::ProtoWireKind::Int32);
    a.set_json_name("b");
    let b = spec("b", 2, proto::ProtoWireKind::Int32);
    let m = MessageSchema::compile(message("test.names.M", vec![a, b]).as_view()).unwrap();
    assert_eq!(m.field_by_name("b").unwrap().number, 2);
    assert_eq!(m.field_by_name("a").unwrap().number, 1);
}

#[test]
fn register_screen_schemas_registers_and_clears() {
    let mut table = proto::ProtoSchemaTable::new();
    table
        .messages_mut()
        .push(message("test.screen.M", vec![spec("a", 1, proto::ProtoWireKind::Int32)]));
    let mut screen = proto::UIScreen::new();
    screen.set_proto_schemas(table);
    proto_schema::register_screen_schemas(&mut screen);
    assert!(proto_schema::message("test.screen.M").is_some());
    assert!(!screen.has_proto_schemas());
}

// --- Decoding. ---

#[test]
fn decodes_every_scalar_kind() {
    use proto::ProtoWireKind as K;
    register(vec![message(
        "test.scalars.M",
        vec![
            spec("b", 1, K::Bool),
            spec("i32", 2, K::Int32),
            spec("i64", 3, K::Int64),
            spec("u32", 4, K::Uint32),
            spec("u64", 5, K::Uint64),
            spec("s32", 6, K::Sint32),
            spec("s64", 7, K::Sint64),
            spec("f", 8, K::Float),
            spec("d", 9, K::Double),
            spec("fx32", 10, K::Fixed32),
            spec("fx64", 11, K::Fixed64),
            spec("sfx32", 12, K::Sfixed32),
            spec("sfx64", 13, K::Sfixed64),
            spec("str", 14, K::String),
            spec("bytes", 15, K::Bytes),
            spec("e", 16, K::Enum),
        ],
    )]);
    let mut b = Vec::new();
    f_varint(&mut b, 1, 1);
    f_varint(&mut b, 2, (-5i64) as u64); // int32 negatives are sign-extended to 10 bytes.
    f_varint(&mut b, 3, (-7i64) as u64);
    f_varint(&mut b, 4, u64::from(u32::MAX));
    f_varint(&mut b, 5, 1 << 40);
    f_varint(&mut b, 6, 3); // zigzag(-2)
    f_varint(&mut b, 7, 4); // zigzag(2)
    f_fixed32(&mut b, 8, 1.5f32.to_bits());
    f_fixed64(&mut b, 9, (-2.25f64).to_bits());
    f_fixed32(&mut b, 10, 7);
    f_fixed64(&mut b, 11, 9);
    f_fixed32(&mut b, 12, (-3i32) as u32);
    f_fixed64(&mut b, 13, (-4i64) as u64);
    f_len(&mut b, 14, b"h\xffi");
    f_len(&mut b, 15, &[0, 1, 2]);
    f_varint(&mut b, 16, 2);
    let decoded = decode_object(&schema("test.scalars.M"), &b).unwrap();
    assert_eq!(decoded["b"], V::Boolean(true));
    assert_eq!(decoded["i32"], n(-5.0));
    assert_eq!(decoded["i64"], n(-7.0));
    assert_eq!(decoded["u32"], n(f64::from(u32::MAX)));
    assert_eq!(decoded["u64"], n((1u64 << 40) as f64));
    assert_eq!(decoded["s32"], n(-2.0));
    assert_eq!(decoded["s64"], n(2.0));
    assert_eq!(decoded["f"], n(1.5));
    assert_eq!(decoded["d"], n(-2.25));
    assert_eq!(decoded["fx32"], n(7.0));
    assert_eq!(decoded["fx64"], n(9.0));
    assert_eq!(decoded["sfx32"], n(-3.0));
    assert_eq!(decoded["sfx64"], n(-4.0));
    assert_eq!(decoded["str"], s("h\u{fffd}i"));
    assert_eq!(decoded["bytes"], s("AAEC"));
    assert_eq!(decoded["e"], n(2.0));
}

#[test]
fn absent_fields_read_as_generated_getters_do() {
    let (_, video) = register_video("absent");
    let decoded = decode_object(&schema(&video), &[]).unwrap();
    assert_eq!(decoded["title"], s(""));
    assert_eq!(decoded["views"], n(0.0));
    assert!(!decoded.contains_key("owner"), "absent message is unset");
    assert!(!decoded.contains_key("live"), "absent field with presence is unset");
    assert_eq!(decoded["tags"], V::Array(vec![]));
    assert_eq!(decoded["scores"], V::Array(vec![]));
    assert_eq!(decoded["counts"], V::Object(HashMap::new()));
}

#[test]
fn last_occurrence_wins_and_message_occurrences_merge() {
    let (_, video) = register_video("merge");
    let mut owner_a = Vec::new();
    f_len(&mut owner_a, 1, b"a.png");
    f_varint(&mut owner_a, 2, 10);
    let mut owner_b = Vec::new();
    f_varint(&mut owner_b, 2, 20);
    let mut b = Vec::new();
    f_len(&mut b, 1, b"first");
    f_len(&mut b, 3, &owner_a);
    f_len(&mut b, 1, b"second");
    f_len(&mut b, 3, &owner_b);
    let decoded = decode_object(&schema(&video), &b).unwrap();
    assert_eq!(decoded["title"], s("second"));
    assert_eq!(decoded["owner"], V::Object(obj(&[("url", s("a.png")), ("w", n(20.0))])));
}

#[test]
fn repeated_fields_accept_packed_and_unpacked_encodings() {
    let (_, video) = register_video("repeated");
    let mut packed = Vec::new();
    varint(&mut packed, 1);
    varint(&mut packed, (-1i64) as u64);
    let mut b = Vec::new();
    f_len(&mut b, 4, b"x");
    f_len(&mut b, 5, &packed);
    f_varint(&mut b, 5, 3); // unpacked element after a packed run
    f_len(&mut b, 4, b"y");
    let decoded = decode_object(&schema(&video), &b).unwrap();
    assert_eq!(decoded["tags"], V::Array(vec![s("x"), s("y")]));
    assert_eq!(decoded["scores"], V::Array(vec![n(1.0), n(-1.0), n(3.0)]));
}

#[test]
fn repeated_messages_decode_each_occurrence() {
    let item = "test.repmsg.Item".to_string();
    let mut items = msg_spec("items", 1, &item);
    items.set_is_repeated(true);
    register(vec![
        message(&item, vec![spec("v", 1, proto::ProtoWireKind::Int32)]),
        message("test.repmsg.List", vec![items]),
    ]);
    let mut one = Vec::new();
    f_varint(&mut one, 1, 1);
    let mut b = Vec::new();
    f_len(&mut b, 1, &one);
    f_len(&mut b, 1, &[]);
    let decoded = decode_object(&schema("test.repmsg.List"), &b).unwrap();
    assert_eq!(
        decoded["items"],
        V::Array(vec![V::Object(obj(&[("v", n(1.0))])), V::Object(obj(&[("v", n(0.0))]))])
    );
}

#[test]
fn maps_key_by_exact_text_and_default_missing_entry_halves() {
    let (_, video) = register_video("map");
    let big = (1i64 << 60) + 1;
    let mut e1 = Vec::new();
    f_varint(&mut e1, 1, big as u64);
    f_varint(&mut e1, 2, 5);
    let mut e2 = Vec::new();
    f_varint(&mut e2, 2, 9); // no key: reads as key 0
    let mut e3 = Vec::new();
    f_varint(&mut e3, 1, (-3i64) as u64); // no value: reads as 0
    let mut b = Vec::new();
    f_len(&mut b, 7, &e1);
    f_len(&mut b, 7, &e2);
    f_len(&mut b, 7, &e3);
    let decoded = decode_object(&schema(&video), &b).unwrap();
    assert_eq!(
        decoded["counts"],
        V::Object(obj(&[(&big.to_string(), n(5.0)), ("0", n(9.0)), ("-3", n(0.0))]))
    );
}

#[test]
fn map_message_values_and_string_keys() {
    let val = "test.mapmsg.Val".to_string();
    let mut m = proto::ProtoFieldSpec::new();
    m.set_name("m");
    m.set_field_number(1);
    m.set_is_map(true);
    m.set_map_key_kind(proto::ProtoWireKind::String);
    m.set_map_value_kind(proto::ProtoWireKind::Message);
    m.set_message_type(&val);
    register(vec![
        message(&val, vec![spec("x", 1, proto::ProtoWireKind::Int32)]),
        message("test.mapmsg.M", vec![m]),
    ]);
    let mut v = Vec::new();
    f_varint(&mut v, 1, 4);
    let mut e1 = Vec::new();
    f_len(&mut e1, 1, b"k");
    f_len(&mut e1, 2, &v);
    let mut e2 = Vec::new();
    f_len(&mut e2, 1, b"empty");
    let mut b = Vec::new();
    f_len(&mut b, 1, &e1);
    f_len(&mut b, 1, &e2);
    let decoded = decode_object(&schema("test.mapmsg.M"), &b).unwrap();
    assert_eq!(
        decoded["m"],
        V::Object(obj(&[
            ("k", V::Object(obj(&[("x", n(4.0))]))),
            ("empty", V::Object(obj(&[("x", n(0.0))]))),
        ]))
    );
}

#[test]
fn unknown_fields_mismatched_wire_types_and_groups_are_skipped() {
    let (_, video) = register_video("skip");
    let mut b = Vec::new();
    f_varint(&mut b, 99, 1); // unknown field
    f_varint(&mut b, 1, 5); // title is a string: wrong wire type
    tag(&mut b, 50, WIRE_START_GROUP);
    f_varint(&mut b, 1, 1);
    tag(&mut b, 50, WIRE_END_GROUP);
    f_len(&mut b, 1, b"ok");
    let decoded = decode_object(&schema(&video), &b).unwrap();
    assert_eq!(decoded["title"], s("ok"));
    // title, views, tags, scores, counts; unset owner and live are left out.
    assert_eq!(decoded.len(), 5, "only schema fields: {decoded:?}");
}

#[test]
fn malformed_input_is_an_error_not_a_panic() {
    let (_, video) = register_video("malformed");
    let sch = schema(&video);
    let cases: Vec<Vec<u8>> = vec![
        vec![0x0a, 0x05, b'a'], // length past the end
        vec![0x08],             // varint missing
        vec![0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f], // 10th byte > 1
        vec![0x0f],             // wire type 7
        vec![0x00, 0x01],       // field number 0
        vec![0x0c],             // end group without a start
        vec![0x1b, 0x08, 0x01], // group never closed
        vec![0x0d, 0x01, 0x02], // fixed32 truncated
    ];
    for bytes in cases {
        assert!(decode_object(&sch, &bytes).is_err(), "{bytes:?}");
        assert!(decode_field(&sch, &bytes, "title").is_err(), "{bytes:?}");
    }
}

#[test]
fn nesting_past_the_limit_is_rejected() {
    let node = "test.deep.Node".to_string();
    register(vec![message(&node, vec![msg_spec("child", 1, &node)])]);
    let mut bytes = Vec::new();
    for _ in 0..(MAX_DEPTH + 2) {
        let mut outer = Vec::new();
        f_len(&mut outer, 1, &bytes);
        bytes = outer;
    }
    assert_eq!(decode_object(&schema(&node), &bytes), Err(WireError::TooDeep));
}

#[test]
fn decode_field_reads_one_field_by_proto_or_json_name() {
    let (_, video) = register_video("field");
    let mut b = Vec::new();
    f_varint(&mut b, 2, 42);
    f_len(&mut b, 1, b"t");
    let sch = schema(&video);
    assert_eq!(decode_field(&sch, &b, "views").unwrap(), Some(n(42.0)));
    assert_eq!(decode_field(&sch, &b, "viewCount").unwrap(), Some(n(42.0)));
    assert_eq!(decode_field(&sch, &b, "live").unwrap(), None);
    assert_eq!(decode_field(&sch, &b, "tags").unwrap(), Some(V::Array(vec![])));
    assert_eq!(decode_field(&sch, &b, "nope").unwrap(), None);
}

#[test]
fn unregistered_nested_message_reads_as_unset() {
    register(vec![message("test.unreg.M", vec![msg_spec("sub", 1, "test.unreg.Missing")])]);
    let mut b = Vec::new();
    f_len(&mut b, 1, &[0x08, 0x01]);
    let decoded = decode_object(&schema("test.unreg.M"), &b).unwrap();
    assert!(!decoded.contains_key("sub"));
}

// --- Encoding and rewriting. ---

#[test]
fn encode_object_round_trips() {
    let (_, video) = register_video("encode");
    let sch = schema(&video);
    let value = obj(&[
        ("title", s("Hi")),
        ("viewCount", n(-12.0)),
        ("owner", V::Object(obj(&[("url", s("u")), ("w", n(3.0))]))),
        ("tags", V::Array(vec![s("a"), s("b")])),
        ("scores", V::Array(vec![n(1.0), n(-2.0)])),
        ("live", V::Boolean(true)),
        ("counts", V::Object(obj(&[("-9007199254740993", n(1.0)), ("7", n(2.0))]))),
    ]);
    let bytes = encode_object(&sch, &value).unwrap();
    let decoded = decode_object(&sch, &bytes).unwrap();
    assert_eq!(decoded["title"], s("Hi"));
    assert_eq!(decoded["views"], n(-12.0));
    assert_eq!(decoded["owner"], V::Object(obj(&[("url", s("u")), ("w", n(3.0))])));
    assert_eq!(decoded["tags"], V::Array(vec![s("a"), s("b")]));
    assert_eq!(decoded["scores"], V::Array(vec![n(1.0), n(-2.0)]));
    assert_eq!(decoded["live"], V::Boolean(true));
    assert_eq!(
        decoded["counts"],
        V::Object(obj(&[("-9007199254740993", n(1.0)), ("7", n(2.0))])),
        "64-bit map keys round-trip exactly"
    );
    assert!(encode_object(&sch, &obj(&[("counts", V::Object(obj(&[("1.5", n(1.0))])))])).is_err());
}

#[test]
fn encode_rejects_unknown_keys_and_unrepresentable_values() {
    let (_, video) = register_video("reject");
    let sch = schema(&video);
    assert!(matches!(encode_object(&sch, &obj(&[("nope", n(1.0))])), Err(WireError::BadPath(_))));
    for bad in [
        obj(&[("views", n(1.5))]),
        obj(&[("views", n(f64::NAN))]),
        obj(&[("views", n(1e20))]),
        obj(&[("owner", s("x"))]),
        obj(&[("tags", s("x"))]),
        obj(&[("counts", V::Array(vec![]))]),
    ] {
        assert!(matches!(encode_object(&sch, &bad), Err(WireError::BadValue(_))), "{bad:?}");
    }
    register(vec![message(
        "test.reject.Ranges",
        vec![
            spec("u", 1, proto::ProtoWireKind::Uint32),
            spec("i", 2, proto::ProtoWireKind::Int32),
            spec("by", 3, proto::ProtoWireKind::Bytes),
        ],
    )]);
    let ranges = schema("test.reject.Ranges");
    assert!(encode_object(&ranges, &obj(&[("u", n(-1.0))])).is_err());
    assert!(encode_object(&ranges, &obj(&[("i", n(2147483648.0))])).is_err());
    assert!(encode_object(&ranges, &obj(&[("by", s("!!"))])).is_err());
    assert!(
        encode_object(&ranges, &obj(&[("u", n(4294967295.0)), ("i", n(-2147483648.0))])).is_ok()
    );
}

#[test]
fn null_values_encode_as_absent() {
    let (_, video) = register_video("null");
    let sch = schema(&video);
    assert!(encode_object(&sch, &obj(&[("owner", V::Null), ("title", V::Null)]))
        .unwrap()
        .is_empty());
}

#[test]
fn set_path_creates_parents_and_keeps_every_other_byte() {
    let (_, video) = register_video("setpath");
    let sch = schema(&video);
    let mut b = Vec::new();
    f_len(&mut b, 1, b"t");
    f_varint(&mut b, 99, 7); // unknown field must survive
    let out = set_path(&sch, &b, "owner.url", &s("new.png")).unwrap();
    let decoded = decode_object(&sch, &out).unwrap();
    assert_eq!(decoded["title"], s("t"));
    assert_eq!(decoded["owner"], V::Object(obj(&[("url", s("new.png")), ("w", n(0.0))])));
    assert!(out.windows(2).any(|w| w == [0x98, 0x06]), "unknown field 99 kept: {out:?}");

    // Overwrite one nested field; the sibling inside the same message stays.
    let out2 = set_path(&sch, &out, "owner.w", &n(64.0)).unwrap();
    let out3 = set_path(&sch, &out2, "owner.url", &s("again.png")).unwrap();
    let decoded = decode_object(&sch, &out3).unwrap();
    assert_eq!(decoded["owner"], V::Object(obj(&[("url", s("again.png")), ("w", n(64.0))])));

    // Lists are replaced, not appended to; null clears.
    let with_tags = set_path(&sch, &out3, "tags", &V::Array(vec![s("a"), s("b")])).unwrap();
    let replaced = set_path(&sch, &with_tags, "tags", &V::Array(vec![s("c")])).unwrap();
    assert_eq!(decode_object(&sch, &replaced).unwrap()["tags"], V::Array(vec![s("c")]));
    let cleared = set_path(&sch, &replaced, "title", &V::Null).unwrap();
    assert_eq!(decode_object(&sch, &cleared).unwrap()["title"], s(""));
}

#[test]
fn set_path_rejects_bad_paths() {
    let (_, video) = register_video("badpath");
    let sch = schema(&video);
    assert!(matches!(set_path(&sch, &[], "nope", &n(1.0)), Err(WireError::BadPath(_))));
    assert!(matches!(set_path(&sch, &[], "title.x", &n(1.0)), Err(WireError::BadPath(_))));
    assert!(matches!(set_path(&sch, &[], "tags.x", &n(1.0)), Err(WireError::BadPath(_))));
    assert!(matches!(set_path(&sch, &[], "", &n(1.0)), Err(WireError::BadPath(_))));
}

#[test]
fn split_path_keeps_bracketed_extension_names_whole() {
    assert_eq!(split_path("a.[pkg.ext].b"), vec!["a", "[pkg.ext]", "b"]);
    assert_eq!(split_path("a..b."), vec!["a", "b"]);
    assert_eq!(split_path("[unclosed.x"), vec!["[unclosed.x"]);
}

#[test]
fn merge_object_merges_messages_and_replaces_everything_else() {
    let (_, video) = register_video("mergeobj");
    let sch = schema(&video);
    let base = encode_object(
        &sch,
        &obj(&[
            ("title", s("old")),
            ("owner", V::Object(obj(&[("url", s("u")), ("w", n(1.0))]))),
            ("tags", V::Array(vec![s("a")])),
        ]),
    )
    .unwrap();
    let out = merge_object(
        &sch,
        &base,
        &obj(&[
            ("owner", V::Object(obj(&[("w", n(2.0))]))),
            ("tags", V::Array(vec![s("b")])),
            ("viewCount", n(5.0)),
        ]),
    )
    .unwrap();
    let decoded = decode_object(&sch, &out).unwrap();
    assert_eq!(decoded["title"], s("old"));
    assert_eq!(decoded["owner"], V::Object(obj(&[("url", s("u")), ("w", n(2.0))])));
    assert_eq!(decoded["tags"], V::Array(vec![s("b")]));
    assert_eq!(decoded["views"], n(5.0));
    let cleared = merge_object(&sch, &out, &obj(&[("owner", V::Null)])).unwrap();
    assert!(!decode_object(&sch, &cleared).unwrap().contains_key("owner"));
}

// --- Wire-backed entities and state ops. ---

fn entity_op(
    verb: proto::PatchOpType,
    entity_type: &str,
    id: &str,
    proto_type: &str,
    bytes: &[u8],
) -> proto::StatePatchOperation {
    let mut op = proto::StatePatchOperation::new();
    op.set_op(verb);
    op.set_entity_type(entity_type);
    op.set_entity_id(id);
    op.set_entity_proto_type(proto_type);
    op.set_entity_proto(bytes);
    op
}

fn delta(ops: Vec<proto::StatePatchOperation>) -> proto::StateDelta {
    let mut d = proto::StateDelta::new();
    for op in ops {
        d.operations_mut().push(op);
    }
    d
}

#[test]
fn entity_proto_with_a_registered_type_backs_the_record() {
    let (_, video) = register_video("entity");
    let sch = schema(&video);
    let bytes = encode_object(
        &sch,
        &obj(&[
            ("title", s("Hello")),
            ("viewCount", n(7.0)),
            ("owner", V::Object(obj(&[("url", s("a"))]))),
        ]),
    )
    .unwrap();
    let mut arena = EntityArena::new();
    arena
        .apply_state_delta_proto(&delta(vec![entity_op(
            proto::PatchOpType::PatchOpReplace,
            "video",
            "v1",
            &video,
            &bytes,
        )]))
        .unwrap();
    let rec = arena.get_entity("video:v1").unwrap();
    assert!(rec.is_wire_backed());
    assert_eq!(rec.field_value("title"), Some(s("Hello")));
    assert_eq!(rec.field_value("viewCount"), Some(n(7.0)));
    assert_eq!(rec.field_value("live"), None);
    assert_eq!(arena.get_entity_field("video:v1", "views").as_deref(), Some("7"));
    // Counted off the tags before anything decoded the whole message.
    let count = rec.field_count();
    let map = rec.typed_field_map();
    assert_eq!(map["owner"], V::Object(obj(&[("url", s("a")), ("w", n(0.0))])));
    assert_eq!(count, map.len());
    assert_eq!(rec.field_count(), map.len());
    assert_eq!(
        crate::upb_parser::hash_entity_item(rec),
        crate::upb_parser::hash_item(&crate::upb_parser::entity_repeater_item(rec))
    );
    assert_eq!(crate::upb_parser::entity_item_field(rec, "title"), Some(s("Hello")));
}

#[test]
fn entity_type_mapping_resolves_the_message_and_add_merges() {
    let (_, video) = register_video("etmap");
    let mut table = proto::ProtoSchemaTable::new();
    table.entity_type_messages_mut().insert("test_etmap_video", video.as_str());
    proto_schema::register_table(table.as_view());
    let sch = schema(&video);
    let first =
        encode_object(&sch, &obj(&[("title", s("A")), ("tags", V::Array(vec![s("x")]))])).unwrap();
    let patch =
        encode_object(&sch, &obj(&[("viewCount", n(3.0)), ("tags", V::Array(vec![s("y")]))]))
            .unwrap();
    let mut arena = EntityArena::new();
    arena
        .apply_state_delta_proto(&delta(vec![
            entity_op(proto::PatchOpType::PatchOpReplace, "test_etmap_video", "1", "", &first),
            entity_op(proto::PatchOpType::PatchOpAdd, "test_etmap_video", "1", "", &patch),
        ]))
        .unwrap();
    let rec = arena.get_entity("test_etmap_video:1").unwrap();
    assert_eq!(rec.proto_type, video);
    assert_eq!(rec.field_value("title"), Some(s("A")));
    assert_eq!(rec.field_value("views"), Some(n(3.0)));
    // Protobuf merge appends repeated fields.
    assert_eq!(rec.field_value("tags"), Some(V::Array(vec![s("x"), s("y")])));
}

#[test]
fn replace_drops_the_overlay_and_merge_drops_only_the_fields_it_carries() {
    let (_, video) = register_video("overlay");
    let sch = schema(&video);
    let mut arena = EntityArena::new();
    let base = encode_object(&sch, &obj(&[("title", s("server"))])).unwrap();
    let replace = || entity_op(proto::PatchOpType::PatchOpReplace, "v", "1", &video, &base);
    arena.apply_state_delta_proto(&delta(vec![replace()])).unwrap();
    arena.merge_entity_patch("v", "1", obj(&[("title", s("local")), ("views", n(9.0))]), &[]);
    assert_eq!(arena.get_entity("v:1").unwrap().field_value("title"), Some(s("local")));

    let patch = encode_object(&sch, &obj(&[("title", s("merged"))])).unwrap();
    arena
        .apply_state_delta_proto(&delta(vec![entity_op(
            proto::PatchOpType::PatchOpAdd,
            "v",
            "1",
            &video,
            &patch,
        )]))
        .unwrap();
    let rec = arena.get_entity("v:1").unwrap();
    assert_eq!(rec.field_value("title"), Some(s("merged")));
    assert_eq!(rec.field_value("views"), Some(n(9.0)), "overlay field the merge did not carry");

    arena.apply_state_delta_proto(&delta(vec![replace()])).unwrap();
    let rec = arena.get_entity("v:1").unwrap();
    assert_eq!(rec.field_value("title"), Some(s("server")));
    assert_eq!(rec.field_value("views"), Some(n(0.0)), "replace drops the overlay");
}

#[test]
fn encoded_proto_writes_the_overlay_into_the_message() {
    let (_, video) = register_video("encoded");
    let sch = schema(&video);
    let mut b = encode_object(&sch, &obj(&[("title", s("t"))])).unwrap();
    f_varint(&mut b, 99, 1); // unknown field the host must get back
    let mut arena = EntityArena::new();
    arena
        .apply_state_delta_proto(&delta(vec![entity_op(
            proto::PatchOpType::PatchOpReplace,
            "v",
            "1",
            &video,
            &b,
        )]))
        .unwrap();
    arena.merge_entity_patch(
        "v",
        "1",
        obj(&[("viewCount", n(11.0)), ("not_a_field", n(1.0))]),
        &[],
    );
    let out = arena.get_entity("v:1").unwrap().encoded_proto().unwrap();
    let decoded = decode_object(&sch, &out).unwrap();
    assert_eq!(decoded["title"], s("t"));
    assert_eq!(decoded["views"], n(11.0));
    assert!(out.windows(2).any(|w| w == [0x98, 0x06]), "unknown field 99 kept");
}

#[test]
fn removing_a_field_clears_it_in_the_message() {
    let (_, video) = register_video("remove");
    let sch = schema(&video);
    let b = encode_object(&sch, &obj(&[("title", s("t")), ("live", V::Boolean(true))])).unwrap();
    let mut arena = EntityArena::new();
    arena
        .apply_state_delta_proto(&delta(vec![entity_op(
            proto::PatchOpType::PatchOpReplace,
            "v",
            "1",
            &video,
            &b,
        )]))
        .unwrap();
    assert!(arena.merge_entity_patch("v", "1", HashMap::new(), &["live".to_string()]));
    let mut op = proto::StatePatchOperation::new();
    op.set_op(proto::PatchOpType::PatchOpRemove);
    op.set_entity_type("v");
    op.set_entity_id("1");
    op.set_path("/title");
    arena.apply_state_delta_proto(&delta(vec![op])).unwrap();
    let rec = arena.get_entity("v:1").unwrap();
    assert!(rec.is_wire_backed());
    assert_eq!(rec.field_value("live"), None);
    assert_eq!(rec.field_value("title"), Some(s("")));
}

#[test]
fn unregistered_or_malformed_entity_proto_keeps_legacy_behavior() {
    let mut arena = EntityArena::new();
    arena
        .apply_state_delta_proto(&delta(vec![entity_op(
            proto::PatchOpType::PatchOpReplace,
            "v",
            "opaque",
            "",
            &[0x08, 0x01],
        )]))
        .unwrap();
    let rec = arena.get_entity("v:opaque").unwrap();
    assert!(!rec.is_wire_backed());
    assert_eq!(rec.proto_bytes, vec![0x08, 0x01]);

    let (_, video) = register_video("legacy");
    let good = encode_object(&schema(&video), &obj(&[("title", s("ok"))])).unwrap();
    arena
        .apply_state_delta_proto(&delta(vec![
            entity_op(proto::PatchOpType::PatchOpReplace, "v", "2", &video, &good),
            entity_op(proto::PatchOpType::PatchOpReplace, "v", "2", &video, &[0x0a, 0x09]),
        ]))
        .unwrap();
    assert_eq!(arena.get_entity("v:2").unwrap().field_value("title"), Some(s("ok")));
}

#[test]
fn empty_entity_proto_with_a_type_is_an_all_default_message() {
    let (_, video) = register_video("emptymsg");
    let mut arena = EntityArena::new();
    arena
        .apply_state_delta_proto(&delta(vec![entity_op(
            proto::PatchOpType::PatchOpReplace,
            "v",
            "1",
            &video,
            &[],
        )]))
        .unwrap();
    let rec = arena.get_entity("v:1").unwrap();
    assert!(rec.is_wire_backed());
    assert_eq!(rec.field_value("views"), Some(n(0.0)));
}

#[test]
fn rollback_after_a_server_message_restores_the_new_server_state() {
    let (_, video) = register_video("rollback");
    let sch = schema(&video);
    let mut arena = EntityArena::new();
    let v1 = encode_object(&sch, &obj(&[("title", s("s1")), ("viewCount", n(1.0))])).unwrap();
    arena
        .apply_state_delta_proto(&delta(vec![entity_op(
            proto::PatchOpType::PatchOpReplace,
            "v",
            "1",
            &video,
            &v1,
        )]))
        .unwrap();
    let snapshot = arena.get_entity("v:1").cloned();
    arena.rollback_stack.push_frame(
        "edit".to_string(),
        vec![crate::entity_arena::RollbackEntry::EntityPrevious {
            key: "v:1".to_string(),
            previous: snapshot,
        }],
    );
    arena.merge_entity_patch("v", "1", obj(&[("title", s("optimistic"))]), &[]);

    let v2 = encode_object(&sch, &obj(&[("title", s("s2")), ("viewCount", n(2.0))])).unwrap();
    arena
        .apply_state_delta_proto(&delta(vec![entity_op(
            proto::PatchOpType::PatchOpReplace,
            "v",
            "1",
            &video,
            &v2,
        )]))
        .unwrap();
    let live = arena.get_entity("v:1").unwrap();
    assert_eq!(live.field_value("title"), Some(s("optimistic")), "edited field keeps its value");
    assert_eq!(live.field_value("views"), Some(n(2.0)));
    let frame = arena.rollback_stack.pop_frame("edit").unwrap();
    let crate::entity_arena::RollbackEntry::EntityPrevious { previous: Some(prev), .. } =
        &frame.entries[0]
    else {
        panic!("entity snapshot expected");
    };
    assert_eq!(prev.field_value("title"), Some(s("s2")));
    assert_eq!(prev.field_value("views"), Some(n(2.0)));
}

#[test]
fn state_op_entity_proto_decodes_to_an_object() {
    let (_, video) = register_video("stateop");
    let bytes = encode_object(&schema(&video), &obj(&[("title", s("from bytes"))])).unwrap();
    let mut op = proto::StatePatchOperation::new();
    op.set_op(proto::PatchOpType::PatchOpReplace);
    op.set_state_path("store.test_stateop_video");
    op.set_entity_proto_type(&video);
    op.set_entity_proto(&bytes);
    let store = crate::StateStore::new();
    store.apply_state_delta(delta(vec![op]).serialize().unwrap());
    let value = store.get_evaluated_state("store.test_stateop_video").expect("written");
    let V::Object(map) = value.as_ref() else { panic!("object expected: {value:?}") };
    assert_eq!(map["title"], s("from bytes"));
    assert_eq!(map["views"], n(0.0));

    // An explicit `value` still wins over `entity_proto`.
    let mut op = proto::StatePatchOperation::new();
    op.set_op(proto::PatchOpType::PatchOpReplace);
    op.set_state_path("store.test_stateop_video");
    op.set_entity_proto_type(&video);
    op.set_entity_proto(&bytes);
    op.value_mut().set_string_value("explicit");
    let d = delta(vec![op]);
    let reparsed = proto::StateDelta::parse(&d.serialize().unwrap()).unwrap();
    store.apply_state_delta(reparsed.serialize().unwrap());
    assert_eq!(
        store.get_evaluated_state("store.test_stateop_video").as_deref(),
        Some(&s("explicit"))
    );
}

#[test]
fn entity_properties_overlay_a_wire_backed_record_and_new_bytes_refresh_reads() {
    let (_, video) = register_video("propsoverlay");
    let sch = schema(&video);
    let b1 = encode_object(&sch, &obj(&[("title", s("one")), ("viewCount", n(1.0))])).unwrap();
    let mut arena = EntityArena::new();
    arena
        .apply_state_delta_proto(&delta(vec![entity_op(
            proto::PatchOpType::PatchOpReplace,
            "v",
            "1",
            &video,
            &b1,
        )]))
        .unwrap();
    // Decode the whole record so its cache is filled before the bytes change.
    assert_eq!(arena.get_entity("v:1").unwrap().typed_field_map()["title"], s("one"));

    // A later property-only op overlays the message instead of replacing it.
    let mut props = proto::StatePatchOperation::new();
    props.set_op(proto::PatchOpType::PatchOpReplace);
    props.set_entity_type("v");
    props.set_entity_id("1");
    props.entity_properties_mut().insert("title", {
        let mut lit = proto::LiteralValue::new();
        lit.set_string_value("prop");
        lit
    });
    let d = Arc::new(delta(vec![props]));
    arena.apply_state_delta_arc(&d).unwrap();
    let rec = arena.get_entity("v:1").unwrap();
    assert!(rec.is_wire_backed());
    assert_eq!(rec.field_value("title"), Some(s("prop")));
    assert_eq!(rec.field_value("views"), Some(n(1.0)));

    // Raw bytes put through the host API keep the record wire-backed and
    // invalidate the decoded cache.
    let b2 = encode_object(&sch, &obj(&[("viewCount", n(2.0))])).unwrap();
    arena.set_entity_proto("v:1", b2);
    let rec = arena.get_entity("v:1").unwrap();
    assert!(rec.is_wire_backed());
    assert_eq!(rec.typed_field_map()["views"], n(2.0));
}

// --- Typed host-command payloads. ---

#[test]
fn host_payload_gets_the_args_that_name_its_fields() {
    let (_, video) = register_video("hostpayload");
    let sch = schema(&video);
    let mut base = encode_object(&sch, &obj(&[("title", s("authored"))])).unwrap();
    f_varint(&mut base, 99, 1); // unknown field (an extension the schema omits) survives
    let args = vec![
        ("viewCount".to_string(), "42".to_string()),
        ("owner.url".to_string(), "u.png".to_string()),
        ("tags".to_string(), "[\"a\",\"b\"]".to_string()),
        ("live".to_string(), "true".to_string()),
        ("$event".to_string(), "{}".to_string()),
        ("block".to_string(), "x".to_string()),
    ];
    let out = patch_host_payload(&video, &base, &args).expect("patched");
    let decoded = decode_object(&sch, &out).unwrap();
    assert_eq!(decoded["title"], s("authored"));
    assert_eq!(decoded["views"], n(42.0));
    assert_eq!(decoded["owner"], V::Object(obj(&[("url", s("u.png")), ("w", n(0.0))])));
    assert_eq!(decoded["tags"], V::Array(vec![s("a"), s("b")]));
    assert_eq!(decoded["live"], V::Boolean(true));
    assert!(out.windows(2).any(|w| w == [0x98, 0x06]), "unknown field 99 kept");

    // Nothing to write, an unregistered type, or a value that does not fit: as authored.
    assert_eq!(patch_host_payload(&video, &base, &[("block".into(), "x".into())]), None);
    assert_eq!(patch_host_payload("test.hostpayload.Missing", &base, &args), None);
    assert_eq!(patch_host_payload(&video, &base, &[("viewCount".into(), "1.5".into())]), None);
}

#[test]
fn nul_pairs_split_key_value_pairs() {
    assert_eq!(
        crate::nul_pairs("a\0x\0\0skip\0b\0\0"),
        vec![("a".to_string(), "x".to_string()), ("b".to_string(), String::new())]
    );
}
