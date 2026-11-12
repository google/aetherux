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

// @expect: AE2116
// @outcome: ok
// `aether_app_config.json` (next to `src/`) enables only `media.pip`, so
// `background="audio"` and `remotePlayback` are warnings naming the config
// key; `pip="auto"` is enabled and says nothing. The node still compiles.
export default function App() {
  return (
    <Box id="root">
      <Video
        id="clip"
        src="https://example.com/clip.mp4"
        mediaSession={{title: 'Clip', artist: 'Channel'}}
        background="audio"
        pip="auto"
        remotePlayback
      />
    </Box>
  );
}
