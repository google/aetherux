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

// @expect: AE1101
// @outcome: ok
// TeX math written as JSX text: `{2}` is a JavaScript expression, so this
// renders `x2`. The finding carries the edit that keeps the braces as text.
export default function App() {
  return (
    <Box id="root">
      <Text id="t">The area grows as $x^{2}$ when the side doubles.</Text>
    </Box>
  );
}
