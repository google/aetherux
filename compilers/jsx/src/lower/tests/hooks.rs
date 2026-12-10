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

//! Hook lowering: `useState` seeds, `useRef`, `useTheme`/`useColorScheme`, `useMedia`,
//! `useVideo`/`useAudio`, `useQuery`/`useResource`, the `metadata` export.
//!
//! Split out of `lower/tests.rs` (Stage 2.2); a child of that module, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_revalidate_policies_include_always_as_minus_one() {
    for (src, want) in [
        ("export const metadata = { title: \"Feed\", revalidate: -1 };", -1),
        ("export const metadata = { title: \"Feed\", revalidateSeconds: 60 };", 60),
        ("export const revalidate = -1;", -1),
        ("export const revalidate = 0;", 0),
    ] {
        let tsx = format!(
            "{src}\nexport default function Feed() {{ return <main><h1>Feed</h1></main>; }}\n"
        );
        let pb_bytes = compile_str(&tsx).expect("Compilation failed");
        let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
        assert_eq!(screen.revalidate_seconds(), want, "{src}");
    }
}

#[test]
fn test_export_const_metadata_extraction() {
    let tsx = r#"
            export const metadata = {
                title: "Lesson 1: Layout Fundamentals",
                description: "Master flexbox and stacks",
                ogImage: "/images/og-1.png",
                transition: "slide-left",
                channels: ["feed", "alerts"],
                revalidate: 60,
                offline: "eager",
                preloadImages: ["/images/hero.webp"],
                embedded: true,
            };

            export default function Lesson1() {
                return (
                    <main className="tutorial-screen-container">
                        <h1>Hello Aether</h1>
                    </main>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");

    assert_eq!(screen.title().to_str().unwrap(), "Lesson 1: Layout Fundamentals");
    assert_eq!(screen.description().to_str().unwrap(), "Master flexbox and stacks");
    assert_eq!(screen.og_image().to_str().unwrap(), "/images/og-1.png");
    assert_eq!(screen.transition().to_str().unwrap(), "slide-left");
    assert_eq!(screen.revalidate_seconds(), 60);
    assert_eq!(screen.offline_mode(), layout_rust_proto::OfflineMode::OfflineEager);
    assert!(screen.embedded());
    assert_eq!(screen.channels().len(), 2);
    assert_eq!(screen.preload_images().len(), 1);

    // Verify root node is Box and has class "tutorial-screen-container" and semantic tag Main
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Box);
    assert_eq!(root.a11y_role().to_str().unwrap(), "main");
    assert_eq!(root.semantic_tag(), SemanticTag::Main);
    let classes: Vec<String> =
        root.class_selectors().iter().map(|s| s.to_str().unwrap().to_string()).collect();
    assert!(classes.contains(&"tutorial-screen-container".to_string()));
    assert!(!classes.contains(&"main".to_string()));
}

#[test]
fn test_fallback_metadata_from_root_element() {
    let tsx = r#"
            export default function LessonFallback() {
                return (
                    <Screen title="Fallback Title" description="Fallback Description" className="box">
                        <p>Text</p>
                    </Screen>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");

    assert_eq!(screen.title().to_str().unwrap(), "Fallback Title");
    assert_eq!(screen.description().to_str().unwrap(), "Fallback Description");
    assert!(!screen.embedded());
}

#[test]
fn test_use_theme_and_use_color_scheme_transcoding() {
    let tsx = r#"
            import { useTheme, useColorScheme } from 'react-native';

            export default function ThemeDemo() {
                const theme = useTheme();
                const { resolvedTheme } = useTheme();
                const colorScheme = useColorScheme();

                return (
                    <Box id="root">
                        <Image id="img1" src={theme === 'dark' ? '/images/logo_white.svg' : '/images/logo_black.svg'} />
                        <Image id="img2" src={resolvedTheme === 'dark' ? '/images/icon_white.svg' : '/images/icon_black.svg'} />
                        <Image id="img3" src={colorScheme === 'dark' ? '/images/cs_white.svg' : '/images/cs_black.svg'} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3);

    // Check image 1: theme === 'dark' mapped to sys.theme == "dark"
    let img1 = root.children().get(0).unwrap();
    let b1 = img1
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "url")
        .unwrap();
    let ast1 = b1.ast();
    assert!(ast1.has_call_expr());
    let call1 = ast1.call_expr();
    assert_eq!(call1.function().to_str().unwrap(), "_?_:_");
    let cond1 = call1.args().get(0).unwrap();
    assert!(cond1.has_call_expr());
    let cond_call1 = cond1.call_expr();
    assert_eq!(cond_call1.function().to_str().unwrap(), "_==_");
    let left1 = cond_call1.args().get(0).unwrap();
    assert_eq!(left1.ident_expr().name().to_str().unwrap(), "sys.theme");

    // Check image 2: resolvedTheme === 'dark' mapped to sys.theme == "dark"
    let img2 = root.children().get(1).unwrap();
    let b2 = img2
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "url")
        .unwrap();
    let ast2 = b2.ast();
    let call2 = ast2.call_expr();
    let cond2 = call2.args().get(0).unwrap();
    let left2 = cond2.call_expr().args().get(0).unwrap();
    assert_eq!(left2.ident_expr().name().to_str().unwrap(), "sys.theme");

    // Check image 3: colorScheme === 'dark' mapped to sys.theme == "dark"
    let img3 = root.children().get(2).unwrap();
    let b3 = img3
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "url")
        .unwrap();
    let ast3 = b3.ast();
    let call3 = ast3.call_expr();
    let cond3 = call3.args().get(0).unwrap();
    let left3 = cond3.call_expr().args().get(0).unwrap();
    assert_eq!(left3.ident_expr().name().to_str().unwrap(), "sys.theme");
}

/// The `MediaQuery` entry a `useMedia` binding reads. `cond` is the
/// binding's condition, which lowers to an ident naming the derived key.
fn media_query_bound_to<'a>(
    screen: &'a UIScreen,
    cond: &expr_rust_proto::ExprView<'_>,
) -> layout_rust_proto::MediaQueryView<'a> {
    let key = cond.ident_expr().name().to_str().unwrap().to_string();
    assert!(
        key.starts_with("sys.media."),
        "A useMedia binding must read a derived media key, got {:?}",
        key
    );
    screen
        .media_queries()
        .iter()
        .find(|m| m.key().to_str().unwrap() == key)
        .unwrap_or_else(|| panic!("No MediaQuery entry for {}", key))
}

#[test]
fn test_use_media_lowers_to_a_reactive_viewport_predicate() {
    // `useMedia(query)` has to be *reactive*, not a snapshot taken at
    // compile time. The binding reads a state key derived from the query
    // text, and the screen carries one `MediaQuery` entry per key: the
    // text, which the web hands to `matchMedia`, and a comparison over the
    // same `sys.*` keys every client already republishes on resize,
    // rotation and theme change, which Android and iOS evaluate. So the
    // assertions below are on the key and on the shape of that comparison,
    // not on any single boolean.
    let tsx = r#"
            export default function Responsive() {
                const isWide = useMedia('(min-width: 768px)');
                const isDarkTablet = useMedia('(min-width: 600px) and (prefers-color-scheme: dark)');
                const isSmallOrPortrait = useMedia('(max-width: 480px), (orientation: portrait)');
                return (
                    <Box id="root">
                        <Image id="img1" src={isWide ? '/w.svg' : '/n.svg'} />
                        <Image id="img2" src={isDarkTablet ? '/dt.svg' : '/lt.svg'} />
                        <Image id="img3" src={isSmallOrPortrait ? '/p.svg' : '/l.svg'} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(screen.media_queries().len(), 3, "One entry per distinct query");

    // One clause: a bare `>=` against the viewport width. Crucially the
    // left side is an *ident*, not a constant -- a constant here would
    // mean the query had been resolved at compile time and would never
    // change again.
    let img1 = root.children().get(0).unwrap();
    let b1 = img1
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "url")
        .unwrap();
    let mq1 = media_query_bound_to(&screen, &b1.ast().call_expr().args().get(0).unwrap());
    assert_eq!(mq1.query().to_str().unwrap(), "(min-width: 768px)");
    let c1 = mq1.fallback();
    assert_eq!(c1.call_expr().function().to_str().unwrap(), "_>=_");
    assert_eq!(
        c1.call_expr().args().get(0).unwrap().ident_expr().name().to_str().unwrap(),
        "sys.viewportWidth"
    );
    assert_eq!(c1.call_expr().args().get(1).unwrap().const_expr().int64_value(), 768);

    // `and` is a conjunction, and `prefers-color-scheme` reads the device
    // scheme the core publishes with the viewport, not the app's `sys.theme`.
    let img2 = root.children().get(1).unwrap();
    let b2 = img2
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "url")
        .unwrap();
    let mq2 = media_query_bound_to(&screen, &b2.ast().call_expr().args().get(0).unwrap());
    assert_eq!(
        mq2.query().to_str().unwrap(),
        "(min-width: 600px) and (prefers-color-scheme: dark)"
    );
    let c2 = mq2.fallback();
    assert_eq!(c2.call_expr().function().to_str().unwrap(), "_&&_");
    let width_clause = c2.call_expr().args().get(0).unwrap();
    assert_eq!(width_clause.call_expr().function().to_str().unwrap(), "_>=_");
    assert_eq!(width_clause.call_expr().args().get(1).unwrap().const_expr().int64_value(), 600);
    let theme_clause = c2.call_expr().args().get(1).unwrap();
    assert_eq!(theme_clause.call_expr().function().to_str().unwrap(), "_==_");
    assert_eq!(
        theme_clause.call_expr().args().get(0).unwrap().ident_expr().name().to_str().unwrap(),
        "sys.colorScheme"
    );
    assert_eq!(theme_clause.call_expr().args().get(1).unwrap().const_expr().string_value(), "dark");

    // `,` is a disjunction, and `orientation` is derived by comparing the
    // two dimensions -- again so no client has to remember to publish it.
    let img3 = root.children().get(2).unwrap();
    let b3 = img3
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "url")
        .unwrap();
    let mq3 = media_query_bound_to(&screen, &b3.ast().call_expr().args().get(0).unwrap());
    assert_eq!(mq3.query().to_str().unwrap(), "(max-width: 480px), (orientation: portrait)");
    let c3 = mq3.fallback();
    assert_eq!(c3.call_expr().function().to_str().unwrap(), "_||_");
    let narrow = c3.call_expr().args().get(0).unwrap();
    assert_eq!(narrow.call_expr().function().to_str().unwrap(), "_<=_");
    assert_eq!(narrow.call_expr().args().get(1).unwrap().const_expr().int64_value(), 480);
    let portrait = c3.call_expr().args().get(1).unwrap();
    assert_eq!(portrait.call_expr().function().to_str().unwrap(), "_>=_");
    assert_eq!(
        portrait.call_expr().args().get(0).unwrap().ident_expr().name().to_str().unwrap(),
        "sys.viewportHeight"
    );
    assert_eq!(
        portrait.call_expr().args().get(1).unwrap().ident_expr().name().to_str().unwrap(),
        "sys.viewportWidth"
    );

    // Same question, same key: two screens (or two components) asking
    // `(min-width: 768px)` share one `matchMedia` registration.
    assert_eq!(
        mq1.key().to_str().unwrap(),
        crate::expr::lower::media_query_state_key("(min-width:768PX)")
    );
}

#[test]
fn test_use_video_and_use_audio_lower_to_media_control_commands() {
    let tsx = r#"
            export default function Player() {
                const player = useVideo('clip');
                const chime = useAudio('ding');
                return (
                    <Box id="root">
                        <Button id="play" onClick={() => player.play()} />
                        <Button id="seek" onClick={() => player.seek(30)} />
                        <Button id="mute" onClick={() => chime.setMuted(true)} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let cmd_of = |i: usize| {
        let node = root.children().get(i).unwrap();
        node.actions().get(0).unwrap().commands().get(0).unwrap()
    };

    let play = cmd_of(0);
    assert_eq!(play.r#type(), CommandType::MediaControl);
    assert_eq!(play.media_control_params().target_node_id().to_str().unwrap(), "clip");
    assert_eq!(play.media_control_params().command(), MediaCommand::Play);

    let seek = cmd_of(1);
    assert_eq!(seek.media_control_params().command(), MediaCommand::Seek);
    assert_eq!(seek.media_control_params().seek_time_seconds(), 30.0);

    let mute = cmd_of(2);
    assert_eq!(mute.media_control_params().target_node_id().to_str().unwrap(), "ding");
    assert_eq!(mute.media_control_params().command(), MediaCommand::SetMuted);
    assert!(mute.media_control_params().muted());
}

#[test]
fn test_use_video_extended_commands_dynamic_exprs_and_playback_rate() {
    let tsx = r#"
            export default function Player() {
                const [speed, setSpeed] = useState(1.5);
                const [delta, setDelta] = useState(10);
                const [vol, setVol] = useState(0.8);
                const [mutedFlag, setMutedFlag] = useState(true);
                const player = useVideo('clip');
                return (
                    <Box id="root">
                        <Video id="clip" src="https://example.com/clip.mp4" playbackRate={1.25} />
                        <Video id="dynClip" src="https://example.com/clip2.mp4" playbackRate={speed} />
                        <Button id="rateStatic" onClick={() => player.setPlaybackRate(2.0)} />
                        <Button id="rateDyn" onClick={() => player.setPlaybackRate(speed)} />
                        <Button id="togglePlay" onClick={() => player.togglePlay()} />
                        <Button id="toggleMute" onClick={() => player.toggleMute()} />
                        <Button id="seekByStatic" onClick={() => player.seekBy(-10)} />
                        <Button id="seekByDyn" onClick={() => player.seekBy(delta)} />
                        <Button id="volDyn" onClick={() => player.setVolume(vol)} />
                        <Button id="muteDyn" onClick={() => player.setMuted(mutedFlag)} />
                        <Button id="reqFs" onClick={() => player.requestFullscreen()} />
                        <Button id="exitFs" onClick={() => player.exitFullscreen()} />
                        <Button id="toggleFs" onClick={() => player.toggleFullscreen()} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let static_video = root.children().get(0).unwrap();
    assert!((static_video.media_playback_rate() - 1.25).abs() < 1e-4);

    let dyn_video = root.children().get(1).unwrap();
    assert!(dyn_video
        .state_bindings()
        .iter()
        .any(|b| aether_style_kv::effective_binding_key(b) == "playbackRate"));

    let cmd_of = |i: usize| {
        let node = root.children().get(i).unwrap();
        node.actions().get(0).unwrap().commands().get(0).unwrap()
    };

    let rate_static = cmd_of(2).media_control_params();
    assert_eq!(rate_static.command(), MediaCommand::SetPlaybackRate);
    assert!((rate_static.playback_rate() - 2.0).abs() < 1e-4);

    let rate_dyn = cmd_of(3).media_control_params();
    assert_eq!(rate_dyn.command(), MediaCommand::SetPlaybackRate);
    assert!(rate_dyn.has_playback_rate_expr());

    assert_eq!(cmd_of(4).media_control_params().command(), MediaCommand::TogglePlay);
    assert_eq!(cmd_of(5).media_control_params().command(), MediaCommand::ToggleMute);

    let seek_by_static = cmd_of(6).media_control_params();
    assert_eq!(seek_by_static.command(), MediaCommand::SeekRelative);
    assert!((seek_by_static.seek_time_seconds() + 10.0).abs() < 1e-4);

    let seek_by_dyn = cmd_of(7).media_control_params();
    assert_eq!(seek_by_dyn.command(), MediaCommand::SeekRelative);
    assert!(seek_by_dyn.has_seek_time_seconds_expr());

    let vol_dyn = cmd_of(8).media_control_params();
    assert_eq!(vol_dyn.command(), MediaCommand::SetVolume);
    assert!(vol_dyn.has_volume_expr());

    let mute_dyn = cmd_of(9).media_control_params();
    assert_eq!(mute_dyn.command(), MediaCommand::SetMuted);
    assert!(mute_dyn.has_muted_expr());

    assert_eq!(cmd_of(10).media_control_params().command(), MediaCommand::EnterFullscreen);
    assert_eq!(cmd_of(11).media_control_params().command(), MediaCommand::ExitFullscreen);
    assert_eq!(cmd_of(12).media_control_params().command(), MediaCommand::ToggleFullscreen);
}

#[test]
fn test_media_session_fields_events_and_pip_commands() {
    use layout_rust_proto::{MediaBackgroundPolicy, MediaPipPolicy};
    let tsx = r#"
            export default function Player() {
                const [video, setVideo] = useState({ title: 'Clip', channel: 'Chan' });
                const [pip, setPip] = useState(false);
                const player = useVideo('clip');
                return (
                    <Box id="root">
                        <Video
                            id="clip"
                            src="https://example.com/clip.mp4"
                            mediaSession={{ title: video.title, artist: video.channel, album: 'Live', artwork: 'https://example.com/a.jpg', duration: 90 }}
                            background="audio"
                            pip="auto"
                            remotePlayback
                            onPipChange={(e) => setPip(e.pip)}
                            onNextTrack={() => setVideo({ title: 'Next', channel: 'Chan' })}
                        />
                        <Audio id="song" src="https://example.com/s.mp3" mediaSession={{ title: 'Song' }} disableRemotePlayback />
                        <Video id="plain" src="https://example.com/p.mp4" />
                        <Button id="enter" onClick={() => player.enterPip()} />
                        <Button id="exit" onClick={() => player.exitPip()} />
                        <Button id="remote" onClick={() => player.requestRemotePlayback()} />
                        <Video id="bound" src="https://example.com/b.mp4" mediaSession={{ title: video.title }} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let clip = root.children().get(0).unwrap();
    assert!(clip.has_media_session());
    let meta = clip.media_session();
    assert_eq!(meta.album().to_str().unwrap(), "Live");
    assert_eq!(meta.artwork_url().to_str().unwrap(), "https://example.com/a.jpg");
    assert!((meta.duration_seconds() - 90.0).abs() < 1e-4);
    assert!(meta.title().is_empty(), "a bound title is a binding, not a literal");
    let keys: Vec<String> = clip
        .state_bindings()
        .iter()
        .map(|b| aether_style_kv::effective_binding_key(b).to_string())
        .collect();
    assert!(keys.contains(&"mediaSession.title".to_string()), "{keys:?}");
    assert!(keys.contains(&"mediaSession.artist".to_string()), "{keys:?}");
    assert_eq!(clip.media_background(), MediaBackgroundPolicy::Audio);
    assert_eq!(clip.media_pip(), MediaPipPolicy::Auto);
    assert!(clip.media_remote_playback());
    let triggers: Vec<String> =
        clip.actions().iter().map(|a| a.trigger().to_str().unwrap().to_string()).collect();
    assert!(triggers.contains(&"onPipChange".to_string()), "{triggers:?}");
    assert!(triggers.contains(&"onNextTrack".to_string()), "{triggers:?}");

    let song = root.children().get(1).unwrap();
    assert_eq!(song.media_session().title().to_str().unwrap(), "Song");
    assert!(!song.media_remote_playback());

    let plain = root.children().get(2).unwrap();
    assert!(!plain.has_media_session());
    assert_eq!(plain.media_pip(), MediaPipPolicy::Unspecified);

    let cmd_of = |i: usize| {
        let node = root.children().get(i).unwrap();
        node.actions().get(0).unwrap().commands().get(0).unwrap()
    };
    assert_eq!(cmd_of(3).media_control_params().command(), MediaCommand::EnterPip);
    assert_eq!(cmd_of(4).media_control_params().command(), MediaCommand::ExitPip);
    assert_eq!(cmd_of(5).media_control_params().command(), MediaCommand::RequestRemotePlayback);
    assert_eq!(cmd_of(5).media_control_params().target_node_id().to_str().unwrap(), "clip");

    // Every field bound: the message is still present, so the node may own the session.
    let bound = root.children().get(6).unwrap();
    assert!(bound.has_media_session());
    assert!(bound.media_session().title().is_empty());
}

#[test]
fn test_media_attributes_reject_bindings_and_bad_words() {
    let tsx = r#"
            export default function Player() {
                const [mode, setMode] = useState('auto');
                const meta = { title: 'x' };
                return (
                    <Box id="root">
                        <Video id="a" src="https://example.com/a.mp4" pip={mode} />
                        <Video id="b" src="https://example.com/b.mp4" mediaSession={meta} />
                        <Video id="c" src="https://example.com/c.mp4" pip="always" background="music" />
                        <Audio id="d" src="https://example.com/d.mp3" pip="auto" mediaSession={{ subtitle: 'x' }} />
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("media.tsx"), &mut sink);
    let count = |code: &str| sink.diagnostics().iter().filter(|d| d.code == code).count();
    assert_eq!(count("AE1097"), 2, "{:?}", sink.diagnostics());
    // `pip="always"`, `background="music"`, `pip` on <Audio>, `mediaSession.subtitle`.
    assert_eq!(count("AE1066"), 4, "{:?}", sink.diagnostics());
}

#[test]
fn test_baseline_video_warns_ae2115_on_adaptive_url_or_track_child() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            export default function AdaptiveOnBaseline() {
                return (
                    <Box id="root">
                        <Video id="hls" src="https://example.com/live.m3u8" />
                        <Video id="dash" src="https://example.com/vod.mpd" />
                        <Video id="subtitled" src="https://example.com/clip.mp4">
                            <track kind="subtitles" src="https://example.com/en.vtt" srcLang="en" />
                        </Video>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("adaptive.tsx"), &mut sink);
    let ae2115: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE2115").collect();
    assert_eq!(ae2115.len(), 3, "Expected 3 AE2115 warnings, got: {:?}", ae2115);
    for d in ae2115 {
        assert_eq!(d.severity, DiagnosticSeverity::Warning);
        assert!(
            d.suggested_fix.as_deref().unwrap_or("").contains("@aether/media-player"),
            "Expected suggested_fix to mention @aether/media-player, got: {:?}",
            d.suggested_fix
        );
    }
}

#[test]
fn test_use_media_with_a_node_id_emits_ae1052_pointing_at_use_video() {
    use aether_web_ssr::DiagnosticSeverity;
    // The migration hazard. `useMedia('clip')` was valid yesterday and
    // returned a controller; today it is a query that evaluates to false.
    // Compiling it silently would turn a working player into a dead
    // button with nothing in the console, so it is an error, and the fix
    // has to name the hook that replaced it.
    let tsx = r#"
            export default function Player() {
                const player = useMedia('clip');
                return (
                    <Box id="root">
                        <Button id="play" onClick={() => player.play()} />
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("player.tsx"), &mut sink);
    let diag = sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1052")
        .expect("Missing AE1052 for the old playback spelling of useMedia");
    assert_eq!(diag.severity, DiagnosticSeverity::Error);
    assert!(
        diag.suggested_fix.as_ref().map_or(false, |f| f.contains("useVideo('clip')")),
        "AE1052 must name the hook that took over playback: {:?}",
        diag.suggested_fix
    );
}

#[test]
fn test_use_media_grades_web_only_features_by_their_parity_cost() {
    use aether_web_ssr::DiagnosticSeverity;
    // A media feature outside the lowerable subset is answered accurately
    // on web by `matchMedia` and is `false` on Android and iOS. What that
    // `false` costs is the same question the web-only *style* tiers already
    // answer, so the grading reuses their two classes rather than inventing
    // a third rule: AE1054 (warning) for an enhancement, AE1055 (error) for
    // a breakpoint. AE1052 is reserved for text that is not a media query.
    //
    // `min-resolution` picks a sharper asset into an identically sized box:
    // mobile showing the 1x image is the behaviour mobile has today. That
    // is `WebOnlyKind::Additive`, so it warns and compiles.
    let additive = r#"
            export default function Retina() {
                const crisp = useMedia('(min-width: 768px) and (min-resolution: 2dppx)');
                return (
                    <Box id="root">
                        <Image id="img" src={crisp ? '/2x.png' : '/1x.png'} />
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let compiled = compile_tsx_with_sink(additive, Path::new("retina.tsx"), &mut sink);
    let diag = sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1054")
        .expect("Missing AE1054 for a web-only media feature");
    assert_eq!(
        diag.severity,
        DiagnosticSeverity::Warning,
        "An enhancement feature must not fail the build: {:?}",
        diag.message
    );
    assert!(
        diag.message.contains("min-resolution"),
        "AE1054 must quote the query it graded: {:?}",
        diag.message
    );
    assert!(
        compiled.is_ok(),
        "The query still has to compile -- web answers it for real via matchMedia"
    );
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE1052"),
        "A query that compiled is not 'unrecognized'"
    );

    // `em` is a real breakpoint whose pixel position depends on a font size
    // resolved at render time. Web puts the breakpoint where the browser
    // computes it; mobile cannot, so the layout itself differs. That is
    // `WebOnlyKind::Divergent`, and it is an error.
    let divergent = r#"
            export default function Fluid() {
                const isWide = useMedia('(min-width: 40em)');
                return (
                    <Box id="root">
                        <Text id="t">{isWide ? 'wide' : 'narrow'}</Text>
                    </Box>
                );
            }
        "#;
    let mut sink2 = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(divergent, Path::new("fluid.tsx"), &mut sink2);
    let diag2 = sink2
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE1055")
        .expect("Missing AE1055 for an em-based breakpoint");
    assert_eq!(
        diag2.severity,
        DiagnosticSeverity::Error,
        "A moved breakpoint is a parity break, not an enhancement: {:?}",
        diag2.message
    );
}

#[test]
fn test_unlowerable_media_clause_is_false_on_mobile_not_dropped() {
    // The clause Aether cannot lower must reach the mobile AST as an
    // explicit `false`, ANDed with the clauses it can. Dropping it instead
    // would leave `(min-width: 768px)` standing alone, which matches on
    // every wide screen rather than only high-density ones -- a query that
    // is wrong more often than it is right.
    let tsx = r#"
            export default function Retina() {
                const crisp = useMedia('(min-width: 768px) and (min-resolution: 2dppx)');
                return (
                    <Box id="root">
                        <Image id="img" src={crisp ? '/2x.png' : '/1x.png'} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let img = root.children().get(0).unwrap();
    let binding = img
        .state_bindings()
        .iter()
        .find(|b| aether_style_kv::effective_binding_key(*b) == "url")
        .unwrap();

    // `crisp ? a : b` -> the ternary's condition reads the derived key; the
    // mobile predicate is the `MediaQuery.fallback` registered for it.
    let cond = binding.ast().call_expr().args().get(0).unwrap();
    let mq = media_query_bound_to(&screen, &cond);
    assert_eq!(mq.query().to_str().unwrap(), "(min-width: 768px) and (min-resolution: 2dppx)");
    let fallback = mq.fallback();
    let and = fallback.call_expr();
    assert_eq!(and.function().to_str().unwrap(), "_&&_");

    let lowerable = and.args().get(0).unwrap();
    assert_eq!(
        lowerable.call_expr().args().get(0).unwrap().ident_expr().name().to_str().unwrap(),
        "sys.viewportWidth",
        "The clause Aether can lower must survive"
    );

    let unlowerable = and.args().get(1).unwrap();
    assert!(
        !unlowerable.const_expr().bool_value(),
        "The clause only matchMedia can answer must be a literal false on mobile"
    );
}

#[test]
fn test_use_theme_default_argument_and_metadata() {
    let tsx = r#"
            export const metadata = {
                title: 'Studio',
                theme: 'dark',
            };

            export default function StudioDemo() {
                const { theme, setTheme } = useTheme('dark');
                return (
                    <Box id="root">
                        <Button id="btnToggle" onClick={() => setTheme(theme === 'dark' ? 'light' : 'dark')}>Toggle</Button>
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let initial_state = screen.initial_state();
    let sys_theme_val = initial_state.get("sys.theme").expect("sys.theme should be present");
    assert_eq!(sys_theme_val.string_value().to_str().unwrap(), "dark");
}

#[test]
fn test_state_key_nested_and_dotted_is_valid() {
    let tsx = r#"
            export default function DottedState() {
                return (
                    <Box id="root">
                        <Input id="i1" stateKey="user.profile.name" />
                        <Input id="i2" stateKey="state.username" />
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("dotted.tsx"), &mut sink);
    // Verify no AE1010 or error diagnostics were emitted
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1010"));
    assert_eq!(sink.error_count(), 0);
}

#[test]
fn test_ref_with_use_ref_produces_no_diagnostics() {
    let tsx = r#"
            export default function RefDemo() {
                const boxRef = useRef(null);
                return (
                    <Box id="root" ref={boxRef}>
                        <Text>Ref is silent</Text>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("ref.tsx"), &mut sink);
    // Verify no diagnostics were emitted for ref
    assert!(!sink.diagnostics().iter().any(|d| d.message.to_lowercase().contains("ref")));
}

#[test]
fn test_initial_values_fold_literals_and_report_the_rest() {
    let tsx = r#"
            const LIMIT = 10;
            async function submitAction(prev, data) { return { ok: true }; }
            function Counter({ start }) {
                const [n, setN] = useState(start);
                return <Text>{n}</Text>;
            }
            export default function App() {
                const [neg, setNeg] = useState(-1);
                const [flag, setFlag] = useState(!true);
                const [lazy, setLazy] = useState(() => ({ a: [1, , 2], "b-c": `x` }));
                const [lim, setLim] = useState(LIMIT);
                const [typed, setTyped] = useState(5 as number);
                const [now, setNow] = useState(Date.now());
                const [form, submit, pending] = useActionState(submitAction, { ok: false });
                return (
                    <VStack>
                        <Text>{neg}</Text>
                        <Counter start={3} />
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("init.tsx"), &mut sink).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let state = screen.initial_state();
    let get = |k: &str| state.get(k).unwrap_or_else(|| panic!("no initial state `{k}`: {state:?}"));
    // `useState(-1)` was null: the unary minus had no arm.
    assert_eq!(get("neg").int_value(), -1);
    assert!(!get("flag").bool_value());
    // Lists and objects travel natively, never as JSON text in the string arm;
    // an elision is null.
    let lazy = get("lazy");
    assert!(lazy.has_struct_value() && !lazy.has_string_value(), "{lazy:?}");
    assert_eq!(
        aether_literal_json::literal_value_to_json(&lazy),
        serde_json::json!({ "a": [1, null, 2], "b-c": "x" })
    );
    assert_eq!(get("lim").int_value(), 10);
    assert_eq!(get("typed").int_value(), 5);
    assert_eq!(get("Counter_0__n").int_value(), 3, "a prop bound to a literal folds");
    // `useActionState(action, initial)`: the initial value is the second
    // argument, not the action.
    assert_eq!(
        aether_literal_json::literal_value_to_json(&get("form")),
        serde_json::json!({ "ok": false })
    );
    assert!(!get("form_pending").bool_value());
    // A dynamic initializer seeds `null` in static initial_state and is
    // computed when the screen's lifecycle scope mounts -- as a typed
    // `now ?? Date.now()` when CEL expresses it -- without emitting AE1059
    // and without a boot script.
    let now = get("now");
    assert!(
        !now.has_int_value()
            && !now.has_string_value()
            && !now.has_double_value()
            && !now.has_bool_value(),
        "{now:?}"
    );
    let warnings: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1059").collect();
    assert!(
        warnings.is_empty(),
        "expected no AE1059 with scripting enabled: {:?}",
        sink.diagnostics()
    );
    let script_mod = screen.script_module().to_str().unwrap();
    assert!(!script_mod.contains("`now`"), "expected no boot initializer for `now`: {script_mod}");
    let scope = screen.lifecycle_scopes().get(0).expect("the screen's scope");
    assert_eq!(scope.id().to_str().unwrap(), "screen");
    assert!(!scope.has_guard());
    let init = scope.on_mount().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(init.set_state_params().key().to_str().unwrap(), "now");
    assert_eq!(init.set_state_params().value_expr().call_expr().function().to_str().unwrap(), "??");

    // With scripting disabled (`scripting: false`), a dynamic `useState`
    // initializer CEL expresses is computed on mount all the same: no
    // `AE1059` (one only a script computes still is; see
    // `unguarded_dynamic_state_only_a_script_computes_keeps_its_place_in_order`).
    let mut lean_sink = aether_web_ssr::DiagnosticSink::new();
    let lean_opts = crate::CompileOptions {
        profile: CompilerProfile::Permissive,
        scripting: false,
        trust: crate::Trust::Trusted,
        resolve_dir: None,
        initial_state: None,
        component_libraries: &[],
    };
    let resolver = crate::DiskFileResolver;
    let _ = crate::compile(
        crate::Source::Text { text: tsx, path: Path::new("init.tsx") },
        &resolver,
        &lean_opts,
        &mut lean_sink,
    )
    .expect("Lean compilation failed");
    assert!(
        !lean_sink.diagnostics().iter().any(|d| d.code == "AE1059"),
        "{:?}",
        lean_sink.diagnostics()
    );
}

/// `useState(helper())` where `helper` is a top-level function of no
/// parameters returning a literal (`createEmptyBoard()`) folds to that
/// literal: it ships as initial state rather than being computed on mount.
/// A helper with logic is still computed at run time.
#[test]
fn test_use_state_folds_pure_helper_initializer() {
    let tsx = r#"
            type Cell = 0 | 1 | 2;
            function createEmptyBoard(): Cell[][] {
              return [[0, 0, 0], [0, 0, 0]];
            }
            const makeRow = () => [2, 2];
            function withLoop(): number[] {
              const out = [];
              for (let i = 0; i < 3; i++) out.push(i);
              return out;
            }
            function withArg(n: number): number[] { return [n]; }
            export default function App() {
                const [board, setBoard] = useState<Cell[][]>(createEmptyBoard());
                const [row, setRow] = useState(makeRow());
                const [looped, setLooped] = useState(withLoop());
                const [arg, setArg] = useState(withArg(1));
                return <Text>{`${board.length} ${row.length} ${looped.length} ${arg.length}`}</Text>;
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("fold.tsx"), &mut sink).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let state = screen.initial_state();
    let json = |k: &str| {
        aether_literal_json::literal_value_to_json(
            &state.get(k).unwrap_or_else(|| panic!("no initial state `{k}`: {state:?}")),
        )
    };
    assert_eq!(json("board"), serde_json::json!([[0, 0, 0], [0, 0, 0]]));
    assert_eq!(json("row"), serde_json::json!([2, 2]), "a `const` arrow helper folds too");
    assert_eq!(json("looped"), serde_json::Value::Null, "a helper with logic runs on mount");
    assert_eq!(json("arg"), serde_json::Value::Null, "a call with arguments runs on mount");
    let mount_keys: Vec<String> = screen
        .lifecycle_scopes()
        .iter()
        .flat_map(|s| s.on_mount().iter().map(|a| a.to_owned()).collect::<Vec<_>>())
        .flat_map(|a| {
            a.commands()
                .iter()
                .map(|c| c.set_state_params().key().to_str().unwrap_or_default().to_string())
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(!mount_keys.contains(&"board".to_string()), "{mount_keys:?}");
    assert!(!mount_keys.contains(&"row".to_string()), "{mount_keys:?}");
}

#[test]
fn test_use_query_hook_extraction() {
    let tsx = r#"
            export default function CatalogScreen() {
                const [items, { loading, error, refetch }] = useQuery(
                    "catalog",
                    { fetchUrl: "/api/items", staleTimeMs: 5000 }
                );
                return (
                    <Box id="root">
                        <Text text={loading ? "Loading..." : error ? error : "Loaded"} />
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, Path::new("catalog.tsx"), &mut sink)
        .expect("Compilation failed");
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    assert_eq!(screen.resources().len(), 1);
    let res = screen.resources().get(0).unwrap();
    assert_eq!(res.id().to_str().unwrap(), "catalog");
    assert_eq!(res.fetch_url().to_str().unwrap(), "/api/items");
    assert_eq!(res.stale_time_ms(), 5000);
    // Defaults for the two keys the compiler seeds into initial state.
    assert_eq!(res.loading_key().to_str().unwrap(), "catalog_loading");
    assert_eq!(res.error_key().to_str().unwrap(), "catalog_error");
}

#[test]
fn use_entity_set_declares_its_entity_type() {
    let tsx = r#"
            export default function CatalogScreen() {
                const [items] = useEntitySet("catalog", { fetchUrl: "/api/items", entityType: "product" });
                const [rows] = useQuery("rows", { fetchUrl: "/api/rows", entityType: "ignored" });
                return <Box id="root"><Text text={items.length + rows.length} /></Box>;
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, Path::new("catalog.tsx"), &mut sink)
        .expect("Compilation failed");
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    let by_id =
        |id: &str| screen.resources().iter().find(|r| r.id().to_str().unwrap() == id).expect(id);
    assert_eq!(by_id("catalog").entity_type().to_str().unwrap(), "product");
    // A plain resource is never an entity set.
    assert_eq!(by_id("rows").entity_type().to_str().unwrap(), "");
    assert!(sink.diagnostics().iter().all(|d| d.code != "AE1082"), "{:?}", sink.diagnostics());
}

#[test]
fn use_entity_set_without_a_literal_entity_type_is_ae1082() {
    let tsx = r#"
            export default function CatalogScreen() {
                const kind = "product";
                const [a] = useEntitySet("a", { fetchUrl: "/api/a" });
                const [b] = useEntitySet("b", { fetchUrl: "/api/b", entityType: kind });
                const [c] = useEntitySet("c", { fetchUrl: "/api/c", entityType: "x:y" });
                return <Box id="root"><Text text={a.length + b.length + c.length} /></Box>;
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("catalog.tsx"), &mut sink);
    let errors: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1082").collect();
    assert_eq!(errors.len(), 3, "{:?}", sink.diagnostics());
    assert_eq!(errors[0].severity, DiagnosticSeverity::Error);
    assert!(errors[0].message.contains("useEntitySet('a'"), "{}", errors[0].message);
}

#[test]
fn test_destructured_refetch_lowers_to_a_fetch_command() {
    // `refetch` is part of the documented `useEntitySet` surface and the
    // Kotlin extractor already binds it, but JSX used to drop it: the name
    // resolved to nothing and the button did nothing at run time.
    //
    // It cannot ride the `loading`/`error` path because it is a function,
    // not a value, and it cannot ride the `fetchResource(id)` matcher
    // either, because it is called with no arguments at all.
    let tsx = r#"
            export default function Catalog() {
                const [items, { loading, error, refetch }] = useEntitySet("catalog", { fetchUrl: "/api/catalog", entityType: "item" });
                return (
                    <Box id="root">
                        <Button onClick={() => { refetch(); }}>Refresh</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, Path::new("catalog.tsx"), &mut sink)
        .expect("Compilation failed");

    // The name must not be reported as unreachable: it is consumed by the
    // lowering rather than read as a variable.
    let unreachable: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1051")
        .map(|d| d.message.as_str())
        .collect();
    assert!(unreachable.is_empty(), "refetch must not be AE1051: {unreachable:?}");

    // And it must reach the client as a real command, not a script call.
    let screen = UIScreen::parse(&bytes).expect("Protobuf parse failed");
    fn find_fetch(node: &layout_rust_proto::UINodeView<'_>) -> Option<String> {
        for action in node.actions().iter() {
            for cmd in action.commands().iter() {
                if cmd.r#type() == CommandType::FetchResource {
                    return Some(
                        cmd.fetch_resource_params().resource_id().to_str().unwrap().to_string(),
                    );
                }
            }
        }
        node.children().iter().find_map(|c| find_fetch(&c))
    }
    assert_eq!(
        find_fetch(&screen.root()).as_deref(),
        Some("catalog"),
        "refetch() must lower to a FetchResource command for its own resource"
    );
}

#[test]
fn test_use_resource_options_land_on_resource_fields() {
    let tsx = r#"
            export default function Feed() {
                const [page, setPage] = useState(1);
                const [posts] = useQuery("posts", {
                    fetchUrl: "/api/posts",
                    staleTimeMs: 1000,
                    revalidateOnFocus: true,
                    loadingKey: "feedBusy",
                    errorKey: "feedErr",
                    tags: ["feed", "posts"],
                    enabled: page > 0,
                    appendKey: "posts_append",
                    cursorKey: "posts_cursor",
                    maxRetries: 3,
                    retryBackoffMs: 250,
                    persistMode: "database",
                });
                return <Box id="root"><Text text="x" /></Box>;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let res = screen.resources().get(0).unwrap();
    assert_eq!(res.fetch_url().to_str().unwrap(), "/api/posts");
    assert_eq!(res.stale_time_ms(), 1000);
    assert!(res.revalidate_on_focus());
    assert_eq!(res.loading_key().to_str().unwrap(), "feedBusy");
    assert_eq!(res.error_key().to_str().unwrap(), "feedErr");
    let tags: Vec<String> = res.tags().iter().map(|t| t.to_str().unwrap().to_string()).collect();
    assert_eq!(tags, vec!["feed".to_string(), "posts".to_string()]);
    assert!(res.has_enabled_expr());
    assert_eq!(res.append_key().to_str().unwrap(), "posts_append");
    assert_eq!(res.cursor_key().to_str().unwrap(), "posts_cursor");
    assert_eq!(res.max_retries(), 3);
    assert_eq!(res.retry_backoff_ms(), 250);
    assert_eq!(res.persist_mode(), layout_rust_proto::PersistStorageMode::PersistDatabase);
    // The author-named keys are the ones seeded into initial state.
    assert!(screen.initial_state().get("feedBusy").is_some());
    assert!(screen.initial_state().get("feedErr").is_some());
    assert!(screen.initial_state().get("posts_loading").is_none());
}

/// A [`HookDecl`] as one line: the variant, the names in their roles, and
/// whether the call gave a value.
fn describe_hook(decl: Option<HookDecl<'_>>) -> String {
    fn name(role: &str, n: &Option<HookName<'_>>) -> String {
        n.as_ref().map(|n| format!(" {role}={}", n.name)).unwrap_or_default()
    }
    fn names(role: &str, ns: &[HookName<'_>]) -> String {
        if ns.is_empty() {
            String::new()
        } else {
            format!(" {role}={}", ns.iter().map(|n| n.name).collect::<Vec<_>>().join(","))
        }
    }
    fn given(role: &str, e: Option<&Expression<'_>>) -> String {
        e.map(|_| format!(" {role}=yes")).unwrap_or_default()
    }
    match decl {
        None => "-".to_string(),
        Some(HookDecl::State(d)) => format!(
            "State({:?}){}{}{}{}",
            d.store,
            name("value", &d.value),
            name("setter", &d.setter),
            name("pending", &d.pending),
            given("initial", d.initial)
        ),
        Some(HookDecl::Experiment { flag, default, name: n }) => {
            format!("Experiment({flag}){}{}", name("name", &n), given("default", default))
        }
        Some(HookDecl::CameraPermissions { status, request }) => {
            format!("CameraPermissions{}{}", name("status", &status), name("request", &request))
        }
        Some(HookDecl::Resource(d)) => format!(
            "Resource({:?}){}{}{}{}{}",
            d.kind,
            d.id.map(|id| format!(" id={id}")).unwrap_or_default(),
            name("rows", &d.rows),
            name("loading", &d.loading),
            name("error", &d.error),
            name("refetch", &d.refetch)
        ),
        Some(HookDecl::Entity(d)) => format!(
            "Entity({}){}{}{}{}",
            d.entity_type.unwrap_or_default(),
            given("id", d.id_expr),
            name("value", &d.value),
            name("updater", &d.updater),
            name("remover", &d.remover)
        ),
        Some(HookDecl::Router { kind, name: n }) => format!("Router({kind:?}){}", name("name", &n)),
        Some(HookDecl::Ref { name: n }) => format!("Ref{}", name("name", &n)),
        Some(HookDecl::Playback { target, name: n }) => {
            format!("Playback({target}){}", name("name", &n))
        }
        Some(HookDecl::Media { query, name: n, .. }) => {
            format!("Media({}){}", query.unwrap_or_default(), name("name", &n))
        }
        Some(HookDecl::Dialog { target, name: n }) => {
            format!("Dialog({target}){}", name("name", &n))
        }
        Some(HookDecl::ScrollLink { target, kind, name: n, .. }) => {
            let progress = kind == crate::lower::scroll_link::ScrollLinkKind::Progress;
            format!("ScrollLink({target}, progress={progress}){}", name("name", &n))
        }
        Some(HookDecl::Theme(d)) => format!(
            "Theme{}{}{}{}",
            name("whole", &d.whole),
            names("values", &d.values),
            names("setters", &d.setters),
            given("default", d.default)
        ),
        Some(HookDecl::Translation(d)) => format!(
            "Translation{}{}{}{}",
            name("whole", &d.whole),
            names("controllers", &d.i18n_names),
            names("t", &d.t_names),
            names("ready", &d.ready_names)
        ),
        Some(HookDecl::WindowDimensions(d)) => format!(
            "WindowDimensions{}{}{}",
            name("whole", &d.whole),
            names("widths", &d.widths),
            names("heights", &d.heights),
        ),
        Some(HookDecl::Auth(d)) => {
            let states: Vec<HookName<'_>> =
                d.state_bindings.iter().map(|(n, _)| n.clone()).collect();
            let actions: Vec<HookName<'_>> =
                d.action_bindings.iter().map(|(n, _)| n.clone()).collect();
            format!(
                "Auth{}{}{}",
                name("whole", &d.whole),
                names("states", &states),
                names("actions", &actions),
            )
        }
        Some(HookDecl::Notifications(d)) => {
            let states: Vec<HookName<'_>> =
                d.state_bindings.iter().map(|(n, _)| n.clone()).collect();
            let actions: Vec<HookName<'_>> =
                d.action_bindings.iter().map(|(n, _)| n.clone()).collect();
            format!(
                "Notifications{}{}{}",
                name("whole", &d.whole),
                names("states", &states),
                names("actions", &actions),
            )
        }
    }
}

#[test]
fn test_use_window_dimensions_binds_to_viewport_dimensions() {
    let tsx = r#"
        export default function Responsive() {
            const { width, height } = useWindowDimensions();
            const dims = useWindowDimensions();
            const isWide = width >= 768;
            return (
                <Box id="root" style={{ flexDirection: isWide ? 'row' : 'column' }}>
                    <Text id="t1">{width}x{height}</Text>
                    <Text id="t2">{dims.width}x{dims.height}</Text>
                </Box>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let dir_override = root
        .style_overrides()
        .iter()
        .find(|o| o.field() == layout_rust_proto::StyleField::FlexDirection)
        .expect("flexDirection override");
    let cond = dir_override.value().call_expr().args().get(0).unwrap();
    assert_eq!(cond.call_expr().function().to_str().unwrap(), "_>=_");
    assert_eq!(
        cond.call_expr().args().get(0).unwrap().ident_expr().name().to_str().unwrap(),
        "sys.viewportWidth"
    );
    assert_eq!(cond.call_expr().args().get(1).unwrap().const_expr().int64_value(), 768);
}

/// Every spelling of a `useWindowDimensions()` read lowers to the viewport
/// key the core and web publish: a renamed destructuring, `dims.height`,
/// `dims?.width`, `dims['width']`, and a whole result passed to a child
/// component as a prop and read there.
#[test]
fn test_use_window_dimensions_every_read_spelling_reaches_the_viewport_keys() {
    let tsx = r#"
        function Panel({ size }) {
            return <Box id="panel" style={{ flexDirection: size.width >= 600 ? 'row' : 'column' }} />;
        }
        export default function Responsive() {
            const { width: w, height: h = 0 } = useWindowDimensions();
            const dims = useWindowDimensions();
            return (
                <Box id="root">
                    <Box id="a" style={{ flexDirection: w >= 1 ? 'row' : 'column' }} />
                    <Box id="b" style={{ flexDirection: h >= 2 ? 'row' : 'column' }} />
                    <Box id="c" style={{ flexDirection: dims.height >= 3 ? 'row' : 'column' }} />
                    <Box id="d" style={{ flexDirection: dims?.width >= 4 ? 'row' : 'column' }} />
                    <Box id="e" style={{ flexDirection: dims['width'] >= 5 ? 'row' : 'column' }} />
                    <Panel size={dims} />
                </Box>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let compared_key = |id: &str| -> String {
        let node = root
            .children()
            .iter()
            .find(|c| c.id().to_str().unwrap() == id)
            .unwrap_or_else(|| panic!("no node {id}"));
        let o = node
            .style_overrides()
            .iter()
            .find(|o| o.field() == layout_rust_proto::StyleField::FlexDirection)
            .unwrap_or_else(|| panic!("{id}: no flexDirection override"));
        let cond = o.value().call_expr().args().get(0).unwrap();
        cond.call_expr().args().get(0).unwrap().ident_expr().name().to_str().unwrap().to_string()
    };
    assert_eq!(compared_key("a"), "sys.viewportWidth");
    assert_eq!(compared_key("b"), "sys.viewportHeight");
    assert_eq!(compared_key("c"), "sys.viewportHeight");
    assert_eq!(compared_key("d"), "sys.viewportWidth");
    assert_eq!(compared_key("e"), "sys.viewportWidth");
    assert_eq!(compared_key("panel"), "sys.viewportWidth");
}

/// Every hook the compiler knows, read off its declaration alone (no
/// compiler, no semantic pass): the variant, the names in their roles for
/// each pattern shape the hook accepts, and what the call was given. A
/// declaration that is not a hook call is `None`, whatever it is called.
#[test]
fn parse_hook_reads_every_hook_off_its_declaration() {
    let src = r#"
        const [count, setCount] = useState(0);
        const [n = 0, setN] = React.useState();
        const [token, setToken] = useSession("t");
        const [draft] = useStorage("");
        const [shown, setShown] = useOptimistic(real);
        const [form, submit, pending] = useActionState(action, { ok: false });
        const flag = useExperiment("new_nav", true);
        const [flag2] = useExperiment("beta");
        const [status, request] = useCameraPermissions();
        const [rows, { loading, error: failed, refetch }] = useQuery("orders", { staleTime: 5 });
        const [order, updateOrder, removeOrder] = useEntity("order", selectedOrderId);
        const [set] = useEntitySet("orders", { entityType: "order" });
        const router = useRouter();
        const nav = useNavigate();
        const box = useRef(null);
        const player = useVideo("v1");
        const sound = useAudio(id);
        const wide = useMedia("(min-width: 640px)");
        const dialog = useDialog("confirm");
        const t = useTheme("dark");
        const { theme, setTheme } = useColorScheme();
        const [mode, setMode] = useTheme();
        const { t: tr, i18n, ready } = useTranslation();
        const [tr2, i18n2, ready2] = useTranslation();
        const { width } = useWindowDimensions();
        const total = compute(1);
        const styles = StyleSheet.create({});
        const plain = 3;
    "#;
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, src, SourceType::tsx()).parse();
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut seen = Vec::new();
    for stmt in &parsed.program.body {
        let Statement::VariableDeclaration(decl) = stmt else {
            continue;
        };
        for d in &decl.declarations {
            seen.push(describe_hook(parse_hook(&d.id, d.init.as_ref().expect("an initializer"))));
        }
    }
    assert_eq!(
        seen,
        vec![
            "State(State) value=count setter=setCount initial=yes",
            "State(State) value=n setter=setN",
            "State(Session) value=token setter=setToken initial=yes",
            "State(Storage) value=draft initial=yes",
            "State(Optimistic) value=shown setter=setShown initial=yes",
            "State(ActionState) value=form setter=submit pending=pending initial=yes",
            "Experiment(new_nav) name=flag default=yes",
            "Experiment(beta) name=flag2",
            "CameraPermissions status=status request=request",
            "Resource(Query) id=orders rows=rows loading=loading error=failed refetch=refetch",
            "Entity(order) id=yes value=order updater=updateOrder remover=removeOrder",
            "Resource(EntitySet) id=orders rows=set",
            "Router(Router) name=router",
            "Router(Navigate) name=nav",
            "Ref name=box",
            "Playback(v1) name=player",
            "Playback() name=sound",
            "Media((min-width: 640px)) name=wide",
            "Dialog(confirm) name=dialog",
            "Theme whole=t default=yes",
            "Theme values=theme setters=setTheme",
            "Theme values=mode setters=setMode",
            "Translation controllers=i18n t=tr ready=ready",
            "Translation controllers=i18n2 t=tr2 ready=ready2",
            "WindowDimensions widths=width",
            "-",
            "-",
            "-",
        ]
    );
}

/// The seed folding is one path for every hook that has a seed: a JSON-text
/// string is a string where the seed only reaches the clients typed (a
/// state's initial value) and `AE1069`, shipping as null, where a client
/// also reads it back from untyped text (an experiment's default); a value
/// that does not fold is `AE1059` for each of them, and the experiment
/// keeps its `false`. `useOptimistic` starts from another state's value by
/// design and is not reported.
#[test]
fn seed_folding_is_one_path_for_every_hook() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            export default function App() {
                const [rows, setRows] = useState("[1,2]");
                const flag = useExperiment("beta", "{}");
                const [shown, setShown] = useOptimistic(rows);
                const slow = useExperiment("slow", Date.now());
                const t = useTheme(pickTheme());
                return <Text>{rows}</Text>;
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    // Permissive: parity aborts on the `AE1069` errors, and the seeds are
    // what is under test.
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("seeds.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let state = screen.initial_state();
    let get = |k: &str| state.get(k).unwrap_or_else(|| panic!("no initial state `{k}`: {state:?}"));
    let is_null = |k: &str| {
        let v = get(k);
        !v.has_int_value() && !v.has_string_value() && !v.has_double_value() && !v.has_bool_value()
    };
    assert_eq!(get("rows").string_value(), "[1,2]", "{:?}", get("rows"));
    assert!(is_null("sys.experiments.beta"), "{:?}", get("sys.experiments.beta"));
    assert!(is_null("_opt_shown"), "{:?}", get("_opt_shown"));
    assert!(!get("sys.experiments.slow").bool_value(), "{:?}", get("sys.experiments.slow"));
    assert!(state.get("sys.theme").is_none(), "{state:?}");

    // (code, the line it points at), sorted.
    let mut findings: Vec<(String, String)> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1069" || d.code == "AE1059")
        .map(|d| (d.code.clone(), d.span.snippet.trim().to_string()))
        .collect();
    findings.sort();
    let expected = [
        ("AE1059", "const slow = useExperiment(\"slow\", Date.now());"),
        ("AE1059", "const t = useTheme(pickTheme());"),
        ("AE1069", "const flag = useExperiment(\"beta\", \"{}\");"),
    ];
    assert_eq!(
        findings,
        expected.iter().map(|(c, s)| (c.to_string(), s.to_string())).collect::<Vec<_>>(),
        "{:?}",
        sink.diagnostics()
    );
    for d in sink.diagnostics() {
        match d.code.as_str() {
            "AE1069" => assert_eq!(d.severity, DiagnosticSeverity::Error, "{d:?}"),
            "AE1059" => assert_eq!(d.severity, DiagnosticSeverity::Warning, "{d:?}"),
            _ => {}
        }
    }
}

/// A string seed that looks like JSON ships as that string wherever the seed
/// only reaches the clients through the typed `initial_state` (`useState`,
/// `useSession`): the code editor seeded with a JSON document needs no
/// trailing-newline workaround. It stays `AE1069` where a client also reads
/// it back from untyped text, each naming why: `useStorage` (persisted as
/// text on the native clients) and the state of an instance rendered under
/// a condition (reset by a `SET_STATE` literal on unmount).
#[test]
fn json_text_string_seeds_ship_as_strings_unless_read_back_untyped() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            function Draft() {
                const [draft, setDraft] = useState("[\"a\"]");
                return <Text>{draft}</Text>;
            }
            export default function App() {
                const [code, setCode] = useState('{\n  "kind": "plan2d",\n  "walls": []\n}');
                const [rows, setRows] = useSession("[1,2]");
                const [saved, setSaved] = useStorage("{}");
                const [show, setShow] = useState(false);
                return (
                    <Box>
                        <textarea id="editor" value={code} onChange={(e) => setCode(e.target.value)} />
                        <Text>{rows}</Text>
                        <Text>{saved}</Text>
                        {show && <Draft />}
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("json_seeds.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let state = screen.initial_state();
    let string_of = |k: &str| {
        state
            .get(k)
            .filter(|v| v.has_string_value())
            .map(|v| v.string_value().to_string())
            .unwrap_or_else(|| panic!("no string initial state `{k}`: {state:?}"))
    };
    assert_eq!(string_of("code"), "{\n  \"kind\": \"plan2d\",\n  \"walls\": []\n}");
    assert_eq!(string_of("session.rows"), "[1,2]");
    let refused: Vec<(String, bool)> = state
        .iter()
        .filter(|(k, _)| k.to_str().is_ok_and(|k| k == "storage.saved" || k.ends_with("__draft")))
        .map(|(k, v)| (k.to_str().unwrap_or_default().to_string(), v.has_string_value()))
        .collect();
    assert_eq!(refused.len(), 2, "{state:?}");
    for (key, shipped_string) in refused {
        assert!(!shipped_string, "`{key}` must ship as null: {state:?}");
    }

    let findings: Vec<String> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1069")
        .inspect(|d| assert_eq!(d.severity, DiagnosticSeverity::Error, "{d:?}"))
        .map(|d| d.message.clone())
        .collect();
    assert_eq!(findings.len(), 2, "{:?}", sink.diagnostics());
    for reason in ["`useStorage` values persist as untyped text", "renders under a condition"] {
        assert!(findings.iter().any(|m| m.contains(reason)), "{reason:?} in {findings:?}");
    }
}

/// Structured seeds go on the wire as native `list_value` / `struct_value`
/// through the shared encoder: nested arrays of objects, ints and doubles
/// kept apart, empty arrays and objects kept as such.
#[test]
fn structured_seeds_are_native_lists_and_structs() {
    let tsx = r#"
            export default function App() {
                const [rows, setRows] = useState([{ id: "007", n: 1, x: 1.5, tags: ["a", "b"] }, { id: "8", n: -2, x: 0.25, tags: [] }]);
                const [mixed, setMixed] = useState([1, 2.5, -3, 1e21]);
                const [none, setNone] = useState([]);
                const [blank, setBlank] = useState({});
                const [nested, setNested] = useState({ grid: [[1, 2], [3]], meta: { ok: true } });
                return <Text>{rows.length}</Text>;
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("seeds.tsx"), &mut sink).expect("compiles");
    assert_eq!(sink.error_count(), 0, "{}", sink.to_text());
    let screen = UIScreen::parse(&pb).expect("parse");
    let state = screen.initial_state();
    let get = |k: &str| state.get(k).unwrap_or_else(|| panic!("no initial state `{k}`"));
    for key in ["rows", "mixed", "none", "blank", "nested"] {
        assert!(!get(key).has_string_value(), "`{key}` must not be JSON text: {:?}", get(key));
    }

    let rows = get("rows");
    assert!(rows.has_list_value());
    assert_eq!(
        aether_literal_json::literal_value_to_json(&rows),
        serde_json::json!([
            { "id": "007", "n": 1, "x": 1.5, "tags": ["a", "b"] },
            { "id": "8", "n": -2, "x": 0.25, "tags": [] }
        ])
    );
    let first = rows.list_value().items().get(0).unwrap();
    assert!(first.struct_value().fields().get("id").unwrap().has_string_value());
    assert!(first.struct_value().fields().get("n").unwrap().has_int_value());
    assert!(first.struct_value().fields().get("x").unwrap().has_double_value());

    let mixed = get("mixed");
    let kinds: Vec<&str> = mixed
        .list_value()
        .items()
        .iter()
        .map(|v| {
            if v.has_int_value() {
                "int"
            } else if v.has_double_value() {
                "double"
            } else {
                "?"
            }
        })
        .collect();
    // 1e21 is past i64, so it stays a double.
    assert_eq!(kinds, ["int", "double", "int", "double"]);

    let none = get("none");
    assert!(none.has_list_value() && none.list_value().items().is_empty(), "{none:?}");
    let blank = get("blank");
    assert!(blank.has_struct_value() && blank.struct_value().fields().len() == 0, "{blank:?}");

    assert_eq!(
        aether_literal_json::literal_value_to_json(&get("nested")),
        serde_json::json!({ "grid": [[1, 2], [3]], "meta": { "ok": true } })
    );
}

/// The encoder never reads a string as JSON: `"[1]"` is a string.
#[test]
fn json_looking_strings_encode_as_strings() {
    for text in ["[1]", "{}", "{\"a\":1}"] {
        let lv = crate::lower::json_to_literal_value(&serde_json::json!(text));
        assert!(lv.has_string_value() && !lv.has_list_value() && !lv.has_struct_value());
        assert_eq!(lv.string_value().to_str().unwrap(), text);
    }
    // A top-level null is the empty value, as it always was.
    let null = crate::lower::json_to_literal_value(&serde_json::Value::Null);
    assert!(!null.has_string_value() && !null.has_int_value() && !null.has_list_value());
}

/// `useQuery` rows are the resource id itself, the key every client writes
/// the body under; `loading` / `error` bind to the keys the `Resource`
/// names, including a `loadingKey` / `errorKey` override.
#[test]
fn use_query_binds_rows_to_the_id_and_status_to_the_resource_keys() {
    let tsx = r#"
            export default function App() {
                const [orders, { loading, error }] = useQuery("orders", { fetchUrl: "/api/orders", loadingKey: "busy", errorKey: "oops" });
                const [users, { loading: usersLoading }] = useQuery("users", "/api/users");
                return (
                    <VStack>
                        <Text id="orders">{orders.length}</Text>
                        <Text id="loading">{loading ? "yes" : "no"}</Text>
                        <Text id="error">{error ? "bad" : "ok"}</Text>
                        <Text id="users">{usersLoading ? "yes" : users.length}</Text>
                    </VStack>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse");
    let resources: Vec<_> = screen.resources().iter().collect();
    assert_eq!(resources.len(), 2);
    assert_eq!(resources[0].loading_key().to_str().unwrap(), "busy");
    assert_eq!(resources[0].error_key().to_str().unwrap(), "oops");
    assert_eq!(resources[1].loading_key().to_str().unwrap(), "users_loading");
    let state = screen.initial_state();
    assert!(state.get("busy").is_some() && state.get("oops").is_some());
    assert!(state.get("orders_loading").is_none(), "no seed for a key nothing flips");

    let mut atoms = Vec::new();
    fn walk(node: &layout_rust_proto::UINodeView<'_>, out: &mut Vec<String>) {
        for b in node.state_bindings().iter() {
            let mut idents = Vec::new();
            collect_idents(&b.ast(), &mut idents);
            out.push(format!("{}={}", node.id().to_str().unwrap(), idents.join(",")));
        }
        for child in node.children().iter() {
            walk(&child, out);
        }
    }
    fn collect_idents(e: &expr_rust_proto::ExprView<'_>, out: &mut Vec<String>) {
        if e.has_ident_expr() {
            out.push(e.ident_expr().name().to_str().unwrap().to_owned());
        } else if e.has_select_expr() {
            collect_idents(&e.select_expr().operand(), out);
        } else if e.has_call_expr() {
            let call = e.call_expr();
            if call.has_target() {
                collect_idents(&call.target(), out);
            }
            for arg in call.args().iter() {
                collect_idents(&arg, out);
            }
        }
    }
    walk(&screen.root(), &mut atoms);
    let all = atoms.join(" ");
    assert!(!all.contains("resources."), "{all}");
    assert!(all.contains("orders"), "{all}");
    assert!(all.contains("busy"), "{all}");
    assert!(all.contains("oops"), "{all}");
    assert!(!all.contains("orders_loading") && !all.contains("orders_error"), "{all}");
    assert!(all.contains("users_loading") && all.contains("users"), "{all}");
}

#[test]
fn use_translation_lowers_t_and_slices_i18n_catalog() {
    let mut files = HashMap::new();
    files.insert(
        PathBuf::from("locales/en.json"),
        r#"{
            "greeting": "Hello, {{name}}!",
            "items_one": "{{count}} item",
            "items_other": "{{count}} items",
            "status": {
                "ready": "Ready",
                "busy": "Working"
            }
        }"#
        .to_string(),
    );
    files.insert(
        PathBuf::from("locales/en/checkout.json"),
        r#"{
            "summary": {
                "total": "Total: {amount, number, currency:USD}",
                "pay": "Pay now"
            }
        }"#
        .to_string(),
    );
    let resolver = MemoryFileResolver::new(files);
    let tsx = r#"
        import { useState } from 'react';
        import { useTranslation } from 'react-i18next';

        export default function App() {
            const { t, i18n } = useTranslation();
            const { t: tc } = useTranslation('checkout', { keyPrefix: 'summary' });
            const [name] = useState('Ada');
            const [count] = useState(3);
            const [status] = useState('ready');
            const [msg, setMsg] = useState('');
            const hasGreeting = i18n.exists('greeting');
            const hasMissing = i18n.exists('nope.missing');
            return (
                <VStack id="root">
                    <Text id="greet">{t('greeting', { name })}</Text>
                    <Text id="plural">{t('items', { count })}</Text>
                    <Text id="scoped">{tc('total', { amount: 42.5 })}</Text>
                    <Text id="selector">{t($ => $.checkout.summary.pay)}</Text>
                    <Text id="fallback">{t('unlisted.key', 'Inline fallback')}</Text>
                    <Text id="prefixed">{t(`status.${status}`)}</Text>
                    <Text id="exists">{hasGreeting && !hasMissing ? 'yes' : 'no'}</Text>
                    <Button id="btn" onTap={() => {
                        setMsg(tc('pay'));
                    }}>Pay</Button>
                    <Button id="script_btn" onTap={() => {
                        console.log(tc('pay'));
                        setMsg(tc('pay'));
                    }}>Script</Button>
                    <Text id="msg">{msg}</Text>
                </VStack>
            );
        }
    "#;
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: Some(Path::new(".")),
        initial_state: None,
        component_libraries: &[],
    };
    let pb = compile(
        Source::Text { text: tsx, path: Path::new("src/jsx/page.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .expect("compiles");
    assert_eq!(sink.error_count(), 0, "{}", sink.to_text());

    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    fn cel_atoms_with_maps(e: &expr_rust_proto::ExprView<'_>, out: &mut Vec<String>) {
        if e.has_call_expr() {
            let call = e.call_expr();
            out.push(format!("fn:{}", call.function().to_str().unwrap()));
            if call.has_target() {
                cel_atoms_with_maps(&call.target(), out);
            }
            for arg in call.args().iter() {
                cel_atoms_with_maps(&arg, out);
            }
        } else if e.has_ident_expr() {
            out.push(format!("id:{}", e.ident_expr().name().to_str().unwrap()));
        } else if e.has_const_expr() {
            let c = e.const_expr();
            if c.has_string_value() {
                out.push(format!("str:{}", c.string_value().to_str().unwrap()));
            } else if c.has_int64_value() {
                out.push(format!("int:{}", c.int64_value()));
            } else if c.has_double_value() {
                out.push(format!("dbl:{}", c.double_value()));
            } else if c.has_bool_value() {
                out.push(format!("bool:{}", c.bool_value()));
            }
        } else if e.has_struct_expr() {
            for entry in e.struct_expr().entries().iter() {
                cel_atoms_with_maps(&entry.map_key(), out);
                cel_atoms_with_maps(&entry.value(), out);
            }
        }
    }
    let value_atoms = |idx: usize| {
        let node = root.children().get(idx).unwrap();
        let ast = binding_ast(&node, "value");
        let mut out = Vec::new();
        cel_atoms_with_maps(&ast, &mut out);
        out
    };
    assert_eq!(value_atoms(0), ["fn:formatMessage", "str:greeting", "str:name", "id:name"]);
    assert_eq!(value_atoms(1), ["fn:formatMessage", "str:items", "str:count", "id:count"]);
    assert_eq!(
        value_atoms(2),
        ["fn:formatMessage", "str:checkout.summary.total", "str:amount", "dbl:42.5"]
    );
    assert_eq!(value_atoms(3), ["fn:formatMessage", "str:checkout.summary.pay"]);
    assert_eq!(
        value_atoms(4),
        ["fn:formatMessage", "str:unlisted.key", "str:defaultValue", "str:Inline fallback"]
    );
    assert_eq!(value_atoms(5), ["fn:formatMessage", "fn:_+_", "str:status.", "id:status"]);
    // `i18n.exists('greeting')` folds to `true` and `i18n.exists('nope.missing')` to `false`,
    // and the ternary on them to its branch.
    assert_eq!(root.children().get(6).unwrap().text_value().to_str().unwrap(), "yes");

    // Verify native SetState command on `btn` (child 7) uses
    // `formatMessage("checkout.summary.pay")`.
    assert_eq!(set_state_value_atoms(&root, 7), ["fn:formatMessage", "str:checkout.summary.pay"]);

    // Verify script-tier handler on `script_btn` (child 8) rewrote `tc('pay')` to
    // `Aether.i18n.t("checkout.summary.pay")`.
    let script_btn = root.children().get(8).unwrap();
    let script = script_btn.actions().get(0).unwrap().script_payload().to_str().unwrap();
    assert!(
        script.contains("Aether.i18n.t(\"checkout.summary.pay\")")
            || script.contains("Aether.i18n.t(\"checkout:summary.pay\")"),
        "expected scoped handler t() call in script, got: {script}"
    );

    // Verify screen.messages() contains the referenced keys and prefix expansions.
    let messages = screen.messages();
    for expected_key in [
        "greeting",
        "items",
        "checkout.summary.total",
        "checkout.summary.pay",
        "unlisted.key",
        "status.ready",
        "status.busy",
    ] {
        assert!(
            messages.get(expected_key).is_some(),
            "missing `{expected_key}` in screen.messages()"
        );
    }
    let ready_msg = messages.get("status.ready").unwrap();
    assert_eq!(ready_msg.tokens().get(0).unwrap().literal().to_str().unwrap(), "Ready");
}

#[test]
fn use_translation_honors_app_config_default_locale_and_locales_dir() {
    // `aether_app_config.json` `i18n.default_locale` / `locales_dir` (read from disk,
    // as the Kotlin compiler does) select the source catalog instead of `locales/en.json`.
    let root = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("aether_jsx_i18n_default_locale");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("strings")).expect("mkdir");
    std::fs::write(
        root.join("aether_app_config.json"),
        r#"{"i18n": {"default_locale": "fr", "locales_dir": "./strings"}}"#,
    )
    .expect("write config");
    std::fs::write(root.join("strings/fr.json"), r#"{"greeting": "Bonjour"}"#).expect("write fr");
    std::fs::write(root.join("strings/en.json"), r#"{"greeting": "Hello"}"#).expect("write en");

    let resolver = MemoryFileResolver::new(HashMap::new());
    let tsx = r#"
        import { useTranslation } from 'react-i18next';
        export default function App() {
            const { t } = useTranslation();
            return <VStack id="root"><Text id="greet">{t('greeting')}</Text></VStack>;
        }
    "#;
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: Some(root.as_path()),
        initial_state: None,
        component_libraries: &[],
    };
    let pb = compile(
        Source::Text { text: tsx, path: Path::new("src/jsx/page.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .expect("compiles");
    assert_eq!(sink.error_count(), 0, "{}", sink.to_text());
    let screen = UIScreen::parse(&pb).expect("parse");
    let messages = screen.messages();
    let greeting = messages.get("greeting").expect("greeting in screen.messages()");
    assert_eq!(greeting.tokens().get(0).unwrap().literal().to_str().unwrap(), "Bonjour");
}

#[test]
fn unsupported_react_i18next_apis_emit_diagnostics() {
    let tsx = r#"
        import { useTranslation, Trans, I18nextProvider, withTranslation } from 'react-i18next';
        import i18n from 'i18next';

        export default function App() {
            const { t } = useTranslation();
            i18n.init({ lng: 'en' });
            i18n.on('languageChanged', () => {});
            const wrapped = withTranslation()(App);
            return (
                <I18nextProvider i18n={i18n}>
                    <VStack id="root">
                        <Trans i18nKey="rich">Hello</Trans>
                        <Text id="lng">{t('greeting', { lng: 'fr', defaultValue: 'Bonjour' })}</Text>
                        <Text id="obj">{t('items', { returnObjects: true, defaultValue: 'Items' })}</Text>
                    </VStack>
                </I18nextProvider>
            );
        }
    "#;
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("i18n_diag.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    );
    let messages: Vec<String> = sink.diagnostics().iter().map(|d| d.message.clone()).collect();
    assert!(
        messages.iter().any(|m| m.contains("<I18nextProvider>")),
        "expected I18nextProvider warning in {messages:?}"
    );
    assert!(messages.iter().any(|m| m.contains("<Trans>")), "expected Trans error in {messages:?}");
    assert!(
        messages.iter().any(|m| m.contains("withTranslation()")),
        "expected withTranslation error in {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("i18n.on(...)")),
        "expected i18n.on error in {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("Client-side i18next initialization")),
        "expected i18n.init warning in {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("option `lng` is not supported")),
        "expected per-call lng error in {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("option `returnObjects` is not supported")),
        "expected returnObjects error in {messages:?}"
    );
}

#[test]
fn framework_aether_validation_keys_and_decision8_warnings() {
    let mut files = HashMap::new();
    files.insert(PathBuf::from("locales/en.json"), r#"{"title": "Sign up"}"#.to_string());
    files.insert(
        PathBuf::from("locales/es.json"),
        r#"{
            "title": "Registrarse",
            "aether": {
                "validation": {
                    "required": "Este campo es obligatorio"
                }
            }
        }"#
        .to_string(),
    );
    files.insert(PathBuf::from("locales/ar.json"), r#"{"title": "تسجيل"}"#.to_string());
    let resolver = MemoryFileResolver::new(files);
    let tsx = r#"
        import { useState } from 'react';
        import { useTranslation } from 'react-i18next';

        export default function App() {
            const { t } = useTranslation();
            const [email, setEmail] = useState('');
            return (
                <VStack id="root">
                    <Text id="hdr">{t('title')}</Text>
                    <input id="email" value={email} onChange={setEmail} required minLength={8} />
                    <Text id="bad_fw">{t('aether.unknown_custom', 'Custom fallback')}</Text>
                </VStack>
            );
        }
    "#;
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: Some(Path::new(".")),
        initial_state: None,
        component_libraries: &[],
    };
    let pb = compile(
        Source::Text { text: tsx, path: Path::new("src/jsx/signup.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .expect("compiles");
    assert_eq!(sink.error_count(), 0, "{}", sink.to_text());

    let screen = UIScreen::parse(&pb).expect("parse");
    let messages = screen.messages();
    assert!(
        messages.get("aether.validation.required").is_some(),
        "expected aether.validation.required in screen.messages()"
    );
    assert!(
        messages.get("aether.validation.minlength").is_some(),
        "expected aether.validation.minlength in screen.messages()"
    );
    let req_msg = messages.get("aether.validation.required").unwrap();
    assert_eq!(
        req_msg.tokens().get(0).unwrap().literal().to_str().unwrap(),
        "This field is required"
    );

    let diag_msgs: Vec<String> = sink.diagnostics().iter().map(|d| d.message.clone()).collect();
    // `es` translated `aether.validation.required` so it should NOT warn for `es` on `required`,
    // but SHOULD warn for `ar` on `required` and for both `es` and `ar` on `minlength`.
    assert!(
        !diag_msgs
            .iter()
            .any(|m| m.contains("aether.validation.required") && m.contains("locale 'es'")),
        "es has explicit translation for required, should not warn: {diag_msgs:?}"
    );
    assert!(
        diag_msgs
            .iter()
            .any(|m| m.contains("aether.validation.required") && m.contains("locale 'ar'")),
        "expected missing translation warning for ar on required: {diag_msgs:?}"
    );
    assert!(
        diag_msgs
            .iter()
            .any(|m| m.contains("aether.validation.minlength") && m.contains("locale 'es'")),
        "expected missing translation warning for es on minlength: {diag_msgs:?}"
    );
    assert!(
        diag_msgs.iter().any(|m| m.contains("reserved 'aether.' namespace")),
        "expected reserved aether. namespace warning: {diag_msgs:?}"
    );
}

#[test]
fn test_resource_dynamic_fetch_url_expr_and_missing_url_diagnostic() {
    let tsx = r#"
        export default function DynamicResources() {
            const [category, setCategory] = useState("books");
            const [items] = useQuery("items", `/api/items/${category}`);
            const [feed] = useEntitySet("feed", {
                fetchUrl: category ? `/api/feed/${category}` : "",
                entityType: "post",
            });
            return (
                <Box id="root">
                    <Button onClick={() => setCategory("movies")}>Movies</Button>
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, Path::new("dyn_res.tsx"), &mut sink)
        .expect("Dynamic resource URL compilation failed");
    assert_eq!(sink.error_count(), 0, "{}", sink.to_text());

    let screen = UIScreen::parse(&bytes).expect("parse UIScreen");
    assert_eq!(screen.resources().len(), 2);
    let r_items = screen.resources().get(0).unwrap();
    assert_eq!(r_items.id().to_str().unwrap(), "items");
    assert_eq!(r_items.fetch_url().to_str().unwrap(), "");
    assert!(r_items.has_fetch_url_expr(), "items must carry fetch_url_expr");
    assert_eq!(r_items.fetch_url_expr().call_expr().function().to_str().unwrap(), "_+_");

    let r_feed = screen.resources().get(1).unwrap();
    assert_eq!(r_feed.id().to_str().unwrap(), "feed");
    assert_eq!(r_feed.fetch_url().to_str().unwrap(), "");
    assert_eq!(r_feed.entity_type().to_str().unwrap(), "post");
    assert!(r_feed.has_fetch_url_expr(), "feed must carry fetch_url_expr");
    assert_eq!(r_feed.fetch_url_expr().call_expr().function().to_str().unwrap(), "_?_:_");

    // Missing or empty static URL must emit AE1083 instead of synthesizing `/api/<id>`.
    let bad_tsx = r#"
        export default function MissingUrls() {
            const [a] = useQuery("missing");
            const [b] = useEntitySet("empty", { fetchUrl: "", entityType: "post" });
            return <Box id="root" />;
        }
    "#;
    let mut bad_sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(bad_tsx, Path::new("bad_res.tsx"), &mut bad_sink);
    let ae1083: Vec<_> = bad_sink.diagnostics().iter().filter(|d| d.code == "AE1083").collect();
    assert_eq!(ae1083.len(), 2, "expected 2 AE1083 diagnostics, got: {:?}", bad_sink.diagnostics());
}

#[test]
fn test_use_entity_binding_and_invalid_diagnostics() {
    let tsx = r#"
        export default function EntityProjection() {
            const [selectedId, setSelectedId] = useState("item_1");
            const [product] = useEntity("product", selectedId || "item_1");
            return (
                <Box id="root">
                    <Text id="name">{product?.name}</Text>
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let bytes = compile_tsx_with_sink(tsx, Path::new("entity_proj.tsx"), &mut sink)
        .expect("useEntity compilation failed");
    assert_eq!(sink.error_count(), 0, "{}", sink.to_text());

    let screen = UIScreen::parse(&bytes).expect("parse UIScreen");
    assert_eq!(screen.resources().len(), 0, "useEntity must not emit a network Resource");
    assert_eq!(screen.entity_bindings().len(), 1);
    let eb = screen.entity_bindings().get(0).unwrap();
    assert_eq!(eb.state_key().to_str().unwrap(), "entities.product");
    assert_eq!(eb.entity_type().to_str().unwrap(), "product");
    assert!(eb.has_entity_id_expr());
    assert_eq!(eb.entity_id_expr().call_expr().function().to_str().unwrap(), "_||_");

    let bad_tsx = r#"
        export default function InvalidUseEntity() {
            const [a] = useEntity("product");
            const [b] = useEntity("product:bad", "item_1");
            const [c] = useEntity("order", "ord:1");
            return <Box id="root" />;
        }
    "#;
    let mut bad_sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(bad_tsx, Path::new("bad_entity.tsx"), &mut bad_sink);
    let ae1082: Vec<_> = bad_sink.diagnostics().iter().filter(|d| d.code == "AE1082").collect();
    assert_eq!(ae1082.len(), 3, "expected 3 AE1082 diagnostics, got: {:?}", bad_sink.diagnostics());
}

#[test]
fn state_of_a_conditionally_rendered_component_starts_fresh_on_each_mount() {
    // React computes `useState(item.name)` when `<Editor>` mounts and drops
    // the state when it unmounts. The instance's lifecycle scope does the
    // same: a CEL initializer is seeded null, read through `name ?? init`,
    // frozen on mount and reset on unmount; a literal one is written back on
    // unmount; one that only a script computes runs as `__ae_init_N` on
    // mount. A closed `Dialog` is a condition like any other, and an
    // unconditional instance computes its dynamic state once, on mount, and
    // reads it plainly.
    let tsx = r#"
        function total(n) { let s = 0; let i = 0; while (i < n) { s += i; i++; } return s; }
        function Editor({ item }) {
            const [name, setName] = useState(item.name);
            const [dirty, setDirty] = useState(false);
            const [sum] = useState(() => total(item.count));
            return <Text id="name">{name}</Text>;
        }
        export default function App() {
            const [sel, setSel] = useState({ name: "a", count: 3 });
            const [open, setOpen] = useState(false);
            return (
                <VStack id="root">
                    {open && <Editor item={sel} />}
                    <Dialog open={open}><Editor item={sel} /></Dialog>
                    <Editor item={sel} />
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("guarded_state.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1059"), "{:?}", sink.diagnostics());
    let scopes: Vec<_> = screen.lifecycle_scopes().iter().collect();
    let ids: Vec<&str> = scopes.iter().map(|s| s.id().to_str().unwrap()).collect();
    assert_eq!(ids, ["Editor_0", "Editor_1", "Editor_2"]);
    // The unconditional Editor_2 computes its dynamic state once, on its
    // unguarded scope's mount, and never resets it.
    let unconditional = scopes[2];
    assert!(!unconditional.has_guard());
    assert!(unconditional.on_unmount().is_empty());
    let mount = unconditional.on_mount();
    let init = mount.get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(init.set_state_params().key().to_str().unwrap(), "Editor_2__name");
    assert!(mount.get(1).unwrap().script_payload().to_str().unwrap().contains("__ae_init_"));
    for scope in &scopes[..2] {
        assert!(scope.has_guard());
        let id = scope.id().to_str().unwrap();
        let mount = scope.on_mount();
        let commands = mount.get(0).unwrap().commands();
        let freeze = commands.get(0).unwrap();
        let sp = freeze.set_state_params();
        assert_eq!(sp.key().to_str().unwrap(), format!("{id}__name"));
        assert_eq!(sp.value_expr().call_expr().function().to_str().unwrap(), "??");
        let init_script = mount.get(1).unwrap().script_payload().to_str().unwrap().to_owned();
        assert!(init_script.contains("__ae_init_"), "{init_script}");
        let resets: Vec<String> = scope
            .on_unmount()
            .iter()
            .flat_map(|a| {
                a.commands()
                    .iter()
                    .map(|c| c.set_state_params().key().to_str().unwrap().to_owned())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(resets, [format!("{id}__name"), format!("{id}__dirty"), format!("{id}__sum")]);
        assert_eq!(
            screen.initial_state().get(format!("{id}__dirty").as_str()).map(|v| v.bool_value()),
            Some(false)
        );
    }
    let script = screen.script_module().to_str().unwrap();
    assert!(script.contains("__ae_init_"), "{script}");
    // The unconditional instance's state ships null, with no `?? init` read.
    assert!(screen.initial_state().get("Editor_2__name").is_some());
    let name = screen.root().children().get(0).unwrap();
    let atoms = binding_atoms(&name, "value");
    assert!(atoms.contains(&"fn:??".to_owned()), "{atoms:?}");
    let plain = screen.root().children().get(2).unwrap();
    let atoms = binding_atoms(&plain, "value");
    assert!(!atoms.contains(&"fn:??".to_owned()), "{atoms:?}");
}

/// `(commands, script)` of each action the screen's scope runs on mount:
/// the keys its `SetState` commands write, and its script payload.
fn screen_mount_actions(screen: &UIScreen) -> Vec<(Vec<String>, String)> {
    let Some(scope) = screen.lifecycle_scopes().iter().find(|s| s.id().to_str() == Ok("screen"))
    else {
        return Vec::new();
    };
    scope
        .on_mount()
        .iter()
        .map(|a| {
            let keys = a
                .commands()
                .iter()
                .map(|c| c.set_state_params().key().to_str().unwrap().to_owned())
                .collect();
            (keys, a.script_payload().to_str().unwrap().to_owned())
        })
        .collect()
}

#[test]
fn unguarded_dynamic_state_is_computed_on_mount_when_cel_expresses_it() {
    // `useState(init)` that does not fold is computed when the screen's
    // scope mounts, as a typed `k ?? init`, so it needs no script -- and
    // works with scripting off, where it used to be AE1059 and null. Reads
    // stay plain: the screen never remounts, and `setX(null)` reads null.
    let tsx = r#"
        export default function App() {
            const [now, setNow] = useState(Date.now());
            return <Text id="t">{now}</Text>;
        }
    "#;
    for scripting in [true, false] {
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let pb = compile_tsx_with_sink_profile_and_scripting(
            tsx,
            Path::new("now.tsx"),
            &mut sink,
            CompilerProfile::Parity,
            scripting,
        )
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        assert_eq!(screen_mount_actions(&screen), vec![(vec!["now".to_owned()], String::new())]);
        let scope = screen.lifecycle_scopes().get(0).unwrap();
        let cmd = scope.on_mount().get(0).unwrap().commands().get(0).unwrap();
        let mut atoms = Vec::new();
        cel_atoms(&cmd.set_state_params().value_expr(), &mut atoms);
        assert!(
            atoms.contains(&"fn:??".to_owned()) && atoms.contains(&"id:now".to_owned()),
            "{atoms:?}"
        );
        assert!(!scope.has_guard() && scope.on_unmount().is_empty());
        assert!(screen.script_module().is_empty(), "{}", screen.script_module().to_str().unwrap());
        assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1059"), "{}", sink.to_text());
        let t = screen.root();
        assert!(!binding_atoms(&t, "value").contains(&"fn:??".to_owned()));
    }
}

#[test]
fn unguarded_dynamic_state_only_a_script_computes_keeps_its_place_in_order() {
    // An initializer CEL cannot express is still the module-load boot
    // script -- unless one before it was computed on mount, which the boot
    // script would run ahead of: then it runs on mount too, after it.
    let boot = r#"
        function total(n) { let s = 0; let i = 0; while (i < n) { s += i; i++; } return s; }
        export default function App() {
            const [sum] = useState(() => total(3));
            return <Text id="t">{sum}</Text>;
        }
    "#;
    let screen = UIScreen::parse(&compile_str(boot).expect("compile")).expect("parse");
    assert!(screen.lifecycle_scopes().is_empty());
    let module = screen.script_module().to_str().unwrap();
    assert!(
        module.contains("Aether.read(`sum`)==null") && !module.contains("__ae_init_"),
        "{module}"
    );
    // With scripting off it is the warning it always was, and null.
    let mut lean_sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink_profile_and_scripting(
        boot,
        Path::new("boot.tsx"),
        &mut lean_sink,
        CompilerProfile::Permissive,
        false,
    )
    .unwrap_or_else(|_| panic!("{}", lean_sink.to_text()));
    let lean_warnings: Vec<_> =
        lean_sink.diagnostics().iter().filter(|d| d.code == "AE1059").collect();
    assert_eq!(lean_warnings.len(), 1, "{}", lean_sink.to_text());
    assert_eq!(lean_warnings[0].severity, aether_web_ssr::DiagnosticSeverity::Warning);
    assert!(lean_warnings[0].message.contains("state `sum`"), "{}", lean_warnings[0].message);

    let ordered = r#"
        function total(n) { let s = 0; let i = 0; while (i < n) { s += i; i++; } return s; }
        export default function App() {
            const [base] = useState(Date.now());
            const [sum] = useState(() => total(base));
            return <Text id="t">{sum}</Text>;
        }
    "#;
    let screen = UIScreen::parse(&compile_str(ordered).expect("compile")).expect("parse");
    let actions = screen_mount_actions(&screen);
    assert_eq!(actions.len(), 2, "{actions:?}");
    assert_eq!(actions[0], (vec!["base".to_owned()], String::new()));
    assert!(actions[1].0.is_empty() && actions[1].1.contains("__ae_init_"), "{actions:?}");
}

#[test]
fn state_setter_with_elided_value_binding_lowers_to_anonymous_state_key() {
    let tsx = r#"
        function Child() {
            const [, setChildFlag] = useState(false);
            return <Button id="child_btn" onClick={() => setChildFlag(true)}>Child</Button>;
        }
        export default function App() {
            const [, setLoading] = useState(false);
            const run = async () => {
                while (false) {}
                setLoading(true);
            };
            return (
                <VStack id="root">
                    <Button id="btn" onClick={() => setLoading(true)}>Go</Button>
                    <Button id="async_btn" onClick={() => run()}>Run</Button>
                    <Child />
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compile");
    let screen = UIScreen::parse(&pb).expect("parse");

    assert_eq!(screen.initial_state().get("_ae_state_0").map(|v| v.bool_value()), Some(false));
    assert_eq!(
        screen.initial_state().get("Child_0___ae_state_1").map(|v| v.bool_value()),
        Some(false)
    );

    let root = screen.root();
    let btn = root.children().get(0).unwrap();
    let cmd = btn.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::SetState);
    assert_eq!(cmd.set_state_params().key().to_str().unwrap(), "_ae_state_0");
    assert!(cmd.set_state_params().value().bool_value());

    let child_btn = root.children().get(2).unwrap();
    let child_cmd = child_btn.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(child_cmd.r#type(), CommandType::SetState);
    assert_eq!(child_cmd.set_state_params().key().to_str().unwrap(), "Child_0___ae_state_1");
    assert!(child_cmd.set_state_params().value().bool_value());

    let script = screen.script_module().to_str().unwrap();
    assert!(
        script.contains("Aether.write(`_ae_state_0`,true)")
            || script.contains("Aether.write(\"_ae_state_0\",true)"),
        "expected setter in script helper to lower to Aether.write, got:\n{script}"
    );
    assert!(
        !script.contains("setLoading("),
        "raw setLoading(...) call must not be emitted in script_module:\n{script}"
    );
}

/// A state named like a reserved key root (`state`, `session`, `storage`,
/// `sys`) gets a key of its own: its member paths would otherwise read as
/// `state.<field>`, which clients strip to the key `<field>`.
#[test]
fn state_named_like_a_reserved_root_gets_its_own_key() {
    let tsx = r##"
        export default function App() {
            const [state, setState] = useState({ moves: 0 });
            return (
                <Box id="root" onClick={() => setState({ ...state, moves: state.moves + 1 })}>
                    <Text id="moves">{`Moves: ${state.moves}`}</Text>
                </Box>
            );
        }
    "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("reserved.tsx"), &mut sink).expect("compile");
    let contains = |needle: &[u8]| pb.windows(needle.len()).any(|w| w == needle);
    assert!(contains(b"_ae_state.moves"), "the member path reads the renamed key");
    assert!(!contains(b"\x0bstate.moves"), "no binding reads the bare `state.moves` path");
}

#[test]
fn use_auth_destructured_and_handle_bindings_lower_to_sys_auth_paths() {
    let tsx = r#"
        export default function AuthProfileScreen() {
            const { status, account, accounts } = useAuth();
            const auth = useAuth();
            return (
                <Box id="root">
                    <Text id="status_txt" text={status} />
                    <Text id="name_txt" text={account.displayName} />
                    <Text id="handle_status" text={auth.status} />
                    <Text id="handle_email" text={auth.account.email} />
                    <Text id="count_txt" text={accounts.length} />
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("auth_profile.tsx"), &mut sink)
        .expect("useAuth screen should compile");
    let screen = UIScreen::parse(&pb).expect("parse UIScreen");
    let root = screen.root();

    let binding_debug = |idx: usize| -> String {
        let child = root.children().get(idx).unwrap();
        let b = child.state_bindings().get(0).expect("state binding");
        format!("{:?}", b.ast())
    };

    assert!(binding_debug(0).contains("sys.auth.status"), "{}", binding_debug(0));
    assert!(
        binding_debug(1).contains("sys.auth.account") && binding_debug(1).contains("displayName"),
        "{}",
        binding_debug(1)
    );
    assert!(
        binding_debug(2).contains("sys.auth") && binding_debug(2).contains("status"),
        "{}",
        binding_debug(2)
    );
    assert!(
        binding_debug(3).contains("sys.auth") && binding_debug(3).contains("email"),
        "{}",
        binding_debug(3)
    );
    assert!(binding_debug(4).contains("sys.auth.accounts"), "{}", binding_debug(4));
}

#[test]
fn use_notifications_destructured_and_handle_bindings_lower_to_sys_notifications_paths() {
    let tsx = r#"
        export default function NotificationsSettingsScreen() {
            const { permission, registered } = useNotifications();
            const notif = useNotifications();
            return (
                <Box id="root">
                    <Text id="perm_txt" text={permission} />
                    <Text id="reg_txt" text={registered ? "on" : "off"} />
                    <Text id="handle_perm" text={notif.permission} />
                    <Text id="handle_reg" text={notif.registered ? "yes" : "no"} />
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("notifications_settings.tsx"), &mut sink)
        .expect("useNotifications screen should compile");
    let screen = UIScreen::parse(&pb).expect("parse UIScreen");
    let root = screen.root();

    let binding_debug = |idx: usize| -> String {
        let child = root.children().get(idx).unwrap();
        let b = child.state_bindings().get(0).expect("state binding");
        format!("{:?}", b.ast())
    };

    assert!(binding_debug(0).contains("sys.notifications.permission"), "{}", binding_debug(0));
    assert!(binding_debug(1).contains("sys.notifications.registered"), "{}", binding_debug(1));
    assert!(
        binding_debug(2).contains("sys.notifications") && binding_debug(2).contains("permission"),
        "{}",
        binding_debug(2)
    );
    assert!(
        binding_debug(3).contains("sys.notifications") && binding_debug(3).contains("registered"),
        "{}",
        binding_debug(3)
    );
}

#[test]
fn test_screen_channels_expressions_in_jsx_and_metadata() {
    let tsx = r#"
        import { useSession } from 'aetherux';
        export const metadata = {
            channels: [`meta/${sessionId}`, "global_feed"]
        };
        export default function LiveScreen() {
            const [sessionId] = useSession('default_sid');
            const [room] = useState('lobby');
            return (
                <Screen channels={[`a2ui/${sessionId}`, "room/" + room]}>
                    <Text>Live</Text>
                </Screen>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("live.tsx"), &mut sink)
        .expect("LiveScreen should compile");
    let screen = UIScreen::parse(&pb).expect("parse UIScreen");
    let channels: Vec<String> =
        screen.channels().iter().map(|c| c.to_str().unwrap().to_string()).collect();
    assert_eq!(
        channels,
        vec![
            "meta/${session.sessionId}".to_string(),
            "global_feed".to_string(),
            "a2ui/${session.sessionId}".to_string(),
            "room/${room}".to_string(),
        ]
    );
}

#[test]
fn test_media_player_native_view_lowers_media_session_pip_and_remote_playback() {
    aether_web_ssr::native_views::register_native_view_template(
        "MediaPlayer",
        "<aether-media-player></aether-media-player>",
        None,
        None,
    );
    aether_web_ssr::native_views::register_native_view_schema(
        "MediaPlayer",
        &serde_json::json!({
            "name": "@aether/media-player",
            "media": true,
            "props": {
                "src": {"type": "string"},
                "pip": {"type": "enum", "values": ["none", "manual", "auto"]},
                "pipEnabled": {"type": "boolean"},
                "background": {"type": "enum", "values": ["none", "audio"]},
                "remotePlayback": {"type": "boolean"},
                "disableRemotePlayback": {"type": "boolean"},
                "mediaSession": {"type": "string"}
            }
        }),
    );
    let tsx = r#"
        import { MediaPlayer } from '@aether/media-player';
        export default function Watch() {
            const [title, setTitle] = useState("Lecture 1");
            return (
                <Box id="root">
                    <MediaPlayer
                        id="mp"
                        src="https://cdn.example.com/v.mp4"
                        mediaSession={{ title, artist: "Prof", duration: 600 }}
                        background="audio"
                        pip="auto"
                        remotePlayback
                        onNextTrack={() => setTitle("Lecture 2")}
                    />
                    <MediaPlayer
                        id="mpLegacy"
                        src="https://cdn.example.com/v2.mp4"
                        pipEnabled
                    />
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("watch.tsx"), &mut sink)
        .unwrap_or_else(|e| panic!("MediaPlayer screen should compile: {e:?}\n{}", sink.to_text()));
    let screen = UIScreen::parse(&pb).expect("parse UIScreen");
    let root = screen.root();
    let mp = root.children().get(0).unwrap();
    assert_eq!(mp.r#type(), layout_rust_proto::NodeType::NativeView);
    assert_eq!(mp.custom_type().to_str().unwrap(), "MediaPlayer");
    assert!(mp.has_media_session());
    assert_eq!(mp.media_session().artist().to_str().unwrap(), "Prof");
    assert_eq!(mp.media_session().duration_seconds(), 600.0);
    assert_eq!(mp.media_background(), layout_rust_proto::MediaBackgroundPolicy::Audio);
    assert_eq!(mp.media_pip(), layout_rust_proto::MediaPipPolicy::Auto);
    assert!(mp.media_remote_playback());
    assert!(mp.component_props().get("pipEnabled").unwrap().bool_value());
    assert!(mp.component_props().get("remotePlayback").unwrap().bool_value());

    let mp_legacy = root.children().get(1).unwrap();
    assert_eq!(mp_legacy.media_pip(), layout_rust_proto::MediaPipPolicy::Manual);
    assert!(mp_legacy.component_props().get("pipEnabled").unwrap().bool_value());
}

/// The browser's window-size idiom compiles: `window.innerWidth` reads the viewport width, an
/// effect that only mirrors the size into state through `resize` listeners is dropped, and a
/// local `useWindowDimensions` stand-in is skipped in favor of the ambient hook.
#[test]
fn window_size_idioms_read_the_viewport() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            const useWindowDimensions = () => {
                const [d, setD] = useState({ width: 400, height: 300 });
                useEffect(() => {
                    const onResize = () => setD({ width: window.innerWidth, height: window.innerHeight });
                    window.addEventListener('resize', onResize);
                    onResize();
                    return () => window.removeEventListener('resize', onResize);
                }, []);
                return d;
            };

            export default function App() {
                const { width } = useWindowDimensions();
                const [w, setW] = useState(typeof window !== 'undefined' ? window.innerWidth : 360);
                useEffect(() => {
                    const handleResize = () => setW(window.innerWidth);
                    window.addEventListener('resize', handleResize);
                    return () => window.removeEventListener('resize', handleResize);
                }, []);
                return (
                    <VStack>
                        <Text>{width > 600 ? 'wide' : 'narrow'}</Text>
                        <Text>{window.innerWidth}</Text>
                        <Text>{w}</Text>
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("size.tsx"), &mut sink).expect("compiles");
    let errors: Vec<_> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.severity >= DiagnosticSeverity::Error)
        .map(|d| format!("{}: {}", d.code, d.message))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let direct = screen.root().children().get(1).unwrap();
    let bound = format!("{:?}", direct.state_bindings().get(0).unwrap().ast());
    assert!(bound.contains("sys.viewportWidth"), "{bound}");
    let stateful = screen.root().children().get(2).unwrap();
    let stateful_bound = format!("{:?}", stateful.state_bindings().get(0).unwrap().ast());
    assert!(stateful_bound.contains("sys.viewportWidth"), "{stateful_bound}");
}

/// An effect that does more than mirror the window size is not dropped.
#[test]
fn a_resize_effect_with_other_work_is_still_reported() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                useEffect(() => {
                    const onResize = () => setN(n + 1);
                    window.addEventListener('resize', onResize);
                    document.title = 'x';
                    return () => window.removeEventListener('resize', onResize);
                }, []);
                return <Text>{n}</Text>;
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("size.tsx"), &mut sink);
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE1003"), "{:?}", sink.to_text());
}
