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

//! The app's `base_path` and URL style for the URLs a page carries, so a
//! build hosted as static files under a sub-path (a CDN, a shared web host) links its
//! routes and loads its assets from there.
//!
//! The bundler renders each page inside [`with_url_base`]; every root-absolute
//! URL the SSR writes then goes through [`asset_url`] (framework and app
//! assets) or [`page_link`] (`href`s), which apply
//! `aether_common::route_url`. Outside it (the server's per-request rendering,
//! tests, tools) nothing changes: those pages carry canonical URLs, and the web
//! runtime resolves them at navigation time against `sys.base_path`, with the
//! same idempotent rules.
//!
//! Thread-local rather than global: the bundler renders routes on a rayon
//! pool, and each route's rendering runs on one thread inside its own scope.

use std::borrow::Cow;
use std::cell::RefCell;

use aether_common::route::{normalize_base_path, STATIC_ASSET_EXTENSIONS};
use aether_common::route_url::{self, UrlStyle};

/// The base path and URL style a page is rendered for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UrlBase {
    /// Normalized (`aether_common::route::normalize_base_path`).
    pub base_path: String,
    pub url_style: UrlStyle,
}

impl UrlBase {
    /// `base_path` normalized and `url_style` parsed (`"html"` or clean).
    pub fn new(base_path: &str, url_style: &str) -> Self {
        Self { base_path: normalize_base_path(base_path), url_style: UrlStyle::parse(url_style) }
    }

    /// Whether this changes any URL: a base path, or `html` URLs.
    fn is_active(&self) -> bool {
        !self.base_path.is_empty() || self.url_style != UrlStyle::Clean
    }
}

thread_local! {
    static URL_BASE: RefCell<Option<UrlBase>> = const { RefCell::new(None) };
}

/// Runs `f` with the page URLs it renders put under `base_path` (and, with
/// `url_style` `"html"`, page links pointing at `<route>.html`). Scopes nest
/// and the previous one is restored when `f` returns or unwinds.
pub fn with_url_base<R>(base_path: &str, url_style: &str, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<UrlBase>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let prev = self.0.take();
            URL_BASE.with(|c| *c.borrow_mut() = prev);
        }
    }
    let next = UrlBase::new(base_path, url_style);
    let prev = URL_BASE.with(|c| c.replace(next.is_active().then_some(next)));
    let _restore = Restore(prev);
    f()
}

/// The active scope's base path (`""` outside [`with_url_base`]).
pub fn current_base_path() -> String {
    URL_BASE.with(|c| c.borrow().as_ref().map(|b| b.base_path.clone()).unwrap_or_default())
}

/// A root-absolute path (`/x`), not a protocol-relative URL (`//host`).
fn is_root_absolute(url: &str) -> bool {
    url.starts_with('/') && !url.starts_with("//")
}

/// Whether `path` names a file that keeps its extension (an image, a script,
/// a stylesheet, ...) rather than a route. Route pages (`.html`) are routes.
fn is_static_asset(path: &str) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or(path).to_ascii_lowercase();
    STATIC_ASSET_EXTENSIONS
        .iter()
        .filter(|ext| !matches!(**ext, ".html" | ".htm"))
        .any(|ext| path.ends_with(ext))
}

/// [`asset_url`] for an explicit scope (`None`: unchanged).
pub fn asset_url_in<'a>(url: &'a str, base: Option<&UrlBase>) -> Cow<'a, str> {
    match base {
        Some(b) if !b.base_path.is_empty() && is_root_absolute(url) => {
            Cow::Owned(route_url::asset_url(url, &b.base_path))
        }
        _ => Cow::Borrowed(url),
    }
}

/// [`page_link`] for an explicit scope (`None`: unchanged).
pub fn page_link_in<'a>(url: &'a str, base: Option<&UrlBase>) -> Cow<'a, str> {
    let Some(b) = base.filter(|b| b.is_active()) else {
        return Cow::Borrowed(url);
    };
    if !is_root_absolute(url) {
        // Relative links were computed at runtime (compile-time literals
        // are already absolute); the runtime resolves them.
        return Cow::Borrowed(url);
    }
    if is_static_asset(url) {
        return asset_url_in(url, Some(b));
    }
    Cow::Owned(route_url::display_url(url, &b.base_path, b.url_style))
}

/// A root-absolute asset URL (`/_aether/scripts/...`, `/images/a.svg`) under
/// the active scope's base path. Anything else is returned as it is.
pub fn asset_url(url: &str) -> Cow<'_, str> {
    URL_BASE.with(|c| match c.borrow().as_ref() {
        Some(b) => Cow::Owned(asset_url_in(url, Some(b)).into_owned()),
        None => Cow::Borrowed(url),
    })
}

/// An `href` in page content: a root-absolute route link becomes the URL the
/// address bar shows for it (`aether_common::route_url::display_url`: under
/// the base path, and `<route>.html` with the `html` URL style); a
/// root-absolute file link goes through [`asset_url`]. Relative,
/// protocol-relative, scheme and `#` links are returned as they are.
pub fn page_link(url: &str) -> Cow<'_, str> {
    URL_BASE.with(|c| match c.borrow().as_ref() {
        Some(b) => Cow::Owned(page_link_in(url, Some(b)).into_owned()),
        None => Cow::Borrowed(url),
    })
}

/// Markup a package author wrote (a native view's `web.html`) with its
/// root-absolute `src`/`href` attributes (`/native_views/<View>/web/x.js`)
/// moved under the active scope's base path: `src` through [`asset_url`],
/// `href` through [`page_link`]. Outside a scope (or with no base path and the
/// clean URL style) the markup is returned as it is.
pub fn rebase_markup_urls(html: &str) -> Cow<'_, str> {
    let Some(base) = URL_BASE.with(|c| c.borrow().clone()) else {
        return Cow::Borrowed(html);
    };
    let mut out = String::with_capacity(html.len() + 64);
    let mut rest = html;
    let mut changed = false;
    loop {
        // The next ` src=` / ` href=` (any ASCII whitespace before it).
        let found = ["src=", "href="]
            .iter()
            .filter_map(|name| {
                let mut from = 0;
                while let Some(i) = rest[from..].find(name) {
                    let at = from + i;
                    let lower_ok = rest[..at].ends_with(|c: char| c.is_ascii_whitespace());
                    if lower_ok {
                        return Some((at, *name));
                    }
                    from = at + name.len();
                }
                None
            })
            .min_by_key(|(at, _)| *at);
        let Some((at, name)) = found else { break };
        let value_start = at + name.len();
        let quote = rest[value_start..].chars().next();
        let (Some(q @ ('"' | '\'')), true) = (quote, value_start < rest.len()) else {
            out.push_str(&rest[..value_start]);
            rest = &rest[value_start..];
            continue;
        };
        let body = value_start + 1;
        let Some(len) = rest[body..].find(q) else { break };
        let value = &rest[body..body + len];
        let rebased = if name == "src=" {
            asset_url_in(value, Some(&base))
        } else {
            page_link_in(value, Some(&base))
        };
        changed |= rebased != value;
        out.push_str(&rest[..body]);
        out.push_str(&rebased);
        rest = &rest[body + len..];
    }
    if !changed {
        return Cow::Borrowed(html);
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_outside_a_scope() {
        assert_eq!(asset_url("/_aether/scripts/a.js"), "/_aether/scripts/a.js");
        assert_eq!(page_link("/studio"), "/studio");
        assert_eq!(current_base_path(), "");
    }

    #[test]
    fn rewrites_inside_a_scope_and_restores() {
        with_url_base("/site/", "html", || {
            assert_eq!(current_base_path(), "/site");
            assert_eq!(asset_url("/_aether/scripts/a.js"), "/site/_aether/scripts/a.js");
            assert_eq!(asset_url("https://cdn.example/a.js"), "https://cdn.example/a.js");
            assert_eq!(page_link("/studio"), "/site/studio.html");
            assert_eq!(page_link("/"), "/site/index.html");
            assert_eq!(page_link("/docs/guide.pdf"), "/site/docs/guide.pdf");
            assert_eq!(page_link("#top"), "#top");
            assert_eq!(page_link("details"), "details");
            assert_eq!(page_link("//cdn.example/x"), "//cdn.example/x");
            assert_eq!(page_link("/site/studio.html"), "/site/studio.html");
            with_url_base("", "", || {
                assert_eq!(page_link("/studio"), "/studio");
            });
            assert_eq!(page_link("/studio"), "/site/studio.html");
        });
        assert_eq!(page_link("/studio"), "/studio");
    }

    #[test]
    fn clean_urls_only_take_the_base_path() {
        let b = UrlBase::new("/site", "clean");
        assert_eq!(page_link_in("/studio?x=1", Some(&b)), "/site/studio?x=1");
        assert_eq!(page_link_in("/", Some(&b)), "/site/");
        let html_only = UrlBase::new("", "html");
        assert_eq!(page_link_in("/studio", Some(&html_only)), "/studio.html");
        assert_eq!(asset_url_in("/a.png", Some(&html_only)), "/a.png");
    }

    #[test]
    fn rebases_root_absolute_urls_in_authored_markup() {
        let html = "<script src=\"/native_views/V/web/v.js\" defer></script>\n<a href='/studio'>s</a><img\tsrc=\"https://x/y.png\"><i data-src=\"/keep\"></i>";
        assert_eq!(rebase_markup_urls(html), html);
        with_url_base("/site", "html", || {
            assert_eq!(
                rebase_markup_urls(html),
                "<script src=\"/site/native_views/V/web/v.js\" defer></script>\n<a href='/site/studio.html'>s</a><img\tsrc=\"https://x/y.png\"><i data-src=\"/keep\"></i>"
            );
            // Idempotent.
            let once = rebase_markup_urls(html).into_owned();
            assert_eq!(rebase_markup_urls(&once), once);
            assert_eq!(rebase_markup_urls("<b src=unquoted>"), "<b src=unquoted>");
            assert_eq!(rebase_markup_urls("<b src=\"/open"), "<b src=\"/open");
        });
    }

    #[test]
    fn restores_after_a_panic() {
        let r = std::panic::catch_unwind(|| with_url_base("/site", "", || panic!("boom")));
        assert!(r.is_err());
        assert_eq!(current_base_path(), "");
    }
}
