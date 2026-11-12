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

//! `<picture>` / `<source>`: responsive images.
//!
//! The `<source>` children of a `<picture>` become `image_sources` on its `<img>`, in
//! document order; they never become boxes. Each `media` is registered like a
//! `useMedia` query (`sys.media.<hash>`, with the same AE1052 / AE1054 / AE1055 grading), so
//! web SSR can render a real `<picture>` and the linker's native strip
//! (`aether_styles::picture`) can turn the sources into `src` / `srcset` / `sizes` bindings
//! over those keys for Android and iOS.

use super::*;

const SOURCE_IGNORED_EXPLANATION: &str = "A `<source>` becomes an `ImageSource` on the `<picture>`'s `<img>`, chosen on Android and iOS by its `media` query at runtime, so its attributes must be known at compile time and an `<img>` must be there to carry it. This source is dropped on every platform; the `<img>` still renders.";
const SOURCE_IGNORED_FIX: &str = "Give the `<source>` a static `srcSet` (and static `media`, `type`, `sizes`), and put an `<img>` after the sources. For an image chosen by state, bind `src` on the `<img>` instead.";

impl<'a> Lowerer<'a> {
    /// Reads the `<source>` children of the `<picture>` `elem` (lowered into `node`, its other
    /// children already lowered; the children loop skips the sources) onto its `<img>` as
    /// `image_sources`.
    pub(super) fn lower_picture_sources(
        &mut self,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
    ) {
        let mut sources = Vec::new();
        for child in &elem.children {
            let JSXChild::Element(source) = child else { continue };
            if get_element_tag_name(&source.opening_element.name) != "source" {
                continue;
            }
            match self.picture_source(source) {
                Ok(s) => sources.push(s),
                Err(why) => self.warning_at(
                    DiagnosticCode::PictureSourceIgnored,
                    why,
                    source.opening_element.span,
                    SOURCE_IGNORED_EXPLANATION,
                    SOURCE_IGNORED_FIX,
                ),
            }
        }

        if sources.is_empty() {
            return;
        }

        let img = (0..node.children().len())
            .find(|&i| node.children().get(i).is_some_and(|c| c.r#type() == NodeType::Image));
        let Some(i) = img else {
            self.warning_at(
                DiagnosticCode::PictureSourceIgnored,
                "This `<picture>` has `<source>`s but no `<img>` to carry them.".to_string(),
                elem.opening_element.span,
                SOURCE_IGNORED_EXPLANATION,
                SOURCE_IGNORED_FIX,
            );
            return;
        };
        let mut children = node.children_mut();
        if let Some(mut img) = children.get_mut(i) {
            for s in sources {
                img.image_sources_mut().push(s);
            }
        }
    }

    /// The `ImageSource` of one `<source>`, registering its `media`; `Err` (the message) when
    /// it cannot be one.
    fn picture_source(
        &mut self,
        source: &'a JSXElement<'a>,
    ) -> Result<layout_rust_proto::ImageSource, String> {
        let mut out = layout_rust_proto::ImageSource::new();
        let mut media_span = source.opening_element.span;
        for attr in &source.opening_element.attributes {
            let jsx_attr = match attr {
                JSXAttributeItem::Attribute(a) => a,
                JSXAttributeItem::SpreadAttribute(_) => {
                    return Err("This `<source>` spreads its attributes, which are then not known at compile time.".to_string());
                }
            };
            let name = match &jsx_attr.name {
                JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
            };
            let canonical = match name {
                "srcSet" | "srcset" => "srcset",
                "media" => "media",
                "type" => "type",
                "sizes" => "sizes",
                _ => continue,
            };
            let Some(value) = self.static_attribute_value(source, name) else {
                return Err(format!("This `<source>`'s `{name}` is not a static string."));
            };
            let value = value.trim();
            match canonical {
                "srcset" => out.set_srcset(value),
                "media" => {
                    out.set_media(value);
                    media_span = jsx_attr.span;
                }
                "type" => out.set_type(value),
                _ => out.set_sizes(value),
            }
        }
        if out.srcset().is_empty() {
            return Err("This `<source>` has no `srcSet`.".to_string());
        }
        let media = out.media().to_str().unwrap_or_default().to_string();
        if !media.is_empty() {
            self.record_media(Some(media), None, media_span);
        }
        Ok(out)
    }
}
