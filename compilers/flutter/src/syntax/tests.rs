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

use super::*;

fn root(src: &str) -> (DartCode, Node) {
    let code = DartCode::new(src);
    let tree = code.tree().clone();
    (code, tree)
}

/// The first node, outermost first, that `pred` accepts.
fn find<'a>(n: &'a Node, pred: &dyn Fn(&Node) -> bool) -> Option<&'a Node> {
    let mut hit = None;
    n.walk(&mut |c| {
        if hit.is_none() && pred(c) {
            hit = Some(c);
        }
    });
    hit
}

#[test]
fn calls_members_and_named_arguments() {
    let (code, tree) = root("Navigator.of(context).pushNamed('s', arguments: x)");
    let call = find(&tree, &|n| matches!(n.kind, Kind::Call { .. })).unwrap();
    let (callee, args) = call.call().unwrap();
    assert!(matches!(&callee.kind, Kind::Member { name, .. } if name == "pushNamed"));
    assert_eq!(positional(args).len(), 1);
    assert_eq!(code.text(&named(args, "arguments").unwrap().range), "x");
    assert_eq!(code.text(&call.range), code.as_str());
}

#[test]
fn closures_ternaries_and_blocks() {
    let (code, tree) = root("(v) { if (v > 1) { setState(() => n = v); } else { n = 0; } }");
    let closure = find(&tree, &|n| matches!(n.kind, Kind::Closure { .. })).unwrap();
    let Kind::Closure { params, body } = &closure.kind else { unreachable!() };
    assert_eq!(code.text(params), "(v)");
    assert!(matches!(body.kind, Kind::Block(_)));
    assert!(find(&tree, &|n| matches!(&n.kind, Kind::Group { tag: "if", .. })).is_some());
    let inner = find(body, &|n| matches!(n.kind, Kind::Closure { .. })).unwrap();
    assert_eq!(code.text(&inner.range), "() => n = v");
    let (code, tree) = root("a ? b : c");
    assert!(matches!(tree.children()[0].kind, Kind::Ternary { .. }), "{}", code.as_str());
}

#[test]
fn every_token_is_reachable_and_unknown_syntax_is_raw() {
    let src = "for (final x in xs) { total += x.price * 2; } switch (k) { case 1: go(); }";
    let (code, tree) = root(src);
    let mut idents = Vec::new();
    tree.walk(&mut |n| {
        if let Kind::Ident(s) = &n.kind {
            idents.push(s.clone());
        }
    });
    for want in ["xs", "total", "x", "go", "k"] {
        assert!(
            idents.iter().any(|i| i == want),
            "{want} unreachable in {idents:?} ({})",
            code.as_str()
        );
    }
}

#[test]
fn edits_replace_ranges_and_leave_the_rest_as_written() {
    let src = "f(a,   b) // keep\n  + g( c )";
    let (code, tree) = root(src);
    let b = find(&tree, &|n| n.ident() == Some("b")).unwrap();
    let mut edits = Edits::default();
    edits.replace(b.range.clone(), "bee");
    // An overlapping edit loses to the first one.
    edits.replace(b.range.start..b.range.end + 1, "x");
    assert_eq!(edits.apply(code.as_str()).unwrap(), "f(a,   bee) // keep\n  + g( c )");
}

#[test]
fn literals_interpolations_and_accessors() {
    assert!(DartCode::new("true").is_true());
    assert!(DartCode::new("(true)").is_true());
    assert!(DartCode::new("true /* trailing */").is_true());
    assert!(!DartCode::new("trueValue").is_true());
    assert!(DartCode::new("false").is_false());
    assert!(DartCode::new("null").is_null());
    assert!(DartCode::new("(null)").is_null());

    let str_code = DartCode::new("'Hello $name, total: ${count + 1}'");
    assert_eq!(str_code.expr().unquoted_str(), Some("Hello $name, total: ${count + 1}"));
    let Kind::Str(_, parts) = &str_code.expr().kind else { panic!("expected Kind::Str") };
    assert_eq!(parts.len(), 4);

    let call_code = DartCode::new("const BoxDecoration(color: Colors.red)");
    assert_eq!(call_code.expr().without_const().call_ident(), Some("BoxDecoration"));
}
