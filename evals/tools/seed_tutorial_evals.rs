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

//! On-demand generator for the 19-screen AetherUX Tutorial & Home Page evaluation
//! suite (`tut_p2c_00_home`..`tut_p2c_18_i18n` and `tut_d2c_00_home`..`tut_d2c_18_i18n`).
//!
//! Compiles the canonical tutorial screens in `apps/aetherux/src/jsx/` and renders
//! full-height (`390x0` dp) reference PNGs (`initial.png`, `step_1.png`) plus
//! `aether_mock_inspect` calibration bundles (`CALIBRATION.md`, `SPEC.md`) for
//! any target platform (`android`, `ios`, `web`) into an ephemerally staged
//! directory so zero reference PNGs need to be checked into version control.

use aether_compiler::{
    aether_web_ssr, compile_screen, component_libraries_from_app_config,
    preload_component_libraries, preload_dependencies, CompileOptions, CompilerProfile,
    DiagnosticSink, MemoryFileResolver, Source, Trust,
};
use aether_mock_inspect::{emit_markdown, inspect, InspectInputs, InspectOptions};
use aether_render_lib::{
    configure_headless_style_context, RenderOptions, RenderPlatform, RenderSession,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Specification for one of the 19 canonical AetherUX tutorial/home screens.
pub struct TutorialScreenSpec {
    pub num: &'static str,
    pub short_slug: &'static str,
    pub canonical_stem: &'static str,
    pub title: &'static str,
    pub tier: u8,
    pub category: &'static str,
    pub domain: &'static str,
    pub expected_features: &'static [&'static str],
    pub steps: &'static str,
    pub has_interactive_step: bool,
    pub prev_path: Option<&'static str>,
    pub next_path: Option<&'static str>,
    pub p2c_prompt: &'static str,
    pub d2c_prompt: &'static str,
}

pub const TUTORIAL_SPECS: &[TutorialScreenSpec] = &[
    TutorialScreenSpec {
        num: "00",
        short_slug: "home",
        canonical_stem: "index",
        title: "AetherUX Home & App Launcher Screen",
        tier: 3,
        category: "Full-Page Application Landing",
        domain: "Developer Portal",
        expected_features: &["layout", "image", "input", "state"],
        steps: "capture initial.png\ntype \"https://example.com/welcome\" \"https://aetherux.dev/demo\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: None,
        next_path: None,
        p2c_prompt: "Build the AetherUX Home & App Launcher Screen (`index.tsx`) at 390dp width inside `.tutorial-screen-container`. Include: (1) centered brand header with `/images/aetherux_logo_black.svg` (180x30dp) and subtitle 'AI-First Native UI'; (2) 'Interactive tutorial' `.tutorial-card-surface` card with description and 4 framework buttons ('Compose ➔' primary, 'SwiftUI', 'JSX', 'Flutter' secondary); (3) 'Documentation and guides' card with 'Explore docs ➔' button; (4) 'Scan QR code' `.tutorial-card-filled` action row with camera icon '📷', 'Aether Studio or Terminal: bin/aether dev', and '➔'; and (5) 'Load layout or app URL' card with text input (`placeholder=\"https://example.com/welcome\"`) and 'Launch ➔' button so typing `https://aetherux.dev/demo` into the input updates its displayed value.",
        d2c_prompt: "Reproduce the AetherUX Home & App Launcher Screen (`390dp` width, full-height unclipped layout at `1.0x` density). Typing `https://aetherux.dev/demo` into the `https://example.com/welcome` URL input updates the input field text.",
    },
    TutorialScreenSpec {
        num: "01",
        short_slug: "hub",
        canonical_stem: "00_overview_hub",
        title: "Lesson 0: Interactive Tutorial Curriculum Hub",
        tier: 1,
        category: "Tutorial Curriculum & Navigation",
        domain: "Education",
        expected_features: &["layout", "cards", "navigation"],
        steps: "capture initial.png\n",
        has_interactive_step: false,
        prev_path: None,
        next_path: Some("01_layout_fundamentals"),
        p2c_prompt: "Build Lesson 0: Interactive Tutorial Curriculum Hub at 390dp width using `TutorialHeader` (`nextPath=\"01_layout_fundamentals\"`) inside `.tutorial-screen-container`. Include an intro card with title 'AetherUX Interactive Tutorial' and subtitle explaining the 17 hands-on lessons, followed by categorized lesson cards linking to Lessons 01 through 17 with lesson number badges, titles, and descriptions.",
        d2c_prompt: "Reproduce Lesson 0: Interactive Tutorial Curriculum Hub (`390dp` width, full-height layout at `1.0x` density) using `TutorialHeader` (`nextPath=\"01_layout_fundamentals\"`) and the curriculum overview cards.",
    },
    TutorialScreenSpec {
        num: "02",
        short_slug: "layout",
        canonical_stem: "01_layout_fundamentals",
        title: "Lesson 1: Layout Fundamentals & Flex Primitives",
        tier: 1,
        category: "Core Layout & Typography",
        domain: "Design Systems",
        expected_features: &["layout", "image", "typography"],
        steps: "capture initial.png\n",
        has_interactive_step: false,
        prev_path: Some("00_overview_hub"),
        next_path: Some("02_interactive_states"),
        p2c_prompt: "Build Lesson 1: Layout Fundamentals at 390dp width using `TutorialHeader` (`prevPath=\"00_overview_hub\"`, `nextPath=\"02_interactive_states\"`). Include: (1) an intro card 'Lesson 1: Layout fundamentals'; (2) a vertical & horizontal stack showcase with 3 colored metric pills; (3) a featured destination card with image `/images/bath.png` (height 180dp, cover fit), 'HISTORIC ARCHITECTURE' badge, title 'Roman Baths, Somerset', description, and 'Explore Guide' button; (4) a typography scale card demonstrating Display, Headline, Title, Body, and Caption text hierarchy.",
        d2c_prompt: "Reproduce Lesson 1: Layout Fundamentals (`390dp` width, full-height layout at `1.0x` density) with `TutorialHeader` (`prevPath=\"00_overview_hub\"`, `nextPath=\"02_interactive_states\"`), stack primitives, `/images/bath.png` card, and typography hierarchy.",
    },
    TutorialScreenSpec {
        num: "03",
        short_slug: "state",
        canonical_stem: "02_interactive_states",
        title: "Lesson 2: Interactive State & Reactive Bindings",
        tier: 2,
        category: "Reactive State & Forms",
        domain: "Core Runtime",
        expected_features: &["state", "tap", "input", "derived_math"],
        steps: "capture initial.png\ntap \"Increment\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("01_layout_fundamentals"),
        next_path: Some("03_design_tokens_theming"),
        p2c_prompt: "Build Lesson 2: Interactive States at 390dp width using `TutorialHeader` (`prevPath=\"01_layout_fundamentals\"`, `nextPath=\"03_design_tokens_theming\"`). Include: (1) an intro card 'Lesson 2: Interactive states'; (2) a reactive counter card starting at `count = 0` with 'Decrement', 'Reset', and 'Increment' buttons so tapping 'Increment' updates the displayed count to `1`; (3) a live two-way text input card binding a greeting preview; and (4) a boolean details visibility toggle card.",
        d2c_prompt: "Reproduce Lesson 2: Interactive States (`390dp` width, full-height layout at `1.0x` density). Tapping 'Increment' increments the reactive counter readout from `0` to `1`.",
    },
    TutorialScreenSpec {
        num: "04",
        short_slug: "tokens",
        canonical_stem: "03_design_tokens_theming",
        title: "Lesson 3: Design Tokens, Theming & Accessibility",
        tier: 2,
        category: "Design Systems & A11y",
        domain: "Design Systems",
        expected_features: &["state", "tap", "tokens", "a11y"],
        steps: "capture initial.png\ntap \"Destructive\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("02_interactive_states"),
        next_path: Some("04_navigation_routing"),
        p2c_prompt: "Build Lesson 3: Design Tokens, Theming & Accessibility at 390dp width using `TutorialHeader` (`prevPath=\"02_interactive_states\"`, `nextPath=\"04_navigation_routing\"`). Include: (1) an intro card 'Lesson 3: Design tokens and theming'; (2) a semantic color token swatch grid (`primary`, `surface`, `accent`, `success`, `warning`, `error`); (3) an elevation and corner-radius token showcase; and (4) an interactive accessibility & screen-reader live region card with 'Primary', 'Secondary', and 'Destructive' action buttons that update the simulated screen reader speech log when 'Destructive' is tapped.",
        d2c_prompt: "Reproduce Lesson 3: Design Tokens, Theming & Accessibility (`390dp` width, full-height layout at `1.0x` density). Tapping 'Destructive' updates the simulated screen reader announcement banner.",
    },
    TutorialScreenSpec {
        num: "05",
        short_slug: "routing",
        canonical_stem: "04_navigation_routing",
        title: "Lesson 4: Multi-Screen Navigation & Sub-Routing",
        tier: 2,
        category: "Navigation & Routing",
        domain: "Navigation",
        expected_features: &["state", "tap", "routing"],
        steps: "capture initial.png\ntap \"Go to details screen\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("03_design_tokens_theming"),
        next_path: Some("05_scroll_repeating_feeds"),
        p2c_prompt: "Build Lesson 4: Navigation and Routing at 390dp width using `TutorialHeader` (`prevPath=\"03_design_tokens_theming\"`, `nextPath=\"05_scroll_repeating_feeds\"`). Include an intro card 'Lesson 4: Navigation and routing', transition style pills, and an embedded `<Router>` with `/home` (default) and `/details` `<Route>` views. The `/home` route displays 'Home overview screen' and a button 'Go to details screen' that navigates to `/details` (showing 'Item details screen' and a 'Back to home' button).",
        d2c_prompt: "Reproduce Lesson 4: Navigation and Routing (`390dp` width, full-height layout at `1.0x` density). Tapping 'Go to details screen' transitions the active sub-route from `/home` to `/details`.",
    },
    TutorialScreenSpec {
        num: "06",
        short_slug: "feeds",
        canonical_stem: "05_scroll_repeating_feeds",
        title: "Lesson 5: Repeated Feeds, Filtering & Lazy Views",
        tier: 2,
        category: "Lists & Data Feeds",
        domain: "Content Feeds",
        expected_features: &["state", "input", "repeater", "image"],
        steps: "capture initial.png\ntype \"Filter feed items\" \"Rust\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("04_navigation_routing"),
        next_path: Some("06_gestures_animations"),
        p2c_prompt: "Build Lesson 5: Repeated Feeds and Lists at 390dp width using `TutorialHeader` (`prevPath=\"04_navigation_routing\"`, `nextPath=\"06_gestures_animations\"`). Render (1) an unfiltered static feed section over the 4 `news_feed` stories (injected via `news_feed` prop/state), (2) a client-side dynamic repeater feed with a search input (`placeholder=\"Filter feed items\"`) that filters items by `title` or `source` in real time (with `/images/bath.png`, `/images/brighton.png`, `/images/oxford.png` thumbnails), and (3) a `<LazyView lazyTargetUrl=\"lazy_feed_item\">` shimmer placeholder section.",
        d2c_prompt: "Reproduce Lesson 5: Repeated Feeds and Lists (`390dp` width, full-height layout at `1.0x` density). Typing `Rust` into the 'Filter feed items' search box filters the client-side dynamic repeater feed to matching stories.",
    },
    TutorialScreenSpec {
        num: "07",
        short_slug: "gestures",
        canonical_stem: "06_gestures_animations",
        title: "Lesson 6: Multi-Touch Gestures & Keyframe Animations",
        tier: 3,
        category: "Gestures & Motion",
        domain: "Interactive UI",
        expected_features: &["state", "tap", "gestures", "animation"],
        steps: "capture initial.png\ntap \"Double-tap or long-press\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("05_scroll_repeating_feeds"),
        next_path: Some("07_vector_canvas"),
        p2c_prompt: "Build Lesson 6: Gestures and Animations at 390dp width using `TutorialHeader` (`prevPath=\"05_scroll_repeating_feeds\"`, `nextPath=\"07_vector_canvas\"`). Include: (1) an intro card 'Lesson 6: Gestures and animations'; (2) a gesture status banner showing `lastGesture` (initially 'None'); (3) an interactive card labeled 'Double-tap or long-press' that updates `lastGesture` to 'Double-tapped' and toggles its active highlight when activated; (4) a 2D draggable/pan target pad; and (5) a keyframe pulse animation preview card.",
        d2c_prompt: "Reproduce Lesson 6: Gestures and Animations (`390dp` width, full-height layout at `1.0x` density). Activating 'Double-tap or long-press' updates the gesture telemetry readout and active card styling.",
    },
    TutorialScreenSpec {
        num: "08",
        short_slug: "canvas",
        canonical_stem: "07_vector_canvas",
        title: "Lesson 7: Reactive Vector Graphics, Charts & 3D Scene",
        tier: 3,
        category: "Vector Graphics & Charts",
        domain: "Data Visualization",
        expected_features: &["state", "tap", "svg_or_canvas", "derived_math"],
        steps: "capture initial.png\ntap \"+ Blue\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("06_gestures_animations"),
        next_path: Some("08_rich_third_party_views"),
        p2c_prompt: "Build Lesson 7: Vector Canvas and Reactive Charts at 390dp width using `TutorialHeader` (`prevPath=\"06_gestures_animations\"`, `nextPath=\"08_rich_third_party_views\"`). Include: (1) an intro card 'Lesson 7: Vector canvas and 3D'; (2) a reactive SVG/Canvas chart card with 3 bar heights (`bar1 = 60`, `bar2 = 95`, `bar3 = 45`) and a smooth cubic Bézier trend line, plus '+ Blue', '+ Green', '+ Amber', and 'Reset' buttons so tapping '+ Blue' increases the blue bar (`bar1` to `80`); and (3) an embedded 3D scene mount (`ThreeLive`).",
        d2c_prompt: "Reproduce Lesson 7: Vector Canvas and Reactive Charts (`390dp` width, full-height layout at `1.0x` density). Tapping '+ Blue' increases the first bar height and updates the reactive Bézier trend curve.",
    },
    TutorialScreenSpec {
        num: "09",
        short_slug: "native",
        canonical_stem: "08_rich_third_party_views",
        title: "Lesson 8: Rich Media, WebView & Native Platform Views",
        tier: 2,
        category: "Media & Platform Views",
        domain: "Multimedia",
        expected_features: &["layout", "media", "native_views"],
        steps: "capture initial.png\n",
        has_interactive_step: false,
        prev_path: Some("07_vector_canvas"),
        next_path: Some("09_todomvc"),
        p2c_prompt: "Build Lesson 8: Rich Media and Third-Party Views at 390dp width using `TutorialHeader` (`prevPath=\"07_vector_canvas\"`, `nextPath=\"09_todomvc\"`). Include: (1) an intro card 'Lesson 8: Rich media and third-party views'; (2) a native `<Video>` player card (`https://storage.googleapis.com/gtv-videos-bucket/sample/ForBiggerBlazes.mp4`, poster `/images/bath.png`); (3) a `< Audio >` playback card; (4) a sandboxed `<WebView>` embed card; and (5) a `<NativeMapView>` platform view mount.",
        d2c_prompt: "Reproduce Lesson 8: Rich Media and Third-Party Views (`390dp` width, full-height layout at `1.0x` density) with `TutorialHeader`, `<Video>`, `<Audio>`, `<WebView>`, and `<NativeMapView>` cards.",
    },
    TutorialScreenSpec {
        num: "10",
        short_slug: "todomvc",
        canonical_stem: "09_todomvc",
        title: "Lesson 9: Full TodoMVC Application",
        tier: 3,
        category: "Complete Stateful Applications",
        domain: "Productivity",
        expected_features: &["state", "tap", "input", "repeater"],
        steps: "capture initial.png\ntap \"Active\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("08_rich_third_party_views"),
        next_path: Some("10_device_integrations"),
        p2c_prompt: "Build Lesson 9: TodoMVC Application at 390dp width using `TutorialHeader` (`prevPath=\"08_rich_third_party_views\"`, `nextPath=\"10_device_integrations\"`). Initialize with 3 todo items: (1) 'Build Aether compiler in Rust' (active), (2) 'Deploy dev server on Cloudtop' (completed), and (3) 'Write Kotlin Compose & Flutter frontends' (active). Include a new-todo input + 'Add' button, filter tabs ('All', 'Active', 'Completed') so tapping 'Active' filters the list to the 2 active items, per-item toggle and delete buttons, an active item count label, and a 'Clear completed' action.",
        d2c_prompt: "Reproduce Lesson 9: TodoMVC Application (`390dp` width, full-height layout at `1.0x` density). Tapping the 'Active' filter tab hides completed items and displays only the active tasks.",
    },
    TutorialScreenSpec {
        num: "11",
        short_slug: "device",
        canonical_stem: "10_device_integrations",
        title: "Lesson 10: Native Device Integrations & Camera Viewfinder",
        tier: 3,
        category: "Hardware & Native Capabilities",
        domain: "Mobile Platform",
        expected_features: &["state", "tap", "camera", "device_apis"],
        steps: "capture initial.png\ntap \"Show live camera\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("09_todomvc"),
        next_path: Some("11_inpage_navigation"),
        p2c_prompt: "Build Lesson 10: Device Integrations at 390dp width using `TutorialHeader` (`prevPath=\"09_todomvc\"`, `nextPath=\"11_inpage_navigation\"`). Include: (1) an intro card 'Lesson 10: Device integrations'; (2) a live camera viewfinder card with a button 'Show live camera' that toggles `showLiveCamera = true` to reveal 'Hide camera', 'Switch to Front Camera', and a 240dp `<CameraView>` live viewfinder; and (3) native capability cards for Geolocation, Biometrics, Share Sheet, Clipboard, Haptics, and Secure Keychain storage.",
        d2c_prompt: "Reproduce Lesson 10: Device Integrations (`390dp` width, full-height layout at `1.0x` density). Tapping 'Show live camera' reveals the 'Switch to Front Camera' button and the 240dp live `<CameraView>` viewfinder.",
    },
    TutorialScreenSpec {
        num: "12",
        short_slug: "inpage",
        canonical_stem: "11_inpage_navigation",
        title: "Lesson 11: In-Page Anchor Navigation & Table of Contents",
        tier: 1,
        category: "Navigation & Routing",
        domain: "Documentation",
        expected_features: &["layout", "scroll_to", "typography"],
        steps: "capture initial.png\n",
        has_interactive_step: false,
        prev_path: Some("10_device_integrations"),
        next_path: Some("12_streaming_ssr"),
        p2c_prompt: "Build Lesson 11: In-Page Navigation at 390dp width using `TutorialHeader` (`prevPath=\"10_device_integrations\"`, `nextPath=\"12_streaming_ssr\"`). Include an intro card 'Lesson 11: In-page navigation', a quick-jump Table of Contents bar with anchor pill buttons ('1. Overview', '2. Architecture', '3. Performance', '4. FAQ'), and the 4 corresponding scrollable documentation sections with `id` anchors and a 'Back to top' button.",
        d2c_prompt: "Reproduce Lesson 11: In-Page Navigation (`390dp` width, full-height layout at `1.0x` density) with `TutorialHeader`, table-of-contents jump pills, and anchored documentation chapters.",
    },
    TutorialScreenSpec {
        num: "13",
        short_slug: "ssr",
        canonical_stem: "12_streaming_ssr",
        title: "Lesson 12: Streaming SSR & Suspense Boundaries",
        tier: 2,
        category: "Async & Streaming Architecture",
        domain: "Server-Driven UI",
        expected_features: &["layout", "suspense", "cards"],
        steps: "capture initial.png\n",
        has_interactive_step: false,
        prev_path: Some("11_inpage_navigation"),
        next_path: Some("13_component_gallery"),
        p2c_prompt: "Build Lesson 12: Streaming SSR and Suspense at 390dp width using `TutorialHeader` (`prevPath=\"11_inpage_navigation\"`, `nextPath=\"13_component_gallery\"`). Include an intro card 'Lesson 12: Streaming SSR and Suspense', an instant shell header card, and `<Suspense>` boundary cards showing hydrated analytics metrics and progressive streaming subtrees.",
        d2c_prompt: "Reproduce Lesson 12: Streaming SSR and Suspense (`390dp` width, full-height layout at `1.0x` density) with `TutorialHeader`, instant shell card, and `<Suspense>` boundaries.",
    },
    TutorialScreenSpec {
        num: "14",
        short_slug: "gallery",
        canonical_stem: "13_component_gallery",
        title: "Lesson 13: Adaptive Component Gallery & Inspector Drawer",
        tier: 4,
        category: "Adaptive Platform Form Controls",
        domain: "Design Systems",
        expected_features: &["state", "tap", "form_controls", "drawer", "platform_adaptive"],
        steps: "capture initial.png\ntap \"Share anonymous performance metrics\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("12_streaming_ssr"),
        next_path: Some("14_offline"),
        p2c_prompt: "Build Lesson 13: Standard Components Gallery at 390dp width using `TutorialHeader` (`prevPath=\"12_streaming_ssr\"`, `nextPath=\"14_offline\"`). Showcase AetherUX's built-in adaptive components across 5 sections: (1) Interactive toggles and form controls (`Switch` for 'System notifications', `Checkbox` controls for 'Allow real-time background sync' [checked] and 'Share anonymous performance metrics' [unchecked, toggles when tapped], `Slider` for 'Output volume' at `75%`, and `SegmentedControl` for 'Sync frequency' with `['Daily', 'Weekly', 'Monthly']`); (2) Selection pickers and inputs (`Picker` for 'Subscription tier' with `['Starter', 'Professional', 'Enterprise']` and `DatePicker` for 'Deployment target date' at `2026-08-17`); (3) Progress bars (`<progress>`) vs. threshold gauges (`<meter>`) and `ActivityIndicator`; (4) Disclosure (`<details open>` / `<summary>`) and a contextual trailing `<Drawer direction=\"right\">` side sheet ('Cluster inspector') opened by tapping 'Open inspector sheet'; and (5) a responsive data `<table>` ('Regional Infrastructure Performance').",
        d2c_prompt: "Reproduce Lesson 13: Standard Components Gallery (`390dp` width, full-height layout at `1.0x` density). Tapping the 'Share anonymous performance metrics' checkbox toggles it to checked.",
    },
    TutorialScreenSpec {
        num: "15",
        short_slug: "offline",
        canonical_stem: "14_offline",
        title: "Lesson 14: Offline Resilience & Eager Cache Manifests",
        tier: 2,
        category: "Offline & Persistence",
        domain: "Mobile Architecture",
        expected_features: &["layout", "repeater", "offline"],
        steps: "capture initial.png\n",
        has_interactive_step: false,
        prev_path: Some("13_component_gallery"),
        next_path: Some("15_async_resources"),
        p2c_prompt: "Build Lesson 14: Offline Resilience and Persistence at 390dp width using `TutorialHeader` (`prevPath=\"13_component_gallery\"`, `nextPath=\"15_async_resources\"`) with `offline=\"eager\"`. Include an intro card 'Lesson 14: Offline resilience and persistence', an architecture explanation card, a 'Persisted data feed (cached layout)' info banner, and a repeater list rendering the 4 `news_feed` stories (`category`, `source`, `time`, `title`).",
        d2c_prompt: "Reproduce Lesson 14: Offline Resilience and Persistence (`390dp` width, full-height layout at `1.0x` density) with `TutorialHeader`, offline architecture cards, and the persisted `news_feed` story list.",
    },
    TutorialScreenSpec {
        num: "16",
        short_slug: "async",
        canonical_stem: "15_async_resources",
        title: "Lesson 15: Declarative Async Resources & Delta Mutations",
        tier: 4,
        category: "Async & Streaming Architecture",
        domain: "E-Commerce Inventory",
        expected_features: &["state", "tap", "async_resource", "server_action"],
        steps: "capture initial.png\ntap \"Add\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("14_offline"),
        next_path: Some("16_entities"),
        p2c_prompt: "Build Lesson 15: Async Resources and State Deltas at 390dp width using `TutorialHeader` (`prevPath=\"14_offline\"`, `nextPath=\"16_entities\"`). Bind an async resource `inventory_items` fetched from `/resources/initial_feed.json` (`entityType: \"product\"`, `staleTimeMs: 300000`) showing 3 initial products ('Coffee Maker Pro', 'Wireless Noise-Canceling Earbuds', 'Mechanical Ergonomic Keyboard'), and provide 'Reload from server', 'Add', 'Update', and 'Delete' action buttons (`/resources/delta_append.json`, `/resources/delta_update.json`, `/resources/delta_remove.json`) so tapping 'Add' appends 'Smart Watch Series 5' to the inventory list.",
        d2c_prompt: "Reproduce Lesson 15: Async Resources and Server Actions (`390dp` width, full-height layout at `1.0x` density). Tapping 'Add' dispatches `/resources/delta_append.json` and appends 'Smart Watch Series 5' to the product feed.",
    },
    TutorialScreenSpec {
        num: "17",
        short_slug: "entities",
        canonical_stem: "16_entities",
        title: "Lesson 16: Normalized Entity Arena & Optimistic Rollback",
        tier: 4,
        category: "Normalized Entity Store",
        domain: "E-Commerce Inventory",
        expected_features: &["state", "tap", "entities", "optimistic_patch"],
        steps: "capture initial.png\ntap \"+ $10\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("15_async_resources"),
        next_path: Some("17_i18n"),
        p2c_prompt: "Build Lesson 16: Normalized Entities and Optimistic Updates at 390dp width using `TutorialHeader` (`prevPath=\"15_async_resources\"`, `nextPath=\"17_i18n\"`). Hydrate the `product` entity set from `/resources/initial_feed.json`, bind a featured `product:item_1` ('Coffee Maker Pro', `$79.99`, `In Stock (14 units)`) inspector card alongside the live entity list, and provide price adjustment buttons ('- $10', '+ $10', 'Save changes', 'Discard') so tapping '+ $10' updates the draft price to `$89.99`.",
        d2c_prompt: "Reproduce Lesson 16: Normalized Entities and Optimistic Updates (`390dp` width, full-height layout at `1.0x` density). Tapping '+ $10' updates the draft price of 'Coffee Maker Pro' from `$79.99` to `$89.99` and enables the 'Discard' and 'Save changes' buttons.",
    },
    TutorialScreenSpec {
        num: "18",
        short_slug: "i18n",
        canonical_stem: "17_i18n",
        title: "Lesson 17: Internationalization (i18n), Plurals & RTL",
        tier: 4,
        category: "Internationalization & Localization",
        domain: "Global Commerce",
        expected_features: &["state", "tap", "i18n", "rtl"],
        steps: "capture initial.png\ntap \"Español\"\ncapture step_1.png\n",
        has_interactive_step: true,
        prev_path: Some("16_entities"),
        next_path: None,
        p2c_prompt: "Build Lesson 17: Internationalization (i18n) and RTL at 390dp width using `TutorialHeader` (`prevPath=\"16_entities\"`). Use the `locales/{en,es,ar,ja}.json` catalog (`useI18n` / `t(...)`, `formatNumber`, `formatDateTime`) with locale switcher buttons ('English', 'Español', 'العربية (RTL)', '日本語') and cart counter `-` / `+` buttons so tapping 'Español' switches all translated strings and formatted currency/date readouts to Spanish (`es`).",
        d2c_prompt: "Reproduce Lesson 17: Internationalization (i18n) and RTL (`390dp` width, full-height layout at `1.0x` density). Tapping 'Español' switches the active locale to `es` and updates all localized headings, pluralized cart strings, and formatted currency/date readouts.",
    },
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PromptTaskJson {
    id: String,
    slug: String,
    title: String,
    tier: u8,
    category: String,
    domain: String,
    viewport: String,
    density: f32,
    expected_features: Vec<String>,
    steps_file: String,
    expect_step_change: bool,
    prompt: String,
    canonical_stem: String,
    platform: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DesignTaskJson {
    id: String,
    slug: String,
    title: String,
    tier: u8,
    category: String,
    viewport: String,
    density: f32,
    visible_mocks: Vec<String>,
    holdout_mock: Option<String>,
    steps_file: String,
    prompt: String,
    pass_threshold_pct: f32,
    canonical_stem: String,
    platform: String,
}

pub fn find_aetherux_app_root() -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("apps/aetherux"));
        candidates.push(cwd.join("../apps/aetherux"));
    }
    if let Ok(test_srcdir) = std::env::var("TEST_SRCDIR") {
        let base = PathBuf::from(test_srcdir);
        let workspace = std::env::var("TEST_WORKSPACE").unwrap_or_else(|_| "_main".to_string());
        candidates.push(base.join(&workspace).join("apps/aetherux"));
    }
    if let Some(config) = runfile_by_suffix("apps/aetherux/aether_app_config.json") {
        candidates.extend(config.parent().map(Path::to_path_buf));
    }
    for cand in candidates {
        if cand.join("aether_app_config.json").is_file()
            && (cand.join("src/index.tsx").is_file()
                || cand.join("src/jsx/00_overview_hub.tsx").is_file())
        {
            return Ok(cand);
        }
    }
    Err("Could not locate apps/aetherux directory".to_string())
}

/// The runfile for the project-relative `suffix`, wherever the project sits in the workspace:
/// under the project's runfiles directory, else the runfiles manifest entry whose path is `suffix`
/// or ends in `/{suffix}` (in the runfiles tree when that exists, else the entry's target). A
/// directory `suffix` resolves through any manifest entry under it.
fn runfile_by_suffix(suffix: &str) -> Option<PathBuf> {
    let srcdir = std::env::var_os("TEST_SRCDIR").map(PathBuf::from);
    // `file!()` is this source's path from the workspace root; less its project-relative path, it
    // locates the project in the runfiles tree.
    let project = file!().strip_suffix("evals/tools/seed_tutorial_evals.rs").unwrap_or_default();
    if let (Some(dir), Ok(ws)) = (&srcdir, std::env::var("TEST_WORKSPACE")) {
        let path = dir.join(ws).join(project).join(suffix);
        if path.exists() {
            return Some(path);
        }
    }
    let manifest = [
        std::env::var_os("RUNFILES_DIR").map(|d| PathBuf::from(d).join("MANIFEST")),
        srcdir.as_ref().map(|d| d.join("MANIFEST")),
        std::env::current_exe()
            .ok()
            .map(|exe| PathBuf::from(format!("{}.runfiles/MANIFEST", exe.display()))),
    ]
    .into_iter()
    .flatten()
    .find_map(|p| std::fs::read_to_string(p).ok())?;
    let resolve = |key: &str| srcdir.as_ref().map(|d| d.join(key));
    let (file_suffix, dir_infix) = (format!("/{suffix}"), format!("/{suffix}/"));
    manifest.lines().find_map(|line| {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == suffix || key.ends_with(&file_suffix) {
            let target = (!value.is_empty()).then(|| PathBuf::from(value));
            return resolve(key).filter(|p| p.exists()).or(target);
        }
        let (dir_key, rest) = key.split_at(format!("/{key}").find(&dir_infix)? + suffix.len());
        resolve(dir_key)
            .filter(|d| d.is_dir())
            .or_else(|| value.strip_suffix(rest).filter(|v| !v.is_empty()).map(PathBuf::from))
    })
}

fn canonical_tsx_path(app_root: &Path, stem: &str) -> Result<PathBuf, String> {
    let jsx_candidate = app_root.join("src/jsx").join(format!("{stem}.tsx"));
    if jsx_candidate.is_file() {
        return Ok(jsx_candidate);
    }
    let src_candidate = app_root.join("src").join(format!("{stem}.tsx"));
    if src_candidate.is_file() {
        return Ok(src_candidate);
    }
    Err(format!("Missing canonical TSX file for stem `{stem}`"))
}

/// A `type "<target>" "<text>"` step from a steps script.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TypeStep {
    target: String,
    text: String,
}

/// Extracts the `type` / `input` steps from a steps script, using the same
/// `"<target>" <text>` argument grammar as `RenderSession::run_steps_script`.
fn parse_type_steps(steps: &str) -> Vec<TypeStep> {
    let unquote = |s: &str| s.trim().trim_matches('"').trim_matches('\'').to_string();
    let mut out = Vec::new();
    for line in steps.lines() {
        let line = line.trim();
        let Some(cmd) = line.split_whitespace().next() else { continue };
        if !matches!(cmd, "type" | "input") {
            continue;
        }
        let rest = line[cmd.len()..].trim();
        let parsed = if let Some(stripped) = rest.strip_prefix('"') {
            stripped
                .find('"')
                .map(|end| (stripped[..end].to_string(), unquote(&stripped[end + 1..])))
        } else {
            rest.split_once(char::is_whitespace).map(|(t, v)| (unquote(t), unquote(v)))
        };
        if let Some((target, text)) = parsed {
            out.push(TypeStep { target, text });
        }
    }
    out
}

/// How a `type` step's target identifies its input in the canonical source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputTargetKind {
    Placeholder,
    AccessibilityLabel,
}

fn source_has_attr_literal(src: &str, attr: &str, value: &str) -> bool {
    [
        format!("{attr}=\"{value}\""),
        format!("{attr}='{value}'"),
        format!("{attr}={{\"{value}\"}}"),
        format!("{attr}={{'{value}'}}"),
        format!("{attr}={{`{value}`}}"),
    ]
    .iter()
    .any(|needle| src.contains(needle.as_str()))
}

/// Classifies how `target` names an input in the canonical TSX `src`. Targets must
/// name the input the way a user or assistive technology finds it (its placeholder
/// or its accessibility label), never by its current value: a value is state, and a
/// screenshot cannot distinguish a placeholder from a value.
fn input_target_kind(src: &str, target: &str) -> Option<InputTargetKind> {
    if source_has_attr_literal(src, "placeholder", target) {
        return Some(InputTargetKind::Placeholder);
    }
    if ["aria-label", "a11yLabel", "accessibilityLabel"]
        .iter()
        .any(|attr| source_has_attr_literal(src, attr, target))
    {
        return Some(InputTargetKind::AccessibilityLabel);
    }
    None
}

/// Lints every `type` step of a screen against its canonical source and returns the
/// interaction contract sentence(s) to append to the task prompts, so a model knows
/// how the harness will find each input.
fn type_step_contract(stem: &str, steps: &str, src: &str) -> Result<String, String> {
    let mut contract = String::new();
    for step in parse_type_steps(steps) {
        match input_target_kind(src, &step.target) {
            Some(InputTargetKind::Placeholder) => contract.push_str(&format!(
                " Interaction contract: `{}` is the text input's placeholder (it starts with an empty value); typing `{}` into that input must display `{}`.",
                step.target, step.text, step.text
            )),
            Some(InputTargetKind::AccessibilityLabel) => contract.push_str(&format!(
                " Interaction contract: the text input must carry the accessibility label `{}`; typing `{}` into it must display `{}`.",
                step.target, step.text, step.text
            )),
            None => {
                return Err(format!(
                    "`{stem}` step `type \"{}\"` does not match any input's literal `placeholder` or accessibility label in the canonical source. Target inputs by placeholder or a11y label, never by value.",
                    step.target
                ))
            }
        }
    }
    Ok(contract)
}

fn compile_canonical_jsx_screen(
    app_root: &Path,
    stem: &str,
    initial_state_json: Option<&str>,
) -> Result<Vec<u8>, String> {
    let src_dir = app_root.join("src");
    let input_path = canonical_tsx_path(app_root, stem)?;
    let libraries = component_libraries_from_app_config(&src_dir);
    let mut vfs_files = preload_component_libraries(&libraries, &input_path, Some(&src_dir));
    vfs_files.extend(preload_dependencies(&input_path, Some(&src_dir))?);
    let resolver = MemoryFileResolver::new(vfs_files);
    let initial_state: Option<serde_json::Value> = match initial_state_json {
        Some(s) if !s.trim().is_empty() => {
            Some(serde_json::from_str(s).map_err(|e| format!("Invalid state JSON: {e}"))?)
        }
        _ => None,
    };
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: Some(&src_dir),
        initial_state: initial_state.as_ref(),
        component_libraries: &libraries,
    };
    let mut sink = DiagnosticSink::new();
    let compiled = compile_screen(Source::File { path: &input_path }, &resolver, &opts, &mut sink)
        .map_err(|e| {
            format!("Failed to compile {}: {e}\n{}", input_path.display(), sink.to_text())
        })?;
    if sink.total_errors > 0 {
        return Err(format!("Compiler errors in {}:\n{}", input_path.display(), sink.to_text()));
    }
    Ok(compiled.bytes)
}

fn configure_app_styles(app_root: &Path) -> Result<(), String> {
    let css_path = std::path::absolute(app_root.join("src/styles/global.css"))
        .map_err(|e| format!("Failed to resolve global.css: {e}"))?;
    let tokens_bytes = std::fs::read(app_root.join("src/styles/tokens.json"))
        .map_err(|e| format!("Failed to read tokens.json: {e}"))?;
    let bundle = aether_web_ssr::css::build_global_style_bundle(
        &[css_path.display().to_string()],
        None,
        None,
        &aether_web_ssr::AtomicStyleRegistry::default(),
        aether_web_ssr::CompilerProfile::Parity,
    );
    configure_headless_style_context(Some(bundle.proto_stylesheet.as_view()), Some(&tokens_bytes));
    Ok(())
}

/// Seeds the tutorial evaluation suite (19 P2C tasks + 19 D2C tasks) into `out_dir`
/// for the given `platform` (`Web`, `Android`, or `Ios`).
/// If `filter_substr` is `Some`, only matching screens are rendered for D2C mocks
/// (useful for fast targeted unit tests), while the full JSON manifests are written.
pub fn seed_tutorial_evals_for_platform(
    app_root: &Path,
    out_dir: &Path,
    platform: RenderPlatform,
    filter_substr: Option<&str>,
    run_inspect: bool,
) -> Result<usize, String> {
    configure_app_styles(app_root)?;

    let p2c_dir = out_dir.join("prompt_to_code");
    let p2c_steps_dir = p2c_dir.join("steps");
    let d2c_dir = out_dir.join("design_to_code");
    std::fs::create_dir_all(&p2c_steps_dir)
        .map_err(|e| format!("Failed to create {}: {e}", p2c_steps_dir.display()))?;
    std::fs::create_dir_all(&d2c_dir)
        .map_err(|e| format!("Failed to create {}: {e}", d2c_dir.display()))?;

    let platform_str = platform.as_str().to_string();
    let src_dir = app_root.join("src");
    let jsx_dir = src_dir.join("jsx");

    let mut p2c_tasks = Vec::with_capacity(TUTORIAL_SPECS.len());
    let mut d2c_tasks = Vec::with_capacity(TUTORIAL_SPECS.len());
    let mut rendered_count = 0usize;

    for spec in TUTORIAL_SPECS {
        let p2c_id = format!("tut_p2c_{}_{}", spec.num, spec.short_slug);
        let d2c_id = format!("tut_d2c_{}_{}", spec.num, spec.short_slug);
        let p2c_step_rel = format!("steps/{p2c_id}.steps.txt");
        std::fs::write(p2c_dir.join(&p2c_step_rel), spec.steps)
            .map_err(|e| format!("Failed to write {p2c_step_rel}: {e}"))?;
        let canonical_src = {
            let path = canonical_tsx_path(app_root, spec.canonical_stem)?;
            std::fs::read_to_string(&path)
                .map_err(|e| format!("Failed to read {}: {e}", path.display()))?
        };
        let contract = type_step_contract(spec.canonical_stem, spec.steps, &canonical_src)?;

        p2c_tasks.push(PromptTaskJson {
            id: p2c_id.clone(),
            slug: spec.canonical_stem.to_string(),
            title: spec.title.to_string(),
            tier: spec.tier,
            category: spec.category.to_string(),
            domain: spec.domain.to_string(),
            viewport: "390x0".to_string(),
            density: 1.0,
            expected_features: spec.expected_features.iter().map(|s| (*s).to_string()).collect(),
            steps_file: p2c_step_rel,
            expect_step_change: spec.has_interactive_step,
            prompt: format!("{}{contract}", spec.p2c_prompt),
            canonical_stem: spec.canonical_stem.to_string(),
            platform: platform_str.clone(),
        });

        let mut visible_mocks = vec!["mocks/initial.png".to_string()];
        if spec.has_interactive_step {
            visible_mocks.push("mocks/step_1.png".to_string());
        }
        d2c_tasks.push(DesignTaskJson {
            id: d2c_id.clone(),
            slug: d2c_id.clone(),
            title: spec.title.to_string(),
            tier: spec.tier,
            category: spec.category.to_string(),
            viewport: "390x0".to_string(),
            density: 1.0,
            visible_mocks,
            holdout_mock: None,
            steps_file: "steps.txt".to_string(),
            prompt: format!("{}{contract}", spec.d2c_prompt),
            pass_threshold_pct: 85.0,
            canonical_stem: spec.canonical_stem.to_string(),
            platform: platform_str.clone(),
        });

        if let Some(q) = filter_substr {
            let q_low = q.to_ascii_lowercase();
            if !p2c_id.to_ascii_lowercase().contains(&q_low)
                && !d2c_id.to_ascii_lowercase().contains(&q_low)
                && !spec.canonical_stem.to_ascii_lowercase().contains(&q_low)
            {
                continue;
            }
        }

        let task_dir = d2c_dir.join(&d2c_id);
        let mocks_dir = task_dir.join("mocks");
        let inspect_dir = task_dir.join("inspect");
        std::fs::create_dir_all(&mocks_dir)
            .map_err(|e| format!("Failed to create {}: {e}", mocks_dir.display()))?;
        std::fs::create_dir_all(&inspect_dir)
            .map_err(|e| format!("Failed to create {}: {e}", inspect_dir.display()))?;
        std::fs::write(task_dir.join("steps.txt"), spec.steps)
            .map_err(|e| format!("Failed to write steps.txt for {d2c_id}: {e}"))?;

        let initial_png = mocks_dir.join("initial.png");
        let step1_png = mocks_dir.join("step_1.png");
        let cal_md_path = inspect_dir.join("CALIBRATION.md");
        if std::env::var("AETHER_EVALS_NO_CACHE").as_deref() != Ok("1")
            && initial_png.is_file()
            && (!spec.has_interactive_step || step1_png.is_file())
            && cal_md_path.is_file()
        {
            rendered_count += 1;
            continue;
        }

        let jsx_mock = jsx_dir.join(format!("{}.mock.json", spec.canonical_stem));
        let src_mock = src_dir.join(format!("{}.mock.json", spec.canonical_stem));
        let mock_json_path = if jsx_mock.is_file() { jsx_mock } else { src_mock };
        let initial_state_json = if mock_json_path.is_file() {
            Some(
                std::fs::read_to_string(&mock_json_path)
                    .map_err(|e| format!("Failed to read {}: {e}", mock_json_path.display()))?,
            )
        } else {
            None
        };

        let pb_bytes = compile_canonical_jsx_screen(
            app_root,
            spec.canonical_stem,
            initial_state_json.as_deref(),
        )?;
        let render_opts = RenderOptions {
            width_dp: 390.0,
            height_dp: 0.0,
            density: 1.0,
            font_scale: 1.0,
            is_rtl: false,
            dark: false,
            background_argb: Some(0xFFFF_FFFF),
            assets_dir: Some(src_dir.clone()),
            initial_state_json,
            platform,
            ..RenderOptions::default()
        };
        let mut session = RenderSession::from_pb_bytes(&pb_bytes, render_opts)?;
        session.run_steps_script(spec.steps, &mocks_dir, None, None)?;

        let initial_png = mocks_dir.join("initial.png");
        let step1_png = mocks_dir.join("step_1.png");
        let calibration_md = if run_inspect {
            let mut inputs =
                InspectInputs { frame: initial_png.clone(), ..InspectInputs::default() };
            if spec.has_interactive_step && step1_png.exists() {
                inputs.states.push(("step_1".to_string(), step1_png));
            }
            let inspect_opts = InspectOptions {
                scale: Some(1.0),
                font_family: "roboto".to_string(),
                svg: Some(Arc::new(aether_render_lib::rasterize_svg_asset)),
                time_budget_ms: 800,
            };
            let inspection = inspect(&inputs, &inspect_opts)?;
            emit_markdown::to_markdown(&inspection.ir, 1600)
        } else {
            format!(
                "# Calibration Summary (`{d2c_id}`)\n- Platform: `{platform_str}`\n- Viewport: `390x0dp` (full content height)\n"
            )
        };

        std::fs::write(inspect_dir.join("CALIBRATION.md"), &calibration_md)
            .map_err(|e| format!("Failed to write CALIBRATION.md for {d2c_id}: {e}"))?;
        let spec_md = format!(
            "# {} (`{}`)\n\n- **Platform**: `{}`\n- **Viewport**: `390x0dp` (full content height) at `1.0x` density\n- **Interactive Steps**:\n```text\n{}```\n\n{}\n",
            spec.title, d2c_id, platform_str, spec.steps, calibration_md
        );
        std::fs::write(inspect_dir.join("SPEC.md"), spec_md)
            .map_err(|e| format!("Failed to write SPEC.md for {d2c_id}: {e}"))?;

        rendered_count += 1;
    }

    let p2c_json = serde_json::to_string_pretty(&p2c_tasks)
        .map_err(|e| format!("Failed to serialize prompts_tutorials_19.json: {e}"))?;
    std::fs::write(p2c_dir.join("prompts_tutorials_19.json"), format!("{p2c_json}\n"))
        .map_err(|e| format!("Failed to write prompts_tutorials_19.json: {e}"))?;

    let d2c_json = serde_json::to_string_pretty(&d2c_tasks)
        .map_err(|e| format!("Failed to serialize specs_tutorials_19.json: {e}"))?;
    std::fs::write(d2c_dir.join("specs_tutorials_19.json"), format!("{d2c_json}\n"))
        .map_err(|e| format!("Failed to write specs_tutorials_19.json: {e}"))?;

    Ok(rendered_count)
}

fn parse_platform(val: &str) -> Option<RenderPlatform> {
    match val.trim().to_ascii_lowercase().as_str() {
        "android" => Some(RenderPlatform::Android),
        "ios" | "cupertino" => Some(RenderPlatform::Ios),
        "web" => Some(RenderPlatform::Web),
        _ => None,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut out_dir = PathBuf::from("/tmp/aether_tutorial_evals");
    let mut platform = RenderPlatform::Web;
    let mut filter: Option<String> = None;
    let mut run_inspect = true;

    let mut i = 1;
    while i < args.len() {
        let arg = &args[i];
        if let Some(val) = arg.strip_prefix("--out-dir=") {
            out_dir = PathBuf::from(val);
        } else if arg == "--out-dir" {
            i += 1;
            if let Some(val) = args.get(i) {
                out_dir = PathBuf::from(val);
            }
        } else if let Some(val) = arg.strip_prefix("--platform=") {
            if let Some(p) = parse_platform(val) {
                platform = p;
            }
        } else if arg == "--platform" {
            i += 1;
            if let Some(val) = args.get(i) {
                if let Some(p) = parse_platform(val) {
                    platform = p;
                }
            }
        } else if let Some(val) = arg.strip_prefix("--filter=") {
            filter = Some(val.to_string());
        } else if arg == "--filter" {
            i += 1;
            if let Some(val) = args.get(i) {
                filter = Some(val.to_string());
            }
        } else if arg == "--no-inspect" {
            run_inspect = false;
        } else if !arg.starts_with('-') {
            out_dir = PathBuf::from(arg);
        }
        i += 1;
    }

    let app_root = match find_aetherux_app_root() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[seed_tutorial_evals Error] {e}");
            std::process::exit(1);
        }
    };

    match seed_tutorial_evals_for_platform(
        &app_root,
        &out_dir,
        platform,
        filter.as_deref(),
        run_inspect,
    ) {
        Ok(count) => {
            println!(
                "[seed_tutorial_evals] Generated {count} tutorial eval bundles (platform={}) in {}",
                platform.as_str(),
                out_dir.display()
            );
        }
        Err(err) => {
            eprintln!("[seed_tutorial_evals Error] {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quoted_and_bare_type_steps() {
        let steps =
            "capture initial.png\ntype \"Filter items\" \"Rust lang\"\ninput q hello\ntap \"Go\"\n";
        assert_eq!(
            parse_type_steps(steps),
            vec![
                TypeStep { target: "Filter items".into(), text: "Rust lang".into() },
                TypeStep { target: "q".into(), text: "hello".into() },
            ]
        );
        assert!(parse_type_steps("type \"unterminated\n").is_empty());
    }

    #[test]
    fn classifies_input_targets_by_placeholder_or_label_never_value() {
        let src = r#"<input placeholder="Search" /><input aria-label={'Email'} /><input value="Prefilled" />"#;
        assert_eq!(input_target_kind(src, "Search"), Some(InputTargetKind::Placeholder));
        assert_eq!(input_target_kind(src, "Email"), Some(InputTargetKind::AccessibilityLabel));
        assert_eq!(input_target_kind(src, "Prefilled"), None);
        assert_eq!(
            input_target_kind(src, "Sea"),
            None,
            "substring of a placeholder is not a match"
        );
    }

    #[test]
    fn type_step_contract_describes_target_or_rejects_value_targets() {
        let src = r#"<input placeholder="https://example.com" />"#;
        let ok = type_step_contract("x", "type \"https://example.com\" \"https://a.dev\"\n", src)
            .expect("placeholder target is valid");
        assert!(ok.contains("placeholder"), "{ok}");
        assert!(ok.contains("`https://a.dev`"), "{ok}");
        assert_eq!(type_step_contract("x", "capture initial.png\n", src).unwrap(), "");
        let err =
            type_step_contract("x", "type \"Prefilled\" \"v\"\n", r#"<input value="Prefilled" />"#)
                .unwrap_err();
        assert!(err.contains("never by value"), "{err}");
    }

    #[test]
    fn generates_all_19_tutorial_screens_and_verifies_interactive_step_diffs() {
        let app_root = find_aetherux_app_root().expect("locate apps/aetherux");
        let tmp_dir = std::env::temp_dir()
            .join(format!("aether_seed_tutorial_evals_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_dir);

        let count = seed_tutorial_evals_for_platform(
            &app_root,
            &tmp_dir,
            RenderPlatform::Android,
            None,
            false,
        )
        .expect("seed_tutorial_evals_for_platform should succeed");
        assert_eq!(count, 19);

        assert!(tmp_dir.join("prompt_to_code/prompts_tutorials_19.json").is_file());
        assert!(tmp_dir.join("design_to_code/specs_tutorials_19.json").is_file());

        for spec in TUTORIAL_SPECS {
            let d2c_id = format!("tut_d2c_{}_{}", spec.num, spec.short_slug);
            let task_dir = tmp_dir.join("design_to_code").join(&d2c_id);
            let initial_png = task_dir.join("mocks/initial.png");
            assert!(initial_png.is_file(), "missing initial.png for {d2c_id}");
            assert!(task_dir.join("inspect/CALIBRATION.md").is_file());
            assert!(task_dir.join("inspect/SPEC.md").is_file());
            if spec.has_interactive_step {
                let step1_png = task_dir.join("mocks/step_1.png");
                assert!(step1_png.is_file(), "missing step_1.png for {d2c_id}");
                let bytes_a = std::fs::read(&initial_png).expect("read initial.png");
                let bytes_b = std::fs::read(&step1_png).expect("read step_1.png");
                assert_ne!(
                    bytes_a, bytes_b,
                    "interactive step for {d2c_id} ({}) must produce a visual change between initial.png and step_1.png",
                    spec.steps.trim()
                );
            }
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
