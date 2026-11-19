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

//! Lifecycle scopes (`UIScreen.lifecycle_scopes`, STATE_SEMANTICS.md §11.1): the bookkeeping
//! every native client shares.
//!
//! A scope is mounted while its guard is truthy. This module owns everything about that which
//! does not need the platform: the scope table of the screen a viewport shows (installed by
//! `upb_parser::apply_serialized_layout`, and restored with a cached template archetype), which
//! scopes are live, guard evaluation (an absent guard holds, a guard that fails to evaluate does
//! not, as on the web), and the order of one pass: unmounts deepest first, then mounts shallowest
//! first, each depth in declaration order. [`plan_pass`] is the reference and
//! [`LIFECYCLE_VECTORS`] pins it; the Kotlin and Swift tests replay the same table through the
//! real pass API.
//!
//! The actions themselves stay with the platforms, whose `ActionDispatcher` runs typed commands
//! and whose script thread runs Boa: [`AetherHostState::lifecycle_pass`] returns the transitions
//! one pass made and the actions each runs, in order, in the cursor format of
//! `cursor_codec.rs`. A client runs them synchronously, reruns derivation, and calls the pass
//! again until it returns nothing (at most [`MAX_PASSES`] times), all before it renders the
//! transaction's result. [`AetherHostState::lifecycle_leave`] is the screen leaving: the live
//! scopes' teardowns (the script actions of `on_unmount`), deepest first.
//!
//! A scope's reactive effects (`LifecycleScope.watchers`, `useEffect(fn, [deps])`) ride on the
//! same passes: a mounting scope runs each watcher's commands after its `on_mount`, an unmounting
//! one each watcher's cleanup before its `on_unmount`, and a scope that stays mounted re-runs a
//! watcher (cleanup, then commands) when the value of one of its `deps` changed (deep equality)
//! since it last ran. The deps are evaluated when the pass is planned, so a watcher's first run
//! records the values from before the scope's own `on_mount` actions ran; if those actions change
//! them, the next pass re-runs it, as React re-runs an effect whose dependencies the mounting
//! render's effects changed.
//!
//! Wire format of both buffers, empty when there is nothing to run:
//!
//! ```text
//! i32 count
//! count x { str scope_id, i32 kind, i32 n, n x write_action }
//! ```
//!
//! `kind` is a [`LifecycleKind`]. A watcher's steps name it as `<scope id>#<watcher id>` and
//! carry one action holding its commands.

use crate::ast_evaluator::AstEvaluator;
use crate::cursor_codec::{write_action, write_i32, write_str};
use crate::{layout_proto, AetherHostState, LockRecover, ProtoExpr, StateStore};
use protobuf::AsView as _;
use std::sync::Arc;

/// Passes one transaction may take before a client stops and logs that the scopes did not
/// settle (STATE_SEMANTICS.md §11.1). The web runtime uses the same bound.
pub const MAX_PASSES: usize = 8;

/// What a pass did to one scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecycleKind {
    /// The guard turned false: `on_unmount` runs.
    Unmount = 0,
    /// The guard turned true: `on_mount` runs.
    Mount = 1,
    /// A watcher's `on_cleanup`: before it re-runs, or as its scope unmounts.
    WatchCleanup = 2,
    /// A watcher's `commands`: as its scope mounts, or when one of its deps changed.
    WatchRun = 3,
}

/// One `LifecycleWatch` of a scope, its command lists as the actions a client dispatches.
#[derive(Clone)]
pub struct WatchSpec {
    /// `LifecycleWatch.id`.
    pub id: String,
    /// `LifecycleWatch.deps`.
    pub deps: Vec<ProtoExpr>,
    /// `LifecycleWatch.commands`, as one action.
    pub run: layout_proto::Action,
    /// `LifecycleWatch.on_cleanup`, as one action; `None` when empty.
    pub cleanup: Option<layout_proto::Action>,
}

impl WatchSpec {
    fn from_proto(watch: layout_proto::LifecycleWatchView<'_>) -> Self {
        let action =
            |trigger: &str, commands: protobuf::RepeatedView<'_, layout_proto::Command>| {
                let mut action = layout_proto::Action::new();
                action.set_trigger(trigger);
                for cmd in commands.iter() {
                    action.commands_mut().push(cmd.to_owned());
                }
                action
            };
        Self {
            id: watch.id().to_str().unwrap_or_default().to_string(),
            deps: watch.deps().iter().map(|d| d.to_owned()).collect(),
            run: action("onWatch", watch.commands()),
            cleanup: (!watch.on_cleanup().is_empty())
                .then(|| action("onWatchCleanup", watch.on_cleanup())),
        }
    }
}

/// One `LifecycleScope` of a screen, owned so it can outlive the parsed screen (and ride on a
/// cached template archetype).
#[derive(Clone)]
pub struct LifecycleScopeSpec {
    /// `LifecycleScope.id`: the component instance path, or `screen`.
    pub id: String,
    /// `LifecycleScope.depth`: 0 for the screen's own component.
    pub depth: u32,
    /// `LifecycleScope.guard`; `None` holds whenever the screen is shown.
    pub guard: Option<ProtoExpr>,
    /// `LifecycleScope.on_mount`, in order.
    pub on_mount: Vec<layout_proto::Action>,
    /// `LifecycleScope.on_unmount`, in order.
    pub on_unmount: Vec<layout_proto::Action>,
    /// `LifecycleScope.watchers`, in order.
    pub watchers: Vec<WatchSpec>,
}

impl LifecycleScopeSpec {
    /// Copies one scope out of a parsed screen.
    pub fn from_proto(scope: layout_proto::LifecycleScopeView<'_>) -> Self {
        Self {
            id: scope.id().to_str().unwrap_or_default().to_string(),
            depth: scope.depth(),
            guard: scope.has_guard().then(|| scope.guard().to_owned()),
            on_mount: scope.on_mount().iter().map(|a| a.to_owned()).collect(),
            on_unmount: scope.on_unmount().iter().map(|a| a.to_owned()).collect(),
            watchers: scope.watchers().iter().map(WatchSpec::from_proto).collect(),
        }
    }

    /// The actions of `on_unmount` that run when the screen leaves: those without commands (the
    /// teardown scripts). The commands reset state in a store that is being replaced.
    pub fn teardowns(&self) -> impl Iterator<Item = &layout_proto::Action> {
        self.on_unmount.iter().filter(|a| is_teardown(a.as_view()))
    }
}

/// Whether an `on_unmount` action is a teardown: a script with no typed commands.
fn is_teardown(action: layout_proto::ActionView<'_>) -> bool {
    action.commands().is_empty()
        && !action.has_commands_ref()
        && !action.script_payload().to_str().unwrap_or_default().trim().is_empty()
}

/// Copies a screen's scope table.
pub fn specs_from_scopes<'a>(
    scopes: impl IntoIterator<Item = layout_proto::LifecycleScopeView<'a>>,
) -> Arc<Vec<LifecycleScopeSpec>> {
    Arc::new(scopes.into_iter().map(LifecycleScopeSpec::from_proto).collect())
}

/// One pass over a screen's scopes: `depths[i]` and `holds[i]` (whether scope `i`'s guard is
/// truthy now) in declaration order, and `live[i]` whether it is mounted, which the pass updates.
///
/// Returns the transitions in the order their actions run: every scope whose guard turned false
/// (deepest first), then every scope whose guard turned true (shallowest first), each depth in
/// declaration order. Empty when no guard moved.
pub fn plan_pass(depths: &[u32], holds: &[bool], live: &mut [bool]) -> Vec<(usize, LifecycleKind)> {
    let n = depths.len().min(holds.len()).min(live.len());
    let mut unmount: Vec<usize> = (0..n).filter(|&i| live[i] && !holds[i]).collect();
    let mut mount: Vec<usize> = (0..n).filter(|&i| !live[i] && holds[i]).collect();
    // Stable sorts, so one depth keeps declaration order.
    unmount.sort_by(|a, b| depths[*b].cmp(&depths[*a]));
    mount.sort_by_key(|&i| depths[i]);
    let mut out = Vec::with_capacity(unmount.len() + mount.len());
    for i in unmount {
        live[i] = false;
        out.push((i, LifecycleKind::Unmount));
    }
    for i in mount {
        live[i] = true;
        out.push((i, LifecycleKind::Mount));
    }
    out
}

/// The live scopes for a screen that leaves, deepest first (declaration order within a depth).
pub fn plan_leave(depths: &[u32], live: &[bool]) -> Vec<usize> {
    let mut out: Vec<usize> = (0..depths.len().min(live.len())).filter(|&i| live[i]).collect();
    out.sort_by(|a, b| depths[*b].cmp(&depths[*a]));
    out
}

/// Whether a scope's guard holds: absent holds, a guard that fails to evaluate does not.
fn guard_holds(evaluator: &mut AstEvaluator, spec: &LifecycleScopeSpec) -> bool {
    let Some(guard) = spec.guard.as_ref() else {
        return true;
    };
    match evaluator.evaluate(guard) {
        Ok(value) => value.is_truthy(),
        Err(err) => {
            aether_warn!("[Aether Lifecycle] guard of scope '{}' failed: {}", spec.id, err);
            false
        }
    }
}

/// The values of a watcher's deps when it last ran.
type DepValues = Vec<serde_json::Value>;

/// Evaluates a watcher's deps; one that fails to evaluate counts as `null`.
fn dep_values(evaluator: &mut AstEvaluator, watch: &WatchSpec) -> DepValues {
    watch
        .deps
        .iter()
        .map(|d| {
            evaluator.evaluate(d).map(|v| v.to_json_value()).unwrap_or(serde_json::Value::Null)
        })
        .collect()
}

/// One step of a pass: a scope's transition, or one of its watchers' runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecycleStep {
    Scope(usize, LifecycleKind),
    Watch(usize, usize, LifecycleKind),
}

/// The scopes of the screen a viewport shows, which of them are mounted, and the deps each live
/// scope's watchers last ran with.
#[derive(Default)]
pub struct LifecycleState {
    specs: Arc<Vec<LifecycleScopeSpec>>,
    live: Vec<bool>,
    ran_with: Vec<Vec<Option<DepValues>>>,
}

impl LifecycleState {
    /// Takes a new screen's scopes, none of them mounted.
    pub fn install(&mut self, specs: Arc<Vec<LifecycleScopeSpec>>) {
        self.live = vec![false; specs.len()];
        self.ran_with = specs.iter().map(|s| vec![None; s.watchers.len()]).collect();
        self.specs = specs;
    }

    /// Whether the screen has any scope.
    pub fn has_scopes(&self) -> bool {
        !self.specs.is_empty()
    }

    /// Evaluates every guard against `store`, runs one [`plan_pass`], and adds the watcher steps
    /// (see the module docs): an unmounting scope's cleanups before it, a mounting scope's runs
    /// after it, then the re-runs of the scopes that stayed mounted, in declaration order.
    pub fn pass(&mut self, store: &Arc<StateStore>) -> Vec<LifecycleStep> {
        if self.specs.is_empty() {
            return Vec::new();
        }
        let specs = Arc::clone(&self.specs);
        let mut evaluator = AstEvaluator::new(Arc::clone(store));
        let holds: Vec<bool> = specs.iter().map(|s| guard_holds(&mut evaluator, s)).collect();
        let depths: Vec<u32> = specs.iter().map(|s| s.depth).collect();
        let was_live = self.live.clone();
        let transitions = plan_pass(&depths, &holds, &mut self.live);
        let mut steps = Vec::new();
        for &(i, kind) in &transitions {
            match kind {
                LifecycleKind::Unmount => {
                    for (w, watch) in specs[i].watchers.iter().enumerate() {
                        let ran = self.ran_with[i][w].take().is_some();
                        if ran && watch.cleanup.is_some() {
                            steps.push(LifecycleStep::Watch(i, w, LifecycleKind::WatchCleanup));
                        }
                    }
                    steps.push(LifecycleStep::Scope(i, kind));
                }
                _ => {
                    steps.push(LifecycleStep::Scope(i, kind));
                    for (w, watch) in specs[i].watchers.iter().enumerate() {
                        self.ran_with[i][w] = Some(dep_values(&mut evaluator, watch));
                        steps.push(LifecycleStep::Watch(i, w, LifecycleKind::WatchRun));
                    }
                }
            }
        }
        for (i, spec) in specs.iter().enumerate() {
            if !(was_live.get(i).copied().unwrap_or(false) && self.live[i]) {
                continue;
            }
            for (w, watch) in spec.watchers.iter().enumerate() {
                let now = dep_values(&mut evaluator, watch);
                if self.ran_with[i][w].as_ref() == Some(&now) {
                    continue;
                }
                if self.ran_with[i][w].is_some() && watch.cleanup.is_some() {
                    steps.push(LifecycleStep::Watch(i, w, LifecycleKind::WatchCleanup));
                }
                self.ran_with[i][w] = Some(now);
                steps.push(LifecycleStep::Watch(i, w, LifecycleKind::WatchRun));
            }
        }
        steps
    }

    /// Ends the screen: the live scopes, deepest first, all of them unmounted after. Watchers'
    /// cleanups are typed commands, which a leaving screen does not run (its store is replaced).
    pub fn leave(&mut self) -> Vec<usize> {
        let depths: Vec<u32> = self.specs.iter().map(|s| s.depth).collect();
        let out = plan_leave(&depths, &self.live);
        self.live.iter_mut().for_each(|l| *l = false);
        self.ran_with.iter_mut().flatten().for_each(|r| *r = None);
        out
    }

    /// Ids of the live scopes, in declaration order.
    pub fn live_ids(&self) -> Vec<String> {
        self.specs
            .iter()
            .zip(&self.live)
            .filter(|(_, live)| **live)
            .map(|(s, _)| s.id.clone())
            .collect()
    }

    /// Encodes a pass's transitions with their actions (see the module docs).
    fn encode_pass(&self, steps: &[LifecycleStep]) -> Vec<u8> {
        if steps.is_empty() {
            return Vec::new();
        }
        let mut buf = Vec::new();
        write_count(&mut buf, steps.len());
        for &step in steps {
            match step {
                LifecycleStep::Scope(i, kind) => {
                    let spec = &self.specs[i];
                    let actions = match kind {
                        LifecycleKind::Unmount => &spec.on_unmount,
                        _ => &spec.on_mount,
                    };
                    write_str(&mut buf, spec.id.as_bytes());
                    write_i32(&mut buf, kind as i32);
                    write_count(&mut buf, actions.len());
                    for action in actions {
                        write_action(&mut buf, action.as_view());
                    }
                }
                LifecycleStep::Watch(i, w, kind) => {
                    let spec = &self.specs[i];
                    let watch = &spec.watchers[w];
                    let action = match kind {
                        LifecycleKind::WatchCleanup => watch.cleanup.as_ref(),
                        _ => Some(&watch.run),
                    };
                    write_str(&mut buf, format!("{}#{}", spec.id, watch.id).as_bytes());
                    write_i32(&mut buf, kind as i32);
                    write_count(&mut buf, usize::from(action.is_some()));
                    if let Some(action) = action {
                        write_action(&mut buf, action.as_view());
                    }
                }
            }
        }
        buf
    }

    /// A pass's steps with their actions, owned: what [`Self::encode_pass`] writes, for a host
    /// that runs the actions in process instead of decoding the cursor buffer.
    fn step_actions(&self, steps: &[LifecycleStep]) -> Vec<LifecycleStepActions> {
        steps
            .iter()
            .map(|&step| match step {
                LifecycleStep::Scope(i, kind) => {
                    let spec = &self.specs[i];
                    let actions = match kind {
                        LifecycleKind::Unmount => &spec.on_unmount,
                        _ => &spec.on_mount,
                    };
                    LifecycleStepActions { id: spec.id.clone(), kind, actions: actions.clone() }
                }
                LifecycleStep::Watch(i, w, kind) => {
                    let spec = &self.specs[i];
                    let watch = &spec.watchers[w];
                    let action = match kind {
                        LifecycleKind::WatchCleanup => watch.cleanup.clone(),
                        _ => Some(watch.run.clone()),
                    };
                    LifecycleStepActions {
                        id: format!("{}#{}", spec.id, watch.id),
                        kind,
                        actions: action.into_iter().collect(),
                    }
                }
            })
            .collect()
    }

    /// Encodes the teardowns of the scopes a leave ended; a scope without any is left out.
    fn encode_leave(&self, scopes: &[usize]) -> Vec<u8> {
        let with_teardowns: Vec<(usize, Vec<&layout_proto::Action>)> = scopes
            .iter()
            .map(|&i| (i, self.specs[i].teardowns().collect::<Vec<_>>()))
            .filter(|(_, t)| !t.is_empty())
            .collect();
        if with_teardowns.is_empty() {
            return Vec::new();
        }
        let mut buf = Vec::new();
        write_count(&mut buf, with_teardowns.len());
        for (i, teardowns) in with_teardowns {
            write_str(&mut buf, self.specs[i].id.as_bytes());
            write_i32(&mut buf, LifecycleKind::Unmount as i32);
            write_count(&mut buf, teardowns.len());
            for action in teardowns {
                write_action(&mut buf, action.as_view());
            }
        }
        buf
    }
}

fn write_count(buf: &mut Vec<u8>, n: usize) {
    write_i32(buf, i32::try_from(n).unwrap_or(i32::MAX));
}

/// One step of a lifecycle pass with its actions, for in-process hosts (see
/// [`AetherHostState::lifecycle_pass_actions`]).
#[derive(Clone)]
pub struct LifecycleStepActions {
    /// The scope id, or `<scope id>#<watcher id>` for a watcher's step.
    pub id: String,
    pub kind: LifecycleKind,
    /// The actions to run, in order.
    pub actions: Vec<layout_proto::Action>,
}

impl AetherHostState {
    /// Installs the scope table of the screen this viewport now shows, none of it mounted.
    pub(crate) fn install_lifecycle_scopes(&self, specs: Arc<Vec<LifecycleScopeSpec>>) {
        self.lifecycle.lock_recover().install(specs);
    }

    /// [`Self::lifecycle_pass`] for a host that runs the actions in process (the headless
    /// renderer): the same pass, with each step's actions owned rather than cursor-encoded. Empty
    /// when the scopes settled.
    pub fn lifecycle_pass_actions(&self, store: Arc<StateStore>) -> Vec<LifecycleStepActions> {
        let mut state = self.lifecycle.lock_recover();
        let steps = state.pass(&store);
        state.step_actions(&steps)
    }

    /// Ids of the mounted scopes, in declaration order (tests and diagnostics).
    pub fn lifecycle_live_scope_ids(&self) -> Vec<String> {
        self.lifecycle.lock_recover().live_ids()
    }
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl AetherHostState {
    /// Whether the screen this viewport shows has lifecycle scopes; a client skips the passes of
    /// a screen without any.
    pub fn lifecycle_has_scopes(&self) -> bool {
        self.lifecycle.lock_recover().has_scopes()
    }

    /// Runs one pass of this screen's lifecycle scopes against `store` (STATE_SEMANTICS.md
    /// §11.1) and returns the transitions it made, with the actions each runs, in the order they
    /// run (see the module docs for the format). Empty when no guard moved: the scopes settled.
    ///
    /// The scopes count as mounted or unmounted once this returns; the caller runs the actions
    /// synchronously, reruns derivation, and calls again, at most [`MAX_PASSES`] times.
    pub fn lifecycle_pass(&self, store: std::sync::Arc<StateStore>) -> Vec<u8> {
        let mut state = self.lifecycle.lock_recover();
        let steps = state.pass(&store);
        state.encode_pass(&steps)
    }

    /// The screen is leaving: returns the teardowns (script actions of `on_unmount`) of the live
    /// scopes, deepest first, in the format of [`Self::lifecycle_pass`], and marks every scope
    /// unmounted. Empty when nothing is live or no live scope has a teardown.
    pub fn lifecycle_leave(&self) -> Vec<u8> {
        let mut state = self.lifecycle.lock_recover();
        let scopes = state.leave();
        state.encode_leave(&scopes)
    }
}

/// A guard in [`LIFECYCLE_VECTORS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorGuard {
    /// No guard: always mounted while the screen is shown.
    Always,
    /// Holds while the state key is truthy (an `ident` expression naming it).
    Key(&'static str),
    /// A guard that fails to evaluate (a call to [`VECTOR_ERROR_FUNCTION`]): never holds.
    Error,
}

/// The function an [`VectorGuard::Error`] guard calls; no evaluator knows it.
pub const VECTOR_ERROR_FUNCTION: &str = "__ae_lifecycle_vector_error";

/// One shared lifecycle vector: a screen's scopes and the passes run over it.
#[derive(Clone, Copy, Debug)]
pub struct LifecycleVector {
    pub name: &'static str,
    /// `(id, depth, guard)` in declaration order.
    pub scopes: &'static [(&'static str, u32, VectorGuard)],
    /// Per pass: the keys that are truthy (every other key the guards read is falsy), and the
    /// transitions the pass makes, in order.
    pub steps: &'static [(&'static [&'static str], &'static [(LifecycleKind, &'static str)])],
}

/// Shared vectors for [`plan_pass`]. Each vector starts from a freshly applied screen (nothing
/// mounted). The Kotlin (`LifecycleScopesTest`) and Swift (`LifecycleScopesTest`) tests replay
/// this table through the real pass API.
pub const LIFECYCLE_VECTORS: &[LifecycleVector] = {
    use LifecycleKind::{Mount as M, Unmount as U};
    use VectorGuard::{Always, Error, Key};
    &[
        LifecycleVector {
            name: "load mounts shallowest first; an absent guard is always mounted",
            scopes: &[("leaf", 2, Key("open")), ("screen", 0, Always), ("mid", 1, Key("open"))],
            steps: &[(&["open"], &[(M, "screen"), (M, "mid"), (M, "leaf")])],
        },
        LifecycleVector {
            name: "unmounts run deepest first and before mounts",
            scopes: &[
                ("screen", 0, Always),
                ("tab_a", 1, Key("a")),
                ("tab_a_row", 2, Key("a")),
                ("tab_b", 1, Key("b")),
            ],
            steps: &[
                (&["a"], &[(M, "screen"), (M, "tab_a"), (M, "tab_a_row")]),
                (&["b"], &[(U, "tab_a_row"), (U, "tab_a"), (M, "tab_b")]),
                (&[], &[(U, "tab_b")]),
            ],
        },
        LifecycleVector {
            name: "a guard that fails to evaluate is false",
            scopes: &[("screen", 0, Always), ("broken", 1, Error)],
            steps: &[(&[], &[(M, "screen")]), (&["x"], &[])],
        },
        LifecycleVector {
            name: "a pass that changes nothing returns nothing",
            scopes: &[("panel", 0, Key("shown"))],
            steps: &[
                (&[], &[]),
                (&["shown"], &[(M, "panel")]),
                (&["shown"], &[]),
                (&[], &[(U, "panel")]),
                (&[], &[]),
            ],
        },
        LifecycleVector {
            name: "one depth keeps declaration order",
            scopes: &[("first", 1, Key("k")), ("second", 1, Key("k"))],
            steps: &[
                (&["k"], &[(M, "first"), (M, "second")]),
                (&[], &[(U, "first"), (U, "second")]),
            ],
        },
    ]
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Replays every vector through the pure planner.
    #[test]
    fn lifecycle_vectors() {
        for v in LIFECYCLE_VECTORS {
            let depths: Vec<u32> = v.scopes.iter().map(|s| s.1).collect();
            let mut live = vec![false; v.scopes.len()];
            for (step, (truthy, want)) in v.steps.iter().enumerate() {
                let holds: Vec<bool> = v
                    .scopes
                    .iter()
                    .map(|(_, _, g)| match g {
                        VectorGuard::Always => true,
                        VectorGuard::Key(k) => truthy.contains(k),
                        VectorGuard::Error => false,
                    })
                    .collect();
                let got: Vec<(LifecycleKind, &str)> = plan_pass(&depths, &holds, &mut live)
                    .into_iter()
                    .map(|(i, kind)| (kind, v.scopes[i].0))
                    .collect();
                assert_eq!(got, want.to_vec(), "vector '{}' step {step}", v.name);
            }
        }
    }

    #[test]
    fn leave_returns_live_scopes_deepest_first() {
        assert_eq!(plan_leave(&[0, 2, 1, 2], &[true, true, false, true]), vec![1, 3, 0]);
        assert!(plan_leave(&[0, 1], &[false, false]).is_empty());
    }

    /// The parts of the pass buffer the tests read: `(scope_id, kind, [label])`, where an
    /// action's label is its script payload, or its trigger when it has none (the typed fixture
    /// actions name themselves there).
    fn decode(bytes: &[u8]) -> Vec<(String, i32, Vec<String>)> {
        fn i32_at(b: &[u8], pos: &mut usize) -> i32 {
            let v = i32::from_le_bytes([b[*pos], b[*pos + 1], b[*pos + 2], b[*pos + 3]]);
            *pos += 4;
            v
        }
        fn str_at(b: &[u8], pos: &mut usize) -> String {
            let n = i32_at(b, pos) as usize;
            let s = String::from_utf8_lossy(&b[*pos..*pos + n]).into_owned();
            *pos += n;
            s
        }
        if bytes.is_empty() {
            return Vec::new();
        }
        // The rest of an action is skipped by its encoded length, which each fixture action
        // registered under its leading trigger and payload strings.
        let mut pos = 0;
        let mut out = Vec::new();
        let count = i32_at(bytes, &mut pos);
        for _ in 0..count {
            let id = str_at(bytes, &mut pos);
            let kind = i32_at(bytes, &mut pos);
            let n = i32_at(bytes, &mut pos);
            out.push((id, kind, Vec::new()));
            for _ in 0..n {
                let start = pos;
                let trigger = str_at(bytes, &mut pos);
                let payload = str_at(bytes, &mut pos);
                let label = if payload.is_empty() { trigger } else { payload };
                out.last_mut().expect("pushed above").2.push(label);
                let len =
                    ACTION_LENGTHS.with(|m| m.borrow().get(&bytes[start..pos].to_vec()).copied());
                pos = start + len.expect("action encoded by the test fixture");
            }
        }
        assert_eq!(pos, bytes.len(), "the buffer is consumed exactly");
        out
    }

    thread_local! {
        /// Encoded length of each fixture action, keyed by its encoded trigger and payload.
        static ACTION_LENGTHS: std::cell::RefCell<std::collections::HashMap<Vec<u8>, usize>> =
            Default::default();
    }

    /// A script action whose payload names it, registered for [`decode`].
    fn script(payload: &str) -> layout_proto::Action {
        let mut a = layout_proto::Action::new();
        a.set_script_payload(payload);
        remember_length(&a);
        a
    }

    /// A typed `SET_STATE key = value` action labelled `set:<key>`, registered for [`decode`].
    fn set_state(key: &str, value: &str) -> layout_proto::Action {
        let mut a = layout_proto::Action::new();
        a.set_trigger(format!("set:{key}"));
        let mut cmd = layout_proto::Command::new();
        cmd.set_type(layout_proto::CommandType::SetState);
        cmd.set_state_params_mut().set_key(key);
        cmd.set_state_params_mut().value_mut().set_string_value(value);
        a.commands_mut().push(cmd);
        remember_length(&a);
        a
    }

    fn remember_length(a: &layout_proto::Action) {
        let mut full = Vec::new();
        write_action(&mut full, a.as_view());
        let mut head = Vec::new();
        write_str(&mut head, a.trigger().as_bytes());
        write_str(&mut head, a.script_payload().as_bytes());
        ACTION_LENGTHS.with(|m| m.borrow_mut().insert(head, full.len()));
    }

    fn guard(g: VectorGuard) -> Option<ProtoExpr> {
        match g {
            VectorGuard::Always => None,
            VectorGuard::Key(k) => {
                let mut e = ProtoExpr::new();
                e.ident_expr_mut().set_name(k);
                Some(e)
            }
            VectorGuard::Error => {
                let mut e = ProtoExpr::new();
                e.call_expr_mut().set_function(VECTOR_ERROR_FUNCTION);
                Some(e)
            }
        }
    }

    /// A scope `panel` under guard `shown` with one watcher on `count` whose run and cleanup
    /// commands set `ran` / `cleaned`: the watcher runs as the scope mounts, re-runs (cleanup
    /// first) only when `count` changes, and cleans up as the scope unmounts.
    #[test]
    fn watchers_run_on_mount_rerun_on_dep_change_and_clean_up_on_unmount() {
        let mut watch = layout_proto::LifecycleWatch::new();
        watch.set_id("w1");
        let mut dep = ProtoExpr::new();
        dep.ident_expr_mut().set_name("count");
        watch.deps_mut().push(dep);
        let set = |key: &str| {
            let mut cmd = layout_proto::Command::new();
            cmd.set_type(layout_proto::CommandType::SetState);
            cmd.set_state_params_mut().set_key(key);
            cmd.set_state_params_mut().value_mut().set_string_value("x");
            cmd
        };
        watch.commands_mut().push(set("ran"));
        watch.on_cleanup_mut().push(set("cleaned"));
        let mut panel = scope("panel", 1, VectorGuard::Key("shown"), vec![], vec![]);
        panel.watchers_mut().push(watch);
        // The watcher's actions are built from its command lists; register them for `decode`.
        let spec = LifecycleScopeSpec::from_proto(panel.as_view());
        remember_length(&spec.watchers[0].run);
        remember_length(spec.watchers[0].cleanup.as_ref().expect("has a cleanup"));

        let bytes = screen_bytes("lifecycle_watchers", &[panel]);
        let viewport = AetherHostState::new();
        let store = Arc::new(StateStore::new());
        crate::upb_parser::apply_serialized_layout(&bytes, &viewport, store.clone(), None)
            .expect("screen applies");
        let pass = |store: &Arc<StateStore>| -> Vec<(String, i32)> {
            decode(&viewport.lifecycle_pass(store.clone()))
                .into_iter()
                .map(|(id, kind, _)| (id, kind))
                .collect()
        };
        let w = "panel#w1".to_string();
        store.set_state("count".to_string(), "1".to_string());
        assert!(pass(&store).is_empty(), "unmounted: nothing runs");
        store.set_state("shown".to_string(), "true".to_string());
        assert_eq!(pass(&store), vec![("panel".to_string(), 1), (w.clone(), 3)]);
        assert!(pass(&store).is_empty(), "deps unchanged: no re-run");
        store.set_state("count".to_string(), "2".to_string());
        assert_eq!(pass(&store), vec![(w.clone(), 2), (w.clone(), 3)]);
        assert!(pass(&store).is_empty());
        store.set_state("shown".to_string(), "".to_string());
        assert_eq!(pass(&store), vec![(w.clone(), 2), ("panel".to_string(), 0)]);
        // Remounting runs the watcher afresh.
        store.set_state("shown".to_string(), "true".to_string());
        assert_eq!(pass(&store), vec![("panel".to_string(), 1), (w, 3)]);
    }

    /// A screen with a root node and `scopes`, serialized.
    fn screen_bytes(title: &str, scopes: &[layout_proto::LifecycleScope]) -> Vec<u8> {
        use protobuf::Serialize as _;
        let mut screen = crate::UIScreen::new();
        screen.set_title(title);
        let mut root = crate::ProtoUiNode::new();
        root.set_id("root");
        screen.set_root(root);
        for s in scopes {
            screen.lifecycle_scopes_mut().push(s.clone());
        }
        (&*screen.serialize().unwrap_or_default()).to_vec()
    }

    fn scope(
        id: &str,
        depth: u32,
        g: VectorGuard,
        on_mount: Vec<layout_proto::Action>,
        on_unmount: Vec<layout_proto::Action>,
    ) -> layout_proto::LifecycleScope {
        let mut s = layout_proto::LifecycleScope::new();
        s.set_id(id);
        s.set_depth(depth);
        if let Some(e) = guard(g) {
            s.set_guard(e);
        }
        for a in on_mount {
            s.on_mount_mut().push(a);
        }
        for a in on_unmount {
            s.on_unmount_mut().push(a);
        }
        s
    }

    /// Replays every vector through `apply_serialized_layout` and the exported pass, with real
    /// guards evaluated against a real store: what the Kotlin and Swift tests do over FFI.
    #[test]
    fn lifecycle_vectors_through_the_pass_api() {
        for (n, v) in LIFECYCLE_VECTORS.iter().enumerate() {
            let scopes: Vec<_> = v
                .scopes
                .iter()
                .map(|(id, depth, g)| scope(id, *depth, *g, vec![], vec![]))
                .collect();
            let bytes = screen_bytes(&format!("lifecycle_vector_{n}"), &scopes);
            let viewport = AetherHostState::new();
            let store = Arc::new(StateStore::new());
            crate::upb_parser::apply_serialized_layout(&bytes, &viewport, store.clone(), None)
                .expect("vector screen applies");
            assert!(viewport.lifecycle_has_scopes());
            let keys: Vec<&str> = v
                .scopes
                .iter()
                .filter_map(|(_, _, g)| if let VectorGuard::Key(k) = g { Some(*k) } else { None })
                .collect();
            for (step, (truthy, want)) in v.steps.iter().enumerate() {
                for k in &keys {
                    let value = if truthy.contains(k) { "true" } else { "" };
                    store.set_state(k.to_string(), value.to_string());
                }
                let got: Vec<(i32, String)> = decode(&viewport.lifecycle_pass(store.clone()))
                    .into_iter()
                    .map(|(id, kind, _)| (kind, id))
                    .collect();
                let want: Vec<(i32, String)> =
                    want.iter().map(|(k, id)| (*k as i32, id.to_string())).collect();
                assert_eq!(got, want, "vector '{}' step {step}", v.name);
            }
        }
    }

    /// A screen's scopes reach the viewport through `apply_serialized_layout`, the pass carries
    /// their actions in order, and leaving returns only the live scopes' teardowns.
    #[test]
    fn apply_installs_scopes_and_the_pass_carries_their_actions() {
        let bytes = screen_bytes(
            "lifecycle_apply_actions",
            &[
                scope(
                    "screen",
                    0,
                    VectorGuard::Always,
                    vec![set_state("ready", "yes"), script("mount_screen()")],
                    vec![script("teardown_screen()")],
                ),
                scope(
                    "Dialog_0",
                    1,
                    VectorGuard::Key("open"),
                    vec![script("mount_dialog()")],
                    vec![script("teardown_dialog()"), set_state("draft", "")],
                ),
            ],
        );
        let viewport = AetherHostState::new();
        let store = Arc::new(StateStore::new());
        crate::upb_parser::apply_serialized_layout(&bytes, &viewport, store.clone(), None)
            .expect("screen applies");

        let first = decode(&viewport.lifecycle_pass(store.clone()));
        assert_eq!(
            first,
            vec![(
                "screen".to_string(),
                1,
                vec!["set:ready".to_string(), "mount_screen()".to_string()]
            )]
        );
        assert!(viewport.lifecycle_pass(store.clone()).is_empty(), "settled");

        store.set_state("open".to_string(), "true".to_string());
        let opened = decode(&viewport.lifecycle_pass(store.clone()));
        assert_eq!(opened, vec![("Dialog_0".to_string(), 1, vec!["mount_dialog()".to_string()])]);

        store.set_state("open".to_string(), String::new());
        let closed = decode(&viewport.lifecycle_pass(store.clone()));
        assert_eq!(
            closed,
            vec![(
                "Dialog_0".to_string(),
                0,
                vec!["teardown_dialog()".to_string(), "set:draft".to_string()]
            )],
            "an unmount runs every on_unmount action, commands included"
        );

        store.set_state("open".to_string(), "true".to_string());
        let _ = viewport.lifecycle_pass(store.clone());
        let left = decode(&viewport.lifecycle_leave());
        assert_eq!(
            left,
            vec![
                ("Dialog_0".to_string(), 0, vec!["teardown_dialog()".to_string()]),
                ("screen".to_string(), 0, vec!["teardown_screen()".to_string()]),
            ],
            "leaving runs only teardowns, deepest first"
        );
        assert!(viewport.lifecycle_live_scope_ids().is_empty());
        assert!(viewport.lifecycle_leave().is_empty(), "nothing is live after a leave");
    }

    /// The scope table rides on the template archetype: a second apply of the same bytes takes
    /// the cached archetype (no parse) and still installs it, with nothing mounted.
    #[test]
    fn archetype_cached_apply_restores_scopes_and_resets_live() {
        let bytes = screen_bytes(
            "lifecycle_archetype_cache",
            &[scope("screen", 0, VectorGuard::Always, vec![script("mount()")], vec![])],
        );
        let vp1 = AetherHostState::new();
        let store1 = Arc::new(StateStore::new());
        crate::upb_parser::apply_serialized_layout(&bytes, &vp1, store1.clone(), None)
            .expect("first apply");
        let archetype = vp1.pending_archetype.lock_recover().clone();
        assert_eq!(decode(&vp1.lifecycle_pass(store1.clone())).len(), 1);
        assert_eq!(vp1.lifecycle_live_scope_ids(), vec!["screen".to_string()]);

        // The same viewport again: live resets, so the scope mounts again.
        crate::upb_parser::apply_serialized_layout(&bytes, &vp1, store1.clone(), None)
            .expect("re-apply");
        assert!(vp1.lifecycle_live_scope_ids().is_empty(), "every apply starts unmounted");
        assert_eq!(decode(&vp1.lifecycle_pass(store1)).len(), 1);

        // A fresh viewport from the cached archetype.
        let vp2 = AetherHostState::new();
        let store2 = Arc::new(StateStore::new());
        crate::upb_parser::apply_serialized_layout(&bytes, &vp2, store2.clone(), None)
            .expect("second apply");
        if let (Some(a), Some(b)) = (archetype, vp2.pending_archetype.lock_recover().clone()) {
            if crate::upb_parser::template_archetypes_enabled() {
                assert!(Arc::ptr_eq(&a, &b), "the second apply took the cached archetype");
                assert_eq!(a.lifecycle_scopes.len(), 1);
            }
        }
        assert!(vp2.lifecycle_has_scopes());
        assert_eq!(
            decode(&vp2.lifecycle_pass(store2)),
            vec![("screen".to_string(), 1, vec!["mount()".to_string()])]
        );
    }

    /// The scope table is stripped from the tree the clients read, like the other screen tables.
    #[test]
    fn the_render_tree_carries_no_scopes() {
        let bytes = screen_bytes(
            "lifecycle_stripped",
            &[scope("screen", 0, VectorGuard::Always, vec![], vec![])],
        );
        let viewport = AetherHostState::new();
        let store = Arc::new(StateStore::new());
        crate::upb_parser::apply_serialized_layout(&bytes, &viewport, store, None).expect("apply");
        let tree = viewport.render_tree.load_full().expect("tree");
        assert!(tree.screen().lifecycle_scopes().is_empty());
    }
}
