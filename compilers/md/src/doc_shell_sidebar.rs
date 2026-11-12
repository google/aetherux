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

//! The docs sidebar and mobile drawer.

use super::*;
use protobuf::AsView as _;

/// Immutable, pregenerated representation of the documentation navigation sidebar.
/// Holds pre-built Protobuf ASTs, precomputed LFH hashes, and pre-serialized bytes.
#[derive(Debug, Clone, Default)]
pub struct ImmutableDocSidebar {
    /// Sticky desktop sidebar rail (NodeType::Stack, id = "ae_doc_sidebar")
    pub desktop_sidebar: UINode,
    /// Mobile slide-over drawer (NodeType::Drawer, id = "ae_doc_drawer")
    pub mobile_drawer: UINode,
    /// Pre-serialized protobuf bytes for zero-copy wire responses and disk export
    pub desktop_pb_bytes: Vec<u8>,
    pub mobile_pb_bytes: Vec<u8>,
    /// Precomputed Layout Fingerprint Hash for the desktop sidebar subtree
    pub desktop_lfh: String,
    /// Precomputed Layout Fingerprint Hash for the mobile drawer subtree
    pub mobile_lfh: String,
    /// Ordered list of (category, file, route, title) tuples for linear navigation
    pub flat_items: Vec<(String, String, String, String)>,
}

/// Information needed for doc navigation structure.
pub struct NavContext<'a> {
    pub home_route: &'a str,
    pub mount_route: &'a str,
    pub product_name: &'a str,
    pub docs_label: &'a str,
    pub exit_label: &'a str,
    pub current_file: &'a str,
    pub current_route: &'a str,
    pub active_route: String,
    pub current_category: String,
    pub prev_item: Option<(String, String)>,
    pub next_item: Option<(String, String)>,
    pub prev_category: String,
    pub next_category: String,
}

static EMPTY_DOC_SIDEBAR: LazyLock<ImmutableDocSidebar> =
    LazyLock::new(|| build_immutable_doc_sidebar_inner(None, &[]));

pub(super) fn init_empty_desktop_sidebar(desktop_sidebar: &mut UINodeMut<'_>) {
    init_semantic_node(
        desktop_sidebar,
        "ae_doc_sidebar",
        NodeType::Stack,
        SemanticTag::Aside,
        &["ae-doc-sidebar", "ae-hide-mobile"],
    );
    desktop_sidebar.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    desktop_sidebar.layout_style_mut().set_gap(dp(16.0));
    desktop_sidebar.set_hidden(true);
    desktop_sidebar.set_lfh(&EMPTY_DOC_SIDEBAR.desktop_lfh);
}

pub(crate) fn is_rtl_doc(meta: &DocMetadata) -> bool {
    let dir = meta.dir.trim();
    if dir.eq_ignore_ascii_case("rtl") {
        return true;
    }
    if dir.eq_ignore_ascii_case("ltr") {
        return false;
    }
    if !meta.lang.trim().is_empty() {
        return aether_common::locale_direction::direction_for_tag(meta.lang.trim())
            == aether_common::locale_direction::Direction::Rtl;
    }
    false
}

pub(super) fn apply_rtl_drawer_side_mut(mobile_drawer: &mut UINodeMut<'_>) {
    mobile_drawer.set_drawer_direction("right");
    let lfh = aether_lfh::subtree_lfh(mobile_drawer.as_view());
    mobile_drawer.set_lfh(&lfh);
}

pub(super) fn init_empty_mobile_drawer(mobile_drawer: &mut UINodeMut<'_>, is_rtl: bool) {
    init_node(mobile_drawer, "ae_doc_drawer", NodeType::Drawer, &["ae-doc-drawer"]);
    mobile_drawer.set_drawer_visible_key(DRAWER_OPEN_STATE_KEY);
    mobile_drawer.set_drawer_direction(if is_rtl { "right" } else { "left" });
    mobile_drawer.set_drawer_modal(true);
    {
        let mut children = mobile_drawer.children_mut();
        let mut mobile_inner = children.push_default();
        init_semantic_node(
            &mut mobile_inner,
            "ae_doc_mobile_inner",
            NodeType::Stack,
            SemanticTag::Aside,
            &["ae-drawer-content", "ae-doc-sidebar"],
        );
        mobile_inner.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
        mobile_inner.layout_style_mut().set_gap(dp(16.0));
    }
    if is_rtl {
        let lfh = aether_lfh::subtree_lfh(mobile_drawer.as_view());
        mobile_drawer.set_lfh(&lfh);
    } else {
        mobile_drawer.set_lfh(&EMPTY_DOC_SIDEBAR.mobile_lfh);
    }
}

/// Builds the immutable doc sidebar once per documentation mount.
pub fn build_immutable_doc_sidebar(
    docs_manifest: Option<&DocsManifest>,
    markdown_mounts: &[Value],
    _home_route: &str,
    _exit_label: &str,
    _mount_route: &str,
) -> ImmutableDocSidebar {
    if docs_manifest.is_none() && markdown_mounts.is_empty() {
        return EMPTY_DOC_SIDEBAR.clone();
    }
    build_immutable_doc_sidebar_inner(docs_manifest, markdown_mounts)
}

fn init_sidebar_category_header(
    hdr_node: &mut UINodeMut<'_>,
    hdr_prefix: &str,
    ttl_prefix: &str,
    chv_prefix: &str,
    cat_idx: usize,
    cat_title: &str,
) {
    with_prefixed_id(hdr_prefix, cat_idx, |id| {
        init_semantic_node(
            hdr_node,
            id,
            NodeType::Stack,
            SemanticTag::H3,
            &["ae-doc-category-title", CLASS_STACK, CLASS_ROW],
        );
    });
    {
        let mut ls = hdr_node.layout_style_mut();
        ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
        ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween);
        ls.set_align_items(layout_rust_proto::CssAlign::Center);
        ls.set_width(pct(100.0));
    }
    hdr_node.set_a11y_role("button");
    hdr_node.set_a11y_label(cat_title);
    hdr_node.set_a11y_expanded(true);
    with_prefixed_id("__ae_doc_sidebar_group_", cat_idx, |state_key| {
        push_tap_toggle_state(hdr_node, state_key);
        {
            let mut bindings = hdr_node.state_bindings_mut();
            let mut binding = bindings.push_default();
            binding.set_field(layout_rust_proto::BindingField::A11YExpanded);
            let mut ast = binding.ast_mut();
            let mut ternary = ast.call_expr_mut();
            ternary.set_function("_?_:_");
            let mut args = ternary.args_mut();
            {
                let mut cond = args.push_default();
                let mut call = cond.call_expr_mut();
                call.set_function("_!=_");
                let mut c_args = call.args_mut();
                with_prefixed_id("state.__ae_doc_sidebar_group_", cat_idx, |full_ident| {
                    c_args.push_default().ident_expr_mut().set_name(full_ident);
                });
                c_args.push_default().const_expr_mut().set_bool_value(false);
            }
            args.push_default().const_expr_mut().set_string_value("true");
            args.push_default().const_expr_mut().set_string_value("false");
        }

        let mut hdr_children = hdr_node.children_mut();
        {
            let mut title_lbl = hdr_children.push_default();
            with_prefixed_id(ttl_prefix, cat_idx, |ttl_id| {
                init_text_node(&mut title_lbl, ttl_id, cat_title, &[CLASS_TEXT, CLASS_FORM_LABEL]);
            });
        }
        {
            let mut chv = hdr_children.push_default();
            with_prefixed_id(chv_prefix, cat_idx, |chv_id| {
                init_node(&mut chv, chv_id, NodeType::Svg, &["ae-doc-category-chevron"]);
            });
            chv.set_a11y_hidden(true);
            {
                let mut ls = chv.layout_style_mut();
                ls.set_width(dp(12.0));
                ls.set_height(dp(12.0));
            }
            {
                let mut overrides = chv.style_overrides_mut();
                let mut style_override = overrides.push_default();
                style_override.set_field(layout_rust_proto::StyleField::Transform);
                let mut value = style_override.value_mut();
                let mut ternary = value.call_expr_mut();
                ternary.set_function("_?_:_");
                let mut args = ternary.args_mut();
                {
                    let mut cond = args.push_default();
                    let mut call = cond.call_expr_mut();
                    call.set_function("_!=_");
                    let mut c_args = call.args_mut();
                    with_prefixed_id("state.__ae_doc_sidebar_group_", cat_idx, |full_ident| {
                        c_args.push_default().ident_expr_mut().set_name(full_ident);
                    });
                    c_args.push_default().const_expr_mut().set_bool_value(false);
                }
                args.push_default().const_expr_mut().set_string_value("rotate(0deg)");
                args.push_default().const_expr_mut().set_string_value("rotate(-90deg)");
            }
            let mut root_svg = chv.svg_element_mut();
            root_svg.set_type(SvgElementType::Svg);
            root_svg.set_view_box("0 0 24 24");
            let mut svg_children = root_svg.children_mut();
            let mut poly = svg_children.push_default();
            poly.set_type(SvgElementType::Polyline);
            poly.points_mut().const_expr_mut().set_string_value("6 9 12 15 18 9");
            poly.fill_mut().const_expr_mut().set_string_value("none");
            poly.stroke_mut().const_expr_mut().set_string_value("currentColor");
            poly.stroke_width_mut().const_expr_mut().set_double_value(2.0);
            poly.set_stroke_linecap(SvgStrokeLinecap::Round);
            poly.set_stroke_linejoin(SvgStrokeLinejoin::Round);
        }
    });
}

fn bind_sidebar_category_nav_visibility(nav_node: &mut UINodeMut<'_>, cat_idx: usize) {
    let mut bindings = nav_node.state_bindings_mut();
    let mut binding = bindings.push_default();
    binding.set_field(layout_rust_proto::BindingField::ConditionalRender);
    let mut expr = binding.ast_mut();
    let mut call = expr.call_expr_mut();
    call.set_function("_!=_");
    let mut args = call.args_mut();
    with_prefixed_id("state.__ae_doc_sidebar_group_", cat_idx, |full_ident| {
        args.push_default().ident_expr_mut().set_name(full_ident);
    });
    args.push_default().const_expr_mut().set_bool_value(false);
}

fn bind_sidebar_link_active_route(link_node: &mut UINodeMut<'_>, route: &str) {
    link_node.class_selectors_mut().push("ae-doc-sidebar-link");
    push_state_ternary_style_override(
        link_node,
        layout_rust_proto::StyleField::Background,
        ACTIVE_ROUTE_STATE_KEY,
        route,
        false,
        "var(--color-surface-container)",
        "",
    );
    push_state_ternary_style_override(
        link_node,
        layout_rust_proto::StyleField::Color,
        ACTIVE_ROUTE_STATE_KEY,
        route,
        false,
        "var(--color-primary)",
        "",
    );
    push_state_ternary_style_override(
        link_node,
        layout_rust_proto::StyleField::FontWeight,
        ACTIVE_ROUTE_STATE_KEY,
        route,
        false,
        "600",
        "",
    );
}

fn build_immutable_doc_sidebar_inner(
    docs_manifest: Option<&DocsManifest>,
    markdown_mounts: &[Value],
) -> ImmutableDocSidebar {
    let mut flat_items: Vec<(String, String, String, String)> = Vec::new();

    // Container for desktop sidebar
    let mut desktop_sidebar = create_semantic_node(
        "ae_doc_sidebar",
        NodeType::Stack,
        SemanticTag::Aside,
        &["ae-doc-sidebar", "ae-hide-mobile"],
    );
    desktop_sidebar.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    desktop_sidebar.layout_style_mut().set_gap(dp(16.0));
    // Desktop-only. Mobile clients render only the drawer below: `hidden` is
    // typed (layout.proto 146) and honoured by Android and iOS. Web re-shows
    // the desktop rails in two stages (`>= 901px` for `.ae-doc-sidebar`,
    // `>= 1150px` for `.ae-doc-toc`) in `aether-docs.web.css`.
    desktop_sidebar.set_hidden(true);

    // Build the Mobile Drawer container bound to reactive state `sys.drawer_open`
    let mut mobile_drawer = create_node("ae_doc_drawer", NodeType::Drawer, &["ae-doc-drawer"]);
    mobile_drawer.set_drawer_visible_key(DRAWER_OPEN_STATE_KEY);
    mobile_drawer.set_drawer_direction("left");
    mobile_drawer.set_drawer_modal(true);

    {
        let mut drawer_children = mobile_drawer.children_mut();
        let mut mobile_inner = drawer_children.push_default();
        init_semantic_node(
            &mut mobile_inner,
            "ae_doc_mobile_inner",
            NodeType::Stack,
            SemanticTag::Aside,
            &["ae-drawer-content", "ae-doc-sidebar"],
        );
        mobile_inner.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
        mobile_inner.layout_style_mut().set_gap(dp(16.0));

        let mut desktop_children = desktop_sidebar.children_mut();
        let mut mobile_children = mobile_inner.children_mut();

        if let Some(manifest) = docs_manifest {
            for (cat_idx, cat) in manifest.categories.iter().enumerate() {
                let cat_title = &cat.category;
                let mut group_stack_d = desktop_children.push_default();
                with_prefixed_id("ae_sb_d_sec_", cat_idx, |id| {
                    init_semantic_node(
                        &mut group_stack_d,
                        id,
                        NodeType::Stack,
                        SemanticTag::Section,
                        &["ae-doc-category-group", CLASS_STACK, CLASS_COL],
                    );
                });
                group_stack_d
                    .layout_style_mut()
                    .set_direction(layout_rust_proto::StackDirection::Vertical);
                group_stack_d.layout_style_mut().set_gap(dp(4.0));

                let mut group_stack_m = mobile_children.push_default();
                with_prefixed_id("ae_sb_m_sec_", cat_idx, |id| {
                    init_semantic_node(
                        &mut group_stack_m,
                        id,
                        NodeType::Stack,
                        SemanticTag::Section,
                        &["ae-doc-category-group", CLASS_STACK, CLASS_COL],
                    );
                });
                group_stack_m
                    .layout_style_mut()
                    .set_direction(layout_rust_proto::StackDirection::Vertical);
                group_stack_m.layout_style_mut().set_gap(dp(4.0));

                let mut group_d_children = group_stack_d.children_mut();
                let mut group_m_children = group_stack_m.children_mut();

                {
                    let mut title_node_d = group_d_children.push_default();
                    init_sidebar_category_header(
                        &mut title_node_d,
                        "ae_sb_d_hdr_",
                        "ae_sb_d_ttl_",
                        "ae_sb_d_chv_",
                        cat_idx,
                        cat_title,
                    );
                }
                {
                    let mut title_node_m = group_m_children.push_default();
                    init_sidebar_category_header(
                        &mut title_node_m,
                        "ae_sb_m_hdr_",
                        "ae_sb_m_ttl_",
                        "ae_sb_m_chv_",
                        cat_idx,
                        cat_title,
                    );
                }

                let mut nav_list_d = group_d_children.push_default();
                with_prefixed_id("ae_sb_d_nav_", cat_idx, |id| {
                    init_semantic_node(
                        &mut nav_list_d,
                        id,
                        NodeType::Stack,
                        SemanticTag::Nav,
                        &["ae-doc-sidebar-nav", CLASS_STACK, CLASS_COL],
                    );
                });
                nav_list_d
                    .layout_style_mut()
                    .set_direction(layout_rust_proto::StackDirection::Vertical);
                nav_list_d.layout_style_mut().set_gap(dp(2.0));
                bind_sidebar_category_nav_visibility(&mut nav_list_d, cat_idx);

                let mut nav_list_m = group_m_children.push_default();
                with_prefixed_id("ae_sb_m_nav_", cat_idx, |id| {
                    init_semantic_node(
                        &mut nav_list_m,
                        id,
                        NodeType::Stack,
                        SemanticTag::Nav,
                        &["ae-doc-sidebar-nav", CLASS_STACK, CLASS_COL],
                    );
                });
                nav_list_m
                    .layout_style_mut()
                    .set_direction(layout_rust_proto::StackDirection::Vertical);
                nav_list_m.layout_style_mut().set_gap(dp(2.0));
                bind_sidebar_category_nav_visibility(&mut nav_list_m, cat_idx);

                let mut nav_d_children = nav_list_d.children_mut();
                let mut nav_m_children = nav_list_m.children_mut();

                for (item_idx, item) in cat.items.iter().enumerate() {
                    {
                        let mut link_d = nav_d_children.push_default();
                        with_prefixed_id2("ae_sb_d_lnk_", cat_idx, item_idx, |id| {
                            init_nav_link_node(
                                &mut link_d,
                                id,
                                &item.title,
                                &item.route,
                                true,
                                ComponentVariant::Ghost,
                                ComponentSize::Sm,
                            );
                        });
                        bind_sidebar_link_active_route(&mut link_d, &item.route);
                    }
                    {
                        let mut link_m = nav_m_children.push_default();
                        with_prefixed_id2("ae_sb_m_lnk_", cat_idx, item_idx, |id| {
                            init_mobile_drawer_link_node(
                                &mut link_m,
                                id,
                                &item.title,
                                &item.route,
                                true,
                                ComponentVariant::Ghost,
                                ComponentSize::Sm,
                            );
                        });
                        bind_sidebar_link_active_route(&mut link_m, &item.route);
                    }
                    flat_items.push((
                        cat_title.clone(),
                        item.file.clone(),
                        item.route.clone(),
                        item.title.clone(),
                    ));
                }
            }
        } else if let Some(mount) = markdown_mounts.first() {
            if let Some(nav_arr) = mount.get("navigation").and_then(|n| n.as_array()) {
                for (cat_idx, cat) in nav_arr.iter().enumerate() {
                    let cat_title =
                        cat.get("category").and_then(|c| c.as_str()).unwrap_or("General");
                    let mut group_stack_d = desktop_children.push_default();
                    with_prefixed_id("ae_sb_d_sec_", cat_idx, |id| {
                        init_semantic_node(
                            &mut group_stack_d,
                            id,
                            NodeType::Stack,
                            SemanticTag::Section,
                            &["ae-doc-category-group", CLASS_STACK, CLASS_COL],
                        );
                    });
                    group_stack_d
                        .layout_style_mut()
                        .set_direction(layout_rust_proto::StackDirection::Vertical);
                    group_stack_d.layout_style_mut().set_gap(dp(4.0));

                    let mut group_stack_m = mobile_children.push_default();
                    with_prefixed_id("ae_sb_m_sec_", cat_idx, |id| {
                        init_semantic_node(
                            &mut group_stack_m,
                            id,
                            NodeType::Stack,
                            SemanticTag::Section,
                            &["ae-doc-category-group", CLASS_STACK, CLASS_COL],
                        );
                    });
                    group_stack_m
                        .layout_style_mut()
                        .set_direction(layout_rust_proto::StackDirection::Vertical);
                    group_stack_m.layout_style_mut().set_gap(dp(4.0));

                    let mut group_d_children = group_stack_d.children_mut();
                    let mut group_m_children = group_stack_m.children_mut();

                    {
                        let mut title_node_d = group_d_children.push_default();
                        init_sidebar_category_header(
                            &mut title_node_d,
                            "ae_sb_d_hdr_",
                            "ae_sb_d_ttl_",
                            "ae_sb_d_chv_",
                            cat_idx,
                            cat_title,
                        );
                    }
                    {
                        let mut title_node_m = group_m_children.push_default();
                        init_sidebar_category_header(
                            &mut title_node_m,
                            "ae_sb_m_hdr_",
                            "ae_sb_m_ttl_",
                            "ae_sb_m_chv_",
                            cat_idx,
                            cat_title,
                        );
                    }

                    let mut nav_list_d = group_d_children.push_default();
                    with_prefixed_id("ae_sb_d_nav_", cat_idx, |id| {
                        init_semantic_node(
                            &mut nav_list_d,
                            id,
                            NodeType::Stack,
                            SemanticTag::Nav,
                            &["ae-doc-sidebar-nav", CLASS_STACK, CLASS_COL],
                        );
                    });
                    nav_list_d
                        .layout_style_mut()
                        .set_direction(layout_rust_proto::StackDirection::Vertical);
                    nav_list_d.layout_style_mut().set_gap(dp(2.0));
                    bind_sidebar_category_nav_visibility(&mut nav_list_d, cat_idx);

                    let mut nav_list_m = group_m_children.push_default();
                    with_prefixed_id("ae_sb_m_nav_", cat_idx, |id| {
                        init_semantic_node(
                            &mut nav_list_m,
                            id,
                            NodeType::Stack,
                            SemanticTag::Nav,
                            &["ae-doc-sidebar-nav", CLASS_STACK, CLASS_COL],
                        );
                    });
                    nav_list_m
                        .layout_style_mut()
                        .set_direction(layout_rust_proto::StackDirection::Vertical);
                    nav_list_m.layout_style_mut().set_gap(dp(2.0));
                    bind_sidebar_category_nav_visibility(&mut nav_list_m, cat_idx);

                    let mut nav_d_children = nav_list_d.children_mut();
                    let mut nav_m_children = nav_list_m.children_mut();

                    if let Some(items) = cat.get(PROP_ITEMS).and_then(|i| i.as_array()) {
                        for (item_idx, item) in items.iter().enumerate() {
                            let (fname_str, explicit_title) = if let Some(s) = item.as_str() {
                                (s.to_string(), None)
                            } else if let Some(obj) = item.as_object() {
                                let f = obj
                                    .get("file")
                                    .or_else(|| obj.get("path"))
                                    .or_else(|| obj.get("slug"))
                                    .or_else(|| obj.get("name"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let t = obj
                                    .get("title")
                                    .or_else(|| obj.get("label"))
                                    .or_else(|| obj.get("sidebar_title"))
                                    .or_else(|| obj.get("nav_title"))
                                    .and_then(|v| v.as_str())
                                    .map(|v| v.to_string());
                                (f, t)
                            } else {
                                (String::new(), None)
                            };

                            if fname_str.is_empty() {
                                continue;
                            }
                            let fname = fname_str.as_str();
                            let slug = fname.trim_end_matches(".md");
                            let route = resolve_mount_route(fname, markdown_mounts);

                            let formatted_title = if let Some(et) = explicit_title {
                                et
                            } else if slug == "index" || slug == "README" {
                                "Overview".to_string()
                            } else {
                                let title_display = slug.replace('_', " ").replace('-', " ");
                                title_display
                                    .split_whitespace()
                                    .map(|w| {
                                        let mut c = w.chars();
                                        match c.next() {
                                            None => String::new(),
                                            Some(f) => {
                                                f.to_uppercase().collect::<String>() + c.as_str()
                                            }
                                        }
                                    })
                                    .collect::<Vec<String>>()
                                    .join(" ")
                            };

                            {
                                let mut link_d = nav_d_children.push_default();
                                with_prefixed_id2("ae_sb_d_lnk_", cat_idx, item_idx, |id| {
                                    init_nav_link_node(
                                        &mut link_d,
                                        id,
                                        &formatted_title,
                                        &route,
                                        true,
                                        ComponentVariant::Ghost,
                                        ComponentSize::Sm,
                                    );
                                });
                                bind_sidebar_link_active_route(&mut link_d, &route);
                            }
                            {
                                let mut link_m = nav_m_children.push_default();
                                with_prefixed_id2("ae_sb_m_lnk_", cat_idx, item_idx, |id| {
                                    init_mobile_drawer_link_node(
                                        &mut link_m,
                                        id,
                                        &formatted_title,
                                        &route,
                                        true,
                                        ComponentVariant::Ghost,
                                        ComponentSize::Sm,
                                    );
                                });
                                bind_sidebar_link_active_route(&mut link_m, &route);
                            }
                            flat_items.push((
                                cat_title.to_string(),
                                fname.to_string(),
                                route,
                                formatted_title,
                            ));
                        }
                    }
                }
            }
        }
    }

    let desktop_pb_bytes = desktop_sidebar.serialize().unwrap_or_default();
    let mobile_pb_bytes = mobile_drawer.serialize().unwrap_or_default();
    let desktop_lfh = aether_lfh::subtree_lfh(desktop_sidebar.as_view());
    let mobile_lfh = aether_lfh::subtree_lfh(mobile_drawer.as_view());

    desktop_sidebar.set_lfh(&desktop_lfh);
    mobile_drawer.set_lfh(&mobile_lfh);

    ImmutableDocSidebar {
        desktop_sidebar,
        mobile_drawer,
        desktop_pb_bytes,
        mobile_pb_bytes,
        desktop_lfh,
        mobile_lfh,
        flat_items,
    }
}

pub(super) fn populate_nav_ctx_from_flat_items(
    flat_items: &[(String, String, String, String)],
    nav_ctx: &mut NavContext<'_>,
) {
    let cur_f = nav_ctx.current_file;
    let cur_r = nav_ctx.current_route;

    if let Some(curr_idx) = flat_items.iter().position(|(_, fname, route, _)| {
        let clean_item_route = route.trim_end_matches(".md").trim_end_matches(".html");
        if fname == cur_f || clean_item_route == cur_r {
            return true;
        }
        let stem = fname.trim_end_matches(".md");
        cur_r.len() > stem.len()
            && cur_r.ends_with(stem)
            && cur_r.as_bytes()[cur_r.len() - stem.len() - 1] == b'/'
    }) {
        if curr_idx > 0 {
            nav_ctx.prev_item =
                Some((flat_items[curr_idx - 1].2.clone(), flat_items[curr_idx - 1].3.clone()));
            nav_ctx.prev_category = flat_items[curr_idx - 1].0.clone();
        }
        if curr_idx + 1 < flat_items.len() {
            nav_ctx.next_item =
                Some((flat_items[curr_idx + 1].2.clone(), flat_items[curr_idx + 1].3.clone()));
            nav_ctx.next_category = flat_items[curr_idx + 1].0.clone();
        }
        nav_ctx.current_category = flat_items[curr_idx].0.clone();
        nav_ctx.active_route = flat_items[curr_idx].2.clone();
    } else if !flat_items.is_empty() && !cur_r.is_empty() {
        nav_ctx.active_route = cur_r.to_string();
    }
}

/// Builds the Left Navigation Sidebar (Desktop sticky rail + Mobile drawer content).
/// Maintains a 100% identical UINode subtree across all pages in the mount.
pub fn build_doc_sidebar(
    docs_manifest: Option<&DocsManifest>,
    markdown_mounts: &[Value],
    nav_ctx: &mut NavContext<'_>,
    meta: &DocMetadata,
) -> (UINode, UINode) {
    let mut sidebar = build_immutable_doc_sidebar(
        docs_manifest,
        markdown_mounts,
        nav_ctx.home_route,
        nav_ctx.exit_label,
        nav_ctx.mount_route,
    );

    populate_nav_ctx_from_flat_items(&sidebar.flat_items, nav_ctx);

    if is_rtl_doc(meta) {
        apply_rtl_drawer_side_mut(&mut sidebar.mobile_drawer.as_mut());
    }

    (sidebar.desktop_sidebar, sidebar.mobile_drawer)
}
