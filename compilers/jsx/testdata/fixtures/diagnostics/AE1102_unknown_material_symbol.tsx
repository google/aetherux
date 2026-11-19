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

// @expect: AE1102
// An unknown Material Symbol name (`material:<name>`) is rejected at compile time with edit-distance suggestions.
/** Diagnostic fixture verifying AE1102 on unknown Material Symbol names. */
// tslint:disable-next-line:no-default-export
export default function App() {
  return (
    <Box id="root">
      <Icon id="i" name="material:roket_launch" size={20} />
    </Box>
  );
}
