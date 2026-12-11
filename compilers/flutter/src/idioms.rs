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

//! Idiomatic Flutter / pub.dev APIs, lowered on syntax trees into Aether's internal forms.
//!
//! Screens are authored the way Flutter docs and pub.dev READMEs write them
//! (`onPressed: enabled ? save : null`, `HapticFeedback.lightImpact()`,
//! `http.post(Uri.parse(url))`, gen-l10n getters, `NumberFormat`, `StyledText`,
//! `MobileScanner`, `SegmentedButton`, `DataTable`, ...). Each idiom matches nodes of a
//! lossless syntax tree ([`crate::syntax`]) and replaces their ranges with the internal form
//! `lower/*` turns into Aether TSX (`disabled={...}`, `Aether.haptics(...)`,
//! `Aether.dispatchAction(...)`, `t('key', {...})`, `<CameraView>`, ...). There are four
//! layers:
//!
//! | Layer | Runs on | Module |
//! | :---- | :------ | :----- |
//! | Class-level (fields, members, where a widget goes) | the file's tree, before the widget tree is built | [`classes`], [`overlays`], [`l10n`] |
//! | Widgets | each `WidgetNode` as the parser builds it | [`widgets`] |
//! | Expressions | each `DartCode` as the parser stores it | [`exprs`] |
//!
//! The internal forms are not part of the authoring surface: the signature guardrail
//! (`signatures.rs`) runs on the source as written and rejects them.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// Per-file context for desugaring.
#[derive(Clone, Debug, Default)]
pub struct IdiomContext {
    /// gen-l10n getter name -> message, from the app's default-locale catalog.
    pub messages: BTreeMap<String, Message>,
}

/// One translatable message as gen-l10n would expose it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub key: String,
    pub kind: MessageKind,
    /// `{{placeholder}}` names in order of first appearance.
    pub placeholders: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageKind {
    Simple,
    Plural,
    Ordinal,
    Select,
}

impl IdiomContext {
    /// Builds the context for `entry`, loading `locales/<default>.json` from the nearest
    /// ancestor of the entry file or `resolve_dir`.
    pub fn for_entry(entry: &Path, resolve_dir: Option<&Path>) -> Self {
        let mut ctx = Self::default();
        if let Some(path) = find_catalog(entry, resolve_dir) {
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                    ctx.messages = messages_from_catalog(&json);
                }
            }
        }
        ctx
    }
}

fn find_catalog(entry: &Path, resolve_dir: Option<&Path>) -> Option<PathBuf> {
    let starts = [entry.parent(), resolve_dir];
    for start in starts.into_iter().flatten() {
        let mut dir = Some(start);
        while let Some(d) = dir {
            for name in ["locales/en.json", "locales/en-US.json"] {
                let cand = d.join(name);
                if cand.is_file() {
                    return Some(cand);
                }
            }
            dir = d.parent();
        }
    }
    None
}

const PLURAL_CATEGORIES: &[&str] = &["zero", "one", "two", "few", "many", "other"];

/// Converts a dotted catalog key into its gen-l10n getter name
/// (`i18n_demo.plural.items` -> `i18nDemoPluralItems`).
pub fn gen_l10n_name(key: &str) -> String {
    let mut out = String::new();
    for (idx, part) in key.split(['.', '_', '-']).filter(|p| !p.is_empty()).enumerate() {
        if idx == 0 {
            out.push_str(part);
        } else {
            let mut chars = part.chars();
            if let Some(c) = chars.next() {
                out.extend(c.to_uppercase());
                out.push_str(chars.as_str());
            }
        }
    }
    out
}

fn placeholders_of(text: &str, out: &mut Vec<String>) {
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        let name = after[..end].split(',').next().unwrap_or("").trim().to_string();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
        rest = &after[end + 2..];
    }
}

/// Builds the gen-l10n view of an i18next-style JSON catalog.
pub fn messages_from_catalog(json: &serde_json::Value) -> BTreeMap<String, Message> {
    let mut leaves: Vec<(String, String)> = Vec::new();
    fn walk(prefix: &str, v: &serde_json::Value, out: &mut Vec<(String, String)>) {
        match v {
            serde_json::Value::Object(map) => {
                for (k, x) in map {
                    let p = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                    walk(&p, x, out);
                }
            }
            serde_json::Value::String(s) => out.push((prefix.to_string(), s.clone())),
            _ => {}
        }
    }
    walk("", json, &mut leaves);
    let leaf_keys: HashSet<&str> = leaves.iter().map(|(k, _)| k.as_str()).collect();

    let mut by_key: BTreeMap<String, Message> = BTreeMap::new();
    for (key, text) in &leaves {
        let (base, kind) = classify_variant(key, &leaf_keys);
        let msg = by_key.entry(base.clone()).or_insert_with(|| Message {
            key: base.clone(),
            kind,
            placeholders: Vec::new(),
        });
        if kind != MessageKind::Simple {
            msg.kind = kind;
        }
        placeholders_of(text, &mut msg.placeholders);
    }
    by_key.into_values().map(|m| (gen_l10n_name(&m.key), m)).collect()
}

fn classify_variant(key: &str, leaf_keys: &HashSet<&str>) -> (String, MessageKind) {
    let (prefix, leaf) = match key.rfind('.') {
        Some(i) => (&key[..=i], &key[i + 1..]),
        None => ("", key),
    };
    if let Some((base, cat)) = leaf.rsplit_once("_ordinal_") {
        if PLURAL_CATEGORIES.contains(&cat) {
            return (format!("{prefix}{base}"), MessageKind::Ordinal);
        }
    }
    if let Some((base, suffix)) = leaf.rsplit_once('_') {
        if PLURAL_CATEGORIES.contains(&suffix) {
            return (format!("{prefix}{base}"), MessageKind::Plural);
        }
        let base_key = format!("{prefix}{base}");
        if leaf_keys.contains(base_key.as_str()) {
            return (base_key, MessageKind::Select);
        }
    }
    (key.to_string(), MessageKind::Simple)
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Repeats `pass` until it stops changing the source (nested rewrites), maintaining the
/// [`crate::syntax::SourceFile`] byte-offset map back to the originally authored file.
fn fixpoint_file(
    mut file: std::sync::Arc<crate::syntax::SourceFile>,
    pass: impl Fn(&str) -> Option<String>,
) -> std::sync::Arc<crate::syntax::SourceFile> {
    for _ in 0..16 {
        match pass(file.as_str()) {
            Some(next) if next != file.as_str() => file = file.rewrite(next),
            _ => break,
        }
    }
    file
}

/// Class-level idioms on the file's syntax tree.
pub(crate) mod classes;
/// Expression idioms, lowered on each `DartCode` syntax tree as the parser stores it.
pub(crate) mod exprs;
/// Localization idioms on the file's syntax tree and its string interpolations.
pub(crate) mod l10n;
/// Controllers that add state and widgets, on the file's syntax tree.
pub(crate) mod overlays;
/// Widget-level idioms, lowered on the parsed tree as the parser builds each widget.
pub(crate) mod widgets;

pub fn desugar_idiomatic_flutter_file(
    src: &str,
    ctx: &IdiomContext,
) -> std::sync::Arc<crate::syntax::SourceFile> {
    let mut f = crate::syntax::SourceFile::new(src);
    f = fixpoint_file(f, l10n::app_localizations_not_null);
    f = fixpoint_file(f, classes::form_keys);
    f = fixpoint_file(f, |x| overlays::scaffold_drawer(x, &overlays::END_DRAWER));
    f = fixpoint_file(f, |x| overlays::scaffold_drawer(x, &overlays::START_DRAWER));
    f = fixpoint_file(f, overlays::scanner_modals);
    f = fixpoint_file(f, overlays::bottom_sheets);
    f = fixpoint_file(f, overlays::draggable_scrollable_sheets);
    f = fixpoint_file(f, overlays::tab_controllers);
    f = fixpoint_file(f, overlays::stock_video_players);
    f = fixpoint_file(f, overlays::media_controllers);
    f = fixpoint_file(f, overlays::animated_builders);
    f = fixpoint_file(f, overlays::animation_controllers);
    f = fixpoint_file(f, overlays::animated_value_fields);
    f = fixpoint_file(f, overlays::pointer_scrub);
    f = fixpoint_file(f, classes::named_form_fields);
    f = fixpoint_file(f, classes::late_controller_inits);
    f = fixpoint_file(f, classes::text_controllers);
    f = fixpoint_file(f, classes::controlled_text_fields);
    f = fixpoint_file(f, classes::write_only_session_state);
    f = fixpoint_file(f, classes::entity_updaters);
    f = fixpoint_file(f, overlays::optimistic_entity_saves);
    f = fixpoint_file(f, overlays::query_refetch);
    let vars = {
        let mut v = l10n::l10n_vars(f.as_str());
        if v.is_empty() {
            v.push("l10n".to_string());
        }
        v
    };
    f = fixpoint_file(f, |x| l10n::l10n_getters(x, ctx, &vars));
    f = fixpoint_file(f, |x| l10n::locale_apis(x, &vars[0]));
    f = fixpoint_file(f, |x| l10n::intl_formatting(x, &vars[0]));
    f = fixpoint_file(f, classes::mobile_scanner);
    f = fixpoint_file(f, classes::scroll_anchors);
    f
}

pub fn desugar_idiomatic_flutter(src: &str, ctx: &IdiomContext) -> String {
    desugar_idiomatic_flutter_file(src, ctx).as_str().to_string()
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/// Milliseconds of a `Duration(...)` literal (`milliseconds:` / `seconds:`) or `Duration.zero`.
fn duration_ms(text: &str) -> Option<i64> {
    let t = text.trim().trim_start_matches("const").trim();
    if t == "Duration.zero" {
        return Some(0);
    }
    let inner = t.strip_prefix("Duration(")?.strip_suffix(')')?.trim().trim_end_matches(',');
    let mut total = 0i64;
    for part in inner.split(',') {
        let (k, v) = part.split_once(':')?;
        let n: i64 = v.trim().parse().ok()?;
        total += match k.trim() {
            "milliseconds" => n,
            "seconds" => n * 1000,
            "minutes" => n * 60_000,
            _ => return None,
        };
    }
    Some(total)
}

/// Kebab-case anchor id for a `GlobalKey` field (`featuresKey` -> `features`,
/// `_sectionTwoKey` -> `section-two`).
fn anchor_id(field: &str) -> String {
    let base = field.trim_start_matches('_');
    let base = base.strip_suffix("Key").or_else(|| base.strip_suffix("_key")).unwrap_or(base);
    let mut out = String::new();
    for (idx, c) in base.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if idx > 0 {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else if c == '_' {
            out.push('-');
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> IdiomContext {
        let json = serde_json::json!({
            "demo": {
                "title": "Title",
                "active": "Active language: {{language}}",
                "items_one": "{{count}} item",
                "items_other": "{{count}} items",
                "place_ordinal_one": "{{count}}st",
                "place_ordinal_other": "{{count}}th",
                "invite": "Invite them",
                "invite_male": "Invite him",
                "nav_home": "Home",
            }
        });
        IdiomContext { messages: messages_from_catalog(&json) }
    }

    fn d(src: &str) -> String {
        desugar_idiomatic_flutter(src, &ctx())
    }

    #[test]
    fn builds_gen_l10n_names_and_kinds() {
        let m = ctx().messages;
        assert_eq!(m["demoTitle"].kind, MessageKind::Simple);
        assert_eq!(m["demoActive"].placeholders, vec!["language".to_string()]);
        assert_eq!(m["demoItems"].kind, MessageKind::Plural);
        assert_eq!(m["demoPlace"].kind, MessageKind::Ordinal);
        assert_eq!(m["demoInvite"].kind, MessageKind::Select);
        assert_eq!(m["demoNavHome"].key, "demo.nav_home");
    }

    #[test]
    fn desugars_gen_l10n_getters_and_methods() {
        let out = d("final l10n = AppLocalizations.of(context)!;\n\
                     a(l10n.demoTitle, l10n.demoActive(lang), l10n.demoItems(n), l10n.demoPlace(p), l10n.demoInvite(g));");
        assert!(out.contains("AppLocalizations.of(context);"), "{out}");
        assert!(out.contains("l10n.t('demo.title')"), "{out}");
        assert!(out.contains("l10n.t('demo.active', {'language': lang})"), "{out}");
        assert!(out.contains("l10n.t('demo.items', {'count': n})"), "{out}");
        assert!(out.contains("l10n.t('demo.place', {'count': p, 'ordinal': true})"), "{out}");
        assert!(out.contains("l10n.t('demo.invite', {'context': g})"), "{out}");
    }

    #[test]
    fn desugars_locale_and_intl_apis() {
        let out = d("final l10n = AppLocalizations.of(context)!;\n\
                     a(() => context.setLocale(const Locale('es')), () => context.resetLocale(),\n\
                       Directionality.of(context).name, Localizations.localeOf(context).languageCode,\n\
                       NumberFormat.simpleCurrency(name: 'EUR').format(1.5), NumberFormat.percentPattern().format(x),\n\
                       DateFormat.yMMMMd().format(DateTime.fromMillisecondsSinceEpoch(5)),\n\
                       RelativeTimeFormat(null, RelativeTimeNumeric.auto).format(-1, RelativeTimeUnit.day),\n\
                       ListFormat().format(['a']));");
        for want in [
            "l10n.changeLocale('es')",
            "l10n.changeLocale()",
            "l10n.dir()",
            "l10n.language",
            "l10n.formatNumber(1.5, 'currency:EUR')",
            "l10n.formatNumber(x, 'percent')",
            "l10n.formatDateTime(5, 'long')",
            "l10n.formatRelativeTime(-1, 'day', {'numeric': 'auto'})",
            "l10n.formatList(['a'])",
        ] {
            assert!(out.contains(want), "missing {want} in {out}");
        }
    }

    #[test]
    fn desugars_mobile_scanner() {
        let out = d("CameraFacing facing = CameraFacing.back;\n\
                     w(Stack(children: [MobileScanner(controller: MobileScannerController(facing: facing), onDetect: (capture) { x = capture.barcodes.first.rawValue; }), Text('${facing.name}')]));");
        assert!(out.contains("String facing = 'back';"), "{out}");
        assert!(out.contains("CameraPreview(facing: facing"), "{out}");
        assert!(out.contains("capture['data']"), "{out}");
        assert!(out.contains("child: Text('${facing}')"), "{out}");
    }

    #[test]
    fn desugars_scanner_modal_to_scan_continuation() {
        let out = d("void f() {\n  final b = ElevatedButton(onPressed: () async {\n    final code = await showDialog<String>(context: context, builder: (ctx) => MobileScanner(onDetect: (c) { Navigator.of(ctx).pop(c.barcodes.first.rawValue); }, errorBuilder: (ctx, err) { setState(() => msg = err.errorCode == MobileScannerErrorCode.permissionDenied ? 'denied' : 'Failed: $err'); return const SizedBox.shrink(); }));\n    if (code == null) return;\n    if (!mounted) return;\n    setState(() => last = code);\n  }, child: Text('Scan'));\n}\n");
        assert!(out.contains("Aether.camera.scanQrCode().then((code) { setState(() => last = code);"), "{out}");
        assert!(out.contains(".catchError((err) { if (err.message != 'Cancelled') {"), "{out}");
        assert!(out.contains("err.message == 'PermissionDenied'"), "{out}");
        assert!(out.contains("'Failed: ${err.message}'"), "{out}");
        assert!(!out.contains("code == null"), "{out}");
        assert!(!out.contains("mounted"), "{out}");
        assert!(!out.contains("async"), "{out}");
        assert!(!out.contains("MobileScanner"), "{out}");
    }

    #[test]
    fn desugars_optimistic_entity_save_with_rollback() {
        let src = "@Entity('product', key: id)\nMap<String, dynamic> product = {};\n\
                   void f() {\n  final b = ElevatedButton(onPressed: () async {\n    final previous = product;\n    setState(() {\n      product = {...product, 'price': p};\n      state = 'pending';\n    });\n    try {\n      await http.post(Uri.parse('/ack.json'));\n      setState(() => state = 'saved');\n    } catch (e) {\n      setState(() {\n        product = previous;\n        msg = 'Failed: $e';\n      });\n    }\n  }, child: Text('Save'));\n}\n";
        let out = d(src);
        assert!(out.contains("updater: 'updateProduct'"), "{out}");
        assert!(out.contains("updateProduct({'price': p}, rollbackId: 'product_save');"), "{out}");
        assert!(out.contains(
            "Aether.dispatchAction('/ack.json', rollbackOnError: true, rollbackId: 'product_save').then(() {"
        ), "{out}");
        assert!(out.contains(".catchError((e) {"), "{out}");
        assert!(out.contains("'Failed: ${e.message}'"), "{out}");
        assert!(!out.contains("product = previous"), "{out}");
        assert!(!out.contains("async"), "{out}");
    }

    #[test]
    fn desugars_scroll_anchors() {
        let out = d("final featuresKey = GlobalKey();\n\
                     w(Container(key: featuresKey), () => Scrollable.ensureVisible(featuresKey.currentContext!, duration: d),\n\
                       Text(s, textDirection: Bidi.detectRtlDirectionality(s) ? TextDirection.rtl : TextDirection.ltr));");
        assert!(!out.contains("GlobalKey()"), "{out}");
        assert!(out.contains("Container(key: const ValueKey('features'))"), "{out}");
        assert!(out.contains("Navigator.of(context).pushNamed('#features')"), "{out}");
        assert!(!out.contains("prefetch"), "{out}");
        assert_eq!(anchor_id("_sectionTwoKey"), "section-two");
    }

    #[test]
    fn desugars_session_handoff_and_number_parsing() {
        let out = d("@SessionState()\nString selectedId = '';\n\
                     w(() { setState(() => selectedId = item['id']); Navigator.of(context).pushNamed('x', arguments: const NavigationOptions(prefetch: PrefetchMode.hover, transition: PageTransition.slideLeft)); },\n\
                       NumberFormat.simpleCurrency(locale: 'en_US', name: 'USD').tryParse(p) ?? 50, jsonEncode(['a', 'b']));");
        assert!(!out.contains("String selectedId"), "{out}");
        assert!(out.contains("Aether.session.set('selectedId', item['id'])"), "{out}");
        assert!(
            out.contains(
                "l10n.parseNumber(p, style: 'currency', currency: 'USD', locale: 'en-US')"
            ),
            "{out}"
        );
    }

    #[test]
    fn desugars_text_controllers_forms_and_end_drawers() {
        let out = d("final todo = TextEditingController();\n\
                     final _formKey = GlobalKey<FormState>();\n\
                     void add() { final t = todo.text.trim(); setState(() { todo.clear(); }); }\n\
                     @override\nvoid dispose() { todo.dispose(); super.dispose(); }\n\
                     w(Form(key: _formKey, child: TextField(controller: todo)), () => _formKey.currentState!.validate());");
        assert!(out.contains("String todo = '';"), "{out}");
        assert!(out.contains("todo.trim()"), "{out}");
        assert!(out.contains("todo = ''"), "{out}");
        assert!(!out.contains("dispose"), "{out}");
        assert!(
            out.contains("value: todo,\n onChanged: (val) => setState(() => todo = val)"),
            "{out}"
        );
        assert!(out.contains("Form.of(context).validate()"), "{out}");
        assert!(!out.contains("_formKey"), "{out}");

        let out = d("class _S extends State<S> {\n  bool open = false;\n  final _key = GlobalKey<ScaffoldState>();\n\
                     Widget build(BuildContext context) => Scaffold(key: _key, onEndDrawerChanged: (o) => setState(() => open = o),\n\
                       endDrawer: Drawer(child: TextButton(onPressed: () => Navigator.of(context).pop(), child: Text('Close'))),\n\
                       body: Column(children: [OutlinedButton(onPressed: () => _key.currentState!.openEndDrawer(), child: Text('Open')), Text('After')]));\n}");
        assert!(!out.contains("endDrawer"), "{out}");
        assert!(!out.contains("GlobalKey"), "{out}");
        assert!(out.contains("onPressed: () => setState(() => open = true)"), "{out}");
        assert!(out.contains("Drawer(open: open,\n direction: 'right'"), "{out}");
        assert!(out.contains("setState(() => open = false)"), "{out}");
        let opener = out.find("Text('Open')").unwrap();
        let drawer = out.find("Drawer(open").unwrap();
        let after = out.find("Text('After')").unwrap();
        assert!(opener < drawer && drawer < after, "{out}");
    }

    #[test]
    fn desugars_start_drawer_with_icon_opener() {
        let out = d("class _S extends State<S> {\n  final _key = GlobalKey<ScaffoldState>();\n\
                     Widget build(BuildContext context) => Scaffold(key: _key, drawer: Drawer(child: Text('Nav')),\n\
                       body: Column(children: [IconButton(icon: const Icon(Icons.menu), onPressed: () => _key.currentState!.openDrawer())]));\n}");
        assert!(out.contains("bool drawerOpen = false;"), "{out}");
        assert!(out.contains("onPressed: () => setState(() => drawerOpen = true)"), "{out}");
        assert!(out.contains("Drawer(open: drawerOpen,\n direction: 'left'"), "{out}");
        assert!(!out.contains("openDrawer"), "{out}");
    }
}
