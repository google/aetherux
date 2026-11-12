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

//! Server action endpoints: what `endpoints` and `auth` in `aether_app_config.json` stamp into
//! `ServerActionParams` (`lower/endpoints.rs`), and the refusals (`AE2108`-`AE2112`).
//!
//! Split out of `tests/commands.rs`; a child of `lower/tests.rs`, so `use super::*` sees the
//! compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

/// Compiles `tsx` as `src/page.tsx` of an app whose `aether_app_config.json`
/// is `config` (written under `TEST_TMPDIR/<dir>`), the way the endpoints
/// loader finds it: the resolve directory is `src/`, the config its parent's.
fn compile_with_app_config(
    dir: &str,
    config: &str,
    tsx: &str,
    sink: &mut aether_web_ssr::DiagnosticSink,
) -> Result<Vec<u8>, CompileError> {
    let root = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(dir);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).expect("mkdir");
    std::fs::write(root.join("aether_app_config.json"), config).expect("write config");
    let src = root.join("src");
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: false,
        trust: Trust::Trusted,
        resolve_dir: Some(src.as_path()),
        initial_state: None,
        component_libraries: &[],
    };
    compile(
        Source::Text { text: tsx, path: Path::new("src/page.tsx") },
        &MemoryFileResolver::new(HashMap::new()),
        &opts,
        sink,
    )
}

/// The `ServerActionParams` of the first command of the first action of the
/// root's `i`th child.
fn server_action_of(screen: &UIScreen, i: usize) -> layout_rust_proto::ServerActionParams {
    let child = screen.root().children().get(i).expect("child");
    let cmd = child.actions().get(0).expect("action").commands().get(0).expect("command");
    assert_eq!(cmd.r#type(), CommandType::ServerAction);
    cmd.server_action_params().to_owned()
}

/// `endpoints` in `aether_app_config.json` is resolved per action URL at
/// compile time (`common/src/endpoints.rs`) and stamped into fields 12-16;
/// URLs no route claims stay HTTP+JSON with the fields unset, so their
/// bytes do not change.
#[test]
fn server_action_endpoint_transport_is_stamped_from_app_config() {
    use layout_rust_proto::ActionTransport;
    let config = r#"{
        "endpoints": {
            "default": { "timeout_ms": 8000 },
            "routes": {
                "/api/cart/*": { "mobile": "grpc" },
                "/api/orders/*": {
                    "mobile": "grpc",
                    "grpc_service": "orders.v1.OrderService",
                    "grpc_method": "MutateOrder",
                    "origin": "https://orders.example.com",
                    "timeout_ms": 3000
                }
            }
        }
    }"#;
    let tsx = r#"
        export default function App() {
            return (
                <Box id="root">
                    <Button id="cart" onClick={() => serverAction("/api/cart/add", { sku: "a" })}>Add</Button>
                    <Button id="order" onClick={() => serverAction("/api/orders/7?x=1", {})}>Order</Button>
                    <Button id="plain" onClick={() => serverAction("https://api.example.com/v1/save", {})}>Save</Button>
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_with_app_config("aether_jsx_endpoints_stamp", config, tsx, &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    assert_eq!(sink.error_count(), 0, "{}", sink.to_text());
    let screen = UIScreen::parse(&pb).expect("parse");

    let cart = server_action_of(&screen, 0);
    assert_eq!(cart.mobile_transport(), ActionTransport::Grpc);
    assert_eq!(cart.web_transport(), ActionTransport::Unspecified);
    assert_eq!(cart.grpc_path().to_str().unwrap(), aether_common::endpoints::DEFAULT_GRPC_PATH);
    assert_eq!(cart.endpoint_origin().to_str().unwrap(), "");
    assert_eq!(cart.timeout_ms(), 8000);

    let order = server_action_of(&screen, 1);
    assert_eq!(order.mobile_transport(), ActionTransport::Grpc);
    assert_eq!(order.grpc_path().to_str().unwrap(), "/orders.v1.OrderService/MutateOrder");
    assert_eq!(order.endpoint_origin().to_str().unwrap(), "https://orders.example.com");
    assert_eq!(order.timeout_ms(), 3000);

    let plain = server_action_of(&screen, 2);
    assert_eq!(plain.mobile_transport(), ActionTransport::Unspecified);
    assert_eq!(plain.grpc_path().to_str().unwrap(), "");
    assert_eq!(plain.endpoint_origin().to_str().unwrap(), "https://api.example.com");
}

/// `auth` resolves like the other endpoint fields, with the top-level `auth`
/// mode as the last fallback, and is stamped into `ServerActionParams.auth`
/// (field 26). `none` leaves the field unset.
#[test]
fn server_action_auth_is_stamped_from_app_config() {
    use layout_rust_proto::EndpointAuth;
    let config = r#"{
        "auth": "bearer",
        "endpoints": {
            "routes": {
                "/api/public/*": { "auth": "none" },
                "/api/billing/*": { "auth": "session", "origin": "https://billing.example.com" }
            }
        }
    }"#;
    let tsx = r#"
        export default function App() {
            return (
                <Box id="root">
                    <Button id="like" onClick={() => serverAction("/api/like", {})}>Like</Button>
                    <Button id="ping" onClick={() => serverAction("/api/public/ping", {})}>Ping</Button>
                    <Button id="pay" onClick={() => serverAction("/api/billing/pay", {})}>Pay</Button>
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_with_app_config("aether_jsx_endpoints_auth", config, tsx, &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    assert_eq!(sink.error_count(), 0, "{}", sink.to_text());
    let screen = UIScreen::parse(&pb).expect("parse");
    assert_eq!(server_action_of(&screen, 0).auth(), EndpointAuth::Bearer);
    assert_eq!(server_action_of(&screen, 1).auth(), EndpointAuth::Unspecified);
    let pay = server_action_of(&screen, 2);
    assert_eq!(pay.auth(), EndpointAuth::Session);
    assert_eq!(pay.endpoint_origin().to_str().unwrap(), "https://billing.example.com");
}

/// `"web": "grpc"` (or its `grpc-web` alias) stamps `web_transport`, which
/// the web renderer reads to send the action over gRPC-Web. A `<form action>`
/// naming such a URL is dropped with AE2112: a browser cannot post a form to
/// a gRPC endpoint. A `<form action>` on an HTTP endpoint is kept.
#[test]
fn web_grpc_is_stamped_and_drops_a_native_form_action() {
    use layout_rust_proto::ActionTransport;
    let config = r#"{
        "endpoints": {
            "routes": {
                "/api/web/*": { "web": "grpc-web" },
                "/api/both": { "mobile": "grpc", "web": "grpc" }
            }
        }
    }"#;
    let tsx = r#"
        export default function App() {
            return (
                <Box id="root">
                    <Button id="web" onClick={() => serverAction("/api/web/save", { id: 1 })}>Save</Button>
                    <Button id="both" onClick={() => serverAction("/api/both", {})}>Both</Button>
                    <form id="f" action="/api/web/save" onSubmit={() => serverAction("/api/web/save", {})}>
                        <Text id="t">Go</Text>
                    </form>
                    <form id="g" action="/api/plain" onSubmit={() => serverAction("/api/plain", {})}>
                        <Text id="u">Go</Text>
                    </form>
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_with_app_config("aether_jsx_endpoints_web_grpc", config, tsx, &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    assert_eq!(sink.error_count(), 0, "{}", sink.to_text());
    let screen = UIScreen::parse(&pb).expect("parse");

    let web = server_action_of(&screen, 0);
    assert_eq!(web.web_transport(), ActionTransport::Grpc);
    assert_eq!(web.mobile_transport(), ActionTransport::Unspecified);
    assert_eq!(web.grpc_path().to_str().unwrap(), aether_common::endpoints::DEFAULT_GRPC_PATH);

    let both = server_action_of(&screen, 1);
    assert_eq!(both.web_transport(), ActionTransport::Grpc);
    assert_eq!(both.mobile_transport(), ActionTransport::Grpc);

    let warnings: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE2112").collect();
    assert_eq!(warnings.len(), 1, "{}", sink.to_text());
    assert!(warnings[0].message.contains("`action=\"/api/web/save\"`"), "{}", warnings[0].message);
    let form = screen.root().children().get(2).expect("form");
    assert!(form.html_passthrough().get("action").is_none());
    let plain_form = screen.root().children().get(3).expect("form");
    assert_eq!(
        plain_form.html_passthrough().get("action").map(|v| v.string_value().to_string()),
        Some("/api/plain".to_string())
    );
}

/// The refusals: a bare action name (AE2108) and a gRPC action that a
/// `<form encType="multipart/form-data">` makes multipart (AE2110). The
/// removed `application/x-protobuf` encoding is an unknown option value
/// (AE2105); gRPC is chosen in `endpoints`.
#[test]
fn server_action_endpoint_refusals() {
    let config = r#"{
        "endpoints": {
            "routes": {
                "/api/web/*": { "mobile": "grpc", "web": "grpc-web" },
                "/api/upload": { "mobile": "grpc" }
            }
        }
    }"#;
    let tsx = r#"
        export default function App() {
            return (
                <Box id="root">
                    <Button id="bare" onClick={() => serverAction("checkout", {})}>Buy</Button>
                    <Button id="web" onClick={() => serverAction("/api/web/save", {})}>Save</Button>
                    <form id="upload" encType="multipart/form-data" onSubmit={() => serverAction("/api/upload", {})}>
                        <Text id="t">Upload</Text>
                    </form>
                    <Button id="proto" onClick={() => serverAction("/api/p", {}, { encType: "application/x-protobuf" })}>P</Button>
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_with_app_config("aether_jsx_endpoints_refusals", config, tsx, &mut sink);
    let messages = |code: &str| -> Vec<String> {
        sink.diagnostics().iter().filter(|d| d.code == code).map(|d| d.message.clone()).collect()
    };
    let bare = messages("AE2108");
    assert_eq!(bare.len(), 1, "{}", sink.to_text());
    assert!(bare[0].contains("`checkout`"), "{}", bare[0]);
    let transport = messages("AE2110");
    assert_eq!(transport.len(), 1, "{}", sink.to_text());
    assert!(transport[0].contains("multipart/form-data"), "{transport:?}");
    let proto = messages("AE2105");
    assert_eq!(proto.len(), 1, "{}", sink.to_text());
    assert!(proto[0].contains("application/x-protobuf"), "{}", proto[0]);
    assert!(messages("AE2111").is_empty(), "{}", sink.to_text());
    assert!(messages("AE2109").is_empty(), "{}", sink.to_text());
}

/// A malformed `endpoints` section is one AE2109, however many actions
/// there are, and the actions lower as HTTP+JSON.
#[test]
fn invalid_endpoints_config_is_reported_once() {
    let config =
        r#"{ "endpoints": { "routes": { "/api/*": { "mobile": "grpc", "grpc_method": "M" } } } }"#;
    let tsx = r#"
        export default function App() {
            return (
                <Box id="root">
                    <Button id="a" onClick={() => serverAction("/api/a", {})}>A</Button>
                    <Button id="b" onClick={() => serverAction("/api/b", {})}>B</Button>
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_with_app_config("aether_jsx_endpoints_invalid", config, tsx, &mut sink);
    let found: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE2109").collect();
    assert_eq!(found.len(), 1, "{}", sink.to_text());
    assert!(found[0].message.contains("partial_grpc_method"), "{}", found[0].message);
    assert!(found[0].file_path.ends_with("aether_app_config.json"), "{}", found[0].file_path);
}
