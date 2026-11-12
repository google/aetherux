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

//! Lowers Flutter `BuildContext` lookup APIs (`Theme.of(context)`,
//! `MediaQuery.of(context)`, `Navigator.of(context)`,
//! `AppLocalizations.of(context)`, and `Localizations.localeOf(context)`)
//! into canonical design token references, system state bindings, and
//! declarative navigation actions.

use crate::syntax::{DartCode, Kind, Node, SourceFile};

pub(crate) fn unwrap_parens<'a>(mut node: &'a Node, _file: &SourceFile) -> &'a Node {
    while let Kind::Group { tag: "paren" | "code", children } = &node.kind {
        if children.len() == 1 {
            node = &children[0];
        } else {
            break;
        }
    }
    node
}

pub(crate) fn is_of_context(node: &Node, class_name: &str) -> bool {
    let Some((callee, args)) = node.call() else { return false };
    callee.qualified() == Some((class_name, "of"))
        && args.len() == 1
        && args[0].ident() == Some("context")
}

pub(crate) fn is_localizations_locale_of(node: &Node) -> bool {
    let Some((callee, args)) = node.call() else { return false };
    callee.qualified() == Some(("Localizations", "localeOf"))
        && args.len() == 1
        && args[0].ident() == Some("context")
}

pub(crate) fn is_media_query_size(node: &Node) -> bool {
    if let Some((callee, args)) = node.call() {
        if callee.qualified() == Some(("MediaQuery", "sizeOf"))
            && args.len() == 1
            && args[0].ident() == Some("context")
        {
            return true;
        }
    }
    matches!(
        &node.kind,
        Kind::Member { target, name, null_safe: false }
            if name == "size" && is_of_context(target, "MediaQuery")
    )
}

pub(crate) fn is_theme_expr(node: &Node, file: &SourceFile) -> bool {
    let n = unwrap_parens(node, file);
    n.ident() == Some("theme") || is_of_context(n, "Theme")
}

pub(crate) fn is_theme_brightness(node: &Node, file: &SourceFile) -> bool {
    matches!(
        &node.kind,
        Kind::Member { target, name, null_safe: false }
            if name == "brightness" && is_theme_expr(target, file)
    )
}

/// Resolves a `Theme.of(context)` or `MediaQuery.of(context)` syntax node into a
/// canonical CEL / TSX expression.
pub fn resolve_context_api_node(node: &Node, file: &SourceFile) -> Option<&'static str> {
    let n = unwrap_parens(node, file);
    if is_of_context(n, "Navigator") {
        return Some("useRouter()");
    }
    if is_of_context(n, "Theme") {
        return Some("useTheme()");
    }
    if is_of_context(n, "AppLocalizations") {
        return Some("useTranslation()");
    }
    if is_media_query_size(n) {
        return Some("useWindowDimensions()");
    }
    if let Kind::Group { tag: "binary", children } = &n.kind {
        if children.len() == 2 {
            let op = file.text(&(children[0].range.end..children[1].range.start)).trim();
            if op == "=="
                && is_theme_brightness(&children[0], file)
                && children[1].qualified() == Some(("Brightness", "dark"))
            {
                return Some("props?.sys?.theme === 'dark'");
            }
        }
    }
    if let Kind::Member { target, name, null_safe: false } = &n.kind {
        let t = unwrap_parens(target, file);
        if name == "width" && is_media_query_size(t) {
            return Some("props?.sys?.viewportWidth");
        }
        if name == "height" && is_media_query_size(t) {
            return Some("props?.sys?.viewportHeight");
        }
        if name == "languageCode" && is_localizations_locale_of(t) {
            return Some("props?.sys?.locale");
        }
        if name == "isOnline" && is_of_context(t, "AetherSystem") {
            return Some("props?.sys?.online");
        }
    }
    None
}

/// Resolves a `Theme.of(context)` or `MediaQuery.of(context)` expression into a
/// canonical CEL / TSX expression or CSS variable token.
pub fn resolve_context_api_expr(expr: &str) -> String {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let code = DartCode::new(trimmed);
    resolve_context_api_node(code.tree(), code.file())
        .map(str::to_string)
        .unwrap_or_else(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowers_theme_and_media_query_lookups() {
        assert_eq!(
            resolve_context_api_expr("theme.brightness == Brightness.dark"),
            "props?.sys?.theme === 'dark'"
        );
        assert_eq!(
            resolve_context_api_expr("MediaQuery.of(context).size.width"),
            "props?.sys?.viewportWidth"
        );
    }
}
