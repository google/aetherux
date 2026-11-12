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

//! Schema-driven protobuf wire codec: reads and writes domain messages by
//! field name through a [`MessageSchema`], with no runtime descriptors.
//!
//! # Reading
//!
//! [`decode_object`] reads a whole message into an `EvaluatedValue` object and
//! [`decode_field`] reads one field without decoding the rest. The value rules
//! match what a generated getter returns:
//!
//! * A singular field that occurs more than once takes its last occurrence; a singular message
//!   merges all of its occurrences.
//! * An absent singular scalar without presence reads as its default (`0`, `""`, `false`); an
//!   absent field with presence, or an absent message, is left out of the object (and reads as
//!   null).
//! * An absent repeated field is `[]`; an absent map is `{}`.
//! * Repeated numeric fields are accepted packed and unpacked.
//! * Integers become `Number(f64)` (exact up to 2^53), enums their number, `bytes` standard base64,
//!   and invalid UTF-8 in a `string` is replaced.
//! * Map keys are the key's text (`"true"`, `"-3"`, ...), exact for 64-bit integers.
//! * Unknown field numbers, and occurrences whose wire type does not fit the field, are skipped.
//!
//! The reader is bounds-checked, never panics on malformed input (it returns
//! a [`WireError`]), and nests at most [`MAX_DEPTH`] messages deep.
//!
//! # Writing
//!
//! [`encode_object`] encodes an object; [`set_path`] and [`merge_object`]
//! rewrite only the fields they touch, so fields the schema does not know
//! (unknown fields, newer fields) survive a write.

use crate::ast_evaluator::EvaluatedValue;
use crate::proto_schema::{self, FieldSchema, Kind, MessageSchema, Shape};
use std::collections::HashMap;
use std::sync::Arc;

pub const WIRE_VARINT: u8 = 0;
pub const WIRE_FIXED64: u8 = 1;
pub const WIRE_LEN: u8 = 2;
pub const WIRE_START_GROUP: u8 = 3;
pub const WIRE_END_GROUP: u8 = 4;
pub const WIRE_FIXED32: u8 = 5;

/// Deepest message nesting the codec follows (UPB's default limit).
pub const MAX_DEPTH: usize = 64;

/// Why a message could not be read or written.
#[derive(Debug, Clone, PartialEq)]
pub enum WireError {
    /// A value runs past the end of the buffer.
    Truncated,
    /// The bytes are not valid protobuf wire format.
    Malformed(&'static str),
    /// Messages nest deeper than [`MAX_DEPTH`].
    TooDeep,
    /// A field path names no field, or crosses a field that is not a
    /// singular message.
    BadPath(String),
    /// A value cannot be encoded as its field's type.
    BadValue(String),
    /// A nested message type has no registered schema.
    UnknownMessage(String),
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WireError::Truncated => write!(f, "truncated protobuf message"),
            WireError::Malformed(why) => write!(f, "malformed protobuf message: {why}"),
            WireError::TooDeep => write!(f, "protobuf message nests deeper than {MAX_DEPTH}"),
            WireError::BadPath(why) => write!(f, "invalid field path: {why}"),
            WireError::BadValue(why) => write!(f, "invalid field value: {why}"),
            WireError::UnknownMessage(name) => write!(f, "no schema registered for '{name}'"),
        }
    }
}

impl std::error::Error for WireError {}

type Result<T> = std::result::Result<T, WireError>;

/// One field occurrence as it appears on the wire.
#[derive(Debug, Clone, Copy)]
enum Raw<'a> {
    Varint(u64),
    Fixed64(u64),
    Fixed32(u32),
    Len(&'a [u8]),
    /// A (deprecated) group, skipped as a whole.
    Group,
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn varint(&mut self) -> Result<u64> {
        let mut value = 0u64;
        for i in 0..10 {
            let byte = *self.buf.get(self.pos).ok_or(WireError::Truncated)?;
            self.pos += 1;
            if i == 9 && byte > 1 {
                return Err(WireError::Malformed("varint overflows 64 bits"));
            }
            value |= u64::from(byte & 0x7f) << (7 * i);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(WireError::Malformed("varint longer than 10 bytes"))
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(WireError::Truncated)?;
        let bytes = self.buf.get(self.pos..end).ok_or(WireError::Truncated)?;
        self.pos = end;
        Ok(bytes)
    }

    fn tag(&mut self) -> Result<(u32, u8)> {
        let tag = self.varint()?;
        let number = tag >> 3;
        if number == 0 || number > u64::from(proto_schema::MAX_FIELD_NUMBER) {
            return Err(WireError::Malformed("invalid field number"));
        }
        Ok((number as u32, (tag & 7) as u8))
    }

    /// The next field, or `None` at the end of the buffer.
    fn field(&mut self) -> Result<Option<(u32, Raw<'a>)>> {
        if self.pos >= self.buf.len() {
            return Ok(None);
        }
        let (number, wire_type) = self.tag()?;
        let raw = self.value(number, wire_type, 0)?;
        Ok(Some((number, raw)))
    }

    fn value(&mut self, number: u32, wire_type: u8, depth: usize) -> Result<Raw<'a>> {
        Ok(match wire_type {
            WIRE_VARINT => Raw::Varint(self.varint()?),
            WIRE_FIXED64 => {
                let b = self.take(8)?;
                Raw::Fixed64(u64::from_le_bytes(b.try_into().unwrap_or([0; 8])))
            }
            WIRE_LEN => {
                let len = self.varint()?;
                let len = usize::try_from(len).map_err(|_| WireError::Truncated)?;
                Raw::Len(self.take(len)?)
            }
            WIRE_FIXED32 => {
                let b = self.take(4)?;
                Raw::Fixed32(u32::from_le_bytes(b.try_into().unwrap_or([0; 4])))
            }
            WIRE_START_GROUP => {
                self.skip_group(number, depth)?;
                Raw::Group
            }
            WIRE_END_GROUP => return Err(WireError::Malformed("unmatched end-group tag")),
            _ => return Err(WireError::Malformed("invalid wire type")),
        })
    }

    fn skip_group(&mut self, number: u32, depth: usize) -> Result<()> {
        if depth >= MAX_DEPTH {
            return Err(WireError::TooDeep);
        }
        loop {
            if self.pos >= self.buf.len() {
                return Err(WireError::Truncated);
            }
            let (n, wire_type) = self.tag()?;
            if wire_type == WIRE_END_GROUP {
                if n == number {
                    return Ok(());
                }
                return Err(WireError::Malformed("mismatched end-group tag"));
            }
            self.value(n, wire_type, depth + 1)?;
        }
    }
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

#[inline]
fn zigzag32(v: u32) -> i32 {
    ((v >> 1) as i32) ^ -((v & 1) as i32)
}

#[inline]
fn zigzag64(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

/// The value of a scalar occurrence, or `None` when its wire type does not fit
/// `kind` (or `kind` is `Message`).
fn scalar(kind: Kind, raw: Raw<'_>) -> Option<EvaluatedValue> {
    use EvaluatedValue as V;
    Some(match (kind, raw) {
        (Kind::Bool, Raw::Varint(v)) => V::Boolean(v != 0),
        (Kind::Int32 | Kind::Enum, Raw::Varint(v)) => V::Number(f64::from(v as i32)),
        (Kind::Int64, Raw::Varint(v)) => V::Number(v as i64 as f64),
        (Kind::Uint32, Raw::Varint(v)) => V::Number(f64::from(v as u32)),
        (Kind::Uint64, Raw::Varint(v)) => V::Number(v as f64),
        (Kind::Sint32, Raw::Varint(v)) => V::Number(f64::from(zigzag32(v as u32))),
        (Kind::Sint64, Raw::Varint(v)) => V::Number(zigzag64(v) as f64),
        (Kind::Fixed32, Raw::Fixed32(v)) => V::Number(f64::from(v)),
        (Kind::Sfixed32, Raw::Fixed32(v)) => V::Number(f64::from(v as i32)),
        (Kind::Float, Raw::Fixed32(v)) => V::Number(f64::from(f32::from_bits(v))),
        (Kind::Fixed64, Raw::Fixed64(v)) => V::Number(v as f64),
        (Kind::Sfixed64, Raw::Fixed64(v)) => V::Number(v as i64 as f64),
        (Kind::Double, Raw::Fixed64(v)) => V::Number(f64::from_bits(v)),
        (Kind::String, Raw::Len(b)) => V::String(String::from_utf8_lossy(b).into_owned()),
        (Kind::Bytes, Raw::Len(b)) => V::String(crate::entity_arena::base64_encode(b)),
        _ => return None,
    })
}

/// The default a generated getter returns for an absent singular `kind`.
fn default_value(kind: Kind) -> EvaluatedValue {
    match kind {
        Kind::Bool => EvaluatedValue::Boolean(false),
        Kind::String | Kind::Bytes => EvaluatedValue::String(String::new()),
        Kind::Message => EvaluatedValue::Null,
        _ => EvaluatedValue::Number(0.0),
    }
}

/// Appends each value packed into `bytes` to `out`.
fn unpack(kind: Kind, bytes: &[u8], out: &mut Vec<EvaluatedValue>) -> Result<()> {
    let mut r = Reader::new(bytes);
    while r.pos < bytes.len() {
        let raw = r.value(0, kind.wire_type(), 0)?;
        if let Some(v) = scalar(kind, raw) {
            out.push(v);
        }
    }
    Ok(())
}

fn nested_schema(field: &FieldSchema) -> Option<Arc<MessageSchema>> {
    let schema = proto_schema::message(&field.message_type);
    if schema.is_none() {
        aether_warn!(
            "[ProtoWire] No schema for '{}' (field '{}'); reading it as unset",
            field.message_type,
            field.name
        );
    }
    schema
}

/// The message all of `payloads` encode, merged (protobuf merge is
/// concatenation).
fn merged_payload<'a>(payloads: &[&'a [u8]]) -> std::borrow::Cow<'a, [u8]> {
    match payloads {
        [one] => std::borrow::Cow::Borrowed(one),
        many => std::borrow::Cow::Owned(many.concat()),
    }
}

/// The text a map key reads as (exact for 64-bit integers).
fn map_key_text(kind: Kind, raw: Raw<'_>) -> Option<String> {
    Some(match (kind, raw) {
        (Kind::Bool, Raw::Varint(v)) => (v != 0).to_string(),
        (Kind::Int32, Raw::Varint(v)) => (v as i32).to_string(),
        (Kind::Int64, Raw::Varint(v)) => (v as i64).to_string(),
        (Kind::Uint32, Raw::Varint(v)) => (v as u32).to_string(),
        (Kind::Uint64, Raw::Varint(v)) => v.to_string(),
        (Kind::Sint32, Raw::Varint(v)) => zigzag32(v as u32).to_string(),
        (Kind::Sint64, Raw::Varint(v)) => zigzag64(v).to_string(),
        (Kind::Fixed32, Raw::Fixed32(v)) => v.to_string(),
        (Kind::Sfixed32, Raw::Fixed32(v)) => (v as i32).to_string(),
        (Kind::Fixed64, Raw::Fixed64(v)) => v.to_string(),
        (Kind::Sfixed64, Raw::Fixed64(v)) => (v as i64).to_string(),
        (Kind::String, Raw::Len(b)) => String::from_utf8_lossy(b).into_owned(),
        _ => return None,
    })
}

fn decode_map_entry(
    field: &FieldSchema,
    key_kind: Kind,
    value_kind: Kind,
    entry: &[u8],
    depth: usize,
) -> Result<(String, EvaluatedValue)> {
    let mut key: Option<String> = None;
    let mut value_raw: Vec<&[u8]> = Vec::new();
    let mut value: Option<EvaluatedValue> = None;
    let mut r = Reader::new(entry);
    while let Some((number, raw)) = r.field()? {
        match number {
            1 => {
                if let Some(k) = map_key_text(key_kind, raw) {
                    key = Some(k);
                }
            }
            2 if value_kind == Kind::Message => {
                if let Raw::Len(b) = raw {
                    value_raw.push(b);
                }
            }
            2 => {
                if let Some(v) = scalar(value_kind, raw) {
                    value = Some(v);
                }
            }
            _ => {}
        }
    }
    let key = key.unwrap_or_else(|| match key_kind {
        Kind::Bool => "false".to_string(),
        Kind::String => String::new(),
        _ => "0".to_string(),
    });
    let value = if value_kind == Kind::Message {
        // An absent message value reads as the message's default instance.
        match nested_schema(field) {
            Some(schema) => EvaluatedValue::Object(decode_object_at(
                &schema,
                &merged_payload(&value_raw),
                depth + 1,
            )?),
            None => EvaluatedValue::Null,
        }
    } else {
        value.unwrap_or_else(|| default_value(value_kind))
    };
    Ok((key, value))
}

/// The value of `field` given its occurrences, or `None` when it reads as
/// unset (left out of a decoded object).
fn field_value(
    field: &FieldSchema,
    occurrences: &[Raw<'_>],
    depth: usize,
) -> Result<Option<EvaluatedValue>> {
    match &field.shape {
        Shape::Singular if field.kind == Kind::Message => {
            let payloads: Vec<&[u8]> = occurrences
                .iter()
                .filter_map(|raw| if let Raw::Len(b) = raw { Some(*b) } else { None })
                .collect();
            if payloads.is_empty() {
                return Ok(None);
            }
            let Some(schema) = nested_schema(field) else {
                return Ok(None);
            };
            Ok(Some(EvaluatedValue::Object(decode_object_at(
                &schema,
                &merged_payload(&payloads),
                depth + 1,
            )?)))
        }
        Shape::Singular => {
            let last = occurrences.iter().rev().find_map(|raw| scalar(field.kind, *raw));
            Ok(match last {
                Some(v) => Some(v),
                None if field.has_presence => None,
                None => Some(default_value(field.kind)),
            })
        }
        Shape::Repeated => {
            let mut items = Vec::with_capacity(occurrences.len());
            let schema = if field.kind == Kind::Message && !occurrences.is_empty() {
                match nested_schema(field) {
                    Some(s) => Some(s),
                    None => return Ok(Some(EvaluatedValue::Array(Vec::new()))),
                }
            } else {
                None
            };
            for raw in occurrences {
                match (field.kind, raw) {
                    (Kind::Message, Raw::Len(b)) => {
                        if let Some(schema) = schema.as_ref() {
                            items.push(EvaluatedValue::Object(decode_object_at(
                                schema,
                                b,
                                depth + 1,
                            )?));
                        }
                    }
                    (kind, Raw::Len(b)) if kind.is_packable() => unpack(kind, b, &mut items)?,
                    (kind, raw) => {
                        if let Some(v) = scalar(kind, *raw) {
                            items.push(v);
                        }
                    }
                }
            }
            Ok(Some(EvaluatedValue::Array(items)))
        }
        Shape::Map { key, value } => {
            let mut map = HashMap::with_capacity(occurrences.len());
            for raw in occurrences {
                if let Raw::Len(entry) = raw {
                    let (k, v) = decode_map_entry(field, *key, *value, entry, depth)?;
                    map.insert(k, v);
                }
            }
            Ok(Some(EvaluatedValue::Object(map)))
        }
    }
}

fn decode_object_at(
    schema: &MessageSchema,
    bytes: &[u8],
    depth: usize,
) -> Result<HashMap<String, EvaluatedValue>> {
    if depth > MAX_DEPTH {
        return Err(WireError::TooDeep);
    }
    let mut occurrences: Vec<Vec<Raw<'_>>> = vec![Vec::new(); schema.fields.len()];
    let mut r = Reader::new(bytes);
    while let Some((number, raw)) = r.field()? {
        if let Some(idx) = schema.fields.binary_search_by_key(&number, |f| f.number).ok() {
            occurrences[idx].push(raw);
        }
    }
    let mut out = HashMap::with_capacity(schema.fields.len());
    for (field, occ) in schema.fields.iter().zip(&occurrences) {
        if let Some(v) = field_value(field, occ, depth)? {
            out.insert(field.name.clone(), v);
        }
    }
    Ok(out)
}

/// Reads all of `bytes` as `schema`'s message (see the module docs for the
/// value rules).
pub fn decode_object(
    schema: &MessageSchema,
    bytes: &[u8],
) -> Result<HashMap<String, EvaluatedValue>> {
    decode_object_at(schema, bytes, 0)
}

/// Reads field `name` (proto or JSON name) of `schema`'s message in `bytes`
/// without decoding its other fields. `Ok(None)` when the schema has no such
/// field or the field reads as unset.
pub fn decode_field(
    schema: &MessageSchema,
    bytes: &[u8],
    name: &str,
) -> Result<Option<EvaluatedValue>> {
    let Some(field) = schema.field_by_name(name) else {
        return Ok(None);
    };
    let mut occurrences = Vec::new();
    let mut r = Reader::new(bytes);
    while let Some((number, raw)) = r.field()? {
        if number == field.number {
            occurrences.push(raw);
        }
    }
    field_value(field, &occurrences, 0)
}

/// Which of `schema`'s fields occur in `bytes`, by index into `fields`.
fn present_fields(schema: &MessageSchema, bytes: &[u8]) -> Result<Vec<bool>> {
    let mut seen = vec![false; schema.fields.len()];
    let mut r = Reader::new(bytes);
    while let Some((number, _)) = r.field()? {
        if let Ok(idx) = schema.fields.binary_search_by_key(&number, |f| f.number) {
            seen[idx] = true;
        }
    }
    Ok(seen)
}

/// The names (proto names) of `schema`'s fields that occur in `bytes`.
pub fn present_field_names(schema: &MessageSchema, bytes: &[u8]) -> Result<Vec<String>> {
    let seen = present_fields(schema, bytes)?;
    Ok(schema.fields.iter().zip(seen).filter(|(_, s)| *s).map(|(f, _)| f.name.clone()).collect())
}

/// The keys [`decode_object`] returns for `bytes`, found without decoding any
/// value: every field that occurs, every repeated and map field, and every
/// absent singular scalar without presence.
pub fn object_key_names(schema: &MessageSchema, bytes: &[u8]) -> Result<Vec<String>> {
    let seen = present_fields(schema, bytes)?;
    Ok(schema
        .fields
        .iter()
        .zip(seen)
        .filter(|(f, present)| {
            *present
                || match f.shape {
                    Shape::Repeated | Shape::Map { .. } => true,
                    Shape::Singular => f.kind != Kind::Message && !f.has_presence,
                }
        })
        .map(|(f, _)| f.name.clone())
        .collect())
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

#[inline]
fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

#[inline]
fn put_tag(out: &mut Vec<u8>, number: u32, wire_type: u8) {
    put_varint(out, (u64::from(number) << 3) | u64::from(wire_type));
}

fn put_len_delimited(out: &mut Vec<u8>, number: u32, payload: &[u8]) {
    put_tag(out, number, WIRE_LEN);
    put_varint(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

fn bad_value(name: &str, kind: Kind, value: &EvaluatedValue) -> WireError {
    WireError::BadValue(format!("field '{name}' ({kind:?}) cannot hold {value:?}"))
}

fn to_number(name: &str, kind: Kind, value: &EvaluatedValue) -> Result<f64> {
    match value {
        EvaluatedValue::Number(n) => Ok(*n),
        EvaluatedValue::Boolean(b) => Ok(if *b { 1.0 } else { 0.0 }),
        EvaluatedValue::String(s) => {
            s.trim().parse::<f64>().map_err(|_| bad_value(name, kind, value))
        }
        _ => Err(bad_value(name, kind, value)),
    }
}

/// `value` as an integer in `min..=max`: finite and whole.
fn to_integer(name: &str, kind: Kind, value: &EvaluatedValue, min: f64, max: f64) -> Result<f64> {
    let n = to_number(name, kind, value)?;
    if !n.is_finite() || n.fract() != 0.0 || n < min || n > max {
        return Err(bad_value(name, kind, value));
    }
    Ok(n)
}

/// Appends the payload of one scalar `value` of `kind` (no tag).
fn put_scalar(out: &mut Vec<u8>, name: &str, kind: Kind, value: &EvaluatedValue) -> Result<()> {
    const I32: (f64, f64) = (i32::MIN as f64, i32::MAX as f64);
    const U32: (f64, f64) = (0.0, u32::MAX as f64);
    // `i64::MAX as f64` rounds up to 2^63, which is out of range.
    const I64: (f64, f64) = (-9_223_372_036_854_775_808.0, 9_223_372_036_854_774_784.0);
    const U64: (f64, f64) = (0.0, 18_446_744_073_709_549_568.0);
    match kind {
        Kind::Bool => {
            let b = match value {
                EvaluatedValue::Boolean(b) => *b,
                EvaluatedValue::Number(n) => *n != 0.0,
                EvaluatedValue::String(s) if s == "true" => true,
                EvaluatedValue::String(s) if s == "false" => false,
                _ => return Err(bad_value(name, kind, value)),
            };
            put_varint(out, u64::from(b));
        }
        Kind::Int32 | Kind::Enum => {
            let n = to_integer(name, kind, value, I32.0, I32.1)? as i32;
            put_varint(out, i64::from(n) as u64);
        }
        Kind::Int64 => put_varint(out, to_integer(name, kind, value, I64.0, I64.1)? as i64 as u64),
        Kind::Uint32 => put_varint(out, to_integer(name, kind, value, U32.0, U32.1)? as u64),
        Kind::Uint64 => put_varint(out, to_integer(name, kind, value, U64.0, U64.1)? as u64),
        Kind::Sint32 => {
            let n = to_integer(name, kind, value, I32.0, I32.1)? as i32;
            put_varint(out, u64::from(((n << 1) ^ (n >> 31)) as u32));
        }
        Kind::Sint64 => {
            let n = to_integer(name, kind, value, I64.0, I64.1)? as i64;
            put_varint(out, ((n << 1) ^ (n >> 63)) as u64);
        }
        Kind::Fixed32 => {
            let n = to_integer(name, kind, value, U32.0, U32.1)? as u32;
            out.extend_from_slice(&n.to_le_bytes());
        }
        Kind::Sfixed32 => {
            let n = to_integer(name, kind, value, I32.0, I32.1)? as i32;
            out.extend_from_slice(&n.to_le_bytes());
        }
        Kind::Float => {
            out.extend_from_slice(&(to_number(name, kind, value)? as f32).to_le_bytes());
        }
        Kind::Fixed64 => {
            let n = to_integer(name, kind, value, U64.0, U64.1)? as u64;
            out.extend_from_slice(&n.to_le_bytes());
        }
        Kind::Sfixed64 => {
            let n = to_integer(name, kind, value, I64.0, I64.1)? as i64;
            out.extend_from_slice(&n.to_le_bytes());
        }
        Kind::Double => out.extend_from_slice(&to_number(name, kind, value)?.to_le_bytes()),
        Kind::String => {
            let s = match value {
                EvaluatedValue::String(s) => std::borrow::Cow::Borrowed(s.as_str()),
                EvaluatedValue::Number(n) => {
                    std::borrow::Cow::Owned(crate::ast_evaluator::js_number_to_string(*n))
                }
                EvaluatedValue::Boolean(b) => std::borrow::Cow::Owned(b.to_string()),
                _ => return Err(bad_value(name, kind, value)),
            };
            put_varint(out, s.len() as u64);
            out.extend_from_slice(s.as_bytes());
        }
        Kind::Bytes => {
            let EvaluatedValue::String(s) = value else {
                return Err(bad_value(name, kind, value));
            };
            let bytes = crate::entity_arena::base64_decode(s)
                .map_err(|e| WireError::BadValue(format!("field '{name}': {e}")))?;
            put_varint(out, bytes.len() as u64);
            out.extend_from_slice(&bytes);
        }
        Kind::Message => return Err(bad_value(name, kind, value)),
    }
    Ok(())
}

/// Appends one occurrence (tag and payload) of a value of `kind` as field
/// `number`. A null message writes nothing.
fn put_one(
    out: &mut Vec<u8>,
    field: &FieldSchema,
    number: u32,
    kind: Kind,
    value: &EvaluatedValue,
    depth: usize,
) -> Result<()> {
    if kind == Kind::Message {
        let obj = match value {
            EvaluatedValue::Object(obj) => obj,
            EvaluatedValue::Null => return Ok(()),
            _ => return Err(bad_value(&field.name, kind, value)),
        };
        let schema = proto_schema::message(&field.message_type)
            .ok_or_else(|| WireError::UnknownMessage(field.message_type.clone()))?;
        let body = encode_object_at(&schema, obj, depth + 1)?;
        put_len_delimited(out, number, &body);
        return Ok(());
    }
    put_tag(out, number, kind.wire_type());
    put_scalar(out, &field.name, kind, value)
}

/// Appends map key `text` as entry field 1 of `kind`. Integer keys are parsed
/// as integers, so 64-bit keys stay exact.
fn put_map_key(out: &mut Vec<u8>, field: &FieldSchema, kind: Kind, text: &str) -> Result<()> {
    let bad =
        || WireError::BadValue(format!("map '{}' key '{text}' is not a {kind:?}", field.name));
    put_tag(out, 1, kind.wire_type());
    match kind {
        Kind::String => {
            put_varint(out, text.len() as u64);
            out.extend_from_slice(text.as_bytes());
        }
        Kind::Bool => match text {
            "true" => put_varint(out, 1),
            "false" => put_varint(out, 0),
            _ => return Err(bad()),
        },
        Kind::Int32 => put_varint(out, i64::from(text.parse::<i32>().map_err(|_| bad())?) as u64),
        Kind::Int64 => put_varint(out, text.parse::<i64>().map_err(|_| bad())? as u64),
        Kind::Uint32 => put_varint(out, u64::from(text.parse::<u32>().map_err(|_| bad())?)),
        Kind::Uint64 => put_varint(out, text.parse::<u64>().map_err(|_| bad())?),
        Kind::Sint32 => {
            let n = text.parse::<i32>().map_err(|_| bad())?;
            put_varint(out, u64::from(((n << 1) ^ (n >> 31)) as u32));
        }
        Kind::Sint64 => {
            let n = text.parse::<i64>().map_err(|_| bad())?;
            put_varint(out, ((n << 1) ^ (n >> 63)) as u64);
        }
        Kind::Fixed32 => {
            out.extend_from_slice(&text.parse::<u32>().map_err(|_| bad())?.to_le_bytes())
        }
        Kind::Sfixed32 => {
            out.extend_from_slice(&text.parse::<i32>().map_err(|_| bad())?.to_le_bytes())
        }
        Kind::Fixed64 => {
            out.extend_from_slice(&text.parse::<u64>().map_err(|_| bad())?.to_le_bytes())
        }
        Kind::Sfixed64 => {
            out.extend_from_slice(&text.parse::<i64>().map_err(|_| bad())?.to_le_bytes())
        }
        Kind::Float | Kind::Double | Kind::Bytes | Kind::Enum | Kind::Message => return Err(bad()),
    }
    Ok(())
}

/// Appends every occurrence of `field` holding `value`. Null writes nothing.
fn put_field(
    out: &mut Vec<u8>,
    field: &FieldSchema,
    value: &EvaluatedValue,
    depth: usize,
) -> Result<()> {
    if matches!(value, EvaluatedValue::Null) {
        return Ok(());
    }
    match &field.shape {
        Shape::Singular => put_one(out, field, field.number, field.kind, value, depth),
        Shape::Repeated => {
            let EvaluatedValue::Array(items) = value else {
                return Err(WireError::BadValue(format!("field '{}' needs a list", field.name)));
            };
            if field.packed {
                if items.is_empty() {
                    return Ok(());
                }
                let mut body = Vec::new();
                for item in items {
                    put_scalar(&mut body, &field.name, field.kind, item)?;
                }
                put_len_delimited(out, field.number, &body);
            } else {
                for item in items {
                    if field.kind == Kind::Message && matches!(item, EvaluatedValue::Null) {
                        // A list element always occurs, so a null message is
                        // its default instance.
                        put_len_delimited(out, field.number, &[]);
                        continue;
                    }
                    put_one(out, field, field.number, field.kind, item, depth)?;
                }
            }
            Ok(())
        }
        Shape::Map { key, value: value_kind } => {
            let EvaluatedValue::Object(entries) = value else {
                return Err(WireError::BadValue(format!("field '{}' needs an object", field.name)));
            };
            let mut keys: Vec<&String> = entries.keys().collect();
            keys.sort_unstable();
            for k in keys {
                let mut entry = Vec::new();
                put_map_key(&mut entry, field, *key, k)?;
                let v = &entries[k];
                if *value_kind == Kind::Message && matches!(v, EvaluatedValue::Null) {
                    put_len_delimited(&mut entry, 2, &[]);
                } else {
                    put_one(&mut entry, field, 2, *value_kind, v, depth)?;
                }
                put_len_delimited(out, field.number, &entry);
            }
            Ok(())
        }
    }
}

/// The field each key of `obj` names, sorted by field number; a key that
/// names no field is an error. A field named by both its proto name and its
/// JSON name takes the proto name's value.
fn object_fields<'s, 'o>(
    schema: &'s MessageSchema,
    obj: &'o HashMap<String, EvaluatedValue>,
) -> Result<Vec<(&'s FieldSchema, &'o EvaluatedValue)>> {
    let mut fields: Vec<(&FieldSchema, &EvaluatedValue)> = Vec::with_capacity(obj.len());
    for (key, value) in obj {
        let field = schema.field_by_name(key).ok_or_else(|| {
            WireError::BadPath(format!("'{}' has no field '{key}'", schema.full_name))
        })?;
        if key != &field.name && obj.contains_key(&field.name) {
            continue;
        }
        fields.push((field, value));
    }
    fields.sort_by_key(|(f, _)| f.number);
    Ok(fields)
}

fn encode_object_at(
    schema: &MessageSchema,
    obj: &HashMap<String, EvaluatedValue>,
    depth: usize,
) -> Result<Vec<u8>> {
    if depth > MAX_DEPTH {
        return Err(WireError::TooDeep);
    }
    let mut out = Vec::new();
    for (field, value) in object_fields(schema, obj)? {
        put_field(&mut out, field, value, depth)?;
    }
    Ok(out)
}

/// Encodes `obj` as `schema`'s message. Every key must name a field (proto or
/// JSON name); null values are left out.
pub fn encode_object(
    schema: &MessageSchema,
    obj: &HashMap<String, EvaluatedValue>,
) -> Result<Vec<u8>> {
    encode_object_at(schema, obj, 0)
}

/// `bytes` without any occurrence of the field `path` names (a path of field
/// numbers through singular messages); every other byte, unknown fields
/// included, is kept.
fn remove_path(bytes: &[u8], path: &[u32], depth: usize) -> Result<Vec<u8>> {
    if depth > MAX_DEPTH {
        return Err(WireError::TooDeep);
    }
    let Some((&head, rest)) = path.split_first() else {
        return Ok(bytes.to_vec());
    };
    let mut out = Vec::with_capacity(bytes.len());
    let mut r = Reader::new(bytes);
    loop {
        let start = r.pos;
        let Some((number, raw)) = r.field()? else { break };
        if number == head {
            if rest.is_empty() {
                continue;
            }
            if let Raw::Len(inner) = raw {
                put_len_delimited(&mut out, number, &remove_path(inner, rest, depth + 1)?);
                continue;
            }
        }
        out.extend_from_slice(&bytes[start..r.pos]);
    }
    Ok(out)
}

/// Splits a dotted field path, keeping a bracketed extension name
/// (`[pkg.ext]`) as one segment.
pub fn split_path(path: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let bytes = path.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'.' {
            i += 1;
            continue;
        }
        let start = i;
        if bytes[i] == b'[' {
            match path[i..].find(']') {
                Some(close) => i += close + 1,
                None => i = bytes.len(),
            }
        } else {
            while i < bytes.len() && bytes[i] != b'.' {
                i += 1;
            }
        }
        segments.push(&path[start..i]);
    }
    segments
}

/// The schemas and fields along `path`: every segment but the last must name a
/// singular message field.
fn resolve_path(
    root: &Arc<MessageSchema>,
    path: &[&str],
) -> Result<Vec<(Arc<MessageSchema>, usize)>> {
    if path.is_empty() {
        return Err(WireError::BadPath("empty path".to_string()));
    }
    let mut chain = Vec::with_capacity(path.len());
    let mut schema = Arc::clone(root);
    for (i, segment) in path.iter().enumerate() {
        let idx = schema.field_index_by_name(segment).ok_or_else(|| {
            WireError::BadPath(format!("'{}' has no field '{segment}'", schema.full_name))
        })?;
        let field = &schema.fields[idx];
        let next = if i + 1 < path.len() {
            if field.kind != Kind::Message || field.shape != Shape::Singular {
                return Err(WireError::BadPath(format!(
                    "'{segment}' is not a singular message field"
                )));
            }
            Some(
                proto_schema::message(&field.message_type)
                    .ok_or_else(|| WireError::UnknownMessage(field.message_type.clone()))?,
            )
        } else {
            None
        };
        chain.push((Arc::clone(&schema), idx));
        if let Some(next) = next {
            schema = next;
        }
    }
    Ok(chain)
}

/// `bytes` with the field at `path` (dotted field names through singular
/// messages, e.g. `owner.avatar.url`) set to `value`, or cleared when `value`
/// is null. Replaces the field whatever its shape (a list or map is replaced,
/// not appended to); missing parent messages are created; all other fields
/// are kept byte for byte.
pub fn set_path(
    schema: &Arc<MessageSchema>,
    bytes: &[u8],
    path: &str,
    value: &EvaluatedValue,
) -> Result<Vec<u8>> {
    let segments = split_path(path);
    let chain = resolve_path(schema, &segments)?;
    let numbers: Vec<u32> = chain.iter().map(|(s, i)| s.fields[*i].number).collect();
    let mut out = remove_path(bytes, &numbers, 0)?;
    let (leaf_schema, leaf_idx) = chain.last().expect("resolve_path returns a non-empty chain");
    let mut encoded = Vec::new();
    put_field(&mut encoded, &leaf_schema.fields[*leaf_idx], value, chain.len() - 1)?;
    if encoded.is_empty() {
        return Ok(out);
    }
    for (s, i) in chain[..chain.len() - 1].iter().rev() {
        let mut wrapped = Vec::with_capacity(encoded.len() + 6);
        put_len_delimited(&mut wrapped, s.fields[*i].number, &encoded);
        encoded = wrapped;
    }
    out.extend_from_slice(&encoded);
    Ok(out)
}

fn merge_object_at(
    schema: &MessageSchema,
    bytes: &[u8],
    obj: &HashMap<String, EvaluatedValue>,
    depth: usize,
) -> Result<Vec<u8>> {
    if depth > MAX_DEPTH {
        return Err(WireError::TooDeep);
    }
    let mut out = bytes.to_vec();
    for (field, value) in object_fields(schema, obj)? {
        let merged_message = match (&field.shape, field.kind, value) {
            (Shape::Singular, Kind::Message, EvaluatedValue::Object(sub)) => {
                let sub_schema = proto_schema::message(&field.message_type)
                    .ok_or_else(|| WireError::UnknownMessage(field.message_type.clone()))?;
                let mut existing: Vec<&[u8]> = Vec::new();
                let mut r = Reader::new(&out);
                while let Some((number, raw)) = r.field()? {
                    if let (true, Raw::Len(b)) = (number == field.number, raw) {
                        existing.push(b);
                    }
                }
                let base = merged_payload(&existing);
                Some(merge_object_at(&sub_schema, &base, sub, depth + 1)?)
            }
            _ => None,
        };
        let mut next = remove_path(&out, &[field.number], depth)?;
        match merged_message {
            Some(body) => put_len_delimited(&mut next, field.number, &body),
            None => put_field(&mut next, field, value, depth)?,
        }
        out = next;
    }
    Ok(out)
}

/// `bytes` merged with `obj`: each key's field is replaced by its value
/// (cleared by null), except that an object written to a singular message
/// field merges into that message recursively. Fields `obj` leaves out, and
/// unknown fields, are kept byte for byte.
pub fn merge_object(
    schema: &MessageSchema,
    bytes: &[u8],
    obj: &HashMap<String, EvaluatedValue>,
) -> Result<Vec<u8>> {
    merge_object_at(schema, bytes, obj, 0)
}

/// The value an evaluated host-command arg (its display text) writes to a
/// field of `kind` and `shape`: JSON text for a message, list or map; the
/// text itself otherwise (numeric and bool kinds parse it when encoding).
fn arg_value(field: &FieldSchema, text: &str) -> EvaluatedValue {
    let structured = field.kind == Kind::Message || field.shape != Shape::Singular;
    if structured {
        if text.is_empty() || text == "null" {
            return EvaluatedValue::Null;
        }
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(text) {
            return EvaluatedValue::from_json(&json);
        }
    }
    EvaluatedValue::String(text.to_string())
}

/// The field a dotted `path` ends at, if every hop resolves.
fn path_leaf(root: &Arc<MessageSchema>, path: &str) -> Option<FieldSchema> {
    let segments = split_path(path);
    let chain = resolve_path(root, &segments).ok()?;
    let (schema, idx) = chain.last()?;
    Some(schema.fields[*idx].clone())
}

/// A typed host-command payload (`InvokeHostFunctionParams.payload` of
/// message type `payload_type`) with its evaluated `args` written in: each arg
/// whose key is a dotted field path of the message (`video_id`,
/// `context.client.name`, JSON names accepted) sets that field, so a host
/// handler built on a lite or upb runtime gets the final message without
/// reflection. Args whose key names no field (`$event`, `block`) are left to
/// the handler, which still receives every arg. `None` when `payload_type` has
/// no registered schema, no arg names a field, or a value does not fit its
/// field; the caller then passes the payload as authored.
pub fn patch_host_payload(
    payload_type: &str,
    payload: &[u8],
    args: &[(String, String)],
) -> Option<Vec<u8>> {
    let schema = proto_schema::message(payload_type)?;
    let mut sorted: Vec<&(String, String)> = args.iter().collect();
    // Deterministic, and a parent path is written before its children.
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out: Option<Vec<u8>> = None;
    for (key, text) in sorted {
        let Some(field) = path_leaf(&schema, key) else { continue };
        let current = out.as_deref().unwrap_or(payload);
        match set_path(&schema, current, key, &arg_value(&field, text)) {
            Ok(bytes) => out = Some(bytes),
            Err(e) => {
                aether_warn!(
                    "[HostCommand] Cannot write arg '{}' into '{}': {}",
                    key,
                    payload_type,
                    e
                );
                return None;
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "proto_wire_tests.rs"]
mod proto_wire_tests;
