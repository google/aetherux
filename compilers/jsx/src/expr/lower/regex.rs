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

//! Regular expressions in bindings: `/re/.test(s)` and `new RegExp(...)`
//! patterns lowered to CEL `matches`, refusing flags no client can honour.

use super::*;

/// Refuses regular-expression flags `matches` cannot honour. The Rust
/// client compiles the pattern alone and the web client builds
/// `new RegExp(pattern)`, so `i`, `m`, `s`, `u`, `y` and `v` have no
/// portable spelling and are an error rather than a silent drop. `g` and
/// `d` only affect `lastIndex` and match indices, which a single `.test()`
/// on a fresh literal never observes, and are ignored.
fn refuse_regex_flags(flags: RegExpFlags, span: Span) -> Result<(), LowerError> {
    const UNPORTABLE: [(RegExpFlags, char); 6] = [
        (RegExpFlags::I, 'i'),
        (RegExpFlags::M, 'm'),
        (RegExpFlags::S, 's'),
        (RegExpFlags::U, 'u'),
        (RegExpFlags::Y, 'y'),
        (RegExpFlags::V, 'v'),
    ];
    let refused: String =
        UNPORTABLE.iter().filter(|(flag, _)| flags.contains(*flag)).map(|(_, c)| *c).collect();
    if refused.is_empty() {
        return Ok(());
    }
    let plural = if refused.len() > 1 { "s" } else { "" };
    Err(unsupported(format!("the regular-expression flag{plural} `{refused}`"), span))
}

/// The flags a `new RegExp(pattern, "flags")` literal spells.
fn parse_regex_flags(flags: &StringLiteral<'_>) -> Result<RegExpFlags, LowerError> {
    let mut parsed = RegExpFlags::empty();
    for letter in flags.value.as_str().chars() {
        parsed |= match letter {
            'g' => RegExpFlags::G,
            'i' => RegExpFlags::I,
            'm' => RegExpFlags::M,
            's' => RegExpFlags::S,
            'u' => RegExpFlags::U,
            'y' => RegExpFlags::Y,
            'd' => RegExpFlags::D,
            'v' => RegExpFlags::V,
            _ => {
                return Err(unsupported(
                    format!("the regular-expression flag `{letter}`"),
                    flags.span,
                ))
            }
        };
    }
    Ok(parsed)
}

/// Checks if `expr` is a regular expression literal or `new RegExp(...)`
/// (including through a mapped `const` binding) and returns its pattern CEL
/// expression and parsed flags.
pub(crate) fn lower_regex_arg<'a>(
    expr: &Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Result<(ProtoExpr, RegExpFlags), LowerError>> {
    if ctx.gave_up() {
        return Some(Err(LowerError::Budget));
    }
    match expr.get_inner_expression() {
        Expression::RegExpLiteral(re) => {
            if let Err(e) = refuse_regex_flags(re.regex.flags, re.span) {
                return Some(Err(e));
            }
            Some(Ok((cel_string(re.regex.pattern.text.as_str()), re.regex.flags)))
        }
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped, written_in) => lower_regex_arg(mapped, written_in.deeper()),
            _ => None,
        },
        Expression::StaticMemberExpression(mem) => {
            let (val_expr, val_ctx) = try_resolve_static_ast_property(
                &mem.object,
                mem.property.name.as_str(),
                ctx.deeper(),
            )?;
            lower_regex_arg(val_expr, val_ctx)
        }
        Expression::NewExpression(new_expr) if matches!(new_expr.callee.get_inner_expression(), Expression::Identifier(id) if id.name == "RegExp") => {
            Some((|| {
                let [pattern, flags @ ..] = &new_expr.arguments[..] else {
                    return Err(unsupported("`new RegExp()` without a pattern", new_expr.span));
                };
                let parsed_flags = match flags {
                    [] => RegExpFlags::empty(),
                    [Argument::StringLiteral(flags)] => {
                        let pf = parse_regex_flags(flags)?;
                        refuse_regex_flags(pf, flags.span)?;
                        pf
                    }
                    _ => {
                        return Err(unsupported("computed regular-expression flags", new_expr.span))
                    }
                };
                match pattern.as_expression() {
                    Some(pattern) => Ok((oxc_expr_to_proto_cel(pattern, ctx)?, parsed_flags)),
                    None => Err(unsupported("a spread argument", new_expr.span)),
                }
            })())
        }
        _ => None,
    }
}

/// The pattern the receiver of a `.test()` call denotes: a literal's text
/// (its flags checked by [`refuse_regex_flags`]), `new RegExp(pattern)`'s
/// argument -- any string expression, with literal flags checked the same
/// way -- a constant bound to either, or an expression that evaluates to
/// the pattern string.
pub(super) fn lower_regex_pattern<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> Lowered {
    if ctx.gave_up() {
        return Err(LowerError::Budget);
    }
    match expr.get_inner_expression() {
        Expression::RegExpLiteral(re) => {
            refuse_regex_flags(re.regex.flags, re.span)?;
            Ok(cel_string(re.regex.pattern.text.as_str()))
        }
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped, written_in) => lower_regex_pattern(mapped, written_in),
            _ => oxc_expr_to_proto_cel(expr, ctx),
        },
        Expression::StaticMemberExpression(mem) => {
            if let Some((val_expr, val_ctx)) = try_resolve_static_ast_property(
                &mem.object,
                mem.property.name.as_str(),
                ctx.deeper(),
            ) {
                return lower_regex_pattern(val_expr, val_ctx);
            }
            oxc_expr_to_proto_cel(expr, ctx)
        }
        Expression::NewExpression(new_expr) if matches!(new_expr.callee.get_inner_expression(), Expression::Identifier(id) if id.name == "RegExp") =>
        {
            let [pattern, flags @ ..] = &new_expr.arguments[..] else {
                return Err(unsupported("`new RegExp()` without a pattern", new_expr.span));
            };
            match flags {
                [] => {}
                [Argument::StringLiteral(flags)] => {
                    refuse_regex_flags(parse_regex_flags(flags)?, flags.span)?
                }
                _ => return Err(unsupported("computed regular-expression flags", new_expr.span)),
            }
            match pattern.as_expression() {
                Some(pattern) => oxc_expr_to_proto_cel(pattern, ctx),
                None => Err(unsupported("a spread argument", new_expr.span)),
            }
        }
        _ => oxc_expr_to_proto_cel(expr, ctx),
    }
}
