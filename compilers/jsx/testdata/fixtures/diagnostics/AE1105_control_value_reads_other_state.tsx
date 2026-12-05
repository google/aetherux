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

// @expect: AE1105
// The field reads `title` while its handler writes `draft`: it stays bound to `draft`, and
// `value` is ignored.
/** A field that shows one state while its handler writes another. */
export default function App() {
  const [title] = useState('Untitled');
  const [draft, setDraft] = useState('');
  return (
    <Box id="root">
      <input
        id="field"
        value={title}
        onChange={(e) => setDraft(e.target.value)}
      />
      <Text id="t">{draft}</Text>
    </Box>
  );
}
