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

// @expect: AE1097
// `pip` compiles to the typed `media_pip` field that clients clamp to the
// app's `media` policy, so it cannot be bound; `mediaSession` must be an
// object literal so each field compiles to `media_session` or a binding.
export default function App() {
  const [mode, setMode] = useState('auto');
  const meta = {title: 'Clip'};
  return (
    <Box id="root">
      <Video id="clip" src="https://example.com/clip.mp4" pip={mode} />
      <Video
        id="other"
        src="https://example.com/other.mp4"
        mediaSession={meta}
      />
    </Box>
  );
}
