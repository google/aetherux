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

use super::manifest_js::prepare_manifest_entries;
use super::manifest_js::render_manifest_js;
use super::manifest_js::PreparedManifestEntry;
use super::manifest_js::ScriptEntryForm;

/// The global a sandbox frame defines before it loads a route's sandbox
/// script; the script's only top-level effect is one call to it.
pub const SANDBOX_REGISTER_GLOBAL: &str = "__ae_sandbox_register";

/// The files a route's executable code ships in.
///
/// One producer for both, so what the page runs and what only the sandbox may
/// run are decided in one place, by route trust:
///
/// * **Expressions and actions** (compiled from CEL and typed commands) are closures in `page_js`
///   on every route.
/// * **Script** -- the route's module and its `s_` handlers, authored JavaScript -- is real code in
///   `page_js` on a trusted route. On an untrusted route it is only in `sandbox_js`, and `page_js`
///   carries a `{sandbox: id}` marker per handler: the page never holds untrusted code, not even as
///   a string, and nothing anywhere has to compile text.
///
/// `page_js` is module-safe and self-registering: it can be inlined in a
/// `<script type="module">` or served as `routes/<route>.<hash>.js`. Hashes are
/// 8-hex FNV-1a of the text. A route with no code has an empty `page_js` and
/// hash; `sandbox_js` is `None` unless the route is untrusted and has script.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RouteScripts {
    pub page_js: String,
    pub page_hash: String,
    pub sandbox_js: Option<String>,
    pub sandbox_hash: Option<String>,
}

/// The URL directory route scripts are served from; a script's path under it
/// is [`RouteScripts::page_path`] / [`RouteScripts::sandbox_path`].
pub const ROUTE_SCRIPTS_URL_PREFIX: &str = "/_aether/scripts/routes/";

/// The URL a page names a route script by: `rel` (a [`RouteScripts::page_path`]
/// / [`RouteScripts::sandbox_path`]) under [`ROUTE_SCRIPTS_URL_PREFIX`], and,
/// inside a static build's `url_base` scope, under the app's base path.
pub fn route_script_url(rel: &str) -> String {
    crate::url_base::asset_url(&format!("{ROUTE_SCRIPTS_URL_PREFIX}{rel}")).into_owned()
}

/// On a page's inline route script: the URL of the same script, for a
/// client that fetched the page and imports its code rather than running
/// inline text (the SPA).
pub const ATTR_ROUTE_SCRIPT: &str = "ae-route-script";

/// The route's name as a script path stem: `/jsx/09_todomvc` is
/// `jsx/09_todomvc`, and the root is `index`. `None` for a route that cannot
/// be a path (a `..` or empty segment, or a character outside the safe set),
/// which then ships no external script.
pub fn route_script_stem(route: &str) -> Option<String> {
    let trimmed = route.trim_matches('/');
    if trimmed.is_empty() {
        return Some("index".to_string());
    }
    let ok = trimmed.split('/').all(|seg| {
        !seg.is_empty()
            && seg != "."
            && seg != ".."
            && seg.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    });
    ok.then(|| trimmed.to_string())
}

impl RouteScripts {
    /// `<stem>.<hash>.js`, relative to [`ROUTE_SCRIPTS_URL_PREFIX`].
    pub fn page_path(&self, route: &str) -> Option<String> {
        if self.page_js.is_empty() {
            return None;
        }
        Some(format!("{}.{}.js", route_script_stem(route)?, self.page_hash))
    }

    /// `<stem>.<hash>.sandbox.js`, relative to [`ROUTE_SCRIPTS_URL_PREFIX`].
    pub fn sandbox_path(&self, route: &str) -> Option<String> {
        let hash = self.sandbox_hash.as_deref()?;
        self.sandbox_js.as_ref()?;
        Some(format!("{}.{}.sandbox.js", route_script_stem(route)?, hash))
    }
}

#[cfg(test)]
pub fn generate_route_scripts(
    manifest_entries: &std::collections::HashMap<String, String>,
    repeater_vars: &std::collections::HashSet<String>,
    script_module: &str,
    is_trusted: bool,
) -> RouteScripts {
    generate_route_scripts_with_entity_bindings(
        manifest_entries,
        repeater_vars,
        script_module,
        is_trusted,
        &[],
        true,
    )
}

/// `is_development` selects the manifest's form (see [`render_manifest_js`]):
/// readable and individually guarded in development, compact in production.
pub fn generate_route_scripts_with_entity_bindings(
    manifest_entries: &std::collections::HashMap<String, String>,
    repeater_vars: &std::collections::HashSet<String>,
    script_module: &str,
    is_trusted: bool,
    entity_bindings: &[serde_json::Value],
    is_development: bool,
) -> RouteScripts {
    generate_route_scripts_with_bindings(
        manifest_entries,
        repeater_vars,
        script_module,
        is_trusted,
        entity_bindings,
        &[],
        is_development,
    )
}

pub fn generate_route_scripts_with_bindings(
    manifest_entries: &std::collections::HashMap<String, String>,
    repeater_vars: &std::collections::HashSet<String>,
    script_module: &str,
    is_trusted: bool,
    entity_bindings: &[serde_json::Value],
    derived_bindings: &[(String, String)],
    is_development: bool,
) -> RouteScripts {
    let entries = prepare_manifest_entries(manifest_entries, repeater_vars);
    route_scripts_from_prepared(
        &entries,
        script_module,
        is_trusted,
        entity_bindings,
        derived_bindings,
        is_development,
    )
}

pub(in crate::html) fn route_scripts_from_prepared(
    entries: &[PreparedManifestEntry],
    script_module: &str,
    is_trusted: bool,
    entity_bindings: &[serde_json::Value],
    derived_bindings: &[(String, String)],
    is_development: bool,
) -> RouteScripts {
    let module = script_module.trim();

    let manifest_form =
        if is_trusted { ScriptEntryForm::Closure } else { ScriptEntryForm::SandboxRef };
    let mut page_js = render_manifest_js(entries, manifest_form, is_development, module);
    if !entity_bindings.is_empty() {
        if let Ok(bindings_json) = serde_json::to_string(entity_bindings) {
            if !page_js.is_empty() {
                page_js.push('\n');
            }
            page_js.push_str(&format!(
                "window.__ae_entity_bindings = {bindings_json};\nwindow.Aether?.registerEntityBindings?.(window.__ae_entity_bindings);"
            ));
        }
    }
    if is_trusted && !module.is_empty() {
        if !page_js.is_empty() {
            page_js.push('\n');
        }
        page_js.push_str(script_module);
    }
    if !derived_bindings.is_empty() {
        if let Ok(specs_json) = serde_json::to_string(derived_bindings) {
            if !page_js.is_empty() {
                page_js.push('\n');
            }
            page_js.push_str(&format!(
                "(function(){{var g=typeof globalThis!==\"undefined\"?globalThis:window;g.Aether=g.Aether||{{}};g.Aether.helpers=g.Aether.helpers||{{}};var prev=g.Aether.helpers.__ae_derive;var specs={specs_json};function sameVal(a,b){{if(Object.is(a,b))return true;if(a===null||b===null||typeof a!==\"object\"||typeof b!==\"object\")return false;try{{return JSON.stringify(a)===JSON.stringify(b);}}catch(_){{return false;}}}}function runCel(A){{var base=A.state||A._liveState||{{}};var ctx=Object.create(base);var d=null;for(var i=0;i<specs.length;i++){{var k=specs[i][0],v=A.evalExpr(specs[i][1],ctx);Object.defineProperty(ctx,k,{{value:v,writable:true,enumerable:true,configurable:true}});var cur=typeof A.read===\"function\"?A.read(k):base[k];if(!sameVal(cur,v)){{if(!d)d={{}};d[k]=v;}}}}if(d){{if(typeof A.applyStateDelta===\"function\")A.applyStateDelta(d);else if(typeof A.applyStateUpdate===\"function\"){{for(var dk in d){{if(A.state)A.state[dk]=d[dk];if(A._liveState)A._liveState[dk]=d[dk];}}A.applyStateUpdate(d);}}}}}}function derive(){{var A=g.Aether;if(!A||typeof A.evalExpr!==\"function\")return;runCel(A);if(typeof prev===\"function\"){{prev();runCel(A);}}}}g.Aether.helpers.__ae_derive=derive;if(g.Aether.ready&&typeof g.Aether.evalExpr===\"function\")derive();}})();"
            ));
        }
    }
    let page_hash =
        if page_js.is_empty() { String::new() } else { crate::fnv1a_32_hex(page_js.as_bytes()) };

    let sandbox_js = if is_trusted { None } else { render_sandbox_js(entries, script_module) };
    let sandbox_hash = sandbox_js.as_ref().map(|s| crate::fnv1a_32_hex(s.as_bytes()));
    RouteScripts { page_js, page_hash, sandbox_js, sandbox_hash }
}

/// The untrusted half of a route: its `s_` handlers and its module, as real
/// functions registered with the sandbox frame. Each takes the four names a
/// page closure binds, so a handler's program is its closure body verbatim;
/// all are async so a program may `await`. `None` when there is no script.
pub(in crate::html) fn render_sandbox_js(
    entries: &[PreparedManifestEntry],
    script_module: &str,
) -> Option<String> {
    let handlers: Vec<String> = entries
        .iter()
        .filter(|e| e.key.starts_with("s_"))
        .map(|e| {
            format!(
                "    {}: async function(__ae_state, __ae_props, Aether, __ae_event) {{\n{}      {};\n    }}",
                e.esc_key, e.decls, e.clean_body
            )
        })
        .collect();
    let has_module = !script_module.trim().is_empty();
    if handlers.is_empty() && !has_module {
        return None;
    }
    let module_fn = if has_module {
        format!(
            "async function(__ae_state, __ae_props, Aether, __ae_event) {{\n{}\n  }}",
            script_module
        )
    } else {
        "null".to_string()
    };
    Some(format!(
        "globalThis.{}({{\n  handlers: {{\n{}\n  }},\n  module: {}\n}});",
        SANDBOX_REGISTER_GLOBAL,
        handlers.join(",\n"),
        module_fn
    ))
}
