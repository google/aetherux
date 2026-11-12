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

//! The docs top navigation bar.

use super::*;

/// Header brand configuration for the documentation top navigation bar.
#[derive(Debug, Clone, Default)]
pub(crate) struct DocBrandConfig<'a> {
    pub home_route: &'a str,
    pub mount_route: &'a str,
    pub current_route: &'a str,
    pub product_name: &'a str,
    pub docs_title: &'a str,
    pub logo_light: &'a str,
    pub logo_dark: &'a str,
    pub logo_width: f32,
    pub logo_height: f32,
}

/// Resolves the documentation header title, allowing optional per-locale override via
/// `aether.docs.title` in the active `DocChrome` catalog.
pub(crate) fn resolve_docs_title(configured_title: &str) -> String {
    let localized = ACTIVE_CHROME.with(|cell| {
        cell.borrow()
            .as_ref()
            .and_then(|c| c.strings.get("aether.docs.title"))
            .filter(|v| !v.is_empty())
            .cloned()
    });
    localized.unwrap_or_else(|| configured_title.to_string())
}

/// Populates the Top Navigation Header in-place on `nav_bar`.
pub(crate) fn init_doc_top_nav(
    nav_bar: &mut UINodeMut<'_>,
    home_route: &str,
    product_name: &str,
    _exit_label: &str,
) {
    let brand = DocBrandConfig {
        home_route,
        mount_route: "/docs",
        current_route: "/docs",
        product_name,
        docs_title: "",
        logo_light: "",
        logo_dark: "",
        logo_width: 0.0,
        logo_height: 0.0,
    };
    init_doc_top_nav_with_brand(nav_bar, &brand);
}

/// Populates the Top Navigation Header in-place on `nav_bar` with optional logo lockup and
/// documentation section title.
pub(crate) fn init_doc_top_nav_with_brand(nav_bar: &mut UINodeMut<'_>, brand: &DocBrandConfig<'_>) {
    init_semantic_node(
        nav_bar,
        "ae_doc_nav_bar",
        NodeType::Stack,
        SemanticTag::Header,
        &["ae-doc-nav-bar"],
    );
    nav_bar.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    nav_bar
        .layout_style_mut()
        .set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween);
    nav_bar.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);

    let mut nav_children = nav_bar.children_mut();

    // Left side: Hamburger drawer button + Brand group
    {
        let mut nav_left = nav_children.push_default();
        init_node(&mut nav_left, "ae_doc_nav_left", NodeType::Stack, &["ae-doc-nav-left"]);
        nav_left.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
        nav_left.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
        nav_left.layout_style_mut().set_gap(dp(8.0));

        let mut left_children = nav_left.children_mut();

        // Hamburger button toggling mobile drawer
        {
            let mut hamburger = left_children.push_default();
            init_button_base(
                &mut hamburger,
                "ae_doc_hamburger",
                "☰",
                ComponentVariant::Ghost,
                ComponentSize::Sm,
            );
            hamburger.class_selectors_mut().push("ae-doc-hamburger");
            hamburger.set_a11y_label(&chrome_label("aether.docs.toggle_navigation"));
            push_tap_toggle_state(&mut hamburger, DRAWER_OPEN_STATE_KEY);
        }

        // Brand logo (or fallback app text link) + optional docs title link
        {
            let mut brand_group = left_children.push_default();
            init_node(
                &mut brand_group,
                "ae_doc_brand_group",
                NodeType::Stack,
                &["ae-doc-brand-group"],
            );
            brand_group
                .layout_style_mut()
                .set_direction(layout_rust_proto::StackDirection::Horizontal);
            brand_group.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
            let has_logo = !brand.logo_light.is_empty() || !brand.logo_dark.is_empty();
            let has_docs_title = !brand.docs_title.is_empty();
            if has_logo || has_docs_title {
                brand_group.layout_style_mut().set_gap(dp(10.0));
            }

            let mut brand_children = brand_group.children_mut();
            let mut brand_link = brand_children.push_default();
            if has_logo {
                init_semantic_node(
                    &mut brand_link,
                    "ae_doc_brand_app",
                    NodeType::Stack,
                    SemanticTag::A,
                    &["ae-doc-brand-link"],
                );
                brand_link
                    .layout_style_mut()
                    .set_direction(layout_rust_proto::StackDirection::Horizontal);
                brand_link.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
                brand_link.set_url(brand.home_route);
                brand_link.set_a11y_role("link");
                brand_link.set_a11y_label(brand.product_name);
                push_tap_navigate(&mut brand_link, brand.home_route);

                let mut link_children = brand_link.children_mut();
                let mut logo_img = link_children.push_default();
                init_semantic_node(
                    &mut logo_img,
                    "ae_doc_brand_logo",
                    NodeType::Image,
                    SemanticTag::Img,
                    &["ae-doc-brand-logo"],
                );
                logo_img.set_image_alt(brand.product_name);
                let h = if brand.logo_height > 0.0 { brand.logo_height } else { 24.0 };
                let w = if brand.logo_width > 0.0 { brand.logo_width } else { h };
                {
                    let mut ls = logo_img.layout_style_mut();
                    ls.set_width(dp(w));
                    ls.set_height(dp(h));
                    ls.set_flex_shrink(0.0);
                }
                if !brand.logo_light.is_empty()
                    && !brand.logo_dark.is_empty()
                    && brand.logo_light != brand.logo_dark
                {
                    let mut bindings = logo_img.state_bindings_mut();
                    let mut binding = bindings.push_default();
                    binding.set_field(layout_rust_proto::BindingField::Url);
                    let mut ast = binding.ast_mut();
                    let mut ternary = ast.call_expr_mut();
                    ternary.set_function("_?_:_");
                    let mut args = ternary.args_mut();
                    {
                        let mut cond = args.push_default();
                        let mut eq_call = cond.call_expr_mut();
                        eq_call.set_function("_==_");
                        let mut eq_args = eq_call.args_mut();
                        {
                            let mut lhs = eq_args.push_default();
                            lhs.ident_expr_mut().set_name("sys.theme");
                        }
                        {
                            let mut rhs = eq_args.push_default();
                            rhs.const_expr_mut().set_string_value("dark");
                        }
                    }
                    {
                        let mut then_arg = args.push_default();
                        then_arg.const_expr_mut().set_string_value(brand.logo_dark);
                    }
                    {
                        let mut else_arg = args.push_default();
                        else_arg.const_expr_mut().set_string_value(brand.logo_light);
                    }
                } else {
                    let single_url = if !brand.logo_light.is_empty() {
                        brand.logo_light
                    } else {
                        brand.logo_dark
                    };
                    logo_img.set_url(single_url);
                }
            } else {
                init_nav_link_node(
                    &mut brand_link,
                    "ae_doc_brand_app",
                    brand.product_name,
                    brand.home_route,
                    false,
                    ComponentVariant::Unspecified,
                    ComponentSize::Unspecified,
                );
                brand_link.class_selectors_mut().push("ae-doc-brand-link");
            }

            if has_docs_title {
                let mut title_link = brand_children.push_default();
                init_nav_link_node(
                    &mut title_link,
                    "ae_doc_brand_title",
                    brand.docs_title,
                    brand.mount_route,
                    false,
                    ComponentVariant::Unspecified,
                    ComponentSize::Unspecified,
                );
                title_link.class_selectors_mut().push("ae-doc-brand-title");
            }
        }
    }

    // Right side: Language picker + Copy Markdown URL + Theme toggle + Search trigger button
    {
        let mut nav_right = nav_children.push_default();
        init_node(&mut nav_right, "ae_doc_nav_right", NodeType::Stack, &["ae-doc-nav-right"]);
        nav_right.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
        nav_right.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
        nav_right.layout_style_mut().set_gap(dp(4.0));

        let mut right_children = nav_right.children_mut();
        {
            let mut lang_picker = right_children.push_default();
            init_semantic_node(
                &mut lang_picker,
                "ae_doc_lang_picker",
                NodeType::Picker,
                SemanticTag::Select,
                &["ae-doc-lang-picker"],
            );
            lang_picker.set_variant(ComponentVariant::Ghost);
            lang_picker.set_size(ComponentSize::Sm);
            lang_picker.set_a11y_label("Language");
            lang_picker.set_text_value(chrome_locale());
            {
                let mut options = lang_picker.select_options_mut();
                for (val, label) in
                    [("en", "🌐 EN"), ("es", "🌐 ES"), ("ar", "🌐 AR"), ("ja", "🌐 JA")]
                {
                    let mut opt = options.push_default();
                    opt.set_label(label);
                    opt.set_value(val);
                }
            }
            {
                let mut actions = lang_picker.actions_mut();
                let mut action = actions.push_default();
                action.set_trigger("onChange");
                let mut commands = action.commands_mut();
                let mut cmd = commands.push_default();
                cmd.set_type(CommandType::SetLocale);
                cmd.set_locale_params_mut()
                    .locale_expr_mut()
                    .ident_expr_mut()
                    .set_name("$event.value");
            }
        }
        {
            let mut copy_md_btn = right_children.push_default();
            let base_route = if !brand.current_route.is_empty() {
                brand.current_route
            } else if !brand.mount_route.is_empty() {
                brand.mount_route
            } else {
                "/docs"
            };
            let clean_route = if base_route.starts_with('/') {
                base_route.to_string()
            } else {
                format!("/{base_route}")
            };
            let loc = chrome_locale();
            let md_url = if loc != "en"
                && clean_route != format!("/{loc}")
                && !clean_route.starts_with(&format!("/{loc}/"))
            {
                if clean_route == "/" {
                    format!("/{loc}?format=md")
                } else {
                    format!("/{loc}{clean_route}?format=md")
                }
            } else {
                format!("{clean_route}?format=md")
            };
            init_link_icon_button(
                &mut copy_md_btn,
                "ae_doc_copy_md_btn",
                &md_url,
                COPIED_PAGE_MD_STATE_KEY,
            );
            copy_md_btn.class_selectors_mut().push("ae-doc-search-btn");
            copy_md_btn.set_size(ComponentSize::Sm);
            let copy_md_label = chrome_label("aether.docs.copy_markdown_url");
            copy_md_btn.set_node_title(&copy_md_label);
            copy_md_btn.set_a11y_label(&copy_md_label);
        }
        {
            let mut theme_btn = right_children.push_default();
            init_node(
                &mut theme_btn,
                "ae_doc_theme_toggle",
                NodeType::Button,
                &["ae-doc-search-btn"],
            );
            theme_btn.set_variant(ComponentVariant::Ghost);
            theme_btn.set_size(ComponentSize::Sm);
            let toggle_theme_label = chrome_label("aether.docs.toggle_theme");
            theme_btn.set_node_title(&toggle_theme_label);
            theme_btn.set_a11y_label(&toggle_theme_label);
            {
                let mut btn_children = theme_btn.children_mut();
                // Moon icon (shown when sys.theme != "dark")
                {
                    let mut moon_icon = btn_children.push_default();
                    init_node(&mut moon_icon, "ae_doc_theme_icon_moon", NodeType::Svg, &[]);
                    {
                        let mut ls = moon_icon.layout_style_mut();
                        ls.set_width(dp(16.0));
                        ls.set_height(dp(16.0));
                    }
                    {
                        let mut bindings = moon_icon.state_bindings_mut();
                        let mut binding = bindings.push_default();
                        binding.set_field(layout_rust_proto::BindingField::ConditionalRender);
                        let mut ast = binding.ast_mut();
                        let mut call = ast.call_expr_mut();
                        call.set_function("_!=_");
                        let mut args = call.args_mut();
                        args.push_default().ident_expr_mut().set_name("sys.theme");
                        args.push_default().const_expr_mut().set_string_value("dark");
                    }
                    let mut root_svg = moon_icon.svg_element_mut();
                    root_svg.set_type(SvgElementType::Svg);
                    root_svg.set_view_box("0 0 24 24");
                    let mut svg_children = root_svg.children_mut();
                    let mut path = svg_children.push_default();
                    path.set_type(SvgElementType::Path);
                    path.d_mut()
                        .const_expr_mut()
                        .set_string_value("M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z");
                    path.fill_mut().const_expr_mut().set_string_value("none");
                    path.stroke_mut().const_expr_mut().set_string_value("currentColor");
                    path.stroke_width_mut().const_expr_mut().set_double_value(2.0);
                    path.set_stroke_linecap(SvgStrokeLinecap::Round);
                    path.set_stroke_linejoin(SvgStrokeLinejoin::Round);
                }
                // Sun icon (shown when sys.theme == "dark")
                {
                    let mut sun_icon = btn_children.push_default();
                    init_node(&mut sun_icon, "ae_doc_theme_icon_sun", NodeType::Svg, &[]);
                    {
                        let mut ls = sun_icon.layout_style_mut();
                        ls.set_width(dp(16.0));
                        ls.set_height(dp(16.0));
                    }
                    {
                        let mut bindings = sun_icon.state_bindings_mut();
                        let mut binding = bindings.push_default();
                        binding.set_field(layout_rust_proto::BindingField::ConditionalRender);
                        let mut ast = binding.ast_mut();
                        let mut call = ast.call_expr_mut();
                        call.set_function("_==_");
                        let mut args = call.args_mut();
                        args.push_default().ident_expr_mut().set_name("sys.theme");
                        args.push_default().const_expr_mut().set_string_value("dark");
                    }
                    let mut root_svg = sun_icon.svg_element_mut();
                    root_svg.set_type(SvgElementType::Svg);
                    root_svg.set_view_box("0 0 24 24");
                    let mut svg_children = root_svg.children_mut();
                    {
                        let mut circle = svg_children.push_default();
                        circle.set_type(SvgElementType::Circle);
                        circle.cx_mut().const_expr_mut().set_double_value(12.0);
                        circle.cy_mut().const_expr_mut().set_double_value(12.0);
                        circle.r_mut().const_expr_mut().set_double_value(5.0);
                        circle.fill_mut().const_expr_mut().set_string_value("none");
                        circle.stroke_mut().const_expr_mut().set_string_value("currentColor");
                        circle.stroke_width_mut().const_expr_mut().set_double_value(2.0);
                    }
                    {
                        let mut rays = svg_children.push_default();
                        rays.set_type(SvgElementType::Path);
                        rays.d_mut().const_expr_mut().set_string_value(
                            "M12 1v2M12 21v2M4.22 4.22l1.42 1.42M18.36 18.36l1.42 1.42M1 12h2M21 12h2M4.22 19.78l1.42-1.42M18.36 5.64l1.42-1.42",
                        );
                        rays.fill_mut().const_expr_mut().set_string_value("none");
                        rays.stroke_mut().const_expr_mut().set_string_value("currentColor");
                        rays.stroke_width_mut().const_expr_mut().set_double_value(2.0);
                        rays.set_stroke_linecap(SvgStrokeLinecap::Round);
                        rays.set_stroke_linejoin(SvgStrokeLinejoin::Round);
                    }
                }
            }
            {
                let mut actions = theme_btn.actions_mut();
                let mut act = actions.push_default();
                act.set_trigger(TRIGGER_TAP);
                let mut cmds = act.commands_mut();
                let mut cmd = cmds.push_default();
                cmd.set_type(CommandType::SetState);
                let mut params = cmd.set_state_params_mut();
                params.set_key("sys.theme");
                let mut val_expr = params.value_expr_mut();
                let mut ternary = val_expr.call_expr_mut();
                ternary.set_function("_?_:_");
                let mut t_args = ternary.args_mut();
                {
                    let mut cond = t_args.push_default();
                    let mut eq_call = cond.call_expr_mut();
                    eq_call.set_function("_==_");
                    let mut eq_args = eq_call.args_mut();
                    eq_args.push_default().ident_expr_mut().set_name("sys.theme");
                    eq_args.push_default().const_expr_mut().set_string_value("dark");
                }
                t_args.push_default().const_expr_mut().set_string_value("light");
                t_args.push_default().const_expr_mut().set_string_value("dark");
            }
        }
        let mut search_btn = right_children.push_default();
        init_node(
            &mut search_btn,
            "ae_doc_search_trigger",
            NodeType::Button,
            &["ae-doc-search-btn"],
        );
        search_btn.set_variant(ComponentVariant::Ghost);
        search_btn.set_size(ComponentSize::Sm);
        search_btn.set_node_title(&chrome_label("aether.docs.search"));
        search_btn.set_a11y_label(&chrome_label("aether.docs.search_label"));
        {
            let mut btn_children = search_btn.children_mut();
            let mut search_icon = btn_children.push_default();
            init_node(&mut search_icon, "ae_doc_search_trigger_icon", NodeType::Svg, &[]);
            {
                let mut ls = search_icon.layout_style_mut();
                ls.set_width(dp(16.0));
                ls.set_height(dp(16.0));
            }
            let mut root_svg = search_icon.svg_element_mut();
            root_svg.set_type(SvgElementType::Svg);
            root_svg.set_view_box("0 0 24 24");
            let mut svg_children = root_svg.children_mut();
            {
                let mut circle = svg_children.push_default();
                circle.set_type(SvgElementType::Circle);
                circle.cx_mut().const_expr_mut().set_double_value(11.0);
                circle.cy_mut().const_expr_mut().set_double_value(11.0);
                circle.r_mut().const_expr_mut().set_double_value(8.0);
                circle.fill_mut().const_expr_mut().set_string_value("none");
                circle.stroke_mut().const_expr_mut().set_string_value("currentColor");
                circle.stroke_width_mut().const_expr_mut().set_double_value(2.0);
            }
            {
                let mut line = svg_children.push_default();
                line.set_type(SvgElementType::Line);
                line.x1_mut().const_expr_mut().set_double_value(21.0);
                line.y1_mut().const_expr_mut().set_double_value(21.0);
                line.x2_mut().const_expr_mut().set_double_value(16.65);
                line.y2_mut().const_expr_mut().set_double_value(16.65);
                line.stroke_mut().const_expr_mut().set_string_value("currentColor");
                line.stroke_width_mut().const_expr_mut().set_double_value(2.0);
                line.set_stroke_linecap(SvgStrokeLinecap::Round);
            }
        }
        push_tap_set_bool_state(&mut search_btn, SEARCH_MODAL_OPEN_STATE_KEY, true);
    }
}

/// Builds the Top Navigation Header as a standard horizontal Stack.
pub fn build_doc_top_nav(home_route: &str, product_name: &str, exit_label: &str) -> UINode {
    let mut nav_bar = UINode::new();
    init_doc_top_nav(&mut nav_bar.as_mut(), home_route, product_name, exit_label);
    nav_bar
}
