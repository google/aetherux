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

//! Collapsing top app bars (STATE_SEMANTICS.md §13). A `Scaffold` whose `topBar` is a
//! `LargeTopAppBar` / `MediumTopAppBar` / `TopAppBar` / `CenterAlignedTopAppBar` with a
//! `scrollBehavior` from `TopAppBarDefaults.exitUntilCollapsedScrollBehavior()` /
//! `enterAlwaysScrollBehavior()` / `pinnedScrollBehavior()` lowers to
//! `<CollapsingHeader variant behavior snap id>`: the bar's `title` and `actions` become the
//! header (`<AppBar>`), the scaffold's content the scroll view it collapses with.
//! `scrollBehavior.state.collapsedFraction` reads `useCollapsedFraction(id)`.

use crate::ast::{CallArg, Expr, LambdaExpr, Stmt};
use crate::expr::ExprLowerContext;
use crate::lower::components::{format_opening_tag, lower_stmt_list_to_jsx};
use crate::lower::modifiers::LoweredModifier;
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::find_arg;

/// A remembered top app bar scroll behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopBarBehavior {
    /// The `<CollapsingHeader behavior>` value.
    pub behavior: &'static str,
    /// `snapAnimationSpec = null` turns the snap off.
    pub snap: bool,
}

/// `TopAppBarDefaults.<x>ScrollBehavior(...)`, if `init` is one.
pub fn scroll_behavior(init: &Expr) -> Option<TopBarBehavior> {
    let Expr::Call { callee, args, .. } = init else { return None };
    let Expr::Member { target, name, .. } = callee.as_ref() else { return None };
    if !matches!(target.as_ref(), Expr::Ident(t, _) if t == "TopAppBarDefaults") {
        return None;
    }
    let behavior = match name.as_str() {
        "exitUntilCollapsedScrollBehavior" => "exitUntilCollapsed",
        "enterAlwaysScrollBehavior" => "enterAlways",
        "pinnedScrollBehavior" => "pinned",
        _ => return None,
    };
    let snap = !matches!(find_arg(args, "snapAnimationSpec", None), Some(Expr::NullLit(_)));
    Some(TopBarBehavior { behavior, snap })
}

/// The state key `name.state.collapsedFraction` reads.
pub fn fraction_key(name: &str) -> String {
    format!("{name}CollapsedFraction")
}

/// Declares a remembered scroll behavior: `name.state.collapsedFraction` reads the collapsing
/// header's fraction (`useCollapsedFraction('name')`, kept only when something reads it).
pub fn declare_scroll_behavior(
    name: &str,
    spec: TopBarBehavior,
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
) {
    let key = fraction_key(name);
    hooks.hook_lines.push(format!("  const {key} = useCollapsedFraction('{name}');"));
    ctx.aliases.insert(format!("{name}.state.collapsedFraction"), key);
    hooks.top_bar_behaviors.insert(name.to_string(), spec);
}

/// The `<CollapsingHeader variant>` a top app bar composable draws, if it is one.
fn variant_of(callee: &str) -> Option<&'static str> {
    Some(match callee {
        "LargeTopAppBar" => "large",
        "MediumTopAppBar" => "medium",
        "TopAppBar" | "CenterAlignedTopAppBar" => "small",
        _ => return None,
    })
}

/// A lambda argument's body lowered to JSX lines.
fn lambda_lines(
    args: &[CallArg],
    name: &str,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    match find_arg(args, name, None) {
        Some(Expr::Lambda(l)) => lower_stmt_list_to_jsx(&l.body, ctx, hooks, indent),
        _ => Vec::new(),
    }
}

/// `Scaffold(topBar = { LargeTopAppBar(..., scrollBehavior = behavior) }) { padding -> content }`
/// as a collapsing header, or `None` when the top bar has no scroll behavior (it then lowers as
/// before, a plain column).
pub fn lower_scaffold(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    tag: &str,
    modi: &LoweredModifier,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Option<Vec<String>> {
    let Some(Expr::Lambda(top)) = find_arg(args, "topBar", None) else { return None };
    let [Stmt::Expr(Expr::Call { callee, args: bar_args, .. })] = top.body.as_slice() else {
        return None;
    };
    let Expr::Ident(bar_name, _) = callee.as_ref() else { return None };
    let variant = variant_of(bar_name)?;
    let (id, spec) = match find_arg(bar_args, "scrollBehavior", None)? {
        Expr::Ident(name, _) => (name.clone(), hooks.top_bar_behaviors.get(name)?.clone()),
        inline => ("topAppBar".to_string(), scroll_behavior(inline)?),
    };
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 2);
    let mut out = Vec::new();
    let open = format_opening_tag(tag, modi, false);
    out.push(format!("{pad}{open}"));
    let snap = if spec.snap { "" } else { " snap={false}" };
    let nav_icon = lambda_lines(bar_args, "navigationIcon", ctx, hooks, indent + 6);
    let has_leading = !nav_icon.is_empty();
    let leading_attr = if has_leading { " leading" } else { "" };
    out.push(format!(
        "{inner}<CollapsingHeader id=\"{id}\" variant=\"{variant}\" behavior=\"{}\"{snap}{leading_attr} style={{{{ flexGrow: 1 }}}}>",
        spec.behavior
    ));
    out.push(format!("{inner}  <AppBar>"));
    if has_leading {
        out.extend(nav_icon);
    }
    out.extend(lambda_lines(bar_args, "title", ctx, hooks, indent + 6));
    out.extend(lambda_lines(bar_args, "actions", ctx, hooks, indent + 6));
    out.push(format!("{inner}  </AppBar>"));
    if let Some(tl) = trailing_lambda {
        let mut body_ctx = ctx.clone();
        if let Some(crate::ast::LambdaParam::Single(p)) = tl.params.first() {
            body_ctx.aliases.insert(p.clone(), "0".to_string());
        }
        let content = lower_stmt_list_to_jsx(&tl.body, &body_ctx, hooks, indent + 6);
        // The content scrolls under the bar: a `Column(Modifier.verticalScroll(...))` already
        // lowers to a scroll view; a `LazyColumn` (a plain column in TSX) is wrapped in one.
        if content.first().is_some_and(|l| l.trim_start().starts_with("<ScrollView")) {
            out.extend(content);
        } else {
            out.push(format!("{inner}  <ScrollView style={{{{ flexGrow: 1 }}}}>"));
            out.extend(content);
            out.push(format!("{inner}  </ScrollView>"));
        }
    }
    out.push(format!("{inner}</CollapsingHeader>"));
    out.extend(lambda_lines(args, "bottomBar", ctx, hooks, indent + 2));
    out.extend(lambda_lines(args, "floatingActionButton", ctx, hooks, indent + 2));
    out.push(format!("{pad}</{tag}>"));
    Some(out)
}

#[cfg(test)]
mod tests {
    use crate::{
        compile_compose_str, transpile_compose_str_to_tsx, ComposeCompileOptions,
        ComposeDiagnosticSink,
    };
    use layout_rust_proto::{CollapseBehavior, CollapsingHeaderVariant, NodeType, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    fn src(bar: &str, behavior: &str, extra: &str) -> String {
        format!(
            r#"
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.input.nestedscroll.nestedScroll

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Inbox() {{
    val scrollBehavior = TopAppBarDefaults.{behavior}
    val messages = listOf("a", "b", "c")
    Scaffold(
        modifier = Modifier.nestedScroll(scrollBehavior.nestedScrollConnection),
        topBar = {{
            {bar}(
                title = {{ Text("Inbox") }},
                actions = {{ IconButton(onClick = {{}}) {{ Text("Search") }} }},
                scrollBehavior = scrollBehavior,
            )
        }},
    ) {{ padding ->
        LazyColumn {{
            items(messages) {{ m -> Text(m{extra}) }}
        }}
    }}
}}
"#
        )
    }

    fn compile(source: &str) -> (UIScreen, Vec<String>) {
        let opts = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let pb =
            compile_compose_str(source, Path::new("Inbox.kt"), &opts, &mut sink).expect("compiles");
        let codes = sink.diagnostics().iter().map(|d| d.code.to_string()).collect();
        (UIScreen::parse(&pb).expect("parses"), codes)
    }

    fn find(n: layout_rust_proto::UINodeView<'_>) -> Option<layout_rust_proto::UINodeView<'_>> {
        if n.has_collapsing_header() {
            return Some(n);
        }
        n.children().iter().find_map(find)
    }

    #[test]
    fn a_large_top_app_bar_with_a_scroll_behavior_is_a_collapsing_header() {
        let source = src("LargeTopAppBar", "exitUntilCollapsedScrollBehavior()", "");
        let mut sink = ComposeDiagnosticSink::new();
        let tsx = transpile_compose_str_to_tsx(
            &source,
            Path::new("Inbox.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .expect("transpiles")
        .tsx_source;
        assert!(tsx.contains("<CollapsingHeader id=\"scrollBehavior\" variant=\"large\""), "{tsx}");
        let (screen, codes) = compile(&source);
        assert!(!codes.iter().any(|c| c == "AE2002" || c == "AE1108"), "{codes:?}");
        let header = find(screen.root()).expect("a collapsing header");
        let cfg = header.collapsing_header();
        assert_eq!(cfg.variant(), CollapsingHeaderVariant::Large);
        assert_eq!(cfg.behavior(), CollapseBehavior::ExitUntilCollapsed);
        assert!(!cfg.has_snap() || cfg.snap());
        let kids: Vec<_> = header.children().iter().collect();
        assert_eq!(kids.len(), 2);
        assert_eq!(kids[1].r#type(), NodeType::ScrollView);
    }

    #[test]
    fn behaviors_variants_snap_and_the_collapsed_fraction() {
        let source = src(
            "TopAppBar",
            "enterAlwaysScrollBehavior(snapAnimationSpec = null)",
            ", modifier = Modifier.alpha(1f - scrollBehavior.state.collapsedFraction)",
        );
        let (screen, codes) = compile(&source);
        assert!(!codes.iter().any(|c| c == "AE1106" || c == "AE1108"), "{codes:?}");
        let cfg = find(screen.root()).expect("a collapsing header").collapsing_header();
        assert_eq!(cfg.variant(), CollapsingHeaderVariant::Small);
        assert_eq!(cfg.behavior(), CollapseBehavior::EnterAlways);
        assert!(cfg.has_snap() && !cfg.snap());
        assert_eq!(cfg.collapsed_fraction_key(), "scrollBehaviorCollapsedFraction");

        let (screen, _) = compile(&src("MediumTopAppBar", "pinnedScrollBehavior()", ""));
        let cfg = find(screen.root()).expect("a collapsing header").collapsing_header();
        assert_eq!(cfg.variant(), CollapsingHeaderVariant::Medium);
        assert_eq!(cfg.behavior(), CollapseBehavior::Pinned);
        assert!(cfg.collapsed_fraction_key().is_empty(), "nothing reads the fraction");
    }
}
