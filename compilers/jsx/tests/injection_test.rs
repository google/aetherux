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

//! Text an author writes reaches the served page through three kinds of
//! sink -- a JavaScript string literal, an inline JSON document, HTML text or
//! an attribute -- and each is escaped differently. This test compiles one
//! route that puts the same hostile strings into every channel the compiler
//! exposes (state, text, attributes, page metadata, the arguments of typed
//! commands, and the *keys* of `useExperiment` / `useQuery`), renders it the
//! way the server does, and holds the page to one rule: nothing the author
//! wrote may change what the HTML tokenizer sees as an element, and nothing
//! written as a value may run as code.
//!
//! The checks are structural rather than string-by-string: every inline
//! `<script>` body must still parse (as JavaScript or JSON, whichever the
//! element declares), the hostile page must carry exactly the script elements
//! its benign twin carries, no inline script may call `fetch`, and the raw
//! hostile strings must not occur anywhere in the document.

use std::collections::BTreeMap;

use aether_compiler::aether_web_ssr as ssr;
use aether_compiler::compile_str;
use layout_rust_proto::UIScreen;
use oxc_allocator::Allocator;
use oxc_ast::ast::{CallExpression, Expression};
use oxc_ast_visit::Visit;
use oxc_parser::Parser;
use oxc_span::SourceType;
use protobuf::Parse;

// ---------------------------------------------------------------------------
// The route
// ---------------------------------------------------------------------------

/// The strings the route is built from. `hostile()` fills every one with a
/// payload aimed at the sink it lands in; `benign()` is the same route with
/// harmless text, which is what the hostile page is compared against.
struct Strings {
    /// Closes a `<script>` element and opens another.
    close: &'static str,
    /// Moves the HTML tokenizer into the script-data-escaped state, after
    /// which a following `<script` stops the real `</script>` from closing.
    comment: &'static str,
    /// A key that is also a statement: reaches the page as an identifier
    /// (`useExperiment`, `useQuery`), never as a value.
    key: &'static str,
    /// Breaks out of a double-quoted attribute.
    attr: &'static str,
}

fn hostile() -> Strings {
    Strings {
        close: "</script><script>alert(1)</script>",
        comment: "<!--<script>",
        key: "x; fetch('//evil')//",
        attr: "\" onmouseover=\"alert(1)",
    }
}

fn benign() -> Strings {
    Strings { close: "plain close", comment: "plain comment", key: "plain_key", attr: "plain attr" }
}

/// The route as TSX. Each hostile string is spelled as a JavaScript string
/// literal in the source, so the compiler sees exactly the payload text.
/// (Attribute values go through `{...}` because a JSX attribute string does
/// not process escapes.) `b1`-`b6` lower whole to typed commands, so their
/// strings travel as data; `b7`/`b8` keep a `console.log` beside the command
/// and so take the script tier, where the strings are spliced into
/// JavaScript -- the payloads the first test reads.
fn route(s: &Strings) -> String {
    let js = |t: &str| ssr::js::quote(t);
    format!(
        r#"
import Aether, {{ useState, useExperiment, useQuery }} from 'aether';

export const metadata = {{ title: {title}, description: {desc} }};

export default function Hostile() {{
    const [msg, setMsg] = useState({close});
    const [note, setNote] = useState({comment});
    const flag = useExperiment({key});
    const [rows] = useQuery({key}, {url});
    return (
        <Box id="root">
            <Text id="t1">{{{close}}}</Text>
            <Text id="t2">{{msg}}</Text>
            <Text id="t3">{{flag ? "on" : "off"}}</Text>
            <Text id="t4">{{rows ? "rows" : "none"}}</Text>
            <TextInput id="in" placeholder={{{attr}}} />
            <Image id="img" src={{{src}}} alt={{{close}}} />
            <Button id="b1" onTap={{() => setMsg({close})}}>set</Button>
            <Button id="b2" onTap={{() => setNote({comment})}}>note</Button>
            <Button id="b3" onTap={{() => Aether.navigate({nav})}}>nav</Button>
            <Button id="b4" onTap={{() => Aether.clipboard.writeText({close})}}>copy</Button>
            <Button id="b5" onTap={{() => Aether.share({{ title: {close}, url: {url} }})}}>share</Button>
            <Button id="b6" onTap={{() => Aether.dialog.show({close}, {comment})}}>dialog</Button>
            <Button id="b7" onTap={{() => {{ console.log(String({close})); setMsg({close}); }}}}>log set</Button>
            <Button id="b8" onTap={{() => {{ console.log(String({comment})); Aether.navigate({nav}); }}}}>log nav</Button>
        </Box>
    );
}}
"#,
        title = js(&format!("T {}", s.close)),
        desc = js(&format!("D {}", s.comment)),
        close = js(s.close),
        comment = js(s.comment),
        key = js(s.key),
        attr = js(&format!("P {}", s.attr)),
        src = js(&format!("https://example.test/a.png{}", s.attr)),
        nav = js(&format!("/x{}", s.close)),
        url = js(&format!("https://example.test/{}", s.close)),
    )
}

// ---------------------------------------------------------------------------
// Rendering, the way the server does it
// ---------------------------------------------------------------------------

struct Page {
    screen: UIScreen,
    html: String,
}

fn render(s: &Strings) -> Page {
    let tsx = route(s);
    let pb = compile_str(&tsx).unwrap_or_else(|e| panic!("the route must compile: {e}\n{tsx}"));
    let screen = UIScreen::parse(&pb).expect("screen parses");
    let registry = ssr::AtomicStyleRegistry::new(ssr::CompilationMode::Production).freeze();
    let artifacts = ssr::transcode_protobuf_direct_single_pass(
        &pb,
        "/jsx/hostile",
        "/_aether/styles/aether.css",
        "h",
        "{}",
        false,
        &registry,
    )
    .expect("SSR transcode");
    let html = ssr::web::build_aether_full_html_from_artifacts(
        &artifacts,
        "/jsx/hostile",
        "",
        "h",
        "{}",
        None,
        None,
    );
    Page { screen, html }
}

// ---------------------------------------------------------------------------
// Reading the page the way a browser would
// ---------------------------------------------------------------------------

/// One `<script>` element: the text of its start tag and its body, split the
/// way the HTML tokenizer splits them -- the body ends at the first
/// `</script`, whatever the author meant.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Script {
    attrs: String,
    body: String,
}

impl Script {
    fn attr(&self, name: &str) -> Option<&str> {
        let needle = format!("{name}=\"");
        let start = self.attrs.find(&needle)? + needle.len();
        let end = self.attrs[start..].find('"')? + start;
        Some(&self.attrs[start..end])
    }

    fn is_json(&self) -> bool {
        self.attr("type").is_some_and(|t| t.contains("json"))
    }
}

/// Splits the document the way the HTML tokenizer does: the `<script>`
/// elements, and the markup outside their bodies (start and end tags
/// included, so a `<script` that *is* an element still shows up there).
fn tokenize(html: &str) -> (Vec<Script>, String) {
    let lower = html.to_ascii_lowercase();
    let mut scripts = Vec::new();
    let mut markup = String::new();
    let mut at = 0;
    while let Some(open) = lower[at..].find("<script") {
        let open = at + open;
        let tag_end = lower[open..].find('>').map(|i| open + i + 1).expect("start tag closes");
        let close =
            lower[tag_end..].find("</script").map(|i| tag_end + i).expect("script element closes");
        scripts.push(Script {
            attrs: html[open + "<script".len()..tag_end - 1].trim().to_owned(),
            body: html[tag_end..close].to_owned(),
        });
        markup.push_str(&html[at..tag_end]);
        at = close;
    }
    markup.push_str(&html[at..]);
    (scripts, markup)
}

fn scripts(html: &str) -> Vec<Script> {
    tokenize(html).0
}

/// Every call whose callee is a bare identifier, by name.
#[derive(Default)]
struct Calls(Vec<String>);

impl<'a> Visit<'a> for Calls {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Expression::Identifier(id) = &it.callee {
            self.0.push(id.name.to_string());
        }
        oxc_ast_visit::walk::walk_call_expression(self, it);
    }
}

/// Parses `js` and returns the names of its free-standing calls; panics with
/// the source when it is not JavaScript.
fn calls_in(js: &str, what: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, js, SourceType::default()).parse();
    assert!(
        parsed.diagnostics.is_empty(),
        "{what} does not parse: {:?}\n---\n{js}",
        parsed.diagnostics.iter().map(|d| d.to_string()).collect::<Vec<_>>()
    );
    let mut calls = Calls::default();
    calls.visit_program(&parsed.program);
    calls.0
}

fn payloads(node: &layout_rust_proto::UINodeView<'_>, out: &mut Vec<String>) {
    for a in node.actions().iter() {
        let sp = a.script_payload().to_str().unwrap_or("");
        if !sp.is_empty() {
            out.push(sp.to_owned());
        }
    }
    for c in node.children().iter() {
        payloads(&c, out);
    }
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

#[test]
fn the_compiled_screen_carries_no_text_that_could_close_a_script_element() {
    let page = render(&hostile());
    let module = page.screen.script_module().to_str().unwrap().to_owned();
    let mut sources = vec![("script module".to_owned(), module)];
    let mut out = Vec::new();
    payloads(&page.screen.root(), &mut out);
    sources.extend(out.into_iter().enumerate().map(|(i, p)| (format!("script payload {i}"), p)));
    assert_eq!(sources.len(), 3, "the module and the two script-tier handlers: {sources:?}");
    for (what, js) in &sources {
        let lower = js.to_ascii_lowercase();
        assert!(!lower.contains("</script"), "{what} contains `</script`:\n{js}");
        assert!(!js.contains("<!--"), "{what} contains `<!--`:\n{js}");
        let calls = calls_in(js, what);
        assert!(!calls.iter().any(|c| c == "fetch"), "{what} calls fetch: {calls:?}\n{js}");
    }
    // The hostile experiment key reaches the screen as data -- a state key,
    // spelled out -- and nowhere as syntax.
    let keys: Vec<String> = page
        .screen
        .initial_state()
        .iter()
        .map(|(k, _)| k.to_str().unwrap_or("").to_owned())
        .collect();
    assert!(keys.iter().any(|k| k == "sys.experiments.x; fetch('//evil')//"), "{keys:?}");
}

#[test]
fn every_inline_script_still_parses_and_makes_exactly_the_calls_of_its_benign_twin() {
    let hostile_scripts = scripts(&render(&hostile()).html);
    let benign_scripts = scripts(&render(&benign()).html);
    assert!(hostile_scripts.len() >= 3, "expected the manifest, module and state scripts");
    assert_eq!(hostile_scripts.len(), benign_scripts.len());
    for (h, b) in hostile_scripts.iter().zip(&benign_scripts) {
        let what = format!("<script {}>", h.attrs);
        assert!(!h.body.contains("<!--"), "{what} contains `<!--`:\n{}", h.body);
        if h.is_json() {
            serde_json::from_str::<serde_json::Value>(&h.body)
                .unwrap_or_else(|e| panic!("{what} is not JSON ({e}):\n{}", h.body));
            assert!(!h.body.contains('<'), "{what} carries a raw `<`:\n{}", h.body);
        } else if !h.body.trim().is_empty() {
            // The same callees, the same number of times: the payloads added
            // no call of their own (the runtime bundle legitimately calls
            // `fetch`). Compared as multisets because the expression manifest
            // is keyed by expression hash, and the hash covers the string
            // payload -- so the twins list the same entries in different
            // orders.
            let mut hostile_calls = calls_in(&h.body, &what);
            let mut benign_calls = calls_in(&b.body, &what);
            hostile_calls.sort();
            benign_calls.sort();
            assert_eq!(hostile_calls, benign_calls, "{what}\n{}", h.body);
        }
    }
}

/// `ae-route-script="/..../<stem>.<hash>.js"` with the hash replaced by `#`.
fn mask_route_script_hash(attrs: &str) -> String {
    const ATTR: &str = "ae-route-script=\"";
    let Some(start) = attrs.find(ATTR).map(|i| i + ATTR.len()) else {
        return attrs.to_owned();
    };
    let Some(len) = attrs[start..].find('"') else {
        return attrs.to_owned();
    };
    let url = &attrs[start..start + len];
    let masked = match url.strip_suffix(".js").and_then(|u| u.rsplit_once('.')) {
        Some((stem, _hash)) => format!("{stem}.#.js"),
        None => url.to_owned(),
    };
    format!("{}{}{}", &attrs[..start], masked, &attrs[start + len..])
}

#[test]
fn the_hostile_page_has_exactly_the_elements_of_its_benign_twin() {
    let (hostile_scripts, hostile_markup) = tokenize(&render(&hostile()).html);
    let (benign_scripts, benign_markup) = tokenize(&render(&benign()).html);
    // The route script's URL is content-addressed, and the twins' code
    // differs in its string payloads, so its hash is masked.
    let openers = |scripts: &[Script]| {
        scripts.iter().map(|s| mask_route_script_hash(&s.attrs)).collect::<Vec<_>>()
    };
    assert_eq!(openers(&hostile_scripts), openers(&benign_scripts), "\n{hostile_markup}");
    // And, in the markup, the same number of every element the payloads try
    // to open. (Inside a script body a `<script>` is inert text, which is why
    // the count is taken over the markup and not the raw document.)
    let count = |markup: &str, tag: &str| markup.to_ascii_lowercase().matches(tag).count();
    for tag in ["<script", "</script", "<img", "<title", "</title", "<meta"] {
        assert_eq!(
            count(&hostile_markup, tag),
            count(&benign_markup, tag),
            "{tag}\n{hostile_markup}"
        );
    }
}

#[test]
fn the_raw_payloads_occur_nowhere_in_the_document() {
    let page = render(&hostile());
    let s = hostile();
    for (what, raw) in [("close", s.close), ("comment", s.comment), ("attr", s.attr)] {
        assert!(!page.html.contains(raw), "raw `{what}` payload in the page:\n{}", page.html);
    }
    // Where the text is meant to be *seen*, it is there -- escaped.
    assert!(
        page.html.contains("&lt;/script&gt;&lt;script&gt;alert(1)&lt;/script&gt;"),
        "{}",
        page.html
    );
    let title_start = page.html.find("<title>").expect("title") + "<title>".len();
    let title_end = page.html[title_start..].find("</title>").expect("title closes") + title_start;
    let title = &page.html[title_start..title_end];
    assert!(title.contains("&lt;/script&gt;") && !title.contains('<'), "title: {title}");
    // And where it is data, the state JSON still decodes to the author's text.
    let state = scripts(&page.html)
        .into_iter()
        .find(|sc| sc.is_json() && sc.body.contains("\"msg\""))
        .expect("the state script");
    let state: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(&state.body).expect("state JSON");
    assert_eq!(state["msg"], serde_json::json!(s.close));
    assert_eq!(state["note"], serde_json::json!(s.comment));
}
