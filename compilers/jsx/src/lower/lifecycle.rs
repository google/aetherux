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

//! Lifecycle scopes (`UIScreen.lifecycle_scopes`, STATE_SEMANTICS.md §11.1):
//! the mount and unmount of each component instance, decided by state.
//!
//! React mounts a component when its parent renders it and unmounts it when
//! the parent stops: a component under `{open && <Editor/>}` mounts each time
//! `open` turns true, starts from fresh state, runs its mount effects, and on
//! unmount runs their cleanups and drops its state. Aether inlines components
//! at compile time, so "rendered by its parent" is the conjunction of the
//! render conditions in force where the instance was inlined
//! ([`Walk::guard_stack`]) -- every enclosing `&&`, ternary branch, registry
//! entry, guarded `return`, closed `Dialog` / `Drawer`. That conjunction is
//! the scope's `guard`; clients mount and unmount scopes in the state
//! transaction that flips it, before the result renders, so nothing is ever
//! drawn with the previous mount's state.
//!
//! A scope is created only for an instance that has mount work: a mount
//! effect (`lower/mount.rs`), a dynamic state initializer computed on mount,
//! or -- when the instance renders under a condition -- state to initialize
//! on mount or reset on unmount (`lower/hooks.rs`, `record_state`). An
//! instance inside a repeater row has no scope: rows mount and unmount per
//! item, which a row scope (the next stage) will carry; until then a row's
//! mount effects keep the row node's own `onAppear` / `onDisappear` actions.

use super::*;

/// The scope a component instance is lowered under, from the moment its body
/// is entered until it is left. The [`ScopeBuilder`] is made on first use.
pub(super) struct ScopeFrame {
    id: String,
    depth: u32,
    guard: Option<ProtoExpr>,
    in_repeater: bool,
    scope: Option<usize>,
}

/// One `LifecycleScope` while the walk fills it.
pub(super) struct ScopeBuilder {
    id: String,
    depth: u32,
    guard: Option<ProtoExpr>,
    /// What runs on mount, in the order the body declared it: its state
    /// initializers (typed commands or scripts), then its mount effects
    /// (typed commands, then the module wrapper's call). One list, so an
    /// initializer that reads a state initialized before it -- by a
    /// command or by a script -- sees that state, as it does in React,
    /// whichever tier each one took.
    on_mount: Vec<ActionPayload>,
    /// Mount-effect teardowns, run first on unmount.
    pub(super) unmount_scripts: Vec<String>,
    /// The typed cleanups of typed mount effects (cancelling the timers they
    /// started), run with the teardowns, before the state resets.
    pub(super) unmount_effect_commands: Vec<Command>,
    /// Reactive effects (`useEffect(fn, [deps])`), in declaration order.
    pub(super) watchers: Vec<layout_rust_proto::LifecycleWatch>,
    /// State resets, run after them.
    pub(super) unmount_commands: Vec<Command>,
}

impl ScopeBuilder {
    /// Adds a state initializer command. Consecutive initializer commands
    /// share one action, as a body's initializers did before any of them
    /// could be a script; a body's effects are added after all of its
    /// initializers, so the action extended is always an initializer's.
    pub(super) fn push_mount_initializer(&mut self, cmd: Command) {
        match self.on_mount.last_mut() {
            Some(ActionPayload::Typed(cmds)) => cmds.push(cmd),
            _ => self.on_mount.push(ActionPayload::Typed(vec![cmd])),
        }
    }

    /// Adds a script to run on mount: a state initializer the typed tier
    /// cannot express, or the call of a body's mount-effect wrapper.
    pub(super) fn push_mount_script(&mut self, text: String) {
        self.on_mount.push(ActionPayload::Script(text));
    }

    /// Adds the typed commands of a body's mount effects, as their own
    /// action after its initializers.
    pub(super) fn push_mount_effect_commands(&mut self, cmds: Vec<Command>) {
        self.on_mount.push(ActionPayload::Typed(cmds));
    }
}

/// How the app's web build loads the runtime plugin that runs lifecycle
/// scopes (`web.plugins.hooks` in `aether_app_config.json`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LifecycleRuntime {
    /// Bundled and started with the page, or no app config to say
    /// otherwise: scopes mount before the first render.
    Eager,
    /// `"lazy"`: scopes mount once the chunk arrives, maybe after the first
    /// paint.
    Lazy,
    /// Absent or off: nothing runs scopes on the web.
    Absent,
}

impl<'a> Lowerer<'a> {
    /// Opens the scope frame of the component body about to be lowered: the
    /// screen's (`screen`, depth 0) or an inlined instance's, under the
    /// render conditions in force where it was inlined.
    pub(super) fn enter_scope_frame(&mut self) {
        let id = self.walk.instances.last().cloned().unwrap_or_else(|| "screen".to_owned());
        let guard = self
            .walk
            .guard_stack
            .iter()
            .cloned()
            .reduce(|acc, cond| crate::expr::lower::cel_and(acc, cond));
        let depth = u32::try_from(self.walk.scope_frames.len()).unwrap_or(u32::MAX);
        let in_repeater = self.walk.in_repeater > 0;
        self.walk.scope_frames.push(ScopeFrame { id, depth, guard, in_repeater, scope: None });
    }

    pub(super) fn exit_scope_frame(&mut self) {
        self.walk.scope_frames.pop();
    }

    /// The scope of the component instance being lowered, made on first use.
    /// `None` inside a repeater row (see the module doc) and outside any
    /// component body.
    pub(super) fn current_scope(&mut self) -> Option<&mut ScopeBuilder> {
        let frame = self.walk.scope_frames.last_mut()?;
        if frame.in_repeater {
            return None;
        }
        let index = match frame.scope {
            Some(index) => index,
            None => {
                let index = self.helpers.lifecycle_scopes.len();
                self.helpers.lifecycle_scopes.push(ScopeBuilder {
                    id: frame.id.clone(),
                    depth: frame.depth,
                    guard: frame.guard.clone(),
                    on_mount: Vec::new(),
                    unmount_scripts: Vec::new(),
                    unmount_effect_commands: Vec::new(),
                    watchers: Vec::new(),
                    unmount_commands: Vec::new(),
                });
                frame.scope = Some(index);
                index
            }
        };
        self.helpers.lifecycle_scopes.get_mut(index)
    }

    /// The id of the scope of the component instance being lowered, `None`
    /// where [`Self::current_scope`] would give none.
    pub(super) fn current_scope_id(&self) -> Option<String> {
        self.walk
            .scope_frames
            .last()
            .filter(|frame| !frame.in_repeater)
            .map(|frame| frame.id.clone())
    }

    /// Whether the component instance being lowered can have a scope
    /// ([`Self::current_scope`] would give one), without making it.
    pub(super) fn in_scoped_frame(&self) -> bool {
        self.walk.scope_frames.last().is_some_and(|frame| !frame.in_repeater)
    }

    /// Whether the component instance being lowered renders only under a
    /// condition, outside any repeater row: it mounts and unmounts while the
    /// screen stays, so its state starts fresh on each mount.
    pub(super) fn in_guarded_instance(&self) -> bool {
        self.walk
            .scope_frames
            .last()
            .is_some_and(|frame| !frame.in_repeater && frame.guard.is_some())
    }

    /// Writes the scopes the walk made into `UIScreen.lifecycle_scopes`, in
    /// the order they were made, and -- only when there are any -- checks
    /// that the app bundles the web runtime that runs them.
    pub(super) fn write_lifecycle_scopes(&mut self) {
        if !self.helpers.lifecycle_scopes.is_empty() {
            self.check_lifecycle_runtime_bundled();
        }
        for builder in std::mem::take(&mut self.helpers.lifecycle_scopes) {
            let mut scope = layout_rust_proto::LifecycleScope::new();
            scope.set_id(&builder.id);
            scope.set_depth(builder.depth);
            if let Some(guard) = builder.guard {
                scope.set_guard(guard);
            }
            let typed = |trigger: &'static str, cmds: Vec<Command>| {
                Self::lowered_action_proto(&LoweredAction {
                    trigger,
                    debounce_ms: None,
                    throttle_ms: None,
                    payload: ActionPayload::Typed(cmds),
                })
            };
            let script = |trigger: &'static str, text: String| {
                Self::lowered_action_proto(&LoweredAction {
                    trigger,
                    debounce_ms: None,
                    throttle_ms: None,
                    payload: ActionPayload::Script(text),
                })
            };
            for payload in builder.on_mount {
                let action = match payload {
                    ActionPayload::Script(text) => script(TRIGGER_MOUNT, text),
                    ActionPayload::Typed(cmds) | ActionPayload::TypedWithWebScript(cmds, _) => {
                        typed(TRIGGER_MOUNT, cmds)
                    }
                };
                scope.on_mount_mut().push(action);
            }
            for text in builder.unmount_scripts {
                scope.on_unmount_mut().push(script(TRIGGER_UNMOUNT, text));
            }
            if !builder.unmount_effect_commands.is_empty() {
                scope
                    .on_unmount_mut()
                    .push(typed(TRIGGER_UNMOUNT, builder.unmount_effect_commands));
            }
            scope.watchers_mut().extend(builder.watchers);
            if !builder.unmount_commands.is_empty() {
                scope.on_unmount_mut().push(typed(TRIGGER_UNMOUNT, builder.unmount_commands));
            }
            self.screen.lifecycle_scopes_mut().push(scope);
        }
    }
}

impl<'a> Lowerer<'a> {
    /// How the app's web build loads lifecycle scopes ([`LifecycleRuntime`]),
    /// from the process-wide parsed config ([`Self::app_config`]). With no
    /// config found, [`LifecycleRuntime::Eager`]: nothing says otherwise, and
    /// [`Self::check_lifecycle_runtime_bundled`] says nothing either.
    pub(super) fn lifecycle_runtime(&self) -> (LifecycleRuntime, Option<String>) {
        let Some((path, config)) = self.app_config() else {
            return (LifecycleRuntime::Eager, None);
        };
        let hooks =
            config.get("web").and_then(|web| web.get("plugins")).and_then(|p| p.get("hooks"));
        let load = match hooks {
            Some(serde_json::Value::Bool(true)) => return (LifecycleRuntime::Eager, Some(path)),
            Some(serde_json::Value::Object(o)) => o.get("load").cloned(),
            other => other.cloned(),
        };
        let runtime = match load {
            Some(serde_json::Value::Bool(true)) => LifecycleRuntime::Eager,
            Some(serde_json::Value::String(s)) if s == "lazy" => LifecycleRuntime::Lazy,
            _ => LifecycleRuntime::Absent,
        };
        (runtime, Some(path))
    }

    /// AE2113 (warning) when `web.plugins.hooks` in the app's
    /// `aether_app_config.json` does not bundle the plugin that runs
    /// lifecycle scopes on the web (`client/web/runtime/src/plugins/hooks.ts`):
    /// absent or off, nothing runs them; `"lazy"`, they mount only once the
    /// chunk arrives. With no config found, says nothing.
    fn check_lifecycle_runtime_bundled(&mut self) {
        let (runtime, path) = self.lifecycle_runtime();
        let Some(path) = path else {
            return;
        };
        let message = match runtime {
            LifecycleRuntime::Eager => return,
            LifecycleRuntime::Lazy => format!("`web.plugins.hooks` is `\"lazy\"` in {path}, so this screen's component lifecycles (mount effects, and the per-mount state of components rendered under a condition) start only once that chunk arrives, which may be after the first paint."),
            LifecycleRuntime::Absent => format!("`web.plugins.hooks` is not enabled in {path}, so nothing runs this screen's component lifecycles on the web: mount effects never run, and components rendered under a condition keep their state across mounts."),
        };
        let diag = AetherDiagnostic::warning_code(
            DiagnosticCode::LifecycleRuntimeNotBundled,
            message,
            self.walk.file_path.to_string_lossy().to_string(),
        )
        .with_explanation(
            "Component lifecycles (`UIScreen.lifecycle_scopes`, STATE_SEMANTICS.md §11.1) are run on the web by the `hooks` runtime plugin, which mounts and unmounts each scope inside the state transaction that changes its guard.",
        )
        .with_suggested_fix("Set `\"hooks\": true` under `web.plugins` in `aether_app_config.json`.");
        self.sink.push(diag);
    }
}

/// The trigger names a scope's actions carry, for logs and tooling; clients
/// run them by their place in the scope, not by name.
const TRIGGER_MOUNT: &str = "onMount";
const TRIGGER_UNMOUNT: &str = "onUnmount";
