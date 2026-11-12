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

//! The binding language: the expressions inside JSX -- text, attributes,
//! styles, render conditions, list filters -- as the clients evaluate them.
//! [`vocab`] defines the language: every operation with its spelling, its
//! arguments, its meaning and the conformance cases that pin the meaning on
//! every evaluator. [`lower`] turns an `oxc` expression into the CEL `Expr`
//! message the wire carries, substituting props and constants through the
//! scope [`frames`] the compiler pushes (plan item 3.4) and looking every
//! call up in the table (`lower/calls.rs`).

pub(crate) mod const_fold;
pub mod frames;
pub mod lower;
pub mod vocab;
