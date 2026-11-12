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

// @outcome: ok
// @forbid: AE1061 AE1062
// `.` from the root file resolves to the root itself. The extension probes of
// that path would name `<root>.tsx` -- the `src.tsx` beside this fixture's
// `src/` stands in for it -- but candidates are confined one by one, so only
// `src/index.tsx` (this file) is probed and nothing outside `src/` is read;
// the harness records every read and fails on one that leaves the root.
import Self from '.';

export default function App() {
  return (
    <Box id="root">
      <Text id="t">confined</Text>
    </Box>
  );
}
