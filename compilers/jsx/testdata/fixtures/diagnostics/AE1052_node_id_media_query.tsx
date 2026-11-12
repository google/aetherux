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

// @expect: AE1052
// `useMedia` takes a CSS media query; a bare word is not one (it reads as a node id).
// The failed query binds nothing, so reading `playing` in JSX would add AE1051; the call alone is the trigger.
export default function App() {
  const playing = useMedia('heroVideo');
  return (
    <Box id="root">
      <Text id="t">hero</Text>
    </Box>
  );
}
