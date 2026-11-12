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

// @expect: AE1072
// @outcome: ok
// `children` given both as an attribute and as nested content: the card receives the nested content, as it would in React (TypeScript's TS2710), and the finding says the attribute is ignored.
function Card({children}) {
  return <Box id="card">{children}</Box>;
}

export default function App() {
  return (
    <Box id="root">
      <Card children={<Text id="ignored">from the attribute</Text>}>
        <Text id="shown">nested</Text>
      </Card>
    </Box>
  );
}
