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

// @expect: AE1112
// Reading or writing a bare key via `Aether.read` / `Aether.write` misses
// instance-scoped state (`useCompose_0__composeTo`) declared inside a custom hook.
function useCompose() {
  const [composeTo, setComposeTo] = useState('');
  return { composeTo, setComposeTo };
}

export default function App() {
  const { composeTo } = useCompose();
  const inspect = () => {
    while (false) {}
    Aether.write('composeTo', Aether.read('composeTo') || 'alice@example.com');
  };
  return (
    <Box id="root">
      <Text id="to">{composeTo}</Text>
      <Button id="btn" onClick={inspect}>
        Fill
      </Button>
    </Box>
  );
}
