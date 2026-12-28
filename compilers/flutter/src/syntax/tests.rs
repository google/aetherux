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

/// What [`map_middle`] computes, searching every window of `old` for every position of `new`.
fn map_middle_by_scanning(
    old: &[u8],
    old_r: Range<usize>,
    new: &[u8],
    new_r: Range<usize>,
    out: &mut [u32],
) {
    let mut best = (0, 0, 0);
    let mut i = new_r.start;
    while i + MIN_MATCH <= new_r.end {
        let mut o = old_r.start;
        while o + MIN_MATCH <= old_r.end {
            let len = old[o..old_r.end]
                .iter()
                .zip(&new[i..new_r.end])
                .take_while(|(a, b)| a == b)
                .count();
            if len >= MIN_MATCH && len > best.2 {
                best = (o, i, len);
            }
            o += if len >= MIN_MATCH { len } else { 1 };
        }
        i += if best.2 >= 32 { 4 } else { 1 };
    }
    let (o, n, len) = best;
    if len == 0 {
        return;
    }
    for k in 0..len {
        out[n + k] = (o + k) as u32;
    }
    if n > new_r.start && o > old_r.start {
        map_middle_by_scanning(old, old_r.start..o, new, new_r.start..n, out);
    }
    if n + len < new_r.end && o + len < old_r.end {
        map_middle_by_scanning(old, o + len..old_r.end, new, n + len..new_r.end, out);
    }
}

#[test]
fn indexed_run_search_matches_a_full_scan() {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut random = |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound as u64) as usize
    };
    for _ in 0..2000 {
        // Few distinct letters, so runs repeat and overlap.
        let letters = 1 + random(4);
        let old_len = random(200);
        let old: Vec<u8> = (0..old_len).map(|_| b'a' + random(letters) as u8).collect();
        let mut new = Vec::new();
        while new.len() < 200 && !old.is_empty() {
            let start = random(old.len());
            let end = (start + random(60)).min(old.len());
            new.extend_from_slice(&old[start..end]);
            new.push(b'a' + random(letters) as u8);
        }
        let mut expected = vec![u32::MAX; new.len()];
        map_middle_by_scanning(&old, 0..old.len(), &new, 0..new.len(), &mut expected);
        let mut actual = vec![u32::MAX; new.len()];
        let mut runs = RunFinder::new(&old, 0..old.len(), &new, 0..new.len());
        map_middle(&mut runs, 0..old.len(), 0..new.len(), &|i| i as u32, &mut actual);
        assert_eq!(actual, expected);
    }
}
