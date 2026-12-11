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

use super::proto_util::literal_value_to_string;

/// Computes the authoritative `UINode` count and maximum tree depth (with `root` at depth 1)
/// for a compiled `UIScreen` protobuf. Style override variants (`hover_style`, `active_style`)
/// are state variants on the owning node, not child nodes in the layout hierarchy.
pub fn compute_upb_screen_node_metrics(screen: &layout_rust_proto::UIScreenView<'_>) -> (u32, u32) {
    if !screen.has_root() {
        return (0, 0);
    }
    fn walk(node: &layout_rust_proto::UINodeView<'_>, depth: u32) -> (u32, u32) {
        if depth > 64 {
            return (1, depth);
        }
        let mut count = 1u32;
        let mut max_depth = depth;
        for child in node.children().iter() {
            let (c_count, c_depth) = walk(&child, depth + 1);
            count = count.saturating_add(c_count);
            if c_depth > max_depth {
                max_depth = c_depth;
            }
        }
        (count, max_depth)
    }
    walk(&screen.root(), 1)
}

/// Precomputed screen-level metadata collected during compiler proto emission
/// (or in a single combined pass on first decode) so SSR never performs
/// redundant pre-pass tree traversals before [`SinglePassVisitor`].
#[derive(Debug, Clone, Default)]
pub struct ScreenPrepassMeta {
    pub class_toggles: std::collections::HashMap<String, std::collections::BTreeSet<String>>,
    pub referenced_node_ids: std::collections::HashSet<String>,
    pub has_camera_script: bool,
    pub has_lightbox_script: bool,
    pub node_count: u32,
    pub tree_depth: u32,
    /// Scroll-linked keys and their writers (STATE_SEMANTICS.md §13), for scroll-driven CSS
    /// animations (`scroll_timeline`).
    pub scroll_timelines:
        std::collections::HashMap<String, super::scroll_timeline::ScrollTimelineSource>,
}

impl ScreenPrepassMeta {
    #[inline]
    fn add_id(out: &mut std::collections::HashSet<String>, id: &str) {
        let id = id.trim();
        if !id.is_empty() {
            out.insert(id.to_string());
        }
    }

    #[inline]
    fn add_ws_ids(out: &mut std::collections::HashSet<String>, raw: &str) {
        for id in raw.split_whitespace() {
            Self::add_id(out, id);
        }
    }

    pub fn observe_command(
        &mut self,
        cmd: &layout_rust_proto::CommandView<'_>,
        from_node_action: bool,
    ) {
        if cmd.has_focus_node_params() {
            Self::add_id(
                &mut self.referenced_node_ids,
                cmd.focus_node_params().target_node_id().to_str().unwrap_or(""),
            );
        }
        if cmd.has_blur_node_params() {
            Self::add_id(
                &mut self.referenced_node_ids,
                cmd.blur_node_params().target_node_id().to_str().unwrap_or(""),
            );
        }
        if cmd.has_scroll_into_view_params() {
            Self::add_id(
                &mut self.referenced_node_ids,
                cmd.scroll_into_view_params().target_node_id().to_str().unwrap_or(""),
            );
        }
        if cmd.has_scroll_node_params() {
            Self::add_id(
                &mut self.referenced_node_ids,
                cmd.scroll_node_params().target_node_id().to_str().unwrap_or(""),
            );
        }
        if cmd.has_media_control_params() {
            Self::add_id(
                &mut self.referenced_node_ids,
                cmd.media_control_params().target_node_id().to_str().unwrap_or(""),
            );
        }
        if cmd.has_dialog_params() {
            let p = cmd.dialog_params();
            Self::add_id(&mut self.referenced_node_ids, p.target_node_id().to_str().unwrap_or(""));
            for c in p.on_confirm().iter().chain(p.on_cancel().iter()) {
                self.observe_command(&c, false);
            }
        }
        if cmd.has_toggle_class_params() {
            let p = cmd.toggle_class_params();
            let target_id = p.target_node_id().to_str().unwrap_or("");
            Self::add_id(&mut self.referenced_node_ids, target_id);
            if from_node_action {
                let class = p.class_name().to_str().unwrap_or_default();
                let class = class.strip_prefix('.').unwrap_or(class);
                if !class.is_empty() {
                    self.class_toggles
                        .entry(target_id.to_string())
                        .or_default()
                        .insert(class.to_string());
                }
            }
        }
        if cmd.has_serialize_form_params() {
            Self::add_id(
                &mut self.referenced_node_ids,
                cmd.serialize_form_params().form_node_id().to_str().unwrap_or(""),
            );
        }
        if cmd.has_invoke_host_function_params() {
            Self::add_id(
                &mut self.referenced_node_ids,
                cmd.invoke_host_function_params().instance_id().to_str().unwrap_or(""),
            );
        }
        if cmd.has_delayed_command_params() {
            let dp = cmd.delayed_command_params();
            if dp.has_command() {
                self.observe_command(&dp.command(), from_node_action);
            }
        }
        for c in cmd.parallel_command_params().commands() {
            self.observe_command(&c, from_node_action);
        }
        for c in cmd.set_timer_params().commands() {
            self.observe_command(&c, from_node_action);
        }
        for c in cmd.for_each_params().commands() {
            self.observe_command(&c, from_node_action);
        }
        for c in cmd.let_params().commands() {
            self.observe_command(&c, from_node_action);
        }
        for c in cmd.batch_params().commands() {
            self.observe_command(&c, from_node_action);
        }
        let cond = cmd.conditional_params();
        for c in cond.then_commands().iter().chain(cond.else_commands().iter()) {
            self.observe_command(&c, from_node_action);
        }
        let s = cmd.server_action_params();
        for c in s.on_success().iter().chain(s.on_error().iter()) {
            self.observe_command(&c, from_node_action);
        }
        let cam = cmd.camera_params();
        for c in cam.on_success().iter().chain(cam.on_error().iter()) {
            self.observe_command(&c, from_node_action);
        }
        let auth = cmd.auth_params();
        for c in auth.on_success().iter().chain(auth.on_error().iter()) {
            self.observe_command(&c, from_node_action);
        }
        let notif = cmd.notifications_params();
        for c in notif.on_success().iter().chain(notif.on_error().iter()) {
            self.observe_command(&c, from_node_action);
        }
    }

    /// Observes a single node's own attributes and actions (non-recursive).
    pub fn observe_node_shallow(&mut self, n: &layout_rust_proto::UINodeView<'_>) {
        super::scroll_timeline::observe_scroll_keys(n, &mut self.scroll_timelines);
        Self::add_id(&mut self.referenced_node_ids, n.labels_node_id().to_str().unwrap_or(""));
        Self::add_id(&mut self.referenced_node_ids, n.datalist_id().to_str().unwrap_or(""));
        Self::add_id(&mut self.referenced_node_ids, n.popover_target_id().to_str().unwrap_or(""));
        Self::add_id(&mut self.referenced_node_ids, n.form_id().to_str().unwrap_or(""));
        Self::add_ws_ids(&mut self.referenced_node_ids, n.a11y_controls().to_str().unwrap_or(""));
        Self::add_ws_ids(
            &mut self.referenced_node_ids,
            n.a11y_labelled_by().to_str().unwrap_or(""),
        );
        Self::add_ws_ids(&mut self.referenced_node_ids, n.a11y_hint().to_str().unwrap_or(""));
        if n.has_table_cell() {
            for h in n.table_cell().header_ids() {
                Self::add_ws_ids(&mut self.referenced_node_ids, h.to_str().unwrap_or(""));
            }
        }
        for (k, v) in n.html_passthrough().iter().chain(n.component_props().iter()) {
            let key = k.to_str().unwrap_or("");
            if matches!(
                key,
                "for"
                    | "htmlFor"
                    | "list"
                    | "form"
                    | "popovertarget"
                    | "aria-controls"
                    | "aria-labelledby"
                    | "aria-describedby"
                    | "headers"
            ) {
                Self::add_ws_ids(&mut self.referenced_node_ids, &literal_value_to_string(&v));
            }
        }
        for act in n.actions() {
            for c in act.commands() {
                self.observe_command(&c, true);
            }
        }
        for run in n.styled_runs() {
            for act in run.actions() {
                for c in act.commands() {
                    self.observe_command(&c, false);
                }
            }
        }
        for comp in n.rich_text_components() {
            for act in comp.style().actions() {
                for c in act.commands() {
                    self.observe_command(&c, false);
                }
            }
        }
    }

    pub fn observe_script_module(&mut self, script_mod: &str) {
        if script_mod.contains("Aether.camera.")
            || script_mod.contains("Aether?.camera.")
            || script_mod.contains("CameraView")
            || script_mod.contains("useCameraPermissions")
        {
            self.has_camera_script = true;
        }
        if script_mod.contains("Aether.lightbox.") || script_mod.contains("Aether?.lightbox.") {
            self.has_lightbox_script = true;
        }
    }

    pub fn observe_node_recursive(&mut self, n: &layout_rust_proto::UINodeView<'_>) {
        fn walk(n: &layout_rust_proto::UINodeView<'_>, depth: u32, meta: &mut ScreenPrepassMeta) {
            meta.observe_node_shallow(n);
            meta.node_count = meta.node_count.saturating_add(1);
            if depth > meta.tree_depth {
                meta.tree_depth = depth;
            }
            if depth <= 64 {
                for child in n.children() {
                    walk(&child, depth + 1, meta);
                }
            }
        }
        walk(n, 1, self);
    }

    pub fn from_screen_view(screen: &layout_rust_proto::UIScreenView<'_>) -> Self {
        let mut meta = Self::default();
        meta.observe_script_module(screen.script_module().to_str().unwrap_or(""));
        fn walk_node(
            n: &layout_rust_proto::UINodeView<'_>,
            depth: u32,
            meta: &mut ScreenPrepassMeta,
        ) {
            meta.observe_node_shallow(n);
            meta.node_count = meta.node_count.saturating_add(1);
            if depth > meta.tree_depth {
                meta.tree_depth = depth;
            }
            if depth <= 64 {
                for child in n.children() {
                    walk_node(&child, depth + 1, meta);
                }
            } else {
                for child in n.children() {
                    walk_shallow_beyond_limit(&child, meta);
                }
            }
        }
        fn walk_shallow_beyond_limit(
            n: &layout_rust_proto::UINodeView<'_>,
            meta: &mut ScreenPrepassMeta,
        ) {
            meta.observe_node_shallow(n);
            for child in n.children() {
                walk_shallow_beyond_limit(&child, meta);
            }
        }
        if screen.has_root() {
            walk_node(&screen.root(), 1, &mut meta);
        }
        for (_, list) in screen.command_table().iter() {
            for c in list.commands() {
                meta.observe_command(&c, false);
            }
        }
        meta
    }
}
