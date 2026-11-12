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

//! Localization idioms, matched on the file's syntax tree and inside every string
//! interpolation: gen-l10n getters (`l10n.cartTitle`, `l10n.itemCount(n)`) become catalog
//! lookups (`l10n.t('cart.title', {'count': n})`), and the Flutter / `intl` locale and
//! formatting APIs become the runtime's (`l10n.changeLocale`, `l10n.formatNumber`, ...).

use super::classes::dart_quote;
use super::{IdiomContext, Message, MessageKind};
use crate::syntax::{named, DartCode, Edits, Kind, Node};

/// Members of the runtime's `l10n` object: never gen-l10n getters.
const INTERNAL_L10N_MEMBERS: &[&str] = &[
    "t",
    "rich",
    "formatNumber",
    "parseNumber",
    "formatDateTime",
    "formatRelativeTime",
    "formatList",
    "changeLocale",
    "language",
    "dir",
    "localeName",
];

/// `AppLocalizations.of(context)` without its null assertion: the runtime's localizations are
/// always present.
pub(super) fn app_localizations_not_null(src: &str) -> Option<String> {
    let code = DartCode::new(src);
    let mut edits = Edits::default();
    code.tree().walk(&mut |n| {
        let Kind::Group { tag: "assert", children } = &n.kind else { return };
        let Some((callee, args)) = children[0].call() else { return };
        if callee.qualified() == Some(("AppLocalizations", "of"))
            && args.len() == 1
            && args[0].ident() == Some("context")
        {
            edits.replace(n.range.clone(), code.text(&children[0].range).to_string());
        }
    });
    edits.apply(src)
}

/// The variables holding `AppLocalizations.of(context)`.
pub(super) fn l10n_vars(src: &str) -> Vec<String> {
    let code = DartCode::new(src);
    let mut out = Vec::new();
    code.tree().walk(&mut |n| {
        let Kind::VarDecl(vars) = &n.kind else { return };
        if !matches!(code.text(&n.range).split_whitespace().next(), Some("final" | "var")) {
            return;
        }
        for v in vars {
            let Kind::Variable { name, init: Some(init), .. } = &v.kind else { continue };
            let call = match &init.kind {
                Kind::Group { tag: "assert", children } => &children[0],
                _ => init.as_ref(),
            };
            if call.call().is_some_and(|(c, _)| c.qualified() == Some(("AppLocalizations", "of"))) {
                out.push(name.clone());
            }
        }
    });
    out
}

/// gen-l10n getters and methods on an `AppLocalizations` variable -> catalog lookups.
pub(super) fn l10n_getters(src: &str, ctx: &IdiomContext, vars: &[String]) -> Option<String> {
    let code = DartCode::new(src);
    let mut edits = Edits::default();
    code.tree().walk(&mut |n| {
        // `l10n.getter(args)` before `l10n.getter`: an enclosing call is visited first.
        let (member, args) = match &n.kind {
            Kind::Call { callee, args } => (callee.as_ref(), Some(args.as_slice())),
            Kind::Member { .. } => (n, None),
            _ => return,
        };
        let Kind::Member { target, name: getter, null_safe: false } = &member.kind else { return };
        let Some(v) = target.ident().filter(|t| vars.iter().any(|x| x == t)) else { return };
        if INTERNAL_L10N_MEMBERS.contains(&getter.as_str()) {
            return;
        }
        // Without a catalog (snippets, unit tests) the getter name is the message key.
        let fallback;
        let msg = match ctx.messages.get(getter.as_str()) {
            Some(m) => m,
            None if ctx.messages.is_empty() => {
                fallback = Message {
                    key: getter.clone(),
                    kind: MessageKind::Simple,
                    placeholders: Vec::new(),
                };
                &fallback
            }
            None => return,
        };
        let args: Vec<&str> =
            args.unwrap_or_default().iter().map(|a| code.text(&a.range)).collect();
        let key = dart_quote(&msg.key);
        let params: Vec<String> = match msg.kind {
            MessageKind::Plural => {
                args.first().map(|a| vec![format!("'count': {a}")]).unwrap_or_default()
            }
            MessageKind::Ordinal => args
                .first()
                .map(|a| vec![format!("'count': {a}"), "'ordinal': true".to_string()])
                .unwrap_or_default(),
            MessageKind::Select => {
                args.first().map(|a| vec![format!("'context': {a}")]).unwrap_or_default()
            }
            MessageKind::Simple => msg
                .placeholders
                .iter()
                .zip(args.iter())
                .map(|(p, a)| format!("{}: {a}", dart_quote(p)))
                .collect(),
        };
        let call = if params.is_empty() {
            format!("{v}.t({key})")
        } else {
            format!("{v}.t({key}, {{{}}})", params.join(", "))
        };
        edits.replace(n.range.clone(), call);
    });
    edits.apply(src)
}

/// The first string literal in `n`.
fn first_string(n: &Node) -> Option<String> {
    let mut out = None;
    n.walk(&mut |c| {
        if out.is_none() {
            if let Kind::Str(v, _) = &c.kind {
                out = Some(v.clone());
            }
        }
    });
    out
}

/// Locale APIs -> the runtime's `l10n`: `context.setLocale(Locale('es'))`,
/// `context.resetLocale()`, `Localizations.localeOf(context).languageCode`,
/// `Directionality.of(context).name`, and `PlatformDispatcher.instance.locale`.
pub(super) fn locale_apis(src: &str, l10n: &str) -> Option<String> {
    let code = DartCode::new(src);
    let mut edits = Edits::default();
    code.tree().walk(&mut |n| match &n.kind {
        Kind::Call { callee, args } => match callee.qualified() {
            Some(("context", "resetLocale")) => {
                edits.replace(n.range.clone(), format!("{l10n}.changeLocale()"))
            }
            Some(("context", "setLocale")) => {
                if let Some(lang) = args.iter().find_map(first_string) {
                    edits.replace(
                        n.range.clone(),
                        format!("{l10n}.changeLocale({})", dart_quote(&lang)),
                    );
                }
            }
            _ => {}
        },
        Kind::Member { target, name, null_safe: false } => {
            let of = target.call().and_then(|(c, _)| c.qualified());
            match (of, name.as_str()) {
                (Some(("Localizations", "localeOf")), "languageCode") => {
                    edits.replace(n.range.clone(), format!("{l10n}.language"))
                }
                (Some(("Directionality", "of")), "name") => {
                    edits.replace(n.range.clone(), format!("{l10n}.dir()"))
                }
                _ if name == "locale"
                    && target.qualified() == Some(("PlatformDispatcher", "instance")) =>
                {
                    edits.replace(n.range.clone(), "Localizations.localeOf(context)")
                }
                _ => {}
            }
        }
        _ => {}
    });
    edits.apply(src)
}

fn strip_from_millis(v: &str) -> String {
    let t = v.trim();
    for prefix in ["DateTime.fromMillisecondsSinceEpoch(", "DateTime.fromMillisecondsSinceEpoch ("]
    {
        if let Some(inner) = t.strip_prefix(prefix).and_then(|r| r.strip_suffix(')')) {
            return inner.split(',').next().unwrap_or(inner).trim().to_string();
        }
    }
    t.to_string()
}

/// `intl` formatters -> the runtime's: `NumberFormat.simpleCurrency(name: 'EUR').format(x)`,
/// `NumberFormat.percentPattern().format(x)`, `NumberFormat...tryParse(s)`,
/// `DateFormat.yMMMMd().format(d)`, `RelativeTimeFormat(...).format(n, unit)`, and
/// `ListFormat().format(items)`.
pub(super) fn intl_formatting(src: &str, l10n: &str) -> Option<String> {
    let code = DartCode::new(src);
    let mut edits = Edits::default();
    code.tree().walk(&mut |n| {
        let Some((callee, fargs)) = n.call() else { return };
        let Kind::Member { target, name: method, null_safe: false } = &callee.kind else { return };
        let Some((ctor_callee, ctor_args)) = target.without_const().call() else { return };
        let (class, ctor) = match &ctor_callee.kind {
            Kind::Ident(c) => (c.as_str(), None),
            Kind::Member { target: t, name, .. } => match t.ident() {
                Some(c) => (c, Some(name.as_str())),
                None => return,
            },
            _ => return,
        };
        if !matches!(class, "NumberFormat" | "DateFormat" | "RelativeTimeFormat" | "ListFormat") {
            return;
        }
        let parsing = class == "NumberFormat" && matches!(method.as_str(), "parse" | "tryParse");
        if method != "format" && !parsing {
            return;
        }
        let Some(value) = fargs.first().map(|a| code.text(&a.range).to_string()) else { return };
        let arg_text = |name: &str| named(ctor_args, name).map(|a| code.text(&a.range).to_string());
        let replacement = match class {
            "NumberFormat" if parsing => {
                let name = arg_text("name").map(|a| a.trim_matches(['\'', '"']).to_string());
                let locale = arg_text("locale").map(|a| a.replace('_', "-"));
                match (ctor, locale) {
                    (Some("simpleCurrency" | "currency"), Some(loc)) => format!(
                        "{l10n}.parseNumber({value}, style: 'currency', currency: '{}', locale: {loc})",
                        name.unwrap_or_else(|| "USD".to_string())
                    ),
                    (Some("simpleCurrency" | "currency"), None) => format!(
                        "{l10n}.parseNumber({value}, 'currency:{}')",
                        name.unwrap_or_else(|| "USD".to_string())
                    ),
                    _ => format!("{l10n}.parseNumber({value})"),
                }
            }
            "NumberFormat" => {
                let name = arg_text("name").map(|a| a.trim_matches(['\'', '"']).to_string());
                let locale = arg_text("locale").map(|a| a.replace('_', "-"));
                match ctor {
                    Some("percentPattern") => format!("{l10n}.formatNumber({value}, 'percent')"),
                    Some("compact" | "compactLong") => format!("{l10n}.formatNumber({value}, 'compact')"),
                    Some("simpleCurrency" | "currency") => {
                        let cur = name.unwrap_or_else(|| "USD".to_string());
                        match locale {
                            Some(loc) => format!(
                                "{l10n}.formatNumber({value}, style: 'currency', currency: '{cur}', locale: {loc})"
                            ),
                            None => format!("{l10n}.formatNumber({value}, 'currency:{cur}')"),
                        }
                    }
                    _ => format!("{l10n}.formatNumber({value})"),
                }
            }
            "DateFormat" => {
                let style = match ctor {
                    Some("yMMMMEEEEd") => "full",
                    Some("yMMMMd") => "long",
                    Some("yMMMd") => "medium",
                    _ => "short",
                };
                format!("{l10n}.formatDateTime({}, '{style}')", strip_from_millis(&value))
            }
            "RelativeTimeFormat" => {
                let Some(unit) =
                    fargs.get(1).map(|a| code.text(&a.range).rsplit('.').next().unwrap_or("").to_string())
                else {
                    return;
                };
                let auto = ctor_args.iter().any(|a| code.text(&a.range).ends_with("RelativeTimeNumeric.auto"));
                if auto {
                    format!("{l10n}.formatRelativeTime({value}, '{unit}', {{'numeric': 'auto'}})")
                } else {
                    format!("{l10n}.formatRelativeTime({value}, '{unit}')")
                }
            }
            _ => format!("{l10n}.formatList({value})"),
        };
        edits.replace(n.range.clone(), replacement);
    });
    edits.apply(src)
}
