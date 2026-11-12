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

//! 2D graphics lowering: `<svg>` / `<Svg>` vector subtrees (including 120Hz
//! `<animate>` / `<animateTransform>` and reactive attributes) and `<canvas>` /
//! `<Canvas>` 120Hz procedural 2D canvases (`NodeType::Canvas`, `Canvas2DConfig`).

use super::*;
use layout_rust_proto::{SvgCalcMode, SvgTransformType};

/// Parses a SMIL timecount value (`1.5s`, `250ms`, `2min`, `0.5h`, or bare
/// seconds) to whole milliseconds, rounded. Kept in step with
/// `parseSvgDurationMs` in the Kotlin compiler so both lower the same `dur` /
/// `begin` to the same proto.
fn parse_smil_time_ms(s: &str) -> Option<i32> {
    let trimmed = s.trim();
    let (num, scale) = if let Some(v) = trimmed.strip_suffix("ms") {
        (v, 1.0)
    } else if let Some(v) = trimmed.strip_suffix("min") {
        (v, 60_000.0)
    } else if let Some(v) = trimmed.strip_suffix('h') {
        (v, 3_600_000.0)
    } else if let Some(v) = trimmed.strip_suffix('s') {
        (v, 1000.0)
    } else {
        (trimmed, 1000.0)
    };
    let ms = (num.trim().parse::<f64>().ok()? * scale).round();
    (ms.is_finite() && ms.abs() <= i32::MAX as f64).then_some(ms as i32)
}

impl<'a> Lowerer<'a> {
    /// Lowers a top-level `<svg>` or `<Svg>` host element into `node`.
    pub(super) fn lower_svg_node(
        &mut self,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
        tag_name: &str,
        current_node_id: &str,
    ) -> Result<(), CompileError> {
        self.lower_svg_element(elem, &mut node.svg_element_mut())?;
        for attr in &elem.opening_element.attributes {
            if let JSXAttributeItem::Attribute(jsx_attr) = attr {
                let attr_name = match &jsx_attr.name {
                    JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                    JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                };
                self.validate_jsx_attribute(tag_name, current_node_id, attr_name, jsx_attr);
                if matches!(attr_name, "animate" | "playing" | "targetFps" | "target-fps" | "fps") {
                    continue;
                }
                self.apply_attribute(
                    node,
                    tag_name,
                    attr_name,
                    jsx_attr.value.as_ref(),
                    jsx_attr.span.start,
                )?;
            }
        }
        let needs_anim = svg_tree_needs_animation_tick(&node.svg_element());
        if !node.svg_element().animate() && needs_anim {
            node.svg_element_mut().set_animate(true);
            if node.svg_element().target_fps() == 0 {
                node.svg_element_mut().set_target_fps(120);
            }
        }
        Ok(())
    }

    /// Lowers a `<canvas>` or `<Canvas>` host element into `node` (`NodeType::Canvas`).
    pub(super) fn lower_canvas_node(
        &mut self,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
        tag_name: &str,
        current_node_id: &str,
    ) -> Result<(), CompileError> {
        // Ensure `canvas_2d` submessage presence even on a bare `<canvas />`.
        let _ = node.canvas_2d_mut();
        let mut has_explicit_animate = false;
        let mut explicit_animate = false;
        let mut inferred_animate = false;
        let mut inferred_watch_keys: Vec<String> = Vec::new();

        for attr in &elem.opening_element.attributes {
            if let JSXAttributeItem::Attribute(jsx_attr) = attr {
                let attr_name = match &jsx_attr.name {
                    JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                    JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                };
                let val_opt = jsx_attr.value.as_ref();
                self.validate_jsx_attribute(tag_name, current_node_id, attr_name, jsx_attr);

                match attr_name {
                    "draw" | "onDraw" | "drawFn" | "draw-fn" => {
                        self.lower_canvas_draw_attr(
                            node,
                            tag_name,
                            current_node_id,
                            val_opt,
                            jsx_attr.span,
                            &mut inferred_animate,
                            &mut inferred_watch_keys,
                        );
                        continue;
                    }
                    "drawExpr" | "draw-expr" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            node.canvas_2d_mut().set_draw_expr(e);
                        }
                        continue;
                    }
                    "animate" | "playing" => {
                        has_explicit_animate = true;
                        let flag = match val_opt {
                            None => true,
                            Some(_) => {
                                attr_value_to_str(val_opt).map(|s| attr_bool(&s)).unwrap_or(false)
                            }
                        };
                        explicit_animate = flag;
                        node.canvas_2d_mut().set_animate(flag);
                        continue;
                    }
                    "targetFps" | "target-fps" | "fps" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            if let Ok(fps) = s.trim().parse::<i32>() {
                                node.canvas_2d_mut().set_target_fps(fps);
                                if fps > 0 && !has_explicit_animate {
                                    inferred_animate = true;
                                }
                            }
                        }
                        continue;
                    }
                    "watch" | "watchKeys" | "watch-keys" => {
                        self.lower_canvas_watch_attr(node, val_opt);
                        continue;
                    }
                    "fallbackText" | "fallback-text" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            node.set_text_value(&*s);
                            if node.a11y_label().is_empty() {
                                node.set_a11y_label(&*s);
                            }
                        }
                        continue;
                    }
                    "width" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            node.canvas_2d_mut().set_width(e);
                        }
                    }
                    "height" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            node.canvas_2d_mut().set_height(e);
                        }
                    }
                    _ => {}
                }

                self.apply_attribute(node, tag_name, attr_name, val_opt, jsx_attr.span.start)?;
            }
        }

        if node.canvas_2d().watch_keys().is_empty() {
            for k in &inferred_watch_keys {
                node.canvas_2d_mut().watch_keys_mut().push(k.as_str());
            }
        }

        let final_animate = if has_explicit_animate { explicit_animate } else { inferred_animate };
        node.canvas_2d_mut().set_animate(final_animate);
        if final_animate && node.canvas_2d().target_fps() == 0 {
            node.canvas_2d_mut().set_target_fps(120);
        }

        // Extract fallback text from `<canvas>Fallback text</canvas>` children if not set via prop.
        if node.text_value().is_empty() {
            let mut text = TextRun::default();
            for child in &elem.children {
                match child {
                    JSXChild::Text(t) => {
                        if let Some(s) = super::tree::jsx_text(t.value.as_str()) {
                            text.push(s);
                        }
                    }
                    JSXChild::ExpressionContainer(c) => match &c.expression {
                        JSXExpression::StringLiteral(s) => {
                            text.push(Cow::Borrowed(s.value.as_str()))
                        }
                        JSXExpression::NumericLiteral(n) => text.push(number_text(n)),
                        JSXExpression::BooleanLiteral(b) => text.push(bool_text(b.value)),
                        _ => {}
                    },
                    _ => {}
                }
            }
            if let Some(text) = text.finish() {
                node.set_text_value(&*text);
                if node.a11y_label().is_empty() {
                    node.set_a11y_label(&*text);
                }
            }
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn lower_canvas_draw_attr(
        &mut self,
        node: &mut UINodeMut<'_>,
        tag_name: &str,
        current_node_id: &str,
        val_opt: Option<&'a JSXAttributeValue<'a>>,
        attr_span: Span,
        inferred_animate: &mut bool,
        inferred_watch_keys: &mut Vec<String>,
    ) {
        if !self.opts.scripting {
            let message = format!(
                "Canvas 'draw' callback on <{tag_name}> runs as script and was omitted because {}.",
                Self::NO_SCRIPT_REASON
            );
            let diag = self
                .no_script_diagnostic(DiagnosticCode::LeanModeOmittedAction, message)
                .with_target(tag_name, current_node_id)
                .with_span(self.source_span_of(attr_span));
            self.sink.push(diag);
            return;
        }

        match val_opt {
            Some(JSXAttributeValue::StringLiteral(s)) => {
                self.lower_canvas_draw_name(
                    node,
                    s.value.as_str(),
                    tag_name,
                    current_node_id,
                    s.span,
                    inferred_animate,
                    inferred_watch_keys,
                );
            }
            Some(JSXAttributeValue::ExpressionContainer(c)) => {
                if let JSXExpression::StringLiteral(s) = &c.expression {
                    self.lower_canvas_draw_name(
                        node,
                        s.value.as_str(),
                        tag_name,
                        current_node_id,
                        s.span,
                        inferred_animate,
                        inferred_watch_keys,
                    );
                    return;
                }
                let Some(expr) = c.expression.as_expression() else {
                    return;
                };
                self.lower_canvas_draw_expr(
                    node,
                    tag_name,
                    current_node_id,
                    expr,
                    inferred_animate,
                    inferred_watch_keys,
                );
            }
            _ => {}
        }
    }

    /// `AE1066` for a SMIL timing attribute whose value does not parse; the
    /// field is left unset rather than guessed.
    fn refuse_smil_value(
        &mut self,
        tag_name: &str,
        attr_name: &str,
        value: &str,
        expected: &str,
        span: Span,
    ) {
        let file_path = self.walk.file_path.display().to_string();
        let diag = AetherDiagnostic::error_code(
            DiagnosticCode::UnknownAttributeValue,
            format!("<{tag_name}> {attr_name}={value:?} is not valid; expected {expected}."),
            &file_path,
        )
        .with_target(tag_name, "")
        .with_span(self.source_span_of(span));
        self.sink.push(diag);
    }

    /// Lowers a string `draw` value. The runtime resolves it by name only
    /// (registered draw fns, then `Aether.helpers` / globals); it never
    /// evaluates source text, so anything that isn't a plain identifier the
    /// resolver accepts is a compile error rather than a blank canvas.
    #[allow(clippy::too_many_arguments)]
    fn lower_canvas_draw_name(
        &mut self,
        node: &mut UINodeMut<'_>,
        name: &str,
        tag_name: &str,
        current_node_id: &str,
        span: Span,
        inferred_animate: &mut bool,
        inferred_watch_keys: &mut Vec<String>,
    ) {
        let trimmed = name.trim();
        if !is_canvas_draw_fn_name(trimmed) {
            let file_path = self.walk.file_path.display().to_string();
            let diag = AetherDiagnostic::error_code(
                DiagnosticCode::UnsupportedScriptConstruct,
                format!(
                    "Canvas 'draw' string {trimmed:?} must name a script function (for example draw=\"drawChart\"); source text is not evaluated. Pass a function expression instead: draw={{(ctx, frame, state) => {{ ... }}}}."
                ),
                &file_path,
            )
            .with_target(tag_name, current_node_id)
            .with_span(self.source_span_of(span));
            self.sink.push(diag);
            return;
        }
        self.validate_canvas_draw_source(
            trimmed,
            tag_name,
            current_node_id,
            span,
            inferred_animate,
            inferred_watch_keys,
        );
        self.helpers.script_used = true;
        node.canvas_2d_mut().set_draw_fn(trimmed);
    }

    fn validate_canvas_draw_source(
        &mut self,
        src: &str,
        tag_name: &str,
        current_node_id: &str,
        span: Span,
        inferred_animate: &mut bool,
        inferred_watch_keys: &mut Vec<String>,
    ) {
        // Infer `state.<key>` reads and `t` / `dt` / `pointer.` usage from source text.
        let mut rest = src;
        while let Some(idx) = rest.find("state.") {
            let after = &rest[idx + 6..];
            let key_len =
                after.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count();
            if key_len > 0 {
                let key = &after[..key_len];
                if !inferred_watch_keys.iter().any(|k| k == key) {
                    inferred_watch_keys.push(key.to_string());
                }
            }
            rest = &after[key_len..];
        }
        // Also check active useState values referenced in `src`.
        let state_keys_from_symbols: Vec<String> = self
            .module_bindings_named()
            .filter_map(|(name, binding)| {
                if let Binding::StateValue { key } = binding {
                    if contains_word(src, name) {
                        return Some(key.clone());
                    }
                }
                None
            })
            .collect();
        for key in state_keys_from_symbols {
            if !inferred_watch_keys.iter().any(|k| k == &key) {
                inferred_watch_keys.push(key);
            }
        }
        if contains_word(src, "t")
            || contains_word(src, "dt")
            || src.contains("frame.t")
            || src.contains("frame.dt")
            || src.contains("frame.frameCount")
            || src.contains("pointer.")
        {
            *inferred_animate = true;
        }

        let file_path = self.walk.file_path.display().to_string();
        let resolved_span = self.source_span_of(span);

        for forbidden_mut in [
            "Aether.write(",
            "Aether.storage.",
            "Aether.fetch(",
            "fetch(",
            "localStorage",
            "sessionStorage",
            "setTimeout(",
            "setInterval(",
            "setState(",
        ] {
            if src.contains(forbidden_mut) {
                let fn_label = forbidden_mut.trim_end_matches('(').trim_end_matches('.');
                let diag = AetherDiagnostic::error_code(
                    DiagnosticCode::UnsupportedScriptConstruct,
                    format!(
                        "Canvas draw callbacks are read-only and cannot call '{fn_label}'; move state updates or timers to an event handler such as onPointerUp or onClick."
                    ),
                    &file_path,
                )
                .with_target(tag_name, current_node_id)
                .with_span(resolved_span);
                self.sink.push(diag);
                return;
            }
        }
        // Check active useState setters in scope.
        let mut setter_hit: Option<String> = None;
        for (name, binding) in self.module_bindings_named() {
            if matches!(binding, Binding::StateSetter { .. }) {
                let pat = format!("{name}(");
                if src.contains(&pat) {
                    setter_hit = Some(name.to_string());
                    break;
                }
            }
        }
        if let Some(setter_name) = setter_hit {
            let diag = AetherDiagnostic::error_code(
                DiagnosticCode::UnsupportedScriptConstruct,
                format!(
                    "Canvas draw callbacks are read-only and cannot invoke state setter '{setter_name}'; move state mutations to an event handler such as onPointerUp or onClick."
                ),
                &file_path,
            )
            .with_target(tag_name, current_node_id)
            .with_span(resolved_span);
            self.sink.push(diag);
            return;
        }
        for unsupported_api in [
            "getImageData(",
            "putImageData(",
            "createImageData(",
            "drawImage(",
            "toDataURL(",
            "toBlob(",
            "isPointInPath(",
            "isPointInStroke(",
            "ctx.filter",
        ] {
            if src.contains(unsupported_api) {
                let api_label = unsupported_api.trim_end_matches('(');
                let diag = AetherDiagnostic::error_code(
                    DiagnosticCode::UnsupportedScriptConstruct,
                    format!(
                        "Canvas2D API '{api_label}' is not supported in Aether's cross-platform AE2D vector command stream."
                    ),
                    &file_path,
                )
                .with_target(tag_name, current_node_id)
                .with_span(resolved_span);
                self.sink.push(diag);
                return;
            }
        }
    }

    fn lower_canvas_draw_expr(
        &mut self,
        node: &mut UINodeMut<'_>,
        tag_name: &str,
        current_node_id: &str,
        expr: &'a Expression<'a>,
        inferred_animate: &mut bool,
        inferred_watch_keys: &mut Vec<String>,
    ) {
        let span = oxc_span::GetSpan::span(expr);
        let raw_src = self
            .module()
            .source
            .get(span.start as usize..span.end as usize)
            .unwrap_or("")
            .to_string();
        self.validate_canvas_draw_source(
            &raw_src,
            tag_name,
            current_node_id,
            span,
            inferred_animate,
            inferred_watch_keys,
        );

        match expr.without_parentheses() {
            Expression::StringLiteral(s) => {
                self.lower_canvas_draw_name(
                    node,
                    s.value.as_str(),
                    tag_name,
                    current_node_id,
                    s.span,
                    inferred_animate,
                    inferred_watch_keys,
                );
            }
            Expression::Identifier(ident) => {
                if let Some(Bound { value: BoundValue::Expression(bound_expr), .. }) =
                    self.bound(ident.name.as_str())
                {
                    let b_span = oxc_span::GetSpan::span(bound_expr);
                    let b_src = self
                        .module()
                        .source
                        .get(b_span.start as usize..b_span.end as usize)
                        .unwrap_or("")
                        .to_string();
                    self.validate_canvas_draw_source(
                        &b_src,
                        tag_name,
                        current_node_id,
                        b_span,
                        inferred_animate,
                        inferred_watch_keys,
                    );
                    match bound_expr.without_parentheses() {
                        Expression::ArrowFunctionExpression(_)
                        | Expression::FunctionExpression(_) => {
                            if self.check_canvas_draw_signature(
                                bound_expr,
                                tag_name,
                                current_node_id,
                            ) {
                                let fn_name = self.hoist_canvas_draw_fn(bound_expr);
                                self.helpers.script_used = true;
                                node.canvas_2d_mut().set_draw_fn(&fn_name);
                            }
                            return;
                        }
                        Expression::Identifier(inner) => {
                            let fn_name = self.resolve_canvas_helper_ident(inner);
                            self.helpers.script_used = true;
                            node.canvas_2d_mut().set_draw_fn(&fn_name);
                            return;
                        }
                        _ => {}
                    }
                }
                let fn_name = self.resolve_canvas_helper_ident(ident);
                self.helpers.script_used = true;
                node.canvas_2d_mut().set_draw_fn(&fn_name);
            }
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
                if self.check_canvas_draw_signature(expr, tag_name, current_node_id) {
                    let fn_name = self.hoist_canvas_draw_fn(expr);
                    self.helpers.script_used = true;
                    node.canvas_2d_mut().set_draw_fn(&fn_name);
                }
            }
            _ => {
                self.refuse_canvas_draw(
                    "Canvas 'draw' must be a function expression, a function name, or a string naming a script function.".to_string(),
                    tag_name,
                    current_node_id,
                    span,
                );
            }
        }
    }

    fn refuse_canvas_draw(
        &mut self,
        message: String,
        tag_name: &str,
        current_node_id: &str,
        span: Span,
    ) {
        let file_path = self.walk.file_path.display().to_string();
        let diag = AetherDiagnostic::error_code(
            DiagnosticCode::UnsupportedScriptConstruct,
            message,
            &file_path,
        )
        .with_target(tag_name, current_node_id)
        .with_span(self.source_span_of(span));
        self.sink.push(diag);
    }

    /// The runtime calls `draw(ctx, frame, state, props)`. A callback written
    /// against the pre-plan positional shape (`(ctx, w, h, t, ...)`) would
    /// receive the frame object as `w` and draw nothing, so it is refused.
    fn check_canvas_draw_signature(
        &mut self,
        f: &'a Expression<'a>,
        tag_name: &str,
        current_node_id: &str,
    ) -> bool {
        let params = match f.without_parentheses() {
            Expression::ArrowFunctionExpression(a) => &a.params,
            Expression::FunctionExpression(func) => &func.params,
            _ => return true,
        };
        let second = params.items.get(1).and_then(|p| match &p.pattern {
            oxc_ast::ast::BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
            _ => None,
        });
        let legacy_second = matches!(second, Some("w" | "width" | "W" | "state"));
        if params.items.len() <= 4 && params.rest.is_none() && !legacy_second {
            return true;
        }
        self.refuse_canvas_draw(
            "Canvas draw callbacks receive (ctx, frame, state, props); read size, time and pointer from frame (frame.width, frame.height, frame.t, frame.dt, frame.pointer).".to_string(),
            tag_name,
            current_node_id,
            oxc_span::GetSpan::span(&**params),
        );
        false
    }

    fn resolve_canvas_helper_ident(&mut self, ident: &'a IdentifierReference<'a>) -> String {
        self.demand_reads(self.walk.module, true, |reads| {
            oxc_ast_visit::Visit::visit_identifier_reference(reads, ident);
        });
        let scoping = &self.graph.modules[self.walk.module.index()].scoping;
        ident
            .reference_id
            .get()
            .and_then(|r| scoping.get_reference(r).symbol_id())
            .and_then(|s| self.emitted_name((self.walk.module, s)))
            .unwrap_or_else(|| ident.name.as_str())
            .to_string()
    }

    fn lower_canvas_watch_attr(
        &mut self,
        node: &mut UINodeMut<'_>,
        val_opt: Option<&'a JSXAttributeValue<'a>>,
    ) {
        if let Some(s) = attr_value_to_str(val_opt) {
            for part in s.split(',') {
                let trimmed = part.trim();
                if !trimmed.is_empty() {
                    node.canvas_2d_mut().watch_keys_mut().push(trimmed);
                }
            }
            return;
        }
        if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
            if let Some(Expression::ArrayExpression(arr)) =
                c.expression.as_expression().map(|e| e.without_parentheses())
            {
                for elem in &arr.elements {
                    if let Some(Expression::StringLiteral(s)) =
                        elem.as_expression().map(|e| e.without_parentheses())
                    {
                        let trimmed = s.value.as_str().trim();
                        if !trimmed.is_empty() {
                            node.canvas_2d_mut().watch_keys_mut().push(trimmed);
                        }
                    }
                }
            }
        }
    }

    /// Lowers an SVG element into `svg_elem`, its place in the SVG tree, and
    /// its element children beneath it.
    pub(super) fn lower_svg_element(
        &mut self,
        elem: &'a JSXElement<'a>,
        svg_elem: &mut SvgElementMut<'_>,
    ) -> Result<(), CompileError> {
        let tag_name = match &elem.opening_element.name {
            JSXElementName::Identifier(ident) => ident.name.as_str(),
            JSXElementName::IdentifierReference(ident) => ident.name.as_str(),
            JSXElementName::NamespacedName(ns) => ns.name.name.as_str(),
            JSXElementName::MemberExpression(mem) => mem.property.name.as_str(),
            JSXElementName::ThisExpression(_) => "this",
        };

        let elem_type = match tag_name {
            "svg" | "Svg" => SvgElementType::Svg,
            "line" | "Line" => SvgElementType::Line,
            "rect" | "Rect" => SvgElementType::Rect,
            "circle" | "Circle" => SvgElementType::Circle,
            "ellipse" | "Ellipse" => SvgElementType::Ellipse,
            "path" | "Path" => SvgElementType::Path,
            "polyline" | "Polyline" => SvgElementType::Polyline,
            "polygon" | "Polygon" => SvgElementType::Polygon,
            "text" | "Text" => SvgElementType::Text,
            "tspan" | "TSpan" | "Tspan" => SvgElementType::Tspan,
            "g" | "G" | "Group" => SvgElementType::G,
            "defs" | "Defs" => SvgElementType::Defs,
            "linearGradient" | "LinearGradient" => SvgElementType::LinearGradient,
            "radialGradient" | "RadialGradient" => SvgElementType::RadialGradient,
            "stop" | "Stop" => SvgElementType::Stop,
            "clipPath" | "ClipPath" => SvgElementType::ClipPath,
            "animate" | "Animate" => SvgElementType::Animate,
            "animateTransform" | "AnimateTransform" => SvgElementType::AnimateTransform,
            _ => SvgElementType::Unspecified,
        };
        svg_elem.set_type(elem_type);
        let is_smil_anim =
            matches!(elem_type, SvgElementType::Animate | SvgElementType::AnimateTransform);
        let mut smil_from: Option<String> = None;
        let mut smil_to: Option<String> = None;
        let mut smil_by: Option<String> = None;

        for attr in &elem.opening_element.attributes {
            if let JSXAttributeItem::Attribute(jsx_attr) = attr {
                let attr_name = match &jsx_attr.name {
                    JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                    JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                };
                let val_opt = jsx_attr.value.as_ref();

                match attr_name {
                    "id" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_id(&*s);
                        }
                    }
                    "viewBox" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_view_box(&*s);
                        }
                    }
                    "preserveAspectRatio" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_preserve_aspect_ratio(&*s);
                        }
                    }
                    "textAnchor" | "text-anchor" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_text_anchor(&*s);
                        }
                    }
                    "strokeLinecap" | "stroke-linecap" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            match s.to_ascii_lowercase().as_str() {
                                "round" => svg_elem.set_stroke_linecap(SvgStrokeLinecap::Round),
                                "square" => svg_elem.set_stroke_linecap(SvgStrokeLinecap::Square),
                                _ => svg_elem.set_stroke_linecap(SvgStrokeLinecap::Butt),
                            }
                        }
                    }
                    "strokeLinejoin" | "stroke-linejoin" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            match s.to_ascii_lowercase().as_str() {
                                "round" => svg_elem.set_stroke_linejoin(SvgStrokeLinejoin::Round),
                                "bevel" => svg_elem.set_stroke_linejoin(SvgStrokeLinejoin::Bevel),
                                _ => svg_elem.set_stroke_linejoin(SvgStrokeLinejoin::Miter),
                            }
                        }
                    }
                    "x" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_x(e);
                        }
                    }
                    "y" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_y(e);
                        }
                    }
                    "width" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_width(e);
                        }
                    }
                    "height" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_height(e);
                        }
                    }
                    "x1" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_x1(e);
                        }
                    }
                    "y1" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_y1(e);
                        }
                    }
                    "x2" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_x2(e);
                        }
                    }
                    "y2" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_y2(e);
                        }
                    }
                    "cx" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_cx(e);
                        }
                    }
                    "cy" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_cy(e);
                        }
                    }
                    "r" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_r(e);
                        }
                    }
                    "rx" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_rx(e);
                        }
                    }
                    "ry" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_ry(e);
                        }
                    }
                    "d" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_d(e);
                        }
                    }
                    "points" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_points(e);
                        }
                    }
                    "fill" => {
                        if is_smil_anim {
                            if let Some(s) = attr_value_to_str(val_opt) {
                                svg_elem.set_freeze_on_end(s.trim().eq_ignore_ascii_case("freeze"));
                            }
                        } else if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_fill(e);
                        }
                    }
                    "freezeOnEnd" | "freeze-on-end" => {
                        let flag = match val_opt {
                            None => true,
                            Some(_) => {
                                attr_value_to_str(val_opt).map(|s| attr_bool(&s)).unwrap_or(false)
                            }
                        };
                        svg_elem.set_freeze_on_end(flag);
                    }
                    "stroke" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_stroke(e);
                        }
                    }
                    "strokeWidth" | "stroke-width" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_stroke_width(e);
                        }
                    }
                    "strokeDasharray" | "stroke-dasharray" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_stroke_dasharray(e);
                        }
                    }
                    "strokeDashoffset" | "stroke-dashoffset" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_stroke_dashoffset(e);
                        }
                    }
                    "opacity" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_opacity(e);
                        }
                    }
                    "fillOpacity" | "fill-opacity" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_fill_opacity(e);
                        }
                    }
                    "strokeOpacity" | "stroke-opacity" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_stroke_opacity(e);
                        }
                    }
                    "fillRule" | "fill-rule" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_fill_rule(&*s);
                        }
                    }
                    "clipPath" | "clip-path" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_clip_path_ref(&*s);
                        }
                    }
                    "mask" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_mask_ref(&*s);
                        }
                    }
                    "transform" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_transform(e);
                        }
                    }
                    "textContent" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_text_content(e);
                        }
                    }
                    "dominantBaseline" | "dominant-baseline" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_dominant_baseline(&*s);
                        }
                    }
                    "fontSize" | "font-size" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            let mut lv = LiteralValue::new();
                            lv.set_string_value(&*s);
                            svg_elem.custom_attributes_mut().insert(attr_name, lv);
                        } else if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_font_size(e);
                        }
                    }
                    "fontWeight" | "font-weight" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_font_weight(&*s);
                        }
                    }
                    "fontFamily" | "font-family" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_font_family(&*s);
                        }
                    }
                    "gradientTransform" | "gradient-transform" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_gradient_transform(&*s);
                        }
                    }
                    "gradientUnits" | "gradient-units" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_gradient_units(&*s);
                        }
                    }
                    "animate" => {
                        let flag = match val_opt {
                            None => true,
                            Some(_) => {
                                attr_value_to_str(val_opt).map(|s| attr_bool(&s)).unwrap_or(false)
                            }
                        };
                        svg_elem.set_animate(flag);
                    }
                    "targetFps" | "target-fps" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            if let Ok(fps) = s.trim().parse::<i32>() {
                                svg_elem.set_target_fps(fps);
                            }
                        }
                    }
                    "attributeName" | "attribute-name" => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_attribute_name(&*s);
                        }
                    }
                    "type" | "transformType" | "transform-type" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            let tt = match s.trim().to_ascii_lowercase().as_str() {
                                "translate" => SvgTransformType::Translate,
                                "scale" => SvgTransformType::Scale,
                                "rotate" => SvgTransformType::Rotate,
                                "skewx" => SvgTransformType::SkewX,
                                "skewy" => SvgTransformType::SkewY,
                                _ => SvgTransformType::Unspecified,
                            };
                            svg_elem.set_transform_type(tt);
                        }
                    }
                    "from" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            smil_from = Some(s.trim().to_string());
                        }
                    }
                    "to" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            smil_to = Some(s.trim().to_string());
                        }
                    }
                    "by" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            smil_by = Some(s.trim().to_string());
                        }
                    }
                    "values" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            for part in s.split(';') {
                                let trimmed = part.trim();
                                if !trimmed.is_empty() {
                                    svg_elem.values_mut().push(trimmed);
                                }
                            }
                        }
                    }
                    "dur" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            match parse_smil_time_ms(&s).filter(|ms| *ms > 0) {
                                Some(ms) => svg_elem.set_dur_ms(ms),
                                None => self.refuse_smil_value(
                                    tag_name,
                                    "dur",
                                    &s,
                                    "a positive clock value such as '1.5s' or '250ms'",
                                    jsx_attr.span,
                                ),
                            }
                        }
                    }
                    "begin" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            match parse_smil_time_ms(&s) {
                                Some(ms) => svg_elem.set_begin_ms(ms),
                                None => self.refuse_smil_value(
                                    tag_name,
                                    "begin",
                                    &s,
                                    "a numeric time offset such as '0s' or '250ms' (event-based begin is not supported)",
                                    jsx_attr.span,
                                ),
                            }
                        }
                    }
                    "repeatCount" | "repeat-count" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            let rc = if s.trim().eq_ignore_ascii_case("indefinite") {
                                Some(-1.0)
                            } else {
                                s.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0)
                            };
                            match rc {
                                Some(rc) => svg_elem.set_repeat_count(rc),
                                None => self.refuse_smil_value(
                                    tag_name,
                                    "repeatCount",
                                    &s,
                                    "a positive number or 'indefinite'",
                                    jsx_attr.span,
                                ),
                            }
                        }
                    }
                    "calcMode" | "calc-mode" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            let cm = match s.trim().to_ascii_lowercase().as_str() {
                                "discrete" => SvgCalcMode::Discrete,
                                "linear" => SvgCalcMode::Linear,
                                "paced" => SvgCalcMode::Paced,
                                "spline" => SvgCalcMode::Spline,
                                _ => SvgCalcMode::Unspecified,
                            };
                            svg_elem.set_calc_mode(cm);
                        }
                    }
                    "keyTimes" | "key-times" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            for part in s.split(';') {
                                if let Ok(v) = part.trim().parse::<f32>() {
                                    svg_elem.key_times_mut().push(v);
                                }
                            }
                        }
                    }
                    "keySplines" | "key-splines" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            for part in s.split(';') {
                                let trimmed = part.trim();
                                if !trimmed.is_empty() {
                                    svg_elem.key_splines_mut().push(trimmed);
                                }
                            }
                        }
                    }
                    "additive" if is_smil_anim => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            svg_elem.set_additive_sum(s.trim().eq_ignore_ascii_case("sum"));
                        }
                    }
                    "offset" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_offset(e);
                        }
                    }
                    "stopColor" | "stop-color" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_stop_color(e);
                        }
                    }
                    "stopOpacity" | "stop-opacity" => {
                        if let Some(e) = self.attr_value_to_proto_cel(val_opt) {
                            svg_elem.set_stop_opacity(e);
                        }
                    }
                    "mirrorInRtl" | "className" | "class" | "dir" | "lang" | "style"
                        if elem_type == SvgElementType::Svg => {}
                    _ => {
                        if let Some(s) = attr_value_to_str(val_opt) {
                            let mut lv = LiteralValue::new();
                            lv.set_string_value(&*s);
                            svg_elem.custom_attributes_mut().insert(attr_name, lv);
                        }
                    }
                }
            }
        }

        if is_smil_anim && svg_elem.values().is_empty() {
            match (smil_from, smil_to, smil_by) {
                (from, Some(to), _) => {
                    svg_elem.values_mut().push(from.as_deref().unwrap_or(""));
                    svg_elem.values_mut().push(&to);
                }
                (from, None, Some(by)) => match (from, by.parse::<f64>()) {
                    (None, Ok(_)) => {
                        svg_elem.values_mut().push("0");
                        svg_elem.values_mut().push(&by);
                        svg_elem.set_additive_sum(true);
                    }
                    (Some(from), Ok(b)) => match from.parse::<f64>() {
                        Ok(f) => {
                            svg_elem.values_mut().push(&from);
                            svg_elem.values_mut().push(&format!("{}", f + b));
                        }
                        Err(_) => svg_elem.values_mut().push(&from),
                    },
                    (from, Err(_)) => {
                        if let Some(from) = from {
                            svg_elem.values_mut().push(&from);
                        }
                    }
                },
                (Some(from), None, None) => {
                    svg_elem.values_mut().push(&from);
                    svg_elem.values_mut().push("");
                }
                (None, None, None) => {}
            }
        }

        if elem_type == SvgElementType::Text || elem_type == SvgElementType::Tspan {
            let mut text = TextRun::default();
            let mut dynamic_text_expr = None;
            for child in &elem.children {
                match child {
                    JSXChild::Text(t) => {
                        if let Some(s) = super::tree::jsx_text(t.value.as_str()) {
                            text.push(s);
                        }
                    }
                    JSXChild::ExpressionContainer(c) => match &c.expression {
                        JSXExpression::StringLiteral(s) => {
                            text.push(Cow::Borrowed(s.value.as_str()))
                        }
                        JSXExpression::NumericLiteral(n) => text.push(number_text(n)),
                        JSXExpression::BooleanLiteral(b) => text.push(bool_text(b.value)),
                        _ => {
                            if let Some(e) = c.expression.as_expression() {
                                dynamic_text_expr = Some(self.to_proto_cel(e));
                            }
                        }
                    },
                    _ => {}
                }
            }
            if let Some(dyn_expr) = dynamic_text_expr {
                svg_elem.set_text_content(dyn_expr);
            } else if let Some(text) = text.finish() {
                let mut expr = ProtoExpr::new();
                let mut constant = ProtoConstant::new();
                constant.set_string_value(&*text);
                expr.set_const_expr(constant);
                svg_elem.set_text_content(expr);
            }
        }

        for child in &elem.children {
            if let JSXChild::Element(child_elem) = child {
                if self.try_inline_svg_component(child_elem, svg_elem)? {
                    continue;
                }
                let mut children = svg_elem.children_mut();
                let mut child_svg = children.push_default();
                self.lower_svg_element(child_elem, &mut child_svg)?;
            }
        }

        Ok(())
    }

    /// Inlines a user-defined component (`<Ring ... />`) used inside an `<svg>`
    /// or `<g>` element when its body returns an SVG element or fragment.
    fn try_inline_svg_component(
        &mut self,
        elem: &'a JSXElement<'a>,
        parent_svg: &mut SvgElementMut<'_>,
    ) -> Result<bool, CompileError> {
        let tag_name = match &elem.opening_element.name {
            JSXElementName::Identifier(ident) => ident.name.as_str(),
            JSXElementName::IdentifierReference(ident) => ident.name.as_str(),
            _ => return Ok(false),
        };
        if matches!(
            tag_name,
            "svg"
                | "Svg"
                | "line"
                | "Line"
                | "rect"
                | "Rect"
                | "circle"
                | "Circle"
                | "ellipse"
                | "Ellipse"
                | "path"
                | "Path"
                | "polyline"
                | "Polyline"
                | "polygon"
                | "Polygon"
                | "text"
                | "Text"
                | "tspan"
                | "TSpan"
                | "Tspan"
                | "g"
                | "G"
                | "Group"
                | "defs"
                | "Defs"
                | "linearGradient"
                | "LinearGradient"
                | "radialGradient"
                | "RadialGradient"
                | "stop"
                | "Stop"
                | "clipPath"
                | "ClipPath"
                | "animate"
                | "Animate"
                | "animateTransform"
                | "AnimateTransform"
        ) {
            return Ok(false);
        }
        let Some((comp_func, module)) = self.resolve_component(tag_name) else {
            return Ok(false);
        };
        if self.walk.inline_stack.iter().any(|&(_, active_mod, active_fn)| {
            active_mod == module && std::ptr::eq(active_fn, comp_func)
        }) || self.walk.inline_stack.len() >= limits::MAX_ELEMENT_DEPTH as usize
        {
            return Ok(false);
        }
        let Some(body) = comp_func.body.as_ref() else {
            return Ok(false);
        };

        let here = self.scope.view;
        let mut props_map = HashMap::new();
        for attr in &elem.opening_element.attributes {
            if let JSXAttributeItem::Attribute(jsx_attr) = attr {
                let attr_name = match &jsx_attr.name {
                    JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                    JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                };
                let bound_val = match &jsx_attr.value {
                    Some(JSXAttributeValue::StringLiteral(s)) => {
                        BoundValue::String(s.value.as_str())
                    }
                    Some(JSXAttributeValue::Element(el)) => BoundValue::JsxElement(el),
                    Some(JSXAttributeValue::Fragment(frag)) => BoundValue::JsxFragment(frag),
                    Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                        JSXExpression::StringLiteral(s) => BoundValue::String(s.value.as_str()),
                        JSXExpression::NumericLiteral(n) => BoundValue::Number(n.value),
                        JSXExpression::BooleanLiteral(b) => BoundValue::Bool(b.value),
                        JSXExpression::NullLiteral(_) => BoundValue::Null,
                        _ => {
                            if let Some(expr) = c.expression.as_expression() {
                                let unwrapped = expr.without_parentheses();
                                if let Expression::Identifier(ident) = unwrapped {
                                    if let Some(bound) = self.bound(ident.name.as_str()) {
                                        props_map.insert(attr_name, bound);
                                        continue;
                                    }
                                }
                                BoundValue::Expression(expr)
                            } else {
                                BoundValue::Null
                            }
                        }
                    },
                    None => BoundValue::Bool(true),
                };
                props_map.insert(attr_name, Bound { value: bound_val, view: here });
            }
        }

        let mut scope = HashMap::new();
        if let Some(first_param) = comp_func.params.items.first() {
            self.bind_component_params(
                module,
                tag_name,
                &first_param.pattern,
                &props_map,
                &mut scope,
            );
        }

        let previous_module = self.enter_module(module);
        if module == ModuleId::ROUTE && !self.walk.lowered_route_bodies.contains(&comp_func.span) {
            self.walk.lowered_route_bodies.push(comp_func.span);
        }
        let saved_view = self.scope.view;
        let bodies_mark = self.scope.bodies.len();
        let frames_mark = self.scope.frames.len();
        let params = self.push_call_frame(scope);
        if let Some(func_scope) = comp_func.scope_id.get() {
            let lexical_parent = self.lexical_enclosing_body(module, func_scope, bodies_mark);
            let id = BodyId::new(bodies_mark);
            self.scope.bodies.push(Body {
                module,
                scope: func_scope,
                parent: saved_view,
                params: Some(params),
                lexical_parent,
                active_frame: None,
            });
            self.scope.frames[params.index()].set_body(id);
            self.scope.view.body = Some(id);
        }
        self.walk.inline_stack.push((tag_name, module, comp_func));

        let mut local_scope: HashMap<&'a str, FrameBinding<'a>> = HashMap::new();
        let mut ret_expr: Option<&'a Expression<'a>> = None;
        for stmt in &body.statements {
            match stmt {
                Statement::VariableDeclaration(var_decl)
                    if var_decl.kind == VariableDeclarationKind::Const =>
                {
                    let nested = self.nested_component_in(var_decl);
                    for decl in &var_decl.declarations {
                        if let Some(init) = &decl.init {
                            self.bind_local_const_declarator(
                                &decl.id,
                                init,
                                stmt,
                                nested.as_deref(),
                                &mut local_scope,
                            );
                        }
                    }
                }
                Statement::ReturnStatement(ret) => {
                    ret_expr = ret.argument.as_ref();
                    break;
                }
                _ => {}
            }
        }

        if !local_scope.is_empty() {
            self.push_body_frame(local_scope);
        }

        let mut inlined = false;
        let mut res = Ok(());
        if let Some(ret) = ret_expr {
            match ret.without_parentheses() {
                Expression::JSXElement(ret_elem) => {
                    inlined = true;
                    let mut children = parent_svg.children_mut();
                    let mut child_svg = children.push_default();
                    res = self.lower_svg_element(ret_elem, &mut child_svg);
                }
                Expression::JSXFragment(ret_frag) => {
                    inlined = true;
                    for frag_child in &ret_frag.children {
                        if let JSXChild::Element(frag_elem) = frag_child {
                            let mut children = parent_svg.children_mut();
                            let mut child_svg = children.push_default();
                            res = self.lower_svg_element(frag_elem, &mut child_svg);
                            if res.is_err() {
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        self.walk.inline_stack.pop();
        self.scope.view = saved_view;
        self.scope.bodies.truncate(bodies_mark);
        self.scope.frames.truncate(frames_mark);
        self.enter_module(previous_module);
        res?;
        Ok(inlined)
    }
}

/// Whether the runtime's canvas draw resolver (`resolveDrawFn` in the
/// `boa_runtime.rs` bootstrap) would accept `name`: an ASCII identifier that
/// is not a host function and not a reserved `_aether_` / `__aether_` name
/// (other than a `__aether_canvas_*` name not ending in `__`).
fn is_canvas_draw_fn_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_' || first == '$') {
        return false;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$') {
        return false;
    }
    if matches!(
        name,
        "eval" | "Function" | "getState" | "setState" | "fetch" | "setTimeout" | "clearTimeout"
    ) {
        return false;
    }
    if name.starts_with("_aether_") {
        return false;
    }
    if name.starts_with("__aether_") {
        return name.starts_with("__aether_canvas_") && !name.ends_with("__");
    }
    true
}

fn contains_word(src: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    let bytes = src.as_bytes();
    let w_len = word.len();
    for (idx, _) in src.match_indices(word) {
        let prev_ok = idx == 0 || {
            let b = bytes[idx - 1];
            !(b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b == b'.')
        };
        let next_idx = idx + w_len;
        let next_ok = next_idx >= bytes.len() || {
            let b = bytes[next_idx];
            !(b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
        };
        if prev_ok && next_ok {
            return true;
        }
    }
    false
}

fn svg_tree_needs_animation_tick(svg: &layout_rust_proto::SvgElementView<'_>) -> bool {
    if matches!(svg.r#type(), SvgElementType::Animate | SvgElementType::AnimateTransform) {
        return true;
    }
    let expr_checks = [
        svg.has_x() && cel_expr_references_frame_var(&svg.x()),
        svg.has_y() && cel_expr_references_frame_var(&svg.y()),
        svg.has_width() && cel_expr_references_frame_var(&svg.width()),
        svg.has_height() && cel_expr_references_frame_var(&svg.height()),
        svg.has_x1() && cel_expr_references_frame_var(&svg.x1()),
        svg.has_y1() && cel_expr_references_frame_var(&svg.y1()),
        svg.has_x2() && cel_expr_references_frame_var(&svg.x2()),
        svg.has_y2() && cel_expr_references_frame_var(&svg.y2()),
        svg.has_cx() && cel_expr_references_frame_var(&svg.cx()),
        svg.has_cy() && cel_expr_references_frame_var(&svg.cy()),
        svg.has_r() && cel_expr_references_frame_var(&svg.r()),
        svg.has_rx() && cel_expr_references_frame_var(&svg.rx()),
        svg.has_ry() && cel_expr_references_frame_var(&svg.ry()),
        svg.has_d() && cel_expr_references_frame_var(&svg.d()),
        svg.has_points() && cel_expr_references_frame_var(&svg.points()),
        svg.has_fill() && cel_expr_references_frame_var(&svg.fill()),
        svg.has_stroke() && cel_expr_references_frame_var(&svg.stroke()),
        svg.has_stroke_width() && cel_expr_references_frame_var(&svg.stroke_width()),
        svg.has_stroke_dasharray() && cel_expr_references_frame_var(&svg.stroke_dasharray()),
        svg.has_stroke_dashoffset() && cel_expr_references_frame_var(&svg.stroke_dashoffset()),
        svg.has_opacity() && cel_expr_references_frame_var(&svg.opacity()),
        svg.has_fill_opacity() && cel_expr_references_frame_var(&svg.fill_opacity()),
        svg.has_stroke_opacity() && cel_expr_references_frame_var(&svg.stroke_opacity()),
        svg.has_transform() && cel_expr_references_frame_var(&svg.transform()),
        svg.has_text_content() && cel_expr_references_frame_var(&svg.text_content()),
        svg.has_font_size() && cel_expr_references_frame_var(&svg.font_size()),
        svg.has_offset() && cel_expr_references_frame_var(&svg.offset()),
        svg.has_stop_color() && cel_expr_references_frame_var(&svg.stop_color()),
        svg.has_stop_opacity() && cel_expr_references_frame_var(&svg.stop_opacity()),
    ];
    if expr_checks.into_iter().any(|b| b) {
        return true;
    }
    svg.children().iter().any(|child| svg_tree_needs_animation_tick(&child))
}

fn cel_expr_references_frame_var(expr: &expr_rust_proto::ExprView<'_>) -> bool {
    use expr_rust_proto::expr::ExprKindOneof;
    match expr.expr_kind() {
        ExprKindOneof::IdentExpr(ident) => {
            let name = ident.name().to_str().unwrap_or("");
            name == "t" || name == "dt" || name == "pointer" || name.starts_with("pointer.")
        }
        ExprKindOneof::SelectExpr(sel) => {
            sel.has_operand() && cel_expr_references_frame_var(&sel.operand())
        }
        ExprKindOneof::CallExpr(call) => {
            (call.has_target() && cel_expr_references_frame_var(&call.target()))
                || call.args().iter().any(|a| cel_expr_references_frame_var(&a))
        }
        ExprKindOneof::ListExpr(list) => {
            list.elements().iter().any(|e| cel_expr_references_frame_var(&e))
        }
        ExprKindOneof::StructExpr(s) => s
            .entries()
            .iter()
            .any(|entry| entry.has_value() && cel_expr_references_frame_var(&entry.value())),
        _ => false,
    }
}
