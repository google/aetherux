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

//! Normalized entity mutations (`lower/entities.rs`): lowering `useEntity`
//! updater and remover calls to `COMMAND_TYPE_PATCH_ENTITIES`, coalescing
//! consecutive entity patches, checking `rollbackId` linkage, and refusing
//! legacy `Aether.applyStateDelta` / direct entity-proxy mutations.

use super::commands::{is_undefined_or_null, Arm};
use super::*;
use layout_rust_proto::{entity_patch, EntityField, EntityPatch, PatchEntitiesParams};
use oxc_ast_visit::{walk, Visit};

const PATCH_ENTITY_OPTIONS_ACCEPTED: &str = "the only supported option is `rollbackId`";
const MAX_COALESCED_PATCHES: usize = 64;

pub(super) fn patch_entities_command(params: PatchEntitiesParams) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::PatchEntities);
    cmd.set_patch_entities_params(params);
    cmd
}

impl<'a> Lowerer<'a> {
    /// Checks whether `call` is an entity updater, entity remover,
    /// `Aether.applyStateDelta(...)`, or `entity.mutate(...)` call.
    pub(super) fn lower_entity_call(
        &mut self,
        call: &'a CallExpression<'a>,
        path: &[&'a str],
    ) -> Arm {
        if matches!(
            path,
            ["applyStateDelta"]
                | ["Aether", "applyStateDelta"]
                | ["window", "Aether", "applyStateDelta"]
        ) {
            return Arm::Done(self.refuse_command_value_at(
                call.span,
                "`Aether.applyStateDelta` is a server-to-client delta format and cannot be lowered to a native command; use the setter returned by `useEntity(type, id)` instead.".to_string(),
            ));
        }

        if let [obj, "mutate"] = path {
            if self.is_entity_value_named(obj) {
                return Arm::Done(self.refuse_command_value_at(
                    call.span,
                    format!(
                        "`{obj}.mutate(...)` is not supported; use the updater function returned by `const [{obj}, update] = useEntity(...)` instead."
                    ),
                ));
            }
        }

        let [name] = path else {
            return Arm::Pass;
        };
        match self.binding_named(name).cloned() {
            Some(Binding::EntityUpdater { entity_type, id_expr }) => {
                Arm::Done(self.lower_entity_updater_call(call, name, &entity_type, &id_expr))
            }
            Some(Binding::EntityRemover { entity_type, id_expr }) => {
                Arm::Done(self.lower_entity_remover_call(call, name, &entity_type, &id_expr))
            }
            _ => Arm::Pass,
        }
    }

    /// Whether `name` is bound to a `useEntity` value (`entities.<type>`).
    pub(super) fn is_entity_value_named(&self, name: &str) -> bool {
        self.state_key_named(name).is_some_and(|k| k.starts_with("entities."))
    }

    /// Refuses direct property mutation on a `useEntity` value (`product.price = x`).
    pub(super) fn check_entity_member_assignment(
        &mut self,
        obj_path: &[&str],
        prop_name: &str,
        span: Span,
    ) -> Option<Arm> {
        let [obj, ..] = obj_path else {
            return None;
        };
        if self.is_entity_value_named(obj) {
            return Some(Arm::Done(self.refuse_command_value_at(
                span,
                format!(
                    "Direct property assignment on `{obj}.{prop_name}` is not supported; use the updater function returned by `useEntity` (`update({{ {prop_name}: ... }})`) instead."
                ),
            )));
        }
        None
    }

    /// Lowers `updateEntity({ field: value, ... }, { rollbackId }?)` or
    /// `updateEntity(prev => ({ field: prev.field + 1 }), { rollbackId }?)`
    /// into a `COMMAND_TYPE_PATCH_ENTITIES` command with a single `KIND_MERGE` patch.
    fn lower_entity_updater_call(
        &mut self,
        call: &'a CallExpression<'a>,
        callee_name: &str,
        entity_type: &str,
        id_expr: &ProtoExpr,
    ) -> Option<Command> {
        if !self.opts.trusted {
            return self.refuse_command_value_at(
                call.span,
                format!(
                    "`{callee_name}` mutates the normalized entity store, which is only permitted on trusted routes."
                ),
            );
        }

        let Some(arg0) = call.arguments.first().and_then(|a| a.as_expression()) else {
            return self.refuse_missing_command_argument(call, callee_name, "patch object");
        };

        let (param, patch_obj): (Option<&str>, &'a ObjectExpression<'a>) =
            match arg0.without_parentheses() {
                Expression::ObjectExpression(obj) => (None, obj),
                Expression::ArrowFunctionExpression(arr) => {
                    let param = match arr.params.items.as_slice() {
                        [] if arr.params.rest.is_none() => None,
                        [p] if p.initializer.is_none() && arr.params.rest.is_none() => {
                            match &p.pattern {
                                BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                                _ => {
                                    return self.refuse_command_value_at(
                                        p.span,
                                        format!(
                                            "`{callee_name}` updater parameter must be a plain identifier (`prev => ({{ ... }})`), not a destructuring pattern."
                                        ),
                                    )
                                }
                            }
                        }
                        _ => {
                            return self.refuse_command_value_at(
                                arr.span,
                                format!(
                                    "`{callee_name}` updater function takes at most one parameter (`prev => ({{ ... }})`)."
                                ),
                            )
                        }
                    };
                    let Some(ret_expr) = arrow_return_value(arr) else {
                        return self.refuse_command_value_at(
                            arr.span,
                            format!(
                                "`{callee_name}` updater function must return an object literal (`prev => ({{ ... }})`)."
                            ),
                        );
                    };
                    let Expression::ObjectExpression(obj) = ret_expr.without_parentheses() else {
                        return self.refuse_command_value_at(
                            ret_expr.span(),
                            format!(
                                "`{callee_name}` updater function must return an object literal (`prev => ({{ ... }})`)."
                            ),
                        );
                    };
                    (param, obj)
                }
                other => {
                    return self.refuse_command_value(
                        other,
                        format!(
                            "`{callee_name}` requires an object literal (`{{ field: value }}`) or an updater returning one (`prev => ({{ ... }})`), so this handler runs as a script instead of as a native command."
                        ),
                    )
                }
            };

        let mut patch = EntityPatch::new();
        patch.set_kind(entity_patch::Kind::Merge);
        patch.set_entity_type(entity_type);
        Self::stamp_patch_entity_id(&mut patch, id_expr);

        let state_key = format!("entities.{entity_type}");
        for prop in &patch_obj.properties {
            let p = match prop {
                ObjectPropertyKind::ObjectProperty(p) => p,
                ObjectPropertyKind::SpreadProperty(spread) => {
                    return self.refuse_command_value_at(
                        spread.span,
                        format!(
                            "`{callee_name}` gets its fields from a spread, which `PatchEntities` cannot carry: each field must be named explicitly, so this handler runs as a script instead of as a native command."
                        ),
                    )
                }
            };
            if p.computed {
                return self.refuse_command_value_at(
                    p.key.span(),
                    format!(
                        "`{callee_name}` uses a computed property key, which `PatchEntities` cannot carry, so this handler runs as a script instead of as a native command."
                    ),
                );
            }
            let Some(key) = Self::object_property_key_name(&p.key) else {
                return self.refuse_command_value_at(
                    p.key.span(),
                    format!(
                        "`{callee_name}` uses a non-static property key, which `PatchEntities` cannot carry, so this handler runs as a script instead of as a native command."
                    ),
                );
            };
            if is_undefined_or_null(&p.value) {
                patch.remove_fields_mut().push(key);
            } else {
                let val_cel =
                    match self.try_to_proto_cel_updater(&p.value, param, &state_key) {
                        Ok(cel) => cel,
                        Err(LowerError::Unsupported { what, .. }) => {
                            return self.refuse_command_value(
                                &p.value,
                                format!(
                                    "The `{key}` field of `{callee_name}` contains {what}, which the clients cannot evaluate, so this handler runs as a script instead of as a native command."
                                ),
                            )
                        }
                        Err(LowerError::Budget) => return None,
                    };
                let mut ef = EntityField::new();
                ef.set_name(key);
                ef.set_value_expr(val_cel);
                patch.fields_mut().push(ef);
            }
        }

        if patch.fields().is_empty() && patch.remove_fields().is_empty() {
            return self.refuse_command_value_at(
                patch_obj.span,
                format!(
                    "`{callee_name}` was passed an empty patch object `{{}}`; pass at least one field to update or remove."
                ),
            );
        }

        if let Some(opts_arg) = call.arguments.get(1).and_then(|a| a.as_expression()) {
            self.apply_entity_patch_options(&mut patch, opts_arg, callee_name)?;
        }

        let mut params = PatchEntitiesParams::new();
        params.patches_mut().push(patch);
        Some(patch_entities_command(params))
    }

    /// Lowers `removeEntity({ rollbackId }?)` into a `COMMAND_TYPE_PATCH_ENTITIES`
    /// command with a single `KIND_DELETE` patch.
    fn lower_entity_remover_call(
        &mut self,
        call: &'a CallExpression<'a>,
        callee_name: &str,
        entity_type: &str,
        id_expr: &ProtoExpr,
    ) -> Option<Command> {
        if !self.opts.trusted {
            return self.refuse_command_value_at(
                call.span,
                format!(
                    "`{callee_name}` mutates the normalized entity store, which is only permitted on trusted routes."
                ),
            );
        }

        let mut patch = EntityPatch::new();
        patch.set_kind(entity_patch::Kind::Delete);
        patch.set_entity_type(entity_type);
        Self::stamp_patch_entity_id(&mut patch, id_expr);

        if let Some(opts_arg) = call.arguments.first().and_then(|a| a.as_expression()) {
            self.apply_entity_patch_options(&mut patch, opts_arg, callee_name)?;
        }

        let mut params = PatchEntitiesParams::new();
        params.patches_mut().push(patch);
        Some(patch_entities_command(params))
    }

    fn stamp_patch_entity_id(patch: &mut EntityPatch, id_expr: &ProtoExpr) {
        if id_expr.has_const_expr() {
            let s = id_expr.const_expr().string_value().to_str().unwrap_or("");
            if !s.is_empty() {
                patch.set_entity_id(s);
                return;
            }
        }
        patch.set_entity_id_expr(id_expr.clone());
    }

    fn apply_entity_patch_options(
        &mut self,
        patch: &mut EntityPatch,
        opts_arg: &'a Expression<'a>,
        callee_name: &str,
    ) -> Option<()> {
        self.with_options_object(opts_arg, "The entity patch options", |this, obj| {
            for prop in &obj.properties {
                let p = match prop {
                    ObjectPropertyKind::ObjectProperty(p) => p,
                    ObjectPropertyKind::SpreadProperty(spread) => {
                        return this.refuse_command_value_at(
                            spread.span,
                            format!(
                                "`{callee_name}` gets its options from a spread, which the native command cannot carry: each option must be named explicitly."
                            ),
                        )
                    }
                };
                let Some(key) = Self::object_property_key_name(&p.key) else {
                    return this.refuse_command_value_at(
                        p.key.span(),
                        format!(
                            "`{callee_name}` gets an option under a computed key, which the native command cannot carry."
                        ),
                    );
                };
                match key {
                    "rollbackId" | "rollback_id" => {
                        let rb = this.static_command_text_or_refuse(&p.value, "The rollback id")?;
                        patch.set_rollback_id(&rb);
                    }
                    _ => {
                        return this.refuse_unknown_command_option_at(
                            p.span,
                            &format!("an option of `{callee_name}`"),
                            key,
                            PATCH_ENTITY_OPTIONS_ACCEPTED,
                        )
                    }
                }
            }
            Some(())
        })
    }

    /// Whether `stmts` (outside nested functions) call any `useEntity` updater
    /// or remover, so earlier `const` locals are materialized into `_ae_local_*`
    /// scratch state keys before the patch mutates `entities.*`.
    pub(super) fn stmts_have_entity_mutation(&self, stmts: &[Statement<'a>]) -> bool {
        struct MutationFinder<'l, 'a> {
            lowerer: &'l Lowerer<'a>,
            found: bool,
        }
        impl<'a> Visit<'a> for MutationFinder<'_, 'a> {
            fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
                if let Expression::Identifier(ident) = call.callee.without_parentheses() {
                    if matches!(
                        self.lowerer.binding_named(ident.name.as_str()),
                        Some(Binding::EntityUpdater { .. } | Binding::EntityRemover { .. })
                    ) {
                        self.found = true;
                        return;
                    }
                }
                walk::walk_call_expression(self, call);
            }
            fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}
            fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
        }
        let mut finder = MutationFinder { lowerer: self, found: false };
        for stmt in stmts {
            finder.visit_statement(stmt);
            if finder.found {
                return true;
            }
        }
        false
    }

    /// Coalesces adjacent `COMMAND_TYPE_PATCH_ENTITIES` commands in `cmds` when
    /// the later command does not read any `entities.<type>` written by the
    /// earlier command, and emits a warning if any patch sets a `rollback_id`
    /// that no `ServerAction` in `cmds` consumes.
    pub(super) fn finish_entity_commands(&mut self, cmds: &mut Vec<Command>, handler_span: Span) {
        coalesce_adjacent_entity_patches(cmds);
        let mut patch_rollback_ids = Vec::new();
        let mut action_rollback_ids = HashSet::new();
        collect_rollback_ids(cmds, &mut patch_rollback_ids, &mut action_rollback_ids);
        for rb in patch_rollback_ids {
            if !action_rollback_ids.contains(&rb) {
                let diag = AetherDiagnostic::warning_code(
                    DiagnosticCode::UnsupportedCommandValue,
                    format!(
                        "Entity patch records `rollbackId: \"{rb}\"`, but no `serverAction` or `dispatchAction` in this handler references `{rb}`."
                    ),
                    self.walk.file_path.to_string_lossy().to_string(),
                )
                .with_explanation(
                    "A `rollbackId` on an optimistic entity patch captures a rollback snapshot in `RollbackStack` that is only committed or restored when a `ServerAction` with the same `rollbackId` completes.",
                )
                .with_span(self.resolve_source_span(
                    handler_span.start as usize,
                    handler_span.end.saturating_sub(handler_span.start) as usize,
                ));
                self.push_diagnostic_once(diag);
            }
        }
    }
}

fn coalesce_adjacent_entity_patches(cmds: &mut Vec<Command>) {
    if cmds.len() < 2 {
        return;
    }
    let mut out: Vec<Command> = Vec::with_capacity(cmds.len());
    for cmd in cmds.drain(..) {
        if cmd.r#type() == CommandType::PatchEntities {
            if let Some(prev) = out.last_mut() {
                if prev.r#type() == CommandType::PatchEntities
                    && can_coalesce_patch_commands(&prev.as_view(), &cmd.as_view())
                {
                    let mut prev_params = prev.patch_entities_params_mut();
                    for p in cmd.patch_entities_params().patches().iter() {
                        let mut owned = EntityPatch::new();
                        owned.copy_from(p);
                        prev_params.patches_mut().push(owned);
                    }
                    continue;
                }
            }
        }
        out.push(cmd);
    }
    *cmds = out;
}

fn can_coalesce_patch_commands(
    first: &layout_rust_proto::CommandView<'_>,
    second: &layout_rust_proto::CommandView<'_>,
) -> bool {
    let p1 = first.patch_entities_params();
    let p2 = second.patch_entities_params();
    if p1.patches().len() + p2.patches().len() > MAX_COALESCED_PATCHES {
        return false;
    }
    let mut written_keys = Vec::new();
    for patch1 in p1.patches().iter() {
        let et = patch1.entity_type().to_str().unwrap_or("");
        if et.is_empty() {
            continue;
        }
        if patch1.kind() == entity_patch::Kind::Delete {
            written_keys.push(format!("entities.{et}"));
        } else {
            for field in patch1.fields().iter() {
                let name = field.name().to_str().unwrap_or("");
                if !name.is_empty() {
                    written_keys.push(format!("entities.{et}.{name}"));
                }
            }
            for rem in patch1.remove_fields().iter() {
                let name = rem.to_str().unwrap_or("");
                if !name.is_empty() {
                    written_keys.push(format!("entities.{et}.{name}"));
                }
            }
            written_keys.push(format!("entities.{et}.version"));
        }
    }
    if written_keys.is_empty() {
        return true;
    }
    for patch2 in p2.patches().iter() {
        if patch2.has_entity_id_expr()
            && expr_overlaps_written(&patch2.entity_id_expr(), &written_keys)
        {
            return false;
        }
        for field2 in patch2.fields().iter() {
            if field2.has_value_expr() && expr_overlaps_written(&field2.value_expr(), &written_keys)
            {
                return false;
            }
        }
    }
    true
}

fn expr_overlaps_written(expr: &expr_rust_proto::ExprView<'_>, written_keys: &[String]) -> bool {
    let mut conflict = false;
    super::snapshot::collect_reads(expr, &mut Vec::new(), &mut |name| {
        if written_keys.iter().any(|w| super::snapshot::keys_overlap(name, w)) {
            conflict = true;
        }
    });
    conflict
}

fn collect_rollback_ids(
    cmds: &[Command],
    patch_ids: &mut Vec<String>,
    action_ids: &mut HashSet<String>,
) {
    for cmd in cmds {
        collect_rollback_ids_view(cmd.as_view(), patch_ids, action_ids);
    }
}

fn collect_rollback_ids_view(
    cmd: layout_rust_proto::CommandView<'_>,
    patch_ids: &mut Vec<String>,
    action_ids: &mut HashSet<String>,
) {
    match cmd.r#type() {
        CommandType::PatchEntities => {
            for p in cmd.patch_entities_params().patches().iter() {
                let rb = p.rollback_id().to_str().unwrap_or("");
                if !rb.is_empty() && !patch_ids.iter().any(|existing| existing == rb) {
                    patch_ids.push(rb.to_owned());
                }
            }
        }
        CommandType::ServerAction => {
            let sap = cmd.server_action_params();
            let rb = sap.rollback_id().to_str().unwrap_or("");
            if !rb.is_empty() {
                action_ids.insert(rb.to_owned());
            }
            for c in sap.on_success().iter() {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
            for c in sap.on_error().iter() {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
        }
        CommandType::Batch => {
            for c in cmd.batch_params().commands().iter() {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
        }
        CommandType::Parallel => {
            for c in cmd.parallel_command_params().commands().iter() {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
        }
        CommandType::Delayed => {
            let d = cmd.delayed_command_params();
            if d.has_command() {
                collect_rollback_ids_view(d.command(), patch_ids, action_ids);
            }
        }
        CommandType::Dialog => {
            let dp = cmd.dialog_params();
            for c in dp.on_confirm().iter() {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
            for c in dp.on_cancel().iter() {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
        }
        CommandType::Conditional => {
            let cp = cmd.conditional_params();
            for c in cp.then_commands().iter().chain(cp.else_commands().iter()) {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
        }
        CommandType::SetTimer => {
            for c in cmd.set_timer_params().commands().iter() {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
        }
        CommandType::ForEach => {
            for c in cmd.for_each_params().commands().iter() {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
        }
        CommandType::Let => {
            for c in cmd.let_params().commands().iter() {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
        }
        CommandType::Camera => {
            let cp = cmd.camera_params();
            for c in cp.on_success().iter().chain(cp.on_error().iter()) {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
        }
        CommandType::Auth => {
            let ap = cmd.auth_params();
            for c in ap.on_success().iter().chain(ap.on_error().iter()) {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
        }
        CommandType::Notifications => {
            let np = cmd.notifications_params();
            for c in np.on_success().iter().chain(np.on_error().iter()) {
                collect_rollback_ids_view(c, patch_ids, action_ids);
            }
        }
        _ => {}
    }
}
