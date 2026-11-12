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

// @expect: AE1071
// @outcome: ok
// A non-returning `if` statement at the top level of the component body: imperative side-effect branches are not modeled in the render walk.
export default function App() {
  const [loading] = useState(false);
  if (loading) console.log('wait');
  return (
    <Box id="root">
      <Text id="t">ready</Text>
    </Box>
  );
}
