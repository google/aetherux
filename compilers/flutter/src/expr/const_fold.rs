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

//! Compile-time constant evaluator (`const_fold`) for Dart `const` literals,
//! `Color(0xAARRGGBB)`, and `EdgeInsets` dimensions over [`crate::syntax::Node`].

use crate::syntax::{named, DartCode, Edits, Kind, Node, SourceFile};

fn unwrap_color_node<'a>(mut node: &'a Node) -> &'a Node {
    loop {
        match &node.kind {
            Kind::Group { tag: "paren" | "assert" | "code", children } if children.len() == 1 => {
                node = &children[0];
            }
            Kind::Prefix { op, operand } if op == "const" || op == "new" => {
                node = operand;
            }
            _ => return node,
        }
    }
}

/// Evaluates a syntax [`Node`] as a compile-time CSS color or token string
/// (`'#rrggbb'`, `'rgba(...)'`, or `'var(--color-x)'`).
pub fn fold_dart_color_node(node: &Node, file: &SourceFile) -> Option<String> {
    let n = unwrap_color_node(node);

    if let Kind::Group { tag: "binary", children } = &n.kind {
        if children.len() == 2 {
            let op = file.text(&(children[0].range.end..children[1].range.start)).trim();
            if op == "??" {
                if file.text(&children[0].range).trim() == "null" {
                    return fold_dart_color_node(&children[1], file);
                }
                if let Some(c) = fold_dart_color_node(&children[0], file) {
                    return Some(c);
                }
            }
        }
    }

    if let Kind::Str(inner, parts) = &n.kind {
        if parts.iter().all(|p| matches!(p, crate::syntax::StrPart::Text(_)))
            && inner.starts_with('#')
            && inner.len() == 7
        {
            return Some(inner.clone());
        }
    }

    if let Kind::Call { callee, args } = &n.kind {
        let callee_u = unwrap_color_node(callee);
        if let Kind::Member { target, name, null_safe: false } = &callee_u.kind {
            let t = unwrap_color_node(target);
            if name == "withOpacity" && args.len() == 1 {
                let alpha: f64 = file.text(&args[0].range).trim().parse().ok()?;
                let base_color = fold_dart_color_node(t, file)?;
                return apply_alpha_to_css_color(&base_color, alpha);
            }
            if name == "withAlpha" && args.len() == 1 {
                let a = parse_int_or_hex(file.text(&args[0].range).trim())?;
                let alpha = ((a as f64 / 255.0) * 100.0).round() / 100.0;
                let base_color = fold_dart_color_node(t, file)?;
                return apply_alpha_to_css_color(&base_color, alpha);
            }
            if name == "withValues" {
                let alpha_node = named(args, "alpha")?;
                let alpha: f64 = file.text(&alpha_node.range).trim().parse().ok()?;
                let base_color = fold_dart_color_node(t, file)?;
                return apply_alpha_to_css_color(&base_color, alpha);
            }
            if t.ident() == Some("Color") {
                match name.as_str() {
                    "fromToken" => {
                        let first = args.first()?;
                        let inner = match &first.kind {
                            Kind::Str(s, _) => s.as_str(),
                            _ => file.text(&first.range).trim().trim_matches(['\'', '"']),
                        };
                        return Some(format!("var({inner})"));
                    }
                    "fromARGB" if args.len() == 4 => {
                        let a = parse_int_or_hex(file.text(&args[0].range).trim())?;
                        let r = parse_int_or_hex(file.text(&args[1].range).trim())?;
                        let g = parse_int_or_hex(file.text(&args[2].range).trim())?;
                        let b = parse_int_or_hex(file.text(&args[3].range).trim())?;
                        return Some(format_argb_components(a, r, g, b));
                    }
                    "fromRGBO" if args.len() == 4 => {
                        let r = parse_int_or_hex(file.text(&args[0].range).trim())?;
                        let g = parse_int_or_hex(file.text(&args[1].range).trim())?;
                        let b = parse_int_or_hex(file.text(&args[2].range).trim())?;
                        let alpha: f64 = file.text(&args[3].range).trim().parse().ok()?;
                        return Some(format!("rgba({r}, {g}, {b}, {alpha})"));
                    }
                    _ => {}
                }
            }
        }
        if callee_u.ident() == Some("Color") && args.len() == 1 {
            let hex_str = file.text(&args[0].range).trim().replace('_', "");
            let hex_digits = hex_str
                .strip_prefix("0x")
                .or_else(|| hex_str.strip_prefix("0X"))
                .or_else(|| {
                    let d = hex_str.strip_prefix('0')?;
                    (matches!(d.len(), 6 | 8) && d.chars().all(|c| c.is_ascii_hexdigit()))
                        .then_some(d)
                })?;
            let val = u32::from_str_radix(hex_digits, 16).ok()?;
            let a = (val >> 24) & 0xFF;
            let r = (val >> 16) & 0xFF;
            let g = (val >> 8) & 0xFF;
            let b = val & 0xFF;
            return Some(format_argb_components(a, r, g, b));
        }
    }

    if let Kind::Member { target, name, null_safe: false } = &n.kind {
        let t = unwrap_color_node(target);
        if t.ident() == Some("Colors") {
            return fold_material_named_color(name);
        }
        if name.starts_with("shade") && name["shade".len()..].chars().all(|c| c.is_ascii_digit()) {
            if let Kind::Member { target: ct, name: base_color, null_safe: false } = &t.kind {
                if unwrap_color_node(ct).ident() == Some("Colors") {
                    return fold_material_named_color(base_color);
                }
            }
        }
        if let Kind::Member { target: theme_t, name: cs_name, null_safe: false } = &t.kind {
            if cs_name == "colorScheme" && crate::lower::context_api::is_theme_expr(theme_t, file) {
                return fold_color_scheme_role(name);
            }
        }
    }

    if let Kind::Group { tag: "index", children } = &n.kind {
        if children.len() == 2 {
            let t = unwrap_color_node(&children[0]);
            if let Kind::Member { target: ct, name: base_color, null_safe: false } = &t.kind {
                if unwrap_color_node(ct).ident() == Some("Colors") {
                    return fold_material_named_color(base_color);
                }
            }
        }
    }

    None
}

/// Evaluates a [`DartCode`] slice as a compile-time CSS color or token string.
pub fn fold_dart_color_code(code: &DartCode) -> Option<String> {
    fold_dart_color_node(code.tree(), code.file())
}

/// Converts a Dart `Color(0xAARRGGBB)`, `Colors.*`, or `Color.fromToken('--color-x')` expression
/// into a canonical CSS color or token string (`'#rrggbb'`, `'rgba(...)'`, or `'var(--color-x)'`).
pub fn fold_dart_color(expr: &str) -> Option<String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return None;
    }
    let code = DartCode::new(trimmed);
    fold_dart_color_code(&code)
}

fn fold_color_scheme_role(prop: &str) -> Option<String> {
    let token = match prop.trim() {
        "primary" | "onPrimaryContainer" => "var(--color-primary)",
        "onPrimary" | "onSecondary" => "#FFFFFF",
        "primaryContainer" => "var(--color-primary-subtle)",
        "secondary" | "tertiary" => "var(--color-secondary)",
        "secondaryContainer"
        | "tertiaryContainer"
        | "surfaceContainer"
        | "surfaceContainerHigh"
        | "surfaceContainerHighest"
        | "surfaceVariant" => "var(--color-surface-container)",
        "surface" | "surfaceContainerLowest" => "var(--color-surface)",
        "surfaceContainerLow" => "var(--color-surface-subtle)",
        "onSurface" | "onSecondaryContainer" | "onTertiaryContainer" => "var(--color-text)",
        "onSurfaceVariant" => "var(--color-text-muted)",
        "outline" | "outlineVariant" => "var(--color-border)",
        "error" | "onErrorContainer" => "var(--color-error)",
        "onError" => "var(--color-on-error)",
        "errorContainer" => "var(--color-error-subtle)",
        _ => return None,
    };
    Some(token.to_string())
}

fn parse_int_or_hex(s: &str) -> Option<u32> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<u32>().ok()
    }
}

fn format_argb_components(a: u32, r: u32, g: u32, b: u32) -> String {
    if a == 0xFF {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        let alpha = (a as f64 / 255.0 * 100.0).round() / 100.0;
        format!("rgba({r}, {g}, {b}, {alpha})")
    }
}

fn apply_alpha_to_css_color(base: &str, alpha: f64) -> Option<String> {
    if let Some(hex) = base.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u32::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u32::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u32::from_str_radix(&hex[4..6], 16).ok()?;
            let a = (alpha * 100.0).round() / 100.0;
            return Some(format!("rgba({r}, {g}, {b}, {a})"));
        }
    }
    None
}

fn fold_material_named_color(name: &str) -> Option<String> {
    // Strip optional shade suffix like `.shade500` or `[500]`
    let base = name.split('.').next().unwrap_or(name).split('[').next().unwrap_or(name).trim();
    let css = match base {
        "transparent" => "rgba(0, 0, 0, 0)",
        "white" => "#ffffff",
        "white70" => "rgba(255, 255, 255, 0.7)",
        "white60" => "rgba(255, 255, 255, 0.6)",
        "white54" => "rgba(255, 255, 255, 0.54)",
        "white38" => "rgba(255, 255, 255, 0.38)",
        "white30" => "rgba(255, 255, 255, 0.3)",
        "white24" => "rgba(255, 255, 255, 0.24)",
        "white12" => "rgba(255, 255, 255, 0.12)",
        "white10" => "rgba(255, 255, 255, 0.1)",
        "black" => "#000000",
        "black87" => "rgba(0, 0, 0, 0.87)",
        "black54" => "rgba(0, 0, 0, 0.54)",
        "black45" => "rgba(0, 0, 0, 0.45)",
        "black38" => "rgba(0, 0, 0, 0.38)",
        "black26" => "rgba(0, 0, 0, 0.26)",
        "black12" => "rgba(0, 0, 0, 0.12)",
        "red" | "redAccent" => "#ef4444",
        "pink" | "pinkAccent" => "#ec4899",
        "purple" | "purpleAccent" => "#a855f7",
        "deepPurple" | "deepPurpleAccent" => "#8b5cf6",
        "indigo" | "indigoAccent" => "#6366f1",
        "blue" | "blueAccent" => "#3b82f6",
        "lightBlue" | "lightBlueAccent" => "#0ea5e9",
        "cyan" | "cyanAccent" => "#06b6d4",
        "teal" | "tealAccent" => "#14b8a6",
        "green" | "greenAccent" => "#22c55e",
        "lightGreen" | "lightGreenAccent" => "#84cc16",
        "lime" | "limeAccent" => "#a3e635",
        "yellow" | "yellowAccent" => "#eab308",
        "amber" | "amberAccent" => "#f59e0b",
        "orange" | "orangeAccent" => "#f97316",
        "deepOrange" | "deepOrangeAccent" => "#ea580c",
        "brown" => "#78350f",
        "grey" | "gray" => "#9ca3af",
        "blueGrey" | "blueGray" | "slate" => "#64748b",
        "emerald" => "#10b981",
        "zinc" => "#71717a",
        "neutral" => "#737373",
        "stone" => "#78716c",
        "violet" => "#8b5cf6",
        "fuchsia" => "#d946ef",
        "rose" => "#f43f5e",
        "sky" => "#0ea5e9",
        _ => return None,
    };
    Some(css.to_string())
}

fn is_inline_color_node(node: &Node, file: &SourceFile) -> bool {
    match &node.kind {
        Kind::Group { tag: "assert", children } if children.len() == 1 => {
            is_inline_color_node(&children[0], file)
        }
        Kind::Call { callee, .. } => match &callee.kind {
            Kind::Ident(c) => c == "Color",
            Kind::Member { target, name, null_safe: false } => {
                (target.ident() == Some("Color")
                    && matches!(name.as_str(), "fromToken" | "fromARGB" | "fromRGBO"))
                    || (matches!(name.as_str(), "withOpacity" | "withAlpha" | "withValues")
                        && is_inline_color_node(target, file))
            }
            _ => false,
        },
        Kind::Member { target, name, null_safe: false } => {
            let t = unwrap_color_node(target);
            if t.ident() == Some("Colors") {
                return true;
            }
            if name.starts_with("shade")
                && name["shade".len()..].chars().all(|c| c.is_ascii_digit())
            {
                if let Kind::Member { target: ct, null_safe: false, .. } = &t.kind {
                    if unwrap_color_node(ct).ident() == Some("Colors") {
                        return true;
                    }
                }
            }
            if let Kind::Member { target: theme_t, name: cs_name, null_safe: false } = &t.kind {
                if cs_name == "colorScheme"
                    && crate::lower::context_api::is_theme_expr(theme_t, file)
                {
                    return true;
                }
            }
            false
        }
        Kind::Group { tag: "index", children } if children.len() == 2 => {
            let t = unwrap_color_node(&children[0]);
            matches!(
                &t.kind,
                Kind::Member { target: ct, null_safe: false, .. }
                    if unwrap_color_node(ct).ident() == Some("Colors")
            )
        }
        _ => false,
    }
}

/// Folds an inline constant expression [`Node`] (`Color(...)`, `Colors.*`, `FontWeight.*`,
/// `TextAlign.*`, `FontStyle.*`, `TextDecoration.*`, `Border.all(...)`,
/// `BorderRadius.circular(...)`, `Radius.circular(...)`) into its canonical JS/CSS literal.
pub fn try_fold_inline_const_node(node: &Node, file: &SourceFile) -> Option<String> {
    if is_inline_color_node(node, file) {
        if let Some(folded) = fold_dart_color_node(node, file) {
            return Some(format!("'{folded}'"));
        }
    }
    match &node.kind {
        Kind::Member { target, name, null_safe: false } => match (target.ident()?, name.as_str()) {
            ("FontWeight", "bold" | "w700") => Some("'700'".to_string()),
            ("FontWeight", "normal" | "w400") => Some("'400'".to_string()),
            ("FontWeight", "w100") => Some("'100'".to_string()),
            ("FontWeight", "w200") => Some("'200'".to_string()),
            ("FontWeight", "w300") => Some("'300'".to_string()),
            ("FontWeight", "w500") => Some("'500'".to_string()),
            ("FontWeight", "w600") => Some("'600'".to_string()),
            ("FontWeight", "w800") => Some("'800'".to_string()),
            ("FontWeight", "w900") => Some("'900'".to_string()),
            ("TextAlign", "center") => Some("'center'".to_string()),
            ("TextAlign", "left") => Some("'left'".to_string()),
            ("TextAlign", "right") => Some("'right'".to_string()),
            ("TextAlign", "start") => Some("'start'".to_string()),
            ("TextAlign", "end") => Some("'end'".to_string()),
            ("TextAlign", "justify") => Some("'justify'".to_string()),
            ("FontStyle", "italic") => Some("'italic'".to_string()),
            ("FontStyle", "normal") => Some("'normal'".to_string()),
            ("TextDecoration", "lineThrough") => Some("'line-through'".to_string()),
            ("TextDecoration", "underline") => Some("'underline'".to_string()),
            ("TextDecoration", "overline") => Some("'overline'".to_string()),
            ("TextDecoration", "none") => Some("'none'".to_string()),
            ("McpAppFormat", "auto") => Some("'auto'".to_string()),
            ("McpAppFormat", "aether") => Some("'aether'".to_string()),
            ("McpAppFormat", "html") => Some("'html'".to_string()),
            ("McpAppDisplayMode", "inline") => Some("'inline'".to_string()),
            ("McpAppDisplayMode", "fullscreen") => Some("'fullscreen'".to_string()),
            ("McpAppDisplayMode", "pip") => Some("'pip'".to_string()),
            ("ToolScope", "foreground") => Some("'foreground'".to_string()),
            ("ToolScope", "background") => Some("'background'".to_string()),
            ("ToolScope", "model") => Some("'model'".to_string()),
            ("ToolScope", "app") => Some("'app'".to_string()),
            ("Brightness", "dark") => Some("'dark'".to_string()),
            ("Brightness", "light") => Some("'light'".to_string()),
            _ => None,
        },
        Kind::Call { callee, args } => match callee.qualified() {
            Some((ctor @ ("Border" | "DashedBorder"), "all")) => {
                let line = if ctor == "DashedBorder" { "dashed" } else { "solid" };
                let width = named(args, "width")
                    .map(|w| file.text(&w.range).trim().to_string())
                    .unwrap_or_else(|| "1".to_string());
                let color = if let Some(c_node) = named(args, "color") {
                    if let Some(fc) = fold_dart_color_node(c_node, file) {
                        fc
                    } else if let Kind::Str(s, _) = &c_node.kind {
                        s.clone()
                    } else {
                        "var(--color-border)".to_string()
                    }
                } else {
                    "var(--color-border)".to_string()
                };
                Some(format!("'{width}px {line} {color}'"))
            }
            Some(("BorderRadius" | "Radius", "circular")) if args.len() == 1 => {
                Some(file.text(&args[0].range).trim().to_string())
            }
            _ => None,
        },
        _ => None,
    }
}

/// Folds inline occurrences of `Color(0x...)`, `Colors.*`, `FontWeight.*`, `TextAlign.*`,
/// `FontStyle.*`, and `TextDecoration.*` inside arbitrary expressions (such as ternaries).
pub fn fold_inline_dart_constants(raw_s: &str) -> String {
    let code = DartCode::new(raw_s);
    let mut edits = Edits::default();
    code.tree().walk(&mut |n| {
        if let Some(folded) = try_fold_inline_const_node(n, code.file()) {
            edits.replace(n.range.clone(), folded);
        }
    });
    edits.apply(raw_s).unwrap_or_else(|| raw_s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_argb_hex_and_theme_colors() {
        assert_eq!(fold_dart_color("const Color(0xFF10B981)"), Some("#10b981".to_string()));
        assert_eq!(
            fold_dart_color("Color.fromToken('--color-surface')"),
            Some("var(--color-surface)".to_string())
        );
        assert_eq!(
            fold_dart_color("theme.colorScheme.primary"),
            Some("var(--color-primary)".to_string())
        );
    }
}
