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

//! Diagnostic codes (`A2UI1xxx`) and reporting helpers.

use aether_common::{AetherDiagnostic, DiagnosticSink};

/// Every finding the A2UI compiler reports. Codes are stable: tooling and
/// tests match on them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// The input is not valid JSON / JSONL.
    InvalidJson,
    /// A message is not a JSON object.
    NotAMessage,
    /// `version` is missing or not `v1.0`.
    UnsupportedVersion,
    /// A message is missing a required field.
    MalformedMessage,
    /// A message kind a compiled surface cannot honor (live RPCs).
    UnsupportedMessage,
    /// An unknown field (message or component) that is ignored.
    UnknownField,
    /// `createSurface` for an id that already exists.
    DuplicateSurface,
    /// An update for a surface that was never created.
    UnknownSurface,
    /// A surface names a catalog other than the v1.0 basic catalog.
    UnknownCatalog,
    /// A component without an id or type.
    MalformedComponent,
    /// A component type outside the v1.0 basic catalog.
    UnknownComponent,
    /// A referenced component id was never defined.
    MissingComponent,
    /// A component is referenced more than once (A2UI trees are trees).
    SharedComponent,
    /// A component references itself through its descendants.
    ComponentCycle,
    /// No surface has a `root` component.
    MissingRoot,
    /// `updateDataModel` into a list element.
    DataInsideList,
    /// A dynamic value or function call that cannot be lowered.
    UnsupportedExpression,
    /// A property value outside its enum.
    InvalidProperty,
    /// Nesting beyond the compiler's depth limit.
    TooDeep,
    /// A two-way binding that cannot write back (e.g. a list row field).
    ReadOnlyBinding,
    /// An `action.event` with no action endpoint configured to receive it.
    UnwiredAction,
    /// A component is placed under a parent type not in its `allowedParents`.
    UnallowedParent,
    /// A child component type is not in its parent's `allowedChildren`.
    UnallowedChild,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Code::InvalidJson => "A2UI1001",
            Code::NotAMessage => "A2UI1002",
            Code::UnsupportedVersion => "A2UI1003",
            Code::MalformedMessage => "A2UI1004",
            Code::UnsupportedMessage => "A2UI1005",
            Code::UnknownField => "A2UI1006",
            Code::DuplicateSurface => "A2UI1007",
            Code::UnknownSurface => "A2UI1008",
            Code::UnknownCatalog => "A2UI1009",
            Code::MalformedComponent => "A2UI1010",
            Code::UnknownComponent => "A2UI1011",
            Code::MissingComponent => "A2UI1012",
            Code::SharedComponent => "A2UI1013",
            Code::ComponentCycle => "A2UI1014",
            Code::MissingRoot => "A2UI1015",
            Code::DataInsideList => "A2UI1016",
            Code::UnsupportedExpression => "A2UI1017",
            Code::InvalidProperty => "A2UI1018",
            Code::TooDeep => "A2UI1019",
            Code::ReadOnlyBinding => "A2UI1020",
            Code::UnwiredAction => "A2UI1021",
            Code::UnallowedParent => "A2UI1022",
            Code::UnallowedChild => "A2UI1023",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Code::InvalidJson => "Invalid A2UI JSON",
            Code::NotAMessage => "Not an A2UI message",
            Code::UnsupportedVersion => "Unsupported A2UI version",
            Code::MalformedMessage => "Malformed A2UI message",
            Code::UnsupportedMessage => "Unsupported A2UI message",
            Code::UnknownField => "Unknown field",
            Code::DuplicateSurface => "Duplicate surface",
            Code::UnknownSurface => "Unknown surface",
            Code::UnknownCatalog => "Unknown catalog",
            Code::MalformedComponent => "Malformed component",
            Code::UnknownComponent => "Unknown component",
            Code::MissingComponent => "Missing component",
            Code::SharedComponent => "Component referenced twice",
            Code::ComponentCycle => "Component cycle",
            Code::MissingRoot => "Missing root component",
            Code::DataInsideList => "List element update",
            Code::UnsupportedExpression => "Unsupported expression",
            Code::InvalidProperty => "Invalid property",
            Code::TooDeep => "Nesting too deep",
            Code::ReadOnlyBinding => "Read-only binding",
            Code::UnwiredAction => "Action not wired",
            Code::UnallowedParent => "Unallowed parent component",
            Code::UnallowedChild => "Unallowed child component",
        }
    }
}

pub fn error(sink: &mut DiagnosticSink, code: Code, file: &str, message: &str) {
    sink.push(AetherDiagnostic::error(code.as_str(), code.title(), message, file));
}

pub fn warning(sink: &mut DiagnosticSink, code: Code, file: &str, message: &str) {
    sink.push(AetherDiagnostic::warning(code.as_str(), code.title(), message, file));
}

pub fn component_warning(
    sink: &mut DiagnosticSink,
    code: Code,
    file: &str,
    id: &str,
    message: &str,
) {
    sink.push(
        AetherDiagnostic::warning(code.as_str(), code.title(), message, file).with_node_id(id),
    );
}

pub fn component_error(sink: &mut DiagnosticSink, code: Code, file: &str, id: &str, message: &str) {
    sink.push(AetherDiagnostic::error(code.as_str(), code.title(), message, file).with_node_id(id));
}
