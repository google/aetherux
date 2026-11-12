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

// @expect: AE2106
// JSX is not a value a handler can build: the script runs where no component is mounted, so the fold refuses the element where it is written.
export default function App() {
  const [count, setCount] = useState(0);
  return (
    <Box id="root">
      <Button
        id="b"
        onTap={() => {
          const badge = <Text>{count}</Text>;
          setCount(count + 1);
        }}>
        bump
      </Button>
      <Text id="t">{count}</Text>
    </Box>
  );
}
