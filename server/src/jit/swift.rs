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

/// Compiles a SwiftUI (`.swift`) layout in-process using
/// `aether_swift_compiler` (`compilers/swiftui`), populating any referenced
/// i18n catalog messages on the resulting `UIScreen`.
pub fn compile_swift_in_process(
    code: &str,
    layout_path: &std::path::Path,
    resolve_dir: Option<&std::path::Path>,
    profile: aether_web_ssr::CompilerProfile,
    scripting: bool,
) -> Result<(Vec<u8>, u64), String> {
    use aether_swift_compiler::diag::{SwiftCompilerProfile, SwiftDiagnosticSink};
    use aether_swift_compiler::{compile_swift_str, SwiftCompileOptions};

    let t_start = std::time::Instant::now();
    let swift_profile = match profile {
        aether_web_ssr::CompilerProfile::Strict => SwiftCompilerProfile::Strict,
        aether_web_ssr::CompilerProfile::Permissive => SwiftCompilerProfile::Permissive,
        aether_web_ssr::CompilerProfile::Parity => SwiftCompilerProfile::Parity,
    };
    let opts = SwiftCompileOptions {
        profile: swift_profile,
        scripting,
        resolve_dir: resolve_dir.map(|p| p.to_path_buf()),
        ..Default::default()
    };
    let mut sink = SwiftDiagnosticSink::new();
    let mut bytes = compile_swift_str(code, layout_path, &opts, &mut sink)
        .map_err(|e| format!("SwiftUI Compile Error:\n{}", e))?;
    let catalog_bundle = crate::config::get_cached_catalog_bundle();
    crate::jit::kotlin::populate_kotlin_screen_messages(&mut bytes, None, &catalog_bundle);
    let compile_latency = t_start.elapsed().as_micros() as u64;
    Ok((bytes, compile_latency))
}
