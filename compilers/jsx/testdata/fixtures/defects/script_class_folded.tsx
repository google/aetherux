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
// @forbid: AE2106
// Closed in Stage 4: a class body is a scope like any other to the fold, so
// the state value its method reads resolves through the store. (The string
// printer copied the class verbatim and refused it.)
export default function App() {
  const [count, setCount] = useState(0);
  return (
    <Box id="root">
      <Button
        id="b"
        onTap={() => {
          class Step {
            next() {
              return count + 1;
            }
          }
          setCount(new Step().next());
        }}>
        bump
      </Button>
      <Text id="t">{count}</Text>
    </Box>
  );
}
