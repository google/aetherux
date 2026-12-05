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

//! Media controls: `useVideo` / `useAudio` handles, media elements, and the
//! `media` namespace (`media.play(ref)`), lowered to `MEDIA_CONTROL` with
//! static or CEL arguments. Split out of `commands.rs`, like `dialog.rs`.

use super::commands::{Arm, BoolOrCel, NumberOrCel, TextOrCel};
use super::*;
use layout_rust_proto::{MediaBackgroundPolicy, MediaPipPolicy};

impl<'a> Lowerer<'a> {
    /// Media controls on a media instance, element or the `media` namespace
    /// (`media.play(ref)`, whose first argument is the target).
    pub(super) fn lower_media_control(
        &mut self,
        mem: &'a MemberExpression<'a>,
        call: &'a CallExpression<'a>,
        path: &[&str],
        method: &str,
    ) -> Arm {
        let (target, arg_offset) = if matches!(path, ["media", _] | ["Aether", "media", _]) {
            let tid = call
                .arguments
                .first()
                .and_then(|a| a.as_expression())
                .and_then(|e| self.extract_target_node_id_or_expr(e));
            (tid, 1)
        } else {
            (self.extract_member_target_node_id_or_expr(mem.object()), 0)
        };
        let Some(target) = target else {
            return Arm::Pass;
        };
        if matches!(&target, TextOrCel::Static(id) if id.is_empty()) {
            return Arm::Pass;
        }
        Arm::Done(self.media_control_command(
            target,
            method,
            call.arguments.get(arg_offset).and_then(|a| a.as_expression()),
        ))
    }

    /// One media control of `target`, with its argument where it takes one.
    fn media_control_command(
        &mut self,
        target: TextOrCel,
        method: &str,
        arg: Option<&'a Expression<'a>>,
    ) -> Option<Command> {
        let mut mc = MediaControlParams::new();
        match target {
            TextOrCel::Static(id) => mc.set_target_node_id(&id),
            TextOrCel::Cel(expr) => mc.set_target_node_id_expr(expr),
        }
        match method {
            "play" => mc.set_command(MediaCommand::Play),
            "pause" => mc.set_command(MediaCommand::Pause),
            "stop" => mc.set_command(MediaCommand::Stop),
            "togglePlay" => mc.set_command(MediaCommand::TogglePlay),
            "toggleMute" => mc.set_command(MediaCommand::ToggleMute),
            "enterFullscreen" | "requestFullscreen" => {
                mc.set_command(MediaCommand::EnterFullscreen)
            }
            "exitFullscreen" => mc.set_command(MediaCommand::ExitFullscreen),
            "toggleFullscreen" => mc.set_command(MediaCommand::ToggleFullscreen),
            "seek" | "seekBy" => {
                mc.set_command(if method == "seekBy" {
                    MediaCommand::SeekRelative
                } else {
                    MediaCommand::Seek
                });
                if let Some(arg) = arg {
                    match self.number_or_cel_or_refuse(arg, "The seek position")? {
                        NumberOrCel::Static(v) => mc.set_seek_time_seconds(v as f32),
                        NumberOrCel::Cel(expr) => mc.set_seek_time_seconds_expr(expr),
                    }
                }
            }
            "setMuted" => {
                mc.set_command(MediaCommand::SetMuted);
                if let Some(arg) = arg {
                    match self.bool_or_cel_or_refuse(arg, "The muted flag")? {
                        BoolOrCel::Static(b) => mc.set_muted(b),
                        BoolOrCel::Cel(expr) => mc.set_muted_expr(expr),
                    }
                }
            }
            "setVolume" => {
                mc.set_command(MediaCommand::SetVolume);
                if let Some(arg) = arg {
                    match self.number_or_cel_or_refuse(arg, "The volume")? {
                        NumberOrCel::Static(v) => mc.set_volume(v as f32),
                        NumberOrCel::Cel(expr) => mc.set_volume_expr(expr),
                    }
                }
            }
            "setPlaybackRate" => {
                mc.set_command(MediaCommand::SetPlaybackRate);
                if let Some(arg) = arg {
                    match self.number_or_cel_or_refuse(arg, "The playback rate")? {
                        NumberOrCel::Static(v) => mc.set_playback_rate(v as f32),
                        NumberOrCel::Cel(expr) => mc.set_playback_rate_expr(expr),
                    }
                }
            }
            "enterPip" | "requestPictureInPicture" => mc.set_command(MediaCommand::EnterPip),
            "exitPip" | "exitPictureInPicture" => mc.set_command(MediaCommand::ExitPip),
            "requestRemotePlayback" => mc.set_command(MediaCommand::RequestRemotePlayback),
            _ => {}
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::MediaControl);
        cmd.set_media_control_params(mc);
        Some(cmd)
    }

    /// The media-session attributes of a VIDEO / AUDIO / MediaPlayer node
    /// (STATE_SEMANTICS.md §23): `mediaSession={{title, artist, album, artwork,
    /// duration}}`, `background="none" | "audio"`, `pip="none" | "manual" |
    /// "auto"` (or `pipEnabled`), and `remotePlayback` / `disableRemotePlayback`.
    /// Returns false for any other name.
    pub(super) fn apply_media_session_attribute(
        &mut self,
        node: &mut UINodeMut<'_>,
        name: &str,
        val_opt: Option<&'a JSXAttributeValue<'a>>,
        span_start: u32,
    ) -> bool {
        match name {
            "mediaSession" => self.apply_media_session_metadata(node, val_opt, span_start),
            "background" => {
                if let Some(v) = self.static_media_attr(node, name, val_opt, span_start) {
                    match v.as_str() {
                        "audio" | "true" => {
                            node.set_media_background(MediaBackgroundPolicy::Audio);
                            self.check_media_capability(MediaAsk::BackgroundAudio, span_start);
                        }
                        "none" | "false" => {
                            node.set_media_background(MediaBackgroundPolicy::Unspecified)
                        }
                        other => self.report_unknown_attribute_value(
                            node,
                            name,
                            other,
                            "none and audio",
                            span_start,
                        ),
                    }
                }
            }
            "pip" => {
                if let Some(v) = self.static_media_attr(node, name, val_opt, span_start) {
                    let policy = match v.as_str() {
                        "manual" | "true" => MediaPipPolicy::Manual,
                        "auto" => MediaPipPolicy::Auto,
                        "none" | "false" => MediaPipPolicy::Unspecified,
                        other => {
                            self.report_unknown_attribute_value(
                                node,
                                name,
                                other,
                                "none, manual and auto",
                                span_start,
                            );
                            return true;
                        }
                    };
                    if !is_video_like_media_node(node.as_view())
                        && policy != MediaPipPolicy::Unspecified
                    {
                        self.report_unknown_attribute_value(
                            node,
                            name,
                            &v,
                            "none (only a <Video> enters picture-in-picture)",
                            span_start,
                        );
                        return true;
                    }
                    node.set_media_pip(policy);
                    if node.r#type() == NodeType::NativeView {
                        let mut lv = LiteralValue::new();
                        lv.set_bool_value(policy != MediaPipPolicy::Unspecified);
                        node.component_props_mut().insert("pipEnabled", lv);
                    }
                    if policy != MediaPipPolicy::Unspecified {
                        self.check_media_capability(MediaAsk::Pip, span_start);
                    }
                }
            }
            "pipEnabled" if is_video_like_media_node(node.as_view()) => {
                if let Some(v) = self.static_media_attr(node, name, val_opt, span_start) {
                    let on = attr_bool(&v);
                    let policy =
                        if on { MediaPipPolicy::Manual } else { MediaPipPolicy::Unspecified };
                    node.set_media_pip(policy);
                    if node.r#type() == NodeType::NativeView {
                        let mut lv = LiteralValue::new();
                        lv.set_bool_value(on);
                        node.component_props_mut().insert("pipEnabled", lv);
                    }
                    if on {
                        self.check_media_capability(MediaAsk::Pip, span_start);
                    }
                }
            }
            "remotePlayback" | "disableRemotePlayback" => {
                if let Some(v) = self.static_media_attr(node, name, val_opt, span_start) {
                    let on = attr_bool(&v) == (name == "remotePlayback");
                    node.set_media_remote_playback(on);
                    if node.r#type() == NodeType::NativeView {
                        let mut lv = LiteralValue::new();
                        lv.set_bool_value(on);
                        node.component_props_mut().insert("remotePlayback", lv);
                    }
                    if on {
                        self.check_media_capability(MediaAsk::RemotePlayback, span_start);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// The static text of a media policy attribute (a bare attribute is
    /// `"true"`), or `None` after AE1097 when it is computed at runtime.
    fn static_media_attr(
        &mut self,
        node: &UINodeMut<'_>,
        name: &str,
        val_opt: Option<&'a JSXAttributeValue<'a>>,
        span_start: u32,
    ) -> Option<String> {
        let text = match val_opt {
            None => Some("true".to_string()),
            Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.trim().to_string()),
            Some(JSXAttributeValue::ExpressionContainer(c)) => c
                .expression
                .as_expression()
                .and_then(|e| self.extract_static_expr_value(e))
                .map(|s| s.trim().to_string()),
            _ => None,
        };
        if text.is_none() {
            self.report_media_attribute_not_static(
                node,
                format!(
                    "`{name}` must be a static value: it compiles to a typed field that clients clamp to the app's `media` policy, so it cannot be bound."
                ),
                "Write the value literally (`pip=\"auto\"`), or render two players and choose between them with a condition.",
                span_start,
            );
        }
        text
    }

    /// `mediaSession={{ title, artist, album, artwork, duration }}`: each
    /// static field is written to `media_session`, each dynamic one becomes a
    /// `mediaSession.<field>` binding. The message is always present, so a
    /// node whose fields are all bound still may own the session.
    fn apply_media_session_metadata(
        &mut self,
        node: &mut UINodeMut<'_>,
        val_opt: Option<&'a JSXAttributeValue<'a>>,
        span_start: u32,
    ) {
        let obj = match val_opt {
            Some(JSXAttributeValue::ExpressionContainer(c)) => {
                match c.expression.as_expression().map(|e| e.without_parentheses()) {
                    Some(Expression::ObjectExpression(obj)) => Some(&**obj),
                    _ => None,
                }
            }
            _ => None,
        };
        let Some(obj) = obj else {
            self.report_media_attribute_not_static(
                node,
                "`mediaSession` must be an object literal (`mediaSession={{ title: video.title, artist: video.channel }}`): each field compiles to `media_session` or to its own binding.".to_string(),
                "Spell the fields out in an object literal; each value may be any expression.",
                span_start,
            );
            return;
        };
        let _ = node.media_session_mut();
        for prop in &obj.properties {
            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                self.report_media_attribute_not_static(
                    node,
                    "`mediaSession` cannot spread another object: each field compiles to `media_session` or to its own binding.".to_string(),
                    "Spell the fields out: `mediaSession={{ title: meta.title, artist: meta.artist }}`.",
                    span_start,
                );
                continue;
            };
            let Some(key) = p.key.static_name() else { continue };
            let field = match key.as_ref() {
                "title" => "title",
                "artist" | "channel" => "artist",
                "album" => "album",
                "artwork" | "artworkUrl" | "artwork_url" | "poster" | "thumbnail" => "artwork",
                "duration" | "durationSeconds" | "duration_seconds" => "duration",
                other => {
                    let other = format!("mediaSession.{other}");
                    self.report_unknown_attribute_value(
                        node,
                        "mediaSession",
                        &other,
                        "title, artist, album, artwork and duration",
                        p.span.start,
                    );
                    continue;
                }
            };
            match self.extract_static_expr_value(&p.value) {
                Some(text) => {
                    let mut meta = node.media_session_mut();
                    match field {
                        "title" => meta.set_title(&*text),
                        "artist" => meta.set_artist(&*text),
                        "album" => meta.set_album(&*text),
                        "artwork" => meta.set_artwork_url(&*text),
                        _ => match text.trim().parse::<f32>() {
                            Ok(d) if d.is_finite() && d >= 0.0 => meta.set_duration_seconds(d),
                            _ => {
                                drop(meta);
                                self.report_unknown_attribute_value(
                                    node,
                                    "mediaSession.duration",
                                    &text,
                                    "a number of seconds (0 for live or unknown)",
                                    p.span.start,
                                );
                            }
                        },
                    }
                }
                None => {
                    let cel = self.to_proto_cel(&p.value);
                    push_binding(node, &format!("mediaSession.{field}"), cel);
                }
            }
        }
    }

    fn report_media_attribute_not_static(
        &mut self,
        node: &UINodeMut<'_>,
        message: String,
        fix: &str,
        span_start: u32,
    ) {
        let mut diag = AetherDiagnostic::error_code(
            DiagnosticCode::MediaAttributeNotStatic,
            message,
            self.walk.file_path.to_string_lossy().to_string(),
        )
        .with_explanation(
            "Media session fields (STATE_SEMANTICS.md §23) compile to typed `UINode` fields that the bundler and every client clamp to the app's `media` policy.",
        )
        .with_suggested_fix(fix)
        .with_span(self.resolve_source_span(span_start as usize, 0));
        let id = node.id().to_string();
        if !id.is_empty() {
            diag = diag.with_node_id(id);
        }
        self.sink.push(diag);
    }

    /// AE2116 (a warning, once per capability and screen) when the app's
    /// `aether_app_config.json` does not enable what a node asks for. Says
    /// nothing without a config, or with a malformed `media` (the bundler
    /// reports that).
    fn check_media_capability(&mut self, ask: MediaAsk, span_start: u32) {
        let Some((path, config)) = self.app_config() else { return };
        let Ok(policy) = aether_common::media::MediaPolicy::from_app_config(&config) else {
            return;
        };
        let (enabled, what, key) = match ask {
            MediaAsk::BackgroundAudio => {
                (policy.background_audio, "background=\"audio\"", "\"background_audio\": true")
            }
            MediaAsk::Pip => (policy.pip, "pip", "\"pip\": true"),
            MediaAsk::RemotePlayback => (
                !policy.remote_playback.is_empty(),
                "remotePlayback",
                "\"remote_playback\": [\"airplay\", \"web\"]",
            ),
        };
        if enabled {
            return;
        }
        let diag = AetherDiagnostic::warning_code(
            DiagnosticCode::MediaCapabilityNotEnabled,
            format!(
                "`{what}` is used, but `media` in {path} does not enable it, so every client ignores it."
            ),
            self.walk.file_path.to_string_lossy().to_string(),
        )
        .with_explanation(
            "Background audio, picture-in-picture and remote playback are app capabilities: the `media` section of `aether_app_config.json` opts in, the bundler writes the platform manifests from it, and clients clamp each node to it (STATE_SEMANTICS.md §23).",
        )
        .with_suggested_fix(format!("Add `{key}` under `\"media\"` in `aether_app_config.json`."))
        .with_span(self.resolve_source_span(span_start as usize, 0));
        self.push_diagnostic_once(diag);
    }
}

/// What a media attribute asks the app's `media` policy for (AE2116).
#[derive(Clone, Copy)]
enum MediaAsk {
    BackgroundAudio,
    Pip,
    RemotePlayback,
}

/// Whether `node` is a `<Video>`, `<Audio>`, or a media native view (manifest `media`).
pub(super) fn is_media_node(node: UINodeView<'_>) -> bool {
    matches!(node.r#type(), NodeType::Video | NodeType::Audio) || is_media_native_view(node)
}

/// Whether `node` is a video-capable media node (`<Video>` or a media native view).
pub(super) fn is_video_like_media_node(node: UINodeView<'_>) -> bool {
    node.r#type() == NodeType::Video || is_media_native_view(node)
}

/// Whether `node` is a native view whose package declares `"media": true`.
fn is_media_native_view(node: UINodeView<'_>) -> bool {
    node.r#type() == NodeType::NativeView
        && node.custom_type().to_str().is_ok_and(|c| {
            aether_web_ssr::native_views::native_view_schema(c).is_some_and(|s| s.media)
        })
}
