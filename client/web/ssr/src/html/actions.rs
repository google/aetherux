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

use super::commands::extract_single_command_js;
use crate::warn_once;

/// Standard (padded) base64, for opaque bytes carried into page script.
pub(crate) fn base64_standard(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(A[(n >> 18) as usize & 63] as char);
        out.push(A[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Which of the two redundant handler encodings an `Action` actually carries.
///
/// The compiler lowers a handler to typed commands all-or-nothing and is meant to fall back to a
/// script *only* when some statement cannot be lowered, so [`ActionEncoding::Both`] is a compiler
/// defect rather than a case to be resolved by precedence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionEncoding {
    CommandsOnly,
    ScriptOnly,
    /// Both encodings present. Redundant, and free to drift apart unnoticed.
    Both,
    Neither,
}

pub fn classify_action_encoding(act: &layout_rust_proto::ActionView<'_>) -> ActionEncoding {
    let has_commands = !act.commands().is_empty() || act.has_commands_ref();
    let has_script = !act.script_payload().to_str().unwrap_or("").trim().is_empty();
    match (has_commands, has_script) {
        (true, true) => ActionEncoding::Both,
        (true, false) => ActionEncoding::CommandsOnly,
        (false, true) => ActionEncoding::ScriptOnly,
        (false, false) => ActionEncoding::Neither,
    }
}

/// `Action.commands_ref` as page script: the runtime evaluates the expression
/// at dispatch and runs the command-table entries it names (`runCommandsRef`
/// in `actions.ts`). `None` when the action has no reference.
pub(in crate::html) fn commands_ref_js(act: &layout_rust_proto::ActionView<'_>) -> Option<String> {
    if !act.has_commands_ref() {
        return None;
    }
    let expr_js = crate::expr::proto_ast_to_js_body(&act.commands_ref());
    if expr_js.trim().is_empty() {
        return None;
    }
    Some(format!("window.Aether?.runCommandsRef?.(({expr_js}), event)"))
}

/// Lowers an `Action` into the one JS string the web runtime will execute.
///
/// Encoding contract: a handler is lowered by the compiler to exactly one of CEL, typed
/// `commands`, or a `script_payload`, in that order of preference, and never a mixture. The
/// renderer's job is therefore to run *one complete encoding*, with the same precedence on every
/// platform:
///
/// 1. `commands` non-empty -> run the typed commands. If a script is also present it is a compiler
///    defect ([`ActionEncoding::Both`]); it is reported once and ignored.
/// 2. otherwise `script_payload` non-empty -> run the script.
/// 3. otherwise nothing.
///
/// Typed commands win because they are a bounded, enumerable vocabulary the renderer can reason
/// about, `script_payload` is arbitrary JavaScript, and Android/iOS `handleProtoAction` already
/// run the typed encoding. Web used to prefer the script, so one `Action` took the typed path on
/// native and the JS path here, and nothing compared the two.
///
/// Lowering the command list to JS is **all-or-nothing**: either every command in the list has a
/// web lowering and the whole typed handler runs, or none of it does. Running the subset that
/// happened to lower would execute a handler the author never wrote (part command, part nothing).
/// When the list cannot be lowered in full and a script is present, the *complete* script runs
/// instead -- a transitional path that exists only while the compiler still emits both encodings,
/// and one that is reported loudly because it means [`extract_single_command_js`] has a coverage
/// gap. Today every `CommandType` has a lowering arm, so this only triggers for a degenerate
/// command instance (e.g. a `Custom` dialog with no target node and no message) or a future
/// command type added without a web arm.
pub fn extract_action_string(act: &layout_rust_proto::ActionView<'_>) -> Option<String> {
    extract_action(act).map(|(js, _)| js)
}

/// [`extract_action_string`], also saying which encoding the JavaScript came
/// from: that decides the handler's manifest id prefix (`a_` / `s_`) and
/// whether an untrusted route may run it in the main realm.
pub fn extract_action(
    act: &layout_rust_proto::ActionView<'_>,
) -> Option<(String, crate::expr::ActionSource)> {
    use crate::expr::ActionSource;
    let script = act.script_payload().to_str().unwrap_or("");
    let encoding = classify_action_encoding(act);
    let ref_js = commands_ref_js(act);

    if act.commands().is_empty() {
        if let Some(r) = ref_js.clone() {
            if encoding == ActionEncoding::Both {
                warn_once(
                    format!("dual:ref:{script}"),
                    &format!(
                        "⚠️ [Aether Compiler] Action carries BOTH commands_ref and a \
                         script_payload. Rendering the typed reference and discarding the \
                         script. Discarded script: {script:?}"
                    ),
                );
            }
            return Some((r, ActionSource::Commands));
        }
    }

    if !act.commands().is_empty() {
        // `collect` into `Option<Vec<_>>` is `None` as soon as any single command fails to lower,
        // which is exactly the all-or-nothing rule.
        let lowered: Option<Vec<String>> =
            act.commands().iter().map(|c| extract_single_command_js(&c)).collect();
        let lowered = lowered.map(|mut v| {
            v.extend(ref_js.clone());
            v
        });
        let signature: String = act
            .commands()
            .iter()
            .map(|c| i32::from(c.r#type()).to_string())
            .collect::<Vec<_>>()
            .join(",");

        match lowered {
            Some(js_actions) => {
                if encoding == ActionEncoding::Both {
                    warn_once(
                        format!("dual:{signature}:{script}"),
                        &format!(
                            "⚠️ [Aether Compiler] Action carries BOTH typed commands and a \
                             script_payload. These are redundant encodings of one handler and \
                             may disagree. Rendering the typed commands and discarding the \
                             script. Fix the compiler to emit only one. Discarded script: \
                             {script:?}"
                        ),
                    );
                }
                return Some((js_actions.join("; "), ActionSource::Commands));
            }
            None if encoding == ActionEncoding::Both => {
                warn_once(
                    format!("nolower:{signature}:{script}"),
                    &format!(
                        "⚠️ [Aether Web] Action has typed commands [{signature}] but at least one \
                         cannot be lowered to JS by extract_single_command_js. Not running a \
                         partial command list; running the complete script_payload instead. This \
                         is a web renderer coverage gap, not a compiler defect, and this fallback \
                         disappears once the compiler stops emitting both encodings. Script: \
                         {script:?}"
                    ),
                );
                return Some((script.to_string(), ActionSource::Script));
            }
            None => {
                warn_once(
                    format!("dropped:{signature}"),
                    &format!(
                        "⚠️ [Aether Web] Action has typed commands [{signature}] but at least one \
                         cannot be lowered to JS by extract_single_command_js, and there is no \
                         script_payload to fall back to. The handler is dropped rather than run \
                         partially. Add a web lowering for the missing command."
                    ),
                );
                return None;
            }
        }
    }

    if !script.trim().is_empty() {
        return Some((script.to_string(), ActionSource::Script));
    }
    None
}

/// A handler as the manifest holds it: its id (`a_…` / `s_…`), the normalized
/// JavaScript the id hashes, and where that JavaScript came from.
///
/// The one place a handler id is computed, so the attribute stamped on an
/// element and the manifest entry registered for it cannot disagree.
pub(in crate::html) struct ManifestAction {
    pub id: String,
    pub body: String,
    pub source: crate::expr::ActionSource,
}

/// On a trusted route, an action the compiler also spelled as a call to the
/// authored helper the route's script module publishes
/// (`Action.trusted_web_script`) is that call: the same function the native
/// `commands` were lowered from, run as written instead of as their (larger)
/// JavaScript translation. Untrusted routes and native clients keep the
/// commands.
pub(in crate::html) fn manifest_action(
    act: &layout_rust_proto::ActionView<'_>,
    is_trusted: bool,
) -> Option<ManifestAction> {
    if let Some(script) = crate::expr::trusted_web_script(act, is_trusted) {
        let body = crate::expr::normalize_item_action_expr(script);
        if !body.trim().is_empty() {
            let source = crate::expr::ActionSource::Script;
            return Some(ManifestAction {
                id: crate::expr::compute_action_id(source, &body),
                body,
                source,
            });
        }
    }
    let (js, source) = extract_action(act)?;
    let body = crate::expr::normalize_item_action_expr(&js);
    if body.trim().is_empty() {
        return None;
    }
    Some(ManifestAction { id: crate::expr::compute_action_id(source, &body), body, source })
}

/// [`manifest_action`] for a node's action. A keyed `once` (`Action.once_key`,
/// STATE_SEMANTICS.md §12) is deduplicated by its key's value for the session,
/// as on Android and iOS: the body first claims the key through
/// `Aether.claimOnce`, which returns false once the key has run.
pub(in crate::html) fn node_manifest_action(
    act: &layout_rust_proto::ActionView<'_>,
    is_trusted: bool,
) -> Option<ManifestAction> {
    let m = manifest_action(act, is_trusted)?;
    if !act.once() || !act.has_once_key() {
        return Some(m);
    }
    let key_js = crate::expr::proto_ast_to_js_body(&act.once_key());
    let body =
        format!("if (window.Aether?.claimOnce?.(String({key_js})) !== false) {{ {} }}", m.body);
    Some(ManifestAction {
        id: crate::expr::compute_action_id(m.source, &body),
        body,
        source: m.source,
    })
}

/// Whether a script handler calls `name(` on its event -- `preventDefault` or
/// `stopPropagation` -- in a way the untrusted-route sandbox cannot honour
/// (the frame runs after the parent's dispatch has returned). Deliberately a
/// text test: a false positive costs one attribute, and a false negative is
/// reported by the frame at run time (`warn_once` when the flag is absent).
pub(in crate::html) fn script_calls_event_method(body: &str, name: &str) -> bool {
    let needle = format!(".{name}(");
    body.contains(&needle) || body.contains(&format!("?.{name}?.("))
}
