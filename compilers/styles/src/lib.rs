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

//! Compile-time style resolution (Aether v2).
//!
//! The linker resolves, for every node, everything that styles it (its classes, its tag, its
//! semantic flags and its inline styles) into one [`ResolvedStyle`], using real CSS cascade
//! semantics for the supported selector subset: cascade layer, then specificity, then source
//! order, with inline styles above all rules. Interaction states (focus, focus-visible, hover,
//! pressed) are resolved as full cascades for every reachable combination, so a state never
//! "replaces" a style the way today's mobile overlay does.
//!
//! `ResolvedStyle` is the single contract both emitters project from: atomic classes on web,
//! interned phase facets on mobile ([`table`]: `StyleTable`, written into a screen by [`link`], and
//! split into the app table and per-route tables by [`partition`]).
//! [`LinkOptions`] turns each semantic change off individually, and with all of them off the
//! linker reproduces the pre-v2 mobile resolver exactly, which is what the equivalence test
//! checks.
//!
//! Inputs are today's compiler outputs: a `StyleSheet` (or its layers) from the CSS transcoder,
//! and `UINode`s from the JSX/Kotlin compilers, adapted into [`StyleIntent`].

pub mod builtin;
pub mod cascade;
pub mod dump;
pub mod inline_link;
pub mod inputs;
pub mod intent;
pub mod link;
pub mod media;
pub mod partition;
pub mod picture;
pub mod rules;
pub mod table;
pub mod table_layout;

pub use cascade::{
    css_properties_overlap, css_property_depth, css_shorthand_covers, link_screen, resolve,
    InteractionState, LinkOptions, LinkedNode, ResolvedStyle,
};
pub use inline_link::InlineLinker;
pub use inputs::{is_style_input_class, StyleInputs, STYLE_INPUT_PREFIX};
pub use media::{is_media_input_class, register_media_queries, MediaInputs, MEDIA_INPUT_PREFIX};
pub use intent::{SemanticFlags, StyleIntent};
pub use link::{
    bound_classes, class_expr_lists, collect_class_toggles, known_switch_classes, link_tree,
    style_switch_key, switch_cases, LinkFinding, ScreenBytes, DYNAMIC_CLASS_NOT_BOUNDED,
    STYLE_SWITCH_TOO_WIDE,
    native_screen_bytes, native_wire_bytes, remap_style_ids, strip_for_native, style_ids,
    CLASS_BINDING_PREFIX,
};
pub use partition::{partition_routes, PartitionOptions, PartitionRoute};
pub use picture::lower_image_sources;
pub use rules::{RuleIndex, Selector, Specificity};
pub use table::{materialize, overlay, Bases, TableBuilder};
