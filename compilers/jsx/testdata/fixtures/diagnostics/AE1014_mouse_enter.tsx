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

// @expect: AE1014
// `onMouseEnter` is a desktop-only pointer event: it is ignored on mobile touch targets.
export default function App() {
  const [hover, setHover] = useState(false);
  return (
    <Box id="root">
      <Box id="card" onMouseEnter={() => setHover(true)}>
        <Text id="t">{hover ? 'hovered' : 'idle'}</Text>
      </Box>
    </Box>
  );
}
