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
//! High-performance TSX / JSX compiler for AetherUX emitting Google UPB Protobuf messages.

mod driver;
pub mod expr;
pub mod ffi;
pub mod fix;
pub mod limits;
pub mod lower;
mod prerender;
pub mod prescan;
pub mod resolver;
pub mod span_table;

pub extern crate aether_web_ssr;
pub use aether_web_ssr::{
    AetherDiagnostic, CompilerProfile, DiagnosticSeverity, DiagnosticSink, ScriptingSetting,
};

pub use driver::{
    compile, compile_screen, compile_screen_with_timings, compile_script, compile_str,
    compile_with_timings, extract_i18n_usage, get_layout_dependencies, is_script_global,
    screen_invariant_violations, CompileError, CompileOptions, CompiledScreen, PhaseTimings,
    Source, Trust,
};
pub use expr::lower::oxc_expr_to_proto_cel;
pub use ffi::*;
pub use fix::{fix_source, AppliedFix, FixOptions, FixOutcome};
pub use lower::ExtractedI18nUsage;
pub use lower::{
    compile_web_custom_plugin, compile_web_host_functions, compile_web_host_functions_with_resolver,
};
pub use resolver::{
    component_libraries_from_app_config, load_icons_config_from_resolve_dir,
    preload_component_libraries, preload_dependencies, scan_exported_mcp_app_uri, DiskFileResolver,
    FileResolver, KnownMcpAppsResolver, MemoryFileResolver,
};
pub use span_table::{CompactInlineFrame, CompactNodeSpan, CompactSpanTable, ModuleSourceEntry};

/// The end-to-end tests, in `tests.rs` and `tests/`: a child module, so
/// `use super::*` there sees the crate root.
#[cfg(test)]
mod tests;
