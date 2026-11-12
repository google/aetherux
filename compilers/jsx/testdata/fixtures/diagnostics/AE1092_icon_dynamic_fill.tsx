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

// @expect: AE1092
// An icon's fill is the typed `icon_fill`, compiled into the node: no client
// re-evaluates it, so it must be `"outline"` or `"filled"`, not state.
export default function App() {
  const [liked] = useState(false);
  return (
    <Box id="root">
      <Icon id="like" name="favorite" fill={liked ? 'filled' : 'outline'} />
    </Box>
  );
}
