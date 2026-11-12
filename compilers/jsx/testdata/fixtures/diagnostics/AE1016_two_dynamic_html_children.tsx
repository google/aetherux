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

// @expect: AE1016
// Two dynamic children in `<Html>`: an iframe has one source document, so they cannot be assigned independently.
export default function App() {
  const [header, setHeader] = useState('<h1>Hi</h1>');
  const [body, setBody] = useState('<p>there</p>');
  return (
    <Box id="root">
      <Html id="h">
        {header}
        {body}
      </Html>
    </Box>
  );
}
