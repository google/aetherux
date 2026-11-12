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

//! App / route table partition (design doc §8.1).
//!
//! The bundler links every route into one `StyleTable`, then splits it: a style (a set, or a
//! facet) that several routes, or a shared screen, use goes to the **app table**, which clients
//! hold from install time and cache by hash. The rest goes to the **route table** of the one
//! route that uses it, carried inside that route's screen (`UIScreen.route_styles`), with ids
//! above the app table's. A client appends a route table to its app table when it parses the
//! screen, so a route's unique styles cost bytes only when the route is fetched.

use std::collections::{BTreeMap, BTreeSet};

use layout_rust_proto::{StyleRef, StyleSet, StyleTable, UIScreen};
use protobuf::proto;

use crate::link::{remap_style_ids, style_ids};
use crate::table::{stamp_hash, Bases};

/// When a style is promoted to the app table.
#[derive(Clone, Copy, Debug)]
pub struct PartitionOptions {
    /// A style used by at least this many routes goes to the app table. 1 puts everything there
    /// (no route tables).
    pub promote_threshold: usize,
}

impl Default for PartitionOptions {
    fn default() -> Self {
        Self { promote_threshold: 2 }
    }
}

/// One linked screen taking part in a partition.
pub struct PartitionRoute<'a> {
    /// A screen linked against the table being partitioned.
    pub screen: &'a mut UIScreen,
    /// A screen whose styles are shared by construction (a component screen other routes embed):
    /// everything it uses goes to the app table.
    pub shared: bool,
}

/// The three facet kinds, in `StyleRef` field order (the discriminant indexes per-kind arrays).
#[derive(Clone, Copy)]
enum Kind {
    Layout,
    Text,
    Paint,
}

fn facet_ids(set: &StyleSet) -> impl Iterator<Item = (Kind, u32)> + '_ {
    set.combos().iter().flat_map(|r| {
        [(Kind::Layout, r.layout()), (Kind::Text, r.text()), (Kind::Paint, r.paint())]
            .into_iter()
            .filter(|(_, id)| *id != 0)
    })
}

/// Old id → new id, per kind.
#[derive(Default)]
struct IdMap {
    layout: BTreeMap<u32, u32>,
    text: BTreeMap<u32, u32>,
    paint: BTreeMap<u32, u32>,
    set: BTreeMap<u32, u32>,
}

impl IdMap {
    fn facets(&mut self, kind: Kind) -> &mut BTreeMap<u32, u32> {
        match kind {
            Kind::Layout => &mut self.layout,
            Kind::Text => &mut self.text,
            Kind::Paint => &mut self.paint,
        }
    }

    fn facet(&self, kind: Kind, id: u32) -> Option<u32> {
        if id == 0 {
            return Some(0);
        }
        match kind {
            Kind::Layout => self.layout.get(&id),
            Kind::Text => self.text.get(&id),
            Kind::Paint => self.paint.get(&id),
        }
        .copied()
    }
}

/// `set` with its facet ids rewritten through `primary`, then `fallback`.
fn remap_set(set: &StyleSet, primary: &IdMap, fallback: &IdMap) -> StyleSet {
    let map = |kind: Kind, id: u32| {
        primary.facet(kind, id).or_else(|| fallback.facet(kind, id)).unwrap_or(0)
    };
    let mut out = set.clone();
    out.combos_mut().clear();
    for r in set.combos() {
        out.combos_mut().push(proto!(StyleRef {
            layout: map(Kind::Layout, r.layout()),
            text: map(Kind::Text, r.text()),
            paint: map(Kind::Paint, r.paint()),
        }));
    }
    out
}

/// Appends `table`'s entries `ids` (old ids, ascending) of `kind` to `out`, numbering them from
/// `base + 1` in `map`.
fn take_facets(
    table: &StyleTable,
    kind: Kind,
    ids: &BTreeSet<u32>,
    base: u32,
    map: &mut IdMap,
    out: &mut StyleTable,
) {
    for (n, id) in ids.iter().enumerate() {
        let i = *id as usize - 1;
        match kind {
            Kind::Layout => out.layouts_mut().push(table.layouts().get(i).unwrap().to_owned()),
            Kind::Text => out.texts_mut().push(table.texts().get(i).unwrap().to_owned()),
            Kind::Paint => out.paints_mut().push(table.paints().get(i).unwrap().to_owned()),
        }
        map.facets(kind).insert(*id, base + n as u32 + 1);
    }
}

/// Splits `table`, which every screen in `routes` was linked against, into the app table (the
/// return value) and one route table per screen, written into its `route_styles` (cleared when
/// the app table holds everything it uses). Every screen's ids are rewritten to index the app
/// table plus its own route table; `style_table_hash` is left to the caller, which stamps the
/// app table's hash.
pub fn partition_routes(
    table: &StyleTable,
    routes: &mut [PartitionRoute<'_>],
    opts: PartitionOptions,
) -> StyleTable {
    // Which routes use each set and facet.
    let used: Vec<BTreeSet<u32>> = routes
        .iter()
        .map(|r| {
            style_ids(r.screen)
                .into_iter()
                .filter(|id| (*id as usize) <= table.sets().len())
                .collect()
        })
        .collect();
    let mut set_users: BTreeMap<u32, (usize, bool)> = BTreeMap::new();
    let mut facet_users: [BTreeMap<u32, (usize, bool)>; 3] = Default::default();
    for (r, sets) in routes.iter().zip(&used) {
        let mut facets: [BTreeSet<u32>; 3] = Default::default();
        for id in sets {
            let e = set_users.entry(*id).or_default();
            e.0 += 1;
            e.1 |= r.shared;
            let set = table.sets().get(*id as usize - 1).unwrap().to_owned();
            for (kind, f) in facet_ids(&set) {
                facets[kind as usize].insert(f);
            }
        }
        for (k, ids) in facets.iter().enumerate() {
            for f in ids {
                let e = facet_users[k].entry(*f).or_default();
                e.0 += 1;
                e.1 |= r.shared;
            }
        }
    }
    let promoted = |users: &(usize, bool)| users.1 || users.0 >= opts.promote_threshold;

    // App table: promoted sets, the facets they reference, and facets promoted on their own.
    let app_sets: BTreeSet<u32> =
        set_users.iter().filter(|(_, u)| promoted(u)).map(|(id, _)| *id).collect();
    let mut app_facets: [BTreeSet<u32>; 3] = Default::default();
    for (k, users) in facet_users.iter().enumerate() {
        app_facets[k].extend(users.iter().filter(|(_, u)| promoted(u)).map(|(id, _)| *id));
    }
    for id in &app_sets {
        let set = table.sets().get(*id as usize - 1).unwrap().to_owned();
        for (kind, f) in facet_ids(&set) {
            app_facets[kind as usize].insert(f);
        }
    }
    let mut app_map = IdMap::default();
    let mut app = StyleTable::new();
    for kind in [Kind::Layout, Kind::Text, Kind::Paint] {
        take_facets(table, kind, &app_facets[kind as usize], 0, &mut app_map, &mut app);
    }
    let none = IdMap::default();
    for (n, id) in app_sets.iter().enumerate() {
        let set = table.sets().get(*id as usize - 1).unwrap().to_owned();
        app.sets_mut().push(remap_set(&set, &app_map, &none));
        app_map.set.insert(*id, n as u32 + 1);
    }
    // The token dictionary is small and app-wide (the design system's tokens), so the app table
    // keeps all of it and route tables add none: every token id means the same in every route.
    for t in table.tokens() {
        app.tokens_mut().push(t.to_str().unwrap_or_default());
    }
    stamp_hash(&mut app);
    let app_hash = app.styles_hash().to_string();
    let bases = Bases::count(&app);

    // Route tables: each route's sets and facets the app table lacks.
    for (r, sets) in routes.iter_mut().zip(&used) {
        let local_sets: BTreeSet<u32> = sets.difference(&app_sets).copied().collect();
        let mut local_facets: [BTreeSet<u32>; 3] = Default::default();
        for id in &local_sets {
            let set = table.sets().get(*id as usize - 1).unwrap().to_owned();
            for (kind, f) in facet_ids(&set) {
                if !app_facets[kind as usize].contains(&f) {
                    local_facets[kind as usize].insert(f);
                }
            }
        }
        let mut map = IdMap::default();
        let mut route = StyleTable::new();
        take_facets(table, Kind::Layout, &local_facets[0], bases.layout, &mut map, &mut route);
        take_facets(table, Kind::Text, &local_facets[1], bases.text, &mut map, &mut route);
        take_facets(table, Kind::Paint, &local_facets[2], bases.paint, &mut map, &mut route);
        for (n, id) in local_sets.iter().enumerate() {
            let set = table.sets().get(*id as usize - 1).unwrap().to_owned();
            route.sets_mut().push(remap_set(&set, &map, &app_map));
            map.set.insert(*id, bases.set + n as u32 + 1);
        }
        remap_style_ids(r.screen, &mut |id| {
            app_map.set.get(&id).or_else(|| map.set.get(&id)).copied().unwrap_or(0)
        });
        if local_sets.is_empty() {
            r.screen.clear_route_styles();
            continue;
        }
        route.set_app_table_hash(app_hash.as_str());
        bases.write(&mut route);
        stamp_hash(&mut route);
        r.screen.set_route_styles(route);
    }
    app
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::{materialize, overlay, TableBuilder};
    use layout_rust_proto::{LayoutStyle, StyledRun, UINode};
    use protobuf::Serialize as _;

    fn style(opacity: f32, width: f32) -> LayoutStyle {
        let mut s = LayoutStyle::new();
        s.set_opacity(opacity);
        s.width_mut().set_dp(width);
        s
    }

    fn resolved(s: LayoutStyle) -> crate::cascade::ResolvedStyle {
        crate::cascade::ResolvedStyle {
            base: s.clone(),
            states: vec![],
            combos: vec![s],
            animation: None,
            matched: vec![],
            unmatched_classes: vec![],
            notes: vec![],
        }
    }

    /// A screen whose root and one child carry the given sets, and whose child has a styled run.
    fn screen(
        b: &mut TableBuilder,
        root: LayoutStyle,
        child: LayoutStyle,
        run: LayoutStyle,
    ) -> UIScreen {
        let mut c = UINode::new();
        c.set_style(b.intern(&resolved(child)));
        let mut r = StyledRun::new();
        r.set_style(b.intern(&resolved(run)));
        c.styled_runs_mut().push(r);
        let mut n = UINode::new();
        n.set_style(b.intern(&resolved(root)));
        n.children_mut().push(c);
        let mut s = UIScreen::new();
        s.set_root(n);
        s
    }

    fn bytes(s: &LayoutStyle) -> Vec<u8> {
        s.serialize().unwrap().to_vec()
    }

    /// Every (id, style) a screen resolves to, through `table`.
    fn resolve_all(screen: &UIScreen, table: &StyleTable) -> Vec<Vec<u8>> {
        let root = screen.root();
        let child = root.children().get(0).unwrap();
        let run = child.styled_runs().get(0).unwrap();
        [root.style(), child.style(), run.style()]
            .iter()
            .map(|id| bytes(&materialize(table, *id, 0).expect("id resolves")))
            .collect()
    }

    #[test]
    fn shared_styles_go_to_the_app_table_and_the_rest_to_route_tables() {
        let mut b = TableBuilder::new();
        let shared = style(0.5, 10.0);
        let mut a = screen(&mut b, shared.clone(), style(0.1, 1.0), style(0.2, 2.0));
        let mut z = screen(&mut b, shared.clone(), style(0.3, 3.0), style(0.2, 2.0));
        let table = b.finish();
        let before_a = resolve_all(&a, &table);
        let before_z = resolve_all(&z, &table);

        let app = partition_routes(
            &table,
            &mut [
                PartitionRoute { screen: &mut a, shared: false },
                PartitionRoute { screen: &mut z, shared: false },
            ],
            PartitionOptions::default(),
        );
        // `shared` and the run style (0.2) are used by both routes.
        assert_eq!(app.sets().len(), 2);
        for s in [&a, &z] {
            let route = s.route_styles();
            assert_eq!(route.app_table_hash(), app.styles_hash());
            assert_eq!(route.sets().len(), 1);
            assert_eq!(route.set_base(), 2);
            assert!(s.root().children().get(0).unwrap().style() > 2);
        }
        let route_a = a.route_styles().to_owned();
        let route_z = z.route_styles().to_owned();
        assert_eq!(resolve_all(&a, &overlay(&app, &route_a).unwrap()), before_a);
        assert_eq!(resolve_all(&z, &overlay(&app, &route_z).unwrap()), before_z);
        assert_ne!(route_a.styles_hash(), route_z.styles_hash());
    }

    #[test]
    fn shared_screens_and_threshold_one_promote_everything() {
        let mut b = TableBuilder::new();
        let mut a = screen(&mut b, style(0.1, 1.0), style(0.2, 2.0), style(0.3, 3.0));
        let mut z = screen(&mut b, style(0.4, 4.0), style(0.5, 5.0), style(0.6, 6.0));
        let table = b.finish();
        let app = partition_routes(
            &table,
            &mut [
                PartitionRoute { screen: &mut a, shared: true },
                PartitionRoute { screen: &mut z, shared: false },
            ],
            PartitionOptions::default(),
        );
        assert_eq!(app.sets().len(), 3);
        assert!(!a.has_route_styles());
        assert_eq!(z.route_styles().sets().len(), 3);

        // Partitioning rewrites ids in place, so link afresh.
        let mut b = TableBuilder::new();
        let mut z = screen(&mut b, style(0.4, 4.0), style(0.5, 5.0), style(0.6, 6.0));
        let table = b.finish();
        let app = partition_routes(
            &table,
            &mut [PartitionRoute { screen: &mut z, shared: false }],
            PartitionOptions { promote_threshold: 1 },
        );
        assert_eq!(app.sets().len(), 3);
        assert!(!z.has_route_styles());
    }

    #[test]
    fn a_route_table_built_by_extending_the_app_table_overlays_it() {
        let mut b = TableBuilder::new();
        b.intern(&resolved(style(0.5, 10.0)));
        let app = b.finish();
        let mut route = TableBuilder::extending(&app);
        // Known style: the app's id, nothing new.
        assert_eq!(route.intern(&resolved(style(0.5, 10.0))), 1);
        assert!(!route.has_new_entries());
        // New style that shares the app's width facet.
        let id = route.intern(&resolved(style(0.7, 10.0)));
        assert_eq!(id, 2);
        assert!(route.has_new_entries());
        let route = route.finish();
        assert_eq!(route.app_table_hash(), app.styles_hash());
        assert_eq!((route.set_base(), route.sets().len()), (1, 1));
        assert_eq!(route.layouts().len(), 0, "the width facet is the app's");
        let both = overlay(&app, &route).unwrap();
        assert_eq!(bytes(&materialize(&both, id, 0).unwrap()), bytes(&style(0.7, 10.0)));
        // A route table over another app table does not overlay this one.
        assert!(overlay(&StyleTable::new(), &route).is_none());
    }

    #[test]
    fn the_token_dictionary_stays_whole_in_the_app_table() {
        let tokened = |opacity: f32, token: &str| {
            let mut s = style(opacity, 1.0);
            s.background_color_mut().set_token_key(token);
            s
        };
        let mut b = TableBuilder::new();
        let shared = tokened(0.5, "color.shared");
        let mut a = screen(&mut b, shared.clone(), tokened(0.1, "color.a"), style(0.2, 2.0));
        let mut z = screen(&mut b, shared, tokened(0.3, "color.z"), style(0.2, 2.0));
        let table = b.finish();
        assert_eq!(table.tokens().len(), 3);
        let before_a = resolve_all(&a, &table);

        let app = partition_routes(
            &table,
            &mut [
                PartitionRoute { screen: &mut a, shared: false },
                PartitionRoute { screen: &mut z, shared: false },
            ],
            PartitionOptions::default(),
        );
        // Route-only tokens stay in the app dictionary, so a token id means the same everywhere.
        let mut names: Vec<_> =
            app.tokens().iter().map(|t| t.to_str().unwrap().to_string()).collect();
        names.sort();
        assert_eq!(names, ["color.a", "color.shared", "color.z"]);
        let route_a = a.route_styles().to_owned();
        assert_eq!(route_a.tokens().len(), 0);
        assert_eq!(route_a.token_base(), 3);
        assert_eq!(resolve_all(&a, &overlay(&app, &route_a).unwrap()), before_a);
    }
}
