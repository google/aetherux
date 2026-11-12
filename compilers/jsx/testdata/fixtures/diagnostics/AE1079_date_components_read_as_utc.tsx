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

// @expect: AE1079
// @outcome: ok
// A date built from its components in a binding. CEL builds it in UTC on every client, where JavaScript would build it in the device's time zone; the compiler lowers it as UTC and warns. `new Date(Date.UTC(year, 0, 1))` says UTC explicitly and is not reported.
export default function App() {
  const [year, setYear] = useState(2024);
  return (
    <Box id="root">
      <Text>{new Date(year, 0, 1).getFullYear()}</Text>
      <Text>{new Date(Date.UTC(year, 0, 1)).getFullYear()}</Text>
      <Button onTap={() => setYear(year + 1)}>Next</Button>
    </Box>
  );
}
