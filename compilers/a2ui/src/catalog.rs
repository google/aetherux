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

//! A2UI v1.0 component catalogs, schema validation, and `dist/a2ui/catalog.json`
//! generation from Aether `native_views/`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::json::{write_json_string, Doc, Value};
use crate::model::{BASIC_CATALOG_ID, BASIC_CATALOG_ID_V0_9, PROTOCOL_VERSION};
use crate::CompileOptions;

/// Canonical path where Aether's build step writes the auto-generated A2UI
/// catalog for the application's `native_views/`.
pub const AETHER_NATIVE_VIEWS_CATALOG_PATH: &str = "/dist/a2ui/catalog.json";

/// Canonical URI alias for Aether's auto-generated native views catalog.
pub const AETHER_NATIVE_VIEWS_CATALOG_URI: &str =
    "https://aetherux.dev/specification/v1_0/catalogs/native_views/catalog.json";

/// Canonical URI for the A2UI v1.0 minimal catalog.
pub const MINIMAL_CATALOG_ID: &str =
    "https://a2ui.org/specification/v1_0/catalogs/minimal/catalog.json";

/// Canonical URI for the A2UI v0.9 minimal catalog.
pub const MINIMAL_CATALOG_ID_V0_9: &str =
    "https://a2ui.org/specification/v0_9/catalogs/minimal/catalog.json";

/// The 5 built-in components of the A2UI minimal catalog.
pub const MINIMAL_CATALOG_COMPONENTS: [&str; 5] = ["Text", "Row", "Column", "Button", "TextField"];

/// The 18 built-in components of the A2UI v1.0 and v0.9 basic catalog.
pub const BASIC_CATALOG_COMPONENTS: [&str; 18] = [
    "Text",
    "Image",
    "Icon",
    "Video",
    "AudioPlayer",
    "Row",
    "Column",
    "List",
    "Card",
    "Divider",
    "Tabs",
    "Modal",
    "Button",
    "TextField",
    "CheckBox",
    "ChoicePicker",
    "Slider",
    "DateTimeInput",
];

/// Reserved structural keys on an A2UI component object that are handled by
/// the compiler envelope rather than passed as `component_props`.
pub const RESERVED_COMPONENT_KEYS: [&str; 10] = [
    "id",
    "component",
    "catalogId",
    "weight",
    "accessibility",
    "metadata",
    "checks",
    "child",
    "children",
    "fallback",
];

/// Whether `name` is one of the 18 basic catalog components.
pub fn is_basic_component(name: &str) -> bool {
    BASIC_CATALOG_COMPONENTS.contains(&name)
}

/// Whether `name` is a valid native view `component` name (the
/// `^[A-Za-z_][A-Za-z0-9_.]*$` rule `native_view_packages.py` enforces).
pub fn is_component_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

/// Whether a manifest-less folder or file stem names an implicit native view:
/// an identifier starting with an ASCII uppercase letter (`NativeMapView`).
/// Rejects stems such as `Map.test` or `Map.d` that are not components.
fn is_implicit_component_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether `catalog_id` names the standard A2UI v1.0 or v0.9 basic catalog.
pub fn is_basic_catalog_id(catalog_id: &str) -> bool {
    matches!(
        catalog_id.trim(),
        BASIC_CATALOG_ID
            | BASIC_CATALOG_ID_V0_9
            | "https://a2ui.org/specification/v1_0/basic_catalog.json"
            | "https://a2ui.org/specification/v0_9/basic_catalog.json"
            | "https://a2ui.org/specification/v0_9_1/catalogs/basic/catalog.json"
            | "https://a2ui.org/specification/v0_9_1/basic_catalog.json"
            | "basic"
            | "standard"
    )
}

/// Whether `catalog_id` names the standard A2UI v1.0 or v0.9 minimal catalog.
pub fn is_minimal_catalog_id(catalog_id: &str) -> bool {
    matches!(
        catalog_id.trim(),
        MINIMAL_CATALOG_ID
            | MINIMAL_CATALOG_ID_V0_9
            | "https://a2ui.org/specification/v1_0/minimal_catalog.json"
            | "https://a2ui.org/specification/v0_9/minimal_catalog.json"
            | "https://a2ui.org/specification/v0_9_1/catalogs/minimal/catalog.json"
            | "https://a2ui.org/specification/v0_9_1/minimal_catalog.json"
            | "minimal"
    )
}

/// Value of the top-level `x-aether-generator` key this crate stamps on the
/// catalogs it writes. `tools/native_view_packages.py` stamps
/// [`PACKAGES_CATALOG_GENERATOR`] instead; that catalog is resolved from the
/// app's full `native_views` config (including git / npm packages) and is
/// never overwritten by [`refresh_native_views_catalog`].
pub const COMPILER_CATALOG_GENERATOR: &str = "aether_a2ui_compiler";

/// `x-aether-generator` of the catalog written by `aether build`'s native view
/// staging step (`tools/native_view_packages.py`).
pub const PACKAGES_CATALOG_GENERATOR: &str = "native_view_packages";

/// npm-style scope of first-party packages (`@aether/lottie` resolves to
/// `<aether>/native_views/lottie/`).
const FIRST_PARTY_SCOPE: &str = "@aether/";

/// Whether `catalog_id` names Aether's auto-generated `dist/a2ui/catalog.json`.
pub fn is_aether_native_views_catalog_id(catalog_id: &str) -> bool {
    let trimmed = catalog_id.trim();
    if trimmed == AETHER_NATIVE_VIEWS_CATALOG_URI {
        return true;
    }
    let rel = trimmed.strip_prefix("./").unwrap_or(trimmed).trim_start_matches('/');
    matches!(
        rel,
        "dist/a2ui/catalog.json"
            | "_aether/a2ui/catalog.json"
            | "a2ui/catalog.json"
            | "dist/native_views/a2ui_catalog.json"
    )
}

/// Expected static value type of a custom component property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PropType {
    String,
    Number,
    Integer,
    Boolean,
    Enum(Vec<String>),
    Array,
    Object,
    Any,
}

impl PropType {
    /// Checks whether a static JSON literal `val` conforms to this property type.
    /// Returns `Ok(())` if valid, or `Err(expected_description)` on mismatch.
    pub fn validate_literal(&self, val: Value<'_>) -> Result<(), String> {
        match self {
            PropType::String => {
                if val.as_str().is_some() {
                    Ok(())
                } else {
                    Err("a string".to_string())
                }
            }
            PropType::Number => {
                if val.is_number() {
                    Ok(())
                } else {
                    Err("a number".to_string())
                }
            }
            PropType::Integer => {
                if val.as_i64().is_some()
                    || val.as_f64().is_some_and(|n| n.is_finite() && n.fract() == 0.0)
                {
                    Ok(())
                } else {
                    Err("an integer".to_string())
                }
            }
            PropType::Boolean => {
                if val.as_bool().is_some() {
                    Ok(())
                } else {
                    Err("a boolean (true or false)".to_string())
                }
            }
            PropType::Enum(allowed) => {
                if let Some(s) = val.as_str() {
                    if allowed.iter().any(|item| item == s) {
                        return Ok(());
                    }
                }
                Err(format!("one of [{}]", allowed.join(", ")))
            }
            PropType::Array => {
                if val.is_array() {
                    Ok(())
                } else {
                    Err("an array".to_string())
                }
            }
            PropType::Object => {
                if val.is_object() {
                    Ok(())
                } else {
                    Err("an object".to_string())
                }
            }
            PropType::Any => Ok(()),
        }
    }
}

/// Whether a declared member on a custom component is a data/literal property
/// or an action event trigger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberKind {
    Prop(PropType),
    Action,
}

/// Schema for a single custom component or Aether `NativeView`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentSpec {
    pub name: String,
    pub description: String,
    pub members: BTreeMap<String, MemberKind>,
    pub required: Vec<String>,
    pub allow_additional_properties: bool,
    pub allowed_parents: Option<Vec<String>>,
    pub allowed_children: Option<Vec<String>>,
    /// Whether the manifest declares `"children": true` (Contract 4 container native view).
    pub accepts_children: bool,
}

impl ComponentSpec {
    /// Creates a permissive component spec that accepts any props and events.
    pub fn permissive(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: String::new(),
            members: BTreeMap::new(),
            required: Vec::new(),
            allow_additional_properties: true,
            allowed_parents: None,
            allowed_children: None,
            accepts_children: false,
        }
    }

    /// Parses a [`ComponentSpec`] from an `aether_native_view.json` manifest string.
    pub fn from_native_view_manifest_str(src: &str) -> Option<Self> {
        let doc = Doc::parse(src).ok()?;
        let root = doc.roots().next().filter(Value::is_object)?;
        Self::from_native_view_manifest_value(root)
    }

    /// Parses a [`ComponentSpec`] from a parsed `aether_native_view.json` object.
    pub fn from_native_view_manifest_value(manifest: Value<'_>) -> Option<Self> {
        let name = manifest.get("component").and_then(|v| v.as_str())?.trim();
        if !is_component_name(name) || name == "Surface" {
            return None;
        }
        Some(Self::from_manifest_members(name, manifest))
    }

    /// Builds a spec named `name` from the `props` / `events` blocks of an
    /// `aether_native_view.json`-shaped object. An explicit manifest declares
    /// its full surface, so undeclared props are flagged (matching the
    /// `additionalProperties: false` that `native_view_packages.py` emits).
    fn from_manifest_members(name: &str, manifest: Value<'_>) -> Self {
        let description =
            manifest.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let mut members = BTreeMap::new();
        let mut required = Vec::new();
        if let Some(props) = manifest.get("props").filter(|p| p.is_object()) {
            for (pname, pspec) in props.members() {
                if RESERVED_COMPONENT_KEYS.contains(&pname) {
                    continue;
                }
                let prop_ty = parse_manifest_prop_type(pspec);
                members.insert(pname.to_string(), MemberKind::Prop(prop_ty));
                if pspec.get("required").and_then(|r| r.as_bool()) == Some(true)
                    && !required.iter().any(|r| r == pname)
                {
                    required.push(pname.to_string());
                }
            }
        }
        if let Some(events) = manifest.get("events").filter(|e| e.is_object()) {
            for (ename, _) in events.members() {
                members.insert(ename.to_string(), MemberKind::Action);
            }
        }
        let allowed_parents = parse_string_list_opt(manifest, "allowedParents").ok().flatten();
        let allowed_children = parse_string_list_opt(manifest, "allowedChildren").ok().flatten();
        let accepts_children = manifest.get("children").and_then(|v| v.as_bool()).unwrap_or(false);
        Self {
            name: name.to_string(),
            description,
            members,
            required,
            allow_additional_properties: false,
            allowed_parents,
            allowed_children,
            accepts_children,
        }
    }

    /// Parses a [`ComponentSpec`] from a component entry inside an A2UI `catalog.json`.
    pub fn from_catalog_entry(name: &str, entry: Value<'_>) -> Self {
        Self::try_from_catalog_entry(name, entry).unwrap_or_else(|_| Self::permissive(name))
    }

    /// Parses and validates a [`ComponentSpec`] from a component entry inside an A2UI
    /// `catalog.json`.
    pub fn try_from_catalog_entry(name: &str, entry: Value<'_>) -> Result<Self, String> {
        if name == "Surface" {
            return Err("the 'Surface' component is reserved and cannot be defined in a catalog"
                .to_string());
        }
        if !entry.is_object() {
            return Ok(Self::permissive(name));
        }
        let mut allowed_parents = parse_string_list_opt(entry, "allowedParents")?;
        let mut allowed_children = parse_string_list_opt(entry, "allowedChildren")?;
        if let Some(all_of) = entry.get("allOf").filter(|a| a.is_array()) {
            for branch in all_of.elements().filter(|b| b.is_object()) {
                if let Some(ap) = parse_string_list_opt(branch, "allowedParents")? {
                    allowed_parents = Some(ap);
                }
                if let Some(ac) = parse_string_list_opt(branch, "allowedChildren")? {
                    allowed_children = Some(ac);
                }
            }
        }
        // If the entry is written in Aether manifest format (`props` / `events`),
        // support that directly too.
        if entry.get("props").is_some() && entry.get("properties").is_none() {
            let mut spec = Self::from_manifest_members(name, entry);
            if let Some(addl) = entry.get("additionalProperties").and_then(|v| v.as_bool()) {
                spec.allow_additional_properties = addl;
            }
            spec.allowed_parents = allowed_parents;
            spec.allowed_children = allowed_children;
            return Ok(spec);
        }

        let description =
            entry.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let mut members = BTreeMap::new();
        let mut has_props_schema = false;
        let mut collect_props_and_events = |obj: Value<'_>| {
            if let Some(props) = obj.get("properties").filter(|p| p.is_object()) {
                has_props_schema = true;
                for (pname, pschema) in props.members() {
                    if RESERVED_COMPONENT_KEYS.contains(&pname) {
                        continue;
                    }
                    members.insert(pname.to_string(), parse_json_schema_member(pschema));
                }
            }
            if let Some(events) = obj.get("events").filter(|e| e.is_object()) {
                for (ename, _) in events.members() {
                    members.insert(ename.to_string(), MemberKind::Action);
                }
            }
        };
        collect_props_and_events(entry);
        if let Some(all_of) = entry.get("allOf").filter(|a| a.is_array()) {
            for branch in all_of.elements().filter(|b| b.is_object()) {
                collect_props_and_events(branch);
            }
        }
        let mut required = Vec::new();
        let mut collect_required = |obj: Value<'_>| {
            if let Some(req_arr) = obj.get("required").filter(|r| r.is_array()) {
                for item in req_arr.elements() {
                    if let Some(rname) = item.as_str() {
                        if !RESERVED_COMPONENT_KEYS.contains(&rname)
                            && !required.iter().any(|r| r == rname)
                        {
                            required.push(rname.to_string());
                        }
                    }
                }
            }
        };
        collect_required(entry);
        if let Some(all_of) = entry.get("allOf").filter(|a| a.is_array()) {
            for branch in all_of.elements().filter(|b| b.is_object()) {
                collect_required(branch);
            }
        }
        let allow_additional_properties = match entry
            .get("additionalProperties")
            .or_else(|| entry.get("unevaluatedProperties"))
            .and_then(|v| v.as_bool())
        {
            Some(b) => b,
            None => !has_props_schema,
        };
        let accepts_children = entry.get("children").and_then(|v| v.as_bool()).unwrap_or(false);
        Ok(Self {
            name: name.to_string(),
            description,
            members,
            required,
            allow_additional_properties,
            allowed_parents,
            allowed_children,
            accepts_children,
        })
    }
}

fn parse_string_list_opt(obj: Value<'_>, key: &str) -> Result<Option<Vec<String>>, String> {
    let Some(val) = obj.get(key) else {
        return Ok(None);
    };
    if !val.is_array() {
        return Err(format!("'{key}' must be an array of component type strings"));
    }
    let mut out = Vec::with_capacity(val.len());
    for item in val.elements() {
        let Some(s) = item.as_str() else {
            return Err(format!("'{key}' entries must be strings"));
        };
        if !out.iter().any(|existing| existing == s) {
            out.push(s.to_string());
        }
    }
    Ok(Some(out))
}

fn parse_manifest_prop_type(spec: Value<'_>) -> PropType {
    match spec.get("type").and_then(|t| t.as_str()).unwrap_or("") {
        "string" | "image" => PropType::String,
        "number" => PropType::Number,
        "integer" => PropType::Integer,
        "boolean" => PropType::Boolean,
        "enum" => {
            let vals = spec
                .get("values")
                .filter(|v| v.is_array())
                .map(|a| a.elements().filter_map(|e| e.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            PropType::Enum(vals)
        }
        "list" | "array" => PropType::Array,
        "object" => PropType::Object,
        _ => PropType::Any,
    }
}

fn parse_json_schema_member(schema: Value<'_>) -> MemberKind {
    if !schema.is_object() {
        return MemberKind::Prop(PropType::Any);
    }
    if let Some(r) = schema.get("$ref").and_then(|v| v.as_str()) {
        if r.ends_with("/Action") || r.ends_with("/action") || r == "Action" {
            return MemberKind::Action;
        }
        return MemberKind::Prop(prop_type_from_ref(r));
    }
    if let Some(props) = schema.get("properties").filter(|p| p.is_object()) {
        if props.get("event").is_some() || props.get("functionCall").is_some() {
            return MemberKind::Action;
        }
    }
    if let Some(enum_arr) = schema.get("enum").filter(|e| e.is_array()) {
        let vals: Vec<String> =
            enum_arr.elements().filter_map(|e| e.as_str().map(str::to_string)).collect();
        if !vals.is_empty() {
            return MemberKind::Prop(PropType::Enum(vals));
        }
    }
    for union_key in ["oneOf", "anyOf"] {
        if let Some(arr) = schema.get(union_key).filter(|a| a.is_array()) {
            for branch in arr.elements() {
                if let Some(r) = branch.get("$ref").and_then(|v| v.as_str()) {
                    if r.ends_with("/Action") || r.ends_with("/action") {
                        return MemberKind::Action;
                    }
                    let pt = prop_type_from_ref(r);
                    if pt != PropType::Any {
                        return MemberKind::Prop(pt);
                    }
                }
                if let Some(enum_arr) = branch.get("enum").filter(|e| e.is_array()) {
                    let vals: Vec<String> = enum_arr
                        .elements()
                        .filter_map(|e| e.as_str().map(str::to_string))
                        .collect();
                    if !vals.is_empty() {
                        return MemberKind::Prop(PropType::Enum(vals));
                    }
                }
                if let Some(t) = branch.get("type").and_then(|v| v.as_str()) {
                    let pt = prop_type_from_type_str(t);
                    if pt != PropType::Any {
                        return MemberKind::Prop(pt);
                    }
                }
            }
        }
    }
    if let Some(t) = schema.get("type").and_then(|v| v.as_str()) {
        return MemberKind::Prop(prop_type_from_type_str(t));
    }
    MemberKind::Prop(PropType::Any)
}

fn prop_type_from_ref(r: &str) -> PropType {
    if r.ends_with("DynamicString") {
        PropType::String
    } else if r.ends_with("DynamicNumber") {
        PropType::Number
    } else if r.ends_with("DynamicInteger") {
        PropType::Integer
    } else if r.ends_with("DynamicBoolean") {
        PropType::Boolean
    } else if r.ends_with("DynamicStringList") {
        PropType::Array
    } else {
        PropType::Any
    }
}

fn prop_type_from_type_str(t: &str) -> PropType {
    match t {
        "string" | "image" => PropType::String,
        "number" => PropType::Number,
        "integer" => PropType::Integer,
        "boolean" => PropType::Boolean,
        "array" | "list" => PropType::Array,
        "object" => PropType::Object,
        _ => PropType::Any,
    }
}

/// Who is permitted to invoke a catalog function (`catalog_definition.json`
/// `allowedCallers`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AllowedCallers {
    #[default]
    RendererOnly,
    AgentOnly,
    RendererOrAgent,
}

impl AllowedCallers {
    pub fn as_str(&self) -> &'static str {
        match self {
            AllowedCallers::RendererOnly => "rendererOnly",
            AllowedCallers::AgentOnly => "agentOnly",
            AllowedCallers::RendererOrAgent => "rendererOrAgent",
        }
    }

    pub fn allows_renderer(&self) -> bool {
        matches!(self, AllowedCallers::RendererOnly | AllowedCallers::RendererOrAgent)
    }

    pub fn allows_agent(&self) -> bool {
        matches!(self, AllowedCallers::AgentOnly | AllowedCallers::RendererOrAgent)
    }
}

/// Schema for a single function entry inside a catalog's `functions` map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionSpec {
    pub name: String,
    pub description: String,
    pub return_type: String,
    pub allowed_callers: AllowedCallers,
    pub requires_user_activation: bool,
    pub args: BTreeMap<String, PropType>,
    pub required_args: Vec<String>,
    pub allow_additional_args: bool,
}

impl FunctionSpec {
    /// Parses and validates a [`FunctionSpec`] from a function entry inside an A2UI `catalog.json`.
    pub fn try_from_catalog_entry(name: &str, entry: Value<'_>) -> Result<Self, String> {
        if !entry.is_object() {
            return Err("function definition must be an object".to_string());
        }
        let mut description =
            entry.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let mut return_type = entry
            .get("returnType")
            .and_then(|v| match v.as_str() {
                Some(s) => Some(s.to_string()),
                None => v.get("const").and_then(|c| c.as_str()).map(str::to_string),
            })
            .unwrap_or_else(|| "any".to_string());
        let mut allowed_callers_raw = entry.get("allowedCallers").and_then(|v| v.as_str());
        let mut requires_user_activation =
            entry.get("requiresUserActivation").and_then(|v| v.as_bool()).unwrap_or(false);
        let mut args = BTreeMap::new();
        let mut required_args = Vec::new();
        let mut allow_additional_args = true;
        let mut collect_args = |args_obj: Value<'_>| {
            if let Some(props) = args_obj.get("properties").filter(|p| p.is_object()) {
                allow_additional_args = args_obj
                    .get("additionalProperties")
                    .or_else(|| args_obj.get("unevaluatedProperties"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                for (aname, aschema) in props.members() {
                    if let MemberKind::Prop(pt) = parse_json_schema_member(aschema) {
                        args.insert(aname.to_string(), pt);
                    } else {
                        args.insert(aname.to_string(), PropType::Any);
                    }
                }
            }
            if let Some(req_arr) = args_obj.get("required").filter(|r| r.is_array()) {
                for item in req_arr.elements() {
                    if let Some(rname) = item.as_str() {
                        if !required_args.iter().any(|r| r == rname) {
                            required_args.push(rname.to_string());
                        }
                    }
                }
            }
        };
        if let Some(args_obj) =
            entry.get("args").or_else(|| entry.get("parameters")).filter(|a| a.is_object())
        {
            collect_args(args_obj);
        }
        if let Some(props) = entry.get("properties").filter(|p| p.is_object()) {
            if let Some(rt) = props
                .get("returnType")
                .and_then(|r| r.get("const").or(Some(r)))
                .and_then(|v| v.as_str())
            {
                return_type = rt.to_string();
            }
            if let Some(args_obj) = props.get("args").filter(|a| a.is_object()) {
                collect_args(args_obj);
            }
        }
        if let Some(all_of) = entry.get("allOf").filter(|a| a.is_array()) {
            for branch in all_of.elements().filter(|b| b.is_object()) {
                if description.is_empty() {
                    if let Some(d) = branch.get("description").and_then(|v| v.as_str()) {
                        description = d.to_string();
                    }
                }
                if let Some(rt) = branch.get("returnType").and_then(|v| v.as_str()) {
                    return_type = rt.to_string();
                }
                if let Some(ac) = branch.get("allowedCallers").and_then(|v| v.as_str()) {
                    allowed_callers_raw = Some(ac);
                }
                if let Some(ua) = branch.get("requiresUserActivation").and_then(|v| v.as_bool()) {
                    requires_user_activation = ua;
                }
                if let Some(args_obj) = branch.get("args").filter(|a| a.is_object()) {
                    collect_args(args_obj);
                }
                if let Some(props) = branch.get("properties").filter(|p| p.is_object()) {
                    if let Some(rt) = props
                        .get("returnType")
                        .and_then(|r| r.get("const").or(Some(r)))
                        .and_then(|v| v.as_str())
                    {
                        return_type = rt.to_string();
                    }
                    if let Some(args_obj) = props.get("args").filter(|a| a.is_object()) {
                        collect_args(args_obj);
                    }
                }
            }
        }
        let allowed_callers = match allowed_callers_raw.unwrap_or("rendererOnly") {
            "rendererOnly" => AllowedCallers::RendererOnly,
            "agentOnly" => AllowedCallers::AgentOnly,
            "rendererOrAgent" => AllowedCallers::RendererOrAgent,
            other => {
                return Err(format!(
                    "invalid allowedCallers '{other}' (expected rendererOnly, agentOnly, or rendererOrAgent)"
                ));
            }
        };
        if requires_user_activation && allowed_callers != AllowedCallers::RendererOnly {
            return Err(format!(
                "function '{name}' with requiresUserActivation=true cannot set allowedCallers='{}'",
                allowed_callers.as_str()
            ));
        }
        Ok(Self {
            name: name.to_string(),
            description,
            return_type,
            allowed_callers,
            requires_user_activation,
            args,
            required_args,
            allow_additional_args,
        })
    }
}

/// Returns the built-in [`FunctionSpec`] for one of the 14 A2UI v1.0 basic catalog functions.
pub fn basic_function_spec(name: &str) -> Option<FunctionSpec> {
    let (return_type, allowed_callers, requires_user_activation, req_args): (
        &str,
        AllowedCallers,
        bool,
        &[&str],
    ) = match name {
        "required" | "not" | "email" => {
            ("boolean", AllowedCallers::RendererOrAgent, false, &["value"])
        }
        "regex" => ("boolean", AllowedCallers::RendererOrAgent, false, &["value", "pattern"]),
        "length" | "numeric" => ("boolean", AllowedCallers::RendererOrAgent, false, &["value"]),
        "and" | "or" => ("boolean", AllowedCallers::RendererOrAgent, false, &["values"]),
        "formatString" | "formatNumber" | "formatDate" | "capitalize" => {
            ("string", AllowedCallers::RendererOrAgent, false, &["value"])
        }
        "formatCurrency" => {
            ("string", AllowedCallers::RendererOrAgent, false, &["value", "currency"])
        }
        "pluralize" => ("string", AllowedCallers::RendererOrAgent, false, &["value", "other"]),
        "openUrl" => ("void", AllowedCallers::RendererOnly, true, &["url"]),
        _ => return None,
    };
    Some(FunctionSpec {
        name: name.to_string(),
        description: String::new(),
        return_type: return_type.to_string(),
        allowed_callers,
        requires_user_activation,
        args: BTreeMap::new(),
        required_args: req_args.iter().map(|s| (*s).to_string()).collect(),
        allow_additional_args: true,
    })
}

/// A parsed A2UI v1.0 catalog describing which components, props, and functions a surface allows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogSchema {
    pub catalog_id: String,
    pub includes_basic: bool,
    pub components: BTreeMap<String, ComponentSpec>,
    pub functions: BTreeMap<String, FunctionSpec>,
}

impl CatalogSchema {
    /// Returns the standard A2UI basic catalog (only the 18 basic components and 14 basic
    /// functions).
    pub fn basic() -> Self {
        Self {
            catalog_id: BASIC_CATALOG_ID.to_string(),
            includes_basic: true,
            components: BTreeMap::new(),
            functions: BTreeMap::new(),
        }
    }

    /// Returns the standard A2UI minimal catalog (`Text`, `Row`, `Column`, `Button`, `TextField`).
    pub fn minimal(catalog_id: &str) -> Self {
        let mut components = BTreeMap::new();
        for name in MINIMAL_CATALOG_COMPONENTS {
            components.insert(name.to_string(), ComponentSpec::permissive(name));
        }
        Self {
            catalog_id: catalog_id.to_string(),
            includes_basic: false,
            components,
            functions: BTreeMap::new(),
        }
    }

    /// Whether component `name` is permitted by this catalog.
    pub fn allows_component(&self, name: &str) -> bool {
        (self.includes_basic && is_basic_component(name)) || self.components.contains_key(name)
    }

    /// Looks up the custom [`ComponentSpec`] for `name`, if declared.
    pub fn component_spec(&self, name: &str) -> Option<&ComponentSpec> {
        self.components.get(name)
    }

    /// Looks up the [`FunctionSpec`] for `name` (either declared in `functions` or inherited from
    /// the basic catalog when `includes_basic` is `true`).
    pub fn function_spec(&self, name: &str) -> Option<FunctionSpec> {
        self.functions
            .get(name)
            .cloned()
            .or_else(|| self.includes_basic.then(|| basic_function_spec(name)).flatten())
    }

    /// Parses an A2UI `catalog.json` document string.
    pub fn from_json(src: &str) -> Result<Self, String> {
        let doc = Doc::parse(src).map_err(|e| format!("invalid catalog JSON: {}", e.message))?;
        let root = doc
            .roots()
            .next()
            .filter(Value::is_object)
            .ok_or_else(|| "catalog JSON root must be an object".to_string())?;

        let catalog_id = root
            .get("catalogId")
            .or_else(|| root.get("$id"))
            .and_then(|v| v.as_str())
            .unwrap_or(AETHER_NATIVE_VIEWS_CATALOG_PATH)
            .to_string();

        let includes_basic = if let Some(b) = root.get("includesBasic").and_then(|v| v.as_bool()) {
            b
        } else if let Some(ext) = root.get("extends") {
            if let Some(b) = ext.as_bool() {
                b
            } else if let Some(s) = ext.as_str() {
                !matches!(s, "" | "none" | "false")
            } else {
                true
            }
        } else {
            !is_minimal_catalog_id(&catalog_id)
        };

        let mut components = BTreeMap::new();
        if let Some(comps) = root.get("components").filter(|c| c.is_object()) {
            for (cname, cval) in comps.members() {
                let spec = ComponentSpec::try_from_catalog_entry(cname, cval)
                    .map_err(|e| format!("component '{cname}': {e}"))?;
                components.insert(cname.to_string(), spec);
            }
        }
        let mut functions = BTreeMap::new();
        if let Some(funcs) = root.get("functions") {
            if funcs.is_object() {
                for (fname, fval) in funcs.members() {
                    let fspec = FunctionSpec::try_from_catalog_entry(fname, fval)
                        .map_err(|e| format!("function '{fname}': {e}"))?;
                    functions.insert(fname.to_string(), fspec);
                }
            } else if funcs.is_array() {
                // v0.9 `client_capabilities.json` `Catalog.functions` is an array of
                // `{"name": ..., "parameters": ..., "returnType": ...}` objects.
                for fval in funcs.elements() {
                    let Some(fname) =
                        fval.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
                    else {
                        return Err(
                            "v0.9 function definition requires a non-empty \"name\"".to_string()
                        );
                    };
                    let fspec = FunctionSpec::try_from_catalog_entry(fname, fval)
                        .map_err(|e| format!("function '{fname}': {e}"))?;
                    functions.insert(fname.to_string(), fspec);
                }
            }
        }
        Ok(Self { catalog_id, includes_basic, components, functions })
    }

    /// Serializes this catalog as a spec-compliant A2UI v1.0 `catalog.json` string.
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(1024 + self.components.len() * 256);
        out.push_str("{\n  \"$schema\": \"https://json-schema.org/draft/2020-12/schema\",\n  \"x-aether-generator\": ");
        write_json_string(&mut out, COMPILER_CATALOG_GENERATOR);
        out.push_str(",\n  \"catalogId\": ");
        write_json_string(&mut out, &self.catalog_id);
        out.push_str(",\n  \"version\": \"");
        out.push_str(PROTOCOL_VERSION);
        out.push_str("\",\n");
        if self.includes_basic {
            out.push_str("  \"extends\": ");
            write_json_string(&mut out, BASIC_CATALOG_ID);
            out.push_str(",\n");
        } else {
            out.push_str("  \"includesBasic\": false,\n");
        }
        out.push_str(
            "  \"$defs\": {\n    \"DataBinding\": {\n      \"type\": \"object\",\n      \"properties\": { \"@path\": { \"type\": \"string\" }, \"path\": { \"type\": \"string\" } }\n    },\n    \"DynamicString\": {\n      \"oneOf\": [{ \"type\": \"string\" }, { \"$ref\": \"#/$defs/DataBinding\" }]\n    },\n    \"DynamicNumber\": {\n      \"oneOf\": [{ \"type\": \"number\" }, { \"$ref\": \"#/$defs/DataBinding\" }]\n    },\n    \"DynamicInteger\": {\n      \"oneOf\": [{ \"type\": \"integer\" }, { \"$ref\": \"#/$defs/DataBinding\" }]\n    },\n    \"DynamicBoolean\": {\n      \"oneOf\": [{ \"type\": \"boolean\" }, { \"$ref\": \"#/$defs/DataBinding\" }]\n    },\n    \"Action\": {\n      \"type\": \"object\",\n      \"properties\": {\n        \"event\": {\n          \"type\": \"object\",\n          \"required\": [\"name\"],\n          \"properties\": {\n            \"name\": { \"type\": \"string\" },\n            \"context\": { \"type\": \"object\" }\n          }\n        },\n        \"functionCall\": { \"type\": \"object\" }\n      }\n    }\n  },\n  \"components\": {",
        );
        for (idx, (cname, spec)) in self.components.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            out.push_str("\n    ");
            write_json_string(&mut out, cname);
            out.push_str(": {\n      \"type\": \"object\",\n");
            if !spec.description.is_empty() {
                out.push_str("      \"description\": ");
                write_json_string(&mut out, &spec.description);
                out.push_str(",\n");
            }
            if let Some(ap) = &spec.allowed_parents {
                out.push_str("      \"allowedParents\": [");
                for (pi, p) in ap.iter().enumerate() {
                    if pi > 0 {
                        out.push_str(", ");
                    }
                    write_json_string(&mut out, p);
                }
                out.push_str("],\n");
            }
            if let Some(ac) = &spec.allowed_children {
                out.push_str("      \"allowedChildren\": [");
                for (ci, c) in ac.iter().enumerate() {
                    if ci > 0 {
                        out.push_str(", ");
                    }
                    write_json_string(&mut out, c);
                }
                out.push_str("],\n");
            }
            out.push_str("      \"required\": [\"id\", \"component\"");
            for req in &spec.required {
                out.push_str(", ");
                write_json_string(&mut out, req);
            }
            out.push_str("],\n      \"additionalProperties\": ");
            out.push_str(if spec.allow_additional_properties { "true" } else { "false" });
            if spec.accepts_children {
                out.push_str(",\n      \"children\": true");
            }
            out.push_str(",\n      \"properties\": {\n        \"id\": { \"type\": \"string\" },\n        \"component\": { \"const\": ");
            write_json_string(&mut out, cname);
            out.push_str(" },\n        \"catalogId\": { \"type\": \"string\" },\n        \"weight\": { \"type\": \"number\" },\n        \"accessibility\": { \"type\": \"object\" },\n        \"metadata\": { \"type\": \"object\" },\n        \"checks\": { \"type\": \"array\", \"items\": { \"type\": \"object\" } },\n        \"child\": { \"type\": \"string\" },\n        \"children\": { \"anyOf\": [{ \"type\": \"array\", \"items\": { \"type\": \"string\" } }, { \"type\": \"object\" }] }");
            if !spec.members.contains_key("action") {
                out.push_str(",\n        \"action\": { \"$ref\": \"#/$defs/Action\" }");
            }
            for (mname, mkind) in &spec.members {
                out.push_str(",\n        ");
                write_json_string(&mut out, mname);
                out.push_str(": ");
                match mkind {
                    MemberKind::Action => {
                        out.push_str("{ \"$ref\": \"#/$defs/Action\" }");
                    }
                    MemberKind::Prop(PropType::String) => {
                        out.push_str("{ \"$ref\": \"#/$defs/DynamicString\" }");
                    }
                    MemberKind::Prop(PropType::Number) => {
                        out.push_str("{ \"$ref\": \"#/$defs/DynamicNumber\" }");
                    }
                    MemberKind::Prop(PropType::Integer) => {
                        out.push_str("{ \"$ref\": \"#/$defs/DynamicInteger\" }");
                    }
                    MemberKind::Prop(PropType::Boolean) => {
                        out.push_str("{ \"$ref\": \"#/$defs/DynamicBoolean\" }");
                    }
                    MemberKind::Prop(PropType::Enum(vals)) => {
                        out.push_str("{ \"oneOf\": [{ \"type\": \"string\", \"enum\": [");
                        for (vi, v) in vals.iter().enumerate() {
                            if vi > 0 {
                                out.push_str(", ");
                            }
                            write_json_string(&mut out, v);
                        }
                        out.push_str("] }, { \"$ref\": \"#/$defs/DataBinding\" }] }");
                    }
                    MemberKind::Prop(PropType::Array) => {
                        out.push_str("{ \"oneOf\": [{ \"type\": \"array\" }, { \"$ref\": \"#/$defs/DataBinding\" }] }");
                    }
                    MemberKind::Prop(PropType::Object) => {
                        out.push_str("{ \"oneOf\": [{ \"type\": \"object\" }, { \"$ref\": \"#/$defs/DataBinding\" }] }");
                    }
                    MemberKind::Prop(PropType::Any) => {
                        out.push_str("{}");
                    }
                }
            }
            out.push_str("\n      }\n    }");
        }
        if !self.components.is_empty() {
            out.push('\n');
            out.push_str("  }");
        } else {
            out.push('}');
        }
        if !self.functions.is_empty() {
            out.push_str(",\n  \"functions\": {");
            for (fidx, (fname, fspec)) in self.functions.iter().enumerate() {
                if fidx > 0 {
                    out.push(',');
                }
                out.push_str("\n    ");
                write_json_string(&mut out, fname);
                out.push_str(": {\n");
                if !fspec.description.is_empty() {
                    out.push_str("      \"description\": ");
                    write_json_string(&mut out, &fspec.description);
                    out.push_str(",\n");
                }
                out.push_str("      \"returnType\": ");
                write_json_string(&mut out, &fspec.return_type);
                out.push_str(",\n      \"allowedCallers\": ");
                write_json_string(&mut out, fspec.allowed_callers.as_str());
                out.push_str(",\n      \"requiresUserActivation\": ");
                out.push_str(if fspec.requires_user_activation { "true" } else { "false" });
                if !fspec.args.is_empty() || !fspec.required_args.is_empty() {
                    out.push_str(",\n      \"args\": {\n        \"type\": \"object\"");
                    if !fspec.required_args.is_empty() {
                        out.push_str(",\n        \"required\": [");
                        for (ri, rname) in fspec.required_args.iter().enumerate() {
                            if ri > 0 {
                                out.push_str(", ");
                            }
                            write_json_string(&mut out, rname);
                        }
                        out.push(']');
                    }
                    out.push_str(",\n        \"additionalProperties\": ");
                    out.push_str(if fspec.allow_additional_args { "true" } else { "false" });
                    if !fspec.args.is_empty() {
                        out.push_str(",\n        \"properties\": {");
                        for (ai, (aname, atype)) in fspec.args.iter().enumerate() {
                            if ai > 0 {
                                out.push(',');
                            }
                            out.push_str("\n          ");
                            write_json_string(&mut out, aname);
                            out.push_str(": ");
                            match atype {
                                PropType::String => {
                                    out.push_str("{ \"$ref\": \"#/$defs/DynamicString\" }");
                                }
                                PropType::Number => {
                                    out.push_str("{ \"$ref\": \"#/$defs/DynamicNumber\" }");
                                }
                                PropType::Integer => {
                                    out.push_str("{ \"$ref\": \"#/$defs/DynamicInteger\" }");
                                }
                                PropType::Boolean => {
                                    out.push_str("{ \"$ref\": \"#/$defs/DynamicBoolean\" }");
                                }
                                PropType::Enum(vals) => {
                                    out.push_str(
                                        "{ \"oneOf\": [{ \"type\": \"string\", \"enum\": [",
                                    );
                                    for (vi, v) in vals.iter().enumerate() {
                                        if vi > 0 {
                                            out.push_str(", ");
                                        }
                                        write_json_string(&mut out, v);
                                    }
                                    out.push_str("] }, { \"$ref\": \"#/$defs/DataBinding\" }] }");
                                }
                                PropType::Array => {
                                    out.push_str("{ \"oneOf\": [{ \"type\": \"array\" }, { \"$ref\": \"#/$defs/DataBinding\" }] }");
                                }
                                PropType::Object => {
                                    out.push_str("{ \"oneOf\": [{ \"type\": \"object\" }, { \"$ref\": \"#/$defs/DataBinding\" }] }");
                                }
                                PropType::Any => {
                                    out.push_str("{}");
                                }
                            }
                        }
                        out.push_str("\n        }");
                    }
                    out.push_str("\n      }");
                }
                out.push_str("\n    }");
            }
            out.push_str("\n  }");
        }
        out.push_str("\n}\n");
        out
    }
}

/// Registry of custom A2UI catalogs available during a compile or session.
#[derive(Clone, Debug, Default)]
pub struct CatalogRegistry {
    catalogs: BTreeMap<String, CatalogSchema>,
    native_views_catalog: Option<CatalogSchema>,
}

impl CatalogRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a parsed [`CatalogSchema`] under its `catalog_id`.
    pub fn register(&mut self, schema: CatalogSchema) {
        self.catalogs.insert(schema.catalog_id.clone(), schema);
    }

    /// Parses and registers a `catalog.json` document under `catalog_id`.
    pub fn register_json(
        &mut self,
        catalog_id: impl Into<String>,
        json: &str,
    ) -> Result<(), String> {
        let mut schema = CatalogSchema::from_json(json)?;
        schema.catalog_id = catalog_id.into();
        self.register(schema);
        Ok(())
    }

    /// Overrides the auto-discovered `native_views` catalog for this registry.
    pub fn set_native_views_catalog(&mut self, schema: CatalogSchema) {
        self.native_views_catalog = Some(schema);
    }

    /// Looks up a registered catalog by ID.
    pub fn get(&self, catalog_id: &str) -> Option<&CatalogSchema> {
        self.catalogs.get(catalog_id)
    }

    /// Returns the overridden `native_views` catalog, if set.
    pub fn native_views_catalog(&self) -> Option<&CatalogSchema> {
        self.native_views_catalog.as_ref()
    }
}

/// Resolves the active [`CatalogSchema`] for a surface's `createSurface.catalogId`.
pub fn resolve_surface_catalog(
    catalog_id: Option<&str>,
    opts: &CompileOptions<'_>,
) -> Result<CatalogSchema, String> {
    let Some(raw_id) = catalog_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(CatalogSchema::basic());
    };
    if is_basic_catalog_id(raw_id) {
        return Ok(CatalogSchema::basic());
    }
    if let Some(reg) = opts.catalogs {
        if let Some(found) = reg.get(raw_id) {
            return Ok(found.clone());
        }
        if is_aether_native_views_catalog_id(raw_id) {
            if let Some(nv) = reg.native_views_catalog() {
                return Ok(nv.clone());
            }
        }
    }
    if is_minimal_catalog_id(raw_id) {
        return Ok(CatalogSchema::minimal(raw_id));
    }
    if is_aether_native_views_catalog_id(raw_id) {
        return Ok(discover_native_views_catalog_for_opts(opts));
    }
    if let Some(schema) = try_load_catalog_from_disk(raw_id, opts)? {
        return Ok(schema);
    }
    Err(format!("catalog '{raw_id}' is not registered and could not be loaded"))
}

/// Returns the catalog of all registered Aether `native_views` available to the
/// current compilation (used both when `catalogId` is `/dist/a2ui/catalog.json`
/// and when Permissive Mode checks whether an unlisted component can be rescued).
pub fn discover_native_views_catalog_for_opts(opts: &CompileOptions<'_>) -> CatalogSchema {
    if let Some(reg) = opts.catalogs {
        if let Some(nv) = reg.native_views_catalog() {
            return nv.clone();
        }
        if let Some(nv) = reg.get(AETHER_NATIVE_VIEWS_CATALOG_PATH) {
            return nv.clone();
        }
    }
    let file_parent = Path::new(opts.file).parent().filter(|p| !p.as_os_str().is_empty());
    let base = opts.base_dir.or(file_parent);
    discover_native_views_catalog(base)
}

/// Builds the Aether Native Views [`CatalogSchema`] for the app at (or above)
/// `base_dir`, mirroring how `tools/native_view_packages.py` resolves the
/// packages an app actually ships:
///
/// 1. Without a `native_views` key in `aether_app_config.json`, every folder in `src/native_views/`
///    is a package (with or without a manifest).
/// 2. With a `native_views` object, only the listed packages are: `@aether/*` version ranges
///    resolve to the first-party `native_views/<name>/` tree, and path entries (`./x`, `../x`,
///    `{"path": ...}`) resolve against the app.
/// 3. Single-file `src/native_views/<Component>.html` (or `.js` / `.tsx`) views the dev server
///    registers are added as permissive components.
/// 4. Packages the Rust side cannot resolve itself (git / npm sources) are filled in from a
///    `dist/a2ui/catalog.json` that `aether build` staged.
///
/// Freshly scanned manifests always win over the staged catalog, so editing a
/// manifest takes effect without a rebuild. Unlisted first-party packages are
/// never included: the runtime does not register them, so rescuing them in
/// Permissive Mode would render nothing.
pub fn discover_native_views_catalog(base_dir: Option<&Path>) -> CatalogSchema {
    let mut schema = CatalogSchema {
        catalog_id: AETHER_NATIVE_VIEWS_CATALOG_PATH.to_string(),
        includes_basic: true,
        components: BTreeMap::new(),
        functions: BTreeMap::new(),
    };
    let app_root = find_app_root(base_dir);
    let config = read_app_config(&app_root);
    let declared = config.as_ref().and_then(|cfg| {
        Doc::parse(cfg).ok().and_then(|doc| {
            let root = doc.roots().next().filter(Value::is_object)?;
            let nv = root.get("native_views")?;
            // A non-object `native_views` is a config error the Python resolver
            // reports; resolve nothing rather than guessing.
            if !nv.is_object() {
                return Some(Vec::new());
            }
            Some(
                nv.members()
                    .map(|(k, v)| {
                        let path = v
                            .get("path")
                            .and_then(|p| p.as_str())
                            .map(str::to_string)
                            .or_else(|| {
                                (k.starts_with("./") || k.starts_with("../")).then(|| k.to_string())
                            });
                        (k.to_string(), path)
                    })
                    .collect::<Vec<(String, Option<String>)>>(),
            )
        })
    });

    match declared {
        None => {
            scan_package_dirs(&app_root.join("src/native_views"), &mut schema.components);
        }
        Some(entries) => {
            for (key, path) in entries {
                let pkg_dir = if let Some(rel) = path {
                    Some(app_root.join(rel))
                } else if let Some(short) = key.strip_prefix(FIRST_PARTY_SCOPE) {
                    find_first_party_package(&app_root, short)
                } else {
                    None
                };
                if let Some(dir) = pkg_dir {
                    if let Some(spec) = load_package_spec(&dir) {
                        schema.components.insert(spec.name.clone(), spec);
                    }
                }
            }
        }
    }

    scan_single_file_views(&app_root.join("src/native_views"), &mut schema.components);

    let staged = app_root.join("dist/a2ui/catalog.json");
    if let Ok(text) = std::fs::read_to_string(&staged) {
        if catalog_generator(&text).as_deref() != Some(COMPILER_CATALOG_GENERATOR) {
            if let Ok(parsed) = CatalogSchema::from_json(&text) {
                for (k, v) in parsed.components {
                    schema.components.entry(k).or_insert(v);
                }
            }
        }
    }

    schema
}

/// The nearest directory at or above `base_dir` holding an
/// `aether_app_config.json`, else `$AETHER_PROJECT_ROOT`, else `base_dir`,
/// else the working directory.
fn find_app_root(base_dir: Option<&Path>) -> PathBuf {
    if let Some(base) = base_dir {
        for dir in base.ancestors() {
            if dir.join("aether_app_config.json").is_file() {
                return dir.to_path_buf();
            }
        }
    }
    if let Ok(proj) = std::env::var("AETHER_PROJECT_ROOT") {
        let proj = PathBuf::from(proj);
        if proj.join("aether_app_config.json").is_file() {
            return proj;
        }
    }
    base_dir.map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."))
}

fn read_app_config(app_root: &Path) -> Option<String> {
    std::fs::read_to_string(app_root.join("aether_app_config.json")).ok()
}

/// Locates first-party package `short` (`lottie` for `@aether/lottie`) under
/// `$AETHER_ROOT/native_views/` or a `native_views/` directory in an ancestor
/// of the app (the Aether tree the app lives in).
fn find_first_party_package(app_root: &Path, short: &str) -> Option<PathBuf> {
    if short.is_empty() || short.contains(['/', '\\']) || short.starts_with('.') {
        return None;
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(aroot) = std::env::var("AETHER_ROOT") {
        roots.push(PathBuf::from(aroot).join("native_views"));
    }
    roots.extend(app_root.ancestors().map(|a| a.join("native_views")));
    roots
        .into_iter()
        .map(|r| r.join(short))
        .find(|dir| dir.join("aether_native_view.json").is_file())
}

/// Loads the spec of the package in `dir`: its manifest when present, else an
/// implicit (permissive) component named after the folder.
fn load_package_spec(dir: &Path) -> Option<ComponentSpec> {
    match std::fs::read_to_string(dir.join("aether_native_view.json")) {
        Ok(text) => ComponentSpec::from_native_view_manifest_str(&text),
        Err(_) if dir.is_dir() => {
            let folder = dir.file_name()?.to_str()?;
            is_component_name(folder).then(|| ComponentSpec::permissive(folder))
        }
        Err(_) => None,
    }
}

/// Every non-hidden folder of `dir` is a package (`native_views` absent from
/// the app config).
fn scan_package_dirs(dir: &Path, out: &mut BTreeMap<String, ComponentSpec>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let hidden = path.file_name().and_then(|s| s.to_str()).map_or(true, |n| n.starts_with('.'));
        if hidden || !path.is_dir() {
            continue;
        }
        if let Some(spec) = load_package_spec(&path) {
            out.insert(spec.name.clone(), spec);
        }
    }
}

/// Single-file views (`src/native_views/<Component>.html`, `.js`, ...) the dev
/// server registers as SSR templates.
fn scan_single_file_views(dir: &Path, out: &mut BTreeMap<String, ComponentSpec>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !matches!(ext, "html" | "htm" | "tsx" | "ts" | "js" | "mjs") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if !is_implicit_component_name(stem) {
            continue;
        }
        out.entry(stem.to_string()).or_insert_with(|| ComponentSpec::permissive(stem));
    }
}

/// The top-level `x-aether-generator` of a catalog document, if any.
fn catalog_generator(text: &str) -> Option<String> {
    let doc = Doc::parse(text).ok()?;
    let root = doc.roots().next().filter(Value::is_object)?;
    root.get("x-aether-generator").and_then(|v| v.as_str()).map(str::to_string)
}

/// Generates and writes `<dist_dir>/a2ui/catalog.json` from the app's resolved
/// and local `native_views/`. Rewrites the file only when its content changes.
pub fn write_native_views_catalog(app_root: &Path, dist_dir: &Path) -> std::io::Result<PathBuf> {
    let schema = discover_native_views_catalog(Some(app_root));
    let out_dir = dist_dir.join("a2ui");
    std::fs::create_dir_all(&out_dir)?;
    let out_path = out_dir.join("catalog.json");
    let json = schema.to_json();
    if std::fs::read_to_string(&out_path).ok().as_deref() != Some(json.as_str()) {
        std::fs::write(&out_path, json)?;
    }
    Ok(out_path)
}

/// Keeps `<dist_dir>/a2ui/catalog.json` current: (re)generates it when it is
/// missing or was written by this crate, and leaves a catalog staged by
/// `aether build` (`native_view_packages.py`, which also resolves git / npm
/// packages) alone. Returns the path when this call owns the file.
pub fn refresh_native_views_catalog(
    app_root: &Path,
    dist_dir: &Path,
) -> std::io::Result<Option<PathBuf>> {
    let out_path = dist_dir.join("a2ui/catalog.json");
    if let Ok(existing) = std::fs::read_to_string(&out_path) {
        if catalog_generator(&existing).as_deref() != Some(COMPILER_CATALOG_GENERATOR) {
            return Ok(None);
        }
    }
    write_native_views_catalog(app_root, dist_dir).map(Some)
}

/// Loads a request- or surface-specific `catalog.json` named by a relative
/// `catalogId`. The id comes from the agent's `createSurface` message, so it is
/// confined to `.json` files inside the app (`base_dir`) or beside the surface
/// file: absolute paths outside those roots and `..` components are refused.
fn try_load_catalog_from_disk(
    catalog_id: &str,
    opts: &CompileOptions<'_>,
) -> Result<Option<CatalogSchema>, String> {
    // Remote URLs (unless mapped in `opts.catalogs` or the standard basic/aether
    // catalog aliases) are not fetched over the network at compile time.
    if catalog_id.contains("://") {
        return Ok(None);
    }
    if !catalog_id.ends_with(".json") {
        return Ok(None);
    }
    let rel = Path::new(catalog_id.trim_start_matches('/'));
    if rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Ok(None);
    }
    let mut roots: Vec<&Path> = Vec::new();
    if let Some(base) = opts.base_dir {
        roots.push(base);
    }
    if let Some(file_parent) = Path::new(opts.file).parent().filter(|p| !p.as_os_str().is_empty()) {
        roots.push(file_parent);
    }
    if roots.is_empty() {
        roots.push(Path::new("."));
    }
    for root in roots {
        let path = root.join(rel);
        if path.is_file() {
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("failed to read catalog '{}': {e}", path.display()))?;
            let mut schema = CatalogSchema::from_json(&text)
                .map_err(|e| format!("catalog '{}': {e}", path.display()))?;
            schema.catalog_id = catalog_id.to_string();
            return Ok(Some(schema));
        }
    }
    Ok(None)
}
