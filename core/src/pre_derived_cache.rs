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

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};

use crate::constants::DEFAULT_PRE_DERIVED_CACHE_MAX_BYTES;

#[derive(Debug, Clone, Default)]
pub struct PreDerivedViewportState {
    pub title: String,
    pub script_module: String,
    pub active_theme: HashMap<String, String>,
    pub resources: HashMap<String, crate::ResourceSpec>,
    pub derived_bindings: Vec<crate::DerivedBindingSpec>,
    pub node_template_styles: HashMap<String, crate::NodeTemplateStyle>,
    pub reactive_ast_bindings: HashMap<String, Vec<crate::ReactiveBinding>>,
    pub reactive_repeater_bindings: HashMap<String, Vec<crate::RepeaterBinding>>,
    pub node_reactive_keys: HashMap<String, Vec<String>>,
    pub node_repeater_keys: HashMap<String, Vec<String>>,
    pub last_evaluated_values: HashMap<String, HashMap<String, String>>,
    pub state_store: Option<std::sync::Weak<crate::StateStore>>,
    pub layout_cache: Option<std::sync::Weak<crate::LayoutCache>>,
}

impl PreDerivedViewportState {
    #[inline]
    pub fn estimated_bytes(&self) -> usize {
        let theme_bytes: usize = self.active_theme.iter().map(|(k, v)| k.len() + v.len()).sum();
        let resource_bytes: usize = self
            .resources
            .iter()
            .map(|(k, r)| {
                k.len()
                    + r.id.len()
                    + r.fetch_url.len()
                    + r.loading_key.len()
                    + r.error_key.len()
                    + r.append_key.len()
                    + r.cursor_key.len()
                    + r.tags.iter().map(|t| t.len()).sum::<usize>()
                    + std::mem::size_of::<crate::ResourceSpec>()
            })
            .sum();
        let style_bytes: usize = self
            .node_template_styles
            .iter()
            .map(|(k, s)| {
                k.len()
                    + s.static_classes.iter().map(|c| c.len()).sum::<usize>()
                    + std::mem::size_of::<crate::NodeTemplateStyle>()
            })
            .sum();
        let ast_binding_bytes: usize = self
            .reactive_ast_bindings
            .iter()
            .map(|(k, v)| {
                k.len()
                    + v.iter()
                        .map(|b| {
                            b.node_id.len()
                                + b.attribute_name.len()
                                + std::mem::size_of::<crate::ReactiveBinding>()
                        })
                        .sum::<usize>()
            })
            .sum();
        let repeater_binding_bytes: usize = self
            .reactive_repeater_bindings
            .iter()
            .map(|(k, v)| {
                k.len()
                    + v.iter()
                        .map(|b| {
                            b.node_id.len()
                                + b.items_state_key.len()
                                + b.item_variable_name.len()
                                + b.index_variable_name.len()
                                + b.instance_id_prefix.len()
                                + std::mem::size_of::<crate::RepeaterBinding>()
                        })
                        .sum::<usize>()
            })
            .sum();
        let evaluated_val_bytes: usize = self
            .last_evaluated_values
            .iter()
            .map(|(k, m)| k.len() + m.iter().map(|(ak, av)| ak.len() + av.len()).sum::<usize>())
            .sum();
        let derived_binding_bytes: usize = self
            .derived_bindings
            .iter()
            .map(|b| b.key.len() + std::mem::size_of::<crate::DerivedBindingSpec>())
            .sum();
        self.title.len()
            + self.script_module.len()
            + theme_bytes
            + resource_bytes
            + derived_binding_bytes
            + style_bytes
            + ast_binding_bytes
            + repeater_binding_bytes
            + evaluated_val_bytes
    }
}

#[derive(Debug, Clone)]
pub struct PreDerivedLayout {
    pub path: String,
    pub root_node_id: String,
    pub tree: Arc<crate::upb_node_tree::UpbNodeTree>,
    pub derived_timestamp: u64,
    pub viewport_state: Arc<PreDerivedViewportState>,
}

impl PreDerivedLayout {
    #[inline]
    pub fn estimated_bytes(&self) -> usize {
        self.path.len()
            + self.root_node_id.len()
            + self.tree.estimated_bytes()
            + self.viewport_state.estimated_bytes()
    }
}

/// A cached layout together with the byte figure the cache published for it.
///
/// The figure is recorded at insertion rather than recomputed at removal, so
/// the decrement is guaranteed to cancel the increment exactly. Recomputing
/// makes the budget's correctness depend on `estimated_bytes()` returning the
/// same answer later as it did at insert -- a property of that whole formula
/// and every field it reads, established in another module, rather than
/// anything this file can check. `UpbNodeTree::accounted_bytes` records its own
/// gauge contribution for exactly this reason.
///
/// # Why recomputing happens to work today, and why we don't rely on it
///
/// A recomputed figure currently equals the recorded one, because a cached tree
/// cannot change size. That rests on four separate properties, none of which
/// this module owns or can enforce:
///
/// 1. `PreDerivedLayout.tree` is an `Arc` that the cache co-owns, so a live entry always has more
///    than one strong reference.
/// 2. `UpbNodeTree::attach_sub_layout`, the only method that reshapes a tree, takes `&mut self`.
/// 3. `UpbNodeTree` is not `Clone`, so `Arc::make_mut` does not apply and `Arc::get_mut` can never
///    succeed on a co-owned entry -- together with (1) and (2), no caller can obtain the `&mut`
///    that (2) requires.
/// 4. `UpbNodeTree` has no interior mutability (no `Cell`, `RefCell`, `Mutex` or atomics), and this
///    cache exposes only `get()`, which returns a clone; there is no `get_mut`.
///
/// Each is a property of another type, and any of them can be undone by a
/// change that looks harmless where it is made. Deriving `Clone` on
/// `UpbNodeTree` is the obvious one: it retires (3), `Arc::make_mut` becomes
/// available, and a recompute-at-removal cache would start silently
/// mis-accounting from that commit onward, with no test failing.
///
/// Recording the published figure is what makes the budget robust to all four
/// changing. It is deliberately defence in depth -- the defect it forecloses is
/// latent, not live -- and it is cheap: one `usize` per entry, in exchange for
/// an invariant this file can verify on its own.
///
/// Note that no test can distinguish this from the recomputing version while
/// the four properties hold, because the two produce identical figures. If you
/// are here because one of them no longer holds, that is the moment a
/// regression test becomes possible, and worth adding.
struct CacheEntry {
    layout: PreDerivedLayout,
    /// What `current_bytes` was incremented by when this entry was inserted.
    accounted_bytes: usize,
}

/// Subtracts `amount` from `counter`, clamping at zero.
///
/// `current_bytes` is a budget, not a statistic. A plain `fetch_sub` past zero
/// wraps a `usize` to near `usize::MAX`, which reads as roughly sixteen
/// exabytes of free headroom and so switches byte-budget eviction off for the
/// rest of the process -- turning a small accounting drift into unbounded
/// memory growth on exactly the mobile clients the 2 MiB default exists to
/// protect. Clamping keeps a drifted counter merely wrong instead of
/// catastrophic. `upb_node_tree::apply_gauge_delta` saturates for the same
/// reason.
fn sub_saturating(counter: &AtomicUsize, amount: usize) {
    let _ = counter
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |live| Some(live.saturating_sub(amount)));
}

pub struct PreDerivedLayoutCache {
    cache: RwLock<HashMap<String, CacheEntry>>,
    max_size: usize,
    max_bytes: usize,
    current_bytes: AtomicUsize,
    eviction_count: AtomicU64,
}

impl PreDerivedLayoutCache {
    pub fn new(max_size: usize) -> Self {
        Self::new_with_byte_limit(max_size, DEFAULT_PRE_DERIVED_CACHE_MAX_BYTES)
    }

    pub fn new_with_byte_limit(max_size: usize, max_bytes: usize) -> Self {
        Self {
            cache: RwLock::new(HashMap::new()),
            max_size,
            max_bytes,
            current_bytes: AtomicUsize::new(0),
            eviction_count: AtomicU64::new(0),
        }
    }

    pub fn current_bytes(&self) -> usize {
        self.current_bytes.load(Ordering::Relaxed)
    }

    pub fn entry_count(&self) -> usize {
        self.cache.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn eviction_count(&self) -> u64 {
        self.eviction_count.load(Ordering::Relaxed)
    }

    pub fn insert(&self, path: String, layout: PreDerivedLayout) {
        let mut map = self.cache.write().unwrap_or_else(|e| e.into_inner());
        let incoming_bytes = layout.estimated_bytes();

        if let Some(prev) = map.remove(&path) {
            sub_saturating(&self.current_bytes, prev.accounted_bytes);
        }

        // Byte-budget + entry-count LRU eviction
        while !map.is_empty()
            && (map.len() >= self.max_size
                || self.current_bytes.load(Ordering::Relaxed) + incoming_bytes > self.max_bytes)
        {
            let oldest_key = map
                .iter()
                .min_by_key(|(_, entry)| entry.layout.derived_timestamp)
                .map(|(k, _)| k.clone());
            if let Some(key) = oldest_key {
                if let Some(evicted) = map.remove(&key) {
                    sub_saturating(&self.current_bytes, evicted.accounted_bytes);
                    self.eviction_count.fetch_add(1, Ordering::Relaxed);
                }
            } else {
                break;
            }
        }

        // Published and recorded as one value, so the entry carries the exact
        // figure its removal will hand back.
        self.current_bytes.fetch_add(incoming_bytes, Ordering::Relaxed);
        map.insert(path, CacheEntry { layout, accounted_bytes: incoming_bytes });
    }

    pub fn get(&self, path: &str) -> Option<PreDerivedLayout> {
        let map = self.cache.read().unwrap_or_else(|e| e.into_inner());
        map.get(path).map(|entry| entry.layout.clone())
    }

    pub fn remove(&self, path: &str) {
        let mut map = self.cache.write().unwrap_or_else(|e| e.into_inner());
        if let Some(removed) = map.remove(path) {
            sub_saturating(&self.current_bytes, removed.accounted_bytes);
        }
    }

    pub fn clear(&self) {
        let mut map = self.cache.write().unwrap_or_else(|e| e.into_inner());
        map.clear();
        self.current_bytes.store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout_rust_proto::{NodeType, UINode, UIScreen};
    use crate::upb_node_tree::UpbNodeTree;

    /// A cached layout of a controllable size.
    ///
    /// Size is varied through the *node count* rather than the text payload:
    /// these trees are built with `from_screen`, so their footprint estimate
    /// takes `UpbNodeTree`'s node-count branch, which is payload-independent.
    /// Padding a string here would produce two layouts that are byte-identical
    /// as far as the budget is concerned, and the tests below would then be
    /// comparing a number to itself.
    fn layout(path: &str, timestamp: u64, child_count: usize) -> PreDerivedLayout {
        let mut root = UINode::new();
        root.set_id("root");
        root.set_type(NodeType::Box);
        for index in 0..child_count {
            let mut child = UINode::new();
            child.set_id(format!("child_{index}").as_str());
            child.set_type(NodeType::Text);
            root.children_mut().push(child);
        }
        let mut screen = UIScreen::new();
        screen.set_screen_id(path);
        screen.set_root(root);
        PreDerivedLayout {
            path: path.to_string(),
            root_node_id: "root".to_string(),
            tree: Arc::new(UpbNodeTree::from_screen(screen)),
            derived_timestamp: timestamp,
            viewport_state: Arc::new(PreDerivedViewportState::default()),
        }
    }

    /// The byte budget must clamp at zero rather than wrap.
    ///
    /// This is the one accounting mistake that is not self-limiting: a `usize`
    /// wrapped past zero reads as ~16 exabytes of free headroom, so the
    /// `current_bytes + incoming > max_bytes` test in `insert` can never fire
    /// again and byte-budget eviction is off for the life of the process.
    #[test]
    fn byte_budget_subtraction_clamps_at_zero() {
        let counter = AtomicUsize::new(500);

        sub_saturating(&counter, 200);
        assert_eq!(counter.load(Ordering::Relaxed), 300, "an ordinary decrement subtracts");

        sub_saturating(&counter, 300);
        assert_eq!(counter.load(Ordering::Relaxed), 0, "reaching zero is exact");

        // The case that matters: a decrement larger than the live total. With a
        // plain `fetch_sub` this lands on usize::MAX - 4095.
        sub_saturating(&counter, 4096);
        assert_eq!(
            counter.load(Ordering::Relaxed),
            0,
            "an over-large decrement must clamp, not wrap to near usize::MAX"
        );
    }

    /// `current_bytes` must equal the sum of the figures published for the
    /// entries that are actually live, through every path that changes the set.
    #[test]
    fn byte_accounting_matches_the_live_set() {
        let cache = PreDerivedLayoutCache::new_with_byte_limit(8, 1 << 20);
        assert_eq!(cache.current_bytes(), 0, "a fresh cache holds nothing");

        let first = layout("a", 1, 0);
        let first_bytes = first.estimated_bytes();
        cache.insert("a".to_string(), first);
        assert_eq!(cache.current_bytes(), first_bytes);

        // Overwriting a key must replace its contribution, not stack on it.
        let replacement = layout("a", 2, 48);
        let replacement_bytes = replacement.estimated_bytes();
        assert!(
            replacement_bytes > first_bytes,
            "the replacement must be a different size for this to prove anything"
        );
        cache.insert("a".to_string(), replacement);
        assert_eq!(cache.current_bytes(), replacement_bytes, "an overwrite must not stack");
        assert_eq!(cache.entry_count(), 1);

        let second = layout("b", 3, 4);
        let second_bytes = second.estimated_bytes();
        cache.insert("b".to_string(), second);
        assert_eq!(cache.current_bytes(), replacement_bytes + second_bytes);

        cache.remove("a");
        assert_eq!(
            cache.current_bytes(),
            second_bytes,
            "a removal must hand back exactly what its insert published"
        );

        cache.remove("no_such_path");
        assert_eq!(cache.current_bytes(), second_bytes, "removing an absent key changes nothing");

        cache.clear();
        assert_eq!(cache.current_bytes(), 0);
        assert_eq!(cache.entry_count(), 0);
    }

    /// Byte-budget eviction must leave the counter consistent with the entries
    /// that survived.
    ///
    /// Draining the survivors afterwards is the actual assertion: landing on
    /// exactly zero is what shows no decrement over- or under-shot along the
    /// way, which a lower-bound check on `current_bytes` would not catch.
    #[test]
    fn byte_budget_eviction_leaves_an_exact_counter() {
        // Every entry here is the same shape and has a single-character path,
        // so they all cost the same and the budget can be stated in units.
        let unit = layout("a", 0, 16).estimated_bytes();
        // Room for two, but not three.
        let cache = PreDerivedLayoutCache::new_with_byte_limit(64, unit * 2 + unit / 2);

        cache.insert("a".to_string(), layout("a", 1, 16));
        cache.insert("b".to_string(), layout("b", 2, 16));
        assert_eq!(cache.entry_count(), 2, "two entries must fit the budget");
        assert_eq!(cache.eviction_count(), 0, "nothing should have been evicted yet");
        assert_eq!(cache.current_bytes(), unit * 2);

        cache.insert("c".to_string(), layout("c", 3, 16));
        assert_eq!(cache.entry_count(), 2, "the third insert must evict to stay in budget");
        assert_eq!(cache.eviction_count(), 1);
        assert!(cache.get("a").is_none(), "LRU must drop the oldest timestamp");
        assert_eq!(cache.current_bytes(), unit * 2);

        cache.remove("b");
        cache.remove("c");
        assert_eq!(cache.current_bytes(), 0, "the counter must drain to exactly zero");
        assert_eq!(cache.entry_count(), 0);
    }
}
