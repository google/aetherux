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

//! `useWindowDimensions()` reads. A destructured `width` / `height` is
//! classified straight to [`KEY_SYS_VIEWPORT_WIDTH`] /
//! [`KEY_SYS_VIEWPORT_HEIGHT`] (`lower/hooks.rs`); a whole `const dims =
//! useWindowDimensions()` is classified under the pseudo key
//! [`KEY_SYS_WINDOW_DIMENSIONS`], which no client publishes, so every member
//! read of it is rewritten here to the viewport key it means.

use super::{
    cel_ident, ident_expr, is_dotted_path_in, resolve_path, LowerCtx, ProtoExpr, ProtoStructEntry,
    KEY_SYS_DEVICE_LOCALE, KEY_SYS_PLATFORM, KEY_SYS_VIEWPORT_HEIGHT, KEY_SYS_VIEWPORT_WIDTH,
};
use oxc_ast::ast::ComputedMemberExpression;

/// The pseudo state key a whole `useWindowDimensions()` result is bound to.
pub const KEY_SYS_WINDOW_DIMENSIONS: &str = "sys.windowDimensions";

/// The device key a member of an unbound browser or React Native global reads:
/// `window.innerWidth` is the viewport width, `navigator.language` the device
/// locale, `Platform.OS` the platform. `None` for anything else.
pub(crate) fn device_global_member(root: &str, prop: &str) -> Option<&'static str> {
    match (root, prop) {
        ("window", "innerWidth" | "outerWidth") => Some(KEY_SYS_VIEWPORT_WIDTH),
        ("window", "innerHeight" | "outerHeight") => Some(KEY_SYS_VIEWPORT_HEIGHT),
        ("navigator", "language") => Some(KEY_SYS_DEVICE_LOCALE),
        ("Platform", "OS") => Some(KEY_SYS_PLATFORM),
        _ => None,
    }
}

/// The viewport key `path.prop` reads when `path` is the whole
/// `useWindowDimensions()` result: `width` and `height`, as React Native's
/// `ScaledSize` has them (`scale` / `fontScale` have no published key).
/// `None` for any other path or member.
pub(crate) fn window_dimensions_member(path: &str, prop: &str) -> Option<&'static str> {
    if path != KEY_SYS_WINDOW_DIMENSIONS {
        return None;
    }
    match prop {
        "width" => Some(KEY_SYS_VIEWPORT_WIDTH),
        "height" => Some(KEY_SYS_VIEWPORT_HEIGHT),
        _ => None,
    }
}

/// The dotted path of `prop` under `parent`: the viewport key for a member
/// of the whole `useWindowDimensions()` result, else `parent.prop`.
pub(super) fn join_member_path(parent: &str, prop: &str) -> String {
    match window_dimensions_member(parent, prop) {
        Some(key) => key.to_string(),
        None => format!("{parent}.{prop}"),
    }
}

/// `dims['width']` on a whole `useWindowDimensions()` result: the viewport
/// key, as `dims.width` reads. `prop` is the lowered property.
pub(super) fn window_dimensions_index<'a>(
    mem: &ComputedMemberExpression<'a>,
    prop: &ProtoExpr,
    ctx: LowerCtx<'_, 'a>,
) -> Option<ProtoExpr> {
    if !prop.has_const_expr() || !prop.const_expr().has_string_value() {
        return None;
    }
    let name = prop.const_expr().string_value().to_str().ok()?;
    if !is_dotted_path_in(&mem.object, ctx) {
        return None;
    }
    window_dimensions_member(&resolve_path(&mem.object, ctx), name).map(ident_expr)
}

/// `{ width: sys.viewportWidth, height: sys.viewportHeight }`: a bare
/// `useWindowDimensions()` result used as a value (spread, or passed whole).
pub(super) fn window_dimensions_struct() -> ProtoExpr {
    let mut out = ProtoExpr::new();
    {
        let mut strct = out.struct_expr_mut();
        for (field, key) in [("width", KEY_SYS_VIEWPORT_WIDTH), ("height", KEY_SYS_VIEWPORT_HEIGHT)]
        {
            let mut entry = ProtoStructEntry::new();
            entry.set_field_key(field);
            entry.set_value(cel_ident(key));
            strct.entries_mut().push(entry);
        }
    }
    out
}
