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
// @forbid: AE2102
// @forbid: AE2106
// @valid-js
// Three module-level names the script prelude also binds as `const`: `g` is
// the IIFE's own handle on the global, `Platform` and `useTheme` are shims
// from prelude.js. Spliced into the prelude's scope they were redeclarations
// -- a SyntaxError that took the whole module down.
const g = 9.81;
function useTheme() {
  while (false) {}
  let theme = 'light';
  return theme;
}
function Platform() {
  return 'user';
}
export default function App() {
  const [count, setCount] = useState(0);
  return (
    <Box id="root">
      <Text id="t0">{count}</Text>
      <Button
        id="b1"
        onClick={() =>
          setCount(Platform() === useTheme() ? count + g : count - g)
        }>
        go
      </Button>
    </Box>
  );
}
