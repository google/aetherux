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

// @expect: AE1002
// A `useEffect` with no dependency list re-runs after every render, which no native
// client has. (With a list it lowers to a lifecycle watcher.)
export default function App() {
  const [count, setCount] = useState(0);
  const [doubled, setDoubled] = useState(0);
  useEffect(() => {
    setDoubled(count * 2);
  });
  return (
    <Box id="root">
      <Button id="b" onTap={() => setCount(count + 1)}>
        add
      </Button>
      <Text id="t">{doubled}</Text>
    </Box>
  );
}
