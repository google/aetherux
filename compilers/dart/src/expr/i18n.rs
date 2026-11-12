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

//! Lowers Flutter `AppLocalizations.of(context)` and `NumberFormat` / `DateFormat`
//! calls to canonical `t(...)` and `formatNumber` / `formatDateTime` expressions.

use crate::lower::context_api::is_localizations_locale_of;
use crate::syntax::{Kind, Node, SourceFile};

/// Lowers an i18n member lookup node (`l10n.textDirection`, `l10n.language`,
/// `Platform.localeName`, `Localizations.localeOf(context).languageCode`).
pub fn lower_i18n_member_node(node: &Node, _file: &SourceFile) -> Option<String> {
    let Kind::Member { target, name, null_safe: false } = &node.kind else {
        return None;
    };
    let target = crate::expr::unwrap_assert(target);
    if let Some(target_id) = target.ident() {
        match (target_id, name.as_str()) {
            ("l10n", "textDirection") => return Some("i18n.dir()".to_string()),
            ("l10n", "language" | "localeName") => return Some("i18n.language".to_string()),
            ("Platform", "localeName") => return Some("navigator.language".to_string()),
            _ => {}
        }
    }
    if name == "languageCode" && is_localizations_locale_of_any(target) {
        return Some("navigator.language".to_string());
    }
    None
}

/// Lowers an i18n method call node (`l10n.t(...)`, `l10n.translate(...)`,
/// `Directionality.of(context)`, `Localizations.localeOf(context).toLanguageTag()`, etc.).
pub fn lower_i18n_call_node(node: &Node, file: &SourceFile) -> Option<String> {
    let Kind::Call { callee, args } = &node.kind else {
        return None;
    };
    let callee_inner = callee.without_const();
    if let Some((target_id, method)) = callee_inner.qualified() {
        match (target_id, method) {
            ("l10n", "dir") if args.is_empty() => return Some("i18n.dir()".to_string()),
            ("Directionality", "of") if args.len() == 1 && args[0].ident() == Some("context") => {
                return Some("i18n.dir()".to_string());
            }
            ("l10n", "t" | "translate" | "plural") => {
                return Some(crate::expr::format_call_with_callee("t", callee, args, node, file));
            }
            ("l10n", "changeLocale" | "changeLanguage") => {
                return Some(crate::expr::format_call_with_callee(
                    "i18n.changeLanguage",
                    callee,
                    args,
                    node,
                    file,
                ));
            }
            ("l10n", "formatNumber") => {
                return Some(crate::expr::format_call_with_callee(
                    "formatNumber",
                    callee,
                    args,
                    node,
                    file,
                ));
            }
            ("l10n", "parseNumber") => {
                return Some(crate::expr::format_call_with_callee(
                    "parseNumber",
                    callee,
                    args,
                    node,
                    file,
                ));
            }
            ("l10n", "formatDateTime") => {
                return Some(crate::expr::format_call_with_callee(
                    "formatDateTime",
                    callee,
                    args,
                    node,
                    file,
                ));
            }
            ("l10n", "formatRelativeTime") => {
                return Some(crate::expr::format_call_with_callee(
                    "formatRelativeTime",
                    callee,
                    args,
                    node,
                    file,
                ));
            }
            ("l10n", "formatList") => {
                return Some(crate::expr::format_call_with_callee(
                    "formatList",
                    callee,
                    args,
                    node,
                    file,
                ));
            }
            _ => {}
        }
    }
    if let Kind::Member { target, name, null_safe: false } = &callee_inner.kind {
        let target = crate::expr::unwrap_assert(target);
        if name == "toLanguageTag" && args.is_empty() && is_localizations_locale_of_any(target) {
            return Some("navigator.language".to_string());
        }
    }
    None
}

fn is_localizations_locale_of_any(node: &Node) -> bool {
    if is_localizations_locale_of(node) {
        return true;
    }
    let Some((callee, _)) = node.call() else { return false };
    callee.qualified() == Some(("Localizations", "localeOf"))
}
