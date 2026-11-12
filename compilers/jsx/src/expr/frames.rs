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

//! The scope frames prop substitution reads through (plan item 3.4): what a
//! name in a component body stands for -- a prop's value as written at the
//! call site, a constant of the body, a parameter default -- and *where*
//! that value was written, which decides what its own names mean.
//!
//! The compiler keeps one stack of [`Frame`]s, pushed as it enters a
//! component call and that component's body and popped on the way out, and
//! one of function bodies (its `bodies`, in `lower.rs`). Neither is read
//! as a stack. A lookup walks the frames a position can see: a body's own
//! frame, then the frame binding the body's parameters, and no further --
//! a component body sees its parameters, its constants and its module, and
//! nothing of its caller's, however deep the inlining. What crosses a call
//! is a *value*: every binding carries the [`View`] its value is read in
//! ([`FrameBinding`]) -- the innermost frame and body in sight where it was
//! written -- so a value written at a call site is read at the call site,
//! and markup or an expression a route passes into a component and the
//! component renders somewhere inside its own tree is read in the route's
//! view, with the route's frames, body and module, though the component's
//! frames are on the stack beneath it. That is what replaces the dynamic
//! scoping of the old `resolve_bound_val`, which looked a name up in
//! whatever scopes happened to be innermost when the value was *used*.
//!
//! A value written in the frame's own scope (a body constant, a parameter
//! default) sees the frame itself and its body; one written elsewhere (a
//! passed prop) sees the call site. [`follow`] resolves a name through a
//! chain of such bindings -- `<Leaf v={val} />` inside `<Mid val={x} />`
//! inside a body declaring `x` -- each step moving to the view the value
//! was written in, which is what makes substitution well-founded without a
//! "does it name itself" check at every consumer.

use oxc_ast::ast::{Expression, JSXChild, JSXElement, JSXFragment};
use std::collections::HashMap;

/// A frame on the compiler's frame stack.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FrameId(u32);

impl FrameId {
    pub fn new(index: usize) -> Self {
        Self(index as u32)
    }

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A function body on the compiler's body stack.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct BodyId(u32);

impl BodyId {
    pub fn new(index: usize) -> Self {
        Self(index as u32)
    }

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Where an expression is read from: the innermost frame its names are
/// substituted through and the innermost function body they resolve in --
/// each the head of a chain, not a prefix of a stack (see the module
/// documentation). `Default` is the view before any body is entered: module
/// level, no frames.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct View {
    pub frame: Option<FrameId>,
    pub body: Option<BodyId>,
}

/// What a name stands for in a frame: a literal the compiler can fold, an
/// expression to substitute, or markup to render in the name's place. A
/// string is the literal's text in the source, borrowed: a bound value is
/// copied out of its frame at every lookup (`follow`), so it holds nothing
/// that costs anything to copy.
#[derive(Clone, Copy, Debug)]
pub enum BoundValue<'a> {
    String(&'a str),
    Number(f64),
    Bool(bool),
    Null,
    Expression(&'a Expression<'a>),
    JsxElement(&'a JSXElement<'a>),
    JsxFragment(&'a JSXFragment<'a>),
    /// A component's `children` when its tag has several: the tag's child
    /// list, rendered in place and in order where the body writes
    /// `{children}` -- the array React hands the component, with no node of
    /// its own.
    JsxChildren(&'a [JSXChild<'a>]),
    /// A map of forwarded properties (`...rest` in component parameter or
    /// object destructuring), each paired with the [`View`] where its value
    /// was written.
    PropMap(&'a [(&'a str, Bound<'a>)]),
    /// A parameter of a render callback (`.map((item, index) => …)`,
    /// `renderItem`): the runtime binds it for each row, so the compiler has
    /// no value for it and it lowers as its own name. Bound so that it
    /// shadows a prop, constant or state value of the same name outside the
    /// callback, as the parameter does in JavaScript (round 3 #12). [`follow`]
    /// never returns it: to every caller it is a name no frame substitutes.
    Local,
}

/// A value with the view its own names are read in.
#[derive(Clone, Copy, Debug)]
pub struct Bound<'a> {
    pub value: BoundValue<'a>,
    pub view: View,
}

/// One name's entry in a frame. `view` is where the value was written:
/// `None` for the frame's own scope -- a body constant, a parameter default
/// -- which sees the frame itself and its body; `Some` for a value written
/// elsewhere, a prop at the call site, which sees the call site.
#[derive(Clone, Copy, Debug)]
pub struct FrameBinding<'a> {
    pub value: BoundValue<'a>,
    pub view: Option<View>,
}

impl<'a> FrameBinding<'a> {
    /// A value written in the frame's own scope.
    pub fn own(value: BoundValue<'a>) -> Self {
        Self { value, view: None }
    }

    /// A value written at `view`.
    pub fn written_at(bound: Bound<'a>) -> Self {
        Self { value: bound.value, view: Some(bound.view) }
    }
}

/// One binding scope: the props of an inlined component call, or the
/// constants of a component body.
pub struct Frame<'a> {
    /// By the name as written in the source, which outlives the frame.
    bindings: HashMap<&'a str, FrameBinding<'a>>,
    /// The view this frame was pushed under, which the view returns to when
    /// the frame is popped.
    parent: View,
    /// The frame a name this one does not bind is looked up in next: for a
    /// body's own frame, the frame binding the body's parameters; for a
    /// call's frame, none. This, not the stack, is what a lookup walks.
    next: Option<FrameId>,
    /// The body an expression written in this frame's own scope sees: the
    /// body whose constants these are, or -- for a call's props -- the
    /// callee's, set when that body is entered.
    body: Option<BodyId>,
    /// Monotonically increasing identifier across all frames ever pushed in
    /// the lowering session, so caches can distinguish distinct unrolled
    /// loop iterations that reuse the same stack index [`FrameId`].
    epoch: u64,
}

impl<'a> Frame<'a> {
    /// An empty frame pushed under `parent`, continuing lookups in `next`,
    /// whose own expressions see `body`.
    pub fn new(parent: View, next: Option<FrameId>, body: Option<BodyId>) -> Self {
        Self { bindings: HashMap::new(), parent, next, body, epoch: 0 }
    }

    pub fn with_epoch(mut self, epoch: u64) -> Self {
        self.epoch = epoch;
        self
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    pub fn bind(&mut self, name: &'a str, binding: FrameBinding<'a>) {
        self.bindings.insert(name, binding);
    }

    pub fn get(&self, name: &str) -> Option<&FrameBinding<'a>> {
        self.bindings.get(name)
    }

    /// The names this frame binds, in no particular order.
    pub fn names(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.bindings.keys().copied()
    }

    /// The value `name` was bound to at the call site -- a passed prop, not
    /// a default written in the scope itself -- with the call site's view.
    pub fn passed(&self, name: &str) -> Option<Bound<'a>> {
        let binding = self.get(name)?;
        Some(Bound { value: binding.value.clone(), view: binding.view? })
    }

    pub fn parent(&self) -> View {
        self.parent
    }

    pub fn body(&self) -> Option<BodyId> {
        self.body
    }

    /// Records the body this frame's own expressions see, once it is known:
    /// a call's frame is pushed before the callee's body is entered.
    pub fn set_body(&mut self, body: BodyId) {
        self.body = Some(body);
    }

    /// The view an expression written in this frame's own scope is read in,
    /// `id` being this frame's place on the stack.
    pub fn own_view(&self, id: FrameId) -> View {
        View { frame: Some(id), body: self.body }
    }
}

/// The innermost frame in sight from `view` that binds `name` -- the
/// view's frame, then each frame's `next` -- with the binding and the view
/// the bound value is read in.
pub fn lookup<'f, 'a>(
    frames: &'f [Frame<'a>],
    view: View,
    name: &str,
) -> Option<(FrameId, &'f FrameBinding<'a>, View)> {
    let mut cursor = view.frame;
    while let Some(id) = cursor {
        let frame = &frames[id.index()];
        if let Some(binding) = frame.get(name) {
            return Some((id, binding, binding.view.unwrap_or_else(|| frame.own_view(id))));
        }
        cursor = frame.next;
    }
    None
}

/// Most steps [`follow`] takes along a chain of names: a chain longer than
/// this is a cycle between constants of one body (`const a = b; const b =
/// a`), which has no value.
const MAX_FOLLOW: usize = 64;

/// What `name` stands for at `view`, followed to the end of the chain: a
/// bound value that is itself a bare name is looked up again where it was
/// written, and so on, until a value that is anything else -- a literal,
/// markup, an expression -- or a name no frame in sight binds, which is
/// returned as that identifier in the view it is read in, for the symbol
/// table to answer. `None` when no frame in sight binds `name` at all, and
/// for a chain with no end: a constant naming itself (`const a = a`, a
/// temporal-dead-zone error in JavaScript) or a cycle between siblings.
pub fn follow<'a>(frames: &[Frame<'a>], view: View, name: &str) -> Option<Bound<'a>> {
    let (mut frame, mut binding, mut read_in) = lookup(frames, view, name)?;
    if matches!(binding.value, BoundValue::Local) {
        return None;
    }
    let mut name = name;
    for _ in 0..MAX_FOLLOW {
        let BoundValue::Expression(expr) = &binding.value else {
            return Some(Bound { value: binding.value.clone(), view: read_in });
        };
        let expr: &'a Expression<'a> = expr;
        let Expression::Identifier(next) = expr.without_parentheses() else {
            return Some(Bound { value: binding.value.clone(), view: read_in });
        };
        let next_name = next.name.as_str();
        match lookup(frames, read_in, next_name) {
            // A callback parameter: the chain ends at the name that reads it.
            Some((_, next_binding, _)) if matches!(next_binding.value, BoundValue::Local) => {
                return Some(Bound { value: BoundValue::Expression(expr), view: read_in })
            }
            // `const a = a`: the frame's own value naming itself.
            Some((next_frame, _, _))
                if next_frame == frame && next_name == name && binding.view.is_none() =>
            {
                return None
            }
            Some((next_frame, next_binding, next_view)) => {
                frame = next_frame;
                binding = next_binding;
                read_in = next_view;
                name = next_name;
            }
            None => return Some(Bound { value: BoundValue::Expression(expr), view: read_in }),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxc_allocator::Allocator;
    use oxc_ast::ast::{Program, Statement};
    use oxc_parser::Parser;
    use oxc_span::SourceType;

    /// `source`, one expression, parsed into `allocator`.
    fn expression<'a>(allocator: &'a Allocator, source: &'a str) -> &'a Expression<'a> {
        let program: &'a Program<'a> =
            allocator.alloc(Parser::new(allocator, source, SourceType::default()).parse().program);
        match program.body.first() {
            Some(Statement::ExpressionStatement(statement)) => &statement.expression,
            _ => panic!("{source}: not an expression statement"),
        }
    }

    fn own_string(s: &'static str) -> FrameBinding<'static> {
        FrameBinding::own(BoundValue::String(s))
    }

    fn passed<'a>(expr: &'a Expression<'a>, view: View) -> FrameBinding<'a> {
        FrameBinding::written_at(Bound { value: BoundValue::Expression(expr), view })
    }

    fn at(frame: usize, body: usize) -> View {
        View { frame: Some(FrameId::new(frame)), body: Some(BodyId::new(body)) }
    }

    fn string_of<'b>(bound: &'b Bound<'_>) -> &'b str {
        match &bound.value {
            BoundValue::String(s) => s,
            other => panic!("not a string: {other:?}"),
        }
    }

    #[test]
    fn a_chain_of_names_is_followed_to_where_each_was_written() {
        // The route declares `x` and renders `<Mid val={x} />`; Mid declares
        // its own `x` and renders `<Leaf v={val} />`; Leaf renders `{v}`.
        let allocator = Allocator::default();
        let x = expression(&allocator, "x");
        let val = expression(&allocator, "val");

        let mut route = Frame::new(View::default(), None, Some(BodyId::new(0)));
        route.bind("x".into(), own_string("route"));
        let mut mid_call = Frame::new(at(0, 0), None, Some(BodyId::new(1)));
        mid_call.bind("val".into(), passed(x, at(0, 0)));
        let mut mid_body = Frame::new(at(1, 1), Some(FrameId::new(1)), Some(BodyId::new(1)));
        mid_body.bind("x".into(), own_string("mid"));
        let mut leaf_call = Frame::new(at(2, 1), None, Some(BodyId::new(2)));
        leaf_call.bind("v".into(), passed(val, at(2, 1)));
        let leaf_body = Frame::new(at(3, 2), Some(FrameId::new(3)), Some(BodyId::new(2)));
        let frames = [route, mid_call, mid_body, leaf_call, leaf_body];

        // Leaf's `v` is Mid's `val` is the route's `x` -- the route's, though
        // Mid's own `x` is nearer the top of the stack -- read in the route.
        let bound = follow(&frames, at(4, 2), "v").expect("v is bound");
        assert_eq!(string_of(&bound), "route");
        assert_eq!(bound.view, at(0, 0));
        // Mid's `{x}` is Mid's.
        let bound = follow(&frames, at(2, 1), "x").expect("x is bound in Mid");
        assert_eq!(string_of(&bound), "mid");
        assert_eq!(bound.view, at(2, 1));
        // A body sees its parameters and its own constants, nothing of its
        // callers': Leaf has neither `x` nor `val`.
        assert!(follow(&frames, at(4, 2), "x").is_none());
        assert!(follow(&frames, at(4, 2), "val").is_none());
        // A call's props are in sight from the callee's body, not the caller's.
        assert!(lookup(&frames, at(4, 2), "v").is_some());
        assert!(lookup(&frames, at(2, 1), "v").is_none());
    }

    #[test]
    fn a_prop_named_after_the_value_it_is_passed_is_one_hop() {
        // `<Card n={n} />`: the callee's `n` is bound to the caller's `n`,
        // written at the call site. The name repeats but the frames differ,
        // so this is a chain of one hop, not a constant naming itself.
        let allocator = Allocator::default();
        let n = expression(&allocator, "n");
        let mut route = Frame::new(View::default(), None, Some(BodyId::new(0)));
        route.bind("n".into(), FrameBinding::own(BoundValue::Number(3.0)));
        let mut call = Frame::new(at(0, 0), None, Some(BodyId::new(1)));
        call.bind("n".into(), passed(n, at(0, 0)));
        let frames = [route, call];

        let bound = follow(&frames, at(1, 1), "n").expect("n is bound");
        assert!(matches!(bound.value, BoundValue::Number(v) if v == 3.0), "{bound:?}");
        assert_eq!(bound.view, at(0, 0));
    }

    #[test]
    fn a_name_standing_for_itself_or_for_a_cycle_has_no_value() {
        let allocator = Allocator::default();
        let a = expression(&allocator, "a");
        let b = expression(&allocator, "b");
        let c = expression(&allocator, "c");
        let mut frame = Frame::new(View::default(), None, Some(BodyId::new(0)));
        // `const a = a;` -- a temporal dead zone error in JavaScript.
        frame.bind("a".into(), FrameBinding::own(BoundValue::Expression(a)));
        // `const b = c; const c = b;` -- a cycle between siblings.
        frame.bind("b".into(), FrameBinding::own(BoundValue::Expression(c)));
        frame.bind("c".into(), FrameBinding::own(BoundValue::Expression(b)));
        let frames = [frame];

        assert!(follow(&frames, at(0, 0), "a").is_none());
        assert!(follow(&frames, at(0, 0), "b").is_none());
        assert!(follow(&frames, at(0, 0), "c").is_none());
    }

    #[test]
    fn a_chain_ending_in_an_unbound_name_returns_that_name_where_it_is_read() {
        // `const total = count;` with `count` a state value: no frame binds
        // it, so the answer is the identifier `count` in the view the
        // constant was written in, for the symbol table to resolve there.
        let allocator = Allocator::default();
        let count = expression(&allocator, "count");
        let mut frame = Frame::new(View::default(), None, Some(BodyId::new(0)));
        frame.bind("total".into(), FrameBinding::own(BoundValue::Expression(count)));
        let frames = [frame];

        let bound = follow(&frames, at(0, 0), "total").expect("total is bound");
        assert!(
            matches!(bound.value, BoundValue::Expression(Expression::Identifier(id)) if id.name.as_str() == "count"),
            "{bound:?}"
        );
        assert_eq!(bound.view, at(0, 0));
        assert!(follow(&frames, at(0, 0), "count").is_none());
    }

    #[test]
    fn only_a_value_written_elsewhere_counts_as_passed() {
        let mut frame = Frame::new(View::default(), None, None);
        frame.bind("size".into(), FrameBinding::own(BoundValue::Number(1.0)));
        frame.bind(
            "title".into(),
            FrameBinding::written_at(Bound {
                value: BoundValue::String("t"),
                view: View::default(),
            }),
        );
        assert!(frame.passed("size").is_none());
        assert!(frame.passed("title").is_some());
        assert!(frame.passed("other").is_none());
    }
}
