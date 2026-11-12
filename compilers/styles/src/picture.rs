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

//! `<picture>` sources for Android and iOS (design doc §14 Q2 phase b).
//!
//! The compiler puts a `<picture>`'s `<source>`s on its `<img>` as `UINode.image_sources` and
//! registers each `media` in `UIScreen.media_queries` (`sys.media.<hash>`). Web SSR renders
//! them as a real `<picture>`, where the browser chooses. For the native wire,
//! [`lower_image_sources`] replaces them with what the core already understands: `src`,
//! `srcset` and `sizes` bindings that pick the first source whose query holds,
//!
//! ```text
//! src = sys.media.<a> ? "wide.webp" : sys.media.<b> ? "mid.webp" : "narrow.jpg"
//! ```
//!
//! so a rotation or resize re-selects the image through the same state path as a `useMedia`
//! ternary, with no new runtime. Which queries can vary is decided as for `@media` rules
//! ([`MediaInputs::for_queries`]): a query that holds everywhere on mobile ends the chain, one
//! that never holds there (`print`, `hover`, a web-only feature) is skipped. So is a source
//! whose `type` the mobile clients do not decode (AVIF, JPEG XL); web still offers it.

use std::collections::BTreeSet;

use aether_style_kv::media::media_query_state_key;
use aether_style_kv::{binding_field_for_key, effective_binding_field};
use expr_rust_proto::Expr;
use layout_rust_proto::{BindingField, ImageSource, StateBinding, UINodeMut};

use crate::media::MediaInputs;

/// The image types every Android and iOS client decodes. An empty `type` is assumed to be one.
const DECODABLE_TYPES: &[&str] = &[
    "image/webp",
    "image/png",
    "image/jpeg",
    "image/jpg",
    "image/gif",
    "image/bmp",
    "image/svg+xml",
];

/// One source that can win on mobile: the state key that must hold (`None`: always), and the
/// values it sets.
struct Candidate {
    key: Option<String>,
    url: String,
    srcset: String,
    sizes: String,
}

/// Replaces `node`'s `image_sources` with the fields or bindings that choose among them on
/// Android and iOS (see the module docs). A node without sources is left alone.
pub fn lower_image_sources(node: &mut UINodeMut<'_>) {
    if node.image_sources().is_empty() {
        return;
    }
    let sources: Vec<ImageSource> = node.image_sources().iter().map(|s| s.to_owned()).collect();
    node.image_sources_mut().clear();

    let queries: BTreeSet<String> = sources
        .iter()
        .map(|s| s.media().to_str().unwrap_or_default().trim().to_string())
        .filter(|m| !m.is_empty())
        .collect();
    let inputs = MediaInputs::for_queries(queries);
    let mut chain = Vec::new();
    for s in &sources {
        let ty = s.r#type().to_str().unwrap_or_default().trim().to_ascii_lowercase();
        if !ty.is_empty() && !DECODABLE_TYPES.contains(&ty.as_str()) {
            continue;
        }
        let media = s.media().to_str().unwrap_or_default().trim();
        let key = if media.is_empty() || inputs.always().iter().any(|q| q == media) {
            None
        } else if inputs.queries().iter().any(|q| q == media) {
            Some(media_query_state_key(media))
        } else {
            continue;
        };
        let srcset = s.srcset().to_str().unwrap_or_default().to_string();
        let always = key.is_none();
        chain.push(Candidate {
            key,
            url: default_candidate(&srcset),
            srcset,
            sizes: s.sizes().to_str().unwrap_or_default().to_string(),
        });
        if always {
            break;
        }
    }
    if chain.is_empty() {
        return;
    }

    let fallback_url = take_binding(node, BindingField::Url)
        .unwrap_or_else(|| string(node.url().to_str().unwrap_or_default()));
    let fallback_srcset = take_binding(node, BindingField::ImageSrcset)
        .unwrap_or_else(|| string(node.image_srcset().to_str().unwrap_or_default()));
    let fallback_sizes = take_binding(node, BindingField::ImageSizes)
        .unwrap_or_else(|| string(node.image_sizes().to_str().unwrap_or_default()));

    if chain[0].key.is_none() {
        let c = &chain[0];
        node.set_url(c.url.as_str());
        node.set_image_srcset(c.srcset.as_str());
        node.set_image_sizes(c.sizes.as_str());
        return;
    }
    let sizes_vary = chain.iter().any(|c| !c.sizes.is_empty()) || !is_empty_string(&fallback_sizes);
    push_binding(node, BindingField::Url, select(&chain, |c| &c.url, fallback_url));
    push_binding(node, BindingField::ImageSrcset, select(&chain, |c| &c.srcset, fallback_srcset));
    if sizes_vary {
        push_binding(node, BindingField::ImageSizes, select(&chain, |c| &c.sizes, fallback_sizes));
    }
}

/// The URL a client with no `srcset` support shows for `srcset`: its `1x` (or descriptor-free)
/// candidate, else its first.
fn default_candidate(srcset: &str) -> String {
    let candidates: Vec<(&str, &str)> = srcset
        .split(',')
        .filter_map(|c| {
            let mut parts = c.split_whitespace();
            Some((parts.next()?, parts.next().unwrap_or("")))
        })
        .collect();
    candidates
        .iter()
        .find(|(_, d)| d.is_empty() || *d == "1x")
        .or(candidates.first())
        .map(|(url, _)| url.to_string())
        .unwrap_or_default()
}

/// `key_1 ? value_1 : key_2 ? value_2 : … : fallback` over `chain`; a source with no key
/// ends it.
fn select(chain: &[Candidate], value: impl Fn(&Candidate) -> &String, fallback: Expr) -> Expr {
    chain.iter().rev().fold(fallback, |otherwise, c| match &c.key {
        None => string(value(c)),
        Some(key) => {
            let mut cond = Expr::new();
            cond.ident_expr_mut().set_name(key.as_str());
            let mut e = Expr::new();
            let mut call = e.call_expr_mut();
            call.set_function("_?_:_");
            call.args_mut().push(cond);
            call.args_mut().push(string(value(c)));
            call.args_mut().push(otherwise);
            e
        }
    })
}

fn string(value: &str) -> Expr {
    let mut e = Expr::new();
    e.const_expr_mut().set_string_value(value);
    e
}

fn is_empty_string(e: &Expr) -> bool {
    e.has_const_expr() && e.const_expr().string_value().is_empty()
}

/// Removes `node`'s bindings of `field` and returns the value of the last one.
fn take_binding(node: &mut UINodeMut<'_>, field: BindingField) -> Option<Expr> {
    let mut taken = None;
    let mut kept = Vec::new();
    for b in node.state_bindings().iter() {
        if effective_binding_field(b) == Some(field) {
            taken = Some(b.ast().to_owned());
        } else {
            kept.push(b.to_owned());
        }
    }
    if taken.is_some() {
        node.state_bindings_mut().clear();
        for b in kept {
            node.state_bindings_mut().push(b);
        }
    }
    taken
}

fn push_binding(node: &mut UINodeMut<'_>, field: BindingField, ast: Expr) {
    let mut b = StateBinding::new();
    b.set_field(field);
    b.set_ast(ast);
    node.state_bindings_mut().push(b);
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::UINode;
    use protobuf::AsMut as _;

    fn source(media: &str, srcset: &str, ty: &str) -> ImageSource {
        let mut s = ImageSource::new();
        s.set_media(media);
        s.set_srcset(srcset);
        s.set_type(ty);
        s
    }

    fn image(sources: Vec<ImageSource>) -> UINode {
        let mut n = UINode::new();
        n.set_url("narrow.jpg");
        for s in sources {
            n.image_sources_mut().push(s);
        }
        n
    }

    fn binding(n: &UINode, key: &str) -> Option<Expr> {
        let target = binding_field_for_key(key);
        n.state_bindings()
            .iter()
            .find(|b| {
                (target.is_some() && effective_binding_field(*b) == target)
                    || b.key().to_str().unwrap_or_default() == key
            })
            .map(|b| b.ast().to_owned())
    }

    fn ternary(e: &Expr) -> (String, String, Expr) {
        let call = e.call_expr();
        assert_eq!(call.function().to_str().unwrap(), "_?_:_");
        let args: Vec<Expr> = call.args().iter().map(|a| a.to_owned()).collect();
        (
            args[0].ident_expr().name().to_str().unwrap().to_string(),
            args[1].const_expr().string_value().to_str().unwrap().to_string(),
            args[2].clone(),
        )
    }

    #[test]
    fn sources_become_a_ternary_chain_over_their_media_keys() {
        let mut n = image(vec![
            source("(min-width: 900px)", "wide.webp 1x, wide@2x.webp 2x", "image/webp"),
            source("(min-width: 900px)", "wide.avif", "image/avif"),
            source("(min-width: 600px)", "mid.webp", ""),
            source("print", "print.png", ""),
        ]);
        lower_image_sources(&mut n.as_mut());
        assert!(n.image_sources().is_empty());

        let (k1, v1, rest) = ternary(&binding(&n, "src").unwrap());
        assert_eq!((k1, v1), (media_query_state_key("(min-width: 900px)"), "wide.webp".into()));
        let (k2, v2, rest) = ternary(&rest);
        assert_eq!((k2, v2), (media_query_state_key("(min-width: 600px)"), "mid.webp".into()));
        assert_eq!(rest.const_expr().string_value().to_str().unwrap(), "narrow.jpg");

        let (_, srcset, _) = ternary(&binding(&n, "srcset").unwrap());
        assert_eq!(srcset, "wide.webp 1x, wide@2x.webp 2x");
        assert!(binding(&n, "sizes").is_none(), "no source has sizes");
    }

    #[test]
    fn a_source_that_always_matches_is_set_statically() {
        let mut n = image(vec![source("", "photo.webp 1x, photo@2x.webp 2x", "image/webp")]);
        lower_image_sources(&mut n.as_mut());
        assert!(n.state_bindings().is_empty());
        assert_eq!(n.url().to_str().unwrap(), "photo.webp");
        assert_eq!(n.image_srcset().to_str().unwrap(), "photo.webp 1x, photo@2x.webp 2x");
    }

    #[test]
    fn a_bound_src_is_the_fallback() {
        let mut n = image(vec![source("(orientation: landscape)", "land.jpg", "")]);
        let mut b = StateBinding::new();
        b.set_key("src");
        let mut ident = Expr::new();
        ident.ident_expr_mut().set_name("photo");
        b.set_ast(ident.clone());
        n.state_bindings_mut().push(b);
        lower_image_sources(&mut n.as_mut());
        let srcs: Vec<_> = n
            .state_bindings()
            .iter()
            .filter(|b| effective_binding_field(*b) == Some(BindingField::Url))
            .collect();
        assert_eq!(srcs.len(), 1);
        let (_, v, rest) = ternary(&binding(&n, "src").unwrap());
        assert_eq!(v, "land.jpg");
        assert_eq!(rest.ident_expr().name().to_str().unwrap(), "photo");
    }

    #[test]
    fn sources_no_mobile_client_can_use_leave_the_image_alone() {
        let mut n = image(vec![source("print", "p.png", ""), source("", "a.avif", "image/avif")]);
        lower_image_sources(&mut n.as_mut());
        assert!(n.state_bindings().is_empty() && n.image_sources().is_empty());
        assert_eq!(n.url().to_str().unwrap(), "narrow.jpg");
    }

    #[test]
    fn default_candidate_prefers_1x() {
        assert_eq!(default_candidate("a@2x.png 2x, a.png 1x"), "a.png");
        assert_eq!(default_candidate("a-400.jpg 400w, a-800.jpg 800w"), "a-400.jpg");
        assert_eq!(default_candidate("a.png"), "a.png");
    }
}
