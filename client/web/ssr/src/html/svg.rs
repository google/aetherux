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

/// Whether `svg` or any descendant is a SMIL `<animate>` /
/// `<animateTransform>`. The depth bound is generous (the compilers cap
/// nesting at 32) and only guards against a hostile payload.
pub(in crate::html) fn svg_has_smil(
    svg: &layout_rust_proto::SvgElementView<'_>,
    depth: usize,
) -> bool {
    const MAX_DEPTH: usize = 64;
    if matches!(
        svg.r#type(),
        layout_rust_proto::SvgElementType::Animate
            | layout_rust_proto::SvgElementType::AnimateTransform
    ) {
        return true;
    }
    depth < MAX_DEPTH && svg.children().iter().any(|c| svg_has_smil(&c, depth + 1))
}

/// The CSS property and its CSSOM (camelCase) name for an SVG paint
/// attribute, or `None` for any other attribute.
pub(in crate::html) fn svg_paint_css_property(attr: &str) -> Option<(&'static str, &'static str)> {
    match attr {
        "fill" => Some(("fill", "fill")),
        "stroke" => Some(("stroke", "stroke")),
        "stop-color" => Some(("stop-color", "stopColor")),
        "flood-color" => Some(("flood-color", "floodColor")),
        "lighting-color" => Some(("lighting-color", "lightingColor")),
        _ => None,
    }
}

/// SVG attributes whose real spelling is camelCase; every other camelCase
/// name the compiler forwards is a presentation attribute written the React
/// way (`fontSize`) and is kebab-cased (`font-size`).
pub(in crate::html) const SVG_CAMEL_CASE_ATTRIBUTES: &[&str] = &[
    "attributeName",
    "attributeType",
    "baseFrequency",
    "calcMode",
    "clipPathUnits",
    "diffuseConstant",
    "edgeMode",
    "filterUnits",
    "glyphRef",
    "gradientTransform",
    "gradientUnits",
    "kernelMatrix",
    "kernelUnitLength",
    "keyPoints",
    "keySplines",
    "keyTimes",
    "lengthAdjust",
    "limitingConeAngle",
    "markerHeight",
    "markerUnits",
    "markerWidth",
    "maskContentUnits",
    "maskUnits",
    "numOctaves",
    "pathLength",
    "patternContentUnits",
    "patternTransform",
    "patternUnits",
    "pointsAtX",
    "pointsAtY",
    "pointsAtZ",
    "preserveAlpha",
    "preserveAspectRatio",
    "primitiveUnits",
    "refX",
    "refY",
    "repeatCount",
    "repeatDur",
    "requiredExtensions",
    "requiredFeatures",
    "specularConstant",
    "specularExponent",
    "spreadMethod",
    "startOffset",
    "stdDeviation",
    "stitchTiles",
    "surfaceScale",
    "systemLanguage",
    "tableValues",
    "targetX",
    "targetY",
    "textLength",
    "viewBox",
    "xChannelSelector",
    "yChannelSelector",
    "zoomAndPan",
];

/// The attribute name as SVG spells it.
pub(in crate::html) fn svg_attribute_spelling(name: &str) -> std::borrow::Cow<'_, str> {
    if !name.bytes().any(|b| b.is_ascii_uppercase()) || SVG_CAMEL_CASE_ATTRIBUTES.contains(&name) {
        return name.into();
    }
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out.into()
}
