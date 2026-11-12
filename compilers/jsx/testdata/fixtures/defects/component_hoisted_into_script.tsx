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

// @valid-js
// @outcome: ok
// @forbid: AE2102 AE2106 AE1058
// `Counter` is a component: inlined at its tag, never hoisted into the
// script module (where its JSX would be a SyntaxError), never reported as
// an omitted helper.
function Counter({start}) {
  return <Text id="c">{start}</Text>;
}

export default function App() {
  const [count, setCount] = useState(0);
  return (
    <Box id="root">
      <Counter start={count} />
      <Button id="b" onTap={() => setCount(count + 1)}>
        +
      </Button>
    </Box>
  );
}
