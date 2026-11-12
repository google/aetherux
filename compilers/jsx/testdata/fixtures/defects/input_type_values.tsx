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

// @expect: AE1049
// @forbid: AE1066 AE1047
// @outcome: ok
// Stage 1.7, the `type` of an input. A value with no native form (`hidden`,
// `image`, `month`, `week`) still reaches the web through html_passthrough,
// as it always did, and is now `warning[AE1049]`: mobile renders a text
// field. `<Input type="checkbox">` re-types the node the way
// `<input type="checkbox">` always has, instead of passing `checkbox` to the
// web and leaving mobile a text field. A typed value stays typed.
export default function App() {
  const [checked, setChecked] = useState(false);
  return (
    <Box id="root">
      <Input id="h1" type="hidden" value="token" />
      <Input
        id="cb"
        type="checkbox"
        checked={checked}
        onChange={(e) => setChecked(e.target.checked)}
      />
      <Input id="e1" type="email" />
    </Box>
  );
}
