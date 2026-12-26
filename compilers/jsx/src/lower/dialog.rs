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

//! Dialogs: `alert`, `confirm` and `dialog.show`, with their buttons, and the
//! node-targeted dialog controls (`dialogRef.current.showModal()`).
//!
//! An ALERT or CONFIRM carries its button labels and, per button, the
//! commands it runs (`DialogParams.on_confirm` / `on_cancel`;
//! STATE_SEMANTICS §7). The buttons come from React Native's list
//! (`[{text, action}, ...]`, first confirms, second cancels) or the options
//! (`{confirmLabel, cancelLabel, onConfirm, onCancel | onDismiss}`). A
//! button's handler runs after the dialog is answered, so it lowers as a
//! deferred callback: the enclosing handler's event is gone by then, and its
//! commands are a nested list the client runs one level deeper.

use super::command_table::{self, Cmd, OptSite};
use super::commands::{
    handler_is_empty, is_undefined_or_null, Arm, TextOrCel, HAPTIC_PATTERN_NAMES,
};
use super::*;
use layout_rust_proto::InvokeHostFunctionParams;

fn camera_command(params: CameraParams) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::Camera);
    cmd.set_camera_params(params);
    cmd
}

pub(super) fn dialog_command(params: DialogParams) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::Dialog);
    cmd.set_dialog_params(params);
    cmd
}

/// `onConfirm` / `onCancel` / `onDismiss` of a dialog's options: a button's
/// handler (see [`Lowerer::dialog_button_commands`]). `onDismiss` is React
/// Native's name for the dismissal, which is a cancel.
pub(super) fn dialog_hook<'a>(
    this: &mut Lowerer<'a>,
    dp: &mut DialogParams,
    value: &'a Expression<'a>,
    site: OptSite<'_>,
) -> Option<()> {
    let cmds = this.dialog_button_commands(value, site.key)?;
    let mut list = if site.key == "onConfirm" { dp.on_confirm_mut() } else { dp.on_cancel_mut() };
    for c in cmds {
        list.push(c);
    }
    Some(())
}

/// `buttons` of a dialog's options: the same list as React Native's third
/// argument.
pub(super) fn dialog_buttons<'a>(
    this: &mut Lowerer<'a>,
    dp: &mut DialogParams,
    value: &'a Expression<'a>,
    _: OptSite<'_>,
) -> Option<()> {
    this.apply_dialog_buttons(dp, value)
}

/// `files` of a share command's options: `[{ filename, mimeType, data?, url? }]`.
pub(super) fn share_files<'a>(
    this: &mut Lowerer<'a>,
    sp: &mut ShareParams,
    value: &'a Expression<'a>,
    _: OptSite<'_>,
) -> Option<()> {
    this.apply_share_files(sp, value)
}

/// Decodes a static `ShareFile.data` string (either a `data:` URL or standard /
/// URL-safe base64) into `(bytes, inferred_mime)`. Returns `None` if malformed.
fn decode_static_share_data(raw: &str) -> Option<(Vec<u8>, Option<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Some((Vec::new(), None));
    }
    if trimmed.as_bytes().len() >= 5 && trimmed.as_bytes()[..5].eq_ignore_ascii_case(b"data:") {
        let comma = trimmed.find(',')?;
        let meta = &trimmed[5..comma];
        let payload = &trimmed[comma + 1..];
        let mut is_base64 = false;
        let mut mime = None;
        for (idx, part) in meta.split(';').enumerate() {
            let p = part.trim();
            if idx == 0 && !p.is_empty() && p.contains('/') {
                mime = Some(p.to_string());
            } else if p.eq_ignore_ascii_case("base64") {
                is_base64 = true;
            }
        }
        let bytes = if is_base64 {
            decode_share_base64(payload)?
        } else {
            let mut out = Vec::with_capacity(payload.len());
            let b = payload.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if b[i] == b'%' && i + 2 < b.len() {
                    let hex = |c: u8| match c {
                        b'0'..=b'9' => Some(c - b'0'),
                        b'a'..=b'f' => Some(c - b'a' + 10),
                        b'A'..=b'F' => Some(c - b'A' + 10),
                        _ => None,
                    };
                    if let (Some(hi), Some(lo)) = (hex(b[i + 1]), hex(b[i + 2])) {
                        out.push((hi << 4) | lo);
                        i += 3;
                        continue;
                    }
                }
                out.push(b[i]);
                i += 1;
            }
            out
        };
        return Some((bytes, mime));
    }
    Some((decode_share_base64(trimmed)?, None))
}

fn decode_share_base64(input: &str) -> Option<Vec<u8>> {
    let mut sextets = Vec::with_capacity(input.len());
    let mut saw_pad = false;
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            saw_pad = true;
            continue;
        }
        if saw_pad {
            return None;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        sextets.push(v);
    }
    if sextets.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity((sextets.len() * 3) / 4);
    for chunk in sextets.chunks(4) {
        let a = chunk[0] as u32;
        let b = chunk[1] as u32;
        out.push(((a << 2) | (b >> 4)) as u8);
        if chunk.len() > 2 {
            let c = chunk[2] as u32;
            out.push((((b & 0x0F) << 4) | (c >> 2)) as u8);
            if chunk.len() > 3 {
                let d = chunk[3] as u32;
                out.push((((c & 0x03) << 6) | d) as u8);
            }
        }
    }
    Some(out)
}

impl<'a> Lowerer<'a> {
    /// `alert`, `confirm` and `dialog.show`: an options object, a dialog
    /// handle or element with options, or the text arguments -- `alert(text)`,
    /// `alert(title, message, options | buttons?)`, `confirm(message,
    /// options?)`.
    pub(super) fn lower_dialog(
        &mut self,
        cmd: Cmd,
        call: &'a CallExpression<'a>,
    ) -> Option<Command> {
        let is_dialog_show = cmd == Cmd::DialogShow;
        let mut dp = DialogParams::new();
        dp.set_dialog_type(match cmd {
            Cmd::Alert => DialogType::Alert,
            Cmd::Confirm => DialogType::Confirm,
            _ => DialogType::Custom,
        });
        dp.set_open(true);
        // Shown by reference (a dialog handle or element), whether or not
        // its node id resolves: such a dialog renders its own buttons.
        let mut by_reference = false;

        let arg0 = call.arguments.first().and_then(|a| a.as_expression());
        let arg1 = call.arguments.get(1).and_then(|a| a.as_expression());
        let arg2 = call.arguments.get(2).and_then(|a| a.as_expression());

        if let Some(a0) = arg0 {
            match a0.without_parentheses() {
                Expression::ObjectExpression(obj) => {
                    self.apply_options(&command_table::DIALOG, &mut dp, obj)?;
                }
                Expression::Identifier(ident)
                    if is_dialog_show
                        && matches!(
                            self.binding_named(ident.name.as_str()),
                            Some(Binding::Dialog { .. } | Binding::Ref { .. })
                        ) =>
                {
                    by_reference = true;
                    if let Some(tid) = self.extract_target_node_id(a0) {
                        dp.set_target_node_id(&tid);
                    }
                    if let Some(a1) = arg1 {
                        self.with_options_object(a1, "The dialog options", |this, obj| {
                            this.apply_options(&command_table::DIALOG, &mut dp, obj)
                        })?;
                    }
                }
                _ if is_dialog_show
                    && (a0.as_member_expression().is_some()
                        || matches!(
                            a0.without_parentheses(),
                            Expression::ChainExpression(_) | Expression::CallExpression(_)
                        )) =>
                {
                    by_reference = true;
                    if let Some(tid) = self.extract_target_node_id(a0) {
                        dp.set_target_node_id(&tid);
                    }
                    if let Some(a1) = arg1 {
                        self.with_options_object(a1, "The dialog options", |this, obj| {
                            this.apply_options(&command_table::DIALOG, &mut dp, obj)
                        })?;
                    }
                }
                _ => {
                    let s0 = self.text_or_cel_or_refuse(a0, "The dialog text")?;
                    match arg1.map(|a1| a1.without_parentheses()) {
                        None => s0.set_dialog_message(&mut dp),
                        Some(Expression::ObjectExpression(obj)) => {
                            s0.set_dialog_message(&mut dp);
                            self.apply_options(&command_table::DIALOG, &mut dp, obj)?;
                        }
                        Some(a1) => {
                            let s1 = self.text_or_cel_or_refuse(a1, "The dialog message")?;
                            if cmd == Cmd::Confirm {
                                s0.set_dialog_message(&mut dp);
                            } else {
                                s0.set_dialog_title(&mut dp);
                                s1.set_dialog_message(&mut dp);
                            }
                            if let Some(a2) = arg2 {
                                // React Native's third argument is the button
                                // list, a label and a handler each: the first
                                // confirms and the second cancels.
                                if let Expression::ArrayExpression(_) = a2.without_parentheses() {
                                    self.apply_dialog_buttons(&mut dp, a2)?;
                                } else {
                                    self.with_options_object(
                                        a2,
                                        "The dialog options",
                                        |this, obj| {
                                            this.apply_options(&command_table::DIALOG, &mut dp, obj)
                                        },
                                    )?;
                                }
                            }
                        }
                    }
                }
            }
        }
        self.finish_dialog(dp, by_reference, call.span)
    }

    /// Dialog controls on a dialog instance, element or the `dialog`
    /// namespace: `showModal`/`show`/`open` open it (`showModal` modally),
    /// `close` closes it.
    pub(super) fn lower_dialog_control(
        &mut self,
        mem: &'a MemberExpression<'a>,
        call: &'a CallExpression<'a>,
        path: &[&str],
        method: &str,
    ) -> Arm {
        let target_id = if matches!(path, ["dialog", _] | ["Aether", "dialog", _]) {
            call.arguments
                .first()
                .and_then(|a| a.as_expression())
                .and_then(|e| self.extract_target_node_id(e))
                .unwrap_or_default()
        } else {
            self.extract_target_node_id(mem.object()).unwrap_or_default()
        };
        if target_id.is_empty() {
            return Arm::Pass;
        }
        let mut dp = DialogParams::new();
        dp.set_dialog_type(DialogType::Custom);
        dp.set_target_node_id(&target_id);
        dp.set_open(method != "close");
        dp.set_modal(method == "showModal");
        Arm::Done(Some(dialog_command(dp)))
    }

    /// React Native's button list: `[{text, action | onPress}]` is an ALERT
    /// with that OK button, `[confirm, cancel]` a CONFIRM. A third button, a
    /// `style`/`role`, a spread or a computed list has no native form -- a
    /// native dialog has a confirm and a cancel, nothing else -- and sends the
    /// handler to the script tier.
    pub(super) fn apply_dialog_buttons(
        &mut self,
        dp: &mut DialogParams,
        buttons: &'a Expression<'a>,
    ) -> Option<()> {
        let Expression::ArrayExpression(arr) = buttons.without_parentheses() else {
            return self.refuse_command_value(
                buttons,
                "The dialog's buttons are not an array literal, so their labels and handlers are not known at compile time, so this handler runs as a script instead of as a native command.".to_string(),
            );
        };
        let mut elems = Vec::with_capacity(arr.elements.len());
        for el in &arr.elements {
            match el.as_expression() {
                Some(e) => elems.push(e),
                None => {
                    return self.refuse_command_value_at(
                        arr.span,
                        "The dialog's button list has a spread or a hole, so its buttons are not known at compile time, so this handler runs as a script instead of as a native command.".to_string(),
                    )
                }
            }
        }
        if elems.len() > 2 {
            return self.refuse_command_value(
                buttons,
                format!("A native dialog has at most two buttons -- the first confirms and the second cancels -- and this list has {}, so this handler runs as a script instead of as a native command.", elems.len()),
            );
        }
        for (idx, el) in elems.iter().enumerate() {
            let Expression::ObjectExpression(obj) = el.without_parentheses() else {
                return self.refuse_command_value(
                    el,
                    "A dialog button is an object literal `{ text, action }`; this one is not, so this handler runs as a script instead of as a native command.".to_string(),
                );
            };
            let mut label = None;
            let mut handler = None;
            for prop in &obj.properties {
                let ObjectPropertyKind::ObjectProperty(p) = prop else {
                    return self.refuse_command_value_at(
                        obj.span,
                        "A dialog button gets its fields from a spread, which the native dialog cannot carry, so this handler runs as a script instead of as a native command.".to_string(),
                    );
                };
                match Self::object_property_key_name(&p.key) {
                    Some("text") => {
                        label = Some(self.static_command_text_or_refuse(&p.value, "The dialog button label")?)
                    }
                    Some("action" | "onPress") => handler = Some(&p.value),
                    Some(other) => {
                        return self.refuse_command_value_at(
                            p.span,
                            format!("The dialog button field `{other}` has no native form -- a native dialog's first button confirms and its second cancels -- so this handler runs as a script instead of as a native command."),
                        )
                    }
                    None => {
                        return self.refuse_command_value_at(
                            p.key.span(),
                            "A dialog button has a computed key, which the native dialog cannot carry, so this handler runs as a script instead of as a native command.".to_string(),
                        )
                    }
                }
            }
            let cmds = match handler {
                Some(h) => self.dialog_button_commands(h, "button")?,
                None => Vec::new(),
            };
            if idx == 0 {
                if let Some(label) = label {
                    dp.set_confirm_label(&label);
                }
                let mut list = dp.on_confirm_mut();
                for c in cmds {
                    list.push(c);
                }
            } else {
                if let Some(label) = label {
                    dp.set_cancel_label(&label);
                }
                let mut list = dp.on_cancel_mut();
                for c in cmds {
                    list.push(c);
                }
            }
        }
        match elems.len() {
            2 => dp.set_dialog_type(DialogType::Confirm),
            1 if dp.dialog_type() == DialogType::Custom => dp.set_dialog_type(DialogType::Alert),
            _ => {}
        }
        Some(())
    }

    /// A dialog button's handler, as the commands it runs once the dialog is
    /// answered: a deferred callback, lowered with the enclosing handler's
    /// event cleared (it is gone by then). A handler with no typed form sends
    /// the whole handler to the script tier; an empty one (`() => {}`) is no
    /// commands.
    pub(super) fn dialog_button_commands(
        &mut self,
        handler: &'a Expression<'a>,
        what: &str,
    ) -> Option<Vec<Command>> {
        let prev_event = self.walk.handler_event.take();
        let cmds = self.jsx_expr_to_typed_commands(handler);
        self.walk.handler_event = prev_event;
        if cmds.is_empty() && !handler_is_empty(handler) {
            return self.refuse_command_value(
                handler,
                format!("The dialog's `{what}` handler could not be lowered to native commands in full, so this handler runs as a script instead of as a native command."),
            );
        }
        Some(cmds)
    }

    /// The last rules of a dialog: a dialog shown by reference (CUSTOM) has
    /// no buttons of its own, so labels or lists on it are refused -- even
    /// when its node id does not resolve; a `dialog.show` with text and
    /// buttons but no target is the alert it renders as.
    fn finish_dialog(
        &mut self,
        mut dp: DialogParams,
        by_reference: bool,
        span: Span,
    ) -> Option<Command> {
        let has_buttons = !dp.on_confirm().is_empty()
            || !dp.on_cancel().is_empty()
            || !dp.confirm_label().is_empty()
            || !dp.cancel_label().is_empty();
        if has_buttons && dp.dialog_type() == DialogType::Custom {
            if by_reference || !dp.target_node_id().is_empty() {
                return self.refuse_command_value_at(
                    span,
                    "A dialog element shown by reference renders its own buttons, so button labels and handlers on it have no native form, so this handler runs as a script instead of as a native command.".to_string(),
                );
            }
            dp.set_dialog_type(DialogType::Alert);
        }
        Some(dialog_command(dp))
    }

    /// The haptic commands: each spelling's default pattern, then the first
    /// argument as a pattern name, an options object, a duration
    /// (`navigator.vibrate(50)`) or Expo's strength by position, and a
    /// second argument as options.
    pub(super) fn lower_haptic(
        &mut self,
        cmd: Cmd,
        call: &'a CallExpression<'a>,
    ) -> Option<Command> {
        let mut hp = HapticParams::new();
        hp.set_pattern(match cmd {
            Cmd::HapticsSelection => HapticPattern::Selection,
            Cmd::HapticsImpact => HapticPattern::ImpactMedium,
            Cmd::HapticsNotification => HapticPattern::NotificationSuccess,
            _ => HapticPattern::ImpactLight,
        });
        if let Some(first_arg) = call.arguments.first().and_then(|a| a.as_expression()) {
            match first_arg.get_inner_expression() {
                Expression::ObjectExpression(obj) => {
                    self.apply_options(&command_table::HAPTIC, &mut hp, obj)?
                }
                Expression::NumericLiteral(n) if cmd == Cmd::Haptic => {
                    hp.set_pattern(HapticPattern::Custom);
                    hp.set_duration_ms(n.value as i32);
                }
                Expression::ArrayExpression(arr) if cmd == Cmd::Haptic => {
                    let mut total_ms: i32 = 0;
                    let mut all_static = !arr.elements.is_empty();
                    for el in &arr.elements {
                        if let Some(expr) = el.as_expression() {
                            if let Some(serde_json::Value::Number(n)) =
                                self.static_command_json(expr)
                            {
                                if let Some(v) = n.as_f64() {
                                    if v >= 0.0 {
                                        total_ms = total_ms.saturating_add(v as i32);
                                        continue;
                                    }
                                }
                            }
                        }
                        all_static = false;
                        break;
                    }
                    if all_static {
                        hp.set_pattern(HapticPattern::Custom);
                        hp.set_duration_ms(total_ms);
                    } else {
                        hp.set_pattern(self.haptic_pattern_from(first_arg)?);
                    }
                }
                Expression::NumericLiteral(n)
                    if matches!(cmd, Cmd::HapticsImpact | Cmd::HapticsNotification) =>
                {
                    let pattern = match (cmd == Cmd::HapticsImpact, n.value as i64) {
                        (true, 1) => Some(HapticPattern::ImpactLight),
                        (true, 2) => Some(HapticPattern::ImpactMedium),
                        (true, 3) => Some(HapticPattern::ImpactHeavy),
                        (false, 1) => Some(HapticPattern::NotificationSuccess),
                        (false, 2) => Some(HapticPattern::NotificationWarning),
                        (false, 3) => Some(HapticPattern::NotificationError),
                        _ => None,
                    };
                    match pattern {
                        Some(pattern) => hp.set_pattern(pattern),
                        None => {
                            return self.refuse_unknown_command_option(
                                first_arg,
                                "a haptic pattern",
                                &n.value.to_string(),
                                HAPTIC_PATTERN_NAMES,
                            )
                        }
                    }
                }
                _ if cmd == Cmd::HapticsSelection => {}
                _ => hp.set_pattern(self.haptic_pattern_from(first_arg)?),
            }
        }
        if let Some(second_arg) = call.arguments.get(1).and_then(|a| a.as_expression()) {
            if let Expression::ObjectExpression(obj) = second_arg.get_inner_expression() {
                self.apply_options(&command_table::HAPTIC, &mut hp, obj)?;
            }
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::Haptic);
        cmd.set_haptic_params(hp);
        Some(cmd)
    }

    /// `clipboard.writeText(text)`.
    pub(super) fn lower_clipboard_write(
        &mut self,
        text: Option<&'a Expression<'a>>,
    ) -> Option<Command> {
        let mut cp = ClipboardParams::new();
        cp.set_action(ClipboardAction::Write);
        if let Some(text) = text {
            match self.text_or_cel_or_refuse(text, "The clipboard text")? {
                TextOrCel::Static(s) => cp.set_text(&s),
                TextOrCel::Cel(expr) => cp.set_text_expr(expr),
            }
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::Clipboard);
        cmd.set_clipboard_params(cp);
        Some(cmd)
    }

    /// `clipboard.readText(stateKey | options, binding | options)`.
    pub(super) fn lower_clipboard_read(
        &mut self,
        first: Option<&'a Expression<'a>>,
        second: Option<&'a Expression<'a>>,
    ) -> Option<Command> {
        let mut cp = ClipboardParams::new();
        cp.set_action(ClipboardAction::Read);
        if let Some(first_arg) = first {
            match first_arg.get_inner_expression() {
                Expression::ObjectExpression(obj) => {
                    self.apply_options(&command_table::CLIPBOARD_READ, &mut cp, obj)?
                }
                _ => cp.set_target_state_key(&self.static_command_text_or_refuse(
                    first_arg,
                    "The state key the clipboard is read into",
                )?),
            }
        }
        if let Some(second_arg) = second {
            match second_arg.get_inner_expression() {
                Expression::ObjectExpression(obj) => {
                    self.apply_options(&command_table::CLIPBOARD_READ, &mut cp, obj)?
                }
                _ => cp.set_target_binding(&self.static_command_text_or_refuse(
                    second_arg,
                    "The binding the clipboard is read into",
                )?),
            }
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::Clipboard);
        cmd.set_clipboard_params(cp);
        Some(cmd)
    }

    /// `share(url | { title, text, url, dialogTitle, files })`.
    pub(super) fn lower_share(&mut self, first: Option<&'a Expression<'a>>) -> Option<Command> {
        let mut sp = ShareParams::new();
        if let Some(first_arg) = first {
            match first_arg.get_inner_expression() {
                Expression::ObjectExpression(obj) => {
                    self.apply_options(&command_table::SHARE, &mut sp, obj)?
                }
                _ => match self.text_or_cel_or_refuse(first_arg, "The share URL")? {
                    TextOrCel::Static(s) => sp.set_url(&s),
                    TextOrCel::Cel(expr) => sp.set_url_expr(expr),
                },
            }
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::Share);
        cmd.set_share_params(sp);
        Some(cmd)
    }

    /// Lowers `files: [{ filename, mimeType, data?, url? }]` on `Aether.share`.
    /// Dynamic arrays, spreads, or non-object entries (such as a `File` or
    /// `Uint8Array` expression) emit `AE2104` so the handler falls back to the
    /// script tier cleanly.
    pub(super) fn apply_share_files(
        &mut self,
        sp: &mut ShareParams,
        files: &'a Expression<'a>,
    ) -> Option<()> {
        let Expression::ArrayExpression(arr) = files.get_inner_expression() else {
            return self.refuse_command_value(
                files,
                "The share files are not an array literal, so they are not known at compile time, so this handler runs as a script instead of as a native command.".to_string(),
            );
        };
        for el in &arr.elements {
            let Some(el_expr) = el.as_expression() else {
                return self.refuse_command_value_at(
                    arr.span,
                    "The share file list has a spread or a hole, so its files are not known at compile time, so this handler runs as a script instead of as a native command.".to_string(),
                );
            };
            let Expression::ObjectExpression(obj) = el_expr.get_inner_expression() else {
                return self.refuse_command_value(
                    el_expr,
                    "A share file is an object literal `{ filename, mimeType, data?, url? }`; this one is not, so this handler runs as a script instead of as a native command.".to_string(),
                );
            };
            let mut sf = ShareFile::new();
            let mut inferred_mime: Option<String> = None;
            for prop in &obj.properties {
                let ObjectPropertyKind::ObjectProperty(p) = prop else {
                    return self.refuse_command_value_at(
                        obj.span,
                        "A share file gets its fields from a spread, which the native command cannot carry, so this handler runs as a script instead of as a native command.".to_string(),
                    );
                };
                match Self::object_property_key_name(&p.key) {
                    Some("filename" | "name") => {
                        match self.text_or_cel_or_refuse(&p.value, "The share file name")? {
                            TextOrCel::Static(s) => sf.set_filename(&s),
                            TextOrCel::Cel(e) => sf.set_filename_expr(e),
                        }
                    }
                    Some("mimeType" | "mime_type" | "type") => {
                        match self.text_or_cel_or_refuse(&p.value, "The share file MIME type")? {
                            TextOrCel::Static(s) => sf.set_mime_type(&s),
                            TextOrCel::Cel(e) => sf.set_mime_type_expr(e),
                        }
                    }
                    Some("url") => {
                        match self.text_or_cel_or_refuse(&p.value, "The share file URL")? {
                            TextOrCel::Static(s) => sf.set_url(&s),
                            TextOrCel::Cel(e) => sf.set_url_expr(e),
                        }
                    }
                    Some("data") => {
                        match self.text_or_cel_or_refuse(&p.value, "The share file data")? {
                            TextOrCel::Static(s) => {
                                let Some((bytes, mime)) = decode_static_share_data(&s) else {
                                    return self.refuse_unknown_command_option(
                                        &p.value,
                                        "valid share file data",
                                        &s,
                                        "use a base64 string or a data: URL",
                                    );
                                };
                                if !bytes.is_empty() {
                                    sf.set_data(bytes);
                                }
                                inferred_mime = mime;
                            }
                            TextOrCel::Cel(e) => sf.set_data_expr(e),
                        }
                    }
                    Some(other) => {
                        return self.refuse_unknown_command_option_at(
                            p.span,
                            "a field of a share file",
                            other,
                            "the fields are `filename`, `mimeType`, `data` and `url`",
                        );
                    }
                    None => {
                        return self.refuse_command_value_at(
                            p.key.span(),
                            "A share file has a computed key, which the native command cannot carry, so this handler runs as a script instead of as a native command.".to_string(),
                        );
                    }
                }
            }
            if sf.mime_type().to_str().unwrap_or("").trim().is_empty() && !sf.has_mime_type_expr() {
                if let Some(mime) = inferred_mime {
                    sf.set_mime_type(&mime);
                }
            }
            sp.files_mut().push(sf);
        }
        Some(())
    }

    /// `Aether.host(id, args?)`: `INVOKE_HOST_FUNCTION` calling the function the host app
    /// registered under `id`, which must be a literal.
    pub(super) fn lower_host_function(&mut self, call: &'a CallExpression<'a>) -> Option<Command> {
        let Some(first) = call.arguments.first().and_then(|a| a.as_expression()) else {
            return self.refuse_command_value_at(
                call.span,
                "`Aether.host` needs the id of a host function as its first argument, so this handler runs as a script instead of as a native command.".to_owned(),
            );
        };
        let id = self.static_command_text_or_refuse(first, "The host function id")?;
        let id = id.trim();
        if id.is_empty() {
            return self.refuse_command_value_at(
                first.span(),
                "The host function id is empty, so this handler runs as a script instead of as a native command.".to_owned(),
            );
        }
        let mut p = InvokeHostFunctionParams::new();
        p.set_function_id(id);
        if let Some(arg) = call.arguments.get(1) {
            let Some(args) = arg.as_expression() else {
                return self.refuse_command_value_at(
                    arg.span(),
                    "`Aether.host` gets its arguments from a spread, which the native command cannot carry, so this handler runs as a script instead of as a native command.".to_owned(),
                );
            };
            match args.get_inner_expression() {
                Expression::ObjectExpression(obj) => {
                    for prop in &obj.properties {
                        let ObjectPropertyKind::ObjectProperty(prop) = prop else {
                            return self.refuse_command_value_at(
                                prop.span(),
                                "`Aether.host` gets an argument from a spread, which the native command cannot carry: each argument has to be spelled out, so this handler runs as a script instead of as a native command.".to_owned(),
                            );
                        };
                        let Some(key) = Self::object_property_key_name(&prop.key) else {
                            return self.refuse_command_value_at(
                                prop.key.span(),
                                "`Aether.host` gets an argument under a computed key, which the native command cannot carry, so this handler runs as a script instead of as a native command.".to_owned(),
                            );
                        };
                        let value = self.try_to_proto_cel(&prop.value).ok()?;
                        p.args_mut().insert(key, value);
                    }
                }
                other if is_undefined_or_null(other) => {}
                _ => {
                    return self.refuse_command_value_at(
                        args.span(),
                        "`Aether.host` takes its arguments as an object literal (`{name: value}`), so this handler runs as a script instead of as a native command.".to_owned(),
                    );
                }
            }
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::InvokeHostFunction);
        cmd.set_invoke_host_function_params(p);
        Some(cmd)
    }

    /// The camera commands: each action's defaults, then every argument as
    /// an options object or the state key by value.
    pub(super) fn lower_camera(
        &mut self,
        cmd: Cmd,
        call: &'a CallExpression<'a>,
        path: &[&str],
    ) -> Option<Command> {
        let mut cp = CameraParams::new();
        match cmd {
            Cmd::CameraScan => cp.set_action(CameraAction::ScanQr),
            Cmd::CameraCapture => {
                cp.set_action(CameraAction::CapturePhoto);
                cp.set_facing(CameraFacing::Back);
                cp.set_quality(0.85);
            }
            Cmd::CameraPick => {
                cp.set_action(CameraAction::PickImage);
                cp.set_allow_editing(true);
            }
            _ => {
                cp.set_action(CameraAction::RequestPermission);
                if let [request] = path {
                    if let Some(Binding::CameraPermissionRequest { target_state_key: Some(key) }) =
                        self.binding_named(request)
                    {
                        cp.set_target_state_key(key);
                    }
                }
            }
        }
        for arg in &call.arguments {
            let Some(expr) = arg.as_expression() else {
                continue;
            };
            match expr.get_inner_expression() {
                Expression::ObjectExpression(obj) => {
                    self.apply_options(&command_table::CAMERA, &mut cp, obj)?
                }
                other if is_undefined_or_null(other) => {}
                other => cp.set_target_state_key(&self.static_command_text_or_refuse(
                    other,
                    "The state key the camera result is stored in",
                )?),
            }
        }
        Some(camera_command(cp))
    }

    pub(super) fn camera_permission_request_command(permission_key: Option<&str>) -> Command {
        let mut camera_params = CameraParams::new();
        camera_params.set_action(CameraAction::RequestPermission);
        if let Some(key) = permission_key {
            camera_params.set_target_state_key(key);
        }
        camera_command(camera_params)
    }
}
