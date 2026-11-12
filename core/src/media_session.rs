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

//! Media session ownership (STATE_SEMANTICS.md §23): which media node owns the
//! app's one media session -- the lock screen and notification metadata, the
//! remote, headset and lock-screen controls, background playback and
//! picture-in-picture -- independent of how a platform presents it.
//!
//! The web runtime (`media_session.ts`), Android (`MediaSessionArbiter.kt`)
//! and iOS (`MediaSessionArbiter.swift`) implement the same machine and are
//! held to it by one corpus, `conformance/testdata/media_session_corpus.json`,
//! as `playback.rs` holds the animation playbacks.
//!
//! Each platform feeds it mounts (with the node's capabilities, already
//! clamped to the app's `MediaPolicy` and the route's trust by
//! `aether_common::media::clamp_capabilities`), play / pause / mute changes,
//! unmounts, remote commands and app background / foreground transitions,
//! and applies what each step returns: the nodes to pause, the node to put in
//! (or take out of) picture-in-picture, and where a remote command goes.

use std::collections::BTreeMap;

/// `MediaPipPolicy`, after clamping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PipMode {
    #[default]
    Never,
    Manual,
    Auto,
}

impl PipMode {
    /// From the `MediaPipPolicy` number (or the corpus spelling); anything else is `Never`.
    pub fn from_number(n: i32) -> Self {
        match n {
            1 => Self::Manual,
            2 => Self::Auto,
            _ => Self::Never,
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "manual" => Self::Manual,
            "auto" => Self::Auto,
            _ => Self::Never,
        }
    }
}

/// What a mounted media node may do, already clamped to policy and trust.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaNodeCaps {
    /// Sets `media_session` on a trusted route: may own the session.
    pub session: bool,
    /// May keep playing audio in the background while it owns the session.
    pub background_audio: bool,
    pub pip: PipMode,
    /// A VIDEO node (only video enters picture-in-picture).
    pub video: bool,
}

/// One input to the arbiter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaSessionEvent<'a> {
    /// A media node mounted, or its capabilities changed (a bound `media_session`).
    Mount { id: &'a str, caps: MediaNodeCaps },
    /// The node started playing (`onPlay`).
    Play { id: &'a str, muted: bool },
    /// The node paused or ended.
    Pause { id: &'a str },
    /// The node was muted or unmuted.
    SetMuted { id: &'a str, muted: bool },
    /// The node unmounted. `moved_to` names the node a `shared_element_tag`
    /// transition moved it to (the miniplayer case), which inherits it.
    Unmount { id: &'a str, moved_to: Option<&'a str> },
    /// A remote, headset or lock-screen command (play, pause, seek, next,
    /// previous).
    Remote,
    /// The app went to the background (or the user left it).
    Background,
    /// The app came back to the foreground.
    Foreground,
    /// The platform reports that a node entered or left picture-in-picture.
    PipChanged { id: &'a str, active: bool },
}

/// What the platform does after one step.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaSessionStep {
    /// The session owner after the step.
    pub owner: Option<String>,
    /// Nodes to pause, sorted.
    pub pause: Vec<String>,
    /// A node to put into picture-in-picture.
    pub enter_pip: Option<String>,
    /// A node to take out of picture-in-picture (its owner went away).
    pub exit_pip: Option<String>,
    /// Where a `Remote` command goes; `None` ignores it.
    pub route: Option<String>,
}

#[derive(Clone, Copy, Debug, Default)]
struct NodeState {
    caps: MediaNodeCaps,
    playing: bool,
    muted: bool,
    pip: bool,
}

/// The session state between steps.
#[derive(Clone, Debug, Default)]
pub struct MediaSessionArbiter {
    nodes: BTreeMap<String, NodeState>,
    owner: Option<String>,
    background: bool,
}

impl MediaSessionArbiter {
    /// The current owner.
    pub fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    /// Whether `id` is in picture-in-picture.
    pub fn in_pip(&self, id: &str) -> bool {
        self.nodes.get(id).is_some_and(|n| n.pip)
    }

    /// Applies one event.
    pub fn step(&mut self, event: MediaSessionEvent<'_>) -> MediaSessionStep {
        let mut out = MediaSessionStep::default();
        match event {
            MediaSessionEvent::Mount { id, caps } => {
                let node = self.nodes.entry(id.to_string()).or_default();
                node.caps = caps;
                if !caps.session && self.owner.as_deref() == Some(id) {
                    // Losing `media_session` ends the session, and the PiP window with it.
                    self.owner = None;
                    if node.pip {
                        out.exit_pip = Some(id.to_string());
                    }
                }
            }
            MediaSessionEvent::Play { id, muted } => {
                let node = self.nodes.entry(id.to_string()).or_default();
                node.playing = true;
                node.muted = muted;
                self.claim(id, &mut out);
                self.enforce_background(id, &mut out);
            }
            MediaSessionEvent::SetMuted { id, muted } => {
                let Some(node) = self.nodes.get_mut(id) else { return self.finish(out) };
                node.muted = muted;
                if node.playing {
                    self.claim(id, &mut out);
                }
            }
            MediaSessionEvent::Pause { id } => {
                if let Some(node) = self.nodes.get_mut(id) {
                    node.playing = false;
                }
            }
            MediaSessionEvent::Unmount { id, moved_to } => {
                let Some(gone) = self.nodes.remove(id) else { return self.finish(out) };
                let target = moved_to.filter(|t| *t != id && self.nodes.contains_key(*t));
                if self.owner.as_deref() == Some(id) {
                    match target {
                        // The same media moved: the new node keeps the session and its playback.
                        Some(t) if self.nodes[t].caps.session => {
                            let next = self.nodes.get_mut(t).expect("checked");
                            next.playing |= gone.playing;
                            next.muted = gone.muted;
                            next.pip |= gone.pip;
                            self.owner = Some(t.to_string());
                        }
                        _ => {
                            self.owner = None;
                            if gone.pip {
                                out.exit_pip = Some(id.to_string());
                            }
                        }
                    }
                } else if gone.pip {
                    out.exit_pip = Some(id.to_string());
                }
            }
            MediaSessionEvent::Remote => {
                out.route = self.owner.clone();
            }
            MediaSessionEvent::Background => {
                self.background = true;
                let owner = self.owner.clone();
                for (id, node) in self.nodes.iter_mut() {
                    if !node.playing || node.pip {
                        continue;
                    }
                    let is_owner = owner.as_deref() == Some(id.as_str());
                    if is_owner && node.caps.video && node.caps.pip == PipMode::Auto {
                        out.enter_pip = Some(id.clone());
                    } else if !(is_owner && node.caps.background_audio) {
                        node.playing = false;
                        out.pause.push(id.clone());
                    }
                }
            }
            MediaSessionEvent::Foreground => {
                self.background = false;
            }
            MediaSessionEvent::PipChanged { id, active } => {
                if let Some(node) = self.nodes.get_mut(id) {
                    node.pip = active && node.caps.pip != PipMode::Never;
                    // A PiP window closed while the app is in the background leaves nothing on
                    // screen: playback stops unless it may continue as background audio.
                    if !active
                        && self.background
                        && node.playing
                        && !(self.owner.as_deref() == Some(id) && node.caps.background_audio)
                    {
                        node.playing = false;
                        out.pause.push(id.to_string());
                    }
                }
            }
        }
        self.finish(out)
    }

    /// `id` started (or unmuted) playback: an eligible, audible node takes the session and the
    /// previous owner pauses. Muted playback and nodes without `media_session` never take it.
    fn claim(&mut self, id: &str, out: &mut MediaSessionStep) {
        let node = self.nodes[id];
        if !node.caps.session || node.muted || self.owner.as_deref() == Some(id) {
            return;
        }
        if let Some(prev) = self.owner.replace(id.to_string()) {
            if let Some(p) = self.nodes.get_mut(&prev) {
                if p.playing {
                    p.playing = false;
                    out.pause.push(prev.clone());
                }
                if p.pip {
                    out.exit_pip = Some(prev);
                }
            }
        }
    }

    /// Playback that starts while the app is in the background survives only for an owner with
    /// background audio, or a node in picture-in-picture.
    fn enforce_background(&mut self, id: &str, out: &mut MediaSessionStep) {
        if !self.background {
            return;
        }
        let is_owner = self.owner.as_deref() == Some(id);
        let node = self.nodes.get_mut(id).expect("mounted by play");
        if !node.pip && !(is_owner && node.caps.background_audio) {
            node.playing = false;
            out.pause.push(id.to_string());
        }
    }

    fn finish(&self, mut out: MediaSessionStep) -> MediaSessionStep {
        out.pause.sort();
        out.pause.dedup();
        out.owner = self.owner.clone();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(v: &serde_json::Value) -> MediaNodeCaps {
        MediaNodeCaps {
            session: v.get("session").and_then(|b| b.as_bool()).unwrap_or(false),
            background_audio: v.get("background").and_then(|b| b.as_bool()).unwrap_or(false),
            pip: PipMode::parse(v.get("pip").and_then(|s| s.as_str()).unwrap_or("")),
            video: v.get("video").and_then(|b| b.as_bool()).unwrap_or(true),
        }
    }

    /// Runs `conformance/testdata/media_session_corpus.json`, the corpus the web, Android and
    /// iOS arbiters run too.
    #[test]
    fn conformance_corpus() {
        let text = include_str!(env!("MEDIA_SESSION_CORPUS_JSON"));
        let corpus: serde_json::Value = serde_json::from_str(text).unwrap();
        let cases = corpus["cases"].as_array().unwrap();
        assert!(cases.len() >= 12, "corpus too small");
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let mut arbiter = MediaSessionArbiter::default();
            for (i, step) in case["steps"].as_array().unwrap().iter().enumerate() {
                let input = &step["in"];
                let id = input.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let flag = |k: &str| input.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
                let event = match input["event"].as_str().unwrap() {
                    "mount" => MediaSessionEvent::Mount { id, caps: caps(input) },
                    "play" => MediaSessionEvent::Play { id, muted: flag("muted") },
                    "pause" => MediaSessionEvent::Pause { id },
                    "mute" => MediaSessionEvent::SetMuted { id, muted: flag("muted") },
                    "unmount" => MediaSessionEvent::Unmount {
                        id,
                        moved_to: input.get("moved_to").and_then(|v| v.as_str()),
                    },
                    "remote" => MediaSessionEvent::Remote,
                    "background" => MediaSessionEvent::Background,
                    "foreground" => MediaSessionEvent::Foreground,
                    "pip" => MediaSessionEvent::PipChanged { id, active: flag("active") },
                    other => panic!("{name} step {i}: unknown event {other}"),
                };
                let got = arbiter.step(event);
                let want = &step["out"];
                let ctx = format!("{name} step {i}: {event:?} -> {got:?}");
                let opt = |k: &str| want.get(k).map(|v| v.as_str().map(str::to_string));
                if let Some(w) = opt("owner") {
                    assert_eq!(got.owner, w, "{ctx}: owner");
                }
                let pause: Vec<String> = want
                    .get("pause")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().map(|s| s.as_str().unwrap().to_string()).collect())
                    .unwrap_or_default();
                assert_eq!(got.pause, pause, "{ctx}: pause");
                assert_eq!(got.enter_pip, opt("enter_pip").flatten(), "{ctx}: enter_pip");
                assert_eq!(got.exit_pip, opt("exit_pip").flatten(), "{ctx}: exit_pip");
                assert_eq!(got.route, opt("route").flatten(), "{ctx}: route");
            }
        }
    }

    #[test]
    fn pip_mode_numbers() {
        assert_eq!(PipMode::from_number(0), PipMode::Never);
        assert_eq!(PipMode::from_number(1), PipMode::Manual);
        assert_eq!(PipMode::from_number(2), PipMode::Auto);
        assert_eq!(PipMode::from_number(9), PipMode::Never);
    }
}
