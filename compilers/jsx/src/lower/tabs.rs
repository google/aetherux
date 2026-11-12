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

//! `<Tabs>`, `<TabList>`, `<Tab>` and `<TabPanel>`: the WAI-ARIA tabs
//! pattern, as Radix and MUI spell it, lowered onto primitives every
//! platform already renders.
//!
//! ```tsx
//! <Tabs value={tab} onChange={setTab}>
//!   <TabList>
//!     <Tab value="overview">Overview</Tab>
//!     <Tab value="specs">Specs</Tab>
//!   </TabList>
//!   <TabPanel value="overview">...</TabPanel>
//!   <TabPanel value="specs">...</TabPanel>
//! </Tabs>
//! ```
//!
//! - `<Tabs value onChange>` is a column (`VStack`) and the context its tabs and panels read:
//!   `onChange` is called with the chosen tab's `value` (also spelled `onValueChange`).
//! - `<TabList>` is a row with `role="tablist"`.
//! - `<Tab value>` is a `role="tab"` button, `aria-selected` while the context's value equals its
//!   own, calling `onChange(value)` when pressed. Outside a `<Tabs>` (Compose's `TabRow`),
//!   `selected` and `onClick` say the same thing directly.
//! - `<TabPanel value>` is a `role="tabpanel"` column rendered only while its tab is selected (or
//!   while `selected` holds, outside a `<Tabs>`).
//!
//! A tab or panel without a `value` takes its position among the tabs (or
//! panels) of its `<Tabs>`: 0, 1, 2, ..., MUI's index form.
//!
//! The rewrite clones the author's element with its attributes and
//! children (so `style`, `className`, `id` and every child keep their
//! source spans and symbols) and adds the attributes above, parsed from a
//! template whose placeholders are substituted with the author's own
//! expressions ([`Lowerer::substitute_expr_ident`]).

use super::*;

/// The `<Tabs>` a tab or panel belongs to.
#[derive(Clone, Copy)]
pub(super) struct TabsFrame<'a> {
    /// The selected tab's value.
    value: &'a Expression<'a>,
    /// Called with a tab's value when it is pressed.
    on_change: Option<&'a Expression<'a>>,
    /// Tabs and panels seen so far without a `value`: their index.
    next_tab: usize,
    next_panel: usize,
}

const VALUE: &str = "__ae_tabs_value";
const CHOSEN: &str = "__ae_tabs_chosen";
const SELECTED: &str = "__ae_tabs_selected";
const CHANGE: &str = "__ae_tabs_change";
const PANEL: &str = "__ae_tabs_panel";

/// Whether `tag` is one of the four tabs elements.
pub(super) fn is_tabs_tag(tag: &str) -> bool {
    matches!(tag, "Tabs" | "TabList" | "Tab" | "TabPanel")
}

impl<'a> Lowerer<'a> {
    /// Lowers a `<Tabs>`, `<TabList>`, `<Tab>` or `<TabPanel>` element into
    /// `parent` (see the module docs).
    pub(super) fn lower_tabs_element(
        &mut self,
        parent: &mut Parent<'_, '_>,
        elem: &'a JSXElement<'a>,
        tag: &str,
    ) -> Result<(), CompileError> {
        match tag {
            "Tabs" => self.lower_tabs_root(parent, elem),
            "TabList" => {
                let list = self.retag(elem, "HStack", &["role"]);
                let attrs = self.template_attrs("<X role=\"tablist\" />", &HashMap::new());
                let list = self.with_attrs(list, attrs);
                self.lower_jsx_element(parent, list)
            }
            "Tab" => self.lower_tab(parent, elem),
            _ => self.lower_tab_panel(parent, elem),
        }
    }

    fn lower_tabs_root(
        &mut self,
        parent: &mut Parent<'_, '_>,
        elem: &'a JSXElement<'a>,
    ) -> Result<(), CompileError> {
        let value = attr_expr(elem, &["value", "selectedIndex"], self);
        let on_change = attr_expr(elem, &["onChange", "onValueChange"], self);
        let Some(value) = value else {
            self.error_at(
                DiagnosticCode::UnsupportedJsxApi,
                "`<Tabs>` needs a `value`: the selected tab's value, held in state.".to_string(),
                elem.opening_element.span,
                "Aether's tabs are controlled: the selected tab lives in state the screen owns, so every platform renders the same selection and a deep link can restore it.",
                "Add `const [tab, setTab] = useState('first')` and write `<Tabs value={tab} onChange={setTab}>`.",
            );
            for child in &elem.children {
                self.lower_jsx_child(parent, child)?;
            }
            return Ok(());
        };
        let column = self.retag(
            elem,
            "VStack",
            &["value", "selectedIndex", "onChange", "onValueChange", "defaultValue"],
        );
        self.scope.tabs.push(TabsFrame { value, on_change, next_tab: 0, next_panel: 0 });
        let column: &'a JSXElement<'a> = self.allocator.alloc(column);
        let result = self.lower_jsx_element(parent, column);
        self.scope.tabs.pop();
        result
    }

    fn lower_tab(
        &mut self,
        parent: &mut Parent<'_, '_>,
        elem: &'a JSXElement<'a>,
    ) -> Result<(), CompileError> {
        let own_value = attr_expr(elem, &["value"], self);
        let selected = attr_expr(elem, &["selected", "aria-selected"], self);
        let on_click = attr_expr(elem, &["onClick", "onPress"], self);
        let index = match (own_value, self.scope.tabs.last_mut()) {
            (None, Some(frame)) => {
                frame.next_tab += 1;
                Some(frame.next_tab - 1)
            }
            _ => None,
        };
        let chosen =
            own_value.or_else(|| index.map(|i| self.alloc_number_expr(i as f64, elem.span)));
        let frame = self.scope.tabs.last().copied();

        let mut subs: HashMap<&'a str, &'a Expression<'a>> = HashMap::new();
        let selected_expr = match (selected, frame, chosen) {
            (Some(s), _, _) => Some(s),
            (None, Some(frame), Some(chosen)) => {
                subs.insert(VALUE, frame.value);
                subs.insert(CHOSEN, chosen);
                self.parse_template(&format!("{VALUE} === {CHOSEN}"))
                    .map(|t| self.substitute_expr_ident(t, &subs, self.scope.view, self.scope.view))
            }
            _ => None,
        };
        let mut template = String::from("<X role=\"tab\" variant=\"ghost\"");
        let mut subs: HashMap<&'a str, &'a Expression<'a>> = HashMap::new();
        if let Some(sel) = selected_expr {
            subs.insert(SELECTED, sel);
            template.push_str(&format!(" aria-selected={{{SELECTED}}}"));
            if !has_attr(elem, "style") {
                template.push_str(&format!(
                    " style={{{{borderRadius: 0, borderWidth: 0, borderBottomWidth: 2, borderStyle: 'solid', borderColor: {SELECTED} ? 'var(--color-primary)' : 'transparent', color: {SELECTED} ? 'var(--color-primary)' : 'var(--color-text-muted)'}}}}"
                ));
            }
        }
        if on_click.is_none() {
            if let (Some(frame), Some(chosen)) = (frame, chosen) {
                if let Some(handler) = frame.on_change.and_then(|f| self.call_with(f, chosen)) {
                    subs.insert(CHANGE, handler);
                    template.push_str(&format!(" onClick={{{CHANGE}}}"));
                }
            }
        }
        template.push_str(" />");
        let button = self.retag(elem, "Button", &["value", "selected", "aria-selected", "role"]);
        let attrs = self.template_attrs(&template, &subs);
        let button = self.with_attrs(button, attrs);
        self.lower_jsx_element(parent, button)
    }

    fn lower_tab_panel(
        &mut self,
        parent: &mut Parent<'_, '_>,
        elem: &'a JSXElement<'a>,
    ) -> Result<(), CompileError> {
        let own_value = attr_expr(elem, &["value"], self);
        let selected = attr_expr(elem, &["selected"], self);
        let index = match (own_value, self.scope.tabs.last_mut()) {
            (None, Some(frame)) => {
                frame.next_panel += 1;
                Some(frame.next_panel - 1)
            }
            _ => None,
        };
        let chosen =
            own_value.or_else(|| index.map(|i| self.alloc_number_expr(i as f64, elem.span)));
        let frame = self.scope.tabs.last().copied();
        let panel = self.retag(elem, "VStack", &["value", "selected", "role"]);
        let attrs = self.template_attrs("<X role=\"tabpanel\" />", &HashMap::new());
        let panel = self.with_attrs(panel, attrs);

        let mut subs: HashMap<&'a str, &'a Expression<'a>> = HashMap::new();
        let guard = match (selected, frame, chosen) {
            (Some(s), _, _) => {
                subs.insert(SELECTED, s);
                Some(format!("{SELECTED}"))
            }
            (None, Some(frame), Some(chosen)) => {
                subs.insert(VALUE, frame.value);
                subs.insert(CHOSEN, chosen);
                Some(format!("{VALUE} === {CHOSEN}"))
            }
            _ => None,
        };
        let Some(guard) = guard else {
            return self.lower_jsx_element(parent, panel);
        };
        let builder = AstBuilder::new(self.allocator);
        let panel_expr: &'a Expression<'a> = self.allocator.alloc(Expression::JSXElement(
            oxc_allocator::Box::new_in(panel.clone_in_with_semantic_ids(self.allocator), &builder),
        ));
        subs.insert(PANEL, panel_expr);
        let Some(template) = self.parse_template(&format!("<>{{{guard} ? {PANEL} : null}}</>"))
        else {
            return self.lower_jsx_element(parent, panel);
        };
        let substituted =
            self.substitute_expr_ident(template, &subs, self.scope.view, self.scope.view);
        match substituted {
            Expression::JSXFragment(frag) => {
                self.lower_fragment_children(parent, elem.span, &frag.children)
            }
            _ => self.lower_jsx_element(parent, panel),
        }
    }

    /// A copy of `elem` named `tag`, without the attributes in `drop`.
    fn retag(&self, elem: &'a JSXElement<'a>, tag: &str, drop: &[&str]) -> JSXElement<'a> {
        let mut copy = elem.clone_in_with_semantic_ids(self.allocator);
        let name: &'a str = self.allocator.alloc_str(tag);
        let rename = |n: &mut JSXElementName<'a>| match n {
            JSXElementName::IdentifierReference(id) => id.name = name.into(),
            JSXElementName::Identifier(id) => id.name = name.into(),
            _ => {}
        };
        rename(&mut copy.opening_element.name);
        if let Some(closing) = copy.closing_element.as_mut() {
            rename(&mut closing.name);
        }
        copy.opening_element.attributes.retain(|item| match item {
            JSXAttributeItem::Attribute(attr) => match &attr.name {
                JSXAttributeName::Identifier(id) => !drop.contains(&id.name.as_str()),
                JSXAttributeName::NamespacedName(_) => true,
            },
            JSXAttributeItem::SpreadAttribute(_) => true,
        });
        copy
    }

    /// The attributes of the element `template` parses to (`<X ... />`),
    /// with the placeholders in `subs` replaced.
    fn template_attrs(
        &self,
        template: &str,
        subs: &HashMap<&'a str, &'a Expression<'a>>,
    ) -> Vec<JSXAttributeItem<'a>> {
        let Some(parsed) = self.parse_template(template) else {
            return Vec::new();
        };
        let substituted =
            self.substitute_expr_ident(parsed, subs, self.scope.view, self.scope.view);
        match substituted {
            Expression::JSXElement(el) => el
                .opening_element
                .attributes
                .iter()
                .map(|a| a.clone_in_with_semantic_ids(self.allocator))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// `elem` with `attrs` appended, allocated in the arena.
    fn with_attrs(
        &self,
        mut elem: JSXElement<'a>,
        attrs: Vec<JSXAttributeItem<'a>>,
    ) -> &'a JSXElement<'a> {
        for attr in attrs {
            elem.opening_element.attributes.push(attr);
        }
        self.allocator.alloc(elem)
    }

    /// A handler that calls `f` with `arg`: `() => f(arg)` for a name or a
    /// member (`setTab`, `state.setTab`), and for an arrow or function of
    /// one parameter its body with the parameter read as `arg`
    /// (`(v) => setTab(v)` becomes `() => setTab(arg)`).
    fn call_with(
        &self,
        f: &'a Expression<'a>,
        arg: &'a Expression<'a>,
    ) -> Option<&'a Expression<'a>> {
        let mut subs: HashMap<&'a str, &'a Expression<'a>> = HashMap::new();
        if let Expression::ArrowFunctionExpression(arrow) = f.without_parentheses() {
            if let [param] = arrow.params.items.as_slice() {
                if let BindingPattern::BindingIdentifier(id) = &param.pattern {
                    let mut copy = arrow.clone_in_with_semantic_ids(self.allocator);
                    copy.params.items.clear();
                    let copy: &'a Expression<'a> =
                        self.allocator.alloc(Expression::ArrowFunctionExpression(copy));
                    subs.insert(id.name.as_str(), arg);
                    return Some(self.substitute_body_ident(copy, &subs));
                }
            }
            if arrow.params.items.is_empty() {
                return Some(f);
            }
        }
        subs.insert(CHANGE, f);
        subs.insert(CHOSEN, arg);
        let template = self.parse_template(&format!("() => {CHANGE}({CHOSEN})"))?;
        Some(self.substitute_expr_ident(template, &subs, self.scope.view, self.scope.view))
    }

    /// `expr`, an arrow whose parameters were removed, with every read of
    /// a name in `subs` inside its body replaced.
    fn substitute_body_ident(
        &self,
        expr: &'a Expression<'a>,
        subs: &HashMap<&'a str, &'a Expression<'a>>,
    ) -> &'a Expression<'a> {
        use oxc_ast_visit::{walk_mut, VisitMut};
        struct Subst<'b, 'a> {
            subs: &'b HashMap<&'a str, &'a Expression<'a>>,
            allocator: &'a Allocator,
        }
        impl<'a> VisitMut<'a> for Subst<'_, 'a> {
            fn visit_expression(&mut self, expr: &mut Expression<'a>) {
                if let Expression::Identifier(ident) = expr {
                    if let Some(&rep) = self.subs.get(ident.name.as_str()) {
                        *expr = rep.clone_in_with_semantic_ids(self.allocator);
                    }
                    return;
                }
                walk_mut::walk_expression(self, expr);
            }
        }
        let mut copy = expr.clone_in_with_semantic_ids(self.allocator);
        Subst { subs, allocator: self.allocator }.visit_expression(&mut copy);
        self.allocator.alloc(copy)
    }

    fn alloc_number_expr(&self, n: f64, span: Span) -> &'a Expression<'a> {
        let builder = AstBuilder::new(self.allocator);
        self.allocator.alloc(Expression::new_numeric_literal(
            span,
            n,
            None,
            NumberBase::Decimal,
            &builder,
        ))
    }
}

/// The expression of the first attribute of `elem` named one of `names`:
/// `{expr}` as written, `"text"` as a string literal, and a bare attribute
/// as `true`.
fn attr_expr<'a>(
    elem: &'a JSXElement<'a>,
    names: &[&str],
    cx: &Lowerer<'a>,
) -> Option<&'a Expression<'a>> {
    let builder = AstBuilder::new(cx.allocator);
    elem.opening_element.attributes.iter().find_map(|item| {
        let JSXAttributeItem::Attribute(attr) = item else { return None };
        let JSXAttributeName::Identifier(id) = &attr.name else { return None };
        if !names.contains(&id.name.as_str()) {
            return None;
        }
        match &attr.value {
            Some(JSXAttributeValue::ExpressionContainer(c)) => c.expression.as_expression(),
            Some(JSXAttributeValue::StringLiteral(s)) => {
                Some(&*cx.allocator.alloc(Expression::new_string_literal(
                    s.span,
                    s.value.as_str(),
                    None,
                    &builder,
                )))
            }
            None => Some(
                &*cx.allocator.alloc(Expression::new_boolean_literal(attr.span, true, &builder)),
            ),
            _ => None,
        }
    })
}

fn has_attr(elem: &JSXElement<'_>, name: &str) -> bool {
    elem.opening_element.attributes.iter().any(|item| {
        matches!(item, JSXAttributeItem::Attribute(attr)
            if matches!(&attr.name, JSXAttributeName::Identifier(id) if id.name == name))
    })
}
