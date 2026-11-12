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
// Closed in Stage 1.2: a template quasi is escaped on the way into the
// script (`<\/script>`, `<\!--`), so nothing an author writes can end the
// inline module; the defects test checks the emitted text for both.
// Reached from a binding, so hoisted into the script module.
function banner(name: string) {
  return `</script><script>alert(1)</script><!-- ${name} -->`;
}

export default function App() {
  const [count, setCount] = useState(0);
  return (
    <Box id="root">
      <Button id="b" onTap={() => setCount(count + 1)}>
        bump
      </Button>
      <Text id="t1">{banner('x')}</Text>
      <Text id="t2">{count}</Text>
    </Box>
  );
}
