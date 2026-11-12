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

//! Media, links, and native extension views.

use super::{dart_quote, Arg, Call, Ex, Lowered};
use crate::syntax::Kind;

/// `SvgPicture.network(url)` / `.asset(path)` (flutter_svg) -> the internal
/// `SvgImage.network(url)` / `SvgImage.asset(path)` (an `<img>` the platforms decode as SVG),
/// and `SvgPicture.string('<svg ...>')` -> an `SvgImage.network` of a base64 `data:` URL.
/// `semanticsLabel` is `Image`'s `semanticLabel`; `colorFilter`, `placeholderBuilder`,
/// `headers`, and `package` have no `<img>` meaning.
pub(super) fn svg_picture(call: &Call) -> Lowered {
    let unsupported = |message: String| Lowered::Unsupported { code: "AE2011", message };
    let ctor = call.ctor.as_deref().unwrap_or("");
    let Some(source) = call.positional() else {
        return unsupported(format!(
            "`{}(...)` needs the SVG's URL, path, or markup",
            call.callee()
        ));
    };
    let (target, url) = match ctor {
        "network" => ("SvgImage.network", source.text().to_string()),
        "asset" => ("SvgImage.asset", source.text().to_string()),
        "string" => {
            let Some(svg) = source.string_lit() else {
                return unsupported(
                    "`SvgPicture.string(...)` needs the SVG markup as a string literal".to_string(),
                );
            };
            ("SvgImage.network", dart_quote(&format!("data:image/svg+xml;base64,{}", base64(svg))))
        }
        _ => {
            return unsupported(format!(
                "`{}(...)` cannot be lowered; use `SvgPicture.network`, `.asset`, or `.string`",
                call.callee()
            ))
        }
    };
    let mut args = vec![Arg::positional(url)];
    for a in call.args.iter().filter(|a| a.name.is_some()) {
        match a.name.as_deref() {
            Some("semanticsLabel") => args.push(Arg::named("semanticLabel", a.value.text())),
            Some("width" | "height" | "fit" | "alignment" | "matchTextDirection" | "key") => {
                args.push(a.clone())
            }
            _ => {}
        }
    }
    let rendered: Vec<String> = args.iter().map(Arg::render).collect();
    Lowered::Replace(format!("{target}({})", rendered.join(", ")))
}

/// Standard base64 (RFC 4648, padded).
pub(super) fn base64(text: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
}

/// `Link(uri: Uri.parse(u), target: LinkTarget.blank, builder: (context, followLink) =>
/// TextButton(onPressed: followLink, child: label))` (package:url_launcher) -> an anchor
/// `Link(href: u, target: '_blank', child: label)`.
pub(super) fn url_launcher_link(call: &Call) -> Lowered {
    if call.ctor.is_some() || call.named("href").is_some() {
        return Lowered::Keep;
    }
    let (Some(uri), Some(builder)) = (call.named("uri"), call.named("builder")) else {
        return Lowered::unsupported("`Link` needs `uri:` and `builder:` to lower to a link");
    };
    let u = uri.text();
    let href = u.strip_prefix("Uri.parse(").and_then(|r| r.strip_suffix(')')).unwrap_or(u).trim();
    // The builder's returned widget's `child:` is the link label.
    let Some(body) = builder.arrow_body() else {
        return Lowered::unsupported(
            "`Link(builder:)` must be an arrow function, `(context, followLink) => ...`",
        );
    };
    let label = body
        .call()
        .and_then(|w| w.named("child").map(|c| c.text().to_string()))
        .unwrap_or_else(|| body.text().to_string());
    let mut args = vec![Arg::named("href", href)];
    if call.named("target").is_some_and(|t| t.text().ends_with("blank")) {
        args.push(Arg::named("target", "'_blank'"));
    }
    args.push(Arg::named("child", label));
    Lowered::Replace(Call::new("Link", args).render())
}

fn quote_num(t: &str) -> String {
    let t = t.trim();
    if t.starts_with('\'') || t.starts_with('"') {
        t.to_string()
    } else {
        format!("'{t}'")
    }
}

/// `NativeMapView(latitude: 37.4, longitude: -122.1, zoom: 12)` -> string attributes, sized to
/// fill its box unless it has a `width:`.
pub(super) fn native_map_view(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let mut args = Vec::new();
    let mut changed = false;
    for a in &call.args {
        match a.name.as_deref() {
            Some(n @ ("latitude" | "longitude" | "zoom")) => {
                let q = quote_num(a.value.text());
                changed |= q != a.value.text();
                args.push(Arg::named(n, q));
            }
            _ => args.push(a.clone()),
        }
    }
    if call.named("width").is_none() {
        changed = true;
        let at =
            args.iter().position(|a| a.name.as_deref() == Some("fallback")).unwrap_or(args.len());
        args.insert(at, Arg::named("width", "'100%'"));
        args.insert(at + 1, Arg::named("height", "'100%'"));
    }
    if !changed {
        return Lowered::Keep;
    }
    Lowered::Replace(Call::new("NativeMapView", args).render())
}

/// `ThreeLive(autoRotate: true)` -> `autoRotate: 'true'`.
pub(super) fn three_live(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let mut out = call.clone();
    let mut changed = false;
    for a in &mut out.args {
        if a.name.as_deref() == Some("autoRotate") && matches!(a.value.text(), "true" | "false") {
            let quoted = format!("'{}'", a.value.text());
            *a = Arg::named("autoRotate", quoted);
            changed = true;
        }
    }
    if !changed {
        return Lowered::Keep;
    }
    Lowered::Replace(out.render())
}

/// `MediaMetadata(title: t, artist: a, album: b, artUri: Uri.parse(u))` -> the
/// `mediaSession` map `{'title': t, 'artist': a, 'album': b, 'artwork': u}`.
fn media_metadata_map(e: &Ex) -> Option<String> {
    let call = e.find_call("MediaMetadata")?;
    let mut entries = Vec::new();
    for a in call.args {
        let v = a.value.text();
        match a.name.as_deref() {
            Some(n @ ("title" | "artist" | "album" | "duration")) => {
                entries.push(format!("'{n}': {v}"))
            }
            Some("artUri" | "artwork") => {
                let url = v
                    .strip_prefix("Uri.parse(")
                    .and_then(|x| x.strip_suffix(')'))
                    .unwrap_or(v)
                    .trim();
                entries.push(format!("'artwork': {url}"));
            }
            _ => {}
        }
    }
    (!entries.is_empty()).then(|| format!("{{{}}}", entries.join(", ")))
}

/// `VideoView(url:, posterUrl:, showControls:, controller:, mediaMetadata:, ...)` /
/// `AudioView(...)` -> `VideoPlayer(src:, poster:, controls:, id:, mediaSession:, ...)` /
/// `AudioPlayer(...)`: media sessions, background playback, picture-in-picture, and remote
/// playback (STATE_SEMANTICS.md §23).
pub(super) fn media_view(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let to = if call.name == "VideoView" { "VideoPlayer" } else { "AudioPlayer" };
    let mut args = Vec::new();
    for a in &call.args {
        let v = a.value.text();
        match a.name.as_deref() {
            Some("url") => args.push(Arg::named("src", v)),
            Some("posterUrl") => args.push(Arg::named("poster", v)),
            Some("showControls") => args.push(Arg::named("controls", v)),
            Some("controller") => {
                args.push(Arg::named("id", format!("'{}'", v.trim_start_matches('_'))))
            }
            Some("mediaMetadata") => {
                if let Some(meta) = media_metadata_map(&a.value) {
                    args.push(Arg::named("mediaSession", meta));
                }
            }
            Some("allowBackgroundPlayback") => args.push(Arg::named(
                "background",
                format!("'{}'", if v == "true" { "audio" } else { "none" }),
            )),
            Some("pictureInPicture") => args.push(Arg::named(
                "pip",
                format!("'{}'", v.rsplit('.').next().unwrap_or(v).replace("disabled", "none")),
            )),
            Some("allowRemotePlayback") => args.push(Arg::named("remotePlayback", v)),
            Some("preload") => {
                args.push(Arg::named("preload", format!("'{}'", v.rsplit('.').next().unwrap_or(v))))
            }
            _ => args.push(a.clone()),
        }
    }
    Lowered::Replace(Call::new(to, args).render())
}

/// `Lottie.network(url, repeat: r, animate: a, errorBuilder: (c, e, s) => fallback)` ->
/// `Lottie(url:, playbackState:, loop:, fallback:)`.
pub(super) fn lottie(call: &Call) -> Lowered {
    let Some(ctor) = call.ctor.as_deref() else { return Lowered::Keep };
    if !matches!(ctor, "network" | "asset") {
        return Lowered::unsupported(format!(
            "`Lottie.{ctor}` cannot be lowered; use `Lottie.network` or `Lottie.asset`"
        ));
    }
    let Some(url) = call.positional() else {
        return Lowered::unsupported(format!("`Lottie.{ctor}(...)` needs the animation's URL"));
    };
    let mut args = vec![Arg::named("url", url.text())];
    let animate = call.named("animate").map(|a| a.text() != "false").unwrap_or(true);
    args.push(Arg::named(
        "playbackState",
        format!("'{}'", if animate { "playing" } else { "paused" }),
    ));
    if let Some(r) = call.named("repeat") {
        args.push(Arg::named("loop", r.text()));
    }
    if let Some(fallback) = call.named("errorBuilder").and_then(Ex::arrow_body) {
        args.push(Arg::named("fallback", fallback.text()));
    }
    Lowered::Replace(Call::new("Lottie", args).render())
}

/// `WebViewWidget(controller: WebViewController()..loadHtmlString(html))` -> the sandboxed
/// `HtmlElementView(srcDoc: html)`.
pub(super) fn web_view(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let unsupported = || {
        Lowered::unsupported(
            "`WebViewWidget(controller:)` must be `WebViewController()..loadHtmlString(html)`",
        )
    };
    let Some(ctrl) = call.named("controller") else { return unsupported() };
    let Kind::Group { tag: "cascade", children } = &ctrl.node().kind else {
        return unsupported();
    };
    let html = children.iter().skip(1).find_map(|section| {
        let (callee, args) = section.call()?;
        if callee.ident() != Some("loadHtmlString") || args.is_empty() {
            return None;
        }
        let start = args.first()?.range.start;
        let end = args.last()?.range.end;
        Some(ctrl.code().text(&(start..end)).to_string())
    });
    let Some(html) = html else { return unsupported() };
    let mut args = vec![Arg::named("srcDoc", html)];
    if let Some(k) = call.named("key") {
        args.insert(0, Arg::named("key", k.text()));
    }
    Lowered::Replace(Call::new("HtmlElementView", args).render())
}
