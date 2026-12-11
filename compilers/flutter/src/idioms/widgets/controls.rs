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

//! Material controls: buttons, progress, selection controls, disclosure, gauges, and
//! translated rich text.

use super::{dart_quote, Arg, Call, Ex, Lowered, BUTTONS};
use crate::syntax::Kind;

/// `ExpansionTile(initiallyExpanded: e, title: t, children: [...])` ->
/// `ExpansionTile(open: e, children: [Summary(child: t), ...])`.
pub(super) fn expansion_tile(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let Some(title) = call.named("title") else { return Lowered::Keep };
    let mut args = Vec::new();
    if let Some(e) = call.named("initiallyExpanded") {
        args.push(Arg::named("open", e.text()));
    }
    // The summary row: `leading`, then `title` over `subtitle`, then `trailing` (the widget
    // slots of a `ListTile`, which `ExpansionTile` is).
    let mut heading = title.text().to_string();
    if let Some(sub) = call.named("subtitle") {
        heading = format!(
            "Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [{heading}, {}])",
            sub.text()
        );
    }
    let leading = call.named("leading").map(|l| l.text().to_string());
    let trailing = call.named("trailing").map(|t| t.text().to_string());
    if leading.is_some() || trailing.is_some() {
        let mut row = Vec::new();
        row.extend(leading);
        row.push(format!("Expanded(child: {heading})"));
        row.extend(trailing);
        heading = format!("Row(children: [{}])", row.join(", "));
    }
    let mut children = vec![format!("Summary(child: {heading})")];
    if let Some(kids) = call.named("children") {
        match kids.list() {
            Some(items) => children.extend(items.iter().map(|k| k.text().to_string())),
            None => children.push(format!("...{}", kids.text())),
        }
    }
    for a in &call.args {
        if !matches!(
            a.name.as_deref(),
            Some("initiallyExpanded" | "title" | "subtitle" | "leading" | "trailing" | "children")
        ) {
            args.push(a.clone());
        }
    }
    args.push(Arg::named("children", format!("[{}]", children.join(", "))));
    Lowered::Replace(Call::new("ExpansionTile", args).render())
}

/// `AnimatedCrossFade(firstChild: a, secondChild: b, crossFadeState: s, duration: d, ...)` ->
/// `Container(child: ...)` selecting between `a` and `b`. With a literal `duration:`
/// (`Duration(milliseconds: 250)`), each child is wrapped in
/// `AnimatedSwitcher(duration: d, reverseDuration: Duration.zero, ...)`, so the incoming child
/// fades in and the outgoing one is removed at once (STATE_SEMANTICS.md §17.4; Aether keeps an
/// exiting node in its layout box, so fading it out would stack both children). Curves are
/// dropped: the fade is linear, like `AnimatedSwitcher`'s. A non-literal `duration:` switches
/// without a transition.
pub(super) fn animated_cross_fade(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let (Some(first), Some(second)) = (call.named("firstChild"), call.named("secondChild")) else {
        return Lowered::Keep;
    };
    let duration = call
        .named("duration")
        .map(|d| d.text().to_string())
        .filter(|d| crate::lower::motion::duration_ms_text(d).is_some());
    let fade = |child: &str| match &duration {
        Some(d) => format!(
            "AnimatedSwitcher(duration: {d}, reverseDuration: Duration.zero, child: {child})"
        ),
        None => child.to_string(),
    };
    if let Some(state) = call.named("crossFadeState") {
        if let Some((cond, then, _els)) = state.ternary() {
            let show_first_then = then.text().ends_with("showFirst");
            let (a, b) = if show_first_then { (first, second) } else { (second, first) };
            return Lowered::Replace(format!(
                "Container(child: {} ? {} : {})",
                cond.text(),
                fade(a.text()),
                fade(b.text())
            ));
        }
        if state.text().ends_with("showSecond") {
            return Lowered::Replace(format!("Container(child: {})", second.text()));
        }
    }
    Lowered::Replace(format!("Container(child: {})", first.text()))
}

/// `StyledText(text: l10n.t('key'), style: s, tags: {'b': StyledTextTag(...),
/// 'link': StyledTextActionTag((text, attrs) => go())})` (package:styled_text) ->
/// `l10n.rich('key', style: s, components: {'b': const Text(''), 'link': TextButton(...)})`.
pub(super) fn styled_text(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let unsupported = || {
        Lowered::unsupported("`StyledText(text:)` must be a translated message, `l10n.t('key')`")
    };
    let Some(text) = call.named("text") else { return unsupported() };
    let Some(tcall) = text.call() else { return unsupported() };
    if tcall.ctor.as_deref() != Some("t") || tcall.args.len() != 1 {
        return unsupported();
    }
    let l10n = tcall.name.as_str();
    let Some(key) = tcall.positional().and_then(Ex::string_lit) else {
        return unsupported();
    };
    let mut args = vec![Arg::positional(dart_quote(key))];
    if let Some(style) = call.named("style") {
        args.push(Arg::named("style", style.text()));
    }
    if let Some(entries) = call.named("tags").and_then(Ex::map_pairs) {
        let mut comps = Vec::new();
        for (k, value) in &entries {
            let Some(name) = k.string_lit() else { continue };
            let comp = match value.call() {
                Some(tag) if tag.name == "StyledTextActionTag" => {
                    match tag.positional().and_then(Ex::as_zero_arg_closure) {
                        Some(body) => {
                            format!("TextButton(onPressed: {body}, child: const Text(''))")
                        }
                        None => "const Text('')".to_string(),
                    }
                }
                _ => "const Text('')".to_string(),
            };
            comps.push(format!("{}: {comp}", dart_quote(name)));
        }
        args.push(Arg::named("components", format!("{{{}}}", comps.join(", "))));
    }
    let rendered: Vec<String> = args.iter().map(Arg::render).collect();
    Lowered::Replace(format!("{l10n}.rich({})", rendered.join(", ")))
}

/// `style: FilledButton.styleFrom(visualDensity: v)` -> `visualDensity: v` on the button.
pub(super) fn button_style(call: &Call) -> Lowered {
    let Some(style) = call.named("style") else { return Lowered::Keep };
    let Some(sf) = style.call() else { return Lowered::Keep };
    if !BUTTONS.contains(&sf.name.as_str()) || sf.ctor.as_deref() != Some("styleFrom") {
        return Lowered::Keep;
    }
    let Some(vd) = sf.named("visualDensity") else { return Lowered::Keep };
    let rest: Vec<Arg> =
        sf.args.iter().filter(|a| a.name.as_deref() != Some("visualDensity")).cloned().collect();
    let mut out = call.clone();
    out.args = Vec::new();
    let mut first = true;
    for a in &call.args {
        // `named` reads the first `style:`; a repeated one is left as written.
        if a.name.as_deref() == Some("style") && std::mem::take(&mut first) {
            out.args.push(Arg::named("visualDensity", vd.text()));
            if !rest.is_empty() {
                let style =
                    Call { name: sf.name.clone(), ctor: sf.ctor.clone(), args: rest.clone() };
                out.args.push(Arg::named("style", style.render()));
            }
        } else {
            out.args.push(a.clone());
        }
    }
    Lowered::Replace(out.render())
}

fn negate(cond: &str) -> String {
    let c = cond.trim();
    let word = |s: &str| s.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.');
    if let Some(inner) = c.strip_prefix('!') {
        if word(inner) {
            return inner.to_string();
        }
    }
    if word(c) {
        format!("!{c}")
    } else {
        format!("!({c})")
    }
}

/// `onPressed: enabled ? handler : null` -> `disabled: !enabled, onPressed: handler`, and
/// `child: Text('English', locale: const Locale('en'))` -> `lang: 'en'` on the button.
pub(super) fn disabled_button(call: &Call) -> Lowered {
    let Some(on) = call.named("onPressed") else { return Lowered::Keep };
    // The button's language, from its label's `locale:`.
    let mut lang = None;
    let mut child = None;
    if let Some(text) = call.named("child").and_then(Ex::call) {
        if text.name == "Text" && text.ctor.is_none() {
            if let Some(loc) = text.named("locale") {
                if let Some(code) = loc.first_string_lit() {
                    lang = Some(dart_quote(&code));
                    let mut t = text.clone();
                    t.args.retain(|a| a.name.as_deref() != Some("locale"));
                    child = Some(t.render());
                }
            }
        }
    }
    let pressed = on.ternary().and_then(|(c, a, b)| {
        if b.is_null() {
            Some((negate(c.text()), a.text().to_string()))
        } else if a.is_null() {
            Some((c.text().trim().to_string(), b.text().to_string()))
        } else {
            None
        }
    });
    if pressed.is_none() && lang.is_none() {
        return Lowered::Keep;
    }
    let mut out = call.clone();
    out.args = Vec::new();
    let (mut first_child, mut first_on) = (true, true);
    for a in &call.args {
        match a.name.as_deref() {
            Some("child") if child.is_some() && std::mem::take(&mut first_child) => {
                out.args.push(Arg::named("child", child.as_deref().unwrap_or_default()));
            }
            Some("onPressed") if std::mem::take(&mut first_on) => {
                if let Some(l) = &lang {
                    out.args.push(Arg::named("lang", l));
                }
                match &pressed {
                    Some((disabled, handler)) => {
                        out.args.push(Arg::named("disabled", disabled));
                        out.args.push(Arg::named("onPressed", handler));
                    }
                    None => out.args.push(a.clone()),
                }
            }
            _ => out.args.push(a.clone()),
        }
    }
    Lowered::Replace(out.render())
}

/// `Semantics(label: x, child: Switch(...))` -> `Switch(semanticLabel: x, ...)` for controls
/// whose lowering reads an accessible label.
pub(super) fn semantics_on_control(call: &Call) -> Lowered {
    if call.ctor.is_some() || call.args.len() != 2 {
        return Lowered::Keep;
    }
    let (Some(label), Some(child)) = (call.named("label"), call.named("child")) else {
        return Lowered::Keep;
    };
    let Some(mut control) = child.call() else { return Lowered::Keep };
    if !matches!(
        control.name.as_str(),
        "Switch" | "FilledButton" | "ElevatedButton" | "OutlinedButton" | "TextButton"
    ) {
        return Lowered::Keep;
    }
    control.args.insert(0, Arg::named("semanticLabel", label.text()));
    Lowered::Replace(control.render())
}

/// `SizedBox.square(dimension: 20, child: CircularProgressIndicator(...))` (or equal `width:`
/// and `height:`) -> `CircularProgressIndicator(size: 'small')`.
pub(super) fn sized_progress(call: &Call) -> Lowered {
    let dim = match call.ctor.as_deref() {
        Some("square") => call.named("dimension").map(|a| a.text().to_string()),
        None => match (call.named("width"), call.named("height")) {
            (Some(w), Some(h)) if w.text() == h.text() => Some(w.text().to_string()),
            _ => None,
        },
        _ => None,
    };
    let Some(child) = call.named("child") else { return Lowered::Keep };
    if child.call().is_none_or(|c| c.name != "CircularProgressIndicator") {
        return Lowered::Keep;
    }
    let Some(dim) = dim.and_then(|d| d.parse::<f64>().ok()) else { return Lowered::Keep };
    let size = if dim <= 24.0 { "small" } else { "large" };
    Lowered::Replace(format!("CircularProgressIndicator(size: '{size}')"))
}

/// Indeterminate `LinearProgressIndicator()` -> `LinearProgressIndicator(max: 100)`;
/// `LinearProgressIndicator(value: v / 100)` -> `LinearProgressIndicator(value: v, max: 100)`.
pub(super) fn linear_progress(call: &Call) -> Lowered {
    if call.ctor.is_some() || call.named("max").is_some() {
        return Lowered::Keep;
    }
    let mut out = call.clone();
    match call.named("value") {
        None => out.args.push(Arg::named("max", "100")),
        Some(v) => {
            let t = v.text();
            let Some(num) = t.strip_suffix("/ 100").or_else(|| t.strip_suffix("/100")) else {
                return Lowered::Keep;
            };
            out.args = Vec::new();
            let mut first = true;
            for a in &call.args {
                if a.name.as_deref() == Some("value") && std::mem::take(&mut first) {
                    out.args.push(Arg::named("value", num.trim()));
                    out.args.push(Arg::named("max", "100"));
                } else {
                    out.args.push(a.clone());
                }
            }
        }
    }
    Lowered::Replace(out.render())
}

/// `(selection) => setState(() => x = selection.first)` -> `... x = selection)`.
fn without_set_first(cb: &Ex) -> String {
    match cb.closure_first_param() {
        Some(param) => cb.text().replace(&format!("{param}.first"), &param),
        None => cb.text().to_string(),
    }
}

/// `(date) => setState(() => d = date.toIso8601String().substring(0, 10))` -> `... = date`.
fn without_date_format(cb: &Ex) -> String {
    match cb.closure_first_param() {
        Some(param) => cb
            .text()
            .replace(&format!("{param}.toIso8601String().substring(0, 10)"), &param)
            .replace(&format!("{param}.toIso8601String().split('T').first"), &param),
        None => cb.text().to_string(),
    }
}

/// `SegmentedButton<T>(segments: [ButtonSegment(value: 'a', label: ...), ...], selected: {x},
/// onSelectionChanged: (s) => setState(() => x = s.first))` -> `SegmentedControl(value: x,
/// options: const ['a', ...], onChanged: ...)`.
pub(super) fn segmented_button(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let (Some(segs), Some(sel)) = (call.named("segments"), call.named("selected")) else {
        return Lowered::unsupported(
            "`SegmentedButton` needs `segments:` and `selected:` to lower to a segmented control",
        );
    };
    let Some(items) = segs.list() else {
        return Lowered::unsupported(
            "`SegmentedButton(segments:)` must be a list literal of `ButtonSegment`s",
        );
    };
    // `(value, label)`: the label is a `Text('...')` literal's string, when there is one.
    let segments: Vec<(String, Option<String>)> = items
        .iter()
        .filter_map(|seg| {
            let seg = seg.call()?;
            let value = seg.named("value")?.text().to_string();
            let label = seg
                .named("label")
                .and_then(|l| l.call().filter(|c| c.name == "Text" && c.ctor.is_none()))
                .and_then(|t| t.positional().and_then(Ex::string_lit).map(dart_quote));
            Some((value, label))
        })
        .collect();
    // Labels that differ from their values (`value: 'jsx', label: Text('JSX')`) keep both.
    let options: Vec<String> = if segments.iter().any(|(v, l)| l.as_ref().is_some_and(|l| l != v)) {
        segments
            .iter()
            .map(|(v, l)| format!("{{'label': {}, 'value': {v}}}", l.as_deref().unwrap_or(v)))
            .collect()
    } else {
        segments.into_iter().map(|(v, _)| v).collect()
    };
    let sel_text = sel.text().trim().trim_start_matches("const").trim();
    let value = sel_text.trim_start_matches('{').trim_end_matches('}').trim().trim_end_matches(',');
    let mut args = vec![
        Arg::named("value", value),
        Arg::named("options", format!("const [{}]", options.join(", "))),
    ];
    if let Some(cb) = call.named("onSelectionChanged") {
        args.push(Arg::named("onChanged", without_set_first(cb)));
    }
    if let Some(style) = call.named("style") {
        args.push(Arg::named("style", style.text()));
    }
    Lowered::Replace(Call::new("SegmentedControl", args).render())
}

/// `DropdownButton<T>(items: [...].map((p) => DropdownMenuItem(value: p, child: Text(p)))
/// .toList(), ...)` -> `options: const [...]` on the dropdown.
pub(super) fn dropdown_button(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let Some(items) = call.named("items") else { return Lowered::Keep };
    let node = items.node();
    let map_call = match node.call() {
        Some((callee, [])) => match &callee.kind {
            Kind::Member { target, name, null_safe: false } if name == "toList" => target.as_ref(),
            _ => node,
        },
        _ => node,
    };
    let Some((callee, _)) = map_call.call() else { return Lowered::Keep };
    let Kind::Member { target, name, null_safe: false } = &callee.kind else {
        return Lowered::Keep;
    };
    if name != "map" {
        return Lowered::Keep;
    }
    let list_node = target.without_const();
    if !matches!(list_node.kind, Kind::List(_)) {
        return Lowered::Keep;
    }
    let list = items.code().text(&list_node.range).to_string();
    let mut out = call.clone();
    if let Some(a) = out.args.iter_mut().find(|a| a.name.as_deref() == Some("items")) {
        *a = Arg::named("options", format!("const {list}"));
    }
    Lowered::Replace(out.render())
}

/// `CheckboxListTile(value: v, title: Text('x'), onChanged: f)` -> `Checkbox(value: v, label:
/// 'x', onChanged: f)`.
pub(super) fn checkbox_list_tile(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let Some(title) = call.named("title") else { return Lowered::Keep };
    let Some(tcall) = title.call().filter(|c| c.name == "Text" && c.ctor.is_none()) else {
        return Lowered::Keep;
    };
    let Some(label) = tcall.positional().and_then(Ex::string_lit).map(dart_quote) else {
        return Lowered::Keep;
    };
    let mut args = Vec::new();
    for a in &call.args {
        match a.name.as_deref() {
            Some("title") => args.push(Arg::named("label", &label)),
            Some("controlAffinity" | "contentPadding" | "dense") => {}
            _ => args.push(a.clone()),
        }
    }
    Lowered::Replace(Call::new("Checkbox", args).render())
}

/// `InputDatePickerFormField(initialDate: DateTime.parse(d), fieldHintText: h,
/// onDateSubmitted: (date) => setState(() => d = ...))` -> `DatePicker(value: d, placeholder:
/// h, onChanged: ...)`.
pub(super) fn date_picker_field(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let Some(init) = call.named("initialDate") else {
        return Lowered::unsupported(
            "`InputDatePickerFormField` needs `initialDate:` to lower to a date picker",
        );
    };
    let it = init.text();
    let value = it.strip_prefix("DateTime.parse(").and_then(|r| r.strip_suffix(')')).unwrap_or(it);
    let mut args = vec![Arg::named("value", value)];
    if let Some(h) = call.named("fieldHintText") {
        args.push(Arg::named("placeholder", h.text()));
    }
    if let Some(cb) = call.named("onDateSubmitted") {
        args.push(Arg::named("onChanged", without_date_format(cb)));
    }
    Lowered::Replace(Call::new("DatePicker", args).render())
}

fn is_green(color: &str) -> bool {
    let c = color.trim().trim_start_matches("const ").trim();
    if c.starts_with("Colors.green")
        || c.starts_with("Colors.lightGreen")
        || c.starts_with("Colors.teal")
    {
        return true;
    }
    let hex = c.strip_prefix("Color(0x").or_else(|| c.strip_prefix("Color(0X"));
    let Some(hex) = hex.and_then(|h| h.strip_suffix(')')) else { return false };
    let Ok(v) = u32::from_str_radix(hex, 16) else { return false };
    let (r, g, b) = ((v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF);
    g > r && g > b
}

fn format_number(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// `SfLinearGauge(minimum:, maximum:, ranges: [LinearGaugeRange(...)], barPointers:
/// [LinearBarPointer(value: v)])` (syncfusion_flutter_gauges) -> `Meter(value:, min:, max:,
/// low:, high:, optimum:)`.
///
/// The ranges, sorted by `startValue`, partition the scale into zones like `<meter>`'s: the
/// first boundary is `low` and the last is `high`. The optimum zone is the green range (a
/// `Colors.green*` / `Colors.teal*` colour, or a `Color(0x...)` whose green channel
/// dominates), else the first range, and `optimum` is its midpoint.
pub(super) fn linear_gauge(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let min = call.named("minimum").map_or("0".to_string(), |a| a.text().to_string());
    let max = call.named("maximum").map_or("100".to_string(), |a| a.text().to_string());
    let value = ["barPointers", "markerPointers"].iter().find_map(|list| {
        let items = call.named(list)?.list()?;
        items.first()?.call()?.named("value").map(|v| v.text().to_string())
    });
    let Some(value) = value else {
        return Lowered::unsupported(
            "`SfLinearGauge` needs a `barPointers:` or `markerPointers:` pointer with a `value:` to lower to a meter",
        );
    };
    let mut args =
        vec![Arg::named("value", &value), Arg::named("min", &min), Arg::named("max", &max)];
    let mut ranges: Vec<(f64, f64, String, bool)> = Vec::new();
    for r in call.named("ranges").and_then(Ex::list).unwrap_or_default() {
        let Some(range) = r.call() else { continue };
        let start = range.named("startValue").map_or("0".to_string(), |a| a.text().to_string());
        let end = range.named("endValue").map_or("100".to_string(), |a| a.text().to_string());
        let (Ok(sv), Ok(ev)) = (start.parse::<f64>(), end.parse::<f64>()) else { continue };
        let green = range.named("color").is_some_and(|c| is_green(c.text()));
        ranges.push((sv, ev, end, green));
    }
    ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
    if ranges.len() >= 2 {
        args.push(Arg::named("low", &ranges[0].2));
        args.push(Arg::named("high", &ranges[ranges.len() - 2].2));
        let best = ranges.iter().find(|r| r.3).unwrap_or(&ranges[0]);
        args.push(Arg::named("optimum", format_number((best.0 + best.1) / 2.0)));
    }
    if let Some(k) = call.named("key") {
        args.push(Arg::named("key", k.text()));
    }
    Lowered::Replace(Call::new("Meter", args).render())
}
