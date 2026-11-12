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

//! `try` / `catch` / `finally` in a handler, lowered onto the continuations
//! the commands already have; there is no `TRY` or `THROW` on the wire
//! (Tier 3 design §3D.3).
//!
//! - **No `await` in the block.** Typed commands do not throw, so the block's commands run, the
//!   `catch` never does and is dropped, and the `finally` runs after them; the statements after the
//!   `try` follow as usual.
//! - **One `await` in the block**, at its top level, in a handler's top-level list: `try { A;
//!   [const x =] await C; B } catch (e) { D } finally { F } rest` is `A`, then `C` with
//!   `on_success: [B, F, rest]` and `on_error: [D, F, rest]`. Without a `catch` a rejection still
//!   runs the `finally` and then ends the handler: `on_error: [F]`. The `finally` and the rest are
//!   copied into both lists, which is cheap.
//!
//! Anything else -- several `await`s sharing one `catch`, a `return`,
//! `throw`, `break` or `continue` in any part, a `try` nested where the rest
//! of the handler would run before the continuation -- has no typed form and
//! the handler runs as a script, as before.

use super::*;
use oxc_ast_visit::{walk, Visit};

/// The `catch` and `finally` of a `try` whose block is being lowered, and
/// the statements after the `try`: what the block's one `await` takes into
/// its continuations ([`Lowerer::lower_await_continuation`]).
#[derive(Clone, Copy)]
pub(super) struct PendingTry<'a> {
    pub(super) handler: Option<&'a CatchClause<'a>>,
    pub(super) finalizer: Option<&'a [Statement<'a>]>,
    pub(super) after: &'a [Statement<'a>],
    /// Whether the block's `await` took the tail.
    pub(super) taken: bool,
}

/// How a `try` statement lowered.
pub(super) enum TryLowered {
    /// Its block had no `await`: the statements after it still need
    /// lowering.
    Inline,
    /// Its `await` took the statements after it into its continuations.
    TookRest,
}

impl<'a> Lowerer<'a> {
    /// Lowers `try_stmt`, followed in its list by `after` (see the module
    /// doc), or `None` when it has no typed form. `top`: the list is the
    /// handler's own, where an `await` may take the rest of it.
    pub(super) fn lower_try_statement(
        &mut self,
        try_stmt: &'a TryStatement<'a>,
        after: &'a [Statement<'a>],
        top: bool,
        cmds: &mut Vec<Command>,
    ) -> Option<TryLowered> {
        let block = try_stmt.block.body.as_slice();
        let handler = try_stmt.handler.as_deref();
        let finalizer = try_stmt.finalizer.as_ref().map(|f| f.body.as_slice());
        let parts = [Some(block), handler.map(|h| h.body.body.as_slice()), finalizer];
        if parts.iter().flatten().any(|stmts| completes_abruptly(stmts)) {
            return None;
        }
        match count_awaits(block) {
            0 => {
                // Typed commands do not throw: the `catch` never runs.
                if !self.scoped_statements_to_commands(block, cmds, top) {
                    return None;
                }
                if let Some(finalizer) = finalizer {
                    if !self.scoped_statements_to_commands(finalizer, cmds, top) {
                        return None;
                    }
                }
                Some(TryLowered::Inline)
            }
            // The one `await` is a statement of the block itself, not of a
            // callback nested in it, whose continuation runs elsewhere.
            1 if top
                && self.walk.in_loop_body == 0
                && block.iter().any(|stmt| Self::awaited_call(stmt).is_some()) =>
            {
                let outer = self.walk.pending_try.replace(PendingTry {
                    handler,
                    finalizer,
                    after,
                    taken: false,
                });
                let ok = self.scoped_statements_to_commands(block, cmds, top);
                // Not taken: the `await` was somewhere no continuation takes
                // the rest from.
                let taken = self.walk.pending_try.is_some_and(|p| p.taken);
                self.walk.pending_try = outer;
                (ok && taken).then_some(TryLowered::TookRest)
            }
            _ => None,
        }
    }

    /// The tail a pending `try` adds to an `await`'s continuations (see the
    /// module doc): `F` and the rest after a success, `F` and -- when the
    /// `try` has a `catch` -- the rest after a rejection. False when a part
    /// has no typed form.
    pub(super) fn lower_pending_try_tail(
        &mut self,
        pending: PendingTry<'a>,
        on_success: &mut Vec<Command>,
        on_error: &mut Vec<Command>,
    ) -> bool {
        for (list, catches) in [(on_success, true), (on_error, pending.handler.is_some())] {
            if let Some(finalizer) = pending.finalizer {
                if !self.scoped_statements_to_commands(finalizer, list, true) {
                    return false;
                }
            }
            if catches && !self.scoped_statements_to_commands(pending.after, list, true) {
                return false;
            }
        }
        true
    }
}

/// Whether `stmts` -- not counting the functions nested in them -- hold a
/// `return`, `throw`, `break` or `continue`, which leave a `try` around its
/// tail.
fn completes_abruptly(stmts: &[Statement<'_>]) -> bool {
    #[derive(Default)]
    struct Finder {
        found: bool,
    }
    impl<'a> Visit<'a> for Finder {
        fn visit_return_statement(&mut self, _: &ReturnStatement<'a>) {
            self.found = true;
        }
        fn visit_throw_statement(&mut self, _: &ThrowStatement<'a>) {
            self.found = true;
        }
        fn visit_break_statement(&mut self, _: &BreakStatement<'a>) {
            self.found = true;
        }
        fn visit_continue_statement(&mut self, _: &ContinueStatement<'a>) {
            self.found = true;
        }
        fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}
    }
    let mut finder = Finder::default();
    for stmt in stmts {
        finder.visit_statement(stmt);
    }
    finder.found
}

/// The `await` expressions in `stmts`, nested functions included (an
/// `await` there is not the block's, but makes its shape unclear).
fn count_awaits(stmts: &[Statement<'_>]) -> usize {
    #[derive(Default)]
    struct Counter {
        n: usize,
    }
    impl<'a> Visit<'a> for Counter {
        fn visit_await_expression(&mut self, expr: &AwaitExpression<'a>) {
            self.n += 1;
            walk::walk_await_expression(self, expr);
        }
    }
    let mut counter = Counter::default();
    for stmt in stmts {
        counter.visit_statement(stmt);
    }
    counter.n
}
