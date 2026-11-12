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

//! The global registry of compiled `ProtoSchemaTable` message schemas.
//!
//! A schema names each field of a domain message with its number and wire
//! kind, which is all [`crate::proto_wire`] needs to read and write the message
//! by field name: no runtime descriptors, no reflection. That lets a host hand
//! over raw message bytes (`StatePatchOperation.entity_proto`) from any
//! protobuf runtime -- lite, upb MiniTables, or full -- instead of flattening
//! the message into `LiteralValue`s.
//!
//! Schemas are keyed by fully qualified message name, so tables from several
//! routes merge; registering a name again replaces its schema. Like the style
//! table, the registry is process-global.

use crate::layout_rust_proto as proto;
use crate::RwLockRecover as _;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Field numbers above this are invalid on the wire (`2^29 - 1`).
pub const MAX_FIELD_NUMBER: u32 = (1 << 29) - 1;

/// The wire kind of a schema field (`ProtoWireKind` without `UNSPECIFIED`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bool,
    Int32,
    Int64,
    Uint32,
    Uint64,
    Sint32,
    Sint64,
    Float,
    Double,
    Fixed32,
    Fixed64,
    Sfixed32,
    Sfixed64,
    String,
    Bytes,
    Enum,
    Message,
}

impl Kind {
    /// The kind of `kind`, or `None` for `UNSPECIFIED` and unknown values.
    pub fn from_proto(kind: proto::ProtoWireKind) -> Option<Self> {
        Some(match i32::from(kind) {
            1 => Kind::Bool,
            2 => Kind::Int32,
            3 => Kind::Int64,
            4 => Kind::Uint32,
            5 => Kind::Uint64,
            6 => Kind::Sint32,
            7 => Kind::Sint64,
            8 => Kind::Float,
            9 => Kind::Double,
            10 => Kind::Fixed32,
            11 => Kind::Fixed64,
            12 => Kind::Sfixed32,
            13 => Kind::Sfixed64,
            14 => Kind::String,
            15 => Kind::Bytes,
            16 => Kind::Enum,
            17 => Kind::Message,
            _ => return None,
        })
    }

    /// The wire type a non-packed value of this kind is encoded with.
    pub fn wire_type(self) -> u8 {
        match self {
            Kind::Bool
            | Kind::Int32
            | Kind::Int64
            | Kind::Uint32
            | Kind::Uint64
            | Kind::Sint32
            | Kind::Sint64
            | Kind::Enum => crate::proto_wire::WIRE_VARINT,
            Kind::Fixed64 | Kind::Sfixed64 | Kind::Double => crate::proto_wire::WIRE_FIXED64,
            Kind::Fixed32 | Kind::Sfixed32 | Kind::Float => crate::proto_wire::WIRE_FIXED32,
            Kind::String | Kind::Bytes | Kind::Message => crate::proto_wire::WIRE_LEN,
        }
    }

    /// Whether a repeated field of this kind may be packed (every scalar
    /// numeric kind).
    pub fn is_packable(self) -> bool {
        !matches!(self, Kind::String | Kind::Bytes | Kind::Message)
    }

    /// Whether this kind may key a map.
    fn is_map_key(self) -> bool {
        !matches!(self, Kind::Float | Kind::Double | Kind::Bytes | Kind::Enum | Kind::Message)
    }
}

/// How a field's values are laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    /// One value; the last occurrence on the wire wins (messages merge).
    Singular,
    /// A list of values.
    Repeated,
    /// `map<key, value>`: repeated entries `{key = 1; value = 2;}`.
    Map { key: Kind, value: Kind },
}

/// A compiled `ProtoFieldSpec`.
#[derive(Debug, Clone)]
pub struct FieldSchema {
    pub name: String,
    pub json_name: String,
    pub number: u32,
    /// The value kind (for a map, the value kind, which `shape` repeats).
    pub kind: Kind,
    pub shape: Shape,
    /// Full name of the nested message (`kind == Message`).
    pub message_type: String,
    pub packed: bool,
    pub has_presence: bool,
}

/// A compiled `ProtoMessageSchema`.
#[derive(Debug, Clone)]
pub struct MessageSchema {
    pub full_name: String,
    /// Sorted by field number.
    pub fields: Vec<FieldSchema>,
    by_number: HashMap<u32, usize>,
    by_name: HashMap<String, usize>,
}

impl MessageSchema {
    /// Compiles `msg`, or explains why it is invalid: an empty name, a field
    /// number outside `1..=2^29-1` or used twice, a missing kind, a `MESSAGE`
    /// field with no `message_type`, or a map with an invalid key.
    pub fn compile(msg: proto::ProtoMessageSchemaView<'_>) -> Result<Self, String> {
        let full_name = msg.full_name().to_str().unwrap_or_default().to_string();
        if full_name.is_empty() {
            return Err("ProtoMessageSchema without a full_name".to_string());
        }
        let mut fields = Vec::with_capacity(msg.fields().len());
        for spec in msg.fields() {
            fields.push(Self::compile_field(&full_name, spec)?);
        }
        Self::from_fields(full_name, fields)
    }

    /// Builds a schema from already-compiled `fields`, rejecting duplicate
    /// field numbers. A name or JSON name two fields share resolves to the
    /// lower-numbered field.
    pub fn from_fields(full_name: String, mut fields: Vec<FieldSchema>) -> Result<Self, String> {
        fields.sort_by_key(|f| f.number);
        let mut by_number = HashMap::with_capacity(fields.len());
        let mut by_name = HashMap::with_capacity(fields.len() * 2);
        for (i, f) in fields.iter().enumerate() {
            if by_number.insert(f.number, i).is_some() {
                return Err(format!("{full_name}: field number {} is used twice", f.number));
            }
        }
        // Names first, then JSON names, so a field's own name always wins
        // over another field's JSON name.
        for (i, f) in fields.iter().enumerate() {
            by_name.entry(f.name.clone()).or_insert(i);
        }
        for (i, f) in fields.iter().enumerate() {
            if !f.json_name.is_empty() {
                by_name.entry(f.json_name.clone()).or_insert(i);
            }
        }
        Ok(Self { full_name, fields, by_number, by_name })
    }

    fn compile_field(
        owner: &str,
        spec: proto::ProtoFieldSpecView<'_>,
    ) -> Result<FieldSchema, String> {
        let name = spec.name().to_str().unwrap_or_default().to_string();
        if name.is_empty() {
            return Err(format!("{owner}: field {} has no name", spec.field_number()));
        }
        let number = spec.field_number();
        if number == 0 || number > MAX_FIELD_NUMBER {
            return Err(format!("{owner}.{name}: invalid field number {number}"));
        }
        let message_type = spec.message_type().to_str().unwrap_or_default().to_string();
        let (kind, shape) = if spec.is_map() {
            let key = Kind::from_proto(spec.map_key_kind())
                .filter(|k| k.is_map_key())
                .ok_or_else(|| format!("{owner}.{name}: invalid map key kind"))?;
            let value = Kind::from_proto(spec.map_value_kind())
                .ok_or_else(|| format!("{owner}.{name}: missing map value kind"))?;
            (value, Shape::Map { key, value })
        } else {
            let kind = Kind::from_proto(spec.kind())
                .ok_or_else(|| format!("{owner}.{name}: missing kind"))?;
            (kind, if spec.is_repeated() { Shape::Repeated } else { Shape::Singular })
        };
        if kind == Kind::Message && message_type.is_empty() {
            return Err(format!("{owner}.{name}: MESSAGE field without message_type"));
        }
        let packed = spec.is_packed() && shape == Shape::Repeated && kind.is_packable();
        Ok(FieldSchema {
            name,
            json_name: spec.json_name().to_str().unwrap_or_default().to_string(),
            number,
            kind,
            shape,
            message_type,
            packed,
            has_presence: spec.has_presence(),
        })
    }

    /// The field numbered `number`.
    pub fn field_by_number(&self, number: u32) -> Option<&FieldSchema> {
        self.by_number.get(&number).map(|&i| &self.fields[i])
    }

    /// The field named `name` (its proto name or its JSON name).
    pub fn field_by_name(&self, name: &str) -> Option<&FieldSchema> {
        self.by_name.get(name).map(|&i| &self.fields[i])
    }

    /// The index in `fields` of the field named `name` (see
    /// [`Self::field_by_name`]).
    pub fn field_index_by_name(&self, name: &str) -> Option<usize> {
        self.by_name.get(name).copied()
    }
}

#[derive(Default)]
struct Registry {
    messages: HashMap<String, Arc<MessageSchema>>,
    entity_types: HashMap<String, String>,
}

lazy_static::lazy_static! {
    static ref REGISTRY: RwLock<Registry> = RwLock::new(Registry::default());
}

/// Registers every message of `table` (replacing schemas of the same name)
/// and its entity-type mappings. A message that fails to compile is skipped
/// with a warning; the rest still register. Returns the number of messages
/// registered.
pub fn register_table(table: proto::ProtoSchemaTableView<'_>) -> usize {
    let mut compiled = Vec::with_capacity(table.messages().len());
    for msg in table.messages() {
        match MessageSchema::compile(msg) {
            Ok(schema) => compiled.push(schema),
            Err(e) => aether_warn!("[ProtoSchema] Skipping invalid message schema: {}", e),
        }
    }
    let count = compiled.len();
    let mut registry = REGISTRY.write_recover();
    for schema in compiled {
        registry.messages.insert(schema.full_name.clone(), Arc::new(schema));
    }
    for (entity_type, message) in table.entity_type_messages() {
        let (Ok(entity_type), Ok(message)) = (entity_type.to_str(), message.to_str()) else {
            continue;
        };
        if entity_type.is_empty() || message.is_empty() {
            continue;
        }
        registry.entity_types.insert(entity_type.to_string(), message.to_string());
    }
    count
}

/// Parses a serialized `ProtoSchemaTable` and registers it. Returns whether
/// the bytes parsed.
pub fn load_table_bytes(bytes: &[u8]) -> bool {
    use protobuf::Parse as _;
    match proto::ProtoSchemaTable::parse(bytes) {
        Ok(table) => {
            register_table(table.as_view());
            true
        }
        Err(e) => {
            aether_warn!("[ProtoSchema] Failed to parse ProtoSchemaTable: {:?}", e);
            false
        }
    }
}

/// Registers `screen.proto_schemas` and clears it from the screen, so a second
/// call is a no-op. Call on every screen as it is parsed, before any of its
/// state is applied.
pub fn register_screen_schemas(screen: &mut proto::UIScreen) {
    if !screen.has_proto_schemas() {
        return;
    }
    register_table(screen.proto_schemas());
    screen.clear_proto_schemas();
}

/// The registered schema of the message named `full_name`.
pub fn message(full_name: &str) -> Option<Arc<MessageSchema>> {
    if full_name.is_empty() {
        return None;
    }
    REGISTRY.read_recover().messages.get(full_name).cloned()
}

/// The message type registered for `entity_type`.
pub fn entity_type_message(entity_type: &str) -> Option<String> {
    if entity_type.is_empty() {
        return None;
    }
    REGISTRY.read_recover().entity_types.get(entity_type).cloned()
}

/// The schema of the message an op's `entity_proto` holds: the op's
/// `entity_proto_type` or, for an entity op, its `entity_type`'s registered
/// message. `None` when neither names a registered message.
pub fn op_message(op: &proto::StatePatchOperationView<'_>) -> Option<Arc<MessageSchema>> {
    let explicit = op.entity_proto_type().to_str().unwrap_or_default();
    if !explicit.is_empty() {
        let schema = message(explicit);
        if schema.is_none() {
            aether_warn!("[ProtoSchema] entity_proto_type '{}' is not registered", explicit);
        }
        return schema;
    }
    let entity_type = op.entity_type().to_str().unwrap_or_default();
    entity_type_message(entity_type).and_then(|name| message(&name))
}
