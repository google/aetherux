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

// @expect: AE1067
// @outcome: ok
// A value a typed style field cannot carry: nothing is written to the field. Web renders the declaration from css_passthrough; Android and iOS ignore it.
export default function App() {
  return (
    <Box id="root">
      <Text id="t" style={{width: 'fit-content'}}>
        fits its text on web only
      </Text>
    </Box>
  );
}
