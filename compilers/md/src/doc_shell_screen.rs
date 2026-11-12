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

//! Assembling a declarative docs screen.

use super::*;

/// Assembles the complete declarative Documentation Screen root node.
pub fn assemble_declarative_doc_screen(
    article_body_nodes: Vec<UINode>,
    meta: &DocMetadata,
    current_file: Option<&str>,
    current_route: Option<&str>,
    docs_manifest: Option<&DocsManifest>,
    app_name: &str,
    markdown_mounts: &[Value],
) -> UINode {
    assemble_declarative_doc_screen_with_sidebar(
        article_body_nodes,
        meta,
        current_file,
        current_route,
        None,
        docs_manifest,
        app_name,
        markdown_mounts,
    )
}

/// Assembles the complete declarative Documentation Screen root node using a zero-copy reference to
/// an immutable sidebar.
pub fn assemble_declarative_doc_screen_with_sidebar(
    article_body_nodes: Vec<UINode>,
    meta: &DocMetadata,
    current_file: Option<&str>,
    current_route: Option<&str>,
    prebuilt_sidebar: Option<&ImmutableDocSidebar>,
    docs_manifest: Option<&DocsManifest>,
    app_name: &str,
    markdown_mounts: &[Value],
) -> UINode {
    let mut root = UINode::new();
    let mut meta_clone = meta.clone();
    let reserve_mobile_toc = !meta_clone.headings.is_empty();
    assemble_declarative_doc_screen_into_root(
        &mut root.as_mut(),
        &mut meta_clone,
        reserve_mobile_toc,
        current_file,
        current_route,
        prebuilt_sidebar,
        docs_manifest,
        app_name,
        markdown_mounts,
        |article_container, _| {
            for node in article_body_nodes {
                article_container.children_mut().push(node);
            }
        },
    );
    root
}

/// Single-arena in-place builder for the entire declarative Documentation Screen root node.
/// Constructs the shell, header, TOC, and `#content` article container directly on `root`'s arena.
pub fn assemble_declarative_doc_screen_into_root<F>(
    root: &mut UINodeMut<'_>,
    meta: &mut DocMetadata,
    reserve_mobile_toc: bool,
    current_file: Option<&str>,
    current_route: Option<&str>,
    prebuilt_sidebar: Option<&ImmutableDocSidebar>,
    docs_manifest: Option<&DocsManifest>,
    app_name: &str,
    markdown_mounts: &[Value],
    populate_article: F,
) where
    F: FnOnce(&mut UINodeMut<'_>, &mut DocMetadata),
{
    let cur_f = current_file.unwrap_or("");
    let raw_route = current_route.unwrap_or(cur_f);
    let mut resolved_route = resolve_mount_route(raw_route, markdown_mounts);

    let mut mount_route_str: &str = "/docs";
    let mut home_route_str: &str = "/";
    let mut product_name_str: &str = if app_name.is_empty() { "Aether" } else { app_name };
    let mut docs_label_str: &str = "Docs";
    let mut docs_title_raw: &str = "";
    let owned_logo_light: String;
    let owned_logo_dark: String;
    let mut logo_light_str: &str = "";
    let mut logo_dark_str: &str = "";
    let mut logo_width_val: f32 = 0.0;
    let mut logo_height_val: f32 = 0.0;
    let mut custom_exit_label: Option<&str> = None;

    if let Some(manifest) = docs_manifest {
        if !manifest.mount_route.is_empty() {
            mount_route_str = &manifest.mount_route;
        }
        if !manifest.home_route.is_empty() {
            home_route_str = &manifest.home_route;
        }
        if !manifest.product_name.is_empty() {
            product_name_str = &manifest.product_name;
        } else if !manifest.app_name.is_empty() {
            product_name_str = &manifest.app_name;
        }
        if !manifest.docs_label.is_empty() {
            docs_label_str = &manifest.docs_label;
        }
        if !manifest.docs_title.is_empty() {
            docs_title_raw = &manifest.docs_title;
        }
        if !manifest.logo_light.is_empty() || !manifest.logo_dark.is_empty() {
            logo_light_str = &manifest.logo_light;
            logo_dark_str = &manifest.logo_dark;
            logo_width_val = manifest.logo_width;
            logo_height_val = manifest.logo_height;
        }
        if !manifest.exit_label.is_empty() {
            custom_exit_label = Some(&manifest.exit_label);
        }
    }
    if let Some(mount) = markdown_mounts.first() {
        if docs_manifest.is_none() {
            if let Some(r) = mount.get("route").and_then(|r| r.as_str()) {
                mount_route_str = r;
            }
            if let Some(hr) = mount.get("home_route").and_then(|r| r.as_str()) {
                home_route_str = hr;
            }
            if let Some(pn) = mount.get("product_name").and_then(|r| r.as_str()) {
                product_name_str = pn;
            }
            if let Some(dl) = mount.get("docs_label").and_then(|r| r.as_str()) {
                docs_label_str = dl;
            }
            if let Some(el) = mount.get("exit_label").and_then(|r| r.as_str()) {
                custom_exit_label = Some(el);
            }
        }
        if docs_title_raw.is_empty() {
            if let Some(dt) = mount
                .get("title")
                .or_else(|| mount.get("docs_title"))
                .and_then(|r| r.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                docs_title_raw = dt;
            }
        }
        if logo_light_str.is_empty() && logo_dark_str.is_empty() {
            if let Some((ll, ld, lw, lh)) = crate::compiler::parse_mount_logo(mount) {
                owned_logo_light = ll;
                owned_logo_dark = ld;
                logo_light_str = &owned_logo_light;
                logo_dark_str = &owned_logo_dark;
                logo_width_val = lw;
                logo_height_val = lh;
            }
        }
    }

    let resolved_docs_title = resolve_docs_title(docs_title_raw);

    let file_stem = cur_f.trim_start_matches('/').trim_end_matches(".md").trim_end_matches(".html");
    if resolved_route == mount_route_str
        && !file_stem.is_empty()
        && file_stem != "index"
        && file_stem != "README"
    {
        resolved_route = format!("{}/{file_stem}", mount_route_str.trim_end_matches('/'));
    }

    let owned_exit_label;
    let exit_label_str: &str = match custom_exit_label {
        Some(el) => el,
        None => {
            owned_exit_label = format!("Back to {product_name_str}");
            &owned_exit_label
        }
    };

    let mut nav_ctx = NavContext {
        home_route: home_route_str,
        mount_route: mount_route_str,
        product_name: product_name_str,
        docs_label: docs_label_str,
        exit_label: exit_label_str,
        current_file: cur_f,
        current_route: &resolved_route,
        active_route: String::new(),
        current_category: "Documentation".to_string(),
        prev_item: None,
        next_item: None,
        prev_category: String::new(),
        next_category: String::new(),
    };

    // 1. Root container
    init_node(root, ID_ROOT, NodeType::Stack, &[CLASS_SCREEN]);
    root.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    root.layout_style_mut().set_width(pct(100.0));
    root.layout_style_mut().set_height(pct(100.0));

    let mut root_children = root.children_mut();

    // 2. Top Navigation Bar
    {
        let mut top_nav = root_children.push_default();
        let brand_cfg = DocBrandConfig {
            home_route: home_route_str,
            mount_route: mount_route_str,
            current_route: &resolved_route,
            product_name: product_name_str,
            docs_title: &resolved_docs_title,
            logo_light: logo_light_str,
            logo_dark: logo_dark_str,
            logo_width: logo_width_val,
            logo_height: logo_height_val,
        };
        init_doc_top_nav_with_brand(&mut top_nav, &brand_cfg);
    }

    // 3. Resolve Sidebar & NavContext
    let is_empty_sidebar =
        prebuilt_sidebar.is_none() && docs_manifest.is_none() && markdown_mounts.is_empty();
    let owned_sidebar_pair = if let Some(sidebar) = prebuilt_sidebar {
        populate_nav_ctx_from_flat_items(&sidebar.flat_items, &mut nav_ctx);
        None
    } else if is_empty_sidebar {
        None
    } else {
        Some(build_doc_sidebar(docs_manifest, markdown_mounts, &mut nav_ctx, meta))
    };

    // 4 & 5. 3-Column Layout Shell Container + Center Article Main Container
    {
        let mut layout_shell = root_children.push_default();
        init_node(&mut layout_shell, "ae_doc_layout", NodeType::Stack, &["ae-doc-layout"]);
        layout_shell
            .layout_style_mut()
            .set_direction(layout_rust_proto::StackDirection::Horizontal);
        layout_shell.layout_style_mut().set_gap(dp(24.0));

        let mut shell_children = layout_shell.children_mut();

        // 4a. Desktop Sidebar (Child 0 of layout_shell)
        let num_sidebar_categories = if let Some(sidebar) = prebuilt_sidebar {
            let count = sidebar.desktop_sidebar.children().len();
            shell_children.push(sidebar.desktop_sidebar.clone());
            count
        } else if is_empty_sidebar {
            let mut d_sidebar = shell_children.push_default();
            init_empty_desktop_sidebar(&mut d_sidebar);
            0
        } else if let Some((ref d_sidebar, _)) = owned_sidebar_pair {
            let count = d_sidebar.children().len();
            shell_children.push(d_sidebar.clone());
            count
        } else {
            0
        };
        for cat_idx in 0..num_sidebar_categories {
            let key = format!("__ae_doc_sidebar_group_{cat_idx}");
            if !meta.initial_state.iter().any(|(k, _)| k == &key) {
                meta.initial_state.push((key, "true".to_string()));
            }
        }
        if !nav_ctx.active_route.is_empty()
            && !meta.initial_state.iter().any(|(k, _)| k == ACTIVE_ROUTE_STATE_KEY)
        {
            meta.initial_state
                .push((ACTIVE_ROUTE_STATE_KEY.to_string(), nav_ctx.active_route.clone()));
        }

        // 4b. Main Article Container (Child 1 of layout_shell)
        {
            let mut main_article = shell_children.push_default();
            init_semantic_node(
                &mut main_article,
                "ae_doc_main",
                NodeType::Stack,
                SemanticTag::Main,
                &[CLASS_DOC_MAIN],
            );
            main_article
                .layout_style_mut()
                .set_direction(layout_rust_proto::StackDirection::Vertical);
            main_article.layout_style_mut().set_gap(dp(16.0));

            let mut main_children = main_article.children_mut();

            // Breadcrumbs (Child 0 of main_article)
            {
                let mut breadcrumbs = main_children.push_default();
                init_node(
                    &mut breadcrumbs,
                    "ae_doc_breadcrumbs",
                    NodeType::Stack,
                    &["ae-doc-breadcrumbs"],
                );
                breadcrumbs
                    .layout_style_mut()
                    .set_direction(layout_rust_proto::StackDirection::Horizontal);
                breadcrumbs.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
                breadcrumbs.layout_style_mut().set_gap(dp(6.0));

                let mut bc_children = breadcrumbs.children_mut();
                {
                    let mut docs_link = bc_children.push_default();
                    init_nav_link_node(
                        &mut docs_link,
                        "",
                        docs_label_str,
                        mount_route_str,
                        false,
                        ComponentVariant::Unspecified,
                        ComponentSize::Unspecified,
                    );
                    docs_link.class_selectors_mut().push("ae-doc-helper");
                    docs_link.class_selectors_mut().push("ae-doc-link");
                }
                {
                    let mut separator = bc_children.push_default();
                    init_text_node(&mut separator, "", "/", &["ae-doc-helper"]);
                }
                {
                    let mut cat_text = bc_children.push_default();
                    init_text_node(
                        &mut cat_text,
                        "",
                        &nav_ctx.current_category,
                        &["ae-doc-helper"],
                    );
                }
            }

            // Page Header (Child 1 of main_article: Title + Description + Tags)
            {
                let mut page_header = main_children.push_default();
                init_node(
                    &mut page_header,
                    "ae_doc_page_header",
                    NodeType::Stack,
                    &["ae-doc-page-header"],
                );
                page_header
                    .layout_style_mut()
                    .set_direction(layout_rust_proto::StackDirection::Vertical);
                page_header.layout_style_mut().set_gap(dp(8.0));

                let mut ph_children = page_header.children_mut();
                {
                    let mut title_node = ph_children.push_default();
                    init_semantic_text_node(
                        &mut title_node,
                        "ae_doc_page_title",
                        &meta.title,
                        SemanticTag::H1,
                        &["ae-doc-page-title"],
                    );
                    title_node.set_a11y_heading_level(1);
                }

                if !meta.description.is_empty() {
                    let mut desc_node = ph_children.push_default();
                    init_semantic_text_node(
                        &mut desc_node,
                        "",
                        &meta.description,
                        SemanticTag::P,
                        &["ae-doc-page-desc"],
                    );
                }

                if !meta.tags.is_empty() {
                    let mut tags_box = ph_children.push_default();
                    init_node(&mut tags_box, "", NodeType::Stack, &["ae-doc-tags"]);
                    tags_box
                        .layout_style_mut()
                        .set_direction(layout_rust_proto::StackDirection::Horizontal);
                    tags_box.layout_style_mut().set_gap(dp(6.0));
                    let mut tags_children = tags_box.children_mut();
                    for tag in &meta.tags {
                        let mut tag_pill = tags_children.push_default();
                        with_hash_anchor(tag, |tag_str| {
                            init_text_node(
                                &mut tag_pill,
                                "",
                                tag_str,
                                &["ae-doc-tag", "ae-badge", "ae-badge-primary", "ae-badge-sm"],
                            );
                        });
                    }
                }
            }

            // Mobile Table of Contents slot (Child 2 of main_article when headings exist)
            if reserve_mobile_toc {
                let _ = main_children.push_default();
            }

            // Article Content Body (Parsed Markdown AST Nodes inside .ae-doc-body / .markdown-body)
            {
                let mut article_container = main_children.push_default();
                init_semantic_node(
                    &mut article_container,
                    "content",
                    NodeType::Stack,
                    SemanticTag::Article,
                    &["ae-doc-body", "markdown-body"],
                );
                article_container
                    .layout_style_mut()
                    .set_direction(layout_rust_proto::StackDirection::Vertical);
                article_container.layout_style_mut().set_gap(dp(12.0));
                populate_article(&mut article_container, meta);
            }

            // Sync page header title if an H1 inside the markdown body updated `meta.title`
            if let Some(mut page_header_mut) = main_children.get_mut(1) {
                let mut ph_children = page_header_mut.children_mut();
                if let Some(mut title_mut) = ph_children.get_mut(0) {
                    if title_mut.text_value().to_str().unwrap_or("") != meta.title {
                        title_mut.set_text_value(&meta.title);
                    }
                }
            }

            // Populate reserved Mobile Table of Contents now that `meta.headings` is finalized
            if reserve_mobile_toc && !meta.headings.is_empty() {
                if let Some(mut mobile_toc_mut) = main_children.get_mut(2) {
                    init_doc_mobile_toc(&mut mobile_toc_mut, &meta.headings);
                }
            }

            // Footer Navigation Cards
            if nav_ctx.prev_item.is_some() || nav_ctx.next_item.is_some() {
                let mut footer_nav = main_children.push_default();
                init_doc_footer_nav(
                    &mut footer_nav,
                    nav_ctx.prev_item.as_ref(),
                    nav_ctx.next_item.as_ref(),
                    &nav_ctx.prev_category,
                    &nav_ctx.next_category,
                    is_rtl_doc(meta),
                );
            }
        }

        // 4c. Desktop Right TOC (Child 2 of layout_shell when headings exist)
        if !meta.headings.is_empty() {
            let mut desktop_toc = shell_children.push_default();
            init_doc_desktop_toc(&mut desktop_toc, &meta.headings);
        }
    }

    // 6. Mobile Drawer (hidden on desktop, active on mobile)
    let is_rtl = is_rtl_doc(meta);
    if let Some(sidebar) = prebuilt_sidebar {
        let mut m_drawer = sidebar.mobile_drawer.clone();
        if is_rtl {
            apply_rtl_drawer_side_mut(&mut m_drawer.as_mut());
        }
        root_children.push(m_drawer);
    } else if is_empty_sidebar {
        let mut m_drawer = root_children.push_default();
        init_empty_mobile_drawer(&mut m_drawer, is_rtl);
    } else if let Some((_, m_drawer)) = owned_sidebar_pair {
        root_children.push(m_drawer);
    }

    // 7. Search Dialog Modal
    {
        let mut search_modal = root_children.push_default();
        init_doc_search_modal(&mut search_modal);
    }
}
