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

//! CSS media queries as CEL over `sys.*`: the one parser behind `useMedia(query)` (JSX), CSS
//! `@media` blocks (the CSS transcoder) and the style linker's media inputs, so a query means
//! the same thing, and registers the same `sys.media.<hash>` state key, wherever it is written.
//!
//! Web answers a query with `matchMedia` (or a real `@media` rule) and never reaches the
//! lowering here; Android and iOS evaluate [`CompiledMediaQuery::fallback_cel`] over
//! `sys.viewportWidth`, `sys.viewportHeight` (dp, which is CSS px) and `sys.colorScheme`.

use expr_rust_proto::Expr;
use layout_rust_proto::Platform;

use crate::{classify_web_only_media_feature, WebOnlyKind};

/// The viewport width in dp (CSS px) every client publishes.
pub const KEY_SYS_VIEWPORT_WIDTH: &str = "sys.viewportWidth";
/// The viewport height in dp (CSS px) every client publishes.
pub const KEY_SYS_VIEWPORT_HEIGHT: &str = "sys.viewportHeight";
/// The device color scheme (`"dark"` / `"light"`) `prefers-color-scheme` reads.
///
/// Not `sys.theme`: that is the app's theme (`useTheme`, which the app may set), whereas
/// `prefers-color-scheme` is the device preference on the web. And the core writes this key
/// in `update_environment` immediately before it re-answers the media queries, so the answer
/// can never lag a scheme change the way a separately written host key could.
pub const KEY_SYS_COLOR_SCHEME: &str = "sys.colorScheme";
/// The canonical lowercase platform identifier (`"ios"`, `"android"`, `"web"`).
pub const KEY_SYS_PLATFORM: &str = "sys.platform";
/// The canonical lowercase host OS identifier (`"ios"`, `"android"`, `"macos"`, `"windows"`,
/// `"chromeos"`, `"linux"`).
pub const KEY_SYS_OS: &str = "sys.os";

/// Target platform sampled by [`media_environments`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaPlatform {
    #[default]
    Ios,
    Android,
    Web,
    Macos,
    Windows,
}

/// Host operating system identifier (`sys.os`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MediaOs {
    Ios,
    Android,
    Macos,
    Windows,
    Chromeos,
    Linux,
}

impl MediaOs {
    pub fn as_str(self) -> &'static str {
        match self {
            MediaOs::Ios => "ios",
            MediaOs::Android => "android",
            MediaOs::Macos => "macos",
            MediaOs::Windows => "windows",
            MediaOs::Chromeos => "chromeos",
            MediaOs::Linux => "linux",
        }
    }
}

/// Parses a lowercase or mixed-case host OS identifier into [`MediaOs`].
pub fn parse_media_os(raw: &str) -> Option<MediaOs> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ios" | "ipados" => Some(MediaOs::Ios),
        "android" => Some(MediaOs::Android),
        "macos" | "mac" | "osx" => Some(MediaOs::Macos),
        "windows" | "win" | "win32" => Some(MediaOs::Windows),
        "chromeos" | "cros" => Some(MediaOs::Chromeos),
        "linux" => Some(MediaOs::Linux),
        _ => None,
    }
}

/// One comparison inside a media query.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MediaCond {
    WidthMin(f64),
    WidthMax(f64),
    HeightMin(f64),
    HeightMax(f64),
    Dark,
    Light,
    Portrait,
    Landscape,
    PlatformIos,
    PlatformAndroid,
    PlatformWeb,
    PlatformMacos,
    PlatformWindows,
    PlatformNative,
    PlatformNotIos,
    PlatformNotAndroid,
    PlatformNotMacos,
    PlatformNotWindows,
    Os(MediaOs),
    NotOs(MediaOs),
    /// A clause no platform-neutral comparison can express. Web answers it for
    /// real through `matchMedia`; everywhere else it is false, which is what
    /// [`classify_web_only_media_feature`] tiers the consequence of.
    Never,
}

impl MediaCond {
    /// The clause's value in `env`, exactly as [`Self::to_cel`] evaluates there.
    pub fn matches(self, env: &MediaEnv) -> bool {
        match self {
            MediaCond::WidthMin(n) => env.width >= n,
            MediaCond::WidthMax(n) => env.width <= n,
            MediaCond::HeightMin(n) => env.height >= n,
            MediaCond::HeightMax(n) => env.height <= n,
            MediaCond::Dark => env.dark,
            MediaCond::Light => !env.dark,
            MediaCond::Portrait => env.height >= env.width,
            MediaCond::Landscape => env.width > env.height,
            MediaCond::PlatformIos => env.platform == MediaPlatform::Ios,
            MediaCond::PlatformAndroid => env.platform == MediaPlatform::Android,
            MediaCond::PlatformWeb => env.platform == MediaPlatform::Web,
            MediaCond::PlatformMacos => env.platform == MediaPlatform::Macos,
            MediaCond::PlatformWindows => env.platform == MediaPlatform::Windows,
            MediaCond::PlatformNative => {
                matches!(
                    env.platform,
                    MediaPlatform::Ios
                        | MediaPlatform::Android
                        | MediaPlatform::Macos
                        | MediaPlatform::Windows
                )
            }
            MediaCond::PlatformNotIos => env.platform != MediaPlatform::Ios,
            MediaCond::PlatformNotAndroid => env.platform != MediaPlatform::Android,
            MediaCond::PlatformNotMacos => env.platform != MediaPlatform::Macos,
            MediaCond::PlatformNotWindows => env.platform != MediaPlatform::Windows,
            MediaCond::Os(os) => match (env.platform, os) {
                (MediaPlatform::Ios, MediaOs::Ios) => true,
                (MediaPlatform::Android, MediaOs::Android) => true,
                (MediaPlatform::Macos, MediaOs::Macos) => true,
                (MediaPlatform::Windows, MediaOs::Windows) => true,
                _ => false,
            },
            MediaCond::NotOs(os) => match (env.platform, os) {
                (MediaPlatform::Ios, MediaOs::Ios) => false,
                (MediaPlatform::Android, MediaOs::Android) => false,
                (MediaPlatform::Macos, MediaOs::Macos) => false,
                (MediaPlatform::Windows, MediaOs::Windows) => false,
                _ => true,
            },
            MediaCond::Never => false,
        }
    }

    fn to_cel(self) -> Expr {
        match self {
            MediaCond::WidthMin(n) => {
                cel_binary("_>=_", cel_ident(KEY_SYS_VIEWPORT_WIDTH), cel_number(n))
            }
            MediaCond::WidthMax(n) => {
                cel_binary("_<=_", cel_ident(KEY_SYS_VIEWPORT_WIDTH), cel_number(n))
            }
            MediaCond::HeightMin(n) => {
                cel_binary("_>=_", cel_ident(KEY_SYS_VIEWPORT_HEIGHT), cel_number(n))
            }
            MediaCond::HeightMax(n) => {
                cel_binary("_<=_", cel_ident(KEY_SYS_VIEWPORT_HEIGHT), cel_number(n))
            }
            MediaCond::Dark => {
                cel_binary("_==_", cel_ident(KEY_SYS_COLOR_SCHEME), cel_string("dark"))
            }
            MediaCond::Light => {
                cel_binary("_!=_", cel_ident(KEY_SYS_COLOR_SCHEME), cel_string("dark"))
            }
            // Orientation is derived rather than stored: every platform already
            // publishes both viewport dimensions, so comparing them avoids adding a
            // fourth `sys.*` key that each client would have to remember to write.
            MediaCond::Portrait => cel_binary(
                "_>=_",
                cel_ident(KEY_SYS_VIEWPORT_HEIGHT),
                cel_ident(KEY_SYS_VIEWPORT_WIDTH),
            ),
            MediaCond::Landscape => cel_binary(
                "_>_",
                cel_ident(KEY_SYS_VIEWPORT_WIDTH),
                cel_ident(KEY_SYS_VIEWPORT_HEIGHT),
            ),
            MediaCond::PlatformIos => {
                cel_binary("_==_", cel_ident(KEY_SYS_PLATFORM), cel_platform(Platform::Ios))
            }
            MediaCond::PlatformAndroid => {
                cel_binary("_==_", cel_ident(KEY_SYS_PLATFORM), cel_platform(Platform::Android))
            }
            MediaCond::PlatformWeb => {
                cel_binary("_==_", cel_ident(KEY_SYS_PLATFORM), cel_platform(Platform::Web))
            }
            MediaCond::PlatformMacos => {
                cel_binary("_==_", cel_ident(KEY_SYS_PLATFORM), cel_platform(Platform::Macos))
            }
            MediaCond::PlatformWindows => {
                cel_binary("_==_", cel_ident(KEY_SYS_PLATFORM), cel_platform(Platform::Windows))
            }
            MediaCond::PlatformNative => cel_binary(
                "_||_",
                cel_binary(
                    "_||_",
                    cel_binary("_==_", cel_ident(KEY_SYS_PLATFORM), cel_platform(Platform::Ios)),
                    cel_binary(
                        "_==_",
                        cel_ident(KEY_SYS_PLATFORM),
                        cel_platform(Platform::Android),
                    ),
                ),
                cel_binary(
                    "_||_",
                    cel_binary("_==_", cel_ident(KEY_SYS_PLATFORM), cel_platform(Platform::Macos)),
                    cel_binary(
                        "_==_",
                        cel_ident(KEY_SYS_PLATFORM),
                        cel_platform(Platform::Windows),
                    ),
                ),
            ),
            MediaCond::PlatformNotIos => {
                cel_binary("_!=_", cel_ident(KEY_SYS_PLATFORM), cel_platform(Platform::Ios))
            }
            MediaCond::PlatformNotAndroid => {
                cel_binary("_!=_", cel_ident(KEY_SYS_PLATFORM), cel_platform(Platform::Android))
            }
            MediaCond::PlatformNotMacos => {
                cel_binary("_!=_", cel_ident(KEY_SYS_PLATFORM), cel_platform(Platform::Macos))
            }
            MediaCond::PlatformNotWindows => {
                cel_binary("_!=_", cel_ident(KEY_SYS_PLATFORM), cel_platform(Platform::Windows))
            }
            MediaCond::Os(os) => cel_binary("_==_", cel_ident(KEY_SYS_OS), cel_string(os.as_str())),
            MediaCond::NotOs(os) => {
                cel_binary("_!=_", cel_ident(KEY_SYS_OS), cel_string(os.as_str()))
            }
            // A clause only `matchMedia` can answer. Web never reaches this AST --
            // it evaluates the original query text -- so this is the value Android
            // and iOS see, and it is deliberately false.
            MediaCond::Never => cel_bool(false),
        }
    }
}

/// The environment a media query is evaluated in on Android and iOS.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MediaEnv {
    /// `sys.viewportWidth`, dp.
    pub width: f64,
    /// `sys.viewportHeight`, dp.
    pub height: f64,
    /// `sys.colorScheme == "dark"`.
    pub dark: bool,
    /// `sys.platform` (`"ios"`, `"android"`, `"web"`).
    pub platform: MediaPlatform,
}

/// What [`parse_media_cond`] made of one clause.
enum MediaCondClass {
    /// Expressible as a comparison over `sys.*`; every platform agrees.
    Lowerable(MediaCond),
    /// Only `matchMedia` can answer it. Carries the tier that decides whether
    /// the resulting mobile `false` is a dropped enhancement or a moved
    /// breakpoint.
    WebOnly(WebOnlyKind),
}

/// Parses one parenthesised media feature, e.g. `(min-width: 768px)`.
///
/// `None` means the text is not a media feature at all (no parentheses, no
/// feature name) -- as opposed to a feature that is real but unlowerable, which
/// comes back as [`MediaCondClass::WebOnly`].
fn parse_media_cond(raw: &str) -> Option<MediaCondClass> {
    let trimmed = raw.trim();
    let (negated, rest) = match trimmed
        .strip_prefix("not ")
        .or_else(|| trimmed.strip_prefix("not(").map(|_| &trimmed[3..]))
    {
        Some(r) => (true, r.trim()),
        None => (false, trimmed),
    };
    // A feature clause is parenthesised. Requiring that keeps stray words --
    // `useMedia("heroVideo")` -- out of the feature path so the caller can
    // report them as "not a media query" rather than as an unknown feature.
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?.trim();
    let (feature, value) = match inner.split_once(':') {
        Some((f, v)) => (f.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase()),
        None => (inner.trim().to_ascii_lowercase(), String::new()),
    };
    if feature.is_empty() {
        return None;
    }
    if negated && !matches!(feature.as_str(), "platform" | "-aether-platform" | "os" | "-aether-os")
    {
        return None;
    }

    // Lengths are accepted in `px` or as a bare number. Other CSS units are
    // deliberately not guessed at: `em` and `rem` depend on a font size the
    // compiler does not know, so a query using them keeps its real breakpoint
    // on web and is reported as divergent rather than silently compiled to the
    // wrong pixel value.
    let px = |v: &str| -> Option<f64> {
        let v = v.trim();
        v.strip_suffix("px").unwrap_or(v).trim().parse::<f64>().ok()
    };
    let length = |v: &str, make: fn(f64) -> MediaCond| -> MediaCondClass {
        match px(v) {
            Some(n) => MediaCondClass::Lowerable(make(n)),
            // The feature is a breakpoint; only its position is unknown.
            None => MediaCondClass::WebOnly(WebOnlyKind::Divergent),
        }
    };

    let lowered = match feature.as_str() {
        "min-width" => length(&value, MediaCond::WidthMin),
        "max-width" => length(&value, MediaCond::WidthMax),
        "min-height" => length(&value, MediaCond::HeightMin),
        "max-height" => length(&value, MediaCond::HeightMax),
        "prefers-color-scheme" => match value.as_str() {
            "dark" => MediaCondClass::Lowerable(MediaCond::Dark),
            "light" => MediaCondClass::Lowerable(MediaCond::Light),
            _ => MediaCondClass::WebOnly(WebOnlyKind::Additive),
        },
        "orientation" => match value.as_str() {
            "portrait" => MediaCondClass::Lowerable(MediaCond::Portrait),
            "landscape" => MediaCondClass::Lowerable(MediaCond::Landscape),
            _ => MediaCondClass::WebOnly(WebOnlyKind::Divergent),
        },
        "platform" | "-aether-platform" => match (negated, value.as_str()) {
            (false, "ios") => MediaCondClass::Lowerable(MediaCond::PlatformIos),
            (false, "android") => MediaCondClass::Lowerable(MediaCond::PlatformAndroid),
            (false, "macos" | "darwin") => MediaCondClass::Lowerable(MediaCond::PlatformMacos),
            (false, "windows" | "win32") => MediaCondClass::Lowerable(MediaCond::PlatformWindows),
            (false, "web") | (true, "native") => MediaCondClass::Lowerable(MediaCond::PlatformWeb),
            (false, "native") | (true, "web") => {
                MediaCondClass::Lowerable(MediaCond::PlatformNative)
            }
            (true, "ios") => MediaCondClass::Lowerable(MediaCond::PlatformNotIos),
            (true, "android") => MediaCondClass::Lowerable(MediaCond::PlatformNotAndroid),
            (true, "macos" | "darwin") => MediaCondClass::Lowerable(MediaCond::PlatformNotMacos),
            (true, "windows" | "win32") => MediaCondClass::Lowerable(MediaCond::PlatformNotWindows),
            _ => MediaCondClass::WebOnly(WebOnlyKind::Divergent),
        },
        "os" | "-aether-os" => match parse_media_os(&value) {
            Some(os) if negated => MediaCondClass::Lowerable(MediaCond::NotOs(os)),
            Some(os) => MediaCondClass::Lowerable(MediaCond::Os(os)),
            None => MediaCondClass::WebOnly(WebOnlyKind::Divergent),
        },
        // Anything else is a real CSS feature we do not lower. Known features
        // get their documented tier; an unrecognised one is assumed to be
        // divergent, because guessing "harmless" about a feature we have never
        // seen is the assumption that produces a silently wrong layout.
        other => MediaCondClass::WebOnly(
            classify_web_only_media_feature(other).unwrap_or(WebOnlyKind::Divergent),
        ),
    };
    Some(lowered)
}

/// A media query that compiled successfully.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledMediaQuery {
    /// The query as CSS structures it: the comma-separated groups, each a
    /// conjunction of clauses. Clauses the lowering cannot express are kept as
    /// [`MediaCond::Never`] rather than dropped, so the fallback stays *narrower*
    /// than the web's answer, never wider.
    groups: Vec<Vec<MediaCond>>,
    /// The most severe web-only tier any clause fell into, or `None` when the
    /// whole query lowers and all three platforms agree. Decides whether the
    /// caller emits an AE1054 warning, an AE1055 error, or nothing.
    pub tier: Option<WebOnlyKind>,
}

impl CompiledMediaQuery {
    /// The platform-neutral reading of the query: a boolean CEL AST over
    /// `sys.viewportWidth`, `sys.viewportHeight` and `sys.colorScheme`, OR-ing the
    /// comma groups and AND-ing the clauses inside each, exactly as CSS does.
    ///
    /// Android and iOS evaluate this whenever the environment changes; the web
    /// evaluates the original query text through `matchMedia` instead and
    /// never reaches it. It is emitted once, as `MediaQuery.fallback`, and
    /// bindings read the derived state key ([`media_query_state_key`]) rather
    /// than inlining it.
    pub fn fallback_cel(&self) -> Expr {
        self.groups
            .iter()
            .filter_map(|conds| {
                conds.iter().map(|c| c.to_cel()).reduce(|acc, c| cel_binary("_&&_", acc, c))
            })
            .reduce(|acc, group| cel_binary("_||_", acc, group))
            // `compile_media_query` never builds an empty group or an empty
            // query, so this is unreachable; `false` is the conservative
            // answer if it ever were.
            .unwrap_or_else(|| cel_bool(false))
    }

    /// The query's value on Android and iOS in `env`: what [`Self::fallback_cel`] evaluates to.
    pub fn matches(&self, env: &MediaEnv) -> bool {
        self.groups.iter().any(|conds| conds.iter().all(|c| c.matches(env)))
    }

    /// The comma groups, each a conjunction of clauses.
    pub fn groups(&self) -> &[Vec<MediaCond>] {
        &self.groups
    }
}

/// Compiles a CSS media query string into a [`CompiledMediaQuery`], or `None`
/// if the text is not a media query at all.
///
/// Clauses outside the lowerable subset do not fail the query. They compile to
/// [`MediaCond::Never`], so Android and iOS answer `false` for them, while web
/// hands the original query text to `matchMedia` and answers it exactly. The
/// returned `tier` tells the caller how much that divergence costs.
pub fn compile_media_query(query: &str) -> Option<CompiledMediaQuery> {
    let mut groups: Vec<Vec<MediaCond>> = Vec::new();
    let mut tier: Option<WebOnlyKind> = None;
    for or_part in query.split(',') {
        let lowered = or_part.trim().to_ascii_lowercase();
        if lowered.is_empty() {
            continue;
        }
        let mut conds: Vec<MediaCond> = Vec::new();
        for and_part in lowered.split(" and ") {
            let piece = and_part.trim();
            // Media *types* carry no viewport information; `screen` is the only
            // surface Aether renders to, so they are accepted and ignored.
            if piece.is_empty() || piece == "screen" || piece == "all" || piece == "only screen" {
                continue;
            }
            match parse_media_cond(piece)? {
                MediaCondClass::Lowerable(c) => conds.push(c),
                MediaCondClass::WebOnly(kind) => {
                    // Divergent outranks Additive: one moved breakpoint makes
                    // the whole query a parity problem regardless of how benign
                    // its other clauses are.
                    if kind == WebOnlyKind::Divergent || tier.is_none() {
                        tier = Some(kind);
                    }
                    conds.push(MediaCond::Never);
                }
            }
        }
        if conds.is_empty() {
            return None;
        }
        groups.push(conds);
    }
    if groups.is_empty() {
        return None;
    }
    Some(CompiledMediaQuery { groups, tier })
}

/// Whether `query` names only a media type every Aether surface is (`screen`, `all`), so its
/// rules always apply.
pub fn is_screen_media_type(query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
    matches!(q.as_str(), "screen" | "all" | "only screen" | "only all")
}

/// `query` as the CSS transcoder records it (`StyleClass.media`) and web SSR writes it back:
/// [`normalize_media_query`], which is still valid CSS once a word directly before `(` is
/// spaced off it (`and(` would be a function token). Its state key is `query`'s.
pub fn canonical_media_query(query: &str) -> String {
    let normalized = normalize_media_query(query);
    let mut out = String::with_capacity(normalized.len() + 4);
    for ch in normalized.chars() {
        if ch == '(' && out.chars().next_back().is_some_and(char::is_alphanumeric) {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

/// `query` with whitespace and case normalized out: what [`media_query_state_key`] hashes, so
/// `(min-width:768px)` and `(min-width: 768PX)` are one query.
pub fn normalize_media_query(query: &str) -> String {
    // Whitespace and case carry no meaning in a media query, so normalise them
    // out before hashing; `(min-width:768px)` and `(min-width: 768PX)` are the
    // same question and should not register twice. A space survives only where
    // it separates two words (`screen and (...)`), because there it is a token
    // boundary rather than formatting.
    let mut normalized = String::with_capacity(query.len());
    let mut pending_space = false;
    for ch in query.trim().chars() {
        if ch.is_whitespace() {
            pending_space = true;
            continue;
        }
        if pending_space
            && ch.is_alphanumeric()
            && normalized.chars().next_back().is_some_and(char::is_alphanumeric)
        {
            normalized.push(' ');
        }
        pending_space = false;
        normalized.extend(ch.to_lowercase());
    }
    normalized
}

/// The state key a media query's value is published under (`sys.media.<hash>`).
///
/// Bindings cannot inline the comparison, because the web resolves a query
/// through `matchMedia` rather than through `sys.*` arithmetic. They read this
/// key instead, and each platform populates it however it can.
///
/// Derived from the query *text*, not from the lowered encoding, and not from a
/// counter. Text means two screens asking the same question share one key and
/// one `matchMedia` registration. The encoding would be wrong: every clause the
/// lowering cannot express encodes to `never`, so `(min-resolution: 2dppx)` and
/// `(hover: none)` share an encoding while needing different answers. A counter
/// would be wrong too -- it renumbers every key below an inserted query, which
/// would churn the compiled output of an otherwise untouched screen.
pub fn media_query_state_key(query: &str) -> String {
    let normalized = normalize_media_query(query);
    // FNV-1a. Not cryptographic, and it does not need to be: a collision would
    // merge two queries, which a test over the corpus would surface loudly.
    // Chosen over a hasher from `std` because `DefaultHasher` does not promise
    // stability across releases, and this value is baked into compiled output.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in normalized.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("sys.media.{:08x}", (hash ^ (hash >> 32)) as u32)
}

/// Environments that between them give every combination of answers `queries` can take on
/// Android and iOS: a query's value only changes at its own thresholds, so one sample at each
/// threshold, two inside each interval between thresholds (so that orientation, which compares
/// the two dimensions, can go either way within it) and two beyond the ends cover every region,
/// per dimension; the samples are crossed with each other and with both color schemes. No
/// breakpoint vocabulary is assumed: the thresholds are the authored ones.
pub fn media_environments<'a>(
    queries: impl IntoIterator<Item = &'a CompiledMediaQuery>,
) -> Vec<MediaEnv> {
    let (mut widths, mut heights) = (Vec::new(), Vec::new());
    let mut orientation = false;
    let mut theme = false;
    let mut platform = false;
    for q in queries {
        for c in q.groups.iter().flatten() {
            match *c {
                MediaCond::WidthMin(n) | MediaCond::WidthMax(n) => widths.push(n),
                MediaCond::HeightMin(n) | MediaCond::HeightMax(n) => heights.push(n),
                MediaCond::Portrait | MediaCond::Landscape => orientation = true,
                MediaCond::Dark | MediaCond::Light => theme = true,
                MediaCond::PlatformIos
                | MediaCond::PlatformAndroid
                | MediaCond::PlatformWeb
                | MediaCond::PlatformMacos
                | MediaCond::PlatformWindows
                | MediaCond::PlatformNative
                | MediaCond::PlatformNotIos
                | MediaCond::PlatformNotAndroid
                | MediaCond::PlatformNotMacos
                | MediaCond::PlatformNotWindows
                | MediaCond::Os(_)
                | MediaCond::NotOs(_) => {
                    platform = true;
                }
                MediaCond::Never => {}
            }
        }
    }
    if orientation {
        // Both dimensions share the thresholds so that each pair of regions is sampled with
        // the width above the height and below it.
        let all: Vec<f64> = widths.iter().chain(&heights).copied().collect();
        widths.clone_from(&all);
        heights = all;
    }
    let ws = samples(widths, orientation);
    let hs = samples(heights, orientation);
    let schemes: &[bool] = if theme { &[false, true] } else { &[false] };
    let platforms: &[MediaPlatform] = if platform {
        &[
            MediaPlatform::Ios,
            MediaPlatform::Android,
            MediaPlatform::Web,
            MediaPlatform::Macos,
            MediaPlatform::Windows,
        ]
    } else {
        &[MediaPlatform::Ios]
    };
    let mut out = Vec::with_capacity(ws.len() * hs.len() * schemes.len() * platforms.len());
    for &width in &ws {
        for &height in &hs {
            for &dark in schemes {
                for &platform in platforms {
                    out.push(MediaEnv { width, height, dark, platform });
                }
            }
        }
    }
    out
}

/// Rewrites a CSS media query for Web SSR / browser `matchMedia` by folding
/// Aether's `(platform: ios|android|web|native)` and `not (platform: ...)`
/// clauses against `platform == "web"`. Returns `None` when every
/// comma-separated group is unsatisfied on the web (e.g. `@media (platform: ios)`).
pub fn web_media_query(query: &str) -> Option<String> {
    let lower = query.to_ascii_lowercase();
    if !lower.contains("platform") {
        return Some(query.to_string());
    }
    let mut out_groups: Vec<String> = Vec::new();
    for raw_group in query.split(',') {
        let group = raw_group.trim();
        if group.is_empty() {
            continue;
        }
        let lower_group = group.to_ascii_lowercase();
        let mut kept: Vec<&str> = Vec::new();
        let mut rejected = false;
        let mut had_web = false;
        // Split on case-insensitive ` and ` while slicing from `group`.
        let mut cursor = 0usize;
        let mut pieces: Vec<&str> = Vec::new();
        while let Some(pos) = lower_group[cursor..].find(" and ") {
            pieces.push(&group[cursor..cursor + pos]);
            cursor += pos + 5;
        }
        pieces.push(&group[cursor..]);
        for raw_piece in pieces {
            let piece = raw_piece.trim();
            let piece_lower = piece.to_ascii_lowercase();
            let (negated, rest) = if let Some(r) = piece_lower.strip_prefix("not ") {
                (true, &piece[piece.len() - r.len()..].trim())
            } else if piece_lower.starts_with("not(") {
                (true, &piece[3..].trim())
            } else {
                (false, &piece)
            };
            if let Some(inner) = rest.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
                if let Some((f, v)) = inner.split_once(':') {
                    let feat = f.trim().to_ascii_lowercase();
                    let val = v.trim().to_ascii_lowercase();
                    if feat == "platform" || feat == "-aether-platform" {
                        let matches_web = match (negated, val.as_str()) {
                            (false, "web")
                            | (
                                true,
                                "ios" | "android" | "macos" | "darwin" | "windows" | "win32"
                                | "native",
                            ) => true,
                            _ => false,
                        };
                        if matches_web {
                            had_web = true;
                        } else {
                            rejected = true;
                            break;
                        }
                        continue;
                    }
                }
            }
            kept.push(piece);
        }
        if rejected {
            continue;
        }
        if kept.is_empty() {
            if had_web {
                out_groups.push("all".to_string());
            }
        } else {
            out_groups.push(kept.join(" and "));
        }
    }
    if out_groups.is_empty() {
        None
    } else {
        Some(out_groups.join(", "))
    }
}

/// Splits a Web `@media` query into `(remaining_media_query, os_root_selector_prefix)`
/// for browser CSS emission.
///
/// Browsers do not recognize Aether's `(os: <val>)` feature inside `@media` rules,
/// and per CSS Media Queries Level 4 evaluate unknown features to `false`. This
/// function folds `(platform: ...)` via [`web_media_query`], extracts any
/// `(os: <val>)` / `not (os: <val>)` clauses into a zero-specificity
/// `:where(:root:not([data-platform])...)` selector prefix, and returns the
/// remaining standard `@media` query (or `None` when only OS/platform clauses
/// were present so no `@media` wrapper is needed).
pub fn split_web_os_media_query(query: &str) -> Option<(Option<String>, Option<String>)> {
    let web_q = web_media_query(query)?;
    let lower = web_q.to_ascii_lowercase();
    if !lower.contains("os") {
        let rem = if web_q == "all" { None } else { Some(web_q) };
        return Some((rem, None));
    }
    let mut media_groups: Vec<String> = Vec::new();
    let mut os_selectors: Vec<String> = Vec::new();
    for raw_group in web_q.split(',') {
        let group = raw_group.trim();
        if group.is_empty() {
            continue;
        }
        let lower_group = group.to_ascii_lowercase();
        let mut kept: Vec<&str> = Vec::new();
        let mut group_os_attrs = String::new();
        let mut rejected = false;
        let mut cursor = 0usize;
        let mut pieces: Vec<&str> = Vec::new();
        while let Some(pos) = lower_group[cursor..].find(" and ") {
            pieces.push(&group[cursor..cursor + pos]);
            cursor += pos + 5;
        }
        pieces.push(&group[cursor..]);
        for raw_piece in pieces {
            let piece = raw_piece.trim();
            let piece_lower = piece.to_ascii_lowercase();
            let (negated, rest) = if let Some(r) = piece_lower.strip_prefix("not ") {
                (true, &piece[piece.len() - r.len()..].trim())
            } else if piece_lower.starts_with("not(") {
                (true, &piece[3..].trim())
            } else {
                (false, &piece)
            };
            if let Some(inner) = rest.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
                if let Some((f, v)) = inner.split_once(':') {
                    let feat = f.trim().to_ascii_lowercase();
                    let val = v.trim().to_ascii_lowercase();
                    if feat == "os" || feat == "-aether-os" {
                        if let Some(os) = parse_media_os(&val) {
                            if negated {
                                group_os_attrs
                                    .push_str(&format!(":not([data-os=\"{}\"])", os.as_str()));
                            } else {
                                group_os_attrs.push_str(&format!("[data-os=\"{}\"]", os.as_str()));
                            }
                        } else if !negated {
                            rejected = true;
                            break;
                        }
                        continue;
                    }
                }
            }
            if piece != "all" {
                kept.push(piece);
            }
        }
        if rejected {
            continue;
        }
        if !group_os_attrs.is_empty() {
            os_selectors.push(format!(":root:not([data-platform]){group_os_attrs}"));
        }
        if !kept.is_empty() {
            media_groups.push(kept.join(" and "));
        }
    }
    if os_selectors.is_empty() && media_groups.is_empty() {
        return None;
    }
    let rem_media = if media_groups.is_empty() { None } else { Some(media_groups.join(", ")) };
    let os_prefix = if os_selectors.is_empty() {
        None
    } else {
        Some(format!(":where({})", os_selectors.join(", ")))
    };
    Some((rem_media, os_prefix))
}

/// Sample points for one dimension with `thresholds` (see [`media_environments`]).
fn samples(mut thresholds: Vec<f64>, two_per_region: bool) -> Vec<f64> {
    thresholds.retain(|t| t.is_finite());
    thresholds.sort_by(f64::total_cmp);
    thresholds.dedup();
    let (Some(&lo), Some(&hi)) = (thresholds.first(), thresholds.last()) else {
        return if two_per_region { vec![360.0, 720.0] } else { vec![360.0] };
    };
    let mut out = vec![lo - 2.0, lo - 1.0];
    for (i, &t) in thresholds.iter().enumerate() {
        out.push(t);
        if let Some(&next) = thresholds.get(i + 1) {
            out.push(t + (next - t) / 3.0);
            out.push(t + 2.0 * (next - t) / 3.0);
        }
    }
    out.extend([hi + 1.0, hi + 2.0]);
    // A viewport has no negative size; a region below zero cannot occur.
    out.retain(|v| *v >= 0.0);
    out
}

fn cel_ident(name: &str) -> Expr {
    let mut e = Expr::new();
    e.ident_expr_mut().set_name(name);
    e
}

fn cel_number(n: f64) -> Expr {
    let mut e = Expr::new();
    let mut c = e.const_expr_mut();
    // A finite whole number that is exactly representable as `i64` is an int literal, as the
    // JSX compiler writes it.
    if n.is_finite()
        && n.fract() == 0.0
        && (-9223372036854775808.0..9223372036854775808.0).contains(&n)
    {
        c.set_int64_value(n as i64);
    } else {
        c.set_double_value(n);
    }
    e
}

fn cel_string(s: &str) -> Expr {
    let mut e = Expr::new();
    e.const_expr_mut().set_string_value(s);
    e
}

fn cel_platform(p: Platform) -> Expr {
    let mut e = Expr::new();
    e.const_expr_mut().set_int64_value(i32::from(p) as i64);
    e
}

fn cel_bool(b: bool) -> Expr {
    let mut e = Expr::new();
    e.const_expr_mut().set_bool_value(b);
    e
}

fn cel_binary(func: &str, left: Expr, right: Expr) -> Expr {
    let mut e = Expr::new();
    let mut call = e.call_expr_mut();
    call.set_function(func);
    call.args_mut().push(left);
    call.args_mut().push(right);
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(width: f64, height: f64, dark: bool) -> MediaEnv {
        MediaEnv { width, height, dark, platform: MediaPlatform::Ios }
    }

    #[test]
    fn matches_follows_css_semantics() {
        let q = compile_media_query(
            "(min-width: 600px) and (max-width: 899px), (orientation: landscape)",
        )
        .unwrap();
        assert!(q.matches(&env(600.0, 900.0, false)));
        assert!(!q.matches(&env(599.0, 900.0, false)));
        assert!(q.matches(&env(1000.0, 500.0, false)));
        assert!(!q.matches(&env(1000.0, 1200.0, false)));
        assert_eq!(q.tier, None);
        let dark = compile_media_query("(prefers-color-scheme: dark)").unwrap();
        assert!(dark.matches(&env(1.0, 1.0, true)) && !dark.matches(&env(1.0, 1.0, false)));
        // A web-only clause is false on mobile.
        let hover = compile_media_query("(hover: hover)").unwrap();
        assert_eq!(hover.tier, Some(WebOnlyKind::Additive));
        assert!(!hover.matches(&env(1.0, 1.0, false)));
        assert!(compile_media_query("print").is_none());
    }

    #[test]
    fn environments_reach_every_combination_of_answers() {
        let qs: Vec<CompiledMediaQuery> =
            ["(min-width: 600px)", "(min-width: 900px)", "(max-width: 599px)"]
                .iter()
                .map(|q| compile_media_query(q).unwrap())
                .collect();
        let vectors: std::collections::BTreeSet<Vec<bool>> = media_environments(&qs)
            .iter()
            .map(|e| qs.iter().map(|q| q.matches(e)).collect())
            .collect();
        // Four regions: <= 599, the fractional gap between 599 and 600 (a dp width can be
        // fractional), 600..900 and >= 900.
        assert_eq!(
            vectors,
            [
                vec![false, false, true],
                vec![false, false, false],
                vec![true, false, false],
                vec![true, true, false],
            ]
            .into_iter()
            .collect()
        );
        let orient: Vec<CompiledMediaQuery> = ["(orientation: portrait)", "(min-width: 600px)"]
            .iter()
            .map(|q| compile_media_query(q).unwrap())
            .collect();
        let vectors: std::collections::BTreeSet<Vec<bool>> = media_environments(&orient)
            .iter()
            .map(|e| orient.iter().map(|q| q.matches(e)).collect())
            .collect();
        assert_eq!(vectors.len(), 4);
    }

    #[test]
    fn state_keys_ignore_formatting() {
        assert_eq!(
            media_query_state_key("(min-width:768PX)"),
            media_query_state_key("( min-width: 768px )".trim())
        );
        assert_eq!(
            normalize_media_query("Screen  and (min-width: 1px)"),
            "screen and(min-width:1px)"
        );
        let canonical = canonical_media_query("Screen  and (min-width: 1px)");
        assert_eq!(canonical, "screen and (min-width:1px)");
        assert_eq!(
            media_query_state_key(&canonical),
            media_query_state_key("screen and (min-width: 1px)")
        );
        assert!(is_screen_media_type(" only  screen "));
        assert!(!is_screen_media_type("print"));
    }

    #[test]
    fn platform_media_queries_compile_and_fold_for_web() {
        let ios = compile_media_query("(platform: ios)").unwrap();
        let android = compile_media_query("(platform: android)").unwrap();
        let web = compile_media_query("(platform: web)").unwrap();
        let native = compile_media_query("(platform: native)").unwrap();
        let not_ios = compile_media_query("not (platform: ios)").unwrap();
        assert_eq!(ios.tier, None);
        assert_eq!(android.tier, None);
        assert_eq!(web.tier, None);
        assert_eq!(native.tier, None);
        assert_eq!(not_ios.tier, None);
        let env_ios =
            MediaEnv { width: 390.0, height: 844.0, dark: false, platform: MediaPlatform::Ios };
        let env_and =
            MediaEnv { width: 390.0, height: 844.0, dark: false, platform: MediaPlatform::Android };
        let env_web =
            MediaEnv { width: 1280.0, height: 800.0, dark: false, platform: MediaPlatform::Web };
        assert!(ios.matches(&env_ios) && !ios.matches(&env_and) && !ios.matches(&env_web));
        assert!(android.matches(&env_and) && !android.matches(&env_ios));
        assert!(web.matches(&env_web) && !web.matches(&env_ios));
        assert!(native.matches(&env_ios) && native.matches(&env_and) && !native.matches(&env_web));
        assert!(
            !not_ios.matches(&env_ios) && not_ios.matches(&env_and) && not_ios.matches(&env_web)
        );
        assert_eq!(web_media_query("(platform: ios)"), None);
        assert_eq!(web_media_query("(platform: android)"), None);
        assert_eq!(web_media_query("(platform: native)"), None);
        assert_eq!(web_media_query("not (platform: web)"), None);
        assert_eq!(web_media_query("(platform: web)"), Some("all".to_string()));
        assert_eq!(web_media_query("not (platform: ios)"), Some("all".to_string()));
        assert_eq!(
            web_media_query("(platform: web) and (min-width: 768px)"),
            Some("(min-width: 768px)".to_string())
        );
    }

    #[test]
    fn os_media_queries_compile_and_split_for_web_css() {
        let ios = compile_media_query("(os: ios)").unwrap();
        let macos = compile_media_query("(os: macos)").unwrap();
        let not_ios = compile_media_query("not (os: ios)").unwrap();
        assert_eq!(ios.tier, None);
        assert_eq!(macos.tier, None);
        assert_eq!(not_ios.tier, None);
        let env_ios =
            MediaEnv { width: 390.0, height: 844.0, dark: false, platform: MediaPlatform::Ios };
        let env_and =
            MediaEnv { width: 390.0, height: 844.0, dark: false, platform: MediaPlatform::Android };
        assert!(ios.matches(&env_ios) && !ios.matches(&env_and));
        assert!(!macos.matches(&env_ios) && !macos.matches(&env_and));
        assert!(!not_ios.matches(&env_ios) && not_ios.matches(&env_and));

        assert_eq!(
            split_web_os_media_query("(os: ios)"),
            Some((None, Some(":where(:root:not([data-platform])[data-os=\"ios\"])".to_string())))
        );
        assert_eq!(
            split_web_os_media_query("(os: macos) and (min-width: 768px)"),
            Some((
                Some("(min-width: 768px)".to_string()),
                Some(":where(:root:not([data-platform])[data-os=\"macos\"])".to_string())
            ))
        );
        assert_eq!(
            split_web_os_media_query("(os: ios), (os: macos)"),
            Some((
                None,
                Some(
                    ":where(:root:not([data-platform])[data-os=\"ios\"], :root:not([data-platform])[data-os=\"macos\"])"
                        .to_string()
                )
            ))
        );
        assert_eq!(
            split_web_os_media_query("not (os: ios)"),
            Some((
                None,
                Some(":where(:root:not([data-platform]):not([data-os=\"ios\"]))".to_string())
            ))
        );
    }
}
