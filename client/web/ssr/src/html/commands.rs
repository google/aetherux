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

use super::actions::base64_standard;
use super::proto_util::literal_value_to_string;
use super::proto_util::literal_value_view_to_json;
use super::proto_util::sorted_map_entries;
use super::tags::prefetch_strategy_to_html;
use super::tags::screen_transition_to_html;

/// Whether `cmd` (or any command nested in it) is a server action whose web transport is
/// gRPC-Web, i.e. whether the page needs the lazy `grpc` plugin.
pub(in crate::html) fn command_uses_web_grpc(cmd: &layout_rust_proto::CommandView<'_>) -> bool {
    use layout_rust_proto::CommandType;
    match cmd.r#type() {
        CommandType::ServerAction => {
            let p = cmd.server_action_params();
            p.web_transport() == layout_rust_proto::ActionTransport::Grpc
                || p.on_success().iter().any(|c| command_uses_web_grpc(&c))
                || p.on_error().iter().any(|c| command_uses_web_grpc(&c))
        }
        CommandType::Delayed => {
            let p = cmd.delayed_command_params();
            p.has_command() && command_uses_web_grpc(&p.command())
        }
        CommandType::Parallel => {
            let p = cmd.parallel_command_params();
            p.commands().iter().any(|c| command_uses_web_grpc(&c))
                || p.on_success().iter().any(|c| command_uses_web_grpc(&c))
                || p.on_error().iter().any(|c| command_uses_web_grpc(&c))
        }
        CommandType::FetchResource => {
            let p = cmd.fetch_resource_params();
            p.on_success().iter().any(|c| command_uses_web_grpc(&c))
                || p.on_error().iter().any(|c| command_uses_web_grpc(&c))
        }
        CommandType::Clipboard => {
            let p = cmd.clipboard_params();
            p.on_success().iter().any(|c| command_uses_web_grpc(&c))
                || p.on_error().iter().any(|c| command_uses_web_grpc(&c))
        }
        CommandType::Batch => {
            cmd.batch_params().commands().iter().any(|c| command_uses_web_grpc(&c))
        }
        CommandType::Dialog => {
            let p = cmd.dialog_params();
            p.on_confirm().iter().any(|c| command_uses_web_grpc(&c))
                || p.on_cancel().iter().any(|c| command_uses_web_grpc(&c))
        }
        CommandType::Conditional => {
            let p = cmd.conditional_params();
            p.then_commands().iter().any(|c| command_uses_web_grpc(&c))
                || p.else_commands().iter().any(|c| command_uses_web_grpc(&c))
        }
        CommandType::Camera => {
            let p = cmd.camera_params();
            p.on_success().iter().any(|c| command_uses_web_grpc(&c))
                || p.on_error().iter().any(|c| command_uses_web_grpc(&c))
        }
        CommandType::SetTimer => {
            cmd.set_timer_params().commands().iter().any(|c| command_uses_web_grpc(&c))
        }
        CommandType::ForEach => {
            cmd.for_each_params().commands().iter().any(|c| command_uses_web_grpc(&c))
        }
        CommandType::Let => cmd.let_params().commands().iter().any(|c| command_uses_web_grpc(&c)),
        CommandType::Auth => {
            let p = cmd.auth_params();
            p.on_success().iter().any(|c| command_uses_web_grpc(&c))
                || p.on_error().iter().any(|c| command_uses_web_grpc(&c))
        }
        CommandType::Notifications => {
            let p = cmd.notifications_params();
            p.on_success().iter().any(|c| command_uses_web_grpc(&c))
                || p.on_error().iter().any(|c| command_uses_web_grpc(&c))
        }
        _ => false,
    }
}

/// Whether `cmd` (or any command nested in it) is a `NOTIFICATIONS` command,
/// i.e. whether the page needs the lazy `notifications` plugin.
pub(in crate::html) fn command_uses_notifications(
    cmd: &layout_rust_proto::CommandView<'_>,
) -> bool {
    use layout_rust_proto::CommandType;
    match cmd.r#type() {
        CommandType::Notifications => true,
        CommandType::ServerAction => {
            let p = cmd.server_action_params();
            p.on_success().iter().any(|c| command_uses_notifications(&c))
                || p.on_error().iter().any(|c| command_uses_notifications(&c))
        }
        CommandType::Delayed => {
            let p = cmd.delayed_command_params();
            p.has_command() && command_uses_notifications(&p.command())
        }
        CommandType::Parallel => {
            let p = cmd.parallel_command_params();
            p.commands().iter().any(|c| command_uses_notifications(&c))
                || p.on_success().iter().any(|c| command_uses_notifications(&c))
                || p.on_error().iter().any(|c| command_uses_notifications(&c))
        }
        CommandType::FetchResource => {
            let p = cmd.fetch_resource_params();
            p.on_success().iter().any(|c| command_uses_notifications(&c))
                || p.on_error().iter().any(|c| command_uses_notifications(&c))
        }
        CommandType::Clipboard => {
            let p = cmd.clipboard_params();
            p.on_success().iter().any(|c| command_uses_notifications(&c))
                || p.on_error().iter().any(|c| command_uses_notifications(&c))
        }
        CommandType::Batch => {
            cmd.batch_params().commands().iter().any(|c| command_uses_notifications(&c))
        }
        CommandType::Dialog => {
            let p = cmd.dialog_params();
            p.on_confirm().iter().any(|c| command_uses_notifications(&c))
                || p.on_cancel().iter().any(|c| command_uses_notifications(&c))
        }
        CommandType::Conditional => {
            let p = cmd.conditional_params();
            p.then_commands().iter().any(|c| command_uses_notifications(&c))
                || p.else_commands().iter().any(|c| command_uses_notifications(&c))
        }
        CommandType::Camera => {
            let p = cmd.camera_params();
            p.on_success().iter().any(|c| command_uses_notifications(&c))
                || p.on_error().iter().any(|c| command_uses_notifications(&c))
        }
        CommandType::SetTimer => {
            cmd.set_timer_params().commands().iter().any(|c| command_uses_notifications(&c))
        }
        CommandType::ForEach => {
            cmd.for_each_params().commands().iter().any(|c| command_uses_notifications(&c))
        }
        CommandType::Let => {
            cmd.let_params().commands().iter().any(|c| command_uses_notifications(&c))
        }
        CommandType::Auth => {
            let p = cmd.auth_params();
            p.on_success().iter().any(|c| command_uses_notifications(&c))
                || p.on_error().iter().any(|c| command_uses_notifications(&c))
        }
        _ => false,
    }
}

/// Whether `cmd` (or any command nested in it) uses a device API handled by the
/// lazy `device` plugin (haptics, clipboard, share, camera, or alert/confirm/button
/// dialogs). Pure node-targeted `<Dialog>` open/close uses `overlays`, not `device`.
pub(in crate::html) fn command_uses_device(cmd: &layout_rust_proto::CommandView<'_>) -> bool {
    use layout_rust_proto::CommandType;
    match cmd.r#type() {
        CommandType::Haptic | CommandType::Clipboard | CommandType::Share | CommandType::Camera => {
            true
        }
        CommandType::Dialog => {
            let p = cmd.dialog_params();
            let tid = p.target_node_id().to_str().unwrap_or("");
            let uses_device_dialog = tid.is_empty()
                && (!p.title().is_empty()
                    || !p.message().is_empty()
                    || p.has_title_expr()
                    || p.has_message_expr()
                    || matches!(
                        p.dialog_type(),
                        layout_rust_proto::dialog_params::DialogType::Alert
                            | layout_rust_proto::dialog_params::DialogType::Confirm
                    ));
            uses_device_dialog
                || p.on_confirm().iter().any(|c| command_uses_device(&c))
                || p.on_cancel().iter().any(|c| command_uses_device(&c))
        }
        CommandType::ServerAction => {
            let p = cmd.server_action_params();
            p.on_success().iter().any(|c| command_uses_device(&c))
                || p.on_error().iter().any(|c| command_uses_device(&c))
        }
        CommandType::Delayed => {
            let p = cmd.delayed_command_params();
            p.has_command() && command_uses_device(&p.command())
        }
        CommandType::Parallel => {
            let p = cmd.parallel_command_params();
            p.commands().iter().any(|c| command_uses_device(&c))
                || p.on_success().iter().any(|c| command_uses_device(&c))
                || p.on_error().iter().any(|c| command_uses_device(&c))
        }
        CommandType::FetchResource => {
            let p = cmd.fetch_resource_params();
            p.on_success().iter().any(|c| command_uses_device(&c))
                || p.on_error().iter().any(|c| command_uses_device(&c))
        }
        CommandType::Batch => cmd.batch_params().commands().iter().any(|c| command_uses_device(&c)),
        CommandType::Conditional => {
            let p = cmd.conditional_params();
            p.then_commands().iter().any(|c| command_uses_device(&c))
                || p.else_commands().iter().any(|c| command_uses_device(&c))
        }
        CommandType::SetTimer => {
            cmd.set_timer_params().commands().iter().any(|c| command_uses_device(&c))
        }
        CommandType::ForEach => {
            cmd.for_each_params().commands().iter().any(|c| command_uses_device(&c))
        }
        CommandType::Let => cmd.let_params().commands().iter().any(|c| command_uses_device(&c)),
        CommandType::Auth => {
            let p = cmd.auth_params();
            p.on_success().iter().any(|c| command_uses_device(&c))
                || p.on_error().iter().any(|c| command_uses_device(&c))
        }
        CommandType::Notifications => {
            let p = cmd.notifications_params();
            p.on_success().iter().any(|c| command_uses_device(&c))
                || p.on_error().iter().any(|c| command_uses_device(&c))
        }
        _ => false,
    }
}

/// An ALERT or CONFIRM through the runtime's `Aether.dialog.present`
/// (client/web/runtime/src/plugins/device.ts), which shows the labelled
/// dialog and resolves the answer -- or, on an untrusted route, shows the
/// in-viewport notice and resolves `null`, so nothing below runs. A confirm
/// writes its answer to the result key, then the button's list runs. The
/// lists lower all-or-nothing, like a handler: a nested command without a web
/// lowering makes the whole dialog unlowerable rather than silently partial.
pub(in crate::html) fn dialog_present_js(
    p: &layout_rust_proto::DialogParamsView<'_>,
    is_confirm: bool,
) -> Option<String> {
    let lower_list = |cmds: ::protobuf::RepeatedView<'_, layout_rust_proto::Command>| {
        cmds.iter().map(|c| extract_single_command_js(&c)).collect::<Option<Vec<String>>>()
    };
    let on_confirm = lower_list(p.on_confirm())?;
    let on_cancel = lower_list(p.on_cancel())?;
    let t_key = p.target_state_key().to_str().unwrap_or("");
    let t_bind = p.target_binding().to_str().unwrap_or("");
    let opts_js = if p.has_title_expr() || p.has_message_expr() {
        let type_js = crate::js::quote(if is_confirm { "confirm" } else { "alert" });
        let title_js = if p.has_title_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.title_expr()))
        } else {
            crate::js::quote(p.title().to_str().unwrap_or(""))
        };
        let msg_js = if p.has_message_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.message_expr()))
        } else {
            crate::js::quote(p.message().to_str().unwrap_or(""))
        };
        let confirm_js = crate::js::quote(p.confirm_label().to_str().unwrap_or(""));
        let cancel_js = crate::js::quote(p.cancel_label().to_str().unwrap_or(""));
        format!(
            "{{ type: {type_js}, title: {title_js}, message: {msg_js}, confirmLabel: {confirm_js}, cancelLabel: {cancel_js} }}"
        )
    } else {
        let opts = serde_json::json!({
            "type": if is_confirm { "confirm" } else { "alert" },
            "title": p.title().to_str().unwrap_or(""),
            "message": p.message().to_str().unwrap_or(""),
            "confirmLabel": p.confirm_label().to_str().unwrap_or(""),
            "cancelLabel": p.cancel_label().to_str().unwrap_or(""),
        });
        crate::js::json_in_script(&opts.to_string())
    };
    let writes = if is_confirm && (!t_key.is_empty() || !t_bind.is_empty()) {
        format!(
            "if (window.Aether?.state) {{ if ({t_key}) Aether.state[{t_key}] = __ok; if ({t_bind}) Aether.state[{t_bind}] = __ok; }} ",
            t_key = crate::js::quote(t_key),
            t_bind = crate::js::quote(t_bind),
        )
    } else {
        String::new()
    };
    let branch = |cmds: &[String]| {
        if cmds.is_empty() {
            String::new()
        } else {
            format!("{};", cmds.join("; "))
        }
    };
    let lists = match (on_confirm.is_empty(), on_cancel.is_empty()) {
        (true, true) => String::new(),
        _ => format!("if (__ok) {{ {} }} else {{ {} }}", branch(&on_confirm), branch(&on_cancel)),
    };
    Some(format!(
        "(() => {{ const __present = window.Aether?.dialog?.present; if (typeof __present !== 'function') {{ console.warn('[Aether] dialog: the runtime has no Aether.dialog.present'); return Promise.resolve(null); }} return __present({opts}).then(__ok => {{ if (__ok === null) return __ok; {writes}{lists} return __ok; }}); }})()",
        opts = opts_js,
    ))
}

/// A `CONDITIONAL` as an expression (it can sit where any lowered command
/// does, e.g. inside the `once` wrapper): the condition is evaluated once and
/// picks one list, which runs in order. Only boolean `true` or its state
/// string `"true"` takes the then list; anything else, a throw included, takes
/// the else list (STATE_SEMANTICS.md §18). Both lists lower all-or-nothing, as
/// a dialog's do: a nested command without a web lowering makes the whole
/// conditional unlowerable, never one that silently skips part of a branch.
pub(in crate::html) fn conditional_js(
    p: &layout_rust_proto::ConditionalParamsView<'_>,
) -> Option<String> {
    let lower_list = |cmds: ::protobuf::RepeatedView<'_, layout_rust_proto::Command>| {
        cmds.iter().map(|c| extract_single_command_js(&c)).collect::<Option<Vec<String>>>()
    };
    let then_js = lower_list(p.then_commands())?;
    let else_js = lower_list(p.else_commands())?;
    if then_js.is_empty() && else_js.is_empty() {
        return None;
    }
    let cond_js = if p.has_condition() {
        crate::expr::proto_ast_to_js_body(&p.condition())
    } else {
        "false".to_string()
    };
    let block = |cmds: &[String]| {
        if cmds.is_empty() {
            String::new()
        } else {
            format!(" {}; ", cmds.join("; "))
        }
    };
    Some(format!(
        "(() => {{ let __c; try {{ __c = ({cond_js}); }} catch (_) {{ __c = false; }} if (__c === true || __c === 'true') {{{}}} else {{{}}} }})()",
        block(&then_js),
        block(&else_js),
    ))
}

/// Manifest id of the page's command-table data entry (`{key: handlerId}`);
/// `runCommandsRef` in `actions.ts` reads the same id.
pub(in crate::html) const COMMAND_TABLE_MANIFEST_ID: &str = "e_command_table";

pub(crate) fn extract_single_command_js(
    cmd: &layout_rust_proto::CommandView<'_>,
) -> Option<String> {
    let inner = extract_single_command_js_inner(cmd)?;
    if !cmd.once() {
        return Some(inner);
    }
    let key_js = if cmd.has_once_key() {
        format!("String(({}))", crate::expr::proto_ast_to_js_body(&cmd.once_key()))
    } else {
        crate::js::quote(&crate::expr::compute_action_id(
            crate::expr::ActionSource::Commands,
            &inner,
        ))
    };
    Some(format!(
        "(() => {{ if (window.Aether?.claimOnce?.({key_js}) !== false) {{ {inner}; }} }})()"
    ))
}

pub(in crate::html) fn extract_single_command_js_inner(
    cmd: &layout_rust_proto::CommandView<'_>,
) -> Option<String> {
    let t = cmd.r#type();
    if t == layout_rust_proto::CommandType::SetState {
        let p = cmd.set_state_params();
        if p.has_key_expr() {
            let key_js = crate::expr::proto_ast_to_js_body(&p.key_expr());
            let val_js = if p.has_value_expr() {
                format!("({})", crate::expr::proto_ast_to_js_body(&p.value_expr()))
            } else if p.has_value() && (p.value().has_list_value() || p.value().has_struct_value())
            {
                let json = literal_value_view_to_json(p.value()).to_string();
                format!("JSON.parse({})", crate::js::quote(&json))
            } else {
                let v_str =
                    if p.has_value() { literal_value_to_string(&p.value()) } else { String::new() };
                crate::js::quote(&v_str)
            };
            return Some(format!(
                "(() => {{ const __k = String(({key_js}) ?? ''); if (__k.startsWith('storage.') && window.Aether?.storage) {{ Aether.storage[__k.slice(8)] = {val_js}; }} else if (__k.startsWith('session.') && window.Aether?.session) {{ Aether.session[__k.slice(8)] = {val_js}; }} }})()"
            ));
        }
        let k = p.key().to_str().unwrap_or("");
        if p.has_value_expr() {
            let expr_js = crate::expr::proto_ast_to_js_body(&p.value_expr());
            if k.starts_with("storage.") {
                let subkey = &k[8..];
                Some(format!(
                    "if(window.Aether?.storage) {{ Aether.storage[{}] = ({}); }}",
                    crate::js::quote(&subkey),
                    expr_js
                ))
            } else if k.starts_with("session.") {
                let subkey = &k[8..];
                Some(format!(
                    "if(window.Aether?.session) {{ Aether.session[{}] = ({}); }}",
                    crate::js::quote(&subkey),
                    expr_js
                ))
            } else {
                Some(format!(
                    "if(window.Aether?.state) {{ Aether.state[{}] = ({}); }}",
                    crate::js::quote(&k),
                    expr_js
                ))
            }
        } else if p.has_value() && (p.value().has_list_value() || p.value().has_struct_value()) {
            // A list or an object is written as itself, as the CEL path writes
            // one; `JSON.parse` of the quoted text keeps any `</script>` inert.
            let json = literal_value_view_to_json(p.value()).to_string();
            let value_js = format!("JSON.parse({})", crate::js::quote(&json));
            let (store, subkey) = if let Some(sub) = k.strip_prefix("storage.") {
                ("storage", sub)
            } else if let Some(sub) = k.strip_prefix("session.") {
                ("session", sub)
            } else {
                ("state", k)
            };
            Some(format!(
                "if(window.Aether?.{store}) {{ Aether.{store}[{}] = {}; }}",
                crate::js::quote(subkey),
                value_js
            ))
        } else {
            let v_str =
                if p.has_value() { literal_value_to_string(&p.value()) } else { "".to_string() };
            if k.starts_with("storage.") {
                let subkey = &k[8..];
                Some(format!(
                    "if(window.Aether?.storage) {{ Aether.storage[{}] = {}; }}",
                    crate::js::quote(&subkey),
                    crate::js::quote(&v_str)
                ))
            } else if k.starts_with("session.") {
                let subkey = &k[8..];
                Some(format!(
                    "if(window.Aether?.session) {{ Aether.session[{}] = {}; }}",
                    crate::js::quote(&subkey),
                    crate::js::quote(&v_str)
                ))
            } else if p.has_value() {
                let v = p.value();
                if v.has_int_value() {
                    Some(format!(
                        "if(window.Aether?.state) {{ Aether.state[{}] = {}; }}",
                        crate::js::quote(&k),
                        v.int_value()
                    ))
                } else if v.has_double_value() {
                    Some(format!(
                        "if(window.Aether?.state) {{ Aether.state[{}] = {}; }}",
                        crate::js::quote(&k),
                        v.double_value()
                    ))
                } else if v.has_bool_value() {
                    Some(format!(
                        "if(window.Aether?.state) {{ Aether.state[{}] = {}; }}",
                        crate::js::quote(&k),
                        v.bool_value()
                    ))
                } else {
                    Some(format!(
                        "if(window.Aether?.state) {{ Aether.state[{}] = {}; }}",
                        crate::js::quote(&k),
                        crate::js::quote(&v_str)
                    ))
                }
            } else {
                Some(format!(
                    "if(window.Aether?.state) {{ Aether.state[{}] = {}; }}",
                    crate::js::quote(&k),
                    crate::js::quote(&v_str)
                ))
            }
        }
    } else if t == layout_rust_proto::CommandType::ToggleState {
        let p = cmd.toggle_state_params();
        let k = p.key().to_str().unwrap_or("");
        if k.starts_with("storage.") {
            let subkey = &k[8..];
            Some(format!(
                "if(window.Aether?.storage) {{ Aether.storage[{}] = !Aether.storage[{}]; }}",
                crate::js::quote(&subkey),
                crate::js::quote(&subkey)
            ))
        } else if k.starts_with("session.") {
            let subkey = &k[8..];
            Some(format!(
                "if(window.Aether?.session) {{ Aether.session[{}] = !Aether.session[{}]; }}",
                crate::js::quote(&subkey),
                crate::js::quote(&subkey)
            ))
        } else {
            Some(format!(
                "if(window.Aether?.state) {{ Aether.state[{}] = !Aether.state[{}]; }}",
                crate::js::quote(&k),
                crate::js::quote(&k)
            ))
        }
    } else if t == layout_rust_proto::CommandType::Navigate {
        let p = cmd.navigate_params();
        let s_id = p.screen_id().to_str().unwrap_or("");
        let delta = p.history_delta();
        if delta != 0 {
            if delta == -1 {
                Some("(typeof navigateTo === 'function' ? navigateTo(-1) : (window.Aether?.router ? Aether.router.back() : history.back()))".to_string())
            } else {
                Some(format!(
                    "(typeof navigateTo === 'function' ? navigateTo({delta}) : (window.Aether?.navigate ? Aether.navigate({delta}) : history.go({delta})))",
                    delta = delta
                ))
            }
        } else {
            let replace = p.replace();
            let transition_opt = screen_transition_to_html(p.transition());
            let prefetch_opt = prefetch_strategy_to_html(p.prefetch_strategy());
            let mut opts_parts = Vec::new();
            if replace {
                opts_parts.push("replace: true".to_string());
            } else if transition_opt.is_some() || prefetch_opt.is_some() {
                opts_parts.push("replace: false".to_string());
            }
            if let Some(tr) = transition_opt {
                opts_parts.push(format!("transition: {}", crate::js::quote(&tr)));
            }
            if let Some(pf) = prefetch_opt {
                opts_parts.push(format!("prefetchStrategy: {}", crate::js::quote(&pf)));
            }
            let opts_js = if opts_parts.is_empty() {
                String::new()
            } else {
                format!("{{{}}}", opts_parts.join(", "))
            };
            if p.has_screen_id_expr() {
                let target_expr = crate::expr::proto_ast_to_js_body(&p.screen_id_expr());
                if !opts_js.is_empty() {
                    let fallback = if replace {
                        format!("location.replace({target})", target = target_expr)
                    } else {
                        format!("(location.href = {target})", target = target_expr)
                    };
                    Some(format!(
                        "(typeof navigateTo === 'function' ? navigateTo({target}, {opts}) : (window.Aether?.navigate ? Aether.navigate({target}, {opts}) : {fallback}))",
                        target = target_expr,
                        opts = opts_js,
                        fallback = fallback
                    ))
                } else {
                    Some(format!(
                        "(typeof navigateTo === 'function' ? navigateTo({target}) : (window.Aether?.navigate ? Aether.navigate({target}) : (location.href = {target})))",
                        target = target_expr
                    ))
                }
            } else if !s_id.is_empty() {
                // The fallback branch assigns this to `location.href`, so it
                // is a URL sink like any `href` and gets the same policy.
                let target = crate::js::quote(&crate::safe_url(s_id));
                if !opts_js.is_empty() {
                    let fallback = if replace {
                        format!("location.replace({target})")
                    } else {
                        format!("(location.href = {target})")
                    };
                    Some(format!(
                        "(typeof navigateTo === 'function' ? navigateTo({target}, {opts}) : (window.Aether?.navigate ? Aether.navigate({target}, {opts}) : {fallback}))",
                        target = target,
                        opts = opts_js,
                        fallback = fallback
                    ))
                } else {
                    Some(format!(
                        "(typeof navigateTo === 'function' ? navigateTo({target}) : (window.Aether?.navigate ? Aether.navigate({target}) : (location.href = {target})))",
                        target = target
                    ))
                }
            } else {
                None
            }
        }
    } else if t == layout_rust_proto::CommandType::Delayed {
        let p = cmd.delayed_command_params();
        let delay_js = if p.has_delay_ms_expr() {
            format!(
                "Math.max(0, Number(({})) || 0)",
                crate::expr::proto_ast_to_js_body(&p.delay_ms_expr())
            )
        } else {
            p.delay_ms().max(0).to_string()
        };
        if p.has_command() {
            if let Some(inner_js) = extract_single_command_js(&p.command()) {
                return Some(format!("setTimeout(() => {{ {}; }}, {})", inner_js, delay_js));
            }
        }
        None
    } else if t == layout_rust_proto::CommandType::Parallel {
        let p = cmd.parallel_command_params();
        let parts: Vec<String> = p
            .commands()
            .iter()
            .filter_map(|c| extract_single_command_js(&c))
            .map(|js| format!("Promise.resolve().then(() => {{ {}; }})", js))
            .collect();
        if !parts.is_empty() {
            let base = format!("Promise.all([{}])", parts.join(", "));
            let on_success_cmds: Vec<String> = p
                .on_success()
                .iter()
                .map(|c| extract_single_command_js(&c))
                .collect::<Option<_>>()?;
            let on_error_cmds: Vec<String> = p
                .on_error()
                .iter()
                .map(|c| extract_single_command_js(&c))
                .collect::<Option<_>>()?;
            let error_state_key = p.error_state_key().to_str().unwrap_or("");
            if on_success_cmds.is_empty() && on_error_cmds.is_empty() && error_state_key.is_empty()
            {
                Some(base)
            } else {
                Some(format!(
                    "{base}.then(() => {{ {on_success_js} }}).catch(err => {{ if ({error_state_key} && window.Aether?.state) Aether.state[{error_state_key}] = String(err?.message || err); {on_error_js} }})",
                    base = base,
                    on_success_js = if !on_success_cmds.is_empty() {
                        format!("{};", on_success_cmds.join("; "))
                    } else {
                        String::new()
                    },
                    error_state_key = crate::js::quote(&error_state_key),
                    on_error_js = if !on_error_cmds.is_empty() {
                        format!("{};", on_error_cmds.join("; "))
                    } else {
                        String::new()
                    },
                ))
            }
        } else {
            None
        }
    } else if t == layout_rust_proto::CommandType::SetTimer {
        // The runtime's timer registry (`Aether.setTimer`,
        // client/web/runtime/src/plugins/actions.ts). The commands lower all-or-nothing,
        // like a handler.
        let p = cmd.set_timer_params();
        let id_js = if p.has_timer_id_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.timer_id_expr()))
        } else {
            crate::js::quote(p.timer_id().to_str().unwrap_or(""))
        };
        let ms_js = if p.has_interval_ms_expr() {
            format!(
                "Math.max(0, Number(({})) || 0)",
                crate::expr::proto_ast_to_js_body(&p.interval_ms_expr())
            )
        } else {
            p.interval_ms().max(0).to_string()
        };
        let parts: Vec<String> =
            p.commands().iter().map(|c| extract_single_command_js(&c)).collect::<Option<_>>()?;
        if parts.is_empty() {
            return None;
        }
        Some(format!(
            "window.Aether?.setTimer?.({id_js}, {ms_js}, {repeat}, () => {{ {body}; }})",
            repeat = p.repeat(),
            body = parts.join("; "),
        ))
    } else if t == layout_rust_proto::CommandType::CancelTimer {
        let p = cmd.cancel_timer_params();
        let id_js = if p.has_timer_id_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.timer_id_expr()))
        } else {
            crate::js::quote(p.timer_id().to_str().unwrap_or(""))
        };
        Some(format!("window.Aether?.cancelTimer?.({id_js})"))
    } else if t == layout_rust_proto::CommandType::ForEach {
        super::loops::for_each_js(&cmd.for_each_params())
    } else if t == layout_rust_proto::CommandType::Let {
        super::loops::let_js(&cmd.let_params())
    } else if t == layout_rust_proto::CommandType::Conditional {
        conditional_js(&cmd.conditional_params())
    } else if t == layout_rust_proto::CommandType::Batch {
        let p = cmd.batch_params();
        let parts: Vec<String> =
            p.commands().iter().filter_map(|c| extract_single_command_js(&c)).collect();
        if !parts.is_empty() {
            Some(format!(
                "window.Aether?.beginBatch?.(); try {{ {} }} finally {{ window.Aether?.commitBatch?.(); }}",
                parts.join("; ")
            ))
        } else {
            None
        }
    } else if t == layout_rust_proto::CommandType::ServerAction {
        let p = cmd.server_action_params();
        let url = p.url().to_str().unwrap_or("");
        let target_state_key = p.target_state_key().to_str().unwrap_or("");
        let target_binding = p.target_binding().to_str().unwrap_or("");
        let on_success_cmds: Vec<String> =
            p.on_success().iter().map(|c| extract_single_command_js(&c)).collect::<Option<_>>()?;
        let on_error_cmds: Vec<String> =
            p.on_error().iter().map(|c| extract_single_command_js(&c)).collect::<Option<_>>()?;
        let error_state_key = p.error_state_key().to_str().unwrap_or("");
        let rollback_on_error = p.rollback_on_error();
        let rollback_id = p.rollback_id().to_str().unwrap_or("");
        let mut params_map = serde_json::Map::new();
        for (k, v) in sorted_map_entries(p.params()) {
            if let Ok(ks) = k.to_str() {
                let jv = if v.has_int_value() {
                    serde_json::json!(v.int_value())
                } else if v.has_double_value() {
                    serde_json::json!(v.double_value())
                } else if v.has_bool_value() {
                    serde_json::json!(v.bool_value())
                } else {
                    serde_json::json!(literal_value_to_string(&v))
                };
                params_map.insert(ks.to_string(), jv);
            }
        }
        let params_json = crate::js::json_in_script(
            &serde_json::to_string(&params_map).unwrap_or_else(|_| "{}".to_string()),
        );
        let url_js = if p.has_url_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.url_expr()))
        } else {
            crate::js::quote(&url)
        };
        let params_js = if p.has_params_expr() {
            format!("({})", crate::expr::proto_ast_to_js_body(&p.params_expr()))
        } else {
            params_json
        };
        // `optimistic_state` (as on Android and iOS): an object is spread key by key, anything else
        // is the target's optimistic value; `__snap` holds every key's pre-action value so a
        // failure with `rollback_on_error` restores exactly what was written. A request an
        // untrusted route's allowlist refuses writes nothing at all (no optimistic value, no
        // error key) and sends nothing.
        let opt_state_js = if p.has_optimistic_state() {
            crate::expr::proto_ast_to_js_body(&p.optimistic_state())
        } else {
            "undefined".to_string()
        };
        let state_target =
            if !target_state_key.is_empty() { target_state_key } else { target_binding };
        // Credentials (STATE_SEMANTICS.md §22): an action whose `auth` asks for them goes through
        // `Aether.fetch`, which attaches what the page's policy allows; others are emitted as
        // before.
        let auth_n = i32::from(p.auth());
        let (fetch_fn, auth_prop) = if auth_n > 0 {
            (
                "(window.Aether?.fetch ?? fetch)",
                format!(
                    ", aetherAuth: {{ kind: 'server_action', endpointAuth: {auth_n}, trusted: __trusted }}"
                ),
            )
        } else {
            ("fetch", String::new())
        };
        let grpc_auth_prop =
            if auth_n > 0 { format!(", endpointAuth: {auth_n}") } else { String::new() };
        if p.web_transport() == layout_rust_proto::ActionTransport::Grpc {
            // gRPC-Web through the lazy `grpc` plugin (client/web/runtime/src/plugins/grpc.ts):
            // preloaded on pages that need it (`required_plugins`), imported here otherwise.
            // It sends the params as `FormData`, applies the response's `state_delta` /
            // `entities` itself and resolves to `ActionResponse.result` (`undefined` when
            // unset), or rejects with the gRPC status as `err.code`.
            return Some(format!(
                "(() => {{ const __snap = {{}}; const __rollbackId = {rollback_id}; if (({has_opt} || {rollback_on_error}) && window.Aether?.state && {state_target}) __snap[{state_target}] = Aether.state[{state_target}]; if ({has_opt} && window.Aether?.state) {{ const __o = ({opt_state_js}); if (__o !== null && typeof __o === 'object' && !Array.isArray(__o)) {{ for (const __k of Object.keys(__o)) {{ if (!(__k in __snap)) __snap[__k] = Aether.state[__k]; Aether.state[__k] = __o[__k]; }} }} else if ({state_target} && __o !== undefined && __o !== '') {{ Aether.state[{state_target}] = __o; }} }} const __run = window.Aether?.executeGrpcAction; return (typeof __run === 'function' ? Promise.resolve(__run) : import('aether/plugins/grpc').then(() => window.Aether.executeGrpcAction)).then(run => run({{ url: {url}, grpcPath: {grpc_path}, endpointOrigin: {endpoint_origin}, timeoutMs: {timeout_ms}, params: {params_json}, rollbackId: __rollbackId{grpc_auth_prop} }})).then(data => {{ if (__rollbackId) window.AetherPlugins?.entities?.store?.commitMutation?.(__rollbackId); if (window.Aether?.state && data !== undefined) {{ if ({target_state_key}) Aether.state[{target_state_key}] = data; if ({target_binding}) Aether.state[{target_binding}] = data; }} {on_success_js} }}).catch(err => {{ if (__rollbackId) {{ if ({rollback_on_error}) window.AetherPlugins?.entities?.store?.rollbackMutation?.(__rollbackId); else window.AetherPlugins?.entities?.store?.commitMutation?.(__rollbackId); }} if ({rollback_on_error} && window.Aether?.state) {{ for (const __k of Object.keys(__snap)) Aether.state[__k] = __snap[__k]; }} if ({error_state_key} && window.Aether?.state) {{ Aether.state[{error_state_key}] = String(err?.message || err); Aether.state[{error_state_key} + '_status'] = 0; Aether.state[{error_state_key} + '_code'] = typeof err?.code === 'number' ? err.code : 2; }} {on_error_js} }}); }})()",
                state_target = crate::js::quote(&state_target),
                rollback_id = crate::js::quote(&rollback_id),
                has_opt = p.has_optimistic_state(),
                opt_state_js = opt_state_js,
                url = url_js,
                grpc_path = crate::js::quote(p.grpc_path().to_str().unwrap_or("")),
                endpoint_origin = crate::js::quote(p.endpoint_origin().to_str().unwrap_or("")),
                timeout_ms = p.timeout_ms(),
                params_json = params_js,
                grpc_auth_prop = grpc_auth_prop,
                target_state_key = crate::js::quote(&target_state_key),
                target_binding = crate::js::quote(&target_binding),
                on_success_js = if !on_success_cmds.is_empty() { format!("{};", on_success_cmds.join("; ")) } else { String::new() },
                rollback_on_error = rollback_on_error,
                error_state_key = crate::js::quote(&error_state_key),
                on_error_js = if !on_error_cmds.is_empty() { format!("{};", on_error_cmds.join("; ")) } else { String::new() }
            ));
        }
        let is_raw = p.response_mode() == layout_rust_proto::ActionResponseMode::Raw;
        let method_enum = p.method();
        let response_binding = p.response_binding().to_str().unwrap_or("");
        let http_errors_succeed = p.http_errors_succeed();
        if !is_raw
            && matches!(
                method_enum,
                layout_rust_proto::HttpMethod::Unspecified | layout_rust_proto::HttpMethod::Post
            )
            && !p.has_headers_expr()
            && !p.has_body_expr()
            && response_binding.is_empty()
            && !http_errors_succeed
        {
            // HTTP+JSON: `Aether.applyServerActionBody` (plugins/rpc.ts) applies a
            // `state_delta` envelope even when the action has a target and returns
            // the value the target receives (the envelope's `result`, else the
            // body), the rule the script path and the native core follow too.
            return Some(format!(
                "(() => {{ const __url = {url}; const __trusted = window.Aether?.isCurrentRouteTrusted?.() === true; if (!__trusted && !window.Aether?.isRpcAllowed?.(__url)) {{ console.warn('[Aether] server action blocked: untrusted routes may only call allowlisted endpoints'); return Promise.resolve(); }} const __snap = {{}}; const __rollbackId = {rollback_id}; if (({has_opt} || {rollback_on_error}) && window.Aether?.state && {state_target}) __snap[{state_target}] = Aether.state[{state_target}]; if ({has_opt} && window.Aether?.state) {{ const __o = ({opt_state_js}); if (__o !== null && typeof __o === 'object' && !Array.isArray(__o)) {{ for (const __k of Object.keys(__o)) {{ if (!(__k in __snap)) __snap[__k] = Aether.state[__k]; Aether.state[__k] = __o[__k]; }} }} else if ({state_target} && __o !== undefined && __o !== '') {{ Aether.state[{state_target}] = __o; }} }} return {fetch_fn}(__url, {{ ...(__trusted ? {{}} : {{ credentials: 'omit' }}), method: 'POST', headers: {{ 'Content-Type': 'application/json', ...(__rollbackId ? {{ 'X-Aether-Rollback-Id': __rollbackId }} : {{}}) }}, body: JSON.stringify({params_json}){auth_prop} }}).then(r => {{ if (!r.ok) throw window.Aether.httpError(r.status); return r.json(); }}).then(data => {{ if (__rollbackId) window.AetherPlugins?.entities?.store?.commitMutation?.(__rollbackId); const __v = window.Aether.applyServerActionBody(data, !!{state_target}); if (window.Aether?.state) {{ if ({target_state_key}) Aether.state[{target_state_key}] = __v; if ({target_binding}) Aether.state[{target_binding}] = __v; }} {on_success_js} }}).catch(err => {{ if (__rollbackId) {{ if ({rollback_on_error}) window.AetherPlugins?.entities?.store?.rollbackMutation?.(__rollbackId); else window.AetherPlugins?.entities?.store?.commitMutation?.(__rollbackId); }} if ({rollback_on_error} && window.Aether?.state) {{ for (const __k of Object.keys(__snap)) Aether.state[__k] = __snap[__k]; }} if ({error_state_key} && window.Aether?.state) {{ const __f = Aether.actionFailure(err); Aether.state[{error_state_key}] = __f.message; Aether.state[{error_state_key} + '_status'] = __f.status; }} {on_error_js} }}); }})()",
                state_target = crate::js::quote(&state_target),
                rollback_id = crate::js::quote(&rollback_id),
                has_opt = p.has_optimistic_state(),
                opt_state_js = opt_state_js,
                url = url_js,
                params_json = params_js,
                target_state_key = crate::js::quote(&target_state_key),
                target_binding = crate::js::quote(&target_binding),
                on_success_js = if !on_success_cmds.is_empty() { format!("{};", on_success_cmds.join("; ")) } else { String::new() },
                rollback_on_error = rollback_on_error,
                error_state_key = crate::js::quote(&error_state_key),
                on_error_js = if !on_error_cmds.is_empty() { format!("{};", on_error_cmds.join("; ")) } else { String::new() }
            ));
        }
        let method_str = match method_enum {
            layout_rust_proto::HttpMethod::Get => "GET",
            layout_rust_proto::HttpMethod::Put => "PUT",
            layout_rust_proto::HttpMethod::Patch => "PATCH",
            layout_rust_proto::HttpMethod::Delete => "DELETE",
            layout_rust_proto::HttpMethod::Head => "HEAD",
            _ => "POST",
        };
        // A GET or HEAD has no body (`fetch` refuses one): its parameters ride
        // on the query string, as on Android and iOS.
        let bodyless = matches!(
            method_enum,
            layout_rust_proto::HttpMethod::Get | layout_rust_proto::HttpMethod::Head
        );
        let has_json_body = !bodyless
            && (p.enc_type() == layout_rust_proto::FormEncType::Json
                || !p.params().is_empty()
                || p.has_params_expr()
                || (!is_raw && !p.has_body_expr()));
        let fetch_url = if bodyless && (!p.params().is_empty() || p.has_params_expr()) {
            format!("(window.Aether?.appendQueryParams?.(__url, {params_js}) ?? __url)")
        } else {
            "__url".to_string()
        };
        // `res.text()` binds the body as received; `res.json()` and the state
        // envelope read it as JSON (or the text when it is not JSON).
        let read_body_js = if p.response_as_text() {
            "return r.text();"
        } else {
            "return r.text().then(__t => { try { return JSON.parse(__t); } catch { return __t; } });"
        };
        // `<r>` is written once a response arrives; without one it reads
        // `{ok: false, status: 0}` before the error list (STATE_SEMANTICS.md §6).
        let (pre_fetch_js, catch_meta_js) = if response_binding.is_empty() {
            (String::new(), String::new())
        } else {
            (
                "let __rbw = false; ".to_string(),
                format!(
                    "if (!__rbw && window.Aether?.state) Aether.state[{}] = {{ ok: false, status: 0 }}; ",
                    crate::js::quote(response_binding)
                ),
            )
        };
        let mut hdr_parts = Vec::new();
        if has_json_body {
            hdr_parts.push("'Content-Type': 'application/json'".to_string());
        }
        if p.has_headers_expr() {
            hdr_parts.push(format!(
                "...(window.Aether?.filterActionRequestHeaders?.({}) ?? {{}})",
                crate::expr::proto_ast_to_js_body(&p.headers_expr())
            ));
        }
        hdr_parts
            .push("...(__rollbackId ? { 'X-Aether-Rollback-Id': __rollbackId } : {})".to_string());
        let headers_js = format!("{{ {} }}", hdr_parts.join(", "));
        let body_prop_js = if p.has_body_expr() {
            format!(", body: String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.body_expr()))
        } else if has_json_body {
            format!(", body: JSON.stringify({})", params_js)
        } else {
            String::new()
        };
        let resp_bind_js = if !response_binding.is_empty() {
            format!(
                "if (window.Aether?.state) {{ Aether.state[{}] = {{ ok: r.ok, status: r.status }}; __rbw = true; }} ",
                crate::js::quote(response_binding)
            )
        } else {
            String::new()
        };
        let ok_check_js = if !http_errors_succeed {
            "if (!r.ok) throw window.Aether.httpError(r.status); "
        } else {
            ""
        };
        let apply_data_js = if is_raw {
            "const __v = data;".to_string()
        } else {
            format!(
                "const __v = window.Aether.applyServerActionBody(data, !!{});",
                crate::js::quote(&state_target)
            )
        };
        Some(format!(
            "(() => {{ const __url = {url}; const __trusted = window.Aether?.isCurrentRouteTrusted?.() === true; if (!__trusted && !window.Aether?.isRpcAllowed?.(__url)) {{ console.warn('[Aether] server action blocked: untrusted routes may only call allowlisted endpoints'); return Promise.resolve(); }} const __snap = {{}}; const __rollbackId = {rollback_id}; if (({has_opt} || {rollback_on_error}) && window.Aether?.state && {state_target}) __snap[{state_target}] = Aether.state[{state_target}]; if ({has_opt} && window.Aether?.state) {{ const __o = ({opt_state_js}); if (__o !== null && typeof __o === 'object' && !Array.isArray(__o)) {{ for (const __k of Object.keys(__o)) {{ if (!(__k in __snap)) __snap[__k] = Aether.state[__k]; Aether.state[__k] = __o[__k]; }} }} else if ({state_target} && __o !== undefined && __o !== '') {{ Aether.state[{state_target}] = __o; }} }} {pre_fetch_js}return {fetch_fn}({fetch_url}, {{ ...(__trusted ? {{}} : {{ credentials: 'omit' }}), method: {method}, headers: {headers_js}{body_prop_js}{auth_prop} }}).then(r => {{ {resp_bind_js}{ok_check_js}{read_body_js} }}).then(data => {{ if (__rollbackId) window.AetherPlugins?.entities?.store?.commitMutation?.(__rollbackId); {apply_data_js} if (window.Aether?.state) {{ if ({target_state_key}) Aether.state[{target_state_key}] = __v; if ({target_binding}) Aether.state[{target_binding}] = __v; }} {on_success_js} }}).catch(err => {{ {catch_meta_js}if (__rollbackId) {{ if ({rollback_on_error}) window.AetherPlugins?.entities?.store?.rollbackMutation?.(__rollbackId); else window.AetherPlugins?.entities?.store?.commitMutation?.(__rollbackId); }} if ({rollback_on_error} && window.Aether?.state) {{ for (const __k of Object.keys(__snap)) Aether.state[__k] = __snap[__k]; }} if ({error_state_key} && window.Aether?.state) {{ const __f = Aether.actionFailure(err); Aether.state[{error_state_key}] = __f.message; Aether.state[{error_state_key} + '_status'] = __f.status; }} {on_error_js} }}); }})()",
            state_target = crate::js::quote(&state_target),
            rollback_id = crate::js::quote(&rollback_id),
            has_opt = p.has_optimistic_state(),
            opt_state_js = opt_state_js,
            url = url_js,
            method = crate::js::quote(method_str),
            headers_js = headers_js,
            body_prop_js = body_prop_js,
            resp_bind_js = resp_bind_js,
            ok_check_js = ok_check_js,
            pre_fetch_js = pre_fetch_js,
            fetch_url = fetch_url,
            read_body_js = read_body_js,
            catch_meta_js = catch_meta_js,
            apply_data_js = apply_data_js,
            target_state_key = crate::js::quote(&target_state_key),
            target_binding = crate::js::quote(&target_binding),
            on_success_js = if !on_success_cmds.is_empty() { format!("{};", on_success_cmds.join("; ")) } else { String::new() },
            rollback_on_error = rollback_on_error,
            error_state_key = crate::js::quote(&error_state_key),
            on_error_js = if !on_error_cmds.is_empty() { format!("{};", on_error_cmds.join("; ")) } else { String::new() }
        ))
    } else if t == layout_rust_proto::CommandType::FetchResource {
        let p = cmd.fetch_resource_params();
        let res_id = p.resource_id().to_str().unwrap_or("");
        let url_js = if p.has_url_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.url_expr()))
        } else {
            crate::js::quote(p.url().to_str().unwrap_or(""))
        };
        let force = p.force_refetch();
        let base = format!(
            "(window.Aether?.fetchResource ? Aether.fetchResource({}, {url_js}, {}) : fetch({url_js}))",
            crate::js::quote(&res_id),
            force,
            url_js = url_js
        );
        let target_binding = p.target_binding().to_str().unwrap_or("");
        let error_state_key = p.error_state_key().to_str().unwrap_or("");
        let on_success_cmds: Vec<String> =
            p.on_success().iter().map(|c| extract_single_command_js(&c)).collect::<Option<_>>()?;
        let on_error_cmds: Vec<String> =
            p.on_error().iter().map(|c| extract_single_command_js(&c)).collect::<Option<_>>()?;
        if target_binding.is_empty()
            && error_state_key.is_empty()
            && on_success_cmds.is_empty()
            && on_error_cmds.is_empty()
        {
            Some(base)
        } else {
            Some(format!(
                "Promise.resolve({base}).then(__v => {{ if (window.Aether?.state && __v !== undefined && {target_binding}) Aether.state[{target_binding}] = __v; {on_success_js} }}).catch(err => {{ if ({error_state_key} && window.Aether?.state) Aether.state[{error_state_key}] = String(err?.message || err); {on_error_js} }})",
                base = base,
                target_binding = crate::js::quote(&target_binding),
                on_success_js = if !on_success_cmds.is_empty() {
                    format!("{};", on_success_cmds.join("; "))
                } else {
                    String::new()
                },
                error_state_key = crate::js::quote(&error_state_key),
                on_error_js = if !on_error_cmds.is_empty() {
                    format!("{};", on_error_cmds.join("; "))
                } else {
                    String::new()
                },
            ))
        }
    } else if t == layout_rust_proto::CommandType::InvalidateResources {
        let p = cmd.invalidate_resources_params();
        let pat_js = if p.has_tag_pattern_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.tag_pattern_expr()))
        } else {
            crate::js::quote(p.tag_pattern().to_str().unwrap_or(""))
        };
        Some(format!("window.Aether?.invalidateResources?.({})", pat_js))
    } else if t == layout_rust_proto::CommandType::SerializeForm {
        let p = cmd.serialize_form_params();
        let fid = p.form_node_id().to_str().unwrap_or("");
        let t_bind_raw = p.target_binding().to_str().unwrap_or("");
        let t_bind = if t_bind_raw.is_empty() { "$form" } else { t_bind_raw };
        let t_key = p.target_state_key().to_str().unwrap_or("");
        Some(format!(
            "(() => {{ const __f = {fid} ? document.getElementById({fid}) : document.querySelector('form'); const __d = __f ? (__f.tagName === 'FORM' ? Object.fromEntries(new FormData(__f).entries()) : Array.from(__f.querySelectorAll('input,select,textarea')).reduce((acc, el) => {{ if (el.name || el.id) acc[el.name || el.id] = el.type === 'checkbox' ? el.checked : el.value; return acc; }}, {{}})) : {{}}; if (window.Aether?.state) {{ if ({t_key}) Aether.state[{t_key}] = __d; if ({t_bind}) Aether.state[{t_bind}] = __d; }} return __d; }})()",
            fid = crate::js::quote(&fid),
            t_key = crate::js::quote(&t_key),
            t_bind = crate::js::quote(&t_bind)
        ))
    } else if t == layout_rust_proto::CommandType::FocusNode {
        let p = cmd.focus_node_params();
        let tid_js = if p.has_target_node_id_expr() {
            format!(
                "String(({}) ?? '').replace(/^#/, '')",
                crate::expr::proto_ast_to_js_body(&p.target_node_id_expr())
            )
        } else {
            crate::js::quote(p.target_node_id().to_str().unwrap_or(""))
        };
        if p.select_all() {
            Some(format!(
                "document.getElementById({tid_js})?.select?.() || document.getElementById({tid_js})?.focus()",
                tid_js = tid_js,
            ))
        } else {
            Some(format!("document.getElementById({})?.focus()", tid_js))
        }
    } else if t == layout_rust_proto::CommandType::BlurNode {
        let p = cmd.blur_node_params();
        let tid_js = if p.has_target_node_id_expr() {
            format!(
                "String(({}) ?? '').replace(/^#/, '')",
                crate::expr::proto_ast_to_js_body(&p.target_node_id_expr())
            )
        } else {
            crate::js::quote(p.target_node_id().to_str().unwrap_or(""))
        };
        Some(format!("document.getElementById({})?.blur()", tid_js))
    } else if t == layout_rust_proto::CommandType::ScrollIntoView {
        let p = cmd.scroll_into_view_params();
        let tid_js = if p.has_target_node_id_expr() {
            format!(
                "String(({}) ?? '').replace(/^#/, '')",
                crate::expr::proto_ast_to_js_body(&p.target_node_id_expr())
            )
        } else {
            crate::js::quote(p.target_node_id().to_str().unwrap_or(""))
        };
        let behavior = if p.animated() { "smooth" } else { "auto" };
        let block = if !p.align_block().is_empty() {
            p.align_block().to_str().unwrap_or("start")
        } else {
            "start"
        };
        Some(format!(
            "document.getElementById({})?.scrollIntoView({{ behavior: {}, block: {} }})",
            tid_js,
            crate::js::quote(&behavior),
            crate::js::quote(&block)
        ))
    } else if t == layout_rust_proto::CommandType::ScrollNode {
        let p = cmd.scroll_node_params();
        let tid = p.target_node_id().to_str().unwrap_or("");
        let has_tid_expr = p.has_target_node_id_expr();
        let tid_js = if has_tid_expr {
            format!(
                "String(({}) ?? '').replace(/^#/, '')",
                crate::expr::proto_ast_to_js_body(&p.target_node_id_expr())
            )
        } else {
            crate::js::quote(tid)
        };
        let behavior = if p.animated() { "smooth" } else { "auto" };
        if p.has_item_index() || p.has_item_index_expr() {
            // Index scroll and auto-advance (STATE_SEMANTICS.md §13), run by
            // the runtime's scroll view tracker (`scroll_views.ts`).
            let index_js = if p.has_item_index_expr() {
                crate::expr::proto_ast_to_js_body(&p.item_index_expr())
            } else {
                p.item_index().to_string()
            };
            let cancel = !p.has_auto_advance_cancel_on_interaction()
                || p.auto_advance_cancel_on_interaction();
            let dur_entry = if p.has_duration_ms() {
                format!(", durationMs: {}", p.duration_ms())
            } else {
                String::new()
            };
            return Some(format!(
                "window.Aether?.scrollToItem?.({}, ({}), {{ align: {}, animated: {}, interval: {}, loop: {}, cancel: {}{} }})",
                tid_js,
                index_js,
                crate::js::quote(&p.align().to_str().unwrap_or("")),
                p.animated(),
                p.auto_advance_interval_ms(),
                p.auto_advance_loop(),
                cancel,
                dur_entry
            ));
        }
        let left_js = if p.has_x_expr() {
            format!("(Number(({})) || 0)", crate::expr::proto_ast_to_js_body(&p.x_expr()))
        } else if p.relative() {
            p.delta_x().to_string()
        } else {
            p.x().to_string()
        };
        let top_js = if p.has_y_expr() {
            format!("(Number(({})) || 0)", crate::expr::proto_ast_to_js_body(&p.y_expr()))
        } else if p.relative() {
            p.delta_y().to_string()
        } else {
            p.y().to_string()
        };
        let method = if p.relative() { "scrollBy" } else { "scrollTo" };
        if !has_tid_expr && tid.is_empty() {
            Some(format!(
                "window.{method}({{ left: {left_js}, top: {top_js}, behavior: {} }})",
                crate::js::quote(&behavior)
            ))
        } else {
            Some(format!(
                "document.getElementById({tid_js})?.{method}({{ left: {left_js}, top: {top_js}, behavior: {} }})",
                crate::js::quote(&behavior)
            ))
        }
    } else if t == layout_rust_proto::CommandType::MediaControl {
        let p = cmd.media_control_params();
        let tid = p.target_node_id().to_str().unwrap_or("");
        // An expression the JS printer cannot lower prints as "", which would
        // leave `Number(())` in the handler: fall back to the static field.
        let expr_js = |body: String| -> Option<String> {
            if body.trim().is_empty() {
                None
            } else {
                Some(body)
            }
        };
        // `f32` prints `inf`/`NaN`, which are not JavaScript numbers.
        let js_num = |v: f32, fallback: f32| -> String {
            if v.is_finite() {
                v.to_string()
            } else {
                fallback.to_string()
            }
        };
        let tid_body = p
            .has_target_node_id_expr()
            .then(|| crate::expr::proto_ast_to_js_body(&p.target_node_id_expr()))
            .and_then(expr_js);
        let seek_body = p
            .has_seek_time_seconds_expr()
            .then(|| crate::expr::proto_ast_to_js_body(&p.seek_time_seconds_expr()))
            .and_then(expr_js);
        let muted_body = p
            .has_muted_expr()
            .then(|| crate::expr::proto_ast_to_js_body(&p.muted_expr()))
            .and_then(expr_js);
        let vol_body = p
            .has_volume_expr()
            .then(|| crate::expr::proto_ast_to_js_body(&p.volume_expr()))
            .and_then(expr_js);
        let rate_body = p
            .has_playback_rate_expr()
            .then(|| crate::expr::proto_ast_to_js_body(&p.playback_rate_expr()))
            .and_then(expr_js);
        let tid_js = match tid_body {
            Some(b) => format!("String(({b}) ?? '').replace(/^#/, '')"),
            None => crate::js::quote(&tid),
        };
        let seek_js = match seek_body {
            Some(b) => format!("(Number(({b})) || 0)"),
            None => js_num(p.seek_time_seconds(), 0.0),
        };
        let muted_js = match muted_body {
            Some(b) => format!("Boolean({b})"),
            None => p.muted().to_string(),
        };
        let vol_js = match vol_body {
            Some(b) => format!("Math.max(0, Math.min(1, Number(({b})) || 0))"),
            None => js_num(p.volume().clamp(0.0, 1.0), 0.0),
        };
        let rate_js = match rate_body {
            Some(b) => format!("Math.max(0.25, Math.min(4, Number(({b})) || 1))"),
            // proto3 leaves an unset rate at 0, which means normal speed.
            None => {
                let r = p.playback_rate();
                js_num(if r > 0.0 { r.clamp(0.25, 4.0) } else { 1.0 }, 1.0)
            }
        };
        // Every command first asks a registered controller (`@aether/media-player`
        // registers one per id), then falls back to the DOM media element.
        let via = |method_call: &str, dom_fallback: &str| -> String {
            format!(
                "(() => {{ const id = {tid_js}; const c = window.__aetherMediaControllers?.[id]; if(c?.{method}) c.{method_call}; else {{ const el = document.getElementById(id); if(el) {{ {dom_fallback} }} }} }})()",
                method = method_call.split('(').next().unwrap_or(method_call),
            )
        };
        const PLAY_EL: &str = "const p = el.play?.(); if(p && p.catch) p.catch(() => {});";
        match p.command() {
            layout_rust_proto::MediaCommand::Play => Some(via("play()", PLAY_EL)),
            layout_rust_proto::MediaCommand::Pause => Some(via("pause()", "el.pause?.();")),
            layout_rust_proto::MediaCommand::Stop => Some(via("stop()", "el.pause?.(); el.currentTime = 0;")),
            layout_rust_proto::MediaCommand::Seek => Some(via(
                &format!("seekTo(Math.max(0, {seek_js}))"),
                &format!("el.currentTime = Math.max(0, {seek_js});"),
            )),
            layout_rust_proto::MediaCommand::SetMuted => Some(via(
                &format!("setMuted({muted_js})"),
                &format!("el.muted = {muted_js};"),
            )),
            layout_rust_proto::MediaCommand::SetVolume => Some(via(
                &format!("setVolume({vol_js})"),
                &format!("el.volume = {vol_js};"),
            )),
            layout_rust_proto::MediaCommand::SetPlaybackRate => Some(via(
                &format!("setPlaybackRate({rate_js})"),
                &format!("el.playbackRate = {rate_js};"),
            )),
            layout_rust_proto::MediaCommand::TogglePlay => Some(via(
                "togglePlay()",
                &format!("if(el.paused) {{ {PLAY_EL} }} else el.pause?.();"),
            )),
            layout_rust_proto::MediaCommand::ToggleMute => Some(via("toggleMute()", "el.muted = !el.muted;")),
            layout_rust_proto::MediaCommand::SeekRelative => Some(format!("(() => {{ const id = {tid_js}; const d = {seek_js}; const c = window.__aetherMediaControllers?.[id]; if(c?.seekBy) c.seekBy(d); else {{ const el = document.getElementById(id); if(el) {{ const dur = Number.isFinite(el.duration) ? el.duration : Infinity; el.currentTime = Math.max(0, Math.min(dur, (el.currentTime || 0) + d)); }} }} }})()")),
            layout_rust_proto::MediaCommand::EnterFullscreen => Some(format!("(() => {{ const id = {tid_js}; const c = window.__aetherMediaControllers?.[id]; if(c?.enterFullscreen) c.enterFullscreen(); else {{ const el = document.getElementById(id); (el?.requestFullscreen ?? el?.webkitEnterFullscreen)?.call(el); }} }})()")),
            layout_rust_proto::MediaCommand::ExitFullscreen => Some(format!("(() => {{ const id = {tid_js}; const c = window.__aetherMediaControllers?.[id]; if(c?.exitFullscreen) c.exitFullscreen(); else if(document.fullscreenElement) document.exitFullscreen?.(); }})()")),
            // Through the media plugin, which clamps to the page's media policy and the
            // route's trust (STATE_SEMANTICS.md §23).
            layout_rust_proto::MediaCommand::EnterPip => Some(format!(
                "window.Aether?.mediaSession?.enterPip?.({tid_js})"
            )),
            layout_rust_proto::MediaCommand::ExitPip => Some(format!(
                "window.Aether?.mediaSession?.exitPip?.({tid_js})"
            )),
            layout_rust_proto::MediaCommand::RequestRemotePlayback => Some(format!(
                "window.Aether?.mediaSession?.requestRemotePlayback?.({tid_js})"
            )),
            layout_rust_proto::MediaCommand::ToggleFullscreen => Some(format!("(() => {{ const id = {tid_js}; const c = window.__aetherMediaControllers?.[id]; if(c?.toggleFullscreen) c.toggleFullscreen(); else if(document.fullscreenElement) document.exitFullscreen?.(); else {{ const el = document.getElementById(id); (el?.requestFullscreen ?? el?.webkitEnterFullscreen)?.call(el); }} }})()")),
            _ => None,
        }
    } else if t == layout_rust_proto::CommandType::Dialog {
        let p = cmd.dialog_params();
        let tid = p.target_node_id().to_str().unwrap_or("");
        let title = p.title().to_str().unwrap_or("");
        let msg = p.message().to_str().unwrap_or("");
        let full_msg =
            if !title.is_empty() { format!("{}\n\n{}", title, msg) } else { msg.to_string() };
        let presentation = p.presentation();
        if tid.is_empty()
            && !p.open()
            && presentation != layout_rust_proto::DialogPresentation::Unspecified
        {
            let pres_str = match presentation {
                layout_rust_proto::DialogPresentation::BottomSheet => "bottom_sheet",
                _ => "modal",
            };
            return Some(format!(
                "window.Aether?.overlays?.closeTopDialog?.({})",
                crate::js::quote(pres_str)
            ));
        }
        let has_msg = !full_msg.is_empty() || p.has_message_expr() || p.has_title_expr();
        let effective_type = if !p.has_dialog_type() && (!tid.is_empty() || !has_msg) {
            layout_rust_proto::dialog_params::DialogType::Custom
        } else {
            p.dialog_type()
        };
        match effective_type {
            dialog_type @ (layout_rust_proto::dialog_params::DialogType::Alert
            | layout_rust_proto::dialog_params::DialogType::Confirm) => dialog_present_js(
                &p,
                dialog_type == layout_rust_proto::dialog_params::DialogType::Confirm,
            ),
            _ => {
                // A node-targeted dialog has no buttons of its own: lists on it
                // are malformed, and running none of them silently would hide that.
                if !tid.is_empty() && (!p.on_confirm().is_empty() || !p.on_cancel().is_empty()) {
                    return None;
                }
                if !tid.is_empty() {
                    let dom_js = if p.open() {
                        if p.modal() {
                            format!(
                                "document.getElementById({})?.showModal?.()",
                                crate::js::quote(&tid)
                            )
                        } else {
                            format!("document.getElementById({})?.show?.()", crate::js::quote(&tid))
                        }
                    } else {
                        format!("document.getElementById({})?.close?.()", crate::js::quote(&tid))
                    };
                    let t_key = p.target_state_key().to_str().unwrap_or("");
                    let t_bind = p.target_binding().to_str().unwrap_or("");
                    if t_key.is_empty() && t_bind.is_empty() {
                        Some(dom_js)
                    } else {
                        let open_bool = if p.open() { "true" } else { "false" };
                        let mut writes = String::new();
                        if !t_key.is_empty() {
                            writes.push_str(&format!(
                                "Aether.state[{}] = {};",
                                crate::js::quote(t_key),
                                open_bool
                            ));
                        }
                        if !t_bind.is_empty() {
                            if !writes.is_empty() {
                                writes.push(' ');
                            }
                            writes.push_str(&format!(
                                "Aether.state[{}] = {};",
                                crate::js::quote(t_bind),
                                open_bool
                            ));
                        }
                        Some(format!(
                            "(() => {{ {dom_js}; if (window.Aether?.state) {{ {writes} }} }})()"
                        ))
                    }
                } else {
                    None
                }
            }
        }
    } else if t == layout_rust_proto::CommandType::ToggleClass {
        let p = cmd.toggle_class_params();
        let id_js = if p.has_target_node_id_expr() {
            format!(
                "String(({}) ?? '').replace(/^#/, '')",
                crate::expr::proto_ast_to_js_body(&p.target_node_id_expr())
            )
        } else {
            crate::js::quote(p.target_node_id().to_str().unwrap_or(""))
        };
        let cls_js = if p.has_class_name_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.class_name_expr()))
        } else {
            crate::js::quote(p.class_name().to_str().unwrap_or(""))
        };
        // Through the runtime's `toggleClass`, which keeps the element's style case in step
        // (its app styles are atomic classes chosen by its class list); plain `classList` when
        // the runtime is not there.
        let force = if !p.has_toggle() {
            ""
        } else if p.toggle() {
            ", true"
        } else {
            ", false"
        };
        Some(format!(
            "(window.Aether?.toggleClass?.({id}, {cls}{force}) ?? document.getElementById({id})?.classList.toggle({cls}{force}))",
            id = id_js,
            cls = cls_js,
        ))
    } else if t == layout_rust_proto::CommandType::SetMetadata {
        let p = cmd.set_metadata_params();
        if p.has_title_expr() {
            Some(format!(
                "(window.Aether?.isCurrentRouteTrusted?.() && (document.title = String(({}) ?? '')))",
                crate::expr::proto_ast_to_js_body(&p.title_expr())
            ))
        } else {
            let title = p.title().to_str().unwrap_or("");
            Some(format!(
                "(window.Aether?.isCurrentRouteTrusted?.() && (document.title = {}))",
                crate::js::quote(&title)
            ))
        }
    } else if t == layout_rust_proto::CommandType::Haptic {
        let p = cmd.haptic_params();
        let intensity = p.intensity();
        let pat_str = match p.pattern() {
            layout_rust_proto::HapticPattern::Selection => "selection",
            layout_rust_proto::HapticPattern::ImpactLight => "light",
            layout_rust_proto::HapticPattern::ImpactMedium => "medium",
            layout_rust_proto::HapticPattern::ImpactHeavy => "heavy",
            layout_rust_proto::HapticPattern::NotificationSuccess => "success",
            layout_rust_proto::HapticPattern::NotificationWarning => "warning",
            layout_rust_proto::HapticPattern::NotificationError => "error",
            _ => "custom",
        };
        // The pattern played, whether or not the device can vibrate: the same
        // `sys.haptic.last_type` spellings as Android and iOS (STATE_SEMANTICS.md §24).
        let record = format!(
            "(window.Aether?.state && (Aether.state[\"sys.haptic.last_type\"] = {}))",
            crate::js::quote(pat_str)
        );
        let play = if p.duration_ms() > 0 {
            format!(
                "(window.Aether?.haptics ? Aether.haptics({pat}, {{ durationMs: {dur}, intensity: {int} }}) : navigator.vibrate?.({dur}))",
                pat = crate::js::quote(&pat_str),
                dur = p.duration_ms(),
                int = intensity
            )
        } else {
            let pat_js = match p.pattern() {
                layout_rust_proto::HapticPattern::Selection => "10",
                layout_rust_proto::HapticPattern::ImpactLight => "15",
                layout_rust_proto::HapticPattern::ImpactMedium => "30",
                layout_rust_proto::HapticPattern::ImpactHeavy => "50",
                layout_rust_proto::HapticPattern::NotificationSuccess => "[10, 30, 20]",
                layout_rust_proto::HapticPattern::NotificationWarning => "[30, 50, 30]",
                layout_rust_proto::HapticPattern::NotificationError => "[50, 100, 50, 100]",
                _ => "50",
            };
            format!(
                "(window.Aether?.haptics ? Aether.haptics({pat}, {{ intensity: {int} }}) : navigator.vibrate?.({pat_js}))",
                pat = crate::js::quote(&pat_str),
                int = intensity,
                pat_js = pat_js
            )
        };
        Some(format!("({record}, {play})"))
    } else if t == layout_rust_proto::CommandType::Clipboard {
        let p = cmd.clipboard_params();
        let error_state_key = p.error_state_key().to_str().unwrap_or("");
        let on_success_cmds: Vec<String> =
            p.on_success().iter().map(|c| extract_single_command_js(&c)).collect::<Option<_>>()?;
        let on_error_cmds: Vec<String> =
            p.on_error().iter().map(|c| extract_single_command_js(&c)).collect::<Option<_>>()?;
        let has_cont =
            !error_state_key.is_empty() || !on_success_cmds.is_empty() || !on_error_cmds.is_empty();
        if p.action() == layout_rust_proto::clipboard_params::Action::Write {
            // An untrusted route may write only right after a user gesture, and at most
            // `SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED` UTF-16 code units (`string.length`); a
            // longer write is refused whole, never truncated (STATE_SEMANTICS.md §6).
            let max_chars = aether_common::constants::SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED;
            let gate = |len_js: &str| {
                format!(
                    "(window.Aether?.isCurrentRouteTrusted?.() || ((navigator.userActivation ? Boolean(navigator.userActivation.isActive) : true) && {len_js} <= {max_chars}))"
                )
            };
            let base = if p.has_text_expr() {
                let text_js = format!(
                    "String(({}) ?? '')",
                    crate::expr::proto_ast_to_js_body(&p.text_expr())
                );
                format!(
                    "(() => {{ const __t = {text_js}; return {} && navigator.clipboard?.writeText?.(__t); }})()",
                    gate("__t.length")
                )
            } else {
                let text = p.text().to_str().unwrap_or("");
                let text_gate = gate(&text.encode_utf16().count().to_string());
                if text.starts_with('#') && text.len() > 1 && !text.contains(char::is_whitespace) {
                    let hash_js = crate::js::quote(text);
                    let id_js = crate::js::quote(&text[1..]);
                    format!(
                        "({text_gate} && (() => {{ try {{ history.replaceState(null, \"\", {hash_js}); }} catch (_) {{}} const __u = new URL({hash_js}, location.href).href; navigator.clipboard?.writeText?.(__u); const __el = document.getElementById({id_js}); if (__el) {{ __el.setAttribute(\"data-copied\", \"true\"); clearTimeout(__el.__aeCopyT); __el.__aeCopyT = setTimeout(() => __el.removeAttribute(\"data-copied\"), 3000); }} }})())"
                    )
                } else if text.starts_with('/')
                    && !text.starts_with("//")
                    && !text.contains(char::is_whitespace)
                {
                    format!(
                        "({text_gate} && navigator.clipboard?.writeText?.(new URL({}, location.href).href))",
                        crate::js::quote(&text)
                    )
                } else {
                    format!(
                        "({text_gate} && navigator.clipboard?.writeText?.({}))",
                        crate::js::quote(&text)
                    )
                }
            };
            if !has_cont {
                Some(base)
            } else {
                Some(format!(
                    "Promise.resolve({base}).then(__r => {{ if (__r === false) throw new Error((navigator.userActivation ? Boolean(navigator.userActivation.isActive) : true) ? 'clipboard.writeText on an untrusted route is limited to {max_chars} characters' : 'clipboard.writeText on an untrusted route needs a user gesture'); {on_success_js} }}).catch(err => {{ if ({error_state_key} && window.Aether?.state) Aether.state[{error_state_key}] = String(err?.message || err); {on_error_js} }})",
                    base = base,
                    on_success_js = if !on_success_cmds.is_empty() {
                        format!("{};", on_success_cmds.join("; "))
                    } else {
                        String::new()
                    },
                    error_state_key = crate::js::quote(&error_state_key),
                    on_error_js = if !on_error_cmds.is_empty() {
                        format!("{};", on_error_cmds.join("; "))
                    } else {
                        String::new()
                    },
                ))
            }
        } else if p.action() == layout_rust_proto::clipboard_params::Action::Read {
            let t_key = p.target_state_key().to_str().unwrap_or("");
            let t_bind = p.target_binding().to_str().unwrap_or("");
            if !has_cont {
                Some(format!(
                    "(window.Aether?.isCurrentRouteTrusted?.() && navigator.clipboard?.readText?.().then(__t => {{ if (window.Aether?.state) {{ if ({t_key}) Aether.state[{t_key}] = __t; if ({t_bind}) Aether.state[{t_bind}] = __t; }} }}))",
                    t_key = crate::js::quote(&t_key),
                    t_bind = crate::js::quote(&t_bind)
                ))
            } else {
                Some(format!(
                    "(window.Aether?.isCurrentRouteTrusted?.() ? Promise.resolve(navigator.clipboard?.readText?.()) : Promise.reject(new Error('clipboard.readText is blocked on untrusted route'))).then(__t => {{ if (window.Aether?.state) {{ if ({t_key}) Aether.state[{t_key}] = __t; if ({t_bind}) Aether.state[{t_bind}] = __t; }} {on_success_js} }}).catch(err => {{ if ({error_state_key} && window.Aether?.state) Aether.state[{error_state_key}] = String(err?.message || err); {on_error_js} }})",
                    t_key = crate::js::quote(&t_key),
                    t_bind = crate::js::quote(&t_bind),
                    on_success_js = if !on_success_cmds.is_empty() {
                        format!("{};", on_success_cmds.join("; "))
                    } else {
                        String::new()
                    },
                    error_state_key = crate::js::quote(&error_state_key),
                    on_error_js = if !on_error_cmds.is_empty() {
                        format!("{};", on_error_cmds.join("; "))
                    } else {
                        String::new()
                    },
                ))
            }
        } else {
            None
        }
    } else if t == layout_rust_proto::CommandType::Share {
        let p = cmd.share_params();
        let title_js = if p.has_title_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.title_expr()))
        } else {
            crate::js::quote(p.title().to_str().unwrap_or(""))
        };
        let text_js = if p.has_text_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.text_expr()))
        } else {
            crate::js::quote(p.text().to_str().unwrap_or(""))
        };
        let url_js = if p.has_url_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.url_expr()))
        } else {
            crate::js::quote(p.url().to_str().unwrap_or(""))
        };
        let dialog_title_js = if p.has_dialog_title_expr() {
            format!("String(({}) ?? '')", crate::expr::proto_ast_to_js_body(&p.dialog_title_expr()))
        } else {
            crate::js::quote(p.dialog_title().to_str().unwrap_or(""))
        };
        if p.files().is_empty() {
            Some(format!(
                "((window.Aether?.isCurrentRouteTrusted?.() || (navigator.userActivation ? Boolean(navigator.userActivation.isActive) : true)) && navigator.share?.({{ title: {}, text: {}, url: {}, dialogTitle: {} }}))",
                title_js,
                text_js,
                url_js,
                dialog_title_js
            ))
        } else {
            let mut files_js = Vec::with_capacity(p.files().len());
            for f in p.files().iter() {
                let fn_js = if f.has_filename_expr() {
                    format!(
                        "String(({}) ?? '')",
                        crate::expr::proto_ast_to_js_body(&f.filename_expr())
                    )
                } else {
                    crate::js::quote(f.filename().to_str().unwrap_or(""))
                };
                let mime_js = if f.has_mime_type_expr() {
                    format!(
                        "String(({}) ?? '')",
                        crate::expr::proto_ast_to_js_body(&f.mime_type_expr())
                    )
                } else {
                    crate::js::quote(f.mime_type().to_str().unwrap_or(""))
                };
                let mut fields = vec![format!("filename: {fn_js}"), format!("mimeType: {mime_js}")];
                if f.has_data_expr() {
                    fields.push(format!(
                        "data: String(({}) ?? '')",
                        crate::expr::proto_ast_to_js_body(&f.data_expr())
                    ));
                } else if !f.data().is_empty() {
                    fields.push(format!("data: {}", crate::js::quote(&base64_standard(f.data()))));
                }
                if f.has_url_expr() {
                    fields.push(format!(
                        "url: String(({}) ?? '')",
                        crate::expr::proto_ast_to_js_body(&f.url_expr())
                    ));
                } else if !f.url().is_empty() {
                    fields
                        .push(format!("url: {}", crate::js::quote(f.url().to_str().unwrap_or(""))));
                }
                files_js.push(format!("{{ {} }}", fields.join(", ")));
            }
            Some(format!(
                "((window.Aether?.isCurrentRouteTrusted?.() || (navigator.userActivation ? Boolean(navigator.userActivation.isActive) : true)) && (window.Aether?.share ? window.Aether.share({{ title: {}, text: {}, url: {}, dialogTitle: {}, files: [{}] }}) : navigator.share?.({{ title: {}, text: {}, url: {}, dialogTitle: {} }})))",
                title_js,
                text_js,
                url_js,
                dialog_title_js,
                files_js.join(", "),
                title_js,
                text_js,
                url_js,
                dialog_title_js
            ))
        }
    } else if t == layout_rust_proto::CommandType::Camera {
        let p = cmd.camera_params();
        let method = match p.action() {
            layout_rust_proto::camera_params::Action::ScanQr => Some("scanQrCode"),
            layout_rust_proto::camera_params::Action::CapturePhoto => Some("capturePhoto"),
            layout_rust_proto::camera_params::Action::PickImage => Some("pickImage"),
            layout_rust_proto::camera_params::Action::RequestPermission => {
                Some("requestCameraPermissionsAsync")
            }
            _ => None,
        }?;
        let facing = match p.facing() {
            layout_rust_proto::camera_params::Facing::Front => "front",
            _ => "back",
        };
        let quality = p.quality();
        let allow_editing = p.allow_editing();
        let t_key = p.target_state_key().to_str().unwrap_or("");
        let t_bind = p.target_binding().to_str().unwrap_or("");
        // The same `sys.camera.*` keys, with the same spellings, as Android and iOS (and the
        // runtime's `camera` command), written before the camera call.
        let state_action = match p.action() {
            layout_rust_proto::camera_params::Action::CapturePhoto => "capture_photo",
            layout_rust_proto::camera_params::Action::PickImage => "pick_image",
            layout_rust_proto::camera_params::Action::RequestPermission => "request_permission",
            _ => "scan_qr",
        };
        let state_facing = match p.facing() {
            layout_rust_proto::camera_params::Facing::Front => "front",
            layout_rust_proto::camera_params::Facing::Back => "back",
            _ => "default",
        };
        let state_quality =
            if quality.fract() == 0.0 { format!("{:.1}", quality) } else { quality.to_string() };
        let state_writes = format!(
            "window.Aether?.state && Object.assign(window.Aether.state, {{ \"sys.camera.action\": {action}, \"sys.camera.facing\": {facing}, \"sys.camera.quality\": {quality}, \"sys.camera.allow_editing\": {allow} }})",
            action = crate::js::quote(&state_action),
            facing = crate::js::quote(&state_facing),
            quality = crate::js::quote(&state_quality),
            allow = crate::js::quote(&allow_editing.to_string()),
        );
        let has_opts = i32::from(p.facing()) != 0
            || quality > 0.0
            || allow_editing
            || !t_key.is_empty()
            || !t_bind.is_empty();
        let err_key = p.error_state_key().to_str().unwrap_or("");
        let has_continuations =
            !p.on_success().is_empty() || !p.on_error().is_empty() || !err_key.is_empty();
        let camera_js = if has_continuations {
            // STATE_SEMANTICS.md §19: exactly one list runs, after the result or the error
            // message is written. A denied permission and a missing camera plugin are errors;
            // an error thrown by the success list is not routed to the error list.
            let lower_list = |cmds: ::protobuf::RepeatedView<'_, layout_rust_proto::Command>| {
                cmds.iter()
                    .map(|c| extract_single_command_js(&c))
                    .collect::<Option<Vec<String>>>()
                    .map(|v| v.join("; "))
            };
            let on_success = lower_list(p.on_success())?;
            let on_error = lower_list(p.on_error())?;
            let is_permission =
                p.action() == layout_rust_proto::camera_params::Action::RequestPermission;
            Some(format!(
                "Promise.resolve().then(() => window.Aether?.camera?.{method}?.({{ facing: {facing}, quality: {quality}, allowEditing: {allow_editing}, targetStateKey: {t_key}, targetBinding: {t_bind} }})).then(__r => {{ {permission_check}if (__r === undefined) throw new Error('CameraUnavailable'); return __r; }}).then(__r => {{ if (window.Aether?.state) {{ if ({t_key}) Aether.state[{t_key}] = __r; if ({t_bind}) Aether.state[{t_bind}] = __r; }} {on_success}; }}, __e => {{ if ({err_key} && window.Aether?.state) Aether.state[{err_key}] = String(__e?.message ?? __e); {on_error}; }})",
                facing = crate::js::quote(&facing),
                t_key = crate::js::quote(&t_key),
                t_bind = crate::js::quote(&t_bind),
                err_key = crate::js::quote(&err_key),
                permission_check = if is_permission {
                    "if (__r?.granted === false) throw new Error('PermissionDenied'); "
                } else {
                    ""
                },
            ))
        } else if !has_opts {
            Some(format!("window.Aether?.camera?.{}?.()", method))
        } else {
            let call = format!(
                "window.Aether?.camera?.{method}?.({{ facing: {facing}, quality: {quality}, allowEditing: {allow_editing}, targetStateKey: {t_key}, targetBinding: {t_bind} }})",
                facing = crate::js::quote(&facing),
                t_key = crate::js::quote(&t_key),
                t_bind = crate::js::quote(&t_bind)
            );
            if !t_key.is_empty() || !t_bind.is_empty() {
                Some(format!(
                    "Promise.resolve({call}).then(__r => {{ if (window.Aether?.state && __r !== undefined) {{ if ({t_key}) Aether.state[{t_key}] = __r; if ({t_bind}) Aether.state[{t_bind}] = __r; }} }})",
                    t_key = crate::js::quote(&t_key),
                    t_bind = crate::js::quote(&t_bind)
                ))
            } else {
                Some(call)
            }
        };
        camera_js.map(|js| {
            format!("(window.Aether?.isCurrentRouteTrusted?.() && ({state_writes}, {js}))")
        })
    } else if t == layout_rust_proto::CommandType::SetLocale {
        let p = cmd.set_locale_params();
        if p.has_locale_expr() {
            let expr_js = crate::expr::proto_ast_to_js_body(&p.locale_expr());
            Some(format!("window.Aether?.i18n?.changeLanguage?.({})", expr_js))
        } else {
            let loc = p.locale().to_str().unwrap_or("");
            Some(format!("window.Aether?.i18n?.changeLanguage?.({})", crate::js::quote(&loc)))
        }
    } else if t == layout_rust_proto::CommandType::PatchEntities {
        let p = cmd.patch_entities_params();
        if p.patches().is_empty() {
            return None;
        }
        let mut pre_decls = Vec::new();
        let mut patch_objs = Vec::new();
        for (i, patch) in p.patches().iter().enumerate() {
            let kind_str = match patch.kind() {
                layout_rust_proto::entity_patch::Kind::Merge => "merge",
                layout_rust_proto::entity_patch::Kind::Delete => "delete",
                _ => return None,
            };
            let et = crate::js::quote(patch.entity_type().to_str().unwrap_or(""));
            let id_ref = if patch.has_entity_id_expr() {
                let var = format!("__ep_id_{i}");
                let expr_js = crate::expr::proto_ast_to_js_body(&patch.entity_id_expr());
                // Null/undefined ids become '' (rejected by applyPatches), matching core's
                // `to_state_string(Null) == ""`, instead of the literal string "null".
                pre_decls.push(format!(
                    "const {var}_v = ({expr_js}); const {var} = {var}_v == null ? '' : String({var}_v);"
                ));
                var
            } else {
                crate::js::quote(patch.entity_id().to_str().unwrap_or(""))
            };
            let mut props = vec![
                format!("kind: {}", crate::js::quote(kind_str)),
                format!("entityType: {et}"),
                format!("id: {id_ref}"),
            ];
            if !patch.fields().is_empty() {
                let mut field_entries = Vec::new();
                for (j, f) in patch.fields().iter().enumerate() {
                    let fname = crate::js::quote(f.name().to_str().unwrap_or(""));
                    let var = format!("__ep_f_{i}_{j}");
                    let val_js = if f.has_value_expr() {
                        crate::expr::proto_ast_to_js_body(&f.value_expr())
                    } else {
                        "null".to_string()
                    };
                    pre_decls.push(format!("const {var} = ({val_js});"));
                    field_entries.push(format!("{fname}: {var}"));
                }
                props.push(format!("fields: {{ {} }}", field_entries.join(", ")));
            }
            if !patch.remove_fields().is_empty() {
                let rfs: Vec<String> = patch
                    .remove_fields()
                    .iter()
                    .map(|rf| crate::js::quote(rf.to_str().unwrap_or("")))
                    .collect();
                props.push(format!("removeFields: [{}]", rfs.join(", ")));
            }
            let r_id = patch.rollback_id().to_str().unwrap_or("");
            if !r_id.is_empty() {
                props.push(format!("rollbackId: {}", crate::js::quote(r_id)));
            }
            patch_objs.push(format!("{{ {} }}", props.join(", ")));
        }
        let call = format!("window.Aether?.entities?.applyPatches?.([{}])", patch_objs.join(", "));
        if pre_decls.is_empty() {
            Some(call)
        } else {
            Some(format!("(() => {{ {} return {}; }})()", pre_decls.join(" "), call))
        }
    } else if t == layout_rust_proto::CommandType::InvokeHostFunction {
        // A call into the page's host-function registry (`Aether.host`). An id
        // with no registered handler is a logged no-op there, as on Android/iOS.
        let p = cmd.invoke_host_function_params();
        let function_id = p.function_id().to_str().unwrap_or("");
        if function_id.is_empty() {
            return None;
        }
        let mut args: Vec<(String, String)> = p
            .args()
            .iter()
            .map(|(k, v)| {
                (k.to_str().unwrap_or("").to_string(), crate::expr::proto_ast_to_js_body(&v))
            })
            .collect();
        args.sort_by(|a, b| a.0.cmp(&b.0));
        let args_js: Vec<String> =
            args.iter().map(|(k, v)| format!("{}: ({v})", crate::js::quote(k))).collect();
        Some(format!(
            "window.Aether?.host?.invoke?.({{ functionId: {}, instanceId: {}, args: {{ {} }}, payload: {}, payloadType: {}{} }}, event)",
            crate::js::quote(function_id),
            crate::js::quote(p.instance_id().to_str().unwrap_or("")),
            args_js.join(", "),
            crate::js::quote(&base64_standard(p.payload())),
            crate::js::quote(p.payload_type().to_str().unwrap_or("")),
            // `pass_event` (STATE_SEMANTICS.md §10): the host also gets the event.
            if p.pass_event() { ", event" } else { "" },
        ))
    } else if t == layout_rust_proto::CommandType::Auth {
        let p = cmd.auth_params();
        let op_name = match p.op() {
            layout_rust_proto::auth_params::Op::AuthOpSignIn => "sign_in",
            layout_rust_proto::auth_params::Op::AuthOpSignOut => "sign_out",
            layout_rust_proto::auth_params::Op::AuthOpSwitchAccount => "switch_account",
            layout_rust_proto::auth_params::Op::AuthOpRefresh => "refresh",
            _ => "sign_in",
        };
        let account_id_js = if p.has_account_id_expr() {
            let expr_js = crate::expr::proto_ast_to_js_body(&p.account_id_expr());
            format!(
                "(() => {{ const __v = ({expr_js}); return __v == null ? '' : String(__v); }})()"
            )
        } else {
            crate::js::quote(p.account_id().to_str().unwrap_or(""))
        };
        let login_hint_js = crate::js::quote(p.login_hint().to_str().unwrap_or(""));
        let lower_list = |cmds: ::protobuf::RepeatedView<'_, layout_rust_proto::Command>| {
            cmds.iter()
                .map(|c| extract_single_command_js(&c))
                .collect::<Option<Vec<String>>>()
                .map(|v| v.join("; "))
        };
        let on_success = lower_list(p.on_success())?;
        let on_error = lower_list(p.on_error())?;
        Some(format!(
            "window.Aether?.auth?._dispatch?.({{ op: {op}, accountId: {account_id_js}, loginHint: {login_hint_js}, onSuccess: () => {{ {on_success}; }}, onError: (__err) => ((event) => {{ {on_error}; }})({{ ...(typeof event === 'object' && event ? event : {{}}), error: __err }}) }})",
            op = crate::js::quote(op_name),
        ))
    } else if t == layout_rust_proto::CommandType::Notifications {
        let p = cmd.notifications_params();
        let op_name = match p.op() {
            layout_rust_proto::notifications_params::Op::NotificationsOpRequestPermission => {
                "request_permission"
            }
            layout_rust_proto::notifications_params::Op::NotificationsOpRegister => "register",
            layout_rust_proto::notifications_params::Op::NotificationsOpUnregister => "unregister",
            _ => "request_permission",
        };
        let lower_list = |cmds: ::protobuf::RepeatedView<'_, layout_rust_proto::Command>| {
            cmds.iter()
                .map(|c| extract_single_command_js(&c))
                .collect::<Option<Vec<String>>>()
                .map(|v| v.join("; "))
        };
        let on_success = lower_list(p.on_success())?;
        let on_error = lower_list(p.on_error())?;
        Some(format!(
            "window.Aether?.notifications?._dispatch?.({{ op: {op}, onSuccess: () => {{ {on_success}; }}, onError: (__err) => ((event) => {{ {on_error}; }})({{ ...(typeof event === 'object' && event ? event : {{}}), error: __err }}) }})",
            op = crate::js::quote(op_name),
        ))
    } else {
        None
    }
}
