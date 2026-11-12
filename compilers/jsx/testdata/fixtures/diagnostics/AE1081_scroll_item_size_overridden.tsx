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

// @expect: AE1081
// @outcome: ok
// `itemHeight` is a fixed row height on a vertical ScrollView; the row that sets its own `height` keeps it, so the row size is ignored for that row. A row with only a `width` (the cross axis) is not reported.
export default function App() {
  return (
    <ScrollView id="list" itemHeight={56}>
      <Box id="tall" style={{height: 80}}>
        <Text>Tall row</Text>
      </Box>
      <Box id="wide" style={{width: 200}}>
        <Text>Row</Text>
      </Box>
    </ScrollView>
  );
}
