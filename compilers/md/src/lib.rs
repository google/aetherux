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

//! lib.rs
//! Markdown to Aether Protobuf UI Screen Compiler and Documentation Generator.

// Pure compiler: parses text, emits protos. It has never needed `unsafe`, so
// this locks that in rather than leaving it to convention.
#![forbid(unsafe_code)]

pub mod compiler;
pub mod doc_shell;
pub mod mermaid;

pub use compiler::*;
pub use doc_shell::*;
pub use mermaid::*;
