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

//! The entry-point shapes the in-crate tests are written against: thin
//! wrappers over [`compile`] that default to trusted, `parity`, scripting
//! on. Tests outside the crate call [`compile`] itself. `lower.rs`
//! re-exports everything here, so `lib.rs`'s tests reach it as
//! `crate::lower::test_support::*`.
#![cfg(test)]

use super::*;

fn options(profile: CompilerProfile, scripting: bool, trusted: bool) -> CompileOptions<'static> {
    CompileOptions {
        profile,
        scripting,
        trust: if trusted { Trust::Trusted } else { Trust::Untrusted },
        resolve_dir: None,
        initial_state: None,
        component_libraries: &[],
    }
}

pub(crate) fn compile_tsx_with_sink(
    source: &str,
    file_path: &Path,
    sink: &mut DiagnosticSink,
) -> Result<Vec<u8>, ()> {
    compile_tsx_with_sink_profile_scripting_and_trust(
        source,
        file_path,
        sink,
        CompilerProfile::Parity,
        true,
        true,
    )
}

pub(crate) fn compile_tsx_with_sink_and_profile(
    source: &str,
    file_path: &Path,
    sink: &mut DiagnosticSink,
    profile: CompilerProfile,
) -> Result<Vec<u8>, ()> {
    compile_tsx_with_sink_profile_scripting_and_trust(source, file_path, sink, profile, true, true)
}

pub(crate) fn compile_tsx_with_sink_profile_and_scripting(
    source: &str,
    file_path: &Path,
    sink: &mut DiagnosticSink,
    profile: CompilerProfile,
    scripting: bool,
) -> Result<Vec<u8>, ()> {
    compile_tsx_with_sink_profile_scripting_and_trust(
        source, file_path, sink, profile, scripting, true,
    )
}

/// What an in-memory source may read: nothing, as in [`compile_str`].
fn no_files() -> MemoryFileResolver {
    MemoryFileResolver::new(HashMap::new())
}

pub(crate) fn compile_tsx_with_sink_profile_scripting_and_trust(
    source: &str,
    file_path: &Path,
    sink: &mut DiagnosticSink,
    profile: CompilerProfile,
    scripting: bool,
    trusted: bool,
) -> Result<Vec<u8>, ()> {
    let src = Source::Text { text: source, path: file_path };
    compile(src, &no_files(), &options(profile, scripting, trusted), sink).map_err(|_| ())
}

pub(crate) fn compile_tsx_to_protobuf_with_profile(
    source: &str,
    profile: CompilerProfile,
) -> Result<Vec<u8>, String> {
    compile_tsx_to_protobuf_with_profile_and_scripting(source, profile, true)
}

pub(crate) fn compile_tsx_to_protobuf_with_profile_and_scripting(
    source: &str,
    profile: CompilerProfile,
    scripting: bool,
) -> Result<Vec<u8>, String> {
    let mut sink = DiagnosticSink::new();
    let src = Source::Text { text: source, path: Path::new("in_memory.tsx") };
    compile(src, &no_files(), &options(profile, scripting, true), &mut sink)
        .map_err(|e| e.describe(&sink))
}

pub(crate) fn compile_tsx_file_with_sink_and_profile(
    file_path: &str,
    resolve_dir: Option<&str>,
    initial_state: Option<&serde_json::Value>,
    resolver: &dyn FileResolver,
    profile: CompilerProfile,
    sink: &mut DiagnosticSink,
) -> Result<Vec<u8>, ()> {
    let opts = CompileOptions {
        profile,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: resolve_dir.map(Path::new),
        initial_state,
        component_libraries: &[],
    };
    compile(Source::File { path: Path::new(file_path) }, resolver, &opts, sink).map_err(|_| ())
}

pub(crate) fn compile_tsx_file_to_protobuf_with_resolve_dir(
    file_path: &str,
    resolve_dir: Option<&str>,
    initial_state: Option<&serde_json::Value>,
    resolver: &dyn FileResolver,
) -> Result<Vec<u8>, String> {
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: resolve_dir.map(Path::new),
        initial_state,
        component_libraries: &[],
    };
    compile(Source::File { path: Path::new(file_path) }, resolver, &opts, &mut sink)
        .map_err(|e| e.describe(&sink))
}

/// A script the compiler printed compact (the script module), re-printed
/// the way it reads: `oxc_codegen` without `minify`, two-space indent,
/// double quotes. Tests assert on this form, so they read as the code does;
/// text that does not parse is returned as it is.
pub(crate) fn readable_js(text: &str) -> String {
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, text, oxc_span::SourceType::mjs()).parse();
    if parsed.panicked || !parsed.diagnostics.is_empty() {
        return text.to_string();
    }
    let options = oxc_codegen::CodegenOptions {
        comments: oxc_codegen::CommentOptions::disabled(),
        indent_char: oxc_codegen::IndentChar::Space,
        indent_width: 2,
        ..oxc_codegen::CodegenOptions::default()
    };
    let code = oxc_codegen::Codegen::new().with_options(options).build(&parsed.program).code;
    untemplate(&code)
}

/// Every template literal of `code` without a substitution, quote, backslash
/// or line break respelled as the double-quoted string it equals: the
/// compact printer spells strings as templates, the tests as strings.
fn untemplate(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut quote: Option<char> = None;
    let mut chars = code.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' {
                if let Some((_, n)) = chars.next() {
                    out.push(n);
                }
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                out.push(c);
            }
            '`' => {
                let rest = &code[i + 1..];
                match rest.find('`') {
                    Some(end)
                        if !rest[..end].contains("${")
                            && !rest[..end].contains(['"', '\\', '\n']) =>
                    {
                        out.push('"');
                        out.push_str(&rest[..end]);
                        out.push('"');
                        for _ in 0..rest[..end].chars().count() + 1 {
                            chars.next();
                        }
                    }
                    _ => {
                        quote = Some('`');
                        out.push(c);
                    }
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// The names a script module publishes on `Aether.helpers`: the bindings of
/// its `Object.assign(__ae_g.Aether.helpers, {...})` and each name it
/// publishes on its own (`__ae_g.Aether.helpers["k"] = k`), in order.
pub(crate) fn published_helpers(module: impl AsRef<str>) -> Vec<String> {
    let readable = readable_js(module.as_ref());
    let mut names = Vec::new();
    if let Some(start) = readable.find("Object.assign(__ae_g.Aether.helpers, {") {
        let rest = &readable[start + "Object.assign(__ae_g.Aether.helpers, {".len()..];
        if let Some(end) = rest.find('}') {
            for entry in rest[..end].split(',') {
                let name = entry.split(':').next().unwrap_or("").trim().trim_matches('"');
                if !name.is_empty() {
                    names.push(name.to_string());
                }
            }
        }
    }
    let mut rest = readable.as_str();
    while let Some(i) = rest.find("__ae_g.Aether.helpers[\"") {
        rest = &rest[i + "__ae_g.Aether.helpers[\"".len()..];
        if let Some(end) = rest.find('"') {
            names.push(rest[..end].to_string());
        }
    }
    names
}
