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

// @expect: AE2115
// @forbid: AE1047
// @outcome: ok
// Baseline <Video> plays progressive files on the OS primitives (VideoView,
// AVPlayer, <video>). An adaptive manifest (.m3u8 / .mpd) or a <track> child
// needs @aether/media-player, so each is a warning that names it; the node
// still compiles.
export default function App() {
  return (
    <Box id="root">
      <Video id="hls" src="https://example.com/live.m3u8" />
      <Video id="subtitled" src="https://example.com/clip.mp4">
        <track kind="subtitles" src="https://example.com/en.vtt" srcLang="en" />
      </Video>
    </Box>
  );
}
