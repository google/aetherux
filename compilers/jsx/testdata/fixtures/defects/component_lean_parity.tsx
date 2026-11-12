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

// @scripting: off
// @profile: parity
// @outcome: ok
// @forbid: AE2102 AE2106
// With scripting off, a sibling component is not an omitted helper: a lean
// `parity` build with an in-file component compiles.
function Row({label}) {
  return <Text id="row">{label}</Text>;
}

export default function App() {
  const [count, setCount] = useState(0);
  return (
    <Box id="root">
      <Row label="items" />
      <Button id="b" onTap={() => setCount(count + 1)}>
        +
      </Button>
    </Box>
  );
}
