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

//! Compile-time i18next JSON v4 / ICU MessageFormat 1 catalog parser, validator,
//! pseudo-locale generator, and per-screen message linker for Aether UX.

#![forbid(unsafe_code)]

pub mod android_strings;
pub mod catalog;
pub mod parser;
pub mod pseudo;

pub use aether_common::{I18nFormattedArg, I18nMessage, I18nPlural, I18nToken};
pub use catalog::{
    builtin_aether_message, builtin_aether_message_text, cldr_fallback_chain,
    extract_missing_keys_to_dir, kotlin_resource_identifier, merge_extracted_keys_into_json_str,
    normalize_catalog_key, CatalogBundle, CatalogDiagnostic, CatalogDiagnosticKind,
    ExtractionReport, KotlinCatalogEntry, LocaleCatalog, BUILTIN_AETHER_MESSAGES,
};
pub use parser::{
    parse_message, parse_message_for_locale, parse_message_with_resolver,
    parse_plural_branch_message_with_resolver, MessageParseError, MAX_MESSAGE_NESTING_DEPTH,
    NESTED_CONTEXT_SELECT_SUFFIX,
};
pub use pseudo::{generate_ar_xb_message, generate_en_xa_message, is_pseudo_locale};
