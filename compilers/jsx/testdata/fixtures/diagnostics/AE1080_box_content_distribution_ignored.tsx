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

// @expect: AE1080
// @outcome: ok
// `justifyContent` on a Box: its one grid cell always fills it, so there is nothing to distribute. `justifyItems` / `alignItems` align the child, and are not reported.
export default function App() {
  return (
    <Box id="root" style={{justifyContent: 'center'}}>
      <Box id="centered" style={{justifyItems: 'center', alignItems: 'center'}}>
        <Text>Hello</Text>
      </Box>
    </Box>
  );
}
