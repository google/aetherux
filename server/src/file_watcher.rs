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

// Development file watcher: hot-reloads route sources (TSX, Compose, SwiftUI, Flutter, Markdown,
// A2UI), styles, and prebuilt binary bundles.

use aether_core::HostResolver;
use aether_web_ssr;
use aether_web_ssr::ProtoParse as Parse;
use aether_web_ssr::ProtoRepositoryBundle as RepositoryBundle;
#[cfg(not(all(feature = "bazel", target_os = "macos")))]
use notify::{RecursiveMode, Watcher};

#[cfg(all(feature = "bazel", target_os = "macos"))]
mod notify {
    use std::collections::{HashMap, HashSet};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::{Duration, SystemTime};

    pub mod event {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum ModifyKind {
            Data,
            #[allow(dead_code)]
            Metadata(()),
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum EventKind {
        Create,
        Modify(event::ModifyKind),
        Remove,
    }

    impl EventKind {
        pub fn is_modify(&self) -> bool {
            matches!(self, EventKind::Modify(_))
        }
        pub fn is_create(&self) -> bool {
            matches!(self, EventKind::Create)
        }
        pub fn is_remove(&self) -> bool {
            matches!(self, EventKind::Remove)
        }
    }

    #[derive(Clone, Debug)]
    pub struct Event {
        pub kind: EventKind,
        pub paths: Vec<PathBuf>,
    }

    #[derive(Clone, Copy, Debug)]
    pub enum RecursiveMode {
        Recursive,
        #[allow(dead_code)]
        NonRecursive,
    }

    pub trait Watcher {
        fn watch(
            &mut self,
            path: &Path,
            recursive_mode: RecursiveMode,
        ) -> Result<(), std::io::Error>;
    }

    pub struct PollWatcher {
        roots: Arc<Mutex<Vec<(PathBuf, RecursiveMode)>>>,
    }

    impl Watcher for PollWatcher {
        fn watch(
            &mut self,
            path: &Path,
            recursive_mode: RecursiveMode,
        ) -> Result<(), std::io::Error> {
            if let Ok(mut roots) = self.roots.lock() {
                roots.push((path.to_path_buf(), recursive_mode));
            }
            Ok(())
        }
    }

    fn walk_dir(dir: &Path, recursive: bool, out: &mut Vec<(PathBuf, SystemTime)>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                if recursive {
                    walk_dir(&path, true, out);
                }
            } else if meta.is_file() {
                if let Ok(mtime) = meta.modified() {
                    out.push((path, mtime));
                }
            }
        }
    }

    pub fn recommended_watcher(
        tx: mpsc::Sender<Result<Event, std::io::Error>>,
    ) -> Result<PollWatcher, std::io::Error> {
        let roots: Arc<Mutex<Vec<(PathBuf, RecursiveMode)>>> = Arc::new(Mutex::new(Vec::new()));
        let roots_clone = Arc::clone(&roots);
        std::thread::Builder::new().name("macos-poll-watcher".to_string()).spawn(move || {
            let mut known: HashMap<PathBuf, SystemTime> = HashMap::new();
            let mut initialized = false;
            loop {
                std::thread::sleep(Duration::from_millis(300));
                let snapshot_roots = match roots_clone.lock() {
                    Ok(g) => g.clone(),
                    Err(_) => break,
                };
                if snapshot_roots.is_empty() {
                    continue;
                }
                let mut files = Vec::new();
                for (root, mode) in &snapshot_roots {
                    walk_dir(root, matches!(mode, RecursiveMode::Recursive), &mut files);
                }
                let current: HashSet<PathBuf> = files.iter().map(|(p, _)| p.clone()).collect();
                let removed: Vec<PathBuf> =
                    known.keys().filter(|k| !current.contains(*k)).cloned().collect();
                for r in &removed {
                    known.remove(r);
                }
                let mut changed = Vec::new();
                for (path, mtime) in files {
                    match known.insert(path.clone(), mtime) {
                        None => {
                            if initialized {
                                changed.push(path);
                            }
                        }
                        Some(prev) if prev != mtime => {
                            changed.push(path);
                        }
                        _ => {}
                    }
                }
                let was_initialized = initialized;
                initialized = true;
                if was_initialized && !removed.is_empty() {
                    let ev = Event { kind: EventKind::Remove, paths: removed };
                    if tx.send(Ok(ev)).is_err() {
                        break;
                    }
                }
                if !changed.is_empty() {
                    let ev =
                        Event { kind: EventKind::Modify(event::ModifyKind::Data), paths: changed };
                    if tx.send(Ok(ev)).is_err() {
                        break;
                    }
                }
            }
        })?;
        Ok(PollWatcher { roots })
    }
}
#[cfg(all(feature = "bazel", target_os = "macos"))]
use self::notify::{RecursiveMode, Watcher};
use serde_json;
use std::fs;
use std::path::Path;

/// Queues `path` for gzip and Brotli recompression next to it (`.gz`, `.br`).
///
/// One background worker drains the queue, so a burst of changes (an eager
/// sync copies every companion asset) compresses one file at a time instead of
/// spawning a thread per file. A path already waiting is not queued twice.
pub fn async_recompress_asset_on_disk(path: std::path::PathBuf) {
    if !is_recompressible_asset(&path) {
        return;
    }
    let queue = recompress_queue();
    let mut state = queue.state.lock().unwrap_or_else(|e| e.into_inner());
    if state.pending.insert(path.clone()) {
        state.order.push_back(path);
        queue.ready.notify_one();
    }
}

fn is_dist_scripts_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    s.contains("_aether/scripts") || s.contains("_aether\\scripts")
}

fn is_host_functions_script_filename(fname: &str) -> bool {
    fname.starts_with("host_functions.") && fname.ends_with(".js")
}

fn is_host_functions_script_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    (s.contains("_aether/scripts/") || s.contains("_aether\\scripts\\"))
        && s.rsplit(['/', '\\']).next().is_some_and(is_host_functions_script_filename)
}

fn is_recompressible_asset(path: &Path) -> bool {
    let p_str = path.to_string_lossy();
    if p_str.ends_with(".br")
        || p_str.ends_with(".gz")
        || p_str.ends_with(".tmp")
        || p_str.ends_with("static_manifest.json")
    {
        return false;
    }
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    matches!(ext, "js" | "mjs" | "css" | "html" | "htm" | "json" | "svg" | "wasm")
}

#[derive(Default)]
struct RecompressState {
    order: std::collections::VecDeque<std::path::PathBuf>,
    pending: std::collections::HashSet<std::path::PathBuf>,
}

#[derive(Default)]
struct RecompressQueue {
    state: std::sync::Mutex<RecompressState>,
    ready: std::sync::Condvar,
}

fn recompress_queue() -> &'static RecompressQueue {
    static QUEUE: std::sync::OnceLock<RecompressQueue> = std::sync::OnceLock::new();
    static WORKER: std::sync::Once = std::sync::Once::new();
    let queue = QUEUE.get_or_init(RecompressQueue::default);
    WORKER.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("watcher-asset-compressor".to_string())
            .spawn(move || loop {
                let path = {
                    let mut state = queue.state.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if let Some(path) = state.order.pop_front() {
                            state.pending.remove(&path);
                            break path;
                        }
                        state = queue.ready.wait(state).unwrap_or_else(|e| e.into_inner());
                    }
                };
                // A failure in one file (including a panic inside a compression
                // library) must not stop the worker or take the server down.
                if std::panic::catch_unwind(|| recompress_asset_now(&path)).is_err() {
                    eprintln!(
                        "⚠️ [File Watcher] Recompressing {} failed; serving it uncompressed.",
                        path.display()
                    );
                }
            });
        if let Err(e) = spawned {
            eprintln!("⚠️ [File Watcher] Could not start the asset compressor: {e}");
        }
    });
    queue
}

/// Writes `path.gz` and `path.br` for `path`, then refreshes its static cache
/// entry.
fn recompress_asset_now(path: &Path) {
    let Ok(data) = std::fs::read(path) else {
        return;
    };
    if data.len() < 128 {
        return;
    }
    let p_str = path.to_string_lossy();
    // Fast dev compression: Gzip Level 6 + Brotli Quality 4 (~1ms)
    if let Ok(gz_bytes) = crate::compression::compress_gzip(&data) {
        write_atomically(Path::new(&format!("{p_str}.gz")), &gz_bytes);
    }
    if let Ok(br_bytes) = crate::compression::compress_brotli(&data) {
        write_atomically(Path::new(&format!("{p_str}.br")), &br_bytes);
    }
    crate::static_cache::reload_static_file(path, true);
}

/// Writes `bytes` to a sibling temporary file and renames it over `path`, so a
/// reader never sees a partly written file.
fn write_atomically(path: &Path, bytes: &[u8]) {
    let tmp = std::path::PathBuf::from(format!("{}.tmp", path.to_string_lossy()));
    if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Whether `target` already holds exactly the bytes of `source`.
fn same_file_contents(source: &Path, target: &Path) -> bool {
    match (fs::metadata(source), fs::metadata(target)) {
        (Ok(s), Ok(t)) if s.len() == t.len() => {
            matches!((fs::read(source), fs::read(target)), (Ok(a), Ok(b)) if a == b)
        }
        _ => false,
    }
}

/// Loads a pre-compiled binary bundle from disk and registers it in the host resolver.
fn load_and_register_bundle(path: &Path, resolver: &HostResolver) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let bundle = RepositoryBundle::parse(&bytes)
        .map_err(|e| format!("Invalid binary bundle format in {}: {:?}", path.display(), e))?;

    let bundle_id = bundle.bundle_id().to_string();
    resolver.register_bundle(bundle);
    println!("   ✅ [File Watcher] Registered binary bundle '{}' from disk.", bundle_id);
    Ok(())
}

pub fn eager_sync_src_to_dist(project_root: &Path, dist_dir: &str, src_dir_rel: &str) {
    let app_cfg = crate::config::get_cached_app_config();
    let src_clean = if src_dir_rel.is_empty() {
        if app_cfg.src.is_empty() {
            "apps/aetherux/src"
        } else {
            &app_cfg.src
        }
    } else {
        src_dir_rel
    };
    let dist_clean = if dist_dir.is_empty() {
        if app_cfg.dist.is_empty() {
            "apps/aetherux/dist"
        } else {
            &app_cfg.dist
        }
    } else {
        dist_dir
    };

    let src_dir = if Path::new(src_clean).is_absolute() {
        std::path::PathBuf::from(src_clean)
    } else {
        project_root.join(src_clean)
    };
    let dist_dir = if Path::new(dist_clean).is_absolute() {
        std::path::PathBuf::from(dist_clean)
    } else {
        project_root.join(dist_clean)
    };

    if src_dir == dist_dir || src_dir == project_root || dist_dir == project_root {
        return;
    }

    let public_src = src_dir.parent().unwrap_or(project_root).join("public");
    if public_src.exists() && public_src.is_dir() && public_src != dist_dir {
        sync_dir_recursive(&public_src, &dist_dir, false);
    }
    if src_dir.exists() && src_dir.is_dir() && src_dir != dist_dir {
        sync_dir_recursive(&src_dir, &dist_dir, true);
    }
    println!(
        "🔄 [Asset Sync] Eagerly mirroring companion assets from '{}' to '{}'...",
        src_dir.display(),
        dist_dir.display()
    );

    let aether_sdk_src = project_root.join("client/web/runtime/dist");
    let sdk_dist = dist_dir.join(crate::jit::web::get_sdk_dir_name());
    let _ = fs::create_dir_all(&sdk_dist);
    if aether_sdk_src.exists() {
        println!(
            "📦 [Asset Sync] Mirroring Aether JS micro-runtime files from '{}' to '{}'...",
            aether_sdk_src.display(),
            sdk_dist.display()
        );
        sync_dir_recursive(&aether_sdk_src, &sdk_dist, false);
    }

    let aether_styles_src = project_root.join("client/web/runtime/src");
    let styles_dist = dist_dir.join(crate::jit::web::get_styles_dir_name());
    let _ = fs::create_dir_all(&styles_dist);
    if aether_styles_src.exists() {
        if let Ok(entries) = fs::read_dir(&aether_styles_src) {
            for entry_res in entries.flatten() {
                let p = entry_res.path();
                if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("css") {
                    let dest = styles_dist.join(p.file_name().unwrap());
                    if !same_file_contents(&p, &dest) {
                        let _ = fs::copy(&p, &dest);
                        async_recompress_asset_on_disk(dest.clone());
                    }
                }
            }
        }
    }

    crate::jit::web::reload_native_views_cache();
}

fn sync_dir_recursive(src: &Path, dist: &Path, skip_host_functions: bool) {
    if let Ok(entries) = fs::read_dir(src) {
        for entry_res in entries {
            if let Ok(entry) = entry_res {
                let path = entry.path();
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                let _in_native_views = path.to_string_lossy().contains("native_views");
                if path.is_dir() {
                    if skip_host_functions && name_str == "host_functions" {
                        continue;
                    }
                    let target_sub =
                        if name_str == "public" { dist.to_path_buf() } else { dist.join(&name) };
                    let _ = fs::create_dir_all(&target_sub);
                    sync_dir_recursive(&path, &target_sub, false);
                } else if path.is_file() {
                    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
                    let is_layout_template = ext == "tsx"
                        || ext == "jsx"
                        || ext == "kt"
                        || ext == "kts"
                        || ext == "swift"
                        || ext == "dart"
                        || ext == "md";
                    let is_layout_template = is_layout_template || crate::jit::is_a2ui_path(&path);
                    if is_layout_template && !path.to_string_lossy().contains("/public/") {
                        continue;
                    }
                    if ext == "html" || ext == "htm" {
                        if path.with_extension("tsx").exists()
                            || path.with_extension("jsx").exists()
                            || path.with_extension("kt").exists()
                            || path.with_extension("kts").exists()
                            || path.with_extension("swift").exists()
                            || path.with_extension("dart").exists()
                            || path.with_extension("md").exists()
                        {
                            continue;
                        }
                    }
                    if matches!(
                        ext,
                        "js" | "mjs"
                            | "css"
                            | "json"
                            | "html"
                            | "htm"
                            | "png"
                            | "jpg"
                            | "jpeg"
                            | "webp"
                            | "gif"
                            | "svg"
                            | "ico"
                            | "wasm"
                    ) {
                        let target_file = dist.join(&name);
                        // Every source change runs this sync; copying and
                        // recompressing assets that didn't change is wasted
                        // work.
                        if same_file_contents(&path, &target_file) {
                            continue;
                        }
                        if let Some(parent) = target_file.parent() {
                            let _ = fs::create_dir_all(parent);
                        }
                        let _ = fs::remove_file(&target_file);
                        let _ = fs::copy(&path, &target_file);
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            let _ = fs::set_permissions(
                                &target_file,
                                fs::Permissions::from_mode(0o644),
                            );
                        }
                        async_recompress_asset_on_disk(target_file.clone());
                    }
                }
            }
        }
    }
    // Clean up orphaned mock/state json files in dist that no longer exist in src
    if let Ok(dist_entries) = fs::read_dir(dist) {
        for entry in dist_entries.flatten() {
            let d_path = entry.path();
            if d_path.is_file() {
                let fname = entry.file_name().to_string_lossy().to_string();
                if fname.ends_with(".mock.json") {
                    let s_path = src.join(&fname);
                    if !s_path.exists() {
                        let _ = fs::remove_file(&d_path);
                    }
                }
            }
        }
    }
}

pub fn spawn_file_watcher(
    src_dir: std::path::PathBuf,
    project_root: std::path::PathBuf,
    dist_dir: String,
    src_dir_rel: String,
    runtime_cache: std::sync::Arc<std::sync::RwLock<Option<crate::state::RuntimeCacheEntry>>>,
    hot_reload_tx: Option<tokio::sync::broadcast::Sender<String>>,
    change_version: std::sync::Arc<std::sync::atomic::AtomicU64>,
    recent_changes: std::sync::Arc<std::sync::RwLock<Vec<crate::state::WorkspaceChangeRecord>>>,
    file_cache: std::sync::Arc<
        std::sync::RwLock<
            std::collections::HashMap<std::path::PathBuf, crate::state::FileCacheEntry>,
        >,
    >,
    atomic_registry: std::sync::Arc<std::sync::RwLock<aether_web_ssr::FrozenAtomicRegistry>>,
    resolver: std::sync::Arc<HostResolver>,
    mode: String,
) {
    let dist_path = if std::path::Path::new(&dist_dir).is_absolute() {
        std::path::PathBuf::from(&dist_dir)
    } else {
        project_root.join(&dist_dir)
    };
    let dist_styles_dir = dist_path.join("_aether/styles");
    let dist_scripts_dir = dist_path.join("_aether/scripts");
    let dist_bundles_dir = dist_path.join("_aether/bundles");
    let dist_icons_dir = dist_path.join("_aether/icons");
    let comp_mode = if mode == "development" {
        aether_web_ssr::CompilationMode::Development
    } else {
        aether_web_ssr::CompilationMode::Production
    };
    std::thread::spawn(move || {
        let (tx, rx) = std::sync::mpsc::channel();
        if let Ok(mut watcher) = notify::recommended_watcher(tx) {
            let _ = watcher.watch(&src_dir, RecursiveMode::Recursive);
            for d in [&dist_styles_dir, &dist_scripts_dir, &dist_bundles_dir, &dist_icons_dir] {
                if !d.exists() {
                    let _ = std::fs::create_dir_all(d);
                }
                if d.exists() {
                    println!("👀 [File Watcher] Watching dist directory '{}'...", d.display());
                    let _ = watcher.watch(d, RecursiveMode::Recursive);
                }
            }
            let mut last_event_times: std::collections::HashMap<
                std::path::PathBuf,
                std::time::Instant,
            > = std::collections::HashMap::new();
            let mut file_content_hashes: std::collections::HashMap<std::path::PathBuf, u64> =
                std::collections::HashMap::new();

            for res in rx {
                if let Ok(event) = res {
                    if event.kind.is_modify() || event.kind.is_create() {
                        let now_inst = std::time::Instant::now();
                        let has_fresh_path =
                            event.paths.iter().any(|p| match last_event_times.get(p) {
                                Some(prev) => {
                                    now_inst.duration_since(*prev)
                                        >= std::time::Duration::from_millis(150)
                                }
                                None => true,
                            });
                        if !has_fresh_path {
                            continue;
                        }
                        for p in &event.paths {
                            last_event_times.insert(p.clone(), now_inst);
                        }
                        if last_event_times.len() > 200 {
                            last_event_times.retain(|_, time| {
                                now_inst.duration_since(*time) < std::time::Duration::from_secs(10)
                            });
                        }

                        // Byte-level content hash check: verify that actual file contents changed
                        let mut has_real_content_change = false;
                        for p in &event.paths {
                            if p.is_file() {
                                if let Ok(bytes) = std::fs::read(p) {
                                    let hash = aether_common::fnv1a_64(&bytes);
                                    match file_content_hashes.get(p) {
                                        Some(&prev_hash) if prev_hash == hash => {}
                                        _ => {
                                            file_content_hashes.insert(p.clone(), hash);
                                            has_real_content_change = true;
                                        }
                                    }
                                } else {
                                    has_real_content_change = true;
                                }
                            } else {
                                has_real_content_change = true;
                            }
                        }

                        if !has_real_content_change {
                            continue;
                        }

                        let now_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_millis() as u64;

                        let mut is_dist_aether_event = false;
                        for p in &event.paths {
                            let s = p.to_string_lossy();
                            if is_dist_scripts_path(p) {
                                is_dist_aether_event = true;
                                if p.is_file() {
                                    async_recompress_asset_on_disk(p.clone());
                                    crate::static_cache::reload_static_file(
                                        p,
                                        comp_mode == aether_web_ssr::CompilationMode::Development,
                                    );
                                } else {
                                    crate::static_cache::invalidate_static_file(p);
                                }
                                if let Ok(mut fc) = file_cache.write() {
                                    fc.remove(p);
                                }
                                let fname = p.file_name().unwrap_or_default().to_string_lossy();
                                let is_runtime = (fname.starts_with("aether.")
                                    && fname.ends_with(".js"))
                                    || fname == aether_runtime_plan::build::RUNTIME_MANIFEST;
                                let is_host_fn = is_host_functions_script_filename(&fname);
                                if is_runtime || is_host_fn {
                                    // A rebuilt runtime or host functions script updates head hashes.
                                    crate::jit::web::reload_web_head_config_cache();
                                }
                                if is_runtime {
                                    if let Ok(mut guard) = runtime_cache.write() {
                                        if guard.is_some() {
                                            *guard = None;
                                            println!("⚡ [File Watcher] Invalidated in-memory client runtime for modified script: {}", p.display());
                                        }
                                    }
                                }
                                if let Some(ref tx_chan) = hot_reload_tx {
                                    let rel_p = p.strip_prefix(&dist_path).unwrap_or(p);
                                    let payload = serde_json::json!({
                                        "event": "layout_update",
                                        "reload": true,
                                        "path": rel_p.to_string_lossy().replace('\\', "/"),
                                        "reason": "script_updated",
                                        "timestamp": now_ms as i64,
                                    });
                                    let _ = tx_chan.send(payload.to_string());
                                }
                            } else if s.contains("_aether/styles") || s.contains("_aether\\styles")
                            {
                                is_dist_aether_event = true;
                                if p.is_file() {
                                    async_recompress_asset_on_disk(p.clone());
                                    crate::static_cache::reload_static_file(
                                        p,
                                        comp_mode == aether_web_ssr::CompilationMode::Development,
                                    );
                                } else {
                                    crate::static_cache::invalidate_static_file(p);
                                }
                                if let Ok(mut fc) = file_cache.write() {
                                    fc.remove(p);
                                }
                                let fname = p.file_name().unwrap_or_default().to_string_lossy();
                                if fname.starts_with("aether.") && fname.ends_with(".css") {
                                    crate::jit::engine::invalidate_and_reload_styles_cache(
                                        &project_root,
                                        &dist_dir,
                                    );
                                } else if fname == "aether.atomic.latest.pb"
                                    || fname.ends_with(".pb")
                                {
                                    reload_atomic_registry(
                                        &project_root,
                                        &dist_dir,
                                        &src_dir_rel,
                                        &atomic_registry,
                                        comp_mode,
                                    );
                                }
                                crate::jit::clear_screen_cache();
                                if let Some(ref tx_chan) = hot_reload_tx {
                                    let rel_p = p.strip_prefix(&dist_path).unwrap_or(p);
                                    let payload = serde_json::json!({
                                        "event": "layout_update",
                                        "reload": true,
                                        "path": rel_p.to_string_lossy().replace('\\', "/"),
                                        "reason": "style_updated",
                                        "timestamp": now_ms as i64,
                                    });
                                    let _ = tx_chan.send(payload.to_string());
                                }
                            } else if s.contains("_aether/bundles")
                                || s.contains("_aether\\bundles")
                            {
                                is_dist_aether_event = true;
                                if p.is_file() {
                                    async_recompress_asset_on_disk(p.clone());
                                    crate::static_cache::reload_static_file(
                                        p,
                                        comp_mode == aether_web_ssr::CompilationMode::Development,
                                    );
                                } else {
                                    crate::static_cache::invalidate_static_file(p);
                                }
                                if let Ok(mut fc) = file_cache.write() {
                                    fc.remove(p);
                                }
                                if p.extension().map_or(false, |ext| ext == "pb") {
                                    let _ = load_and_register_bundle(p, &resolver);
                                }
                                crate::jit::clear_screen_cache();
                                if let Some(ref tx_chan) = hot_reload_tx {
                                    let rel_p = p.strip_prefix(&dist_path).unwrap_or(p);
                                    let payload = serde_json::json!({
                                        "event": "layout_update",
                                        "reload": true,
                                        "path": rel_p.to_string_lossy().replace('\\', "/"),
                                        "reason": "bundle_updated",
                                        "timestamp": now_ms as i64,
                                    });
                                    let _ = tx_chan.send(payload.to_string());
                                }
                            } else if s.contains("_aether/icons") || s.contains("_aether\\icons") {
                                is_dist_aether_event = true;
                                if p.is_file() {
                                    async_recompress_asset_on_disk(p.clone());
                                    crate::static_cache::reload_static_file(
                                        p,
                                        comp_mode == aether_web_ssr::CompilationMode::Development,
                                    );
                                } else {
                                    crate::static_cache::invalidate_static_file(p);
                                }
                                if let Ok(mut fc) = file_cache.write() {
                                    fc.remove(p);
                                }
                                let fname = p.file_name().unwrap_or_default().to_string_lossy();
                                if fname.ends_with(".pb") {
                                    reload_atomic_registry(
                                        &project_root,
                                        &dist_dir,
                                        &src_dir_rel,
                                        &atomic_registry,
                                        comp_mode,
                                    );
                                }
                                crate::jit::clear_screen_cache();
                                if let Some(ref tx_chan) = hot_reload_tx {
                                    let rel_p = p.strip_prefix(&dist_path).unwrap_or(p);
                                    let payload = serde_json::json!({
                                        "event": "layout_update",
                                        "reload": true,
                                        "path": rel_p.to_string_lossy().replace('\\', "/"),
                                        "reason": "icons_updated",
                                        "timestamp": now_ms as i64,
                                    });
                                    let _ = tx_chan.send(payload.to_string());
                                }
                            }
                        }

                        if is_dist_aether_event {
                            continue;
                        }

                        let is_script_change = event.paths.iter().any(|p| {
                            let s = p.to_string_lossy();
                            s.contains("_aether_scripts")
                                || s.ends_with("aether.js")
                                || s.ends_with("aether-custom.js")
                        });
                        if is_script_change {
                            if let Ok(mut guard) = runtime_cache.write() {
                                if guard.is_some() {
                                    *guard = None;
                                    println!("⚡ [File Watcher] Invalidated in-memory aether.js runtime cache.");
                                }
                            }
                        }
                        if event.paths.iter().any(|p| {
                            let s = p.to_string_lossy();
                            s.contains("_aether_scripts")
                                || s.contains("/dist/")
                                || s.contains("\\dist\\")
                        }) {
                            continue;
                        }
                        if let notify::EventKind::Modify(notify::event::ModifyKind::Metadata(_)) =
                            event.kind
                        {
                            continue;
                        }
                        eprintln!("[FILE_WATCHER_DEBUG] Event paths: {:?}", event.paths);
                        eager_sync_src_to_dist(&project_root, &dist_dir, &src_dir_rel);
                        if let Ok(mut guard) = runtime_cache.write() {
                            if guard.is_some() {
                                *guard = None;
                                println!("⚡ [File Watcher] Invalidated in-memory aether.js runtime cache.");
                            }
                        }

                        let is_style_or_token_change = event.paths.iter().any(|p| {
                            let s = p.to_string_lossy();
                            s.ends_with("tokens.json")
                                || s.ends_with(".css")
                                || s.contains("aether.atomic")
                                || s.contains("/styles/")
                        });
                        if is_style_or_token_change {
                            reload_atomic_registry(
                                &project_root,
                                &dist_dir,
                                &src_dir_rel,
                                &atomic_registry,
                                comp_mode,
                            );
                            crate::jit::clear_screen_cache();
                            crate::jit::engine::invalidate_and_reload_styles_cache(
                                &project_root,
                                &dist_dir,
                            );
                        }

                        // Refresh in-memory caches based on modified paths
                        for p in &event.paths {
                            let p_str = p.to_string_lossy();
                            if p_str.ends_with(".tsx")
                                || p_str.ends_with(".ts")
                                || p_str.ends_with(".jsx")
                                || p_str.ends_with(".js")
                                || p_str.ends_with(".mjs")
                                || p_str.ends_with(".kt")
                                || p_str.ends_with(".kts")
                                || p_str.ends_with(".swift")
                                || p_str.ends_with(".dart")
                                || p_str.ends_with(".css")
                                || p_str.ends_with(".json")
                                || p_str.ends_with(".a2ui.jsonl")
                                || p_str.ends_with(".md")
                                || p_str.ends_with(".html")
                            {
                                if p.is_file() {
                                    if let Ok(content) = std::fs::read_to_string(p) {
                                        let mtime = p
                                            .metadata()
                                            .and_then(|m| m.modified())
                                            .unwrap_or(std::time::SystemTime::now());
                                        if let Ok(mut fc) = file_cache.write() {
                                            fc.insert(
                                                p.clone(),
                                                crate::state::FileCacheEntry {
                                                    content,
                                                    modified: mtime,
                                                },
                                            );
                                        }
                                    }
                                } else if let Ok(mut fc) = file_cache.write() {
                                    fc.remove(p);
                                }
                                crate::jit::invalidate_layout_cache_for_path(
                                    p,
                                    &project_root,
                                    &src_dir_rel,
                                );
                            }
                            if p_str.contains("client_versions")
                                || p_str.ends_with("aether.lock.json")
                            {
                                crate::jit::web::reload_client_versions_cache();
                            }
                            if p_str.contains("bundles")
                                || p_str.contains("bundle.web")
                                || p_str.contains("bundle_web")
                                || p_str.contains("latest_web")
                            {
                                crate::jit::engine::reload_offline_bundle_cache();
                            }
                            if p_str.contains("native_views") {
                                crate::jit::native_views::reload_native_views_cache();
                                if p_str.ends_with("native_views.json") {
                                    crate::jit::web::reload_web_head_config_cache();
                                }
                            }
                            if p_str.ends_with(".mock.json") {
                                crate::dynamic_state::preload_mock_data(
                                    &project_root,
                                    &src_dir_rel,
                                );
                            }
                            if p_str.contains("manifest.json")
                                || p_str.ends_with(".md")
                                || p_str.contains("aether_app_config.json")
                            {
                                crate::jit::invalidate_docs_manifest_cache();
                            }
                            if p_str.contains("aether_app_config.json") {
                                let _ = crate::config::init_app_config();
                            }
                            let ext_str = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                            if matches!(ext_str, "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg") {
                                if p.is_file() {
                                    let _ = aether_web_ssr::get_or_probe_image_metadata(p);
                                } else {
                                    aether_web_ssr::remove_cached_image_metadata(
                                        p,
                                        Some(&project_root),
                                    );
                                }
                                let manifest_path =
                                    project_root.join(&dist_dir).join("image_metadata.json");
                                let _ =
                                    aether_web_ssr::save_image_metadata_manifest(&manifest_path);
                                crate::jit::clear_screen_cache();
                            }
                            if p_str.ends_with("image_metadata.json") {
                                let _ = aether_web_ssr::load_image_metadata_manifest_with_root(
                                    p,
                                    Some(&project_root),
                                );
                                crate::jit::clear_screen_cache();
                            }
                        }

                        let app_cfg = crate::config::get_cached_app_config();
                        for path in &event.paths {
                            let rel = path.strip_prefix(&project_root).unwrap_or(path);
                            let rel_src = path.strip_prefix(&src_dir).unwrap_or(rel);
                            let rel_src_str = rel_src.to_string_lossy().replace('\\', "/");
                            let canonical_route = if rel_src_str.ends_with(".md") {
                                aether_common::route::resolve_mount_route(
                                    &rel_src_str,
                                    &app_cfg.markdown_mounts,
                                )
                            } else {
                                let clean_stem = rel_src_str
                                    .strip_suffix(".a2ui.jsonl")
                                    .or_else(|| rel_src_str.strip_suffix(".a2ui.json"))
                                    .or_else(|| rel_src_str.strip_suffix(".tsx"))
                                    .or_else(|| rel_src_str.strip_suffix(".ts"))
                                    .or_else(|| rel_src_str.strip_suffix(".jsx"))
                                    .or_else(|| rel_src_str.strip_suffix(".js"))
                                    .or_else(|| rel_src_str.strip_suffix(".mjs"))
                                    .or_else(|| rel_src_str.strip_suffix(".kt"))
                                    .or_else(|| rel_src_str.strip_suffix(".kts"))
                                    .or_else(|| rel_src_str.strip_suffix(".swift"))
                                    .or_else(|| rel_src_str.strip_suffix(".dart"))
                                    .or_else(|| rel_src_str.strip_suffix(".html"))
                                    .or_else(|| rel_src_str.strip_suffix(".json"))
                                    .unwrap_or(&rel_src_str);
                                let trimmed = clean_stem.trim_start_matches('/');
                                if trimmed.is_empty() {
                                    "/".to_string()
                                } else {
                                    format!("/{}", trimmed)
                                }
                            };

                            let now_ms = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_millis() as u64;

                            let new_version = change_version
                                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                                + 1;
                            let change_rec = crate::state::WorkspaceChangeRecord {
                                version: new_version,
                                path: rel.to_string_lossy().replace('\\', "/"),
                                rel_src_path: rel_src_str.clone(),
                                route: canonical_route.clone(),
                                timestamp: now_ms,
                            };

                            if let Ok(mut changes_guard) = recent_changes.write() {
                                changes_guard.push(change_rec);
                                if changes_guard.len() > 50 {
                                    changes_guard.remove(0);
                                }
                            }

                            if let Some(ref tx_chan) = hot_reload_tx {
                                let payload = serde_json::json!({
                                    "event": "file_changed",
                                    "version": new_version,
                                    "path": rel.to_string_lossy().replace('\\', "/"),
                                    "rel_src_path": rel_src_str,
                                    "route": canonical_route,
                                    "timestamp": now_ms as i64
                                });
                                let _ = tx_chan.send(payload.to_string());
                            }
                        }
                    } else if event.kind.is_remove() {
                        for p in &event.paths {
                            if is_host_functions_script_path(p) {
                                crate::static_cache::invalidate_static_file(p);
                                if let Ok(mut fc) = file_cache.write() {
                                    fc.remove(p);
                                }
                                file_content_hashes.remove(p);
                                crate::jit::web::reload_web_head_config_cache();
                            }
                        }
                    }
                }
            }
        }
    });
}

pub fn reload_atomic_registry(
    project_root: &Path,
    dist_dir: &str,
    _src_dir: &str,
    atomic_registry: &std::sync::RwLock<aether_web_ssr::FrozenAtomicRegistry>,
    comp_mode: aether_web_ssr::CompilationMode,
) {
    let dist_styles_dir = project_root.join(dist_dir).join("_aether/styles");
    let atomic_latest_pb = dist_styles_dir.join("aether.atomic.latest.pb");

    let new_reg = if atomic_latest_pb.exists() {
        if let Ok(bytes) = std::fs::read(&atomic_latest_pb) {
            if let Ok(sheet) = layout_rust_proto::StyleSheet::parse(&bytes) {
                Some(aether_web_ssr::FrozenAtomicRegistry::from_stylesheet(&sheet, comp_mode))
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    // The app rules can change without any atomic registry being written.
    let new_reg = new_reg.or_else(|| Some(aether_web_ssr::FrozenAtomicRegistry::new(comp_mode)));
    if let Some(frozen) = new_reg {
        // The app rules web SSR resolves into atomic classes.
        let frozen = frozen.with_web_styles_from_dir(&dist_styles_dir);
        if let Ok(mut guard) = atomic_registry.write() {
            *guard = frozen;
            println!("⚡ [File Watcher] Reloaded atomic style registry and invalidated caches in memory.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_async_recompress_asset_on_disk() {
        let temp_dir =
            std::env::temp_dir().join(format!("aether_watcher_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);
        let test_file = temp_dir.join("test_script.js");
        let content = b"console.log('Hello Aether Recompression! Repeating content to be compressible: abcdefghijklmnopqrstuvwxyz0123456789');\n".repeat(10);
        std::fs::write(&test_file, &content).expect("Failed to write test file");

        let gz_file = temp_dir.join("test_script.js.gz");
        let br_file = temp_dir.join("test_script.js.br");
        let _ = std::fs::remove_file(&gz_file);
        let _ = std::fs::remove_file(&br_file);

        async_recompress_asset_on_disk(test_file.clone());

        // Wait up to 1 second for background thread to complete
        let start = std::time::Instant::now();
        while (!gz_file.exists() || !br_file.exists()) && start.elapsed().as_millis() < 1000 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert!(
            gz_file.exists(),
            "Expected test_script.js.gz to be created by async_recompress_asset_on_disk"
        );
        assert!(
            br_file.exists(),
            "Expected test_script.js.br to be created by async_recompress_asset_on_disk"
        );

        let entry = crate::static_cache::get_cached_static_file(&test_file, true);
        assert!(entry.is_some());
        let entry = entry.unwrap();
        assert!(entry.gz_bytes.is_some());
        assert!(entry.br_bytes.is_some());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn recompression_queues_a_path_once_and_skips_other_files() {
        let temp_dir =
            std::env::temp_dir().join(format!("aether_watcher_queue_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);
        let script = temp_dir.join("burst.js");
        std::fs::write(&script, b"let burst = 'compressible content';\n".repeat(20)).unwrap();
        assert!(is_recompressible_asset(&script));
        assert!(!is_recompressible_asset(&temp_dir.join("burst.js.gz")));
        assert!(!is_recompressible_asset(&temp_dir.join("burst.js.br.tmp")));
        assert!(!is_recompressible_asset(&temp_dir.join("notes.md")));

        // A burst of events for one file compresses it, without a thread each.
        for _ in 0..50 {
            async_recompress_asset_on_disk(script.clone());
        }
        let gz = temp_dir.join("burst.js.gz");
        let br = temp_dir.join("burst.js.br");
        let start = std::time::Instant::now();
        while (!gz.exists() || !br.exists()) && start.elapsed().as_secs() < 5 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(gz.exists() && br.exists());
        assert!(!temp_dir.join("burst.js.gz.tmp").exists());
        assert!(!temp_dir.join("burst.js.br.tmp").exists());
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn same_file_contents_compares_bytes() {
        let temp_dir =
            std::env::temp_dir().join(format!("aether_watcher_same_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);
        let a = temp_dir.join("a.json");
        let b = temp_dir.join("b.json");
        std::fs::write(&a, b"{\"x\":1}").unwrap();
        assert!(!same_file_contents(&a, &b), "a missing target differs");
        std::fs::write(&b, b"{\"x\":1}").unwrap();
        assert!(same_file_contents(&a, &b));
        std::fs::write(&b, b"{\"x\":2}").unwrap();
        assert!(!same_file_contents(&a, &b), "same length, different bytes");
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn sync_dir_recursive_skips_top_level_host_functions() {
        let temp_dir =
            std::env::temp_dir().join(format!("aether_watcher_host_fn_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        let src = temp_dir.join("src");
        let dist = temp_dir.join("dist");
        std::fs::create_dir_all(src.join("host_functions/web")).unwrap();
        std::fs::create_dir_all(src.join("assets")).unwrap();
        std::fs::write(src.join("host_functions/web/helper.mjs"), "export const x = 1;").unwrap();
        std::fs::write(src.join("assets/public.js"), "console.log('ok');").unwrap();

        sync_dir_recursive(&src, &dist, true);
        assert!(!dist.join("host_functions").exists());
        assert!(dist.join("assets/public.js").is_file());
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn recognizes_dist_host_functions_script_paths() {
        assert!(is_host_functions_script_path(Path::new(
            "/app/dist/_aether/scripts/host_functions.abc123.js"
        )));
        assert!(is_host_functions_script_path(Path::new(
            "dist\\_aether\\scripts\\host_functions.deadbeef.js"
        )));
        assert!(!is_host_functions_script_path(Path::new(
            "/app/dist/_aether/scripts/host_functions.abc123.js.gz"
        )));
        assert!(!is_host_functions_script_path(Path::new("/app/dist/host_functions.abc123.js")));
        assert!(!is_host_functions_script_path(Path::new(
            "/app/dist/_aether/scripts/aether.abc123.js"
        )));
    }
}
