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

use layout_rust_proto::LayoutResponse;
use protobuf::{Parse as _, Serialize as _};
use repository_bundle_rust_proto::{
    ProtoLayoutTemplate as LayoutTemplate, ProtoRepositoryBundle as RepositoryBundle,
    ProtoStylesheet as Stylesheet,
};
use serde_json;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

pub trait BundleStore: Send + Sync {
    fn get_bundle(&self, id: &str) -> Option<Arc<RepositoryBundle>>;
    fn get_active_bundle_id(&self) -> Option<String>;
    fn register_bundle(&self, bundle: RepositoryBundle) -> Result<(), String>;
    fn get_stylesheet_by_hash(&self, hash: &str) -> Option<String>;
    fn clear_cache(&self);
}

pub struct InMemoryBundleStore {
    bundle_cache: RwLock<HashMap<String, Arc<RepositoryBundle>>>,
    active_bundle_id: RwLock<String>,
}

impl InMemoryBundleStore {
    pub fn new() -> Self {
        Self {
            bundle_cache: RwLock::new(HashMap::new()),
            active_bundle_id: RwLock::new(String::new()),
        }
    }
}

impl BundleStore for InMemoryBundleStore {
    fn get_bundle(&self, id: &str) -> Option<Arc<RepositoryBundle>> {
        let cache = self.bundle_cache.read().unwrap_or_else(|e| e.into_inner());
        cache.get(id).cloned()
    }

    fn get_active_bundle_id(&self) -> Option<String> {
        let active_id = self.active_bundle_id.read().unwrap_or_else(|e| e.into_inner());
        if active_id.is_empty() {
            None
        } else {
            Some(active_id.clone())
        }
    }

    fn register_bundle(&self, bundle: RepositoryBundle) -> Result<(), String> {
        let bundle_id = bundle.bundle_id().to_string();
        let mut cache = self.bundle_cache.write().unwrap_or_else(|e| e.into_inner());

        let is_newest = {
            let active_id = self.active_bundle_id.read().unwrap_or_else(|e| e.into_inner());
            if active_id.is_empty() {
                true
            } else if let Some(active_bundle) = cache.get(&*active_id) {
                bundle.compiled_at_timestamp() > active_bundle.compiled_at_timestamp()
            } else {
                true
            }
        };

        cache.insert(bundle_id.clone(), Arc::new(bundle));

        if is_newest {
            let mut active_id = self.active_bundle_id.write().unwrap_or_else(|e| e.into_inner());
            *active_id = bundle_id;
        }
        Ok(())
    }

    fn get_stylesheet_by_hash(&self, hash: &str) -> Option<String> {
        let cache = self.bundle_cache.read().unwrap_or_else(|e| e.into_inner());
        for bundle in cache.values() {
            for stylesheet in bundle.stylesheets().values() {
                if let Ok(css_hash_str) = stylesheet.style_hash().to_str() {
                    if css_hash_str == hash {
                        if let Ok(css_content_str) = stylesheet.style_content().to_str() {
                            return Some(css_content_str.to_string());
                        }
                    }
                }
            }
        }
        None
    }

    fn clear_cache(&self) {
        let mut cache = self.bundle_cache.write().unwrap_or_else(|e| e.into_inner());
        cache.clear();
        let mut active_id = self.active_bundle_id.write().unwrap_or_else(|e| e.into_inner());
        active_id.clear();
    }
}

pub struct HostResolver {
    store: Box<dyn BundleStore>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveStudy {
    pub study_id: String,
    pub arm: String,
    pub flags: HashMap<String, String>,
}

impl ActiveStudy {
    pub fn new(study_id: &str, arm: &str) -> Self {
        Self { study_id: study_id.to_string(), arm: arm.to_string(), flags: HashMap::new() }
    }

    pub fn set_flag(&mut self, key: &str, value: &str) {
        self.flags.insert(key.to_string(), value.to_string());
    }
}

/// Owned byte buffer for returning serialized protobuf payloads across the
/// C ABI boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerializedProto {
    bytes: Vec<u8>,
}

impl SerializedProto {
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self { bytes: bytes.to_vec() }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Debug)]
pub enum ResolverError {
    TemplateNotFound(String),
    SerializationError(String),
    ResolutionFailed(String),
}

impl ResolverError {
    pub fn message(&self) -> &str {
        match self {
            ResolverError::TemplateNotFound(msg)
            | ResolverError::SerializationError(msg)
            | ResolverError::ResolutionFailed(msg) => msg,
        }
    }

    pub fn is_template_not_found(&self) -> bool {
        matches!(self, ResolverError::TemplateNotFound(_))
    }

    pub fn is_serialization_error(&self) -> bool {
        matches!(self, ResolverError::SerializationError(_))
    }
}

fn normalize_route(route: &str) -> String {
    aether_common::route::normalize_canonical_route(route)
}

fn has_layout_route(bundle: &RepositoryBundle, route: &str) -> bool {
    bundle.layouts().contains_key(route)
        || route.strip_prefix('/').is_some_and(|s| bundle.layouts().contains_key(s))
}

impl HostResolver {
    pub fn new() -> Self {
        Self { store: Box::new(InMemoryBundleStore::new()) }
    }

    pub fn with_store(store: Box<dyn BundleStore>) -> Self {
        Self { store }
    }

    /// Registers a parsed repository bundle in the cache.
    pub fn register_bundle(&self, bundle: RepositoryBundle) {
        if let Err(e) = self.store.register_bundle(bundle) {
            // `eprintln!` rather than the crate's `log_error!`, which is the
            // exception in this crate and deliberate on two counts. This file
            // is `crate_root` for the standalone `aether_host_resolver` library
            // as well as a module of the core, and in that configuration
            // `lib.rs` -- and so the macro -- does not exist. It is also the one
            // component here that never runs on Android: it is the in-process
            // layout engine called from C/C++ or Rust on the server, where
            // stderr is captured normally and is the right place for this.
            eprintln!("[HostResolver] Failed to register bundle: {}", e);
        }
    }

    /// Parses and registers a serialized `ProtoRepositoryBundle` in the cache.
    pub fn register_bundle_bytes(&self, bundle_bytes: &[u8]) -> Result<(), ResolverError> {
        let bundle = RepositoryBundle::parse(bundle_bytes).map_err(|e| {
            ResolverError::SerializationError(format!(
                "Failed to parse ProtoRepositoryBundle: {}",
                e
            ))
        })?;
        self.store.register_bundle(bundle).map_err(ResolverError::ResolutionFailed)
    }

    /// Resolves a layout request, performing microsecond LFH cache checks and applying experiment
    /// context.
    pub fn resolve_layout(
        &self,
        route: &str,
        client_cached_lfh: Option<&str>,
        live_user_data_json: &str,
        active_studies: &[ActiveStudy],
        client_bundle_id: Option<&str>,
        target_bundle_id: Option<&str>,
    ) -> Result<LayoutResponse, ResolverError> {
        let target_id = target_bundle_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| self.store.get_active_bundle_id().unwrap_or_default());

        let target_bundle = self.store.get_bundle(&target_id).ok_or_else(|| {
            ResolverError::TemplateNotFound(format!(
                "Target bundle '{}' not found in cache",
                target_id
            ))
        })?;

        // 1. Pathway 1: Symmetric Route Resolution (Internal server routing)
        let mut sorted_studies = active_studies.to_vec();
        sorted_studies.sort_by(|a, b| a.study_id.cmp(&b.study_id));

        // Normalize the incoming route to match the bundle keys (leading slash, no file extension!)
        let normalized_route = normalize_route(route);

        let mut resolved_route = normalized_route.clone();
        if !sorted_studies.is_empty() {
            let mut chained_suffix = normalized_route.clone();
            for study in &sorted_studies {
                chained_suffix = format!("{}__{}__{}", chained_suffix, study.study_id, study.arm);
            }
            if has_layout_route(&target_bundle, &chained_suffix) {
                resolved_route = chained_suffix;
            } else {
                for study in &sorted_studies {
                    let individual_suffix =
                        format!("{}__{}__{}", normalized_route, study.study_id, study.arm);
                    if has_layout_route(&target_bundle, &individual_suffix) {
                        resolved_route = individual_suffix;
                        break;
                    }
                }
            }
        }

        let layout = target_bundle
            .layouts()
            .get(&*resolved_route)
            .or_else(|| {
                resolved_route
                    .strip_prefix('/')
                    .and_then(|stripped| target_bundle.layouts().get(stripped))
            })
            .ok_or_else(|| {
                ResolverError::TemplateNotFound(format!(
                    "Route '{}' is not registered in bundle '{}'",
                    resolved_route, target_id
                ))
            })?;

        let server_lfh = layout.lfh().to_str().unwrap_or_default().to_string();
        let mut include_visual_tree = match client_cached_lfh {
            Some(client_lfh) if client_lfh == server_lfh => false,
            _ => true,
        };

        // 2. Perform Delta Serving & Key Stripping
        let mut resolved_visual_tree = Some(layout.visual_tree().to_vec());
        if let Some(client_id) = client_bundle_id {
            if let Some(client_bundle) = self.store.get_bundle(client_id) {
                if let Some(client_layout) =
                    client_bundle.layouts().get(&*resolved_route).or_else(|| {
                        resolved_route
                            .strip_prefix('/')
                            .and_then(|stripped| client_bundle.layouts().get(stripped))
                    })
                {
                    if client_layout.lfh().to_str().unwrap_or_default() == server_lfh {
                        include_visual_tree = false;
                        resolved_visual_tree = None;
                    }
                }
            }
        }

        // 3. Merge all experiment flags into the dynamic user state payload
        let mut merged_flags = HashMap::new();
        let mut active_study_pairs = Vec::new();
        for study in &sorted_studies {
            active_study_pairs.push(format!("{}:{}", study.study_id, study.arm));
            for (k, v) in &study.flags {
                merged_flags.insert(k.clone(), v.clone());
            }
        }

        // 3. Construct the dynamic user state map, keeping JSON types (lists
        // and objects stay structured; only a non-object payload is dropped).
        let mut state_map: serde_json::Map<String, serde_json::Value> =
            match serde_json::from_str::<serde_json::Value>(live_user_data_json) {
                Ok(serde_json::Value::Object(obj)) => obj,
                _ => serde_json::Map::new(),
            };

        // Merge active experiment flags into the state map under
        // `sys.experiments.<flag>`, where `useExperiment` reads them.
        for (k, v) in merged_flags {
            state_map
                .insert(aether_literal_json::experiment_flag_key(&k), serde_json::Value::String(v));
        }

        // Store active studies as a comma-separated list
        if !active_study_pairs.is_empty() {
            state_map.insert(
                "_active_studies".to_string(),
                serde_json::Value::String(active_study_pairs.join(",")),
            );
        }

        // Scan for stylesheet dependency in layout template dependencies or bundle global
        // stylesheets
        let mut resolved_css_content = String::new();
        let mut resolved_css_hash = layout.style_hash().to_str().unwrap_or_default().to_string();
        if !resolved_css_hash.is_empty() {
            if let Some(stylesheet) = target_bundle.stylesheets().get(&*resolved_css_hash) {
                resolved_css_content =
                    stylesheet.style_content().to_str().unwrap_or_default().to_string();
            }
        }
        if resolved_css_hash.is_empty() {
            for dep in layout.dependencies().iter() {
                let dep_str = dep.to_str().unwrap_or_default();
                let clean_key = dep_str.trim_start_matches("styles_").trim_end_matches(".css");
                if let Some(stylesheet) = target_bundle
                    .stylesheets()
                    .get(dep_str)
                    .or_else(|| target_bundle.stylesheets().get(clean_key))
                {
                    resolved_css_content =
                        stylesheet.style_content().to_str().unwrap_or_default().to_string();
                    resolved_css_hash =
                        stylesheet.style_hash().to_str().unwrap_or_default().to_string();
                    break;
                }
            }
        }
        if resolved_css_hash.is_empty() {
            if let Some(stylesheet) = target_bundle.stylesheets().values().next() {
                resolved_css_content =
                    stylesheet.style_content().to_str().unwrap_or_default().to_string();
                resolved_css_hash =
                    stylesheet.style_hash().to_str().unwrap_or_default().to_string();
            }
        }

        // 4. Assemble the unified LayoutResponse Protobuf message
        let mut response = LayoutResponse::new();
        response.set_lfh(server_lfh);

        // Serialize dynamic state map to JSON bytes for client delivery
        if let Ok(state_json) = serde_json::to_vec(&state_map) {
            response.set_dynamic_state(state_json);
        }

        if !resolved_css_hash.is_empty() {
            if !resolved_css_content.is_empty() {
                response.set_styles(resolved_css_content);
            }
            response.set_styles_hash(resolved_css_hash);
        }

        if include_visual_tree {
            if let Some(pb_bytes) = resolved_visual_tree {
                // Direct memcpy of pre-compiled binary bytes! No JIT transcoding needed!
                response.set_visual_tree(pb_bytes);
            }
        }

        Ok(response)
    }

    /// [`Self::resolve_layout`] for a protobuf (native Android / iOS) client:
    /// the same response, with the route state also delivered typed in
    /// `state_delta` (see `aether_literal_json::attach_layout_state_delta`),
    /// since native clients never read the JSON `dynamic_state`. Keys the
    /// screen's `initial_state` already carries with an equal value are left
    /// out; `dynamic_state` stays populated for diagnostics.
    pub fn resolve_layout_for_protobuf(
        &self,
        route: &str,
        client_cached_lfh: Option<&str>,
        live_user_data_json: &str,
        active_studies: &[ActiveStudy],
        client_bundle_id: Option<&str>,
        target_bundle_id: Option<&str>,
    ) -> Result<LayoutResponse, ResolverError> {
        let mut response = self.resolve_layout(
            route,
            client_cached_lfh,
            live_user_data_json,
            active_studies,
            client_bundle_id,
            target_bundle_id,
        )?;
        aether_literal_json::attach_layout_state_delta(&mut response)
            .map_err(ResolverError::SerializationError)?;
        Ok(response)
    }

    /// Resolves a layout for a protobuf (native/C++) client and returns the
    /// serialized `LayoutResponse` bytes with `state_delta` populated.
    pub fn resolve_layout_bytes(
        &self,
        route: &str,
        client_cached_lfh: Option<&str>,
        live_user_data_json: &str,
        active_studies: &[ActiveStudy],
        client_bundle_id: Option<&str>,
        target_bundle_id: Option<&str>,
    ) -> Result<SerializedProto, ResolverError> {
        let response = self.resolve_layout_for_protobuf(
            route,
            client_cached_lfh,
            live_user_data_json,
            active_studies,
            client_bundle_id,
            target_bundle_id,
        )?;
        let bytes = response.serialize().map_err(|e| {
            ResolverError::SerializationError(format!("Failed to serialize LayoutResponse: {}", e))
        })?;
        Ok(SerializedProto { bytes })
    }

    /// Transcodes or lowers a serialized `LayoutResponse` payload, merging
    /// active study flags into `dynamic_state` and computing the typed
    /// `state_delta` operations against the screen's `initial_state`. If the
    /// input `visual_tree` is empty and an active bundle is registered, resolves
    /// `route` from the active bundle first.
    pub fn transcode_layout_response_bytes(
        &self,
        route: &str,
        state_proto_bytes: &[u8],
        active_studies: &[ActiveStudy],
    ) -> Result<SerializedProto, ResolverError> {
        let mut response = LayoutResponse::parse(state_proto_bytes).map_err(|e| {
            ResolverError::SerializationError(format!("Failed to parse LayoutResponse: {}", e))
        })?;

        if response.visual_tree().is_empty() && self.store.get_active_bundle_id().is_some() {
            let live_json = std::str::from_utf8(response.dynamic_state()).unwrap_or("{}");
            let live_json = if live_json.trim().is_empty() { "{}" } else { live_json };
            let cached_lfh = response.lfh().to_str().ok().filter(|s| !s.is_empty());
            return self.resolve_layout_bytes(
                route,
                cached_lfh,
                live_json,
                active_studies,
                None,
                None,
            );
        }

        if !active_studies.is_empty() {
            let mut sorted_studies = active_studies.to_vec();
            sorted_studies.sort_by(|a, b| a.study_id.cmp(&b.study_id));
            let mut state_map: serde_json::Map<String, serde_json::Value> =
                serde_json::from_slice::<serde_json::Value>(response.dynamic_state())
                    .ok()
                    .and_then(|v| match v {
                        serde_json::Value::Object(obj) => Some(obj),
                        _ => None,
                    })
                    .unwrap_or_default();
            let mut active_study_pairs = Vec::new();
            for study in &sorted_studies {
                if !study.study_id.is_empty() {
                    active_study_pairs.push(format!("{}:{}", study.study_id, study.arm));
                }
                for (k, v) in &study.flags {
                    state_map.insert(
                        aether_literal_json::experiment_flag_key(k),
                        serde_json::Value::String(v.clone()),
                    );
                }
            }
            if !active_study_pairs.is_empty() {
                state_map.insert(
                    "_active_studies".to_string(),
                    serde_json::Value::String(active_study_pairs.join(",")),
                );
            }
            if let Ok(state_json) = serde_json::to_vec(&state_map) {
                response.set_dynamic_state(state_json);
            }
        }

        if !response.dynamic_state().is_empty() {
            aether_literal_json::attach_layout_state_delta(&mut response)
                .map_err(ResolverError::SerializationError)?;
        }

        let bytes = response.serialize().map_err(|e| {
            ResolverError::SerializationError(format!("Failed to serialize LayoutResponse: {}", e))
        })?;
        Ok(SerializedProto { bytes })
    }

    /// Generates a Delta Repository Bundle containing the complete manifest of the active bundle,
    /// but omitting the payload bytes for any layouts, sub-templates, or stylesheets that the
    /// client already possesses in its cache.
    pub fn generate_delta_bundle(
        &self,
        client_bundle_id: Option<&str>,
    ) -> Result<RepositoryBundle, ResolverError> {
        let active_id = self.store.get_active_bundle_id().ok_or_else(|| {
            ResolverError::TemplateNotFound("No active bundle found in resolver".to_string())
        })?;

        let active_bundle = self.store.get_bundle(&active_id).ok_or_else(|| {
            ResolverError::TemplateNotFound(format!(
                "Active bundle '{}' not found in cache",
                active_id
            ))
        })?;

        let client_bundle = client_bundle_id.and_then(|id| self.store.get_bundle(id));

        let mut delta_bundle = RepositoryBundle::new();
        delta_bundle.set_bundle_id(active_bundle.bundle_id().to_string());
        delta_bundle.set_version(active_bundle.version().to_string());
        delta_bundle.set_compiled_at_timestamp(active_bundle.compiled_at_timestamp());

        // 1. Ingest Layouts (Full manifest, partial payloads)
        for (route, template) in active_bundle.layouts().iter() {
            let mut delta_template = LayoutTemplate::new();
            delta_template.set_lfh(template.lfh().to_string());
            for dep in template.dependencies().iter() {
                delta_template.dependencies_mut().push(dep.to_string());
            }

            let mut client_has_it = false;
            if let Some(ref cb) = client_bundle {
                if let Some(ct) = cb.layouts().get(route) {
                    if ct.lfh() == template.lfh() {
                        client_has_it = true;
                    }
                }
            }

            if !client_has_it {
                delta_template.set_visual_tree(template.visual_tree().to_vec());
            }
            delta_bundle.layouts_mut().insert(route.clone(), delta_template);
        }

        // 2. Ingest Sub-Templates
        for (path, template) in active_bundle.sub_templates().iter() {
            let mut delta_template = LayoutTemplate::new();
            delta_template.set_lfh(template.lfh().to_string());
            for dep in template.dependencies().iter() {
                delta_template.dependencies_mut().push(dep.to_string());
            }

            let mut client_has_it = false;
            if let Some(ref cb) = client_bundle {
                if let Some(ct) = cb.sub_templates().get(path) {
                    if ct.lfh() == template.lfh() {
                        client_has_it = true;
                    }
                }
            }

            if !client_has_it {
                delta_template.set_visual_tree(template.visual_tree().to_vec());
            }
            delta_bundle.sub_templates_mut().insert(path.clone(), delta_template);
        }

        // 3. Ingest Stylesheets
        for (path, stylesheet) in active_bundle.stylesheets().iter() {
            let mut delta_stylesheet = Stylesheet::new();
            delta_stylesheet.set_style_hash(stylesheet.style_hash().to_string());

            let mut client_has_it = false;
            if let Some(ref cb) = client_bundle {
                if let Some(cs) = cb.stylesheets().get(path) {
                    if cs.style_hash() == stylesheet.style_hash() {
                        client_has_it = true;
                    }
                }
            }

            if !client_has_it {
                delta_stylesheet.set_style_content(stylesheet.style_content().to_string());
            }
            delta_bundle.stylesheets_mut().insert(path.clone(), delta_stylesheet);
        }

        Ok(delta_bundle)
    }

    /// Generates a Delta Repository Bundle and returns its serialized bytes.
    pub fn generate_delta_bundle_bytes(
        &self,
        client_bundle_id: Option<&str>,
    ) -> Result<SerializedProto, ResolverError> {
        let delta = self.generate_delta_bundle(client_bundle_id)?;
        let bytes = delta.serialize().map_err(|e| {
            ResolverError::SerializationError(format!(
                "Failed to serialize ProtoRepositoryBundle: {}",
                e
            ))
        })?;
        Ok(SerializedProto { bytes })
    }

    /// Clears all cached bundles.
    pub fn clear_cache(&self) {
        self.store.clear_cache();
    }

    /// Looks up a stylesheet's CSS content by its hash across all registered bundles.
    pub fn get_stylesheet_by_hash(&self, hash: &str) -> Option<String> {
        self.store.get_stylesheet_by_hash(hash)
    }
}

#[cfg(not(jni))]
pub mod ffi {
    use super::{ActiveStudy, HostResolver, ResolverError};
    use std::ffi::{c_char, c_void, CStr, CString};

    pub struct AetherHostResolver {
        pub(super) inner: HostResolver,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum AetherStatusCode {
        Ok = 0,
        Cancelled = 1,
        Unknown = 2,
        InvalidArgument = 3,
        DeadlineExceeded = 4,
        NotFound = 5,
        AlreadyExists = 6,
        PermissionDenied = 7,
        ResourceExhausted = 8,
        FailedPrecondition = 9,
        Aborted = 10,
        OutOfRange = 11,
        Unimplemented = 12,
        Internal = 13,
        Unavailable = 14,
        DataLoss = 15,
    }

    #[repr(C)]
    pub struct AetherStatus {
        pub code: AetherStatusCode,
        pub message: *const c_char,
        pub message_len: usize,
        pub free_fn: Option<unsafe extern "C" fn(*const c_char, usize)>,
    }

    #[repr(C)]
    pub struct AetherBuffer {
        pub data: *const u8,
        pub size: usize,
        pub context: *mut c_void,
        pub free_fn: Option<unsafe extern "C" fn(*mut c_void, *const u8, usize)>,
    }

    #[repr(C)]
    pub struct AetherStudyFlag {
        pub key: *const c_char,
        pub value: *const c_char,
    }

    #[repr(C)]
    pub struct AetherActiveStudy {
        pub study_id: *const c_char,
        pub arm: *const c_char,
        pub flags: *const AetherStudyFlag,
        pub flags_len: usize,
    }

    unsafe extern "C" fn free_status_message(message: *const c_char, _len: usize) {
        if !message.is_null() {
            let _ = unsafe { CString::from_raw(message as *mut c_char) };
        }
    }

    unsafe extern "C" fn free_buffer_bytes(_context: *mut c_void, data: *const u8, size: usize) {
        if !data.is_null() && size > 0 {
            let _ =
                unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(data as *mut u8, size)) };
        }
    }

    unsafe fn write_ok(out_status: *mut AetherStatus) {
        if !out_status.is_null() {
            unsafe {
                *out_status = AetherStatus {
                    code: AetherStatusCode::Ok,
                    message: std::ptr::null(),
                    message_len: 0,
                    free_fn: None,
                };
            }
        }
    }

    unsafe fn write_error(out_status: *mut AetherStatus, code: AetherStatusCode, msg: &str) {
        if !out_status.is_null() {
            let sanitized = msg.replace('\0', " ");
            let len = sanitized.len();
            let cstr = CString::new(sanitized).unwrap_or_default();
            unsafe {
                *out_status = AetherStatus {
                    code,
                    message: cstr.into_raw(),
                    message_len: len,
                    free_fn: Some(free_status_message),
                };
            }
        }
    }

    unsafe fn write_resolver_error(out_status: *mut AetherStatus, err: &ResolverError) {
        let code = if err.is_template_not_found() {
            AetherStatusCode::NotFound
        } else if err.is_serialization_error() {
            AetherStatusCode::InvalidArgument
        } else {
            AetherStatusCode::Internal
        };
        unsafe { write_error(out_status, code, err.message()) };
    }

    fn empty_buffer() -> AetherBuffer {
        AetherBuffer {
            data: std::ptr::null(),
            size: 0,
            context: std::ptr::null_mut(),
            free_fn: None,
        }
    }

    fn vec_to_buffer(bytes: Vec<u8>) -> AetherBuffer {
        if bytes.is_empty() {
            return empty_buffer();
        }
        let boxed: Box<[u8]> = bytes.into_boxed_slice();
        let size = boxed.len();
        let raw = Box::into_raw(boxed) as *mut u8;
        AetherBuffer {
            data: raw,
            size,
            context: std::ptr::null_mut(),
            free_fn: Some(free_buffer_bytes),
        }
    }

    unsafe fn opt_cstr<'a>(ptr: *const c_char) -> Option<&'a str> {
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr) }.to_str().ok()?;
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    unsafe fn decode_studies(
        studies_ptr: *const AetherActiveStudy,
        studies_len: usize,
    ) -> Vec<ActiveStudy> {
        if studies_ptr.is_null() || studies_len == 0 {
            return Vec::new();
        }
        let raw_studies = unsafe { std::slice::from_raw_parts(studies_ptr, studies_len) };
        let mut out = Vec::with_capacity(studies_len);
        for raw in raw_studies {
            let study_id = unsafe { opt_cstr(raw.study_id) }.unwrap_or("");
            let arm = unsafe { opt_cstr(raw.arm) }.unwrap_or("");
            let mut study = ActiveStudy::new(study_id, arm);
            if !raw.flags.is_null() && raw.flags_len > 0 {
                let raw_flags = unsafe { std::slice::from_raw_parts(raw.flags, raw.flags_len) };
                for flag in raw_flags {
                    if let (Some(k), Some(v)) =
                        unsafe { (opt_cstr(flag.key), opt_cstr(flag.value)) }
                    {
                        study.set_flag(k, v);
                    }
                }
            }
            out.push(study);
        }
        out
    }

    /// Allocates a new in-process [`HostResolver`]. Free with [`aether_host_resolver_free`].
    #[no_mangle]
    pub extern "C" fn aether_host_resolver_new() -> *mut AetherHostResolver {
        Box::into_raw(Box::new(AetherHostResolver { inner: HostResolver::new() }))
    }

    /// Frees a [`HostResolver`] handle created by [`aether_host_resolver_new`].
    ///
    /// # Safety
    /// `resolver` must be null or a pointer returned by [`aether_host_resolver_new`].
    #[no_mangle]
    pub unsafe extern "C" fn aether_host_resolver_free(resolver: *mut AetherHostResolver) {
        if !resolver.is_null() {
            drop(unsafe { Box::from_raw(resolver) });
        }
    }

    /// Clears all cached bundles in `resolver`.
    ///
    /// # Safety
    /// `resolver` must be null or a valid pointer to an [`AetherHostResolver`].
    #[no_mangle]
    pub unsafe extern "C" fn aether_host_resolver_clear_cache(resolver: *mut AetherHostResolver) {
        if let Some(r) = unsafe { resolver.as_ref() } {
            r.inner.clear_cache();
        }
    }

    /// Parses and registers a serialized `ProtoRepositoryBundle` in `resolver`.
    ///
    /// # Safety
    /// `resolver` must be valid, and `(bundle_bytes, bundle_len)` must be a valid byte slice.
    #[no_mangle]
    pub unsafe extern "C" fn aether_host_resolver_register_bundle(
        resolver: *mut AetherHostResolver,
        bundle_bytes: *const u8,
        bundle_len: usize,
        out_status: *mut AetherStatus,
    ) -> bool {
        let Some(r) = (unsafe { resolver.as_ref() }) else {
            unsafe {
                write_error(out_status, AetherStatusCode::FailedPrecondition, "resolver is null")
            };
            return false;
        };
        if bundle_bytes.is_null() && bundle_len > 0 {
            unsafe {
                write_error(out_status, AetherStatusCode::InvalidArgument, "bundle_bytes is null")
            };
            return false;
        }
        let slice = if bundle_len == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(bundle_bytes, bundle_len) }
        };
        match r.inner.register_bundle_bytes(slice) {
            Ok(()) => {
                unsafe { write_ok(out_status) };
                true
            }
            Err(ref err) => {
                unsafe { write_resolver_error(out_status, err) };
                false
            }
        }
    }

    /// Resolves `route` from the registered bundle in `resolver` and returns serialized
    /// `LayoutResponse` bytes (with `state_delta` populated).
    ///
    /// # Safety
    /// Pointers must be valid for the call duration.
    #[no_mangle]
    pub unsafe extern "C" fn aether_host_resolver_resolve_layout(
        resolver: *const AetherHostResolver,
        route: *const c_char,
        client_cached_lfh: *const c_char,
        live_user_data_json: *const c_char,
        studies: *const AetherActiveStudy,
        studies_len: usize,
        client_bundle_id: *const c_char,
        target_bundle_id: *const c_char,
        out_status: *mut AetherStatus,
    ) -> AetherBuffer {
        let Some(r) = (unsafe { resolver.as_ref() }) else {
            unsafe {
                write_error(out_status, AetherStatusCode::FailedPrecondition, "resolver is null")
            };
            return empty_buffer();
        };
        let Some(route_str) = (unsafe { opt_cstr(route) }) else {
            unsafe { write_error(out_status, AetherStatusCode::InvalidArgument, "route is null") };
            return empty_buffer();
        };
        let cached_lfh = unsafe { opt_cstr(client_cached_lfh) };
        let live_json = unsafe { opt_cstr(live_user_data_json) }.unwrap_or("{}");
        let client_bundle = unsafe { opt_cstr(client_bundle_id) };
        let target_bundle = unsafe { opt_cstr(target_bundle_id) };
        let decoded_studies = unsafe { decode_studies(studies, studies_len) };

        match r.inner.resolve_layout_bytes(
            route_str,
            cached_lfh,
            live_json,
            &decoded_studies,
            client_bundle,
            target_bundle,
        ) {
            Ok(proto) => {
                unsafe { write_ok(out_status) };
                vec_to_buffer(proto.bytes)
            }
            Err(ref err) => {
                unsafe { write_resolver_error(out_status, err) };
                empty_buffer()
            }
        }
    }

    /// Transcodes or lowers a serialized `LayoutResponse` payload in `resolver`.
    ///
    /// # Safety
    /// Pointers must be valid for the call duration.
    #[no_mangle]
    pub unsafe extern "C" fn aether_host_resolver_transcode_layout_response(
        resolver: *const AetherHostResolver,
        route: *const c_char,
        state_proto_bytes: *const u8,
        state_proto_len: usize,
        studies: *const AetherActiveStudy,
        studies_len: usize,
        out_status: *mut AetherStatus,
    ) -> AetherBuffer {
        let Some(r) = (unsafe { resolver.as_ref() }) else {
            unsafe {
                write_error(out_status, AetherStatusCode::FailedPrecondition, "resolver is null")
            };
            return empty_buffer();
        };
        let route_str = unsafe { opt_cstr(route) }.unwrap_or("/");
        if state_proto_bytes.is_null() && state_proto_len > 0 {
            unsafe {
                write_error(
                    out_status,
                    AetherStatusCode::InvalidArgument,
                    "state_proto_bytes is null",
                )
            };
            return empty_buffer();
        }
        let slice = if state_proto_len == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(state_proto_bytes, state_proto_len) }
        };
        let decoded_studies = unsafe { decode_studies(studies, studies_len) };

        match r.inner.transcode_layout_response_bytes(route_str, slice, &decoded_studies) {
            Ok(proto) => {
                unsafe { write_ok(out_status) };
                vec_to_buffer(proto.bytes)
            }
            Err(ref err) => {
                unsafe { write_resolver_error(out_status, err) };
                empty_buffer()
            }
        }
    }
}

#[cfg(not(jni))]
pub use ffi::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_bundle(
        bundle_id: &str,
        timestamp: i64,
        layouts: HashMap<String, LayoutTemplate>,
        sub_templates: HashMap<String, LayoutTemplate>,
        stylesheets: HashMap<String, Stylesheet>,
    ) -> RepositoryBundle {
        let mut bundle = RepositoryBundle::new();
        bundle.set_bundle_id(bundle_id.to_string());
        bundle.set_version("1.0.0".to_string());
        bundle.set_compiled_at_timestamp(timestamp);

        for (k, v) in layouts {
            bundle.layouts_mut().insert(&*k, v);
        }
        for (k, v) in sub_templates {
            bundle.sub_templates_mut().insert(&*k, v);
        }
        for (k, v) in stylesheets {
            bundle.stylesheets_mut().insert(&*k, v);
        }
        bundle
    }

    fn make_test_layout(hash: &str, bytes: &[u8]) -> LayoutTemplate {
        let mut template = LayoutTemplate::new();
        template.set_lfh(hash.to_string());
        template.set_visual_tree(bytes.to_vec());
        template
    }

    #[test]
    fn test_standard_resolution_and_caching() {
        let resolver = HostResolver::new();

        let mut layouts = HashMap::new();
        layouts.insert("/feed".to_string(), make_test_layout("hash_123", b"dummy_proto_bytes"));

        let bundle = create_test_bundle("bundle_v1", 1000, layouts, HashMap::new(), HashMap::new());
        resolver.register_bundle(bundle);

        // 1. Initial resolution (no client cache) -> should return visual tree
        let resp = resolver.resolve_layout("/feed", None, "{}", &[], None, None).unwrap();
        assert_eq!(resp.lfh(), "hash_123");
        assert_eq!(resp.visual_tree(), b"dummy_proto_bytes");

        // 2. Subsequent resolution (cache hit) -> should omit visual tree
        let resp =
            resolver.resolve_layout("/feed", Some("hash_123"), "{}", &[], None, None).unwrap();
        assert_eq!(resp.lfh(), "hash_123");
        assert!(resp.visual_tree().is_empty());
    }

    #[test]
    fn test_protobuf_resolution_carries_typed_state_delta() {
        use protobuf::Serialize as _;

        // The screen already carries `title` with the same value.
        let mut screen = layout_rust_proto::UIScreen::new();
        screen
            .initial_state_mut()
            .insert("title", aether_literal_json::json_to_literal_value(&serde_json::json!("Hi")));
        let screen_bytes = screen.serialize().unwrap().to_vec();

        let resolver = HostResolver::new();
        let mut layouts = HashMap::new();
        layouts.insert("/feed".to_string(), make_test_layout("hash_feed", &screen_bytes));
        resolver.register_bundle(create_test_bundle(
            "bundle_v1",
            1000,
            layouts,
            HashMap::new(),
            HashMap::new(),
        ));

        let live = r#"{"title": "Hi", "items": [{"id": 1}], "count": 3, "diagnostics": []}"#;
        let study = ActiveStudy {
            study_id: "s1".to_string(),
            arm: "b".to_string(),
            flags: HashMap::from([("flag".to_string(), "on".to_string())]),
        };

        // The JSON dynamic_state keeps types and carries no state_delta.
        let plain = resolver
            .resolve_layout("/feed", None, live, std::slice::from_ref(&study), None, None)
            .unwrap();
        let ds: serde_json::Value = serde_json::from_slice(plain.dynamic_state()).unwrap();
        assert_eq!(ds["items"], serde_json::json!([{"id": 1}]));
        assert_eq!(ds["count"], serde_json::json!(3));
        assert_eq!(ds["sys.experiments.flag"], serde_json::json!("on"));
        assert!(!plain.has_state_delta());

        let pb = resolver
            .resolve_layout_for_protobuf("/feed", None, live, &[study], None, None)
            .unwrap();
        assert_eq!(pb.dynamic_state(), plain.dynamic_state());
        let ops: Vec<(String, serde_json::Value)> = pb
            .state_delta()
            .operations()
            .iter()
            .map(|op| {
                (
                    op.state_path().to_str().unwrap().to_string(),
                    aether_literal_json::literal_value_to_json(&op.value()),
                )
            })
            .collect();
        assert_eq!(
            ops,
            vec![
                ("_active_studies".to_string(), serde_json::json!("s1:b")),
                ("count".to_string(), serde_json::json!(3)),
                ("items".to_string(), serde_json::json!([{"id": 1}])),
                ("sys.experiments.flag".to_string(), serde_json::json!("on")),
            ]
        );
        assert!(pb.state_delta().operations().get(2).unwrap().value().has_list_value());
    }

    #[test]
    fn test_delta_bundle_generation_and_payload_stripping() {
        let resolver = HostResolver::new();

        // 1. Compile Bundle v1
        let mut l_v1 = HashMap::new();
        l_v1.insert("/feed".to_string(), make_test_layout("hash_unchanged", b"feed_bytes"));
        l_v1.insert("/profile".to_string(), make_test_layout("hash_v1", b"profile_v1_bytes"));

        let mut s_v1 = HashMap::new();
        let mut style1 = Stylesheet::new();
        style1.set_style_hash("css_hash_v1".to_string());
        style1.set_style_content("body { background: white; }".to_string());
        s_v1.insert("global_css".to_string(), style1);

        let bundle_v1 = create_test_bundle("bundle_v1", 1000, l_v1, HashMap::new(), s_v1);
        resolver.register_bundle(bundle_v1);

        // 2. Compile Bundle v2 (profile and CSS changed, feed remains identical)
        let mut l_v2 = HashMap::new();
        l_v2.insert("/feed".to_string(), make_test_layout("hash_unchanged", b"feed_bytes"));
        l_v2.insert("/profile".to_string(), make_test_layout("hash_v2", b"profile_v2_bytes"));

        let mut s_v2 = HashMap::new();
        let mut style2 = Stylesheet::new();
        style2.set_style_hash("css_hash_v2".to_string());
        style2.set_style_content("body { background: black; }".to_string());
        s_v2.insert("global_css".to_string(), style2);

        let bundle_v2 = create_test_bundle("bundle_v2", 2000, l_v2, HashMap::new(), s_v2);
        resolver.register_bundle(bundle_v2);

        // 3. Generate Delta Sync Bundle between v2 and v1
        let delta_bundle = resolver.generate_delta_bundle(Some("bundle_v1")).unwrap();

        // A. Verify full manifest mapping is retained
        assert!(delta_bundle.layouts().contains_key("/feed"));
        assert!(delta_bundle.layouts().contains_key("/profile"));
        assert!(delta_bundle.stylesheets().contains_key("global_css"));

        // B. Verify unchanged feed layout visual tree is stripped (empty bytes)
        assert_eq!(
            delta_bundle.layouts().get("/feed").unwrap().lfh().to_str().unwrap(),
            "hash_unchanged"
        );
        assert!(delta_bundle.layouts().get("/feed").unwrap().visual_tree().is_empty());

        // C. Verify changed profile layout visual tree is retained (present)
        assert_eq!(
            delta_bundle.layouts().get("/profile").unwrap().lfh().to_str().unwrap(),
            "hash_v2"
        );
        assert_eq!(
            delta_bundle.layouts().get("/profile").unwrap().visual_tree(),
            b"profile_v2_bytes"
        );
    }

    #[test]
    fn test_bytes_api_roundtrip() {
        let mut screen = layout_rust_proto::UIScreen::new();
        screen
            .initial_state_mut()
            .insert("title", aether_literal_json::json_to_literal_value(&serde_json::json!("Hi")));
        let screen_bytes = screen.serialize().unwrap().to_vec();

        let mut layouts = HashMap::new();
        layouts.insert("/feed".to_string(), make_test_layout("hash_feed", &screen_bytes));
        let bundle = create_test_bundle("bundle_v1", 1000, layouts, HashMap::new(), HashMap::new());
        let bundle_bytes = bundle.serialize().unwrap();

        let resolver = HostResolver::new();
        resolver.register_bundle_bytes(&bundle_bytes).unwrap();

        let mut study = ActiveStudy::new("study_1", "treatment");
        study.set_flag("exp_flag", "enabled");

        let resolved = resolver
            .resolve_layout_bytes(
                "/feed",
                None,
                r#"{"count": 7}"#,
                std::slice::from_ref(&study),
                None,
                None,
            )
            .unwrap();
        let parsed = LayoutResponse::parse(resolved.as_bytes()).unwrap();
        assert_eq!(parsed.lfh(), "hash_feed");
        assert_eq!(parsed.visual_tree(), screen_bytes.as_slice());
        assert!(parsed.has_state_delta());
        assert_eq!(parsed.state_delta().operations().len(), 3);

        // Also test transcoding an existing LayoutResponse with dynamic_state.
        let mut input = LayoutResponse::new();
        input.set_lfh("custom_lfh".to_string());
        input.set_visual_tree(screen_bytes);
        input.set_dynamic_state(br#"{"title": "Hi", "extra": 42}"#.to_vec());
        let input_bytes = input.serialize().unwrap();

        let transcoded =
            resolver.transcode_layout_response_bytes("/feed", &input_bytes, &[study]).unwrap();
        let transcoded_pb = LayoutResponse::parse(transcoded.as_bytes()).unwrap();
        assert_eq!(transcoded_pb.lfh(), "custom_lfh");
        assert!(transcoded_pb.has_state_delta());
    }

    #[test]
    fn test_c_abi_roundtrip() {
        use std::ffi::CString;

        let mut screen = layout_rust_proto::UIScreen::new();
        screen
            .initial_state_mut()
            .insert("title", aether_literal_json::json_to_literal_value(&serde_json::json!("Hi")));
        let screen_bytes = screen.serialize().unwrap().to_vec();

        let mut layouts = HashMap::new();
        layouts.insert("/feed".to_string(), make_test_layout("hash_feed", &screen_bytes));
        let bundle = create_test_bundle("bundle_v1", 1000, layouts, HashMap::new(), HashMap::new());
        let bundle_bytes = bundle.serialize().unwrap();

        unsafe {
            let resolver = aether_host_resolver_new();
            assert!(!resolver.is_null());

            let mut status = AetherStatus {
                code: AetherStatusCode::Ok,
                message: std::ptr::null(),
                message_len: 0,
                free_fn: None,
            };
            let ok = aether_host_resolver_register_bundle(
                resolver,
                bundle_bytes.as_ptr(),
                bundle_bytes.len(),
                &mut status,
            );
            assert!(ok);
            assert_eq!(status.code, AetherStatusCode::Ok);

            let route = CString::new("/feed").unwrap();
            let json = CString::new(r#"{"count": 9}"#).unwrap();
            let study_id = CString::new("s1").unwrap();
            let arm = CString::new("b").unwrap();
            let fk = CString::new("flag").unwrap();
            let fv = CString::new("on").unwrap();
            let flag = AetherStudyFlag { key: fk.as_ptr(), value: fv.as_ptr() };
            let study = AetherActiveStudy {
                study_id: study_id.as_ptr(),
                arm: arm.as_ptr(),
                flags: &flag,
                flags_len: 1,
            };

            let buf = aether_host_resolver_resolve_layout(
                resolver,
                route.as_ptr(),
                std::ptr::null(),
                json.as_ptr(),
                &study,
                1,
                std::ptr::null(),
                std::ptr::null(),
                &mut status,
            );
            assert_eq!(status.code, AetherStatusCode::Ok);
            assert!(!buf.data.is_null());
            let slice = std::slice::from_raw_parts(buf.data, buf.size);
            let parsed = LayoutResponse::parse(slice).unwrap();
            assert_eq!(parsed.lfh(), "hash_feed");
            assert!(parsed.has_state_delta());
            if let Some(free) = buf.free_fn {
                free(buf.context, buf.data, buf.size);
            }

            let missing_route = CString::new("/missing").unwrap();
            let missing_buf = aether_host_resolver_resolve_layout(
                resolver,
                missing_route.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null(),
                &mut status,
            );
            assert_eq!(status.code, AetherStatusCode::NotFound);
            assert!(missing_buf.data.is_null());
            if let Some(free) = status.free_fn {
                free(status.message, status.message_len);
            }

            aether_host_resolver_clear_cache(resolver);
            aether_host_resolver_free(resolver);
        }
    }
}
