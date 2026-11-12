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

//! Printing (plan items 4.2 and 4.3): a folded tree becomes text through
//! `oxc_codegen` and nothing else. The printer owns precedence and
//! parentheses, quoting and escaping, and the two HTML rules a script that
//! is inlined into a page has to respect: `</script` is broken in every
//! string and template it prints, and U+2028/U+2029 are spelled out in
//! strings. (`<!--` is the fold's, see `script/shapes.rs`.)
//!
//! Comments are off: the trees printed here are built from copies that
//! carry the source's spans but not its text, and a comment printed from
//! the wrong text would be worse than none.

use super::super::*;
use super::shapes::Shapes;
use oxc_allocator::Vec as ArenaVec;
use oxc_codegen::{Codegen, CodegenOptions, CommentOptions, IndentChar};

/// `body` as the text of a program: one statement per line, the last
/// without a trailing newline, every line indented `depth` levels (two
/// spaces each, the style of the static prelude text a module piece sits
/// beside).
pub(super) fn program_text<'a>(
    sh: Shapes<'a>,
    body: ArenaVec<'a, Statement<'a>>,
    depth: u32,
) -> String {
    let program = sh.program(body);
    let mut code = Codegen::new().with_options(options(depth)).build(&program).code;
    let trimmed = code.trim_end().len();
    code.truncate(trimmed);
    code
}

/// `body` as compact program text: `oxc_codegen`'s `minify`, which removes
/// whitespace and nothing else -- no name is changed and no expression
/// rewritten -- so the text runs exactly as [`program_text`]'s does. What the
/// script module ships as, on the web inline in the page and on Android and
/// iOS into Boa: nobody reads it there, and every byte is paid for on every
/// load.
pub(super) fn compact_program_text<'a>(
    sh: Shapes<'a>,
    body: ArenaVec<'a, Statement<'a>>,
) -> String {
    let program = sh.program(body);
    terminated(Codegen::new().with_options(compact_options()).build(&program).code)
}

/// Static script text (the prelude pieces in `src/prelude_head.js` and
/// `src/prelude.js`) reprinted as [`compact_program_text`] prints: parsed as
/// a module and printed with `minify`. Text that does not parse on its own
/// is returned trimmed, as it is.
pub(super) fn compact_static_text(text: &str) -> String {
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, text, oxc_span::SourceType::mjs()).parse();
    if parsed.panicked || !parsed.diagnostics.is_empty() {
        return terminated(text.to_string());
    }
    terminated(Codegen::new().with_options(compact_options()).build(&parsed.program).code)
}

/// Compact text trimmed and ending in `;`, so pieces printed apart can be
/// joined with nothing between them (an extra `;` after a declaration's `}`
/// is an empty statement).
fn terminated(mut code: String) -> String {
    let trimmed = code.trim_end().len();
    code.truncate(trimmed);
    if !code.is_empty() && !code.ends_with(';') {
        code.push(';');
    }
    code
}

fn compact_options() -> CodegenOptions {
    CodegenOptions {
        comments: CommentOptions::disabled(),
        minify: true,
        ..CodegenOptions::default()
    }
}

fn options(depth: u32) -> CodegenOptions {
    CodegenOptions {
        comments: CommentOptions::disabled(),
        indent_char: IndentChar::Space,
        indent_width: 2,
        initial_indent: depth,
        ..CodegenOptions::default()
    }
}
