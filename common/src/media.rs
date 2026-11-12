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

//! The media capabilities an app opts into: the top-level `media` section of
//! `aether_app_config.json` (`conformance/STATE_SEMANTICS.md` §23).
//!
//! ```json
//! "media": {
//!   "background_audio": true,
//!   "pip": true,
//!   "remote_playback": ["airplay", "web", "cast"],
//!   "cast_receiver_app_id": "CC1AD845"
//! }
//! ```
//!
//! - `background_audio`: the media session owner may keep playing audio when the app goes to the
//!   background (`MEDIA_BACKGROUND_POLICY_AUDIO`). The bundler enables the Android foreground
//!   service and adds `UIBackgroundModes: audio` to the iOS `Info.plist`.
//! - `pip`: video nodes may enter picture-in-picture (`media_pip`).
//! - `remote_playback`: the routes `media_remote_playback` may use. `"airplay"` (iOS, Safari) and
//!   `"web"` (the browser's Remote Playback API) cost nothing; `"cast"` links the opt-in Cast
//!   modules, and only when a node actually uses remote playback.
//! - `cast_receiver_app_id`: the Cast receiver; omitted is the Default Media Receiver. Only with
//!   `"cast"`.
//!
//! Everything defaults off: a node's `media_background`, `media_pip` and `media_remote_playback`
//! are clamped to this policy by every client, and a developer host can enable none of it.
//!
//! This module has no protobuf dependency; the bundler maps [`MediaPolicy`] to the
//! `MediaPolicy` proto message.

use serde_json::Value;

/// A remote playback route `media.remote_playback` may list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RemotePlaybackRoute {
    /// AirPlay: `AVRoutePickerView` on iOS, `webkitShowPlaybackTargetPicker` in Safari.
    AirPlay,
    /// The browser's Remote Playback API (`HTMLMediaElement.remote`).
    Web,
    /// Google Cast, through the opt-in `aether_media_cast` / `AetherMediaCast` modules and the
    /// lazily loaded Cast Web Sender.
    Cast,
}

impl RemotePlaybackRoute {
    /// The config spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AirPlay => "airplay",
            Self::Web => "web",
            Self::Cast => "cast",
        }
    }

    /// Parses the config spelling.
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "airplay" => Self::AirPlay,
            "web" => Self::Web,
            "cast" => Self::Cast,
            _ => return None,
        })
    }
}

/// `media`, validated. The default is the closed policy: nothing enabled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaPolicy {
    pub background_audio: bool,
    pub pip: bool,
    /// Sorted and deduplicated.
    pub remote_playback: Vec<RemotePlaybackRoute>,
    /// Empty: the Default Media Receiver.
    pub cast_receiver_app_id: String,
}

const KEYS: &[&str] = &["background_audio", "pip", "remote_playback", "cast_receiver_app_id"];

impl MediaPolicy {
    /// Reads and validates `media` from a parsed `aether_app_config.json`. A missing (or `null`)
    /// `media` key is the closed default; anything malformed is an error naming the key.
    pub fn from_app_config(config: &Value) -> Result<MediaPolicy, String> {
        let media = match config.get("media") {
            None | Some(Value::Null) => return Ok(MediaPolicy::default()),
            Some(Value::Object(m)) => m,
            Some(other) => {
                return Err(format!(
                    "`media` must be an object such as {{ \"background_audio\": true, \"pip\": true }}, not {other}"
                ))
            }
        };
        if let Some(unknown) = media.keys().find(|k| !KEYS.contains(&k.as_str())) {
            return Err(format!(
                "`media.{unknown}` is not a media setting; use `background_audio`, `pip`, \
                 `remote_playback` or `cast_receiver_app_id`"
            ));
        }
        let flag = |key: &str| -> Result<bool, String> {
            match media.get(key) {
                None | Some(Value::Null) => Ok(false),
                Some(Value::Bool(b)) => Ok(*b),
                Some(other) => Err(format!("`media.{key}` must be true or false, not {other}")),
            }
        };
        let background_audio = flag("background_audio")?;
        let pip = flag("pip")?;
        let mut remote_playback = Vec::new();
        match media.get("remote_playback") {
            None | Some(Value::Null) => {}
            Some(Value::Array(items)) => {
                for item in items {
                    let route = item.as_str().and_then(RemotePlaybackRoute::parse).ok_or_else(|| {
                        format!(
                            "`media.remote_playback` entries must be \"airplay\", \"web\" or \
                             \"cast\", not {item}"
                        )
                    })?;
                    remote_playback.push(route);
                }
            }
            Some(other) => {
                return Err(format!(
                    "`media.remote_playback` must be a list such as [\"airplay\", \"web\"], not {other}"
                ))
            }
        }
        remote_playback.sort();
        remote_playback.dedup();
        let cast_receiver_app_id = match media.get("cast_receiver_app_id") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => {
                let id = s.trim();
                if id.is_empty() || id.len() > 32 || !id.bytes().all(|b| b.is_ascii_alphanumeric())
                {
                    return Err(format!(
                        "`media.cast_receiver_app_id` must be a Cast application id such as \
                         \"CC1AD845\" (letters and digits), not {s:?}"
                    ));
                }
                if !remote_playback.contains(&RemotePlaybackRoute::Cast) {
                    return Err(
                        "`media.cast_receiver_app_id` needs \"cast\" in `media.remote_playback`"
                            .to_string(),
                    );
                }
                id.to_string()
            }
            Some(other) => {
                return Err(format!("`media.cast_receiver_app_id` must be a string, not {other}"))
            }
        };
        Ok(MediaPolicy { background_audio, pip, remote_playback, cast_receiver_app_id })
    }

    /// Whether the policy enables anything at all.
    pub fn is_enabled(&self) -> bool {
        self.background_audio || self.pip || !self.remote_playback.is_empty()
    }

    /// Whether `route` is allowed.
    pub fn allows_route(&self, route: RemotePlaybackRoute) -> bool {
        self.remote_playback.contains(&route)
    }

    /// The policy as the JSON tag full web pages carry (`__AE_MEDIA__`):
    /// `{"background_audio":true,"pip":true,"remote_playback":["web"]}`. `None` when the app
    /// enables nothing, or its `media` is malformed (which the bundler reports); the web runtime
    /// then clamps every node to the closed policy.
    pub fn page_json_for_app_config(config: &Value) -> Option<String> {
        let policy = Self::from_app_config(config).ok()?;
        if !policy.is_enabled() {
            return None;
        }
        let routes: Vec<&str> = policy.remote_playback.iter().map(|r| r.as_str()).collect();
        let mut json = serde_json::json!({
            "background_audio": policy.background_audio,
            "pip": policy.pip,
            "remote_playback": routes,
        });
        if !policy.cast_receiver_app_id.is_empty() {
            json["cast_receiver_app_id"] = Value::String(policy.cast_receiver_app_id.clone());
        }
        Some(json.to_string())
    }
}

/// What a node asks for, after clamping to the app's [`MediaPolicy`] and the route's trust
/// (STATE_SEMANTICS.md §23 rules 2, 3 and 6). Every client applies the same clamp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaCapabilities {
    /// May claim the media session (lock screen, notification, remote controls).
    pub session: bool,
    /// Keeps playing in the background while it owns the session.
    pub background_audio: bool,
    /// 0 never, 1 manual, 2 auto (`MediaPipPolicy`).
    pub pip: u8,
    /// May open the route picker.
    pub remote_playback: bool,
}

/// Clamps a node's requested media fields: an untrusted route gets none of them, and every
/// other node gets only what `policy` enables. `has_session` is whether the node sets
/// `media_session`; `background` and `pip` are the `MediaBackgroundPolicy` / `MediaPipPolicy`
/// numbers.
pub fn clamp_capabilities(
    policy: &MediaPolicy,
    trusted: bool,
    has_session: bool,
    background: i32,
    pip: i32,
    remote_playback: bool,
) -> MediaCapabilities {
    if !trusted {
        return MediaCapabilities::default();
    }
    MediaCapabilities {
        session: has_session,
        background_audio: has_session && background == 1 && policy.background_audio,
        pip: if policy.pip && (pip == 1 || pip == 2) { pip as u8 } else { 0 },
        remote_playback: remote_playback && !policy.remote_playback.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn policy(config: Value) -> MediaPolicy {
        MediaPolicy::from_app_config(&config).unwrap()
    }

    #[test]
    fn a_config_without_media_enables_nothing() {
        assert_eq!(policy(json!({})), MediaPolicy::default());
        assert_eq!(policy(json!({ "media": null })), MediaPolicy::default());
        assert_eq!(policy(json!({ "media": {} })), MediaPolicy::default());
        assert!(!MediaPolicy::default().is_enabled());
        assert_eq!(MediaPolicy::page_json_for_app_config(&json!({})), None);
    }

    #[test]
    fn reads_every_key() {
        let p = policy(json!({ "media": {
            "background_audio": true,
            "pip": true,
            "remote_playback": ["cast", "web", "airplay", "web"],
            "cast_receiver_app_id": " CC1AD845 "
        } }));
        assert!(p.background_audio && p.pip && p.is_enabled());
        assert_eq!(
            p.remote_playback,
            vec![RemotePlaybackRoute::AirPlay, RemotePlaybackRoute::Web, RemotePlaybackRoute::Cast]
        );
        assert!(p.allows_route(RemotePlaybackRoute::Cast));
        assert_eq!(p.cast_receiver_app_id, "CC1AD845");
        let page: Value = serde_json::from_str(
            &MediaPolicy::page_json_for_app_config(&json!({ "media": {
                "pip": true, "remote_playback": ["web"]
            } }))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            page,
            json!({ "background_audio": false, "pip": true, "remote_playback": ["web"] })
        );
    }

    #[test]
    fn malformed_values_name_the_key() {
        for (config, key) in [
            (json!({ "media": true }), "`media`"),
            (json!({ "media": { "pip": "yes" } }), "media.pip"),
            (json!({ "media": { "background_audio": 1 } }), "media.background_audio"),
            (json!({ "media": { "remote_playback": "airplay" } }), "media.remote_playback"),
            (json!({ "media": { "remote_playback": ["chromecast"] } }), "media.remote_playback"),
            (json!({ "media": { "remote_playback": [1] } }), "media.remote_playback"),
            (json!({ "media": { "backgroundAudio": true } }), "media.backgroundAudio"),
            (
                json!({ "media": { "remote_playback": ["cast"], "cast_receiver_app_id": "a-b" } }),
                "media.cast_receiver_app_id",
            ),
            (
                json!({ "media": { "remote_playback": ["cast"], "cast_receiver_app_id": 7 } }),
                "media.cast_receiver_app_id",
            ),
            (
                json!({ "media": { "remote_playback": ["web"], "cast_receiver_app_id": "CC1AD845" } }),
                "media.cast_receiver_app_id",
            ),
        ] {
            let err = MediaPolicy::from_app_config(&config).unwrap_err();
            assert!(err.contains(key), "{config}: {err}");
        }
    }

    #[test]
    fn clamp_follows_policy_and_trust() {
        let open = policy(json!({ "media": {
            "background_audio": true, "pip": true, "remote_playback": ["web"]
        } }));
        let closed = MediaPolicy::default();
        assert_eq!(
            clamp_capabilities(&open, true, true, 1, 2, true),
            MediaCapabilities {
                session: true,
                background_audio: true,
                pip: 2,
                remote_playback: true
            }
        );
        // Background audio needs the session: a node without metadata never owns it.
        assert!(!clamp_capabilities(&open, true, false, 1, 0, false).background_audio);
        // The closed policy keeps the session (metadata needs no opt-in) and nothing else.
        assert_eq!(
            clamp_capabilities(&closed, true, true, 1, 2, true),
            MediaCapabilities {
                session: true,
                background_audio: false,
                pip: 0,
                remote_playback: false
            }
        );
        // Untrusted routes get nothing, whatever the policy.
        assert_eq!(
            clamp_capabilities(&open, false, true, 1, 2, true),
            MediaCapabilities::default()
        );
        // Unknown enum numbers are off.
        assert_eq!(clamp_capabilities(&open, true, true, 9, 7, false).pip, 0);
        assert!(!clamp_capabilities(&open, true, true, 9, 7, false).background_audio);
    }
}
