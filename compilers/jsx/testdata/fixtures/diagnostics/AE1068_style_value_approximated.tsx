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

// @expect: AE1068
// @outcome: ok
// A value a typed style field carries only as a stand-in: `gap` with two values keeps only the first (row) gap on mobile. Web renders the declaration as written.
export default function App() {
  return (
    <Box id="root">
      <Box id="card" style={{gap: '8px 16px', flexWrap: 'wrap'}}>
        <Text id="a">8px between rows everywhere</Text>
        <Text id="b">16px between columns on web only</Text>
      </Box>
    </Box>
  );
}
