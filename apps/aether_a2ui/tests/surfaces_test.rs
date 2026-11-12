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

//! Every A2UI surface the demo serves from `src/` compiles without errors.

use aether_common::{DiagnosticSeverity, DiagnosticSink};

fn surfaces(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("src dir").flatten() {
        let p = entry.path();
        if p.is_dir() {
            surfaces(&p, out);
        } else if aether_a2ui_compiler::is_a2ui_source(&p.to_string_lossy()) {
            out.push(p);
        }
    }
}

#[test]
fn every_surface_compiles() {
    // `A2UI_APP_SRC` (set by the BUILD rule) is relative to the workspace root.
    let rel = std::env::var("A2UI_APP_SRC").expect("A2UI_APP_SRC");
    let root = std::path::PathBuf::from(std::env::var("TEST_SRCDIR").expect("TEST_SRCDIR"));
    let src = std::env::var("TEST_WORKSPACE")
        .map(|ws| root.join(ws).join(&rel))
        .ok()
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| root.join(&rel));
    let mut files = Vec::new();
    surfaces(&src, &mut files);
    assert!(files.len() >= 4, "found {files:?}");
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let name = file.to_string_lossy().to_string();
        let opts = aether_a2ui_compiler::CompileOptions { file: &name, ..Default::default() };
        let mut sink = DiagnosticSink::new();
        let screen = aether_a2ui_compiler::compile(&text, &opts, &mut sink);
        assert!(screen.is_some(), "{name}");
        let errors: Vec<_> =
            sink.diagnostics.iter().filter(|d| d.severity >= DiagnosticSeverity::Warning).collect();
        assert!(errors.is_empty(), "{name}: {errors:#?}");
    }
}
