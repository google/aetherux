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

// @expect: AE1027
// A `useEffect(..., [])` mount hook with no typed form (a call of a global
// function, `track`), lowered to a script action on the screen's lifecycle
// scope.
export default function App() {
  const [ready, setReady] = useState(false);
  useEffect(() => {
    setReady(true);
    track('mounted');
  }, []);
  return (
    <Box id="root">
      <Text id="t">{ready ? 'ready' : 'loading'}</Text>
    </Box>
  );
}
